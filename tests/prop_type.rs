//! Lean plan L0.6 (roadmap step L2): `prop` is a type apart from `bool`.
//! `forall`, `exists` and `implies` are `prop`; a `bool` may be used where a
//! `prop` is expected, but a `prop` becomes a `bool` only through `decide`.
//! Checked through the validator's default `fun` body check (L0.7).

use metadol::parse_dol_file;
use metadol::validator::{validate_file_with_options, ValidationOptions};

fn type_errors(body: &str) -> Vec<String> {
    let source = format!("{body}\n\ndocs {{\n    Test function.\n}}\n");
    let file = parse_dol_file(&source).expect("test program must parse");
    validate_file_with_options(&file, &ValidationOptions::default())
        .all_errors()
        .iter()
        .map(|e| e.to_string())
        .filter(|e| e.contains("type"))
        .collect()
}

fn ok(body: &str) {
    let errors = type_errors(body);
    assert!(errors.is_empty(), "expected no type errors, got {errors:?}");
}

fn fails_mentioning(body: &str, needle: &str) {
    let errors = type_errors(body);
    assert!(
        errors.iter().any(|e| e.contains(needle)),
        "expected a type error mentioning {needle:?}, got {errors:?}"
    );
}

// bool -> prop: allowed

#[test]
fn quantifiers_are_props() {
    ok("fun all_eq() -> prop {\n    return forall x: i64. x == x\n}");
    ok("fun some_pos() -> prop {\n    return exists x: i64. x > 0\n}");
}

#[test]
fn a_bool_is_accepted_where_a_prop_is_expected() {
    ok("fun lift(b: bool) -> prop {\n    return b\n}");
    ok("fun both(p: prop, b: bool) -> prop {\n    return p && b\n}");
}

#[test]
fn implies_is_a_prop() {
    ok("fun rule(a: bool, c: bool) -> prop {\n    return a implies c\n}");
}

// prop -> bool: only through decide

#[test]
fn a_prop_returned_as_bool_fails_and_names_decide() {
    fails_mentioning(
        "fun all_eq() -> bool {\n    return forall x: i64. x == x\n}",
        "decide",
    );
    fails_mentioning(
        "fun rule(a: bool, c: bool) -> bool {\n    return a implies c\n}",
        "decide",
    );
}

#[test]
fn a_prop_is_not_an_if_condition() {
    fails_mentioning(
        "fun pick(p: prop) -> i64 {\n    if p {\n        return 1\n    }\n    return 0\n}",
        "decide",
    );
}

#[test]
fn logic_over_a_prop_stays_a_prop() {
    fails_mentioning(
        "fun both(p: prop, b: bool) -> bool {\n    return p && b\n}",
        "decide",
    );
    fails_mentioning("fun neg(p: prop) -> bool {\n    return !p\n}", "decide");
}

#[test]
fn decide_turns_a_prop_into_a_bool() {
    ok("fun all_eq() -> bool {\n    return decide(forall x: i64. x == x)\n}");
    ok("fun pick(p: prop) -> i64 {\n    if decide(p) {\n        return 1\n    }\n    return 0\n}");
}

#[test]
fn prop_is_a_builtin_type_name_under_typecheck() {
    let source =
        "fun all_eq() -> prop {\n    return forall x: i64. x == x\n}\n\ndocs {\n    Test function.\n}\n";
    let file = parse_dol_file(source).unwrap();
    let errors: Vec<String> =
        validate_file_with_options(&file, &ValidationOptions { typecheck: true })
            .all_errors()
            .iter()
            .map(|e| e.to_string())
            .collect();
    assert!(errors.is_empty(), "{errors:?}");
}
