//! Roadmap L5 oracle (RFC 0008): a DOL world whose model is governed by
//! norms, run on the native host. `worlds/spirits/commons-grazing/
//! commons.wasm` refuses herder 3's grazing over the quota at tick 3, lets
//! the warden's relief override the quota at tick 5, and records herder 3's
//! missed report and its sanction at tick 15. `commons-free.wasm` is the
//! same world without its norms and records no norm event.
//!
//! The log is decoded with the Spirit runtime's VCIL decoder, so this also
//! checks that the RFC 0008 §8 field rules (values on 0x8004, 0x8006 and
//! 0x8007) are what hosts accept. dol's `tests/wasm_execution.rs`
//! (`deontic_norms`) checks that the committed files match the compiler.

use std::path::PathBuf;

use sha2::{Digest, Sha256};
use spirit_runtime::log::{
    self, EVENT_ACTION_REFUSED, EVENT_OBLIGATION_MISSED, EVENT_SANCTION_APPLIED,
};
use vudo_world_host_native::linker::new_linker;
use vudo_world_host_native::{CapabilityPolicy, HostConfig, HostState};
use wasmtime::{Engine, Instance, Module, Store};

const TICKS: u64 = 20;

fn wasm(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../spirits/commons-grazing")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|_| panic!("committed {}", path.display()))
}

fn call_i32(store: &mut Store<HostState>, inst: &Instance, name: &str) -> i32 {
    inst.get_typed_func::<(), i32>(&mut *store, name)
        .unwrap_or_else(|_| panic!("exports {name}"))
        .call(&mut *store, ())
        .unwrap()
}

/// An event: tick, kind, aux, subject, value.
type Event = (u64, u16, u16, u32, [i32; 3]);

/// Runs `TICKS` ticks, checking each state hash against the documented
/// 68-byte record; returns the decoded events and the last state
/// (plot 1, plot 2, fines of herder 2, fines of herder 3).
fn run(bytes: &[u8]) -> (Vec<Event>, [i64; 4]) {
    let engine = Engine::default();
    let linker = new_linker(&engine).expect("linker matches ABI TOML");
    let module = Module::new(&engine, bytes).expect("valid module");
    for import in module.imports() {
        assert_eq!(import.module(), "vudo_world_v1", "{}", import.name());
    }
    let mut state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
    state.set_rule_exports(&module);
    let mut store = Store::new(&engine, state);
    let inst = linker.instantiate(&mut store, &module).expect("links");

    assert_eq!(call_i32(&mut store, &inst, "init"), 0);
    let mut last = [0i64; 4];
    for t in 1..=TICKS {
        assert_eq!(call_i32(&mut store, &inst, "tick"), 0, "tick {t}");
        let ptr = call_i32(&mut store, &inst, "state_bytes_ptr") as usize;
        let hash = call_i32(&mut store, &inst, "state_hash_ptr") as usize;
        let mem = inst.get_memory(&mut store, "memory").unwrap();
        let rec = &mem.data(&store)[ptr..ptr + 68];
        assert_eq!(&rec[..24], b"vudo.world.state.v1\0CMNS");
        assert_eq!(&rec[24..28], &[1, 0, 0, 0], "version 1.0");
        assert_eq!(&rec[28..36], &t.to_le_bytes());
        let f = |o: usize| i64::from_le_bytes(rec[o..o + 8].try_into().unwrap());
        last = [f(36), f(44), f(52), f(60)];
        assert_eq!(
            &mem.data(&store)[hash..hash + 32],
            Sha256::digest(rec).as_slice(),
            "state hash at tick {t}"
        );
    }
    let ptr = call_i32(&mut store, &inst, "input_log_ptr") as usize;
    let len = call_i32(&mut store, &inst, "input_log_len") as usize;
    let mem = inst.get_memory(&mut store, "memory").unwrap();
    let decoded = log::decode(&mem.data(&store)[ptr..ptr + len]).expect("a valid VCIL v3 log");
    assert_eq!(decoded.version, 3);
    let ticks: Vec<u64> = decoded.records.iter().map(|r| r.tick).collect();
    assert_eq!(ticks, (1..=TICKS).collect::<Vec<_>>(), "one input per tick");
    let events = decoded
        .events
        .iter()
        .map(|e| (e.tick, e.kind, e.aux, e.subject(), e.vector))
        .collect();
    (events, last)
}

#[test]
fn n01_the_commons_refuses_relieves_and_fines_at_the_scripted_ticks() {
    let (events, last) = run(&wasm("commons.wasm"));
    assert_eq!(
        events,
        [
            // commons.quota (norm 1) refuses herder 3's graze (action 0)
            (3, EVENT_ACTION_REFUSED, 0, 1, [3, 0, 0]),
            // commons.report_grazing (norm 2): herder 3's report was due at 14
            (15, EVENT_OBLIGATION_MISSED, 0, 2, [3, 0, 14]),
            (15, EVENT_SANCTION_APPLIED, 0, 2, [3, 0, 14]),
        ]
    );
    assert_eq!(
        last,
        [50, 10, 0, 1],
        "warden's relief on plot 1; herder 3 fined"
    );
}

#[test]
fn n02_the_commons_without_norms_records_no_norm_event() {
    let (events, last) = run(&wasm("commons-free.wasm"));
    assert_eq!(events, []);
    assert_eq!(last, [70, 10, 0, 0]);
}

#[test]
fn n03_roles_are_exported_and_the_grant_is_a_custom_section() {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm("commons.wasm")).unwrap();
    let mut roles: Vec<_> = module
        .exports()
        .map(|e| e.name().to_string())
        .filter(|n| n.starts_with("dol_role."))
        .collect();
    roles.sort();
    assert_eq!(
        roles,
        ["dol_role.commons.herder", "dol_role.commons.warden"]
    );
    let bytes = wasm("commons.wasm");
    let has_section = |b: &[u8]| {
        let mut at = 8;
        while at < b.len() {
            let id = b[at];
            let (size, n) = leb(&b[at + 1..]);
            let body = &b[at + 1 + n..at + 1 + n + size];
            if id == 0 {
                let (name_len, m) = leb(body);
                if &body[m..m + name_len] == b"dol.capabilities.v1" {
                    return true;
                }
            }
            at += 1 + n + size;
        }
        false
    };
    assert!(has_section(&bytes));
    assert!(!has_section(&wasm("commons-free.wasm")));
}

/// An unsigned LEB128 value and its length.
fn leb(b: &[u8]) -> (usize, usize) {
    let (mut v, mut shift, mut i) = (0usize, 0, 0);
    loop {
        v |= ((b[i] & 0x7f) as usize) << shift;
        i += 1;
        if b[i - 1] & 0x80 == 0 {
            return (v, i);
        }
        shift += 7;
    }
}
