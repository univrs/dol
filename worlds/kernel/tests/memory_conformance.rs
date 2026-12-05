//! RFC 0.2.2 §21.3 memory tests, one per item (Track A arena model,
//! `SPEC.md` §8).

mod common;

use std::alloc::{GlobalAlloc, Layout, System as SysAlloc};
use std::cell::Cell;

use common::*;
use world_kernel::effects::{CommitRecord, EffectIntent, EffectSink, SinkError};
use world_kernel::kernel::{
    FRAME_HEADER_BYTES, INPUT_RECORD_BYTES, RENDER_ITEM_BYTES, SLOT_RECORD_BYTES,
    STAGED_EFFECT_BYTES, STATE_RECORD_BYTES,
};
use world_kernel::systems::core_systems;
use world_kernel::*;

// ---------------------------------------------------------------------------
// Allocation counter (per thread, so parallel tests do not interfere).

struct Counting;

thread_local! {
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.with(|c| c.set(c.get() + 1));
        SysAlloc.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        SysAlloc.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.with(|c| c.set(c.get() + 1));
        SysAlloc.realloc(p, l, n)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn allocs() -> u64 {
    ALLOCS.with(|c| c.get())
}

/// Sink that never allocates (the reference `Outbox` stores effects).
#[derive(Default)]
struct CountSink(u64);

impl EffectSink for CountSink {
    fn publish(&mut self, _: &CommitRecord, _: &EffectIntent) -> Result<(), SinkError> {
        self.0 += 1;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helpers.

/// Fixed state image: world record + `max_entities` slot records.
fn image(max_entities: u32) -> u32 {
    STATE_RECORD_BYTES as u32 + max_entities * SLOT_RECORD_BYTES
}

fn with_arenas(persistent: u32, simulation: u32, frame: u32) -> WorldManifest {
    let mut m = manifest();
    m.budgets.persistent_arena_bytes = persistent;
    m.budgets.simulation_arena_bytes = simulation;
    m.budgets.frame_arena_bytes = frame;
    m
}

fn init(m: WorldManifest) -> Result<World, InitError> {
    let inst = instance(&m);
    World::initialize(m, inst, core_systems())
}

fn spawns(tick: u64, n: u32) -> Vec<InputRecord> {
    (0..n)
        .map(|i| {
            input(
                tick,
                PLAYER_A,
                i,
                spawn(Vec3::from_raw(i as i32 * ONE, 0, 0), Vec3::ZERO),
            )
        })
        .collect()
}

/// Arbitrary valid RenderPacket parameters (presentation only).
fn packet_params(lights: &[RenderLight]) -> PacketParams<'_> {
    PacketParams {
        frame_id: 1,
        camera_sector: [0; 3],
        view: [1.0; 16],
        projection: [0.5; 16],
        alpha: 0.5,
        entity: EntityStyle {
            mesh: 1,
            material: 2,
            scale: [1.0; 3],
        },
        extra_items: &[],
        lights,
        spatial: None,
    }
}

fn emit(tick: u64, seq: u32) -> InputRecord {
    input(
        tick,
        PLAYER_B,
        seq,
        Command::Emit {
            class: EffectClass::Network,
            payload: seq as u64,
        },
    )
}

fn limit(lifetime: Lifetime) -> impl Fn(&ArenaError) -> bool {
    move |e| matches!(e, ArenaError::ResourceLimit { lifetime: l, .. } if *l == lifetime)
}

// ---------------------------------------------------------------------------
// §21.3 items.

#[test]
fn m01_exact_limit_allocation() {
    // Arena level: the last byte is allocatable; one more is not.
    let mut a = Arena::new(Lifetime::Simulation, 64, 64);
    assert_eq!(a.alloc(60, 4), Ok(64));
    assert_eq!(a.alloc(4, 4), Ok(124));
    assert_eq!(a.cursor(), 64);
    assert_eq!(a.alloc(0, 1), Ok(128)); // zero-size at the end is valid
    assert!(limit(Lifetime::Simulation)(&a.alloc(1, 1).unwrap_err()));

    // Kernel level: a simulation arena sized for exactly 3 inputs.
    let sim = image(16) + 3 * INPUT_RECORD_BYTES;
    let mut w = init(with_arenas(65536, sim, 65536)).unwrap();
    let mut sink = CountSink::default();
    w.execute_tick(spawns(1, 3), &mut sink).unwrap();
    assert_eq!(w.simulation_arena().high_water(), sim);
    assert_eq!(w.simulation_arena().cursor(), 0);
    let err = w.execute_tick(spawns(2, 4), &mut sink).unwrap_err();
    assert!(matches!(err, TickError::ResourceLimit(e) if limit(Lifetime::Simulation)(&e)));

    // Persistent: exactly the state image fits; one byte less does not.
    assert!(init(with_arenas(image(16), 65536, 65536)).is_ok());
    assert!(matches!(
        init(with_arenas(image(16) - 1, 65536, 65536)),
        Err(InitError::Arena(e)) if limit(Lifetime::Persistent)(&e)
    ));

    // Frame: header + exactly 3 items (header 8-aligned, items 4-aligned and
    // contiguous after the 184-byte header; frame base is 65536 + sim).
    let frame = (FRAME_HEADER_BYTES + 3 * RENDER_ITEM_BYTES) as u32;
    let mut w = init(with_arenas(65536, 65536, frame)).unwrap();
    w.execute_tick(spawns(1, 3), &mut sink).unwrap();
    assert_eq!(w.build_frame().unwrap().items().len(), 3);
    assert_eq!(w.frame_arena().cursor(), frame);
    w.confirm_frame_consumed().unwrap();
    w.execute_tick(spawns(2, 1), &mut sink).unwrap();
    assert!(matches!(
        w.build_frame(),
        Err(FrameError::ResourceLimit(e)) if limit(Lifetime::Frame)(&e)
    ));
}

#[test]
fn m02_allocation_overflow() {
    // Failure leaves the cursor and high-water mark untouched.
    let mut a = Arena::new(Lifetime::Frame, 0, 100);
    a.alloc(90, 1).unwrap();
    assert!(a.alloc(11, 1).is_err());
    assert_eq!((a.cursor(), a.high_water()), (90, 90));
    // Integer overflow in size computations is a defined failure.
    assert!(a.alloc(u64::MAX, 1).is_err());
    assert!(a.alloc_array(u64::MAX, 2, 1).is_err());
    assert!(a.alloc_array(1 << 62, 8, 8).is_err());
    assert_eq!(a.cursor(), 90);
    assert_eq!(a.alloc(10, 1), Ok(90));

    let mut sink = CountSink::default();
    // Input buffer overflow fails the tick before any system runs.
    let sim = image(16) + 2 * INPUT_RECORD_BYTES;
    let mut w = init(with_arenas(65536, sim, 65536)).unwrap();
    let (hash, snap) = (w.state_hash(), w.snapshot());
    let err = w.execute_tick(spawns(1, 3), &mut sink).unwrap_err();
    assert!(matches!(err, TickError::ResourceLimit(e) if limit(Lifetime::Simulation)(&e)));
    assert_eq!((w.state_hash(), w.snapshot(), w.tick()), (hash, snap, 0));
    assert_eq!(w.failures().last().unwrap().error, err);

    // Staged-effect overflow: room for 2 inputs and 1 staged effect.
    let sim = image(16) + 2 * INPUT_RECORD_BYTES + STAGED_EFFECT_BYTES as u32;
    let mut w = init(with_arenas(65536, sim, 65536)).unwrap();
    w.execute_tick(vec![emit(1, 0)], &mut sink).unwrap();
    assert_eq!(sink.0, 1);
    let (hash, snap) = (w.state_hash(), w.snapshot());
    let err = w
        .execute_tick(vec![emit(2, 0), emit(2, 1)], &mut sink)
        .unwrap_err();
    assert!(matches!(err, TickError::ResourceLimit(e) if limit(Lifetime::Simulation)(&e)));
    assert_eq!((w.state_hash(), w.snapshot()), (hash, snap));
    assert_eq!(sink.0, 1, "nothing published from the failed tick");
}

#[test]
fn m03_alignment_overflow() {
    // Alignment padding is charged on the absolute logical address.
    let mut a = Arena::new(Lifetime::Simulation, 5, 32);
    assert_eq!(a.alloc(1, 8), Ok(8));
    assert_eq!(a.cursor(), 4);
    assert_eq!(a.alloc(1, 16), Ok(16));
    // Padding alone can exhaust the arena.
    assert!(a.alloc(0, 64).is_err());
    assert_eq!(a.cursor(), 12);
    // Invalid alignments are rejected, never rounded.
    for bad in [0, 3, 12, MAX_ALIGN_PLUS] {
        assert!(matches!(
            a.alloc(1, bad),
            Err(ArenaError::InvalidAlignment { .. })
        ));
    }

    // Pointer wraparound at the top of a full 4 GiB budget: the frame arena
    // is the last 16 bytes below 2^32.
    let mut m = manifest();
    m.budgets.initial_wasm_pages = 65536;
    m.budgets.persistent_arena_bytes = u32::MAX - 31;
    m.budgets.simulation_arena_bytes = 16;
    m.budgets.frame_arena_bytes = 16;
    let layout = ArenaLayout::from_manifest(&m).unwrap();
    let mut top = layout.frame;
    assert_eq!((top.base(), top.end()), (0xFFFF_FFF0, 1 << 32));
    assert_eq!(top.alloc(1, 1), Ok(0xFFFF_FFF0));
    // Aligning 0xFFFF_FFF1 up to 16 would wrap a 32-bit pointer to 0.
    assert!(limit(Lifetime::Frame)(&top.alloc(1, 16).unwrap_err()));
    assert!(top.alloc(u32::MAX as u64, 1).is_err());
    assert_eq!(top.alloc(15, 1), Ok(0xFFFF_FFF1));
    // Even a zero-size request may not return the unrepresentable 2^32.
    assert!(top.alloc(0, 1).is_err());
    assert_eq!(top.cursor(), 16);
}

const MAX_ALIGN_PLUS: u32 = world_kernel::arena::MAX_ALIGN * 2;

#[test]
fn m04_null_allocation_handling() {
    // Address 0 is a valid persistent address, not a null sentinel: the world
    // record lives there. Failure is signalled out of band.
    let w = world();
    assert_eq!(w.persistent_arena().base(), 0);
    assert_eq!(w.slot_address(0), Some(STATE_RECORD_BYTES as u32));
    assert_eq!(w.slot_address(16), None);

    // A failed allocation yields no address and no state change.
    let mut empty = Arena::new(Lifetime::Frame, 4096, 0);
    assert_eq!(empty.alloc(0, 1), Ok(4096));
    let before = empty;
    assert!(matches!(
        empty.alloc(1, 1),
        Err(ArenaError::ResourceLimit {
            lifetime: Lifetime::Frame,
            requested: 1
        })
    ));
    assert_eq!(empty, before);

    // A failed allocation inside a tick fails the transaction safely and the
    // world keeps working from the last committed state.
    let sim = image(16) + INPUT_RECORD_BYTES;
    let mut w = init(with_arenas(65536, sim, 65536)).unwrap();
    let mut sink = CountSink::default();
    w.execute_tick(spawns(1, 1), &mut sink).unwrap();
    let state = w.state().clone();
    for _ in 0..3 {
        assert!(w.execute_tick(spawns(2, 2), &mut sink).is_err());
        assert_eq!(w.state(), &state);
    }
    assert_eq!(w.failures().len(), 3);
    w.execute_tick(spawns(2, 1), &mut sink).unwrap();
    assert_eq!(w.state().live_count(), 2);

    // A frame arena that cannot hold the header is rejected at init.
    assert!(matches!(
        init(with_arenas(65536, 65536, FRAME_HEADER_BYTES as u32 - 1)),
        Err(InitError::Arena(e)) if limit(Lifetime::Frame)(&e)
    ));
}

#[test]
fn m05_frame_arena_reset_isolation() {
    let mut w = world();
    let mut sink = CountSink::default();
    run_to(&mut w, 3, &mut sink);
    let (p, s) = (*w.persistent_arena(), *w.simulation_arena());
    let hash = w.state_hash();

    let items: Vec<_> = w.build_frame().unwrap().items().to_vec();
    assert_eq!(items.len(), 3);
    let used = (FRAME_HEADER_BYTES + 3 * RENDER_ITEM_BYTES) as u32;
    assert_eq!(w.frame_arena().cursor(), used);
    // No second frame until the host confirms; the pending frame is intact.
    assert_eq!(w.build_frame().unwrap_err(), FrameError::NotConsumed);
    assert_eq!(w.frame_arena().cursor(), used);
    // Ticks proceed while a frame is pending and never touch the frame arena.
    run_to(&mut w, 4, &mut sink);
    assert_eq!(w.frame_arena().cursor(), used);
    // Frame operations never touch the other arenas or the hash.
    assert_eq!(
        (*w.persistent_arena(), w.simulation_arena().cursor()),
        (p, 0)
    );
    assert_eq!(w.simulation_arena().capacity(), s.capacity());
    w.confirm_frame_consumed().unwrap();
    assert_eq!(w.frame_arena().cursor(), 0);
    assert_eq!(w.frame_arena().high_water(), used);
    assert_eq!(w.confirm_frame_consumed(), Err(FrameError::NoFrame));
    // Frame arena reuse: the next frame starts at the same base.
    assert_eq!(w.build_frame().unwrap().items().len(), 3);
    assert_eq!(w.frame_arena().cursor(), used);
    w.confirm_frame_consumed().unwrap();
    let mut replay = world();
    run_to(&mut replay, 4, &mut sink);
    assert_eq!(w.state_hash(), replay.state_hash());
    assert_ne!(hash, w.state_hash());

    // max_render_items overflow: the partial frame is discarded, the frame
    // arena is reset, and nothing is pending.
    let mut m = manifest();
    m.budgets.max_render_items = 2;
    let mut w = init(m).unwrap();
    w.execute_tick(spawns(1, 3), &mut sink).unwrap();
    let hash = w.state_hash();
    assert_eq!(w.build_frame().unwrap_err(), FrameError::RenderItemLimit);
    assert_eq!(w.frame_arena().cursor(), 0);
    assert_eq!(w.confirm_frame_consumed(), Err(FrameError::NoFrame));
    assert_eq!(w.state_hash(), hash);
}

fn fail_on_tick_3(ctx: &mut TickCtx) -> Result<(), TickError> {
    if ctx.state.tick() == 3 && ctx.inputs().len() == 2 {
        ctx.stage_effect(EffectClass::Storage, 1)?;
        return Err(TickError::Arith(ArithError::Overflow));
    }
    Ok(())
}

#[test]
fn m06_simulation_arena_rollback() {
    let mut systems = core_systems();
    systems.push(System {
        decl: SystemDecl {
            id: "test.post.fail".into(),
            phase: Phase::PostSimulation,
            reads: vec![],
            writes: vec![Access::Effects],
            deps: vec![],
        },
        run: SystemFn::Authoritative(fail_on_tick_3),
    });
    let mut w = world_with(systems);
    let mut sink = CountSink::default();
    run_to(&mut w, 2, &mut sink);
    // Commit resets the simulation arena.
    assert_eq!(w.simulation_arena().cursor(), 0);
    let committed_hw = w.simulation_arena().high_water();
    assert!(committed_hw >= image(16) + 3 * INPUT_RECORD_BYTES);
    let (hash, snap) = (w.state_hash(), w.snapshot());

    // Rollback after staging an effect and two inputs: same reset.
    let err = w
        .execute_tick(vec![emit(3, 0), emit(3, 1)], &mut sink)
        .unwrap_err();
    assert_eq!(err, TickError::Arith(ArithError::Overflow));
    assert_eq!(w.simulation_arena().cursor(), 0);
    assert_eq!(
        w.simulation_arena().high_water(),
        committed_hw.max(image(16) + 2 * INPUT_RECORD_BYTES + 3 * STAGED_EFFECT_BYTES as u32)
    );
    assert_eq!((w.state_hash(), w.snapshot()), (hash, snap));
    assert_eq!(sink.0, 0);
    // The next tick starts from an empty simulation arena again.
    let r = w.execute_tick(vec![], &mut sink).unwrap();
    assert_eq!(r.commit.tick, 3);
    assert_eq!(w.simulation_arena().cursor(), 0);
}

#[test]
fn m07_persistent_state_stability() {
    let mut w = world();
    let p0 = *w.persistent_arena();
    let addrs: Vec<_> = (0..16).map(|i| w.slot_address(i)).collect();
    assert_eq!(p0.cursor(), image(16));
    assert_eq!(addrs[1].unwrap() - addrs[0].unwrap(), SLOT_RECORD_BYTES);
    let check = |w: &World| {
        assert_eq!(*w.persistent_arena(), p0);
        assert_eq!(
            (0..16).map(|i| w.slot_address(i)).collect::<Vec<_>>(),
            addrs
        );
    };
    let mut sink = CountSink::default();
    run_to(&mut w, 3000, &mut sink); // spawns, despawn at 2500, slot reuse
    check(&w);
    let snap = w.snapshot();
    assert!(w.execute_tick(spawns(3001, 17), &mut sink).is_err());
    check(&w);
    run_to(&mut w, 3100, &mut sink);
    w.restore(&snap).unwrap();
    check(&w);
    let mut fresh = world();
    fresh.restore(&snap).unwrap();
    check(&fresh);
    assert_eq!(fresh.state_hash(), w.state_hash());
}

/// Per-tick churn for the long run: spawn, despawn, set velocity, emit, and
/// one deliberately rejected input every 997 ticks (rollback path).
fn churn(w: &World, t: u64) -> Vec<InputRecord> {
    let mut v = Vec::new();
    let live = w.state().live_count();
    let first = w.state().entities().next().map(|(id, _)| id);
    if t.is_multiple_of(5) && live < 16 {
        let x = (t % 200) as i32 - 100;
        v.push(input(
            t,
            PLAYER_A,
            0,
            spawn(Vec3::from_raw(x * ONE, 0, 0), Vec3::from_raw(ONE, ONE, 0)),
        ));
    }
    if let Some(id) = first {
        if t.is_multiple_of(11) {
            v.push(input(t, PLAYER_A, 1, Command::Despawn(id)));
        } else if t.is_multiple_of(13) {
            v.push(input(
                t,
                PLAYER_A,
                1,
                Command::SetVelocity(id, Vec3::from_raw(0, 2 * ONE, 0)),
            ));
        }
    }
    if t.is_multiple_of(60) {
        v.push(emit(t, 0));
    }
    if t.is_multiple_of(997) {
        v.push(input(
            t + 1,
            PLAYER_B,
            9,
            Command::Despawn(EntityId {
                index: 0,
                generation: 0,
            }),
        ));
    }
    v
}

/// One hour at 60 Hz: 216,000 ticks, one frame per tick.
#[test]
fn m08_one_hour_memory_stability() {
    const TICKS: u64 = 216_000;
    let started = std::time::Instant::now();
    let mut w = world();
    let mut sink = CountSink::default();
    let p0 = *w.persistent_arena();
    let caps = w.hot_path_capacities();
    let mut failed = 0u64;
    let mut max_live = 0;
    while w.tick() < TICKS {
        let t = w.tick() + 1;
        let inputs = churn(&w, t);
        if w.execute_tick(inputs, &mut sink).is_err() {
            failed += 1;
            // Retry the same tick without the rejected record.
            let retry: Vec<_> = churn(&w, t).into_iter().filter(|r| r.tick == t).collect();
            w.execute_tick(retry, &mut sink).unwrap();
        }
        assert_eq!(w.simulation_arena().cursor(), 0);
        w.build_frame().unwrap();
        assert!(w.frame_arena().cursor() <= w.frame_arena().capacity());
        w.confirm_frame_consumed().unwrap();
        assert_eq!(w.frame_arena().cursor(), 0);
        max_live = max_live.max(w.state().live_count());
    }
    // Every lifetime ends where it started; high-water marks within budget.
    assert_eq!(*w.persistent_arena(), p0);
    for a in [w.persistent_arena(), w.simulation_arena(), w.frame_arena()] {
        assert!(a.high_water() <= a.capacity(), "{a:?}");
    }
    assert_eq!(w.simulation_arena().cursor(), 0);
    assert_eq!(w.frame_arena().cursor(), 0);
    assert_eq!(w.hot_path_capacities(), caps);
    assert_eq!(failed, TICKS / 997);
    assert_eq!(sink.0, TICKS / 60);
    assert_eq!(max_live, 16);
    eprintln!("m08: {TICKS} ticks + frames in {:?}", started.elapsed());
}

#[test]
fn m09_no_hidden_hot_path_allocation() {
    let mut w = world();
    let caps = w.hot_path_capacities();
    assert_eq!(caps.committed_slots, caps.candidate_slots);
    assert!(caps.committed_slots >= 16 && caps.staged_effects >= 8 && caps.frame_items >= 64);
    assert_eq!(caps.previous_slots, caps.committed_slots);
    // Largest packet: 184 + 64 items + 4 lights, plus 7 alignment bytes.
    assert!(caps.frame_packet_bytes >= 184 + 48 * 64 + 32 * 4 + 7);
    let lights = [world_kernel::RenderLight {
        kind: world_kernel::render::LIGHT_POINT,
        color_rgba8: 0xFFFF_FFFF,
        vector: [1.0, 2.0, 3.0],
        intensity: 1.0,
        range: 10.0,
    }; 4];
    let mut sink = CountSink::default();

    // Fill every buffer to its manifest maximum: 16 entities, 8 effects,
    // 16 frame items.
    let mut inputs = spawns(1, 16);
    inputs.extend((0..8).map(|i| emit(1, i)));
    let (before, r) = (allocs(), w.execute_tick(inputs, &mut sink));
    let after = allocs();
    r.unwrap();
    assert_eq!(after - before, 0, "allocations inside a committed tick");
    assert_eq!(sink.0, 8);

    for t in 2..=500u64 {
        let inputs = if t.is_multiple_of(50) {
            (0..8).map(|i| emit(t, i)).collect()
        } else {
            Vec::new()
        };
        let before = allocs();
        w.execute_tick(inputs, &mut sink).unwrap();
        // Alternate plain frames and full RenderPackets (max lights).
        let f = if t.is_multiple_of(2) {
            w.build_frame().unwrap().items().len()
        } else {
            w.build_render_packet(&packet_params(&lights))
                .unwrap()
                .items()
                .len()
        };
        w.confirm_frame_consumed().unwrap();
        assert_eq!(allocs() - before, 0, "allocations in tick/frame {t}");
        assert_eq!(f, 16);
    }
    // Budget failures (one spawn past max_entities, 9 effects) do not grow
    // any buffer.
    assert_eq!(
        w.execute_tick(spawns(501, 1), &mut sink),
        Err(TickError::EntityBudget)
    );
    let nine = (0..9).map(|i| emit(501, i)).collect();
    assert_eq!(
        w.execute_tick(nine, &mut sink),
        Err(TickError::EffectBudget)
    );
    // Restore reuses the committed buffer.
    let snap = w.snapshot();
    w.restore(&snap).unwrap();
    run_to(&mut w, 600, &mut sink);
    assert_eq!(w.hot_path_capacities(), caps);
}

#[test]
fn m10_manifest_budget_enforcement() {
    // Arena capacities must fit the declared linear memory (manifest check).
    let m = with_arenas(6 * 65536, 6 * 65536, 4 * 65536 + 1);
    assert!(matches!(
        init(m.clone()),
        Err(InitError::Manifest(ManifestError::ArenasExceedMemory))
    ));
    assert_eq!(
        ArenaLayout::from_manifest(&m),
        Err(ManifestError::ArenasExceedMemory)
    );
    // The derived layout: contiguous, ordered, non-overlapping, in memory.
    let l = ArenaLayout::from_manifest(&manifest()).unwrap();
    assert_eq!(
        [l.persistent.base(), l.simulation.base(), l.frame.base()],
        [0, 65536, 131072]
    );
    assert!(l.frame.end() <= 16 * 65536);
    assert_eq!(l.persistent.lifetime(), Lifetime::Persistent);
    assert_eq!(l.simulation.lifetime(), Lifetime::Simulation);
    assert_eq!(l.frame.lifetime(), Lifetime::Frame);

    // Explicit placements: overlap and out-of-memory are rejected.
    let p = Arena::new(Lifetime::Persistent, 0, 100);
    let s = Arena::new(Lifetime::Simulation, 99, 10);
    let f = Arena::new(Lifetime::Frame, 200, 10);
    assert_eq!(
        ArenaLayout::new(p, s, f, 1),
        Err(LayoutError::Overlap(
            Lifetime::Persistent,
            Lifetime::Simulation
        ))
    );
    let s = Arena::new(Lifetime::Simulation, 100, 10);
    assert!(ArenaLayout::new(p, s, f, 1).is_ok());
    let f = Arena::new(Lifetime::Frame, 105, 10);
    assert_eq!(
        ArenaLayout::new(p, s, f, 1),
        Err(LayoutError::Overlap(Lifetime::Simulation, Lifetime::Frame))
    );
    let f = Arena::new(Lifetime::Frame, 65530, 7);
    assert_eq!(
        ArenaLayout::new(p, s, f, 1),
        Err(LayoutError::ExceedsMemory(Lifetime::Frame))
    );

    // Each arena must hold its fixed charge for the declared maxima.
    let mut m = manifest();
    m.budgets.max_entities = 2000; // 72,032-byte state image > 65,536
    assert!(matches!(
        init(m.clone()),
        Err(InitError::Arena(e)) if limit(Lifetime::Persistent)(&e)
    ));
    m.budgets.persistent_arena_bytes = 2 * 65536;
    m.budgets.simulation_arena_bytes = 65536;
    m.budgets.frame_arena_bytes = 65536;
    assert!(matches!(
        init(m),
        Err(InitError::Arena(e)) if limit(Lifetime::Simulation)(&e)
    ));

    // Per-tick maxima are enforced inside the tick.
    let mut w = world();
    let mut sink = CountSink::default();
    assert_eq!(
        w.execute_tick(spawns(1, 17), &mut sink),
        Err(TickError::EntityBudget)
    );
    let nine = (0..9).map(|i| emit(1, i)).collect();
    assert_eq!(
        w.execute_tick(nine, &mut sink),
        Err(TickError::EffectBudget)
    );
    assert_eq!(w.tick(), 0);
}
