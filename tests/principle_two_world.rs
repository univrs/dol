//! `worlds/apps/principle_two.dol` ("Orbits that sing", music_specs §8 step 4)
//! builds through `use` of the music libraries and keeps the world ABI. Its
//! acts are recorded commands (RFC 0010 §3.5), so a live narrative replays
//! exactly from its log. Its sessions and sound are tested by VUDO
//! (demos/principle-two).

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use wasmtime::{Caller, Engine, Instance, Linker, Module, Store};

// The world's command codes and lights (principle_two.dol).
const DRIFT: i64 = 2;
const AROUSE: i64 = 3;
const VALENCE: i64 = 4;
const RETUNE: i64 = 1;
const STILL: i64 = 5;
const NOTE: u16 = 0x8103;

fn build() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/principle_two.dol");
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(16);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

struct World {
    store: Store<()>,
    inst: Instance,
    /// Textures this instance's host created (the ui atlas is the only one).
    textures: Arc<AtomicI32>,
}

impl World {
    fn from(wasm: &[u8]) -> World {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        for i in module.imports() {
            assert_eq!(i.module(), "vudo_world_v1", "imports {}", i.name());
        }
        let mut store = Store::new(&engine, ());
        let mut linker = Linker::new(&engine);
        // A host that hands out texture handles, so a stale one is visible.
        let textures = Arc::new(AtomicI32::new(0));
        let made = textures.clone();
        linker
            .func_wrap(
                "vudo_world_v1",
                "host_gpu_create_texture",
                move |mut c: Caller<'_, ()>, _desc: i32, _len: i32, out: i32| -> i32 {
                    let n = made.fetch_add(1, Ordering::SeqCst) + 1;
                    let mem = c.get_export("memory").unwrap().into_memory().unwrap();
                    mem.data_mut(&mut c)[out as usize..out as usize + 4]
                        .copy_from_slice(&(100 + n).to_le_bytes());
                    0
                },
            )
            .unwrap();
        linker
            .define_unknown_imports_as_default_values(&mut store, &module)
            .unwrap();
        let inst = linker.instantiate(&mut store, &module).expect("links");
        let mut w = World {
            store,
            inst,
            textures,
        };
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
    /// The page's intent (what a click on the world's button writes).
    fn ask(&mut self, code: i64, subject: i64) {
        let f = self
            .inst
            .get_typed_func::<(i64, i64), ()>(&mut self.store, "ask")
            .unwrap();
        f.call(&mut self.store, (code, subject)).unwrap()
    }
    fn tick(&mut self) {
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
    fn snapshot(&mut self) -> Vec<u8> {
        let n = self.i32_of("snapshot");
        assert!(n >= 32, "snapshot length {n}");
        let p = self.i32_of("snapshot_ptr") as usize;
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data(&self.store)[p..p + n as usize].to_vec()
    }
    fn restore(&mut self, snap: &[u8]) -> i32 {
        let scratch = self
            .inst
            .get_typed_func::<i32, i32>(&mut self.store, "scratch_ptr")
            .unwrap();
        let at = scratch.call(&mut self.store, snap.len() as i32).unwrap() as usize;
        assert_ne!(at, 0);
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data_mut(&mut self.store)[at..at + snap.len()].copy_from_slice(snap);
        let f = self
            .inst
            .get_typed_func::<i32, i32>(&mut self.store, "restore")
            .unwrap();
        f.call(&mut self.store, snap.len() as i32).unwrap()
    }
    fn pitch(&mut self, light: i64) -> i64 {
        let f = self
            .inst
            .get_typed_func::<i64, i64>(&mut self.store, "pitch")
            .unwrap();
        f.call(&mut self.store, light).unwrap()
    }
}

/// (tick, kind, aux, subject) of every record of a log window.
fn records(log: &[u8]) -> Vec<(u64, u16, u16, u32)> {
    log[48..]
        .chunks(32)
        .map(|r| {
            (
                u64::from_le_bytes(r[0..8].try_into().unwrap()),
                u16::from_le_bytes([r[8], r[9]]),
                u16::from_le_bytes([r[10], r[11]]),
                u32::from_le_bytes(r[12..16].try_into().unwrap()),
            )
        })
        .collect()
}

#[test]
fn principle_two_ticks_without_allocating() {
    let mut w = World::from(&build());
    assert_eq!(w.i32_of("world_tick_us"), 16667);
    // RFC 0003 M5: a tick allocates nothing, so 3,000 ticks (50 s) can't
    // exhaust the bump heap (it traps within a few hundred if a tick builds records).
    for _ in 0..3000 {
        w.tick();
    }
    assert_eq!(w.i64_of("world_tick"), 3000);
    // the pitches music.harmony computed in init: root, major third, fifth, octave over 220 Hz
    let p: Vec<i64> = (0..4).map(|i| w.pitch(i)).collect();
    assert_eq!(p, vec![220000, 275000, 330000, 440000]);
}

/// RFC 0010 §3.5's oracle: a live narrative with acts, replayed from its log
/// in a fresh instance, reaches the same state hash at every tick and
/// regenerates the same log, sound included.
#[test]
fn a_live_narrative_replays_to_the_same_hashes_and_log() {
    let wasm = build();
    let mut live = World::from(&wasm);
    let acts: &[(usize, i64, i64)] = &[
        (60, DRIFT, 2),
        (240, DRIFT, 2),
        (300, AROUSE, 1),
        (360, VALENCE, 0),
        (380, VALENCE, 0),
        (400, VALENCE, 0),
        (480, RETUNE, 1),
        (600, STILL, 0),
        (700, STILL, 0),
    ];
    let mut hashes = Vec::new();
    for t in 0..900 {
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
    assert!(!recs.iter().any(|r| r.1 == NOTE && r.0 > 601 && r.0 <= 700));
    assert!(recs.iter().any(|r| r.1 == NOTE && r.0 > 702));

    let mut replay = World::from(&wasm);
    assert_eq!(replay.set_replay(&log), 0);
    for (t, want) in hashes.iter().enumerate() {
        replay.tick();
        assert_eq!(&replay.hash(), want, "state hash at tick {}", t + 1);
    }
    assert_eq!(replay.log(), log, "the same log, sound included");
}

/// RFC 0009: a world restored at tick T in a fresh instance runs on like the
/// run that was never cut: the same state hash at every later tick and the
/// same log after T, sound included.
#[test]
fn a_restored_world_runs_on_like_the_whole_run() {
    let wasm = build();
    let acts: &[(usize, i64, i64)] = &[
        (40, DRIFT, 2),
        (120, VALENCE, 0),
        (130, VALENCE, 0),
        (140, VALENCE, 0),
        (200, AROUSE, 1),
        (260, DRIFT, 2),
        (300, RETUNE, 3),
    ];
    let cut = 150;
    let run = |w: &mut World, from: usize, to: usize, hashes: &mut Vec<Vec<u8>>| {
        for t in from..to {
            for &(at, code, subject) in acts {
                if at == t {
                    w.ask(code, subject);
                }
            }
            w.tick();
            hashes.push(w.hash());
        }
    };
    let mut whole = World::from(&wasm);
    let mut want = Vec::new();
    run(&mut whole, 0, cut, &mut want);
    let snap = whole.snapshot();
    run(&mut whole, cut, 400, &mut want);
    let whole_log: Vec<_> = records(&whole.log())
        .into_iter()
        .filter(|r| r.0 > cut as u64)
        .collect();

    let mut child = World::from(&wasm);
    assert_eq!(child.restore(&snap), 0);
    assert_eq!(child.i64_of("world_tick"), cut as i64);
    assert_eq!(child.hash(), want[cut - 1], "the hash right after restore");
    // troubled (minor) third and the drifted fifth
    assert_eq!(child.pitch(1), 264000);
    assert_eq!(child.pitch(2), 334125);
    let mut got = Vec::new();
    run(&mut child, cut, 400, &mut got);
    for (i, h) in got.iter().enumerate() {
        assert_eq!(h, &want[cut + i], "state hash at tick {}", cut + i + 1);
    }
    assert_eq!(
        records(&child.log()),
        whole_log,
        "the same log after the cut, sound included"
    );
}

/// RFC 0009 and the ui library: a snapshot keeps the parent's GPU handles,
/// which mean nothing to a fresh host. `restored()` calls `ui_restored()`, so
/// the child builds its own glyph atlas on its first frame.
#[test]
fn a_restored_world_builds_its_own_atlas() {
    let wasm = build();
    let mut parent = World::from(&wasm);
    for _ in 0..5 {
        assert_eq!(parent.i32_of("frame"), 0);
    }
    assert_eq!(
        parent.textures.load(Ordering::SeqCst),
        1,
        "the parent's atlas"
    );
    let snap = parent.snapshot();

    let mut child = World::from(&wasm);
    assert_eq!(child.restore(&snap), 0);
    for _ in 0..5 {
        assert_eq!(child.i32_of("frame"), 0);
    }
    assert_eq!(
        child.textures.load(Ordering::SeqCst),
        1,
        "the child builds its own atlas, once"
    );
}
