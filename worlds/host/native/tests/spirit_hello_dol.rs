//! RFC 0004 D2 exit oracle: a world Spirit written in DOL and compiled by
//! `dol` straight to WASM (Track B) runs on the native reference host.
//!
//! The guest is the committed `worlds/spirits/hello-dol/hello.wasm`, built
//! from `hello.dol` by `worlds/spirits/hello-dol/build.sh`. The dol repo's
//! `tests/wasm_execution.rs` (`hello_dol_world`) checks that it matches
//! what the compiler emits today.
//!
//! The session is scripted on a manual clock with key events. Every packet
//! must validate. The final state hash is pinned in
//! `worlds/conformance/spirit_hello_dol/`, and it must not depend on render
//! availability.
//!
//! hello-dol 0.2.0 (RFC 0004 D3a) computes its state hash with SHA-256
//! written in DOL: `SHA-256("vudo.world.state.v1" || 0x00 || "HDOL" ||
//! major u16 1 || minor u16 0 || TICK u64 || POS i64 || PRESSES u64)`, all
//! little-endian. `h05` recomputes it here with `sha2`.

use std::collections::BTreeSet;
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use vudo_world_host_native::abi::spec;
use vudo_world_host_native::handles::decode;
use vudo_world_host_native::host::{Clock, ManualClock};
use vudo_world_host_native::linker::{new_linker, MODULE};
use vudo_world_host_native::{
    CapabilityPolicy, Decision, Family, HostConfig, HostState, InputEvent,
};
use wasmtime::{Config, Engine, ExternType, Instance, Module, Store};

const KEY_DOWN: u16 = 1;
const KEY_UP: u16 = 2;
const FOCUS: u16 = 7;
const D: u32 = 0x07;
const A: u32 = 0x04;
const W: u32 = 0x1A;

const FRAMES: usize = 600;

