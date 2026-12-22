//! `host_rule_check` (RFC 0007, roadmap L3/V3): the host runs a world's
//! `dol_rule.*` exports one at a time, so a check that traps or returns a
//! bad value is a recorded `rule_failure`, and the world keeps running.

use vudo_world_host_native::{linker::new_linker, CapabilityPolicy, HostConfig, HostState};
use wasmtime::{Engine, Module, Store};

/// Rules, sorted by export name: 0 a.holds, 1 b.violated, 2 c.traps,
/// 3 d.bad_value. `vcil_record_event` writes (kind, aux, subject) of each
/// call it receives to memory at 64 + 12·n and counts calls at 0.
/// `check(i)` returns host_rule_check(i).
const WAT: &str = r#"(module
  (import "vudo_world_v1" "host_rule_check" (func $check (param i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "dol_rule.d.bad_value") (result i32) i32.const 7)
  (func (export "dol_rule.b.violated") (result i32) i32.const 0)
  (func (export "dol_rule.a.holds") (result i32) i32.const 1)
  (func (export "dol_rule.c.traps") (result i32) unreachable)
  (func (export "not_a_rule") (result i32) i32.const 1)
  (func (export "vcil_record_event")
        (param $k i32) (param $a i32) (param $s i32) (param i32 i32 i32) (result i32)
    (local $at i32)
    (local.set $at (i32.add (i32.const 64) (i32.mul (i32.load (i32.const 0)) (i32.const 12))))
    (i32.store (local.get $at) (local.get $k))
    (i32.store offset=4 (local.get $at) (local.get $a))
    (i32.store offset=8 (local.get $at) (local.get $s))
    (i32.store (i32.const 0) (i32.add (i32.load (i32.const 0)) (i32.const 1)))
    i32.const 0)
  (func (export "check") (param i32) (result i32) (call $check (local.get 0))))"#;

fn run() -> (Store<HostState>, wasmtime::Instance) {
    let engine = Engine::default();
    let linker = new_linker(&engine).expect("linker matches ABI TOML");
    let module = Module::new(&engine, WAT).expect("guest compiles");
    let mut state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
    state.set_rule_exports(&module);
    let mut store = Store::new(&engine, state);
    let instance = linker.instantiate(&mut store, &module).expect("links");
    (store, instance)
}

fn recorded(store: &mut Store<HostState>, instance: &wasmtime::Instance) -> Vec<[i32; 3]> {
    let mem = instance.get_memory(&mut *store, "memory").unwrap();
    let data = mem.data(&*store);
    let word = |at: usize| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    (0..word(0) as usize)
        .map(|n| {
            let at = 64 + 12 * n;
            [word(at), word(at + 4), word(at + 8)]
        })
        .collect()
}

#[test]
fn holds_and_violated_are_returned_and_nothing_is_recorded() {
    let (mut store, instance) = run();
    let check = instance
        .get_typed_func::<i32, i32>(&mut store, "check")
        .unwrap();
    assert_eq!(check.call(&mut store, 0).unwrap(), 1);
    assert_eq!(check.call(&mut store, 1).unwrap(), 0);
    assert!(recorded(&mut store, &instance).is_empty());
}

#[test]
fn a_trap_or_bad_value_is_a_recorded_failure_and_the_caller_continues() {
    let (mut store, instance) = run();
    let check = instance
        .get_typed_func::<i32, i32>(&mut store, "check")
        .unwrap();
    assert_eq!(check.call(&mut store, 2).unwrap(), 2, "trap");
    assert_eq!(check.call(&mut store, 3).unwrap(), 2, "bad value");
    // still usable after the trapped check
    assert_eq!(check.call(&mut store, 0).unwrap(), 1);
    assert_eq!(
        recorded(&mut store, &instance),
        vec![[0x8002, 1, 2], [0x8002, 3, 3]]
    );
}

#[test]
fn an_unknown_index_is_invalid_argument() {
    let (mut store, instance) = run();
    let check = instance
        .get_typed_func::<i32, i32>(&mut store, "check")
        .unwrap();
    assert_eq!(check.call(&mut store, 4).unwrap(), -2);
    assert_eq!(check.call(&mut store, -1).unwrap(), -2);
    assert!(recorded(&mut store, &instance).is_empty());
}

#[test]
fn a_failure_that_cannot_be_recorded_is_resource_unavailable() {
    let engine = Engine::default();
    let linker = new_linker(&engine).expect("linker matches ABI TOML");
    let wat = r#"(module
      (import "vudo_world_v1" "host_rule_check" (func $check (param i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "dol_rule.traps") (result i32) unreachable)
      (func (export "check") (param i32) (result i32) (call $check (local.get 0))))"#;
    let module = Module::new(&engine, wat).unwrap();
    let mut state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
    state.set_rule_exports(&module);
    let mut store = Store::new(&engine, state);
    let instance = linker.instantiate(&mut store, &module).unwrap();
    let check = instance
        .get_typed_func::<i32, i32>(&mut store, "check")
        .unwrap();
    assert_eq!(
        check.call(&mut store, 0).unwrap(),
        -3,
        "RESOURCE_UNAVAILABLE"
    );
}
