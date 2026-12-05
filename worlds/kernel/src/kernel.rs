//! World state and the transactional tick (RFC 0.2.2 §3, Appendix B).

use crate::arena::{Arena, ArenaError, ArenaLayout};
use crate::effects::{CommitRecord, EffectClass, EffectId, EffectIntent, EffectSink};
use crate::fixed::{ArithError, Fixed, Vec3};
use crate::ids::{BranchId, EntityId, InstanceId, SnapshotId, WorldId};
use crate::manifest::{ManifestError, SpatialConfig, WorldManifest, MAX_SPEED};
use crate::render::{self, PacketParams, ABI_MAX_RENDER_ITEMS, ABI_MAX_RENDER_LIGHTS};
use crate::rng::Rng;
use crate::schedule::{build_order, Phase, ScheduleError, SystemDecl};
use crate::snapshot::{self, RestoreError};
use crate::spatial::{
    self, Spatial, SpatialError, TransformA, WorldPosA, MAX_HIERARCHY_DEPTH_LIMIT,
};

/// Accounting size of the world record (tick u64, rng u64, gravity 3×i32,
/// 4 reserved). Alignment 8.
pub const STATE_RECORD_BYTES: u64 = 32;
/// Accounting size of one entity slot record (= snapshot slot record).
/// Alignment 4.
pub const SLOT_RECORD_BYTES: u32 = 36;
/// Extra accounting bytes per slot in a spatial world (= snapshot 1.1
/// spatial record, `SPEC.md` §10.9). Alignment 4.
pub const SPATIAL_RECORD_BYTES: u32 = 136;
/// Id of the HierarchyPropagation system every spatial world must schedule.
pub const PROPAGATE_SYSTEM_ID: &str = "core.hierarchy.propagate";
/// Accounting size of one frozen input record (player 32, sequence u32,
/// command tag u32, payload 24; the tick is implicit). Alignment 8.
pub const INPUT_RECORD_BYTES: u32 = 64;
/// Accounting size of one staged effect (class u8, 7 reserved, payload u64).
/// Alignment 8.
pub const STAGED_EFFECT_BYTES: u64 = 16;
/// RenderPacket v1 header (`vudo-world-v1.toml` `RenderPacket.size`, ABI
/// review 2026-12-05: 184, not the RFC 0002 provisional 176). Alignment 8.
pub const FRAME_HEADER_BYTES: u64 = 184;
/// Alignment of the frame header charge (TOML `RenderPacket.align`).
pub const FRAME_HEADER_ALIGN: u32 = 8;
/// One RenderItem (TOML `RenderItem.size`). Alignment 4, so items follow
/// the 184-byte header with no padding.
pub const RENDER_ITEM_BYTES: u64 = 48;
/// Alignment of render item and render light charges (TOML `align`).
pub const RENDER_ELEMENT_ALIGN: u32 = 4;
pub use crate::render::RENDER_LIGHT_BYTES;

/// Charge one full state image (world record, then `max_entities` slot
/// records of `slot_bytes` each) to `arena`. Returns the address of slot 0.
fn charge_state(arena: &mut Arena, max_entities: u32, slot_bytes: u32) -> Result<u32, ArenaError> {
    arena.alloc(STATE_RECORD_BYTES, 8)?;
    arena.alloc_array(max_entities as u64, slot_bytes, 4)
}

/// Accounting slot record size: 36, plus 136 in a spatial world.
pub fn slot_record_bytes(manifest: &WorldManifest) -> u32 {
    SLOT_RECORD_BYTES
        + if manifest.spatial.is_some() {
            SPATIAL_RECORD_BYTES
        } else {
            0
        }
}

/// The single v1 component pair carried by every live entity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Body {
    /// Position (Q16.16 per axis, sector-local).
    pub position: Vec3,
    /// Velocity in units per tick.
    pub velocity: Vec3,
}

/// One entity slot. Dead slots keep their generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) generation: u32,
    pub(crate) body: Option<Body>,
    /// Spatial component; only on live entities of spatial worlds.
    pub(crate) spatial: Option<Spatial>,
}

/// Entity handle failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityError {
    /// The handle's slot is dead or has a different generation.
    Stale(EntityId),
    /// The slot's generation counter would overflow on despawn.
    GenerationExhausted(EntityId),
}

/// Authoritative world state (the part covered by the hash).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldState {
    pub(crate) tick: u64,
    pub(crate) slots: Vec<Slot>,
    pub(crate) gravity: Vec3,
    pub(crate) rng: Rng,
    /// Manifest spatial configuration (immutable; selects snapshot 1.1).
    pub(crate) spatial: Option<SpatialConfig>,
}

impl WorldState {
    pub(crate) fn initial(manifest: &WorldManifest) -> WorldState {
        WorldState {
            tick: 0,
            slots: Vec::with_capacity(manifest.budgets.max_entities as usize),
            gravity: manifest.gravity,
            rng: Rng::from_state(manifest.rng_seed),
            spatial: manifest.spatial,
        }
    }

    /// Overwrite `self` with `other`, reusing `self`'s slot capacity.
    pub(crate) fn copy_from(&mut self, other: &WorldState) {
        self.tick = other.tick;
        self.slots.clone_from(&other.slots);
        self.gravity = other.gravity;
        self.rng = other.rng;
        self.spatial = other.spatial;
    }

    /// True if the manifest enables spatial components.
    pub fn is_spatial(&self) -> bool {
        self.spatial.is_some()
    }

    /// Spatial component of a live entity. Stale handles are
    /// `Entity(Stale)`; a live entity without one is `NotSpatial`.
    pub fn spatial(&self, id: EntityId) -> Result<&Spatial, TickError> {
        self.body(id)?;
        self.slots[id.index as usize]
            .spatial
            .as_ref()
            .ok_or(TickError::Spatial(SpatialError::NotSpatial(id)))
    }

