//! Lean 4 code generation (roadmap L4; Lean plan L1 and L2).
//!
//! Translates the part of a DOL file that Lean can state faithfully:
//!
//! - a `gen` becomes a `structure`;
//! - a pure `fun` (top level, or in a trait) becomes a `def`;
//! - a `law` becomes `def <law>_stmt : Prop`, which a separate, hand-written
//!   Lean file proves as `theorem <law> : <law>_stmt` (the gate in
//!   `lean/scripts/CheckLaws.lean` checks that binding);
//! - a `rule` with `holds` checks becomes a decidable predicate over the
//!   world state, a `structure State` of the file's `sex var`s.
//!
//! Decisions (2026-12-22): integers keep their exact widths (`u64` is
//! `UInt64` and wraps as WASM does, in laws too); nothing is lifted to `Nat`.
//! What cannot be translated faithfully is refused with a [`LeanNote`] that
//! says why, and is left out of the output. A law or function that uses
//! something refused is refused too.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

use crate::ast::{
    BinaryOp, Declaration, DolFile, Expr, FunctionDecl, LawDecl, Literal, Purity, Rule, Span,
    Statement, Stmt, Trait, TypeExpr, UnaryOp, UseDecl, UseItems,
};

/// The Lean 4 code generator.
pub struct LeanCodegen;

/// The Lean module generated from one DOL file.
#[derive(Debug, Clone)]
pub struct LeanModule {
    /// The Lean source.
    pub source: String,
    /// What was not translated, and why. Empty when the whole file was.
    pub notes: Vec<LeanNote>,
}

/// A declaration, or part of one, that was not translated to Lean.
#[derive(Debug, Clone, PartialEq)]
pub struct LeanNote {
    /// What was refused, e.g. ``law `l` of `t.d` ``.
    pub item: String,
    /// Why.
    pub reason: String,
    /// Where it is in the DOL source.
    pub span: Span,
}

impl fmt::Display for LeanNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}: {}: not translated to Lean: {}",
            self.span.line, self.item, self.reason
        )
    }
}

impl LeanCodegen {
    /// Generates the Lean module for `file`. `label` is the DOL file's path,
    /// named in the generated header.
    pub fn generate(file: &DolFile, label: &str) -> LeanModule {
        let mut g = Gen::new(file);
        g.run(file, label);
        LeanModule {
            source: g.out,
            notes: g.notes,
        }
    }

    /// [`generate`](Self::generate) for a file with `use` declarations:
    /// `lookup` gives the source of an imported module by its path
    /// (`["music", "harmony"]`). The generated module imports the other
    /// library's Lean module (`DolLean.Gen.Music.Harmony`), which must itself
    /// be generated, and refers to its items by their Lean names.
    pub fn generate_with(file: &DolFile, label: &str, lookup: &ModuleLookup<'_>) -> LeanModule {
        let mut g = Gen::new(file);
        g.lookup = Some(lookup);
        g.run(file, label);
        LeanModule {
            source: g.out,
            notes: g.notes,
        }
    }

    /// The name a file's Lean module is derived from: its `module` header
    /// when it has one (`module principle.change` in
    /// `worlds/lib/principle/change.dol` gives `principle.change.dol`, so
    /// library modules don't collide by file name), else `label`. Pass the
    /// result to [`module_name`](Self::module_name) and
    /// [`module_path`](Self::module_path).
    pub fn naming_label(file: &DolFile, label: &str) -> String {
        match &file.module {
            Some(m) => format!("{}.dol", m.path.join(".")),
            None => label.to_string(),
        }
    }

    /// The Lean module name for a DOL file: `credit.escrow.dol` is
    /// `DolLean.Gen.Credit.Escrow`.
    pub fn module_name(label: &str) -> String {
        format!("DolLean.Gen.{}", Self::module_segments(label).join("."))
    }

    /// The module's path under the Lean project:
    /// `DolLean/Gen/Credit/Escrow.lean`.
    pub fn module_path(label: &str) -> String {
        format!(
            "DolLean/Gen/{}.lean",
            Self::module_segments(label).join("/")
        )
    }

    fn module_segments(label: &str) -> Vec<String> {
        let name = Path::new(label)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = name.strip_suffix(".dol").unwrap_or(&name);
        stem.split('.').map(pascal).collect()
    }
}

// ---------------------------------------------------------------------------
// Types

/// A DOL type that Lean can state exactly.
#[derive(Debug, Clone, PartialEq)]
enum Ty {
    Int {
        signed: bool,
        bits: u8,
    },
    Bool,
    Str,
    /// A `gen` of this file, by its DOL name.
    Rec(String),
}

/// The type of an integer literal with nothing around it to fix its type.
const DEFAULT_INT: Ty = Ty::Int {
    signed: true,
    bits: 64,
};

/// Lean's precedence for the forms the generator writes.
mod prec {
    pub const LOWEST: u32 = 0;
    pub const IMPLIES: u32 = 25;
    pub const OR: u32 = 30;
    pub const AND: u32 = 35;
    pub const NOT: u32 = 40;
    pub const CMP: u32 = 50;
    pub const BITAND: u32 = 58;
    pub const ADD: u32 = 65;
    pub const MUL: u32 = 70;
    pub const NEG: u32 = 75;
    pub const APP: u32 = 1024;
    pub const ATOM: u32 = 2048;
}

/// A piece of Lean and the precedence of its outermost form.
struct Code {
    text: String,
    prec: u32,
}

impl Code {
    fn new(text: impl Into<String>, prec: u32) -> Self {
        Code {
            text: text.into(),
            prec,
        }
    }

    /// The text, in parentheses if its form binds looser than `min`.
    fn at(&self, min: u32) -> String {
        if self.prec < min {
            format!("({})", self.text)
        } else {
            self.text.clone()
        }
    }
}

/// Whether an expression is wanted as a `Prop` or as a value.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Prop,
    Value,
}

// ---------------------------------------------------------------------------
// File-level information

#[derive(Clone)]
struct GenInfo {
    lean: String,
    fields: Vec<(String, Ty)>,
    /// Has a `where` constraint, so building one needs a proof.
    constrained: bool,
}

#[derive(Clone)]
struct FnInfo {
    /// Namespace the `def` is in (`Credit.Escrow`), empty at the top level.
    namespace: String,
    params: Vec<Ty>,
    ret: Ty,
}

