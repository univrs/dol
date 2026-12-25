//! # Generics: monomorphization before emission
//!
//! WASM has no type parameters, so the compiler does what Rust does: it
//! makes one copy of a generic function or `gen` for each list of type
//! arguments the program uses, and only those copies are emitted.
//!
//! * A generic function `fun id<T>(x: T) -> T` called as `id(5)` becomes the
//!   function `id<i64>`. Its body is the generic body with `T` replaced by
//!   `i64`, and the call is rewritten to call it.
//! * A generic record `gen Pair<A, B> { first: A  second: B }` used as
//!   `Pair<i64, f64>` becomes the record `Pair<i64, f64>`. A generic enum
//!   (`gen Maybe<T> { type: enum { Nothing, Just(T) } }`) becomes the sum
//!   type `Maybe<i64>`, and `Maybe.Just(3)` becomes `Maybe<i64>.Just(3)`.
//!
//! The type arguments of a call come, in this order, from the type the call
//! is expected to have (a `let` annotation, a parameter, a `return`, the
//! other operand), then from the arguments that are not literals, then from
//! the literals (an integer literal is `i64` unless a type is already
//! chosen). If a type parameter is still unknown, compilation stops and
//! asks for an annotation. The generic declarations themselves are dropped:
//! a generic function that is never called emits nothing.
//!
//! Bounds follow the type checker (`T: Eq`, `T: Ord`); the type checker has
//! already rejected an operator a bound does not allow, and here each copy
//! checks that its concrete types meet the bounds.
//!
//! ## `Option` and `Result`
//!
//! `Option<T>` (`None`, `Some(T)`) and `Result<T, E>` (`Ok(T)`, `Err(E)`)
//! are built-in generic enums, made into copies like any other. Their
//! variants are written unqualified, as in Rust: `Some(3)`, `None`,
//! `Ok(x)`, `Err(e)`, and the four names are reserved. This pass also
//! rewrites what Rust provides as library code:
//!
//! * `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap_or(d)`, `unwrap()` and
//!   `expect(msg)` become matches. `unwrap` and `expect` on `None` or `Err`
//!   trap (the match has no arm for it). `d` is evaluated first, as in Rust.
//! * `e?` becomes a match that returns early: `None` in a function that
//!   returns an `Option`, `Err(e)` in one that returns a `Result` with the
//!   same error type. Anything else is a compile error: there is no
//!   conversion between error types.

use super::WasmError;
use crate::ast::{
    Block, Declaration, EnumVariant, Expr, FunctionDecl, Gen, Literal, MatchArm, Pattern,
    Statement, Stmt, TypeExpr, UnaryOp,
};
use std::collections::{HashMap, HashSet, VecDeque};

/// Most copies one program may make; past it the program is taken to
/// instantiate without end (a generic function calling itself with a
/// bigger type).
const MAX_INSTANCES: usize = 4096;
/// Longest type name a copy may have, for the same reason.
const MAX_TYPE_TEXT: usize = 512;

/// Integer type names.
const INTS: [&str; 10] = [
    "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64", "u128",
];

/// The built-in generic enums, declared in DOL.
const PRELUDE: &str = "module prelude @ 0.0.0\n\
gen Option<T> {\n  type: enum { None, Some(T) }\n}\ndocs { A value, or none. }\n\
gen Result<T, E> {\n  type: enum { Ok(T), Err(E) }\n}\ndocs { A value, or an error. }\n";

/// The unqualified variant names of the built-in enums.
fn builtin_variant(name: &str) -> Option<&'static str> {
    match name {
        "None" => Some("Option.None"),
        "Some" => Some("Option.Some"),
        "Ok" => Some("Result.Ok"),
        "Err" => Some("Result.Err"),
        _ => None,
    }
}

fn reserved(name: &str) -> Result<(), WasmError> {
    if builtin_variant(name).is_some() || name == "Option" || name == "Result" {
        return Err(WasmError::new(format!(
            "`{name}` is built in (the `Option` and `Result` enums) and cannot be redefined"
        )));
    }
    Ok(())
}

type Subst = HashMap<String, TypeExpr>;

/// A generic function: its declaration and its type parameters with their
/// bounds.
struct GenericFn {
    decl: FunctionDecl,
    params: Vec<(String, Vec<String>)>,
}

/// The fields of a record or the variants of a sum type.
#[derive(Clone)]
enum Shape {
    Record(Vec<(String, TypeExpr)>),
    Sum(Vec<EnumVariant>),
}

/// A generic `gen`: its declaration, type parameters and shape.
struct GenericGen {
    decl: Gen,
    params: Vec<String>,
    shape: Shape,
}

