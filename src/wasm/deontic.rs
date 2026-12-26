//! Deontic norms (roadmap L5, RFC 0008).
//!
//! `role`, `action` and `norm` declarations desugar on the AST into DOL
//! that both emitters compile, like rules (RFC 0007):
//!
//! - a role becomes `dol_role_<i>(a: i64) -> bool`, exported as
//!   `dol_role.<name>`;
//! - an action `f` becomes the wrapper `f(…) -> bool` (the norm check, then
//!   the body `dol_action_body_f`, then obligation bookkeeping);
//! - a norm's `when` becomes `dol_when_<i>(bindings) -> bool` and its
//!   sanction `dol_sanction_<i>(trigger bindings)`;
//! - obligations live in a table on `mem_static`, scanned by `check_rules`;
//! - `permit spirit to use …` becomes the `dol.capabilities.v1` custom
//!   section: deterministic CBOR with RFC 0005 §9's field names.
//!
//! Norm index = position among the module's norms in byte order of their
//! names; role and action indices likewise among roles and actions.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ast::{
    ActionRef, Declaration, Expr, FunctionDecl, Modality, Norm, NormClause, Role, Stmt, TypeExpr,
};
use crate::wasm::rules::{check_expr, stmt_calls};
use crate::wasm::WasmError;

/// Pending obligations the table holds (RFC 0008 §5).
pub const OBLIGATION_SLOTS: u32 = 4_096;
/// Bytes per obligation: norm + 1, due, creation order, five trigger arguments.
const SLOT_BYTES: u32 = 64;
/// Trigger arguments an obligation stores (the actor and four more).
const MAX_TRIGGER_ARGS: usize = 5;
/// Memory pages a world with obligations gets at least: the rule log's
/// 16 pages plus the 256 KiB table.
pub const OBLIGATION_PAGES: u32 = 20;
/// Custom section holding the host capability manifest (RFC 0008 §7).
pub const CAPABILITIES_SECTION: &str = "dol.capabilities.v1";

/// World ABI families, in `worlds/abi/vudo-world-v1.toml` order
/// (`tests/l5_norms.rs` pins this list to the file).
pub const WORLD_FAMILIES: [&str; 10] = [
    "world.core.v1",
    "world.time.v1",
    "world.input.v1",
    "world.render.v1",
    "world.physics.v1",
    "world.asset.v1",
    "world.storage.v1",
    "world.identity.v1",
    "world.network.v1",
    "world.sound.v1",
];

/// VCIL v3 event kinds the world writes (RFC 0008 §8).
const OBLIGATION_MISSED: u32 = 0x8004;
const ACTION_REFUSED: u32 = 0x8006;
const SANCTION_APPLIED: u32 = 0x8007;

/// Name prefixes of the functions [`desugar`] generates.
const GENERATED_PREFIXES: [&str; 7] = [
    "dol_role_",
    "dol_when_",
    "dol_sanction_",
    "dol_action_body_",
    "dol_ob_",
    "dol_discharge_",
    "dol_refuse",
];

/// What [`desugar`] produced.
#[derive(Debug, Default)]
pub(crate) struct Desugared {
    /// Internal function name → export name (`dol_role.<role>`).
    pub exports: HashMap<String, String>,
    /// The `dol.capabilities.v1` section's content, if a norm grants host
    /// capabilities.
    pub capabilities: Option<Vec<u8>>,
    /// Memory pages the generated code needs at least (0 = no minimum).
    pub min_pages: u32,
    /// Warnings for the compiler's report.
    pub warnings: Vec<String>,
    /// The obliging norms, for the snapshot export (RFC 0009).
    pub obligations: Vec<crate::wasm::snapshot::Obligation>,
    /// Functions the world declares that are not exported: in a world that
    /// replays, an action's export is its queueing entry (RFC 0010 §3.5).
    pub hidden: Vec<String>,
}

