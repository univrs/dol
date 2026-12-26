//! Roadmap L4 (Lean plan L1/L2): DOL to Lean 4.
//!
//! Decisions 2026-12-22: integers keep their exact widths in Lean (`u64` is
//! `UInt64`, wrapping as WASM does, also inside laws); a law becomes
//! `def <law>_stmt : Prop`, proved in a separate Lean file that must prove
//! exactly that name. What the generator cannot translate faithfully it
//! refuses with a note that says why.

use metadol::codegen::LeanCodegen;
use metadol::parse_dol_file;

fn lean(src: &str) -> (String, Vec<String>) {
    let file = parse_dol_file(src).expect("parse");
    let out = LeanCodegen::generate(&file, "test.dol");
    (
        out.source,
        out.notes.iter().map(|n| n.to_string()).collect(),
    )
}

/// Lean source with no notes.
fn clean(src: &str) -> String {
    let (code, notes) = lean(src);
    assert!(notes.is_empty(), "unexpected notes: {notes:?}\n{code}");
    code
}

/// The notes, which must not be empty.
fn refused(src: &str) -> String {
    let (code, notes) = lean(src);
    assert!(!notes.is_empty(), "expected a refusal, got:\n{code}");
    notes.join("\n")
}

const GEN: &str = "gen Account {\n    owner: string\n    balance: u64\n    delta: i32\n    active: bool\n}\n\ndocs {\n    An account.\n}\n";

#[test]
fn a_gen_is_a_structure_with_exact_widths() {
    let code = clean(GEN);
    assert!(
        code.contains("/-- An account. -/\nstructure Account where\n"),
        "{code}"
    );
    for field in [
        "  owner : String\n",
        "  balance : UInt64\n",
        "  delta : Int32\n",
        "  active : Bool\n",
    ] {
        assert!(code.contains(field), "{field}\n{code}");
    }
}

#[test]
fn dotted_names_are_namespaces() {
    let code = clean("gen ledger.account {\n    balance: u64\n}\n\ndocs {\n    A.\n}\n");
    assert!(code.contains("structure Ledger.Account where"), "{code}");
}

#[test]
fn a_pure_function_is_a_def_with_its_branches() {
    let code = clean(
        "fun clamp(n: u64, hi: u64) -> u64 {\n    let k: u64 = n + 1\n    if k <= hi {\n        return k\n    }\n    return hi\n}\n",
    );
    assert!(
        code.contains("def clamp (n : UInt64) (hi : UInt64) : UInt64 :=\n"),
        "{code}"
    );
    assert!(code.contains("let k : UInt64 := n + 1\n"), "{code}");
    assert!(code.contains("if k ≤ hi then\n"), "{code}");
    assert!(code.contains("else\n"), "{code}");
}

#[test]
fn an_unannotated_let_gets_its_dol_type_not_nat() {
    // Lean would make `let k := 5` a `Nat`; DOL makes it an `i64`.
    let code = clean("fun f() -> i64 {\n    let k = 5\n    return k\n}\n");
    assert!(code.contains("let k : Int64 := 5\n"), "{code}");
}

#[test]
fn a_law_is_a_named_statement_over_its_parameters() {
    let code = clean(
        "trait counter.step {\n    fun step(x: i64) -> i64 {\n        return x + 1\n    }\n\n    law grows(x: i64) {\n        x < 100 implies step(x) > x\n    }\n}\n\ndocs {\n    Steps.\n}\n",
    );
    assert!(code.contains("namespace Counter.Step\n"), "{code}");
    assert!(code.contains("def step (x : Int64) : Int64 :=\n"), "{code}");
    assert!(
        code.contains("def grows_stmt : Prop :=\n  ∀ (x : Int64), x < 100 → step x > x\n"),
        "{code}"
    );
    assert!(code.contains("end Counter.Step\n"), "{code}");
}

