//! World state and the transactional tick (RFC 0.2.2 §3, Appendix B).

use crate::effects::{CommitRecord, EffectClass, EffectId, EffectIntent, EffectSink};
use crate::fixed::{ArithError, Fixed, Vec3};
use crate::ids::{BranchId, EntityId, InstanceId, SnapshotId, WorldId};
use crate::manifest::{ManifestError, WorldManifest, MAX_SPEED};
use crate::rng::Rng;
use crate::schedule::{build_order, Phase, ScheduleError, SystemDecl};
use crate::snapshot::{self, RestoreError};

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
}

impl WorldState {
    pub(crate) fn initial(manifest: &WorldManifest) -> WorldState {
        WorldState {
            tick: 0,
            slots: Vec::new(),
            gravity: manifest.gravity,
            rng: Rng::from_state(manifest.rng_seed),
        }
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

    /// Despawn a live entity and bump its slot generation (checked).
    pub fn despawn(&mut self, id: EntityId) -> Result<(), EntityError> {
        self.body(id)?;
        let slot = &mut self.slots[id.index as usize];
        slot.generation = slot
            .generation
            .checked_add(1)
            .ok_or(EntityError::GenerationExhausted(id))?;
        slot.body = None;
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
    /// A velocity component exceeds `MAX_SPEED`.
    SpeedLimit,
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
    staged: Vec<(EffectClass, u64)>,
    fuel_used: u64,
    max_fuel: u64,
    max_effects: u32,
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
    pub fn stage_effect(&mut self, class: EffectClass, payload: u64) -> Result<(), TickError> {
        if self.staged.len() >= self.max_effects as usize {
            return Err(TickError::EffectBudget);
        }
        self.staged.push((class, payload));
        Ok(())
    }
}

/// An authoritative system: may mutate the candidate state.
pub type AuthoritativeFn = fn(&mut TickCtx) -> Result<(), TickError>;
/// A presentation system: receives committed state immutably.
pub type PresentationFn = fn(&WorldState, &mut PresentationFrame);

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

/// Non-authoritative output of the Presentation phase.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresentationFrame {
    /// Extracted render items.
    pub items: Vec<(EntityId, Vec3)>,
}

/// World initialization failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InitError {
    /// Invalid manifest.
    Manifest(ManifestError),
    /// Invalid schedule.
    Schedule(ScheduleError),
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
    committed_hash: SnapshotId,
    epoch: u64,
    failures: Vec<FailureRecord>,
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
    if state.live_count() * 2 > b.max_components as usize {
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
        let decls: Vec<SystemDecl> = systems.iter().map(|s| s.decl.clone()).collect();
        let order = build_order(&decls).map_err(InitError::Schedule)?;
        let systems = order.into_iter().map(|i| systems[i].clone()).collect();
        let committed = WorldState::initial(&manifest);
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
            committed_hash,
            epoch: 0,
            failures: Vec::new(),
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

    /// Execute one authoritative tick per §3.2. On any failure before commit,
    /// the candidate and its staged effects are discarded, the committed state
    /// is untouched, the epoch advances, and the failure is recorded. Effects
    /// reach `sink` only after commit.
    pub fn execute_tick(
        &mut self,
        inputs: Vec<InputRecord>,
        sink: &mut dyn EffectSink,
    ) -> Result<TickReport, TickError> {
        // 1. BEGIN
        let tick = self.committed.tick.checked_add(1);
        let prepared = tick
            .ok_or(TickError::TickOverflow)
            .and_then(|t| self.prepare(t, inputs));
        let (candidate, hash, effects) = match prepared {
            Ok(p) => p,
            Err(error) => {
                // DISCARD candidate + staged effects (dropped), RECORD failure.
                self.epoch += 1;
                self.failures.push(FailureRecord {
                    epoch: self.epoch,
                    tick: self.committed.tick.wrapping_add(1),
                    error,
                });
                return Err(error);
            }
        };
        // 9. COMMIT
        self.committed = candidate;
        self.committed_hash = hash;
        let commit = CommitRecord {
            tick: self.committed.tick,
            epoch: self.epoch,
            hash,
        };
        // 10. Publish (host failures never roll back the commit).
        let mut publish_failures = 0;
        for e in &effects {
            if sink.publish(&commit, e).is_err() {
                publish_failures += 1;
            }
        }
        // 11. Record committed tick and epoch.
        Ok(TickReport {
            commit,
            published: effects.len() - publish_failures,
            publish_failures,
        })
    }

    /// Steps 2–8. Pure with respect to `self`.
    fn prepare(
        &self,
        tick: u64,
        mut inputs: Vec<InputRecord>,
    ) -> Result<(WorldState, SnapshotId, Vec<EffectIntent>), TickError> {
        // 2. Load last committed state into a candidate copy.
        let mut candidate = self.committed.clone();
        candidate.tick = tick;
        // 3. Validate and freeze inputs.
        inputs.sort_by_key(|r| (r.tick, r.player, r.sequence));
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
        }
        let frozen: &[InputRecord] = &inputs;
        // 4. Execute scheduled systems in canonical order.
        let b = &self.manifest.budgets;
        let mut ctx = TickCtx {
            state: &mut candidate,
            inputs: frozen,
            staged: Vec::new(),
            fuel_used: 0,
            max_fuel: b.max_fuel_per_tick,
            max_effects: b.max_staged_effects,
            bounds: self.manifest.bounds,
        };
        for s in &self.systems {
            if let SystemFn::Authoritative(f) = s.run {
                f(&mut ctx)?;
            }
        }
        // 5. Generate staged effect intents with stable ids.
        let effects: Vec<EffectIntent> = ctx
            .staged
            .iter()
            .enumerate()
            .map(|(seq, &(class, payload))| EffectIntent {
                id: EffectId {
                    instance: self.instance_id,
                    branch: self.branch_id,
                    tick,
                    sequence: seq as u32,
                },
                class,
                payload,
            })
            .collect();
        // 6. Validate world invariants.
        check_laws(&candidate, &self.manifest)?;
        // 7. Validate resource and fuel budgets.
        check_state_budgets(&candidate, &self.manifest)?;
        if effects.len() > b.max_staged_effects as usize {
            return Err(TickError::EffectBudget);
        }
        // 8. Candidate state hash.
        let hash = snapshot::state_hash(
            &self.world_id,
            &self.instance_id,
            &self.branch_id,
            &candidate,
        );
        Ok((candidate, hash, effects))
    }

    /// Run Presentation-phase systems against the committed state.
    /// Cannot mutate authoritative state.
    pub fn present(&self) -> PresentationFrame {
        let mut frame = PresentationFrame::default();
        for s in &self.systems {
            if let SystemFn::Presentation(f) = s.run {
                f(&self.committed, &mut frame);
            }
        }
        frame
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
    /// execution epoch advances (a new replay attempt).
    pub fn restore(&mut self, bytes: &[u8]) -> Result<SnapshotId, RestoreError> {
        let (instance, branch, state, hash) =
            snapshot::decode_and_verify(bytes, &self.world_id, &self.manifest)?;
        self.instance_id = instance;
        self.branch_id = branch;
        self.committed = state;
        self.committed_hash = hash;
        self.epoch += 1;
        Ok(hash)
    }
}
