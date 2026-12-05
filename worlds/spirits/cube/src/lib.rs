//! Cube Spirit — RFC 0003 Phase P4 "Minimal presentation: cube, camera,
//! input".
//!
//! A `vudo_world_v1` guest around the Track A [`world_kernel`]:
//!
//! * [`sim`]: the authoritative world (manifest, the cube, WASD → the
//!   kernel's `SetVelocity` command) and headless [`sim::replay`].
//! * [`log`]: the kernel-input log (`VCIL` v1), one record per committed
//!   tick.
//! * [`input`]: HID key state → quantized velocity (Profile A input).
//! * [`camera`]: orbit camera (Profile B, f32, never authoritative).
//! * [`mesh`]: MeshDesc / MaterialDesc v1 records for the cube and ground.
//! * [`spirit`]: the host-agnostic guest logic behind the exports
//!   (frame loop, packet submission, capability failures).
//! * `wasm` (wasm32 only): the imports and the `world.core.v1` exports.
//!
//! See `README.md` for the export list, the log format and the build.

#![deny(missing_docs)]

pub mod camera;
pub mod input;
pub mod log;
pub mod mesh;
pub mod sim;
pub mod spirit;

#[cfg(target_arch = "wasm32")]
mod wasm;

/// `vudo_world_v1` status codes used by the guest (TOML `status_codes`).
pub mod status {
    /// Operation completed.
    pub const SUCCESS: i32 = 0;
    /// Capability exists but is not granted.
    pub const CAPABILITY_DENIED: i32 = -1;
    /// Invalid argument.
    pub const INVALID_ARGUMENT: i32 = -2;
    /// Host cannot currently provide the resource.
    pub const RESOURCE_UNAVAILABLE: i32 = -3;
    /// Guest-side failure (kernel tick or frame failure, not initialized).
    pub const INTERNAL_ERROR: i32 = -6;
    /// Output capacity is insufficient.
    pub const BUFFER_TOO_SMALL: i32 = -8;
}
