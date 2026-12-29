//! Snapshot and restore exports for DOL worlds (RFC 0009).
//!
//! A world opts in by defining the hook `sex fun restored()`. The compiler
//! then adds the world ABI's snapshot exports, in the shape hand-written
//! worlds already use:
//!
//! - `snapshot() -> i32` writes the snapshot and returns its length;
//! - `snapshot_ptr() -> i32` points at it;
//! - `scratch_ptr(len) -> i32` returns a buffer of at least `len` bytes for
//!   the host to write a snapshot into, or 0 when `len` is out of range;
//! - `restore(len) -> i32` restores the snapshot in that buffer and returns
//!   a world ABI status.
//!
//! The snapshot holds named state, so it can be restored into a changed
//! module: every `sex var` by name, type and value, the committed tick and
//! the open obligations keyed by their norm. `mem_static` buffers are
//! scratch and are not saved. Restore is strict and all-or-nothing: an
//! unknown name, a changed type or an obligation of a norm the module does
//! not have refuses the whole snapshot and changes nothing. A `sex var` the
//! snapshot does not name gets its initializer. After a restore the log
//! restarts at the restored tick + 1, and the hook runs so the world can
//! rebuild what it derives from its state, such as its state hash.
//!
//! Layout, version 1 (little-endian, every entry 8-byte aligned):
//!
//! | Offset | Field |
//! |---|---|
//! | 0 | magic `DOLS` |
//! | 4 | version (u32, 1) |
//! | 8 | variable count (u32) |
//! | 12 | obligation count (u32) |
//! | 16 | committed tick (i64; 0 for a world without a log) |
//! | 24 | next obligation creation order (i64; 0 without obligations) |
//! | 32 | variables, sorted by name: name length (u32), type code (u32), value (8 bytes), name zero-padded to 8 |
//! | … | obligations, by creation order: key length (u32), 0 (u32), due, creation order, five trigger arguments (i64), key zero-padded to 8 |

use std::fmt::Write;

use crate::ast::{Declaration, Expr, Literal, Purity, Stmt, TypeExpr, Visibility};
use crate::wasm::deontic::OBLIGATION_SLOTS;
use crate::wasm::WasmError;

/// The hook a world defines to opt in.
pub(crate) const HOOK: &str = "restored";
/// The exports the compiler adds.
const EXPORTS: [&str; 4] = ["snapshot", "snapshot_ptr", "scratch_ptr", "restore"];
/// Names the generated code uses.
const PREFIX: &str = "dol_snap";
/// `DOLS`, little-endian.
pub const MAGIC: u32 = u32::from_le_bytes(*b"DOLS");
/// The layout version.
pub const VERSION: u32 = 1;
const HEADER: u64 = 32;
const VAR_FIXED: u64 = 16;
const OB_FIXED: u64 = 64;
const INVALID_ARGUMENT: i32 = -2;
const VERSION_MISMATCH: i32 = -5;

/// An obliging norm: its index in the module and the key a snapshot names
/// it by (its name, trigger and required action with their bindings).
#[derive(Debug, Clone)]
pub(crate) struct Obligation {
    /// The norm's index (RFC 0008 §8).
    pub index: usize,
    /// `name: trigger(bindings) -> required(bindings)`.
    pub key: String,
    /// Trigger arguments the obligation stores.
    pub arity: usize,
}

/// What [`desugar`] added.
#[derive(Debug, Default)]
pub(crate) struct Desugared {
    /// 64 KiB pages the snapshot buffer needs.
    pub extra_pages: u32,
}

