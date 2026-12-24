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

/// Names the prelude defines; a world that calls `check_rules` may not.
const PRELUDE_NAMES: [&str; 7] = [
    "check_rules",
    "begin_tick",
    "input_log_ptr",
    "input_log_len",
    "vcil_record_event",
    "dol_vcil_base",
    "dol_vcil_push",
];

/// What [`desugar`] added.
#[derive(Debug, Default)]
pub(crate) struct Desugared {
    /// Internal function name → export name (`dol_rule.<rule>`).
    pub exports: HashMap<String, String>,
    /// Whether the `check_rules` prelude (and its log) was added.
    pub prelude: bool,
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
    let calls_begin_tick = calls("begin_tick");
    if calls_begin_tick && !calls_check_rules {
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

    // One function per checked rule: `if <c1 && c2 …> { return 1 } return 0`.
    let mut src = String::new();
    for i in 0..rules.len() {
        src.push_str(&format!(
            "{vis}fun dol_rule_{i}() -> i32 {{\n    if true {{\n        return 1\n    }}\n    return 0\n}}\n\n"
        ));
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
        ));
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
fn prelude(vis: &str, n: usize, import: bool, begin_tick: bool, scan: bool) -> String {
    let bytes = 48 + 32 * RULE_LOG_RECORDS;
    let cap = RULE_LOG_RECORDS;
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
        format!(
            r#"sex fun begin_tick(tick: i64) {{
    mem_store_i64(mem_static("dol_vcil_tick", 8, 8), tick)
    if tick != 0 {{
        dol_vcil_push(tick, 0, 0, 0, 0, 0, 0)
    }}
}}

sex fun check_rules(tick: i64) {{
    if mem_load_i64(mem_static("dol_vcil_tick", 8, 8)) != tick {{
        begin_tick(tick)
    }}
{scan}{checks}}}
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

fun dol_vcil_push(tick: i64, kind: i64, aux: i64, subject: i64, v0: i64, v1: i64, v2: i64) -> i64 {{
    let log = dol_vcil_base()
    let count = mem_load_i32(log + 8)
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

{vis}sex fun vcil_record_event(kind: i32, aux: i32, subject: i32, v0: i32, v1: i32, v2: i32) -> i32 {{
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
    match s {
        Stmt::Let { value, .. } => expr_calls(value, name),
        Stmt::Assign { target, value } => expr_calls(target, name) || expr_calls(value, name),
        Stmt::For { iterable, body, .. } => {
            expr_calls(iterable, name) || body.iter().any(|s| stmt_calls(s, name))
        }
        Stmt::While { condition, body } => {
            expr_calls(condition, name) || body.iter().any(|s| stmt_calls(s, name))
        }
        Stmt::Loop { body } => body.iter().any(|s| stmt_calls(s, name)),
        Stmt::Return(Some(e)) | Stmt::Expr(e) => expr_calls(e, name),
        _ => false,
    }
}

fn expr_calls(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Call { callee, args } => {
            matches!(callee.as_ref(), Expr::Identifier(n) if n == name)
                || expr_calls(callee, name)
                || args.iter().any(|a| expr_calls(a, name))
        }
        Expr::Binary { left, right, .. } => expr_calls(left, name) || expr_calls(right, name),
        Expr::Unary { operand, .. } => expr_calls(operand, name),
        Expr::Member { object, .. } => expr_calls(object, name),
        Expr::Cast { expr, .. } => expr_calls(expr, name),
        Expr::If {
            condition,
            then_branch,
            else_branch,
        } => {
            expr_calls(condition, name)
                || expr_calls(then_branch, name)
                || else_branch.as_ref().is_some_and(|e| expr_calls(e, name))
        }
        Expr::Block(b) | Expr::SexBlock(b) => {
            b.statements.iter().any(|s| stmt_calls(s, name))
                || b.final_expr.as_ref().is_some_and(|e| expr_calls(e, name))
        }
        Expr::Match { scrutinee, arms } => {
            expr_calls(scrutinee, name)
                || arms.iter().any(|a| {
                    expr_calls(&a.body, name)
                        || a.guard.as_ref().is_some_and(|g| expr_calls(g, name))
                })
        }
        Expr::List(xs) | Expr::Tuple(xs) => xs.iter().any(|x| expr_calls(x, name)),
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
