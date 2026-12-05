//! RenderPacket v1 encoder (RFC 0003 §14.2, `SPEC.md` §9). Profile B.
//!
//! This is the only module of the kernel that uses floating point. It reads
//! committed state (current and previous tick) and writes presentation
//! bytes; nothing here can reach authoritative state, the snapshot, or the
//! state hash. The Q16.16 → float conversion for rendering happens here and
//! nowhere else.
//!
//! Layout source of truth: `[[world_v1.records]]` `RenderPacket`,
//! `RenderItem`, `RenderLight` in `worlds/abi/vudo-world-v1.toml`. All
//! values are little-endian; matrices are column-major (`m[col*4+row]`).

use crate::fixed::Vec3;
use crate::ids::EntityId;
use crate::kernel::{FrameError, WorldState, FRAME_HEADER_BYTES, RENDER_ITEM_BYTES};

/// RenderPacket record version written by this encoder.
pub const RENDER_PACKET_VERSION: u16 = 1;
/// Size of one RenderLight (TOML `RenderLight.size`).
pub const RENDER_LIGHT_BYTES: u64 = 32;
/// ABI maximum `item_count` (TOML `limits.max_render_items`).
pub const ABI_MAX_RENDER_ITEMS: usize = 65536;
/// ABI maximum `light_count` (TOML `limits.max_render_lights`).
pub const ABI_MAX_RENDER_LIGHTS: usize = 256;
/// Sector edge in Q16.16 raw units (1024 m, RFC 0003 §12.2).
pub const SECTOR_EDGE_RAW: i64 = 1024 << 16;
/// RenderLight kind: directional (`vector` = direction).
pub const LIGHT_DIRECTIONAL: u32 = 1;
/// RenderLight kind: point (`vector` = camera-sector-relative position).
pub const LIGHT_POINT: u32 = 2;
/// Identity quaternion, xyzw.
pub const IDENTITY_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// One RenderItem (48 bytes): presentation transform, never authoritative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderItem {
    /// Mesh handle (`vudo_world_v1` mesh family).
    pub mesh: u32,
    /// Material handle (`vudo_world_v1` material family).
    pub material: u32,
    /// Metres, relative to the origin of the packet's `camera_sector`.
    pub translation: [f32; 3],
    /// Quaternion xyzw.
    pub rotation: [f32; 4],
    /// Scale per axis.
    pub scale: [f32; 3],
}

/// One RenderLight (32 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLight {
    /// [`LIGHT_DIRECTIONAL`] or [`LIGHT_POINT`].
    pub kind: u32,
    /// Colour, byte 0 = R … byte 3 = A of the little-endian u32.
    pub color_rgba8: u32,
    /// Direction (directional) or position (point).
    pub vector: [f32; 3],
    /// Intensity.
    pub intensity: f32,
    /// Range in metres (point lights; 0 for directional).
    pub range: f32,
}

/// How entity items from the Presentation systems are drawn. One style for
/// every entity in v1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityStyle {
    /// Mesh handle.
    pub mesh: u32,
    /// Material handle.
    pub material: u32,
    /// Scale per axis.
    pub scale: [f32; 3],
}

/// Presentation-only inputs of one packet (camera, alpha, static content).
/// None of this is authoritative.
#[derive(Clone, Copy, Debug)]
pub struct PacketParams<'a> {
    /// Host-visible frame counter.
    pub frame_id: u64,
    /// Sector whose origin all translations are relative to.
    pub camera_sector: [i64; 3],
    /// View matrix, column-major, mapping camera-sector-relative metres to
    /// view space.
    pub view: [f32; 16],
    /// Projection matrix, column-major.
    pub projection: [f32; 16],
    /// Interpolation alpha between the previous and the current committed
    /// tick, finite and in `[0, 1]`.
    pub alpha: f32,
    /// Style of every entity item.
    pub entity: EntityStyle,
    /// Static items appended after the entity items (e.g. ground).
    pub extra_items: &'a [RenderItem],
    /// Lights.
    pub lights: &'a [RenderLight],
}

