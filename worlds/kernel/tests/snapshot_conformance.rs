//! Snapshot / identity conformance (RFC 0.2.2 §7.3, §8, §21.5 subset).

mod common;

use common::*;
use world_kernel::ids::{tagged_hash, STATE_TAG};
use world_kernel::snapshot::{HASH_LEN, HEADER_LEN, SLOT_LEN};
use world_kernel::*;

/// Small fixed world: script ticks 1–3, then despawn (1,0) at tick 4.
/// Three slots: two live, one dead with generation 1.
fn small_world() -> World {
    let mut w = world();
    let mut out = Outbox::default();
    run_to(&mut w, 3, &mut out);
    let dead = EntityId {
        index: 1,
        generation: 0,
    };
    w.execute_tick(
        vec![input(4, PLAYER_A, 0, Command::Despawn(dead))],
        &mut out,
    )
    .unwrap();
    w
}

#[test]
fn s01_snapshot_bytes_match_golden() {
    let w = small_world();
    let snap = w.snapshot();
    assert_eq!(snap.len(), HEADER_LEN + 3 * SLOT_LEN + HASH_LEN);
    assert_golden("world_snapshot/small_world.hex", &snap);
    assert_golden("world_hash/small_world.hex", &w.state_hash().0);
}

#[test]
fn s02_snapshot_id_recomputes_from_bytes() {
    let w = small_world();
    let snap = w.snapshot();
    let (body, declared) = snap.split_at(snap.len() - HASH_LEN);
    assert_eq!(tagged_hash(STATE_TAG, &[body]), w.state_hash().0);
    assert_eq!(declared, w.state_hash().0);
}

#[test]
fn s03_world_id_recomputes_from_manifest() {
    let m = manifest();
    let bytes = m.canonical_bytes();
    assert_eq!(
        tagged_hash(b"vudo.world.manifest.v1", &[&bytes]),
        world().world_id().0
    );
}

#[test]
fn s04_one_bit_flip_fails_restore() {
    let snap = small_world().snapshot();
    let mut target = world();
    run_to(&mut target, 10, &mut Outbox::default());
    let (hash, before, epoch) = (target.state_hash(), target.snapshot(), target.epoch());
    for byte in 0..snap.len() {
        for bit in 0..8 {
            let mut bad = snap.clone();
            bad[byte] ^= 1 << bit;
            assert!(
                target.restore(&bad).is_err(),
                "flip at byte {byte} bit {bit} accepted"
            );
        }
    }
    // All-or-nothing: no partial replacement, no epoch change.
    assert_eq!(target.state_hash(), hash);
    assert_eq!(target.snapshot(), before);
    assert_eq!(target.epoch(), epoch);
    assert!(target.restore(&snap).is_ok());
}

#[test]
fn s05_unknown_major_version_rejected() {
    let mut snap = small_world().snapshot();
    snap[4] = 2;
    assert_eq!(
        world().restore(&snap),
        Err(RestoreError::UnsupportedMajor(2))
    );
}

#[test]
fn s06_reserved_bytes_validated() {
    for offset in [8usize, 15, 132, 156, HEADER_LEN + 9] {
        let mut snap = small_world().snapshot();
        snap[offset] = 1;
        assert_eq!(
            world().restore(&snap),
            Err(RestoreError::ReservedNonZero(offset)),
            "offset {offset}"
        );
    }
}

#[test]
fn s07_incompatible_or_malformed_snapshots_rejected() {
    let snap = small_world().snapshot();
    // Different world definition.
    let mut m = manifest();
    m.name = "other".into();
    let inst = instance(&m);
    let mut other = World::initialize(m, inst, world_kernel::systems::core_systems()).unwrap();
    assert_eq!(other.restore(&snap), Err(RestoreError::WorldMismatch));
    // Truncated / extended.
    assert_eq!(
        world().restore(&snap[..snap.len() - 1]),
        Err(RestoreError::BadLength)
    );
    let mut long = snap.clone();
    long.push(0);
    assert_eq!(world().restore(&long), Err(RestoreError::BadLength));
    assert_eq!(world().restore(&[]), Err(RestoreError::BadLength));
}

#[test]
fn s08_snapshot_restore_roundtrip_is_exact() {
    let w = small_world();
    let snap = w.snapshot();
    let mut r = world();
    assert_eq!(r.restore(&snap), Ok(w.state_hash()));
    assert_eq!(r.snapshot(), snap);
    assert_eq!(r.state(), w.state());
    assert_eq!(r.instance_id(), w.instance_id());
    assert_eq!(r.branch_id(), w.branch_id());
}
