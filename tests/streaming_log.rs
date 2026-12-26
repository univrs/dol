//! RFC 0010: the streaming log (`input_log_drain`), sound event kinds
//! `0x8101`–`0x8103`, per-tick caps and `world_tick_us()` in the log prelude
//! the compiler gives a world that calls `check_rules(tick)`.

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::WasmCompiler;
use wasmtime::{Engine, Instance, Linker, Module, Store};

/// A world that records `NOTES` notes each tick (from inside the world).
const SONG: &str = r#"
const WORLD_TICK_US: i64 = 16667
sex var TICK: i64 = 0
sex var NOTES: i64 = 0

sex fun tick() -> i32 {
    TICK = TICK + 1
    check_rules(TICK)
    let i = 0
    while i < NOTES {
        let s = vcil_record_event(33027, 500, 1, 440000, 0, 100000)
        i = i + 1
    }
    return 0
}

sex fun set_notes(n: i64) -> i32 {
    NOTES = n
    return 0
}
"#;

const ENVELOPE: i32 = 0x8101;
const VOICE: i32 = 0x8102;
const NOTE: i32 = 0x8103;
const OBSERVABLE: i32 = 0x8005;
const INVALID_ARGUMENT: i32 = -2;
const RESOURCE_LIMIT: i32 = -4;

fn compile(src: &str) -> Result<Vec<u8>, String> {
    let file = parse_dol_file(src).map_err(|e| format!("{e:?}"))?;
    let mut c = WasmCompiler::new();
    let wasm = c.compile_file(&file).map_err(|e| e.message)?;
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    Ok(wasm)
}

struct World {
    store: Store<()>,
    inst: Instance,
}

impl World {
    fn new(src: &str) -> Self {
        let wasm = compile(src).unwrap_or_else(|e| panic!("compile: {e}"));
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("vudo_world_v1", "host_rule_check", |_: i32| -> i32 { 1 })
            .unwrap();
        let mut store = Store::new(&engine, ());
        let inst = linker.instantiate(&mut store, &module).expect("links");
        World { store, inst }
    }

    fn has(&mut self, name: &str) -> bool {
        self.inst.get_func(&mut self.store, name).is_some()
    }

    fn call0(&mut self, name: &str) -> i32 {
        self.inst
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap()
            .call(&mut self.store, ())
            .unwrap()
    }

    fn set_notes(&mut self, n: i64) {
        self.inst
            .get_typed_func::<i64, i32>(&mut self.store, "set_notes")
            .unwrap()
            .call(&mut self.store, n)
            .unwrap();
    }

    fn event(&mut self, kind: i32, aux: i32, subject: i32, v: [i32; 3]) -> i32 {
        self.inst
            .get_typed_func::<(i32, i32, i32, i32, i32, i32), i32>(
                &mut self.store,
                "vcil_record_event",
            )
            .unwrap()
            .call(&mut self.store, (kind, aux, subject, v[0], v[1], v[2]))
            .unwrap()
    }

    fn drain(&mut self, count: i32) -> i32 {
        self.inst
            .get_typed_func::<i32, i32>(&mut self.store, "input_log_drain")
            .unwrap()
            .call(&mut self.store, count)
            .unwrap()
    }

    /// The log's header fields (count, dropped) and its raw records.
    fn log(&mut self) -> (u32, u32, Vec<[u8; 32]>) {
        let ptr = self.call0("input_log_ptr") as usize;
        let len = self.call0("input_log_len") as usize;
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        let bytes = &mem.data(&self.store)[ptr..ptr + len];
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let dropped = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let recs = (0..count as usize)
            .map(|i| bytes[48 + 32 * i..80 + 32 * i].try_into().unwrap())
            .collect();
        (count, dropped, recs)
    }

    /// Store the window's records and drain them, as RFC 0010 §3.2 says a
    /// host does after every call.
    fn drain_into(&mut self, out: &mut Vec<[u8; 32]>) {
        let (count, _, recs) = self.log();
        out.extend(recs);
        assert_eq!(self.drain(count as i32), 0);
    }
}

