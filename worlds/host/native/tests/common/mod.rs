//! Shared harness: builds WAT guests from the ABI TOML and runs the
//! host-neutral fixtures in `worlds/conformance/abi/fixtures.json`.

#![allow(dead_code)]

use serde_json::Value;
use vudo_world_host_native::abi::spec;
use vudo_world_host_native::linker::{new_linker, MODULE};
use vudo_world_host_native::{
    AssetSource, CapabilityPolicy, Clock, Decision, Family, HostConfig, HostState, InputEvent,
    ManualClock, Surface,
};
use wasmtime::{Engine, Instance, Linker, Memory, Module, Store, Val};

/// The shared fixture file.
pub const FIXTURES: &str = include_str!("../../../../conformance/abi/fixtures.json");

/// Parsed fixtures.
pub fn fixtures() -> Value {
    serde_json::from_str(FIXTURES).expect("fixtures.json parses")
}

/// `(param ...) ` or nothing for an empty list.
pub fn param_clause(params: &[String]) -> String {
    if params.is_empty() {
        String::new()
    } else {
        format!("(param {}) ", params.join(" "))
    }
}

/// A WAT guest importing every `vudo_world_v1` function with its TOML
/// signature, re-exporting each as `call_<name>`, plus `extra` items.
pub fn guest_wat(with_memory: bool, extra: &str) -> String {
    let mut wat = String::from("(module\n");
    for f in &spec().functions {
        let params = param_clause(&f.params);
        wat += &format!(
            "  (import \"{MODULE}\" \"{0}\" (func ${0} {params}(result {1})))\n",
            f.name, f.result
        );
    }
    if with_memory {
        wat += "  (memory (export \"memory\") 2)\n";
    }
    for f in &spec().functions {
        let params = param_clause(&f.params);
        let gets: String = (0..f.params.len())
            .map(|i| format!("local.get {i} "))
            .collect();
        wat += &format!(
            "  (func (export \"call_{0}\") {params}(result {1}) {gets}call ${0})\n",
            f.name, f.result
        );
    }
    wat += extra;
    wat += ")\n";
    wat
}

/// One guest instance on the native host.
pub struct Run {
    pub store: Store<HostState>,
    pub instance: Instance,
    pub memory: Option<Memory>,
    pub clock: ManualClock,
}

/// Shared engine and linker (the linker is checked against the TOML).
pub fn engine_and_linker() -> (Engine, Linker<HostState>) {
    let engine = Engine::default();
    let linker = new_linker(&engine).expect("linker matches ABI TOML");
    (engine, linker)
}

/// Fixture host configuration (mirrors `host_config` in fixtures.json).
pub fn fixture_config() -> (HostConfig, ManualClock) {
    let (clock, handle) = Clock::manual();
    let config = HostConfig {
        surface: Surface {
            width_px: 1280,
            height_px: 720,
            scale_milli: 1000,
            refresh_mhz: 60_000,
        },
        clock,
        asset_latency_polls: 1,
        asset_timeout_us: 5_000_000,
        ..HostConfig::default()
    };
    (config, handle)
}

impl Run {
    /// Instantiates `wat` with `policy` and `config`.
    pub fn new(wat: &str, policy: CapabilityPolicy, config: HostConfig, clock: ManualClock) -> Run {
        let (engine, linker) = engine_and_linker();
        Self::with(&engine, &linker, wat, policy, config, clock)
    }

    /// Instantiates on an existing engine/linker.
    pub fn with(
        engine: &Engine,
        linker: &Linker<HostState>,
        wat: &str,
        policy: CapabilityPolicy,
        config: HostConfig,
        clock: ManualClock,
    ) -> Run {
        let module = Module::new(engine, wat).expect("guest compiles");
        let mut store = Store::new(engine, HostState::new(policy, config));
        let instance = linker.instantiate(&mut store, &module).expect("links");
        let memory = instance.get_memory(&mut store, "memory");
        Run {
            store,
            instance,
            memory,
            clock,
        }
    }

    /// A default guest with every import, granted policy, fixture config.
    pub fn granted() -> Run {
        let (config, clock) = fixture_config();
        Run::new(
            &guest_wat(true, ""),
            CapabilityPolicy::grant_all(),
            config,
            clock,
        )
    }

