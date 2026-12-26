//! The same source compiles to the same bytes, every time. Pins, vendor
//! locks and run-record module hashes depend on it. Iterating a std
//! `HashMap` (randomly seeded per map) into emitted output breaks it.

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;

fn build(rel: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(8);
    c.compile_file(&file).expect("compiles")
}

/// Every committed DOL world compiles to identical bytes 20 times. Each
/// compile makes fresh maps, and so fresh hash seeds.
#[test]
fn committed_worlds_compile_to_the_same_bytes() {
    for world in ["worlds/apps/principle_two.dol", "worlds/apps/checklist.dol"] {
        let first = build(world);
        for i in 1..20 {
            assert!(
                build(world) == first,
                "{world}: compile {i} gave different bytes"
            );
        }
    }
}

/// A module with many records: any map order would show here.
#[test]
fn many_records_compile_to_the_same_bytes() {
    let mut src = String::new();
    for k in 0..12 {
        src.push_str(&format!("gen R{k} {{\n    a: i64\n    b: i64\n}}\n\n"));
        src.push_str(&format!(
            "fun f{k}(x: i64) -> i64 {{\n    let r = R{k} {{ a: x, b: {k} }}\n    return r.a + r.b\n}}\n\n"
        ));
    }
    let file = metadol::parse_dol_file(&src).unwrap();
    let compile = || WasmCompiler::new().compile_file(&file).expect("compiles");
    let first = compile();
    for i in 1..20 {
        assert!(compile() == first, "compile {i} gave different bytes");
    }
}