/// Replaces roles, actions and norms with the DOL that enforces them.
pub(crate) fn desugar(decls: &mut Vec<Declaration>) -> Result<Desugared, WasmError> {
    let mut out = Desugared::default();
    let mut roles: BTreeMap<String, Role> = BTreeMap::new();
    let mut actions: BTreeMap<String, FunctionDecl> = BTreeMap::new();
    let mut norms: BTreeMap<String, Norm> = BTreeMap::new();
    let mut rest = Vec::with_capacity(decls.len());
    for d in decls.drain(..) {
        match d {
            Declaration::Role(r) => {
                if roles.insert(r.name.clone(), r.clone()).is_some() {
                    return Err(err(format!("role `{}` is declared twice", r.name)));
                }
            }
            Declaration::Action(f) => {
                if actions.insert(f.name.clone(), (*f).clone()).is_some() {
                    return Err(err(format!("action `{}` is declared twice", f.name)));
                }
            }
            Declaration::Norm(n) => {
                if norms.insert(n.name.clone(), n.clone()).is_some() {
                    return Err(err(format!("norm `{}` is declared twice", n.name)));
                }
            }
            other => rest.push(other),
        }
    }
    *decls = rest;
    if roles.is_empty() && actions.is_empty() && norms.is_empty() {
        return Ok(out);
    }

    let funcs: HashMap<&str, &FunctionDecl> = decls
        .iter()
        .filter_map(|d| match d {
            Declaration::Function(f) => Some((f.name.as_str(), f.as_ref())),
            _ => None,
        })
        .collect();
    if let Some(name) = funcs
        .keys()
        .find(|n| GENERATED_PREFIXES.iter().any(|p| n.starts_with(p)))
    {
        return Err(err(format!(
            "`{name}`: this name belongs to the compiler in a module with roles, actions or norms"
        )));
    }
    if let Some(name) = actions.keys().find(|a| funcs.contains_key(a.as_str())) {
        return Err(err(format!(
            "`{name}` is declared as both an action and a function"
        )));
    }

    let role_index: HashMap<&str, usize> = roles
        .keys()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let norm_index: HashMap<&str, usize> = norms
        .keys()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();

    // ---- Validation (RFC 0008 §4–§6) ----
    for r in roles.values() {
        if !is_i64(&r.param_type) {
            return Err(err(format!(
                "role `{}`: its actor `{}` is an i64 id",
                r.name, r.param
            )));
        }
        check_expr(
            &r.check,
            &funcs,
            &mut HashSet::new(),
            &mut Vec::new(),
            &HashSet::new(),
        )
        .map_err(|why| err(format!("role `{}`: {why}", r.name)))?;
    }
    for f in actions.values() {
        if f.name.contains('.') {
            return Err(err(format!(
                "action `{}`: an action's name is a plain name",
                f.name
            )));
        }
        if let Some(p) = f.params.iter().find(|p| !is_i64(&p.type_ann)) {
            return Err(err(format!(
                "action `{}`: parameter `{}` must be i64 (the first is the actor; norms bind and store the others as i64)",
                f.name, p.name
            )));
        }
    }
    let action_names: Vec<&str> = actions.keys().map(String::as_str).collect();
    let mut host_norm: Option<&Norm> = None;
    for n in norms.values() {
        let check_ref = |r: &ActionRef| -> Result<(), WasmError> {
            let Some(a) = actions.get(&r.action) else {
                return Err(err(format!(
                    "norm `{}`: `{}` is not an action",
                    n.name, r.action
                )));
            };
            if a.params.len() != r.bindings.len() {
                return Err(err(format!(
                    "norm `{}`: `{}` takes {} parameter(s), the norm names {}",
                    n.name,
                    r.action,
                    a.params.len(),
                    r.bindings.len()
                )));
            }
            let mut seen = HashSet::new();
            if let Some(b) = r.bindings.iter().find(|b| !seen.insert(b.as_str())) {
                return Err(err(format!(
                    "norm `{}`: `{b}` names two parameters of `{}`",
                    n.name, r.action
                )));
            }
            Ok(())
        };
        let check_role = |role: &str| -> Result<(), WasmError> {
            if roles.contains_key(role) {
                Ok(())
            } else {
                Err(err(format!("norm `{}`: `{role}` is not a role", n.name)))
            }
        };
        match &n.clause {
            NormClause::Deontic {
                role, action, when, ..
            } => {
                check_role(role)?;
                check_ref(action)?;
                if let Some(when) = when {
                    check_expr(
                        when,
                        &funcs,
                        &mut HashSet::new(),
                        &mut Vec::new(),
                        &HashSet::new(),
                    )
                    .map_err(|why| err(format!("norm `{}`: `when`: {why}", n.name)))?;
                }
            }
            NormClause::Oblige {
                role,
                required,
                trigger,
                within,
                sanction,
            } => {
                check_role(role)?;
                check_ref(required)?;
                check_ref(trigger)?;
                if required.bindings[0] != trigger.bindings[0] {
                    return Err(err(format!(
                        "norm `{}`: the actor who must `{}` is the one who did `{}`: name both actors `{}`",
                        n.name, required.action, trigger.action, trigger.bindings[0]
                    )));
                }
                if trigger.bindings.len() > MAX_TRIGGER_ARGS {
                    return Err(err(format!(
                        "norm `{}`: an obligation stores at most {MAX_TRIGGER_ARGS} parameters of its trigger; `{}` has {}",
                        n.name,
                        trigger.action,
                        trigger.bindings.len()
                    )));
                }
                if *within > i32::MAX as u64 {
                    return Err(err(format!(
                        "norm `{}`: `within {within} ticks` is too far ahead",
                        n.name
                    )));
                }
                for s in sanction.iter().flatten() {
                    if let Some(a) = action_names.iter().find(|a| stmt_calls(s, a)) {
                        return Err(err(format!(
                            "norm `{}`: a sanction may not call the action `{a}` (sanctions are not subject to norms)",
                            n.name
                        )));
                    }
                    for builtin in ["check_rules", "begin_tick"] {
                        if stmt_calls(s, builtin) {
                            return Err(err(format!(
                                "norm `{}`: a sanction may not call `{builtin}`",
                                n.name
                            )));
                        }
                    }
                }
            }
            NormClause::Host {
                families, window, ..
            } => {
                if let Some(prev) = host_norm.replace(n) {
                    return Err(err(format!(
                        "norms `{}` and `{}` both grant host capabilities: one norm per module may",
                        prev.name, n.name
                    )));
                }
                if let Some(f) = families
                    .iter()
                    .find(|f| !WORLD_FAMILIES.contains(&f.as_str()))
                {
                    return Err(err(format!(
                        "norm `{}`: `{f}` is not a world ABI family ({})",
                        n.name,
                        WORLD_FAMILIES.join(", ")
                    )));
                }
                if let Some((nbf, exp)) = window {
                    if nbf >= exp {
                        return Err(err(format!(
                            "norm `{}`: `valid from {nbf} until {exp}` is empty",
                            n.name
                        )));
                    }
                }
                if !n.overrides.is_empty() {
                    return Err(err(format!(
                        "norm `{}`: a host grant overrides nothing",
                        n.name
                    )));
                }
            }
        }
    }

    // Overrides: only between permit/prohibit norms on the same action,
    // acyclic; `overriders[n]` = every norm that removes n, transitively.
    let action_of = |n: &Norm| match &n.clause {
        NormClause::Deontic { action, .. } => Some(action.action.clone()),
        _ => None,
    };
    let mut overridden_by: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for n in norms.values() {
        for o in &n.overrides {
            let Some(target) = norms.get(o) else {
                return Err(err(format!(
                    "norm `{}` overrides `{o}`, which is not a norm",
                    n.name
                )));
            };
            if o == &n.name {
                return Err(err(format!("norm `{}` overrides itself", n.name)));
            }
            let (Some(a), Some(b)) = (action_of(n), action_of(target)) else {
                return Err(err(format!(
                    "norm `{}` overrides `{o}`: overrides relate permit and prohibit norms",
                    n.name
                )));
            };
            if a != b {
                return Err(err(format!(
                    "norm `{}` (on `{a}`) overrides `{o}` (on `{b}`): both must govern the same action",
                    n.name
                )));
            }
            overridden_by
                .entry(o.as_str())
                .or_default()
                .insert(n.name.as_str());
        }
    }
    let mut overriders: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for name in norms.keys() {
        let mut seen = BTreeSet::new();
        let mut work: Vec<&str> = overridden_by
            .get(name.as_str())
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        while let Some(m) = work.pop() {
            if m == name {
                return Err(err(format!(
                    "norm `{name}` overrides itself through a cycle of `overrides`"
                )));
            }
            if seen.insert(m) {
                if let Some(next) = overridden_by.get(m) {
                    work.extend(next.iter().copied());
                }
            }
        }
        overriders.insert(name.as_str(), seen);
    }

    // §6.3: a permit and a prohibit on one action, neither overriding the other.
    for p in norms.values() {
        for q in norms.values() {
            if let (
                NormClause::Deontic {
                    modality: Modality::Permit,
                    action: a,
                    ..
                },
                NormClause::Deontic {
                    modality: Modality::Prohibit,
                    action: b,
                    ..
                },
            ) = (&p.clause, &q.clause)
            {
                if a.action == b.action
                    && !overriders[q.name.as_str()].contains(p.name.as_str())
                    && !overriders[p.name.as_str()].contains(q.name.as_str())
                {
                    out.warnings.push(format!(
                        "norms `{}` (permit) and `{}` (prohibit) both govern `{}` and neither overrides the other: where both apply, the prohibition wins",
                        p.name, q.name, a.action
                    ));
                }
            }
        }
    }

    let model_norms = norms
        .values()
        .any(|n| !matches!(n.clause, NormClause::Host { .. }));
    let obligations = norms
        .values()
        .any(|n| matches!(n.clause, NormClause::Oblige { .. }));
    if model_norms {
        let calls = |name: &str| {
            decls.iter().any(|d| match d {
                Declaration::Function(f) => f.body.iter().any(|s| stmt_calls(s, name)),
                _ => false,
            }) || actions
                .values()
                .any(|f| f.body.iter().any(|s| stmt_calls(s, name)))
        };
        for (builtin, why) in [
            (
                "begin_tick",
                "at the start of each tick, before its actions, so their events carry that tick",
            ),
            (
                "check_rules",
                "after each tick's actions, so missed obligations are found",
            ),
        ] {
            if !calls(builtin) {
                return Err(err(format!(
                    "a world with norms calls `{builtin}(tick)` {why} (RFC 0008 §5)"
                )));
            }
        }
    }

    // ---- Generated DOL ----
    let mut src = String::new();
    let mut splice: Vec<Splice> = Vec::new();
    for (i, r) in roles.values().enumerate() {
        src.push_str(&format!(
            "fun dol_role_{i}({}: i64) -> bool {{\n    return true\n}}\n\n",
            r.param
        ));
        splice.push(Splice::Return(r.check.clone()));
        out.exports
            .insert(format!("dol_role_{i}"), format!("dol_role.{}", r.name));
    }
    for (i, n) in norms.values().enumerate() {
        match &n.clause {
            NormClause::Deontic {
                action,
                when: Some(when),
                ..
            } => {
                src.push_str(&format!(
                    "fun dol_when_{i}({}) -> bool {{\n    return true\n}}\n\n",
                    typed(&action.bindings)
                ));
                splice.push(Splice::Return(when.clone()));
            }
            NormClause::Oblige {
                trigger,
                sanction: Some(stmts),
                ..
            } => {
                src.push_str(&format!(
                    "sex fun dol_sanction_{i}({}) {{\n}}\n\n",
                    typed(&trigger.bindings)
                ));
                splice.push(Splice::Body(stmts.clone()));
            }
            _ => {}
        }
    }
    // RFC 0010 §3.5: in a world that calls `tick_command`, the host calls an
    // action through `dol_host_<action>`, exported under the action's name:
    // inside a tick it runs at once (1 or 0), outside it is queued as
    // command 0xFF00 + its index (2, or -4 when the queue is full).
    let replay = decls.iter().any(|d| match d {
        Declaration::Function(f) => f.body.iter().any(|s| stmt_calls(s, "tick_command")),
        _ => false,
    });
    if replay && !actions.is_empty() {
        let mut dispatch = String::new();
        for (k, (name, f)) in actions.iter().enumerate() {
            if f.params.len() > 4 {
                return Err(err(format!(
                    "action `{name}` takes {} arguments; in a world that calls `tick_command`, \
                     the host can call an action with at most four (RFC 0010 §3.5)",
                    f.params.len()
                )));
            }
            let code = crate::wasm::rules::ACTION_CODES + k as u64;
            let params: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
            let args = params.join(", ");
            let mut queued: Vec<&str> = params.iter().map(String::as_str).collect();
            queued.resize(4, "0");
            let run = &["subject", "a0", "a1", "a2"][..params.len()];
            src.push_str(&format!(
                "sex fun dol_host_{name}({}) -> i32 {{\n    if mem_load_i64(mem_static(\"dol_in_tick\", 8, 8)) != 0 {{\n        if {name}({args}) {{\n            return 1\n        }}\n        return 0\n    }}\n    return dol_cmd_queue({code}, {})\n}}\n\n",
                typed(&params),
                queued.join(", ")
            ));
            splice.push(Splice::None);
            out.exports.insert(format!("dol_host_{name}"), name.clone());
            out.hidden.push(name.clone());
            dispatch.push_str(&format!(
                "    if code == {code} {{\n        let r = {name}({})\n        return\n    }}\n",
                run.join(", ")
            ));
        }
        src.push_str(&format!(
            "sex fun dol_run_action(code: i64, subject: i64, a0: i64, a1: i64, a2: i64) {{\n{dispatch}}}\n\n"
        ));
        splice.push(Splice::None);
    }
    for (k, (name, f)) in actions.iter().enumerate() {
        let vis = match f.visibility {
            crate::ast::Visibility::Private => "",
            _ => "pub ",
        };
        let params: Vec<String> = f.params.iter().map(|p| p.name.clone()).collect();
        src.push_str(&format!(
            "sex fun dol_action_body_{name}({}) {{\n}}\n\n",
            typed(&params)
        ));
        splice.push(Splice::Body(f.body.clone()));
        src.push_str(&wrapper(
            vis,
            name,
            k,
            &params,
            &norms,
            &norm_index,
            &role_index,
            &overriders,
        ));
        splice.push(Splice::None);
    }
    if obligations {
        src.push_str(&obligation_prelude(&norms, &actions));
        for _ in 0..OBLIGATION_FNS {
            splice.push(Splice::None);
        }
        for (i, n) in norms.values().enumerate() {
            if let NormClause::Oblige {
                required, trigger, ..
            } = &n.clause
            {
                splice.push(Splice::None);
                out.obligations.push(crate::wasm::snapshot::Obligation {
                    index: i,
                    key: format!(
                        "{}: {}({}) -> {}({})",
                        n.name,
                        trigger.action,
                        trigger.bindings.join(", "),
                        required.action,
                        required.bindings.join(", ")
                    ),
                    arity: trigger.bindings.len(),
                });
            }
        }
        out.min_pages = OBLIGATION_PAGES;
    }
    let prohibits = norms.values().any(|n| {
        matches!(
            n.clause,
            NormClause::Deontic {
                modality: Modality::Prohibit,
                ..
            }
        )
    });
    if prohibits {
        src.push_str(&refuse_fn());
        splice.push(Splice::None);
    }

    let generated = crate::parse_file_all(&src).map_err(|e| {
        err(format!(
            "internal: norm desugaring does not parse: {e}\n{src}"
        ))
    })?;
    if generated.len() != splice.len() {
        return Err(err(format!(
            "internal: norm desugaring made {} functions, expected {}",
            generated.len(),
            splice.len()
        )));
    }
    for (mut d, s) in generated.into_iter().zip(splice) {
        if let Declaration::Function(f) = &mut d {
            match s {
                Splice::Return(e) => match f.body.first_mut() {
                    Some(Stmt::Return(Some(r))) => *r = e,
                    _ => return Err(err("internal: norm template shape")),
                },
                // An empty body would read as a host import: `return` instead.
                Splice::Body(body) if body.is_empty() => f.body = vec![Stmt::Return(None)],
                Splice::Body(body) => f.body = body,
                Splice::None => {}
            }
        }
        decls.push(d);
    }

    if let Some(n) = host_norm {
        if let NormClause::Host {
            families,
            fuel,
            window,
        } = &n.clause
        {
            out.capabilities = Some(capability_manifest(families, *fuel, *window));
        }
    }
    Ok(out)
}

