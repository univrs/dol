//! God's-eye camera — Profile B (RFC 0003 §4.1), presentation only.
//!
//! The camera orbits a focus point that is a [`WorldPosA`] (an entity it
//! follows, or a free point panned across sectors with integer sector
//! math). Its own position is `focus + offset`, normalized into a sector,
//! so the packet's `camera_sector` and every translation stay small at any
//! distance from the origin: no jitter at any zoom (RFC 0003 §12.2).
//!
//! Controls (event handlers below; key bindings live in the Spirit):
//! wheel = logarithmic zoom (1.1× per line, 1 m … 10^10 m), primary drag =
//! orbit (yaw/pitch), secondary drag = pan the focus, plus
//! [`toggle_god_view`](GodCamera::toggle_god_view) (top-down) and
//! [`follow`](GodCamera::follow). The only value that may reach
//! authoritative input is [`heading`](GodCamera::heading), quantized to
//! 2^16 units per turn.
//!
//! Conventions: right-handed, +Y up, metres; yaw 0 looks along −Z; matrices
//! column-major with column vectors; projection depth in `[0, 1]`.

use world_kernel::{EntityId, WorldPosA};

use crate::input::{button, kind, Event};

/// Vertical field of view (60°).
pub const FOVY: f64 = core::f64::consts::FRAC_PI_3;
/// Zoom limits, metres from the focus.
pub const DISTANCE: (f64, f64) = (1.0, 1.0e10);
/// Zoom factor per wheel line.
pub const ZOOM_PER_LINE: f64 = 1.1;
/// Radians per pixel of orbit drag.
pub const RADIANS_PER_PIXEL: f64 = 0.005;
/// Focus metres per pixel of pan drag, per metre of distance.
pub const PAN_PER_PIXEL: f64 = 0.0016;
/// Size floor of drawn bodies (`SpatialView::min_scale_per_metre`).
pub const MIN_SCALE_PER_METRE: f32 = 0.0015;
/// Farthest distance the depth range is sized for (beyond the i64 sector
/// range).
const MAX_RANGE: f64 = 1.0e25;

/// The camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GodCamera {
    /// Rotation about +Y, radians; 0 looks along −Z.
    pub yaw: f64,
    /// Elevation, radians, in `[-π/2, π/2]`; positive is above the focus.
    pub pitch: f64,
    /// Distance from the focus, metres.
    pub distance: f64,
    /// Entity being followed.
    pub follow: Option<EntityId>,
    /// Focus point (the followed entity's last presented position).
    pub focus: WorldPosA,
    /// Top-down view.
    pub god_view: bool,
    saved_pitch: f64,
    orbiting: bool,
    panning: bool,
    last_pointer: Option<(i32, i32)>,
}

impl GodCamera {
    /// A camera following `follow` at `distance`, slightly above it.
    pub fn new(follow: Option<EntityId>, distance: f64) -> GodCamera {
        GodCamera {
            yaw: 0.0,
            pitch: 0.3,
            distance,
            follow,
            focus: WorldPosA::ORIGIN,
            god_view: false,
            saved_pitch: 0.3,
            orbiting: false,
            panning: false,
            last_pointer: None,
        }
    }

    /// Follow `entity` (or stop following, keeping the focus point).
    pub fn follow(&mut self, entity: Option<EntityId>) {
        self.follow = entity;
    }

    /// Toggle the top-down God view (pitch π/2), restoring the previous
    /// pitch when leaving it.
    pub fn toggle_god_view(&mut self) {
        if self.god_view {
            self.pitch = self.saved_pitch;
        } else {
            self.saved_pitch = self.pitch;
            self.pitch = core::f64::consts::FRAC_PI_2;
        }
        self.god_view = !self.god_view;
    }

    /// Pointer, button, wheel and focus events.
    pub fn event(&mut self, ev: &Event) {
        match ev.kind {
            kind::BUTTON_DOWN if ev.code == button::PRIMARY => self.orbiting = true,
            kind::BUTTON_DOWN if ev.code == button::SECONDARY => self.panning = true,
            kind::BUTTON_UP if ev.code == button::PRIMARY => self.orbiting = false,
            kind::BUTTON_UP if ev.code == button::SECONDARY => self.panning = false,
            kind::FOCUS if ev.x == 0 => {
                self.orbiting = false;
                self.panning = false;
            }
            kind::WHEEL => {
                let lines = f64::from(ev.y) / 1000.0;
                self.distance =
                    (self.distance * ZOOM_PER_LINE.powf(lines)).clamp(DISTANCE.0, DISTANCE.1);
            }
            kind::POINTER_MOVE => {
                if let Some((lx, ly)) = self.last_pointer {
                    let dx = f64::from(ev.x.saturating_sub(lx));
                    let dy = f64::from(ev.y.saturating_sub(ly));
                    if self.orbiting {
                        self.orbit(dx, dy);
                    } else if self.panning {
                        self.pan(dx, dy);
                    }
                }
                self.last_pointer = Some((ev.x, ev.y));
            }
            _ => {}
        }
    }

    fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw = (self.yaw - dx * RADIANS_PER_PIXEL) % core::f64::consts::TAU;
        if dy != 0.0 {
            let lim = core::f64::consts::FRAC_PI_2;
            self.pitch = (self.pitch + dy * RADIANS_PER_PIXEL).clamp(-lim, lim);
            self.god_view = false;
        }
    }

    /// Move the focus point in the ground plane of the view (stops
    /// following). Integer sector math: the metre offset is rounded to
    /// Q16.16 and added with carry.
    fn pan(&mut self, dx: f64, dy: f64) {
        self.follow = None;
        let k = PAN_PER_PIXEL * self.distance;
        let (sy, cy) = self.yaw.sin_cos();
        // Drag right moves the world right: focus moves left (−right).
        let right = [cy, 0.0, -sy];
        let fwd = [-sy, 0.0, -cy];
        let m = [
            (-dx * right[0] + dy * fwd[0]) * k,
            0.0,
            (-dx * right[2] + dy * fwd[2]) * k,
        ];
        self.focus = offset(self.focus, m);
    }

    /// Per frame: the followed entity's presented position (`None` if it
    /// is gone, which stops following).
    pub fn update_focus(&mut self, followed: Option<WorldPosA>) {
        match followed {
            Some(p) if self.follow.is_some() => self.focus = p,
            _ => self.follow = None,
        }
    }

    /// Quantized heading of the view (2^16 units per turn; 0 faces −Z),
    /// for camera-relative authoritative movement.
    pub fn heading(&self) -> u16 {
        let turns = self.yaw / core::f64::consts::TAU;
        let units = (turns * 65536.0).round() as i64;
        units.rem_euclid(65536) as u16
    }

    /// Unit vector from the focus to the eye.
    fn back(&self) -> [f64; 3] {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        [cp * sy, sp, cp * cy]
    }

    /// Eye position: `focus + distance · back`, normalized.
    pub fn eye(&self) -> WorldPosA {
        let b = self.back();
        offset(self.focus, b.map(|v| v * self.distance))
    }

    /// View matrix for an eye whose position relative to its sector origin
    /// is `eye_local` (metres): rows right, up, back.
    pub fn view(&self, eye_local: [f32; 3]) -> [f32; 16] {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        let s = [cy, 0.0, -sy];
        let u = [-sy * sp, cp, -cy * sp];
        let b = [cp * sy, sp, cp * cy];
        let e = eye_local.map(f64::from);
        let dot = |a: [f64; 3]| a[0] * e[0] + a[1] * e[1] + a[2] * e[2];
        [
            s[0],
            u[0],
            b[0],
            0.0,
            s[1],
            u[1],
            b[1],
            0.0,
            s[2],
            u[2],
            b[2],
            0.0,
            -dot(s),
            -dot(u),
            -dot(b),
            1.0,
        ]
        .map(|v| v as f32)
    }

    /// Distance-compression radius for the packet (`SpatialView`): bodies
    /// within `max(1 km, 8 × distance)` of the eye are drawn true to scale.
    pub fn compress_radius(&self) -> f64 {
        (8.0 * self.distance).max(1000.0)
    }

    /// Near plane (metres).
    pub fn near(&self) -> f64 {
        (0.002 * self.distance).clamp(0.01, 1.0e8)
    }

    /// Far plane: the compressed image of [`MAX_RANGE`].
    pub fn far(&self) -> f64 {
        let r = self.compress_radius();
        r * (1.0 + (MAX_RANGE / r).ln()) * 1.01
    }

    /// Right-handed perspective, depth `[0, 1]`, column-major. A
    /// non-finite or non-positive `aspect` falls back to 16:9.
    pub fn projection(&self, aspect: f32) -> [f32; 16] {
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            f64::from(aspect)
        } else {
            16.0 / 9.0
        };
        let (near, far) = (self.near(), self.far());
        let f = 1.0 / (FOVY * 0.5).tan();
        let mut m = [0.0f64; 16];
        m[0] = f / aspect;
        m[5] = f;
        m[10] = far / (near - far);
        m[11] = -1.0;
        m[14] = -(far * near) / (far - near);
        m.map(|v| v as f32)
    }
}

