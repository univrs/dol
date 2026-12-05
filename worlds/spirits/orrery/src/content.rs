//! The orrery's [`Content`]: the God's-eye camera, kind styles, the star
//! as a point light plus a fill light, and camera-relative WASD movement.

use spirit_runtime::godcam::{self, GodCamera, MIN_SCALE_PER_METRE};
use spirit_runtime::input::{hid, kind as ev, Event};
use spirit_runtime::log::{LogRecord, VERSION_2};
use spirit_runtime::status::{NOT_FOUND, SUCCESS};
use spirit_runtime::{mesh, Content, Gpu, Keys};
use world_kernel::render::{
    compress, sector_relative, KindStyle, SpatialView, LIGHT_DIRECTIONAL, LIGHT_POINT,
};
use world_kernel::spatial::intent;
use world_kernel::{
    EntityId, EntityStyle, InputRecord, PacketParams, RenderLight, World, WorldPosA,
};

use crate::world::{self, kind, AVATAR, RUN_RAW, STAR, WALK_RAW};

/// Initial camera distance from the avatar, metres (`orrery.look`).
pub const START_DISTANCE: f64 = look::START_DISTANCE_M;

/// Colours by kind (`world.dol` `orrery.look`, Univrs palette).
pub mod colour {
    use super::{look, rgb};
    /// Star: bright gold.
    pub const STAR: u32 = rgb(look::STAR_RGB);
    /// Planets: teal.
    pub const PLANET: u32 = rgb(look::PLANET_RGB);
    /// Moons: warm cream.
    pub const MOON: u32 = rgb(look::MOON_RGB);
    /// Asteroids: dim gold.
    pub const ASTEROID: u32 = rgb(look::ASTEROID_RGB);
    /// Avatar: gold.
    pub const AVATAR: u32 = rgb(look::AVATAR_RGB);
    /// Ground: deep teal.
    pub const GROUND: u32 = rgb(look::GROUND_RGB);
}

/// Held keys → move intent bits; opposite keys cancel.
pub fn intent_bits(keys: &Keys) -> u8 {
    let axis = |pos: i32, neg: i32, p: u8, n: u8| match pos - neg {
        1 => p,
        -1 => n,
        _ => 0,
    };
    let fwd = keys.any(&[hid::W, hid::UP]);
    let back = keys.any(&[hid::S, hid::DOWN]);
    let left = keys.any(&[hid::A, hid::LEFT]);
    let right = keys.any(&[hid::D, hid::RIGHT]);
    axis(fwd, back, intent::FORWARD, intent::BACK) | axis(right, left, intent::RIGHT, intent::LEFT)
}

/// The orrery Spirit's presentation state.
pub struct Orrery {
    camera: GodCamera,
    styles: Vec<KindStyle>,
    lights: [RenderLight; 2],
    rendering: bool,
}

impl Orrery {
    /// The God's-eye camera.
    pub fn camera_state(&self) -> &GodCamera {
        &self.camera
    }

    /// Mutable camera (tests and embedding hosts).
    pub fn camera_mut(&mut self) -> &mut GodCamera {
        &mut self.camera
    }

    /// Kind styles, if `init` could create resources.
    pub fn styles(&self) -> &[KindStyle] {
        &self.styles
    }

    /// Follow the focused entity's committed (or interpolated) position.
    fn refresh_focus(&mut self, world: &World, alpha: f32) {
        let Some(e) = self.camera.follow else { return };
        let cur = world.state().spatial(e).ok().map(|s| s.global().pos);
        let prev = world
            .previous_state()
            .spatial(e)
            .ok()
            .map(|s| s.global().pos);
        self.camera
            .update_focus(cur.map(|c| godcam::lerp(prev, c, alpha)));
    }
}

impl Content for Orrery {
    const LOG_VERSION: u16 = VERSION_2;

    fn new_world() -> World {
        world::new_world()
    }

    /// Tick 1 runs `orrery.presim.genesis`; no input.
    fn genesis() -> LogRecord {
        LogRecord::none(1)
    }

    fn inputs(rec: &LogRecord) -> Vec<InputRecord> {
        world::inputs(rec)
    }

    fn new(world: &World) -> Self {
        let mut o = Orrery {
            camera: GodCamera::new(Some(AVATAR), START_DISTANCE),
            styles: Vec::new(),
            lights: [
                RenderLight {
                    kind: LIGHT_POINT,
                    color_rgba8: colour::STAR,
                    vector: [0.0; 3],
                    intensity: look::STAR_LIGHT_INTENSITY,
                    range: 0.0,
                },
                RenderLight {
                    kind: LIGHT_DIRECTIONAL,
                    color_rgba8: FILL_RGBA8,
                    vector: [FILL_DIR.0, FILL_DIR.1, FILL_DIR.2],
                    intensity: look::FILL_INTENSITY,
                    range: 0.0,
                },
            ],
            rendering: false,
        };
        o.refresh_focus(world, 1.0);
        o
    }

