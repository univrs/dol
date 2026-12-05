//! Cube Spirit — RFC 0003 Phase P4 "Minimal presentation: cube, camera,
//! input", on the shared Spirit runtime since P5.
//!
//! A `vudo_world_v1` guest around the Track A [`world_kernel`]:
//!
//! * [`sim`]: the authoritative world (manifest, the cube, WASD → the
//!   kernel's `SetVelocity` command) and headless [`sim::replay`].
//! * [`input`]: HID key state → quantized velocity (Profile A input).
//! * [`content`]: the [`spirit_runtime::Content`] implementation (orbit
//!   camera, meshes, packet). Everything else (exports, the §3.5 loop,
//!   logging, snapshot/restore/replay, inspector) is the runtime.
//!
//! See `README.md` for the exports, the log format and the build.

#![deny(missing_docs)]

pub mod content;
pub mod input;
pub mod sim;

pub use spirit_runtime::status;

spirit_runtime::export_spirit!(crate::content::Cube);