fn kind(r: &[u8; 32]) -> u16 {
    u16::from_le_bytes([r[8], r[9]])
}

#[test]
fn world_tick_us_is_exported_from_the_declared_constant() {
    let mut w = World::new(SONG);
    assert_eq!(w.call0("world_tick_us"), 16667);
}

/// RFC 0010 §4: each sound kind's fields are checked; `0x8100` and
/// `0x8104`… are reserved; a refused event records nothing.
#[test]
fn sound_events_are_validated() {
    let mut w = World::new(SONG);
    let ok = [
        (ENVELOPE, 800, 0, [1_000, 2_000, 3_000]),
        (VOICE, 0, 1, [2, 0, 0]),
        (NOTE, 1_000, 1, [440_000, 16_667, 1]),
    ];
    for (k, aux, subject, v) in ok {
        assert_eq!(w.event(k, aux, subject, v), 0, "{k:#x}");
    }
    let bad = [
        (0x8100, 0, 0, [16_667, 0, 0]),   // reserved (clock dropped)
        (0x8104, 0, 0, [0, 0, 0]),        // reserved
        (ENVELOPE, 1_001, 0, [0, 0, 0]),  // sustain > 1000‰
        (ENVELOPE, 0, 0, [-1, 0, 0]),     // negative attack
        (VOICE, 0, 1, [5, 0, 0]),         // unknown timbre
        (VOICE, 0, 1, [0, 256, 0]),       // envelope id > 255
        (VOICE, 1, 1, [0, 0, 0]),         // aux must be 0
        (NOTE, 500, 256, [440, 0, 1]),    // voice id > 255
        (NOTE, 500, 1, [0, 0, 1]),        // pitch must be ≥ 1 mHz
        (NOTE, 500, 1, [440, 16_668, 1]), // offset beyond the tick
        (NOTE, 500, 1, [440, 0, 0]),      // length must be ≥ 1 µs
        (NOTE, -1, 1, [440, 0, 1]),       // loudness < 0
    ];
    for (k, aux, subject, v) in bad {
        assert_eq!(
            w.event(k, aux, subject, v),
            INVALID_ARGUMENT,
            "{k:#x} {aux} {subject} {v:?}"
        );
    }
    let (count, dropped, recs) = w.log();
    assert_eq!((count, dropped), (3, 0));
    let kinds: Vec<u16> = recs.iter().map(kind).collect();
    assert_eq!(kinds, [0x8101, 0x8102, 0x8103]);
    // the note's fields land where the v3 record puts them
    let note = &recs[2];
    assert_eq!(u16::from_le_bytes([note[10], note[11]]), 1_000, "loudness");
    assert_eq!(u32::from_le_bytes(note[12..16].try_into().unwrap()), 1);
    assert_eq!(
        i32::from_le_bytes(note[20..24].try_into().unwrap()),
        440_000
    );
}

/// RFC 0010 §4: a world that records sound must declare `WORLD_TICK_US`;
/// without it there is no `world_tick_us` and a host's sound event is
/// refused; a malformed `WORLD_TICK_US` does not compile.
#[test]
fn sound_needs_the_tick_length() {
    let src = SONG.replace("const WORLD_TICK_US: i64 = 16667\n", "");
    let err = compile(&src).unwrap_err();
    assert!(err.contains("WORLD_TICK_US"), "{err}");

    let silent = src.replace("vcil_record_event(33027,", "vcil_record_event(32773,");
    let mut w = World::new(&silent);
    assert!(!w.has("world_tick_us"));
    assert_eq!(w.event(NOTE, 500, 1, [440, 0, 1]), INVALID_ARGUMENT);
    for bad in ["0", "1000001"] {
        let src = SONG.replace("16667", bad);
        let err = compile(&src).unwrap_err();
        assert!(err.contains("WORLD_TICK_US"), "{err}");
    }
}

