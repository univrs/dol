//! The Narrative Design primitives (`worlds/lib/music/music_specs.md` §8
//! step 1) as worlds use them: `play.frame`, `principle.change`,
//! `principle.motion` and `music.harmony` load with `use` and run in WASM.
//! Their laws are proved in Lean (`lean/DolLean/Proofs/{Play,Principle,Music}`).

#![cfg(feature = "wasm")]

use metadol::codegen::LeanCodegen;
use metadol::parse_dol_file;
use metadol::wasm::modules::resolve_source;
use metadol::wasm::{WasmCompiler, WasmRuntime};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const LIBS: [&str; 4] = [
    "play/frame.dol",
    "principle/change.dol",
    "principle/motion.dol",
    "music/harmony.dol",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn bundle() -> HashMap<String, String> {
    let lib = root().join("worlds/lib");
    LIBS.iter()
        .map(|k| (k.to_string(), std::fs::read_to_string(lib.join(k)).unwrap()))
        .collect()
}

/// `main()` of an app that uses the libraries.
fn run(app: &str) -> i64 {
    let file =
        resolve_source("app.dol", app, &bundle()).unwrap_or_else(|e| panic!("{}", e.message));
    let mut c = WasmCompiler::new();
    let wasm = c
        .compile_file(&file)
        .unwrap_or_else(|e| panic!("{}", e.message));
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    let mut m = WasmRuntime::new().unwrap().load(&wasm).unwrap();
    m.call("main", &[]).unwrap()[0].i64().unwrap()
}

#[test]
fn harmony_runs_as_its_laws_say() {
    let app = |body: &str| {
        format!(
            "module app\nuse music.harmony.{{ Ratio, same, stack, fifth, fourth, octave, major_third, minor_third, pitch_mhz }}\npub fun main() -> i64 {{\n{body}\n}}\n"
        )
    };
    assert_eq!(
        run(&app(
            "    if same(stack(fifth(), fourth()), octave()) { return 1 }\n    return 0"
        )),
        1
    );
    assert_eq!(
        run(&app(
            "    if same(stack(major_third(), minor_third()), fifth()) { return 1 }\n    return 0"
        )),
        1
    );
    assert_eq!(
        run(&app(
            "    if same(fifth(), fourth()) { return 1 }\n    return 0"
        )),
        0
    );
    // 440 Hz up a fifth is 660 Hz; up a fourth, 586.667 Hz rounded to the mHz
    assert_eq!(
        run(&app("    return pitch_mhz(440000, fifth()) as i64")),
        660_000
    );
    assert_eq!(
        run(&app("    return pitch_mhz(440000, fourth()) as i64")),
        586_667
    );
    assert_eq!(
        run(&app(
            "    return pitch_mhz(440000, Ratio { num: 1, den: 0 }) as i64"
        )),
        0
    );
}

#[test]
fn principles_run_as_their_laws_say() {
    let app = |body: &str| {
        format!(
            "module app\nuse principle.change.{{ Thing, change }}\nuse principle.motion.{{ Cycle, at }}\npub fun main() -> i64 {{\n{body}\n}}\n"
        )
    };
    // a change counts once; rest changes nothing
    assert_eq!(run(&app("    let t = change(change(Thing { state: 1, changes: 0 }, 2), 2)\n    return t.changes as i64")), 1);
    // a cycle of period 3 from phase 1: ticks 0, 1, 2, 3 are phases 1, 2, 0, 1
    assert_eq!(run(&app("    let c = Cycle { period: 3, start: 1 }\n    return (at(c, 0) * 1000 + at(c, 1) * 100 + at(c, 2) * 10 + at(c, 3)) as i64")), 1201);
    // rest: no period
    assert_eq!(
        run(&app(
            "    return at(Cycle { period: 0, start: 7 }, 99) as i64"
        )),
        7
    );
    // u64 phase arithmetic is unsigned: 2^63 % 3 is 2 (a signed remainder would give -2)
    assert_eq!(run(&app("    let big: u64 = 9223372036854775807\n    return at(Cycle { period: 3, start: 1 }, big) as i64")), 2);
}

#[test]
fn the_narrative_only_grows_when_run() {
    let app = "module app\nuse play.frame.{ Act, Narrative, begin, record }\npub fun main() -> i64 {\n    let n = record(begin(), Act { tick: 5, actor: 1, kind: 1, value: 0 })\n    let m = record(n, Act { tick: 3, actor: 2, kind: 1, value: 0 })\n    let k = record(m, Act { tick: 5, actor: 2, kind: 2, value: 9 })\n    return (k.acts * 100 + k.last_tick) as i64\n}\n";
    // the Act from tick 3 is refused; the second Act at tick 5 is counted
    assert_eq!(run(app), 205);
}

/// The committed Lean for each library is exactly what the generator
/// produces; the Lean CI job checks the proofs. Regenerate with
/// `dol-check --verify worlds/lib/<path>`.
#[test]
fn the_committed_library_lean_is_current() {
    for k in LIBS {
        let label = format!("worlds/lib/{k}");
        let file = parse_dol_file(&std::fs::read_to_string(root().join(&label)).unwrap()).unwrap();
        let out = LeanCodegen::generate(&file, &label);
        assert!(out.notes.is_empty(), "{label}: {:?}", out.notes);
        let named = LeanCodegen::naming_label(&file, &label);
        let path: &Path = &root().join("lean").join(LeanCodegen::module_path(&named));
        let committed =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            out.source, committed,
            "regenerate with: dol-check --verify {label}"
        );
    }
}
