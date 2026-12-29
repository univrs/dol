//! Executable rules (roadmap L3, RFC 0007).
//!
//! A `rule` with `holds { … }` checks compiles to an export
//! `dol_rule.<name>() -> i32` that returns 1 while every check holds and 0
//! otherwise. A world that calls the built-in `check_rules(tick)` in its
//! commit loop gets a compiler-written prelude, itself DOL:
//!
//! - `check_rules(tick)` appends a `none` input record for `tick` to the
//!   world's VCIL v3 log, then calls `host_rule_check(i)` for each rule
//!   (index = position among the `dol_rule.` exports in byte order of their
//!   names) and logs a `0x8001 rule_violation` with subject `i` when it
//!   returns 0. On a failed check the VM logs `0x8002` itself.
//! - `input_log_ptr`, `input_log_len` and `vcil_record_event` export that
//!   log, with the field rules of the runtime's `InputLog::push_event`.
//!
//! The desugaring happens on the AST, so both emitters compile the result
//! like any other DOL code.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::{BinaryOp, Declaration, Expr, FunctionDecl, Purity, Stmt, Visibility};
use crate::bitops::BitIntrinsic;
use crate::wasm::compiler::FloatIntrinsic;
use crate::wasm::WasmError;

/// Records the generated log holds before `dropped` starts counting.
pub const RULE_LOG_RECORDS: u32 = 16_384;
/// Memory pages a world that calls `check_rules` gets at least (1 MiB:
/// the 512 KiB log plus string data and heap).
pub const RULE_LOG_PAGES: u32 = 16;

/// Events (bit-15 kinds) one tick may record (RFC 0010 §5).
pub const EVENTS_PER_TICK: u32 = 1_024;
/// Sound notes (`0x8103`) one tick may record (RFC 0010 §5).
pub const SOUND_NOTES_PER_TICK: u32 = 64;
/// Envelope and voice definitions (`0x8101`, `0x8102`) one tick may record.
pub const SOUND_DEFS_PER_TICK: u32 = 32;
/// Ticks one `frame()` may run (RFC 0003 §3.5 default).
pub const MAX_CATCH_UP: u32 = 4;

// RFC 0010 §3.3: a host that drains after every call never finds the log
// full, because one frame writes at most this many records.
const _: () = assert!(MAX_CATCH_UP * (1 + EVENTS_PER_TICK) <= RULE_LOG_RECORDS);

/// Names the prelude defines; a world that calls `check_rules` may not.
const PRELUDE_NAMES: [&str; 10] = [
    "check_rules",
    "begin_tick",
    "input_log_ptr",
    "input_log_len",
    "input_log_drain",
    "vcil_record_event",
    "world_tick_us",
    "dol_vcil_base",
    "dol_vcil_push",
    "dol_vcil_room",
];

/// Records a replay segment holds at most (RFC 0010 §3.4).
pub const REPLAY_RECORDS: u64 = 1 << 16;
/// Bytes of scratch a world that replays gets at least: one segment's log.
pub const REPLAY_BYTES: u64 = 48 + 32 * REPLAY_RECORDS;
/// Commands the out-of-tick action queue holds (RFC 0010 §3.5).
pub const COMMAND_QUEUE: u64 = 64;
/// The first command code of the action range (`0xFF00`).
pub const ACTION_CODES: u64 = 0xFF00;

/// Names a world that calls `tick_command` may not define: the replay
/// prelude's (RFC 0010 §3.5). Other worlds keep their own `world_tick`.
const REPLAY_NAMES: [&str; 9] = [
    "tick_command",
    "command_subject",
    "command_arg",
    "set_replay",
    "world_tick",
    "dol_cmd",
    "dol_cmd_queue",
    "dol_replay_cancel",
    "dol_cmd_restored",
];

/// What [`desugar`] added.
#[derive(Debug, Default)]
pub(crate) struct Desugared {
    /// Internal function name → export name (`dol_rule.<rule>`).
    pub exports: HashMap<String, String>,
    /// Whether the `check_rules` prelude (and its log) was added.
    pub prelude: bool,
    /// Whether the world calls `tick_command`, so it replays (RFC 0010 §3.5).
    pub replay: bool,
    /// 64 KiB pages the replay scratch buffer needs (0 when the snapshot
    /// desugaring provides the buffer).
    pub extra_pages: u32,
    /// Warnings for the compiler's report.
    pub warnings: Vec<String>,
}

