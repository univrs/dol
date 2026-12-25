//! MISSION64 (DOL-064) G1: `worlds/apps/checklist.dol` builds
//! through `use` and keeps its interface. The law-by-law acceptance tests
//! (L1–L6) are written independently in `tests/checklist_laws.rs`.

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

impl World {
    fn new() -> World {
        let engine = Engine::default();
        let module = Module::new(&engine, build()).expect("valid module");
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
    fn toggle(&mut self, by: i64, item: i64) -> bool {
        let f = self
            .inst
            .get_typed_func::<(i64, i64), i32>(&mut self.store, "toggle")
            .unwrap();
        f.call(&mut self.store, (by, item)).unwrap() != 0
    }
    fn publish(&mut self, by: i64) -> bool {
        let f = self
            .inst
            .get_typed_func::<i64, i32>(&mut self.store, "publish")
            .unwrap();
        f.call(&mut self.store, by).unwrap() != 0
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
        assert!(!w.publish(1), "publish refused while incomplete");
        assert!(w.toggle(1, i));
    }
    assert_eq!(w.get("done_count"), 4);
    assert!(w.publish(1));
    assert!(!w.publish(1), "a second publish is refused");
    assert!(!w.toggle(1, 0), "no toggles after publication");
    assert_eq!((w.get("published"), w.get("publication_count")), (1, 1));
    let ev = w.events();
    assert_eq!(
        ev.iter().filter(|e| **e == (0x8005, 1)).count(),
        1,
        "{ev:?}"
    );
}

#[test]
fn outsiders_and_unknown_items_are_refused_without_a_change() {
    let mut w = World::new();
    assert!(!w.toggle(2, 0));
    assert!(!w.toggle(1, 4));
    assert!(!w.toggle(1, -1));
    assert!(!w.publish(7));
    assert_eq!(w.get("done_count"), 0);
    let ev = w.events();
    assert_eq!(ev.iter().filter(|(k, _)| *k == 0x8006).count(), 4, "{ev:?}");
}
