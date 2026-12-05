//! Orrery Spirit — RFC 0003 Phase P5 "Spatial: sectors, transforms,
//! movement": the God's-eye showcase world.
//!
//! A `vudo_world_v1` guest on the shared [`spirit_runtime`]:
//!
//! * [`world`]: the authoritative star system (a seeded fixed-point
//!   transform hierarchy spanning sectors out to 1.3·10^9 m), the avatar's
//!   `Move` command, and the manifest.
//! * [`content`]: the God's-eye camera (log zoom 1 m … 10^10 m, orbit, pan
//!   across sectors, follow, top-down view), kind styles and lights.
//!
//! See `README.md` for the controls, exports and build.

#![deny(missing_docs)]

pub mod content;
pub mod world;

pub use spirit_runtime::status;

/// Headless replay of a `VCIL` v2 orrery log.
pub fn replay(log: &[u8]) -> Result<world_kernel::World, spirit_runtime::replay::ReplayError> {
    spirit_runtime::replay::replay::<content::Orrery>(log)
}

spirit_runtime::export_spirit!(crate::content::Orrery);