/// Replace generic functions and `gen`s in `decls` with the copies the
/// program uses. A program without generics is left unchanged.
pub(crate) fn desugar(decls: &mut Vec<Declaration>) -> Result<(), WasmError> {
    let generic_fn =
        |f: &FunctionDecl| f.type_params.as_ref().is_some_and(|t| !t.params.is_empty());
    let any = decls.iter().any(|d| match d {
        Declaration::Function(f) | Declaration::Action(f) => generic_fn(f),
        Declaration::Gene(g) => {
            g.type_params.as_ref().is_some_and(|t| !t.params.is_empty())
                || g.statements.iter().any(|s| match s {
                    Statement::Function(f) => generic_fn(f),
                    _ => false,
                })
        }
        _ => false,
    });
    let builtin = mentions_builtin(decls);
    if !any && !builtin {
        return Ok(());
    }

    let mut mono = Mono::default();
    for decl in decls.iter() {
        match decl {
            Declaration::Gene(g) => reserved(&g.name)?,
            Declaration::Function(f) | Declaration::Action(f) => reserved(&f.name)?,
            _ => {}
        }
    }
    let prelude = crate::parse_dol_file(PRELUDE)
        .map_err(|e| WasmError::new(format!("built-in prelude: {e:?}")))?;
    let mut keep = Vec::new();
    for decl in prelude.declarations.into_iter().chain(decls.drain(..)) {
        match decl {
            Declaration::Function(f) if generic_fn(&f) => {
                let params = f
                    .type_params
                    .iter()
                    .flat_map(|t| t.params.iter())
                    .map(|p| {
                        crate::typechecker::type_param_bounds(p)
                            .map(|b| (p.name.clone(), b))
                            .map_err(|e| WasmError::new(format!("in `{}`: {e}", f.name)))
                    })
                    .collect::<Result<_, _>>()?;
                mono.fns
                    .insert(f.name.clone(), GenericFn { decl: *f, params });
            }
            Declaration::Action(f) if generic_fn(&f) => {
                return Err(WasmError::new(format!(
                    "action `{}` cannot have type parameters",
                    f.name
                )));
            }
            Declaration::Gene(g)
                if g.type_params.as_ref().is_some_and(|t| !t.params.is_empty()) =>
            {
                if g.statements
                    .iter()
                    .any(|s| matches!(s, Statement::Function(_)))
                {
                    return Err(WasmError::new(format!(
                        "`gen {}` has type parameters and methods: methods on a generic \
                         `gen` are not supported yet; write them as generic functions",
                        g.name
                    )));
                }
                let params: Vec<String> = g
                    .type_params
                    .iter()
                    .flat_map(|t| t.params.iter())
                    .map(|p| {
                        if p.bounds.is_empty() && p.default.is_none() {
                            Ok(p.name.clone())
                        } else {
                            Err(WasmError::new(format!(
                                "type parameter `{}` of `gen {}`: bounds and defaults on a \
                                 `gen` are not supported",
                                p.name, g.name
                            )))
                        }
                    })
                    .collect::<Result<_, _>>()?;
                let shape = shape_of(&g);
                mono.gens.insert(
                    g.name.clone(),
                    GenericGen {
                        decl: g,
                        params,
                        shape,
                    },
                );
            }
            Declaration::Gene(g) => {
                if let Some(f) = g.statements.iter().find_map(|s| match s {
                    Statement::Function(f) if generic_fn(f) => Some(f),
                    _ => None,
                }) {
                    return Err(WasmError::new(format!(
                        "method `{}.{}` has type parameters: generic methods are not \
                         supported yet; write it as a generic function",
                        g.name, f.name
                    )));
                }
                mono.shapes.insert(g.name.clone(), shape_of(&g));
                keep.push(Declaration::Gene(g));
            }
            other => keep.push(other),
        }
    }

    // Signatures and globals, as written (before any rewriting).
    for decl in &keep {
        match decl {
            Declaration::Function(f) => {
                mono.sigs.insert(
                    f.name.clone(),
                    (
                        f.params.iter().map(|p| p.type_ann.clone()).collect(),
                        f.return_type.clone(),
                    ),
                );
            }
            Declaration::Action(f) => {
                mono.sigs.insert(
                    f.name.clone(),
                    (
                        f.params.iter().map(|p| p.type_ann.clone()).collect(),
                        Some(TypeExpr::Named("bool".into())),
                    ),
                );
            }
            Declaration::SexVar(v) => {
                mono.globals.insert(v.name.clone(), v.type_ann.clone());
            }
            Declaration::Const(c) => {
                mono.globals.insert(c.name.clone(), c.type_ann.clone());
            }
            _ => {}
        }
    }

    for decl in &mut keep {
        match decl {
            Declaration::Function(f) | Declaration::Action(f) => mono.function(f)?,
            Declaration::Gene(g) => {
                for stmt in &mut g.statements {
                    match stmt {
                        Statement::HasField(field) => {
                            mono.ty(&mut field.type_)?;
                        }
                        Statement::Function(f) => mono.function(f)?,
                        _ => {}
                    }
                }
            }
            Declaration::SexVar(v) => {
                let ann = match &mut v.type_ann {
                    Some(t) => Some(mono.ty(t)?),
                    None => None,
                };
                if let Some(value) = &mut v.value {
                    mono.expr(value, ann.as_ref())?;
                }
            }
            Declaration::Const(c) => {
                let ann = match &mut c.type_ann {
                    Some(t) => Some(mono.ty(t)?),
                    None => None,
                };
                mono.expr(&mut c.value, ann.as_ref())?;
            }
            _ => {}
        }
    }
    while let Some((mut f, subst)) = mono.queue.pop_front() {
        mono.subst = subst;
        mono.function(&mut f)?;
        mono.subst.clear();
        mono.made.push(Declaration::Function(Box::new(f)));
    }

    keep.append(&mut mono.made);
    *decls = keep;
    Ok(())
}

/// The fields of a `gen`, or its variants when its one field is an inline
/// enum (a sum type).
fn shape_of(g: &Gen) -> Shape {
    let fields: Vec<_> = g
        .statements
        .iter()
        .filter_map(|s| match s {
            Statement::HasField(f) => Some((f.name.clone(), f.type_.clone())),
            _ => None,
        })
        .collect();
    match fields.as_slice() {
        [(_, TypeExpr::Enum { variants })] if g.extends.is_none() => Shape::Sum(variants.clone()),
        _ => Shape::Record(fields),
    }
}

/// Whether the program uses `Option`, `Result`, their variants or `?`
/// (a program that does not, and has no generics, is left unchanged).
fn mentions_builtin(decls: &[Declaration]) -> bool {
    // The debug form names every identifier, type and `Try` node; a false
    // positive only costs running the pass.
    let text = format!("{decls:?}");
    [
        "\"Option", "\"Result", "\"Some\"", "\"None\"", "\"Ok\"", "\"Err\"", "Try(",
    ]
    .iter()
    .any(|k| text.contains(k))
}

/// Type `t` with the parameters in `s` replaced.
fn subst_ty(t: &TypeExpr, s: &Subst) -> TypeExpr {
    match t {
        TypeExpr::Named(n) => s.get(n).cloned().unwrap_or_else(|| t.clone()),
        TypeExpr::Generic { name, args } => TypeExpr::Generic {
            name: name.clone(),
            args: args.iter().map(|a| subst_ty(a, s)).collect(),
        },
        TypeExpr::Function {
            params,
            return_type,
            effectful,
        } => TypeExpr::Function {
            params: params.iter().map(|a| subst_ty(a, s)).collect(),
            return_type: Box::new(subst_ty(return_type, s)),
            effectful: *effectful,
        },
        TypeExpr::Tuple(ts) => TypeExpr::Tuple(ts.iter().map(|a| subst_ty(a, s)).collect()),
        TypeExpr::Enum { variants } => TypeExpr::Enum {
            variants: variants
                .iter()
                .map(|v| EnumVariant {
                    name: v.name.clone(),
                    fields: v
                        .fields
                        .iter()
                        .map(|(n, t)| (n.clone(), subst_ty(t, s)))
                        .collect(),
                    tuple_types: v.tuple_types.iter().map(|t| subst_ty(t, s)).collect(),
                    discriminant: v.discriminant,
                })
                .collect(),
        },
        TypeExpr::Never => TypeExpr::Never,
    }
}

/// Match `pattern` (which mentions the type parameters `params`) against
/// the concrete `actual`, adding what it fixes to `s`. False on a mismatch;
/// `s` is then unchanged.
fn unify(pattern: &TypeExpr, actual: &TypeExpr, params: &[String], s: &mut Subst) -> bool {
    let mut trial = s.clone();
    if unify_into(pattern, actual, params, &mut trial) {
        *s = trial;
        true
    } else {
        false
    }
}

fn unify_into(pattern: &TypeExpr, actual: &TypeExpr, params: &[String], s: &mut Subst) -> bool {
    match (pattern, actual) {
        (TypeExpr::Named(n), _) if params.contains(n) => match s.get(n) {
            Some(bound) => bound == actual,
            None => {
                s.insert(n.clone(), actual.clone());
                true
            }
        },
        (TypeExpr::Generic { name: a, args: x }, TypeExpr::Generic { name: b, args: y }) => {
            a == b
                && x.len() == y.len()
                && x.iter().zip(y).all(|(p, q)| unify_into(p, q, params, s))
        }
        (TypeExpr::Tuple(x), TypeExpr::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| unify_into(p, q, params, s))
        }
        (
            TypeExpr::Function {
                params: p1,
                return_type: r1,
                ..
            },
            TypeExpr::Function {
                params: p2,
                return_type: r2,
                ..
            },
        ) => {
            p1.len() == p2.len()
                && p1.iter().zip(p2).all(|(p, q)| unify_into(p, q, params, s))
                && unify_into(r1, r2, params, s)
        }
        _ => pattern == actual,
    }
}

