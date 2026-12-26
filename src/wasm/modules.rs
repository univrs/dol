//! # `use` resolution for the WASM path (ADR-015)
//!
//! [`resolve_file`] reads an entry file, loads the modules its `use`
//! declarations name, and returns one [`DolFile`] that
//! [`WasmCompiler::compile_file`](super::WasmCompiler::compile_file)
//! compiles.
//!
//! * `use a.b.{ x, y as z }` loads `a/b.dol`, looked up first in the entry
//!   file's directory, then in `<repo>/worlds/lib` (the nearest ancestor of
//!   the entry file that has a `worlds/lib` directory). The file must start
//!   with `module a.b`. [`resolve_source`] does the same without a file
//!   system, for the browser compiler: modules come from a bundle of sources
//!   keyed by path (`a/b.dol`).
//! * Only brace lists are accepted; an imported item must be `pub`, as in
//!   Rust. A library may hold `trait`s: their `fun`s are module items,
//!   importable when the trait is `pub`, and their `law`s stay in the library
//!   for `dol-check --verify`. A module's `sex var`s are never importable: its state is reached
//!   through its functions.
//! * Only what is used is merged: each imported item, and what it needs from
//!   its own module, transitively. A library declaration is renamed to its
//!   qualified name (`ui::text::draw_int`), so a helper never clashes with
//!   the app; the app's references to an imported name are rewritten to
//!   match. Host imports (bodiless `sex fun`) keep their names, and identical
//!   ones are merged.
//! * Errors name the file and line of the `use`: an unknown module or item, a
//!   header that does not match the path, an import cycle, a name defined
//!   twice (rename one with `as`), a private item, and registry, git or URL
//!   sources (not resolvable before MISSION64 G6).

use super::WasmError;
use crate::ast::{
    Declaration, DolFile, Expr, FunctionDecl, ImportSource, Pattern, Purity, Statement, Stmt,
    TypeExpr, UseDecl, UseItems, Visibility,
};
use crate::transform::visitor::{walk_expr_mut, walk_pattern_mut, walk_stmt_mut, MutVisitor};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Read `entry`, resolve its `use` declarations, and return the merged file:
/// the imported declarations first (dependencies before their users), then
/// the entry file's own.
pub fn resolve_file(entry: &Path) -> Result<DolFile, WasmError> {
    let source = std::fs::read_to_string(entry)
        .map_err(|e| WasmError::new(format!("{}: {e}", entry.display())))?;
    let dir = entry
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let lookup = Lookup::Disk {
        lib_root: lib_root(&dir),
        entry_dir: dir,
    };
    resolve(&entry.display().to_string(), &source, lookup)
}

/// [`resolve_file`] without a file system, for the browser compiler. `name`
/// is the entry file's name in messages; `modules` holds every module the
/// entry may load, by path with `/` (`ui/frame.dol` for `use ui.frame.{…}`),
/// as `worlds/lib` and the entry's directory would hold them. The result is
/// the same as resolving the same files on disk.
pub fn resolve_source<S: std::hash::BuildHasher>(
    name: &str,
    source: &str,
    modules: &HashMap<String, String, S>,
) -> Result<DolFile, WasmError> {
    let find = |key: &str| modules.get(key).map(String::as_str);
    resolve(name, source, Lookup::Memory(&find))
}

fn resolve(shown: &str, source: &str, lookup: Lookup<'_>) -> Result<DolFile, WasmError> {
    let mut file = crate::parse_dol_file(source)
        .map_err(|e| WasmError::new(format!("{shown}: parse error: {e:?}")))?;
    if file.uses.is_empty() {
        return Ok(file);
    }
    let mut r = Resolver {
        lookup,
        modules: HashMap::new(),
        loading: Vec::new(),
        emitted: HashSet::new(),
        out: Vec::new(),
        host: HashMap::new(),
    };
    let own: HashSet<String> = file
        .declarations
        .iter()
        .map(|d| d.name().to_string())
        .collect();
    let imports = r.imports_of(shown, &file.uses, &own)?;
    let mut decls = std::mem::take(&mut file.declarations);
    for d in &mut decls {
        let mut used = Vec::new();
        rename_decl(d, &imports, &mut used);
        // A host import the app declares too: keep the app's.
        if let Declaration::Function(f) = d {
            if is_host_import(f) {
                r.host.insert(f.name.clone(), (**f).clone());
            }
        }
    }
    let mut merged = std::mem::take(&mut r.out);
    // Host imports a library declares and the app does not.
    let app_hosts: HashSet<String> = decls
        .iter()
        .filter_map(|d| match d {
            Declaration::Function(f) if is_host_import(f) => Some(f.name.clone()),
            _ => None,
        })
        .collect();
    merged.retain(|d| match d {
        Declaration::Function(f) if is_host_import(f) => !app_hosts.contains(&f.name),
        _ => true,
    });
    merged.append(&mut decls);
    file.declarations = merged;
    file.uses.clear();
    Ok(file)
}

