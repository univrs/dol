//! `worlds/apps/orrery_choir.dol`, the Orrery Choir (Principle 2, second
//! room; refs/music/orrery-choir-design.md): bodies in four sections sing
//! over a shared chord progression. Sessions, sound and 3D are tested by
//! VUDO (demos/orrery-choir).

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use wasmtime::{Caller, Engine, Extern, Instance, Linker, Module, Store};

const NOTE: u16 = 0x8103;
const RULE: u16 = 0x8001;

fn build() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/orrery_choir.dol");
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(16);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

struct World {
    store: Store<Vec<String>>,
    inst: Instance,
}

impl World {
    fn from(wasm: &[u8]) -> World {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        for i in module.imports() {
            assert_eq!(i.module(), "vudo_world_v1", "imports {}", i.name());
        }
        // RFC 0007 §6: host_rule_check(i) runs the i-th dol_rule. export
        // (sorted by bytes): 1 holds, 0 violated.
        let mut rules: Vec<String> = module
            .exports()
            .map(|e| e.name().to_string())
            .filter(|n| n.starts_with("dol_rule."))
            .collect();
        rules.sort();
        let mut store = Store::new(&engine, rules);
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_rule_check",
                |mut c: Caller<'_, Vec<String>>, i: i32| -> i32 {
                    let name = c.data()[i as usize].clone();
                    let f = c.get_export(&name).and_then(Extern::into_func).unwrap();
                    f.typed::<(), i32>(&c).unwrap().call(&mut c, ()).unwrap()
                },
            )
            .unwrap();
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
    fn i64_of(&mut self, f: &str) -> i64 {
        let f = self
            .inst
            .get_typed_func::<(), i64>(&mut self.store, f)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }
    fn i64_1(&mut self, f: &str, a: i64) -> i64 {
        let f = self
            .inst
            .get_typed_func::<i64, i64>(&mut self.store, f)
            .unwrap();
        f.call(&mut self.store, a).unwrap()
    }
    fn i64_2(&mut self, f: &str, a: i64, b: i64) -> i64 {
        let f = self
            .inst
            .get_typed_func::<(i64, i64), i64>(&mut self.store, f)
            .unwrap();
        f.call(&mut self.store, (a, b)).unwrap()
    }
    fn tick(&mut self) {
        assert_eq!(self.i32_of("tick"), 0);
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
}

/// (tick, kind, aux, subject, v0) of every record of a log window.
fn records(log: &[u8]) -> Vec<(u64, u16, u16, u32, i32)> {
    log[48..]
        .chunks(32)
        .map(|r| {
            (
                u64::from_le_bytes(r[0..8].try_into().unwrap()),
                u16::from_le_bytes([r[8], r[9]]),
                u16::from_le_bytes([r[10], r[11]]),
                u32::from_le_bytes(r[12..16].try_into().unwrap()),
                i32::from_le_bytes(r[20..24].try_into().unwrap()),
            )
        })
        .collect()
}

#[test]
fn choir_sings_its_first_chord() {
    let mut w = World::from(&build());
    assert_eq!(w.i32_of("world_tick_us"), 16667);
    let counts: Vec<i64> = (0..4).map(|s| w.i64_1("count", s)).collect();
    assert_eq!(counts, vec![2, 6, 12, 4]);
    assert_eq!(w.i64_of("chord_root"), 0);
    // bass on the root (A2); pads on the triad an octave up; melody two octaves up
    assert_eq!(w.i64_2("body_pitch", 0, 0), 110000);
    let pads: Vec<i64> = (0..3).map(|i| w.i64_2("body_pitch", 1, i)).collect();
    assert_eq!(pads, vec![220000, 275000, 330000]);
    assert_eq!(w.i64_2("body_pitch", 2, 0), 440000);
    assert_eq!(w.i64_2("body_pitch", 3, 0), 0, "the pulse has no pitch");
    // M5: 3,000 ticks (50 s) without a trap, singing, breaking no rule
    for _ in 0..3000 {
        w.tick();
    }
    let recs = records(&w.log());
    assert!(recs.iter().filter(|r| r.1 == NOTE).count() > 0);
    assert!(!recs.iter().any(|r| r.1 == RULE), "no rule breaks");
}