/// How a generated function gets the author's code.
enum Splice {
    /// Replace the template's `return true` value.
    Return(Expr),
    /// Replace the template's (empty) body.
    Body(Vec<Stmt>),
    /// Keep the generated body.
    None,
}

fn err(msg: impl Into<String>) -> WasmError {
    WasmError::new(msg)
}

fn is_i64(t: &TypeExpr) -> bool {
    matches!(t, TypeExpr::Named(n) if n == "i64")
}

/// `a: i64, b: i64, …`
fn typed(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("{n}: i64"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The norm check, the body, then obligation bookkeeping (RFC 0008 §5).
#[allow(clippy::too_many_arguments)]
fn wrapper(
    vis: &str,
    action: &str,
    action_idx: usize,
    params: &[String],
    norms: &BTreeMap<String, Norm>,
    norm_index: &HashMap<&str, usize>,
    role_index: &HashMap<&str, usize>,
    overriders: &BTreeMap<&str, BTreeSet<&str>>,
) -> String {
    let actor = &params[0];
    let args = params.join(", ");
    let mut body = String::new();

    // 1. Applicable permit/prohibit norms on this action.
    let mut applies: Vec<&Norm> = Vec::new();
    for n in norms.values() {
        if let NormClause::Deontic {
            role,
            action: r,
            when,
            ..
        } = &n.clause
        {
            if r.action != action {
                continue;
            }
            let i = norm_index[n.name.as_str()];
            let mut cond = format!("dol_role_{}({actor})", role_index[role.as_str()]);
            if when.is_some() {
                cond.push_str(&format!(" && dol_when_{i}({args})"));
            }
            body.push_str(&format!("    let dol_applies_{i} = {cond}\n"));
            applies.push(n);
        }
    }
    // 2–3. A prohibition that no applicable norm overrides refuses the call.
    for n in &applies {
        if !matches!(
            n.clause,
            NormClause::Deontic {
                modality: Modality::Prohibit,
                ..
            }
        ) {
            continue;
        }
        let i = norm_index[n.name.as_str()];
        let mut cond = format!("dol_applies_{i}");
        for o in &overriders[n.name.as_str()] {
            cond.push_str(&format!(" && !dol_applies_{}", norm_index[o]));
        }
        body.push_str(&format!(
            "    if {cond} {{\n        dol_refuse({i}, {actor}, {action_idx})\n        return false\n    }}\n"
        ));
    }
    body.push_str(&format!("    dol_action_body_{action}({args})\n"));
    // 4. Discharge first, so a call never discharges an obligation it creates.
    for n in norms.values() {
        if let NormClause::Oblige { required, .. } = &n.clause {
            if required.action == action {
                body.push_str(&format!(
                    "    dol_discharge_{}({args})\n",
                    norm_index[n.name.as_str()]
                ));
            }
        }
    }
    for n in norms.values() {
        if let NormClause::Oblige {
            role,
            trigger,
            within,
            ..
        } = &n.clause
        {
            if trigger.action != action {
                continue;
            }
            let mut stored: Vec<&str> = params.iter().map(String::as_str).collect();
            stored.resize(MAX_TRIGGER_ARGS, "0");
            body.push_str(&format!(
                "    if dol_role_{}({actor}) {{\n        dol_ob_add({}, {}, {within})\n    }}\n",
                role_index[role.as_str()],
                norm_index[n.name.as_str()],
                stored.join(", ")
            ));
        }
    }
    body.push_str("    return true\n");
    format!(
        "{vis}sex fun {action}({}) -> bool {{\n{body}}}\n\n",
        typed(params)
    )
}

/// `dol_refuse(norm, actor, action)` records `action_refused`.
fn refuse_fn() -> String {
    format!(
        r#"sex fun dol_refuse(norm: i64, actor: i64, action: i64) {{
    let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
    dol_vcil_push(tick, {ACTION_REFUSED}, 0, norm, actor, shr_u(actor, 32), action)
}}

"#
    )
}

