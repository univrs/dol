//! Minimal WorldManifest with §6.6 budgets and its canonical encoding.
//!
//! The canonical encoding is a fixed little-endian layout (see `SPEC.md` §2);
//! deterministic CBOR (§9.3) is deferred. There are no optional fields, no
//! defaults, and no unknown fields: every field is always encoded.

use crate::fixed::{Fixed, Vec3};
use crate::ids::{tagged_hash, WorldId, MANIFEST_TAG};

/// Manifest record magic.
pub const MANIFEST_MAGIC: [u8; 4] = *b"VWMF";
/// Manifest record major version.
pub const MANIFEST_MAJOR: u16 = 1;
/// Manifest record minor version without the spatial extension.
pub const MANIFEST_MINOR: u16 = 0;
/// Manifest record minor version with the spatial extension (1.1).
pub const MANIFEST_MINOR_SPATIAL: u16 = 1;
/// Profile A (fixed-point Q16.16, SplitMix64, SHA-256) identifier.
pub const PROFILE_A_ID: u32 = 1;
/// Profile A version.
pub const PROFILE_A_VERSION: u32 = 1;
/// Profile A fixed simulation rate.
pub const TICK_RATE_HZ: u32 = 60;
/// Maximum name length in UTF-8 bytes.
pub const MAX_NAME_BYTES: usize = 64;
/// Hard ceiling on `max_entities` accepted by kernel v1.
pub const MAX_ENTITIES_LIMIT: u32 = 1 << 20;
/// Largest permitted `bounds` (16384.0). Keeps `position + velocity` far from
/// Q16.16 overflow.
pub const MAX_BOUNDS: Fixed = Fixed::from_raw(16384 << 16);
/// Per-axis speed limit for Profile A bodies (4.0 units per tick).
pub const MAX_SPEED: Fixed = Fixed::from_raw(4 << 16);
/// Size of the fixed part of the encoded manifest.
pub const MANIFEST_FIXED_LEN: usize = 100;

/// Memory and execution budgets (§6.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budgets {
    /// Initial WASM memory pages (64 KiB each).
    pub initial_wasm_pages: u32,
    /// Persistent arena capacity in bytes.
    pub persistent_arena_bytes: u32,
    /// Simulation arena capacity in bytes.
    pub simulation_arena_bytes: u32,
    /// Frame arena capacity in bytes.
    pub frame_arena_bytes: u32,
    /// Maximum live entities. Enforced by the kernel.
    pub max_entities: u32,
    /// Maximum live components (2 per live entity in v1). Enforced.
    pub max_components: u32,
    /// Maximum staged effects per tick. Enforced.
    pub max_staged_effects: u32,
    /// Maximum render items (host-side; declared only).
    pub max_render_items: u32,
    /// Maximum lights (host-side; declared only).
    pub max_lights: u32,
    /// Maximum uploads per frame (host-side; declared only).
    pub max_uploads_per_frame: u32,
    /// Maximum fuel (abstract ops) per tick. Enforced.
    pub max_fuel_per_tick: u64,
}

/// Immutable world definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldManifest {
    /// Human-readable name, UTF-8, at most 64 bytes.
    pub name: String,
    /// Execution profile identifier.
    pub profile_id: u32,
    /// Execution profile version.
    pub profile_version: u32,
    /// Authoritative tick rate (must be 60 for Profile A v1).
    pub tick_rate_hz: u32,
    /// Host catch-up limit (§3.5), at least 1.
    pub max_catchup_steps: u32,
    /// Budgets.
    pub budgets: Budgets,
    /// World law: every live position component lies in `[-bounds, bounds]`.
    pub bounds: Fixed,
    /// Initial gravity resource (per-tick velocity delta).
    pub gravity: Vec3,
    /// Initial PRNG state.
    pub rng_seed: u64,
    /// Spatial extension (RFC 0003 §12, `SPEC.md` §10). `None` encodes the
    /// manifest as record 1.0, byte-identical to kernel 1.0; `Some` encodes
    /// record 1.1 and enables spatial components (snapshot 1.1).
    pub spatial: Option<SpatialConfig>,
}

