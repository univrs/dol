//! RFC 0003 P4 "Presentation works without changing kernel hashes", on the
//! native host with the committed `worlds/spirits/cube/cube.wasm`.
//!
//! A scripted session (manual clock, key and pointer events through
//! `HostState::push_input`, `frame()` and some direct `tick()` calls) runs
//! against the headless fake GPU. Every packet must validate, the final
//! state hash must match `worlds/conformance/spirit_cube/`, and the hash
//! must not depend on render availability, on mouse-look, or on whether
//! the session is replayed headlessly from the guest's kernel-input log.

use std::collections::BTreeSet;
use std::path::PathBuf;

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

// HID usage IDs (cube README).
const W: u32 = 0x1A;
const A: u32 = 0x04;
const S: u32 = 0x16;
const D: u32 = 0x07;
const LEFT: u32 = 0x50;
const RIGHT: u32 = 0x4F;

/// Frames in the script, and the committed tick it ends on.
const FRAMES: usize = 600;
// 10.536 s of clock after the first frame = 632 ticks, minus 11 dropped by
// the catch-up limit at the 300 ms hitch, plus 12 `tick()` calls and the
// spawn tick.
const FINAL_TICK: u64 = 634;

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

/// What one script step does besides `frame()`.
struct Step {
    dt_us: i64,
    events: Vec<InputEvent>,
    /// Also call the `tick()` export (host-driven tick) after the frame.
    extra_tick: bool,
}

/// The normative key/clock script. `look` adds camera-only events (orbit
/// drags with different deltas, wheel, button up) that must not matter.
fn script(look: u32) -> Vec<Step> {
    let dts = [16_667, 16_666, 8_000, 33_334, 16_667, 25_000, 4_000];
    (0..FRAMES)
        .map(|i| {
            let mut events = Vec::new();
            let key = |events: &mut Vec<InputEvent>, kind, code| events.push(ev(kind, code, 0, 0));
            match i {
                30 => key(&mut events, KEY_DOWN, W),
                120 => key(&mut events, KEY_DOWN, D),
                200 => key(&mut events, KEY_UP, W),
                260 => key(&mut events, KEY_UP, D),
                300 => {
                    key(&mut events, KEY_DOWN, S);
                    key(&mut events, KEY_DOWN, LEFT);
                }
                420 => {
                    key(&mut events, KEY_UP, S);
                    key(&mut events, KEY_UP, LEFT);
                }
                450 => key(&mut events, KEY_DOWN, RIGHT),
                500 => events.push(ev(FOCUS, 0, 0, 0)), // focus lost: keys released
                520 => key(&mut events, KEY_DOWN, A),
                590 => key(&mut events, KEY_UP, A),
                _ => {}
            }
            if look > 0 {
                let k = look as i32;
                let j = i as i32;
                if i % 40 == 5 {
                    events.insert(0, ev(BUTTON_DOWN, 0, 0, 0));
                }
                events.insert(
                    0,
                    ev(
                        POINTER_MOVE,
                        0,
                        400 + (j * 13 * k) % 300,
                        300 - (j * 7 * k) % 200,
                    ),
                );
                if i % 40 == 25 {
                    events.push(ev(BUTTON_UP, 0, 0, 0));
                }
                if i % 17 == 3 {
                    events.push(ev(WHEEL, 0, 0, 1000 * (k - 2)));
                }
            }
            Step {
                // One 300 ms hitch: clamped to 250 ms, at most 4 ticks.
                dt_us: if i == 333 {
                    300_000
                } else {
                    dts[i % dts.len()]
                },
                events,
                extra_tick: i % 50 == 49,
            }
        })
        .collect()
}

struct Cube {
    store: Store<HostState>,
    instance: Instance,
    clock: ManualClock,
}

impl Cube {
    fn boot(policy: CapabilityPolicy, unavailable: &[Family]) -> Cube {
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
        let mut cube = Cube {
            store,
            instance,
            clock: manual,
        };
        assert_eq!(cube.call("init"), 0);
        cube
    }

    fn call(&mut self, name: &str) -> i32 {
        let f = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }

