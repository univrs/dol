//! RFC 0010 §3.5: recorded commands. A world that calls `tick_command`
//! writes each tick's command to the log, so a segment of that log replays
//! in a fresh instance to the same state and the same events. Actions the
//! host calls outside a tick are queued as commands.

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::WasmCompiler;
use wasmtime::{Engine, Instance, Linker, Module, Store, Val, ValType};

/// The owner (actor 1) may add; anyone else is refused by a norm. The
/// world's own command is "add n", asked for between ticks with `ask`.
const ADDER: &str = r#"
sex var COUNT: i64 = 0
sex var ASK: i64 = 0
sex var WHO: i64 = 0
sex var TICK: i64 = 0
role adder.owner(a: i64) { holds { a == 1 } }
role adder.other(a: i64) { holds { a != 1 } }
action add(by: i64, n: i64) { COUNT = COUNT + n }
norm adder.others_cannot_add { prohibit adder.other to add(by, n) }

sex fun ask(who: i64, n: i64) -> i32 {
    WHO = who
    ASK = n
    return 0
}

sex fun tick() -> i32 {
    TICK = TICK + 1
    begin_tick(TICK)
    let c = tick_command(TICK, ASK as i32, WHO as i32, 0, 0, 0) as i64
    if c > 0 {
        let ok = add(command_subject(), c)
    }
    if c >= 0 {
        ASK = 0
    }
    check_rules(TICK)
    return 0
}

sex fun init() -> i32 {
    return 0
}

fun count() -> i64 {
    return COUNT
}
"#;

const COMMAND: u16 = 4;
const ACTION_REFUSED: u16 = 0x8006;
const QUEUED: i64 = 2;
const INVALID_ARGUMENT: i64 = -2;
const RESOURCE_LIMIT: i64 = -4;
/// `add` is the world's only action, so its code is the first.
const ADD: u16 = 0xFF00;

fn compile(src: &str) -> Result<Vec<u8>, String> {
    let file = parse_dol_file(src).map_err(|e| format!("{e:?}"))?;
    let mut c = WasmCompiler::new();
    let wasm = c.compile_file(&file).map_err(|e| e.message)?;
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    Ok(wasm)
}

/// One scripted tick: who asks, n, and an optional host call `add(by, k)`.
type Step = (i64, i64, Option<(i64, i64)>);

/// A log record: tick, kind, aux, subject, values.
type Rec = (i64, u16, u16, u32, [i32; 3]);

struct World {
    store: Store<()>,
    inst: Instance,
    /// Every record the world logged, drained after each call.
    log: Vec<[u8; 32]>,
    /// The log's 48-byte header, for building segments.
    header: Vec<u8>,
}

impl World {
    fn new(wasm: &[u8]) -> Self {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("vudo_world_v1", "host_rule_check", |_: i32| -> i32 { 1 })
            .unwrap();
        let mut store = Store::new(&engine, ());
        let inst = linker.instantiate(&mut store, &module).expect("links");
        let mut w = World {
            store,
            inst,
            log: Vec::new(),
            header: Vec::new(),
        };
        assert_eq!(w.call("init", &[]), 0);
        w
    }

    fn adder() -> Self {
        World::new(&compile(ADDER).unwrap_or_else(|e| panic!("compile: {e}")))
    }

    fn call(&mut self, name: &str, args: &[i64]) -> i64 {
        let f = self
            .inst
            .get_func(&mut self.store, name)
            .unwrap_or_else(|| panic!("exports {name}"));
        let ty = f.ty(&self.store);
        assert_eq!(ty.params().len(), args.len(), "{name} arity");
        let params: Vec<Val> = ty
            .params()
            .zip(args)
            .map(|(t, &a)| match t {
                ValType::I64 => Val::I64(a),
                ValType::I32 => Val::I32(i32::try_from(a).expect("fits i32")),
                t => panic!("{name}: parameter type {t:?}"),
            })
            .collect();
        let mut out = vec![Val::I32(0); ty.results().len()];
        f.call(&mut self.store, &params, &mut out)
            .unwrap_or_else(|e| panic!("{name}{args:?} traps: {e}"));
        let r = match out.first() {
            Some(Val::I32(v)) => i64::from(*v),
            Some(Val::I64(v)) => *v,
            None => 0,
            Some(v) => panic!("{name} returns {v:?}"),
        };
        self.drain();
        r
    }

