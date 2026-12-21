//! RFC 0003 P5 "Spatial: sectors, transforms, movement" on the native host
//! with the committed `worlds/spirits/orrery/orrery.wasm`.
//!
//! A scripted session (manual clock; walking, running and strafing relative
//! to the camera heading; orbit, log zoom to 10^10 m, God view, pan across
//! sectors, follow) runs against the headless fake GPU. Every packet must
//! validate; the final state hash must match
//! `worlds/conformance/spirit_orrery/` and must not depend on render
//! availability, on headless replay of the guest's log, on a snapshot /
//! restore in the middle of a run, or on `set_focus`, `inspect` and camera
//! input. The InspectorFrame at a fixed tick matches a golden.

use std::collections::BTreeSet;
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use vudo_world_host_native::abi::spec;
use vudo_world_host_native::handles::decode;
use vudo_world_host_native::host::{Clock, ManualClock};
use vudo_world_host_native::linker::{new_linker, MODULE};
use vudo_world_host_native::{
    CapabilityPolicy, Decision, Family, HostConfig, HostState, InputEvent, RecordedPacket,
};
use wasmtime::{Engine, Instance, Module, Store};

const KEY_DOWN: u16 = 1;
const KEY_UP: u16 = 2;
const POINTER_MOVE: u16 = 3;
const BUTTON_DOWN: u16 = 4;
const BUTTON_UP: u16 = 5;
const WHEEL: u16 = 6;
const FOCUS: u16 = 7;

// HID usage IDs (orrery README).
const W: u32 = 0x1A;
const A: u32 = 0x04;
const S: u32 = 0x16;
const D: u32 = 0x07;
const F: u32 = 0x09;
const G: u32 = 0x0A;
const SHIFT: u32 = 0xE1;

/// Entities after genesis, and the ones drawn (all but the 39 frames).
const ENTITIES: usize = 1064;
const DRAWN: u32 = 1025;
/// Entity indices fixed by the genesis order.
const AVATAR: (i32, i32) = (1, 0);
const STAR: (i32, i32) = (2, 0);

/// Frames in the script, and the committed tick it ends on.
const FRAMES: usize = 700;
// 12.250 s of clock after the first frame (the 300 ms hitch clamped to 250 ms)
// = 735 ticks, minus 11 dropped by the catch-up limit at the hitch, plus 14
// `tick()` calls and the genesis tick.
const FINAL_TICK: u64 = 739;

fn worlds() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ev(kind: u16, code: u32, x: i32, y: i32) -> InputEvent {
    InputEvent {
        kind,
        modifiers: 0,
        code,
        x,
        y,
    }
}

/// A guest call the script makes besides `frame()`.
#[derive(Clone, Copy)]
enum Call {
    SetFocus(i32, i32),
    Inspect,
}

/// What one script step does besides `frame()`.
struct Step {
    dt_us: i64,
    events: Vec<InputEvent>,
    calls: Vec<Call>,
    /// Also call the `tick()` export after the frame.
    extra_tick: bool,
}

fn key(events: &mut Vec<InputEvent>, kind: u16, code: u32) {
    events.push(ev(kind, code, 0, 0));
}