/// RFC 0010 §5: past a per-tick cap the call is RESOURCE_LIMIT, nothing is
/// recorded and `dropped` does not count it; the caps start again each tick.
#[test]
fn per_tick_caps_refuse_without_counting_dropped() {
    let mut w = World::new(SONG);
    w.set_notes(70);
    w.call0("tick");
    let (_, dropped, recs) = w.log();
    let notes = recs.iter().filter(|r| kind(r) == 0x8103).count();
    assert_eq!((notes, dropped), (64, 0), "64 notes per tick");
    assert_eq!(w.event(NOTE, 500, 1, [440, 0, 1]), RESOURCE_LIMIT);

    for i in 0..32 {
        assert_eq!(w.event(ENVELOPE, 0, i, [0, 0, 0]), 0, "definition {i}");
    }
    assert_eq!(
        w.event(VOICE, 0, 1, [0, 0, 0]),
        RESOURCE_LIMIT,
        "32 definitions"
    );

    // events of every kind: 64 notes + 32 definitions so far this tick
    let mut taken = 96;
    while w.event(OBSERVABLE, 0, 7, [1, 2, 3]) == 0 {
        taken += 1;
    }
    assert_eq!(taken, 1_024, "1,024 events per tick");
    assert_eq!(w.event(OBSERVABLE, 0, 7, [1, 2, 3]), RESOURCE_LIMIT);
    assert_eq!(w.log().1, 0, "cap refusals are not dropped records");

    w.set_notes(1);
    w.call0("tick");
    assert_eq!(
        w.event(NOTE, 500, 1, [440, 0, 1]),
        0,
        "a new tick, new caps"
    );
}

/// RFC 0010 §3.1: drain removes the first `count` records and keeps the
/// rest in order; a bad count changes nothing.
#[test]
fn drain_removes_records_from_the_front() {
    let mut w = World::new(SONG);
    w.set_notes(3);
    w.call0("tick");
    let (count, _, recs) = w.log();
    assert_eq!(count, 4, "an input record and three notes");
    assert_eq!(w.drain(-1), INVALID_ARGUMENT);
    assert_eq!(w.drain(5), INVALID_ARGUMENT);
    assert_eq!(w.log().0, 4, "unchanged");
    assert_eq!(w.drain(0), 0);
    assert_eq!(w.drain(1), 0);
    let (count, dropped, rest) = w.log();
    assert_eq!((count, dropped), (3, 0));
    assert_eq!(rest, recs[1..]);
    assert_eq!(w.drain(3), 0);
    assert_eq!(w.log().0, 0);
}

/// RFC 0010 §3.3: what the world records does not depend on when the host
/// drains: draining after every tick, every few ticks, or never gives the
/// same narrative.
#[test]
fn draining_never_changes_the_narrative() {
    let run = |every: usize| -> Vec<[u8; 32]> {
        let mut w = World::new(SONG);
        w.set_notes(8);
        let mut out = Vec::new();
        for t in 1..=40 {
            w.call0("tick");
            if every > 0 && t % every == 0 {
                w.drain_into(&mut out);
            }
        }
        w.drain_into(&mut out);
        out
    };
    let never = run(0);
    assert_eq!(never.len(), 40 * 9);
    assert_eq!(run(1), never);
    assert_eq!(run(4), never);
    assert_eq!(run(7), never);
}

/// RFC 0010 §3: with draining, a narrative outgrows the 16,384-record
/// window without losing a record; without it, the window fills and
/// `dropped` counts.
#[test]
fn a_drained_narrative_has_no_length_limit() {
    let ticks = 2_000; // 2,000 × (1 + 8) = 18,000 records > 16,384
    let mut w = World::new(SONG);
    w.set_notes(8);
    let mut out = Vec::new();
    for _ in 0..ticks {
        w.call0("tick");
        w.drain_into(&mut out);
    }
    assert_eq!(out.len(), ticks * 9);
    assert_eq!(w.log().1, 0, "nothing dropped");

    let mut w = World::new(SONG);
    w.set_notes(8);
    for _ in 0..ticks {
        w.call0("tick");
    }
    let (count, dropped, _) = w.log();
    assert_eq!(count, 16_384);
    assert!(dropped > 0, "an undrained window fills");
}
