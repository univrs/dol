//! Roadmap L3, RFC 0007: `holds { … }` checks in a `rule` compile into the
//! world. A world calls `check_rules(tick)` in its commit loop; a broken rule
//! is a VCIL v3 `0x8001` event in the log the compiler gives the world.

#![cfg(feature = "wasm")]

use metadol::ast::Declaration;
use metadol::wasm::WasmCompiler;
use metadol::{parse_dol_file, parse_file_all};
use wasmtime::{Caller, Engine, Extern, Instance, Linker, Module, Store};

const COUNTER: &str = r#"
sex var COUNT: i64 = 0
sex var TICK: i64 = 0

rule counter.nonnegative {
    holds { COUNT >= 0 }
}

docs {
    The counter never goes below zero.
}

rule counter.bounded {
    holds { COUNT <= 3 }
    holds { COUNT != 99 }
}

docs {
    The counter stays at or below three. It breaks on purpose at tick 4.
}

sex fun tick() -> i32 {
    COUNT = COUNT + 1
    TICK = TICK + 1
    check_rules(TICK)
    return 0
}
"#;

#[test]
fn holds_clauses_are_parsed() {
    let decls = parse_file_all(COUNTER).expect("parses");
    let rules: Vec<_> = decls
        .iter()
        .filter_map(|d| match d {
            Declaration::Constraint(r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].checks.len(), 1);
    assert_eq!(rules[1].checks.len(), 2);
}

/// 0.9: a rule must check something; prose beside a check is an error.
#[test]
fn a_rule_without_a_check_or_with_prose_is_rejected() {
    for src in [
        "rule counter.prose {\n}\n\ndocs {\n    D.\n\n  count never wraps\n}\n",
        "rule counter.prose {\n}\n\ndocs {\n    D.\n}\n",
        "rule c.b {\n    holds { COUNT <= 3 }\n}\n\ndocs {\n    D.\n\n  count never overflows\n}\n",
    ] {
        assert!(parse_file_all(src).is_err(), "accepted: {src}");
    }
}

fn compile(src: &str) -> Vec<u8> {
    let file = parse_dol_file(src).expect("parses");
    let mut c = WasmCompiler::new();
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

fn compile_err(src: &str) -> String {
    let file = parse_dol_file(src).expect("parses");
    let mut c = WasmCompiler::new();
    match c.compile_file(&file) {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    }
}

/// A test host whose `host_rule_check(i)` runs the i-th `dol_rule.` export
/// (sorted by bytes), as RFC 0007 §6 describes.
fn instance(wasm: &[u8]) -> (Store<Vec<String>>, Instance) {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm).expect("valid module");
    let mut rules: Vec<String> = module
        .exports()
        .map(|e| e.name().to_string())
        .filter(|n| n.starts_with("dol_rule."))
        .collect();
    rules.sort();
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(
            "vudo_world_v1",
            "host_rule_check",
            |mut c: Caller<'_, Vec<String>>, i: i32| -> i32 {
                let Some(name) = c.data().get(i as usize).cloned() else {
                    return -2;
                };
                let f = c.get_export(&name).and_then(Extern::into_func).unwrap();
                // 1 holds, 0 violated; anything else is a failure (2)
                match f.typed::<(), i32>(&c).unwrap().call(&mut c, ()) {
                    Ok(0) => 0,
                    Ok(1) => 1,
                    _ => 2,
                }
            },
        )
        .unwrap();
    let mut store = Store::new(&engine, rules);
    let inst = linker.instantiate(&mut store, &module).expect("links");
    (store, inst)
}

/// (tick, kind, aux, subject) of a log record.
type Rec = (u64, u16, u16, u32);

/// The world's log bytes and its records.
fn log(store: &mut Store<Vec<String>>, inst: &Instance) -> (Vec<u8>, Vec<Rec>) {
    let ptr = inst
        .get_typed_func::<(), i32>(&mut *store, "input_log_ptr")
        .unwrap()
        .call(&mut *store, ())
        .unwrap() as usize;
    let len = inst
        .get_typed_func::<(), i32>(&mut *store, "input_log_len")
        .unwrap()
        .call(&mut *store, ())
        .unwrap() as usize;
    let mem = inst.get_memory(&mut *store, "memory").unwrap();
    let bytes = mem.data(&*store)[ptr..ptr + len].to_vec();
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(len, 48 + 32 * count, "length matches the header's count");
    let recs = (0..count)
        .map(|i| {
            let r = &bytes[48 + 32 * i..80 + 32 * i];
            (
                u64::from_le_bytes(r[0..8].try_into().unwrap()),
                u16::from_le_bytes(r[8..10].try_into().unwrap()),
                u16::from_le_bytes(r[10..12].try_into().unwrap()),
                u32::from_le_bytes(r[12..16].try_into().unwrap()),
            )
        })
        .collect();
    (bytes, recs)
}

