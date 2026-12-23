//! `prop` and `decide` in WASM, with Lean as the guide.
//!
//! A `prop` has no value at run time: a `fun … -> prop` is erased, like a
//! Lean `Prop`. `decide(p)` is a `bool`, and compiles exactly when `p` is
//! decidable: comparisons and other `bool` expressions, `&&`, `||`, `!`,
//! `&`, `implies` (as `!a || b`), and calls to `prop` functions whose body
//! is one decidable expression. Each such function gets a decision
//! procedure `dol_decide_<name>`, a private `fun … -> bool`, and a rule's
//! `holds` check may decide a prop too (Lean plan L3.8). Quantifiers
//! over unbounded types and opaque `prop` parameters are not decidable, and
//! are compile errors naming the reason.
//!
//! The desugaring happens on the AST, so both emitters compile the result
//! like any other DOL code.

use std::collections::{HashMap, HashSet};

use crate::ast::{BinaryOp, Declaration, Expr, FunctionDecl, Stmt, TypeExpr, UnaryOp, Visibility};
use crate::transform::visitor::{walk_expr_mut, MutVisitor};
use crate::typechecker::Type;
use crate::wasm::WasmError;

fn is_prop(t: &TypeExpr) -> bool {
    Type::primitive_or_unknown(t) == Type::Prop
}

fn returns_prop(f: &FunctionDecl) -> bool {
    f.return_type.as_ref().is_some_and(is_prop)
}

fn prop_params(f: &FunctionDecl) -> HashSet<String> {
    f.params
        .iter()
        .filter(|p| is_prop(&p.type_ann))
        .map(|p| p.name.clone())
        .collect()
}

/// The decision procedure's name for the `prop` function `name`.
fn helper_name(name: &str) -> String {
    format!("dol_decide_{name}")
}

/// Erases `prop` functions and compiles each `decide(…)` to a `bool`.
pub(crate) fn desugar(decls: &mut Vec<Declaration>) -> Result<(), WasmError> {
    let props: HashMap<String, FunctionDecl> = decls
        .iter()
        .filter_map(|d| match d {
            Declaration::Function(f) if returns_prop(f) => Some((f.name.clone(), (**f).clone())),
            _ => None,
        })
        .collect();
    decls.retain(|d| !matches!(d, Declaration::Function(f) if returns_prop(f)));

    let mut state = State {
        props: &props,
        done: HashSet::new(),
        helpers: Vec::new(),
    };
    for d in decls.iter_mut() {
        // A `holds` check may decide a prop (Lean plan L3.8).
        if let Declaration::Constraint(rule) = d {
            let mut finder = DecideFinder {
                state: &mut state,
                error: None,
            };
            for check in rule.checks.iter_mut() {
                finder.visit_expr(check);
            }
            if let Some(why) = finder.error {
                return Err(WasmError::new(format!(
                    "rule `{}`: `decide` needs a decidable prop: {why}",
                    rule.name
                )));
            }
            continue;
        }
        let Declaration::Function(f) = d else {
            continue;
        };
        let params = prop_params(f);
        if let Some(p) = f.params.iter().find(|p| params.contains(&p.name)) {
            return Err(WasmError::new(format!(
                "in `{}`: parameter `{}` is a prop, and a prop has no value at run time; \
                 take a bool, or make `{}` return prop",
                f.name, p.name, f.name
            )));
        }
        let mut finder = DecideFinder {
            state: &mut state,
            error: None,
        };
        for stmt in f.body.iter_mut() {
            finder.visit_stmt(stmt);
        }
        if let Some(why) = finder.error {
            return Err(WasmError::new(format!(
                "in `{}`: `decide` needs a decidable prop: {why}",
                f.name
            )));
        }
    }
    let helpers = std::mem::take(&mut state.helpers);
    decls.extend(
        helpers
            .into_iter()
            .map(|f| Declaration::Function(Box::new(f))),
    );
    Ok(())
}

struct State<'a> {
    props: &'a HashMap<String, FunctionDecl>,
    /// `prop` functions whose decision procedure exists or is being built.
    done: HashSet<String>,
    helpers: Vec<FunctionDecl>,
}

