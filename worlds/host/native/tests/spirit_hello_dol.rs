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

use std::collections::BTreeSet;
use std::path::PathBuf;

use vudo_world_host_native::abi::spec;
use vudo_world_host_native::handles::decode;
use vudo_world_host_native::host::{Clock, ManualClock};
use vudo_world_host_native::linker::{new_linker, MODULE};
use vudo_world_host_native::{
    CapabilityPolicy, Decision, Family, HostConfig, HostState, InputEvent,
};
use wasmtime::{Engine, ExternType, Instance, Module, Store};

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