/// The items of a library module. A `trait`'s `fun`s become module items,
/// importable when the trait is `pub`, and its `law`s stay in the library
/// for `dol-check --verify` (ADR-015 amendment, 2026-12-25). Anything other
/// than functions, constants, `gen`s, `sex var`s and such traits is an
/// error, as is a name defined twice.
fn library_items(shown: &str, decls: Vec<Declaration>) -> Result<Vec<Declaration>, WasmError> {
    let mut out = Vec::new();
    for d in decls {
        match d {
            Declaration::Function(_)
            | Declaration::Const(_)
            | Declaration::Gene(_)
            | Declaration::SexVar(_) => out.push(d),
            Declaration::Trait(t) => {
                if t.type_params.is_some() {
                    return Err(WasmError::new(format!(
                        "{shown}: trait `{}`: a generic trait cannot be imported yet",
                        t.name
                    )));
                }
                for st in t.statements {
                    let Statement::Function(mut f) = st else {
                        return Err(WasmError::new(format!(
                            "{shown}: trait `{}`: a library trait holds `fun`s and `law`s only",
                            t.name
                        )));
                    };
                    f.visibility = t.visibility;
                    out.push(Declaration::Function(f));
                }
            }
            other => {
                return Err(WasmError::new(format!(
                    "{shown}: `{}`: a library module holds functions, constants, `gen`s, \
                     `sex var`s and traits only",
                    other.name()
                )));
            }
        }
    }
    let mut seen = HashSet::new();
    for d in &out {
        if !seen.insert(d.name().to_string()) {
            return Err(WasmError::new(format!(
                "{shown}: `{}` is defined twice in the module",
                d.name()
            )));
        }
    }
    Ok(out)
}

/// `<ancestor>/worlds/lib` for the nearest ancestor of `dir` that has one.
fn lib_root(dir: &Path) -> Option<PathBuf> {
    let start = dir.canonicalize().ok()?;
    start
        .ancestors()
        .map(|a| a.join("worlds").join("lib"))
        .find(|p| p.is_dir())
}

fn is_host_import(f: &FunctionDecl) -> bool {
    f.purity == Purity::Sex && f.body.is_empty()
}

/// The qualified name of `name` in module `path`: `ui::text::draw_int`.
fn qualified(path: &[String], name: &str) -> String {
    format!("{}::{}", path.join("::"), name)
}

/// A loaded module.
struct Module {
    shown: String,
    decls: Vec<Declaration>,
    /// Its own names and its imports, each to the name it has in the merged
    /// file.
    names: HashMap<String, String>,
}

/// Where modules come from.
enum Lookup<'a> {
    /// The entry file's directory, then `worlds/lib`.
    Disk {
        lib_root: Option<PathBuf>,
        entry_dir: PathBuf,
    },
    /// A bundle of sources by path (`ui/frame.dol`).
    Memory(&'a dyn Fn(&str) -> Option<&'a str>),
}

impl Lookup<'_> {
    /// The source of module `path`, and the name to show for it.
    fn find(&self, path: &[String]) -> Result<(String, String), WasmError> {
        let dotted = path.join(".");
        match self {
            Lookup::Disk {
                lib_root,
                entry_dir,
            } => {
                let rel: PathBuf = path.iter().collect::<PathBuf>().with_extension("dol");
                let mut looked = vec![entry_dir.join(&rel)];
                if let Some(lib) = lib_root {
                    looked.push(lib.join(&rel));
                }
                let Some(file_path) = looked.iter().find(|p| p.is_file()) else {
                    return Err(WasmError::new(format!(
                        "unknown module `{dotted}` (looked for {})",
                        looked
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(" and ")
                    )));
                };
                let shown = file_path.display().to_string();
                let source = std::fs::read_to_string(file_path)
                    .map_err(|e| WasmError::new(format!("{shown}: {e}")))?;
                Ok((shown, source))
            }
            Lookup::Memory(find) => {
                let key = format!("{}.dol", path.join("/"));
                match find(&key) {
                    Some(source) => Ok((key, source.to_string())),
                    None => Err(WasmError::new(format!(
                        "unknown module `{dotted}` (no `{key}` among the bundled sources)"
                    ))),
                }
            }
        }
    }
}

