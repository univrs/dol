//! A fake host for native unit tests of Spirits: a manual clock, an event
//! queue, optional render denial, recorded packets.

use crate::host::Imports;
use crate::status::{BUFFER_TOO_SMALL, CAPABILITY_DENIED, SUCCESS};

/// Fake `vudo_world_v1` host.
#[derive(Default)]
pub struct FakeHost {
    /// Clock, µs.
    pub now: i64,
    /// `host_time_monotonic_us` returns CAPABILITY_DENIED.
    pub no_clock: bool,
    /// GPU creation returns CAPABILITY_DENIED.
    pub deny_render: bool,
    /// Queued events `(kind, code, x, y, modifiers)`.
    pub events: Vec<(u16, u32, i32, i32, u16)>,
    /// Submitted packets.
    pub packets: Vec<Vec<u8>>,
    /// Handles handed out so far.
    pub created: u32,
}

impl FakeHost {
    /// Queue an event.
    pub fn push(&mut self, kind: u16, code: u32, x: i32, y: i32) {
        self.events.push((kind, code, x, y, 0));
    }
}

impl Imports for FakeHost {
    fn time_monotonic_us(&mut self) -> i64 {
        if self.no_clock {
            i64::from(CAPABILITY_DENIED)
        } else {
            self.now
        }
    }
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32 {
        let need = 16 + 32 * self.events.len();
        result[4] = need as u32;
        if buf.len() * 8 < need {
            return BUFFER_TOO_SMALL;
        }
        buf[1] = self.events.len() as u64;
        for (i, (kind, code, x, y, m)) in self.events.drain(..).enumerate() {
            buf[2 + 4 * i] = u64::from(kind) | (u64::from(m) << 16) | (u64::from(code) << 32);
            buf[5 + 4 * i] = u64::from(x as u32) | (u64::from(y as u32) << 32);
        }
        SUCCESS
    }
    fn surface_info(&mut self, out: &mut [u32; 6]) -> i32 {
        out[2] = 800;
        out[3] = 600;
        SUCCESS
    }
    fn gpu_create_mesh(&mut self, _: &[u32], h: &mut u32) -> i32 {
        self.created += 1;
        *h = (1 << 26) | self.created;
        if self.deny_render {
            CAPABILITY_DENIED
        } else {
            SUCCESS
        }
    }
    fn gpu_create_material(&mut self, _: &[u32], h: &mut u32) -> i32 {
        self.created += 1;
        *h = (3 << 26) | self.created;
        if self.deny_render {
            CAPABILITY_DENIED
        } else {
            SUCCESS
        }
    }
    fn gpu_submit(&mut self, p: &[u8]) -> i32 {
        self.packets.push(p.to_vec());
        SUCCESS
    }
}