/// The snapshot type codes. Aliases map to the type the checker uses.
fn type_code(t: &str) -> Option<(u32, &'static str)> {
    Some(match t {
        "i8" | "int8" => (1, "i8"),
        "i16" | "int16" => (2, "i16"),
        "i32" | "int32" => (3, "i32"),
        "i64" | "int" | "int64" => (4, "i64"),
        "u8" | "uint8" => (5, "u8"),
        "u16" | "uint16" => (6, "u16"),
        "u32" | "uint32" => (7, "u32"),
        "u64" | "uint64" => (8, "u64"),
        "f32" | "float32" => (9, "f32"),
        "f64" | "float" | "float64" => (10, "f64"),
        "bool" | "boolean" => (11, "bool"),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Float,
    Bool,
}

struct Var {
    name: String,
    code: u32,
    kind: Kind,
    init: Option<Expr>,
}

fn pad8(n: u64) -> u64 {
    n.div_ceil(8) * 8
}

/// A DOL literal for an i64, also for i64::MIN.
fn lit(v: i64) -> String {
    match v {
        i64::MIN => "(0 - 9223372036854775807 - 1)".into(),
        v if v < 0 => format!("(0 - {})", -v),
        v => v.to_string(),
    }
}

/// `s` zero-padded to 8 bytes, as little-endian i64 words.
fn words(s: &str) -> Vec<i64> {
    let mut b = s.as_bytes().to_vec();
    b.resize(pad8(b.len() as u64) as usize, 0);
    b.chunks(8)
        .map(|c| i64::from_le_bytes(c.try_into().expect("8 bytes")))
        .collect()
}

/// `s`'s length and words stored at `at` (`at` is a DOL expression).
fn store_name(out: &mut String, at: &str, s: &str, words_at: u64) {
    let _ = writeln!(out, "    mem_store_i32({at}, {})", s.len());
    for (j, w) in words(s).iter().enumerate() {
        let _ = writeln!(
            out,
            "    mem_store_i64({at} + {}, {})",
            words_at + 8 * j as u64,
            lit(*w)
        );
    }
}

/// `true` when the entry at `p` names `s` (its length and words).
fn names(s: &str, words_at: u64) -> String {
    let mut c = format!("mem_load_i32(p) == {}", s.len());
    for (j, w) in words(s).iter().enumerate() {
        let _ = write!(
            c,
            " && mem_load_i64(p + {}) == {}",
            words_at + 8 * j as u64,
            lit(*w)
        );
    }
    c
}

fn err(msg: impl Into<String>) -> WasmError {
    WasmError::new(msg)
}

/// Adds the snapshot exports to a world that defines `restored()`.
/// `obligations` comes from the norm desugaring; `log` says whether the
/// world has the rule log (and its committed tick).
pub(crate) fn desugar(
    decls: &mut Vec<Declaration>,
    obligations: &[Obligation],
    log: bool,
    replay: bool,
) -> Result<Desugared, WasmError> {
    let mut hook = None;
    for d in decls.iter() {
        if let Declaration::Function(f) = d {
            if f.name == HOOK {
                hook = Some(f);
            }
        }
    }
    let Some(hook) = hook else {
        return Ok(Desugared::default());
    };
    if !hook.params.is_empty() || hook.return_type.is_some() || hook.purity != Purity::Sex {
        return Err(err(
            "`restored` is the hook a world defines to get snapshot and restore (RFC 0009): \
             declare it as `sex fun restored()`, with no parameters and no result",
        ));
    }
    let any_pub = decls
        .iter()
        .any(|d| matches!(d, Declaration::Function(f) if f.visibility == Visibility::Public));
    let vis = if any_pub { "pub " } else { "" };

    let mut vars = Vec::new();
    for d in decls.iter() {
        match d {
            Declaration::Function(f) if EXPORTS.contains(&f.name.as_str()) => {
                return Err(err(format!(
                    "`{}` is defined by the compiler for a world with `restored()` (RFC 0009)",
                    f.name
                )));
            }
            Declaration::Function(f) if f.name.starts_with(PREFIX) => {
                return Err(err(format!(
                    "`{}`: names starting with `{PREFIX}` are reserved for the snapshot code",
                    f.name
                )));
            }
            Declaration::SexVar(v) => {
                let t = match &v.type_ann {
                    None => "i64",
                    Some(TypeExpr::Named(n)) => n.as_str(),
                    Some(_) => "",
                };
                let Some((code, canon)) = type_code(t) else {
                    return Err(err(format!(
                        "`sex var {}`: a world with snapshots keeps its state in scalar `sex var`s \
                         (integers, floats, bool); a snapshot cannot carry a pointer (RFC 0009 §3)",
                        v.name
                    )));
                };
                let kind = match canon {
                    "f32" | "f64" => Kind::Float,
                    "bool" => Kind::Bool,
                    _ => Kind::Int,
                };
                vars.push(Var {
                    name: v.name.clone(),
                    code,
                    kind,
                    init: v.value.clone(),
                });
            }
            _ => {}
        }
    }
    vars.sort_by(|a, b| a.name.cmp(&b.name));

    let nv = vars.len() as u64;
    let var_bytes: u64 = vars
        .iter()
        .map(|v| VAR_FIXED + pad8(v.name.len() as u64))
        .sum();
    let ob_entry = obligations
        .iter()
        .map(|o| OB_FIXED + pad8(o.key.len() as u64))
        .max()
        .unwrap_or(0);
    let max_obs = if obligations.is_empty() {
        0
    } else {
        u64::from(OBLIGATION_SLOTS)
    };
    let cap = HEADER + var_bytes + max_obs * ob_entry;
    // A world that replays decodes a segment's log from the same buffer.
    let cap = if replay {
        cap.max(crate::wasm::rules::REPLAY_BYTES)
    } else {
        cap
    };
    let pages = cap.div_ceil(65_536) as u32;
    let buf = format!("mem_static(\"dol_snap_buf\", {cap}, 8)");
    let seen = format!("mem_static(\"dol_snap_seen\", {}, 8)", nv.max(1));
    let tick_cell = "mem_static(\"dol_vcil_tick\", 8, 8)";
    let table = format!(
        "mem_static(\"dol_ob_table\", {}, 8)",
        u64::from(OBLIGATION_SLOTS) * 64
    );
    let meta = "mem_static(\"dol_ob_meta\", 16, 8)";
    let obs = !obligations.is_empty();

    let mut src = String::new();
    // The buffer, shared by snapshot and scratch.
    let _ = write!(
        src,
        "fun dol_snap_buf() -> i64 {{\n    return {buf}\n}}\n\n\
         {vis}fun snapshot_ptr() -> i32 {{\n    return dol_snap_buf()\n}}\n\n\
         {vis}fun scratch_ptr(len: i32) -> i32 {{\n    if len < 0 || len > {cap} {{\n        return 0\n    }}\n    return dol_snap_buf()\n}}\n\n\
         fun dol_snap_pad(n: i64) -> i64 {{\n    return (n + 7) / 8 * 8\n}}\n\n\
         fun dol_snap_zero_pad(q: i64, n: i64) -> bool {{\n    let i = n\n    let end = dol_snap_pad(n)\n    while i < end {{\n        if mem_load_u8(q + i) != 0 {{\n            return false\n        }}\n        i = i + 1\n    }}\n    return true\n}}\n\n"
    );

    // Which variable an entry names (its index, or -1), with its type and
    // value checked.
    src.push_str("fun dol_snap_var(p: i64) -> i64 {\n");
    for (i, v) in vars.iter().enumerate() {
        let _ = writeln!(src, "    if {} {{", names(&v.name, VAR_FIXED));
        let _ = writeln!(
            src,
            "        if mem_load_i32(p + 4) != {} {{\n            return -1\n        }}",
            v.code
        );
        if v.kind == Kind::Bool {
            src.push_str(
                "        if mem_load_i64(p + 8) != 0 && mem_load_i64(p + 8) != 1 {\n            return -1\n        }\n",
            );
        }
        let _ = writeln!(src, "        return {i}\n    }}");
    }
    src.push_str("    return -1\n}\n\n");

    // Sets the variable an entry names.
    src.push_str("sex fun dol_snap_set(p: i64) {\n    let v = dol_snap_var(p)\n");
    for (i, v) in vars.iter().enumerate() {
        let load = match v.kind {
            Kind::Int => "mem_load_i64(p + 8)".to_string(),
            Kind::Float => "mem_load_f64(p + 8)".to_string(),
            Kind::Bool => "mem_load_i64(p + 8) == 1".to_string(),
        };
        let _ = writeln!(
            src,
            "    if v == {i} {{\n        {} = {load}\n    }}",
            v.name
        );
    }
    src.push_str("}\n\n");

    // Every variable back to its initializer (spliced below).
    src.push_str("sex fun dol_snap_reset() {\n");
    for v in &vars {
        let zero = match v.kind {
            Kind::Int => "0",
            Kind::Float => "0.0",
            Kind::Bool => "false",
        };
        let _ = writeln!(src, "    {} = {zero}", v.name);
    }
    if vars.is_empty() {
        src.push_str("    return\n");
    }
    src.push_str("}\n\n");

    // The norm an obligation entry names (its index, or -1), with the
    // arguments past the trigger's arity checked to be zero.
    if obs {
        src.push_str("fun dol_snap_norm(p: i64) -> i64 {\n");
        for o in obligations {
            let _ = writeln!(src, "    if {} {{", names(&o.key, OB_FIXED));
            for j in o.arity..5 {
                let _ = writeln!(
                    src,
                    "        if mem_load_i64(p + {}) != 0 {{\n            return -1\n        }}",
                    24 + 8 * j
                );
            }
            let _ = writeln!(src, "        return {}\n    }}", o.index);
        }
        src.push_str("    return -1\n}\n\n");

        // Writes one obligation (table entry `e` of norm `norm`) at `p`.
        src.push_str("sex fun dol_snap_put_ob(p: i64, norm: i64, e: i64) -> i64 {\n");
        src.push_str("    mem_store_i32(p + 4, 0)\n");
        for k in 0..7 {
            let _ = writeln!(
                src,
                "    mem_store_i64(p + {}, mem_load_i64(e + {}))",
                8 + 8 * k,
                8 + 8 * k
            );
        }
        for o in obligations {
            let _ = writeln!(src, "    if norm == {} {{", o.index);
            store_name(&mut src, "p", &o.key, OB_FIXED);
            let _ = writeln!(
                src,
                "        return p + {}\n    }}",
                OB_FIXED + pad8(o.key.len() as u64)
            );
        }
        src.push_str("    return p\n}\n\n");

        // Open obligations in creation order.
        let _ = write!(
            src,
            r#"sex fun dol_snap_obligations(b: i64, p0: i64) -> i64 {{
    let t = {table}
    let hi = mem_load_i64({meta})
    let p = p0
    let count = 0
    let last = -1
    let best = 0
    let i = 0
    let e = 0
    let going = 1
    while going == 1 {{
        best = -1
        i = 0
        while i < hi {{
            e = t + i * 64
            if mem_load_i64(e) != 0 && mem_load_i64(e + 16) > last {{
                if best < 0 {{
                    best = i
                }} else {{
                    if mem_load_i64(e + 16) < mem_load_i64(t + best * 64 + 16) {{
                        best = i
                    }}
                }}
            }}
            i = i + 1
        }}
        if best < 0 {{
            going = 0
        }} else {{
            e = t + best * 64
            last = mem_load_i64(e + 16)
            p = dol_snap_put_ob(p, mem_load_i64(e) - 1, e)
            count = count + 1
        }}
    }}
    mem_store_i32(b + 12, count)
    return p
}}

"#
        );
    }

    // snapshot()
    let tick = if log {
        format!("mem_load_i64({tick_cell})")
    } else {
        "0".into()
    };
    let seq = if obs {
        format!("mem_load_i64({meta} + 8)")
    } else {
        "0".into()
    };
    let _ = write!(
        src,
        "{vis}sex fun snapshot() -> i32 {{\n    let b = dol_snap_buf()\n    let p = b + {HEADER}\n    \
         mem_store_i32(b, {MAGIC})\n    mem_store_i32(b + 4, {VERSION})\n    mem_store_i32(b + 8, {nv})\n    \
         mem_store_i32(b + 12, 0)\n    mem_store_i64(b + 16, {tick})\n    mem_store_i64(b + 24, {seq})\n"
    );
    for v in &vars {
        store_name(&mut src, "p", &v.name, VAR_FIXED);
        let _ = writeln!(src, "    mem_store_i32(p + 4, {})", v.code);
        match v.kind {
            Kind::Int => {
                let _ = writeln!(src, "    mem_store_i64(p + 8, {})", v.name);
            }
            Kind::Float => {
                let _ = writeln!(src, "    mem_store_f64(p + 8, {})", v.name);
            }
            Kind::Bool => {
                let _ = writeln!(
                    src,
                    "    if {} {{\n        mem_store_i64(p + 8, 1)\n    }} else {{\n        mem_store_i64(p + 8, 0)\n    }}",
                    v.name
                );
            }
        }
        let _ = writeln!(src, "    p = p + {}", VAR_FIXED + pad8(v.name.len() as u64));
    }
    if obs {
        src.push_str("    p = dol_snap_obligations(b, p)\n");
    }
    src.push_str("    return p - b\n}\n\n");

    // restore(len): check everything, then apply.
    let _ = write!(
        src,
        r#"{vis}sex fun restore(len: i32) -> i32 {{
    let b = dol_snap_buf()
    let seen = {seen}
    let size = len as i64
    let end = b + size
    let p = b + {HEADER}
    let k = 0
    let n = 0
    let v = 0
    let nv = 0
    let nobs = 0
    let tick = 0
    let next = 0
    let last = -1
    let e = 0
    if size < {HEADER} || size > {cap} {{
        return {INVALID_ARGUMENT}
    }}
    if mem_load_i32(b) != {MAGIC} {{
        return {INVALID_ARGUMENT}
    }}
    if mem_load_i32(b + 4) != {VERSION} {{
        return {VERSION_MISMATCH}
    }}
    nv = mem_load_i32(b + 8)
    nobs = mem_load_i32(b + 12)
    tick = mem_load_i64(b + 16)
    next = mem_load_i64(b + 24)
    if nv < 0 || nv > {nv} || nobs < 0 || nobs > {max_obs} || tick < 0 || next < 0 {{
        return {INVALID_ARGUMENT}
    }}
"#
    );
    // A world without a log has no committed tick to restore, and one
    // without obliging norms no creation order: both are bookkeeping, not
    // state, so they are not checked there. Open obligations are (`nobs`).
    let _ = write!(
        src,
        r#"    while k < {nv_slots} {{
        mem_store_u8(seen + k, 0)
        k = k + 1
    }}
    k = 0
    while k < nv {{
        if p + {VAR_FIXED} > end {{
            return {INVALID_ARGUMENT}
        }}
        n = mem_load_i32(p)
        if n < 1 {{
            return {INVALID_ARGUMENT}
        }}
        size = {VAR_FIXED} + dol_snap_pad(n)
        if p + size > end {{
            return {INVALID_ARGUMENT}
        }}
        if !dol_snap_zero_pad(p + {VAR_FIXED}, n) {{
            return {INVALID_ARGUMENT}
        }}
        v = dol_snap_var(p)
        if v < 0 {{
            return {INVALID_ARGUMENT}
        }}
        if mem_load_u8(seen + v) != 0 {{
            return {INVALID_ARGUMENT}
        }}
        mem_store_u8(seen + v, 1)
        p = p + size
        k = k + 1
    }}
