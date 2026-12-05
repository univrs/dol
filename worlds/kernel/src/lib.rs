//! World Kernel v1 — Track A reference implementation of RFC 0.2.2 Phase P1:
//! headless, deterministic, restorable.
//!
//! This crate is the oracle a later DOL→WASM kernel (Track B) must match on
//! the shared fixtures in `worlds/conformance/`. Byte layouts, hash inputs,
//! and arithmetic decisions are specified in `SPEC.md`.
//!
//! Authoritative code uses no floating point. The only floats are in
//! [`render`], the Profile B RenderPacket encoder (RFC 0003 §4.1), which
//! reads committed state and never writes it.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod arena;
pub mod effects;
pub mod fixed;
pub mod ids;
pub mod kernel;
pub mod manifest;
pub mod render;
pub mod rng;
pub mod schedule;
pub mod snapshot;
pub mod spatial;
pub mod systems;

pub use arena::{Arena, ArenaError, ArenaLayout, LayoutError, Lifetime};
pub use effects::{
    CommitRecord, EffectClass, EffectId, EffectIntent, EffectSink, Outbox, SinkError,
};
pub use fixed::{ArithError, Fixed, Vec3};
pub use ids::{BranchId, EntityId, HostId, InstanceId, SnapshotId, WorldId};
pub use kernel::{
    Body, Command, EntityError, FailureRecord, FrameError, HotPathCapacities, InitError,
    InputError, InputRecord, PresentationFrame, System, SystemFn, TickCtx, TickError, TickReport,
    World, WorldState,
};
pub use manifest::SpatialConfig;
pub use manifest::{Budgets, ManifestError, WorldManifest};
pub use render::{EntityStyle, PacketParams, RenderItem, RenderLight};
pub use schedule::{Access, Phase, ScheduleError, SystemDecl};
pub use snapshot::RestoreError;
pub use spatial::{QuatA, Spatial, SpatialError, TransformA, WorldPosA};
