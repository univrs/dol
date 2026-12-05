//! Host-agnostic guest logic behind the `world.core.v1` exports.
//!
//! [`Imports`] is the slice of `vudo_world_v1` the cube uses; `cube.wasm`
//! implements it with the real imports, tests with a fake. Capability
//! failures follow RFC 0003 §11.2: without render the world keeps ticking,
//! without input the cube stands still, without time the host drives
//! `tick()` itself.

use world_kernel::render::{presentation_translation, IDENTITY_ROTATION, LIGHT_DIRECTIONAL};
use world_kernel::{EntityStyle, PacketParams, RenderItem, RenderLight, World};

use crate::camera::Camera;
use crate::input::Keys;
use crate::log::{InputLog, LogRecord};
use crate::mesh;
use crate::sim::{self, CUBE};
use crate::status::*;

/// Fixed timestep in accumulator units (µs × 60): one tick = 1/60 s.
pub const TICK_UNITS: i64 = 1_000_000;
/// Frame-time clamp (§3.5): 250 ms.
pub const MAX_FRAME_US: i64 = 250_000;
/// Initial input buffer: InputSnapshot header + 64 events, in u64 words.
const INPUT_WORDS: usize = (16 + 32 * 64) / 8;

/// Header word 0 of an output record the guest pre-fills: version 1,
/// flags 0.
const HEADER_V1: u32 = 1;

/// The `vudo_world_v1` imports the cube uses. Each returns the import's
/// status; buffers are already aligned as the TOML requires.
pub trait Imports {
    /// `host_time_monotonic_us`: µs ≥ 0, or a negative status.
    fn time_monotonic_us(&mut self) -> i64;
    /// `host_input_poll` into `buf` (8-aligned) with the ResultRecord.
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32;
    /// `host_surface_info`.
    fn surface_info(&mut self, out: &mut [u32; 6]) -> i32;
    /// `host_gpu_create_mesh`.
    fn gpu_create_mesh(&mut self, desc: &[u32], handle: &mut u32) -> i32;
    /// `host_gpu_create_material`.
    fn gpu_create_material(&mut self, desc: &[u32], handle: &mut u32) -> i32;
    /// `host_gpu_submit` (`packet` is 8-aligned).
    fn gpu_submit(&mut self, packet: &[u8]) -> i32;
}

/// GPU handles created by `init`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderHandles {
    /// Cube mesh.
    pub cube_mesh: u32,
    /// Ground mesh.
    pub ground_mesh: u32,
    /// Cube material.
    pub cube_material: u32,
    /// Ground material.
    pub ground_material: u32,
}

/// The running guest.
pub struct Spirit<H: Imports> {
    host: H,
    world: World,
    log: InputLog,
    keys: Keys,
    camera: Camera,
    aspect: f32,
    render: Option<RenderHandles>,
    render_status: i32,
    last_time_us: Option<i64>,
    accumulator: i64,
    frame_id: u64,
    input_buf: Vec<u64>,
    hash: [u8; 32],
    snapshot: Vec<u8>,
}

impl<H: Imports> Spirit<H> {
    /// `init`: create the world, spawn the cube (tick 1, logged), and create
    /// the GPU resources. Render failure is not an init failure.
    pub fn init(host: H) -> Result<Spirit<H>, i32> {
        let mut world = sim::new_world();
        let mut log = InputLog::new(world.world_id());
        let spawn = LogRecord::spawn(1, sim::SPAWN_POSITION);
        sim::apply(&mut world, &spawn).map_err(|_| INTERNAL_ERROR)?;
        log.push(&spawn);
        let hash = world.state_hash().0;
        let mut s = Spirit {
            host,
            world,
            log,
            keys: Keys::default(),
            camera: Camera::default(),
            aspect: 16.0 / 9.0,
            render: None,
            render_status: SUCCESS,
            last_time_us: None,
            accumulator: 0,
            frame_id: 0,
            input_buf: vec![0; INPUT_WORDS],
            hash,
            snapshot: Vec::new(),
        };
        match s.create_resources() {
            Ok(r) => s.render = Some(r),
            Err(st) => s.render_status = st,
        }
        s.refresh_surface();
        Ok(s)
    }

    fn create_resources(&mut self) -> Result<RenderHandles, i32> {
        let h = &mut self.host;
        let mut make_mesh = |desc: &[u32]| {
            let mut out = 0;
            match h.gpu_create_mesh(desc, &mut out) {
                SUCCESS => Ok(out),
                st => Err(st),
            }
        };
        let cube_mesh = make_mesh(&mesh::cube())?;
        let ground_mesh = make_mesh(&mesh::ground())?;
        let mut make_material = |desc: &[u32]| {
            let mut out = 0;
            match h.gpu_create_material(desc, &mut out) {
                SUCCESS => Ok(out),
                st => Err(st),
            }
        };
        let cube_material = make_material(&mesh::material(mesh::CUBE_RGBA8, 64, 112))?;
        let ground_material = make_material(&mesh::material(mesh::GROUND_RGBA8, 0, 230))?;
        Ok(RenderHandles {
            cube_mesh,
            ground_mesh,
            cube_material,
            ground_material,
        })
    }

