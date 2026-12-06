//! The sprout Spirit (`worlds/spirits/sprout/sprout.wasm`) on the native
//! reference host.
//!
//! Every golden of `worlds/spirits/sprout/tests/goldens.json` runs its
//! committed `vudo-world-script/1` session (the output of
//! `seed-script.mjs`) on a manual clock: advance the clock by `dt_us`, push
//! the step's events, `frame()`. That is the order of `vudo run --script`,
//! the browser host and a nexus node. The final tick and state hash must
//! match the golden, the session must stay under 10,000,000 fuel, and the
//! same session run natively on the `sprout-spirit` rlib must reach the
//! same hash. Negative oracles: a wrong golden is refused, different seeds
//! never collide, and an unseeded world hashes differently.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::Value;
use sha2::{Digest, Sha256};
use sprout_spirit::grow::{FLAG_TIP, MAX_NODES, NODE_BYTES, NO_PARENT};
use sprout_spirit::guest::run_seed_session;
use sprout_spirit::seed;
use vudo_world_host_native::abi::spec;
use vudo_world_host_native::host::{Clock, ManualClock};
use vudo_world_host_native::linker::{new_linker, MODULE};
use vudo_world_host_native::{
    CapabilityPolicy, Decision, Family, HostConfig, HostState, InputEvent,
};
use wasmtime::{Config, Engine, ExternType, Instance, Module, Store};

/// The contract's fuel ceiling for one growth session.
const FUEL_CEILING: u64 = 10_000_000;

fn sprout_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spirits/sprout")
}