/// Whether `t` mentions none of `params`.
fn concrete(t: &TypeExpr, params: &[String]) -> bool {
    match t {
        TypeExpr::Named(n) => !params.contains(n),
        TypeExpr::Generic { args, .. } | TypeExpr::Tuple(args) => {
            args.iter().all(|a| concrete(a, params))
        }
        TypeExpr::Function {
            params: ps,
            return_type,
            ..
        } => ps.iter().all(|a| concrete(a, params)) && concrete(return_type, params),
        TypeExpr::Enum { .. } | TypeExpr::Never => true,
    }
}

/// The name of a copy: `Pair<i64, f64>`, `id<i64>`.
fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Named(n) => n.clone(),
        TypeExpr::Generic { name, args } => format!("{}<{}>", name, list_text(args)),
        TypeExpr::Tuple(ts) => format!("({})", list_text(ts)),
        TypeExpr::Function {
            params,
            return_type,
            effectful,
        } => format!(
            "{}({}) -> {}",
            if *effectful { "sex " } else { "" },
            list_text(params),
            type_text(return_type)
        ),
        TypeExpr::Enum { .. } => "enum".into(),
        TypeExpr::Never => "!".into(),
    }
}

fn list_text(ts: &[TypeExpr]) -> String {
    ts.iter().map(type_text).collect::<Vec<_>>().join(", ")
}

fn named(n: &str) -> TypeExpr {
    TypeExpr::Named(n.into())
}

fn is_int(t: &TypeExpr) -> bool {
    matches!(t, TypeExpr::Named(n) if INTS.contains(&n.as_str()))
}

fn is_float(t: &TypeExpr) -> bool {
    matches!(t, TypeExpr::Named(n) if n == "f32" || n == "f64")
}

/// A numeric literal, possibly negated: it takes the type it meets.
fn is_literal(e: &Expr) -> bool {
    match e {
        Expr::Literal(Literal::Int(_) | Literal::Float(_)) => true,
        Expr::Unary {
            op: UnaryOp::Neg,
            operand,
        } => is_literal(operand),
        _ => false,
    }
}

/// Whether the concrete type `t` meets `bound`: numbers meet `Eq` and
/// `Ord`; `bool` and `string` meet `Eq`.
fn meets(t: &TypeExpr, bound: &str) -> bool {
    is_int(t)
        || is_float(t)
        || (bound == "Eq" && matches!(t, TypeExpr::Named(n) if n == "bool" || n == "string"))
}

#[derive(Default)]
struct Mono {
    /// Generic functions by name
    fns: HashMap<String, GenericFn>,
    /// Generic `gen`s by name
    gens: HashMap<String, GenericGen>,
    /// Shapes of the other `gen`s
    shapes: HashMap<String, Shape>,
    /// Parameter and result types of the other functions and actions
    sigs: HashMap<String, (Vec<TypeExpr>, Option<TypeExpr>)>,
    /// Types of `sex var`s and `const`s
    globals: HashMap<String, Option<TypeExpr>>,
    /// Copies already made (or queued), by name
    done: HashSet<String>,
    /// Copies of `gen`s, and of functions once processed
    made: Vec<Declaration>,
    /// Function copies waiting to be processed, with their substitution
    queue: VecDeque<(FunctionDecl, Subst)>,
    /// The substitution of the function copy being processed
    subst: Subst,
    /// Scopes of local bindings (`None`: type unknown)
    scopes: Vec<HashMap<String, Option<TypeExpr>>>,
    /// Result type of the function being processed
    ret: Option<TypeExpr>,
    /// Counter for the names the `?` and method rewrites bind
    fresh: usize,
}

impl Mono {
    /// Rewrite the types and body of a non-generic function (or of a copy,
    /// with `self.subst` set).
    fn function(&mut self, f: &mut FunctionDecl) -> Result<(), WasmError> {
        self.scopes = vec![HashMap::new()];
        for p in &mut f.params {
            reserved(&p.name)?;
            let t = self.ty(&mut p.type_ann)?;
            self.bind(&p.name, Some(t));
        }
        self.ret = match &mut f.return_type {
            Some(t) => Some(self.ty(t)?),
            None => None,
        };
        let shown: String = f.name.chars().take(80).collect();
        let ctx = |e: WasmError| WasmError::new(format!("in `{}`: {}", shown, e.message));
        for stmt in &mut f.body {
            self.stmt(stmt).map_err(ctx)?;
        }
        Ok(())
    }

    /// Resolve a written type: replace the current copy's type parameters,
    /// make the copies of generic `gen`s it names, and rewrite it to name
    /// them. Returns the resolved type in its generic form
    /// (`Pair<i64, f64>` as a type application), which inference uses.
    fn ty(&mut self, t: &mut TypeExpr) -> Result<TypeExpr, WasmError> {
        let resolved = subst_ty(t, &self.subst);
        *t = self.mangle(&resolved)?;
        Ok(resolved)
    }