/// The normative script. `look > 0` adds presentation-only activity that
/// must not matter: wheel zoom, God-view toggles, pitch drags, pans, yaw
/// drags while the avatar stands still (out and back, or after the last
/// step), `set_focus` and `inspect` calls.
fn script(look: u32) -> Vec<Step> {
    let dts = [16_667, 16_666, 8_000, 33_334, 16_667, 25_000, 4_000];
    (0..FRAMES)
        .map(|i| {
            let mut events = Vec::new();
            let mut calls = Vec::new();
            match i {
                // Walk forward along heading 0 (−Z).
                10 => key(&mut events, KEY_DOWN, W),
                90 => key(&mut events, KEY_UP, W),
                // Orbit: 20 × 10 px right = yaw −1 rad.
                99 => events.push(ev(POINTER_MOVE, 0, 400, 300)),
                100 => events.push(ev(BUTTON_DOWN, 0, 0, 0)),
                101..=120 => events.push(ev(POINTER_MOVE, 0, 400 + 10 * (i as i32 - 100), 300)),
                121 => events.push(ev(BUTTON_UP, 0, 0, 0)),
                // Run along the new heading, then diagonally.
                130 => {
                    key(&mut events, KEY_DOWN, SHIFT);
                    key(&mut events, KEY_DOWN, W);
                }
                220 => key(&mut events, KEY_DOWN, D),
                300 => {
                    key(&mut events, KEY_UP, W);
                    key(&mut events, KEY_UP, D);
                    key(&mut events, KEY_UP, SHIFT);
                }
                // Zoom out to the 10^10 m limit, God view, pan, follow.
                310..=360 => events.push(ev(WHEEL, 0, 0, 20_000)),
                370 => {
                    key(&mut events, KEY_DOWN, G);
                    key(&mut events, KEY_UP, G);
                }
                399 => events.push(ev(POINTER_MOVE, 0, 300, 300)),
                400 => events.push(ev(BUTTON_DOWN, 2, 0, 0)),
                401..=420 => events.push(ev(POINTER_MOVE, 0, 300 - 15 * (i as i32 - 400), 300)),
                421 => events.push(ev(BUTTON_UP, 2, 0, 0)),
                430 => {
                    key(&mut events, KEY_DOWN, F);
                    key(&mut events, KEY_UP, F);
                }
                440..=470 => events.push(ev(WHEEL, 0, 0, -40_000)),
                // Strafe left, then lose focus while walking back.
                480 => key(&mut events, KEY_DOWN, A),
                560 => {
                    key(&mut events, KEY_UP, A);
                    key(&mut events, KEY_DOWN, S);
                }
                600 => events.push(ev(FOCUS, 0, 0, 0)), // releases S
                _ => {}
            }
            if look > 0 {
                let k = look as i32;
                let j = i as i32;
                if i % 17 == 3 {
                    events.push(ev(WHEEL, 0, 0, 1000 * (k - 2)));
                }
                if i % 97 == 11 {
                    key(&mut events, KEY_DOWN, G);
                }
                if i % 25 == 0 {
                    calls.push(Call::Inspect);
                }
                match i {
                    50 => calls.push(Call::SetFocus(STAR.0, STAR.1)),
                    60 => calls.push(Call::SetFocus(-1, 0)),
                    65 => calls.push(Call::SetFocus(AVATAR.0, AVATAR.1)),
                    // Pitch-only drag while walking (pointer lands back on
                    // the base script's last position before frame 399).
                    150 => events.push(ev(BUTTON_DOWN, 0, 0, 0)),
                    151..=160 => events.push(ev(POINTER_MOVE, 0, 600, 300 + k * (j - 150))),
                    161 => events.push(ev(BUTTON_UP, 0, 0, 0)),
                    // Yaw out and back while standing still.
                    320 => events.push(ev(BUTTON_DOWN, 0, 0, 0)),
                    321 => events.push(ev(POINTER_MOVE, 0, 600 + 37 * k, 300)),
                    322 => events.push(ev(POINTER_MOVE, 0, 600, 300)),
                    323 => events.push(ev(BUTTON_UP, 0, 0, 0)),
                    // Any orbit after the last step.
                    620 => events.push(ev(BUTTON_DOWN, 0, 0, 0)),
                    621..=660 => {
                        events.push(ev(POINTER_MOVE, 0, 300 + 9 * k * (j - 620), 200 + j % 7))
                    }
                    661 => events.push(ev(BUTTON_UP, 0, 0, 0)),
                    670 => calls.push(Call::SetFocus(STAR.0, STAR.1)),
                    _ => {}
                }
            }
            Step {
                dt_us: if i == 333 {
                    300_000
                } else {
                    dts[i % dts.len()]
                },
                events,
                calls,
                extra_tick: i % 50 == 49,
            }
        })
        .collect()
}