    /// Calls `call_<name>` with i32 args; returns the result widened to i64.
    pub fn call(&mut self, name: &str, args: &[i32]) -> i64 {
        let f = self
            .instance
            .get_func(&mut self.store, &format!("call_{name}"))
            .unwrap_or_else(|| panic!("no export call_{name}"));
        let params: Vec<Val> = args.iter().map(|a| Val::I32(*a)).collect();
        let mut out = [Val::I32(0)];
        f.call(&mut self.store, &params, &mut out)
            .expect("call traps");
        match out[0] {
            Val::I32(v) => i64::from(v),
            Val::I64(v) => v,
            ref v => panic!("unexpected result {v:?}"),
        }
    }

    /// Guest memory bytes.
    pub fn mem(&self) -> &[u8] {
        self.memory.expect("memory").data(&self.store)
    }

    /// Writes bytes into guest memory.
    pub fn write(&mut self, at: usize, bytes: &[u8]) {
        let m = self.memory.expect("memory");
        m.data_mut(&mut self.store)[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Reads a u32.
    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.mem()[at..at + 4].try_into().unwrap())
    }

    /// Writes a record header.
    pub fn header(&mut self, at: usize, version: u16, flags: u16, size: u32) {
        let mut b = Vec::new();
        b.extend_from_slice(&version.to_le_bytes());
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        self.write(at, &b);
    }
}

fn hex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex {s}");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hash32(s: &str) -> [u8; 32] {
    hex(s).try_into().expect("32-byte hex")
}

/// Resolves a fixture number or `"u32@OFFSET"` reference.
fn resolve(run: &Run, v: &Value) -> i64 {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .expect("integer"),
        Value::String(s) => {
            let at: usize = s.strip_prefix("u32@").expect("u32@N").parse().unwrap();
            i64::from(run.u32(at))
        }
        other => panic!("bad value {other}"),
    }
}

/// Encodes one typed memory entry (`{"at": N, "<kind>": [...]}`).
fn encode_entry(run: &Run, e: &Value) -> (usize, Vec<u8>) {
    let at = e["at"].as_u64().expect("at") as usize;
    let obj = e.as_object().unwrap();
    let (kind, vals) = obj
        .iter()
        .find(|(k, _)| *k != "at")
        .expect("one value kind");
    if kind == "hex" {
        return (at, hex(vals.as_str().unwrap()));
    }
    let vals = vals.as_array().expect("array");
    let mut out = Vec::new();
    match kind.as_str() {
        "header" => {
            out.extend_from_slice(&(resolve(run, &vals[0]) as u16).to_le_bytes());
            out.extend_from_slice(&(resolve(run, &vals[1]) as u16).to_le_bytes());
            out.extend_from_slice(&(resolve(run, &vals[2]) as u32).to_le_bytes());
        }
        "f32" => {
            for v in vals {
                out.extend_from_slice(&(v.as_f64().unwrap() as f32).to_le_bytes());
            }
        }
        k => {
            for v in vals {
                let x = resolve(run, v);
                match k {
                    "u8" => out.push(x as u8),
                    "u16" => out.extend_from_slice(&(x as u16).to_le_bytes()),
                    "u32" | "i32" => out.extend_from_slice(&(x as u32).to_le_bytes()),
                    "u64" | "i64" => out.extend_from_slice(&x.to_le_bytes()),
                    _ => panic!("unknown kind {k}"),
                }
            }
        }
    }
    (at, out)
}

fn decision(s: &str) -> Decision {
    match s {
        "granted" => Decision::Granted,
        "denied" => Decision::Denied,
        "undecided" => Decision::Undecided,
        _ => panic!("bad decision {s}"),
    }
}

