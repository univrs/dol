//! RFC 0004 D0: `world.dol` is the cube world's definition.
//!
//! Drift oracle: the values the compiled Spirit uses (manifest, budgets,
//! motion, entity) are read back and compared with a fresh parse of
//! `world.dol`, and the generated module must equal what `world.dol`
//! generates now. Negative oracle: a malformed `world.dol` is an error that
//! names the position and the problem (`build.rs` prints it and fails).

use ::world_dol::{Value, World};
use cube_spirit::sim;

const SOURCE: &str = include_str!("../world.dol");

fn world() -> World {
    World::parse_for(SOURCE, env!("CARGO_PKG_VERSION")).expect("world.dol parses")
}

fn ints(v: &Value) -> Vec<i128> {
    match v {
        Value::Tuple(items) => items.iter().map(|i| i.int().unwrap()).collect(),
        other => panic!("not a tuple: {other:?}"),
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
    let m = sim::manifest();
    assert_eq!(m.name, w.name);
    assert_eq!(cube_spirit::world_dol::VERSION, w.version);
    assert_eq!(i128::from(m.tick_rate_hz), w.int("manifest", "fixed_hz"));
    assert_eq!(
        i128::from(m.max_catchup_steps),
        w.int("manifest", "max_catchup_steps")
    );
    assert_eq!(i128::from(m.bounds.raw()), w.int("manifest", "bounds_raw"));
    let g = m.gravity;
    assert_eq!(
        vec![g.x.raw(), g.y.raw(), g.z.raw()]
            .into_iter()
            .map(i128::from)
            .collect::<Vec<_>>(),
        ints(w.value("manifest", "gravity_raw").unwrap())
    );
    let Some(Value::Str(seed)) = w.value("manifest", "rng_seed_hex") else {
        panic!("rng_seed_hex");
    };
    assert_eq!(m.rng_seed, u64::from_str_radix(seed, 16).unwrap());
    assert_eq!(m.rng_seed, 0xC0BE_5EED_0000_0001);
    assert!(m.spatial.is_none());

    let b = m.budgets;
    for (field, got) in [
        ("initial_wasm_pages", u64::from(b.initial_wasm_pages)),
        (
            "persistent_arena_bytes",
            u64::from(b.persistent_arena_bytes),
        ),
        (
            "simulation_arena_bytes",
            u64::from(b.simulation_arena_bytes),
        ),
        ("frame_arena_bytes", u64::from(b.frame_arena_bytes)),
        ("max_entities", u64::from(b.max_entities)),
        ("max_components", u64::from(b.max_components)),
        ("max_staged_effects", u64::from(b.max_staged_effects)),
        ("max_render_items", u64::from(b.max_render_items)),
        ("max_lights", u64::from(b.max_lights)),
        ("max_uploads_per_frame", u64::from(b.max_uploads_per_frame)),
        ("max_fuel_per_tick", b.max_fuel_per_tick),
    ] {
        assert_eq!(i128::from(got), w.int("budgets", field), "{field}");
    }
    // One table field per Budgets field: none forgotten on either side.
    let table = w.tables.iter().find(|t| t.module == "budgets").unwrap();
    assert_eq!(table.fields.len(), 11);

    assert_eq!(i128::from(sim::SPEED_RAW), w.int("motion", "speed_raw"));
    let p = sim::SPAWN_POSITION;
    assert_eq!(
        vec![p.x.raw(), p.y.raw(), p.z.raw()]
            .into_iter()
            .map(i128::from)
            .collect::<Vec<_>>(),
        ints(w.value("motion", "spawn_raw").unwrap())
    );
    assert_eq!(i128::from(sim::CUBE.index), w.int("entities", "cube"));
}

#[test]
fn manifest_facts_are_declared() {
    let w = world();
    let list = |f| match w.value("manifest", f) {
        Some(Value::List(items)) => items
            .iter()
            .map(|v| match v {
                Value::Str(s) => s.clone(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>(),
        other => panic!("{f}: {other:?}"),
    };
    // The exact export set is checked against cube.wasm in
    // worlds/host/native/tests/spirit_cube.rs (c01).
    assert_eq!(list("exports").len(), 17);
    assert_eq!(cube_spirit::world_dol::manifest::EXPORTS.len(), 17);
    assert_eq!(
        list("capabilities"),
        ["world_time", "world_input", "world_render"]
    );
}

#[test]
fn malformed_world_dol_is_an_error_with_position() {
    let bad = SOURCE.replace("has speed_raw: i32 = 8192", "has speed_raw: i32 = \"fast\"");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    let line = SOURCE
        .lines()
        .position(|l| l.contains("has speed_raw"))
        .unwrap()
        + 1;
    assert_eq!(
        err,
        format!(
            "world.dol:{line}:3: cube.motion.speed_raw: expected an integer, found string \"fast\""
        )
    );
    let bad = SOURCE.replace("has max_entities: u32 = 4", "has max_entities: u32 = -4");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    assert!(
        err.ends_with("cube.budgets.max_entities: -4 does not fit in u32"),
        "{err}"
    );
    // A syntax error reports where the parser stopped.
    let bad = SOURCE.replace("gen cube.motion {", "gen cube.motion {{");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err();
    assert!(err.line > 0, "{err}");
    // The crate version and the module version must agree.
    let err = World::parse_for(SOURCE, "9.9.9").unwrap_err().to_string();
    assert!(err.contains("module version 0.1.0 does not match"), "{err}");
}