    /// Mutable spatial component (kind, local transform, spin). The parent
    /// link changes only through [`set_parent`](Self::set_parent) and the
    /// global transform only through HierarchyPropagation.
    pub fn spatial_mut(&mut self, id: EntityId) -> Result<&mut Spatial, TickError> {
        self.body(id)?;
        self.slots[id.index as usize]
            .spatial
            .as_mut()
            .ok_or(TickError::Spatial(SpatialError::NotSpatial(id)))
    }

    /// Live entities with a spatial component, in canonical order.
    pub fn spatial_entities(&self) -> impl Iterator<Item = (EntityId, &Spatial)> + '_ {
        self.slots.iter().enumerate().filter_map(|(i, s)| match s {
            Slot {
                generation,
                body: Some(_),
                spatial: Some(sp),
            } => Some((
                EntityId {
                    index: i as u32,
                    generation: *generation,
                },
                sp,
            )),
            _ => None,
        })
    }

    /// Number of live spatial components.
    pub fn spatial_count(&self) -> usize {
        self.slots.iter().filter(|s| s.spatial.is_some()).count()
    }

    fn max_depth(&self) -> Result<u32, TickError> {
        self.spatial
            .map(|c| c.max_hierarchy_depth)
            .ok_or(TickError::Spatial(SpatialError::Disabled))
    }

    /// Spawn a spatial entity (zero body plus a spatial component). The
    /// local position is normalized; the global transform is recomputed by
    /// the next HierarchyPropagation. `parent` must be a live spatial
    /// entity. Callers inside a tick use [`TickCtx::spawn_spatial`], which
    /// also enforces the slot budget.
    pub fn spawn_spatial(
        &mut self,
        parent: Option<EntityId>,
        mut local: TransformA,
        kind: u32,
        spin_rate: i32,
    ) -> Result<EntityId, TickError> {
        self.max_depth()?;
        if let Some(p) = parent {
            self.spatial(p)?;
        }
        local.pos = WorldPosA::new(local.pos.sector, local.pos.local)?;
        let id = self.spawn(Body::default());
        let mut sp = Spatial::new(kind, local);
        sp.parent = parent;
        sp.spin_rate = spin_rate;
        self.slots[id.index as usize].spatial = Some(sp);
        Ok(id)
    }

    /// Re-parent `child` (`None` = make it a root), keeping its local
    /// transform (its world pose changes). Rejects a parent that is
    /// `child` itself or one of its descendants (`Cycle`).
    pub fn set_parent(
        &mut self,
        child: EntityId,
        parent: Option<EntityId>,
    ) -> Result<(), TickError> {
        let max_depth = self.max_depth()?;
        self.spatial(child)?;
        if let Some(p) = parent {
            // Walk up from the new parent; meeting `child` means a cycle.
            let mut cur = Some(p);
            let mut steps = 0;
            while let Some(c) = cur {
                if c == child {
                    return Err(TickError::Spatial(SpatialError::Cycle { child, parent: p }));
                }
                steps += 1;
                if steps > max_depth + 1 {
                    return Err(TickError::Spatial(SpatialError::TooDeep(p)));
                }
                cur = self.spatial(c)?.parent;
            }
        }
        self.slots[child.index as usize]
            .spatial
            .as_mut()
            .expect("checked")
            .parent = parent;
        Ok(())
    }

    /// Global transform of slot `index`, computed from locals only (`SPEC.md`
    /// §10.6): walk the parent chain (every link a live spatial entity with
    /// the recorded generation, at most `max_hierarchy_depth` links), then
    /// compose from the root down. A root's global is its local, verbatim.
    /// The result does not depend on evaluation order.
    pub(crate) fn compute_global(&self, index: usize) -> Result<TransformA, TickError> {
        let max_depth = self.max_depth()? as usize;
        let id = EntityId {
            index: index as u32,
            generation: self.slots[index].generation,
        };
        let mut chain = [0usize; MAX_HIERARCHY_DEPTH_LIMIT as usize + 1];
        let mut n = 0;
        let mut cur = index;
        loop {
            chain[n] = cur;
            n += 1;
            let sp = self.slots[cur]
                .spatial
                .as_ref()
                .ok_or(TickError::Spatial(SpatialError::NotSpatial(id)))?;
            let Some(p) = sp.parent else { break };
            if n > max_depth {
                return Err(TickError::Spatial(SpatialError::TooDeep(id)));
            }
            if self.spatial(p).is_err() {
                return Err(TickError::LawViolation {
                    law: "parent_valid",
                    entity: id,
                });
            }
            cur = p.index as usize;
        }
        let local = |k: usize| self.slots[chain[k]].spatial.as_ref().expect("walked").local;
        let mut g = local(n - 1);
        for k in (0..n - 1).rev() {
            g = g.compose(&local(k))?;
        }
        Ok(g)
    }

    /// HierarchyPropagation: recompute every global transform in canonical
    /// order (the order does not change the result).
    pub(crate) fn propagate(&mut self) -> Result<usize, TickError> {
        let mut n = 0;
        for i in 0..self.slots.len() {
            if self.slots[i].body.is_none() || self.slots[i].spatial.is_none() {
                continue;
            }
            let g = self.compute_global(i)?;
            self.slots[i].spatial.as_mut().expect("checked").global = g;
            n += 1;
        }
        Ok(n)
    }

    /// Committed logical tick (during a tick: the tick being computed).
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Gravity resource.
    pub fn gravity(&self) -> Vec3 {
        self.gravity
    }

    /// PRNG state.
    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Mutable PRNG.
    pub fn rng_mut(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// Number of slots ever allocated (live or dead).
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Number of live entities.
    pub fn live_count(&self) -> usize {
        self.slots.iter().filter(|s| s.body.is_some()).count()
    }

    /// Live entities in canonical order: ascending `(index, generation)`.
    pub fn entities(&self) -> impl Iterator<Item = (EntityId, &Body)> + '_ {
        self.slots.iter().enumerate().filter_map(|(i, s)| {
            s.body.as_ref().map(|b| {
                (
                    EntityId {
                        index: i as u32,
                        generation: s.generation,
                    },
                    b,
                )
            })
        })
    }

    /// Live entity ids in canonical order.
    pub fn entity_ids(&self) -> Vec<EntityId> {
        self.entities().map(|(id, _)| id).collect()
    }

    /// Body of a live entity; stale handles are rejected.
    pub fn body(&self, id: EntityId) -> Result<&Body, EntityError> {
        match self.slots.get(id.index as usize) {
            Some(Slot {
                generation,
                body: Some(b),
                ..
            }) if *generation == id.generation => Ok(b),
            _ => Err(EntityError::Stale(id)),
        }
    }

    /// Mutable body of a live entity; stale handles are rejected.
    pub fn body_mut(&mut self, id: EntityId) -> Result<&mut Body, EntityError> {
        match self.slots.get_mut(id.index as usize) {
            Some(Slot {
                generation,
                body: Some(b),
                ..
            }) if *generation == id.generation => Ok(b),
            _ => Err(EntityError::Stale(id)),
        }
    }

    /// Spawn into the lowest-index dead slot, else append a new slot with
    /// generation 0. Budgets are checked before commit.
    pub fn spawn(&mut self, body: Body) -> EntityId {
        let index = match self.slots.iter().position(|s| s.body.is_none()) {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    body: None,
                    spatial: None,
                });
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[index];
        slot.body = Some(body);
        EntityId {
            index: index as u32,
            generation: slot.generation,
        }
    }

    /// Despawn a live entity and bump its slot generation (checked). An
    /// entity that is still the parent of a spatial entity cannot be
    /// despawned (`HasChildren`; never the case in a non-spatial world).
    pub fn despawn(&mut self, id: EntityId) -> Result<(), TickError> {
        self.body(id)?;
        if self.spatial_entities().any(|(_, s)| s.parent == Some(id)) {
            return Err(TickError::Spatial(SpatialError::HasChildren(id)));
        }
        let slot = &mut self.slots[id.index as usize];
        slot.generation = slot
            .generation
            .checked_add(1)
            .ok_or(EntityError::GenerationExhausted(id))?;
        slot.body = None;
        slot.spatial = None;
        Ok(())
    }
}