#[test]
fn bool_values_and_propositions_stay_apart() {
    let code = clean(
        "fun small(x: u8) -> bool {\n    return x < 10 && x != 3\n}\n\ntrait t.small {\n    law l(x: u8) {\n        small(x) || x >= 10\n    }\n}\n\ndocs {\n    T.\n}\n",
    );
    assert!(code.contains("decide (x < 10 ∧ x ≠ 3)"), "{code}");
    assert!(code.contains("small x = true ∨ x ≥ 10"), "{code}");
}

#[test]
fn quantifiers_and_literals_without_a_type_are_i64() {
    let code = clean("trait t.q {\n    law l {\n        forall y: i16. exists z: i16. z == y\n    }\n\n    law m {\n        1 + 2 == 3\n    }\n}\n\ndocs {\n    Q.\n}\n");
    assert!(code.contains("∀ y : Int16, ∃ z : Int16, z = y"), "{code}");
    assert!(code.contains("(1 : Int64) + 2 = 3"), "{code}");
}

#[test]
fn a_record_literal_names_its_type() {
    let code = clean(&format!(
        "{GEN}\nfun open_new(o: string) -> Account {{\n    return Account {{ owner: o, balance: 0, delta: 0, active: true }}\n}}\n"
    ));
    assert!(
        code.contains("({ owner := o, balance := 0, delta := 0, active := true } : Account)"),
        "{code}"
    );
}

#[test]
fn a_rule_is_a_decidable_predicate_over_the_world_state() {
    let code = clean(
        "sex var COUNT: i64 = 0\n\nrule counter.in_range {\n    holds { COUNT >= 0 && COUNT < 10 }\n}\n\ndocs {\n    In range.\n}\n",
    );
    assert!(
        code.contains("structure State where\n  COUNT : Int64\n"),
        "{code}"
    );
    assert!(
        code.contains(
            "def Counter.InRange.holds (s : State) : Prop :=\n  s.COUNT ≥ 0 ∧ s.COUNT < 10\n"
        ),
        "{code}"
    );
    assert!(code.contains("instance Counter.InRange.instDecidable (s : State) : Decidable (Counter.InRange.holds s)"), "{code}");
}

#[test]
fn lean_keywords_are_escaped() {
    let code = clean("fun f(at: i64, end: i64) -> i64 {\n    return at + end\n}\n");
    assert!(code.contains("(«at» : Int64)"), "{code}");
    assert!(code.contains("«at» + «end»"), "{code}");
}

/// Each refusal names the reason, so a reader knows what was not translated.
#[test]
fn what_lean_cannot_model_faithfully_is_refused_with_a_reason() {
    let cases: &[(&str, &str)] = &[
        // WASM traps on division by zero; Lean defines x / 0 = 0.
        ("fun f(a: u64, b: u64) -> u64 {\n    return a / b\n}\n", "division"),
        ("fun f(a: u64, b: u64) -> u64 {\n    return a % b\n}\n", "division"),
        // Lean's Float is opaque to proofs.
        ("fun f(a: f64) -> f64 {\n    return a\n}\n", "f64"),
        // Loops need a termination proof.
        ("fun f(n: i64) -> i64 {\n    let s: i64 = 0\n    while s < n {\n        s = s + 1\n    }\n    return s\n}\n", "loop"),
        // Effects are not modelled yet.
        ("sex fun f() -> i64 {\n    return 1\n}\n", "sex fun"),
        // Recursion needs a termination proof.
        ("fun f(n: i64) -> i64 {\n    if n <= 0 {\n        return 0\n    }\n    return f(n - 1)\n}\n", "recursive"),
        // A call to something this file does not define.
        ("fun f(n: i64) -> i64 {\n    return g(n)\n}\n", "`g`"),
        // A branch that falls through.
        ("fun f(n: i64) -> i64 {\n    if n > 0 {\n        let k: i64 = 1\n    }\n    return n\n}\n", "every branch"),
        // A trait function without a body has nothing to prove laws about.
        ("trait t.a {\n    fun op(x: i64) -> i64\n\n    law l(x: i64) {\n        op(x) == x\n    }\n}\n\ndocs {\n    A.\n}\n", "no body"),
        // `_stmt` is reserved for law statements.
        ("fun a_stmt() -> i64 {\n    return 1\n}\n", "_stmt"),
    ];
    for (src, why) in cases {
        let notes = refused(src);
        assert!(
            notes.contains(why),
            "expected `{why}` in:\n{notes}\nfor:\n{src}"
        );
    }
}