    fn mem(&mut self, ptr: i32, len: usize) -> Vec<u8> {
        let m = self.instance.get_memory(&mut self.store, "memory").unwrap();
        m.data(&self.store)[ptr as usize..ptr as usize + len].to_vec()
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

    fn packets(&self) -> &[RecordedPacket] {
        self.store.data().submitted_packets()
    }
}

/// Runs the script; returns the cube and the render status after each frame.
fn run(policy: CapabilityPolicy, unavailable: &[Family], look: u32) -> (Cube, Vec<i32>) {
    let mut cube = Cube::boot(policy, unavailable);
    let mut statuses = Vec::new();
    for step in script(look) {
        cube.clock.advance_us(step.dt_us);
        for e in step.events {
            cube.store.data_mut().push_input(e);
        }
        assert_eq!(cube.call("frame"), 0);
        statuses.push(cube.call("render_status"));
        if step.extra_tick {
            assert_eq!(cube.call("tick"), 0);
        }
    }
    (cube, statuses)
}

fn wasm_bytes() -> Vec<u8> {
    std::fs::read(worlds().join("spirits/cube/cube.wasm")).expect("committed cube.wasm")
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
fn le_f32(b: &[u8], at: usize) -> f32 {
    f32::from_bits(le_u32(b, at))
}

#[test]
fn c01_imports_and_exports_are_exact() {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm_bytes()).unwrap();
    let toml: BTreeSet<&str> = spec().functions.iter().map(|f| f.name.as_str()).collect();
    let imports: BTreeSet<String> = module
        .imports()
        .map(|i| {
            assert_eq!(i.module(), MODULE, "import outside vudo_world_v1");
            assert!(toml.contains(i.name()), "{} not in the ABI TOML", i.name());
            i.name().to_string()
        })
        .collect();
    let want_imports = [
        "host_gpu_create_material",
        "host_gpu_create_mesh",
        "host_gpu_submit",
        "host_input_poll",
        "host_surface_info",
        "host_time_monotonic_us",
    ];
    assert_eq!(
        imports.iter().map(String::as_str).collect::<Vec<_>>(),
        want_imports
    );
    let exports: Vec<_> = module.exports().map(|e| e.name().to_string()).collect();
    let mut sorted = exports.clone();
    sorted.sort();
    assert_eq!(
        sorted,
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
        &cube_spirit::world_dol::manifest::EXPORTS,
        &cube_spirit::world_dol::manifest::CAPABILITIES,
    );
    // Linking against the TOML-checked linker proves the signatures match.
    let _ = Cube::boot(CapabilityPolicy::grant_all(), &[]);
}

#[test]
fn c02_scripted_session_validates_and_matches_golden() {
    let (mut cube, statuses) = run(CapabilityPolicy::grant_all(), &[], 0);
    assert_eq!(cube.world_tick(), FINAL_TICK);
    assert!(statuses.iter().all(|&s| s == 0), "every submit SUCCESS");
    // The host records only packets that passed its full validation
    // (copy, then header, counts, sizes, finite floats, alpha, handles).
    let packets = cube.packets().to_vec();
    assert_eq!(packets.len(), FRAMES);
    let (meshes, _, materials) = cube.store.data().live_gpu_resources();
    assert_eq!((meshes, materials), (2, 2));
    for (i, p) in packets.iter().enumerate() {
        let b = &p.bytes;
        assert_eq!(p.frame_id, i as u64 + 1);
        assert_eq!((p.item_count, p.light_count), (2, 1));
        assert_eq!(b.len(), 184 + 2 * 48 + 32);
        assert_eq!(le_u32(b, 4) as usize, b.len());
        let alpha = le_f32(b, 176);
        assert!((0.0..1.0).contains(&alpha));
        // Item 0 = cube (mesh family 1, material family 3), item 1 = ground.
        for item in 0..2 {
            let at = 184 + 48 * item;
            assert_eq!(decode(le_u32(b, at)).family, 1);
            assert_eq!(decode(le_u32(b, at + 4)).family, 3);
        }
        // The cube stays on the ground (y = 0.5) inside the ±15.5 m bounds.
        let (x, y, z) = (le_f32(b, 192), le_f32(b, 196), le_f32(b, 200));
        assert_eq!(y, 0.5);
        assert!(x.abs() <= 15.5 && z.abs() <= 15.5);
    }
    // The keys moved the cube: forward (−z) and right (+x) at least once.
    let first = &packets[0].bytes;
    let mid = &packets[250].bytes;
    assert!(le_f32(mid, 200) < le_f32(first, 200) - 5.0);
    assert!(le_f32(mid, 192) > le_f32(first, 192) + 5.0);
    let hash = cube.hash();
    assert_golden("spirit_cube/script_state_hash.hex", &hash);
}

#[test]
fn c03_render_denied_or_unavailable_gives_same_hash() {
    let (mut granted, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let policy = CapabilityPolicy::grant_all().with(Family::Render, Decision::Denied);
    let (mut denied, statuses) = run(policy, &[], 0);
    assert!(denied.packets().is_empty());
    assert!(statuses.iter().all(|&s| s == -1), "CAPABILITY_DENIED");
    assert_eq!(denied.store.data().live_gpu_resources(), (0, 0, 0));
    let (mut unavailable, statuses) = run(CapabilityPolicy::grant_all(), &[Family::Render], 0);
    assert!(unavailable.packets().is_empty());
    assert!(statuses.iter().all(|&s| s == -3), "RESOURCE_UNAVAILABLE");
    for other in [&mut denied, &mut unavailable] {
        assert_eq!(other.world_tick(), FINAL_TICK);
        assert_eq!(other.hash(), granted.hash());
        assert_eq!(other.snapshot(), granted.snapshot());
    }
}

#[test]
fn c04_headless_replay_of_kernel_input_log() {
    let (mut cube, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let log = cube.input_log();
    // VCIL v1: 48-byte header + one 32-byte record per committed tick.
    assert_eq!(&log[0..4], b"VCIL");
    assert_eq!(log.len(), 48 + 32 * FINAL_TICK as usize);
    let world = cube_spirit::sim::replay(&log).expect("log replays");
    assert_eq!(world.tick(), FINAL_TICK);
    assert_eq!(world.state_hash().0, cube.hash());
    assert_eq!(world.snapshot(), cube.snapshot());
    // A corrupted log is rejected, never silently replayed.
    let mut bad = log.clone();
    bad[48 + 32 * 10] ^= 1; // tick of record 10
    assert!(cube_spirit::sim::replay(&bad).is_err());
}

#[test]
fn c05_mouse_look_never_changes_the_hash() {
    let (mut base, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let base_hash = base.hash();
    let base_view: Vec<f32> = (0..16)
        .map(|k| le_f32(&base.packets()[300].bytes, 48 + 4 * k))
        .collect();
    for look in 1..=3 {
        let (mut cube, _) = run(CapabilityPolicy::grant_all(), &[], look);
        assert_eq!(cube.hash(), base_hash, "look variant {look}");
        assert_eq!(cube.input_log(), base.input_log());
        // The camera really moved: same frame, different view matrix.
        let view: Vec<f32> = (0..16)
            .map(|k| le_f32(&cube.packets()[300].bytes, 48 + 4 * k))
            .collect();
        assert_ne!(view, base_view, "look variant {look} moved the camera");
    }
    // Control: the hash does depend on the keys (input denied → the cube
    // never moves → different hash, same tick count).
    let policy = CapabilityPolicy::grant_all().with(Family::Input, Decision::Denied);
    let (mut still, _) = run(policy, &[], 0);
    assert_eq!(still.world_tick(), FINAL_TICK);
    assert_ne!(still.hash(), base_hash);
}

/// Optional `world_id_ptr` export (world.core.v1 notes, RFC 0003 §9.2):
/// the 32 raw bytes of the kernel's WorldId, 0 before `init`.
#[test]
fn c06_world_id_ptr_is_the_kernel_world_id() {
    let kernel = cube_spirit::sim::manifest().world_id();
    assert_eq!(kernel, cube_spirit::sim::new_world().world_id());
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

    let (mut cube, _) = run(CapabilityPolicy::grant_all(), &[], 0);
    let hash = cube.hash();
    let p = cube.call("world_id_ptr");
    assert!(p > 0);
    assert_eq!(cube.mem(p, 32), kernel.0);
    assert_eq!(cube.input_log()[16..48], kernel.0);
    assert_eq!(
        cube.hash(),
        hash,
        "reading world_id_ptr never changes the hash"
    );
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
