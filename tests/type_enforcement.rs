//! Type enforcement in the validator (`ValidationOptions { typecheck: true }`,
//! i.e. `dol-check --typecheck`).
//!
//! The "should fail" programs were all accepted before the validator wired the
//! type checker in (`validate_statement_types` was an empty placeholder).

use metadol::parse_dol_file;
use metadol::validator::{validate_file_with_options, FileValidationResult, ValidationOptions};

fn typecheck(source: &str) -> FileValidationResult {
    let file = parse_dol_file(source).expect("test program must parse");
    validate_file_with_options(&file, &ValidationOptions { typecheck: true })
}

fn type_errors(source: &str) -> Vec<String> {
    typecheck(source)
        .all_errors()
        .into_iter()
        .map(|e| e.to_string())
        .filter(|m| m.contains("type"))
        .collect()
}

fn assert_type_error(source: &str, needle: &str) {
    let errors = type_errors(source);
    assert!(
        errors.iter().any(|e| e.contains(needle)),
        "expected a type error containing {needle:?}, got {errors:?}"
    );
}

fn assert_well_typed(source: &str) {
    let result = typecheck(source);
    let errors: Vec<String> = result.all_errors().iter().map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "expected no errors, got {errors:?}");
}

// ---------------------------------------------------------------------------
// Programs that must FAIL type checking
// ---------------------------------------------------------------------------

#[test]
fn rejects_string_default_for_u32_field() {
    assert_type_error(
        r#"
gen counter.state {
  count: u32 = "zero"
  docs { A counter whose default is the wrong type. }
}
"#,
        "count",
    );
}

#[test]
fn rejects_call_with_wrong_argument_type() {
    assert_type_error(
        r#"
fun double(x: i64) -> i64 {
  return x * 2
}

fun caller() -> i64 {
  return double("two")
}
"#,
        "argument",
    );
}

#[test]
fn rejects_undefined_field_type() {
    assert_type_error(
        r#"
gen order.line {
  price: Moneyy
  docs { Refers to a type that is declared nowhere. }
}
"#,
        "Moneyy",
    );
}

#[test]
fn rejects_return_of_wrong_type() {
    assert_type_error(
        r#"
fun is_ready() -> bool {
  return "yes"
}
"#,
        "return type mismatch: expected Bool",
    );
}

#[test]
fn rejects_let_annotation_mismatch() {
    assert_type_error(
        r#"
fun compute() -> i64 {
  let n: i64 = true
  return n
}
"#,
        "type mismatch",
    );
}

#[test]
fn rejects_non_bool_while_condition() {
    assert_type_error(
        r#"
fun spin(n: i64) -> i64 {
  while n {
    n = n - 1
  }
  return n
}
"#,
        "type mismatch",
    );
}

#[test]
fn rejects_wrong_typed_const() {
    assert_type_error(
        r#"
const LIMIT: i32 = "many"
"#,
        "LIMIT",
    );
}

// ---------------------------------------------------------------------------
// Programs that must PASS type checking
// ---------------------------------------------------------------------------

#[test]
fn accepts_well_typed_gene_defaults() {
    assert_well_typed(
        r#"
gen counter.state {
  count: u32 = 0
  label: string = "counter"
  enabled: bool = true
  ratio: f64 = 0.5
  docs { A counter with correctly typed defaults. }
}
"#,
    );
}

#[test]
fn accepts_well_typed_function_calls() {
    assert_well_typed(
        r#"
fun double(x: i64) -> i64 {
  return x * 2
}

fun caller() -> i64 {
  let n: i64 = double(21)
  return n
}
"#,
    );
}

#[test]
fn accepts_user_defined_field_types() {
    assert_well_typed(
        r#"
gen money.amount {
  cents: i64
  docs { An amount of money. }
}

gen order.line {
  price: money.amount
  quantity: u32 = 1
  docs { A line of an order. }
}
"#,
    );
}

#[test]
fn accepts_unresolvable_names_gradually() {
    // Identifiers the validator cannot resolve (builtins, host functions,
    // imports) are typed as unknown rather than rejected.
    assert_well_typed(
        r#"
fun greet(name: string) -> i64 {
  println("hello " + name)
  return 0
}
"#,
    );
}