#[test]
fn a_law_over_a_refused_function_is_refused_too() {
    let notes = refused(
        "trait t.d {\n    fun half(x: u64, y: u64) -> u64 {\n        return x / y\n    }\n\n    law l(x: u64, y: u64) {\n        half(x, y) <= x\n    }\n}\n\ndocs {\n    D.\n}\n",
    );
    assert!(notes.contains("law `l`"), "{notes}");
}

/// The committed Lean for the credit escrow trait is exactly what the
/// generator produces; its proofs are in lean/DolLean/Proofs, checked by the
/// Lean CI job. Regenerate with `dol-check --verify examples/traits/credit.escrow.dol`.
#[test]
fn the_committed_escrow_lean_is_current() {
    let src = std::fs::read_to_string("examples/traits/credit.escrow.dol").unwrap();
    let file = parse_dol_file(&src).unwrap();
    let out = LeanCodegen::generate(&file, "examples/traits/credit.escrow.dol");
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let committed = std::fs::read_to_string("lean/DolLean/Gen/Credit/Escrow.lean")
        .expect("lean/DolLean/Gen/Credit/Escrow.lean");
    assert_eq!(
        out.source, committed,
        "regenerate with: dol-check --verify examples/traits/credit.escrow.dol"
    );
}

/// A library's Lean module is named by its `module` header, not its file
/// name, so `principle/change.dol` and a `music/change.dol` can't collide.
#[test]
fn library_modules_are_named_by_their_header() {
    let file =
        parse_dol_file("module principle.change\n\npub fun one() -> u64 {\n    return 1\n}\n")
            .expect("parse");
    let named = LeanCodegen::naming_label(&file, "worlds/lib/principle/change.dol");
    assert_eq!(
        LeanCodegen::module_name(&named),
        "DolLean.Gen.Principle.Change"
    );
    assert_eq!(
        LeanCodegen::module_path(&named),
        "DolLean/Gen/Principle/Change.lean"
    );
    let plain =
        parse_dol_file("gen Escrow {\n    funded: u64\n}\n\ndocs {\n    E.\n}\n").expect("parse");
    assert_eq!(
        LeanCodegen::naming_label(&plain, "examples/traits/credit.escrow.dol"),
        "examples/traits/credit.escrow.dol"
    );
}

#[test]
fn module_names_come_from_the_file_name() {
    assert_eq!(
        LeanCodegen::module_name("examples/traits/credit.escrow.dol"),
        "DolLean.Gen.Credit.Escrow"
    );
    assert_eq!(
        LeanCodegen::module_name("x/my_world.state.dol"),
        "DolLean.Gen.MyWorld.State"
    );
}

/// A final bare expression is the function's value, as in Rust and in DOL's
/// WASM output (also an `if`/`else` whose branches end in one).
#[test]
fn a_final_expression_is_the_value() {
    let code = clean("fun f(x: i64) -> i64 {\n    let y = x + 1\n    y\n}\n");
    assert!(code.contains("let y : Int64 := x + 1\n  y\n"), "{code}");
    let code = clean("fun f(x: i64) -> i64 {\n    if x > 0 {\n        let k = 10\n        k\n    } else {\n        2\n    }\n}\n");
    assert!(
        code.contains("if x > 0 then\n    let k : Int64 := 10\n    k\n  else\n    2\n"),
        "{code}"
    );
    let code = clean("fun f(x: i64) -> i64 {\n    if x > 0 {\n        return 1\n    }\n    x\n}\n");
    assert!(
        code.contains("if x > 0 then\n    1\n  else\n    x\n"),
        "{code}"
    );
}

