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
const OBSERVABLE: u16 = 0x8005;
const AROUSE: i64 = 1;
const VALENCE: i64 = 2;
const ADD: i64 = 3;
const REMOVE: i64 = 4;
const FORM: i64 = 5;
const STILL: i64 = 6;
const HEART: i64 = 7;
/// Rule indices: dol_rule. exports in byte order of their names.
const HARMONY_HOLDS: u32 = 0;
const WITHIN_CAPS: u32 = 3;

fn build() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/orrery_choir.dol");
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(16);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

/// The test host: the rule checks, a clock, a surface and a GPU that keeps
/// each packet's item and light counts.
#[derive(Default)]
struct Host {
    rules: Vec<String>,
    now_us: i64,
    surface: (i32, i32),
    packets: Vec<(i32, i32)>,
}

struct World {
    store: Store<Host>,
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
        let mut store = Store::new(
            &engine,
            Host {
                rules,
                surface: (1280, 720),
                ..Host::default()
            },
        );
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_rule_check",
                |mut c: Caller<'_, Host>, i: i32| -> i32 {
                    let name = c.data().rules[i as usize].clone();
                    let f = c.get_export(&name).and_then(Extern::into_func).unwrap();
                    f.typed::<(), i32>(&c).unwrap().call(&mut c, ()).unwrap()
                },
            )
            .unwrap();
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_time_monotonic_us",
                |mut c: Caller<'_, Host>| -> i64 {
                    c.data_mut().now_us += 16667;
                    c.data().now_us
                },
            )
            .unwrap();
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_surface_info",
                |mut c: Caller<'_, Host>, out: i32, _len: i32| -> i32 {
                    let (w, h) = c.data().surface;
                    let mem = c
                        .get_export("memory")
                        .and_then(Extern::into_memory)
                        .unwrap();
                    let d = mem.data_mut(&mut c);
                    d[out as usize + 8..out as usize + 12].copy_from_slice(&w.to_le_bytes());
                    d[out as usize + 12..out as usize + 16].copy_from_slice(&h.to_le_bytes());
                    0
                },
            )
            .unwrap();
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_gpu_submit",
                |mut c: Caller<'_, Host>, p: i32, _len: i32| -> i32 {
                    let mem = c
                        .get_export("memory")
                        .and_then(Extern::into_memory)
                        .unwrap();
                    let d = mem.data(&c);
                    let at = |o: usize| {
                        i32::from_le_bytes(
                            d[p as usize + o..p as usize + o + 4].try_into().unwrap(),
                        )
                    };
                    let counts = (at(8), at(12));
                    c.data_mut().packets.push(counts);
                    0
                },
            )
            .unwrap();
        for f in ["host_gpu_create_mesh", "host_gpu_create_material"] {
            linker
                .func_wrap(
                    "vudo_world_v1",
                    f,
                    |mut c: Caller<'_, Host>, _d: i32, _n: i32, out: i32| -> i32 {
                        let mem = c
                            .get_export("memory")
                            .and_then(Extern::into_memory)
                            .unwrap();
                        mem.data_mut(&mut c)[out as usize..out as usize + 4]
                            .copy_from_slice(&7i32.to_le_bytes());
                        0
                    },
                )
                .unwrap();
        }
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
    /// The page's intent: one act, applied at the next tick.
    fn ask(&mut self, code: i64, subject: i64) {
        let f = self
            .inst
            .get_typed_func::<(i64, i64), ()>(&mut self.store, "ask")
            .unwrap();
        f.call(&mut self.store, (code, subject)).unwrap()
    }
    /// One act per tick, as a page asks them.
    fn act(&mut self, code: i64, subject: i64) {
        self.ask(code, subject);
        self.tick();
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
    fn hash(&mut self) -> Vec<u8> {
        let p = self.i32_of("state_hash_ptr") as usize;
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data(&self.store)[p..p + 32].to_vec()
    }
    /// The chord roots the choir moves through, first `n` changes, from now.
    fn progression(&mut self, n: usize) -> Vec<i64> {
        let mut seen = vec![self.i64_of("chord_root")];
        for _ in 0..20_000 {
            if seen.len() == n {
                break;
            }
            self.tick();
            let r = self.i64_of("chord_root");
            if r != *seen.last().unwrap() {
                seen.push(r);
            }
        }
        seen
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

#[test]
fn the_progression_turns() {
    let mut w = World::from(&build());
    assert_eq!(w.progression(8), vec![0, 4, 5, 3, 0, 4, 5, 3]);
}

#[test]
fn troubled_turns_minor() {
    let mut w = World::from(&build());
    for _ in 0..3 {
        w.act(VALENCE, 0);
    }
    // the pads' second body on the minor third, A minor: 220 Hz × 6/5
    assert_eq!(w.i64_2("body_pitch", 1, 1), 264000);
    assert_eq!(w.progression(4), vec![0, 5, 2, 6]);
}

#[test]
fn form_b() {
    let mut w = World::from(&build());
    w.act(FORM, 0);
    assert_eq!(w.progression(4), vec![5, 3, 0, 4]);
}

#[test]
fn adding_to_the_full_choir_stays_within_caps() {
    let mut w = World::from(&build());
    for (section, more) in [(0, 2), (1, 6), (2, 12), (3, 4)] {
        for _ in 0..more {
            w.act(ADD, section);
        }
    }
    let counts: Vec<i64> = (0..4).map(|s| w.i64_1("count", s)).collect();
    assert_eq!(counts, vec![4, 12, 24, 8], "48 bodies");
    for _ in 0..4 {
        w.act(AROUSE, 1);
    }
    for _ in 0..1200 {
        w.tick();
    }
    let recs = records(&w.log());
    let mut per_tick = std::collections::BTreeMap::new();
    for r in recs.iter().filter(|r| r.1 == NOTE) {
        *per_tick.entry(r.0).or_insert(0) += 1;
    }
    assert!(
        per_tick.values().all(|&n| n <= 64),
        "{:?}",
        per_tick.values().max()
    );
    assert!(w.i64_of("thinned") > 0, "a full downbeat thins the melody");
    assert!(recs.iter().any(|r| r.1 == OBSERVABLE && r.3 == 100));
    assert!(!recs
        .iter()
        .any(|r| r.1 == RULE && (r.3 == WITHIN_CAPS || r.3 == HARMONY_HOLDS)));
}

#[test]
fn refused_acts_change_nothing() {
    let wasm = build();
    let (mut a, mut b) = (World::from(&wasm), World::from(&wasm));
    for w in [&mut a, &mut b] {
        w.act(REMOVE, 0);
        w.act(REMOVE, 0);
        for _ in 0..6 {
            w.act(ADD, 1);
        }
    }
    assert_eq!((a.i64_1("count", 0), a.i64_1("count", 1)), (0, 12));
    let acts = |w: &mut World| {
        records(&w.log())
            .iter()
            .filter(|r| r.1 == OBSERVABLE && r.3 < 100)
            .count()
    };
    let before = acts(&mut a);
    a.act(REMOVE, 0); // no bass left
    b.tick();
    a.act(ADD, 1); // pads are full
    b.tick();
    for _ in 0..60 {
        a.tick();
        b.tick();
        assert_eq!(a.hash(), b.hash());
    }
    assert_eq!(acts(&mut a), before, "a refused act writes no observable");
}

#[test]
fn chord_change_and_note_in_one_tick() {
    let mut w = World::from(&build());
    let mut t = 0u64;
    while w.i64_of("chord_root") == 0 {
        w.tick();
        t += 1;
    }
    assert_eq!(w.i64_of("chord_root"), 4, "V");
    // the bass comes round on the chord's first beat, on E2 (110 Hz × 3/2)
    let bass: Vec<_> = records(&w.log())
        .into_iter()
        .filter(|r| r.0 == t && r.1 == NOTE && r.3 == 0)
        .collect();
    assert!(!bass.is_empty(), "the bass sounds on the change, tick {t}");
    assert!(bass.iter().all(|r| r.4 == 165000), "{bass:?}");
}

#[test]
fn frame_draws_within_the_packet() {
    let wasm = build();
    let mut w = World::from(&wasm);
    for f in 0..120 {
        if f == 60 {
            w.store.data_mut().surface = (390, 844); // a phone, upright
        }
        assert_eq!(w.i32_of("frame"), 0);
    }
    let packets = w.store.data().packets.clone();
    assert_eq!(packets.len(), 120, "one packet a frame");
    for (items, lights) in &packets {
        assert!((48..=4800).contains(items), "{items} items");
        assert!((1..=17).contains(lights), "{lights} lights");
    }
    // the frame path changes nothing the world commits
    let ticks = w.i64_of("world_tick");
    assert!(ticks >= 100, "{ticks} ticks in 120 frames");
    let mut headless = World::from(&wasm);
    for _ in 0..ticks {
        headless.tick();
    }
    assert_eq!(w.hash(), headless.hash());
}

#[test]
fn heart_stills_the_pulse() {
    let mut w = World::from(&build());
    w.act(HEART, 0); // tick 1
    for _ in 0..599 {
        w.tick();
    }
    w.act(HEART, 0); // tick 601
    for _ in 0..600 {
        w.tick();
    }
    let pulse: Vec<u64> = records(&w.log())
        .iter()
        .filter(|r| r.1 == NOTE && r.3 == 3)
        .map(|r| r.0)
        .collect();
    assert!(
        !pulse.iter().any(|&t| t <= 601),
        "no heartbeat while stopped"
    );
    assert!(pulse.iter().any(|&t| t > 601), "the heart beats again");
}

#[test]
fn a_live_narrative_replays_to_the_same_hashes_and_log() {
    let wasm = build();
    let mut live = World::from(&wasm);
    let acts: &[(usize, i64, i64)] = &[
        (60, ADD, 2),
        (200, AROUSE, 1),
        (260, AROUSE, 1),
        (400, FORM, 0),
        (600, VALENCE, 0),
        (620, VALENCE, 0),
        (640, VALENCE, 0),
        (800, REMOVE, 1),
        (900, STILL, 0),
        (1000, STILL, 0),
    ];
    let mut hashes = Vec::new();
    for t in 0..1200 {
        for &(at, code, subject) in acts {
            if at == t {
                live.ask(code, subject);
            }
        }
        live.tick();
        hashes.push(live.hash());
    }
    let log = live.log();
    let recs = records(&log);
    // every act is a command record (input kind 4) at the tick that applied it
    let commands: Vec<(u64, u16, u32)> = recs
        .iter()
        .filter(|r| r.1 == 4)
        .map(|r| (r.0, r.2, r.3))
        .collect();
    let want: Vec<(u64, u16, u32)> = acts
        .iter()
        .map(|&(at, code, subject)| (at as u64 + 1, code as u16, subject as u32))
        .collect();
    assert_eq!(commands, want);
    // no motion, no sound
    assert!(!recs.iter().any(|r| r.1 == NOTE && r.0 > 901 && r.0 <= 1000));
    assert!(recs.iter().any(|r| r.1 == NOTE && r.0 > 1002));

    let mut replay = World::from(&wasm);
    assert_eq!(replay.set_replay(&log), 0);
    for (t, want) in hashes.iter().enumerate() {
        replay.tick();
        assert_eq!(&replay.hash(), want, "state hash at tick {}", t + 1);
    }
    assert_eq!(replay.log(), log, "the same log, sound included");
}