    fn refresh_surface(&mut self) {
        let mut info = [HEADER_V1, 24, 0, 0, 0, 0];
        if self.host.surface_info(&mut info) == SUCCESS && info[2] > 0 && info[3] > 0 {
            self.aspect = info[2] as f32 / info[3] as f32;
        }
    }

    /// Drain the host input queue: keys update the held set (applied at the
    /// next tick), pointer events move the camera. Denied or unavailable
    /// input leaves both unchanged.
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
        let b = &self.input_buf;
        let count = (b[1] & 0xFFFF_FFFF) as usize;
        for i in 0..count.min((b.len() - 2) / 4) {
            let w = &b[2 + 4 * i..6 + 4 * i];
            let kind = (w[0] & 0xFFFF) as u16;
            let code = (w[0] >> 32) as u32;
            let x = w[3] as u32 as i32;
            let y = (w[3] >> 32) as u32 as i32;
            match kind {
                1 => self.keys.press(code),
                2 => self.keys.release(code),
                3 => self.camera.pointer_move(x, y),
                4 => self.camera.button_down(code),
                5 => self.camera.button_up(Some(code)),
                6 => self.camera.wheel(y),
                7 if x == 0 => {
                    self.keys.clear();
                    self.camera.button_up(None);
                }
                _ => {}
            }
        }
    }

    /// One authoritative tick from the held keys. Logged only if committed.
    fn step(&mut self) -> i32 {
        let rec = LogRecord::set_velocity(self.world.tick() + 1, CUBE, self.keys.velocity());
        match sim::apply(&mut self.world, &rec) {
            Ok(()) => {
                self.log.push(&rec);
                self.hash = self.world.state_hash().0;
                SUCCESS
            }
            Err(_) => INTERNAL_ERROR,
        }
    }

    /// `tick`: poll input, run exactly one authoritative tick.
    pub fn tick(&mut self) -> i32 {
        self.poll_input();
        self.step()
    }

    /// `frame`: poll input, advance the §3.5 fixed-step accumulator from
    /// `host_time_monotonic_us` (250 ms clamp, at most `max_catchup_steps`
    /// ticks), then build, submit and release one RenderPacket with the
    /// interpolation alpha. Without a clock no tick runs and alpha is 1.
    /// Returns SUCCESS even when rendering is unavailable (§11.2); see
    /// [`render_status`](Self::render_status).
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
            // Overload policy: whole ticks beyond the catch-up limit are
            // dropped (simulation slows down; the tick length never changes).
            self.accumulator %= TICK_UNITS;
            self.accumulator as f32 / TICK_UNITS as f32
        } else {
            1.0
        };
        if self.render.is_some() {
            self.refresh_surface();
            self.present(alpha);
        }
        status
    }

    fn present(&mut self, alpha: f32) {
        let Some(r) = self.render else { return };
        let target = match self.world.state().body(CUBE) {
            Ok(cur) => {
                let prev = self.world.previous_state().body(CUBE).ok();
                presentation_translation(prev.map(|b| b.position), cur.position, alpha, [0; 3])
            }
            Err(_) => [0.0; 3],
        };
        let ground = [RenderItem {
            mesh: r.ground_mesh,
            material: r.ground_material,
            translation: [0.0; 3],
            rotation: IDENTITY_ROTATION,
            scale: [32.0, 1.0, 32.0],
        }];
        let sun = [RenderLight {
            kind: LIGHT_DIRECTIONAL,
            color_rgba8: mesh::SUN_RGBA8,
            vector: [-0.4, -1.0, -0.3],
            intensity: 1.0,
            range: 0.0,
        }];
        let params = PacketParams {
            frame_id: self.frame_id + 1,
            camera_sector: [0; 3],
            view: self.camera.view(target),
            projection: Camera::projection(self.aspect),
            alpha,
            entity: EntityStyle {
                mesh: r.cube_mesh,
                material: r.cube_material,
                scale: [1.0; 3],
            },
            extra_items: &ground,
            lights: &sun,
        };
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

    /// Handles, if `init` could create them.
    pub fn render_handles(&self) -> Option<RenderHandles> {
        self.render
    }

    /// Committed state hash (32 bytes, stable address while the Spirit
    /// lives).
    pub fn state_hash(&self) -> &[u8; 32] {
        &self.hash
    }

    /// Committed tick.
    pub fn world_tick(&self) -> u64 {
        self.world.tick()
    }

    /// Capture the canonical snapshot (`SPEC.md` §3) and return it.
    pub fn take_snapshot(&mut self) -> &[u8] {
        self.snapshot = self.world.snapshot();
        &self.snapshot
    }

    /// The last captured snapshot.
    pub fn snapshot(&self) -> &[u8] {
        &self.snapshot
    }

    /// The `VCIL` kernel-input log.
    pub fn input_log(&self) -> &[u8] {
        self.log.bytes()
    }

    /// The camera (presentation state).
    pub fn camera(&self) -> &Camera {
        &self.camera
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::hid;

    /// Fake host: a manual clock, an event queue, optional render denial.
    #[derive(Default)]
    struct Fake {
        now: i64,
        no_clock: bool,
        deny_render: bool,
        events: Vec<(u16, u32, i32, i32)>,
        packets: Vec<Vec<u8>>,
    }

    impl Imports for Fake {
        fn time_monotonic_us(&mut self) -> i64 {
            if self.no_clock {
                CAPABILITY_DENIED as i64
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
            for (i, (kind, code, x, y)) in self.events.drain(..).enumerate() {
                buf[2 + 4 * i] = u64::from(kind) | (u64::from(code) << 32);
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
            *h = 1 << 26;
            if self.deny_render {
                CAPABILITY_DENIED
            } else {
                SUCCESS
            }
        }
        fn gpu_create_material(&mut self, _: &[u32], h: &mut u32) -> i32 {
            *h = 3 << 26;
            SUCCESS
        }
        fn gpu_submit(&mut self, p: &[u8]) -> i32 {
            self.packets.push(p.to_vec());
            SUCCESS
        }
    }

    #[test]
    fn accumulator_clamps_and_limits_catch_up() {
        let mut s = Spirit::init(Fake::default()).unwrap();
        assert_eq!(s.world_tick(), 1); // the spawn tick
        s.frame(); // first frame only starts the clock
        assert_eq!(s.world_tick(), 1);
        s.host.now += 50_000; // 3 ticks
        s.frame();
        assert_eq!(s.world_tick(), 4);
        s.host.now += 10_000_000; // clamped to 250 ms = 15 ticks, max 4
        s.frame();
        assert_eq!(s.world_tick(), 8);
        assert_eq!(s.accumulator, 0); // backlog dropped
        s.host.now += 8_333; // half a tick
        s.frame();
        assert_eq!(s.world_tick(), 8);
        let p = s.host.packets.last().unwrap();
        let alpha = f32::from_le_bytes(p[176..180].try_into().unwrap());
        assert!((alpha - 0.49998).abs() < 1e-4, "{alpha}");
        assert_eq!(s.host.packets.len(), 4);
    }

    #[test]
    fn keys_move_cube_and_replay_matches() {
        let mut s = Spirit::init(Fake::default()).unwrap();
        s.host.events.push((1, hid::D, 0, 0));
        s.tick();
        s.tick();
        s.host.events.push((2, hid::D, 0, 0));
        s.tick();
        let x = s.world.state().body(CUBE).unwrap().position.x.raw();
        assert!(x > 2 * sim::SPEED_RAW - 600 && x < 2 * sim::SPEED_RAW + 600);
        let replayed = sim::replay(s.input_log()).unwrap();
        assert_eq!(&replayed.state_hash().0, s.state_hash());
        assert_eq!(replayed.snapshot(), s.take_snapshot());
    }

    #[test]
    fn render_denied_keeps_ticking_and_camera_never_hashes() {
        let fake = Fake {
            deny_render: true,
            ..Fake::default()
        };
        let mut denied = Spirit::init(fake).unwrap();
        assert_eq!(denied.render_status(), CAPABILITY_DENIED);
        assert!(denied.render_handles().is_none());
        let mut look = Spirit::init(Fake::default()).unwrap();
        for i in 0..120 {
            for s in [&mut denied as &mut dyn Driver, &mut look] {
                s.drive(i);
            }
        }
        assert_eq!(denied.world_tick(), look.world_tick());
        assert_eq!(denied.state_hash(), look.state_hash());
        assert!(denied.host.packets.is_empty());
        assert_ne!(look.camera(), &Camera::default());
        // No clock: frame() runs no tick and renders the latest state.
        let fake = Fake {
            no_clock: true,
            ..Fake::default()
        };
        let mut s = Spirit::init(fake).unwrap();
        s.frame();
        assert_eq!(s.world_tick(), 1);
        assert_eq!(s.host.packets.len(), 1);
    }

    trait Driver {
        fn drive(&mut self, i: i32);
    }
    impl Driver for Spirit<Fake> {
        fn drive(&mut self, i: i32) {
            if i == 10 {
                self.host.events.push((1, hid::W, 0, 0));
            }
            if !self.host.deny_render {
                // Mouse-look only on the rendering instance.
                self.host.events.push((4, 0, 0, 0));
                self.host.events.push((3, 0, i * 7, -i * 3));
                self.host.events.push((6, 0, 0, 120));
            }
            self.host.now += 16_667;
            assert_eq!(self.frame(), SUCCESS);
        }
    }
}