#[test]
fn checked_rules_are_exported_in_byte_order_with_the_log_exports() {
    let wasm = compile(COUNTER);
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm).unwrap();
    let mut rules: Vec<String> = module
        .exports()
        .map(|e| e.name().to_string())
        .filter(|n| n.starts_with("dol_rule."))
        .collect();
    rules.sort();
    assert_eq!(
        rules,
        ["dol_rule.counter.bounded", "dol_rule.counter.nonnegative"]
    );
    for name in [
        "input_log_ptr",
        "input_log_len",
        "vcil_record_event",
        "tick",
    ] {
        assert!(module.get_export(name).is_some(), "exports {name}");
    }
    let imports: Vec<_> = module
        .imports()
        .map(|i| (i.module().to_string(), i.name().to_string()))
        .collect();
    assert!(
        imports.contains(&("vudo_world_v1".into(), "host_rule_check".into())),
        "{imports:?}"
    );
}

#[test]
fn a_broken_rule_is_logged_at_the_exact_tick_and_the_world_keeps_running() {
    let (mut store, inst) = instance(&compile(COUNTER));
    let tick = inst.get_typed_func::<(), i32>(&mut store, "tick").unwrap();
    for _ in 0..5 {
        assert_eq!(tick.call(&mut store, ()).unwrap(), 0);
    }
    let (bytes, recs) = log(&mut store, &inst);
    assert_eq!(&bytes[0..4], b"VCIL");
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 3, "version 3");
    assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 32, "record size");
    // one `none` input record per tick; counter.bounded (index 0) breaks
    // at ticks 4 and 5
    assert_eq!(
        recs,
        vec![
            (1, 0, 0, 0),
            (2, 0, 0, 0),
            (3, 0, 0, 0),
            (4, 0, 0, 0),
            (4, 0x8001, 0, 0),
            (5, 0, 0, 0),
            (5, 0x8001, 0, 0),
        ]
    );
}

#[test]
fn the_same_world_without_the_break_records_no_event() {
    let src = COUNTER.replace("COUNT <= 3", "COUNT <= 100");
    let (mut store, inst) = instance(&compile(&src));
    let tick = inst.get_typed_func::<(), i32>(&mut store, "tick").unwrap();
    for _ in 0..5 {
        tick.call(&mut store, ()).unwrap();
    }
    let (_, recs) = log(&mut store, &inst);
    assert_eq!(recs.len(), 5);
    assert!(recs.iter().all(|r| r.1 == 0), "{recs:?}");
}

#[test]
fn vcil_record_event_validates_like_the_runtime() {
    let (mut store, inst) = instance(&compile(COUNTER));
    let tick = inst.get_typed_func::<(), i32>(&mut store, "tick").unwrap();
    tick.call(&mut store, ()).unwrap();
    let rec = inst
        .get_typed_func::<(i32, i32, i32, i32, i32, i32), i32>(&mut store, "vcil_record_event")
        .unwrap();
    // a rule failure the host records: trap, subject 1
    assert_eq!(rec.call(&mut store, (0x8002, 1, 1, 0, 0, 0)).unwrap(), 0);
    // not an event kind / unknown kind / bad aux: INVALID_ARGUMENT
    assert_eq!(rec.call(&mut store, (2, 0, 0, 0, 0, 0)).unwrap(), -2);
    assert_eq!(rec.call(&mut store, (0x8009, 0, 0, 0, 0, 0)).unwrap(), -2);
    assert_eq!(rec.call(&mut store, (0x8002, 4, 0, 0, 0, 0)).unwrap(), -2);
    assert_eq!(rec.call(&mut store, (0x8001, 1, 0, 0, 0, 0)).unwrap(), -2);
    let (_, recs) = log(&mut store, &inst);
    assert_eq!(recs, vec![(1, 0, 0, 0), (1, 0x8002, 1, 1)]);
}

#[test]
fn checks_that_could_trap_loop_or_write_are_compile_errors() {
    for (check, why) in [
        ("COUNT / TICK > 0", "division"),
        ("COUNT % TICK > 0", "division"),
        ("tick() == 0", "call"),
        ("bump()", "assign"),
        ("spin(3) > 0", "loop"),
    ] {
        let src = format!(
            "sex var COUNT: i64 = 0\nsex var TICK: i64 = 0\n\nrule r.bad {{\n    holds {{ {check} }}\n}}\n\ndocs {{\n    Bad.\n}}\n\nfun bump() -> bool {{\n    COUNT = 1\n    return true\n}}\n\nfun spin(n: i64) -> i64 {{\n    let i = 0\n    while i < n {{\n        i = i + 1\n    }}\n    return i\n}}\n\nsex fun tick() -> i32 {{\n    check_rules(TICK)\n    return 0\n}}\n"
        );
        let err = compile_err(&src);
        assert!(
            err.contains("rule `r.bad`") && err.contains(why),
            "{check}: {err}"
        );
    }
    // division by a nonzero constant cannot trap
    let ok = "sex var COUNT: i64 = 0\n\nrule r.ok {\n    holds { COUNT / 2 >= 0 }\n}\n\ndocs {\n    Fine.\n}\n\nsex fun tick() -> i32 {\n    check_rules(1)\n    return 0\n}\n";
    assert_eq!(compile_err(ok), "");
}

