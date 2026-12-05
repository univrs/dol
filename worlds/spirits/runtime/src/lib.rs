//! Shared world Spirit runtime (RFC 0003 P5).
//!
//! A world Spirit implements [`Content`] (its manifest, systems, record →
//! kernel input mapping, resources and packet) and invokes
//! [`export_spirit!`] once. The [`Runtime`] provides the rest of the
//! `world.core.v1` contract:
//!
//! * [`spirit`]: the guest-owned §3.5 fixed-step loop inside `frame()`,
//!   input polling, logging, replay, snapshot/restore, packet submission,
//!   capability-failure behaviour.
//! * [`input`]: `host_input_poll` decoding, HID usage IDs, held keys.
//! * [`log`]: the `VCIL` kernel-input log (v1 and v2).
//! * [`replay`]: headless replay of a log (native hosts and tests).
//! * [`inspect`]: the InspectorFrame v1 encoder.
//! * [`mesh`]: MeshDesc/MaterialDesc builders (cube, ground, icosphere).
//! * [`camera`]: the cube's orbit camera; [`godcam`]: the God's-eye
//!   camera over sectors.
//! * `wasm` (wasm32 only): the `vudo_world_v1` imports.
//!
//! See `README.md`, "How to write a new world Spirit".

#![deny(missing_docs)]

pub mod camera;
mod export;
pub mod fake;
pub mod godcam;
pub mod host;
pub mod input;
pub mod inspect;
pub mod log;
pub mod mesh;
pub mod replay;
pub mod spirit;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use host::{Gpu, Imports};
pub use input::{Event, Keys};
pub use log::LogRecord;
pub use spirit::{Content, Runtime};

/// `vudo_world_v1` status codes used by guests (TOML `status_codes`).
pub mod status {
    /// Operation completed.
    pub const SUCCESS: i32 = 0;
    /// Capability exists but is not granted.
    pub const CAPABILITY_DENIED: i32 = -1;
    /// Invalid argument.
    pub const INVALID_ARGUMENT: i32 = -2;
    /// Host cannot currently provide the resource.
    pub const RESOURCE_UNAVAILABLE: i32 = -3;
    /// Unsupported record, profile or kernel version.
    pub const VERSION_MISMATCH: i32 = -5;
    /// Guest-side failure (kernel tick or frame failure, not initialized).
    pub const INTERNAL_ERROR: i32 = -6;
    /// Output capacity is insufficient.
    pub const BUFFER_TOO_SMALL: i32 = -8;
    /// No such entity (`set_focus`).
    pub const NOT_FOUND: i32 = -10;
}
