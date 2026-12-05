//! Deterministic system scheduling (RFC 0.2.2 §5).
//!
//! Algorithm (per phase, phases in §5.2 order):
//! 1. Reject duplicate ids, unknown dependencies, dependencies on a later
//!    phase, and Presentation systems that declare writes.
//! 2. Build the graph from explicit same-phase dependencies (`dep -> system`).
//! 3. Kahn's algorithm; the ready set is a `BTreeSet` keyed by stable id, so
//!    ties are always broken by the lexicographically smallest id (bytewise).
//!    Leftover nodes mean a cycle, which is rejected.
//! 4. Conflict policy: two systems in the same phase that conflict
//!    (one writes what the other reads or writes) MUST be ordered by an
//!    explicit (possibly transitive) dependency path. Otherwise the schedule is
//!    rejected with [`ScheduleError::UnorderedConflict`]. Id tie-breaking is
//!    never used to silently order conflicting systems.
//!
//! Only `BTreeMap`/`BTreeSet`/`Vec` are used; no hash-map iteration.

use std::collections::{BTreeMap, BTreeSet};

/// Execution phases in normative order (§5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// 1. Input.
    Input,
    /// 2. PreSimulation.
    PreSimulation,
    /// 3. Simulation.
    Simulation,
    /// 4. Physics.
    Physics,
    /// 5. PostSimulation.
    PostSimulation,
    /// 6. HierarchyPropagation.
    HierarchyPropagation,
    /// 7. Snapshot.
    Snapshot,
    /// 8. Presentation (non-authoritative; read-only).
    Presentation,
}

/// The authoritative data a system can declare access to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// Frozen tick inputs (read-only by nature).
    Inputs,
    /// Entity lifecycle (spawn/despawn).
    Entities,
    /// Position component.
    Position,
    /// Velocity component.
    Velocity,
    /// Gravity resource.
    Gravity,
    /// Deterministic random state.
    Rng,
    /// Staged effect buffer.
    Effects,
    /// Spatial local transforms, kinds and spin (spatial worlds).
    Transform,
    /// Parent links (spatial worlds).
    Hierarchy,
    /// Global transforms written by HierarchyPropagation.
    GlobalTransform,
}

/// Declaration of one system (§5.1, minimal subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemDecl {
    /// Stable identifier; also the tie-breaker.
    pub id: String,
    /// Execution phase.
    pub phase: Phase,
    /// Declared reads.
    pub reads: Vec<Access>,
    /// Declared writes.
    pub writes: Vec<Access>,
    /// Ids of systems that must run before this one (same or earlier phase).
    pub deps: Vec<String>,
}

/// Scheduling failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    /// Two systems share an id.
    DuplicateId(String),
    /// A dependency names no declared system.
    UnknownDependency {
        /// Declaring system.
        system: String,
        /// Missing dependency.
        dep: String,
    },
    /// A dependency lives in a later phase.
    DependencyOnLaterPhase {
        /// Declaring system.
        system: String,
        /// Offending dependency.
        dep: String,
    },
    /// A dependency cycle; ids of all systems left unscheduled, sorted.
    Cycle(Vec<String>),
    /// Two conflicting systems are not ordered by any dependency path.
    UnorderedConflict {
        /// Smaller id.
        a: String,
        /// Larger id.
        b: String,
    },
    /// A Presentation system declares authoritative writes.
    PresentationWrites(String),
    /// The system's function kind does not match its phase (kernel check).
    PhaseKindMismatch(String),
    /// A system the world requires is not scheduled (kernel check: every
    /// spatial world schedules `core.hierarchy.propagate`).
    MissingSystem(String),
}

fn conflicts(a: &SystemDecl, b: &SystemDecl) -> bool {
    let hits = |w: &[Access], other: &SystemDecl| {
        w.iter()
            .any(|x| other.reads.contains(x) || other.writes.contains(x))
    };
    hits(&a.writes, b) || hits(&b.writes, a)
}

/// Compute the canonical execution order. Returns indices into `decls`.
/// The result does not depend on the order of `decls`.
pub fn build_order(decls: &[SystemDecl]) -> Result<Vec<usize>, ScheduleError> {
    let mut by_id: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, d) in decls.iter().enumerate() {
        if by_id.insert(d.id.as_str(), i).is_some() {
            return Err(ScheduleError::DuplicateId(d.id.clone()));
        }
    }
    // Iterate in id order so the first reported error is deterministic.
    for &i in by_id.values() {
        let d = &decls[i];
        if d.phase == Phase::Presentation && !d.writes.is_empty() {
            return Err(ScheduleError::PresentationWrites(d.id.clone()));
        }
        for dep in &d.deps {
            let j = *by_id
                .get(dep.as_str())
                .ok_or_else(|| ScheduleError::UnknownDependency {
                    system: d.id.clone(),
                    dep: dep.clone(),
                })?;
            if decls[j].phase > d.phase {
                return Err(ScheduleError::DependencyOnLaterPhase {
                    system: d.id.clone(),
                    dep: dep.clone(),
                });
            }
        }
    }

    let mut phases: BTreeMap<Phase, Vec<&str>> = BTreeMap::new();
    for (id, &i) in &by_id {
        phases.entry(decls[i].phase).or_default().push(id);
    }

    let mut order = Vec::with_capacity(decls.len());
    for (phase, ids) in phases {
        // successors[x] = systems that depend on x (same phase only).
        let mut successors: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut indegree: BTreeMap<&str, usize> = ids.iter().map(|&id| (id, 0)).collect();
        for &id in &ids {
            for dep in &decls[by_id[id]].deps {
                if decls[by_id[dep.as_str()]].phase == phase
                    && successors.entry(dep.as_str()).or_default().insert(id)
                {
                    *indegree.get_mut(id).expect("same phase") += 1;
                }
            }
        }
        let mut ready: BTreeSet<&str> = indegree
            .iter()
            .filter(|(_, &n)| n == 0)
            .map(|(&id, _)| id)
            .collect();
        let mut phase_order: Vec<&str> = Vec::with_capacity(ids.len());
        while let Some(id) = ready.pop_first() {
            phase_order.push(id);
            for &s in successors.get(id).into_iter().flatten() {
                let n = indegree.get_mut(s).expect("known");
                *n -= 1;
                if *n == 0 {
                    ready.insert(s);
                }
            }
        }
        if phase_order.len() != ids.len() {
            let done: BTreeSet<&str> = phase_order.iter().copied().collect();
            let left = ids
                .iter()
                .filter(|id| !done.contains(*id))
                .map(|id| id.to_string())
                .collect();
            return Err(ScheduleError::Cycle(left));
        }

        // reach[x] = all systems transitively after x. Fill in reverse
        // topological order so successors are complete first.
        let mut reach: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for &id in phase_order.iter().rev() {
            let mut r = BTreeSet::new();
            for &s in successors.get(id).into_iter().flatten() {
                r.insert(s);
                r.extend(reach[s].iter().copied());
            }
            reach.insert(id, r);
        }
        for (x, &a) in ids.iter().enumerate() {
            for &b in &ids[x + 1..] {
                if conflicts(&decls[by_id[a]], &decls[by_id[b]])
                    && !reach[a].contains(b)
                    && !reach[b].contains(a)
                {
                    return Err(ScheduleError::UnorderedConflict {
                        a: a.to_string(),
                        b: b.to_string(),
                    });
                }
            }
        }
        order.extend(phase_order.iter().map(|id| by_id[id]));
    }
    Ok(order)
}
