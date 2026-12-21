//! The generic guest behind the `world.core.v1` exports: [`Content`] is
//! what a world Spirit writes; [`Runtime`] is everything else (the §3.5
//! loop, input polling, logging, replay, snapshot/restore, packet submit,
//! inspector). Capability failures follow RFC 0003 §11.2: without render
//! the world keeps ticking, without input nothing moves, without time the
//! host drives `tick()`.

use world_kernel::snapshot::RestoreError;
use world_kernel::{EntityId, InputRecord, Outbox, PacketParams, TickError, World, WorldPosA};

use crate::host::{Gpu, Imports};
use crate::input::{self, kind, Event, Keys};
use crate::inspect;
use crate::log::{self, InputLog, LogRecord};
use crate::status::*;

/// Fixed timestep in accumulator units (µs × 60): one tick = 1/60 s.
pub const TICK_UNITS: i64 = 1_000_000;
/// Frame-time clamp (§3.5): 250 ms.
pub const MAX_FRAME_US: i64 = 250_000;
/// Initial input buffer: InputSnapshot header + 64 events, in u64 words.
const INPUT_WORDS: usize = (16 + 32 * 64) / 8;
/// Largest scratch buffer a host may request (64 MiB).
pub const MAX_SCRATCH: i32 = 64 << 20;
/// Header word 0 of an output record the guest pre-fills: version 1,
/// flags 0.
const HEADER_V1: u32 = 1;

/// A world Spirit's content: the authoritative world (manifest, systems,
/// log-record → kernel-input mapping) and its presentation (resources,
/// camera, packet). Everything else is the [`Runtime`].
pub trait Content: Sized {
    /// `VCIL` version this Spirit writes ([`log::VERSION_1`],
    /// [`log::VERSION_2`] or [`log::VERSION_3`], which can hold events).
    const LOG_VERSION: u16;

    /// A fresh world at tick 0. Must be identical in every host and in
    /// headless replay.
    fn new_world() -> World;

    /// The record of tick 1, which `init` applies and logs.
    fn genesis() -> LogRecord;

    /// Kernel inputs of one logged record. Pure: headless replay uses it.
    fn inputs(rec: &LogRecord) -> Vec<InputRecord>;

    /// Presentation state, after the genesis tick.
    fn new(world: &World) -> Self;

    /// Live input → the record of tick `tick` (camera-relative commands may
    /// read presentation state here: whatever they read is quantized into
    /// the record, so replay never depends on it).
    fn command(&mut self, world: &World, keys: &Keys, tick: u64) -> LogRecord;

    /// Every input event, after the runtime updated the held keys.
    fn event(&mut self, world: &World, ev: &Event);

    /// Create GPU resources (`init`). An error status disables rendering
    /// for the instance's lifetime; ticking is unaffected.
    fn create_resources(&mut self, gpu: &mut dyn Gpu) -> Result<(), i32>;

    /// Packet parameters of one frame (camera, styles, lights). Presentation
    /// only.
    fn packet(&mut self, world: &World, alpha: f32, aspect: f32, frame_id: u64)
        -> PacketParams<'_>;

    /// Camera position for the InspectorFrame header.
    fn camera(&self) -> WorldPosA {
        WorldPosA::ORIGIN
    }

    /// `set_focus`: follow `entity` (`None` clears). Returns a status.
    fn set_focus(&mut self, world: &World, entity: Option<EntityId>) -> i32 {
        let _ = (world, entity);
        INVALID_ARGUMENT
    }

    /// Focused entity (InspectorFrame `FOCUS` flag).
    fn focus(&self) -> Option<EntityId> {
        None
    }

    /// After a successful `restore`: drop stale presentation references.
    fn restored(&mut self, world: &World) {
        let _ = world;
    }
}

/// The running guest.
pub struct Runtime<C: Content, H: Imports> {
    host: H,
    world: World,
    content: C,
    log: InputLog,
    keys: Keys,
    aspect: f32,
    render: bool,
    render_status: i32,
    last_time_us: Option<i64>,
    accumulator: i64,
    frame_id: u64,
    input_buf: Vec<u64>,
    hash: [u8; 32],
    world_id: [u8; 32],
    snapshot: Vec<u8>,
    scratch: Vec<u8>,
    replay: Vec<LogRecord>,
    replay_next: usize,
    inspect: Vec<u8>,
}

