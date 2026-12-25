//! MISSION64 (DOL-064) G0, language side: what the WASM compiler supports
//! for the checklist today, answered by test, and the exceptions it needs.
//!
//! The `#[ignore]`d tests are the acceptance tests of the proposed
//! exceptions (ADR-014 to ADR-016). Each fails on the G0 baseline and is
//! un-ignored by the patch that implements its ADR.
#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::{WasmCompiler, WasmRuntime};

fn compile(source: &str) -> Result<Vec<u8>, String> {
    let file = parse_dol_file(&format!("module m64 @ 0.1.0\n{source}")).expect("parse");
    WasmCompiler::new()
        .compile_file(&file)
        .map_err(|e| e.message)
}

fn main_i64(source: &str) -> i64 {
    let wasm = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
    let mut m = WasmRuntime::new()
        .unwrap()
        .load(&wasm)
        .expect("valid module");
    m.call("main", &[]).unwrap()[0].i64().unwrap()
}

fn exports(wasm: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for payload in wasmparser::Parser::new(0).parse_all(wasm) {
        if let wasmparser::Payload::ExportSection(s) = payload.unwrap() {
            for e in s {
                out.push(e.unwrap().name.to_string());
            }
        }
    }
    out
}

// --- What works today (dol #147 §4, question 3: loops) ---------------------

#[test]
fn loops_over_a_local_vec_and_a_range() {
    let src = "fun main() -> i64 {\n  let done: Vec<bool> = [true, false, true, true]\n  let n = 0\n  \
               for d in done {\n    if d {\n      n = n + 1\n    }\n  }\n  for i in 0..4 {\n    n = n + i * 10\n  }\n  \
               return n * 100 + done.len()\n}\n";
    assert_eq!(main_i64(src), (3 + 60) * 100 + 4);
}

#[test]
fn raw_static_memory_holds_bytes() {
    // dol #147 §4, question 1: there is no constant byte array, but a world
    // can write bytes into static memory at `init` and pass the address.
    let src = "fun main() -> i64 {\n  mem_store_u8(4096, 200)\n  mem_store_u8(4097, 7)\n  \
               return mem_load_u8(4096) as i64 * 1000 + mem_load_u8(4097) as i64\n}\n";
    assert_eq!(main_i64(src), 200_007);
}

#[test]
fn gaps_at_the_baseline_are_compile_errors() {
    // A global `Vec` with an initializer, a `Vec` of records or strings,
    // a `Vec` as a pointer, and number-to-text: each is refused, never
    // miscompiled.
    for src in [
        "sex var DONE: Vec<bool> = [false, false]\nfun main() -> i64 {\n  return 0\n}\n",
        "fun main() -> i64 {\n  let xs: Vec<string> = [\"a\", \"bb\"]\n  return xs.len()\n}\n",
        "fun main() -> i64 {\n  let xs: Vec<i64> = [1, 2]\n  return xs as i64\n}\n",
        "fun main() -> i64 {\n  let s = \"n\" + 3\n  return 0\n}\n",
        "fun main() -> i64 {\n  let s = \"abc\"\n  return s.len()\n}\n",
    ] {
        assert!(
            compile(src).is_err(),
            "expected a compile error for:\n{src}"
        );
    }
}

// --- Exceptions (acceptance tests; ignored until each ADR is implemented) --

const GUARDED: &str = "sex var PUBLISHED: bool = false\nsex var DONE: i64 = 0\n\
role app.user(a: i64) {\n  holds { a == 1 }\n}\ndocs { The one user. }\n\
action publish(by: i64) {\n  PUBLISHED = true\n}\n\
norm app.ready {\n  prohibit app.user to publish(by) when { DONE < 4 }\n}\ndocs { Publish needs every item done. }\n\
sex var TICK: i64 = 0\nsex fun step() {\n  TICK = TICK + 1\n  begin_tick(TICK)\n  publish(1)\n  check_rules(TICK)\n}\n\
fun published() -> i64 {\n  if PUBLISHED {\n    return 1\n  }\n  return 0\n}\n";

#[test]
fn baseline_exports_the_unguarded_action_body() {
    // The finding behind ADR-014, pinned so the fix flips it.
    let wasm = compile(GUARDED).unwrap();
    let names = exports(&wasm);
    assert!(names.contains(&"publish".to_string()));
    assert!(
        names.contains(&"dol_action_body_publish".to_string()),
        "ADR-014 implemented? un-ignore its acceptance test and delete this one"
    );
    // The guarded entry point refuses (DONE is 0)...
    use wasmtime::{Engine, Linker, Module, Store, Val};
    let engine = Engine::default();
    let module = Module::new(&engine, &wasm).unwrap();
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("vudo_world_v1", "host_rule_check", |_: i32| -> i32 { 1 })
        .unwrap();
    let mut store = Store::new(&engine, ());
    let inst = linker.instantiate(&mut store, &module).unwrap();
    let mut call = |name: &str, args: &[Val]| -> Option<Val> {
        let f = inst.get_func(&mut store, name).unwrap();
        let mut out = vec![Val::I32(0); f.ty(&store).results().len()];
        f.call(&mut store, args, &mut out).unwrap();
        out.pop()
    };
    let by = [Val::I64(1)];
    assert_eq!(call("publish", &by).and_then(|v| v.i32()), Some(0));
    assert_eq!(call("published", &[]).and_then(|v| v.i64()), Some(0));
    // ...but the exported body publishes anyway.
    call("dol_action_body_publish", &by);
    assert_eq!(call("published", &[]).and_then(|v| v.i64()), Some(1));
}

#[test]
#[ignore = "ADR-014: generated internals are exported"]
fn generated_internals_are_not_exported() {
    let wasm = compile(GUARDED).unwrap();
    let names = exports(&wasm);
    assert!(names.contains(&"publish".to_string()));
    for n in &names {
        assert!(
            ![
                "dol_action_body_",
                "dol_when_",
                "dol_sanction_",
                "dol_ob_",
                "dol_discharge_",
                "dol_refuse"
            ]
            .iter()
            .any(|p| n.starts_with(p)),
            "internal `{n}` is exported"
        );
    }
}

#[test]
#[cfg(feature = "vudo")]
#[ignore = "ADR-015: `use` is not resolved when compiling to WASM"]
fn use_imports_resolve_from_the_entry_directory() {
    // Through the real CLI (`dol compile`), as the mission builds the app.
    let dir = std::env::temp_dir().join(format!("m64-use-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("ui")).unwrap();
    std::fs::write(
        dir.join("ui/num.dol"),
        "module ui.num @ 0.1.0\npub fun twice(x: i64) -> i64 {\n  return x * 2\n}\n",
    )
    .unwrap();
    let entry = dir.join("app.dol");
    std::fs::write(
        &entry,
        "module app @ 0.1.0\nuse ui.num.{ twice }\nfun main() -> i64 {\n  return twice(21)\n}\n",
    )
    .unwrap();
    let out = dir.join("app.wasm");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_dol"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&out)
        .status()
        .unwrap();
    assert!(status.success(), "dol compile failed");
    let wasm = std::fs::read(&out).unwrap();
    let mut m = WasmRuntime::new().unwrap().load(&wasm).unwrap();
    assert_eq!(m.call("main", &[]).unwrap()[0].i64().unwrap(), 42);
}

#[test]
#[ignore = "ADR-016: a world cannot read a string's bytes"]
fn string_length_and_bytes() {
    let src = "fun main() -> i64 {\n  let s = \"Tests pass\"\n  return str_len(s) * 1000 + str_byte(s, 0)\n}\n";
    assert_eq!(main_i64(src), 10 * 1000 + 84);
}
