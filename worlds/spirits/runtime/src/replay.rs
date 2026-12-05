//! Headless replay of a `VCIL` log, without any host or capability: the
//! resulting `World::state_hash()` and `snapshot()` equal the recording
//! guest's.

use world_kernel::snapshot::RestoreError;
use world_kernel::{TickError, World};

use crate::log::{self, LogError};
use crate::spirit::{apply, Content};

/// Headless replay failure.
#[derive(Debug, PartialEq, Eq)]
pub enum ReplayError {
    /// The log bytes are malformed (see [`log::decode`]).
    Log(LogError),
    /// The log was recorded for a different world.
    WrongWorld,
    /// The start snapshot does not restore.
    Snapshot(RestoreError),
    /// Record `index` is not for the next tick.
    TickGap {
        /// Record index.
        index: usize,
    },
    /// The kernel rejected record `index`.
    Tick {
        /// Record index.
        index: usize,
        /// Kernel error.
        error: TickError,
    },
}

/// Replay a log recorded from `init` on a fresh world.
pub fn replay<C: Content>(bytes: &[u8]) -> Result<World, ReplayError> {
    replay_from::<C>(None, bytes)
}

/// Replay a log on a fresh world, first restoring `snapshot` if given (a
/// log recorded after a `restore` starts at that snapshot's tick + 1).
pub fn replay_from<C: Content>(
    snapshot: Option<&[u8]>,
    bytes: &[u8],
) -> Result<World, ReplayError> {
    let d = log::decode(bytes).map_err(ReplayError::Log)?;
    let mut world = C::new_world();
    if d.world_id != world.world_id() {
        return Err(ReplayError::WrongWorld);
    }
    if let Some(s) = snapshot {
        world.restore(s).map_err(ReplayError::Snapshot)?;
    }
    for (index, rec) in d.records.iter().enumerate() {
        if rec.tick != world.tick() + 1 {
            return Err(ReplayError::TickGap { index });
        }
        apply::<C>(&mut world, rec).map_err(|error| ReplayError::Tick { index, error })?;
    }
    Ok(world)
}
