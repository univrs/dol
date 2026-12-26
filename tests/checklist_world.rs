//! MISSION64 (DOL-064) G1: `worlds/apps/checklist.dol` builds
//! through `use` and keeps its interface. The law-by-law acceptance tests
//! (L1–L6) are written independently in `tests/checklist_laws.rs`.
//!
//! The checklist replays (RFC 0010 §3.5): a host's `toggle` and `publish`
//! are queued (2) and applied by the next tick, which logs the verdict.

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use wasmtime::{Engine, Instance, Linker, Module, Store};

fn build() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/checklist.dol");
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(8);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

struct World {
    store: Store<()>,
    inst: Instance,
}

/// A host call outside a tick is queued, never a verdict.
const QUEUED: i32 = 2;

impl World {
    fn new() -> World {
        World::from(&build())
    }
    fn from(wasm: &[u8]) -> World {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        for i in module.imports() {
            assert_eq!(i.module(), "vudo_world_v1", "imports {}", i.name());
        }
        let mut store = Store::new(&engine, ());
        let mut linker = Linker::new(&engine);
        linker
            .define_unknown_imports_as_default_values(&mut store, &module)
            .unwrap();
        let inst = linker.instantiate(&mut store, &module).expect("links");
        let mut w = World { store, inst };
        assert_eq!(w.i32_of("init"), 0);
        w
    }
    fn i32_of(&mut self, f: &str) -> i32 {
        let f = self
            .inst
            .get_typed_func::<(), i32>(&mut self.store, f)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }
    fn get(&mut self, f: &str) -> i64 {
        let f = self
            .inst
            .get_typed_func::<(), i64>(&mut self.store, f)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }
    /// Queues `toggle`, then runs the tick that applies it.
    fn toggle(&mut self, by: i64, item: i64) {
        let f = self
            .inst
            .get_typed_func::<(i64, i64), i32>(&mut self.store, "toggle")
            .unwrap();
        assert_eq!(f.call(&mut self.store, (by, item)).unwrap(), QUEUED);
        assert_eq!(self.i32_of("tick"), 0);
    }
    /// Queues `publish`, then runs the tick that applies it.
    fn publish(&mut self, by: i64) {
        let f = self
            .inst
            .get_typed_func::<i64, i32>(&mut self.store, "publish")
            .unwrap();
        assert_eq!(f.call(&mut self.store, by).unwrap(), QUEUED);
        assert_eq!(self.i32_of("tick"), 0);
    }
    fn hash(&mut self) -> Vec<u8> {
        let p = self.i32_of("state_hash_ptr") as usize;
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data(&self.store)[p..p + 32].to_vec()
    }
    /// The whole log window: header and records.
    fn log(&mut self) -> Vec<u8> {
        let (p, n) = (
            self.i32_of("input_log_ptr") as usize,
            self.i32_of("input_log_len") as usize,
        );
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data(&self.store)[p..p + n].to_vec()
    }
    fn set_replay(&mut self, seg: &[u8]) -> i32 {
        let scratch = self
            .inst
            .get_typed_func::<i32, i32>(&mut self.store, "scratch_ptr")
            .unwrap();
        let at = scratch.call(&mut self.store, seg.len() as i32).unwrap() as usize;
        assert_ne!(at, 0);
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data_mut(&mut self.store)[at..at + seg.len()].copy_from_slice(seg);
        let set = self
            .inst
            .get_typed_func::<i32, i32>(&mut self.store, "set_replay")
            .unwrap();
        set.call(&mut self.store, seg.len() as i32).unwrap()
    }
    /// (kind, subject) of every VCIL v3 event record.
    fn events(&mut self) -> Vec<(u16, u32)> {
        let (p, n) = (
            self.i32_of("input_log_ptr") as usize,
            self.i32_of("input_log_len") as usize,
        );
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        let log = mem.data(&self.store)[p..p + n].to_vec();
        log[48..]
            .chunks(32)
            .map(|r| {
                (
                    u16::from_le_bytes([r[8], r[9]]),
                    u32::from_le_bytes(r[12..16].try_into().unwrap()),
                )
            })
            .filter(|(k, _)| k & 0x8000 != 0)
            .collect()
    }
}