/// Player command carried by an input record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Spawn a body.
    Spawn {
        /// Initial position.
        position: Vec3,
        /// Initial velocity (each axis within `MAX_SPEED`).
        velocity: Vec3,
    },
    /// Despawn an entity.
    Despawn(EntityId),
    /// Replace an entity's velocity (each axis within `MAX_SPEED`).
    SetVelocity(EntityId, Vec3),
    /// Stage an external effect.
    Emit {
        /// Effect class.
        class: EffectClass,
        /// Payload.
        payload: u64,
    },
    /// Spawn a spatial entity (spatial worlds only, `SPEC.md` §10.8).
    SpawnSpatial {
        /// Parent (a live spatial entity) or `None` for a root.
        parent: Option<EntityId>,
        /// Local transform (position normalized on spawn).
        local: TransformA,
        /// Kind tag.
        kind: u32,
        /// Spin per tick (binary angle units, 2^32 per turn).
        spin_rate: i32,
    },
    /// Hierarchy edit: re-parent `child` (`None` = root). Cycles are
    /// rejected.
    SetParent {
        /// Entity to move in the hierarchy.
        child: EntityId,
        /// New parent.
        parent: Option<EntityId>,
    },
    /// Authoritative camera-relative movement: displace `entity`'s local
    /// position by [`spatial::move_delta`]`(heading, intent, speed)` and,
    /// when it moves, set its local rotation to face `heading`.
    Move {
        /// Moving entity (spatial).
        entity: EntityId,
        /// Quantized heading, 2^16 units per turn (0 faces −Z).
        heading: u16,
        /// [`spatial::intent`] bits; reserved bits must be zero.
        intent: u8,
        /// Q16.16 metres per tick, `0 ≤ speed ≤ MAX_SPEED`.
        speed: Fixed,
    },
}

/// One authoritative input. Canonical order: `(tick, player, sequence)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputRecord {
    /// Tick this input applies to (must equal the tick being computed).
    pub tick: u64,
    /// PlayerKeyBytes.
    pub player: [u8; 32],
    /// Per-player sequence number.
    pub sequence: u32,
    /// Command.
    pub command: Command,
}

/// Input validation failure (step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// Late or early input. Late-input policy for v1 is Reject.
    WrongTick {
        /// Tick being computed.
        expected: u64,
        /// Tick on the record.
        got: u64,
    },
    /// Two records share `(player, sequence)`.
    Duplicate {
        /// Player.
        player: [u8; 32],
        /// Sequence.
        sequence: u32,
    },
    /// A velocity component exceeds `MAX_SPEED` (or a `Move` speed is
    /// outside `[0, MAX_SPEED]`).
    SpeedLimit,
    /// A spatial command in a world without the spatial extension.
    SpatialDisabled,
    /// A `Move` with reserved intent bits set.
    InvalidIntent,
}

/// Any failure before commit. The tick is discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickError {
    /// Invalid input.
    Input(InputError),
    /// Stale entity handle or exhausted generation.
    Entity(EntityError),
    /// Arithmetic failure.
    Arith(ArithError),
    /// Fuel budget exceeded.
    FuelExhausted,
    /// Staged-effect budget exceeded.
    EffectBudget,
    /// Entity slot budget exceeded.
    EntityBudget,
    /// Component budget exceeded.
    ComponentBudget,
    /// A world law was violated.
    LawViolation {
        /// Law name.
        law: &'static str,
        /// Offending entity.
        entity: EntityId,
    },
    /// Logical tick counter exhausted.
    TickOverflow,
    /// An arena could not satisfy a tick-lifetime allocation (RESOURCE_LIMIT).
    ResourceLimit(ArenaError),
    /// Spatial or hierarchy failure (`SPEC.md` §10).
    Spatial(SpatialError),
}

