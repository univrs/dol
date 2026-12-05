//! RFC 0.2.2 §21.2 transaction tests, one per item.

mod common;

use common::*;
use world_kernel::*;

fn emit(tick: u64, seq: u32, payload: u64) -> InputRecord {
    input(
        tick,
        PLAYER_A,
        seq,
        Command::Emit {
            class: EffectClass::Network,
            payload,
        },
    )
}

#[test]
fn t01_staged_network_effect_not_published_before_commit() {
    let mut w = world();
    let mut sink = RecordingSink::default();
    let report = w
        .execute_tick(vec![emit(1, 0, 10), emit(1, 1, 11)], &mut sink)
        .unwrap();
    assert_eq!(report.published, 2);
    assert_eq!(sink.calls.len(), 2);
    for (seq, (commit, effect)) in sink.calls.iter().enumerate() {
        // Every publish carries proof that the tick was already committed:
        // the commit record names the committed tick and its final hash.
        assert_eq!(*commit, report.commit);
        assert_eq!(commit.tick, 1);
        assert_eq!(commit.hash, w.state_hash());
        assert_eq!(effect.class, EffectClass::Network);
        assert_eq!(
            effect.id,
            EffectId {
                instance: w.instance_id(),
                branch: w.branch_id(),
                tick: 1,
                sequence: seq as u32,
            }
        );
    }
    assert_eq!(sink.calls[0].1.payload, 10);
    assert_eq!(sink.calls[1].1.payload, 11);
}

fn fail_after_staging(ctx: &mut TickCtx) -> Result<(), TickError> {
    if ctx.state.tick() == 2 {
        // Emit, then fail later in the same tick.
        ctx.stage_effect(EffectClass::Storage, 42)?;
        return Err(TickError::Arith(ArithError::Overflow));
    }
    Ok(())
}

#[test]
fn t02_failed_tick_discards_staged_effects() {
    let mut s = world_kernel::systems::core_systems();
    s.push(System {
        decl: SystemDecl {
            id: "test.sim.fail".into(),
            phase: Phase::Snapshot,
            reads: vec![],
            writes: vec![Access::Effects],
            deps: vec![],
        },
        run: SystemFn::Authoritative(fail_after_staging),
    });
    let mut w = world_with(s);
    let mut sink = RecordingSink::default();
    w.execute_tick(vec![emit(1, 0, 1)], &mut sink).unwrap();
    assert_eq!(sink.calls.len(), 1);
    let err = w.execute_tick(vec![emit(2, 0, 2)], &mut sink);
    assert_eq!(err, Err(TickError::Arith(ArithError::Overflow)));
    assert_eq!(
        sink.calls.len(),
        1,
        "staged effects of the failed tick were discarded"
    );
    assert_eq!(w.tick(), 1);
}

#[test]
fn t03_repeated_effect_delivery_is_idempotent() {
    let mut w = world();
    let mut rec = RecordingSink::default();
    w.execute_tick(vec![emit(1, 0, 5)], &mut rec).unwrap();
    let (commit, effect) = rec.calls[0];
    let mut outbox = Outbox::default();
    for _ in 0..3 {
        outbox.publish(&commit, &effect).unwrap();
    }
    assert_eq!(outbox.delivered.len(), 1);
    assert_eq!(outbox.duplicates, 2);
    assert_eq!(outbox.delivered[&effect.id], effect);
}

#[test]
fn t04_host_failure_after_commit_keeps_state() {
    let mut w = world();
    let mut sink = RecordingSink {
        fail: true,
        ..Default::default()
    };
    let report = w.execute_tick(vec![emit(1, 0, 1)], &mut sink).unwrap();
    assert_eq!(report.publish_failures, 1);
    assert_eq!(report.published, 0);
    assert_eq!(w.tick(), 1);
    assert_eq!(w.state_hash(), report.commit.hash);
    assert!(
        w.failures().is_empty(),
        "host failure is not a tick failure"
    );
    // Same committed hash as a world whose host succeeded.
    let mut ok = world();
    ok.execute_tick(vec![emit(1, 0, 1)], &mut Outbox::default())
        .unwrap();
    assert_eq!(ok.state_hash(), w.state_hash());
}

#[test]
fn t05_recovery_records_execution_epoch() {
    let mut w = world();
    let mut out = Outbox::default();
    assert_eq!(w.epoch(), 0);
    run_to(&mut w, 3, &mut out);
    assert_eq!(w.epoch(), 0);
    let snap = w.snapshot();
    let err = w.execute_tick(vec![emit(99, 0, 0)], &mut out).unwrap_err();
    assert_eq!(w.epoch(), 1);
    assert_eq!(
        w.failures(),
        [FailureRecord {
            epoch: 1,
            tick: 4,
            error: err
        }]
    );
    let r = w.execute_tick(script(4), &mut out).unwrap();
    assert_eq!(r.commit.epoch, 1);
    w.restore(&snap).unwrap();
    assert_eq!(w.epoch(), 2, "replay attempt advances the epoch");
    let r = w.execute_tick(script(4), &mut out).unwrap();
    assert_eq!((r.commit.tick, r.commit.epoch), (4, 2));
    // Epoch is execution history, not authoritative state.
    let mut clean = world();
    run_to(&mut clean, 4, &mut out);
    assert_eq!(clean.state_hash(), w.state_hash());
}

#[test]
fn t06_replay_does_not_duplicate_committed_effects() {
    let mut w = world();
    let mut outbox = Outbox::default();
    run_to(&mut w, 2_000, &mut outbox);
    let snap = w.snapshot();
    run_to(&mut w, 4_000, &mut outbox);
    assert_eq!(outbox.delivered.len(), 4); // ticks 1000..=4000
    assert_eq!(outbox.duplicates, 0);
    let delivered = outbox.delivered.clone();

    w.restore(&snap).unwrap();
    run_to(&mut w, 5_000, &mut outbox);
    // Ticks 3000 and 4000 were regenerated with the same ids and suppressed.
    assert_eq!(outbox.duplicates, 2);
    assert_eq!(outbox.delivered.len(), 5);
    for (id, e) in &delivered {
        assert_eq!(outbox.delivered[id], *e);
    }
}
