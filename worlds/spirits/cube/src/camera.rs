//! Orbit camera — Profile B (RFC 0003 §4.1). Presentation-only f32 state.
//!
//! It is driven by pointer events and the surface size and produces the
//! packet's view and projection matrices. Nothing here reaches the kernel:
//! camera state is not in the snapshot, the hash, or the input log, and
//! movement keys are not rotated by the camera yaw.
//!
//! Conventions (RFC 0003 §12.1): right-handed, +Y up, metres. Matrices are
//! column-major `m[col*4+row]`, column vectors (`clip = P · V · p`). The
//! projection maps view depth to clip z in `[0, 1]` (WebGPU / wgpu
//! convention); a WebGL2 backend remaps z to `[-1, 1]`.

/// Vertical field of view (60°).
pub const FOVY: f32 = core::f32::consts::FRAC_PI_3;
/// Near plane, metres.
pub const NEAR: f32 = 0.1;
/// Far plane, metres.
pub const FAR: f32 = 500.0;
/// Pitch limit (≈ 85°), radians.
pub const PITCH_LIMIT: f32 = 1.48;
/// Orbit distance limits, metres.
pub const DISTANCE: (f32, f32) = (2.0, 80.0);
/// Radians per pixel of drag.
pub const RADIANS_PER_PIXEL: f32 = 0.005;
/// Pointer button that orbits (DOM `MouseEvent.button` 0 = primary).
pub const ORBIT_BUTTON: u32 = 0;

/// Orbit camera around a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// Rotation about +Y, radians. 0 looks along −Z.
    pub yaw: f32,
    /// Elevation, radians; positive is above the target.
    pub pitch: f32,
    /// Distance to the target, metres.
    pub distance: f32,
    dragging: bool,
    last_pointer: Option<(i32, i32)>,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            yaw: 0.6,
            pitch: 0.5,
            distance: 14.0,
            dragging: false,
            last_pointer: None,
        }
    }
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Camera {
    /// `button_down`.
    pub fn button_down(&mut self, code: u32) {
        if code == ORBIT_BUTTON {
            self.dragging = true;
        }
    }

    /// `button_up`, or focus lost (`None`).
    pub fn button_up(&mut self, code: Option<u32>) {
        if code.is_none_or(|c| c == ORBIT_BUTTON) {
            self.dragging = false;
        }
    }

    /// `pointer_move` with absolute surface pixels (the cube never requests
    /// pointer lock). Orbits while the orbit button is held.
    pub fn pointer_move(&mut self, x: i32, y: i32) {
        if let (true, Some((lx, ly))) = (self.dragging, self.last_pointer) {
            let dx = x.saturating_sub(lx) as f32;
            let dy = y.saturating_sub(ly) as f32;
            self.yaw = (self.yaw - dx * RADIANS_PER_PIXEL) % core::f32::consts::TAU;
            self.pitch = (self.pitch + dy * RADIANS_PER_PIXEL).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        }
        self.last_pointer = Some((x, y));
    }

    /// `wheel` (1/1000 line per unit): positive zooms out, 10% per line.
    pub fn wheel(&mut self, milli_lines: i32) {
        let f = 1.0 + milli_lines as f32 * 0.0001;
        self.distance = (self.distance * f.max(0.1)).clamp(DISTANCE.0, DISTANCE.1);
    }

    /// Eye position for `target`.
    pub fn eye(&self, target: V3) -> V3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        let d = self.distance;
        [
            target[0] + d * cp * sy,
            target[1] + d * sp,
            target[2] + d * cp * cy,
        ]
    }

    /// Right-handed look-at view matrix (column-major) towards `target`.
    pub fn view(&self, target: V3) -> [f32; 16] {
        let eye = self.eye(target);
        let f = normalize(sub(target, eye));
        let s = normalize(cross(f, [0.0, 1.0, 0.0]));
        let u = cross(s, f);
        [
            s[0],
            u[0],
            -f[0],
            0.0,
            s[1],
            u[1],
            -f[1],
            0.0,
            s[2],
            u[2],
            -f[2],
            0.0,
            -dot(s, eye),
            -dot(u, eye),
            dot(f, eye),
            1.0,
        ]
    }

    /// Right-handed perspective, depth to `[0, 1]`, column-major. A
    /// non-finite or non-positive `aspect` falls back to 16:9.
    pub fn projection(aspect: f32) -> [f32; 16] {
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            16.0 / 9.0
        };
        let f = 1.0 / (FOVY * 0.5).tan();
        let mut m = [0.0; 16];
        m[0] = f / aspect;
        m[5] = f;
        m[10] = FAR / (NEAR - FAR);
        m[11] = -1.0;
        m[14] = -(FAR * NEAR) / (FAR - NEAR);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mul(m: &[f32; 16], p: V3) -> [f32; 4] {
        let mut r = [0.0; 4];
        for (row, out) in r.iter_mut().enumerate() {
            *out = m[row] * p[0] + m[4 + row] * p[1] + m[8 + row] * p[2] + m[12 + row];
        }
        r
    }

    #[test]
    fn view_puts_target_on_negative_z_axis() {
        let c = Camera::default();
        let target = [3.0, 0.5, -2.0];
        let v = c.view(target);
        let t = mul(&v, target);
        assert!(t[0].abs() < 1e-4 && t[1].abs() < 1e-4);
        assert!((t[2] + c.distance).abs() < 1e-3);
        assert!(v.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn projection_depth_zero_to_one() {
        let p = Camera::projection(2.0);
        let near = mul(&p, [0.0, 0.0, -NEAR]);
        let far = mul(&p, [0.0, 0.0, -FAR]);
        assert!((near[2] / near[3]).abs() < 1e-5);
        assert!((far[2] / far[3] - 1.0).abs() < 1e-5);
        assert_eq!(Camera::projection(f32::NAN)[5], p[5]);
    }

    #[test]
    fn drag_orbits_and_clamps() {
        let mut c = Camera::default();
        let start = c;
        c.pointer_move(100, 100); // not dragging: no rotation
        assert_eq!((c.yaw, c.pitch), (start.yaw, start.pitch));
        c.button_down(ORBIT_BUTTON);
        c.pointer_move(120, 100_000);
        assert!(c.yaw < start.yaw);
        assert_eq!(c.pitch, PITCH_LIMIT);
        c.button_up(Some(ORBIT_BUTTON));
        let held = c;
        c.pointer_move(0, 0);
        assert_eq!((c.yaw, c.pitch), (held.yaw, held.pitch));
        c.wheel(1_000_000);
        assert_eq!(c.distance, DISTANCE.1);
        c.wheel(-1_000_000); // factor floors at 0.1 per event
        c.wheel(-1_000_000);
        assert_eq!(c.distance, DISTANCE.0);
    }
}