impl From<ArenaError> for TickError {
    fn from(e: ArenaError) -> Self {
        TickError::ResourceLimit(e)
    }
}

impl From<ArithError> for TickError {
    fn from(e: ArithError) -> Self {
        TickError::Arith(e)
    }
}

impl From<EntityError> for TickError {
    fn from(e: EntityError) -> Self {
        TickError::Entity(e)
    }
}

/// Context handed to authoritative systems: the candidate state, the frozen
/// inputs, fuel metering, and the effect staging buffer.
pub struct TickCtx<'a> {
    /// Candidate state (not yet committed).
    pub state: &'a mut WorldState,
    inputs: &'a [InputRecord],
    staged: &'a mut Vec<(EffectClass, u64)>,
    sim: &'a mut Arena,
    fuel_used: u64,
    max_fuel: u64,
    max_effects: u32,
    max_slots: u32,
    bounds: Fixed,
}

impl TickCtx<'_> {
    /// Frozen inputs in canonical order.
    pub fn inputs(&self) -> &[InputRecord] {
        self.inputs
    }

    /// The manifest's world bounds (immutable configuration).
    pub fn bounds(&self) -> Fixed {
        self.bounds
    }

    /// Consume `n` units of fuel.
    pub fn consume_fuel(&mut self, n: u64) -> Result<(), TickError> {
        self.fuel_used = self
            .fuel_used
            .checked_add(n)
            .filter(|&f| f <= self.max_fuel)
            .ok_or(TickError::FuelExhausted)?;
        Ok(())
    }

    /// Stage an effect intent. It is published only if the tick commits.
    /// Charges [`STAGED_EFFECT_BYTES`] to the simulation arena.
    pub fn stage_effect(&mut self, class: EffectClass, payload: u64) -> Result<(), TickError> {
        if self.staged.len() >= self.max_effects as usize {
            return Err(TickError::EffectBudget);
        }
        self.sim.alloc(STAGED_EFFECT_BYTES, 8)?;
        self.staged.push((class, payload));
        Ok(())
    }

    /// Spawn into the candidate. Fails with `EntityBudget` when no dead slot
    /// is free and the slot table already holds `max_entities` slots, so the
    /// reserved slot storage never grows.
    pub fn spawn(&mut self, body: Body) -> Result<EntityId, TickError> {
        self.check_slot_budget()?;
        Ok(self.state.spawn(body))
    }

    fn check_slot_budget(&self) -> Result<(), TickError> {
        let slots = &self.state.slots;
        if slots.len() >= self.max_slots as usize && slots.iter().all(|s| s.body.is_some()) {
            return Err(TickError::EntityBudget);
        }
        Ok(())
    }

    /// [`WorldState::spawn_spatial`] into the candidate, with the same
    /// `EntityBudget` rule as [`spawn`](Self::spawn).
    pub fn spawn_spatial(
        &mut self,
        parent: Option<EntityId>,
        local: TransformA,
        kind: u32,
        spin_rate: i32,
    ) -> Result<EntityId, TickError> {
        self.check_slot_budget()?;
        self.state.spawn_spatial(parent, local, kind, spin_rate)
    }

    /// HierarchyPropagation over the candidate (`core.hierarchy.propagate`):
    /// recompute every global transform, charging 1 fuel per spatial entity.
    pub fn propagate_hierarchy(&mut self) -> Result<(), TickError> {
        let n = self.state.spatial_count();
        self.consume_fuel(n as u64)?;
        self.state.propagate().map(|_| ())
    }
}

/// An authoritative system: may mutate the candidate state.
pub type AuthoritativeFn = fn(&mut TickCtx) -> Result<(), TickError>;
/// A presentation system: receives committed state immutably and appends to
/// the frame being built.
pub type PresentationFn = fn(&WorldState, &mut PresentationFrame) -> Result<(), FrameError>;

/// System body. The type enforces that Presentation systems cannot write
/// authoritative state.
#[derive(Clone, Copy, Debug)]
pub enum SystemFn {
    /// Phases Input..=Snapshot.
    Authoritative(AuthoritativeFn),
    /// Phase Presentation only.
    Presentation(PresentationFn),
}

/// A declared, runnable system.
#[derive(Clone, Debug)]
pub struct System {
    /// Declaration used for scheduling.
    pub decl: SystemDecl,
    /// Body.
    pub run: SystemFn,
}

/// Presentation frame failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The previous frame has not been confirmed consumed by the host.
    NotConsumed,
    /// There is no built frame to confirm.
    NoFrame,
    /// More than `max_render_items` items.
    RenderItemLimit,
    /// The frame arena is exhausted (RESOURCE_LIMIT).
    ResourceLimit(ArenaError),
    /// More than `max_lights` (or the ABI maximum of 256) lights.
    RenderLightLimit,
    /// Packet parameters violate the RenderPacket v1 producer rules
    /// (non-finite float, alpha outside `[0, 1]`, unknown light kind).
    InvalidPresentation,
}

impl From<ArenaError> for FrameError {
    fn from(e: ArenaError) -> Self {
        FrameError::ResourceLimit(e)
    }
}

/// Non-authoritative output of the Presentation phase, backed by the frame
/// arena. Built from committed state only; never hashed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationFrame {
    items: Vec<(EntityId, Vec3)>,
    arena: Arena,
    max_items: u32,
    max_lights: u32,
    pending: bool,
    /// RenderPacket bytes (`SPEC.md` §9) at `packet[start..]`, which is
    /// 8-byte aligned; empty unless a packet was built.
    packet: Vec<u8>,
    start: usize,
    packet_addr: u32,
}

