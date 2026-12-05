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

use spirit_runtime::log::{self, LogRecord, PLAYER};
use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::spatial::{sin_cos, QuatA};
use world_kernel::systems::{command_system, spatial_systems};
use world_kernel::{
    Access, Budgets, Command, EntityId, Fixed, HostId, InputRecord, InstanceId, Phase,
    SpatialConfig, System, SystemDecl, SystemFn, TickCtx, TickError, TransformA, Vec3, World,
    WorldManifest, WorldPosA,
};

/// Spatial kinds (InspectorFrame `kind`).
pub mod kind {
    /// The star.
    pub const STAR: u32 = 1;
    /// A planet.
    pub const PLANET: u32 = 2;
    /// A moon.
    pub const MOON: u32 = 3;
    /// An asteroid.
    pub const ASTEROID: u32 = 4;
    /// The player avatar.
    pub const AVATAR: u32 = 5;
    /// The ground patch.
    pub const GROUND: u32 = 6;
    /// An invisible frame: orbit pivot or tilt (not drawn).
    pub const FRAME: u32 = 7;
}

/// Host identity for the instance id (fixed, as for the cube).
pub const HOST: HostId = HostId([0; 32]);
/// The ground patch.
pub const GROUND: EntityId = EntityId {
    index: 0,
    generation: 0,
};
/// The avatar.
pub const AVATAR: EntityId = EntityId {
    index: 1,
    generation: 0,
};
/// The star.
pub const STAR: EntityId = EntityId {
    index: 2,
    generation: 0,
};
/// Walking speed: 0.1 m per tick (6 m/s), Q16.16 raw.
pub const WALK_RAW: i32 = 6554;
/// Running speed (Shift): 0.4 m per tick (24 m/s).
pub const RUN_RAW: i32 = 4 * WALK_RAW;
/// Asteroids per band, and bands.
pub const ASTEROIDS_PER_BAND: u32 = 125;
/// Asteroid bands.
pub const BANDS: u32 = 8;
/// Ground patch centre, metres (x = 512 m is exactly the +x sector edge:
/// it normalizes to sector 1, local −512 m).
pub const GROUND_METRES: [i64; 3] = [512, -20480, 70000];
/// Ground patch edge, metres (uniform scale of the unit quad).
pub const GROUND_EDGE_M: i32 = 64;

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

/// The catalogue (deterministic world content).
pub const PLANETS: [Planet; 8] = [
    Planet {
        orbit_m: 20_000_000,
        period: 3_600,
        radius_m: 2_500,
        spin: 1_800,
        incl: 7,
        moons: &[],
    },
    Planet {
        orbit_m: 45_000_000,
        period: 7_200,
        radius_m: 6_000,
        spin: -2_400,
        incl: 34,
        moons: &[(200_000, 900, 900)],
    },
    Planet {
        orbit_m: 90_000_000,
        period: 12_000,
        radius_m: 6_400,
        spin: 600,
        incl: 0,
        moons: &[(380_000, 1_700, 1_600)],
    },
    Planet {
        orbit_m: 160_000_000,
        period: 20_000,
        radius_m: 3_400,
        spin: 640,
        incl: 18,
        moons: &[(90_000, 600, 500), (230_000, 500, -1_300)],
    },
    Planet {
        orbit_m: 400_000_000,
        period: 40_000,
        radius_m: 30_000,
        spin: 300,
        incl: 13,
        moons: &[
            (420_000, 1_800, 700),
            (670_000, 1_500, 1_100),
            (1_070_000, 2_600, 2_000),
            (1_880_000, 2_400, 3_600),
        ],
    },
    Planet {
        orbit_m: 650_000_000,
        period: 60_000,
        radius_m: 26_000,
        spin: 320,
        incl: 25,
        moons: &[
            (530_000, 800, 800),
            (1_220_000, 2_500, 2_400),
            (3_560_000, 700, -6_000),
        ],
    },
    Planet {
        orbit_m: 900_000_000,
        period: 90_000,
        radius_m: 16_000,
        spin: -450,
        incl: 8,
        moons: &[(130_000, 400, 700), (580_000, 800, 1_900)],
    },
    Planet {
        orbit_m: 1_300_000_000,
        period: 130_000,
        radius_m: 15_000,
        spin: 430,
        incl: 18,
        moons: &[(350_000, 1_350, -1_000)],
    },
];

/// Asteroid belt: inner and outer radius (m), inclination (0.1°).
pub const BELT: (i64, i64, i64) = (220_000_000, 290_000_000, 20);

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

/// The orrery manifest (budgets sized for 1,064 entities with headroom).
pub fn manifest() -> WorldManifest {
    WorldManifest {
        name: "spirit.orrery".to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: 60,
        max_catchup_steps: 4,
        budgets: Budgets {
            initial_wasm_pages: 16,
            persistent_arena_bytes: 294_912,
            simulation_arena_bytes: 294_912,
            frame_arena_bytes: 81_920,
            max_entities: 1536,
            max_components: 4608,
            max_staged_effects: 1,
            max_render_items: 1536,
            max_lights: 4,
            max_uploads_per_frame: 16,
            max_fuel_per_tick: 8192,
        },
        bounds: Fixed::ONE,
        gravity: Vec3::ZERO,
        rng_seed: 0x0DDE_5EED_0000_0005,
        spatial: Some(SpatialConfig {
            max_hierarchy_depth: 8,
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
        scaled(ground, GROUND_EDGE_M * ONE),
        kind::GROUND,
        0,
    )?;
    let avatar = ground.checked_add_raw([0, i128::from(ONE / 2), 0])?;
    spawn(ctx, None, TransformA::at(avatar), kind::AVATAR, 0)?;
    spawn(
        ctx,
        None,
        scaled(WorldPosA::ORIGIN, 30_000 * ONE),
        kind::STAR,
        rate(7_200),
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
        frame(WorldPosA::ORIGIN, tilt(BELT.2)),
        kind::FRAME,
        0,
    )?;
    for b in 0..BANDS as i64 {
        let inner = BELT.0 + (BELT.1 - BELT.0) * b / BANDS as i64;
        let outer = BELT.0 + (BELT.1 - BELT.0) * (b + 1) / BANDS as i64;
        // Inner bands are faster (differential rotation).
        let band = spawn(
            ctx,
            Some(belt),
            TransformA::IDENTITY,
            kind::FRAME,
            rate(26_000 + 2_500 * b),
        )?;
        for _ in 0..ASTEROIDS_PER_BAND {
            let r = uniform(ctx, inner, outer);
            let theta = ctx.state.rng_mut().next_u64() as u32;
            let y = uniform(ctx, -1_500_000, 1_500_001);
            let (s, c) = sin_cos(theta);
            let r_raw = i128::from(r) << 16;
            let x = (r_raw * i128::from(c) + (1 << 29)) >> 30;
            let z = (r_raw * i128::from(s) + (1 << 29)) >> 30;
            let pos = WorldPosA::ORIGIN.checked_add_raw([x, i128::from(y) << 16, z])?;
            let size = uniform(ctx, 150, 900) as i32;
            let tumble = uniform(ctx, 240, 1_200) * if uniform(ctx, 0, 2) == 0 { 1 } else { -1 };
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