    fn mem(&mut self) -> &mut [u8] {
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data_mut(&mut self.store)
    }

    /// Keep the window's records and drain them (RFC 0010 §3.2).
    fn drain(&mut self) {
        let ptr = self.raw("input_log_ptr") as usize;
        let len = self.raw("input_log_len") as usize;
        let bytes = self.mem()[ptr..ptr + len].to_vec();
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        self.header = bytes[..48].to_vec();
        for i in 0..count as usize {
            self.log
                .push(bytes[48 + 32 * i..80 + 32 * i].try_into().unwrap());
        }
        let drain = self
            .inst
            .get_typed_func::<i32, i32>(&mut self.store, "input_log_drain")
            .unwrap();
        assert_eq!(drain.call(&mut self.store, count as i32).unwrap(), 0);
    }

    fn raw(&mut self, name: &str) -> i32 {
        self.inst
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap()
            .call(&mut self.store, ())
            .unwrap()
    }

    fn tick(&mut self) {
        assert_eq!(self.call("tick", &[]), 0);
    }

    fn count(&mut self) -> i64 {
        self.call("count", &[])
    }

    fn records(&self) -> Vec<Rec> {
        self.log.iter().map(decode).collect()
    }

    /// The segment of records from `from` on, as RFC 0010 §3.4 frames it.
    fn segment(&self, from: usize) -> Vec<u8> {
        let recs = &self.log[from..];
        let mut seg = self.header.clone();
        seg[8..12].copy_from_slice(&(recs.len() as u32).to_le_bytes());
        seg[12..16].copy_from_slice(&0u32.to_le_bytes());
        for r in recs {
            seg.extend_from_slice(r);
        }
        seg
    }

    /// Writes `seg` into the scratch buffer and calls `set_replay`.
    fn set_replay(&mut self, seg: &[u8]) -> i64 {
        let at = self.call("scratch_ptr", &[seg.len() as i64]);
        assert_ne!(at, 0, "scratch holds {} bytes", seg.len());
        let at = at as usize;
        self.mem()[at..at + seg.len()].copy_from_slice(seg);
        self.call("set_replay", &[seg.len() as i64])
    }
}

fn decode(r: &[u8; 32]) -> Rec {
    let i32_at = |o: usize| i32::from_le_bytes(r[o..o + 4].try_into().unwrap());
    (
        i64::from_le_bytes(r[..8].try_into().unwrap()),
        u16::from_le_bytes([r[8], r[9]]),
        u16::from_le_bytes([r[10], r[11]]),
        u32::from_le_bytes(r[12..16].try_into().unwrap()),
        [i32_at(20), i32_at(24), i32_at(28)],
    )
}

/// The world's own command is applied and recorded with its code and subject.
#[test]
fn the_tick_command_is_applied_and_recorded() {
    let mut w = World::adder();
    w.call("ask", &[1, 5]);
    w.tick();
    assert_eq!(w.count(), 5);
    assert_eq!(w.records(), vec![(1, COMMAND, 5, 1, [0, 0, 0])]);
    assert_eq!(w.call("world_tick", &[]), 1);
    // A tick with no command records the plain input record.
    w.tick();
    assert_eq!(w.records()[1], (2, 0, 0, 0, [0, 0, 0]));
}

/// An action called outside a tick is queued: it returns 2, changes nothing
/// yet, and runs at the next tick, ahead of the world's own command.
#[test]
fn an_action_called_outside_a_tick_is_queued() {
    let mut w = World::adder();
    w.call("ask", &[1, 5]);
    assert_eq!(w.call("add", &[1, 3]), QUEUED);
    assert_eq!(w.count(), 0, "a queued call changes nothing");
    w.tick();
    assert_eq!(w.count(), 3, "the queue goes first");
    assert_eq!(w.records()[0], (1, COMMAND, ADD, 1, [3, 0, 0]));
    w.tick();
    assert_eq!(w.count(), 8, "the world's command waited, it was not lost");
    assert_eq!(w.records()[1], (2, COMMAND, 5, 1, [0, 0, 0]));
}

