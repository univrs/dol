//! `world.dol` → Rust consts (RFC 0004 step D0).
//!
//! A Track A Spirit declares its world in `world.dol`, next to its
//! `Cargo.toml`. Its `build.rs` calls [`build`], which parses the file with
//! `metadol` and writes `$OUT_DIR/world_dol.rs`. The Spirit `include!`s
//! that file, so the Rust code holds no hand-written copy of the values.
//! The DOL compiler is not involved (that is D2/D3).
//!
//! # What `world.dol` may contain
//!
//! * `module <world.name> @ X.Y.Z`: required. The path is the world name
//!   ([`World::name`], generated as `NAME`) and the version must equal the
//!   crate version (generated as `VERSION`).
//! * **Tables**: a `gen` whose fields all have a value
//!   (`has speed_raw: i32 = 8192`). Each becomes `pub mod <last name
//!   segment>` holding one `pub const FIELD_NAME` per field. The gen's
//!   `docs` block becomes the module's doc comment.
//! * **Shapes**: a `gen` whose fields have no values. A shape documents a
//!   component or record; a table field can hold its struct literal
//!   (`Planet { orbit_m: 1, ... }`), which is emitted as the Rust struct of
//!   the same name. Field names must match the shape exactly.
//! * `rule`, `system`, `trait` and `evo` declarations: descriptive only.
//!   They are parsed and checked, and generate nothing.
//!
//! Top-level `const` and `fun` are rejected: a `const` cannot carry a
//! `docs` block, and functions need the compiler (D2/D3).
//!
//! # Types and values
//!
//! | DOL type | Rust type | value |
//! |---|---|---|
//! | `i8` … `i64`, `u8` … `u64` | same | integer expression: literals, unary `-`, `+ - *`, earlier fields of the same gen; range-checked |
//! | `f32`, `f64` | same | number, optionally negated |
//! | `string` | `&str` | string literal |
//! | `bool` | `bool` | `true` / `false` |
//! | `Vec<T>` | `[T; N]` (nested: `&[T]`) | list literal |
//! | `(A, B, ...)` | tuple | tuple literal |
//! | a shape gen `S` | `S` (must be in scope) | `S { field: value, ... }` |
//!
//! DOL integer literals are `i64` and have no hex form, so a larger `u64`
//! (an RNG seed) is written as a hex string and parsed in Rust.
//!
//! dol 0.8.3 parses `a - b + c` as `a - (b + c)` and keeps no parentheses
//! in the AST, so a `-` followed by another `+` or `-` is refused.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::path::Path;

use metadol::ast::{
    BinaryOp, Declaration, Expr, Gen, HasField, Literal, Span, Statement, TypeExpr, UnaryOp,
};

/// File name a Spirit keeps next to its `Cargo.toml`.
pub const FILE: &str = "world.dol";
/// File name written to `$OUT_DIR`.
pub const OUT_FILE: &str = "world_dol.rs";

/// A `world.dol` error with its source position (1-based; 0 = unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Line.
    pub line: usize,
    /// Column.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