struct Orrery {
    store: Store<HostState>,
    instance: Instance,
    clock: ManualClock,
}

impl Orrery {
    fn boot(policy: CapabilityPolicy, unavailable: &[Family]) -> Orrery {
        let engine = Engine::default();
        let linker = new_linker(&engine).unwrap();
        let module = Module::new(&engine, wasm_bytes()).unwrap();
        let (clock, manual) = Clock::manual();
        let config = HostConfig {
            clock,
            unavailable: unavailable.iter().copied().collect(),
            ..HostConfig::default()
        };
        let mut store = Store::new(&engine, HostState::new(policy, config));
        let instance = linker.instantiate(&mut store, &module).unwrap();
        let mut o = Orrery {
            store,
            instance,
            clock: manual,
        };
        assert_eq!(o.call("init"), 0);
        o
    }

    fn call(&mut self, name: &str) -> i32 {
        let f = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }

    fn call1(&mut self, name: &str, a: i32) -> i32 {
        let f = self
            .instance
            .get_typed_func::<i32, i32>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, a).unwrap()
    }

    fn set_focus(&mut self, index: i32, generation: i32) -> i32 {
        let f = self
            .instance
            .get_typed_func::<(i32, i32), i32>(&mut self.store, "set_focus")
            .unwrap();
        f.call(&mut self.store, (index, generation)).unwrap()
    }

    fn mem(&mut self, ptr: i32, len: usize) -> Vec<u8> {
        let m = self.instance.get_memory(&mut self.store, "memory").unwrap();
        m.data(&self.store)[ptr as usize..ptr as usize + len].to_vec()
    }

    /// Copy `bytes` into the guest scratch buffer.
    fn put_scratch(&mut self, bytes: &[u8]) {
        let p = self.call1("scratch_ptr", bytes.len() as i32);
        assert!(p > 0);
        let m = self.instance.get_memory(&mut self.store, "memory").unwrap();
        m.data_mut(&mut self.store)[p as usize..p as usize + bytes.len()].copy_from_slice(bytes);
    }

    fn hash(&mut self) -> [u8; 32] {
        let p = self.call("state_hash_ptr");
        self.mem(p, 32).try_into().unwrap()
    }

    fn world_tick(&mut self) -> u64 {
        let f = self
            .instance
            .get_typed_func::<(), i64>(&mut self.store, "world_tick")
            .unwrap();
        f.call(&mut self.store, ()).unwrap() as u64
    }

    fn input_log(&mut self) -> Vec<u8> {
        let (p, n) = (self.call("input_log_ptr"), self.call("input_log_len"));
        self.mem(p, n as usize)
    }

    fn snapshot(&mut self) -> Vec<u8> {
        let n = self.call("snapshot");
        assert!(n > 0);
        let p = self.call("snapshot_ptr");
        self.mem(p, n as usize)
    }

    fn inspect(&mut self) -> Vec<u8> {
        let n = self.call("inspect");
        assert!(n > 0);
        let p = self.call("inspect_ptr");
        self.mem(p, n as usize)
    }

    fn packets(&self) -> &[RecordedPacket] {
        self.store.data().submitted_packets()
    }

    fn step(&mut self, step: Step) -> i32 {
        self.clock.advance_us(step.dt_us);
        for e in step.events {
            self.store.data_mut().push_input(e);
        }
        for c in step.calls {
            match c {
                Call::SetFocus(i, g) => assert_eq!(self.set_focus(i, g), 0),
                Call::Inspect => {
                    let f = self.inspect();
                    assert_eq!(f.len(), 64 + 80 * ENTITIES);
                }
            }
        }
        assert_eq!(self.call("frame"), 0);
        let status = self.call("render_status");
        if step.extra_tick {
            assert_eq!(self.call("tick"), 0);
        }
        status
    }

    /// Push keys, then run one `tick()`.
    fn tick_with(&mut self, events: &[InputEvent]) {
        for e in events {
            self.store.data_mut().push_input(*e);
        }
        assert_eq!(self.call("tick"), 0);
    }
}