/// Apply one record to `world`.
pub fn apply<C: Content>(world: &mut World, rec: &LogRecord) -> Result<(), TickError> {
    world
        .execute_tick(C::inputs(rec), &mut Outbox::default())
        .map(|_| ())
}

impl<C: Content, H: Imports> Runtime<C, H> {
    /// `init`: create the world, run and log the genesis tick, create GPU
    /// resources. Render failure is not an init failure.
    pub fn init(host: H) -> Result<Runtime<C, H>, i32> {
        let mut world = C::new_world();
        let world_id = world.world_id();
        let mut log = InputLog::new(C::LOG_VERSION, world_id);
        let genesis = C::genesis();
        apply::<C>(&mut world, &genesis).map_err(|_| INTERNAL_ERROR)?;
        log.push(&genesis);
        let hash = world.state_hash().0;
        let content = C::new(&world);
        let mut s = Runtime {
            host,
            world,
            content,
            log,
            keys: Keys::default(),
            aspect: 16.0 / 9.0,
            render: false,
            render_status: SUCCESS,
            last_time_us: None,
            accumulator: 0,
            frame_id: 0,
            input_buf: vec![0; INPUT_WORDS],
            hash,
            world_id: world_id.0,
            snapshot: Vec::new(),
            scratch: Vec::new(),
            replay: Vec::new(),
            replay_next: 0,
            inspect: Vec::new(),
        };
        match s.content.create_resources(&mut s.host) {
            Ok(()) => s.render = true,
            Err(st) => s.render_status = st,
        }
        s.refresh_surface();
        Ok(s)
    }

    fn refresh_surface(&mut self) {
        let mut info = [HEADER_V1, 24, 0, 0, 0, 0];
        if self.host.surface_info(&mut info) == SUCCESS && info[2] > 0 && info[3] > 0 {
            self.aspect = info[2] as f32 / info[3] as f32;
        }
    }

    /// Drain the host input queue: keys update the held set (sampled at the
    /// next tick); every event goes to the content. Denied or unavailable
    /// input changes nothing.
    fn poll_input(&mut self) {
        let mut st = BUFFER_TOO_SMALL;
        for _ in 0..2 {
            let mut res = [HEADER_V1, 24, 0, 0, 0, 0];
            st = self.host.input_poll(&mut self.input_buf, &mut res);
            if st != BUFFER_TOO_SMALL {
                break;
            }
            // Nothing was drained; grow to `required` and retry once.
            let words = (res[4] as usize).div_ceil(8);
            self.input_buf.resize(words.max(self.input_buf.len()), 0);
        }
        if st != SUCCESS {
            return;
        }
        let buf = std::mem::take(&mut self.input_buf);
        for ev in input::events(&buf) {
            match ev.kind {
                kind::KEY_DOWN => self.keys.press(ev.code),
                kind::KEY_UP => self.keys.release(ev.code),
                kind::FOCUS if ev.x == 0 => self.keys.clear(),
                _ => {}
            }
            self.content.event(&self.world, &ev);
        }
        self.input_buf = buf;
    }

    /// One authoritative tick: the next replay record, or live input.
    /// Logged only if committed.
    fn step(&mut self) -> i32 {
        let t = self.world.tick() + 1;
        let rec = match self.replay.get(self.replay_next) {
            Some(r) => {
                self.replay_next += 1;
                *r
            }
            None => self.content.command(&self.world, &self.keys, t),
        };
        if self.replay_next >= self.replay.len() && !self.replay.is_empty() {
            self.replay.clear();
            self.replay_next = 0;
        }
        match apply::<C>(&mut self.world, &rec) {
            Ok(()) => {
                self.log.push(&rec);
                self.hash = self.world.state_hash().0;
                SUCCESS
            }
            Err(_) => {
                // A replayed record the kernel rejects ends the replay.
                self.replay.clear();
                self.replay_next = 0;
                INTERNAL_ERROR
            }
        }
    }