/// Builds a native host instance for a fixture case's `setup`.
pub fn setup_case(case: &Value) -> Run {
    let setup = &case["setup"];
    let (mut config, clock) = fixture_config();
    if let Some(n) = setup["asset_latency_polls"].as_u64() {
        config.asset_latency_polls = n as u32;
    }
    if let Some(n) = setup["input_queue_cap"].as_u64() {
        config.input_queue_cap = n as usize;
    }
    let mut policy = match setup["policy_default"].as_str() {
        Some(d) => match decision(d) {
            Decision::Granted => CapabilityPolicy::grant_all(),
            Decision::Denied => CapabilityPolicy::deny_all(),
            Decision::Undecided => CapabilityPolicy::undecided(),
        },
        None => CapabilityPolicy::grant_all(),
    };
    if let Some(p) = setup["policy"].as_object() {
        for (fam, d) in p {
            policy.set(
                Family::from_name(fam).expect("family"),
                decision(d.as_str().unwrap()),
            );
        }
    }
    for fam in setup["unavailable"].as_array().into_iter().flatten() {
        config
            .unavailable
            .insert(Family::from_name(fam.as_str().unwrap()).expect("family"));
    }
    let mut run = Run::new(&guest_wat(true, ""), policy, config, clock);
    let st = run.store.data_mut();
    for a in setup["assets"].as_array().into_iter().flatten() {
        st.insert_asset(&hex(a.as_str().unwrap()));
    }
    for h in setup["stalled_assets"].as_array().into_iter().flatten() {
        st.insert_asset_raw(hash32(h.as_str().unwrap()), AssetSource::Stalled);
    }
    for r in setup["raw_assets"].as_array().into_iter().flatten() {
        st.insert_asset_raw(
            hash32(r["hash"].as_str().unwrap()),
            AssetSource::Bytes(hex(r["hex"].as_str().unwrap())),
        );
    }
    for w in setup["worlds"].as_array().into_iter().flatten() {
        st.insert_world(
            hash32(w["id"].as_str().unwrap()),
            hex(w["hex"].as_str().unwrap()),
        );
    }
    for e in setup["input"].as_array().into_iter().flatten() {
        let v: Vec<i64> = e
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        st.push_input(InputEvent {
            kind: v[0] as u16,
            modifiers: v[1] as u16,
            code: v[2] as u32,
            x: v[3] as i32,
            y: v[4] as i32,
        });
    }
    run
}

/// Runs one fixture case on the native host. `Err` describes the first
/// mismatch.
pub fn run_case(case: &Value) -> Result<(), String> {
    let id = case["id"].as_str().unwrap_or("?");
    let mut run = setup_case(case);
    for (i, step) in case["steps"].as_array().expect("steps").iter().enumerate() {
        if let Some(us) = step["advance_us"].as_i64() {
            run.clock.advance_us(us);
            continue;
        }
        for e in step["write"].as_array().into_iter().flatten() {
            let (at, bytes) = encode_entry(&run, e);
            run.write(at, &bytes);
        }
        let name = step["call"].as_str().expect("call");
        let args: Vec<i32> = step["args"]
            .as_array()
            .expect("args")
            .iter()
            .map(|a| resolve(&run, a) as i32)
            .collect();
        let before = run.mem().to_vec();
        let got = run.call(name, &args);
        let want = step["status"].as_i64().expect("status");
        if got != want {
            return Err(format!(
                "{id} step {i} {name}{args:?}: status {got}, want {want}"
            ));
        }
        if step["no_write"].as_bool() == Some(true) && run.mem() != before.as_slice() {
            let at = before
                .iter()
                .zip(run.mem())
                .position(|(a, b)| a != b)
                .unwrap();
            return Err(format!("{id} step {i}: wrote guest memory at {at}"));
        }
        for e in step["expect"].as_array().into_iter().flatten() {
            let (at, bytes) = encode_entry(&run, e);
            let actual = &run.mem()[at..at + bytes.len()];
            if actual != bytes.as_slice() {
                return Err(format!(
                    "{id} step {i}: memory at {at} = {actual:?}, want {bytes:?}"
                ));
            }
        }
    }
    Ok(())
}

/// Runs every fixture for §21.4 `item`; panics listing all failures.
/// Returns how many cases ran.
pub fn run_item(item: u64) -> usize {
    let fx = fixtures();
    let cases: Vec<&Value> = fx["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["item"].as_u64() == Some(item))
        .collect();
    assert!(!cases.is_empty(), "no fixtures for item {item}");
    let failures: Vec<String> = cases.iter().filter_map(|c| run_case(c).err()).collect();
    assert!(
        failures.is_empty(),
        "fixture failures:\n{}",
        failures.join("\n")
    );
    cases.len()
}
