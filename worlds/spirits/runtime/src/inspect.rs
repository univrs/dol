//! InspectorFrame v1: a presentation-only, little-endian dump of every live
//! entity's global transform (exported through `inspect()` /
//! `inspect_ptr()`). Building it never touches authoritative state.
//!
//! ```text
//! Header (64 bytes)
//!   0  u32     magic "VINS"
//!   4  u16     version = 1
//!   6  u16     record_size = 80
//!   8  u32     count
//!  12  u32     reserved = 0
//!  16  u64     tick              committed world tick
//!  24  i64[3]  camera_sector
//!  48  i32[3]  camera_local      Q16.16
//!  60  u32     reserved = 0
//! Record (80 bytes, canonical entity order)
//!   0  u32     index
//!   4  u32     generation
//!   8  u32     parent_index      0xFFFFFFFF = root
//!  12  u32     kind              spatial kind (see [`KIND_BODY`])
//!  16  i64[3]  sector            global
//!  40  i32[3]  local             global, Q16.16
//!  52  i32     scale             global, Q16.16
//!  56  i32[4]  rot               global, xyzw, Q2.30 (O2)
//!  72  u32     flags             FOCUS | SPINNING
//!  76  u32     reserved = 0
//! ```
//!
//! An entity without a spatial component (e.g. the cube) is reported with
//! kind [`KIND_BODY`], sector 0, its body position as `local`, scale 1 and
//! the identity rotation.

use world_kernel::spatial::{QUAT_ONE, ROOT_INDEX};
use world_kernel::{EntityId, WorldPosA, WorldState};

/// Magic.
pub const MAGIC: [u8; 4] = *b"VINS";
/// Version.
pub const VERSION: u16 = 1;
/// Header bytes.
pub const HEADER_BYTES: usize = 64;
/// Record bytes.
pub const RECORD_BYTES: usize = 80;
/// Kind reported for an entity that has no spatial component.
pub const KIND_BODY: u32 = 0;

/// Record flags.
pub mod flags {
    /// The presentation camera follows this entity (`set_focus`).
    pub const FOCUS: u32 = 1;
    /// The entity has a non-zero spin rate.
    pub const SPINNING: u32 = 2;
}

/// Encode an InspectorFrame into `out` (cleared first).
pub fn encode(out: &mut Vec<u8>, state: &WorldState, camera: WorldPosA, focus: Option<EntityId>) {
    out.clear();
    let count = state.live_count();
    out.reserve(HEADER_BYTES + RECORD_BYTES * count);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(RECORD_BYTES as u16).to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&state.tick().to_le_bytes());
    for s in camera.sector {
        out.extend_from_slice(&s.to_le_bytes());
    }
    for l in camera.local {
        out.extend_from_slice(&l.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    for (id, body) in state.entities() {
        let sp = state.spatial(id).ok();
        let (parent, kind, sector, local, scale, rot, spin) = match sp {
            Some(sp) => {
                let g = sp.global();
                (
                    sp.parent().map_or(ROOT_INDEX, |p| p.index),
                    sp.kind,
                    g.pos.sector,
                    g.pos.local,
                    g.scale.raw(),
                    g.rot.raw(),
                    sp.spin_rate != 0,
                )
            }
            None => {
                let p = body.position;
                (
                    ROOT_INDEX,
                    KIND_BODY,
                    [0; 3],
                    [p.x.raw(), p.y.raw(), p.z.raw()],
                    1 << 16,
                    [0, 0, 0, QUAT_ONE],
                    false,
                )
            }
        };
        let mut f = 0;
        if focus == Some(id) {
            f |= flags::FOCUS;
        }
        if spin {
            f |= flags::SPINNING;
        }
        out.extend_from_slice(&id.index.to_le_bytes());
        out.extend_from_slice(&id.generation.to_le_bytes());
        out.extend_from_slice(&parent.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        for s in sector {
            out.extend_from_slice(&s.to_le_bytes());
        }
        for l in local {
            out.extend_from_slice(&l.to_le_bytes());
        }
        out.extend_from_slice(&scale.to_le_bytes());
        for r in rot {
            out.extend_from_slice(&r.to_le_bytes());
        }
        out.extend_from_slice(&f.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    debug_assert_eq!(out.len(), HEADER_BYTES + RECORD_BYTES * count);
}