/// Manifest 1.1 spatial extension. Appended after the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialConfig {
    /// Longest permitted parent chain: a root has depth 0, its child depth
    /// 1, and so on. `1..=MAX_HIERARCHY_DEPTH_LIMIT` (32).
    pub max_hierarchy_depth: u32,
}

/// Size of the manifest 1.1 spatial extension block.
pub const MANIFEST_SPATIAL_LEN: usize = 8;

/// Manifest validation failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// Unknown profile id or version.
    UnsupportedProfile,
    /// Tick rate is not 60 Hz.
    UnsupportedTickRate,
    /// `max_catchup_steps` is zero.
    InvalidCatchup,
    /// Name exceeds 64 bytes.
    NameTooLong,
    /// Arena capacities exceed `initial_wasm_pages * 65536`, or pages > 65536.
    ArenasExceedMemory,
    /// `max_entities` exceeds [`MAX_ENTITIES_LIMIT`].
    TooManyEntities,
    /// `bounds` is not in `(0, MAX_BOUNDS]`.
    InvalidBounds,
    /// A gravity component exceeds [`MAX_SPEED`].
    InvalidGravity,
    /// `max_hierarchy_depth` is 0 or above the kernel limit (32).
    InvalidHierarchyDepth,
}

impl WorldManifest {
    /// Validate the manifest (Appendix B `validate_manifest`).
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.profile_id != PROFILE_A_ID || self.profile_version != PROFILE_A_VERSION {
            return Err(ManifestError::UnsupportedProfile);
        }
        if self.tick_rate_hz != TICK_RATE_HZ {
            return Err(ManifestError::UnsupportedTickRate);
        }
        if self.max_catchup_steps == 0 {
            return Err(ManifestError::InvalidCatchup);
        }
        if self.name.len() > MAX_NAME_BYTES {
            return Err(ManifestError::NameTooLong);
        }
        let b = &self.budgets;
        let arenas = b.persistent_arena_bytes as u64
            + b.simulation_arena_bytes as u64
            + b.frame_arena_bytes as u64;
        if b.initial_wasm_pages > 65536 || arenas > b.initial_wasm_pages as u64 * 65536 {
            return Err(ManifestError::ArenasExceedMemory);
        }
        if b.max_entities > MAX_ENTITIES_LIMIT {
            return Err(ManifestError::TooManyEntities);
        }
        if self.bounds <= Fixed::ZERO || self.bounds > MAX_BOUNDS {
            return Err(ManifestError::InvalidBounds);
        }
        if !self.gravity.within(MAX_SPEED) {
            return Err(ManifestError::InvalidGravity);
        }
        if let Some(c) = self.spatial {
            if c.max_hierarchy_depth == 0
                || c.max_hierarchy_depth > crate::spatial::MAX_HIERARCHY_DEPTH_LIMIT
            {
                return Err(ManifestError::InvalidHierarchyDepth);
            }
        }
        Ok(())
    }

    /// Canonical encoding (`SPEC.md` §2). Call [`validate`](Self::validate) first;
    /// the name length is encoded as `u16`.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let b = &self.budgets;
        let mut out = Vec::with_capacity(MANIFEST_FIXED_LEN + self.name.len());
        out.extend_from_slice(&MANIFEST_MAGIC);
        out.extend_from_slice(&MANIFEST_MAJOR.to_le_bytes());
        let minor = if self.spatial.is_some() {
            MANIFEST_MINOR_SPATIAL
        } else {
            MANIFEST_MINOR
        };
        out.extend_from_slice(&minor.to_le_bytes());
        for v in [
            self.profile_id,
            self.profile_version,
            self.tick_rate_hz,
            self.max_catchup_steps,
            b.initial_wasm_pages,
            b.persistent_arena_bytes,
            b.simulation_arena_bytes,
            b.frame_arena_bytes,
            b.max_entities,
            b.max_components,
            b.max_staged_effects,
            b.max_render_items,
            b.max_lights,
            b.max_uploads_per_frame,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&b.max_fuel_per_tick.to_le_bytes());
        for v in [self.bounds, self.gravity.x, self.gravity.y, self.gravity.z] {
            out.extend_from_slice(&v.raw().to_le_bytes());
        }
        out.extend_from_slice(&self.rng_seed.to_le_bytes());
        out.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // reserved
        debug_assert_eq!(out.len(), MANIFEST_FIXED_LEN);
        out.extend_from_slice(self.name.as_bytes());
        if let Some(c) = self.spatial {
            out.extend_from_slice(&c.max_hierarchy_depth.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // reserved
        }
        out
    }

    /// `WorldId = SHA-256("vudo.world.manifest.v1" || 0x00 || canonical_bytes)`.
    pub fn world_id(&self) -> WorldId {
        WorldId(tagged_hash(MANIFEST_TAG, &[&self.canonical_bytes()]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> WorldManifest {
        WorldManifest {
            name: "m".into(),
            profile_id: PROFILE_A_ID,
            profile_version: PROFILE_A_VERSION,
            tick_rate_hz: 60,
            max_catchup_steps: 4,
            budgets: Budgets {
                initial_wasm_pages: 16,
                persistent_arena_bytes: 65536,
                simulation_arena_bytes: 65536,
                frame_arena_bytes: 65536,
                max_entities: 8,
                max_components: 16,
                max_staged_effects: 4,
                max_render_items: 8,
                max_lights: 1,
                max_uploads_per_frame: 1,
                max_fuel_per_tick: 1000,
            },
            bounds: Fixed::from_raw(10 << 16),
            gravity: Vec3::ZERO,
            rng_seed: 7,
            spatial: None,
        }
    }

    #[test]
    fn layout_offsets() {
        let m = sample();
        let b = m.canonical_bytes();
        assert_eq!(b.len(), 101);
        assert_eq!(&b[0..4], b"VWMF");
        assert_eq!(&b[4..8], &[1, 0, 0, 0]);
        assert_eq!(&b[40..44], &8u32.to_le_bytes()); // max_entities
        assert_eq!(&b[64..72], &1000u64.to_le_bytes()); // fuel
        assert_eq!(&b[72..76], &(10i32 << 16).to_le_bytes()); // bounds
        assert_eq!(&b[88..96], &7u64.to_le_bytes()); // seed
        assert_eq!(&b[96..100], &[1, 0, 0, 0]); // name len, reserved
        assert_eq!(b[100], b'm');
    }

    #[test]
    fn every_field_changes_world_id() {
        let base = sample().world_id();
        let mut m = sample();
        m.rng_seed = 8;
        assert_ne!(m.world_id(), base);
        let mut m = sample();
        m.budgets.max_fuel_per_tick = 1001;
        assert_ne!(m.world_id(), base);
        assert_eq!(sample().world_id(), base);
    }

    #[test]
    fn validation() {
        assert_eq!(sample().validate(), Ok(()));
        let mut m = sample();
        m.tick_rate_hz = 30;
        assert_eq!(m.validate(), Err(ManifestError::UnsupportedTickRate));
        let mut m = sample();
        m.budgets.frame_arena_bytes = 16 * 65536;
        assert_eq!(m.validate(), Err(ManifestError::ArenasExceedMemory));
        let mut m = sample();
        m.bounds = Fixed::ZERO;
        assert_eq!(m.validate(), Err(ManifestError::InvalidBounds));
        let mut m = sample();
        m.name = "x".repeat(65);
        assert_eq!(m.validate(), Err(ManifestError::NameTooLong));
        let mut m = sample();
        m.profile_version = 2;
        assert_eq!(m.validate(), Err(ManifestError::UnsupportedProfile));
        let mut m = sample();
        m.budgets.max_entities = MAX_ENTITIES_LIMIT + 1;
        assert_eq!(m.validate(), Err(ManifestError::TooManyEntities));
        let mut m = sample();
        m.gravity = Vec3::from_raw(0, 5 << 16, 0);
        assert_eq!(m.validate(), Err(ManifestError::InvalidGravity));
        let mut m = sample();
        m.max_catchup_steps = 0;
        assert_eq!(m.validate(), Err(ManifestError::InvalidCatchup));
    }
}