#[test]
fn exports_the_interface_and_no_action_bodies() {
    let engine = Engine::default();
    let module = Module::new(&engine, build()).unwrap();
    let names: Vec<&str> = module.exports().map(|e| e.name()).collect();
    for want in [
        "toggle",
        "publish",
        "item_id",
        "item_count",
        "item_done",
        "done_count",
        "published",
        "publication_count",
        "schema_version",
        "row_y",
        "button_y",
        "init",
        "tick",
        "frame",
        "state_hash_ptr",
        "world_tick",
        "check_rules",
        "dol_rule.checklist.publish_ready",
    ] {
        assert!(names.contains(&want), "missing export {want}");
    }
    assert!(
        !names.iter().any(|n| n.starts_with("dol_action_body_")),
        "{names:?}"
    );
}

#[test]
fn completing_every_item_then_publishing_records_one_publication() {
    let mut w = World::new();
    assert_eq!(w.get("item_count"), 4);
    for i in 0..4 {
        w.publish(1);
        assert_eq!(w.get("published"), 0, "publish refused while incomplete");
        w.toggle(1, i);
    }
    assert_eq!(w.get("done_count"), 4);
    w.publish(1);
    w.publish(1);
    w.toggle(1, 0);
    assert_eq!(w.get("done_count"), 4, "no toggles after publication");
    assert_eq!((w.get("published"), w.get("publication_count")), (1, 1));
    let ev = w.events();
    assert_eq!(
        ev.iter().filter(|e| **e == (0x8005, 1)).count(),
        1,
        "{ev:?}"
    );
    // Four early publishes, the second publish and the late toggle.
    assert_eq!(ev.iter().filter(|(k, _)| *k == 0x8006).count(), 6, "{ev:?}");
}

#[test]
fn outsiders_and_unknown_items_are_refused_without_a_change() {
    let mut w = World::new();
    w.toggle(2, 0);
    w.toggle(1, 4);
    w.publish(7);
    assert_eq!(w.get("done_count"), 0);
    let ev = w.events();
    assert_eq!(ev.iter().filter(|(k, _)| *k == 0x8006).count(), 3, "{ev:?}");
}

/// A command's arguments are i32 on the wire, so an item that does not fit
/// is refused at the call and never queued.
#[test]
fn an_argument_out_of_range_is_not_queued() {
    let mut w = World::new();
    let f = w
        .inst
        .get_typed_func::<(i64, i64), i32>(&mut w.store, "toggle")
        .unwrap();
    assert_eq!(f.call(&mut w.store, (1, -1)).unwrap(), QUEUED);
    assert_eq!(f.call(&mut w.store, (1, 1 << 40)).unwrap(), -2);
    assert_eq!(
        f.call(&mut w.store, (-1, 0)).unwrap(),
        -2,
        "the actor is a u32"
    );
}

/// RFC 0010 §3.5's oracle for the checklist: a live run's log, replayed in
/// a fresh instance, reaches the same state hash at every tick and
/// regenerates the same log.
#[test]
fn a_live_run_replays_to_the_same_hashes_and_log() {
    let wasm = build();
    let mut live = World::from(&wasm);
    let mut hashes = Vec::new();
    let step = |w: &mut World, hashes: &mut Vec<Vec<u8>>, f: &dyn Fn(&mut World)| {
        f(w);
        hashes.push(w.hash());
    };
    step(&mut live, &mut hashes, &|w| w.toggle(2, 0));
    for i in [0, 1, 1, 1, 2, 3] {
        step(&mut live, &mut hashes, &|w| w.toggle(1, i));
    }
    step(&mut live, &mut hashes, &|w| w.publish(1));
    step(&mut live, &mut hashes, &|w| w.toggle(1, 0));
    step(&mut live, &mut hashes, &|w| assert_eq!(w.i32_of("tick"), 0));
    assert_eq!(live.get("published"), 1);
    let log = live.log();

    let mut replay = World::from(&wasm);
    assert_eq!(replay.set_replay(&log), 0);
    for (t, want) in hashes.iter().enumerate() {
        assert_eq!(replay.i32_of("tick"), 0);
        assert_eq!(&replay.hash(), want, "state hash at tick {}", t + 1);
    }
    assert_eq!(replay.log(), log, "the same log");
}