impl Error {
    fn at(span: Span, message: impl Into<String>) -> Error {
        Error {
            line: span.line,
            column: span.column,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{FILE}:{}:{}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for Error {}

/// A field type (see the crate docs for the mapping).
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    /// Integer type, by Rust name.
    Int(&'static str),
    /// Float type, by Rust name.
    Float(&'static str),
    /// `string`.
    Str,
    /// `bool`.
    Bool,
    /// `Vec<T>`.
    List(Box<Ty>),
    /// Tuple.
    Tuple(Vec<Ty>),
    /// A shape gen, by name.
    Shape(String),
}

/// An evaluated field value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Integer (any integer type).
    Int(i128),
    /// Float.
    Float(f64),
    /// String.
    Str(String),
    /// Boolean.
    Bool(bool),
    /// List.
    List(Vec<Value>),
    /// Tuple.
    Tuple(Vec<Value>),
    /// Shape literal: shape name and fields in shape order.
    Shape(String, Vec<(String, Value)>),
}

impl Value {
    /// The integer, if this is one.
    pub fn int(&self) -> Option<i128> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
}

/// One table field.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// DOL field name (`speed_raw`); the const is its upper case.
    pub name: String,
    /// Type.
    pub ty: Ty,
    /// Value.
    pub value: Value,
    /// Source line.
    pub line: usize,
}

/// A table gen: becomes one Rust module of consts.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Full gen name (`cube.motion`).
    pub gen: String,
    /// Rust module name (the last segment: `motion`).
    pub module: String,
    /// The gen's `docs` block.
    pub docs: String,
    /// Fields in source order.
    pub fields: Vec<Field>,
}

/// A parsed `world.dol`.
#[derive(Debug, Clone, PartialEq)]
pub struct World {
    /// World name: the `module` path (`spirit.cube`).
    pub name: String,
    /// World version: the `module` version.
    pub version: String,
    /// Tables in source order.
    pub tables: Vec<Table>,
    /// Shape gens: name → fields.
    pub shapes: BTreeMap<String, Vec<(String, Ty)>>,
}

const INTS: [(&str, i128, i128); 8] = [
    ("i8", i8::MIN as i128, i8::MAX as i128),
    ("i16", i16::MIN as i128, i16::MAX as i128),
    ("i32", i32::MIN as i128, i32::MAX as i128),
    ("i64", i64::MIN as i128, i64::MAX as i128),
    ("u8", 0, u8::MAX as i128),
    ("u16", 0, u16::MAX as i128),
    ("u32", 0, u32::MAX as i128),
    ("u64", 0, u64::MAX as i128),
];

fn int_range(name: &str) -> (i128, i128) {
    let (_, lo, hi) = INTS.iter().find(|(n, _, _)| *n == name).expect("known");
    (*lo, *hi)
}

fn fields(g: &Gen) -> Vec<&HasField> {
    g.statements
        .iter()
        .filter_map(|s| match s {
            Statement::HasField(f) => Some(f.as_ref()),
            _ => None,
        })
        .collect()
}

impl World {
    /// Parse and check `world.dol` source.
    pub fn parse(source: &str) -> Result<World, Error> {
        let file =
            metadol::parse_dol_file(source).map_err(|e| Error::at(e.span(), e.to_string()))?;
        let module = file.module.ok_or_else(|| Error {
            line: 1,
            column: 1,
            message: "missing `module <world.name> @ X.Y.Z` header".into(),
        })?;
        let version = module.version.as_ref().ok_or_else(|| {
            Error::at(module.span, "the module header needs a version: `@ X.Y.Z`")
        })?;
        let mut world = World {
            name: module.path.join("."),
            version: version.to_string(),
            tables: Vec::new(),
            shapes: BTreeMap::new(),
        };

        // Pass 1: shapes (gens without values), so tables may use them in
        // any order.
        let mut shape_types = BTreeMap::new();
        for decl in &file.declarations {
            match decl {
                Declaration::Gene(g) => {
                    let fs = fields(g);
                    if !fs.is_empty() && fs.iter().all(|f| f.default.is_none()) {
                        shape_types.insert(g.name.clone(), fs);
                    }
                }
                Declaration::Const(c) => {
                    return Err(Error::at(
                        c.span,
                        format!(
                            "top-level `const {}` is not supported: put the value in a gen \
                             (`has {}: T = value`) so it carries a docs block",
                            c.name,
                            c.name.to_lowercase()
                        ),
                    ))
                }
                Declaration::Function(f) => {
                    return Err(Error::at(
                        f.span,
                        format!(
                            "`fun {}` is not supported in world.dol: behaviour stays in Rust \
                             until the DOL compiler can target vudo_world_v1 (RFC 0004 D2/D3)",
                            f.name
                        ),
                    ))
                }
                Declaration::SexVar(v) => {
                    return Err(Error::at(
                        v.span,
                        format!("`var {}` is not supported in world.dol", v.name),
                    ))
                }
                _ => {}
            }
        }
        for (name, fs) in &shape_types {
            let mut out = Vec::new();
            for f in fs {
                let ty = resolve(&f.type_, &shape_types)
                    .map_err(|m| Error::at(f.span, format!("{name}.{}: {m}", f.name)))?;
                out.push((f.name.clone(), ty));
            }
            world.shapes.insert(name.clone(), out);
        }

        // Pass 2: tables.
        for decl in &file.declarations {
            let Declaration::Gene(g) = decl else { continue };
            let fs = fields(g);
            if shape_types.contains_key(&g.name) || fs.is_empty() {
                continue;
            }
            if let Some(f) = fs.iter().find(|f| f.default.is_none()) {
                return Err(Error::at(
                    f.span,
                    format!(
                        "gen {}: field `{}` has no value; a gen is either a table (every \
                         field has `= value`) or a shape (no field has one)",
                        g.name, f.name
                    ),
                ));
            }
            if g.exegesis.trim().is_empty() {
                return Err(Error::at(
                    g.span,
                    format!("gen {} needs a docs block", g.name),
                ));
            }
            let module = g.name.rsplit('.').next().unwrap_or(&g.name).to_string();
            if !is_rust_ident(&module) {
                return Err(Error::at(
                    g.span,
                    format!(
                        "gen {}: `{module}` is not a valid lowercase module name",
                        g.name
                    ),
                ));
            }
            if let Some(prev) = world.tables.iter().find(|t| t.module == module) {
                return Err(Error::at(
                    g.span,
                    format!(
                        "gen {} and gen {} both generate module `{module}`",
                        prev.gen, g.name
                    ),
                ));
            }
            let mut table = Table {
                gen: g.name.clone(),
                module,
                docs: g
                    .exegesis
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_string(),
                fields: Vec::new(),
            };
            for f in fs {
                let here = |m: String| Error::at(f.span, format!("{}.{}: {m}", g.name, f.name));
                if !is_rust_ident(&f.name) {
                    return Err(here("not a valid lowercase field name".into()));
                }
                if table.fields.iter().any(|p| p.name == f.name) {
                    return Err(here("duplicate field".into()));
                }
                let ty = resolve(&f.type_, &shape_types).map_err(here)?;
                let expr = f.default.as_ref().expect("checked above");
                let value = world.eval(expr, &ty, &table.fields).map_err(here)?;
                table.fields.push(Field {
                    name: f.name.clone(),
                    ty,
                    value,
                    line: f.span.line,
                });
            }
            world.tables.push(table);
        }
        Ok(world)
    }

