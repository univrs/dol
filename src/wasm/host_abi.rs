//! Canonical VUDO host ABI (Spirit Hosting Plan, decision D2; RFC 0004 D2).
//!
//! Two import modules exist, both with functions named `host_*`:
//!
//! - [`HOST_MODULE`] (`"vudo"`): the 16 legacy imports registered by the
//!   VUDO VM linker (`univrs/vudo`, `vudo_vm/src/linker.rs`), table
//!   [`HOST_FUNCTIONS`].
//! - [`WORLD_V1_MODULE`] (`"vudo_world_v1"`): the 17 world imports, the 16
//!   of RFC 0003 §10.6 plus `host_rule_check` (RFC 0007), table
//!   [`WORLD_V1_FUNCTIONS`].
//!
//! A bodiless `sex fun` in DOL compiles to an import from whichever table
//! holds its name (the names are disjoint), with exactly that table's WASM
//! types, so the module links in the VM and in the world hosts.
//!
//! `worlds/abi/vudo-world-v1.toml` is the source of truth for both tables:
//! `tests/worlds_abi_source.rs` checks them against it entry for entry, and
//! `tests/wasm_host_abi.rs` pins the legacy table independently.

use wasm_encoder::ValType;

/// WASM import module providing all host functions.
pub const HOST_MODULE: &str = "vudo";

/// One host function as registered by the VUDO VM linker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostFunction {
    /// Import name (always `host_*`).
    pub name: &'static str,
    /// WASM parameter types.
    pub params: &'static [ValType],
    /// WASM result type (every VM host function returns exactly one value).
    pub result: ValType,
    /// Indices `i` where params `(i, i + 1)` are an input byte string
    /// `(ptr, len)`. A DOL `string` argument lowers to such a pair.
    pub str_pairs: &'static [usize],
    /// Indices of every param that is a pointer into guest linear memory
    /// (string pairs, output buffers, 32-byte account ids).
    pub ptr_params: &'static [usize],
}

impl HostFunction {
    /// Whether the host reads or writes guest memory through any parameter,
    /// so the importing module must define and export `memory`.
    pub fn takes_pointer(&self) -> bool {
        !self.ptr_params.is_empty()
    }
}

use ValType::{I32, I64};

/// All host functions provided by the VUDO VM, in linker registration order.
pub const HOST_FUNCTIONS: &[HostFunction] = &[
    // Time
    HostFunction {
        name: "host_time_now",
        params: &[],
        result: I64,
        str_pairs: &[],
        ptr_params: &[],
    },
    // Random
    HostFunction {
        name: "host_random_bytes",
        params: &[I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0],
    },
    // Logging: (level, ptr, len)
    HostFunction {
        name: "host_log",
        params: &[I32, I32, I32],
        result: I32,
        str_pairs: &[1],
        ptr_params: &[1],
    },
    // Storage: (key_ptr, key_len, val_ptr, val_cap|val_len)
    HostFunction {
        name: "host_storage_read",
        params: &[I32, I32, I32, I32],
        result: I32,
        str_pairs: &[0],
        ptr_params: &[0, 2],
    },
    HostFunction {
        name: "host_storage_write",
        params: &[I32, I32, I32, I32],
        result: I32,
        str_pairs: &[0, 2],
        ptr_params: &[0, 2],
    },
    HostFunction {
        name: "host_storage_delete",
        params: &[I32, I32],
        result: I32,
        str_pairs: &[0],
        ptr_params: &[0],
    },
    // Network
    HostFunction {
        name: "host_network_connect",
        params: &[I32, I32],
        result: I64,
        str_pairs: &[0],
        ptr_params: &[0],
    },
    HostFunction {
        name: "host_network_listen",
        params: &[I32],
        result: I64,
        str_pairs: &[],
        ptr_params: &[],
    },
    HostFunction {
        name: "host_network_broadcast",
        params: &[I32, I32],
        result: I64,
        str_pairs: &[0],
        ptr_params: &[0],
    },
    HostFunction {
        name: "host_network_recv",
        params: &[I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0],
    },
    // Credit
    HostFunction {
        name: "host_credit_balance",
        params: &[I32],
        result: I64,
        str_pairs: &[],
        ptr_params: &[0],
    },
    HostFunction {
        name: "host_credit_transfer",
        params: &[I32, I32, I64],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 1],
    },
    HostFunction {
        name: "host_credit_reserve",
        params: &[I32, I64],
        result: I64,
        str_pairs: &[],
        ptr_params: &[0],
    },
    HostFunction {
        name: "host_credit_release",
        params: &[I64],
        result: I32,
        str_pairs: &[],
        ptr_params: &[],
    },
    HostFunction {
        name: "host_credit_consume",
        params: &[I64],
        result: I32,
        str_pairs: &[],
        ptr_params: &[],
    },
    HostFunction {
        name: "host_credit_available",
        params: &[I32],
        result: I64,
        str_pairs: &[],
        ptr_params: &[0],
    },
];

/// WASM import module of the world ABI (RFC 0003 §10.3, §10.6).
pub const WORLD_V1_MODULE: &str = "vudo_world_v1";