fn wasm_bytes() -> Vec<u8> {
    std::fs::read(sprout_dir().join("sprout.wasm")).expect("committed sprout.wasm")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn goldens() -> Value {
    let text = std::fs::read_to_string(sprout_dir().join("tests/goldens.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// One step of a `vudo-world-script/1` session.
struct Step {
    dt_us: i64,
    events: Vec<InputEvent>,
}

fn script(file: &str) -> Vec<Step> {
    let text = std::fs::read_to_string(sprout_dir().join("tests").join(file)).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["format"], "vudo-world-script/1");
    v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| Step {
            dt_us: s["dt_us"].as_i64().unwrap(),
            events: s["events"]
                .as_array()
                .map(|evs| {
                    evs.iter()
                        .map(|e| InputEvent {
                            kind: e["kind"].as_u64().unwrap() as u16,
                            modifiers: e["modifiers"].as_u64().unwrap_or(0) as u16,
                            code: e["code"].as_u64().unwrap() as u32,
                            x: e["x"].as_i64().unwrap_or(0) as i32,
                            y: e["y"].as_i64().unwrap_or(0) as i32,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

struct Sprout {
    store: Store<HostState>,
    instance: Instance,
    clock: ManualClock,
}

impl Sprout {
    fn boot(policy: CapabilityPolicy) -> Sprout {
        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config).unwrap();
        let linker = new_linker(&engine).unwrap();
        let module = Module::new(&engine, wasm_bytes()).unwrap();
        let (clock, manual) = Clock::manual();
        let host = HostConfig {
            clock,
            ..HostConfig::default()
        };
        let mut store = Store::new(&engine, HostState::new(policy, host));
        store.set_fuel(u64::MAX / 2).unwrap();
        let instance = linker.instantiate(&mut store, &module).unwrap();
        let mut s = Sprout {
            store,
            instance,
            clock: manual,
        };
        assert_eq!(s.call("init"), 0);
        s
    }

    fn call(&mut self, name: &str) -> i32 {
        let f = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, name)
            .unwrap();
        f.call(&mut self.store, ()).unwrap()
    }

    fn fuel_used(&self) -> u64 {
        u64::MAX / 2 - self.store.get_fuel().unwrap()
    }

    fn world_tick(&mut self) -> i64 {
        let f = self
            .instance
            .get_typed_func::<(), i64>(&mut self.store, "world_tick")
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

    fn state_bytes(&mut self) -> Vec<u8> {
        let (p, n) = (self.call("state_bytes_ptr"), self.call("state_bytes_len"));
        self.mem(p, n as usize)
    }

    fn nodes(&mut self) -> Vec<u8> {
        let (p, n) = (
            self.call("sprout_nodes_ptr"),
            self.call("sprout_nodes_count"),
        );
        self.mem(p, n as usize * NODE_BYTES)
    }

    fn meta(&mut self) -> Vec<u8> {
        let p = self.call("sprout_meta_ptr");
        self.mem(p, 16)
    }

    /// The `vudo run --script` order: clock, events, `frame()`.
    fn run(&mut self, steps: &[Step]) {
        for (i, st) in steps.iter().enumerate() {
            self.clock.advance_us(st.dt_us);
            for e in &st.events {
                self.store.data_mut().push_input(*e);
            }
            assert_eq!(self.call("frame"), 0, "frame {i}");
        }
    }
}

/// Runs a golden; `Err` names the mismatch (the negative oracle uses it).
fn check_golden(g: &Value) -> Result<(String, u64), String> {
    let mut s = Sprout::boot(CapabilityPolicy::grant_all());
    s.run(&script(g["script"].as_str().unwrap()));
    let fuel = s.fuel_used();
    let (tick, hash) = (s.world_tick(), hex(&s.hash()));
    let want_tick = g["tick"].as_i64().unwrap();
    let want = g["state_hash"].as_str().unwrap();
    if tick != want_tick || hash != want {
        return Err(format!(
            "{}: {hash} @ {tick}, golden {want} @ {want_tick}",
            g["name"]
        ));
    }
    Ok((hash, fuel))
}

fn seed_of(g: &Value) -> [u8; 32] {
    seed::from_hex(g["seed"].as_str().unwrap()).unwrap()
}

#[test]
fn s01_imports_only_time_and_input_and_exports_the_contract() {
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
        .collect();
    assert_eq!(imports.len(), 2);
    assert_eq!(
        imports.iter().collect::<BTreeSet<_>>(),
        ["host_input_poll", "host_time_monotonic_us"]
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>()
            .iter()
            .collect()
    );
    let declared = sprout_spirit::world_dol::manifest::EXPORTS;
    let mut exports: Vec<String> = module.exports().map(|e| e.name().to_string()).collect();
    exports.sort();
    let mut want: Vec<String> = declared.iter().map(|s| s.to_string()).collect();
    want.push("memory".into());
    want.sort();
    assert_eq!(
        exports, want,
        "exports == world.dol sprout.manifest.exports + memory"
    );
    for name in declared {
        let Some(ExternType::Func(f)) = module.get_export(name) else {
            panic!("no export `{name}`")
        };
        assert_eq!(f.params().len(), 0, "{name}");
        let results: Vec<String> = f.results().map(|t| t.to_string()).collect();
        let want = if name == "world_tick" { "i64" } else { "i32" };
        assert_eq!(results, [want], "{name}");
    }
    // Pointers are 0 and the tick -1 only before init; init succeeds once.
    let mut s = Sprout::boot(CapabilityPolicy::grant_all());
    assert_eq!(s.call("init"), -2);
    assert_eq!(s.world_tick(), 0);
    assert_eq!(s.call("sprout_nodes_count"), 0);
    assert_eq!(s.meta(), vec![0; 16]);
}

#[test]
fn s02_goldens_match_on_the_native_host_and_the_rlib() {
    let all = goldens();
    let list = all["goldens"].as_array().unwrap();
    assert!(list.len() >= 3);
    for g in list {
        let (hash, fuel) = check_golden(g).unwrap();
        println!("sprout {}: {hash} @ 360, fuel {fuel}", g["name"]);
        assert!(fuel <= FUEL_CEILING, "{}: fuel {fuel}", g["name"]);
        // The committed script is seed-script.mjs's encoding of the seed.
        let steps = script(g["script"].as_str().unwrap());
        assert_eq!(steps.len(), 361);
        assert!(steps.iter().all(|s| s.dt_us == 16_667));
        assert!(steps[1..].iter().all(|s| s.events.is_empty()));
        let want: Vec<(u16, u32, i32, i32)> = seed::events(&seed_of(g)).to_vec();
        let got: Vec<(u16, u32, i32, i32)> = steps[0]
            .events
            .iter()
            .map(|e| (e.kind, e.code, e.x, e.y))
            .collect();
        assert_eq!(got, want);
        // The rlib, natively, reaches the same hash.
        let mut native = run_seed_session(&seed_of(g));
        assert_eq!(hex(native.state_hash()), hash, "{} rlib", g["name"]);
    }
    // vudo run --ticks 600 without a seed.
    let u = &all["unseeded"];
    let mut s = Sprout::boot(CapabilityPolicy::grant_all());
    for _ in 0..u["ticks"].as_u64().unwrap() {
        assert_eq!(s.call("tick"), 0);
    }
    assert_eq!(s.world_tick(), u["tick"].as_i64().unwrap());
    assert_eq!(hex(&s.hash()), u["state_hash"].as_str().unwrap());
}

#[test]
fn s03_negative_wrong_goldens_fail_and_seeds_never_collide() {
    let all = goldens();
    let list = all["goldens"].as_array().unwrap();
    let mut wrong = list[0].clone();
    let h = wrong["state_hash"].as_str().unwrap().to_string();
    let flipped = format!("{}{}", if h.starts_with('0') { '1' } else { '0' }, &h[1..]);
    wrong["state_hash"] = Value::from(flipped);
    assert!(check_golden(&wrong).is_err(), "a wrong hash must fail");
    let mut late = list[0].clone();
    late["tick"] = Value::from(361);
    assert!(check_golden(&late).is_err(), "a wrong tick must fail");

    let mut hashes: BTreeSet<String> = list
        .iter()
        .map(|g| g["state_hash"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(hashes.len(), list.len(), "golden seeds collide");
    // More seeds, natively: one-bit flips of each golden seed, and the
    // unseeded world, all differ.
    for g in list {
        for bit in [0usize, 77, 255] {
            let mut s = seed_of(g);
            s[bit / 8] ^= 1 << (bit % 8);
            assert!(hashes.insert(hex(run_seed_session(&s).state_hash())));
        }
    }
    assert!(hashes.insert(all["unseeded"]["state_hash"].as_str().unwrap().into()));
    let mut s = Sprout::boot(CapabilityPolicy::grant_all());
    let mut steps = script(list[0]["script"].as_str().unwrap());
    steps[0].events.clear();
    s.run(&steps);
    assert_eq!(s.world_tick(), 360);
    assert_eq!(s.call("sprout_nodes_count"), 0);
    assert!(
        hashes.insert(hex(&s.hash())),
        "unseeded session hash collides"
    );
}

/// The hash is SHA-256 of the exported state bytes: tag, 0x00, body; and
/// the node and meta records are what the body holds.
#[test]
fn s04_state_hash_and_records() {
    let g = &goldens()["goldens"][2];
    let mut s = Sprout::boot(CapabilityPolicy::grant_all());
    let before = s.hash();
    assert_eq!(&s.state_bytes()[..24], b"vudo.world.state.v1\0SPRT");
    s.run(&script(g["script"].as_str().unwrap()));
    assert_ne!(s.hash(), before);
    let bytes = s.state_bytes();
    let want: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(s.hash(), want);
    let seed = seed_of(g);
    assert_eq!(&bytes[28..36], &360u64.to_le_bytes());
    assert_eq!(
        &bytes[36..44],
        &1u64.to_le_bytes(),
        "seed committed on tick 1"
    );
    assert_eq!(&bytes[44..76], &seed);
    let meta = s.meta();
    assert_eq!(&bytes[76..92], &meta[..]);
    assert_eq!(&meta[4..8], &seed[..4]);
    assert!(meta[0] < 8 && (1..=7).contains(&meta[1]) && meta[1].is_multiple_of(meta[2]));
    assert_eq!((meta[3], &meta[8..]), (0, &[0u8; 8][..]));
    let nodes = s.nodes();
    let count = nodes.len() / NODE_BYTES;
    assert!(count > 1 && count <= MAX_NODES);
    assert_eq!(&bytes[92..96], &(count as u32).to_le_bytes());
    assert_eq!(&bytes[116..116 + nodes.len()], &nodes[..]);
    for i in 0..count {
        let n = &nodes[i * 16..i * 16 + 16];
        let parent = u16::from_le_bytes([n[8], n[9]]);
        assert_eq!(parent == NO_PARENT, i == 0);
        assert!(i == 0 || usize::from(parent) < i);
        assert_eq!(n[13] & !FLAG_TIP, 0);
        assert_eq!(&n[14..16], &[0, 0]);
    }
    // The rlib exports the same records.
    let native = run_seed_session(&seed);
    let flat: Vec<u8> = native
        .world()
        .nodes()
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect();
    assert_eq!(flat, nodes);
}

/// Input denied: the seed never arrives, the world stays unseeded and the
/// clock still drives ticks.
#[test]
fn s05_input_denied_stays_unseeded() {
    let g = &goldens()["goldens"][0];
    let policy = CapabilityPolicy::grant_all().with(Family::Input, Decision::Denied);
    let mut s = Sprout::boot(policy);
    s.run(&script(g["script"].as_str().unwrap()));
    assert_eq!(s.world_tick(), 360);
    assert_eq!(s.call("sprout_nodes_count"), 0);
    assert_ne!(hex(&s.hash()), g["state_hash"].as_str().unwrap());
}