/// Adds a function for each checked rule and, when `check_rules` is
/// called, the prelude. Checks that could trap, loop or write are errors.
pub(crate) fn desugar(decls: &mut Vec<Declaration>) -> Result<Desugared, WasmError> {
    let mut out = Desugared::default();
    let calls = |name: &str| {
        decls.iter().any(|d| match d {
            Declaration::Function(f) => f.body.iter().any(|s| stmt_calls(s, name)),
            _ => false,
        })
    };
    let calls_check_rules = calls("check_rules");
    // `begin_tick(tick)` (RFC 0008 §5) writes the tick's input record before
    // its actions; the deontic desugaring requires it when there are norms.
    // `tick_command` (RFC 0010 §3.5): the tick's command goes through the
    // log, so the world replays; the prelude then needs `begin_tick`.
    let replay = calls("tick_command");
    if replay && !calls_check_rules {
        return Err(WasmError::new(
            "a world that calls `tick_command(tick, …)` also calls `check_rules(tick)` at the end of the tick",
        ));
    }
    let calls_begin_tick = calls("begin_tick") || replay;
    if calls("begin_tick") && !calls_check_rules {
        return Err(WasmError::new(
            "a world that calls `begin_tick(tick)` also calls `check_rules(tick)` after the tick's actions",
        ));
    }

    // Checked rules, by export name (BTreeMap: byte order = rule index).
    let mut rules: BTreeMap<String, Vec<Expr>> = BTreeMap::new();
    for d in decls.iter() {
        if let Declaration::Constraint(rule) = d {
            if rule.checks.is_empty() {
                continue;
            }
            let export = format!("dol_rule.{}", rule.name);
            if rules.insert(export, rule.checks.clone()).is_some() {
                return Err(WasmError::new(format!(
                    "rule `{}` is declared twice with checks",
                    rule.name
                )));
            }
        }
    }
    if rules.is_empty() && !calls_check_rules {
        return Ok(out);
    }
    if !calls_check_rules {
        let names: Vec<&str> = rules.keys().map(|k| &k["dol_rule.".len()..]).collect();
        out.warnings.push(format!(
            "rules with `holds` checks ({}) never run: nothing calls `check_rules(tick)`",
            names.join(", ")
        ));
    }

    let funcs: HashMap<&str, &FunctionDecl> = decls
        .iter()
        .filter_map(|d| match d {
            Declaration::Function(f) => Some((f.name.as_str(), f.as_ref())),
            _ => None,
        })
        .collect();
    for (export, checks) in &rules {
        let rule = &export["dol_rule.".len()..];
        let mut ok = HashSet::new();
        for check in checks {
            check_expr(check, &funcs, &mut ok, &mut Vec::new(), &HashSet::new())
                .map_err(|why| WasmError::new(format!("rule `{rule}`: {why}")))?;
        }
    }

    let any_pub = decls
        .iter()
        .any(|d| matches!(d, Declaration::Function(f) if f.visibility == Visibility::Public));
    let vis = if any_pub { "pub " } else { "" };

    if calls_check_rules {
        if let Some(name) = PRELUDE_NAMES.iter().find(|n| funcs.contains_key(**n)) {
            return Err(WasmError::new(format!(
                "`{name}` is defined by the compiler for worlds that call `check_rules`"
            )));
        }
    }
    let snapshots = funcs.contains_key(crate::wasm::snapshot::HOOK);
    if replay {
        let own = ["scratch_ptr", "dol_snap_buf"];
        let reserved = REPLAY_NAMES.iter().chain(own.iter().filter(|_| !snapshots));
        if let Some(name) = reserved.into_iter().find(|n| funcs.contains_key(**n)) {
            return Err(WasmError::new(format!(
                "`{name}` is defined by the compiler for worlds that call `tick_command` (RFC 0010 §3.5); remove it"
            )));
        }
    }

    // One function per checked rule: `if <c1 && c2 …> { return 1 } return 0`.
    let mut src = String::new();
    for i in 0..rules.len() {
        src.push_str(&format!(
            "{vis}fun dol_rule_{i}() -> i32 {{\n    if true {{\n        return 1\n    }}\n    return 0\n}}\n\n"
        ));
    }
    let tick_us = world_tick_us(decls)?;
    if tick_us.is_none() && records_sound(decls) {
        return Err(WasmError::new(
            "this world records sound (`vcil_record_event` with a kind in 0x8101..0x81FF) but \
             does not declare `const WORLD_TICK_US: i64 = …`, its tick length in microseconds \
             (RFC 0010)",
        ));
    }
    if tick_us.is_some() && !calls_check_rules {
        out.warnings.push(
            "`WORLD_TICK_US` has no effect: only a world that calls `check_rules(tick)` has a log \
             to record sound in (RFC 0010)"
                .to_string(),
        );
    }
    if calls_check_rules {
        out.prelude = true;
        let scan = funcs.contains_key("dol_ob_scan");
        src.push_str(&prelude(
            vis,
            rules.len(),
            !funcs_has_import(decls),
            calls_begin_tick,
            scan,
            tick_us,
            replay,
        ));
        if replay {
            out.replay = true;
            if !snapshots {
                out.extra_pages = REPLAY_BYTES.div_ceil(65_536) as u32;
            }
            src.push_str(&replay_prelude(
                vis,
                !snapshots,
                !funcs.contains_key("dol_run_action"),
            ));
        }
    }
    let generated = crate::parse_file_all(&src)
        .map_err(|e| WasmError::new(format!("internal: rule prelude does not parse: {e}")))?;
    for (i, mut d) in generated.into_iter().enumerate() {
        if let Declaration::Function(f) = &mut d {
            if let Some((export, checks)) = (i < rules.len()).then(|| rules.iter().nth(i)).flatten()
            {
                let cond = checks
                    .iter()
                    .cloned()
                    .reduce(|l, r| Expr::Binary {
                        left: Box::new(l),
                        op: BinaryOp::And,
                        right: Box::new(r),
                    })
                    .expect("a checked rule has a check");
                match f.body.first_mut() {
                    Some(Stmt::Expr(Expr::If { condition, .. })) => **condition = cond,
                    _ => return Err(WasmError::new("internal: rule template shape")),
                }
                out.exports.insert(f.name.clone(), export.clone());
            }
        }
        decls.push(d);
    }
    Ok(out)
}

