//! Reference system set for the minimal world (Appendix A). Every system
//! iterates entities in canonical order and charges 1 fuel per input or
//! per live entity.

use crate::fixed::Fixed;
use crate::kernel::PROPAGATE_SYSTEM_ID;
use crate::kernel::{
    Body, Command, FrameError, PresentationFrame, System, SystemFn, TickCtx, TickError, WorldState,
};
use crate::manifest::MAX_SPEED;
use crate::schedule::{Access, Phase, SystemDecl};
use crate::spatial::{move_delta, QuatA};

fn decl(id: &str, phase: Phase, reads: &[Access], writes: &[Access]) -> SystemDecl {
    SystemDecl {
        id: id.to_string(),
        phase,
        reads: reads.to_vec(),
        writes: writes.to_vec(),
        deps: Vec::new(),
    }
}

/// `core.input.apply_commands` alone: the command system shared by every
/// world (body commands, effects, and in spatial worlds the spatial
/// commands). Declared access is unchanged from kernel 1.0; spatial
/// commands also write `Transform`/`Hierarchy`, which only spatial-phase
/// systems of later phases touch.
pub fn command_system() -> System {
    use Access::*;
    System {
        decl: decl(
            "core.input.apply_commands",
            Phase::Input,
            &[Inputs, Entities],
            &[Entities, Position, Velocity, Effects],
        ),
        run: SystemFn::Authoritative(apply_commands),
    }
}

/// The spatial systems (`SPEC.md` §10.8): `core.sim.spin` (Simulation)
/// and `core.hierarchy.propagate` (HierarchyPropagation, mandatory in a
/// spatial world). Combine with [`command_system`] and any world systems.
pub fn spatial_systems() -> Vec<System> {
    use Access::*;
    vec![
        System {
            decl: decl(
                "core.sim.spin",
                Phase::Simulation,
                &[Entities, Transform],
                &[Transform],
            ),
            run: SystemFn::Authoritative(spin),
        },
        System {
            decl: decl(
                PROPAGATE_SYSTEM_ID,
                Phase::HierarchyPropagation,
                &[Entities, Transform, Hierarchy],
                &[GlobalTransform],
            ),
            run: SystemFn::Authoritative(propagate),
        },
    ]
}

/// The core system set, in arbitrary order (the scheduler orders them).
pub fn core_systems() -> Vec<System> {
    use Access::*;
    vec![
        command_system(),
        System {
            decl: decl(
                "core.presim.jitter",
                Phase::PreSimulation,
                &[Entities, Velocity, Rng],
                &[Velocity, Rng],
            ),
            run: SystemFn::Authoritative(jitter),
        },
        System {
            decl: decl(
                "core.sim.gravity",
                Phase::Simulation,
                &[Entities, Gravity, Velocity],
                &[Velocity],
            ),
            run: SystemFn::Authoritative(gravity),
        },
        System {
            decl: decl(
                "core.physics.integrate",
                Phase::Physics,
                &[Entities, Position, Velocity],
                &[Position],
            ),
            run: SystemFn::Authoritative(integrate),
        },
        System {
            decl: decl(
                "core.post.confine",
                Phase::PostSimulation,
                &[Entities, Position, Velocity],
                &[Position, Velocity],
            ),
            run: SystemFn::Authoritative(confine),
        },
        System {
            decl: decl(
                "core.present.extract",
                Phase::Presentation,
                &[Entities, Position],
                &[],
            ),
            run: SystemFn::Presentation(extract),
        },
    ]
}

/// Input phase: apply frozen commands in canonical input order.
/// A stale entity handle fails the tick.
fn apply_commands(ctx: &mut TickCtx) -> Result<(), TickError> {
    for i in 0..ctx.inputs().len() {
        ctx.consume_fuel(1)?;
        match ctx.inputs()[i].command {
            Command::Spawn { position, velocity } => {
                ctx.spawn(Body { position, velocity })?;
            }
            Command::Despawn(id) => ctx.state.despawn(id)?,
            Command::SetVelocity(id, v) => ctx.state.body_mut(id)?.velocity = v,
            Command::Emit { class, payload } => ctx.stage_effect(class, payload)?,
            Command::SpawnSpatial {
                parent,
                local,
                kind,
                spin_rate,
            } => {
                ctx.spawn_spatial(parent, local, kind, spin_rate)?;
            }
            Command::SetParent { child, parent } => ctx.state.set_parent(child, parent)?,
            Command::Move {
                entity,
                heading,
                intent,
                speed,
            } => {
                let sp = ctx.state.spatial_mut(entity)?;
                let d = move_delta(heading, intent, speed)?;
                if d != [0; 3] {
                    sp.local.pos = sp.local.pos.checked_add_raw(d)?;
                    sp.local.rot = QuatA::from_yaw(heading);
                }
            }
        }
    }
    Ok(())
}

