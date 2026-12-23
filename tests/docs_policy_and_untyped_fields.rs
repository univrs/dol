//! Docs policy and untyped fields (approved 2026-12-23; errors from 0.9).
//!
//! * A `gen`, `trait`, `rule`, `system` or `evo` must have a `docs` block:
//!   a validation error. A `fun` or `const` may have docs; it is never
//!   flagged for missing them.
//! * A field always has a type: the untyped `has` forms do not parse, so no
//!   generator ever has to invent one.

use metadol::error::ValidationError;

/// The missing-docs errors of every declaration in `src`.
fn docs_errors(src: &str) -> Vec<(String, String)> {
    let file = metadol::parse_dol_file(src).unwrap_or_else(|e| panic!("{e}"));
    file.declarations
        .iter()
        .flat_map(|d| {
            metadol::validate(d)
                .errors
                .iter()
                .filter(|e| matches!(e, ValidationError::MissingDocs { .. }))
                .map(|e| (d.name().to_string(), e.to_string()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn an_ontology_declaration_without_docs_is_an_error() {
    for (src, kind) in [
        ("gen G {\n    n: i64\n}\n", "gen `G`"),
        ("trait t.t {\n    uses G\n}\n", "trait `t.t`"),
        ("rule r {\n    holds { true }\n}\n", "rule `r`"),
        ("system s @ 1.0.0 {\n    uses G\n}\n", "system `s`"),
        ("evo e @ 0.0.2 > 0.0.1 {\n    adds n: i64\n}\n", "evo `e`"),
    ] {
        let e = docs_errors(src);
        assert_eq!(e.len(), 1, "{src}\n{e:?}");
        assert!(e[0].1.contains(kind), "{e:?}");
        assert!(e[0].1.contains("has no docs block"), "{e:?}");
    }
}

#[test]
fn a_function_or_const_needs_no_docs() {
    let e = docs_errors(
        "gen Message {\n    content: string\n}\n\ndocs {\n    A message: what it says.\n}\n\nfun main() -> string {\n    let m = Message { content: \"hi\" }\n    m.content\n}\n\nconst LIMIT: i64 = 5\n",
    );
    assert!(e.is_empty(), "{e:?}");
}

/// Short (but present) docs are a warning, not an error.
#[test]
fn short_docs_are_a_warning() {
    let file = metadol::parse_dol_file("gen G {\n    n: i64\n}\n\ndocs {\n    A G.\n}\n").unwrap();
    let result = metadol::validate(&file.declarations[0]);
    assert!(result.is_valid(), "{:?}", result.errors);
    assert!(result
        .warnings
        .iter()
        .any(|w| w.to_string().contains("unusually short")));
}

/// Negative oracle: an untyped field never reaches a generator.
#[test]
fn an_untyped_field_does_not_parse() {
    let err = metadol::parse_dol_file(
        "gen hello.world {\n    message has content\n    sender: string\n}\n\ndocs {\n    D.\n}\n",
    )
    .expect_err("an untyped field")
    .to_string();
    assert!(err.contains("Declare a field `content: <type>`"), "{err}");
}
