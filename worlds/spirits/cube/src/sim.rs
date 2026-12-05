//! The authoritative cube world (Profile A) and headless replay.
//!
//! Everything here is integer: the manifest, the spawn, and the kernel input
//! derived from keys. The same functions build the world inside `cube.wasm`
//! and in a native replay, so a recorded browser session reproduces its
//! state hash bit for bit.

use spirit_runtime::log::{self, LogRecord};
use spirit_runtime::replay::{self as rt_replay, ReplayError};
use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::systems::core_systems;
use world_kernel::{
    Budgets, Command, EntityId, Fixed, HostId, InputRecord, InstanceId, TickError, Vec3, World,
    WorldManifest,
};

use crate::world_dol::{budgets, entities, manifest as m, motion, NAME};

/// Player key of the single local player (PlayerKeyBytes).
pub const PLAYER: [u8; 32] = log::PLAYER;
/// Host identity used to derive the instance id. v1 has no host import for
/// an instance id, so every host (and replay) uses this fixed value.
pub const HOST: HostId = HostId([0; 32]);
/// Cube speed per held axis, Q16.16 raw (`world.dol` `cube.motion`).
pub const SPEED_RAW: i32 = motion::SPEED_RAW;
/// Cube spawn position (`world.dol` `cube.motion.spawn_raw`).
pub const SPAWN_POSITION: Vec3 = vec3_raw(motion::SPAWN_RAW);
/// World bounds per axis (`world.dol` `cube.manifest.bounds_raw`).
pub const BOUNDS: Fixed = Fixed::from_raw(m::BOUNDS_RAW);

/// The cube world manifest (`world.dol` `cube.manifest`, `cube.budgets`).
pub fn manifest() -> WorldManifest {
    WorldManifest {
        name: NAME.to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: m::FIXED_HZ,
        max_catchup_steps: m::MAX_CATCHUP_STEPS,
        budgets: Budgets {
            initial_wasm_pages: budgets::INITIAL_WASM_PAGES,
            persistent_arena_bytes: budgets::PERSISTENT_ARENA_BYTES,
            simulation_arena_bytes: budgets::SIMULATION_ARENA_BYTES,
            frame_arena_bytes: budgets::FRAME_ARENA_BYTES,
            max_entities: budgets::MAX_ENTITIES,
            max_components: budgets::MAX_COMPONENTS,
            max_staged_effects: budgets::MAX_STAGED_EFFECTS,
            max_render_items: budgets::MAX_RENDER_ITEMS,
            max_lights: budgets::MAX_LIGHTS,
            max_uploads_per_frame: budgets::MAX_UPLOADS_PER_FRAME,
            max_fuel_per_tick: budgets::MAX_FUEL_PER_TICK,
        },
        bounds: BOUNDS,
        gravity: GRAVITY,
        rng_seed: RNG_SEED,
        spatial: None,
    }
}

/// A fresh cube world at tick 0 (no cube yet; tick 1 spawns it).
pub fn new_world() -> World {
    let m = manifest();
    let instance = InstanceId::derive(&m.world_id(), &HOST, 0);
    World::initialize(m, instance, core_systems()).expect("cube manifest is valid")
}

/// The cube entity: the first spawn into an empty world
/// (`world.dol` `cube.entities.cube`).
pub const CUBE: EntityId = EntityId {
    index: entities::CUBE,
    generation: 0,
};

/// The world RNG seed (`world.dol` `cube.manifest.rng_seed_hex`).
pub const RNG_SEED: u64 = match u64::from_str_radix(m::RNG_SEED_HEX, 16) {
    Ok(seed) => seed,
    Err(_) => panic!("world.dol: cube.manifest.rng_seed_hex is not hex"),
};

/// Gravity (`world.dol` `cube.manifest.gravity_raw`): zero, the cube slides.
pub const GRAVITY: Vec3 = vec3_raw(m::GRAVITY_RAW);

const fn vec3_raw(v: (i32, i32, i32)) -> Vec3 {
    Vec3::from_raw(v.0, v.1, v.2)
}

fn vec3(v: [i32; 3]) -> Vec3 {
    Vec3::from_raw(v[0], v[1], v[2])
}

/// Kernel inputs for one logged tick (empty for `KIND_NONE`).
pub fn inputs(rec: &LogRecord) -> Vec<InputRecord> {
    let command = match rec.kind {
        log::KIND_SPAWN => Command::Spawn {
            position: vec3(rec.vector),
            velocity: Vec3::ZERO,
        },
        log::KIND_SET_VELOCITY => Command::SetVelocity(rec.entity, vec3(rec.vector)),
        _ => return Vec::new(),
    };
    vec![InputRecord {
        tick: rec.tick,
        player: PLAYER,
        sequence: 0,
        command,
    }]
}

/// Run one logged tick on `world`.
pub fn apply(world: &mut World, rec: &LogRecord) -> Result<(), TickError> {
    spirit_runtime::spirit::apply::<crate::content::Cube>(world, rec)
}

/// Replay a `VCIL` log on a fresh world, without any host: no time, input
/// or render capability is involved. Returns the world after the last
/// record; its `state_hash()` equals the recording guest's.
pub fn replay(bytes: &[u8]) -> Result<World, ReplayError> {
    rt_replay::replay::<crate::content::Cube>(bytes)
}
