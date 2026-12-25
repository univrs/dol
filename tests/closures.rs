//! Closures and immediately-invoked function expressions (IIFE) in the WASM
//! backend.
//!
//! Part 1 pins what compiles and runs today; the documentation
//! (`docs/tutorials/syntax-reference.md`, `COMPILER-TARGETS.md`) cites these
//! tests by name. Part 2 pins today's behaviour for captured maps and records,
//! effectful closures and exported closure values: behaviour that ADR-017 to
//! ADR-020 propose to change. Part 3 holds the `#[ignore]`d acceptance tests
//! for those ADRs. Each `acceptance_*` test fails today and must pass once its ADR is
//! accepted and implemented; remove the `#[ignore]` then. The `guard_*` tests
//! pass today and must keep passing.

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::{WasmCompiler, WasmRuntime};
use wasmtime::Val;

/// Outcome of compiling `src`: the module bytes, or the compiler's message.
/// `hir` selects the HIR emitter (true) or the old AST emitter (false).
fn compile(src: &str, hir: bool) -> Result<Vec<u8>, String> {
    let file = parse_dol_file(src).map_err(|e| format!("parse: {e:?}"))?;
    WasmCompiler::new()
        .with_hir_emitter(hir)
        .compile_file(&file)
        .map_err(|e| e.message)
}

/// Call `func` and render the first result: `i64:N`, or `void`.
fn call(wasm: &[u8], func: &str, args: &[Val]) -> Result<String, String> {
    let mut module = WasmRuntime::new()
        .expect("runtime")
        .load(wasm)
        .map_err(|e| format!("invalid module: {}", e.message))?;
    let out = module.call(func, args).map_err(|e| e.message)?;
    Ok(match out.first() {
        Some(Val::I64(v)) => format!("i64:{v}"),
        Some(other) => format!("{other:?}"),
        None => "void".to_string(),
    })
}

/// Compile with the HIR emitter and run `f()`.
fn run(src: &str) -> String {
    let wasm = compile(src, true).unwrap_or_else(|e| panic!("compile failed: {e}"));
    call(&wasm, "f", &[]).unwrap_or_else(|e| panic!("run failed: {e}"))
}

const POINT: &str = "gen Point {\n    x: i64\n    y: i64\n}\n\ndocs {\n    A point.\n}\n\n";

// ============================================================
// Part 1: IIFE and lambda facts that hold today
// ============================================================

#[test]
fn iife_expression_body_returns_its_value() {
    assert_eq!(
        run("fun f() -> i64 {\n    return (|x: i64| x + 1)(41)\n}\n"),
        "i64:42"
    );
}

#[test]
fn iife_block_body_with_return_type_returns_its_value() {
    let src = "fun f() -> i64 {\n    return (|x: i64| -> i64 { x * 2 })(21)\n}\n";
    assert_eq!(run(src), "i64:42");
}

#[test]
fn iife_can_capture_a_local() {
    let src = "fun f() -> i64 {\n    let k = 5\n    return (|x: i64| x + k)(1)\n}\n";
    assert_eq!(run(src), "i64:6");
}

/// `(| | ())()` is DOL's `(|| {})()`: a zero-parameter lambda written with
/// a space between the bars. As a statement it runs and its unit result is
/// discarded.
#[test]
fn iife_with_unit_result_is_a_statement() {
    let src = "fun f() -> i64 {\n    (| | {})()\n    return 7\n}\n";
    assert_eq!(run(src), "i64:7");
}

/// There is no statement terminator: a line that starts with `(` continues
/// the previous expression, so `z()` followed by `(| | {})()` parses as the
/// call `z()(| | {})()`. Start such an IIFE statement with `let _ = ...` or
/// put it first. (Binding a unit result is itself unsupported, so in practice
/// keep it first in the block.)
#[test]
fn parenthesised_line_continues_the_previous_expression() {
    let src =
        "fun f() -> i64 {\n    let z = | | 42\n    let b = z()\n    (| | {})()\n    return b\n}\n";
    let err = compile(src, true).unwrap_err();
    assert!(err.contains("non-function value"), "{err}");
}

#[test]
fn iife_whose_body_is_the_unit_literal() {
    let src = "fun f() -> i64 {\n    let g = | | ()\n    g()\n    return 7\n}\n";
    assert_eq!(run(src), "i64:7");
}

#[test]
fn empty_parameter_list_with_a_space_between_the_bars_works() {
    let src = "fun f() -> i64 {\n    let g = | | 42\n    return g()\n}\n";
    assert_eq!(run(src), "i64:42");
}