/// The verdict on a queued call comes at the tick that applies it: a
/// refusal is logged at that tick.
#[test]
fn a_queued_refusal_is_logged_at_the_applying_tick() {
    let mut w = World::adder();
    assert_eq!(w.call("add", &[2, 3]), QUEUED, "never 0 out of a tick");
    assert!(w.records().is_empty(), "nothing is logged at the call");
    w.tick();
    assert_eq!(w.count(), 0);
    let recs = w.records();
    assert_eq!(recs[0], (1, COMMAND, ADD, 2, [3, 0, 0]));
    assert_eq!(recs[1].0, 1);
    assert_eq!(recs[1].1, ACTION_REFUSED);
}

#[test]
fn the_queue_holds_64_commands() {
    let mut w = World::adder();
    for _ in 0..64 {
        assert_eq!(w.call("add", &[1, 1]), QUEUED);
    }
    assert_eq!(w.call("add", &[1, 1]), RESOURCE_LIMIT);
    for _ in 0..64 {
        w.tick();
    }
    assert_eq!(w.count(), 64);
    assert_eq!(w.call("add", &[1, 1]), QUEUED, "room again once applied");
}

/// A world code in the action range is refused and applies nothing.
#[test]
fn tick_command_refuses_the_action_range() {
    let mut w = World::adder();
    w.call("ask", &[1, i64::from(ADD)]);
    w.tick();
    assert_eq!(w.count(), 0);
    assert_eq!(w.records(), vec![(1, 0, 0, 0, [0, 0, 0])]);
}

/// The oracle: a live run's segment, replayed in a fresh instance, reaches
/// the same state at every tick and regenerates the same events, including
/// queued actions and their refusals.
#[test]
fn a_segment_replays_to_the_same_state_and_events() {
    let wasm = compile(ADDER).unwrap();
    let mut live = World::new(&wasm);
    let mut counts = Vec::new();
    // (who asks, n, a host call to `add` before the tick)
    let script: [Step; 6] = [
        (1, 5, None),
        (0, 0, Some((1, 2))),
        (2, 7, None),
        (1, 1, Some((2, 9))),
        (0, 0, None),
        (1, 4, Some((1, 10))),
    ];
    for (who, n, call) in script {
        live.call("ask", &[who, n]);
        if let Some((by, k)) = call {
            assert_eq!(live.call("add", &[by, k]), QUEUED);
        }
        live.tick();
        counts.push(live.count());
    }
    // Two more ticks apply the commands that waited.
    for _ in 0..2 {
        live.tick();
        counts.push(live.count());
    }

    let mut replay = World::new(&wasm);
    assert_eq!(replay.set_replay(&live.segment(0)), 0);
    for (i, want) in counts.iter().enumerate() {
        replay.tick();
        assert_eq!(replay.count(), *want, "state at tick {}", i + 1);
    }
    assert_eq!(replay.records(), live.records(), "the same events");
    assert!(
        live.records().iter().any(|r| r.1 == ACTION_REFUSED),
        "the run includes a refusal"
    );
}

/// After the segment runs out, the world's own commands apply again.
#[test]
fn replay_ends_with_the_segment() {
    let wasm = compile(ADDER).unwrap();
    let mut live = World::new(&wasm);
    live.call("ask", &[1, 5]);
    live.tick();
    let mut w = World::new(&wasm);
    assert_eq!(w.set_replay(&live.segment(0)), 0);
    w.tick();
    assert_eq!(w.count(), 5, "the recorded command");
    w.call("ask", &[1, 2]);
    w.tick();
    assert_eq!(w.count(), 7, "then the world's own");
    assert_eq!(w.records()[1], (2, COMMAND, 2, 1, [0, 0, 0]));
}

