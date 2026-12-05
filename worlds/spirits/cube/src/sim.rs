//! The authoritative cube world (Profile A) and headless replay.
//!
//! Everything here is integer: the manifest, the spawn, and the kernel input
//! derived from keys. The same functions build the world inside `cube.wasm`
//! and in a native replay, so a recorded browser session reproduces its
//! state hash bit for bit.

use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::systems::core_systems;
use world_kernel::{
    Budgets, Command, EntityId, Fixed, HostId, InputRecord, InstanceId, Outbox, TickError, Vec3,
    World, WorldManifest,
};

use crate::log::{self, LogError, LogRecord};

/// Player key of the single local player (PlayerKeyBytes).
pub const PLAYER: [u8; 32] = [0xC0; 32];
/// Host identity used to derive the instance id. v1 has no host import for
/// an instance id, so every host (and replay) uses this fixed value.
pub const HOST: HostId = HostId([0; 32]);
/// Cube speed per held axis: 1/8 m per tick (7.5 m/s), Q16.16 raw.
pub const SPEED_RAW: i32 = 1 << 13;
/// Cube spawn position: centre 0.5 m above the ground plane.
pub const SPAWN_POSITION: Vec3 = Vec3::from_raw(0, 1 << 15, 0);
/// World bounds per axis: ±15.5 m (the cube stays on the 32 m ground).
pub const BOUNDS: Fixed = Fixed::from_raw(31 << 15);

/// The cube world manifest. Gravity is zero: the cube slides on the ground.
pub fn manifest() -> WorldManifest {
    WorldManifest {
        name: "spirit.cube".to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: 60,
        max_catchup_steps: 4,
        budgets: Budgets {
            initial_wasm_pages: 1,
            persistent_arena_bytes: 16384,
            simulation_arena_bytes: 16384,
            frame_arena_bytes: 16384,
            max_entities: 4,
            max_components: 8,
            max_staged_effects: 1,
            max_render_items: 4,
            max_lights: 2,
            max_uploads_per_frame: 4,
            max_fuel_per_tick: 64,
        },
        bounds: BOUNDS,
        gravity: Vec3::ZERO,
        rng_seed: 0xC0BE_5EED_0000_0001,
    }
}

/// A fresh cube world at tick 0 (no cube yet; tick 1 spawns it).
pub fn new_world() -> World {
    let m = manifest();
    let instance = InstanceId::derive(&m.world_id(), &HOST, 0);
    World::initialize(m, instance, core_systems()).expect("cube manifest is valid")
}

/// The cube entity: the first spawn into an empty world.
pub const CUBE: EntityId = EntityId {
    index: 0,
    generation: 0,
};

/// Kernel inputs for one logged tick (empty for `KIND_NONE`).
pub fn inputs(rec: &LogRecord) -> Vec<InputRecord> {
    let command = match rec.kind {
        log::KIND_SPAWN => Command::Spawn {
            position: rec.vector,
            velocity: Vec3::ZERO,
        },
        log::KIND_SET_VELOCITY => Command::SetVelocity(rec.entity, rec.vector),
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
    world
        .execute_tick(inputs(rec), &mut Outbox::default())
        .map(|_| ())
}

/// Headless replay failure.
#[derive(Debug, PartialEq, Eq)]
pub enum ReplayError {
    /// The log bytes are malformed (see [`log::decode`]).
    Log(LogError),
    /// The log was recorded for a different world.
    WrongWorld,
    /// Record `index` is not for the next tick.
    TickGap {
        /// Record index.
        index: usize,
    },
    /// The kernel rejected record `index`.
    Tick {
        /// Record index.
        index: usize,
        /// Kernel error.
        error: TickError,
    },
}

/// Replay a `VCIL` log on a fresh world, without any host: no time, input
/// or render capability is involved. Returns the world after the last
/// record; its `state_hash()` equals the recording guest's.
pub fn replay(bytes: &[u8]) -> Result<World, ReplayError> {
    let (world_id, records) = log::decode(bytes).map_err(ReplayError::Log)?;
    let mut world = new_world();
    if world_id != world.world_id() {
        return Err(ReplayError::WrongWorld);
    }
    for (index, rec) in records.iter().enumerate() {
        if rec.tick != world.tick() + 1 {
            return Err(ReplayError::TickGap { index });
        }
        apply(&mut world, rec).map_err(|error| ReplayError::Tick { index, error })?;
    }
    Ok(world)
}