    /// The written form of a resolved type: each generic `gen` application
    /// becomes the name of its copy.
    fn mangle(&mut self, t: &TypeExpr) -> Result<TypeExpr, WasmError> {
        Ok(match t {
            TypeExpr::Generic { name, args } if self.gens.contains_key(name) => {
                TypeExpr::Named(self.gen_copy(name, args)?)
            }
            TypeExpr::Named(n) if self.gens.contains_key(n) => {
                return Err(WasmError::new(format!(
                    "`{n}` needs its type arguments: write `{n}<...>`"
                )));
            }
            TypeExpr::Generic { name, args } => TypeExpr::Generic {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|a| self.mangle(a))
                    .collect::<Result<_, _>>()?,
            },
            TypeExpr::Tuple(ts) => TypeExpr::Tuple(
                ts.iter()
                    .map(|a| self.mangle(a))
                    .collect::<Result<_, _>>()?,
            ),
            TypeExpr::Function {
                params,
                return_type,
                effectful,
            } => TypeExpr::Function {
                params: params
                    .iter()
                    .map(|a| self.mangle(a))
                    .collect::<Result<_, _>>()?,
                return_type: Box::new(self.mangle(return_type)?),
                effectful: *effectful,
            },
            other => other.clone(),
        })
    }

    /// The copy of generic `gen` `name` for `args`, made on first use.
    fn gen_copy(&mut self, name: &str, args: &[TypeExpr]) -> Result<String, WasmError> {
        let g = &self.gens[name];
        if args.len() != g.params.len() {
            return Err(WasmError::new(format!(
                "`{}` takes {} type argument(s), found {}",
                name,
                g.params.len(),
                args.len()
            )));
        }
        let copy = type_text(&TypeExpr::Generic {
            name: name.into(),
            args: args.to_vec(),
        });
        self.check_growth(&copy)?;
        if !self.done.insert(copy.clone()) {
            return Ok(copy);
        }
        let s: Subst = g.params.iter().cloned().zip(args.iter().cloned()).collect();
        let mut decl = g.decl.clone();
        decl.name = copy.clone();
        decl.type_params = None;
        // The copy's field types are concrete; nested generic `gen`s in
        // them are made here too.
        let saved = std::mem::take(&mut self.subst);
        for stmt in &mut decl.statements {
            if let Statement::HasField(field) = stmt {
                let resolved = subst_ty(&field.type_, &s);
                field.type_ = match self.mangle_fields(&resolved) {
                    Ok(t) => t,
                    Err(e) => {
                        self.subst = saved;
                        return Err(e);
                    }
                };
            }
        }
        self.subst = saved;
        self.made.push(Declaration::Gene(decl));
        Ok(copy)
    }

    /// [`mangle`](Self::mangle), also inside the variants of an inline enum.
    fn mangle_fields(&mut self, t: &TypeExpr) -> Result<TypeExpr, WasmError> {
        match t {
            TypeExpr::Enum { variants } => Ok(TypeExpr::Enum {
                variants: variants
                    .iter()
                    .map(|v| {
                        Ok(EnumVariant {
                            name: v.name.clone(),
                            fields: v
                                .fields
                                .iter()
                                .map(|(n, t)| Ok((n.clone(), self.mangle(t)?)))
                                .collect::<Result<_, WasmError>>()?,
                            tuple_types: v
                                .tuple_types
                                .iter()
                                .map(|t| self.mangle(t))
                                .collect::<Result<_, _>>()?,
                            discriminant: v.discriminant,
                        })
                    })
                    .collect::<Result<_, WasmError>>()?,
            }),
            other => self.mangle(other),
        }
    }

    /// Stop a program that would make copies without end.
    fn check_growth(&self, copy: &str) -> Result<(), WasmError> {
        if self.done.len() >= MAX_INSTANCES || copy.len() > MAX_TYPE_TEXT {
            return Err(WasmError::new(format!(
                "generic instantiation does not end (reached `{}`): a generic function \
                 calls itself with an ever larger type",
                copy.chars().take(80).collect::<String>()
            )));
        }
        Ok(())
    }

    /// The copy of generic function `name` for `s`, queued on first use.
    fn fn_copy(&mut self, name: &str, s: Subst) -> Result<String, WasmError> {
        let g = &self.fns[name];
        let args: Vec<_> = g.params.iter().map(|(p, _)| s[p].clone()).collect();
        let copy = format!("{}<{}>", name, list_text(&args));
        self.check_growth(&copy)?;
        if self.done.insert(copy.clone()) {
            let mut decl = g.decl.clone();
            decl.name = copy.clone();
            decl.type_params = None;
            self.queue.push_back((decl, s));
        }
        Ok(copy)
    }

    fn bind(&mut self, name: &str, t: Option<TypeExpr>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), t);
        }
    }

    fn lookup(&self, name: &str) -> Option<Option<TypeExpr>> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Result<(), WasmError> {
        match stmt {
            Stmt::Let {
                name,
                type_ann,
                value,
            } => {
                reserved(name)?;
                let t = match type_ann {
                    Some(ann) => {
                        let t = self.ty(ann)?;
                        self.expr(value, Some(&t))?;
                        Some(t)
                    }
                    None => self.expr(value, None)?,
                };
                self.bind(name, t);
            }
            Stmt::Assign { target, value } => {
                let t = self.expr(target, None)?;
                self.expr(value, t.as_ref())?;
            }
            Stmt::For {
                binding,
                iterable,
                body,
            } => {
                let it = self.expr(iterable, None)?;
                let elem = match (&*iterable, it) {
                    (
                        Expr::Binary {
                            op: crate::ast::BinaryOp::Range,
                            ..
                        },
                        t,
                    ) => t,
                    (_, Some(TypeExpr::Generic { name, args }))
                        if matches!(name.as_str(), "List" | "Vec" | "Array") && args.len() == 1 =>
                    {
                        Some(args[0].clone())
                    }
                    _ => None,
                };
                self.scopes.push(HashMap::new());
                self.bind(binding, elem);
                for s in body {
                    self.stmt(s)?;
                }
                self.scopes.pop();
            }
            Stmt::While { condition, body } => {
                self.expr(condition, Some(&named("bool")))?;
                self.block_stmts(body)?;
            }
            Stmt::Loop { body } => self.block_stmts(body)?,
            Stmt::Return(Some(e)) => {
                let ret = self.ret.clone();
                self.expr(e, ret.as_ref())?;
            }
            Stmt::Expr(e) => {
                self.expr(e, None)?;
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
        Ok(())
    }

    fn block_stmts(&mut self, body: &mut [Stmt]) -> Result<(), WasmError> {
        self.scopes.push(HashMap::new());
        for s in body {
            self.stmt(s)?;
        }
        self.scopes.pop();
        Ok(())
    }

    /// Infer the type of `e` (`None` when unknown here), rewriting generic
    /// uses inside it. `expected` is the type the context wants, if known.
    fn expr(
        &mut self,
        e: &mut Expr,
        expected: Option<&TypeExpr>,
    ) -> Result<Option<TypeExpr>, WasmError> {
        use crate::ast::BinaryOp as B;
        Ok(match e {
            Expr::Literal(lit) => match lit {
                Literal::Int(_) => Some(match expected {
                    Some(t) if is_int(t) || is_float(t) => t.clone(),
                    _ => named("i64"),
                }),
                Literal::Float(_) => Some(match expected {
                    Some(t) if is_float(t) => t.clone(),
                    _ => named("f64"),
                }),
                Literal::Bool(_) => Some(named("bool")),
                Literal::String(_) => Some(named("string")),
                _ => None,
            },
            Expr::Identifier(name) => self.identifier(name, expected)?,
            Expr::List(items) => {
                let want = match expected {
                    Some(TypeExpr::Generic { args, .. }) if args.len() == 1 => {
                        Some(args[0].clone())
                    }
                    _ => None,
                };
                let mut elem = want.clone();
                for item in items {
                    let t = self.expr(item, elem.as_ref())?;
                    elem = elem.or(t);
                }
                match (expected, elem) {
                    (Some(t @ TypeExpr::Generic { .. }), _) => Some(t.clone()),
                    (_, Some(e)) => Some(TypeExpr::Generic {
                        name: "List".into(),
                        args: vec![e],
                    }),
                    _ => None,
                }
            }
            Expr::Tuple(items) => {
                let want: Vec<Option<TypeExpr>> = match expected {
                    Some(TypeExpr::Tuple(ts)) if ts.len() == items.len() => {
                        ts.iter().cloned().map(Some).collect()
                    }
                    _ => vec![None; items.len()],
                };
                let mut out = Vec::new();
                for (item, w) in items.iter_mut().zip(want) {
                    out.push(self.expr(item, w.as_ref())?);
                }
                out.into_iter()
                    .collect::<Option<Vec<_>>>()
                    .map(TypeExpr::Tuple)
            }
            Expr::Binary { left, op, right } => match op {
                B::Add | B::Sub | B::Mul | B::Div | B::Mod | B::BitAnd => {
                    let numeric = expected.filter(|t| is_int(t) || is_float(t));
                    let (l, r) = if is_literal(left) && !is_literal(right) {
                        let r = self.expr(right, numeric)?;
                        let l = self.expr(left, r.as_ref().or(numeric))?;
                        (l, r)
                    } else {
                        let l = self.expr(left, numeric)?;
                        let r = self.expr(right, l.as_ref().or(numeric))?;
                        (l, r)
                    };
                    l.or(r)
                }
                B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge => {
                    if is_literal(left) && !is_literal(right) {
                        let r = self.expr(right, None)?;
                        self.expr(left, r.as_ref())?;
                    } else {
                        let l = self.expr(left, None)?;
                        self.expr(right, l.as_ref())?;
                    }
                    Some(named("bool"))
                }
                B::And | B::Or | B::Implies => {
                    self.expr(left, None)?;
                    self.expr(right, None)?;
                    Some(named("bool"))
                }
                B::Range => {
                    let l = self.expr(left, None)?;
                    let r = self.expr(right, l.as_ref())?;
                    l.or(r)
                }
                _ => {
                    self.expr(left, None)?;
                    self.expr(right, None)?;
                    None
                }
            },
            Expr::Unary { op, operand } => match op {
                UnaryOp::Neg => self.expr(operand, expected)?,
                UnaryOp::Not => {
                    self.expr(operand, None)?;
                    Some(named("bool"))
                }
                _ => {
                    self.expr(operand, None)?;
                    None
                }
            },
            Expr::Call { callee, args } => {
                if let Some(rewritten) = self.builtin_method(callee, args)? {
                    *e = rewritten;
                    return self.expr(e, expected);
                }
                self.call(callee, args, expected)?
            }
            Expr::StructLiteral { type_name, fields } => {
                self.struct_literal(type_name, fields, expected)?
            }
            Expr::Member { object, field } => {
                let t = self.expr(object, None)?;
                match t {
                    Some(t) => self.field_type(&t, field),
                    None => None,
                }
            }
            Expr::Lambda {
                params,
                return_type,
                body,
            } => {
                self.scopes.push(HashMap::new());
                let mut ps = Vec::new();
                for (name, ann) in params.iter_mut() {
                    let t = match ann {
                        Some(a) => Some(self.ty(a)?),
                        None => None,
                    };
                    ps.push(t.clone());
                    self.bind(name, t);
                }
                let ret = match return_type {
                    Some(r) => Some(self.ty(r)?),
                    None => None,
                };
                let saved = std::mem::replace(&mut self.ret, ret.clone());
                let body_t = self.expr(body, ret.as_ref())?;
                self.ret = saved;
                self.scopes.pop();
                match (ps.into_iter().collect::<Option<Vec<_>>>(), ret.or(body_t)) {
                    (Some(params), Some(r)) => Some(TypeExpr::Function {
                        params,
                        return_type: Box::new(r),
                        // Effects are checked by the type checker, not here.
                        effectful: false,
                    }),
                    _ => None,
                }
            }
            Expr::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition, Some(&named("bool")))?;
                let t = self.expr(then_branch, expected)?;
                let want = t.clone().or_else(|| expected.cloned());
                let u = match else_branch {
                    Some(b) => self.expr(b, want.as_ref())?,
                    None => None,
                };
                t.or(u)
            }
            Expr::Match { scrutinee, arms } => {
                let st = self.expr(scrutinee, None)?;
                let mut out = None;
                for arm in arms.iter_mut() {
                    self.scopes.push(HashMap::new());
                    self.pattern(&mut arm.pattern, st.as_ref())?;
                    if let Some(g) = &mut arm.guard {
                        self.expr(g, Some(&named("bool")))?;
                    }
                    let want = out.clone().or_else(|| expected.cloned());
                    let t = self.expr(&mut arm.body, want.as_ref())?;
                    out = out.or(t);
                    self.scopes.pop();
                }
                out
            }
            Expr::Block(block) | Expr::SexBlock(block) => {
                self.scopes.push(HashMap::new());
                for s in &mut block.statements {
                    self.stmt(s)?;
                }
                let t = match &mut block.final_expr {
                    Some(f) => self.expr(f, expected)?,
                    None => None,
                };
                self.scopes.pop();
                t
            }
            Expr::Cast { expr, target_type } => {
                self.expr(expr, None)?;
                Some(self.ty(target_type)?)
            }
            Expr::Try(inner) => {
                *e = self.try_rewrite(inner)?;
                return self.expr(e, expected);
            }
            // Not emitted to WASM: nothing to rewrite.
            _ => None,
        })
    }

    /// A name: a local, a field path (`p.first`), a variant without data
    /// (`Maybe.Nothing`), or a global.
    fn identifier(
        &mut self,
        name: &mut String,
        expected: Option<&TypeExpr>,
    ) -> Result<Option<TypeExpr>, WasmError> {
        if let Some(q) = builtin_variant(name) {
            *name = q.to_string();
        }
        if let Some(t) = self.lookup(name) {
            return Ok(t);
        }
        if let Some((head, rest)) = name.split_once('.') {
            if let Some(t) = self.lookup(head) {
                let mut t = t;
                for seg in rest.split('.') {
                    t = match t {
                        Some(cur) => self.field_type(&cur, seg),
                        None => None,
                    };
                }
                return Ok(t);
            }
            if let Some((base, variant)) = name.rsplit_once('.') {
                let (base, variant) = (base.to_string(), variant.to_string());
                if self.gens.contains_key(&base) {
                    let Some(TypeExpr::Generic { name: n, args }) = expected else {
                        return Err(self.cannot_infer(&format!("{base}.{variant}")));
                    };
                    if *n != base {
                        return Err(WasmError::new(format!(
                            "`{base}.{variant}` is a `{base}`, but `{}` is expected",
                            type_text(expected.unwrap())
                        )));
                    }
                    let copy = self.gen_copy(&base, args)?;
                    *name = format!("{copy}.{variant}");
                    return Ok(expected.cloned());
                }
                if self.shapes.contains_key(&base) {
                    return Ok(Some(TypeExpr::Named(base)));
                }
            }
        }
        Ok(self.globals.get(name.as_str()).cloned().flatten())
    }

    fn cannot_infer(&self, what: &str) -> WasmError {
        WasmError::new(format!(
            "cannot infer the type arguments of `{what}`: annotate the binding that \
             receives it (for example `let x: Option<i64> = ...`)"
        ))
    }

    /// The type of field `field` of a value of type `t`.
    fn field_type(&self, t: &TypeExpr, field: &str) -> Option<TypeExpr> {
        match t {
            TypeExpr::Named(n) => match self.shapes.get(n)? {
                Shape::Record(fields) => fields
                    .iter()
                    .find(|(f, _)| f == field)
                    .map(|(_, t)| t.clone()),
                Shape::Sum(_) => None,
            },
            TypeExpr::Generic { name, args } => {
                let g = self.gens.get(name)?;
                let Shape::Record(fields) = &g.shape else {
                    return None;
                };
                let s: Subst = g.params.iter().cloned().zip(args.iter().cloned()).collect();
                fields
                    .iter()
                    .find(|(f, _)| f == field)
                    .map(|(_, t)| subst_ty(t, &s))
            }
            TypeExpr::Tuple(ts) => field.parse::<usize>().ok().and_then(|i| ts.get(i).cloned()),
            _ => None,
        }
    }

    fn call(
        &mut self,
        callee: &mut Expr,
        args: &mut [Expr],
        expected: Option<&TypeExpr>,
    ) -> Result<Option<TypeExpr>, WasmError> {
        if let Expr::Identifier(name) = callee {
            if let Some(q) = builtin_variant(name) {
                *name = q.to_string();
            }
        }
        let Expr::Identifier(name) = callee else {
            // A call through a value (a closure, `xs[i]` on an expression).
            let t = self.expr(callee, None)?;
            for a in args.iter_mut() {
                self.expr(a, None)?;
            }
            return Ok(match t {
                Some(TypeExpr::Function { return_type, .. }) => Some(*return_type),
                _ => None,
            });
        };
        // A local: a closure call, or indexing a list or map.
        if let Some(t) = self.lookup(name) {
            for a in args.iter_mut() {
                self.expr(a, None)?;
            }
            return Ok(match t {
                Some(TypeExpr::Function { return_type, .. }) => Some(*return_type),
                Some(TypeExpr::Generic { name, args }) => match (name.as_str(), args.as_slice()) {
                    ("List" | "Vec" | "Array", [e]) => Some(e.clone()),
                    ("Map", [_, v]) => Some(v.clone()),
                    _ => None,
                },
                _ => None,
            });
        }
        if self.fns.contains_key(name.as_str()) {
            let g = &self.fns[name.as_str()];
            let params: Vec<String> = g.params.iter().map(|(p, _)| p.clone()).collect();
            let bounds = g.params.clone();
            let types: Vec<TypeExpr> = g.decl.params.iter().map(|p| p.type_ann.clone()).collect();
            let ret = g.decl.return_type.clone();
            if args.len() != types.len() {
                return Err(WasmError::new(format!(
                    "`{}` takes {} argument(s), found {}",
                    name,
                    types.len(),
                    args.len()
                )));
            }
            let what = format!("`{name}`");
            let s = self.infer_args(&what, &params, &types, ret.as_ref(), args, expected)?;
            for (p, bs) in &bounds {
                for b in bs {
                    if !meets(&s[p], b) {
                        return Err(WasmError::new(format!(
                            "{} does not meet the bound `{p}: {b}` in the call of `{name}`",
                            type_text(&s[p])
                        )));
                    }
                }
            }
            let ret = ret.map(|r| subst_ty(&r, &s));
            let fname = name.clone();
            *name = self.fn_copy(&fname, s)?;
            return Ok(ret);
        }
        // `Base.Variant(args)` of a generic sum type
        if let Some((base, variant)) = name.rsplit_once('.') {
            if let Some(g) = self.gens.get(base) {
                let (base, variant) = (base.to_string(), variant.to_string());
                let Shape::Sum(variants) = &g.shape else {
                    return Err(WasmError::new(format!("`{base}` is not an enum")));
                };
                let Some(v) = variants.iter().find(|v| v.name == variant) else {
                    return Err(WasmError::new(format!(
                        "no variant `{variant}` in `{base}`"
                    )));
                };
                let types = v.tuple_types.clone();
                let params = g.params.clone();
                if args.len() != types.len() {
                    return Err(WasmError::new(format!(
                        "`{base}.{variant}` takes {} value(s), found {}",
                        types.len(),
                        args.len()
                    )));
                }
                let result = TypeExpr::Generic {
                    name: base.clone(),
                    args: params.iter().map(|p| named(p)).collect(),
                };
                let what = format!("`{base}.{variant}`");
                let s = self.infer_args(&what, &params, &types, Some(&result), args, expected)?;
                let concrete_args: Vec<_> = params.iter().map(|p| s[p].clone()).collect();
                let copy = self.gen_copy(&base, &concrete_args)?;
                *name = format!("{copy}.{variant}");
                return Ok(Some(TypeExpr::Generic {
                    name: base,
                    args: concrete_args,
                }));
            }
            // A method call on a local (`xs.len()`, `m.get_or(k, d)`)
            if let Some((head, method)) = name.split_once('.') {
                if let Some(t) = self.lookup(head) {
                    let mut t = t;
                    let path: Vec<&str> = method.split('.').collect();
                    for seg in &path[..path.len() - 1] {
                        t = t.and_then(|cur| self.field_type(&cur, seg));
                    }
                    let m = path[path.len() - 1].to_string();
                    let (key, value) = match &t {
                        Some(TypeExpr::Generic { name, args })
                            if name == "Map" && args.len() == 2 =>
                        {
                            (Some(args[0].clone()), Some(args[1].clone()))
                        }
                        _ => (None, None),
                    };
                    let wants: Vec<Option<TypeExpr>> = match m.as_str() {
                        "insert" => vec![key.clone(), value.clone()],
                        "get_or" => vec![key.clone(), value.clone()],
                        "contains_key" | "remove" => vec![key.clone()],
                        _ => vec![],
                    };
                    for (i, a) in args.iter_mut().enumerate() {
                        let w = wants.get(i).cloned().flatten();
                        self.expr(a, w.as_ref())?;
                    }
                    return Ok(match m.as_str() {
                        "len" => Some(named("i64")),
                        "contains_key" | "remove" => Some(named("bool")),
                        "get_or" => value,
                        _ => None,
                    });
                }
            }
            if let Some(Shape::Sum(variants)) = self.shapes.get(base) {
                let base = base.to_string();
                let types = variants
                    .iter()
                    .find(|v| name.ends_with(&format!(".{}", v.name)))
                    .map(|v| v.tuple_types.clone())
                    .unwrap_or_default();
                for (i, a) in args.iter_mut().enumerate() {
                    let w = types.get(i).cloned();
                    self.expr(a, w.as_ref())?;
                }
                return Ok(Some(TypeExpr::Named(base)));
            }
        }
        // A non-generic function, a host import, or a built-in.
        let sig = self.sigs.get(name.as_str()).cloned();
        for (i, a) in args.iter_mut().enumerate() {
            let w = sig.as_ref().and_then(|(ps, _)| ps.get(i).cloned());
            self.expr(a, w.as_ref())?;
        }
        Ok(sig.and_then(|(_, r)| r))
    }

    /// Choose the type parameters `params` of a call whose arguments have
    /// the declared types `types` and whose result has type `ret`: from the
    /// expected type, then from non-literal arguments, then from literals.
    fn infer_args(
        &mut self,
        what: &str,
        params: &[String],
        types: &[TypeExpr],
        ret: Option<&TypeExpr>,
        args: &mut [Expr],
        expected: Option<&TypeExpr>,
    ) -> Result<Subst, WasmError> {
        let mut s = Subst::new();
        if let (Some(r), Some(e)) = (ret, expected) {
            // A mismatch here is reported where the value meets its use.
            unify(r, e, params, &mut s);
        }
        let order: Vec<usize> = (0..args.len())
            .filter(|&i| !is_literal(&args[i]))
            .chain((0..args.len()).filter(|&i| is_literal(&args[i])))
            .collect();
        for i in order {
            let declared = subst_ty(&types[i], &s);
            let want = concrete(&declared, params).then_some(declared.clone());
            let got = self.expr(&mut args[i], want.as_ref())?;
            if let Some(got) = got {
                if !unify(&types[i], &got, params, &mut s) {
                    return Err(WasmError::new(format!(
                        "argument {i} of {what} has type {}, expected {}",
                        type_text(&got),
                        type_text(&declared)
                    )));
                }
            }
        }
        for p in params {
            if !s.contains_key(p) {
                return Err(WasmError::new(format!(
                    "cannot infer type parameter `{p}` of {what}: annotate the binding \
                     that receives the result"
                )));
            }
        }
        Ok(s)
    }

    /// `Pair { first: a, second: b }` for a generic record (rewritten to
    /// its copy), or a record or named variant without type parameters.
    fn struct_literal(
        &mut self,
        type_name: &mut String,
        fields: &mut [(String, Expr)],
        expected: Option<&TypeExpr>,
    ) -> Result<Option<TypeExpr>, WasmError> {
        if let Some(g) = self.gens.get(type_name.as_str()) {
            let Shape::Record(decl_fields) = &g.shape else {
                return Err(WasmError::new(format!("`{type_name}` is not a record")));
            };
            let params = g.params.clone();
            let mut types = Vec::new();
            for (f, _) in fields.iter() {
                match decl_fields.iter().find(|(n, _)| n == f) {
                    Some((_, t)) => types.push(t.clone()),
                    None => {
                        return Err(WasmError::new(format!("no field `{f}` in `{type_name}`")));
                    }
                }
            }
            let result = TypeExpr::Generic {
                name: type_name.clone(),
                args: params.iter().map(|p| named(p)).collect(),
            };
            let mut values: Vec<Expr> = fields.iter().map(|(_, e)| e.clone()).collect();
            let what = format!("`{type_name} {{ ... }}`");
            let s =
                self.infer_args(&what, &params, &types, Some(&result), &mut values, expected)?;
            for ((_, e), v) in fields.iter_mut().zip(values) {
                *e = v;
            }
            let args: Vec<_> = params.iter().map(|p| s[p].clone()).collect();
            let base = type_name.clone();
            *type_name = self.gen_copy(&base, &args)?;
            return Ok(Some(TypeExpr::Generic { name: base, args }));
        }
        let field_types: Vec<Option<TypeExpr>> = match self.shapes.get(type_name.as_str()) {
            Some(Shape::Record(decl)) => fields
                .iter()
                .map(|(f, _)| decl.iter().find(|(n, _)| n == f).map(|(_, t)| t.clone()))
                .collect(),
            _ => vec![None; fields.len()],
        };
        for ((_, e), w) in fields.iter_mut().zip(field_types) {
            self.expr(e, w.as_ref())?;
        }
        Ok(match type_name.rsplit_once('.') {
            Some((base, _)) if self.shapes.contains_key(base) => Some(named(base)),
            _ => Some(TypeExpr::Named(type_name.clone())),
        })
    }

    /// Bind a pattern's names against a value of type `t`, rewriting
    /// variants of generic sum types to their copy.
    fn pattern(&mut self, p: &mut Pattern, t: Option<&TypeExpr>) -> Result<(), WasmError> {
        match p {
            Pattern::Identifier(name) | Pattern::Constructor { name, .. } => {
                if let Some(q) = builtin_variant(name) {
                    *name = q.to_string();
                }
            }
            _ => {}
        }
        match p {
            Pattern::Identifier(name) => {
                if let Some((base, variant)) = name.rsplit_once('.') {
                    match t {
                        Some(TypeExpr::Generic { name: n, args })
                            if n == base && self.gens.contains_key(base) =>
                        {
                            let (base, variant) = (base.to_string(), variant.to_string());
                            let copy = self.gen_copy(&base, args)?;
                            *name = format!("{copy}.{variant}");
                        }
                        _ if self.gens.contains_key(base) => {
                            return Err(self.cannot_infer(name));
                        }
                        _ => {}
                    }
                } else {
                    self.bind(name, t.cloned());
                }
            }
            Pattern::Constructor { name, fields } => {
                let mut field_types = vec![None; fields.len()];
                if let Some((base, variant)) = name.rsplit_once('.') {
                    let (base, variant) = (base.to_string(), variant.to_string());
                    match t {
                        Some(TypeExpr::Generic { name: n, args }) if *n == base => {
                            if let Some(g) = self.gens.get(&base) {
                                if let Shape::Sum(vs) = &g.shape {
                                    let s: Subst = g
                                        .params
                                        .iter()
                                        .cloned()
                                        .zip(args.iter().cloned())
                                        .collect();
                                    if let Some(v) = vs.iter().find(|v| v.name == variant) {
                                        for (k, ty) in v.tuple_types.iter().enumerate() {
                                            if k < field_types.len() {
                                                field_types[k] = Some(subst_ty(ty, &s));
                                            }
                                        }
                                    }
                                }
                                let args = args.clone();
                                let copy = self.gen_copy(&base, &args)?;
                                *name = format!("{copy}.{variant}");
                            }
                        }
                        _ if self.gens.contains_key(&base) => {
                            return Err(self.cannot_infer(&format!("{base}.{variant}")));
                        }
                        _ => {
                            if let Some(Shape::Sum(vs)) = self.shapes.get(&base) {
                                if let Some(v) = vs.iter().find(|v| v.name == variant) {
                                    for (k, ty) in v.tuple_types.iter().enumerate() {
                                        if k < field_types.len() {
                                            field_types[k] = Some(ty.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                for (f, ft) in fields.iter_mut().zip(field_types) {
                    self.pattern(f, ft.as_ref())?;
                }
            }
            Pattern::Tuple(ps) => {
                let ts: Vec<Option<TypeExpr>> = match t {
                    Some(TypeExpr::Tuple(ts)) if ts.len() == ps.len() => {
                        ts.iter().cloned().map(Some).collect()
                    }
                    _ => vec![None; ps.len()],
                };
                for (p, t) in ps.iter_mut().zip(ts) {
                    self.pattern(p, t.as_ref())?;
                }
            }
            Pattern::Or(ps) => {
                for p in ps {
                    self.pattern(p, t)?;
                }
            }
            Pattern::Wildcard | Pattern::Literal(_) => {}
        }
        Ok(())
    }

    fn fresh_name(&mut self, what: &str) -> String {
        self.fresh += 1;
        format!("__{what}{}", self.fresh)
    }

    /// The type of `e`, found on a copy (so `e` is rewritten only once,
    /// after the rewrite that uses the type).
    fn type_of(&mut self, e: &Expr) -> Result<Option<TypeExpr>, WasmError> {
        let mut probe = e.clone();
        self.expr(&mut probe, None)
    }

    /// `x.is_some()` and the other `Option` and `Result` methods, as a
    /// match. `None` when the call is not one of them.
    fn builtin_method(&mut self, callee: &Expr, args: &[Expr]) -> Result<Option<Expr>, WasmError> {
        // `x.m(..)` is a dotted name; `f(a).m(..)` a member of a call.
        let (receiver, method) = match callee {
            Expr::Identifier(name) => match name.rsplit_once('.') {
                Some((recv, method)) => (Expr::Identifier(recv.to_string()), method),
                None => return Ok(None),
            },
            Expr::Member { object, field } => ((**object).clone(), field.as_str()),
            _ => return Ok(None),
        };
        if !matches!(
            method,
            "is_some" | "is_none" | "is_ok" | "is_err" | "unwrap_or" | "unwrap" | "expect"
        ) {
            return Ok(None);
        }
        let kind = match self.type_of(&receiver)? {
            Some(TypeExpr::Generic { name, args })
                if (name == "Option" && args.len() == 1)
                    || (name == "Result" && args.len() == 2) =>
            {
                name
            }
            _ => return Ok(None),
        };
        let good = if kind == "Option" {
            "Option.Some"
        } else {
            "Result.Ok"
        };
        let allowed = match method {
            "is_some" | "is_none" => kind == "Option",
            "is_ok" | "is_err" => kind == "Result",
            _ => true,
        };
        if !allowed {
            return Err(WasmError::new(format!(
                "no method `{method}` on `{kind}`: use `{}`",
                if kind == "Option" {
                    "is_some` or `is_none"
                } else {
                    "is_ok` or `is_err"
                }
            )));
        }
        let want_args = match method {
            "unwrap_or" | "expect" => 1,
            _ => 0,
        };
        if args.len() != want_args {
            return Err(WasmError::new(format!(
                "`{method}` takes {want_args} argument(s), found {}",
                args.len()
            )));
        }
        if method == "expect" && !matches!(args[0], Expr::Literal(Literal::String(_))) {
            return Err(WasmError::new(
                "`expect` takes a string literal: the message of the trap".to_string(),
            ));
        }
        let arm = |pattern: Pattern, body: Expr| MatchArm {
            pattern,
            guard: None,
            body: Box::new(body),
        };
        let v = self.fresh_name("v");
        let some = Pattern::Constructor {
            name: good.to_string(),
            fields: vec![Pattern::Identifier(v.clone())],
        };
        let flag = |b: bool| Expr::Literal(Literal::Bool(b));
        let holds_value = Pattern::Constructor {
            name: good.to_string(),
            fields: vec![Pattern::Wildcard],
        };
        let arms = match method {
            "is_some" | "is_ok" => vec![
                arm(holds_value, flag(true)),
                arm(Pattern::Wildcard, flag(false)),
            ],
            "is_none" | "is_err" => vec![
                arm(holds_value, flag(false)),
                arm(Pattern::Wildcard, flag(true)),
            ],
            // No arm for `None` or `Err`: the match traps.
            "unwrap" | "expect" => vec![arm(some, Expr::Identifier(v.clone()))],
            _ => {
                // `r.unwrap_or(d)`: `r`, then `d`, both before the match,
                // as Rust evaluates them.
                let r = self.fresh_name("r");
                let d = self.fresh_name("d");
                let body = Expr::Match {
                    scrutinee: Box::new(Expr::Identifier(r.clone())),
                    arms: vec![
                        arm(some, Expr::Identifier(v.clone())),
                        arm(Pattern::Wildcard, Expr::Identifier(d.clone())),
                    ],
                };
                return Ok(Some(Expr::Block(Block {
                    statements: vec![
                        Stmt::Let {
                            name: r,
                            type_ann: None,
                            value: receiver,
                        },
                        Stmt::Let {
                            name: d,
                            type_ann: None,
                            value: args[0].clone(),
                        },
                    ],
                    final_expr: Some(Box::new(body)),
                    span: Default::default(),
                })));
            }
        };
        Ok(Some(Expr::Match {
            scrutinee: Box::new(receiver),
            arms,
        }))
    }

    /// `inner?` as a match that returns `None` or `Err(e)` early.
    fn try_rewrite(&mut self, inner: &Expr) -> Result<Expr, WasmError> {
        let t = self.type_of(inner)?;
        let ret = self.ret.clone();
        let shown = |t: &Option<TypeExpr>| match t {
            Some(t) => format!("`{}`", type_text(t)),
            None => "nothing".to_string(),
        };
        let v = self.fresh_name("t");
        let arm = |pattern: Pattern, body: Expr| MatchArm {
            pattern,
            guard: None,
            body: Box::new(body),
        };
        let early = |value: Expr| {
            Expr::Block(Block {
                statements: vec![Stmt::Return(Some(value))],
                final_expr: None,
                span: Default::default(),
            })
        };
        let ok = |name: &str| Pattern::Constructor {
            name: name.to_string(),
            fields: vec![Pattern::Identifier(v.clone())],
        };
        let arms = match &t {
            Some(TypeExpr::Generic { name, args }) if name == "Option" && args.len() == 1 => {
                if !matches!(&ret, Some(TypeExpr::Generic { name, .. }) if name == "Option") {
                    return Err(WasmError::new(format!(
                        "`?` on an `Option` needs a function that returns an `Option`; \
                         this one returns {}",
                        shown(&ret)
                    )));
                }
                vec![
                    arm(ok("Option.Some"), Expr::Identifier(v.clone())),
                    arm(
                        Pattern::Wildcard,
                        early(Expr::Identifier("Option.None".into())),
                    ),
                ]
            }
            Some(TypeExpr::Generic { name, args }) if name == "Result" && args.len() == 2 => {
                match &ret {
                    Some(TypeExpr::Generic { name: r, args: ra })
                        if r == "Result" && ra.len() == 2 =>
                    {
                        if ra[1] != args[1] {
                            return Err(WasmError::new(format!(
                                "`?` cannot turn the error type `{}` into `{}`: errors are \
                                 not converted; match on the value instead",
                                type_text(&args[1]),
                                type_text(&ra[1])
                            )));
                        }
                    }
                    _ => {
                        return Err(WasmError::new(format!(
                            "`?` on a `Result` needs a function that returns a `Result`; \
                             this one returns {}",
                            shown(&ret)
                        )));
                    }
                }
                let e = self.fresh_name("e");
                vec![
                    arm(ok("Result.Ok"), Expr::Identifier(v.clone())),
                    arm(
                        Pattern::Constructor {
                            name: "Result.Err".into(),
                            fields: vec![Pattern::Identifier(e.clone())],
                        },
                        early(Expr::Call {
                            callee: Box::new(Expr::Identifier("Result.Err".into())),
                            args: vec![Expr::Identifier(e)],
                        }),
                    ),
                ]
            }
            Some(other) => {
                return Err(WasmError::new(format!(
                    "`?` needs an `Option` or a `Result`, found `{}`",
                    type_text(other)
                )));
            }
            None => {
                return Err(WasmError::new(
                    "cannot tell the type of the value before `?`: annotate it \
                     (for example `let x: Option<i64> = ...`)"
                        .to_string(),
                ));
            }
        };
        Ok(Expr::Match {
            scrutinee: Box::new(inner.clone()),
            arms,
        })
    }
}