struct Resolver<'a> {
    lookup: Lookup<'a>,
    /// Loaded modules by dotted path
    modules: HashMap<String, Module>,
    /// Modules being loaded (cycle detection)
    loading: Vec<String>,
    /// Qualified names already merged
    emitted: HashSet<String>,
    /// Merged library declarations, dependencies first
    out: Vec<Declaration>,
    /// Host imports by name, to merge identical ones
    host: HashMap<String, FunctionDecl>,
}

impl Resolver<'_> {
    /// Resolve the `use` declarations of a file whose own names are `own`:
    /// each imported local name to its merged name. Merges the items.
    fn imports_of(
        &mut self,
        shown: &str,
        uses: &[UseDecl],
        own: &HashSet<String>,
    ) -> Result<HashMap<String, String>, WasmError> {
        let mut map = HashMap::new();
        for u in uses {
            let at = |msg: String| WasmError::new(format!("{shown}:{}: {msg}", u.span.line));
            let dotted = u.path.join(".");
            match &u.source {
                ImportSource::Local => {}
                ImportSource::Registry { org, package, .. } => {
                    return Err(at(format!(
                        "`use @{org}/{package}`: registry imports cannot be resolved before \
                         MISSION64 G6; put the module in the entry directory or worlds/lib"
                    )));
                }
                ImportSource::Git { .. } | ImportSource::Https { .. } => {
                    return Err(at(format!(
                        "`use {dotted}`: git and URL imports are not resolved when compiling \
                         to WASM"
                    )));
                }
            }
            if u.alias.is_some() || u.visibility != Visibility::Private {
                return Err(at(format!(
                    "`use {dotted}`: write the items to import, `use {dotted}.{{ name }}`; \
                     `pub use` and module aliases are not supported"
                )));
            }
            let items = match &u.items {
                UseItems::Named(items) => items,
                UseItems::All => {
                    return Err(at(format!(
                        "`use {dotted}.*`: name each item, `use {dotted}.{{ name }}`"
                    )));
                }
                UseItems::Single => {
                    return Err(at(format!(
                        "`use {dotted}`: name the items to import, `use {dotted}.{{ name }}`"
                    )));
                }
            };
            self.load(&u.path).map_err(|e| at(e.message))?;
            for item in items {
                let local = item.alias.clone().unwrap_or_else(|| item.name.clone());
                if own.contains(&local) || map.contains_key(&local) {
                    return Err(at(format!(
                        "`{local}` is defined twice: rename the import with `as`"
                    )));
                }
                let merged = self.export(&dotted, &item.name).map_err(at)?;
                map.insert(local, merged);
            }
        }
        Ok(map)
    }

    /// Load module `path` (and its own imports), once.
    fn load(&mut self, path: &[String]) -> Result<(), WasmError> {
        let dotted = path.join(".");
        if self.modules.contains_key(&dotted) {
            return Ok(());
        }
        if let Some(i) = self.loading.iter().position(|m| *m == dotted) {
            let mut cycle = self.loading[i..].to_vec();
            cycle.push(dotted);
            return Err(WasmError::new(format!(
                "import cycle: {}",
                cycle.join(" -> ")
            )));
        }
        let (shown, source) = self.lookup.find(path)?;
        let file = crate::parse_dol_file(&source)
            .map_err(|e| WasmError::new(format!("{shown}: parse error: {e:?}")))?;
        match &file.module {
            Some(m) if m.path == path => {}
            Some(m) => {
                return Err(WasmError::new(format!(
                    "{shown} declares `module {}`, but is imported as `{dotted}`",
                    m.path.join(".")
                )));
            }
            None => {
                return Err(WasmError::new(format!(
                    "{shown} must start with `module {dotted}`"
                )));
            }
        }
        let mut file = file;
        file.declarations = library_items(&shown, std::mem::take(&mut file.declarations))?;
        let own: HashSet<String> = file
            .declarations
            .iter()
            .map(|d| d.name().to_string())
            .collect();
        self.loading.push(dotted.clone());
        let imports = self.imports_of(&shown, &file.uses, &own);
        self.loading.pop();
        let mut names = imports?;
        for d in &file.declarations {
            let n = d.name().to_string();
            let merged = match d {
                Declaration::Function(f) if is_host_import(f) => n.clone(),
                _ => qualified(path, &n),
            };
            names.insert(n, merged);
        }
        self.modules.insert(
            dotted,
            Module {
                shown,
                decls: file.declarations,
                names,
            },
        );
        Ok(())
    }

    /// The merged name of `pub` item `name` of loaded module `module`,
    /// merging it on first use.
    fn export(&mut self, module: &str, name: &str) -> Result<String, String> {
        let m = &self.modules[module];
        let Some(d) = m.decls.iter().find(|d| d.name() == name) else {
            return Err(format!("no item `{name}` in module `{module}`"));
        };
        let public = matches!(d.visibility(), Visibility::Public | Visibility::PubSpirit);
        if matches!(d, Declaration::SexVar(_)) {
            return Err(format!(
                "`{name}` is a `sex var` of `{module}`: a module's state is reached through \
                 its functions"
            ));
        }
        let host = matches!(d, Declaration::Function(f) if is_host_import(f));
        if !public && !host {
            return Err(format!(
                "`{name}` is private to `{module}`: mark it `pub` to import it"
            ));
        }
        self.emit(module, name).map_err(|e| e.message)?;
        Ok(self.modules[module].names[name].clone())
    }

    /// Merge declaration `name` of `module`, renamed, after what it uses.
    fn emit(&mut self, module: &str, name: &str) -> Result<(), WasmError> {
        let m = &self.modules[module];
        let merged = m.names[name].clone();
        if !self.emitted.insert(format!("{module}#{merged}")) {
            return Ok(());
        }
        let mut d = m
            .decls
            .iter()
            .find(|d| d.name() == name)
            .cloned()
            .expect("a module's own name");
        let mut used = Vec::new();
        rename_decl(&mut d, &m.names, &mut used);
        let own: Vec<String> = used
            .into_iter()
            .filter(|u| m.decls.iter().any(|d| d.name() == u))
            .collect();
        let shown = m.shown.clone();
        for u in own {
            if u != name {
                self.emit(module, &u)?;
            }
        }
        if let Declaration::Function(f) = &d {
            if is_host_import(f) {
                if let Some(prev) = self.host.get(&f.name) {
                    if prev
                        .params
                        .iter()
                        .map(|p| &p.type_ann)
                        .ne(f.params.iter().map(|p| &p.type_ann))
                        || prev.return_type != f.return_type
                    {
                        return Err(WasmError::new(format!(
                            "{shown}: host import `{}` is declared with another signature \
                             elsewhere",
                            f.name
                        )));
                    }
                    return Ok(());
                }
                self.host.insert(f.name.clone(), (**f).clone());
            }
        }
        self.out.push(d);
        Ok(())
    }
}