/// Functions [`obligation_prelude`] defines before the per-norm discharges.
const OBLIGATION_FNS: usize = 5;

/// The obligation table and its functions. Slot layout (64 bytes): norm + 1
/// (0 = free), due tick, creation order, five trigger arguments; all i64.
/// `dol_ob_meta` holds the high-water slot count and the next creation order.
fn obligation_prelude(
    norms: &BTreeMap<String, Norm>,
    actions: &BTreeMap<String, FunctionDecl>,
) -> String {
    let bytes = OBLIGATION_SLOTS * SLOT_BYTES;
    let slots = OBLIGATION_SLOTS;
    let sb = SLOT_BYTES;
    let table = format!("mem_static(\"dol_ob_table\", {bytes}, 8)");
    let meta = "mem_static(\"dol_ob_meta\", 16, 8)";

    // The sanction dispatch: one branch per obliging norm with a sanction.
    let mut dispatch = String::new();
    for (i, n) in norms.values().enumerate() {
        if let NormClause::Oblige {
            trigger,
            sanction: Some(_),
            ..
        } = &n.clause
        {
            let args: Vec<String> = (0..trigger.bindings.len())
                .map(|j| format!("a{j}"))
                .collect();
            dispatch.push_str(&format!(
                "    if norm == {i} {{\n        dol_sanction_{i}({})\n        dol_vcil_push(tick, {SANCTION_APPLIED}, 0, norm, a0, shr_u(a0, 32), due)\n    }}\n",
                args.join(", ")
            ));
        }
    }

    let mut s = format!(
        r#"sex fun dol_ob_miss(norm: i64, aux: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, due: i64, tick: i64) {{
    dol_vcil_push(tick, {OBLIGATION_MISSED}, aux, norm, a0, shr_u(a0, 32), due)
{dispatch}}}