/// The committed `worlds/spirits/counter-rule` files match what the
/// compiler emits today (`build.sh --check` does the same). The native
/// host runs them in `worlds/host/native/tests/spirit_counter_rule.rs`.
mod counter_rule_world {
    use super::*;

    const SOURCE: &str = include_str!("../worlds/spirits/counter-rule/counter.dol");
    const COMMITTED: &[u8] = include_bytes!("../worlds/spirits/counter-rule/counter.wasm");
    const COMMITTED_OK: &[u8] = include_bytes!("../worlds/spirits/counter-rule/counter-ok.wasm");

    #[test]
    fn compiles_to_the_committed_wasm_and_its_twin() {
        assert!(
            compile(SOURCE) == COMMITTED,
            "counter.wasm drift: run worlds/spirits/counter-rule/build.sh"
        );
        let twin = SOURCE.replace(
            "sex var GLITCH_TICK: i64 = 7",
            "sex var GLITCH_TICK: i64 = 0",
        );
        assert_ne!(twin, SOURCE);
        assert!(
            compile(&twin) == COMMITTED_OK,
            "counter-ok.wasm drift: run worlds/spirits/counter-rule/build.sh"
        );
    }

    #[test]
    fn embeds_the_tested_sha256_library() {
        assert!(SOURCE.contains(include_str!("fixtures/sha256.dol")));
    }
}

#[test]
fn check_rules_at_tick_0_logs_events_without_an_input_record() {
    // RFC 0007 §5: after an `init` that commits no tick, checks run with
    // tick 0; events then come before the first input record, at tick 0.
    let src = COUNTER.replace(
        "sex fun tick() -> i32 {",
        "sex fun init() -> i32 {\n    COUNT = 99\n    check_rules(0)\n    COUNT = 0\n    return 0\n}\n\nsex fun tick() -> i32 {",
    );
    let (mut store, inst) = instance(&compile(&src));
    inst.get_typed_func::<(), i32>(&mut store, "init")
        .unwrap()
        .call(&mut store, ())
        .unwrap();
    inst.get_typed_func::<(), i32>(&mut store, "tick")
        .unwrap()
        .call(&mut store, ())
        .unwrap();
    let (_, recs) = log(&mut store, &inst);
    // COUNT = 99 breaks both of counter.bounded's checks: one event
    assert_eq!(recs, vec![(0, 0x8001, 0, 0), (1, 0, 0, 0)]);
}

#[test]
fn checked_rules_that_nothing_runs_are_a_warning() {
    let src = COUNTER.replace("    check_rules(TICK)\n", "");
    let file = parse_dol_file(&src).unwrap();
    let mut c = WasmCompiler::new();
    c.compile_file(&file).expect("compiles");
    assert!(
        c.warnings()
            .iter()
            .any(|w| w.contains("check_rules") && w.contains("counter.bounded")),
        "{:?}",
        c.warnings()
    );
    // and none when the world runs them
    let mut c = WasmCompiler::new();
    c.compile_file(&parse_dol_file(COUNTER).unwrap()).unwrap();
    assert!(
        !c.warnings().iter().any(|w| w.contains("check_rules")),
        "{:?}",
        c.warnings()
    );
}

/// Lean plan L3.8: a decidable prop is also a runtime guard. A `holds`
/// check may `decide` a `prop` function; it compiles to the prop's decision
/// procedure, and a violation is logged like any other.
#[test]
fn a_holds_check_can_decide_a_prop() {
    let src = r#"
sex var COUNT: i64 = 0
sex var TICK: i64 = 0

fun in_range(n: i64) -> prop {
    return n >= 0 && n <= 3
}

rule counter.in_range {
    holds { decide(in_range(COUNT)) }
}

docs {
    The counter stays in 0..=3, stated once as a prop for Lean and run here.
}

sex fun tick() -> i32 {
    COUNT = COUNT + 1
    TICK = TICK + 1
    check_rules(TICK)
    return 0
}
"#;
    let (mut store, inst) = instance(&compile(src));
    let tick = inst.get_typed_func::<(), i32>(&mut store, "tick").unwrap();
    for _ in 0..4 {
        assert_eq!(tick.call(&mut store, ()).unwrap(), 0);
    }
    let (_, recs) = log(&mut store, &inst);
    let events: Vec<_> = recs.iter().filter(|r| r.1 & 0x8000 != 0).collect();
    assert_eq!(events, [&(4, 0x8001, 0, 0)], "breaks at tick 4 (COUNT = 4)");
}