/// Where a name in an expression comes from.
#[derive(Clone)]
struct Scope {
    locals: HashMap<String, Ty>,
    /// In a rule: the world state's variables, written `s.NAME`.
    state: bool,
    /// The function being translated, to refuse recursion.
    current_fn: Option<String>,
    /// The namespace being written, to shorten names in it.
    namespace: String,
    /// Expressions an enclosing `if` proves nonzero, so dividing by them
    /// cannot trap in WASM (pure code never reassigns them).
    nonzero: Vec<Expr>,
}

/// The source of an imported module, by its path (`["music", "harmony"]`).
pub type ModuleLookup<'a> = dyn Fn(&[String]) -> Option<String> + 'a;

struct Gen<'a> {
    out: String,
    /// Sources of imported modules, by path ([`LeanCodegen::generate_with`]).
    lookup: Option<&'a ModuleLookup<'a>>,
    /// Modules being imported, to stop a cycle.
    importing: Vec<String>,
    notes: Vec<LeanNote>,
    gens: HashMap<String, GenInfo>,
    /// Functions translated so far, by DOL name.
    fns: HashMap<String, FnInfo>,
    /// Functions of the file that were refused or come later.
    declared_fns: HashSet<String>,
    refused_fns: HashSet<String>,
    consts: HashMap<String, Ty>,
    /// The file's `sex var`s with a translatable type.
    state_vars: Vec<(String, Ty)>,
    /// `sex var`s whose type is refused, with the reason.
    state_refused: HashMap<String, String>,
    state_written: bool,
    /// Namespace for the file's top-level functions (`Hello` for
    /// `hello.dol`): Lean reserves a top-level `main`.
    file_ns: String,
}