impl PresentationFrame {
    fn new(arena: Arena, max_items: u32, max_lights: u32) -> PresentationFrame {
        // Largest packet the budgets allow, capped by the arena that must
        // hold it, plus 7 bytes to place the packet on an 8-byte boundary.
        let largest = render::packet_len(
            (max_items as usize).min(ABI_MAX_RENDER_ITEMS),
            (max_lights as usize).min(ABI_MAX_RENDER_LIGHTS),
        );
        PresentationFrame {
            items: Vec::with_capacity(max_items as usize),
            arena,
            max_items,
            max_lights,
            pending: false,
            packet: Vec::with_capacity(largest.min(arena.capacity() as usize) + 7),
            start: 0,
            packet_addr: 0,
        }
    }

    /// The RenderPacket v1 bytes of the pending frame, 8-byte aligned in
    /// memory. Empty for frames built with [`World::build_frame`].
    pub fn packet(&self) -> &[u8] {
        &self.packet[self.start..]
    }

    /// Logical frame-arena address of the packet's first byte (the header
    /// charge). Meaningful only while [`packet`](Self::packet) is non-empty.
    pub fn packet_address(&self) -> u32 {
        self.packet_addr
    }

    /// Extracted render items, in system order then canonical entity order.
    pub fn items(&self) -> &[(EntityId, Vec3)] {
        &self.items
    }

    /// Append one render item, charging [`RENDER_ITEM_BYTES`] to the frame
    /// arena. More than `max_render_items` items is `RenderItemLimit`.
    pub fn push(&mut self, entity: EntityId, position: Vec3) -> Result<(), FrameError> {
        if self.items.len() >= self.max_items as usize {
            return Err(FrameError::RenderItemLimit);
        }
        self.arena.alloc(RENDER_ITEM_BYTES, RENDER_ELEMENT_ALIGN)?;
        self.items.push((entity, position));
        Ok(())
    }

    /// Arena-local frame reset.
    fn clear(&mut self) {
        self.items.clear();
        self.packet.clear();
        self.start = 0;
        self.arena.reset();
        self.pending = false;
    }
}

/// Capacities of the kernel-owned hot-path buffers. Reserved at
/// initialization from the manifest maxima; they must not change while
/// ticking and presenting (Track A interpretation of M5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotPathCapacities {
    /// Committed slot table.
    pub committed_slots: usize,
    /// Candidate slot table.
    pub candidate_slots: usize,
    /// Staged effect buffer.
    pub staged_effects: usize,
    /// Effect intents published after commit.
    pub effect_intents: usize,
    /// Presentation frame items.
    pub frame_items: usize,
    /// Previous committed slot table (presentation interpolation).
    pub previous_slots: usize,
    /// RenderPacket byte buffer.
    pub frame_packet_bytes: usize,
}

/// Tick-lifetime storage, reused across ticks.
#[derive(Debug)]
struct Scratch {
    candidate: WorldState,
    staged: Vec<(EffectClass, u64)>,
    effects: Vec<EffectIntent>,
    sim: Arena,
}

/// World initialization failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InitError {
    /// Invalid manifest.
    Manifest(ManifestError),
    /// Invalid schedule.
    Schedule(ScheduleError),
    /// The fixed state image or frame header does not fit its arena.
    Arena(ArenaError),
}

/// A recorded pre-commit failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailureRecord {
    /// Epoch assigned to this failed attempt.
    pub epoch: u64,
    /// Logical tick that was attempted.
    pub tick: u64,
    /// Cause.
    pub error: TickError,
}

/// Result of a committed tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickReport {
    /// What was committed.
    pub commit: CommitRecord,
    /// Effects accepted by the sink.
    pub published: usize,
    /// Effects the sink failed to accept (committed state is unaffected).
    pub publish_failures: usize,
}

/// A world instance: manifest, identities, schedule, committed state.
#[derive(Debug)]
pub struct World {
    manifest: WorldManifest,
    world_id: WorldId,
    instance_id: InstanceId,
    branch_id: BranchId,
    systems: Vec<System>,
    committed: WorldState,
    /// Committed state of the tick before `committed` (presentation
    /// interpolation only; never hashed or snapshotted).
    previous: WorldState,
    committed_hash: SnapshotId,
    epoch: u64,
    failures: Vec<FailureRecord>,
    persistent: Arena,
    slot_table: u32,
    slot_bytes: u32,
    scratch: Scratch,
    frame: PresentationFrame,
}

/// Check world laws on a state (step 6, and restore step 3).
pub(crate) fn check_laws(state: &WorldState, manifest: &WorldManifest) -> Result<(), TickError> {
    for (id, body) in state.entities() {
        if !body.position.within(manifest.bounds) {
            return Err(TickError::LawViolation {
                law: "position_within_bounds",
                entity: id,
            });
        }
        if !body.velocity.within(MAX_SPEED) {
            return Err(TickError::LawViolation {
                law: "velocity_within_speed_limit",
                entity: id,
            });
        }
    }
    // Spatial laws (`SPEC.md` §10.10). Parent validity and depth are
    // enforced by HierarchyPropagation, which every spatial world runs.
    for (id, sp) in state.spatial_entities() {
        for t in [&sp.local, &sp.global] {
            let law = if !t.pos.is_normalized() {
                "position_normalized"
            } else if !t.rot.is_unit() {
                "rotation_normalized"
            } else if t.scale <= Fixed::ZERO {
                "scale_positive"
            } else {
                continue;
            };
            return Err(TickError::LawViolation { law, entity: id });
        }
    }
    Ok(())
}

/// Check §6.6 state budgets (step 7, and restore).
pub(crate) fn check_state_budgets(
    state: &WorldState,
    manifest: &WorldManifest,
) -> Result<(), TickError> {
    let b = &manifest.budgets;
    if state.slots.len() > b.max_entities as usize {
        return Err(TickError::EntityBudget);
    }
    if state.live_count() * 2 + state.spatial_count() > b.max_components as usize {
        return Err(TickError::ComponentBudget);
    }
    Ok(())
}

