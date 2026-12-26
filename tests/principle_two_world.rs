//! `worlds/apps/principle_two.dol` ("Orbits that sing", music_specs §8 step 4)
//! builds through `use` of the music libraries and keeps the
//! world ABI. Its sessions and sound are tested by VUDO (demos/principle-two).

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use wasmtime::{Engine, Instance, Linker, Module, Store};

fn world() -> (Store<()>, Instance) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/principle_two.dol");
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(16);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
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
    (store, inst)
}

#[test]
fn principle_two_ticks_without_allocating() {
    let (mut s, inst) = world();
    let init = inst.get_typed_func::<(), i32>(&mut s, "init").unwrap();
    let tick = inst.get_typed_func::<(), i32>(&mut s, "tick").unwrap();
    let wt = inst
        .get_typed_func::<(), i64>(&mut s, "world_tick")
        .unwrap();
    let tick_us = inst
        .get_typed_func::<(), i32>(&mut s, "world_tick_us")
        .unwrap();
    let pitch = inst.get_typed_func::<i64, i64>(&mut s, "pitch").unwrap();
    assert_eq!(init.call(&mut s, ()).unwrap(), 0);
    assert_eq!(tick_us.call(&mut s, ()).unwrap(), 16667);
    // RFC 0003 M5: a tick allocates nothing, so 3,000 ticks (50 s) can't
    // exhaust the bump heap (it traps within a few hundred if a tick builds records).
    for _ in 0..3000 {
        assert_eq!(tick.call(&mut s, ()).unwrap(), 0);
    }
    assert_eq!(wt.call(&mut s, ()).unwrap(), 3000);
    // the pitches music.harmony computed in init: root, major third, fifth, octave over 220 Hz
    let p: Vec<i64> = (0..4).map(|i| pitch.call(&mut s, i).unwrap()).collect();
    assert_eq!(p, vec![220000, 275000, 330000, 440000]);
}