/// A bare expression before the end has no effect in a pure function; it is
/// still refused, and so is a final `if` without `else`, which has no value.
#[test]
fn a_bare_expression_before_the_end_or_a_final_if_without_else_is_refused() {
    let notes = refused("fun f(x: i64) -> i64 {\n    x + 5\n    return x\n}\n");
    assert!(notes.contains("no effect"), "{notes}");
    let notes = refused("fun f(x: i64) -> i64 {\n    if x > 0 {\n        1\n    }\n}\n");
    assert!(notes.contains("else"), "{notes}");
}

/// Top-level functions live in a namespace named after the file, so a DOL
/// `fun main() -> string` does not collide with Lean's reserved `main`
/// (which must be an `IO` action), nor with another file's functions.
#[test]
fn top_level_functions_are_in_the_file_namespace() {
    let file = parse_dol_file("fun main() -> string {\n    return \"hi\"\n}\n\nfun twice(x: i64) -> i64 {\n    return x + x\n}\n\ntrait t.law {\n    law l(x: i64) {\n        twice(x) == x + x\n    }\n}\n\ndocs {\n    L.\n}\n").unwrap();
    let out = LeanCodegen::generate(&file, "x/hello.dol");
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let code = out.source;
    assert!(
        code.contains("namespace Hello\n\ndef main : String :=\n"),
        "{code}"
    );
    assert!(code.contains("end Hello\n"), "{code}");
    assert!(code.contains("Hello.twice x = x + x"), "{code}");
}

/// Unsigned `/` and `%` translate where the divisor cannot be 0, so WASM
/// cannot trap and Lean's `x / 0 = 0` never comes into play: a nonzero
/// literal, or a divisor an enclosing `if` rules out zero for.
#[test]
fn guarded_unsigned_division_is_translated() {
    for (src, want) in [
        ("fun f(a: u64) -> u64 {\n    return a % 12\n}\n", "a % 12"),
        (
            "fun f(a: u64, b: u64) -> u64 {\n    if b == 0 {\n        return a\n    }\n    return a / b\n}\n",
            "a / b",
        ),
        (
            "fun f(a: u64, b: u64) -> u64 {\n    if b != 0 {\n        return a % b\n    }\n    return 0\n}\n",
            "a % b",
        ),
        (
            "fun f(a: u32, b: u32) -> u32 {\n    if b > 0 {\n        return a % b\n    } else {\n        return 0\n    }\n}\n",
            "a % b",
        ),
    ] {
        let code = clean(src);
        assert!(code.contains(want), "{src}\n{code}");
    }
}

/// Negative oracle: division stays refused wherever the divisor may be 0,
/// and for signed integers, where `MIN / -1` traps in WASM.
#[test]
fn division_that_may_trap_is_still_refused() {
    for src in [
        // the guard is on the other branch
        "fun f(a: u64, b: u64) -> u64 {\n    if b == 0 {\n        return a / b\n    }\n    return a\n}\n",
        // a guard on a different expression
        "fun f(a: u64, b: u64, c: u64) -> u64 {\n    if c == 0 {\n        return a\n    }\n    return a % b\n}\n",
        // `b > 0` proves nothing in the else branch
        "fun f(a: u64, b: u64) -> u64 {\n    if b > 0 {\n        return 0\n    }\n    return a % b\n}\n",
        // literal zero
        "fun f(a: u64) -> u64 {\n    return a / 0\n}\n",
        // signed, even when guarded
        "fun f(a: i64, b: i64) -> i64 {\n    if b == 0 {\n        return a\n    }\n    return a / b\n}\n",
        "fun f(a: i64, b: i64) -> i64 {\n    return a % b\n}\n",
    ] {
        assert!(refused(src).contains("division"), "{src}");
    }
}

