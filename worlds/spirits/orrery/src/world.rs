//! The authoritative orrery (Profile A): a seeded star system built as a
//! fixed-point transform hierarchy, and the avatar's camera-relative
//! movement. Integer only; the same code runs in `orrery.wasm` and in
//! headless replay.
//!
//! Hierarchy (indices are fixed by the genesis order):
//!
//! ```text
//! 0 ground (6)          root, (512 m, −20480 m, 70000 m): straddles a sector edge
//! 1 avatar (5)          root, 0.5 m above the ground centre, walks (Move)
//! 2 star (1)            root at the origin, spins
//! per planet p:         tilt (7) ─ orbit pivot (7, spins) ─ planet (2, spins)
//!                                                         └ per moon: pivot (7, spins) ─ moon (3)
//! belt:                 tilt (7) ─ 8 band pivots (7, spin) ─ 125 asteroids each (4, tumble)
//! ```
//!
//! Orbits are parent rotation plus child offset: a pivot's spin rotates its
//! children's offsets, which span sectors out to 1.3·10^9 m. Moons are
//! children of their planet (through a pivot); their offsets and sizes are
//! stored in planet radii, so the planet's scale carries them.
//!
//! This file is the algorithm. Every number it uses (manifest, budgets,
//! kinds, the planet catalogue, star, ground and belt) is declared in
//! `world.dol` and generated into [`crate::world_dol`] (RFC 0004 D0).

use spirit_runtime::log::{self, LogRecord, PLAYER};
use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::spatial::{sin_cos, QuatA};
use world_kernel::systems::{command_system, spatial_systems};
use world_kernel::{
    Access, Budgets, Command, EntityId, Fixed, HostId, InputRecord, InstanceId, Phase,
    SpatialConfig, System, SystemDecl, SystemFn, TickCtx, TickError, TransformA, Vec3, World,
    WorldManifest, WorldPosA,
};

pub use crate::world_dol::avatar::{RUN_RAW, WALK_RAW};
pub use crate::world_dol::kinds as kind;
use crate::world_dol::{belt, catalogue, entities, ground, manifest as m, star, NAME};

/// Host identity for the instance id (fixed, as for the cube).
pub const HOST: HostId = HostId([0; 32]);
/// The ground patch (`world.dol` `orrery.entities.ground`).
pub const GROUND: EntityId = EntityId {
    index: entities::GROUND,
    generation: 0,
};
/// The avatar (`orrery.entities.avatar`).
pub const AVATAR: EntityId = EntityId {
    index: entities::AVATAR,
    generation: 0,
};
/// The star (`orrery.entities.star`).
pub const STAR: EntityId = EntityId {
    index: entities::STAR,
    generation: 0,
};
/// Ground patch centre, metres (`world.dol` `orrery.ground.centre_m`).
pub const GROUND_METRES: [i64; 3] = [ground::CENTRE_M.0, ground::CENTRE_M.1, ground::CENTRE_M.2];

const ONE: i32 = 1 << 16;

/// One planet: orbit radius (m), orbit period (ticks), radius (m), spin
/// period (ticks, negative = retrograde), inclination (0.1°), moons.
pub struct Planet {
    /// Orbit radius, metres.
    pub orbit_m: i64,
    /// Orbit period, ticks.
    pub period: i64,
    /// Radius, metres (≤ 32767: Q16.16 scale).
    pub radius_m: i32,
    /// Spin period, ticks.
    pub spin: i64,
    /// Orbit inclination, tenths of a degree.
    pub incl: i64,
    /// Moons: distance (m), radius (m), period (ticks).
    pub moons: &'static [(i64, i32, i64)],
}

/// The catalogue, innermost first (`world.dol` `orrery.catalogue`).
pub const PLANETS: [Planet; 8] = catalogue::PLANETS;

/// Binary-angle spin per tick for a period in ticks (negative =
/// retrograde): `round(2^32 / period)`, wrapping as i32.
pub fn rate(period: i64) -> i32 {
    let p = period.unsigned_abs() as i64;
    let r = ((1i64 << 32) + p / 2) / p;
    let r = r as i32;
    if period < 0 {
        r.wrapping_neg()
    } else {
        r
    }
}

/// Rotation about +X by `tenths` of a degree: `(sin h, 0, 0, cos h)`.
pub fn tilt(tenths: i64) -> QuatA {
    let bam = ((tenths << 32) / 3600) as u32; // full angle, 2^32 per turn
    let (s, c) = sin_cos(bam >> 1);
    QuatA::from_raw([s, 0, 0, c])
}