#[test]
fn set_replay_refuses_a_malformed_segment() {
    let wasm = compile(ADDER).unwrap();
    let mut live = World::new(&wasm);
    for n in 1..=3 {
        live.call("ask", &[1, n]);
        live.tick();
    }
    let good = live.segment(0);
    let mut w = World::new(&wasm);

    let mut bad_magic = good.clone();
    bad_magic[0] ^= 1;
    assert_eq!(w.set_replay(&bad_magic), INVALID_ARGUMENT);

    let mut dropped = good.clone();
    dropped[12] = 1;
    assert_eq!(w.set_replay(&dropped), INVALID_ARGUMENT);

    let short = &good[..good.len() - 32];
    assert_eq!(
        w.set_replay(short),
        INVALID_ARGUMENT,
        "count and length disagree"
    );

    let gap = live.segment(1);
    assert_eq!(w.set_replay(&gap), INVALID_ARGUMENT, "starts after tick 1");

    assert_eq!(w.set_replay(&good), 0);
}

#[test]
fn a_world_that_replays_may_not_define_world_tick() {
    let src = format!("{ADDER}\nfun world_tick() -> i64 {{\n    return TICK\n}}\n");
    let e = compile(&src).unwrap_err();
    assert!(
        e.contains("`world_tick`") && e.contains("tick_command"),
        "{e}"
    );
}

#[test]
fn tick_command_needs_check_rules() {
    let src = r#"
sex var T: i64 = 0
sex fun tick() -> i32 {
    T = T + 1
    let c = tick_command(T, 0, 0, 0, 0, 0)
    return 0
}
"#;
    let e = compile(src).unwrap_err();
    assert!(e.contains("check_rules"), "{e}");
}

#[test]
fn a_host_callable_action_takes_at_most_four_arguments() {
    let src = ADDER.replace(
        "action add(by: i64, n: i64) { COUNT = COUNT + n }",
        "action add(by: i64, n: i64) { COUNT = COUNT + n }\naction wide(by: i64, a: i64, b: i64, c: i64, d: i64) { COUNT = a }",
    );
    let e = compile(&src).unwrap_err();
    assert!(e.contains("`wide`") && e.contains("four"), "{e}");
}

/// RFC 0009 with §3.5: restore to tick T, then replay the segment from
/// T + 1. `world_tick` is T after the restore, and the scratch buffer the
/// snapshot uses also holds the segment.
#[test]
fn restore_then_replay_the_rest() {
    let src = format!("{ADDER}\nsex fun restored() {{\n    return\n}}\n");
    let wasm = compile(&src).unwrap_or_else(|e| panic!("compile: {e}"));
    let mut live = World::new(&wasm);
    for n in 1..=2 {
        live.call("ask", &[1, n]);
        live.tick();
    }
    let len = live.call("snapshot", &[]) as usize;
    let at = live.call("snapshot_ptr", &[]) as usize;
    let snap = live.mem()[at..at + len].to_vec();
    let from = live.log.len();
    let mut counts = Vec::new();
    for n in 3..=5 {
        assert_eq!(live.call("add", &[1, 10 * n]), QUEUED);
        live.call("ask", &[1, n]);
        live.tick();
        counts.push(live.count());
    }

    let mut w = World::new(&wasm);
    let at = w.call("scratch_ptr", &[len as i64]) as usize;
    w.mem()[at..at + len].copy_from_slice(&snap);
    assert_eq!(w.call("restore", &[len as i64]), 0);
    assert_eq!(w.call("world_tick", &[]), 2);
    assert_eq!(w.count(), 3);
    assert_eq!(w.set_replay(&live.segment(from)), 0);
    for want in counts {
        w.tick();
        assert_eq!(w.count(), want);
    }
    assert_eq!(w.records(), live.records()[from..].to_vec());
}