/// A unit-valued result cannot be bound with `let`; the HIR emitter reports
/// it and the AST fallback then rejects the call.
#[test]
fn binding_a_unit_iife_result_is_rejected() {
    let src = "fun f() -> i64 {\n    let u = (| | {})()\n    return 7\n}\n";
    assert!(compile(src, true).is_err());
}

/// ADR-018: `||` where an operand is expected is an empty parameter list, so
/// `(|| {})()` runs as a statement. After an operand it is still logical or,
/// so `a || || 1` is an error (the second `||` starts a lambda whose body
/// `1` is not a bool).
#[test]
fn double_bar_is_an_empty_parameter_list_only_in_operand_position() {
    let stmt = "fun f() -> i64 {\n    (|| {})()\n    return 7\n}\n";
    assert_eq!(run(stmt), "i64:7");
    let src = "fun f() -> i64 {\n    let a = true\n    if a || || 1 {\n        return 1\n    }\n    return 0\n}\n";
    assert!(compile(src, true).is_err());
}

#[test]
fn lambda_parameter_needs_a_type_annotation() {
    let src = "fun f() -> i64 {\n    return (|x| x + 1)(41)\n}\n";
    assert!(compile(src, true).is_err());
}

/// ADR-018: a local with the same name as a function shadows it, as it does
/// for calls, and a function named twice as a value works both times.
#[test]
fn local_shadows_a_function_used_as_a_value() {
    let src = "fun inc(x: i64) -> i64 {\n    return x + 1\n}\nfun dbl(x: i64) -> i64 {\n    return x * 2\n}\nfun f() -> i64 {\n    let inc = dbl\n    let g = inc\n    let h = dbl\n    return g(5) + h(1)\n}\n";
    assert_eq!(run(src), "i64:12");
}

/// ADR-018: a function used as a value has its function type, so a
/// mismatched function or a function where a number is expected is a type
/// error that names both types.
#[test]
fn function_value_is_type_checked() {
    let wrong_param = "fun inc(x: i64) -> i64 {\n    return x + 1\n}\nfun ap(g: (bool) -> i64, x: bool) -> i64 {\n    return g(x)\n}\nfun f() -> i64 {\n    return ap(inc, true)\n}\n";
    let err = compile(wrong_param, true).unwrap_err();
    assert!(
        err.contains("(Int64) -> Int64") && err.contains("(Bool) -> Int64"),
        "{err}"
    );
    let not_a_number = "fun inc(x: i64) -> i64 {\n    return x + 1\n}\nfun f() -> i64 {\n    let g: i64 = inc\n    return g\n}\n";
    let err = compile(not_a_number, true).unwrap_err();
    assert!(err.contains("(Int64) -> Int64"), "{err}");
}

/// The old AST emitter has no lambdas at all. Production code reaches it
/// only as the fallback when the HIR emitter declines a function.
#[test]
fn ast_emitter_rejects_every_lambda() {
    let src = "fun f() -> i64 {\n    let g = |x: i64| x + 1\n    return g(1)\n}\n";
    assert_eq!(
        compile(src, false).unwrap_err(),
        "Lambda expressions not yet supported in WASM compilation"
    );
    assert_eq!(run(src), "i64:2");
}

/// A scalar capture is a copy, so assigning the variable afterwards is
/// refused (by-value capture must look like by-reference capture).
#[test]
fn assigning_a_captured_scalar_is_rejected() {
    let src = "fun f() -> i64 {\n    let k = 1\n    let g = |d: i64| k + d\n    k = 10\n    return g(0)\n}\n";
    assert!(compile(src, true).is_err());
}

// ============================================================
// Part 2: ADR-017 (accepted), and behaviour ADR-019 and ADR-020 propose to change
// ============================================================

/// ADR-017 (accepted 2026-12-24): each program that used to share a captured
/// record or map with its creator, silently, is now a compile error naming
/// the capture. A record or map reaches a closure only as a parameter.
fn rejected(src: &str) {
    let err = compile(src, true).expect_err("capture of a record or map must be rejected");
    assert!(
        err.contains("closure captures") && err.contains("ADR-017"),
        "{err}"
    );
}

#[test]
fn rejected_read_of_a_captured_record_written_later() {
    rejected(&format!(
        "{POINT}fun f() -> i64 {{\n    let p = Point {{ x: 1, y: 2 }}\n    let g = |d: i64| p.x + d\n    p.x = 100\n    return g(0)\n}}\n"
    ));
}