/// `metres · ratio` as Q16.16 raw with `ratio = num / den` rounded half up.
fn ratio_raw(num: i64, den: i64) -> i32 {
    (((num << 17) + den) / (2 * den)) as i32
}

/// The world RNG seed (`world.dol` `orrery.manifest.rng_seed_hex`).
pub const RNG_SEED: u64 = match u64::from_str_radix(m::RNG_SEED_HEX, 16) {
    Ok(seed) => seed,
    Err(_) => panic!("world.dol: orrery.manifest.rng_seed_hex is not hex"),
};
/// Gravity (`orrery.manifest.gravity_raw`): zero.
pub const GRAVITY: Vec3 = Vec3::from_raw(m::GRAVITY_RAW.0, m::GRAVITY_RAW.1, m::GRAVITY_RAW.2);

/// The orrery manifest (`world.dol` `orrery.manifest`, `orrery.budgets`).
pub fn manifest() -> WorldManifest {
    use crate::world_dol::budgets as b;
    WorldManifest {
        name: NAME.to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: m::FIXED_HZ,
        max_catchup_steps: m::MAX_CATCHUP_STEPS,
        budgets: Budgets {
            initial_wasm_pages: b::INITIAL_WASM_PAGES,
            persistent_arena_bytes: b::PERSISTENT_ARENA_BYTES,
            simulation_arena_bytes: b::SIMULATION_ARENA_BYTES,
            frame_arena_bytes: b::FRAME_ARENA_BYTES,
            max_entities: b::MAX_ENTITIES,
            max_components: b::MAX_COMPONENTS,
            max_staged_effects: b::MAX_STAGED_EFFECTS,
            max_render_items: b::MAX_RENDER_ITEMS,
            max_lights: b::MAX_LIGHTS,
            max_uploads_per_frame: b::MAX_UPLOADS_PER_FRAME,
            max_fuel_per_tick: b::MAX_FUEL_PER_TICK,
        },
        bounds: Fixed::from_raw(m::BOUNDS_RAW),
        gravity: GRAVITY,
        rng_seed: RNG_SEED,
        spatial: Some(SpatialConfig {
            max_hierarchy_depth: m::MAX_HIERARCHY_DEPTH,
        }),
    }
}

/// World systems: the kernel command and spatial systems, plus
/// `orrery.presim.genesis`.
pub fn systems() -> Vec<System> {
    let mut v = vec![command_system()];
    v.extend(spatial_systems());
    v.push(System {
        decl: SystemDecl {
            id: "orrery.presim.genesis".to_string(),
            phase: Phase::PreSimulation,
            reads: vec![Access::Entities, Access::Rng],
            writes: vec![
                Access::Entities,
                Access::Transform,
                Access::Hierarchy,
                Access::Rng,
            ],
            deps: Vec::new(),
        },
        run: SystemFn::Authoritative(genesis),
    });
    v
}

/// A fresh orrery at tick 0 (empty; tick 1 runs genesis).
pub fn new_world() -> World {
    let m = manifest();
    let instance = InstanceId::derive(&m.world_id(), &HOST, 0);
    World::initialize(m, instance, systems()).expect("orrery manifest is valid")
}

fn at_metres(m: [i64; 3]) -> Result<WorldPosA, TickError> {
    Ok(WorldPosA::from_metres(m)?)
}

fn frame(pos: WorldPosA, rot: QuatA) -> TransformA {
    TransformA {
        pos,
        rot,
        scale: Fixed::ONE,
    }
}

fn scaled(pos: WorldPosA, scale_raw: i32) -> TransformA {
    TransformA {
        pos,
        rot: QuatA::IDENTITY,
        scale: Fixed::from_raw(scale_raw),
    }
}

/// Uniform integer in `[lo, hi)` from the world RNG.
fn uniform(ctx: &mut TickCtx, lo: i64, hi: i64) -> i64 {
    let r = ctx.state.rng_mut().next_u64();
    lo + (r % (hi - lo) as u64) as i64
}

