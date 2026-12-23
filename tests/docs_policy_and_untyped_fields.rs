//! Docs policy and untyped fields (approved 2026-12-23).
//!
//! * A `gen`, `trait`, `rule`, `system` or `evo` must have a `docs` block:
//!   one warning now, an error in 0.9. A `fun` or `const` may have docs; it
//!   is never warned about missing them.
//! * The Rust generator never invents a type for an untyped field.

use metadol::ast::Declaration;
use metadol::codegen::RustCodegen;

fn docs_warnings(src: &str) -> Vec<(String, String)> {
    let file = metadol::parse_dol_file(src).unwrap_or_else(|e| panic!("{e}"));
    file.declarations
        .iter()
        .flat_map(|d| {
            metadol::validate(d)
                .warnings
                .iter()
                .map(|w| w.to_string())
                .filter(|w| w.contains("docs") || w.contains("exegesis"))
                .map(|w| (d.name().to_string(), w))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn an_ontology_declaration_without_docs_gets_one_warning() {
    for src in [
        "gen G {\n    n: i64\n}\n",
        "trait t.t {\n    uses G\n}\n",
        "rule r {\n    n never negative\n}\n",
    ] {
        let w = docs_warnings(src);
        assert_eq!(w.len(), 1, "{src}\n{w:?}");
        assert!(w[0].1.contains("no docs block"), "{w:?}");
        assert!(w[0].1.contains("error in 0.9"), "{w:?}");
    }
}

#[test]
fn a_function_or_const_needs_no_docs() {
    let w = docs_warnings(
        "gen Message {\n    content: string\n}\n\ndocs {\n    A message: what it says.\n}\n\nfun main() -> string {\n    let m = Message { content: \"hi\" }\n    m.content\n}\n\nconst LIMIT: i64 = 5\n",
    );
    assert!(w.is_empty(), "{w:?}");
}

/// Short (but present) docs still get the short-docs warning.
#[test]
fn short_docs_are_still_flagged() {
    let w = docs_warnings("gen G {\n    n: i64\n}\n\ndocs {\n    A G.\n}\n");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].1.contains("unusually short"), "{w:?}");
}

fn gen_rust(src: &str) -> String {
    let file = metadol::parse_dol_file(src).unwrap_or_else(|e| panic!("{e}"));
    let Some(d @ Declaration::Gene(_)) = file.declarations.first() else {
        panic!("not a gen")
    };
    RustCodegen::generate(d)
}

/// Negative oracle: an untyped field never becomes a `String` (or any type).
/// The generated Rust fails to compile, naming the field and the fix.
#[test]
fn an_untyped_field_is_a_compile_error_not_a_string() {
    let code = gen_rust(
        "gen hello.world {\n    message has content\n    sender: string\n}\n\ndocs {\n    D.\n}\n",
    );
    assert!(
        code.contains(
            "compile_error!(\"DOL field `content` has no type; declare it as `content: <type>`\");"
        ),
        "{code}"
    );
    assert!(!code.contains("content: String"), "{code}");
    assert!(code.contains("pub sender: String"), "{code}");
}