/// The world's declared tick length, `const WORLD_TICK_US: i64 = N`, with
/// N in 1 … 1,000,000 (RFC 0010 §4).
fn world_tick_us(decls: &[Declaration]) -> Result<Option<i64>, WasmError> {
    for d in decls {
        if let Declaration::Const(c) = d {
            if c.name != "WORLD_TICK_US" {
                continue;
            }
            return match &c.value {
                Expr::Literal(crate::ast::Literal::Int(n)) if (1..=1_000_000).contains(n) => {
                    Ok(Some(*n))
                }
                _ => Err(WasmError::new(
                    "`WORLD_TICK_US` must be an integer literal from 1 to 1,000,000 \
                     (microseconds per tick, RFC 0010)",
                )),
            };
        }
    }
    Ok(None)
}

/// Whether a function calls `vcil_record_event` with a literal sound kind.
fn records_sound(decls: &[Declaration]) -> bool {
    let sound = |callee: &str, args: &[Expr]| {
        callee == "vcil_record_event"
            && matches!(args.first(), Some(Expr::Literal(crate::ast::Literal::Int(k))) if (0x8101..=0x81FF).contains(k))
    };
    decls.iter().any(|d| match d {
        Declaration::Function(f) => f.body.iter().any(|s| stmt_has_call(s, &sound)),
        _ => false,
    })
}