/// All `vudo_world_v1` host functions, in `worlds/abi/vudo-world-v1.toml`
/// order. Every param is i32 (pointer, length, handle, flag or version);
/// only `host_time_monotonic_us` returns i64. `ptr_params` are the params
/// named `*_ptr` in the TOML; `str_pairs` are the input `bytes` ranges, so a
/// DOL `string` (e.g. a capability name literal) can be passed there.
pub const WORLD_V1_FUNCTIONS: &[HostFunction] = &[
    // world.core.v1: (name_ptr, name_len, version, result_ptr, result_len)
    HostFunction {
        name: "host_capability_query",
        params: &[I32, I32, I32, I32, I32],
        result: I32,
        str_pairs: &[0],
        ptr_params: &[0, 3],
    },
    HostFunction {
        name: "host_rule_check",
        params: &[I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[],
    },
    // world.time.v1
    HostFunction {
        name: "host_time_monotonic_us",
        params: &[],
        result: I64,
        str_pairs: &[],
        ptr_params: &[],
    },
    // world.input.v1: (buf_ptr, buf_cap, result_ptr, result_len)
    HostFunction {
        name: "host_input_poll",
        params: &[I32, I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    // (enable)
    HostFunction {
        name: "host_pointer_lock",
        params: &[I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[],
    },
    // world.render.v1: (out_ptr, out_len)
    HostFunction {
        name: "host_surface_info",
        params: &[I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0],
    },
    // (desc_ptr, desc_len, handle_out_ptr)
    HostFunction {
        name: "host_gpu_create_mesh",
        params: &[I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    HostFunction {
        name: "host_gpu_create_texture",
        params: &[I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    HostFunction {
        name: "host_gpu_create_material",
        params: &[I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    // (handle)
    HostFunction {
        name: "host_gpu_destroy",
        params: &[I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[],
    },
    // (packet_ptr, packet_len)
    HostFunction {
        name: "host_gpu_submit",
        params: &[I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0],
    },
    // world.physics.v1: (req_ptr, req_len, result_ptr, result_len)
    HostFunction {
        name: "host_physics_move_character",
        params: &[I32, I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    HostFunction {
        name: "host_physics_raycast",
        params: &[I32, I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[0, 2],
    },
    // world.asset.v1: (hash_ptr, hash_len, handle_out_ptr)
    HostFunction {
        name: "host_asset_request",
        params: &[I32, I32, I32],
        result: I32,
        str_pairs: &[0],
        ptr_params: &[0, 2],
    },
    // (handle, buf_ptr, buf_cap, result_ptr, result_len)
    HostFunction {
        name: "host_asset_poll",
        params: &[I32, I32, I32, I32, I32],
        result: I32,
        str_pairs: &[],
        ptr_params: &[1, 3],
    },
    // world.network.v1: (world_id_ptr, world_id_len, buf_ptr, buf_cap,
    // result_ptr, result_len)
    HostFunction {
        name: "host_world_fetch",
        params: &[I32, I32, I32, I32, I32, I32],
        result: I32,
        str_pairs: &[0],
        ptr_params: &[0, 2, 4],
    },
    // world.identity.v1: (key, ctx, msg, sig) as four (ptr, len) pairs
    HostFunction {
        name: "host_crypto_verify",
        params: &[I32, I32, I32, I32, I32, I32, I32, I32],
        result: I32,
        str_pairs: &[0, 2, 4, 6],
        ptr_params: &[0, 2, 4, 6],
    },
];

/// Look up a legacy (`vudo`) host function by its import name.
pub fn lookup(name: &str) -> Option<&'static HostFunction> {
    HOST_FUNCTIONS.iter().find(|f| f.name == name)
}

/// Look up a host function in every import module.
///
/// Returns the import module ([`HOST_MODULE`] or [`WORLD_V1_MODULE`]) and
/// the function. The two tables never share a name.
pub fn lookup_import(name: &str) -> Option<(&'static str, &'static HostFunction)> {
    lookup(name).map(|f| (HOST_MODULE, f)).or_else(|| {
        WORLD_V1_FUNCTIONS
            .iter()
            .find(|f| f.name == name)
            .map(|f| (WORLD_V1_MODULE, f))
    })
}

/// Comma-separated list of all legacy host function names (for diagnostics).
pub fn names() -> String {
    HOST_FUNCTIONS
        .iter()
        .map(|f| f.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Comma-separated list of all `vudo_world_v1` function names.
pub fn world_v1_names() -> String {
    WORLD_V1_FUNCTIONS
        .iter()
        .map(|f| f.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a DOL-declared WASM type can be converted to/from a host type.
///
/// Integer widths convert (wrap / sign-extend at the call site); floats only
/// match floats. The VM ABI has no float parameters or results.
pub(crate) fn is_compatible(dol: ValType, host: ValType) -> bool {
    matches!(
        (dol, host),
        (I32 | I64, I32 | I64) | (ValType::F64, ValType::F64) | (ValType::F32, ValType::F32)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_pairs_are_i32_pointer_and_length() {
        for f in HOST_FUNCTIONS.iter().chain(WORLD_V1_FUNCTIONS) {
            for &i in f.str_pairs {
                assert_eq!(f.params.get(i), Some(&I32), "{} ptr {}", f.name, i);
                assert_eq!(f.params.get(i + 1), Some(&I32), "{} len {}", f.name, i + 1);
                assert!(
                    f.ptr_params.contains(&i),
                    "{} pair ptr {} not a pointer",
                    f.name,
                    i
                );
            }
            for &i in f.ptr_params {
                assert_eq!(f.params.get(i), Some(&I32), "{} ptr {}", f.name, i);
            }
        }
    }

    #[test]
    fn legacy_and_world_v1_names_are_disjoint() {
        for f in WORLD_V1_FUNCTIONS {
            assert!(lookup(f.name).is_none(), "{} is in both tables", f.name);
            assert_eq!(lookup_import(f.name), Some((WORLD_V1_MODULE, f)));
        }
        for f in HOST_FUNCTIONS {
            assert_eq!(lookup_import(f.name), Some((HOST_MODULE, f)));
        }
    }
}