fn worlds() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn wasm_bytes() -> Vec<u8> {
    std::fs::read(worlds().join("spirits/hello-dol/hello.wasm")).expect("committed hello.wasm")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `WORLD_KERNEL_BLESS=1` rewrites the golden (kernel convention).
fn assert_golden(rel: &str, actual: &[u8]) {
    let path = worlds().join("conformance").join(rel);
    if std::env::var_os("WORLD_KERNEL_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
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

fn key(kind: u16, code: u32) -> InputEvent {
    InputEvent {
        kind,
        modifiers: 0,
        code,
        x: 0,
        y: 0,
    }
}

struct Hello {
    store: Store<HostState>,
    instance: Instance,
    clock: ManualClock,
}

impl Hello {
    fn boot(policy: CapabilityPolicy, unavailable: &[Family]) -> Hello {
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
        let mut hello = Hello {
            store,
            instance,
            clock: manual,
        };
        assert_eq!(hello.call("init"), 0);
        hello
    }

    fn call(&mut self, name: &str) -> i32 {
        let f = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }

    fn call_i64(&mut self, name: &str) -> i64 {
        let f = self
            .instance
            .get_typed_func::<(), i64>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }

    fn hash(&mut self) -> [u8; 32] {
        let p = self.call("state_hash_ptr") as usize;
        let m = self.instance.get_memory(&mut self.store, "memory").unwrap();
        m.data(&self.store)[p..p + 32].try_into().unwrap()
    }

    fn world_tick(&mut self) -> i64 {
        self.call_i64("world_tick")
    }

    /// The 52 bytes the guest hashed (`state_bytes_ptr`).
    fn state_bytes(&mut self) -> [u8; STATE_LEN] {
        let p = self.call("state_bytes_ptr") as usize;
        let m = self.instance.get_memory(&mut self.store, "memory").unwrap();
        m.data(&self.store)[p..p + STATE_LEN].try_into().unwrap()
    }
}

/// Length of hello-dol's hashed state: tag, separator, body.
const STATE_LEN: usize = 52;

/// hello-dol's state record, built independently of the guest.
fn state_record(tick: u64, pos: i64, presses: u64) -> Vec<u8> {
    let mut b = b"vudo.world.state.v1\0HDOL".to_vec();
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes());
    b.extend_from_slice(&tick.to_le_bytes());
    b.extend_from_slice(&pos.to_le_bytes());
    b.extend_from_slice(&presses.to_le_bytes());
    assert_eq!(b.len(), STATE_LEN);
    b
}

fn sha256(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}

/// 600 frames with uneven frame times, one 300 ms hitch (clamped to 250 ms,
/// then at most 4 ticks), D then A held, a focus loss and an unrelated key.
fn run(policy: CapabilityPolicy, unavailable: &[Family]) -> Hello {
    let mut hello = Hello::boot(policy, unavailable);
    let dts = [16_667, 16_666, 8_000, 33_334, 16_667, 25_000, 4_000];
    for i in 0..FRAMES {
        hello.clock.advance_us(if i == 333 {
            300_000
        } else {
            dts[i % dts.len()]
        });
        let events = match i {
            30 => vec![key(KEY_DOWN, D)],
            200 => vec![key(KEY_UP, D), key(KEY_DOWN, W)],
            260 => vec![key(KEY_UP, W)],
            300 => vec![key(KEY_DOWN, A)],
            420 => vec![key(FOCUS, 0)],
            450 => vec![key(KEY_DOWN, A)],
            520 => vec![key(KEY_UP, A)],
            _ => vec![],
        };
        for e in events {
            hello.store.data_mut().push_input(e);
        }
        assert_eq!(hello.call("frame"), 0, "frame {i}");
    }
    hello
}

#[test]
fn h01_imports_only_world_v1_and_exports_the_world_contract() {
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
    assert_eq!(
        imports.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "host_gpu_create_material",
            "host_gpu_create_mesh",
            "host_gpu_submit",
            "host_input_poll",
            "host_time_monotonic_us",
        ]
    );
    // world.core.v1 export convention, with exact WASM types.
    for (name, result) in [
        ("init", "i32"),
        ("frame", "i32"),
        ("tick", "i32"),
        ("state_hash_ptr", "i32"),
        ("world_tick", "i64"),
    ] {
        let Some(ExternType::Func(f)) = module.get_export(name) else {
            panic!("no export `{name}`")
        };
        assert_eq!(f.params().len(), 0, "{name}");
        let results: Vec<String> = f.results().map(|t| t.to_string()).collect();
        assert_eq!(results, [result], "{name}");
    }
    assert!(matches!(
        module.get_export("memory"),
        Some(ExternType::Memory(_))
    ));
    // Linking against the TOML-checked linker proves the import signatures.
    let _ = Hello::boot(CapabilityPolicy::grant_all(), &[]);
}

#[test]
fn h02_scripted_session_validates_and_matches_golden() {
    let mut hello = run(CapabilityPolicy::grant_all(), &[]);
    // After the first frame, 10.586 s of clock pass. The 300 ms hitch is
    // clamped to 250 ms, which leaves 10.536 s = 632 ticks at 60 Hz. The
    // hitch frame owes 15 ticks but runs only 4, so 11 are dropped: 621.
    assert_eq!(hello.world_tick(), 621);
    assert_eq!(hello.call_i64("last_submit_status"), 0);
    let packets = hello.store.data().submitted_packets().to_vec();
    assert_eq!(packets.len(), FRAMES, "one validated packet per frame");
    let (meshes, _, materials) = hello.store.data().live_gpu_resources();
    assert_eq!((meshes, materials), (1, 1));
    for (i, p) in packets.iter().enumerate() {
        let b = &p.bytes;
        assert_eq!(p.frame_id, i as u64 + 1);
        assert_eq!((p.item_count, p.light_count), (1, 0));
        assert_eq!(b.len(), 184 + 48);
        assert_eq!(decode(le_u32(b, 184)).family, 1, "mesh handle");
        assert_eq!(decode(le_u32(b, 188)).family, 3, "material handle");
        assert!(le_f32(b, 192).abs() <= 1.5, "x in [-60, 60] x 0.025 m");
    }
    // D moved the marker right, then A moved it left past the start.
    let x = |i: usize| le_f32(&packets[i].bytes, 192);
    assert!(x(199) > 1.0, "{}", x(199));
    assert!(x(419) < x(199), "{} {}", x(419), x(199));
    assert_golden("spirit_hello_dol/script_state_hash.hex", &hello.hash());
}

#[test]
fn h03_render_denied_or_unavailable_gives_same_hash() {
    let mut granted = run(CapabilityPolicy::grant_all(), &[]);
    let policy = CapabilityPolicy::grant_all().with(Family::Render, Decision::Denied);
    let mut denied = run(policy, &[]);
    let mut unavailable = run(CapabilityPolicy::grant_all(), &[Family::Render]);
    for other in [&mut denied, &mut unavailable] {
        assert!(other.store.data().submitted_packets().is_empty());
        assert_eq!(other.store.data().live_gpu_resources(), (0, 0, 0));
        assert_eq!(other.world_tick(), granted.world_tick());
        assert_eq!(other.hash(), granted.hash());
    }
    // Control: the hash does depend on input.
    let policy = CapabilityPolicy::grant_all().with(Family::Input, Decision::Denied);
    let mut still = run(policy, &[]);
    assert_eq!(still.world_tick(), granted.world_tick());
    assert_ne!(still.hash(), granted.hash());
}

/// Headless driver path (`vudo run --ticks 600`): init + tick() x 600 with
/// render, input and time never used. The same golden is printed by the
/// VUDO CLI's shared WorldDriver (RFC 0004 §2.6, cross-host oracle).
#[test]
fn h04_headless_ticks_match_golden_and_are_deterministic() {
    let mut a = Hello::boot(CapabilityPolicy::grant_all(), &[Family::Render]);
    let mut b = Hello::boot(CapabilityPolicy::grant_all(), &[]);
    for _ in 0..600 {
        assert_eq!(a.call("tick"), 0);
        assert_eq!(b.call("tick"), 0);
    }
    assert_eq!(a.world_tick(), 600);
    assert_eq!(a.hash(), b.hash());
    assert_golden("spirit_hello_dol/ticks_600_state_hash.hex", &a.hash());
}

/// The guest hash is SHA-256 of the documented state record, recomputed in
/// Rust: from scratch for states known without the guest (init, headless
/// ticks), and from the guest's exported state bytes for the scripted
/// session (whose fields are checked for layout and range).
#[test]
fn h05_state_hash_is_sha256_of_the_state_record() {
    let mut hello = Hello::boot(CapabilityPolicy::grant_all(), &[Family::Render]);
    assert_eq!(hello.state_bytes().to_vec(), state_record(0, 0, 0));
    assert_eq!(hello.hash(), sha256(&state_record(0, 0, 0)));
    for t in 1..=600u64 {
        assert_eq!(hello.call("tick"), 0);
        if t % 60 == 0 {
            assert_eq!(hello.hash(), sha256(&state_record(t, 0, 0)), "tick {t}");
        }
    }
    assert_eq!(hello.state_bytes().to_vec(), state_record(600, 0, 0));

    let mut scripted = run(CapabilityPolicy::grant_all(), &[]);
    let bytes = scripted.state_bytes();
    let tick = u64::from_le_bytes(bytes[28..36].try_into().unwrap());
    let pos = i64::from_le_bytes(bytes[36..44].try_into().unwrap());
    let presses = u64::from_le_bytes(bytes[44..52].try_into().unwrap());
    assert_eq!(tick, 621);
    assert_eq!(tick as i64, scripted.world_tick());
    assert!((-60..=60).contains(&pos), "{pos}");
    // Key downs: D, W, A, A (the focus loss is not a key press).
    assert_eq!(presses, 4);
    assert_eq!(bytes.to_vec(), state_record(tick, pos, presses));
    assert_eq!(scripted.hash(), sha256(&bytes));
}

/// Fuel for `init` + 600 headless ticks (Wasmtime fuel, about one unit per
/// WASM instruction). hello-dol 0.1.0 used 75,974 here; SHA-256 in DOL
/// costs about 24k per tick. The node budget is 50,000,000.
#[test]
fn h06_headless_fuel_stays_well_under_budget() {
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).unwrap();
    let linker = new_linker(&engine).unwrap();
    let module = Module::new(&engine, wasm_bytes()).unwrap();
    let state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
    let mut store = Store::new(&engine, state);
    let budget = 50_000_000;
    store.set_fuel(budget).unwrap();
    let instance = linker.instantiate(&mut store, &module).unwrap();
    for name in std::iter::once("init").chain(std::iter::repeat_n("tick", 600)) {
        let f = instance
            .get_typed_func::<(), i32>(&mut store, name)
            .unwrap();
        assert_eq!(f.call(&mut store, ()).unwrap(), 0);
    }
    let used = budget - store.get_fuel().unwrap();
    println!("hello-dol fuel, init + 600 ticks: {used}");
    assert!(used < budget / 2, "{used}");
}