/// Interpolated presentation translation of a position, relative to the
/// origin of `camera_sector`, in metres.
///
/// `prev = None` (the entity did not exist in the previous committed tick)
/// renders `cur`. Per axis: the sector offset and the previous→current
/// delta are computed exactly in integers, then
/// `f32((p + (c − p) · alpha) / 65536)` in f64, where `p`, `c` are the
/// camera-sector-relative raw Q16.16 values. A non-finite alpha is treated
/// as 1 and alpha is clamped to `[0, 1]`, so the result is always finite.
pub fn presentation_translation(
    prev: Option<Vec3>,
    cur: Vec3,
    alpha: f32,
    camera_sector: [i64; 3],
) -> [f32; 3] {
    let a = if alpha.is_finite() {
        f64::from(alpha.clamp(0.0, 1.0))
    } else {
        1.0
    };
    let axis = |p: Option<i32>, c: i32, sector: i64| -> f32 {
        let origin = i128::from(sector) * i128::from(SECTOR_EDGE_RAW);
        let c = i128::from(c) - origin;
        let p = p.map_or(c, |p| i128::from(p) - origin);
        let v = p as f64 + (c - p) as f64 * a;
        (v / 65536.0) as f32
    };
    [
        axis(prev.map(|p| p.x.raw()), cur.x.raw(), camera_sector[0]),
        axis(prev.map(|p| p.y.raw()), cur.y.raw(), camera_sector[1]),
        axis(prev.map(|p| p.z.raw()), cur.z.raw(), camera_sector[2]),
    ]
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Producer-side checks that do not depend on counts: every float finite,
/// alpha in `[0, 1]`, light kinds known. A failure is `InvalidPresentation`.
pub(crate) fn validate_params(p: &PacketParams) -> Result<(), FrameError> {
    let ok = finite(&p.view)
        && finite(&p.projection)
        && p.alpha.is_finite()
        && (0.0..=1.0).contains(&p.alpha)
        && finite(&p.entity.scale)
        && p.extra_items
            .iter()
            .all(|i| finite(&i.translation) && finite(&i.rotation) && finite(&i.scale))
        && p.lights.iter().all(|l| {
            (l.kind == LIGHT_DIRECTIONAL || l.kind == LIGHT_POINT)
                && finite(&l.vector)
                && l.intensity.is_finite()
                && l.range.is_finite()
        });
    if ok {
        Ok(())
    } else {
        Err(FrameError::InvalidPresentation)
    }
}

/// Total packet length for the given counts (all ≤ ABI maxima, so no
/// overflow is possible in u64).
pub(crate) fn packet_len(items: usize, lights: usize) -> usize {
    (FRAME_HEADER_BYTES + RENDER_ITEM_BYTES * items as u64 + RENDER_LIGHT_BYTES * lights as u64)
        as usize
}

struct Writer<'a>(&'a mut [u8]);