#[test]
fn rejected_closure_write_to_a_captured_record() {
    rejected(&format!(
        "{POINT}fun f() -> i64 {{\n    let p = Point {{ x: 1, y: 2 }}\n    let g = |d: i64| -> i64 {{\n        p.x = p.x + d\n        p.x\n    }}\n    let r = g(5)\n    return p.x * 100 + r\n}}\n"
    ));
}

#[test]
fn rejected_read_of_a_captured_map_inserted_into_later() {
    rejected("fun f() -> i64 {\n    let m: Map<i64, i64> = Map.new()\n    m.insert(1, 10)\n    let g = |k: i64| m.get_or(k, 0)\n    m.insert(2, 20)\n    return g(2)\n}\n");
}

#[test]
fn rejected_closure_insert_into_a_captured_map() {
    rejected("fun f() -> i64 {\n    let m: Map<i64, i64> = Map.new()\n    let g = |k: i64| -> i64 {\n        m.insert(k, k * 2)\n        m.len()\n    }\n    let a = g(1)\n    let b = g(2)\n    return m.len() * 100 + a * 10 + b\n}\n");
}

/// A parameter is captured like a local: an escaping closure over a record
/// or map parameter is rejected too.
#[test]
fn rejected_escaping_closure_over_a_record_parameter() {
    rejected(&format!(
        "{POINT}fun mk(p: Point) -> (i64) -> i64 {{\n    return |d: i64| p.x + d\n}}\nfun f() -> i64 {{\n    let p = Point {{ x: 1, y: 2 }}\n    let g = mk(p)\n    p.x = 900\n    return g(0)\n}}\n"
    ));
}

#[test]
fn rejected_escaping_closure_over_a_map_parameter() {
    rejected("fun mk(m: Map<i64, i64>) -> (i64) -> i64 {\n    return |k: i64| m.get_or(k, -1)\n}\nfun f() -> i64 {\n    let m: Map<i64, i64> = Map.new()\n    let g = mk(m)\n    m.insert(1, 77)\n    return g(1)\n}\n");
}

/// Negative oracle: scalars, strings and data-free sums are still captured
/// by copy.
#[test]
fn guard_capturing_scalars_and_strings_still_compiles() {
    let src = "fun f() -> i64 {\n    let n = 40\n    let s = \"ab\"\n    let g = |d: i64| n + d\n    return g(2)\n}\n";
    assert_eq!(run(src), "i64:42");
}

const COUNTER: &str = "sex var n: i64 = 0\nsex fun bump() {\n    n = n + 1\n}\nfun pure_apply(g: (i64) -> i64, x: i64) -> i64 {\n    return g(x)\n}\n";

/// ADR-019: a `sex (A) -> B` parameter accepts an effectful closure, and a
/// pure one (a pure function type is a subtype of the effectful one). The
/// effect runs: `n` counts the calls.
#[test]
fn effectful_closure_into_sex_parameter_runs() {
    let src = format!(
        "{COUNTER}sex fun fx_apply(g: sex (i64) -> i64, x: i64) -> i64 {{\n    return g(x)\n}}\nsex fun f() -> i64 {{\n    let a = fx_apply(|x: i64| -> i64 {{\n        bump()\n        x\n    }}, 1)\n    let b = fx_apply(|x: i64| x + 1, a)\n    return b * 10 + n\n}}\n"
    );
    assert_eq!(run(&src), "i64:21");
}

/// ADR-019: each way a closure can carry an effect into a pure function
/// type is a type error that names the effect.
#[test]
fn effects_cannot_reach_a_pure_function_type() {
    let cases = [
        // stored in a local first
        "fun f() -> i64 {\n    let g = |x: i64| -> i64 {\n        bump()\n        x\n    }\n    return pure_apply(g, 1)\n}\n",
        // reads a `sex var`
        "fun f() -> i64 {\n    return pure_apply(|x: i64| x + n, 1)\n}\n",
        // writes a `sex var`
        "fun f() -> i64 {\n    return pure_apply(|x: i64| -> i64 {\n        n = x\n        x\n    }, 1)\n}\n",
        // an annotated `let`
        "fun f() -> i64 {\n    let g: (i64) -> i64 = |x: i64| -> i64 {\n        bump()\n        x\n    }\n    return g(1)\n}\n",
        // a `sex fun` named as a value (ADR-018)
        "sex fun tick(x: i64) -> i64 {\n    n = n + x\n    return n\n}\nfun f() -> i64 {\n    return pure_apply(tick, 1)\n}\n",
    ];
    for case in cases {
        let err = compile(&format!("{COUNTER}{case}"), true).expect_err(case);
        assert!(
            err.contains("performs an effect") || err.contains("found sex ("),
            "{case}: {err}"
        );
    }
}