/// A world with no `action`s still replays: the compiler's empty action
/// dispatcher must be a function, not a host import.
#[test]
fn a_world_without_actions_replays() {
    let src = r#"
sex var COUNT: i64 = 0
sex var ASK: i64 = 0
sex var TICK: i64 = 0

sex fun ask(n: i64) -> i32 {
    ASK = n
    return 0
}

sex fun tick() -> i32 {
    TICK = TICK + 1
    let c = tick_command(TICK, ASK as i32, 0, 0, 0, 0) as i64
    if c > 0 {
        COUNT = COUNT + c
    }
    if c >= 0 {
        ASK = 0
    }
    check_rules(TICK)
    return 0
}

sex fun init() -> i32 {
    return 0
}

fun count() -> i64 {
    return COUNT
}
"#;
    let wasm = compile(src).unwrap_or_else(|e| panic!("compile: {e}"));
    let mut live = World::new(&wasm);
    for n in [3, 0, 4] {
        live.call("ask", &[n]);
        live.tick();
    }
    assert_eq!(live.count(), 7);
    let mut w = World::new(&wasm);
    assert_eq!(w.set_replay(&live.segment(0)), 0);
    for _ in 0..3 {
        w.tick();
    }
    assert_eq!(w.count(), 7);
    assert_eq!(w.records(), live.records());
}

/// A world with snapshots, for the restore tests below.
fn adder_with_snapshots() -> Vec<u8> {
    compile(&format!("{ADDER}\nsex fun restored() {{\n    return\n}}\n"))
        .unwrap_or_else(|e| panic!("compile: {e}"))
}

/// The snapshot bytes of `w` at its current tick.
fn snapshot(w: &mut World) -> Vec<u8> {
    let len = w.call("snapshot", &[]) as usize;
    let at = w.call("snapshot_ptr", &[]) as usize;
    w.mem()[at..at + len].to_vec()
}

fn restore(w: &mut World, snap: &[u8]) {
    let at = w.call("scratch_ptr", &[snap.len() as i64]) as usize;
    w.mem()[at..at + snap.len()].copy_from_slice(snap);
    assert_eq!(w.call("restore", &[snap.len() as i64]), 0);
}

/// RFC 0010 §3.4: replay takes a segment. Restore its snapshot, then
/// `set_replay` on the whole log: records at or before the restored tick
/// are skipped, and the replay matches the live run from T + 1.
#[test]
fn after_restore_set_replay_skips_records_up_to_the_restored_tick() {
    let wasm = adder_with_snapshots();
    let mut live = World::new(&wasm);
    let mut snap = Vec::new();
    let mut counts = Vec::new();
    for n in 1..=6 {
        if n == 4 {
            assert_eq!(live.call("add", &[1, 100]), QUEUED);
        }
        live.call("ask", &[1, n]);
        live.tick();
        counts.push(live.count());
        if n == 3 {
            snap = snapshot(&mut live);
        }
    }
    let mut w = World::new(&wasm);
    restore(&mut w, &snap);
    assert_eq!(w.call("world_tick", &[]), 3);
    assert_eq!(w.set_replay(&live.segment(0)), 0, "the whole log");
    for want in &counts[3..] {
        w.tick();
        assert_eq!(w.count(), *want);
    }
    let from = live.records().iter().position(|r| r.0 == 4).unwrap();
    assert_eq!(w.records(), live.records()[from..].to_vec());
}

/// Restore returns the world to tick T exactly: the queue of host action
/// calls (not committed state) is cleared, and tick T + 1 runs again even
/// if this instance already ran it.
#[test]
fn restore_clears_the_queue_and_the_tick_command_guard() {
    let wasm = adder_with_snapshots();
    let mut w = World::new(&wasm);
    w.call("ask", &[1, 2]);
    w.tick();
    let snap = snapshot(&mut w);
    // Tick 2 runs, and a host call is queued for tick 3.
    w.call("ask", &[1, 5]);
    w.tick();
    assert_eq!(w.call("add", &[1, 100]), QUEUED);
    restore(&mut w, &snap);
    assert_eq!((w.call("world_tick", &[]), w.count()), (1, 2));
    // Tick 2 again: the world's own command applies, not a stale queued
    // action, and tick_command is not refused as a second command of tick 2.
    w.call("ask", &[1, 7]);
    w.tick();
    assert_eq!(w.count(), 9);
    w.tick();
    assert_eq!(w.count(), 9, "the queued call did not survive the restore");
}
