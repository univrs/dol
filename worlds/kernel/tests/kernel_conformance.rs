//! RFC 0.2.2 §21.1 kernel tests, one per item.

mod common;

use common::*;
use world_kernel::schedule::build_order;
use world_kernel::systems::core_systems;
use world_kernel::*;

#[test]
fn k01_empty_world_stable_hash() {
    let a = world();
    let b = world();
    assert_eq!(a.tick(), 0);
    assert_eq!(a.state().live_count(), 0);
    assert_eq!(a.state_hash(), b.state_hash());
    assert_golden("world_hash/manifest_world_id.hex", &a.world_id().0);
    assert_golden("world_hash/empty_world.hex", &a.state_hash().0);
}

#[test]
fn k02_ten_thousand_ticks_same_hash() {
    let mut a = world();
    let mut b = world();
    run_to(&mut a, 10_000, &mut Outbox::default());
    run_to(&mut b, 10_000, &mut Outbox::default());
    assert_eq!(a.tick(), 10_000);
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.snapshot(), b.snapshot());
    assert_eq!(a.state().live_count(), 3);
    assert_golden("world_hash/ten_thousand_ticks.hex", &a.state_hash().0);
}

fn d(id: &str, phase: Phase, reads: &[Access], writes: &[Access], deps: &[&str]) -> SystemDecl {
    SystemDecl {
        id: id.into(),
        phase,
        reads: reads.to_vec(),
        writes: writes.to_vec(),
        deps: deps.iter().map(|s| s.to_string()).collect(),
    }
}

fn ids(decls: &[SystemDecl], order: &[usize]) -> Vec<String> {
    order.iter().map(|&i| decls[i].id.clone()).collect()
}

#[test]
fn k03_system_ordering_is_stable() {
    use Access::*;
    let decls = vec![
        d("sim.c", Phase::Simulation, &[Gravity], &[], &[]),
        d(
            "sim.b",
            Phase::Simulation,
            &[Velocity],
            &[Position],
            &["sim.z"],
        ),
        d("sim.z", Phase::Simulation, &[], &[Velocity], &[]),
        d("in.a", Phase::Input, &[Inputs], &[Entities], &[]),
        d("sim.a", Phase::Simulation, &[Gravity], &[], &[]),
        d("pres.x", Phase::Presentation, &[Position], &[], &["sim.b"]),
    ];
    let expected = ["in.a", "sim.a", "sim.c", "sim.z", "sim.b", "pres.x"];
    let order = build_order(&decls).unwrap();
    assert_eq!(ids(&decls, &order), expected);
    // Declaration order must not matter.
    let mut rev = decls.clone();
    rev.reverse();
    assert_eq!(ids(&rev, &build_order(&rev).unwrap()), expected);
    let mut rot = decls.clone();
    rot.rotate_left(2);
    assert_eq!(ids(&rot, &build_order(&rot).unwrap()), expected);

    // Conflict without an ordering path is rejected (no silent id ordering).
    let conflict = vec![
        d("p.a", Phase::Physics, &[], &[Position], &[]),
        d("p.b", Phase::Physics, &[Position], &[], &[]),
    ];
    assert_eq!(
        build_order(&conflict),
        Err(ScheduleError::UnorderedConflict {
            a: "p.a".into(),
            b: "p.b".into()
        })
    );
    // A transitive path is enough.
    let transitive = vec![
        d("p.a", Phase::Physics, &[], &[Position], &[]),
        d("p.m", Phase::Physics, &[], &[], &["p.a"]),
        d("p.b", Phase::Physics, &[Position], &[], &["p.m"]),
    ];
    assert!(build_order(&transitive).is_ok());

    // Presentation cannot declare writes.
    let pres = vec![d("pres", Phase::Presentation, &[], &[Position], &[])];
    assert_eq!(
        build_order(&pres),
        Err(ScheduleError::PresentationWrites("pres".into()))
    );
    // Presentation body cannot be scheduled in an authoritative phase, and
    // vice versa (type-level separation checked at initialize).
    let mut systems = core_systems();
    systems[5].decl.phase = Phase::Snapshot;
    let m = manifest();
    let inst = instance(&m);
    assert!(matches!(
        World::initialize(m, inst, systems),
        Err(InitError::Schedule(ScheduleError::PhaseKindMismatch(_)))
    ));

    // The core world schedules in the same order every time.
    let core = [
        "core.input.apply_commands",
        "core.presim.jitter",
        "core.sim.gravity",
        "core.physics.integrate",
        "core.post.confine",
        "core.present.extract",
    ];
    assert_eq!(world().system_order(), core);
    let mut shuffled = core_systems();
    shuffled.reverse();
    assert_eq!(world_with(shuffled).system_order(), core);
}