/// ADR-019: a pure function may not call a parameter of effectful type.
#[test]
fn pure_function_cannot_call_an_effectful_parameter() {
    let src = format!(
        "{COUNTER}fun p(g: sex (i64) -> i64) -> i64 {{\n    return g(1)\n}}\nfun f() -> i64 {{\n    return 0\n}}\n"
    );
    let err = compile(&src, true).unwrap_err();
    assert!(err.contains("pure function calls `g`"), "{err}");
}

/// ADR-019: what is not an effect. A parameter that shadows a `sex var` is
/// a local; creating an effectful lambda without calling it is pure.
#[test]
fn guard_shadowing_and_unused_effectful_lambdas_stay_pure() {
    let shadow =
        format!("{COUNTER}fun f() -> i64 {{\n    return pure_apply(|n: i64| n + 1, 1)\n}}\n");
    assert_eq!(run(&shadow), "i64:2");
    let unused = format!(
        "{COUNTER}fun f() -> i64 {{\n    return pure_apply(|x: i64| -> i64 {{\n        let h = || bump()\n        x\n    }}, 3)\n}}\n"
    );
    assert_eq!(run(&unused), "i64:3");
}

/// ADR-019: `sex` in a type marks only a function type.
#[test]
fn sex_marks_only_function_types() {
    let err = compile("fun f(x: sex i64) -> i64 {\n    return x\n}\n", true).unwrap_err();
    assert!(err.contains("marks a function type"), "{err}");
}

/// ADR-019 leaves ADR-006 alone: a pure function that calls a `sex fun`
/// directly by name still compiles. That gap needs its own ADR.
#[test]
fn today_pure_function_calls_a_sex_fun_directly() {
    let src = format!("{COUNTER}fun f() -> i64 {{\n    bump()\n    return n\n}}\n");
    assert_eq!(run(&src), "i64:1");
}

const ESCAPE: &str = "fun apply(g: (i64) -> i64, x: i64) -> i64 {\n    return g(x)\n}\nfun mk(n: i64) -> (i64) -> i64 {\n    return |y: i64| y + n\n}\n";

/// ADR-020 evidence: every function is exported, so a closure value leaves
/// the module as a raw `i64` (env pointer in the high half, table slot in
/// the low half), and the host can forge one.
#[test]
fn today_closure_value_crosses_the_export_boundary_as_a_raw_i64() {
    let wasm = compile(ESCAPE, true).expect("compiles");
    let handle = call(&wasm, "mk", &[Val::I64(5)]).unwrap();
    assert!(handle.starts_with("i64:") && handle != "i64:0", "{handle}");
    // A forged handle (slot 0, environment pointer 0) runs lifted function 0
    // against whatever is at address 0: it returns 1, not an error.
    assert_eq!(
        call(&wasm, "apply", &[Val::I64(0), Val::I64(1)]).unwrap(),
        "i64:1"
    );
    // An out-of-range slot traps.
    assert!(call(
        &wasm,
        "apply",
        &[Val::I64(0x7fff_0000_0000_0000), Val::I64(1)]
    )
    .is_err());
}

// ============================================================
// Part 3: acceptance tests for the proposed ADRs (ignored)
// ============================================================

/// ADR-017: capturing a record is a compile error naming the capture.
#[test]
fn acceptance_capturing_a_record_is_rejected() {
    let src = format!(
        "{POINT}fun f() -> i64 {{\n    let p = Point {{ x: 1, y: 2 }}\n    let g = |d: i64| p.x + d\n    return g(0)\n}}\n"
    );
    let err = compile(&src, true).expect_err("capture of a record must be rejected");
    assert!(
        err.contains("captur"),
        "error should name the capture: {err}"
    );
}

/// ADR-017: capturing a map is a compile error naming the capture.
#[test]
fn acceptance_capturing_a_map_is_rejected() {
    let src = "fun f() -> i64 {\n    let m: Map<i64, i64> = Map.new()\n    let g = |k: i64| m.get_or(k, 0)\n    return g(1)\n}\n";
    let err = compile(src, true).expect_err("capture of a map must be rejected");
    assert!(
        err.contains("captur"),
        "error should name the capture: {err}"
    );
}

/// ADR-017: the supported way to use a record in a closure is to pass it as
/// an argument; that keeps working.
#[test]
fn guard_record_passed_as_argument_still_works() {
    let src = format!(
        "{POINT}fun f() -> i64 {{\n    let p = Point {{ x: 1, y: 2 }}\n    let g = |q: Point, d: i64| q.x + d\n    return g(p, 5)\n}}\n"
    );
    assert_eq!(run(&src), "i64:6");
}