    /// WASD/arrows walk the avatar relative to the camera's quantized
    /// heading (Shift runs). The heading and intent are logged, so replay
    /// never reads the camera. No movement keys = an empty record, so
    /// camera input alone never changes the log or the hash.
    fn command(&mut self, world: &World, keys: &Keys, tick: u64) -> LogRecord {
        self.refresh_focus(world, 1.0);
        let bits = intent_bits(keys);
        if bits == 0 {
            return LogRecord::none(tick);
        }
        let speed = if keys.any(&[hid::LEFT_SHIFT, hid::RIGHT_SHIFT]) != 0 {
            RUN_RAW
        } else {
            WALK_RAW
        };
        LogRecord::moving(tick, AVATAR, self.camera.heading(), bits, speed)
    }

    /// F = follow the avatar, G = toggle the top-down God view; pointer,
    /// buttons and wheel drive the camera.
    fn event(&mut self, world: &World, e: &Event) {
        match (e.kind, e.code) {
            (ev::KEY_DOWN, hid::F) => {
                self.camera.follow(Some(AVATAR));
                self.refresh_focus(world, 1.0);
            }
            (ev::KEY_DOWN, hid::G) => self.camera.toggle_god_view(),
            _ => self.camera.event(e),
        }
    }

    fn create_resources(&mut self, gpu: &mut dyn Gpu) -> Result<(), i32> {
        let sphere = gpu.mesh(&mesh::icosphere(look::SPHERE_SUBDIVISIONS))?;
        let rock = gpu.mesh(&mesh::icosphere(look::ROCK_SUBDIVISIONS))?;
        let cube = gpu.mesh(&mesh::cube())?;
        let ground = gpu.mesh(&mesh::ground())?;
        let mut style = |k, m, rgba, pbr: (u8, u8)| -> Result<KindStyle, i32> {
            Ok(KindStyle {
                kind: k,
                mesh: m,
                material: gpu.material(&mesh::material(rgba, pbr.0, pbr.1))?,
            })
        };
        self.styles = vec![
            style(kind::STAR, sphere, colour::STAR, STAR_PBR)?,
            style(kind::PLANET, sphere, colour::PLANET, PLANET_PBR)?,
            style(kind::MOON, sphere, colour::MOON, MOON_PBR)?,
            style(kind::ASTEROID, rock, colour::ASTEROID, ASTEROID_PBR)?,
            style(kind::AVATAR, cube, colour::AVATAR, AVATAR_PBR)?,
            style(kind::GROUND, ground, colour::GROUND, GROUND_PBR)?,
        ];
        self.rendering = true;
        Ok(())
    }

    fn packet(
        &mut self,
        world: &World,
        alpha: f32,
        aspect: f32,
        frame_id: u64,
    ) -> PacketParams<'_> {
        self.refresh_focus(world, alpha);
        let eye = self.camera.eye();
        let eye_local = godcam::local_metres(eye);
        let r = self.camera.compress_radius();
        // The star is the point light, compressed like the bodies.
        if let Ok(star) = world.state().spatial(STAR) {
            let prev = world
                .previous_state()
                .spatial(STAR)
                .ok()
                .map(|s| s.global().pos);
            let p = sector_relative(prev, star.global().pos, alpha, eye.sector);
            let (p, _) = compress(p, eye_local.map(f64::from), r);
            self.lights[0].vector = p.map(|v| v as f32);
        }
        PacketParams {
            frame_id,
            camera_sector: eye.sector,
            view: self.camera.view(eye_local),
            projection: self.camera.projection(aspect),
            alpha,
            entity: EntityStyle {
                mesh: self.styles[0].mesh,
                material: self.styles[0].material,
                scale: [1.0; 3],
            },
            extra_items: &[],
            lights: &self.lights,
            spatial: Some(SpatialView {
                styles: &self.styles,
                eye: eye_local,
                min_scale_per_metre: MIN_SCALE_PER_METRE,
                compress_beyond: r as f32,
            }),
        }
    }

    fn camera(&self) -> WorldPosA {
        self.camera.eye()
    }

    /// Follow a live spatial entity; `None` stops following and keeps the
    /// focus point.
    fn set_focus(&mut self, world: &World, entity: Option<EntityId>) -> i32 {
        match entity {
            Some(e) if world.state().spatial(e).is_err() => NOT_FOUND,
            _ => {
                self.camera.follow(entity);
                self.refresh_focus(world, 1.0);
                SUCCESS
            }
        }
    }

    fn focus(&self) -> Option<EntityId> {
        self.camera.follow
    }

    fn restored(&mut self, world: &World) {
        if self
            .camera
            .follow
            .is_some_and(|e| world.state().spatial(e).is_err())
        {
            self.camera.follow(None);
        }
        self.refresh_focus(world, 1.0);
    }
}

// The world.dol `orrery.look` table. Kept below the impls so the panic
// locations above, and so the code of orrery.wasm, did not move when the
// values left Rust. Vectors are used element-wise and materials as scalar
// projections: both compile to the same immediates as the literals they
// replaced.
use crate::world_dol::look;

