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

const LIBS: [&str; 9] = [
    "play/frame.dol",
    "principle/change.dol",
    "principle/motion.dol",
    "music/harmony.dol",
    "music/rhythm.dol",
    "music/timbre.dol",
    "music/envelope.dol",
    "music/voice.dol",
    "music/emotion.dol",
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
        let lib = bundle();
        let lookup = |m: &[String]| lib.get(&format!("{}.dol", m.join("/"))).cloned();
        let out = LeanCodegen::generate_with(&file, &label, &lookup);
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

#[test]
fn rhythm_timbre_and_envelope_run_as_their_laws_say() {
    // a 3:2 polyrhythm over a bar of 6 ticks: lead on 0, 2, 4; follow on 0, 3
    let app = "module app\nuse music.harmony.{ Ratio }\nuse music.rhythm.{ lead, follow }\npub fun main() -> i64 {\n    let r = Ratio { num: 3, den: 2 }\n    let bits = 0\n    for t in 0..6 {\n        if lead(r, 6, t as u64) {\n            bits = bits + shl(1, t)\n        }\n        if follow(r, 6, t as u64) {\n            bits = bits + shl(1, t + 8)\n        }\n    }\n    return bits\n}\n";
    assert_eq!(run(app), 0b1001 << 8 | 0b10101);
    let t = |body: &str| {
        format!("module app\nuse music.timbre.{{ weight, saw, square, triangle }}\npub fun main() -> i64 {{\n{body}\n}}\n")
    };
    assert_eq!(run(&t("    return (weight(saw(), 3) * 1000000 + weight(square(), 2) * 1000 + weight(triangle(), 3)) as i64")), 333_000_111);
    let e = |body: &str| {
        format!("module app\nuse music.envelope.{{ Envelope, level }}\npub fun main() -> i64 {{\n    let e = Envelope {{ attack_us: 1000, decay_us: 1000, sustain: 600, release_us: 2000 }}\n{body}\n}}\n")
    };
    // attack midpoint 500, decay midpoint 800, sustain 600, release midpoint 300, silence
    assert_eq!(
        run(&e("    return (level(e, 500, 9000) * 100000000 + level(e, 1500, 9000) * 100000 + level(e, 5000, 9000) * 100 + level(e, 10000, 9000) / 100) as i64")),
        500 * 100_000_000 + 800 * 100_000 + 600 * 100 + 300 / 100
    );
    assert_eq!(run(&e("    return level(e, 11000, 9000) as i64")), 0);
}

#[test]
fn voice_and_emotion_run_as_their_laws_say() {
    let v = "module app\nuse music.voice.{ Note, clamp, valid }\npub fun main() -> i64 {\n    let n = clamp(Note { voice: 900, pitch_mhz: 0, offset_us: 99999, length_us: 0, loudness: 5000 }, 16667)\n    if valid(n, 16667) == false {\n        return -1\n    }\n    return (n.voice * 1000000 + n.offset_us * 10 + n.pitch_mhz + n.length_us + n.loudness / 1000) as i64\n}\n";
    assert_eq!(run(v), 255 * 1_000_000 + 166_670 + 1 + 1 + 1);
    let e = |body: &str| {
        format!("module app\nuse music.emotion.{{ cues, third }}\npub fun main() -> i64 {{\n{body}\n}}\n")
    };
    // sadness: signed division truncates toward zero, as in the Lean proofs
    assert_eq!(
        run(&e(
            "    let c = cues(-700, -700)\n    return c.tempo_bpm * 1000 + c.register"
        )),
        55_000 - 8
    );
    assert_eq!(
        run(&e(
            "    return third(cues(800, 800)).den as i64 * 10 + third(cues(-700, -700)).den as i64"
        )),
        45
    );
    assert_eq!(
        run(&e(
            "    return cues(5000, 0).tempo_bpm + cues(-5000, 0).loudness"
        )),
        140 + 200
    );
}