impl<'a> Gen<'a> {
    fn new(file: &DolFile) -> Self {
        let mut declared_fns = HashSet::new();
        for decl in &file.declarations {
            match decl {
                Declaration::Function(f) => {
                    declared_fns.insert(f.name.clone());
                }
                Declaration::Trait(t) => {
                    for s in &t.statements {
                        if let Statement::Function(f) = s {
                            declared_fns.insert(f.name.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        Gen {
            out: String::new(),
            lookup: None,
            importing: Vec::new(),
            notes: Vec::new(),
            gens: HashMap::new(),
            fns: HashMap::new(),
            declared_fns,
            refused_fns: HashSet::new(),
            consts: HashMap::new(),
            state_vars: Vec::new(),
            state_refused: HashMap::new(),
            state_written: false,
            file_ns: String::new(),
        }
    }

    fn note(&mut self, item: impl Into<String>, reason: impl Into<String>, span: Span) {
        self.notes.push(LeanNote {
            item: item.into(),
            reason: reason.into(),
            span,
        });
    }

    fn run(&mut self, file: &DolFile, label: &str) {
        self.file_ns = LeanCodegen::module_segments(label).join(".");
        self.out.push_str(&format!(
            "/-!\nGenerated by `dol` from `{label}`. Do not edit: regenerate with\n`dol-check --verify {label}`. Integers keep their DOL widths\n(`u64` is `UInt64` and wraps as in WASM). Each law is a `<law>_stmt : Prop`;\nits proof is a separate theorem `<law>` (checked by `scripts/CheckLaws.lean`).\n-/\n"
        ));
        let mut imports = String::new();
        for u in &file.uses {
            match self.import(u) {
                Ok(module) => {
                    if !imports.contains(&format!("import {module}\n")) {
                        imports.push_str(&format!("import {module}\n"));
                    }
                }
                Err(why) => self.note("use", why, u.span),
            }
        }
        self.out.insert_str(0, &imports);
        // The world state, for rules: every `sex var` with a translatable type.
        for decl in &file.declarations {
            if let Declaration::SexVar(v) = decl {
                let ty = match &v.type_ann {
                    Some(t) => self.ty(t),
                    None => Ok(DEFAULT_INT),
                };
                match ty {
                    Ok(ty) => self.state_vars.push((v.name.clone(), ty)),
                    Err(why) => {
                        self.state_refused.insert(v.name.clone(), why);
                    }
                }
            }
        }
        for decl in &file.declarations {
            match decl {
                Declaration::Gene(g) => self.gen_decl(g),
                Declaration::Function(f) => {
                    let ns = self.file_ns.clone();
                    if let Some(code) = self.function(f, &ns) {
                        self.out
                            .push_str(&format!("\nnamespace {ns}\n\n{code}\nend {ns}\n"));
                    }
                }
                Declaration::Trait(t) => self.trait_decl(t),
                Declaration::Constraint(r) => self.rule(r),
                Declaration::Const(c) => self.const_decl(c),
                Declaration::SexVar(_) => {}
                Declaration::Role(_) | Declaration::Action(_) | Declaration::Norm(_) => self.note(
                    format!("`{}`", decl.name()),
                    "roles, actions and norms have no Lean meaning yet (RFC 0008 §10)",
                    decl.span(),
                ),
                Declaration::System(s) => self.note(
                    format!("system `{}`", s.name),
                    "systems have no Lean meaning yet",
                    s.span,
                ),
                Declaration::Evolution(e) => self.note(
                    format!("evo `{}`", e.name),
                    "evolutions are not translated yet (Lean plan L3.6)",
                    e.span,
                ),
            }
        }
    }

    // -- types --------------------------------------------------------------

    fn ty(&self, t: &TypeExpr) -> Result<Ty, String> {
        match t {
            TypeExpr::Named(n) => match n.as_str() {
                "i8" => Ok(int(true, 8)),
                "i16" => Ok(int(true, 16)),
                "i32" => Ok(int(true, 32)),
                "i64" | "int" => Ok(int(true, 64)),
                "u8" => Ok(int(false, 8)),
                "u16" => Ok(int(false, 16)),
                "u32" => Ok(int(false, 32)),
                "u64" => Ok(int(false, 64)),
                "bool" | "Bool" => Ok(Ty::Bool),
                "string" | "String" => Ok(Ty::Str),
                "f32" | "f64" | "Float32" | "Float64" => Err(format!(
                    "`{n}`: Lean's `Float` is opaque to proofs, so nothing about it can be proved"
                )),
                "i128" | "u128" => Err(format!("`{n}` has no Lean type of the same width")),
                _ => match self.gen_named(n) {
                    Some(dol) => Ok(Ty::Rec(dol)),
                    None => Err(format!("type `{n}` is not a `gen` translated in this file")),
                },
            },
            TypeExpr::Generic { name, .. } => {
                Err(format!("generic type `{name}<…>` is not translated yet"))
            }
            TypeExpr::Tuple(_) => Err("tuples are not translated yet".into()),
            TypeExpr::Function { .. } => Err("function types are not translated yet".into()),
            TypeExpr::Never => Err("`!` (never) is not translated".into()),
            TypeExpr::Enum { .. } => Err("enums are not translated yet (Lean plan L3.1)".into()),
        }
    }

    /// The DOL name of the translated gen called `n` (full or last segment).
    fn gen_named(&self, n: &str) -> Option<String> {
        if self.gens.contains_key(n) {
            return Some(n.to_string());
        }
        self.gens
            .keys()
            .find(|k| k.rsplit('.').next() == Some(n))
            .cloned()
    }

    fn lean_ty(&self, t: &Ty) -> String {
        match t {
            Ty::Int { signed, bits } => {
                format!("{}Int{bits}", if *signed { "" } else { "U" })
            }
            Ty::Bool => "Bool".into(),
            Ty::Str => "String".into(),
            Ty::Rec(n) => self.gens[n].lean.clone(),
        }
    }

    // -- declarations -------------------------------------------------------

    fn gen_decl(&mut self, g: &crate::ast::Gen) {
        let item = format!("gen `{}`", g.name);
        if g.type_params.is_some() {
            self.note(item, "generic gens are not translated yet", g.span);
            return;
        }
        if g.extends.is_some() {
            self.note(item, "`extends` is not translated yet", g.span);
            return;
        }
        let mut fields = Vec::new();
        let mut lines = Vec::new();
        let mut constrained = false;
        let mut field_scope = Scope {
            locals: HashMap::new(),
            state: false,
            current_fn: None,
            namespace: String::new(),
            nonzero: Vec::new(),
        };
        for s in &g.statements {
            match s {
                Statement::HasField(f) => {
                    if f.crdt_annotation.is_some() {
                        self.note(
                            &item,
                            format!(
                                "field `{}`: CRDT annotations are not translated yet (Lean plan L3.7)",
                                f.name
                            ),
                            f.span,
                        );
                        return;
                    }
                    let ty = match self.ty(&f.type_) {
                        Ok(t) => t,
                        Err(why) => {
                            self.note(&item, format!("field `{}`: {why}", f.name), f.span);
                            return;
                        }
                    };
                    let mut line = format!("  {} : {}", ident(&f.name), self.lean_ty(&ty));
                    if let Some(d) = &f.default {
                        match self.expr(d, Mode::Value, &field_scope) {
                            Ok(c) => line.push_str(&format!(" := {}", c.text)),
                            Err(why) => {
                                self.note(&item, format!("field `{}`: {why}", f.name), f.span);
                                return;
                            }
                        }
                    }
                    lines.push(line);
                    field_scope.locals.insert(f.name.clone(), ty.clone());
                    if let Some(c) = &f.constraint {
                        match self.expr(c, Mode::Prop, &field_scope) {
                            Ok(code) => {
                                lines.push(format!("  h_{} : {}", f.name, code.text));
                                constrained = true;
                            }
                            Err(why) => {
                                self.note(
                                    &item,
                                    format!("constraint on `{}`: {why}", f.name),
                                    f.span,
                                );
                                return;
                            }
                        }
                    }
                    fields.push((f.name.clone(), ty));
                }
                Statement::Function(f) => {
                    self.note(
                        &item,
                        format!("method `{}`: gen methods are not translated yet", f.name),
                        f.span,
                    );
                    return;
                }
                _ => {
                    self.note(
                        &item,
                        "`uses` has no Lean meaning yet: a Lean structure cannot include another gen",
                        g.span,
                    );
                    return;
                }
            }
        }
        let lean = qualified(&g.name);
        self.out.push('\n');
        self.out.push_str(&doc(&g.exegesis));
        self.out.push_str(&format!("structure {lean} where\n"));
        for l in lines {
            self.out.push_str(&l);
            self.out.push('\n');
        }
        self.gens.insert(
            g.name.clone(),
            GenInfo {
                lean,
                fields,
                constrained,
            },
        );
    }

    fn const_decl(&mut self, c: &crate::ast::ConstDecl) {
        let item = format!("const `{}`", c.name);
        let scope = Scope {
            locals: HashMap::new(),
            state: false,
            current_fn: None,
            namespace: String::new(),
            nonzero: Vec::new(),
        };
        let ty = match &c.type_ann {
            Some(t) => self.ty(t),
            None => Ok(self.infer(&c.value, &scope).unwrap_or(DEFAULT_INT)),
        };
        let ty = match ty {
            Ok(t) => t,
            Err(why) => return self.note(item, why, c.span),
        };
        match self.expr(&c.value, Mode::Value, &scope) {
            Ok(code) => {
                self.out.push_str(&format!(
                    "\ndef {} : {} := {}\n",
                    ident(&c.name),
                    self.lean_ty(&ty),
                    code.text
                ));
                self.consts.insert(c.name.clone(), ty);
            }
            Err(why) => self.note(item, why, c.span),
        }
    }

    /// A pure function as a `def`, or `None` (with a note) if refused.
    fn function(&mut self, f: &FunctionDecl, namespace: &str) -> Option<String> {
        let item = format!("fun `{}`", f.name);
        match self.function_code(f, namespace) {
            Ok(code) => Some(code),
            Err(why) => {
                self.refused_fns.insert(f.name.clone());
                self.note(item, why, f.span);
                None
            }
        }
    }

    fn function_code(&mut self, f: &FunctionDecl, namespace: &str) -> Result<String, String> {
        if f.name.ends_with("_stmt") {
            return Err("names ending in `_stmt` are reserved for law statements".into());
        }
        if f.purity == Purity::Sex {
            return Err(
                "a `sex fun` has effects, which are not modelled in Lean yet (Lean plan L3.5)"
                    .into(),
            );
        }
        if f.type_params.is_some() {
            return Err("generic functions are not translated yet (Lean plan L3.9)".into());
        }
        if f.body.is_empty() {
            return Err(
                "it has no body: a law about it needs an implementation, and DOL has no `impl` yet (Lean plan L3.2)"
                    .into(),
            );
        }
        let Some(ret) = &f.return_type else {
            return Err("a pure function without a return type computes nothing".into());
        };
        let ret = self.ty(ret)?;
        let mut scope = Scope {
            locals: HashMap::new(),
            state: false,
            current_fn: Some(f.name.clone()),
            namespace: namespace.to_string(),
            nonzero: Vec::new(),
        };
        let mut params = Vec::new();
        let mut sig = String::new();
        for p in &f.params {
            let t = self
                .ty(&p.type_ann)
                .map_err(|w| format!("parameter `{}`: {w}", p.name))?;
            sig.push_str(&format!(" ({} : {})", ident(&p.name), self.lean_ty(&t)));
            scope.locals.insert(p.name.clone(), t.clone());
            params.push(t);
        }
        let body = self.block(&f.body, &scope, 1)?;
        let mut code = doc(&f.exegesis);
        code.push_str(&format!(
            "def {}{sig} : {} :=\n{body}",
            ident(&f.name),
            self.lean_ty(&ret)
        ));
        self.fns.insert(
            f.name.clone(),
            FnInfo {
                namespace: namespace.to_string(),
                params,
                ret,
            },
        );
        Ok(code)
    }

    fn trait_decl(&mut self, t: &Trait) {
        let item = format!("trait `{}`", t.name);
        if t.type_params.is_some() {
            self.note(item, "generic traits are not translated yet", t.span);
            return;
        }
        let ns = qualified(&t.name);
        let mut body = String::new();
        let mut fn_names = HashSet::new();
        for s in &t.statements {
            match s {
                Statement::Function(f) => {
                    fn_names.insert(f.name.clone());
                    if let Some(code) = self.function(f, &ns) {
                        body.push('\n');
                        body.push_str(&code);
                    }
                }
                _ => self.note(
                    &item,
                    "`uses` and fields in a trait have no Lean meaning yet; its `fun`s and laws are translated",
                    t.span,
                ),
            }
        }
        for law in &t.laws {
            let law_item = format!("law `{}` of `{}`", law.name, t.name);
            if fn_names.contains(&law.name) {
                self.note(
                    law_item,
                    "a law needs a name of its own: its proof is a theorem with that name, beside the functions",
                    law.span,
                );
                continue;
            }
            match self.law(law, &ns) {
                Ok(code) => {
                    body.push('\n');
                    body.push_str(&code);
                }
                Err(why) => self.note(law_item, why, law.span),
            }
        }
        if body.is_empty() {
            return;
        }
        self.out.push('\n');
        if !t.exegesis.trim().is_empty() {
            self.out.push_str(&format!(
                "/-! ## {}\n\n{} -/\n\n",
                t.name,
                escape_doc(&dedent(&t.exegesis))
            ));
        }
        self.out
            .push_str(&format!("namespace {ns}\n{body}\nend {ns}\n"));
    }

    fn law(&mut self, law: &LawDecl, ns: &str) -> Result<String, String> {
        let mut scope = Scope {
            locals: HashMap::new(),
            state: false,
            current_fn: None,
            namespace: ns.to_string(),
            nonzero: Vec::new(),
        };
        let mut binders = String::new();
        for p in &law.params {
            let t = self
                .ty(&p.type_ann)
                .map_err(|w| format!("parameter `{}`: {w}", p.name))?;
            binders.push_str(&format!(" ({} : {})", ident(&p.name), self.lean_ty(&t)));
            scope.locals.insert(p.name.clone(), t);
        }
        let body = self.expr(&law.body, Mode::Prop, &scope)?;
        let stmt = if binders.is_empty() {
            body.text
        } else {
            format!("∀{binders}, {}", body.text)
        };
        let docs = law.exegesis.as_deref().map(doc).unwrap_or_default();
        Ok(format!("{docs}def {}_stmt : Prop :=\n  {stmt}\n", law.name))
    }

    fn rule(&mut self, r: &Rule) {
        let item = format!("rule `{}`", r.name);
        if r.checks.is_empty() {
            self.note(
                item,
                "a rule with no `holds { … }` check has no Lean meaning (and since 0.9 it does not parse)",
                r.span,
            );
            return;
        }
        let scope = Scope {
            locals: HashMap::new(),
            state: true,
            current_fn: None,
            namespace: String::new(),
            nonzero: Vec::new(),
        };
        let mut parts = Vec::new();
        for c in &r.checks {
            if contains_quantifier(c) {
                self.note(
                    item,
                    "a rule check must be decidable, and a quantifier over a whole type is not",
                    r.span,
                );
                return;
            }
            match self.expr(c, Mode::Prop, &scope) {
                Ok(code) => parts.push(code),
                Err(why) => return self.note(item, why, r.span),
            }
        }
        let body = if parts.len() == 1 {
            parts.remove(0).text
        } else {
            parts
                .iter()
                .map(|p| p.at(prec::AND + 1))
                .collect::<Vec<_>>()
                .join(" ∧ ")
        };
        if !self.state_written {
            self.state_written = true;
            self.out.push_str(
                "\n/-- The world state that rules read: the file's `sex var`s. -/\nstructure State where\n",
            );
            for (name, ty) in &self.state_vars {
                self.out
                    .push_str(&format!("  {} : {}\n", ident(name), self.lean_ty(ty)));
            }
        }
        let name = format!("{}.holds", qualified(&r.name));
        self.out.push('\n');
        self.out.push_str(&doc(&r.exegesis));
        self.out
            .push_str(&format!("def {name} (s : State) : Prop :=\n  {body}\n\n"));
        self.out.push_str(&format!(
            "instance {}.instDecidable (s : State) : Decidable ({name} s) := by\n  unfold {name}; infer_instance\n",
            qualified(&r.name)
        ));
    }

    // -- imports -------------------------------------------------------------

    /// Translate the module a `use` names, to learn its items' Lean names,
    /// and make the imported items known here. Returns the Lean module to
    /// import.
    fn import(&mut self, u: &UseDecl) -> Result<String, String> {
        let dotted = u.path.join(".");
        let Some(lookup) = self.lookup else {
            return Err(
                "imports are not translated here; `dol-check --verify` translates `use` of worlds/lib modules"
                    .into(),
            );
        };
        if self.importing.contains(&dotted) {
            return Err(format!("import cycle through `{dotted}`"));
        }
        let UseItems::Named(items) = &u.items else {
            return Err(format!("`use {dotted}`: name the items to import"));
        };
        let source = lookup(&u.path).ok_or_else(|| format!("unknown module `{dotted}`"))?;
        let file = crate::parse_dol_file(&source)
            .map_err(|e| format!("`{dotted}` does not parse: {e:?}"))?;
        let label = format!("{dotted}.dol");
        let mut sub = Gen::new(&file);
        sub.lookup = Some(lookup);
        sub.importing = self.importing.clone();
        sub.importing.push(dotted.clone());
        sub.run(&file, &label);
        if !sub.notes.is_empty() {
            return Err(format!(
                "`{dotted}` is not fully translated to Lean, so it cannot be imported: {}",
                sub.notes[0]
            ));
        }
        for item in items {
            if item.alias.is_some() {
                return Err(format!(
                    "`use {dotted}.{{ {} as … }}`: renaming an import is not translated",
                    item.name
                ));
            }
            if let Some(g) = sub.gens.get(&item.name) {
                self.gens.insert(item.name.clone(), g.clone());
            } else if let Some(f) = sub.fns.get(&item.name) {
                self.fns.insert(item.name.clone(), f.clone());
            } else {
                return Err(format!(
                    "`{}` is not an item of `{dotted}` that Lean has (a gen or a translated fun)",
                    item.name
                ));
            }
        }
        Ok(LeanCodegen::module_name(&label))
    }

    // -- function bodies ----------------------------------------------------

    fn block(&mut self, stmts: &[Stmt], scope: &Scope, depth: usize) -> Result<String, String> {
        let pad = "  ".repeat(depth);
        let Some((first, rest)) = stmts.split_first() else {
            return Err("a path through the function ends without `return`".into());
        };
        match first {
            Stmt::Return(Some(e)) => Ok(format!("{pad}{}\n", self.expr(e, Mode::Value, scope)?.text)),
            Stmt::Return(None) => Err("`return` without a value".into()),
            Stmt::Let {
                name,
                type_ann,
                value,
            } => {
                let ty = match type_ann {
                    Some(t) => self.ty(t)?,
                    None => self.infer(value, scope).unwrap_or(DEFAULT_INT),
                };
                let v = self.expr(value, Mode::Value, scope)?;
                let mut inner = scope.clone();
                inner.locals.insert(name.clone(), ty.clone());
                Ok(format!(
                    "{pad}let {} : {} := {}\n{}",
                    ident(name),
                    self.lean_ty(&ty),
                    v.text,
                    self.block(rest, &inner, depth)?
                ))
            }
            // The last statement: an `if` whose branches give the value.
            Stmt::Expr(Expr::If {
                condition,
                then_branch,
                else_branch,
            }) if rest.is_empty() => {
                let Some(else_branch) = else_branch else {
                    return Err("a final `if` without `else` has no value".into());
                };
                let cond = self.expr(condition, Mode::Prop, scope)?;
                let (then_scope, else_scope) = guarded(condition, scope);
                let then_code = self.block(&branch_stmts(then_branch)?, &then_scope, depth + 1)?;
                let else_code = self.block(&branch_stmts(else_branch)?, &else_scope, depth + 1)?;
                Ok(format!(
                    "{pad}if {} then\n{then_code}{pad}else\n{else_code}",
                    cond.text
                ))
            }
            Stmt::Expr(Expr::If {
                condition,
                then_branch,
                else_branch,
            }) => {
                let then_stmts = branch_stmts(then_branch)?;
                if !always_returns(&then_stmts) {
                    return Err(
                        "an `if` must return in every branch; a branch that falls through has no value in Lean"
                            .into(),
                    );
                }
                let cond = self.expr(condition, Mode::Prop, scope)?;
                let (then_scope, else_scope) = guarded(condition, scope);
                let then_code = self.block(&then_stmts, &then_scope, depth + 1)?;
                let else_code = match else_branch {
                    Some(e) => {
                        let mut else_stmts = branch_stmts(e)?;
                        if !always_returns(&else_stmts) {
                            else_stmts.extend_from_slice(rest);
                        }
                        self.block(&else_stmts, &else_scope, depth + 1)?
                    }
                    None => self.block(rest, &else_scope, depth + 1)?,
                };
                Ok(format!(
                    "{pad}if {} then\n{then_code}{pad}else\n{else_code}",
                    cond.text
                ))
            }
            // A final bare expression is the value, as in Rust.
            Stmt::Expr(e) if rest.is_empty() => {
                Ok(format!("{pad}{}\n", self.expr(e, Mode::Value, scope)?.text))
            }
            Stmt::Expr(_) => Err(
                "an expression statement before the end of a pure function has no effect; only `let`, `if`, `return` and a final expression are translated"
                    .into(),
            ),
            Stmt::Assign { .. } => Err(
                "assignment is not translated: Lean values are immutable, and DOL records are shared by reference"
                    .into(),
            ),
            Stmt::For { .. } | Stmt::While { .. } | Stmt::Loop { .. } => Err(
                "a loop needs a termination proof in Lean, which DOL cannot give yet (Lean plan L3.4)"
                    .into(),
            ),
            Stmt::Break | Stmt::Continue => Err("a loop needs a termination proof in Lean".into()),
        }
    }

    // -- expressions --------------------------------------------------------

    /// The type of `e`, when the generator can tell; `None` for a bare
    /// integer literal (and arithmetic of literals), which takes its type
    /// from what is around it.
    fn infer(&self, e: &Expr, scope: &Scope) -> Option<Ty> {
        match e {
            Expr::Literal(Literal::Bool(_)) => Some(Ty::Bool),
            Expr::Literal(Literal::String(_)) => Some(Ty::Str),
            Expr::Literal(_) => None,
            Expr::Identifier(n) => match self.as_member(n, scope) {
                Some(m) => self.infer(&m, scope),
                None => self.name_type(n, scope),
            },
            Expr::Binary { left, op, right } => match op {
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::BitAnd => {
                    self.infer(left, scope).or_else(|| self.infer(right, scope))
                }
                _ => Some(Ty::Bool),
            },
            Expr::Unary {
                op: UnaryOp::Neg,
                operand,
            } => self.infer(operand, scope),
            Expr::Unary { .. } | Expr::Implies { .. } | Expr::Forall(_) | Expr::Exists(_) => {
                Some(Ty::Bool)
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Identifier(f) => self.fns.get(f).map(|i| i.ret.clone()),
                _ => None,
            },
            Expr::Member { object, field } => match self.infer(object, scope)? {
                Ty::Rec(g) => self.gens[&g]
                    .fields
                    .iter()
                    .find(|(n, _)| n == field)
                    .map(|(_, t)| t.clone()),
                _ => None,
            },
            Expr::StructLiteral { type_name, .. } => self.gen_named(type_name).map(Ty::Rec),
            Expr::If {
                then_branch,
                else_branch,
                ..
            } => self
                .infer(then_branch, scope)
                .or_else(|| else_branch.as_ref().and_then(|e| self.infer(e, scope))),
            Expr::Block(b) => b.final_expr.as_ref().and_then(|e| self.infer(e, scope)),
            _ => None,
        }
    }

    /// DOL lexes `e.balance` as one dotted name. When its first segment is
    /// a name in scope, it is field access: `e` then `.balance`.
    fn as_member(&self, n: &str, scope: &Scope) -> Option<Expr> {
        let mut parts = n.split('.');
        let head = parts.next()?;
        if !n.contains('.') || self.name_type(head, scope).is_none() {
            return None;
        }
        let mut e = Expr::Identifier(head.to_string());
        for field in parts {
            e = Expr::Member {
                object: Box::new(e),
                field: field.to_string(),
            };
        }
        Some(e)
    }

    fn name_type(&self, n: &str, scope: &Scope) -> Option<Ty> {
        if let Some(t) = scope.locals.get(n) {
            return Some(t.clone());
        }
        if scope.state {
            if let Some((_, t)) = self.state_vars.iter().find(|(v, _)| v == n) {
                return Some(t.clone());
            }
        }
        self.consts.get(n).cloned()
    }

    fn expr(&self, e: &Expr, mode: Mode, scope: &Scope) -> Result<Code, String> {
        self.expr_with(e, mode, scope, false)
    }

    /// `default_int`: a literal here has no surrounding type, so it is
    /// written with DOL's default, `Int64`, which Lean would make `Nat`.
    fn expr_with(
        &self,
        e: &Expr,
        mode: Mode,
        scope: &Scope,
        default_int: bool,
    ) -> Result<Code, String> {
        // A Bool-valued expression where a Prop is wanted: `b = true`.
        let as_prop = |c: Code| -> Code {
            if mode == Mode::Prop {
                Code::new(format!("{} = true", c.at(prec::CMP + 1)), prec::CMP)
            } else {
                c
            }
        };
        match e {
            Expr::Literal(l) => match l {
                Literal::Int(v) => {
                    let text = v.to_string();
                    if default_int {
                        Ok(Code::new(
                            format!("({text} : {})", self.lean_ty(&DEFAULT_INT)),
                            prec::ATOM,
                        ))
                    } else if *v < 0 {
                        Ok(Code::new(text, prec::NEG))
                    } else {
                        Ok(Code::new(text, prec::ATOM))
                    }
                }
                Literal::Bool(b) => Ok(match mode {
                    Mode::Prop => Code::new(if *b { "True" } else { "False" }, prec::ATOM),
                    Mode::Value => Code::new(if *b { "true" } else { "false" }, prec::ATOM),
                }),
                Literal::String(s) => Ok(Code::new(format!("{s:?}"), prec::ATOM)),
                Literal::Float(_) => Err("floats: Lean's `Float` is opaque to proofs".into()),
                Literal::Char(_) => Err("characters are not translated yet".into()),
                Literal::Null => Err("`null` has no Lean meaning".into()),
            },
            Expr::Identifier(n) if self.as_member(n, scope).is_some() => {
                let m = self.as_member(n, scope).expect("checked");
                self.expr_with(&m, mode, scope, default_int)
            }
            Expr::Identifier(n) => {
                let code = if scope.locals.contains_key(n) || self.consts.contains_key(n) {
                    Code::new(ident(n), prec::ATOM)
                } else if scope.state && self.state_vars.iter().any(|(v, _)| v == n) {
                    Code::new(format!("s.{}", ident(n)), prec::ATOM)
                } else if let (true, Some(why)) = (scope.state, self.state_refused.get(n)) {
                    return Err(format!("`{n}`: {why}"));
                } else if self.fns.contains_key(n) {
                    return Err(format!("`{n}` is a function; it must be called"));
                } else {
                    return Err(format!("`{n}` is not defined in this file"));
                };
                if self.name_type(n, scope) == Some(Ty::Bool) {
                    Ok(as_prop(code))
                } else {
                    Ok(code)
                }
            }
            Expr::Binary { left, op, right } => {
                self.binary(left, *op, right, mode, scope, default_int)
            }
            Expr::Unary { op, operand } => match op {
                UnaryOp::Neg => {
                    let c = self.expr_with(operand, Mode::Value, scope, default_int)?;
                    Ok(Code::new(format!("-{}", c.at(prec::NEG)), prec::NEG))
                }
                UnaryOp::Not => {
                    if self
                        .infer(operand, scope)
                        .is_some_and(|t| matches!(t, Ty::Int { .. }))
                    {
                        return Err("`!` on an integer is not translated".into());
                    }
                    let c = self.expr(operand, Mode::Prop, scope)?;
                    let p = Code::new(format!("¬{}", c.at(prec::NOT)), prec::NOT);
                    Ok(self.prop_in(mode, p))
                }
                _ => Err("quote, reflect and dereference have no Lean meaning".into()),
            },
            Expr::Implies { left, right, .. } => {
                let l = self.expr(left, Mode::Prop, scope)?;
                let r = self.expr(right, Mode::Prop, scope)?;
                let p = Code::new(
                    format!("{} → {}", l.at(prec::IMPLIES + 1), r.at(prec::IMPLIES)),
                    prec::IMPLIES,
                );
                Ok(self.prop_in(mode, p))
            }
            Expr::Forall(_) | Expr::Exists(_) if mode == Mode::Value => {
                Err("a quantifier is a Prop and has no Bool value; use it in a law".into())
            }
            Expr::Forall(q) => self.quantifier("∀", &q.var, &q.type_, &q.body, scope),
            Expr::Exists(q) => self.quantifier("∃", &q.var, &q.type_, &q.body, scope),
            Expr::Call { callee, args } => {
                let Expr::Identifier(f) = callee.as_ref() else {
                    return Err("only calls of a named function are translated".into());
                };
                if scope.current_fn.as_deref() == Some(f.as_str()) {
                    return Err(format!(
                        "`{f}` is recursive; Lean needs a termination proof (Lean plan L3.4)"
                    ));
                }
                let Some(info) = self.fns.get(f) else {
                    return Err(if self.refused_fns.contains(f) {
                        format!("calls `{f}`, which was not translated")
                    } else if self.declared_fns.contains(f) {
                        format!(
                            "calls `{f}`, which is defined later in the file; Lean needs each definition before its use"
                        )
                    } else {
                        format!("calls `{f}`, which is not defined in this file")
                    });
                };
                if args.len() != info.params.len() {
                    return Err(format!(
                        "calls `{f}` with {} arguments; it takes {}",
                        args.len(),
                        info.params.len()
                    ));
                }
                let name = if info.namespace.is_empty() || info.namespace == scope.namespace {
                    ident(f)
                } else {
                    format!("{}.{}", info.namespace, ident(f))
                };
                if args.is_empty() {
                    let c = Code::new(name, prec::ATOM);
                    return Ok(if info.ret == Ty::Bool { as_prop(c) } else { c });
                }
                let mut text = name;
                for a in args {
                    let c = self.expr(a, Mode::Value, scope)?;
                    text.push(' ');
                    text.push_str(&c.at(prec::APP + 1));
                }
                let c = Code::new(text, prec::APP);
                Ok(if info.ret == Ty::Bool { as_prop(c) } else { c })
            }
            Expr::Member { object, field } => {
                let ty = match self.infer(object, scope) {
                    Some(Ty::Rec(g)) => g,
                    _ => {
                        return Err(format!(
                            "`.{field}` on something that is not a translated `gen`"
                        ))
                    }
                };
                let Some((_, fty)) = self.gens[&ty].fields.iter().find(|(n, _)| n == field) else {
                    return Err(format!("`{ty}` has no field `{field}`"));
                };
                let is_bool = *fty == Ty::Bool;
                let o = self.expr(object, Mode::Value, scope)?;
                let c = Code::new(format!("{}.{}", o.at(prec::ATOM), ident(field)), prec::ATOM);
                Ok(if is_bool { as_prop(c) } else { c })
            }
            Expr::StructLiteral { type_name, fields } => {
                let Some(g) = self.gen_named(type_name) else {
                    return Err(format!("`{type_name}` is not a translated `gen`"));
                };
                if self.gens[&g].constrained {
                    return Err(format!(
                        "building a `{type_name}` needs a proof of its `where` constraints, which is not generated yet"
                    ));
                }
                let mut parts = Vec::new();
                for (name, value) in fields {
                    let c = self.expr(value, Mode::Value, scope)?;
                    parts.push(format!("{} := {}", ident(name), c.text));
                }
                Ok(Code::new(
                    format!("({{ {} }} : {})", parts.join(", "), self.gens[&g].lean),
                    prec::ATOM,
                ))
            }
            Expr::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let Some(else_branch) = else_branch else {
                    return Err("an `if` without `else` has no value".into());
                };
                let c = self.expr(condition, Mode::Prop, scope)?;
                let t = self.expr(branch_value(then_branch)?, mode, scope)?;
                let f = self.expr(branch_value(else_branch)?, mode, scope)?;
                Ok(Code::new(
                    format!("if {} then {} else {}", c.text, t.text, f.text),
                    prec::LOWEST,
                ))
            }
            Expr::Block(b) => match (&b.statements[..], &b.final_expr) {
                ([], Some(e)) => self.expr_with(e, mode, scope, default_int),
                _ => Err("a block with statements is not translated as an expression".into()),
            },
            Expr::Cast { .. } => Err("`as` casts are not translated yet".into()),
            Expr::Tuple(_) => Err("tuples are not translated yet".into()),
            Expr::List(_) => Err("lists are not translated yet".into()),
            Expr::Lambda { .. } => Err("closures are not translated yet".into()),
            Expr::Match { .. } => Err("`match` is not translated yet (Lean plan L3.1)".into()),
            Expr::This => Err("`this` is not translated".into()),
            Expr::Try(_) => Err("`?` is not translated".into()),
            Expr::SexBlock(_) => Err("a `sex` block has effects, which are not modelled".into()),
            Expr::Quote(_)
            | Expr::Unquote(_)
            | Expr::QuasiQuote(_)
            | Expr::Eval(_)
            | Expr::Reflect(_)
            | Expr::IdiomBracket { .. } => Err("metaprogramming has no Lean meaning here".into()),
        }
    }

    /// A Prop where `mode` may want a Bool: `decide (p)`.
    fn prop_in(&self, mode: Mode, p: Code) -> Code {
        match mode {
            Mode::Prop => p,
            Mode::Value => Code::new(format!("decide ({})", p.text), prec::APP),
        }
    }

    fn quantifier(
        &self,
        sym: &str,
        var: &str,
        ty: &TypeExpr,
        body: &Expr,
        scope: &Scope,
    ) -> Result<Code, String> {
        let t = self.ty(ty)?;
        let mut inner = scope.clone();
        inner.locals.insert(var.to_string(), t.clone());
        let b = self.expr(body, Mode::Prop, &inner)?;
        Ok(Code::new(
            format!("{sym} {} : {}, {}", ident(var), self.lean_ty(&t), b.text),
            prec::LOWEST,
        ))
    }

    fn binary(
        &self,
        left: &Expr,
        op: BinaryOp,
        right: &Expr,
        mode: Mode,
        scope: &Scope,
        default_int: bool,
    ) -> Result<Code, String> {
        // With no type on either side, Lean would choose `Nat`: fix the left
        // operand to DOL's default instead.
        let untyped = self.infer(left, scope).is_none() && self.infer(right, scope).is_none();
        let arith = |sym: &str, p: u32| -> Result<Code, String> {
            let l = self.expr_with(left, Mode::Value, scope, default_int || untyped)?;
            let r = self.expr(right, Mode::Value, scope)?;
            Ok(Code::new(format!("{} {sym} {}", l.at(p), r.at(p + 1)), p))
        };
        let compare = |sym: &str| -> Result<Code, String> {
            let l = self.expr_with(left, Mode::Value, scope, untyped)?;
            let r = self.expr(right, Mode::Value, scope)?;
            let p = Code::new(
                format!("{} {sym} {}", l.at(prec::CMP + 1), r.at(prec::CMP + 1)),
                prec::CMP,
            );
            Ok(self.prop_in(mode, p))
        };
        let logic = |sym: &str, p: u32| -> Result<Code, String> {
            let l = self.expr(left, Mode::Prop, scope)?;
            let r = self.expr(right, Mode::Prop, scope)?;
            let c = Code::new(format!("{} {sym} {}", l.at(p + 1), r.at(p)), p);
            Ok(self.prop_in(mode, c))
        };
        match op {
            BinaryOp::Add => arith("+", prec::ADD),
            BinaryOp::Sub => arith("-", prec::ADD),
            BinaryOp::Mul => arith("*", prec::MUL),
            BinaryOp::Div | BinaryOp::Mod => {
                let unsigned = matches!(
                    self.infer(left, scope).or_else(|| self.infer(right, scope)),
                    Some(Ty::Int { signed: false, .. })
                );
                let positive = matches!(right, Expr::Literal(Literal::Int(n)) if *n > 0);
                let nonzero = positive || scope.nonzero.contains(right);
                // Lean's signed `/` and `%` truncate like WASM's `div_s` and
                // `rem_s`; only a divisor of 0 or -1 (`MIN / -1`) traps.
                if !unsigned && !positive {
                    return Err(
                        "division: signed division is translated only by a positive constant (`MIN / -1` traps in WASM)"
                            .into(),
                    );
                }
                if !nonzero {
                    return Err(
                        "division: WASM traps on division by zero, but Lean defines `x / 0 = 0`, so the two would disagree; divide by a nonzero constant, or guard the divisor (`if d == 0 { return … }`)"
                            .into(),
                    );
                }
                arith(if op == BinaryOp::Div { "/" } else { "%" }, prec::MUL)
            }
            BinaryOp::Pow => Err("`^` is not translated yet".into()),
            BinaryOp::Eq => compare("="),
            BinaryOp::Ne => compare("≠"),
            BinaryOp::Lt => compare("<"),
            BinaryOp::Le => compare("≤"),
            BinaryOp::Gt => compare(">"),
            BinaryOp::Ge => compare("≥"),
            BinaryOp::And => logic("∧", prec::AND),
            BinaryOp::Or => logic("∨", prec::OR),
            BinaryOp::Implies => logic("→", prec::IMPLIES),
            BinaryOp::BitAnd => {
                match self.infer(left, scope).or_else(|| self.infer(right, scope)) {
                    // On bools `&` evaluates both sides; in pure Lean that is `∧`.
                    Some(Ty::Bool) => logic("∧", prec::AND),
                    Some(Ty::Int { .. }) | None => arith("&&&", prec::BITAND),
                    _ => Err("`&` needs two integers or two bools".into()),
                }
            }
            _ => Err(format!("operator `{op:?}` is not translated")),
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers

fn int(signed: bool, bits: u8) -> Ty {
    Ty::Int { signed, bits }
}

/// The statements of an `if` branch; a final bare expression becomes its
/// last statement, which is the branch's value in tail position.
fn branch_stmts(e: &Expr) -> Result<Vec<Stmt>, String> {
    match e {
        Expr::Block(b) => {
            let mut stmts = b.statements.clone();
            if let Some(last) = &b.final_expr {
                stmts.push(Stmt::Expr((**last).clone()));
            }
            Ok(stmts)
        }
        Expr::If { .. } => Ok(vec![Stmt::Expr(e.clone())]),
        other => Ok(vec![Stmt::Expr(other.clone())]),
    }
}

/// The value of an `if` expression's branch.
fn branch_value(e: &Expr) -> Result<&Expr, String> {
    match e {
        Expr::Block(b) if b.statements.is_empty() => b
            .final_expr
            .as_deref()
            .ok_or_else(|| "an empty branch has no value".to_string()),
        Expr::Block(_) => Err("a branch with statements is not translated as an expression".into()),
        other => Ok(other),
    }
}

/// The scopes of an `if`'s two branches, with what its condition proves
/// nonzero: `d != 0` and `d > 0` in the then branch, `d == 0` in the else
/// branch (and after an early return).
fn guarded(condition: &Expr, scope: &Scope) -> (Scope, Scope) {
    let (mut then_scope, mut else_scope) = (scope.clone(), scope.clone());
    if let Expr::Binary { left, op, right } = condition {
        let zero = |e: &Expr| matches!(e, Expr::Literal(Literal::Int(0)));
        let other = if zero(right) {
            Some((left.as_ref(), false))
        } else if zero(left) {
            Some((right.as_ref(), true))
        } else {
            None
        };
        if let Some((d, flipped)) = other {
            match (op, flipped) {
                (BinaryOp::Eq, _) => else_scope.nonzero.push(d.clone()),
                (BinaryOp::Ne, _) | (BinaryOp::Gt, false) | (BinaryOp::Lt, true) => {
                    then_scope.nonzero.push(d.clone())
                }
                _ => {}
            }
        }
    }
    (then_scope, else_scope)
}

/// Whether every path through `stmts` ends in `return`.
fn always_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Return(_) => true,
        Stmt::Expr(Expr::If {
            then_branch,
            else_branch: Some(else_branch),
            ..
        }) => {
            branch_stmts(then_branch).is_ok_and(|s| always_returns(&s))
                && branch_stmts(else_branch).is_ok_and(|s| always_returns(&s))
        }
        _ => false,
    })
}

fn contains_quantifier(e: &Expr) -> bool {
    match e {
        Expr::Forall(_) | Expr::Exists(_) => true,
        Expr::Binary { left, right, .. } | Expr::Implies { left, right, .. } => {
            contains_quantifier(left) || contains_quantifier(right)
        }
        Expr::Unary { operand, .. } => contains_quantifier(operand),
        Expr::Call { args, .. } => args.iter().any(contains_quantifier),
        _ => false,
    }
}

/// `credit.in_range` is `Credit.InRange`; an undotted name keeps its case
/// when it already starts with a capital (`Escrow`).
fn qualified(name: &str) -> String {
    name.split('.').map(pascal).collect::<Vec<_>>().join(".")
}

fn pascal(s: &str) -> String {
    s.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}

/// Lean's keywords, which a DOL name may be.
const KEYWORDS: &[&str] = &[
    "abbrev",
    "at",
    "attribute",
    "axiom",
    "by",
    "calc",
    "catch",
    "class",
    "def",
    "deriving",
    "do",
    "else",
    "end",
    "example",
    "exists",
    "export",
    "extends",
    "finally",
    "for",
    "forall",
    "from",
    "fun",
    "have",
    "if",
    "import",
    "in",
    "include",
    "inductive",
    "instance",
    "let",
    "local",
    "macro",
    "match",
    "mut",
    "mutual",
    "namespace",
    "nomatch",
    "nofun",
    "notation",
    "omit",
    "opaque",
    "open",
    "private",
    "protected",
    "return",
    "section",
    "set_option",
    "show",
    "structure",
    "syntax",
    "then",
    "theorem",
    "this",
    "try",
    "universe",
    "unless",
    "variable",
    "where",
    "with",
    "Prop",
    "Sort",
    "Type",
];

fn ident(name: &str) -> String {
    if KEYWORDS.contains(&name) {
        format!("«{name}»")
    } else {
        name.to_string()
    }
}

/// A `/-- … -/` doc comment, or nothing for empty docs.
fn doc(text: &str) -> String {
    let text = dedent(text);
    if text.is_empty() {
        String::new()
    } else {
        format!("/-- {} -/\n", escape_doc(&text))
    }
}

fn escape_doc(s: &str) -> String {
    s.replace("-/", "- /")
}

/// Trims a docs block and removes its common indentation.
fn dedent(text: &str) -> String {
    let lines: Vec<&str> = text.trim().lines().collect();
    let indent = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.trim().to_string()
            } else if l.len() >= indent {
                l[indent..].trim_end().to_string()
            } else {
                l.trim().to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
