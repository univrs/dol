//! Registers every `vudo_world_v1` import and checks the registrations
//! against the ABI TOML (§20.1: no silent divergence).

use wasmtime::{Caller, Engine, Extern, Linker, Store};

use crate::abi::spec;
use crate::capability::Family;
use crate::guest::Guest;
use crate::host::{HostConfig, HostState};
use crate::status::{
    Status, INTERNAL_ERROR, INVALID_ARGUMENT, OUT_OF_BOUNDS, RESOURCE_UNAVAILABLE,
};
use crate::CapabilityPolicy;

/// Import module name.
pub const MODULE: &str = "vudo_world_v1";

/// Runs `f` after the capability gate, with the guest's exported memory.
/// A guest without a `memory` export gets OUT_OF_BOUNDS (step 2).
fn with_guest(
    caller: &mut Caller<'_, HostState>,
    family: Family,
    f: impl FnOnce(&mut HostState, &mut Guest<'_>) -> Status<i32>,
) -> i32 {
    if let Err(s) = caller.data().gate(family) {
        return s;
    }
    let Some(memory) = caller.get_export("memory").and_then(Extern::into_memory) else {
        return OUT_OF_BOUNDS;
    };
    let (bytes, state) = memory.data_and_store_mut(&mut *caller);
    let mut guest = Guest { bytes };
    f(state, &mut guest).unwrap_or_else(|s| s)
}

/// Runs `f` after the capability gate, for imports without pointers.
fn gated(
    caller: &mut Caller<'_, HostState>,
    family: Family,
    f: impl FnOnce(&mut HostState) -> Status<i32>,
) -> i32 {
    match caller.data().gate(family) {
        Ok(()) => f(caller.data_mut()).unwrap_or_else(|s| s),
        Err(s) => s,
    }
}

/// Families this host registers but does not implement: the gate always
/// fails (REGISTERED -> RESOURCE_UNAVAILABLE), so the body never runs.
fn unimplemented_family(caller: &mut Caller<'_, HostState>, family: Family) -> i32 {
    gated(caller, family, |_| Err(INTERNAL_ERROR))
}

/// VCIL v3 event kind of a check that trapped, ran out of fuel or returned a
/// value other than 0 or 1.
const RULE_FAILURE: i32 = 0x8002;

/// `host_rule_check(i)` (RFC 0007): run the guest's `i`-th `dol_rule.`
/// export as a nested call. 1 holds, 0 violated; on a trap or a bad return
/// value, record `rule_failure` through the guest's `vcil_record_event` and
/// return 2, or RESOURCE_UNAVAILABLE (or the recorder's own negative status)
/// if it cannot be recorded. This host meters no fuel, so a check that never returns is not
/// caught here (compiled checks are loop-free, RFC 0007 §4).
fn rule_check(mut c: Caller<'_, HostState>, index: i32) -> i32 {
    let Some(name) = c.data().rule_export(index) else {
        return INVALID_ARGUMENT;
    };
    let Some(check) = c.get_export(&name).and_then(Extern::into_func) else {
        return INVALID_ARGUMENT;
    };
    let aux = match check.typed::<(), i32>(&c).map(|f| f.call(&mut c, ())) {
        Ok(Ok(r @ (0 | 1))) => return r,
        Ok(Ok(_)) | Err(_) => 3, // a value other than 0 or 1, or no i32 at all
        Ok(Err(_)) => 1,         // trapped
    };
    let Some(record) = c
        .get_export("vcil_record_event")
        .and_then(Extern::into_func)
        .and_then(|f| f.typed::<(i32, i32, i32, i32, i32, i32), i32>(&c).ok())
    else {
        return RESOURCE_UNAVAILABLE;
    };
    match record.call(&mut c, (RULE_FAILURE, aux, index, 0, 0, 0)) {
        Ok(status) if status < 0 => status, // passed through (e.g. a full log)
        Ok(_) => 2,
        Err(_) => INTERNAL_ERROR, // the guest's own recorder trapped
    }
}

/// Adds all 17 `vudo_world_v1` functions to `linker`.
pub fn add_to_linker(linker: &mut Linker<HostState>) -> anyhow::Result<()> {
    linker.func_wrap(
        MODULE,
        "host_capability_query",
        |mut c: Caller<'_, HostState>, np: i32, nl: i32, v: i32, rp: i32, rl: i32| -> i32 {
            with_guest(&mut c, Family::Core, |s, g| {
                s.op_capability_query(g, np, nl, v, rp, rl)
            })
        },
    )?;
    linker.func_wrap(MODULE, "host_rule_check", rule_check)?;
    linker.func_wrap(
        MODULE,
        "host_time_monotonic_us",
        |mut c: Caller<'_, HostState>| -> i64 {
            match c.data().gate(Family::Time) {
                Ok(()) => c.data_mut().op_time_monotonic_us(),
                Err(s) => i64::from(s),
            }
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_input_poll",
        |mut c: Caller<'_, HostState>, bp: i32, bc: i32, rp: i32, rl: i32| -> i32 {
            with_guest(&mut c, Family::Input, |s, g| {
                s.op_input_poll(g, bp, bc, rp, rl)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_pointer_lock",
        |mut c: Caller<'_, HostState>, enable: i32| -> i32 {
            gated(&mut c, Family::Input, |s| s.op_pointer_lock(enable))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_surface_info",
        |mut c: Caller<'_, HostState>, p: i32, l: i32| -> i32 {
            with_guest(&mut c, Family::Render, |s, g| s.op_surface_info(g, p, l))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_gpu_create_mesh",
        |mut c: Caller<'_, HostState>, p: i32, l: i32, o: i32| -> i32 {
            with_guest(&mut c, Family::Render, |s, g| {
                s.op_gpu_create_mesh(g, p, l, o)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_gpu_create_texture",
        |mut c: Caller<'_, HostState>, p: i32, l: i32, o: i32| -> i32 {
            with_guest(&mut c, Family::Render, |s, g| {
                s.op_gpu_create_texture(g, p, l, o)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_gpu_create_material",
        |mut c: Caller<'_, HostState>, p: i32, l: i32, o: i32| -> i32 {
            with_guest(&mut c, Family::Render, |s, g| {
                s.op_gpu_create_material(g, p, l, o)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_gpu_destroy",
        |mut c: Caller<'_, HostState>, h: i32| -> i32 {
            gated(&mut c, Family::Render, |s| s.op_gpu_destroy(h))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_gpu_submit",
        |mut c: Caller<'_, HostState>, p: i32, l: i32| -> i32 {
            with_guest(&mut c, Family::Render, |s, g| s.op_gpu_submit(g, p, l))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_physics_move_character",
        |mut c: Caller<'_, HostState>, _: i32, _: i32, _: i32, _: i32| -> i32 {
            unimplemented_family(&mut c, Family::Physics)
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_physics_raycast",
        |mut c: Caller<'_, HostState>, _: i32, _: i32, _: i32, _: i32| -> i32 {
            unimplemented_family(&mut c, Family::Physics)
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_asset_request",
        |mut c: Caller<'_, HostState>, p: i32, l: i32, o: i32| -> i32 {
            with_guest(&mut c, Family::Asset, |s, g| s.op_asset_request(g, p, l, o))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_asset_poll",
        |mut c: Caller<'_, HostState>, h: i32, bp: i32, bc: i32, rp: i32, rl: i32| -> i32 {
            with_guest(&mut c, Family::Asset, |s, g| {
                s.op_asset_poll(g, h, bp, bc, rp, rl)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_world_fetch",
        |mut c: Caller<'_, HostState>,
         ip: i32,
         il: i32,
         bp: i32,
         bc: i32,
         rp: i32,
         rl: i32|
         -> i32 {
            with_guest(&mut c, Family::Network, |s, g| {
                s.op_world_fetch(g, ip, il, bp, bc, rp, rl)
            })
        },
    )?;
    linker.func_wrap(
        MODULE,
        "host_crypto_verify",
        |mut c: Caller<'_, HostState>,
         _: i32,
         _: i32,
         _: i32,
         _: i32,
         _: i32,
         _: i32,
         _: i32,
         _: i32|
         -> i32 { unimplemented_family(&mut c, Family::Identity) },
    )?;
    Ok(())
}

/// One registered import: (name, params, results) as wasm type names.
pub type Signature = (String, Vec<String>, Vec<String>);

/// Every `vudo_world_v1` function `linker` actually has, with the types
/// Wasmtime reports for it.
pub fn registered_signatures(
    linker: &Linker<HostState>,
    store: &mut Store<HostState>,
) -> Vec<Signature> {
    let externs: Vec<(String, Extern)> = linker
        .iter(&mut *store)
        .filter(|(m, _, _)| *m == MODULE)
        .map(|(_, n, e)| (n.to_string(), e))
        .collect();
    externs
        .into_iter()
        .map(|(name, e)| {
            let ty = e.into_func().expect("only functions").ty(&*store);
            (
                name,
                ty.params().map(|p| p.to_string()).collect(),
                ty.results().map(|r| r.to_string()).collect(),
            )
        })
        .collect()
}

/// Compares registrations with the TOML. Returns every mismatch: a
/// differing signature, a TOML function that is not registered, or a
/// registered function the TOML does not declare.
pub fn diff_against_abi(registered: &[Signature]) -> Vec<String> {
    let mut problems = Vec::new();
    let abi = spec();
    for f in &abi.functions {
        let want_results = vec![f.result.clone()];
        match registered.iter().find(|(n, _, _)| *n == f.name) {
            None => problems.push(format!("{}: in TOML, not registered", f.name)),
            Some((_, p, r)) if *p != f.params || *r != want_results => problems.push(format!(
                "{}: registered ({p:?}) -> {r:?}, TOML ({:?}) -> {:?}",
                f.name, f.params, want_results
            )),
            Some(_) => {}
        }
    }
    for (n, _, _) in registered {
        if abi.function(n).is_none() {
            problems.push(format!("{n}: registered, not in TOML"));
        }
    }
    problems
}

/// A linker with every import registered and checked against the TOML.
///
/// # Errors
///
/// Fails if any registration differs from `worlds/abi/vudo-world-v1.toml`.
pub fn new_linker(engine: &Engine) -> anyhow::Result<Linker<HostState>> {
    let mut linker = Linker::new(engine);
    add_to_linker(&mut linker)?;
    let mut scratch = Store::new(
        engine,
        HostState::new(CapabilityPolicy::undecided(), HostConfig::default()),
    );
    let problems = diff_against_abi(&registered_signatures(&linker, &mut scratch));
    anyhow::ensure!(problems.is_empty(), "ABI divergence: {problems:#?}");
    Ok(linker)
}