const HARMONY_LIB: &str = "module music.harmony\n\npub gen Ratio {\n    num: u64\n    den: u64\n}\n\ndocs {\n    A ratio.\n}\n\npub trait music.harmony {\n    fun same(a: Ratio, b: Ratio) -> bool {\n        return a.num * b.den == b.num * a.den\n    }\n}\n\ndocs {\n    Harmony.\n}\n";

fn with_harmony(src: &str) -> (String, Vec<String>) {
    let file = parse_dol_file(src).expect("parse");
    let lookup =
        |path: &[String]| (path.join(".") == "music.harmony").then(|| HARMONY_LIB.to_string());
    let out = LeanCodegen::generate_with(&file, "worlds/lib/music/rhythm.dol", &lookup);
    (
        out.source,
        out.notes.iter().map(|n| n.to_string()).collect(),
    )
}

/// A library that `use`s another imports its Lean module and refers to its
/// items by their Lean names, so one `Ratio` serves both (music_specs §4).
#[test]
fn use_imports_the_other_library_lean_module() {
    let (code, notes) = with_harmony(
        "module music.rhythm\nuse music.harmony.{ Ratio, same }\n\npub trait music.rhythm {\n    fun locked(r: Ratio) -> bool {\n        return same(r, r)\n    }\n\n    law locks(r: Ratio) {\n        locked(r)\n    }\n}\n\ndocs {\n    Rhythm.\n}\n",
    );
    assert!(notes.is_empty(), "{notes:?}\n{code}");
    assert!(
        code.starts_with("import DolLean.Gen.Music.Harmony\n"),
        "{code}"
    );
    assert!(code.contains("(r : Ratio)"), "{code}");
    assert!(code.contains("Music.Harmony.same r r"), "{code}");
    assert!(
        !code.contains("structure Ratio"),
        "the structure is imported, not redefined:\n{code}"
    );
}

/// Negative oracles: an unknown module, an unknown item, an alias and
/// `generate` without a lookup are refused with a reason.
#[test]
fn use_that_cannot_be_imported_is_refused() {
    let (_, notes) = with_harmony(
        "module m\nuse music.nothing.{ Ratio }\n\npub fun f() -> u64 {\n    return 1\n}\n",
    );
    assert!(notes.join("\n").contains("music.nothing"), "{notes:?}");
    let (_, notes) = with_harmony(
        "module m\nuse music.harmony.{ missing }\n\npub fun f() -> u64 {\n    return 1\n}\n",
    );
    assert!(notes.join("\n").contains("missing"), "{notes:?}");
    let (_, notes) = with_harmony(
        "module m\nuse music.harmony.{ same as eq }\n\npub fun f() -> u64 {\n    return 1\n}\n",
    );
    assert!(notes.join("\n").contains("as"), "{notes:?}");
    assert!(refused(
        "module m\nuse music.harmony.{ same }\n\npub fun f() -> u64 {\n    return 1\n}\n"
    )
    .contains("import"));
}

/// Signed division by a constant translates: Lean's `Int64` `/` and `%`
/// truncate like WASM's `div_s` and `rem_s`. Only `/ -1` (which traps on
/// MIN in WASM) and `0` stay refused.
#[test]
fn signed_division_by_a_safe_constant_is_translated() {
    let code = clean("fun f(a: i32) -> i32 {\n    return a * 60 / 1000 + a % 7\n}\n");
    assert!(code.contains("a * 60 / 1000 + a % 7"), "{code}");
    for src in [
        "fun f(a: i64) -> i64 {\n    return a / -1\n}\n",
        "fun f(a: i64) -> i64 {\n    return a % 0\n}\n",
        "fun f(a: i64, b: i64) -> i64 {\n    if b == 0 {\n        return 0\n    }\n    return a / b\n}\n",
    ] {
        assert!(refused(src).contains("division"), "{src}");
    }
}