/// Rename the references to `names` in `d` (and `d` itself, if it is one of
/// them), recording each name referenced in `used`. A local binding of the
/// same name hides it.
fn rename_decl(d: &mut Declaration, names: &HashMap<String, String>, used: &mut Vec<String>) {
    let mut r = Renamer {
        names,
        locals: Vec::new(),
        used,
    };
    match d {
        Declaration::Function(f) | Declaration::Action(f) => {
            if let Some(n) = names.get(&f.name) {
                f.name = n.clone();
            }
            r.function(f);
        }
        Declaration::Const(c) => {
            if let Some(n) = names.get(&c.name) {
                c.name = n.clone();
            }
            if let Some(t) = &mut c.type_ann {
                r.ty(t);
            }
            r.visit_expr(&mut c.value);
        }
        Declaration::SexVar(v) => {
            if let Some(n) = names.get(&v.name) {
                v.name = n.clone();
            }
            if let Some(t) = &mut v.type_ann {
                r.ty(t);
            }
            if let Some(e) = &mut v.value {
                r.visit_expr(e);
            }
        }
        Declaration::Gene(g) => {
            if let Some(n) = names.get(&g.name) {
                g.name = n.clone();
            }
            if let Some(p) = &mut g.extends {
                if let Some(n) = names.get(p.as_str()) {
                    r.used.push(p.clone());
                    *p = n.clone();
                }
            }
            for s in &mut g.statements {
                match s {
                    Statement::HasField(f) => {
                        r.ty(&mut f.type_);
                        if let Some(e) = &mut f.default {
                            r.visit_expr(e);
                        }
                        if let Some(e) = &mut f.constraint {
                            r.visit_expr(e);
                        }
                    }
                    Statement::Function(f) => r.function(f),
                    _ => {}
                }
            }
        }
        // Roles, actions' norms, rules: the entry file's own; their
        // expressions may call imported functions.
        _ => {
            r.visit_declaration(d);
        }
    }
}

struct Renamer<'a> {
    names: &'a HashMap<String, String>,
    /// Local names of the function being renamed (hide module names)
    locals: Vec<HashSet<String>>,
    used: &'a mut Vec<String>,
}

