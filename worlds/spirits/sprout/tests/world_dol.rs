//! RFC 0004 D0: `world.dol` is the sprout world's definition.
//!
//! Drift oracle: the generated module must equal what `world.dol`
//! generates now, and the values the compiled Spirit uses are read back and
//! compared with a fresh parse. `seed-script.mjs` must agree with the seed
//! and session tables. Negative oracle: a malformed `world.dol` is an error
//! that names the position and the problem.

use ::world_dol::{Value, World};
use sprout_spirit::{grow, seed};

const SOURCE: &str = include_str!("../world.dol");
const SEED_SCRIPT: &str = include_str!("../seed-script.mjs");

fn world() -> World {
    World::parse_for(SOURCE, env!("CARGO_PKG_VERSION")).expect("world.dol parses")
}

fn strings(w: &World, module: &str, field: &str) -> Vec<String> {
    match w.value(module, field) {
        Some(Value::List(items)) => items
            .iter()
            .map(|v| match v {
                Value::Str(s) => s.clone(),
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("{field}: {other:?}"),
    }
}

#[test]
fn generated_module_is_current() {
    let generated = include_str!(concat!(env!("OUT_DIR"), "/world_dol.rs"));
    assert_eq!(generated, world().rust());
}

#[test]
fn compiled_world_matches_world_dol() {
    let w = world();
    assert_eq!(w.name, "spirit.sprout");
    assert_eq!(sprout_spirit::world_dol::VERSION, w.version);
    assert_eq!(grow::MAX_NODES as i128, w.int("limits", "max_nodes"));
    assert_eq!(grow::MAX_TIPS as i128, w.int("limits", "max_tips"));
    assert_eq!(i128::from(seed::CODE_BASE), w.int("seed", "code_base"));
    assert_eq!(seed::CODE_BASE, 0x5EED_0000);
    assert_eq!(seed::PARTS as i128, w.int("seed", "parts"));
    assert_eq!(i128::from(seed::EVENT_KIND), w.int("seed", "event_kind"));
    assert_eq!(
        i128::from(seed::FORMAT_VERSION),
        w.int("seed", "format_version")
    );
    assert_eq!(w.int("manifest", "fixed_hz"), 60);
    // The contract: at most 512 nodes, 1 to 7 arms, 8 palettes.
    assert_eq!(grow::MAX_NODES, 512);
    assert_eq!(grow::MAX_ARMS, 7);
    assert_eq!(sprout_spirit::world_dol::look::PALETTES.len(), 8);
}

#[test]
fn manifest_facts_are_declared() {
    let w = world();
    // The exact export set is checked against sprout.wasm in
    // worlds/host/native/tests/spirit_sprout.rs (s01).
    assert_eq!(
        strings(&w, "manifest", "exports"),
        [
            "init",
            "tick",
            "frame",
            "state_hash_ptr",
            "world_tick",
            "state_bytes_ptr",
            "state_bytes_len",
            "sprout_nodes_ptr",
            "sprout_nodes_count",
            "sprout_meta_ptr"
        ]
    );
    assert_eq!(
        strings(&w, "manifest", "capabilities"),
        ["world_time", "world_input"]
    );
}

/// seed-script.mjs restates four numbers of world.dol for JavaScript.
#[test]
fn seed_script_agrees_with_world_dol() {
    let w = world();
    let js = |name: &str| {
        let line = SEED_SCRIPT
            .lines()
            .find(|l| l.starts_with(&format!("export const {name} = ")))
            .unwrap_or_else(|| panic!("seed-script.mjs: no {name}"));
        let v = line.split(" = ").nth(1).unwrap().trim_end_matches(';');
        match v.strip_prefix("0x") {
            Some(h) => i128::from_str_radix(h, 16).unwrap(),
            None => v.parse::<i128>().unwrap(),
        }
    };
    assert_eq!(js("SPROUT_FORMAT_VERSION"), w.int("seed", "format_version"));
    assert_eq!(js("SPROUT_TICKS"), w.int("session", "ticks"));
    assert_eq!(js("SPROUT_DT_US"), w.int("session", "dt_us"));
    assert_eq!(js("SPROUT_SEED_CODE"), w.int("seed", "code_base"));
}

#[test]
fn malformed_world_dol_is_an_error_with_position() {
    let bad = SOURCE.replace("has max_nodes: u32 = 512", "has max_nodes: u32 = \"many\"");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    let line = SOURCE
        .lines()
        .position(|l| l.contains("has max_nodes"))
        .unwrap()
        + 1;
    assert_eq!(
        err,
        format!(
            "world.dol:{line}:3: sprout.limits.max_nodes: expected an integer, found string \"many\""
        )
    );
    let bad = SOURCE.replace("has max_tips: u32 = 48", "has max_tips: u32 = -48");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    assert!(
        err.ends_with("sprout.limits.max_tips: -48 does not fit in u32"),
        "{err}"
    );
    let bad = SOURCE.replace("gen sprout.growth {", "gen sprout.growth {{");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err();
    assert!(err.line > 0, "{err}");
    let err = World::parse_for(SOURCE, "9.9.9").unwrap_err().to_string();
    assert!(err.contains("module version 0.1.0 does not match"), "{err}");
}
