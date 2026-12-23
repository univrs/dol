//! Roadmap step L1: a parsed `pub` is never dropped on the way to HIR.

use metadol::ast::Visibility;
use metadol::hir::HirDecl;
use metadol::lower::lower_file;

const SOURCE: &str = r#"
pub fun open() -> i64 {
    return 1
}

docs {
    A public function.
}

fun closed() -> i64 {
    return 2
}

docs {
    A private function.
}

pub gen box.holder {
    item: i64
}

docs {
    A public gen.
}

pub trait box.container {
    fun is_filled() -> bool
}

docs {
    A public trait.
}

pub const LIMIT: i64 = 10
"#;

#[test]
fn every_parsed_pub_reaches_hir() {
    let (module, ctx) = lower_file(SOURCE).expect("lowers");
    let mut seen = Vec::new();
    for decl in &module.decls {
        let (name, vis) = match decl {
            HirDecl::Function(f) => (f.name, f.visibility),
            HirDecl::Type(t) => (t.name, t.visibility),
            HirDecl::Trait(t) => (t.name, t.visibility),
            HirDecl::Module(m) => (m.name, m.visibility),
        };
        seen.push((ctx.symbols.resolve(name).unwrap().to_string(), vis));
    }
    for (name, want) in [
        ("open", Visibility::Public),
        ("closed", Visibility::Private),
        ("box.holder", Visibility::Public),
        ("box.container", Visibility::Public),
        ("LIMIT", Visibility::Public),
    ] {
        let got = seen
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("{name} missing from HIR: {seen:?}"));
        assert_eq!(got.1, want, "{name}");
    }
}