    /// `tick`: poll input, run exactly one authoritative tick.
    pub fn tick(&mut self) -> i32 {
        self.poll_input();
        self.step()
    }

    /// `frame`: poll input, advance the §3.5 fixed-step accumulator from
    /// `host_time_monotonic_us` (250 ms clamp, at most `max_catchup_steps`
    /// ticks; owed whole ticks beyond that are dropped), then build, submit
    /// and release one RenderPacket with the interpolation alpha. Without a
    /// clock no tick runs and alpha is 1. Returns SUCCESS even when
    /// rendering is unavailable (§11.2); see [`render_status`](Self::render_status).
    pub fn frame(&mut self) -> i32 {
        self.poll_input();
        let mut status = SUCCESS;
        let now = self.host.time_monotonic_us();
        let alpha = if now >= 0 {
            let elapsed = self
                .last_time_us
                .map_or(0, |t| (now - t).clamp(0, MAX_FRAME_US));
            self.last_time_us = Some(now);
            self.accumulator += elapsed * 60;
            let max_steps = self.world.manifest().max_catchup_steps;
            let mut steps = 0;
            while self.accumulator >= TICK_UNITS && steps < max_steps {
                status = self.step();
                if status != SUCCESS {
                    break;
                }
                self.accumulator -= TICK_UNITS;
                steps += 1;
            }
            self.accumulator %= TICK_UNITS;
            self.accumulator as f32 / TICK_UNITS as f32
        } else {
            1.0
        };
        if self.render {
            self.refresh_surface();
            self.present(alpha);
        }
        status
    }

    fn present(&mut self, alpha: f32) {
        let params = self
            .content
            .packet(&self.world, alpha, self.aspect, self.frame_id + 1);
        self.render_status = match self.world.build_render_packet(&params) {
            Ok(frame) => {
                self.frame_id += 1;
                self.host.gpu_submit(frame.packet())
            }
            Err(_) => INTERNAL_ERROR,
        };
        // The host copied (or rejected) the packet before returning and
        // keeps no pointer (§14.2), so the frame arena can be released now.
        let _ = self.world.confirm_frame_consumed();
    }

    /// Status of the last render-family operation: resource creation in
    /// `init`, then each `host_gpu_submit`.
    pub fn render_status(&self) -> i32 {
        self.render_status
    }

    /// Committed state hash (32 bytes, stable address while the runtime
    /// lives).
    pub fn state_hash(&self) -> &[u8; 32] {
        &self.hash
    }

    /// The 32-byte WorldId the kernel derived from the manifest (RFC 0003
    /// §9.2; stable address while the runtime lives). A restore cannot
    /// change it: snapshots of another world are rejected.
    pub fn world_id(&self) -> &[u8; 32] {
        &self.world_id
    }

    /// Committed tick.
    pub fn world_tick(&self) -> u64 {
        self.world.tick()
    }

    /// The world (read-only).
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The content (presentation state).
    pub fn content(&self) -> &C {
        &self.content
    }

    /// The host.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// Capture the canonical snapshot and return it.
    pub fn take_snapshot(&mut self) -> &[u8] {
        self.snapshot = self.world.snapshot();
        &self.snapshot
    }

    /// The last captured snapshot.
    pub fn snapshot(&self) -> &[u8] {
        &self.snapshot
    }

    /// `scratch_ptr(len)`: a buffer of at least `len` bytes the host writes
    /// into before `restore` / `set_replay`. `None` for a negative or
    /// oversized `len`.
    pub fn scratch(&mut self, len: i32) -> Option<&mut [u8]> {
        if !(0..=MAX_SCRATCH).contains(&len) {
            return None;
        }
        self.scratch.resize(len as usize, 0);
        Some(&mut self.scratch)
    }

    fn scratch_bytes(&self, len: i32) -> Option<&[u8]> {
        usize::try_from(len)
            .ok()
            .and_then(|n| self.scratch.get(..n))
    }

