//! Lean plan L0.7 (roadmap step L2): the validator type-checks every `fun`
//! body by default, without `typecheck: true` / `dol-check --typecheck`.
//! Undefined type names in signatures and fields stay behind the option,
//! since they need every file of a project to be seen.

use metadol::parse_dol_file;
use metadol::validator::{validate_file_with_options, ValidationOptions};

fn default_errors(source: &str) -> Vec<String> {
    let file = parse_dol_file(source).expect("test program must parse");
    validate_file_with_options(&file, &ValidationOptions::default())
        .all_errors()
        .iter()
        .map(|e| e.to_string())
        .collect()
}

#[test]
fn return_text_plus_bool_from_i64_fails_by_default() {
    let errors = default_errors(
        r#"
fun bad() -> i64 {
    return "hello" + true
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type error")),
        "{errors:?}"
    );
}

#[test]
fn a_gen_method_body_is_checked_by_default() {
    let errors = default_errors(
        r#"
gen counter.state {
    counter has value: i64

    fun label() -> i64 {
        return "count"
    }
}

docs {
    A counter whose method returns text where it promises a number.
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type error")),
        "{errors:?}"
    );
}

#[test]
fn calls_to_unresolved_functions_and_types_still_pass_by_default() {
    let errors = default_errors(
        r#"
use math.helpers.{double}

gen graph.store {
    graph has adjacency: SparseMatrix
}

docs {
    Field and call types that live in other files.
}

fun f(x: i64) -> i64 {
    return double(x) + 1
}

docs {
    Calls a function imported from another file.
}
"#,
    );
    let type_errors: Vec<_> = errors.iter().filter(|e| e.contains("type")).collect();
    assert!(type_errors.is_empty(), "{type_errors:?}");
}

#[test]
fn sibling_function_signatures_are_visible_by_default() {
    let errors = default_errors(
        r#"
fun name() -> string {
    return "n"
}

docs {
    Returns text.
}

fun count() -> i64 {
    return name()
}

docs {
    Returns the text of a sibling as a number.
}
"#,
    );
    assert!(
        errors.iter().any(|e| e.contains("type error")),
        "{errors:?}"
    );
}

/// A law is a proposition over its parameters, checked like a `fun` body
/// (roadmap L4: a law must be well typed before it is translated to Lean).
/// Known gap, shared with `fun` bodies: an unresolved name (`y > 0` with no
/// `y`) is `Unknown` in the gradual checker and passes, and so do fields of a
/// `gen` record type. Lean rejects both when it builds the generated code.
#[test]
fn a_law_body_is_checked_by_default() {
    let law = |body: &str| {
        format!(
            "trait counter.rules {{\n    fun step(x: i64) -> i64 {{\n        return x + 1\n    }}\n\n    law l(x: i64) {{\n        {body}\n    }}\n}}\n\ndocs {{\n    Laws.\n}}\n"
        )
    };
    for bad in [
        r#"x <= "ten""#,
        "x + true",
        r#"step(x) == "one""#,
        "step(x, x) > x",
    ] {
        let errors = default_errors(&law(bad));
        assert!(
            errors.iter().any(|e| e.contains("type error")),
            "{bad}: {errors:?}"
        );
    }
    for good in [
        "step(x) > x",
        "x > 0 implies step(x) > 1",
        "forall y: i64. y == y",
    ] {
        assert_eq!(default_errors(&law(good)), Vec::<String>::new(), "{good}");
    }
}