#[test]
fn k04_entity_iteration_is_canonical() {
    let mut w = world();
    let mut out = Outbox::default();
    let at = |i: i32| spawn(Vec3::from_raw(i * ONE, 0, 0), Vec3::ZERO);
    // Players and sequences submitted out of order.
    let inputs = vec![
        input(1, PLAYER_B, 1, at(4)),
        input(1, PLAYER_A, 1, at(2)),
        input(1, PLAYER_B, 0, at(3)),
        input(1, PLAYER_A, 0, at(1)),
    ];
    w.execute_tick(inputs, &mut out).unwrap();
    let xs: Vec<i32> = w
        .state()
        .entities()
        .map(|(_, b)| b.position.x.to_int_floor())
        .collect();
    assert_eq!(
        xs,
        [1, 2, 3, 4],
        "inputs applied in (tick, player, seq) order"
    );

    let e = |index, generation| EntityId { index, generation };
    w.execute_tick(
        vec![
            input(2, PLAYER_A, 0, Command::Despawn(e(2, 0))),
            input(2, PLAYER_A, 1, Command::Despawn(e(0, 0))),
        ],
        &mut out,
    )
    .unwrap();
    w.execute_tick(
        vec![input(3, PLAYER_A, 0, at(9)), input(3, PLAYER_A, 1, at(8))],
        &mut out,
    )
    .unwrap();
    // Lowest free index reused first, with bumped generation.
    assert_eq!(w.state().entity_ids(), [e(0, 1), e(1, 0), e(2, 1), e(3, 0)]);
    let ids = w.state().entity_ids();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
}

#[test]
fn k05_dependency_cycle_rejected() {
    let cyc = vec![
        d("s.a", Phase::Simulation, &[], &[], &["s.c"]),
        d("s.b", Phase::Simulation, &[], &[], &["s.a"]),
        d("s.c", Phase::Simulation, &[], &[], &["s.b"]),
        d("s.d", Phase::Simulation, &[], &[], &[]),
    ];
    assert_eq!(
        build_order(&cyc),
        Err(ScheduleError::Cycle(vec![
            "s.a".into(),
            "s.b".into(),
            "s.c".into()
        ]))
    );
    let selfdep = vec![d("s.a", Phase::Simulation, &[], &[], &["s.a"])];
    assert!(matches!(
        build_order(&selfdep),
        Err(ScheduleError::Cycle(_))
    ));
    let unknown = vec![d("s.a", Phase::Simulation, &[], &[], &["nope"])];
    assert!(matches!(
        build_order(&unknown),
        Err(ScheduleError::UnknownDependency { .. })
    ));
    let later = vec![
        d("s.a", Phase::Simulation, &[], &[], &["p.a"]),
        d("p.a", Phase::Physics, &[], &[], &[]),
    ];
    assert!(matches!(
        build_order(&later),
        Err(ScheduleError::DependencyOnLaterPhase { .. })
    ));
    let dup = vec![
        d("s.a", Phase::Simulation, &[], &[], &[]),
        d("s.a", Phase::Physics, &[], &[], &[]),
    ];
    assert_eq!(
        build_order(&dup),
        Err(ScheduleError::DuplicateId("s.a".into()))
    );
}