/// sRGB bytes → opaque RGBA8.
const fn rgb(c: (u8, u8, u8)) -> u32 {
    mesh::rgba8(c.0, c.1, c.2)
}

/// Fill light colour (`orrery.look.fill_rgb`).
const FILL_RGBA8: u32 = rgb(look::FILL_RGB);
/// Fill light direction (`orrery.look.fill_direction`).
const FILL_DIR: (f32, f32, f32) = look::FILL_DIRECTION;
/// (metallic, roughness) by kind (`orrery.look.*_material`).
const STAR_PBR: (u8, u8) = look::STAR_MATERIAL;
const PLANET_PBR: (u8, u8) = look::PLANET_MATERIAL;
const MOON_PBR: (u8, u8) = look::MOON_MATERIAL;
const ASTEROID_PBR: (u8, u8) = look::ASTEROID_MATERIAL;
const AVATAR_PBR: (u8, u8) = look::AVATAR_MATERIAL;
const GROUND_PBR: (u8, u8) = look::GROUND_MATERIAL;

#[cfg(test)]
mod tests {
    use super::*;
    use spirit_runtime::fake::FakeHost;
    use spirit_runtime::Runtime;
    use world_kernel::spatial::QuatA;

    type Spirit = Runtime<Orrery, FakeHost>;

    #[test]
    fn genesis_builds_the_system() {
        let s = Spirit::init(FakeHost::default()).unwrap();
        let st = s.world().state();
        let count = |k| st.spatial_entities().filter(|(_, x)| x.kind == k).count();
        assert_eq!(count(kind::STAR), 1);
        assert_eq!(count(kind::PLANET), 8);
        assert_eq!(count(kind::MOON), 14);
        assert_eq!(count(kind::ASTEROID), 1000);
        assert_eq!(count(kind::AVATAR), 1);
        assert_eq!(count(kind::GROUND), 1);
        // The outermost planet is beyond 10^9 m.
        let far = st
            .spatial_entities()
            .filter(|(_, x)| x.kind == kind::PLANET)
            .map(|(_, x)| {
                let t = x.global().pos.total_raw();
                let m = t.map(|v| v as f64 / 65536.0);
                (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt()
            })
            .fold(0.0, f64::max);
        assert!((far - 1.3e9).abs() < 1.0e3, "{far}");
        // Moons are children (through a pivot) of planets.
        for (_, m) in st.spatial_entities().filter(|(_, x)| x.kind == kind::MOON) {
            let pivot = st.spatial(m.parent().unwrap()).unwrap();
            let planet = st.spatial(pivot.parent().unwrap()).unwrap();
            assert_eq!(planet.kind, kind::PLANET);
        }
        // The ground straddles the +x sector edge.
        let g = st.spatial(world::GROUND).unwrap();
        assert_eq!(g.global().pos.sector[0], 1);
        assert_eq!(g.global().pos.local[0], -(512 << 16));
    }

    #[test]
    fn walking_is_camera_relative_and_quantized() {
        let mut s = Spirit::init(FakeHost::default()).unwrap();
        let start = s.world().state().spatial(AVATAR).unwrap().local.pos;
        s.host_mut().push(1, hid::W, 0, 0);
        for _ in 0..10 {
            s.tick();
        }
        let p = s.world().state().spatial(AVATAR).unwrap();
        let d = p.local.pos.delta_raw(start);
        assert_eq!(d[0], 0);
        assert_eq!(d[2], -10 * i128::from(WALK_RAW)); // heading 0 faces −Z
        assert_eq!(p.local.rot, QuatA::IDENTITY);
        // Logged and replayable.
        let w = spirit_runtime::replay::replay::<Orrery>(s.input_log()).unwrap();
        assert_eq!(&w.state_hash().0, s.state_hash());
    }

    #[test]
    fn keys_cancel() {
        let mut k = Keys::default();
        k.press(hid::W);
        k.press(hid::S);
        assert_eq!(intent_bits(&k), 0);
        k.press(hid::D);
        assert_eq!(intent_bits(&k), intent::RIGHT);
        k.release(hid::S);
        assert_eq!(intent_bits(&k), intent::RIGHT | intent::FORWARD);
    }

    #[test]
    fn focus_and_god_view() {
        let mut s = Spirit::init(FakeHost::default()).unwrap();
        assert_eq!(s.set_focus(STAR.index, STAR.generation), SUCCESS);
        assert_eq!(s.content().focus(), Some(STAR));
        assert_eq!(s.set_focus(STAR.index, 9), NOT_FOUND);
        s.host_mut().push(1, hid::G, 0, 0);
        s.host_mut().push(1, hid::F, 0, 0);
        s.tick();
        assert!(s.content().camera_state().god_view);
        assert_eq!(s.content().focus(), Some(AVATAR));
        let f = s.inspect().to_vec();
        assert_eq!(&f[0..4], b"VINS");
        assert_eq!(f.len(), 64 + 80 * s.world().state().spatial_count());
    }
}