/// Simulation: for every spatial entity with a non-zero spin rate
/// (canonical order, 1 fuel each): `spin_phase += spin_rate` (wrapping,
/// as u32), then `local.rot = QuatA::from_turn(spin_phase)`.
fn spin(ctx: &mut TickCtx) -> Result<(), TickError> {
    for i in 0..ctx.state.slots.len() {
        let Some(sp) = ctx.state.slots[i].spatial else {
            continue;
        };
        if sp.spin_rate == 0 || ctx.state.slots[i].body.is_none() {
            continue;
        }
        ctx.consume_fuel(1)?;
        let sp = ctx.state.slots[i].spatial.as_mut().expect("checked");
        sp.spin_phase = sp.spin_phase.wrapping_add(sp.spin_rate as u32);
        sp.local.rot = QuatA::from_turn(sp.spin_phase);
    }
    Ok(())
}

/// HierarchyPropagation: recompute global transforms.
fn propagate(ctx: &mut TickCtx) -> Result<(), TickError> {
    ctx.propagate_hierarchy()
}

/// Apply `f` to every live body in canonical order (ascending slot index),
/// charging 1 fuel each. Iterates in place: no id list is collected.
fn for_each_body(
    ctx: &mut TickCtx,
    mut f: impl FnMut(&mut Body, &mut WorldState) -> Result<(), TickError>,
) -> Result<(), TickError> {
    for i in 0..ctx.state.slots.len() {
        let Some(mut body) = ctx.state.slots[i].body else {
            continue;
        };
        ctx.consume_fuel(1)?;
        f(&mut body, ctx.state)?;
        ctx.state.slots[i].body = Some(body);
    }
    Ok(())
}

/// PreSimulation: x-velocity += uniform raw offset in `[-256, 255]`
/// (`(rng & 0x1FF) - 256`), one PRNG draw per live entity, then clamp.
fn jitter(ctx: &mut TickCtx) -> Result<(), TickError> {
    for_each_body(ctx, |b, s| {
        let d = (s.rng_mut().next_u64() & 0x1FF) as i32 - 256;
        b.velocity.x = b.velocity.x.checked_add(Fixed::from_raw(d))?;
        b.velocity = b.velocity.clamp_abs(MAX_SPEED);
        Ok(())
    })
}

/// Simulation: velocity += gravity, then clamp.
fn gravity(ctx: &mut TickCtx) -> Result<(), TickError> {
    for_each_body(ctx, |b, s| {
        b.velocity = b.velocity.checked_add(s.gravity())?.clamp_abs(MAX_SPEED);
        Ok(())
    })
}

/// Physics: position += velocity (checked).
fn integrate(ctx: &mut TickCtx) -> Result<(), TickError> {
    for_each_body(ctx, |b, _| {
        b.position = b.position.checked_add(b.velocity)?;
        Ok(())
    })
}

/// Reflect one axis: clamp `p` into `[-limit, limit]`; on contact point the
/// velocity back inward.
fn reflect(p: &mut Fixed, v: &mut Fixed, limit: Fixed) -> Result<(), TickError> {
    let lo = limit.checked_neg()?;
    if *p > limit {
        *p = limit;
        if *v > Fixed::ZERO {
            *v = v.checked_neg()?;
        }
    } else if *p < lo {
        *p = lo;
        if *v < Fixed::ZERO {
            *v = v.checked_neg()?;
        }
    }
    Ok(())
}

/// PostSimulation: keep bodies inside the world bounds.
fn confine(ctx: &mut TickCtx) -> Result<(), TickError> {
    let limit = ctx.bounds();
    for_each_body(ctx, |b, _| {
        let (p, v) = (&mut b.position, &mut b.velocity);
        reflect(&mut p.x, &mut v.x, limit)?;
        reflect(&mut p.y, &mut v.y, limit)?;
        reflect(&mut p.z, &mut v.z, limit)?;
        Ok(())
    })
}

/// Presentation: extract positions for rendering. Read-only by type.
fn extract(state: &WorldState, frame: &mut PresentationFrame) -> Result<(), FrameError> {
    for (id, b) in state.entities() {
        frame.push(id, b.position)?;
    }
    Ok(())
}