    /// Parse, then require the module version to equal `crate_version`.
    pub fn parse_for(source: &str, crate_version: &str) -> Result<World, Error> {
        let world = World::parse(source)?;
        if world.version != crate_version {
            return Err(Error {
                line: 1,
                column: 1,
                message: format!(
                    "module version {} does not match the crate version {crate_version} \
                     in Cargo.toml",
                    world.version
                ),
            });
        }
        Ok(world)
    }

    /// A table field's value: `value("motion", "speed_raw")`.
    pub fn value(&self, module: &str, field: &str) -> Option<&Value> {
        self.tables
            .iter()
            .find(|t| t.module == module)?
            .fields
            .iter()
            .find(|f| f.name == field)
            .map(|f| &f.value)
    }

    /// An integer table field (panics if missing or not an integer; for
    /// tests).
    pub fn int(&self, module: &str, field: &str) -> i128 {
        self.value(module, field)
            .and_then(Value::int)
            .unwrap_or_else(|| panic!("world.dol has no integer {module}.{field}"))
    }

    fn eval(&self, e: &Expr, ty: &Ty, scope: &[Field]) -> Result<Value, String> {
        match ty {
            Ty::Int(name) => {
                let v = eval_int(e, scope)?;
                let (lo, hi) = int_range(name);
                if v < lo || v > hi {
                    return Err(format!("{v} does not fit in {name}"));
                }
                Ok(Value::Int(v))
            }
            Ty::Float(_) => Ok(Value::Float(eval_float(e)?)),
            Ty::Str => match e {
                Expr::Literal(Literal::String(s)) => Ok(Value::Str(s.clone())),
                _ => Err(format!("expected a string literal, found {}", describe(e))),
            },
            Ty::Bool => match e {
                Expr::Literal(Literal::Bool(b)) => Ok(Value::Bool(*b)),
                _ => Err(format!("expected true or false, found {}", describe(e))),
            },
            Ty::List(t) => match e {
                Expr::List(items) => items
                    .iter()
                    .map(|i| self.eval(i, t, scope))
                    .collect::<Result<_, _>>()
                    .map(Value::List),
                _ => Err(format!("expected a list `[...]`, found {}", describe(e))),
            },
            Ty::Tuple(ts) => match e {
                Expr::Tuple(items) if items.len() == ts.len() => items
                    .iter()
                    .zip(ts)
                    .map(|(i, t)| self.eval(i, t, scope))
                    .collect::<Result<_, _>>()
                    .map(Value::Tuple),
                _ => Err(format!(
                    "expected a {}-tuple, found {}",
                    ts.len(),
                    describe(e)
                )),
            },
            Ty::Shape(name) => {
                let Expr::StructLiteral { type_name, fields } = e else {
                    return Err(format!(
                        "expected `{name} {{ ... }}`, found {}",
                        describe(e)
                    ));
                };
                if type_name != name {
                    return Err(format!(
                        "expected `{name} {{ ... }}`, found `{type_name} {{ ... }}`"
                    ));
                }
                let shape = &self.shapes[name];
                for (f, _) in fields {
                    if !shape.iter().any(|(s, _)| s == f) {
                        return Err(format!("gen {name} has no field `{f}`"));
                    }
                }
                let mut out = Vec::new();
                for (s, t) in shape {
                    let mut given = fields.iter().filter(|(f, _)| f == s);
                    let (Some((_, v)), None) = (given.next(), given.next()) else {
                        return Err(format!("`{name} {{ ... }}` needs field `{s}` exactly once"));
                    };
                    let v = self
                        .eval(v, t, scope)
                        .map_err(|m| format!("{name}.{s}: {m}"))?;
                    out.push((s.clone(), v));
                }
                Ok(Value::Shape(name.clone(), out))
            }
        }
    }

