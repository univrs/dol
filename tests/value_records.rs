//! ADR-021: records are values, as Rust's `Copy` structs. `let b = a`,
//! assignment, passing an argument, a match binding and storing into a map
//! all copy, so a write through one name never shows through another. And
//! computing a record every tick or every iteration does not grow memory.

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::WasmCompiler;
use wasmtime::{Engine, Instance, Linker, Module, Store};

const P: &str = "gen P {\n    x: i64\n    y: i64\n}\n\n";

fn instance(src: &str, pages: u32) -> (Store<()>, Instance) {
    let file = parse_dol_file(&format!("{P}{src}")).unwrap_or_else(|e| panic!("parse: {e:?}"));
    let mut c = WasmCompiler::new().with_memory_pages(pages);
    let wasm = c
        .compile_file(&file)
        .unwrap_or_else(|e| panic!("compile: {}", e.message));
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm).unwrap();
    let mut store = Store::new(&engine, ());
    let inst = Linker::new(&engine)
        .instantiate(&mut store, &module)
        .unwrap();
    (store, inst)
}

fn run(src: &str, f: &str) -> i64 {
    let (mut store, inst) = instance(src, 2);
    inst.get_typed_func::<(), i64>(&mut store, f)
        .unwrap()
        .call(&mut store, ())
        .unwrap_or_else(|e| panic!("{f} traps: {e}"))
}

#[test]
fn let_copies() {
    let src = "fun f() -> i64 {\n    let a = P { x: 1, y: 2 }\n    let b = a\n    b.x = 9\n    return a.x * 10 + b.x\n}\n";
    assert_eq!(run(src, "f"), 19);
}

#[test]
fn assignment_copies() {
    let src = "fun f() -> i64 {\n    let a = P { x: 1, y: 2 }\n    let b = P { x: 0, y: 0 }\n    b = a\n    b.x = 7\n    a.y = 5\n    return a.x * 1000 + a.y * 100 + b.x * 10 + b.y\n}\n";
    assert_eq!(run(src, "f"), 1572);
}

#[test]
fn an_argument_is_a_copy() {
    let src = "fun bump(p: P) -> i64 {\n    p.x = 5\n    return p.x\n}\n\nfun f() -> i64 {\n    let a = P { x: 1, y: 2 }\n    let r = bump(a)\n    return a.x * 10 + r\n}\n";
    assert_eq!(run(src, "f"), 15);
}

#[test]
fn a_returned_record_is_a_copy() {
    let src = "fun same(p: P) -> P {\n    return p\n}\n\nfun f() -> i64 {\n    let a = P { x: 1, y: 2 }\n    let b = same(a)\n    b.x = 8\n    return a.x * 10 + b.x\n}\n";
    assert_eq!(run(src, "f"), 18);
}

#[test]
fn a_map_holds_copies() {
    let src = "fun f() -> i64 {\n    let m: Map<i64, P> = Map.new()\n    let a = P { x: 1, y: 2 }\n    m.insert(0, a)\n    a.x = 3\n    let b = m[0]\n    b.y = 4\n    let c = m[0]\n    return a.x * 100 + c.x * 10 + c.y\n}\n";
    assert_eq!(run(src, "f"), 312);
}

#[test]
fn a_match_binding_is_a_copy() {
    let src = "fun f() -> i64 {\n    let a = P { x: 1, y: 2 }\n    let r = match 0 {\n        _ => {\n            let q = a\n            q.x = 6\n            q.x\n        }\n    }\n    return a.x * 10 + r\n}\n";
    assert_eq!(run(src, "f"), 16);
}

/// 10^6 records made and returned in a loop, in a module with two pages:
/// on a bump heap this ran out of memory; as values it does not.
#[test]
fn a_million_returned_records_fit_in_two_pages() {
    let src = "fun mk(i: i64) -> P {\n    return P { x: i, y: 1 }\n}\n\nfun f() -> i64 {\n    let s = 0\n    let i = 0\n    while i < 1000000 {\n        let p = mk(i)\n        s = s + p.y\n        i = i + 1\n    }\n    return s\n}\n";
    assert_eq!(run(src, "f"), 1_000_000);
}

/// A host calls an entry point again and again: each call's records are
/// gone when it returns.
#[test]
fn repeated_host_calls_do_not_grow_memory() {
    let src = "sex var T: i64 = 0\n\nfun mk(i: i64) -> P {\n    return P { x: i, y: i }\n}\n\nsex fun tick() -> i64 {\n    let p = mk(T)\n    let q = p\n    T = T + q.y - q.x + 1\n    return T\n}\n";
    let (mut store, inst) = instance(src, 2);
    let tick = inst.get_typed_func::<(), i64>(&mut store, "tick").unwrap();
    for _ in 0..200_000 {
        tick.call(&mut store, ()).expect("tick does not trap");
    }
    assert_eq!(tick.call(&mut store, ()).unwrap(), 200_001);
}

/// The Design Elixir finding behind ADR-021: a world that computes the music
/// libraries' records every tick. A million `cues`, `third` and `stack`
/// calls run in one memory page.
#[test]
fn the_music_libraries_run_every_tick() {
    let src = "use music.harmony.{ Ratio, stack, octave }\nuse music.emotion.{ Cues, cues, third }\n\n\
               fun f() -> i64 {\n    let s = 0\n    let i = 0\n    while i < 1000000 {\n        \
               let c = cues(i % 9 - 4, i % 7 - 3)\n        let r = stack(third(c), octave())\n        \
               s = s + r.num - r.den + c.tempo_bpm % 2\n        i = i + 1\n    }\n    return s\n}\n";
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/value-records");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("music.dol");
    std::fs::write(&path, src).unwrap();
    let file = metadol::wasm::modules::resolve_file(&path).unwrap_or_else(|e| panic!("{e}"));
    let mut c = WasmCompiler::new();
    let wasm = c
        .compile_file(&file)
        .unwrap_or_else(|e| panic!("compile: {}", e.message));
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm).unwrap();
    let mut store = Store::new(&engine, ());
    let inst = Linker::new(&engine)
        .instantiate(&mut store, &module)
        .unwrap();
    let f = inst.get_typed_func::<(), i64>(&mut store, "f").unwrap();
    assert!(
        f.call(&mut store, ()).is_ok(),
        "a million record-returning calls in one page"
    );
}