/// The replay prelude (RFC 0010 §3.5): `tick_command` and the command it
/// applied, the out-of-tick action queue, `world_tick` and `set_replay`.
/// `own_scratch`: the world has no snapshot buffer, so the scratch buffer
/// is defined here; `stub`: no actions, so no action runs from a command.
///
/// The applied command lives in `dol_cmd` (code, subject, three args, as
/// i64); the queue in `dol_cmd_q` (head, count, then 64 commands of five
/// i64); the replay state in `dol_replay` (next record, record count): the
/// input records of the decoded segment, compacted to the front of the
/// scratch buffer after its 48-byte header.
fn replay_prelude(vis: &str, own_scratch: bool, stub: bool) -> String {
    let q = COMMAND_QUEUE;
    let qbytes = 16 + 40 * q;
    let first_action = ACTION_CODES;
    let last_world = ACTION_CODES - 1;
    let cap = REPLAY_BYTES;
    let mut src = String::new();
    if own_scratch {
        src.push_str(&format!(
            "fun dol_snap_buf() -> i64 {{\n    return mem_static(\"dol_snap_buf\", {cap}, 8)\n}}\n\n\
             {vis}fun scratch_ptr(len: i32) -> i32 {{\n    if len < 0 || len > {cap} {{\n        return 0\n    }}\n    return dol_snap_buf()\n}}\n\n"
        ));
    }
    if stub {
        // An empty body would read as a host import: `return` instead.
        src.push_str(
            "sex fun dol_run_action(code: i64, subject: i64, a0: i64, a1: i64, a2: i64) {\n    return\n}\n\n",
        );
    }
    src.push_str(&format!(
        r#"fun dol_cmd() -> i64 {{
    return mem_static("dol_cmd", 40, 8)
}}

sex fun dol_cmd_set(code: i64, subject: i64, a0: i64, a1: i64, a2: i64) {{
    let c = dol_cmd()
    mem_store_i64(c, code)
    mem_store_i64(c + 8, subject)
    mem_store_i64(c + 16, a0)
    mem_store_i64(c + 24, a1)
    mem_store_i64(c + 32, a2)
}}

{vis}fun command_subject() -> i64 {{
    return mem_load_i64(dol_cmd() + 8)
}}

{vis}fun command_arg(i: i64) -> i64 {{
    if i < 0 || i > 2 {{
        return 0
    }}
    return mem_load_i64(dol_cmd() + 16 + i * 8)
}}

sex fun dol_cmd_queue(code: i64, subject: i64, a0: i64, a1: i64, a2: i64) -> i32 {{
    if subject < 0 || subject > 4294967295 {{
        return -2
    }}
    if a0 < -2147483648 || a0 > 2147483647 || a1 < -2147483648 || a1 > 2147483647 || a2 < -2147483648 || a2 > 2147483647 {{
        return -2
    }}
    let q = mem_static("dol_cmd_q", {qbytes}, 8)
    let n = mem_load_i64(q + 8)
    if n >= {q} {{
        return -4
    }}
    let e = q + 16 + ((mem_load_i64(q) + n) % {q}) * 40
    mem_store_i64(e, code)
    mem_store_i64(e + 8, subject)
    mem_store_i64(e + 16, a0)
    mem_store_i64(e + 24, a1)
    mem_store_i64(e + 32, a2)
    mem_store_i64(q + 8, n + 1)
    return 2
}}

sex fun dol_replay_cancel() {{
    let r = mem_static("dol_replay", 16, 8)
    mem_store_i64(r, 0)
    mem_store_i64(r + 8, 0)
}}

// After a restore the world is at tick T exactly: no replay, no queued host
// calls (they are not committed state), and no command taken for any tick.
sex fun dol_cmd_restored() {{
    dol_replay_cancel()
    let q = mem_static("dol_cmd_q", {qbytes}, 8)
    mem_store_i64(q, 0)
    mem_store_i64(q + 8, 0)
    mem_store_i64(mem_static("dol_cmd_tick", 8, 8), 0)
    mem_store_i64(mem_static("dol_in_tick", 8, 8), 0)
}}

{vis}sex fun tick_command(tick: i64, code: i32, subject: i32, a0: i32, a1: i32, a2: i32) -> i32 {{
    let c = code as i64
    let s = subject as i64
    let done = mem_static("dol_cmd_tick", 8, 8)
    if c < 0 || c > {last_world} || s < 0 || mem_load_i64(done) == tick + 1 {{
        return -2
    }}
    mem_store_i64(done, tick + 1)
    mem_store_i64(mem_static("dol_vcil_tick", 8, 8), tick)
    let r = mem_static("dol_replay", 16, 8)
    let pos = mem_load_i64(r)
    if pos < mem_load_i64(r + 8) {{
        let rec = dol_snap_buf() + 48 + pos * 32
        if mem_load_i64(rec) == tick {{
            mem_store_i64(r, pos + 1)
            let word = mem_load_i32(rec + 8)
            let kind = bit_and(word, 65535)
            if kind == 0 {{
                dol_cmd_set(0, 0, 0, 0, 0)
                if tick != 0 {{
                    dol_vcil_push(tick, 0, 0, 0, 0, 0, 0)
                }}
                return 0
            }}
            let aux = bit_and(shr_u(word, 16), 65535)
            let rs = bit_and(mem_load_i32(rec + 12), 4294967295)
            let v0 = mem_load_i32(rec + 20)
            let v1 = mem_load_i32(rec + 24)
            let v2 = mem_load_i32(rec + 28)
            dol_cmd_set(aux, rs, v0, v1, v2)
            dol_vcil_push(tick, 4, aux, rs, v0, v1, v2)
            if aux >= {first_action} {{
                dol_run_action(aux, rs, v0, v1, v2)
                return -1
            }}
            return aux as i32
        }}
        dol_replay_cancel()
    }}
    let q = mem_static("dol_cmd_q", {qbytes}, 8)
    let n = mem_load_i64(q + 8)
    if n > 0 {{
        let head = mem_load_i64(q)
        let e = q + 16 + head * 40
        let qc = mem_load_i64(e)
        let qs = mem_load_i64(e + 8)
        let q0 = mem_load_i64(e + 16)
        let q1 = mem_load_i64(e + 24)
        let q2 = mem_load_i64(e + 32)
        mem_store_i64(q, (head + 1) % {q})
        mem_store_i64(q + 8, n - 1)
        dol_cmd_set(qc, qs, q0, q1, q2)
        dol_vcil_push(tick, 4, qc, qs, q0, q1, q2)
        dol_run_action(qc, qs, q0, q1, q2)
        return -1
    }}
    if c == 0 {{
        dol_cmd_set(0, 0, 0, 0, 0)
        if tick != 0 {{
            dol_vcil_push(tick, 0, 0, 0, 0, 0, 0)
        }}
        return 0
    }}
    dol_cmd_set(c, s, a0 as i64, a1 as i64, a2 as i64)
    dol_vcil_push(tick, 4, c, s, a0 as i64, a1 as i64, a2 as i64)
    return code
}}

{vis}fun world_tick() -> i64 {{
    return mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
}}

{vis}sex fun set_replay(len: i32) -> i32 {{
    let b = dol_snap_buf()
    let n = len as i64
    if n < 48 || n > {cap} {{
        return -2
    }}
    if mem_load_i32(b) != 1279869782 || mem_load_i32(b + 4) != 2097155 || mem_load_i32(b + 12) != 0 {{
        return -2
    }}
    let count = bit_and(mem_load_i32(b + 8), 4294967295)
    if n != 48 + count * 32 {{
        return -2
    }}
    let want = world_tick() + 1
    let out = 0
    let i = 0
    while i < count {{
        let rec = b + 48 + i * 32
        let kind = bit_and(mem_load_i32(rec + 8), 65535)
        if mem_load_i32(rec + 16) != 0 {{
            return -2
        }}
        if bit_and(kind, 32768) == 0 {{
            if kind != 0 && kind != 4 {{
                return -2
            }}
            let t = mem_load_i64(rec)
            if t >= want {{
                if t != want {{
                    return -2
                }}
                let dst = b + 48 + out * 32
                mem_store_i64(dst, mem_load_i64(rec))
                mem_store_i64(dst + 8, mem_load_i64(rec + 8))
                mem_store_i64(dst + 16, mem_load_i64(rec + 16))
                mem_store_i64(dst + 24, mem_load_i64(rec + 24))
                out = out + 1
                want = want + 1
            }}
        }}
        i = i + 1
    }}
    let r = mem_static("dol_replay", 16, 8)
    mem_store_i64(r, 0)
    mem_store_i64(r + 8, out)
    return 0
}}

"#
    ));
    src
}