    /// The generated Rust source (`$OUT_DIR/world_dol.rs`).
    pub fn rust(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(
            s,
            "// @generated by world-dol from {FILE} ({} {}). Do not edit: change {FILE}.\n",
            self.name, self.version
        );
        let _ = writeln!(s, "/// World name: the `module` path of `{FILE}`.");
        let _ = writeln!(s, "pub const NAME: &str = {:?};", self.name);
        let _ = writeln!(s, "/// World version: the `module` version of `{FILE}`.");
        let _ = writeln!(s, "pub const VERSION: &str = {:?};", self.version);
        for t in &self.tables {
            let _ = writeln!(s, "\n#[doc = {:?}]", t.docs);
            let _ = writeln!(s, "#[doc = \"\\n\\nFrom `gen {}` in `{FILE}`.\"]", t.gen);
            let _ = writeln!(s, "pub mod {} {{", t.module);
            let _ = writeln!(s, "    #[allow(unused_imports)]\n    use super::*;");
            for f in &t.fields {
                let _ = writeln!(
                    s,
                    "    /// `{}.{}` ({FILE} line {}).",
                    t.gen, f.name, f.line
                );
                let _ = writeln!(
                    s,
                    "    pub const {}: {} = {};",
                    f.name.to_uppercase(),
                    rust_field_ty(&f.ty, &f.value),
                    rust_value(&f.value, false)
                );
            }
            let _ = writeln!(s, "}}");
        }
        s
    }
}

/// `build.rs` entry point: read `$CARGO_MANIFEST_DIR/world.dol`, check its
/// version against `$CARGO_PKG_VERSION`, write `$OUT_DIR/world_dol.rs`.
/// On error, print the position and message and fail the build.
pub fn build() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("run from build.rs");
    let out = std::env::var("OUT_DIR").expect("run from build.rs");
    let version = std::env::var("CARGO_PKG_VERSION").expect("run from build.rs");
    println!("cargo::rerun-if-changed={FILE}");
    let path = Path::new(&dir).join(FILE);
    let result = std::fs::read_to_string(&path)
        .map_err(|e| Error {
            line: 0,
            column: 0,
            message: format!("cannot read {}: {e}", path.display()),
        })
        .and_then(|src| World::parse_for(&src, &version));
    match result {
        Ok(world) => {
            std::fs::write(Path::new(&out).join(OUT_FILE), world.rust())
                .expect("write $OUT_DIR/world_dol.rs");
        }
        Err(e) => {
            eprintln!("error: {} ({})", e, path.display());
            std::process::exit(1);
        }
    }
}