sex fun dol_ob_add(norm: i64, a0: i64, a1: i64, a2: i64, a3: i64, a4: i64, within: i64) {{
    let t = {table}
    let m = {meta}
    let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
    let due = tick + within
    let hi = mem_load_i64(m)
    let i = 0
    let e = 0
    let seq = 0
    while i < hi && mem_load_i64(t + i * {sb}) != 0 {{
        i = i + 1
    }}
    if i >= {slots} {{
        dol_ob_miss(norm, 1, a0, a1, a2, a3, a4, due, tick)
        return
    }}
    if i == hi {{
        mem_store_i64(m, hi + 1)
    }}
    seq = mem_load_i64(m + 8)
    mem_store_i64(m + 8, seq + 1)
    e = t + i * {sb}
    mem_store_i64(e, norm + 1)
    mem_store_i64(e + 8, due)
    mem_store_i64(e + 16, seq)
    mem_store_i64(e + 24, a0)
    mem_store_i64(e + 32, a1)
    mem_store_i64(e + 40, a2)
    mem_store_i64(e + 48, a3)
    mem_store_i64(e + 56, a4)
}}

fun dol_ob_before(e: i64, b: i64) -> bool {{
    if mem_load_i64(e + 8) != mem_load_i64(b + 8) {{
        return mem_load_i64(e + 8) < mem_load_i64(b + 8)
    }}
    if mem_load_i64(e) != mem_load_i64(b) {{
        return mem_load_i64(e) < mem_load_i64(b)
    }}
    return mem_load_i64(e + 16) < mem_load_i64(b + 16)
}}

