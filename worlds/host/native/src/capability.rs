//! Capability families, the five §11.1 states, and per-instance policy.

use std::collections::HashMap;

use crate::status::{Status, CAPABILITY_DENIED, RESOURCE_UNAVAILABLE};

/// A `vudo_world_v1` capability family (§10.3 plus `world.core.v1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// `world.core.v1`: discovery. Always granted.
    Core,
    /// `world.time.v1`.
    Time,
    /// `world.input.v1`.
    Input,
    /// `world.render.v1`.
    Render,
    /// `world.physics.v1`.
    Physics,
    /// `world.asset.v1`.
    Asset,
    /// `world.storage.v1`.
    Storage,
    /// `world.identity.v1`.
    Identity,
    /// `world.network.v1`.
    Network,
    /// `world.sound.v1` (RFC 0010): playback of the sound events a world
    /// records. No imports.
    Sound,
}

impl Family {
    /// All families, in ABI TOML order.
    pub const ALL: [Family; 10] = [
        Family::Core,
        Family::Time,
        Family::Input,
        Family::Render,
        Family::Physics,
        Family::Asset,
        Family::Storage,
        Family::Identity,
        Family::Network,
        Family::Sound,
    ];

    /// The name passed to `host_capability_query` (no version suffix).
    pub fn query_name(self) -> &'static str {
        match self {
            Family::Core => "world.core",
            Family::Time => "world.time",
            Family::Input => "world.input",
            Family::Render => "world.render",
            Family::Physics => "world.physics",
            Family::Asset => "world.asset",
            Family::Storage => "world.storage",
            Family::Identity => "world.identity",
            Family::Network => "world.network",
            Family::Sound => "world.sound",
        }
    }

    /// The versioned family name used in the ABI TOML.
    pub fn abi_name(self) -> String {
        format!("{}.v1", self.query_name())
    }

    /// Parses a versioned (`world.render.v1`) or query (`world.render`) name.
    pub fn from_name(name: &str) -> Option<Family> {
        let stem = name.strip_suffix(".v1").unwrap_or(name);
        Family::ALL.into_iter().find(|f| f.query_name() == stem)
    }

    /// Whether this native reference host implements the family.
    ///
    /// Physics and identity are registered but not implemented; storage has
    /// no v1 functions yet; this host plays no sound.
    pub fn native_implements(self) -> bool {
        !matches!(
            self,
            Family::Physics | Family::Storage | Family::Identity | Family::Sound
        )
    }
}

/// A §11.1 capability state, with its wire code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CapState {
    /// Only written by a failed query.
    Unknown = 0,
    /// Known to the ABI; no implementation on this host.
    Registered = 1,
    /// Implemented; policy undecided.
    Implemented = 2,
    /// Guest may use it.
    Granted = 3,
    /// Policy rejected it.
    Denied = 4,
    /// Implemented, but the host cannot currently provide it.
    Unavailable = 5,
}

impl CapState {
    /// Every state with its ABI name.
    pub const ALL: [(CapState, &'static str); 6] = [
        (CapState::Unknown, "UNKNOWN"),
        (CapState::Registered, "REGISTERED"),
        (CapState::Implemented, "IMPLEMENTED"),
        (CapState::Granted, "GRANTED"),
        (CapState::Denied, "DENIED"),
        (CapState::Unavailable, "UNAVAILABLE"),
    ];

    /// What a call in this state returns: `Ok` = proceed.
    pub fn gate(self) -> Status<()> {
        match self {
            CapState::Granted => Ok(()),
            CapState::Implemented | CapState::Denied => Err(CAPABILITY_DENIED),
            CapState::Registered | CapState::Unavailable => Err(RESOURCE_UNAVAILABLE),
            CapState::Unknown => Err(crate::status::NOT_FOUND),
        }
    }
}

/// A policy decision for one family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Not decided (e.g. user prompt not answered yet).
    Undecided,
    /// Allowed.
    Granted,
    /// Rejected.
    Denied,
}

/// Per-instance capability policy. `world.core.v1` ignores it.
#[derive(Debug, Clone)]
pub struct CapabilityPolicy {
    default: Decision,
    per_family: HashMap<Family, Decision>,
}

impl CapabilityPolicy {
    /// Every family granted.
    pub fn grant_all() -> Self {
        Self::with_default(Decision::Granted)
    }

    /// Every family undecided.
    pub fn undecided() -> Self {
        Self::with_default(Decision::Undecided)
    }

    /// Every family denied.
    pub fn deny_all() -> Self {
        Self::with_default(Decision::Denied)
    }

    fn with_default(default: Decision) -> Self {
        Self {
            default,
            per_family: HashMap::new(),
        }
    }

    /// Sets one family's decision.
    pub fn set(&mut self, family: Family, decision: Decision) {
        self.per_family.insert(family, decision);
    }

    /// Builder form of [`CapabilityPolicy::set`].
    pub fn with(mut self, family: Family, decision: Decision) -> Self {
        self.set(family, decision);
        self
    }

    /// The decision for `family`.
    pub fn decision(&self, family: Family) -> Decision {
        if family == Family::Core {
            return Decision::Granted;
        }
        *self.per_family.get(&family).unwrap_or(&self.default)
    }
}

/// Effective state, using the precedence documented in the ABI TOML:
/// not implemented, then denied, then unavailable, then granted.
pub fn effective_state(
    family: Family,
    implemented: bool,
    unavailable: bool,
    decision: Decision,
) -> CapState {
    if family == Family::Core {
        return CapState::Granted;
    }
    if !implemented {
        return CapState::Registered;
    }
    match decision {
        Decision::Denied => CapState::Denied,
        _ if unavailable => CapState::Unavailable,
        Decision::Granted => CapState::Granted,
        Decision::Undecided => CapState::Implemented,
    }
}