impl Renamer<'_> {
    fn local(&self, n: &str) -> bool {
        self.locals.iter().any(|s| s.contains(n))
    }

    /// The renamed form of `name`, whole or by its first segment
    /// (`Shape.Dot`), unless a local hides it.
    fn rename(&mut self, name: &mut String) {
        let head = name.split('.').next().unwrap_or(name).to_string();
        if self.local(&head) {
            return;
        }
        if let Some(n) = self.names.get(&head) {
            self.used.push(head.clone());
            *name = format!("{n}{}", &name[head.len()..]);
        }
    }

    fn ty(&mut self, t: &mut TypeExpr) {
        match t {
            TypeExpr::Named(n) => self.rename(n),
            TypeExpr::Generic { name, args } => {
                self.rename(name);
                for a in args {
                    self.ty(a);
                }
            }
            TypeExpr::Function {
                params,
                return_type,
                ..
            } => {
                for p in params {
                    self.ty(p);
                }
                self.ty(return_type);
            }
            TypeExpr::Tuple(ts) => {
                for a in ts {
                    self.ty(a);
                }
            }
            TypeExpr::Enum { variants } => {
                for v in variants {
                    for (_, t) in &mut v.fields {
                        self.ty(t);
                    }
                    for t in &mut v.tuple_types {
                        self.ty(t);
                    }
                }
            }
            TypeExpr::Never => {}
        }
    }

    fn function(&mut self, f: &mut FunctionDecl) {
        let mut scope: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
        let mut c = Locals(&mut scope);
        for s in &f.body {
            c.stmt(s);
        }
        self.locals.push(scope);
        for p in &mut f.params {
            self.ty(&mut p.type_ann);
        }
        if let Some(t) = &mut f.return_type {
            self.ty(t);
        }
        for s in &mut f.body {
            self.visit_stmt(s);
        }
        self.locals.pop();
    }
}

impl MutVisitor for Renamer<'_> {
    fn visit_expr(&mut self, e: &mut Expr) {
        match e {
            Expr::Identifier(n) => self.rename(n),
            Expr::StructLiteral { type_name, .. } => self.rename(type_name),
            Expr::Cast { target_type, .. } => self.ty(target_type),
            Expr::Lambda {
                params,
                return_type,
                ..
            } => {
                for (_, t) in params.iter_mut() {
                    if let Some(t) = t {
                        self.ty(t);
                    }
                }
                if let Some(t) = return_type {
                    self.ty(t);
                }
            }
            _ => {}
        }
        walk_expr_mut(self, e);
    }

    fn visit_stmt(&mut self, s: &mut Stmt) {
        if let Stmt::Let {
            type_ann: Some(t), ..
        } = s
        {
            self.ty(t);
        }
        walk_stmt_mut(self, s);
    }

    fn visit_pattern(&mut self, p: &mut Pattern) {
        match p {
            Pattern::Constructor { name, .. } => self.rename(name),
            Pattern::Identifier(name) if name.contains('.') => self.rename(name),
            _ => {}
        }
        walk_pattern_mut(self, p);
    }
}

/// Collects the names a function body binds.
struct Locals<'a>(&'a mut HashSet<String>);

impl Locals<'_> {
    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { name, value, .. } => {
                self.0.insert(name.clone());
                self.expr(value);
            }
            Stmt::For {
                binding,
                iterable,
                body,
            } => {
                self.0.insert(binding.clone());
                self.expr(iterable);
                for s in body {
                    self.stmt(s);
                }
            }
            Stmt::While { condition, body } => {
                self.expr(condition);
                for s in body {
                    self.stmt(s);
                }
            }
            Stmt::Loop { body } => {
                for s in body {
                    self.stmt(s);
                }
            }
            Stmt::Assign { value, .. } | Stmt::Expr(value) | Stmt::Return(Some(value)) => {
                self.expr(value)
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Lambda { params, body, .. } => {
                for (n, _) in params {
                    self.0.insert(n.clone());
                }
                self.expr(body);
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for a in arms {
                    self.pattern(&a.pattern);
                    self.expr(&a.body);
                }
            }
            Expr::Block(b) | Expr::SexBlock(b) => {
                for s in &b.statements {
                    self.stmt(s);
                }
                if let Some(f) = &b.final_expr {
                    self.expr(f);
                }
            }
            Expr::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition);
                self.expr(then_branch);
                if let Some(e) = else_branch {
                    self.expr(e);
                }
            }
            _ => {}
        }
    }

    fn pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Identifier(n) if !n.contains('.') => {
                self.0.insert(n.clone());
            }
            Pattern::Constructor { fields, .. } => {
                for f in fields {
                    self.pattern(f);
                }
            }
            Pattern::Tuple(ps) | Pattern::Or(ps) => {
                for p in ps {
                    self.pattern(p);
                }
            }
            _ => {}
        }
    }
}