/// Runs the script; returns the orrery and the render status per frame.
fn run(policy: CapabilityPolicy, unavailable: &[Family], look: u32) -> (Orrery, Vec<i32>) {
    let mut o = Orrery::boot(policy, unavailable);
    let statuses = script(look).into_iter().map(|s| o.step(s)).collect();
    (o, statuses)
}

/// A fixed continuation: 200 ticks of strafing and running.
fn continuation() -> Vec<Vec<InputEvent>> {
    (0..200)
        .map(|i| match i {
            0 => vec![ev(KEY_DOWN, D, 0, 0)],
            60 => vec![ev(KEY_DOWN, SHIFT, 0, 0), ev(KEY_DOWN, W, 0, 0)],
            150 => vec![ev(KEY_UP, D, 0, 0), ev(KEY_UP, W, 0, 0)],
            _ => Vec::new(),
        })
        .collect()
}

fn wasm_bytes() -> Vec<u8> {
    std::fs::read(worlds().join("spirits/orrery/orrery.wasm")).expect("committed orrery.wasm")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `WORLD_KERNEL_BLESS=1` rewrites the golden (kernel convention).
fn assert_golden(rel: &str, actual: &[u8]) {
    let path = worlds().join("conformance").join(rel);
    if std::env::var_os("WORLD_KERNEL_BLESS").is_some() {
        std::fs::write(&path, hex(actual) + "\n").unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden {}; actual {}", path.display(), hex(actual)));
    assert_eq!(want.trim(), hex(actual), "golden mismatch for {rel}");
}

fn le_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn le_i64(b: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}
fn le_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(le_u32(b, at))
}

#[test]
fn o01_imports_and_exports_are_exact() {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm_bytes()).unwrap();
    let toml: BTreeSet<&str> = spec().functions.iter().map(|f| f.name.as_str()).collect();
    let imports: Vec<String> = module
        .imports()
        .map(|i| {
            assert_eq!(i.module(), MODULE, "import outside vudo_world_v1");
            assert!(toml.contains(i.name()), "{} not in the ABI TOML", i.name());
            i.name().to_string()
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(
        imports,
        [
            "host_gpu_create_material",
            "host_gpu_create_mesh",
            "host_gpu_submit",
            "host_input_poll",
            "host_surface_info",
            "host_time_monotonic_us",
        ]
    );
    let mut exports: Vec<_> = module.exports().map(|e| e.name().to_string()).collect();
    exports.sort();
    assert_eq!(
        exports,
        [
            "frame",
            "init",
            "input_log_len",
            "input_log_ptr",
            "inspect",
            "inspect_ptr",
            "memory",
            "render_status",
            "restore",
            "scratch_ptr",
            "set_focus",
            "set_replay",
            "snapshot",
            "snapshot_ptr",
            "state_hash_ptr",
            "tick",
            "vcil_record_event",
            "world_id_ptr",
            "world_tick"
        ]
    );
    world_dol_declares(
        &module,
        &orrery_spirit::world_dol::manifest::EXPORTS,
        &orrery_spirit::world_dol::manifest::CAPABILITIES,
    );
    let _ = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
}

#[test]
fn o02_scripted_session_validates_and_matches_golden() {
    let (mut o, statuses) = run(CapabilityPolicy::grant_all(), &[], 0);
    assert_eq!(o.world_tick(), FINAL_TICK);
    assert!(statuses.iter().all(|&s| s == 0), "every submit SUCCESS");
    // Recorded packets passed the host's full validation.
    let packets = o.packets().to_vec();
    assert_eq!(packets.len(), FRAMES);
    let (meshes, _, materials) = o.store.data().live_gpu_resources();
    assert_eq!((meshes, materials), (4, 6));
    for (i, p) in packets.iter().enumerate() {
        let b = &p.bytes;
        assert_eq!(p.frame_id, i as u64 + 1);
        assert_eq!((p.item_count, p.light_count), (DRAWN, 2));
        assert_eq!(b.len(), 184 + DRAWN as usize * 48 + 2 * 32);
        for item in 0..DRAWN as usize {
            let at = 184 + 48 * item;
            assert_eq!(decode(le_u32(b, at)).family, 1);
            assert_eq!(decode(le_u32(b, at + 4)).family, 3);
        }
    }
    // Near the avatar the camera sits in the ground's sectors; zoomed out
    // to 10^10 m it sits ~10^10 m away, yet every translation is finite
    // and the ground (item 0) stays drawn relative to the camera sector.
    let near = &packets[50].bytes;
    assert!((0..=2).contains(&le_i64(near, 24)) && (67..=69).contains(&le_i64(near, 40)));
    let far = &packets[365].bytes;
    let sector_y = le_i64(far, 32);
    assert!(sector_y > 100, "God view eye high above: {sector_y}");
    // Item 1 = avatar: 0.5 m above the ground (item 0) at every frame.
    for p in [&packets[0], &packets[250], &packets[650]] {
        let dy = le_f32(&p.bytes, 184 + 48 + 12) - le_f32(&p.bytes, 184 + 12);
        assert!((dy - 0.5).abs() < 1e-3, "{dy}");
    }
    let hash = o.hash();
    assert_golden("spirit_orrery/script_state_hash.hex", &hash);
}

#[test]
fn o03_render_denied_or_unavailable_gives_same_hash() {
    let (mut granted, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let policy = CapabilityPolicy::grant_all().with(Family::Render, Decision::Denied);
    let (mut denied, statuses) = run(policy, &[], 0);
    assert!(denied.packets().is_empty());
    assert!(statuses.iter().all(|&s| s == -1), "CAPABILITY_DENIED");
    let (mut unavailable, statuses) = run(CapabilityPolicy::grant_all(), &[Family::Render], 0);
    assert!(unavailable.packets().is_empty());
    assert!(statuses.iter().all(|&s| s == -3), "RESOURCE_UNAVAILABLE");
    for other in [&mut denied, &mut unavailable] {
        assert_eq!(other.world_tick(), FINAL_TICK);
        assert_eq!(other.hash(), granted.hash());
        assert_eq!(other.snapshot(), granted.snapshot());
        assert_eq!(other.input_log(), granted.input_log());
    }
}

/// Roadmap V2: the VM records a host-side event through the optional
/// `vcil_record_event` export; it lands at the committed tick, replay
/// (headless and in-guest) skips it, and a bad kind changes nothing.
#[test]
fn o04b_vcil_record_event_from_the_host() {
    use spirit_runtime::log::{self, EVENT_RULE_FAILURE, EVENT_RULE_VIOLATION, KIND_SPAWN};
    let (mut o, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let rec = |o: &mut Orrery, kind: u16, aux: i32, subject: i32| {
        let f = o
            .instance
            .get_typed_func::<(i32, i32, i32, i32, i32, i32), i32>(
                &mut o.store,
                "vcil_record_event",
            )
            .unwrap();
        f.call(&mut o.store, (i32::from(kind), aux, subject, 0, 0, 0))
            .unwrap()
    };
    assert_eq!(rec(&mut o, EVENT_RULE_VIOLATION, 0, 2), 0);
    assert_eq!(rec(&mut o, EVENT_RULE_FAILURE, 1, 0), 0);
    let log_before = o.input_log();
    assert_eq!(rec(&mut o, KIND_SPAWN, 0, 0), -2, "INVALID_ARGUMENT");
    assert_eq!(rec(&mut o, EVENT_RULE_VIOLATION, 70000, 0), -2);
    assert_eq!(o.input_log(), log_before, "refused events change nothing");

    let d = log::decode(&log_before).expect("v3 log");
    let got: Vec<_> = d
        .events
        .iter()
        .map(|e| (e.tick, e.kind, e.aux, e.subject()))
        .collect();
    assert_eq!(
        got,
        [
            (FINAL_TICK, EVENT_RULE_VIOLATION, 0, 2),
            (FINAL_TICK, EVENT_RULE_FAILURE, 1, 0)
        ]
    );
    let world = orrery_spirit::replay(&log_before).expect("replay skips events");
    assert_eq!(world.state_hash().0, o.hash());
    let mut r = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    r.put_scratch(&log_before);
    assert_eq!(r.call1("set_replay", log_before.len() as i32), 0);
    while r.world_tick() < FINAL_TICK {
        assert_eq!(r.call("tick"), 0);
    }
    assert_eq!(r.hash(), o.hash());
}

#[test]
fn o04_headless_and_in_guest_replay_of_the_log() {
    let (mut o, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let log = o.input_log();
    // VCIL v3: 48-byte header + one 32-byte record per committed tick
    // (no events were recorded in this run).
    assert_eq!(&log[0..4], b"VCIL");
    assert_eq!(u16::from_le_bytes([log[4], log[5]]), 3);
    assert_eq!(log.len(), 48 + 32 * FINAL_TICK as usize);
    // Headless native replay (x86-64 vs wasm32, bit for bit).
    let world = orrery_spirit::replay(&log).expect("log replays");
    assert_eq!(world.tick(), FINAL_TICK);
    assert_eq!(world.state_hash().0, o.hash());
    assert_eq!(world.snapshot(), o.snapshot());
    // In-guest replay: a fresh instance fed the log through `set_replay`
    // reaches the same hash with no input at all.
    let mut r = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    r.put_scratch(&log);
    assert_eq!(r.call1("set_replay", log.len() as i32), 0);
    while r.world_tick() < FINAL_TICK {
        assert_eq!(r.call("tick"), 0);
    }
    assert_eq!(r.hash(), o.hash());
    assert_eq!(r.input_log(), log);
    // A corrupted log is rejected, never silently replayed.
    let mut bad = log.clone();
    bad[48 + 32 * 10] ^= 1;
    assert!(orrery_spirit::replay(&bad).is_err());
}

#[test]
fn o05_snapshot_restore_continue_equals_uninterrupted() {
    let (mut a, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let n = a.world_tick();
    let snap = a.snapshot();
    let mut b = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    b.put_scratch(&snap);
    assert_eq!(b.call1("restore", snap.len() as i32), 0);
    assert_eq!(b.world_tick(), n);
    assert_eq!(b.hash(), a.hash());
    // The camera is presentation state and is not in the snapshot; the
    // heading it contributes to `Move` is. Give b the same camera yaw as a
    // (the script's only yaw change: frames 99..=121) before continuing.
    let orbit: Vec<InputEvent> = script(0)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| (99..=121).contains(i))
        .flat_map(|(_, s)| s.events)
        .collect();
    for e in orbit {
        b.store.data_mut().push_input(e);
    }
    for events in continuation() {
        a.tick_with(&events);
        b.tick_with(&events);
    }
    assert_eq!(b.world_tick(), n + 200);
    assert_eq!(b.hash(), a.hash());
    assert_eq!(b.snapshot(), a.snapshot());
    // b's log restarted after the restore: snapshot + log replays it.
    let log = b.input_log();
    assert_eq!(log.len(), 48 + 32 * 200);
    let w = spirit_runtime_replay_from(&snap, &log);
    assert_eq!(w, b.hash());
    // A truncated snapshot is rejected and changes nothing.
    let mut c = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    let before = c.hash();
    c.put_scratch(&snap[..snap.len() - 1]);
    assert_ne!(c.call1("restore", snap.len() as i32 - 1), 0);
    assert_eq!(c.hash(), before);
}

fn spirit_runtime_replay_from(snap: &[u8], log: &[u8]) -> [u8; 32] {
    spirit_runtime::replay::replay_from::<orrery_spirit::content::Orrery>(Some(snap), log)
        .expect("snapshot + log replays")
        .state_hash()
        .0
}

#[test]
fn o06_focus_inspect_and_camera_never_change_the_hash() {
    let (mut base, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let base_hash = base.hash();
    let view = |o: &Orrery, f: usize| -> Vec<f32> {
        (0..16)
            .map(|k| le_f32(&o.packets()[f].bytes, 48 + 4 * k))
            .collect()
    };
    for look in 1..=3 {
        let (mut o, _) = run(CapabilityPolicy::grant_all(), &[], look);
        assert_eq!(o.hash(), base_hash, "look variant {look}");
        assert_eq!(o.input_log(), base.input_log());
        assert_ne!(view(&o, 640), view(&base, 640), "variant {look} moved");
    }
    // Control: the camera heading does steer walking. Without the orbit at
    // frames 100..121 the run along the new heading ends elsewhere.
    let mut o = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    for (i, mut s) in script(0).into_iter().enumerate() {
        if (99..=121).contains(&i) {
            s.events.clear();
        }
        o.step(s);
    }
    assert_eq!(o.world_tick(), FINAL_TICK);
    assert_ne!(o.hash(), base_hash);
}

#[test]
fn o07_inspector_frame_matches_golden() {
    // Fixed tick: 120 ticks of walking with a fixed camera, focus = star.
    let mut o = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    o.tick_with(&[ev(KEY_DOWN, W, 0, 0), ev(KEY_DOWN, D, 0, 0)]);
    for _ in 1..120 {
        o.tick_with(&[]);
    }
    assert_eq!(o.world_tick(), 121);
    assert_eq!(o.set_focus(STAR.0, STAR.1), 0);
    assert_ne!(o.set_focus(STAR.0, 7), 0); // stale generation: NOT_FOUND
    let hash = o.hash();
    let f = o.inspect();
    assert_eq!(o.hash(), hash);
    // Header.
    assert_eq!(&f[0..4], b"VINS");
    assert_eq!(u16::from_le_bytes([f[4], f[5]]), 1);
    assert_eq!(u16::from_le_bytes([f[6], f[7]]), 80);
    assert_eq!(le_u32(&f, 8) as usize, ENTITIES);
    assert_eq!(u64::from_le_bytes(f[16..24].try_into().unwrap()), 121);
    assert_eq!(f.len(), 64 + 80 * ENTITIES);
    // Records: canonical order; ground, avatar, star; parents; star focused.
    let rec = |i: usize| &f[64 + 80 * i..64 + 80 * (i + 1)];
    let kinds: Vec<u32> = (0..3).map(|i| le_u32(rec(i), 12)).collect();
    assert_eq!(kinds, [6, 5, 1]);
    assert_eq!(le_u32(rec(2), 8), u32::MAX);
    assert_eq!(le_u32(rec(2), 72) & 1, 1, "FOCUS");
    assert_eq!(le_u32(rec(2), 72) & 2, 2, "SPINNING");
    assert_eq!(le_u32(rec(1), 72), 0);
    let mut kinds = [0usize; 8];
    for i in 0..ENTITIES {
        kinds[le_u32(rec(i), 12) as usize] += 1;
    }
    assert_eq!(kinds, [0, 1, 8, 14, 1000, 1, 1, 39]);
    // A second call at the same tick and camera gives the same bytes.
    assert_eq!(o.inspect(), f);
    let digest: [u8; 32] = Sha256::digest(&f).into();
    assert_golden("spirit_orrery/inspector_frame_t121_sha256.hex", &digest);
}

/// Optional `world_id_ptr` export (world.core.v1 notes, RFC 0003 §9.2):
/// the 32 raw bytes of the WorldId the kernel derives from the manifest,
/// 0 before `init`. Presentation of provenance only: reading it never
/// changes the hash, and it is the same after a session and a restore.
#[test]
fn o08_world_id_ptr_is_the_kernel_world_id() {
    let kernel = orrery_spirit::world::manifest().world_id();
    assert_eq!(kernel, orrery_spirit::world::new_world().world_id());
    // Before init: 0 (no world yet).
    let engine = Engine::default();
    let linker = new_linker(&engine).unwrap();
    let module = Module::new(&engine, wasm_bytes()).unwrap();
    let mut store = Store::new(
        &engine,
        HostState::new(CapabilityPolicy::grant_all(), HostConfig::default()),
    );
    let instance = linker.instantiate(&mut store, &module).unwrap();
    let f = instance
        .get_typed_func::<(), i32>(&mut store, "world_id_ptr")
        .unwrap();
    assert_eq!(f.call(&mut store, ()).unwrap(), 0);

    let mut o = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    let id = |o: &mut Orrery| -> [u8; 32] {
        let p = o.call("world_id_ptr");
        assert!(p > 0);
        o.mem(p, 32).try_into().unwrap()
    };
    assert_eq!(id(&mut o), kernel.0);
    // The VCIL header carries the same WorldId (bytes 16..48).
    assert_eq!(o.input_log()[16..48], kernel.0);
    let snap = o.snapshot();
    let (mut s, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let hash = s.hash();
    assert_eq!(id(&mut s), kernel.0);
    assert_eq!(
        s.hash(),
        hash,
        "reading world_id_ptr never changes the hash"
    );
    s.put_scratch(&snap);
    assert_eq!(s.call1("restore", snap.len() as i32), 0);
    assert_eq!(id(&mut s), kernel.0);
}

/// RFC 0004 D0: `world.dol` declares exactly the module's exports (plus its
/// memory) and the capability families of its imports (C1 names:
/// `world.render.v1` → `world_render`).
fn world_dol_declares(module: &Module, exports: &[&str], capabilities: &[&str]) {
    let mut want: Vec<&str> = exports.to_vec();
    want.push("memory");
    want.sort_unstable();
    let mut got: Vec<&str> = module.exports().map(|e| e.name()).collect();
    got.sort_unstable();
    assert_eq!(got, want, "world.dol manifest.exports");
    let families: BTreeSet<String> = module
        .imports()
        .map(|i| {
            let f = spec()
                .functions
                .iter()
                .find(|f| f.name == i.name())
                .unwrap();
            f.family.trim_end_matches(".v1").replace('.', "_")
        })
        .collect();
    let declared: BTreeSet<String> = capabilities.iter().map(|c| c.to_string()).collect();
    assert_eq!(families, declared, "world.dol manifest.capabilities");
}

#[test]
fn o11_presentation_is_non_authoritative_golden() {
    // RFC 0003 §2.2: the kernel owns state + hashing; presentation (Inspector,
    // set_focus, camera-only input) MUST NOT affect the authoritative hash.
    // This records a golden with and without presentation interaction and checks
    // they are equal, so a regression that let presentation leak into the hash
    // fails conformance (not just the live o06 assertion).
    //
    // BASELINE: the scripted session with NO set_focus and NO inspect calls.
    let mut base = Orrery::boot(CapabilityPolicy::grant_all(), &[]);
    for mut step in script(0) {
        step.calls.clear(); // strip set_focus / inspect (presentation)
        base.step(step);
    }
    assert_eq!(base.world_tick(), FINAL_TICK);
    let baseline = base.hash();

    // WITH PRESENTATION: the same session plus set_focus, inspect, and
    // camera-only look input every step. Authoritative hash must be identical.
    let (mut withp, _) = run(CapabilityPolicy::grant_all(), &[], 3);
    assert_eq!(withp.world_tick(), FINAL_TICK);
    assert_eq!(
        withp.hash(),
        baseline,
        "presentation interaction changed the authoritative hash (RFC 0003 §2.2)"
    );

    // Golden fixture: baseline hash with presentation stripped.
    let golden: String = baseline.iter().map(|b| format!("{b:02x}")).collect();
    let path = worlds().join("conformance/spirit_orrery/presentation_baseline_hash.hex");
    if std::env::var("BLESS").is_ok() {
        std::fs::write(&path, format!("{golden}\n")).unwrap();
    }
    let recorded = std::fs::read_to_string(&path).unwrap();
    assert_eq!(recorded.trim(), golden, "presentation_baseline_hash.hex");
}