impl World {
    /// Appendix B `initialize`: validate manifest and schedule, build the
    /// initial state on the root branch, and commit its hash (tick 0).
    pub fn initialize(
        manifest: WorldManifest,
        instance_id: InstanceId,
        systems: Vec<System>,
    ) -> Result<World, InitError> {
        manifest.validate().map_err(InitError::Manifest)?;
        for s in &systems {
            let presentation = s.decl.phase == Phase::Presentation;
            if presentation != matches!(s.run, SystemFn::Presentation(_)) {
                return Err(InitError::Schedule(ScheduleError::PhaseKindMismatch(
                    s.decl.id.clone(),
                )));
            }
        }
        if manifest.spatial.is_some() && !systems.iter().any(|s| s.decl.id == PROPAGATE_SYSTEM_ID) {
            return Err(InitError::Schedule(ScheduleError::MissingSystem(
                PROPAGATE_SYSTEM_ID.to_string(),
            )));
        }
        let decls: Vec<SystemDecl> = systems.iter().map(|s| s.decl.clone()).collect();
        let order = build_order(&decls).map_err(InitError::Schedule)?;
        let systems = order.into_iter().map(|i| systems[i].clone()).collect();
        let layout = ArenaLayout::from_manifest(&manifest).map_err(InitError::Manifest)?;
        let b = &manifest.budgets;
        // Persistent: the committed state image, reserved once at its maximum
        // size, so slot addresses never move.
        let mut persistent = layout.persistent;
        let slot_bytes = slot_record_bytes(&manifest);
        let slot_table =
            charge_state(&mut persistent, b.max_entities, slot_bytes).map_err(InitError::Arena)?;
        // Simulation and frame start empty; prove their fixed per-tick and
        // per-frame charges fit so a well-formed world cannot fail on them.
        let mut probe = layout.simulation;
        charge_state(&mut probe, b.max_entities, slot_bytes).map_err(InitError::Arena)?;
        let mut probe = layout.frame;
        probe
            .alloc(FRAME_HEADER_BYTES, FRAME_HEADER_ALIGN)
            .map_err(InitError::Arena)?;
        let scratch = Scratch {
            candidate: WorldState::initial(&manifest),
            staged: Vec::with_capacity(b.max_staged_effects as usize),
            effects: Vec::with_capacity(b.max_staged_effects as usize),
            sim: layout.simulation,
        };
        let frame = PresentationFrame::new(layout.frame, b.max_render_items, b.max_lights);
        let committed = WorldState::initial(&manifest);
        let previous = WorldState::initial(&manifest);
        let world_id = manifest.world_id();
        let branch_id = BranchId::root(&instance_id);
        let committed_hash = snapshot::state_hash(&world_id, &instance_id, &branch_id, &committed);
        Ok(World {
            manifest,
            world_id,
            instance_id,
            branch_id,
            systems,
            committed,
            previous,
            committed_hash,
            epoch: 0,
            failures: Vec::new(),
            persistent,
            slot_table,
            slot_bytes,
            scratch,
            frame,
        })
    }

    /// Manifest.
    pub fn manifest(&self) -> &WorldManifest {
        &self.manifest
    }
    /// WorldId.
    pub fn world_id(&self) -> WorldId {
        self.world_id
    }
    /// InstanceId.
    pub fn instance_id(&self) -> InstanceId {
        self.instance_id
    }
    /// BranchId.
    pub fn branch_id(&self) -> BranchId {
        self.branch_id
    }
    /// Last committed state.
    pub fn state(&self) -> &WorldState {
        &self.committed
    }
    /// Committed state of the tick before [`state`](Self::state): the
    /// interpolation start for presentation. Equal to `state()` after
    /// initialization and after a restore. Not authoritative output.
    pub fn previous_state(&self) -> &WorldState {
        &self.previous
    }
    /// Last committed WorldTick.
    pub fn tick(&self) -> u64 {
        self.committed.tick
    }
    /// Hash of the last committed state (also its SnapshotId).
    pub fn state_hash(&self) -> SnapshotId {
        self.committed_hash
    }
    /// Current ExecutionEpoch (not part of authoritative state).
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    /// Recorded pre-commit failures.
    pub fn failures(&self) -> &[FailureRecord] {
        &self.failures
    }
    /// Stable ids of the scheduled systems in execution order.
    pub fn system_order(&self) -> Vec<&str> {
        self.systems.iter().map(|s| s.decl.id.as_str()).collect()
    }

    /// Persistent arena: the committed state image, fixed after
    /// initialization.
    pub fn persistent_arena(&self) -> &Arena {
        &self.persistent
    }
    /// Simulation arena: empty between ticks.
    pub fn simulation_arena(&self) -> &Arena {
        &self.scratch.sim
    }
    /// Frame arena: empty unless a frame awaits host confirmation.
    pub fn frame_arena(&self) -> &Arena {
        &self.frame.arena
    }
    /// Logical persistent address of slot `index`'s record, stable for the
    /// world's lifetime. `None` if `index ≥ max_entities`.
    pub fn slot_address(&self, index: u32) -> Option<u32> {
        (index < self.manifest.budgets.max_entities)
            .then(|| self.slot_table + index * self.slot_bytes)
    }
    /// Current capacities of the kernel-owned hot-path buffers.
    pub fn hot_path_capacities(&self) -> HotPathCapacities {
        HotPathCapacities {
            committed_slots: self.committed.slots.capacity(),
            candidate_slots: self.scratch.candidate.slots.capacity(),
            staged_effects: self.scratch.staged.capacity(),
            effect_intents: self.scratch.effects.capacity(),
            frame_items: self.frame.items.capacity(),
            previous_slots: self.previous.slots.capacity(),
            frame_packet_bytes: self.frame.packet.capacity(),
        }
    }

