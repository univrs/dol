//! Native reference host for the `vudo_world_v1` ABI (RFC 0.2.2 Phase P3a).
//!
//! * [`abi`] loads `worlds/abi/vudo-world-v1.toml`, the source of truth.
//! * [`linker::new_linker`] registers all 16 imports and refuses to build
//!   if any registration differs from the TOML.
//! * [`HostState`] is the per-instance store data: capability policy,
//!   its entries in the host-wide, owner-tracked handle tables, the headless
//!   GPU fake, the input queue, the in-memory asset and world stores, and
//!   the monotonic clock.
//!
//! See `README.md` for what is implemented and what is Unavailable.
//!
//! ```
//! use vudo_world_host_native::{linker::new_linker, CapabilityPolicy, HostConfig, HostState};
//! let engine = wasmtime::Engine::default();
//! let linker = new_linker(&engine).unwrap();
//! let state = HostState::new(CapabilityPolicy::grant_all(), HostConfig::default());
//! let mut store = wasmtime::Store::new(&engine, state);
//! let module = wasmtime::Module::new(&engine, r#"(module
//!     (import "vudo_world_v1" "host_time_monotonic_us" (func $t (result i64)))
//!     (func (export "now") (result i64) call $t))"#).unwrap();
//! let instance = linker.instantiate(&mut store, &module).unwrap();
//! let now = instance.get_typed_func::<(), i64>(&mut store, "now").unwrap();
//! assert!(now.call(&mut store, ()).unwrap() >= 0);
//! ```

#![warn(missing_docs)]

pub mod abi;
pub mod capability;
pub mod guest;
pub mod handles;
pub mod host;
pub mod linker;
pub mod records;
pub mod status;

pub use capability::{CapState, CapabilityPolicy, Decision, Family};
pub use host::{
    AssetSource, Clock, HostConfig, HostState, InputEvent, ManualClock, RecordedPacket, Surface,
};