#[test]
fn k06_stale_entity_id_rejected() {
    let mut w = world();
    let mut out = Outbox::default();
    run_to(&mut w, 2500, &mut out); // entity (0,0) despawned at 2500
    let stale = EntityId {
        index: 0,
        generation: 0,
    };
    assert_eq!(w.state().body(stale), Err(EntityError::Stale(stale)));
    let before = w.state_hash();
    let err = w
        .execute_tick(
            vec![input(
                2501,
                PLAYER_A,
                0,
                Command::SetVelocity(stale, Vec3::ZERO),
            )],
            &mut out,
        )
        .unwrap_err();
    assert_eq!(err, TickError::Entity(EntityError::Stale(stale)));
    assert_eq!(w.state_hash(), before);
    // After reuse the old handle is still stale.
    run_to(&mut w, 2600, &mut out);
    let fresh = EntityId {
        index: 0,
        generation: 1,
    };
    assert!(w.state().body(fresh).is_ok());
    assert_eq!(w.state().body(stale), Err(EntityError::Stale(stale)));
    let err = w
        .execute_tick(
            vec![input(2601, PLAYER_A, 0, Command::Despawn(stale))],
            &mut out,
        )
        .unwrap_err();
    assert_eq!(err, TickError::Entity(EntityError::Stale(stale)));
    // Out-of-range index is stale too.
    let ghost = EntityId {
        index: 99,
        generation: 0,
    };
    assert_eq!(w.state().body(ghost), Err(EntityError::Stale(ghost)));
}

fn teleport_out(ctx: &mut TickCtx) -> Result<(), TickError> {
    if ctx.state.tick() == 3 {
        if let Some(id) = ctx.state.entity_ids().first().copied() {
            ctx.state.body_mut(id)?.position.x = Fixed::from_raw(i32::MAX);
        }
    }
    Ok(())
}

fn with_teleport() -> World {
    let mut s = core_systems();
    s.push(System {
        decl: SystemDecl {
            id: "test.post.teleport".into(),
            phase: Phase::PostSimulation,
            reads: vec![Access::Entities],
            writes: vec![Access::Position],
            deps: vec!["core.post.confine".into()],
        },
        run: SystemFn::Authoritative(teleport_out),
    });
    world_with(s)
}

fn emit(tick: u64, payload: u64) -> InputRecord {
    input(
        tick,
        PLAYER_A,
        99,
        Command::Emit {
            class: EffectClass::Network,
            payload,
        },
    )
}

#[test]
fn k07_failed_tick_leaves_committed_state_unchanged() {
    // Case 1: world-law violation (with an effect staged in the same tick).
    let mut w = with_teleport();
    let mut sink = RecordingSink::default();
    run_to(&mut w, 2, &mut sink);
    let (hash, snap, state) = (w.state_hash(), w.snapshot(), w.state().clone());
    let err = w.execute_tick(vec![emit(3, 1)], &mut sink).unwrap_err();
    assert!(matches!(
        err,
        TickError::LawViolation {
            law: "position_within_bounds",
            ..
        }
    ));
    assert_eq!(
        (w.state_hash(), w.snapshot(), w.state()),
        (hash, snap.clone(), &state)
    );
    assert!(sink.calls.is_empty());

    // Case 2: entity budget overflow (17 spawns > max_entities 16).
    let mut w = world();
    let (hash, snap) = (w.state_hash(), w.snapshot());
    let mut inputs: Vec<_> = (0..17)
        .map(|i| input(1, PLAYER_A, i, spawn(Vec3::ZERO, Vec3::ZERO)))
        .collect();
    inputs.push(emit(1, 2));
    assert_eq!(
        w.execute_tick(inputs, &mut sink),
        Err(TickError::EntityBudget)
    );
    assert_eq!((w.state_hash(), w.snapshot()), (hash, snap));

    // Case 3: staged-effect budget overflow (9 > 8).
    let inputs: Vec<_> = (0..9)
        .map(|i| {
            input(
                1,
                PLAYER_B,
                i,
                Command::Emit {
                    class: EffectClass::Network,
                    payload: i as u64,
                },
            )
        })
        .collect();
    assert_eq!(
        w.execute_tick(inputs, &mut sink),
        Err(TickError::EffectBudget)
    );

    // Case 4: fuel exhaustion (1001 inputs > 1000 fuel). One spawn, then
    // velocity updates, so the slot table (max_entities) is never exceeded.
    let first = EntityId {
        index: 0,
        generation: 0,
    };
    let inputs: Vec<_> = (0..1001)
        .map(|i| match i {
            0 => input(1, PLAYER_A, i, spawn(Vec3::ZERO, Vec3::ZERO)),
            _ => input(1, PLAYER_A, i, Command::SetVelocity(first, Vec3::ZERO)),
        })
        .collect();
    assert_eq!(
        w.execute_tick(inputs, &mut sink),
        Err(TickError::FuelExhausted)
    );

    // Case 5: invalid inputs (late tick, duplicate sequence, speed limit).
    assert!(matches!(
        w.execute_tick(vec![emit(0, 0)], &mut sink),
        Err(TickError::Input(InputError::WrongTick {
            expected: 1,
            got: 0
        }))
    ));
    assert!(matches!(
        w.execute_tick(vec![emit(1, 0), emit(1, 1)], &mut sink),
        Err(TickError::Input(InputError::Duplicate { .. }))
    ));
    let fast = Vec3::from_raw(5 * ONE, 0, 0);
    assert_eq!(
        w.execute_tick(
            vec![input(1, PLAYER_A, 0, spawn(Vec3::ZERO, fast))],
            &mut sink
        ),
        Err(TickError::Input(InputError::SpeedLimit))
    );

    assert_eq!(w.tick(), 0);
    assert_eq!(w.state_hash(), hash);
    assert!(sink.calls.is_empty(), "no effect from a failed tick");
    // The world still works after failures.
    w.execute_tick(script(1), &mut sink).unwrap();
    assert_eq!(w.tick(), 1);
}