"#,
        nv_slots = nv.max(1)
    );
    if obs {
        let _ = write!(
            src,
            r#"    k = 0
    while k < nobs {{
        if p + {OB_FIXED} > end {{
            return {INVALID_ARGUMENT}
        }}
        n = mem_load_i32(p)
        if n < 1 || mem_load_i32(p + 4) != 0 {{
            return {INVALID_ARGUMENT}
        }}
        size = {OB_FIXED} + dol_snap_pad(n)
        if p + size > end {{
            return {INVALID_ARGUMENT}
        }}
        if !dol_snap_zero_pad(p + {OB_FIXED}, n) {{
            return {INVALID_ARGUMENT}
        }}
        if dol_snap_norm(p) < 0 {{
            return {INVALID_ARGUMENT}
        }}
        if mem_load_i64(p + 8) < tick || mem_load_i64(p + 16) <= last || mem_load_i64(p + 16) >= next {{
            return {INVALID_ARGUMENT}
        }}
        last = mem_load_i64(p + 16)
        p = p + size
        k = k + 1
    }}
"#
        );
    }
    let _ = writeln!(
        src,
        "    if p != end {{\n        return {INVALID_ARGUMENT}\n    }}\n    dol_snap_reset()\n    p = b + {HEADER}\n    k = 0\n    while k < nv {{\n        dol_snap_set(p)\n        p = p + {VAR_FIXED} + dol_snap_pad(mem_load_i32(p))\n        k = k + 1\n    }}"
    );
    if obs {
        let _ = write!(
            src,
            r#"    let t = {table}
    let hi = mem_load_i64({meta})
    k = 0
    while k < hi {{
        e = t + k * 64
        while e < t + k * 64 + 64 {{
            mem_store_i64(e, 0)
            e = e + 8
        }}
        k = k + 1
    }}
    k = 0
    while k < nobs {{
        e = t + k * 64
        mem_store_i64(e, dol_snap_norm(p) + 1)
        n = 1
        while n < 8 {{
            mem_store_i64(e + n * 8, mem_load_i64(p + n * 8))
            n = n + 1
        }}
        p = p + {OB_FIXED} + dol_snap_pad(mem_load_i32(p))
        k = k + 1
    }}
    mem_store_i64({meta}, nobs)
    mem_store_i64({meta} + 8, next)
"#
        );
    }
    if log {
        let _ = write!(
            src,
            "    e = dol_vcil_base()\n    mem_store_i32(e + 8, 0)\n    mem_store_i32(e + 12, 0)\n    mem_store_i64({tick_cell}, tick)\n"
        );
    }
    // A restore cancels any replay, as in the Rust runtime, and clears the
    // queue of host action calls and the one-command-per-tick guard
    // (RFC 0010 §3.5).
    if replay {
        src.push_str("    dol_cmd_restored()\n");
    }
    src.push_str("    restored()\n    return 0\n}\n");

    let generated = crate::parse_file_all(&src).map_err(|e| {
        err(format!(
            "internal: snapshot code does not parse: {e}\n{src}"
        ))
    })?;
    for mut d in generated {
        if let Declaration::Function(f) = &mut d {
            if f.name == "dol_snap_reset" {
                for (s, v) in f.body.iter_mut().zip(&vars) {
                    match (s, &v.init) {
                        // An integer initializer of a float variable: the
                        // global's initializer converts it the same way.
                        (Stmt::Assign { value, .. }, Some(Expr::Literal(Literal::Int(i))))
                            if v.kind == Kind::Float =>
                        {
                            *value = Expr::Literal(Literal::Float(*i as f64))
                        }
                        (Stmt::Assign { value, .. }, Some(init)) => *value = init.clone(),
                        (Stmt::Assign { .. }, None) => {}
                        _ => return Err(err("internal: snapshot reset shape")),
                    }
                }
            }
        }
        decls.push(d);
    }
    Ok(Desugared { extra_pages: pages })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_little_endian_and_zero_padded() {
        assert_eq!(words("COUNT"), vec![i64::from_le_bytes(*b"COUNT\0\0\0")]);
        assert_eq!(words("ABCDEFGHI").len(), 2);
        assert_eq!(lit(i64::MIN), "(0 - 9223372036854775807 - 1)");
        assert_eq!(lit(-3), "(0 - 3)");
    }

    #[test]
    fn magic_spells_dols() {
        assert_eq!(MAGIC.to_le_bytes(), *b"DOLS");
    }
}
