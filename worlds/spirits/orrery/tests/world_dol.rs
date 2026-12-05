//! RFC 0004 D0: `world.dol` is the orrery's definition.
//!
//! Drift oracle: the manifest, the catalogue and the spawned world are
//! compared with a fresh parse of `world.dol`, and the generated module
//! must equal what `world.dol` generates now. Negative oracle: a malformed
//! `world.dol` is an error that names the position and the problem
//! (`build.rs` prints it and fails).

use ::world_dol::{Value, World};
use orrery_spirit::content::Orrery;
use orrery_spirit::world::{self, kind, PLANETS};
use spirit_runtime::fake::FakeHost;
use spirit_runtime::Runtime;

const SOURCE: &str = include_str!("../world.dol");

fn world_dol() -> World {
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
    assert_eq!(generated, world_dol().rust());
}

#[test]
fn manifest_matches_world_dol() {
    let w = world_dol();
    let m = world::manifest();
    assert_eq!(m.name, w.name);
    assert_eq!(i128::from(m.tick_rate_hz), w.int("manifest", "fixed_hz"));
    assert_eq!(
        i128::from(m.max_catchup_steps),
        w.int("manifest", "max_catchup_steps")
    );
    assert_eq!(i128::from(m.bounds.raw()), w.int("manifest", "bounds_raw"));
    assert_eq!(
        i128::from(m.spatial.unwrap().max_hierarchy_depth),
        w.int("manifest", "max_hierarchy_depth")
    );
    let Some(Value::Str(seed)) = w.value("manifest", "rng_seed_hex") else {
        panic!("rng_seed_hex");
    };
    assert_eq!(m.rng_seed, u64::from_str_radix(seed, 16).unwrap());
    assert_eq!(m.rng_seed, 0x0DDE_5EED_0000_0005);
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
}

#[test]
fn catalogue_and_genesis_match_world_dol() {
    let w = world_dol();
    let Some(Value::List(planets)) = w.value("catalogue", "planets") else {
        panic!("catalogue.planets");
    };
    assert_eq!(planets.len(), PLANETS.len());
    let mut moons = 0;
    for (dol, rs) in planets.iter().zip(&PLANETS) {
        let Value::Shape(name, f) = dol else {
            panic!("{dol:?}")
        };
        assert_eq!(name, "Planet");
        let field = |n: &str| &f.iter().find(|(k, _)| k == n).unwrap().1;
        assert_eq!(field("orbit_m").int(), Some(i128::from(rs.orbit_m)));
        assert_eq!(field("period").int(), Some(i128::from(rs.period)));
        assert_eq!(field("radius_m").int(), Some(i128::from(rs.radius_m)));
        assert_eq!(field("spin").int(), Some(i128::from(rs.spin)));
        assert_eq!(field("incl").int(), Some(i128::from(rs.incl)));
        let Value::List(ms) = field("moons") else {
            panic!("moons")
        };
        let want: Vec<Vec<i128>> = rs
            .moons
            .iter()
            .map(|&(d, r, p)| vec![d.into(), r.into(), p.into()])
            .collect();
        assert_eq!(ms.iter().map(ints).collect::<Vec<_>>(), want);
        moons += ms.len();
    }
    assert_eq!(
        ints(w.value("ground", "centre_m").unwrap()),
        world::GROUND_METRES.map(i128::from).to_vec()
    );
    assert_eq!(i128::from(world::WALK_RAW), w.int("avatar", "walk_raw"));
    assert_eq!(i128::from(world::RUN_RAW), 4 * w.int("avatar", "walk_raw"));
    assert_eq!(i128::from(world::STAR.index), w.int("entities", "star"));

    // The spawned system has exactly what world.dol declares.
    let s = Runtime::<Orrery, FakeHost>::init(FakeHost::default()).unwrap();
    let st = s.world().state();
    let count = |k: u32| st.spatial_entities().filter(|(_, x)| x.kind == k).count() as i128;
    assert_eq!(i128::from(kind::PLANET), w.int("kinds", "planet"));
    assert_eq!(count(kind::PLANET), planets.len() as i128);
    assert_eq!(count(kind::MOON), moons as i128);
    assert_eq!(
        count(kind::ASTEROID),
        w.int("belt", "bands") * w.int("belt", "asteroids_per_band")
    );
}

#[test]
fn malformed_world_dol_is_an_error_with_position() {
    // A planet missing a field.
    let bad = SOURCE.replace(
        "Planet { orbit_m: 20000000, period: 3600, radius_m: 2500, spin: 1800, incl: 7, moons: [] }",
        "Planet { orbit_m: 20000000, period: 3600, radius_m: 2500, spin: 1800, moons: [] }",
    );
    assert_ne!(bad, SOURCE);
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    assert!(
        err.ends_with("orrery.catalogue.planets: `Planet { ... }` needs field `incl` exactly once"),
        "{err}"
    );
    // A radius that does not fit the Rust field (i32).
    let bad = SOURCE.replace("radius_m: 2500,", "radius_m: 3000000000,");
    let err = World::parse_for(&bad, "0.1.0").unwrap_err().to_string();
    assert!(
        err.ends_with("Planet.radius_m: 3000000000 does not fit in i32"),
        "{err}"
    );
    assert!(err.starts_with("world.dol:"), "{err}");
}