/// Whether the file already declares `host_rule_check`.
fn funcs_has_import(decls: &[Declaration]) -> bool {
    decls
        .iter()
        .any(|d| matches!(d, Declaration::Function(f) if f.name == "host_rule_check"))
}

/// The `check_rules` prelude for `n` rules. Log layout: VCIL v3, header
/// 48 bytes, 32-byte records; `dol_vcil_tick` holds the tick of the last
/// input record (events before the first have tick 0).
///
/// With `begin_tick`, the world writes each tick's input record when the
/// tick starts and `check_rules` writes it only if `begin_tick` did not;
/// `scan` makes `check_rules` find missed obligations (RFC 0008 §5) before
/// it runs the rule checks, so the checks see the sanctions' effects.
fn prelude(
    vis: &str,
    n: usize,
    import: bool,
    begin_tick: bool,
    scan: bool,
    tick_us: Option<i64>,
    replay: bool,
) -> String {
    let bytes = 48 + 32 * RULE_LOG_RECORDS;
    let cap = RULE_LOG_RECORDS;
    let (events, notes, defs) = (EVENTS_PER_TICK, SOUND_NOTES_PER_TICK, SOUND_DEFS_PER_TICK);
    // Sound (RFC 0010 §4) needs the tick length: without `WORLD_TICK_US`
    // every sound kind is INVALID_ARGUMENT.
    let sound = match tick_us {
        Some(us) => format!(
            r#"{vis}fun world_tick_us() -> i32 {{
    return {us}
}}

fun dol_vcil_sound(kind: i32, aux: i32, subject: i32, v0: i32, v1: i32, v2: i32) -> i32 {{
    if subject < 0 || subject > 255 {{
        return -2
    }}
    if kind == 33025 {{
        if aux < 0 || aux > 1000 || v0 < 0 || v1 < 0 || v2 < 0 {{
            return -2
        }}
        return dol_vcil_room(16, {defs})
    }}
    if kind == 33026 {{
        if aux != 0 || v0 < 0 || v0 > 4 || v1 < 0 || v1 > 255 || v2 != 0 {{
            return -2
        }}
        return dol_vcil_room(16, {defs})
    }}
    if kind == 33027 {{
        if aux < 0 || aux > 1000 || v0 < 1 || v1 < 0 || v1 > {us} || v2 < 1 {{
            return -2
        }}
        return dol_vcil_room(12, {notes})
    }}
    return -2
}}
"#
        ),
        None => "fun dol_vcil_sound(kind: i32, aux: i32, subject: i32, v0: i32, v1: i32, v2: i32) -> i32 {\n    return -2\n}\n".to_string(),
    };
    let mut checks = String::new();
    for i in 0..n {
        checks.push_str(&format!(
            "    if host_rule_check({i}) == 0 {{\n        dol_vcil_push(tick, 32769, 0, {i}, 0, 0, 0)\n    }}\n"
        ));
    }
    let import = if import {
        "sex fun host_rule_check(rule_index: i32) -> i32\n\n"
    } else {
        ""
    };
    let tick_start = if begin_tick {
        let scan = if scan { "    dol_ob_scan(tick)\n" } else { "" };
        // A world that replays starts every tick through `tick_command`, so
        // replay consumes the tick's record (RFC 0010 §3.5).
        // In a world that replays, the tick's record is written by its first
        // `tick_command`, or by `check_rules` if the tick issued none.
        let start = if replay {
            "    mem_store_i64(mem_static(\"dol_vcil_tick\", 8, 8), tick)\n    mem_store_i64(mem_static(\"dol_in_tick\", 8, 8), 1)\n".to_string()
        } else {
            "    mem_store_i64(mem_static(\"dol_vcil_tick\", 8, 8), tick)\n    if tick != 0 {\n        dol_vcil_push(tick, 0, 0, 0, 0, 0, 0)\n    }\n".to_string()
        };
        let leave = if replay {
            "    mem_store_i64(mem_static(\"dol_in_tick\", 8, 8), 0)\n"
        } else {
            ""
        };
        let record = if replay {
            "    if mem_load_i64(mem_static(\"dol_cmd_tick\", 8, 8)) != tick + 1 {\n        let r = tick_command(tick, 0, 0, 0, 0, 0)\n    }\n"
        } else {
            ""
        };
        format!(
            r#"sex fun begin_tick(tick: i64) {{
{start}}}

