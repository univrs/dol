//! Appendix A minimal milestone, headless:
//! initialize -> one input -> one committed tick -> snapshot -> restore -> hash.
//!
//! Run: `cd worlds/kernel && cargo run --example empty`

use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::systems::core_systems;
use world_kernel::*;

fn main() {
    let manifest = WorldManifest {
        name: "empty".to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: 60,
        max_catchup_steps: 4,
        budgets: Budgets {
            initial_wasm_pages: 1,
            persistent_arena_bytes: 16384,
            simulation_arena_bytes: 16384,
            frame_arena_bytes: 16384,
            max_entities: 1,
            max_components: 2,
            max_staged_effects: 1,
            max_render_items: 1,
            max_lights: 0,
            max_uploads_per_frame: 0,
            max_fuel_per_tick: 16,
        },
        bounds: Fixed::from_raw(10 << 16),
        gravity: Vec3::ZERO,
        rng_seed: 0,
        spatial: None,
    };
    let world_id = manifest.world_id();
    let instance = InstanceId::derive(&world_id, &HostId([0; 32]), 0);
    let mut world = World::initialize(manifest, instance, core_systems()).expect("valid manifest");
    println!("world_id   {}", world_id.to_hex());
    println!("tick 0     {}", world.state_hash().to_hex());

    let spawn = InputRecord {
        tick: 1,
        player: [0; 32],
        sequence: 0,
        command: Command::Spawn {
            position: Vec3::ZERO,
            velocity: Vec3::from_raw(1 << 16, 0, 0),
        },
    };
    let mut outbox = Outbox::default();
    let report = world
        .execute_tick(vec![spawn], &mut outbox)
        .expect("tick commits");
    println!("tick 1     {}", report.commit.hash.to_hex());

    let snapshot = world.snapshot();
    let mut restored = World::initialize(world.manifest().clone(), instance, core_systems())
        .expect("valid manifest");
    let id = restored.restore(&snapshot).expect("snapshot restores");
    assert_eq!(id, world.state_hash());
    println!("restored   {} ({} bytes)", id.to_hex(), snapshot.len());
}