fn is_rust_ident(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some('a'..='z' | '_'))
        && c.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        && !matches!(
            s,
            "as" | "fn"
                | "if"
                | "in"
                | "let"
                | "loop"
                | "match"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "type"
                | "use"
                | "where"
                | "while"
                | "crate"
                | "const"
                | "enum"
                | "impl"
                | "extern"
                | "for"
                | "else"
                | "false"
                | "true"
                | "return"
                | "unsafe"
                | "dyn"
                | "box"
        )
}

fn resolve(t: &TypeExpr, shapes: &BTreeMap<String, Vec<&HasField>>) -> Result<Ty, String> {
    Ok(match t {
        TypeExpr::Named(n) => match n.as_str() {
            "f32" => Ty::Float("f32"),
            "f64" => Ty::Float("f64"),
            "string" | "String" => Ty::Str,
            "bool" => Ty::Bool,
            n if INTS.iter().any(|(i, _, _)| *i == n) => {
                Ty::Int(INTS.iter().find(|(i, _, _)| *i == n).expect("found").0)
            }
            n if shapes.contains_key(n) => Ty::Shape(n.to_string()),
            n => return Err(format!("unsupported type `{n}`")),
        },
        TypeExpr::Generic { name, args }
            if (name == "Vec" || name == "List") && args.len() == 1 =>
        {
            Ty::List(Box::new(resolve(&args[0], shapes)?))
        }
        TypeExpr::Tuple(ts) => Ty::Tuple(
            ts.iter()
                .map(|t| resolve(t, shapes))
                .collect::<Result<_, _>>()?,
        ),
        other => return Err(format!("unsupported type `{other:?}`")),
    })
}

fn eval_int(e: &Expr, scope: &[Field]) -> Result<i128, String> {
    let overflow = || "integer overflow".to_string();
    match e {
        Expr::Literal(Literal::Int(v)) => Ok(i128::from(*v)),
        Expr::Unary {
            op: UnaryOp::Neg,
            operand,
        } => Ok(-eval_int(operand, scope)?),
        Expr::Binary { left, op, right } => {
            // dol 0.8.3 parses `a - b + c` as `a - (b + c)` (additive
            // operators associate to the right), and the AST does not record
            // parentheses. Refuse the ambiguous shape rather than guess.
            if let (
                BinaryOp::Sub,
                Expr::Binary {
                    op: BinaryOp::Add | BinaryOp::Sub,
                    ..
                },
            ) = (op, right.as_ref())
            {
                return Err("`a - b + c` and `a - b - c` are ambiguous in dol 0.8.3 \
                            (parsed as `a - (b ± c)`): use one `+` or `-` after a `-`"
                    .into());
            }
            let (l, r) = (eval_int(left, scope)?, eval_int(right, scope)?);
            match op {
                BinaryOp::Add => l.checked_add(r).ok_or_else(overflow),
                BinaryOp::Sub => l.checked_sub(r).ok_or_else(overflow),
                BinaryOp::Mul => l.checked_mul(r).ok_or_else(overflow),
                other => Err(format!(
                    "operator {other:?} is not supported (integer `+ - *` only)"
                )),
            }
        }
        Expr::Identifier(name) => scope
            .iter()
            .find(|f| &f.name == name)
            .and_then(|f| f.value.int())
            .ok_or_else(|| format!("`{name}` is not an earlier integer field of this gen")),
        _ => Err(format!("expected an integer, found {}", describe(e))),
    }
}