#[test]
fn k08_replay_from_snapshot_same_final_hash() {
    let mut uninterrupted = world();
    run_to(&mut uninterrupted, 10_000, &mut Outbox::default());

    let mut a = world();
    run_to(&mut a, 5_000, &mut Outbox::default());
    let snap = a.snapshot();
    let snap_id = a.state_hash();

    // Fresh world restored from the tick-5000 snapshot.
    let mut b = world();
    assert_eq!(b.restore(&snap), Ok(snap_id));
    assert_eq!(b.tick(), 5_000);
    run_to(&mut b, 10_000, &mut Outbox::default());
    assert_eq!(b.state_hash(), uninterrupted.state_hash());

    // Rewind the same world after running past the snapshot.
    run_to(&mut a, 7_000, &mut Outbox::default());
    a.restore(&snap).unwrap();
    run_to(&mut a, 10_000, &mut Outbox::default());
    assert_eq!(a.state_hash(), uninterrupted.state_hash());
    assert_eq!(a.snapshot(), uninterrupted.snapshot());
}

#[test]
fn k09_random_state_restores_exactly() {
    let mut w = world();
    let mut out = Outbox::default();
    run_to(&mut w, 100, &mut out);
    let snap = w.snapshot();
    let seq_a: Vec<u64> = (0..50)
        .map(|_| {
            let next = w.tick() + 1;
            run_to(&mut w, next, &mut out);
            w.state().rng_state()
        })
        .collect();
    w.restore(&snap).unwrap();
    assert_eq!(w.tick(), 100);
    let seq_b: Vec<u64> = (0..50)
        .map(|_| {
            let next = w.tick() + 1;
            run_to(&mut w, next, &mut out);
            w.state().rng_state()
        })
        .collect();
    assert_eq!(seq_a, seq_b);
    // The RNG actually advanced (3 live entities -> 3 draws per tick).
    assert_ne!(seq_a[0], seq_a[1]);
    // RNG state is covered by the hash: same world, different seed differs.
    let mut m = manifest();
    m.rng_seed ^= 1;
    let inst = instance(&manifest());
    let other = World::initialize(m, inst, core_systems()).unwrap();
    assert_ne!(other.state_hash(), world().state_hash());
}

#[test]
fn k10_presentation_does_not_affect_hash() {
    let mut with = world();
    let no_present: Vec<System> = core_systems()
        .into_iter()
        .filter(|s| s.decl.phase != Phase::Presentation)
        .collect();
    let mut without = world_with(no_present);
    let mut out = Outbox::default();
    for t in 1..=200 {
        with.execute_tick(script(t), &mut out).unwrap();
        without.execute_tick(script(t), &mut out).unwrap();
        let before = with.state_hash();
        let live = with.state().live_count();
        let frame = with.build_frame().unwrap();
        assert_eq!(frame.items().len(), live);
        with.confirm_frame_consumed().unwrap();
        assert_eq!(with.state_hash(), before);
        assert_eq!(with.state_hash(), without.state_hash());
    }
    assert!(without.build_frame().unwrap().items().is_empty());
}
