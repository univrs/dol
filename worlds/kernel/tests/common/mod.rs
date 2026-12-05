//! Shared conformance fixtures. The manifest, instance, and input script here
//! are normative for the golden vectors (see SPEC.md §6).
#![allow(dead_code)]

use std::path::PathBuf;

use world_kernel::effects::{CommitRecord, EffectIntent, EffectSink, SinkError};
use world_kernel::ids::{from_hex, to_hex};
use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::systems::core_systems;
use world_kernel::*;

pub const PLAYER_A: [u8; 32] = [0xAA; 32];
pub const PLAYER_B: [u8; 32] = [0xBB; 32];
pub const HOST: HostId = HostId([0x11; 32]);
pub const ONE: i32 = 1 << 16;

pub fn manifest() -> WorldManifest {
    WorldManifest {
        name: "conformance.small".to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: 60,
        max_catchup_steps: 4,
        budgets: Budgets {
            initial_wasm_pages: 16,
            persistent_arena_bytes: 65536,
            simulation_arena_bytes: 65536,
            frame_arena_bytes: 65536,
            max_entities: 16,
            max_components: 32,
            max_staged_effects: 8,
            max_render_items: 64,
            max_lights: 4,
            max_uploads_per_frame: 4,
            max_fuel_per_tick: 1000,
        },
        bounds: Fixed::from_raw(256 * ONE),
        gravity: Vec3::from_raw(0, -1024, 0),
        rng_seed: 0x5EED_0000_0000_0001,
        spatial: None,
    }
}

pub fn instance(m: &WorldManifest) -> InstanceId {
    InstanceId::derive(&m.world_id(), &HOST, 0)
}

pub fn world_with(systems: Vec<System>) -> World {
    let m = manifest();
    let inst = instance(&m);
    World::initialize(m, inst, systems).expect("valid fixture world")
}

pub fn world() -> World {
    world_with(core_systems())
}

pub fn input(tick: u64, player: [u8; 32], sequence: u32, command: Command) -> InputRecord {
    InputRecord {
        tick,
        player,
        sequence,
        command,
    }
}

pub fn spawn(position: Vec3, velocity: Vec3) -> Command {
    Command::Spawn { position, velocity }
}

/// The normative 10,000-tick input script.
pub fn script(tick: u64) -> Vec<InputRecord> {
    let mut v = Vec::new();
    match tick {
        1 => {
            v.push(input(
                1,
                PLAYER_A,
                0,
                spawn(Vec3::from_raw(0, 10 * ONE, 0), Vec3::from_raw(ONE, 0, 0)),
            ));
            v.push(input(
                1,
                PLAYER_A,
                1,
                spawn(
                    Vec3::from_raw(-5 * ONE, 20 * ONE, 3 * ONE),
                    Vec3::from_raw(0, ONE / 2, -ONE / 4),
                ),
            ));
            v.push(input(
                1,
                PLAYER_B,
                0,
                spawn(
                    Vec3::from_raw(100 * ONE, 50 * ONE, -100 * ONE),
                    Vec3::from_raw(-2 * ONE, ONE, 3 * ONE / 4),
                ),
            ));
        }
        2500 => v.push(input(
            tick,
            PLAYER_B,
            0,
            Command::Despawn(EntityId {
                index: 0,
                generation: 0,
            }),
        )),
        2600 => v.push(input(
            tick,
            PLAYER_B,
            0,
            spawn(Vec3::ZERO, Vec3::from_raw(ONE / 4, 3 * ONE, 0)),
        )),
        4000 => v.push(input(
            tick,
            PLAYER_A,
            0,
            Command::SetVelocity(
                EntityId {
                    index: 2,
                    generation: 0,
                },
                Vec3::from_raw(0, 3 * ONE, 0),
            ),
        )),
        _ => {}
    }
    if tick.is_multiple_of(1000) {
        v.push(input(
            tick,
            PLAYER_A,
            7,
            Command::Emit {
                class: EffectClass::Network,
                payload: tick,
            },
        ));
    }
    v
}

/// Run the script until the committed tick equals `to`.
pub fn run_to(w: &mut World, to: u64, sink: &mut dyn EffectSink) {
    while w.tick() < to {
        let t = w.tick() + 1;
        w.execute_tick(script(t), sink)
            .unwrap_or_else(|e| panic!("tick {t} failed: {e:?}"));
    }
}

/// Sink recording every call, optionally failing every publish.
#[derive(Default)]
pub struct RecordingSink {
    pub calls: Vec<(CommitRecord, EffectIntent)>,
    pub fail: bool,
}

impl EffectSink for RecordingSink {
    fn publish(&mut self, commit: &CommitRecord, effect: &EffectIntent) -> Result<(), SinkError> {
        self.calls.push((*commit, *effect));
        if self.fail {
            Err(SinkError)
        } else {
            Ok(())
        }
    }
}

fn golden_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../conformance")
        .join(rel)
}

/// Assert `actual` equals the hex golden file at `worlds/conformance/<rel>`.
/// `WORLD_KERNEL_BLESS=1` (re)writes the file instead; golden changes imply a
/// kernel/format version bump (SPEC.md §7).
pub fn assert_golden(rel: &str, actual: &[u8]) {
    let path = golden_path(rel);
    if std::env::var_os("WORLD_KERNEL_BLESS").is_some() {
        std::fs::write(&path, to_hex(actual) + "\n").expect("write golden");
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing golden {}; actual = {}",
            path.display(),
            to_hex(actual)
        )
    });
    let expected = from_hex(&text).expect("golden is hex");
    assert_eq!(
        to_hex(&expected),
        to_hex(actual),
        "golden mismatch for {rel}"
    );
}
