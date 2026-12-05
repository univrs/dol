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
use crate::spatial::{QuatA, TransformA, WorldPosA};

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
    /// Spatial items (`SPEC.md` §10.11); `None` for worlds without spatial
    /// components (the packet is then exactly the kernel 1.0 packet).
    pub spatial: Option<SpatialView<'a>>,
}

/// Mesh and material of one spatial `kind`. Spatial entities whose kind
/// has no style are not drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindStyle {
    /// Spatial kind tag.
    pub kind: u32,
    /// Mesh handle.
    pub mesh: u32,
    /// Material handle.
    pub material: u32,
}

/// Presentation of spatial entities (Profile B; never authoritative).
#[derive(Clone, Copy, Debug)]
pub struct SpatialView<'a> {
    /// Kind → mesh/material. The first matching style wins.
    pub styles: &'a [KindStyle],
    /// Eye position, metres relative to the origin of `camera_sector`.
    pub eye: [f32; 3],
    /// Size floor: the drawn uniform scale is at least this × the eye
    /// distance (keeps far bodies visible from a God's-eye zoom). 0 = off.
    pub min_scale_per_metre: f32,
    /// Distance compression radius `R` in metres (0 = off). A point at eye
    /// distance `d > R` is drawn at `R·(1 + ln(d/R))` along the same ray
    /// with its scale multiplied by the same factor, so its angular
    /// position and size are unchanged while the depth range stays finite.
    pub compress_beyond: f32,
}

/// Exact camera-relative position of `cur` (interpolated from `prev` with
/// `alpha`), metres relative to the origin of `camera_sector`, in `f64`.
/// The sector delta is computed in integers first (RFC 0003 §12.2).
pub fn sector_relative(
    prev: Option<WorldPosA>,
    cur: WorldPosA,
    alpha: f32,
    camera_sector: [i64; 3],
) -> [f64; 3] {
    let a = clamp_alpha(alpha);
    let origin = WorldPosA {
        sector: camera_sector,
        local: [0; 3],
    };
    let c = cur.delta_raw(origin);
    let p = prev.map_or(c, |p| p.delta_raw(origin));
    let axis = |k: usize| (p[k] as f64 + (c[k] - p[k]) as f64 * a) / 65536.0;
    [axis(0), axis(1), axis(2)]
}

/// Q2.30 quaternion as `f32` xyzw (exact up to `f32` rounding).
pub fn quat_f32(q: QuatA) -> [f32; 4] {
    q.raw()
        .map(|c| (f64::from(c) / f64::from(crate::spatial::QUAT_ONE)) as f32)
}

/// Distance compression (see [`SpatialView::compress_beyond`]): returns the
/// drawn point and the scale factor applied.
pub fn compress(p: [f64; 3], eye: [f64; 3], r: f64) -> ([f64; 3], f64) {
    let d3 = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
    let d = (d3[0] * d3[0] + d3[1] * d3[1] + d3[2] * d3[2]).sqrt();
    if r <= 0.0 || d <= r || !d.is_finite() {
        return (p, 1.0);
    }
    let f = r * (1.0 + (d / r).ln()) / d;
    (
        [eye[0] + d3[0] * f, eye[1] + d3[1] * f, eye[2] + d3[2] * f],
        f,
    )
}

/// Presentation transform of one spatial entity: translation (metres from
/// the `camera_sector` origin), rotation (normalized lerp of the previous
/// and current global rotations, shortest arc) and uniform scale, after the
/// size floor and distance compression of `view`.
pub fn spatial_item(
    prev: Option<&TransformA>,
    cur: &TransformA,
    alpha: f32,
    camera_sector: [i64; 3],
    view: &SpatialView,
) -> ([f32; 3], [f32; 4], f32) {
    let a = clamp_alpha(alpha);
    let t = sector_relative(prev.map(|p| p.pos), cur.pos, alpha, camera_sector);
    let to = |q: QuatA| q.raw().map(f64::from);
    let c = to(cur.rot);
    let mut p = prev.map_or(c, |p| to(p.rot));
    if p.iter().zip(c).map(|(x, y)| x * y).sum::<f64>() < 0.0 {
        p = p.map(|x| -x);
    }
    let mut q = [0f64; 4];
    for k in 0..4 {
        q[k] = p[k] + (c[k] - p[k]) * a;
    }
    let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    let rot = if n > 0.0 {
        q.map(|x| (x / n) as f32)
    } else {
        IDENTITY_ROTATION
    };
    let sc = f64::from(cur.scale.raw());
    let sp = prev.map_or(sc, |p| f64::from(p.scale.raw()));
    let mut scale = (sp + (sc - sp) * a) / 65536.0;
    let eye = view.eye.map(f64::from);
    let d = ((t[0] - eye[0]).powi(2) + (t[1] - eye[1]).powi(2) + (t[2] - eye[2]).powi(2)).sqrt();
    scale = scale.max(f64::from(view.min_scale_per_metre) * d);
    let (t, f) = compress(t, eye, f64::from(view.compress_beyond));
    (t.map(|v| v as f32), rot, (scale * f) as f32)
}

fn clamp_alpha(alpha: f32) -> f64 {
    if alpha.is_finite() {
        f64::from(alpha.clamp(0.0, 1.0))
    } else {
        1.0
    }
}

/// Number of spatial entities of `state` that `view` draws.
pub(crate) fn spatial_item_count(state: &WorldState, view: &SpatialView) -> usize {
    state
        .spatial_entities()
        .filter(|(_, s)| view.styles.iter().any(|st| st.kind == s.kind))
        .count()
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
        })
        && p.spatial.as_ref().is_none_or(|v| {
            finite(&v.eye)
                && v.min_scale_per_metre.is_finite()
                && v.min_scale_per_metre >= 0.0
                && v.compress_beyond.is_finite()
                && v.compress_beyond >= 0.0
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
/// `packet_len(entities.len() + spatial + extra, lights)` bytes long. Every
/// byte is written (reserved fields as zero). Items: Presentation-system
/// entity items, then spatial items (canonical order), then extra items.
pub(crate) fn encode(
    out: &mut [u8],
    p: &PacketParams,
    entities: &[(EntityId, Vec3)],
    current: &WorldState,
    previous: &WorldState,
) {
    let n_spatial = p
        .spatial
        .as_ref()
        .map_or(0, |v| spatial_item_count(current, v));
    let items = entities.len() + n_spatial + p.extra_items.len();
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
    let mut next = entities.len();
    if let Some(view) = &p.spatial {
        for (id, sp) in current.spatial_entities() {
            let Some(style) = view.styles.iter().find(|st| st.kind == sp.kind) else {
                continue;
            };
            let prev = previous.spatial(id).ok().map(|s| *s.global());
            let (translation, rotation, s) =
                spatial_item(prev.as_ref(), sp.global(), p.alpha, p.camera_sector, view);
            let item = RenderItem {
                mesh: style.mesh,
                material: style.material,
                translation,
                rotation,
                scale: [s; 3],
            };
            w.item(item0 + next * stride, &item);
            next += 1;
        }
    }
    for (i, it) in p.extra_items.iter().enumerate() {
        w.item(item0 + (next + i) * stride, it);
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
