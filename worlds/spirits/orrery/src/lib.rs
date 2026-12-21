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
//! * [`world_dol`]: the world definition, generated from `world.dol`
//!   (manifest, budgets, kinds, the planet catalogue, belt and look tables).
//!
//! See `README.md` for the controls, exports and build.

#![deny(missing_docs)]

pub mod content;
pub mod world;

/// The orrery as declared in `world.dol` (RFC 0004 D0): consts generated
/// by `build.rs`. Edit `world.dol`, not this module.
pub mod world_dol {
    use crate::world::Planet;
    include!(concat!(env!("OUT_DIR"), "/world_dol.rs"));
}

pub use spirit_runtime::status;

/// Headless replay of a `VCIL` orrery log (v2, or v3 with event records).
pub fn replay(log: &[u8]) -> Result<world_kernel::World, spirit_runtime::replay::ReplayError> {
    spirit_runtime::replay::replay::<content::Orrery>(log)
}

spirit_runtime::export_spirit!(crate::content::Orrery);