sex fun dol_ob_scan(tick: i64) {{
    let t = {table}
    let m = {meta}
    let hi = mem_load_i64(m)
    let best = 0
    let i = 0
    let e = 0
    let n = 0
    let going = 1
    while going == 1 {{
        best = -1
        i = 0
        while i < hi {{
            e = t + i * {sb}
            if mem_load_i64(e) != 0 && mem_load_i64(e + 8) < tick {{
                if best < 0 {{
                    best = i
                }} else {{
                    if dol_ob_before(e, t + best * {sb}) {{
                        best = i
                    }}
                }}
            }}
            i = i + 1
        }}
        if best < 0 {{
            going = 0
        }} else {{
            e = t + best * {sb}
            n = mem_load_i64(e) - 1
            mem_store_i64(e, 0)
            dol_ob_miss(n, 0, mem_load_i64(e + 24), mem_load_i64(e + 32), mem_load_i64(e + 40), mem_load_i64(e + 48), mem_load_i64(e + 56), mem_load_i64(e + 8), tick)
        }}
    }}
    dol_ob_trim()
}}

sex fun dol_ob_trim() {{
    let t = {table}
    let m = {meta}
    let hi = mem_load_i64(m)
    while hi > 0 && mem_load_i64(t + (hi - 1) * {sb}) == 0 {{
        hi = hi - 1
    }}
    mem_store_i64(m, hi)
}}

