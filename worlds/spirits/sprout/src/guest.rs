//! The `world.core.v1` guest around [`World`]: input polling, the
//! guest-owned fixed-step loop (RFC 0003 §3.5) and the state hash. Generic
//! over [`Host`], so native tests run it without wasm.

use sha2::{Digest, Sha256};

use crate::grow::World;
use crate::seed::Collector;
use crate::world_dol::{limits, manifest as m};

/// `vudo_world_v1` status codes the guest returns.
pub mod status {
    /// Success.
    pub const SUCCESS: i32 = 0;
    /// `init` called twice.
    pub const INVALID_ARGUMENT: i32 = -2;
    /// Called before `init`.
    pub const INTERNAL_ERROR: i32 = -6;
    /// The host's input buffer status for a too-small buffer.
    pub const BUFFER_TOO_SMALL: i32 = -8;
}

/// Domain tag of the kernel's state hash (RFC 0003 §8.4), followed by 0x00.
pub const STATE_TAG: &[u8] = b"vudo.world.state.v1";
/// One tick in accumulator units (µs × 60).
pub const TICK_UNITS: i64 = 1_000_000;

/// The two `vudo_world_v1` imports sprout uses.
pub trait Host {
    /// `host_time_monotonic_us`: µs ≥ 0, or a negative status.
    fn time_monotonic_us(&mut self) -> i64;
    /// `host_input_poll` into `buf` (8-aligned) with the 24-byte
    /// ResultRecord in `result`.
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32;
}

/// One sprout instance.
pub struct Guest<H> {
    host: H,
    world: World,
    seed: Collector,
    last_time_us: Option<i64>,
    accumulator: i64,
    input_buf: Vec<u64>,
    state: Vec<u8>,
    hash: [u8; 32],
    hashed_tick: Option<u64>,
}

impl<H: Host> Guest<H> {
    /// `init`: the unseeded world at tick 0. Reads neither clock nor input.
    pub fn init(host: H) -> Self {
        Guest {
            host,
            world: World::new(),
            seed: Collector::default(),
            last_time_us: None,
            accumulator: 0,
            input_buf: vec![0; (16 + 32 * limits::INPUT_EVENTS as usize) / 8],
            state: Vec::new(),
            hash: [0; 32],
            hashed_tick: None,
        }
    }

    /// The world.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The host.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    fn poll_input(&mut self) {
        let mut st = status::BUFFER_TOO_SMALL;
        for _ in 0..2 {
            // ResultRecord v1: header (version 1, size 24), then status,
            // len, required, lifecycle.
            let mut res = [1, 24, 0, 0, 0, 0];
            st = self.host.input_poll(&mut self.input_buf, &mut res);
            if st != status::BUFFER_TOO_SMALL {
                break;
            }
            // Nothing was drained; grow to `required` and retry once.
            let words = (res[4] as usize).div_ceil(8);
            self.input_buf.resize(words.max(self.input_buf.len()), 0);
        }
        if st != status::SUCCESS {
            return;
        }
        let buf = &self.input_buf;
        let count = buf.get(1).map_or(0, |w| (w & 0xFFFF_FFFF) as usize);
        for i in 0..count.min(buf.len().saturating_sub(2) / 4) {
            let w = &buf[2 + 4 * i..6 + 4 * i];
            self.seed.event(
                (w[0] & 0xFFFF) as u16,
                (w[0] >> 32) as u32,
                w[3] as u32 as i32,
                (w[3] >> 32) as u32 as i32,
            );
        }
    }

    fn step(&mut self) {
        self.world.step(self.seed.seed());
    }

    /// `tick`: poll input, then exactly one tick.
    pub fn tick(&mut self) -> i32 {
        self.poll_input();
        self.step();
        status::SUCCESS
    }

    /// `frame`: poll input, then the §3.5 loop on the host clock: the first
    /// frame only starts the clock, a frame is clamped to `max_frame_us`,
    /// at most `max_catchup_steps` ticks run, and whole ticks still owed
    /// after that are dropped. Without a clock no tick runs.
    pub fn frame(&mut self) -> i32 {
        self.poll_input();
        let now = self.host.time_monotonic_us();
        if now < 0 {
            return status::SUCCESS;
        }
        let elapsed = self
            .last_time_us
            .map_or(0, |t| (now - t).clamp(0, m::MAX_FRAME_US));
        self.last_time_us = Some(now);
        self.accumulator += elapsed * i64::from(m::FIXED_HZ);
        let mut steps = 0;
        while self.accumulator >= TICK_UNITS && steps < m::MAX_CATCHUP_STEPS {
            self.step();
            self.accumulator -= TICK_UNITS;
            steps += 1;
        }
        self.accumulator %= TICK_UNITS;
        status::SUCCESS
    }

    fn refresh(&mut self) {
        if self.hashed_tick == Some(self.world.tick()) {
            return;
        }
        self.state.clear();
        self.state.extend_from_slice(STATE_TAG);
        self.state.push(0);
        self.world.encode_body(&mut self.state);
        self.hash = Sha256::digest(&self.state).into();
        self.hashed_tick = Some(self.world.tick());
    }

    /// The committed state hash: SHA-256 of [`Guest::state_bytes`].
    /// Computed when first asked for after a tick (the state only changes
    /// in ticks), so its cost does not depend on how often hosts read it.
    pub fn state_hash(&mut self) -> &[u8; 32] {
        self.refresh();
        &self.hash
    }

    /// The hashed bytes: the tag, 0x00 and the state body.
    pub fn state_bytes(&mut self) -> &[u8] {
        self.refresh();
        &self.state
    }
}