    /// `restore(len)`: restore the snapshot in `scratch[..len]`.
    /// All-or-nothing; on success the epoch advances, the log restarts at
    /// the restored tick + 1, any replay is cancelled, and the content
    /// drops stale presentation references. Statuses: SUCCESS,
    /// INVALID_ARGUMENT (bad length, malformed, foreign world, hash
    /// mismatch), VERSION_MISMATCH (unsupported record, profile or kernel
    /// version).
    pub fn restore(&mut self, len: i32) -> i32 {
        let Some(bytes) = self.scratch_bytes(len) else {
            return INVALID_ARGUMENT;
        };
        let bytes = bytes.to_vec();
        match self.world.restore(&bytes) {
            Ok(h) => {
                self.hash = h.0;
                self.log.clear();
                self.replay.clear();
                self.replay_next = 0;
                self.content.restored(&self.world);
                SUCCESS
            }
            Err(
                RestoreError::UnsupportedMajor(_)
                | RestoreError::UnsupportedMinor(_)
                | RestoreError::ProfileMismatch
                | RestoreError::KernelMismatch,
            ) => VERSION_MISMATCH,
            Err(_) => INVALID_ARGUMENT,
        }
    }

    /// `set_replay(len)`: decode the `VCIL` log in `scratch[..len]`; the
    /// following ticks consume its records instead of live input until it
    /// is exhausted. Records at or before the committed tick are skipped;
    /// the next record must be for the next tick. INVALID_ARGUMENT for a
    /// malformed or foreign log, a gap, or a version this Spirit cannot
    /// read.
    pub fn set_replay(&mut self, len: i32) -> i32 {
        let Some(bytes) = self.scratch_bytes(len) else {
            return INVALID_ARGUMENT;
        };
        let Ok(d) = log::decode(bytes) else {
            return INVALID_ARGUMENT;
        };
        if d.world_id != self.world.world_id() || d.version > C::LOG_VERSION {
            return INVALID_ARGUMENT;
        }
        let now = self.world.tick();
        let pending: Vec<LogRecord> = d.records.into_iter().filter(|r| r.tick > now).collect();
        if pending.first().is_some_and(|r| r.tick != now + 1) {
            return INVALID_ARGUMENT;
        }
        self.replay = pending;
        self.replay_next = 0;
        SUCCESS
    }

    /// Records still queued for replay.
    pub fn replay_pending(&self) -> usize {
        self.replay.len() - self.replay_next
    }

    /// Record a VCIL v3 event at the current committed tick (roadmap V2).
    /// SUCCESS; INVALID_ARGUMENT for a kind without bit 15, an unknown
    /// event kind or a field the kind does not allow; RESOURCE_UNAVAILABLE
    /// when the log is v1/v2 or full (a refused event past the cap is
    /// counted in `dropped`).
    pub fn record_event(&mut self, kind: u16, aux: u16, subject: u32, value: [i32; 3]) -> i32 {
        let rec = LogRecord::event(self.world.tick(), kind, aux, subject, value);
        match self.log.push_event(&rec) {
            Ok(()) => SUCCESS,
            Err(log::EventError::NotAnEvent | log::EventError::Invalid) => INVALID_ARGUMENT,
            Err(log::EventError::NoEventLog | log::EventError::Full) => RESOURCE_UNAVAILABLE,
        }
    }

    /// The `VCIL` kernel-input log.
    pub fn input_log(&self) -> &[u8] {
        self.log.bytes()
    }

    /// `set_focus(index, generation)`; `(0xFFFFFFFF, 0)` clears.
    pub fn set_focus(&mut self, index: u32, generation: u32) -> i32 {
        let entity = if (index, generation) == (u32::MAX, 0) {
            None
        } else {
            Some(EntityId { index, generation })
        };
        self.content.set_focus(&self.world, entity)
    }

    /// `inspect()`: build the InspectorFrame; returns it.
    pub fn inspect(&mut self) -> &[u8] {
        inspect::encode(
            &mut self.inspect,
            self.world.state(),
            self.content.camera(),
            self.content.focus(),
        );
        &self.inspect
    }

    /// The last InspectorFrame.
    pub fn inspect_bytes(&self) -> &[u8] {
        &self.inspect
    }
}