sex fun check_rules(tick: i64) {{
    if mem_load_i64(mem_static("dol_vcil_tick", 8, 8)) != tick {{
        begin_tick(tick)
    }}
{record}{scan}{checks}{leave}}}
"#
        )
    } else {
        format!(
            r#"sex fun check_rules(tick: i64) {{
    mem_store_i64(mem_static("dol_vcil_tick", 8, 8), tick)
    if tick != 0 {{
        dol_vcil_push(tick, 0, 0, 0, 0, 0, 0)
    }}
{checks}}}
"#
        )
    };
    format!(
        r#"{import}fun dol_vcil_base() -> i64 {{
    let log = mem_static("dol_vcil_log", {bytes}, 8)
    if mem_load_i32(log) == 0 {{
        mem_store_i32(log, 1279869782)
        mem_store_i32(log + 4, 2097155)
    }}
    return log
}}

// Per-tick counters (RFC 0010 §5): the tick they count, then events at
// +8, notes at +12 and definitions at +16. 0 if `slot` is below `limit`
// (and counts one), else RESOURCE_LIMIT (-4).
fun dol_vcil_room(slot: i64, limit: i64) -> i32 {{
    let c = mem_static("dol_vcil_caps", 24, 8)
    let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
    if mem_load_i64(c) != tick {{
        mem_store_i64(c, tick)
        mem_store_i32(c + 8, 0)
        mem_store_i32(c + 12, 0)
        mem_store_i32(c + 16, 0)
    }}
    let used = mem_load_i32(c + slot)
    if used >= limit {{
        return -4
    }}
    mem_store_i32(c + slot, used + 1)
    return 0
}}

fun dol_vcil_push(tick: i64, kind: i64, aux: i64, subject: i64, v0: i64, v1: i64, v2: i64) -> i64 {{
    let log = dol_vcil_base()
    let count = mem_load_i32(log + 8)
    if kind != 0 && count < {cap} {{
        if dol_vcil_room(8, {events}) != 0 {{
            return -4
        }}
    }}
    if count >= {cap} {{
        let dropped = mem_load_i32(log + 12)
        if dropped != -1 {{
            mem_store_i32(log + 12, dropped + 1)
        }}
        return -3
    }}
    let rec = log + 48 + count * 32
    mem_store_i64(rec, tick)
    mem_store_i32(rec + 8, kind + aux * 65536)
    mem_store_i32(rec + 12, subject)
    mem_store_i32(rec + 16, 0)
    mem_store_i32(rec + 20, v0)
    mem_store_i32(rec + 24, v1)
    mem_store_i32(rec + 28, v2)
    mem_store_i32(log + 8, count + 1)
    return 0
}}

{tick_start}
{vis}fun input_log_ptr() -> i32 {{
    return dol_vcil_base()
}}

{vis}fun input_log_len() -> i32 {{
    let log = dol_vcil_base()
    return 48 + mem_load_i32(log + 8) * 32
}}

