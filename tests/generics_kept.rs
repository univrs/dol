//! Lean plan L0.8 (roadmap steps L2 and L1): generic parameters are parsed
//! and kept, never skipped: on `fun` (`fun id<T>(x: T) -> T`), on gen and
//! trait declarations, and through lowering into HIR.

use metadol::ast::{Declaration, Statement, TypeParams};
use metadol::hir::HirDecl;
use metadol::lower::lower_file;
use metadol::parse_dol_file;

fn names(tp: &Option<TypeParams>) -> Vec<String> {
    tp.as_ref()
        .map(|tp| tp.params.iter().map(|p| p.name.clone()).collect())
        .unwrap_or_default()
}

const SOURCE: &str = r#"
fun id<T>(x: T) -> T {
    return x
}

docs {
    The identity function.
}

fun pick<K: Hash, V>(key: K, value: V) -> V {
    return value
}

docs {
    Returns the value; K carries a bound.
}

gen box.holder<T> {
    item: T

    fun map<U>(f: U) -> U {
        return f
    }
}

docs {
    A box that holds one item.
}

trait box.container<T> {
    fun is_filled() -> bool
}

docs {
    Something that holds a T.
}
"#;

#[test]
fn generic_fun_parses_and_keeps_its_parameters() {
    let file = parse_dol_file(SOURCE).expect("generic declarations parse");
    let Declaration::Function(id) = &file.declarations[0] else {
        panic!("first declaration is fun id");
    };
    assert_eq!(names(&id.type_params), ["T"]);

    let Declaration::Function(pick) = &file.declarations[1] else {
        panic!("second declaration is fun pick");
    };
    assert_eq!(names(&pick.type_params), ["K", "V"]);
    let k = &pick.type_params.as_ref().unwrap().params[0];
    assert_eq!(k.bounds.len(), 1, "K: Hash keeps its bound");
}

#[test]
fn gen_trait_and_method_generics_are_kept() {
    let file = parse_dol_file(SOURCE).unwrap();
    let Declaration::Gene(gen) = &file.declarations[2] else {
        panic!("third declaration is the gen");
    };
    assert_eq!(names(&gen.type_params), ["T"]);
    let method = gen
        .statements
        .iter()
        .find_map(|s| match s {
            Statement::Function(f) => Some(f),
            _ => None,
        })
        .expect("gen method");
    assert_eq!(names(&method.type_params), ["U"]);

    let Declaration::Trait(tr) = &file.declarations[3] else {
        panic!("fourth declaration is the trait");
    };
    assert_eq!(names(&tr.type_params), ["T"]);
}

#[test]
fn every_parsed_generic_parameter_reaches_hir() {
    let (module, ctx) = lower_file(SOURCE).expect("lowers");
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for decl in &module.decls {
        let (name, params) = match decl {
            HirDecl::Function(f) => (f.name, &f.type_params),
            HirDecl::Type(t) => (t.name, &t.type_params),
            HirDecl::Trait(t) => (t.name, &t.type_params),
            HirDecl::Module(_) => continue,
        };
        let resolve = |s| ctx.symbols.resolve(s).unwrap().to_string();
        found.push((
            resolve(name),
            params.iter().map(|p| resolve(p.name)).collect(),
        ));
    }
    for (decl, want) in [
        ("id", vec!["T"]),
        ("pick", vec!["K", "V"]),
        ("box.holder", vec!["T"]),
        ("box.container", vec!["T"]),
    ] {
        let got = found
            .iter()
            .find(|(n, _)| n == decl)
            .unwrap_or_else(|| panic!("{decl} missing from HIR: {found:?}"));
        assert_eq!(got.1, want, "{decl}");
    }
}
