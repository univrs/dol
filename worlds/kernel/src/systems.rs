//! Reference system set for the minimal world (Appendix A). Every system
//! iterates entities in canonical order and charges 1 fuel per input or
//! per live entity.

use crate::fixed::Fixed;
use crate::kernel::{
    Body, Command, FrameError, PresentationFrame, System, SystemFn, TickCtx, TickError, WorldState,
};
use crate::manifest::MAX_SPEED;
use crate::schedule::{Access, Phase, SystemDecl};

fn decl(id: &str, phase: Phase, reads: &[Access], writes: &[Access]) -> SystemDecl {
    SystemDecl {
        id: id.to_string(),
        phase,
        reads: reads.to_vec(),
        writes: writes.to_vec(),
        deps: Vec::new(),
    }
}

/// The core system set, in arbitrary order (the scheduler orders them).
pub fn core_systems() -> Vec<System> {
    use Access::*;
    vec![
        System {
            decl: decl(
                "core.input.apply_commands",
                Phase::Input,
                &[Inputs, Entities],
                &[Entities, Position, Velocity, Effects],
            ),
            run: SystemFn::Authoritative(apply_commands),
        },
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
        }
    }
    Ok(())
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