    /// Execute one authoritative tick per §3.2. On any failure before commit,
    /// the candidate and its staged effects are discarded, the committed state
    /// is untouched, the epoch advances, and the failure is recorded. Effects
    /// reach `sink` only after commit. The simulation arena is reset at the
    /// end of the tick in both cases.
    pub fn execute_tick(
        &mut self,
        mut inputs: Vec<InputRecord>,
        sink: &mut dyn EffectSink,
    ) -> Result<TickReport, TickError> {
        // Detach the tick scratch (the placeholder's empty Vecs do not
        // allocate) so `prepare` can borrow `self` immutably.
        let placeholder = Scratch {
            candidate: WorldState {
                tick: 0,
                slots: Vec::new(),
                gravity: Vec3::ZERO,
                rng: Rng::from_state(0),
                spatial: None,
            },
            staged: Vec::new(),
            effects: Vec::new(),
            sim: self.scratch.sim,
        };
        let mut scratch = std::mem::replace(&mut self.scratch, placeholder);
        // 1. BEGIN
        let result = match self.committed.tick.checked_add(1) {
            None => Err(TickError::TickOverflow),
            Some(t) => self.prepare(t, &mut inputs, &mut scratch),
        };
        let report = match result {
            Ok(hash) => {
                // 9. COMMIT: the candidate becomes committed, the old
                // committed state becomes `previous` (presentation
                // interpolation), and the old previous buffer becomes the
                // next tick's candidate. Buffer rotation, no copy.
                std::mem::swap(&mut self.committed, &mut scratch.candidate);
                std::mem::swap(&mut self.previous, &mut scratch.candidate);
                self.committed_hash = hash;
                let commit = CommitRecord {
                    tick: self.committed.tick,
                    epoch: self.epoch,
                    hash,
                };
                // 10. Publish (host failures never roll back the commit).
                let mut publish_failures = 0;
                for e in &scratch.effects {
                    if sink.publish(&commit, e).is_err() {
                        publish_failures += 1;
                    }
                }
                // 11. Record committed tick and epoch.
                Ok(TickReport {
                    commit,
                    published: scratch.effects.len() - publish_failures,
                    publish_failures,
                })
            }
            Err(error) => {
                // DISCARD candidate + staged effects, RECORD failure.
                self.epoch += 1;
                self.failures.push(FailureRecord {
                    epoch: self.epoch,
                    tick: self.committed.tick.wrapping_add(1),
                    error,
                });
                Err(error)
            }
        };
        // Tick lifetime ends (commit or rollback): arena-local reset.
        scratch.staged.clear();
        scratch.effects.clear();
        scratch.sim.reset();
        self.scratch = scratch;
        report
    }

    /// Steps 2–8 into `s`. Reads `self` only; every tick-lifetime byte is
    /// charged to `s.sim`.
    fn prepare(
        &self,
        tick: u64,
        inputs: &mut [InputRecord],
        s: &mut Scratch,
    ) -> Result<SnapshotId, TickError> {
        let b = &self.manifest.budgets;
        // 2. Load last committed state into the candidate image.
        charge_state(&mut s.sim, b.max_entities, self.slot_bytes)?;
        s.candidate.copy_from(&self.committed);
        s.candidate.tick = tick;
        // 3. Freeze inputs into the simulation arena, then validate.
        s.sim
            .alloc_array(inputs.len() as u64, INPUT_RECORD_BYTES, 8)?;
        sort_inputs(inputs);
        for (i, r) in inputs.iter().enumerate() {
            if r.tick != tick {
                return Err(TickError::Input(InputError::WrongTick {
                    expected: tick,
                    got: r.tick,
                }));
            }
            if i > 0 && inputs[i - 1].player == r.player && inputs[i - 1].sequence == r.sequence {
                return Err(TickError::Input(InputError::Duplicate {
                    player: r.player,
                    sequence: r.sequence,
                }));
            }
            let v = match r.command {
                Command::Spawn { velocity, .. } | Command::SetVelocity(_, velocity) => velocity,
                _ => Vec3::ZERO,
            };
            if !v.within(MAX_SPEED) {
                return Err(TickError::Input(InputError::SpeedLimit));
            }
            let spatial_cmd = matches!(
                r.command,
                Command::SpawnSpatial { .. } | Command::SetParent { .. } | Command::Move { .. }
            );
            if spatial_cmd && self.manifest.spatial.is_none() {
                return Err(TickError::Input(InputError::SpatialDisabled));
            }
            if let Command::Move { intent, speed, .. } = r.command {
                if intent & !spatial::intent::ALL != 0 {
                    return Err(TickError::Input(InputError::InvalidIntent));
                }
                if speed < Fixed::ZERO || speed > MAX_SPEED {
                    return Err(TickError::Input(InputError::SpeedLimit));
                }
            }
        }
        let frozen: &[InputRecord] = inputs;
        // 4. Execute scheduled systems in canonical order.
        let mut ctx = TickCtx {
            state: &mut s.candidate,
            inputs: frozen,
            staged: &mut s.staged,
            sim: &mut s.sim,
            fuel_used: 0,
            max_fuel: b.max_fuel_per_tick,
            max_effects: b.max_staged_effects,
            max_slots: b.max_entities,
            bounds: self.manifest.bounds,
        };
        for sys in &self.systems {
            if let SystemFn::Authoritative(f) = sys.run {
                f(&mut ctx)?;
            }
        }
        // 5. Generate staged effect intents with stable ids.
        let (instance, branch) = (self.instance_id, self.branch_id);
        s.effects
            .extend(
                s.staged
                    .iter()
                    .enumerate()
                    .map(|(seq, &(class, payload))| EffectIntent {
                        id: EffectId {
                            instance,
                            branch,
                            tick,
                            sequence: seq as u32,
                        },
                        class,
                        payload,
                    }),
            );
        // 6. Validate world invariants.
        check_laws(&s.candidate, &self.manifest)?;
        // 7. Validate resource and fuel budgets.
        check_state_budgets(&s.candidate, &self.manifest)?;
        if s.effects.len() > b.max_staged_effects as usize {
            return Err(TickError::EffectBudget);
        }
        // 8. Candidate state hash.
        Ok(snapshot::state_hash(
            &self.world_id,
            &self.instance_id,
            &self.branch_id,
            &s.candidate,
        ))
    }