fn eval_float(e: &Expr) -> Result<f64, String> {
    match e {
        Expr::Literal(Literal::Float(v)) => Ok(*v),
        Expr::Literal(Literal::Int(v)) => Ok(*v as f64),
        Expr::Unary {
            op: UnaryOp::Neg,
            operand,
        } => Ok(-eval_float(operand)?),
        _ => Err(format!("expected a number, found {}", describe(e))),
    }
}

fn describe(e: &Expr) -> String {
    match e {
        Expr::Literal(Literal::Int(v)) => format!("integer {v}"),
        Expr::Literal(Literal::Float(v)) => format!("number {v:?}"),
        Expr::Literal(Literal::String(s)) => format!("string {s:?}"),
        Expr::Literal(Literal::Bool(b)) => format!("{b}"),
        Expr::Identifier(i) => format!("`{i}`"),
        Expr::List(_) => "a list".into(),
        Expr::Tuple(t) => format!("a {}-tuple", t.len()),
        Expr::StructLiteral { type_name, .. } => format!("`{type_name} {{ ... }}`"),
        _ => "an unsupported expression".into(),
    }
}

/// Rust type of a field: a top-level list is an array sized by its value;
/// below the top level, lists are slices.
fn rust_field_ty(t: &Ty, v: &Value) -> String {
    match (t, v) {
        (Ty::List(inner), Value::List(items)) => {
            format!("[{}; {}]", rust_ty(inner), items.len())
        }
        _ => rust_ty(t),
    }
}

fn rust_ty(t: &Ty) -> String {
    match t {
        Ty::Int(n) | Ty::Float(n) => (*n).to_string(),
        Ty::Str => "&str".into(),
        Ty::Bool => "bool".into(),
        Ty::List(inner) => format!("&[{}]", rust_ty(inner)),
        Ty::Tuple(ts) => tuple(&ts.iter().map(rust_ty).collect::<Vec<_>>()),
        Ty::Shape(n) => n.clone(),
    }
}

fn tuple(parts: &[String]) -> String {
    if parts.len() == 1 {
        format!("({},)", parts[0])
    } else {
        format!("({})", parts.join(", "))
    }
}

/// Rust expression of a value, matching [`rust_field_ty`]: the top-level
/// list is an array, nested lists are slices (`&[...]`).
fn rust_value(v: &Value, nested: bool) -> String {
    let all =
        |items: &[Value]| -> Vec<String> { items.iter().map(|i| rust_value(i, true)).collect() };
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::Str(s) => format!("{s:?}"),
        Value::Bool(b) => b.to_string(),
        Value::List(items) => {
            let amp = if nested { "&" } else { "" };
            format!("{amp}[{}]", all(items).join(", "))
        }
        Value::Tuple(items) => tuple(&all(items)),
        Value::Shape(name, fields) => {
            let parts: Vec<_> = fields
                .iter()
                .map(|(f, v)| format!("{f}: {}", rust_value(v, true)))
                .collect();
            format!("{name} {{ {} }}", parts.join(", "))
        }
    }
}