{vis}sex fun input_log_drain(count: i32) -> i32 {{
    let log = dol_vcil_base()
    let n = mem_load_i32(log + 8)
    let k = count as i64
    if k < 0 || k > n {{
        return -2
    }}
    let words = (n - k) * 4
    let src = log + 48 + k * 32
    let dst = log + 48
    let i = 0
    while i < words {{
        mem_store_i64(dst + i * 8, mem_load_i64(src + i * 8))
        i = i + 1
    }}
    mem_store_i32(log + 8, n - k)
    return 0
}}

{sound}
{vis}sex fun vcil_record_event(kind: i32, aux: i32, subject: i32, v0: i32, v1: i32, v2: i32) -> i32 {{
    if kind >= 33024 && kind <= 33279 {{
        let ok = dol_vcil_sound(kind, aux, subject, v0, v1, v2)
        if ok != 0 {{
            return ok
        }}
        let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
        return dol_vcil_push(tick, kind, aux, subject, v0, v1, v2) as i32
    }}
    if kind < 32769 || kind > 32773 {{
        return -2
    }}
    if kind == 32770 {{
        if aux < 1 || aux > 3 {{
            return -2
        }}
    }} else {{
        if kind == 32771 {{
            if aux < 0 || aux > 65535 {{
                return -2
            }}
        }} else {{
            if aux != 0 {{
                return -2
            }}
        }}
    }}
    if kind != 32773 {{
        if v0 != 0 || v1 != 0 || v2 != 0 {{
            return -2
        }}
    }}
    let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
    return dol_vcil_push(tick, kind, aux, subject, v0, v1, v2)
}}
"#
    )
}

/// Whether a statement calls `name` anywhere.
pub(super) fn stmt_calls(s: &Stmt, name: &str) -> bool {
    stmt_has_call(s, &|callee, _| callee == name)
}

/// Whether a statement holds a call `f(args)` for which `pred(f, args)`.
fn stmt_has_call(s: &Stmt, pred: &dyn Fn(&str, &[Expr]) -> bool) -> bool {
    let e = |x: &Expr| expr_has_call(x, pred);
    match s {
        Stmt::Let { value, .. } => e(value),
        Stmt::Assign { target, value } => e(target) || e(value),
        Stmt::For { iterable, body, .. } => {
            e(iterable) || body.iter().any(|s| stmt_has_call(s, pred))
        }
        Stmt::While { condition, body } => {
            e(condition) || body.iter().any(|s| stmt_has_call(s, pred))
        }
        Stmt::Loop { body } => body.iter().any(|s| stmt_has_call(s, pred)),
        Stmt::Return(Some(x)) | Stmt::Expr(x) => e(x),
        _ => false,
    }
}

fn expr_has_call(e: &Expr, pred: &dyn Fn(&str, &[Expr]) -> bool) -> bool {
    let rec = |x: &Expr| expr_has_call(x, pred);
    match e {
        Expr::Call { callee, args } => {
            matches!(callee.as_ref(), Expr::Identifier(n) if pred(n, args))
                || rec(callee)
                || args.iter().any(rec)
        }
        Expr::Binary { left, right, .. } => rec(left) || rec(right),
        Expr::Unary { operand, .. } => rec(operand),
        Expr::Member { object, .. } => rec(object),
        Expr::Cast { expr, .. } => rec(expr),
        Expr::If {
            condition,
            then_branch,
            else_branch,
        } => rec(condition) || rec(then_branch) || else_branch.as_ref().is_some_and(|e| rec(e)),
        Expr::Block(b) | Expr::SexBlock(b) => {
            b.statements.iter().any(|s| stmt_has_call(s, pred))
                || b.final_expr.as_ref().is_some_and(|e| rec(e))
        }
        Expr::Match { scrutinee, arms } => {
            rec(scrutinee)
                || arms
                    .iter()
                    .any(|a| rec(&a.body) || a.guard.as_ref().is_some_and(|g| rec(g)))
        }
        Expr::List(xs) | Expr::Tuple(xs) => xs.iter().any(rec),
        _ => false,
    }
}

/// Map methods a check may call: they read and cannot trap.
const MAP_READS: [&str; 3] = ["contains_key", "get_or", "len"];