/// PreSimulation, tick 1 only: spawn the whole system (1 fuel per entity).
fn genesis(ctx: &mut TickCtx) -> Result<(), TickError> {
    if ctx.state.tick() != 1 || ctx.state.live_count() != 0 {
        return Ok(());
    }
    let spawn = |ctx: &mut TickCtx,
                 parent: Option<EntityId>,
                 local: TransformA,
                 kind: u32,
                 spin: i32|
     -> Result<EntityId, TickError> {
        ctx.consume_fuel(1)?;
        ctx.spawn_spatial(parent, local, kind, spin)
    };
    let ground = at_metres(GROUND_METRES)?;
    spawn(
        ctx,
        None,
        scaled(ground, ground::EDGE_M * ONE),
        kind::GROUND,
        0,
    )?;
    let avatar = ground.checked_add_raw([0, i128::from(ONE / 2), 0])?;
    spawn(ctx, None, TransformA::at(avatar), kind::AVATAR, 0)?;
    spawn(
        ctx,
        None,
        scaled(WorldPosA::ORIGIN, star::RADIUS_M * ONE),
        kind::STAR,
        rate(star::SPIN_PERIOD),
    )?;
    for p in &PLANETS {
        let t = spawn(
            ctx,
            None,
            frame(WorldPosA::ORIGIN, tilt(p.incl)),
            kind::FRAME,
            0,
        )?;
        // Start each orbit at a seeded phase.
        let pivot = spawn(
            ctx,
            Some(t),
            TransformA::IDENTITY,
            kind::FRAME,
            rate(p.period),
        )?;
        ctx.state.spatial_mut(pivot)?.spin_phase = ctx.state.rng_mut().next_u64() as u32;
        let at = at_metres([p.orbit_m, 0, 0])?;
        let planet = spawn(
            ctx,
            Some(pivot),
            scaled(at, p.radius_m * ONE),
            kind::PLANET,
            rate(p.spin),
        )?;
        for &(dist, radius, period) in p.moons {
            // In planet radii; the moon pivot cancels the planet's spin.
            let mp = spawn(
                ctx,
                Some(planet),
                TransformA::IDENTITY,
                kind::FRAME,
                rate(period).wrapping_sub(rate(p.spin)),
            )?;
            ctx.state.spatial_mut(mp)?.spin_phase = ctx.state.rng_mut().next_u64() as u32;
            let off = WorldPosA::new([0; 3], [0; 3])?.checked_add_raw([
                i128::from(ratio_raw(dist, i64::from(p.radius_m))),
                0,
                0,
            ])?;
            spawn(
                ctx,
                Some(mp),
                scaled(off, ratio_raw(i64::from(radius), i64::from(p.radius_m))),
                kind::MOON,
                0,
            )?;
        }
    }
    let belt = spawn(
        ctx,
        None,
        frame(WorldPosA::ORIGIN, tilt(belt::INCL)),
        kind::FRAME,
        0,
    )?;
    let (belt_in, belt_out, bands) = (belt::INNER_M, belt::OUTER_M, i64::from(belt::BANDS));
    for b in 0..bands {
        let inner = belt_in + (belt_out - belt_in) * b / bands;
        let outer = belt_in + (belt_out - belt_in) * (b + 1) / bands;
        // Inner bands are faster (differential rotation).
        let band = spawn(
            ctx,
            Some(belt),
            TransformA::IDENTITY,
            kind::FRAME,
            rate(belt::BAND_PERIOD + belt::BAND_PERIOD_STEP * b),
        )?;
        for _ in 0..belt::ASTEROIDS_PER_BAND {
            let r = uniform(ctx, inner, outer);
            let theta = ctx.state.rng_mut().next_u64() as u32;
            let y = uniform(ctx, -belt::HALF_THICKNESS_M, belt::HALF_THICKNESS_M + 1);
            let (s, c) = sin_cos(theta);
            let r_raw = i128::from(r) << 16;
            let x = (r_raw * i128::from(c) + (1 << 29)) >> 30;
            let z = (r_raw * i128::from(s) + (1 << 29)) >> 30;
            let pos = WorldPosA::ORIGIN.checked_add_raw([x, i128::from(y) << 16, z])?;
            let size = uniform(ctx, belt::SIZE_M.0, belt::SIZE_M.1) as i32;
            let (t_lo, t_hi) = belt::TUMBLE_PERIOD;
            let tumble = uniform(ctx, t_lo, t_hi) * if uniform(ctx, 0, 2) == 0 { 1 } else { -1 };
            spawn(
                ctx,
                Some(band),
                scaled(pos, size * ONE),
                kind::ASTEROID,
                rate(tumble),
            )?;
        }
    }
    Ok(())
}

/// Kernel inputs of one logged record: `move` → `Command::Move`; `none` →
/// nothing. The orrery logs no other kinds.
pub fn inputs(rec: &LogRecord) -> Vec<InputRecord> {
    match rec.kind {
        log::KIND_MOVE => vec![InputRecord {
            tick: rec.tick,
            player: PLAYER,
            sequence: 0,
            command: Command::Move {
                entity: rec.entity,
                heading: rec.aux,
                intent: rec.vector[0] as u8,
                speed: Fixed::from_raw(rec.vector[1]),
            },
        }],
        _ => Vec::new(),
    }
}
