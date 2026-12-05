//! Effect intents and the host-side sink (RFC 0.2.2 §3.3).
//!
//! Effects are staged inside the candidate transaction and handed to an
//! [`EffectSink`] only after the tick commits.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use crate::ids::{BranchId, InstanceId, SnapshotId};

/// Effect class (§3.3). The `u8` code is the stable wire value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum EffectClass {
    /// Best-effort after commit.
    Presentation = 1,
    /// Host-mediated device request.
    Device = 2,
    /// Durable commit protocol.
    Storage = 3,
    /// Idempotent outbox.
    Network = 4,
    /// Host-mediated identity operation.
    Identity = 5,
    /// Separate authorization/transaction protocol.
    Economic = 6,
}

/// Stable effect identifier: `(InstanceId, BranchId, WorldTick, EffectSequence)`.
/// The derived ordering is lexicographic in that field order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId {
    /// Instance that produced the effect.
    pub instance: InstanceId,
    /// Branch that produced the effect.
    pub branch: BranchId,
    /// Committed tick that produced the effect.
    pub tick: u64,
    /// Zero-based staging order within the tick.
    pub sequence: u32,
}

/// One staged external effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectIntent {
    /// Stable identifier.
    pub id: EffectId,
    /// Class.
    pub class: EffectClass,
    /// Opaque payload (v1: a single `u64`).
    pub payload: u64,
}

/// Proof-of-commit handed to the sink alongside every effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommitRecord {
    /// Committed tick.
    pub tick: u64,
    /// Execution epoch at commit.
    pub epoch: u64,
    /// Committed state hash.
    pub hash: SnapshotId,
}

/// Host failure while publishing an effect. Never rolls back committed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkError;

/// Host boundary receiving committed effects.
pub trait EffectSink {
    /// Publish one effect from the committed tick described by `commit`.
    fn publish(&mut self, commit: &CommitRecord, effect: &EffectIntent) -> Result<(), SinkError>;
}

/// Reference idempotent outbox keyed by [`EffectId`]. A repeated id is
/// acknowledged without being executed again.
#[derive(Clone, Debug, Default)]
pub struct Outbox {
    /// Effects executed exactly once, by id.
    pub delivered: BTreeMap<EffectId, EffectIntent>,
    /// Number of suppressed duplicate deliveries.
    pub duplicates: u64,
}

impl EffectSink for Outbox {
    fn publish(&mut self, _commit: &CommitRecord, effect: &EffectIntent) -> Result<(), SinkError> {
        match self.delivered.entry(effect.id) {
            Entry::Occupied(_) => self.duplicates += 1,
            Entry::Vacant(v) => {
                v.insert(*effect);
            }
        }
        Ok(())
    }
}