#[test]
fn types_from_use_imports_are_not_reported_as_undefined() {
    assert_well_typed(
        r#"
use shared.types

gen order.line {
  price: Money
  docs { Money comes from an import the validator cannot resolve. }
}
"#,
    );
}

#[test]
fn typecheck_off_by_default() {
    // Without `typecheck: true` the validator keeps its old behaviour.
    let file = parse_dol_file(
        r#"
gen counter.state {
  count: u32 = "zero"
  docs { Type checking is opt-in. }
}
"#,
    )
    .unwrap();
    let result = validate_file_with_options(&file, &ValidationOptions::default());
    assert!(result.is_valid());
}

// ---------------------------------------------------------------------------
// Deferred: not enforced yet
// ---------------------------------------------------------------------------

#[test]
#[ignore = "deferred: numeric widths and signedness are not enforced; all numeric types are mutually compatible"]
fn rejects_negative_default_for_unsigned_field() {
    assert_type_error(
        r#"
gen counter.state {
  count: u32 = -1
  docs { Negative default for an unsigned field. }
}
"#,
        "count",
    );
}

#[test]
#[ignore = "deferred: field access is untyped (`a.b` infers as unknown)"]
fn rejects_field_access_of_wrong_type() {
    assert_type_error(
        r#"
gen point.xy {
  x: i64
  label: string
  fun bad() -> i64 {
    return this.label
  }
  docs { Returns a string field from an i64 function. }
}
"#,
        "return type mismatch",
    );
}

#[test]
#[ignore = "deferred: generic/user-defined types are not compared structurally (Vec<i64> vs Vec<string>)"]
fn rejects_generic_argument_mismatch() {
    assert_type_error(
        r#"
fun first(xs: Vec<i64>) -> i64 {
  return 0
}

fun caller() -> i64 {
  let names: Vec<string> = ["a"]
  return first(names)
}
"#,
        "argument",
    );
}

// ---------------------------------------------------------------------------
// dol-check --typecheck
// ---------------------------------------------------------------------------

#[cfg(feature = "cli")]
// ---------------------------------------------------------------------------
// Generic functions: type parameters are rigid, as in Rust
// ---------------------------------------------------------------------------
#[test]
fn rejects_generic_call_whose_arguments_disagree() {
    assert_type_error(
        r#"
fun same<T>(a: T, b: T) -> T {
  return a
}
fun main() -> f64 {
  return same(2.5, true)
}
"#,
        "`T` is Float64 in this call",
    );
}

#[test]
fn rejects_comparison_on_unbounded_type_parameter() {
    assert_type_error(
        "fun mx<T>(a: T, b: T) -> T {\n  if a > b {\n    return a\n  }\n  return b\n}\n",
        "needs the bound `T: Ord`",
    );
    assert_type_error(
        "fun eq<T>(a: T, b: T) -> bool {\n  return a == b\n}\n",
        "needs the bound `T: Eq`",
    );
}

#[test]
fn rejects_arithmetic_field_cast_and_call_on_type_parameter() {
    assert_type_error(
        "fun add<T: Ord>(a: T, b: T) -> T {\n  return a + b\n}\n",
        "arithmetic requires numeric types",
    );
    assert_type_error(
        "fun f<T>(a: T) -> i64 {\n  return a as i64\n}\n",
        "cannot cast a value of type parameter `T`",
    );
    assert_type_error(
        "fun f<T>(a: T) -> i64 {\n  return a(1)\n}\n",
        "cannot be called or indexed",
    );
}

#[test]
fn rejects_unsupported_bound_and_unmet_bound() {
    assert_type_error(
        "fun f<T: Comparable>(a: T) -> T {\n  return a\n}\n",
        "unsupported bound `Comparable`",
    );
    assert_type_error(
        r#"
fun mx<T: Ord>(a: T, b: T) -> T {
  if a > b {
    return a
  }
  return b
}
fun main() -> bool {
  return mx(true, false)
}
"#,
        "does not meet the bound `T: Ord`",
    );
}