/// A host with a manual clock and an event queue: native tests and tools
/// run [`Guest`] on it without wasm.
#[derive(Debug, Default)]
pub struct ManualHost {
    /// Clock, µs (negative = no clock: `frame()` runs no tick).
    pub now: i64,
    /// Queued events `(kind, code, x, y)`, drained by the next poll.
    pub queue: Vec<(u16, u32, i32, i32)>,
}

impl Host for ManualHost {
    fn time_monotonic_us(&mut self) -> i64 {
        self.now
    }
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32 {
        let required = 16 + 32 * self.queue.len();
        result[4] = required as u32;
        if buf.len() * 8 < required {
            return status::BUFFER_TOO_SMALL;
        }
        buf[1] = self.queue.len() as u64;
        for (i, &(kind, code, x, y)) in self.queue.iter().enumerate() {
            let w = &mut buf[2 + 4 * i..6 + 4 * i];
            w[0] = u64::from(kind) | (u64::from(code) << 32);
            w[1] = 0;
            w[2] = 0;
            w[3] = u64::from(x as u32) | (u64::from(y as u32) << 32);
        }
        self.queue.clear();
        status::SUCCESS
    }
}

/// Runs the session of `seed-script.mjs` for `seed` natively: `init`, then
/// `ticks + 1` frames of `dt_us`, the first carrying the seed events
/// (`world.dol` `sprout.session`). Ends on tick `ticks`.
pub fn run_seed_session(seed: &[u8; 32]) -> Guest<ManualHost> {
    let mut g = Guest::init(ManualHost::default());
    g.host_mut().queue.extend(crate::seed::events(seed));
    for _ in 0..=crate::world_dol::session::TICKS {
        g.host_mut().now += crate::world_dol::session::DT_US;
        g.frame();
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grow::FLAG_TIP;

    const RAMP: [u8; 32] = {
        let mut s = [0u8; 32];
        let mut i = 0;
        while i < 32 {
            s[i] = i as u8;
            i += 1;
        }
        s
    };

    #[test]
    fn seed_session_ends_on_the_session_tick() {
        let mut g = run_seed_session(&RAMP);
        assert_eq!(g.world().tick(), 360);
        assert_eq!(g.world().seed_tick(), Some(1));
        assert_eq!(g.world().seed(), &RAMP);
        let bytes = g.state_bytes().to_vec();
        assert_eq!(&bytes[..20], b"vudo.world.state.v1\0");
        assert_eq!(&bytes[20..24], b"SPRT");
        let want: [u8; 32] = Sha256::digest(&bytes).into();
        assert_eq!(g.state_hash(), &want);
    }

    #[test]
    fn frame_loop_clamps_and_catches_up() {
        let mut g = Guest::init(ManualHost::default());
        assert_eq!(g.frame(), 0); // starts the clock
        assert_eq!(g.world().tick(), 0);
        g.host_mut().now += 40_000; // 2.4 ticks
        g.frame();
        assert_eq!(g.world().tick(), 2);
        g.host_mut().now += 1_000_000; // clamped to 250 ms, at most 4
        g.frame();
        assert_eq!(g.world().tick(), 6);
        g.host_mut().now = -1; // no clock
        g.frame();
        assert_eq!(g.world().tick(), 6);
        assert_eq!(g.tick(), 0);
        assert_eq!(g.world().tick(), 7);
    }

    #[test]
    fn seed_commits_on_the_next_tick_once() {
        let mut g = Guest::init(ManualHost::default());
        let before = *g.state_hash();
        g.tick();
        let idle = *g.state_hash();
        assert_ne!(before, idle);
        assert_eq!(g.world().seed_tick(), None);
        // Parts in two polls, in any order, with noise around them.
        let ev = crate::seed::events(&RAMP);
        g.host_mut().queue.extend([ev[3], (1, 0x1A, 0, 0), ev[1]]);
        g.tick();
        assert_eq!(g.world().seed_tick(), None);
        g.host_mut().queue.extend([ev[0], ev[2]]);
        g.tick();
        assert_eq!(g.world().seed_tick(), Some(3));
        assert_eq!(g.world().nodes().len(), 1);
        assert_eq!(g.world().nodes()[0].flags, FLAG_TIP);
        // A later seed is ignored.
        g.host_mut().queue.extend(crate::seed::events(&[7; 32]));
        g.tick();
        assert_eq!(g.world().seed(), &RAMP);
    }

    #[test]
    fn input_buffer_grows_past_its_start_size() {
        let mut g = Guest::init(ManualHost::default());
        let noise = (0..200).map(|i| (3u16, 0u32, i, i));
        g.host_mut().queue.extend(noise);
        g.host_mut().queue.extend(crate::seed::events(&RAMP));
        g.tick();
        assert!(g.host_mut().queue.is_empty());
        assert_eq!(g.world().seed_tick(), Some(1));
    }

    #[test]
    fn hash_is_cached_per_tick_and_follows_the_state() {
        let mut g = run_seed_session(&[0; 32]);
        let a = *g.state_hash();
        assert_eq!(&a, g.state_hash());
        g.tick();
        assert_ne!(&a, g.state_hash());
        let mut z = run_seed_session(&[0; 32]);
        let mut r = run_seed_session(&RAMP);
        assert_eq!(z.state_hash(), &a);
        assert_ne!(z.state_hash(), r.state_hash());
    }
}