"#
    );

    // One discharge per obliging norm: the oldest pending obligation of the
    // same actor and shared bindings, not yet past due.
    for (i, n) in norms.values().enumerate() {
        let NormClause::Oblige {
            required, trigger, ..
        } = &n.clause
        else {
            continue;
        };
        let params: Vec<String> = actions[&required.action]
            .params
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let mut cond = format!("mem_load_i64(e) == {}", i + 1);
        cond.push_str(" && mem_load_i64(e + 8) >= tick");
        for (j, b) in required.bindings.iter().enumerate() {
            if let Some(k) = trigger.bindings.iter().position(|t| t == b) {
                cond.push_str(&format!(
                    " && mem_load_i64(e + {}) == {}",
                    24 + 8 * k,
                    params[j]
                ));
            }
        }
        s.push_str(&format!(
            r#"sex fun dol_discharge_{i}({}) {{
    let t = {table}
    let m = {meta}
    let tick = mem_load_i64(mem_static("dol_vcil_tick", 8, 8))
    let hi = mem_load_i64(m)
    let best = -1
    let i = 0
    let e = 0
    while i < hi {{
        e = t + i * {sb}
        if {cond} {{
            if best < 0 {{
                best = i
            }} else {{
                if mem_load_i64(e + 16) < mem_load_i64(t + best * {sb} + 16) {{
                    best = i
                }}
            }}
        }}
        i = i + 1
    }}
    if best >= 0 {{
        mem_store_i64(t + best * {sb}, 0)
        dol_ob_trim()
    }}
}}

"#,
            typed(&params)
        ));
    }
    s
}