#[test]
fn accepts_bounded_generic_calls_and_expected_types() {
    assert_well_typed(
        r#"
fun mx<T: Ord>(a: T, b: T) -> T {
  if a > b {
    return a
  }
  return b
}
fun same<T: Eq>(a: T, b: T) -> bool {
  return a == b
}
fun id<T>(x: T) -> T {
  return x
}
fun main() -> u64 {
  let small: u8 = id(5)
  let f: f64 = mx(1.5, 2.5)
  let b: bool = same(true, false)
  return mx(3, 4)
}
"#,
    );
}

// dol-check is built only with the cli feature (Cargo.toml required-features).
#[cfg(feature = "cli")]
mod cli {
    use std::process::{Command, Output};

    const BAD: &str = r#"
gen counter.state {
  count: u32 = "zero"
  docs { A counter whose default is the wrong type. }
}
"#;

    fn dol_check(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_dol-check"))
            .args(args)
            .output()
            .expect("run dol-check")
    }

    #[test]
    fn typecheck_flag_rejects_type_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.dol");
        std::fs::write(&path, BAD).unwrap();
        let path = path.to_str().unwrap();

        let out = dol_check(&["--typecheck", "--ci", path]);
        assert!(!out.status.success(), "type error was accepted");

        // Type checking is opt-in: the same file passes without the flag.
        let out = dol_check(&["--ci", path]);
        assert!(out.status.success());
    }

    #[test]
    fn typecheck_resolves_types_from_sibling_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("money.dol"),
            "gen Money {\n  cents: i64\n  docs { An amount of money. }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("order.dol"),
            "gen OrderLine {\n  price: Money\n  docs { Uses Money from money.dol. }\n}\n",
        )
        .unwrap();
        let dir_path = dir.path().to_str().unwrap();

        let out = dol_check(&["--typecheck", "--ci", dir_path]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );

        // Checked alone, Money is declared nowhere.
        let order = dir.path().join("order.dol");
        let out = dol_check(&["--typecheck", "--ci", order.to_str().unwrap()]);
        assert!(!out.status.success(), "undefined type was accepted");
    }
}

// ---------------------------------------------------------------------------
// `?` follows Rust: an `Option` in a function returning an `Option`, or a
// `Result` in one returning a `Result` with the same error type.
// ---------------------------------------------------------------------------
#[test]
fn rejects_question_mark_outside_a_matching_function() {
    assert_type_error(
        "fun f(x: Option<i64>) -> i64 {\n  let v = x?\n  return v\n}\n",
        "`?` on an `Option` needs a function that returns an `Option`",
    );
    assert_type_error(
        "fun f(x: Result<i64, string>) -> Option<i64> {\n  let v = x?\n  return Some(v)\n}\n",
        "`?` on a `Result` needs a function that returns a `Result`",
    );
    assert_type_error(
        "fun f(x: Result<i64, string>) -> Result<i64, i64> {\n  let v = x?\n  return Ok(v)\n}\n",
        "errors are not converted",
    );
    assert_type_error(
        "fun f(x: i64) -> Option<i64> {\n  let v = x?\n  return Some(v)\n}\n",
        "`?` needs an `Option` or a `Result`",
    );
}

#[test]
fn question_mark_yields_the_inner_type() {
    assert_well_typed(
        "fun f(x: Option<i64>) -> Option<i64> {\n  let v: i64 = x?\n  return Some(v + 1)\n}\n",
    );
    assert_well_typed(
        "fun g(x: Result<i64, string>) -> Result<i64, string> {\n  let v: i64 = x?\n  return Ok(v)\n}\n",
    );
    // The value of `x?` is the inner type, not the `Option`.
    assert_type_error(
        "fun h(x: Option<i64>) -> Option<i64> {\n  let v: bool = x?\n  return Some(1)\n}\n",
        "let v: expected Bool, found Int64",
    );
}

#[test]
fn question_mark_on_a_call_is_checked() {
    assert_type_error(
        "fun half(x: i64) -> Option<i64> {\n  return Some(x / 2)\n}\nfun f(x: i64) -> i64 {\n  let v = half(x)?\n  return v\n}\n",
        "`?` on an `Option` needs a function that returns an `Option`",
    );
    assert_well_typed(
        "fun half(x: i64) -> Option<i64> {\n  return Some(x / 2)\n}\nfun f(x: i64) -> Option<i64> {\n  let v: i64 = half(x)?\n  return half(v)\n}\n",
    );
}