/// `p + m` metres, rounded to Q16.16 (presentation), normalized. Saturates
/// at the sector range instead of failing.
pub fn offset(p: WorldPosA, m: [f64; 3]) -> WorldPosA {
    let d = m.map(|v| {
        let r = (v * 65536.0).round();
        if r.is_finite() {
            r.clamp(-1.0e36, 1.0e36) as i128
        } else {
            0
        }
    });
    p.checked_add_raw(d).unwrap_or(p)
}

/// Presentation interpolation of a position: `prev + (cur − prev)·alpha`,
/// exact integer delta, rounded to Q16.16.
pub fn lerp(prev: Option<WorldPosA>, cur: WorldPosA, alpha: f32) -> WorldPosA {
    let Some(p) = prev else { return cur };
    let a = f64::from(alpha.clamp(0.0, 1.0));
    let d = cur.delta_raw(p).map(|v| (v as f64 * a).round() as i128);
    p.checked_add_raw(d).unwrap_or(cur)
}

/// `WorldPosA` local part in metres (`f32`), for the eye inside its sector.
pub fn local_metres(p: WorldPosA) -> [f32; 3] {
    p.local.map(|l| (f64::from(l) / 65536.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mul(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
        let mut r = [0.0; 4];
        for (row, out) in r.iter_mut().enumerate() {
            *out = m[row] * p[0] + m[4 + row] * p[1] + m[8 + row] * p[2] + m[12 + row];
        }
        r
    }

    #[test]
    fn focus_is_on_the_view_axis_at_any_sector() {
        for sector in [
            [0i64; 3],
            [1 << 40, -(1 << 40), 5],
            [i64::MAX / 4, 0, i64::MIN / 4],
        ] {
            let mut c = GodCamera::new(None, 25.0);
            c.focus = WorldPosA::new(sector, [12345, -999, 7]).unwrap();
            c.yaw = 1.1;
            let eye = c.eye();
            let v = c.view(local_metres(eye));
            // Focus relative to the eye's sector origin.
            let f = c.focus.delta_raw(WorldPosA {
                sector: eye.sector,
                local: [0; 3],
            });
            let t = mul(&v, f.map(|x| (x as f64 / 65536.0) as f32));
            assert!(t[0].abs() < 1e-3 && t[1].abs() < 1e-3, "{t:?}");
            assert!((t[2] + 25.0).abs() < 1e-3);
        }
        // God view: straight down, still well-formed.
        let mut c = GodCamera::new(None, 1.0e9);
        c.toggle_god_view();
        let v = c.view(local_metres(c.eye()));
        assert!(v.iter().all(|x| x.is_finite()));
        assert!(c.projection(1.5).iter().all(|x| x.is_finite()));
        c.toggle_god_view();
        assert!((c.pitch - 0.3).abs() < 1e-12);
    }

    #[test]
    fn controls() {
        let mut c = GodCamera::new(
            Some(EntityId {
                index: 1,
                generation: 0,
            }),
            10.0,
        );
        let ev = |kind, code, x, y| Event {
            kind,
            modifiers: 0,
            code,
            x,
            y,
        };
        c.event(&ev(kind::WHEEL, 0, 0, 10_000));
        assert!((c.distance - 10.0 * 1.1f64.powi(10)).abs() < 1e-6);
        c.event(&ev(kind::WHEEL, 0, 0, i32::MAX));
        assert_eq!(c.distance, DISTANCE.1);
        c.event(&ev(kind::WHEEL, 0, 0, i32::MIN));
        assert_eq!(c.distance, DISTANCE.0);
        // Secondary drag pans across sectors and stops following.
        c.distance = 1.0e7;
        c.event(&ev(kind::POINTER_MOVE, 0, 0, 0));
        c.event(&ev(kind::BUTTON_DOWN, button::SECONDARY, 0, 0));
        c.event(&ev(kind::POINTER_MOVE, 0, -500, 0));
        assert!(c.follow.is_none());
        assert!(c.focus.sector[0] > 7000, "{:?}", c.focus);
        // Heading quantization.
        c.yaw = core::f64::consts::FRAC_PI_2;
        assert_eq!(c.heading(), 16384);
        c.yaw = -core::f64::consts::FRAC_PI_2;
        assert_eq!(c.heading(), 49152);
    }
}