impl State<'_> {
    /// Builds `dol_decide_<name>` once (recursion is fine: it is a call).
    fn ensure_helper(&mut self, name: &str) -> Result<(), String> {
        if !self.done.insert(name.to_string()) {
            return Ok(());
        }
        let f = self.props[name].clone();
        let mut body = match f.body.as_slice() {
            [Stmt::Return(Some(e))] | [Stmt::Expr(e)] => e.clone(),
            _ => {
                return Err(format!(
                    "`{name}` is not decidable: its body is not a single expression"
                ))
            }
        };
        decide_expr(self, &mut body, &prop_params(&f))
            .map_err(|why| format!("`{name}` is not decidable: {why}"))?;
        self.helpers.push(FunctionDecl {
            visibility: Visibility::Private,
            name: helper_name(name),
            return_type: Some(TypeExpr::Named("bool".into())),
            body: vec![Stmt::Return(Some(body))],
            ..f
        });
        Ok(())
    }
}

/// Rewrites a decided expression in place into its `bool` computation.
fn decide_expr(state: &mut State, expr: &mut Expr, params: &HashSet<String>) -> Result<(), String> {
    let mut d = Decider {
        state,
        params,
        error: None,
    };
    d.visit_expr(expr);
    d.error.map_or(Ok(()), Err)
}

/// Finds `decide(…)` calls in ordinary code and replaces each with its
/// decided argument.
struct DecideFinder<'s, 'a> {
    state: &'s mut State<'a>,
    error: Option<String>,
}

impl MutVisitor for DecideFinder<'_, '_> {
    fn visit_expr(&mut self, expr: &mut Expr) {
        if self.error.is_some() {
            return;
        }
        if decide_arg(expr).is_some() {
            if let Err(why) = decide_expr(self.state, expr, &HashSet::new()) {
                self.error = Some(why);
            }
            return;
        }
        walk_expr_mut(self, expr);
    }
}

/// The argument of `decide(arg)`, if `expr` is that call.
fn decide_arg(expr: &Expr) -> Option<&Expr> {
    match expr {
        Expr::Call { callee, args } if args.len() == 1 => match callee.as_ref() {
            Expr::Identifier(n) if n == "decide" => args.first(),
            _ => None,
        },
        _ => None,
    }
}

struct Decider<'s, 'a, 'p> {
    state: &'s mut State<'a>,
    /// The enclosing `prop` function's `prop` parameters (opaque).
    params: &'p HashSet<String>,
    error: Option<String>,
}

impl MutVisitor for Decider<'_, '_, '_> {
    fn visit_expr(&mut self, expr: &mut Expr) {
        if self.error.is_some() {
            return;
        }
        if let Some(arg) = decide_arg(expr) {
            // `decide(decide(p))` and `decide(b)` for a bool `b`: the same.
            *expr = arg.clone();
            return self.visit_expr(expr);
        }
        match expr {
            Expr::Identifier(n) if self.params.contains(n) => {
                self.error = Some(format!(
                    "`{n}` is a prop parameter, which has no value at run time"
                ));
            }
            Expr::Forall(q) => {
                self.error = Some(format!(
                    "`forall {}: {}` ranges over an unbounded type and is not decidable",
                    q.var,
                    type_name(&q.type_)
                ));
            }
            Expr::Exists(q) => {
                self.error = Some(format!(
                    "`exists {}: {}` ranges over an unbounded type and is not decidable",
                    q.var,
                    type_name(&q.type_)
                ));
            }
            Expr::Implies { left, right, .. }
            | Expr::Binary {
                left,
                op: BinaryOp::Implies,
                right,
            } => {
                // a implies b  ≡  !a || b
                let (l, r) = (left.clone(), right.clone());
                *expr = Expr::Binary {
                    left: Box::new(Expr::Unary {
                        op: UnaryOp::Not,
                        operand: l,
                    }),
                    op: BinaryOp::Or,
                    right: r,
                };
                walk_expr_mut(self, expr);
            }
            Expr::Call { callee, args } => {
                if let Expr::Identifier(n) = callee.as_mut() {
                    if self.state.props.contains_key(n.as_str()) {
                        if let Err(why) = self.state.ensure_helper(n) {
                            self.error = Some(why);
                            return;
                        }
                        *n = helper_name(n);
                    }
                }
                for a in args.iter_mut() {
                    self.visit_expr(a);
                }
            }
            _ => walk_expr_mut(self, expr),
        }
    }
}

fn type_name(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n) => n.clone(),
        TypeExpr::Generic { name, .. } => name.clone(),
        other => format!("{other:?}"),
    }
}