/// RFC 0007 §4: a check is a read-only expression that runs in bounded
/// time and cannot trap. `ok` caches functions already accepted; `stack`
/// detects recursion; `locals` are the names a function body may assign.
pub(super) fn check_expr(
    e: &Expr,
    funcs: &HashMap<&str, &FunctionDecl>,
    ok: &mut HashSet<String>,
    stack: &mut Vec<String>,
    locals: &HashSet<String>,
) -> Result<(), String> {
    let sub = |e: &Expr, ok: &mut HashSet<String>, stack: &mut Vec<String>| {
        check_expr(e, funcs, ok, stack, locals)
    };
    match e {
        Expr::Literal(_) | Expr::Identifier(_) => Ok(()),
        Expr::Binary { left, op, right } => {
            if matches!(op, BinaryOp::Div | BinaryOp::Mod)
                && !matches!(right.as_ref(), Expr::Literal(crate::ast::Literal::Int(n)) if *n != 0)
            {
                return Err(
                    "a check may divide only by a nonzero integer constant (division by zero would trap)"
                        .into(),
                );
            }
            sub(left, ok, stack)?;
            sub(right, ok, stack)
        }
        Expr::Unary { operand, .. } => sub(operand, ok, stack),
        Expr::Cast { expr, .. } => sub(expr, ok, stack),
        Expr::Member { object, .. } => sub(object, ok, stack),
        Expr::If {
            condition,
            then_branch,
            else_branch,
        } => {
            sub(condition, ok, stack)?;
            sub(then_branch, ok, stack)?;
            match else_branch {
                Some(e) => sub(e, ok, stack),
                None => Ok(()),
            }
        }
        Expr::Match { scrutinee, arms } => {
            sub(scrutinee, ok, stack)?;
            for a in arms {
                if let Some(g) = &a.guard {
                    sub(g, ok, stack)?;
                }
                sub(&a.body, ok, stack)?;
            }
            Ok(())
        }
        Expr::Block(b) => {
            let mut inner = locals.clone();
            for s in &b.statements {
                check_stmt(s, funcs, ok, stack, &mut inner)?;
            }
            match &b.final_expr {
                Some(e) => check_expr(e, funcs, ok, stack, &inner),
                None => Ok(()),
            }
        }
        Expr::Call { callee, args } => {
            for a in args {
                sub(a, ok, stack)?;
            }
            match callee.as_ref() {
                Expr::Member { object, field } if MAP_READS.contains(&field.as_str()) => {
                    sub(object, ok, stack)
                }
                Expr::Identifier(name)
                    if BitIntrinsic::from_name(name).is_some()
                        || FloatIntrinsic::from_name(name).is_some() =>
                {
                    Ok(())
                }
                // `M.get_or(k, d)` lexes as one qualified name.
                Expr::Identifier(name)
                    if name
                        .rsplit_once('.')
                        .is_some_and(|(_, m)| MAP_READS.contains(&m)) =>
                {
                    Ok(())
                }
                Expr::Identifier(name) => check_call(name, funcs, ok, stack),
                _ => Err("a check may call only pure functions and map reads (call)".into()),
            }
        }
        _ => Err("this expression is not allowed in a check".into()),
    }
}

/// A function a check calls must be a pure DOL function with a body, no
/// loops, no recursion, and a body that is itself a valid check.
fn check_call(
    name: &str,
    funcs: &HashMap<&str, &FunctionDecl>,
    ok: &mut HashSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), String> {
    if ok.contains(name) {
        return Ok(());
    }
    let Some(f) = funcs.get(name) else {
        return Err(format!(
            "a check may call only pure DOL functions; `{name}` is not one (call)"
        ));
    };
    if f.purity == Purity::Sex {
        return Err(format!(
            "a check may not call `sex fun {name}`: checks must not change world state (call)"
        ));
    }
    if stack.iter().any(|s| s == name) {
        return Err(format!(
            "a check may not call the recursive function `{name}` (call)"
        ));
    }
    stack.push(name.to_string());
    let mut locals: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
    for s in &f.body {
        check_stmt(s, funcs, ok, stack, &mut locals)
            .map_err(|why| format!("via `{name}`: {why}"))?;
    }
    stack.pop();
    ok.insert(name.to_string());
    Ok(())
}

fn check_stmt(
    s: &Stmt,
    funcs: &HashMap<&str, &FunctionDecl>,
    ok: &mut HashSet<String>,
    stack: &mut Vec<String>,
    locals: &mut HashSet<String>,
) -> Result<(), String> {
    match s {
        Stmt::Let { name, value, .. } => {
            check_expr(value, funcs, ok, stack, locals)?;
            locals.insert(name.clone());
            Ok(())
        }
        Stmt::Assign { target, value } => match target {
            Expr::Identifier(n) if locals.contains(n) => {
                check_expr(value, funcs, ok, stack, locals)
            }
            _ => Err("a check may assign only its own local variables".into()),
        },
        Stmt::For { .. } | Stmt::While { .. } | Stmt::Loop { .. } => {
            Err("a check may not loop: it must run in bounded time".into())
        }
        Stmt::Return(Some(e)) | Stmt::Expr(e) => check_expr(e, funcs, ok, stack, locals),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => Ok(()),
    }
}