impl Writer<'_> {
    fn u16(&mut self, at: usize, v: u16) {
        self.0[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn f32s(&mut self, at: usize, v: &[f32]) {
        for (i, x) in v.iter().enumerate() {
            self.u32(at + 4 * i, x.to_bits());
        }
    }
    fn item(&mut self, at: usize, it: &RenderItem) {
        self.u32(at, it.mesh);
        self.u32(at + 4, it.material);
        self.f32s(at + 8, &it.translation);
        self.f32s(at + 20, &it.rotation);
        self.f32s(at + 36, &it.scale);
    }
}

/// Encode a validated packet into `out`, which is exactly
/// `packet_len(entities.len() + extra, lights)` bytes long. Every byte is
/// written (reserved fields as zero).
pub(crate) fn encode(
    out: &mut [u8],
    p: &PacketParams,
    entities: &[(EntityId, Vec3)],
    previous: &WorldState,
) {
    let items = entities.len() + p.extra_items.len();
    let len = out.len();
    debug_assert_eq!(len, packet_len(items, p.lights.len()));
    out.fill(0);
    let mut w = Writer(out);
    // Header { version, flags, size }.
    w.u16(0, RENDER_PACKET_VERSION);
    w.u16(2, 0);
    w.u32(4, len as u32);
    w.u32(8, items as u32);
    w.u32(12, p.lights.len() as u32);
    w.u64(16, p.frame_id);
    for (i, s) in p.camera_sector.iter().enumerate() {
        w.u64(24 + 8 * i, *s as u64);
    }
    w.f32s(48, &p.view);
    w.f32s(112, &p.projection);
    w.f32s(176, &[p.alpha]);
    w.u32(180, 0);
    let item0 = FRAME_HEADER_BYTES as usize;
    let stride = RENDER_ITEM_BYTES as usize;
    for (i, (id, cur)) in entities.iter().enumerate() {
        let prev = previous.body(*id).ok().map(|b| b.position);
        let item = RenderItem {
            mesh: p.entity.mesh,
            material: p.entity.material,
            translation: presentation_translation(prev, *cur, p.alpha, p.camera_sector),
            rotation: IDENTITY_ROTATION,
            scale: p.entity.scale,
        };
        w.item(item0 + i * stride, &item);
    }
    for (i, it) in p.extra_items.iter().enumerate() {
        w.item(item0 + (entities.len() + i) * stride, it);
    }
    let light0 = item0 + items * stride;
    for (i, l) in p.lights.iter().enumerate() {
        let at = light0 + i * RENDER_LIGHT_BYTES as usize;
        w.u32(at, l.kind);
        w.u32(at + 4, l.color_rgba8);
        w.f32s(at + 8, &l.vector);
        w.f32s(at + 20, &[l.intensity, l.range]);
        w.u32(at + 28, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: i32 = 1 << 16;

    #[test]
    fn translation_interpolates_exactly_at_endpoints() {
        let prev = Vec3::from_raw(0, ONE, -ONE);
        let cur = Vec3::from_raw(2 * ONE, ONE, ONE);
        assert_eq!(
            presentation_translation(Some(prev), cur, 0.0, [0; 3]),
            [0.0, 1.0, -1.0]
        );
        assert_eq!(
            presentation_translation(Some(prev), cur, 1.0, [0; 3]),
            [2.0, 1.0, 1.0]
        );
        assert_eq!(
            presentation_translation(Some(prev), cur, 0.5, [0; 3]),
            [1.0, 1.0, 0.0]
        );
        // New entity: no previous position, rendered at the current one.
        assert_eq!(
            presentation_translation(None, cur, 0.25, [0; 3]),
            [2.0, 1.0, 1.0]
        );
        // Out-of-range or non-finite alpha never produces non-finite output.
        assert_eq!(
            presentation_translation(Some(prev), cur, f32::NAN, [0; 3]),
            [2.0, 1.0, 1.0]
        );
        assert_eq!(
            presentation_translation(Some(prev), cur, -3.0, [0; 3]),
            [0.0, 1.0, -1.0]
        );
    }

    #[test]
    fn camera_sector_offset_is_integer_exact() {
        // 1 sector = 1024 m. Entity at x = 0.5 m in sector 0, camera in
        // sector 1: -1023.5 m.
        let cur = Vec3::from_raw(ONE / 2, 0, 0);
        assert_eq!(
            presentation_translation(None, cur, 1.0, [1, 0, -2]),
            [-1023.5, 0.0, 2048.0]
        );
        // Extreme sectors stay finite.
        let t = presentation_translation(None, cur, 1.0, [i64::MIN, i64::MAX, 0]);
        assert!(t.iter().all(|v| v.is_finite()));
    }
}