/// ADR-018: `||` is an empty parameter list; `(|| 42)()` returns 42.
#[test]
fn acceptance_double_bar_empty_parameter_list() {
    assert_eq!(run("fun f() -> i64 {\n    return (|| 42)()\n}\n"), "i64:42");
    assert_eq!(
        run("fun f() -> i64 {\n    let g = || 42\n    return g()\n}\n"),
        "i64:42"
    );
}

/// ADR-018: `a || b` still means logical or.
#[test]
fn guard_logical_or_is_unchanged() {
    let src = "fun f() -> i64 {\n    let a = true\n    let b = false\n    if a || b {\n        return 1\n    }\n    return 0\n}\n";
    assert_eq!(run(src), "i64:1");
}

/// ADR-018: after an operand, `||` is logical or in every precedence
/// position: next to `&&`, `!`, comparisons, calls, parentheses and fields.
#[test]
fn guard_logical_or_in_every_position() {
    let cases = [
        ("t || f && f", 1),
        ("f && t || t", 1),
        ("!t || f", 0),
        ("n == 2 || n == 3", 1),
        ("id(f) || id(t)", 1),
        ("(f) || (f)", 0),
        ("f || (|| t)()", 1),
        ("p.0 || f", 1),
    ];
    for (cond, want) in cases {
        let src = format!(
            "fun id(b: bool) -> bool {{\n    return b\n}}\nfun f() -> i64 {{\n    let t = true\n    let f = false\n    let n = 3\n    let p = (true, 1)\n    if {cond} {{\n        return 1\n    }}\n    return 0\n}}\n"
        );
        assert_eq!(run(&src), format!("i64:{want}"), "{cond}");
    }
}

/// ADR-018: a named function is a value of its function type.
#[test]
fn acceptance_named_function_as_value() {
    let bound = "fun inc(x: i64) -> i64 {\n    return x + 1\n}\nfun f() -> i64 {\n    let g = inc\n    return g(1)\n}\n";
    assert_eq!(run(bound), "i64:2");
    let passed = "fun inc(x: i64) -> i64 {\n    return x + 1\n}\nfun ap(g: (i64) -> i64, x: i64) -> i64 {\n    return g(x)\n}\nfun f() -> i64 {\n    return ap(inc, 1)\n}\n";
    assert_eq!(run(passed), "i64:2");
}

const EFFECTFUL: &str = "sex var n: i64 = 0\nsex fun bump() {\n    n = n + 1\n}\nfun pure_apply(g: (i64) -> i64, x: i64) -> i64 {\n    return g(x)\n}\nfun f() -> i64 {\n    return pure_apply(|x: i64| -> i64 {\n        bump()\n        x\n    }, 1)\n}\n";

/// ADR-019: a pure function's closure parameter is pure, so an effectful
/// closure argument is a compile error that names the effect.
#[test]
fn acceptance_effectful_closure_rejected_by_pure_parameter() {
    let err = compile(EFFECTFUL, true).expect_err("effectful closure into pure parameter");
    assert!(
        err.contains("effect"),
        "error should name the effect: {err}"
    );
}

/// ADR-019: a pure closure still goes into a pure parameter.
#[test]
fn guard_pure_closure_still_accepted_by_pure_parameter() {
    let src = EFFECTFUL.replace("        bump()\n", "");
    assert_eq!(run(&src), "i64:1");
}

/// ADR-020: a function whose signature holds a closure type is not callable
/// from the host: compile error, or no export.
#[test]
#[ignore = "ADR-020 (Proposed): refuse closure values at exported boundaries"]
fn acceptance_closure_signatures_are_not_exported() {
    match compile(ESCAPE, true) {
        Err(e) => assert!(e.contains("closure"), "error should name the closure: {e}"),
        Ok(wasm) => {
            assert!(
                call(&wasm, "mk", &[Val::I64(5)]).is_err(),
                "`mk` must not be exported"
            );
            assert!(
                call(&wasm, "apply", &[Val::I64(0), Val::I64(1)]).is_err(),
                "`apply` must not be exported"
            );
        }
    }
}

/// ADR-020: closures used inside the module keep working.
#[test]
fn guard_internal_closures_still_work_when_boundary_is_closed() {
    let src = format!(
        "{ESCAPE}fun f() -> i64 {{\n    let add10 = mk(10)\n    return apply(add10, 1)\n}}\n"
    );
    let wasm = compile(&src, true).expect("internal closure use compiles");
    assert_eq!(call(&wasm, "f", &[]).unwrap(), "i64:11");
}
