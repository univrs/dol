//! Roadmap L3 oracle: a DOL world's rule checks run inside the world on the
//! native host. `worlds/spirits/counter-rule/counter.wasm` breaks its rule
//! `counter.in_range` (index 0) at tick 7 only. The world calls
//! `host_rule_check` for each rule after each committed tick and logs the
//! violation in its own VCIL v3 log. `counter-ok.wasm` is the same world
//! without the glitch and logs no event.
//!
//! dol's `tests/rules_run.rs` checks that the committed files match what
//! the compiler emits today.

use std::path::PathBuf;

use sha2::{Digest, Sha256};
use vudo_world_host_native::linker::new_linker;
use vudo_world_host_native::{CapabilityPolicy, HostConfig, HostState};
use wasmtime::{Engine, Instance, Module, Store};

const TICKS: u64 = 12;

fn wasm(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../spirits/counter-rule")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|_| panic!("committed {}", path.display()))
}

fn start(bytes: &[u8]) -> (Store<HostState>, Instance) {
    let engine = Engine::default();
    let linker = new_linker(&engine).expect("linker matches ABI TOML");
    let module = Module::new(&engine, bytes).expect("valid module");
    for import in module.imports() {
        assert_eq!(import.module(), "vudo_world_v1", "{}", import.name());
    }
    let mut state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
    state.set_rule_exports(&module);
    let mut store = Store::new(&engine, state);
    let instance = linker.instantiate(&mut store, &module).expect("links");
    (store, instance)
}

fn call_i32(store: &mut Store<HostState>, inst: &Instance, name: &str) -> i32 {
    inst.get_typed_func::<(), i32>(&mut *store, name)
        .unwrap_or_else(|_| panic!("exports {name}"))
        .call(&mut *store, ())
        .unwrap()
}

/// Runs `TICKS` ticks; returns (tick, kind, aux, subject) per log record.
fn run(bytes: &[u8]) -> Vec<(u64, u16, u16, u32)> {
    let (mut store, inst) = start(bytes);
    assert_eq!(call_i32(&mut store, &inst, "init"), 0);
    let mut count = 0i64;
    for t in 1..=TICKS {
        assert_eq!(call_i32(&mut store, &inst, "tick"), 0, "tick {t}");
        // the state hash follows the documented 44-byte record
        let glitch = t == 7 && bytes == wasm("counter.wasm").as_slice();
        count = if glitch { count + 11 } else { (count + 1) % 10 };
        let mut rec = b"vudo.world.state.v1\0CRUL".to_vec();
        rec.extend_from_slice(&1u16.to_le_bytes());
        rec.extend_from_slice(&0u16.to_le_bytes());
        rec.extend_from_slice(&t.to_le_bytes());
        rec.extend_from_slice(&count.to_le_bytes());
        let ptr = call_i32(&mut store, &inst, "state_hash_ptr") as usize;
        let mem = inst.get_memory(&mut store, "memory").unwrap();
        assert_eq!(
            &mem.data(&store)[ptr..ptr + 32],
            Sha256::digest(&rec).as_slice(),
            "state hash at tick {t}"
        );
    }
    let ptr = call_i32(&mut store, &inst, "input_log_ptr") as usize;
    let len = call_i32(&mut store, &inst, "input_log_len") as usize;
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let log = &mem.data(&store)[ptr..ptr + len];
    assert_eq!(&log[0..4], b"VCIL");
    assert_eq!(u16::from_le_bytes([log[4], log[5]]), 3, "VCIL v3");
    assert_eq!(u16::from_le_bytes([log[6], log[7]]), 32);
    assert_eq!(&log[12..16], &[0; 4], "nothing dropped");
    let n = u32::from_le_bytes(log[8..12].try_into().unwrap()) as usize;
    assert_eq!(len, 48 + 32 * n);
    (0..n)
        .map(|i| {
            let r = &log[48 + 32 * i..80 + 32 * i];
            assert_eq!(&r[16..32], &[0; 16], "record {i}: reserved and value are 0");
            (
                u64::from_le_bytes(r[0..8].try_into().unwrap()),
                u16::from_le_bytes([r[8], r[9]]),
                u16::from_le_bytes([r[10], r[11]]),
                u32::from_le_bytes(r[12..16].try_into().unwrap()),
            )
        })
        .collect()
}

#[test]
fn c01_the_broken_rule_is_logged_once_at_tick_7() {
    let recs = run(&wasm("counter.wasm"));
    let inputs: Vec<u64> = recs.iter().filter(|r| r.1 == 0).map(|r| r.0).collect();
    assert_eq!(
        inputs,
        (1..=TICKS).collect::<Vec<_>>(),
        "one input record per tick"
    );
    let events: Vec<_> = recs.iter().filter(|r| r.1 & 0x8000 != 0).collect();
    assert_eq!(
        events,
        [&(7, 0x8001, 0, 0)],
        "counter.in_range (index 0) at tick 7"
    );
    // the event follows tick 7's input record
    let at = recs.iter().position(|r| r.1 == 0x8001).unwrap();
    assert_eq!(recs[at - 1], (7, 0, 0, 0));
}

#[test]
fn c02_the_twin_without_the_glitch_logs_no_event() {
    let recs = run(&wasm("counter-ok.wasm"));
    assert_eq!(recs.len() as u64, TICKS);
    assert!(recs.iter().all(|r| r.1 == 0), "{recs:?}");
}

#[test]
fn c03_rules_are_numbered_in_byte_order_of_their_exports() {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm("counter.wasm")).unwrap();
    let mut rules: Vec<_> = module
        .exports()
        .map(|e| e.name().to_string())
        .filter(|n| n.starts_with("dol_rule."))
        .collect();
    rules.sort();
    assert_eq!(
        rules,
        ["dol_rule.counter.in_range", "dol_rule.counter.nonnegative"]
    );
}