/// The `dol.capabilities.v1` content: deterministic CBOR (RFC 8949 §4.2.1,
/// keys in bytewise order of their encodings) of
/// `{host_caps: [family…], fuel_max?, nbf?, exp?}` (RFC 0008 §7).
pub fn capability_manifest(
    families: &[String],
    fuel: Option<u64>,
    window: Option<(u64, u64)>,
) -> Vec<u8> {
    let caps: BTreeSet<&str> = families.iter().map(String::as_str).collect();
    let mut caps_bytes = head(4, caps.len() as u64);
    for c in &caps {
        caps_bytes.extend(text(c));
    }
    let mut entries: Vec<(Vec<u8>, Vec<u8>)> = vec![(text("host_caps"), caps_bytes)];
    if let Some(f) = fuel {
        entries.push((text("fuel_max"), head(0, f)));
    }
    if let Some((nbf, exp)) = window {
        entries.push((text("nbf"), head(0, nbf)));
        entries.push((text("exp"), head(0, exp)));
    }
    entries.sort();
    let mut out = head(5, entries.len() as u64);
    for (k, v) in entries {
        out.extend(k);
        out.extend(v);
    }
    out
}

/// A CBOR head: major type and argument, shortest form.
fn head(major: u8, n: u64) -> Vec<u8> {
    let m = major << 5;
    match n {
        0..=23 => vec![m | n as u8],
        24..=0xff => vec![m | 24, n as u8],
        0x100..=0xffff => {
            let mut v = vec![m | 25];
            v.extend((n as u16).to_be_bytes());
            v
        }
        0x1_0000..=0xffff_ffff => {
            let mut v = vec![m | 26];
            v.extend((n as u32).to_be_bytes());
            v
        }
        _ => {
            let mut v = vec![m | 27];
            v.extend(n.to_be_bytes());
            v
        }
    }
}

fn text(s: &str) -> Vec<u8> {
    let mut v = head(3, s.len() as u64);
    v.extend(s.as_bytes());
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_deterministic_cbor_with_sorted_keys() {
        let m = capability_manifest(
            &[
                "world.time.v1".into(),
                "world.render.v1".into(),
                "world.time.v1".into(),
            ],
            Some(50_000_000),
            None,
        );
        // {"fuel_max": 50000000, "host_caps": ["world.render.v1", "world.time.v1"]}
        let mut want = vec![0xa2, 0x68];
        want.extend(b"fuel_max");
        want.extend([0x1a, 0x02, 0xfa, 0xf0, 0x80]);
        want.push(0x69);
        want.extend(b"host_caps");
        want.push(0x82);
        want.push(0x6f);
        want.extend(b"world.render.v1");
        want.push(0x6d);
        want.extend(b"world.time.v1");
        assert_eq!(m, want);
    }

    #[test]
    fn manifest_window_keys_sort_before_longer_keys() {
        let m = capability_manifest(&["world.core.v1".into()], None, Some((10, 20)));
        let mut want = vec![0xa3, 0x63];
        want.extend(b"exp");
        want.push(20);
        want.push(0x63);
        want.extend(b"nbf");
        want.push(10);
        want.push(0x69);
        want.extend(b"host_caps");
        want.push(0x81);
        want.push(0x6d);
        want.extend(b"world.core.v1");
        assert_eq!(m, want);
    }
}