    /// Build a presentation frame from the committed state into the frame
    /// arena (header, then items). Fails with `NotConsumed` while the previous
    /// frame is unconfirmed (that frame stays intact). Any other failure
    /// discards the partial frame and resets the frame arena. Never touches
    /// authoritative state or its hash.
    pub fn build_frame(&mut self) -> Result<&PresentationFrame, FrameError> {
        if self.frame.pending {
            return Err(FrameError::NotConsumed);
        }
        if let Err(e) = self.fill_frame() {
            self.frame.clear();
            return Err(e);
        }
        self.frame.pending = true;
        Ok(&self.frame)
    }

    fn fill_frame(&mut self) -> Result<(), FrameError> {
        self.frame.packet_addr = self
            .frame
            .arena
            .alloc(FRAME_HEADER_BYTES, FRAME_HEADER_ALIGN)?;
        for s in &self.systems {
            if let SystemFn::Presentation(f) = s.run {
                f(&self.committed, &mut self.frame)?;
            }
        }
        Ok(())
    }

    /// Build a frame like [`build_frame`](Self::build_frame) and encode it as
    /// a RenderPacket v1 (`SPEC.md` §9) into the frame arena: header, the
    /// Presentation systems' entity items, `params.extra_items`, then
    /// `params.lights`, contiguous. Entity translations interpolate between
    /// [`previous_state`](Self::previous_state) and the committed state with
    /// `params.alpha`. Same pending/confirm rules and failure handling as
    /// `build_frame`; never touches authoritative state or its hash.
    pub fn build_render_packet(
        &mut self,
        params: &PacketParams,
    ) -> Result<&PresentationFrame, FrameError> {
        if self.frame.pending {
            return Err(FrameError::NotConsumed);
        }
        if let Err(e) = self.fill_packet(params) {
            self.frame.clear();
            return Err(e);
        }
        self.frame.pending = true;
        Ok(&self.frame)
    }

    fn fill_packet(&mut self, params: &PacketParams) -> Result<(), FrameError> {
        render::validate_params(params)?;
        self.fill_frame()?;
        let n_spatial = params
            .spatial
            .as_ref()
            .map_or(0, |v| render::spatial_item_count(&self.committed, v));
        let f = &mut self.frame;
        let items = f.items.len() + n_spatial + params.extra_items.len();
        if items > f.max_items as usize || items > ABI_MAX_RENDER_ITEMS {
            return Err(FrameError::RenderItemLimit);
        }
        let lights = params.lights.len();
        if lights > f.max_lights as usize || lights > ABI_MAX_RENDER_LIGHTS {
            return Err(FrameError::RenderLightLimit);
        }
        // Spatial items and extra items: 48 bytes each, contiguous after
        // the Presentation-system items (§8.3).
        f.arena.alloc_array(
            (n_spatial + params.extra_items.len()) as u64,
            RENDER_ITEM_BYTES as u32,
            RENDER_ELEMENT_ALIGN,
        )?;
        f.arena.alloc_array(
            lights as u64,
            RENDER_LIGHT_BYTES as u32,
            RENDER_ELEMENT_ALIGN,
        )?;
        let len = render::packet_len(items, lights);
        f.packet.clear();
        let start = match f.packet.as_ptr().align_offset(8) {
            s if s < 8 => s,
            _ => 0,
        };
        f.packet.resize(start + len, 0);
        f.start = start;
        render::encode(
            &mut f.packet[start..],
            params,
            &f.items,
            &self.committed,
            &self.previous,
        );
        Ok(())
    }

    /// The host has copied the frame (§14.2): arena-local frame reset.
    /// `NoFrame` if no frame is pending.
    pub fn confirm_frame_consumed(&mut self) -> Result<(), FrameError> {
        if !self.frame.pending {
            return Err(FrameError::NoFrame);
        }
        self.frame.clear();
        Ok(())
    }

    /// Canonical snapshot bytes of the committed state (`SPEC.md` §3).
    pub fn snapshot(&self) -> Vec<u8> {
        snapshot::encode(
            &self.world_id,
            &self.instance_id,
            &self.branch_id,
            &self.committed,
        )
    }

    /// Restore per §8.3. All-or-nothing: on error nothing changes. On success
    /// the snapshot's instance, branch, and state become committed and the
    /// execution epoch advances (a new replay attempt). Arenas are not part of
    /// the snapshot; the persistent image is already reserved at its maximum.
    pub fn restore(&mut self, bytes: &[u8]) -> Result<SnapshotId, RestoreError> {
        let (instance, branch, state, hash) =
            snapshot::decode_and_verify(bytes, &self.world_id, &self.manifest)?;
        self.instance_id = instance;
        self.branch_id = branch;
        self.committed.copy_from(&state);
        self.previous.copy_from(&state);
        self.committed_hash = hash;
        self.epoch += 1;
        Ok(hash)
    }
}

/// Stable in-place insertion sort by `(tick, player, sequence)`. Allocation
/// free (the std stable sort may allocate a scratch buffer); the input count
/// is bounded by the simulation arena charge made before sorting.
fn sort_inputs(inputs: &mut [InputRecord]) {
    let key = |r: &InputRecord| (r.tick, r.player, r.sequence);
    for i in 1..inputs.len() {
        let mut j = i;
        while j > 0 && key(&inputs[j - 1]) > key(&inputs[j]) {
            inputs.swap(j - 1, j);
            j -= 1;
        }
    }
}
