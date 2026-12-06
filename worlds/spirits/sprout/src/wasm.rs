//! wasm32 boundary: the two `vudo_world_v1` imports and the exports. The
//! guest is single-threaded; exports must not be re-entered (a host import
//! never calls back into the guest).

use core::cell::RefCell;

use crate::grow::NODE_BYTES;
use crate::guest::{status, Guest, Host};

#[link(wasm_import_module = "vudo_world_v1")]
extern "C" {
    fn host_time_monotonic_us() -> i64;
    fn host_input_poll(buf_ptr: i32, buf_cap: i32, result_ptr: i32, result_len: i32) -> i32;
}

fn ptr<T>(p: *const T) -> i32 {
    p as usize as i32
}

/// The real imports.
struct WasmHost;

impl Host for WasmHost {
    fn time_monotonic_us(&mut self) -> i64 {
        // SAFETY: no arguments; the host returns a value.
        unsafe { host_time_monotonic_us() }
    }
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32 {
        let cap = i32::try_from(buf.len() * 8).unwrap_or(i32::MAX);
        // SAFETY: both ranges are live, exclusively borrowed guest memory
        // of the stated sizes; the host validates them before writing.
        unsafe { host_input_poll(ptr(buf.as_mut_ptr()), cap, ptr(result.as_mut_ptr()), 24) }
    }
}

struct Global(RefCell<Option<Guest<WasmHost>>>);
// SAFETY: wasm32-unknown-unknown without threads: one thread.
unsafe impl Sync for Global {}
static SPROUT: Global = Global(RefCell::new(None));

fn with<T>(missing: T, f: impl FnOnce(&mut Guest<WasmHost>) -> T) -> T {
    match SPROUT.0.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map_or(missing, f),
        Err(_) => missing,
    }
}

/// Creates the unseeded world at tick 0; INVALID_ARGUMENT if repeated.
#[no_mangle]
pub extern "C" fn init() -> i32 {
    let Ok(mut g) = SPROUT.0.try_borrow_mut() else {
        return status::INTERNAL_ERROR;
    };
    if g.is_some() {
        return status::INVALID_ARGUMENT;
    }
    *g = Some(Guest::init(WasmHost));
    status::SUCCESS
}

/// Polls input and runs exactly one tick.
#[no_mangle]
pub extern "C" fn tick() -> i32 {
    with(status::INTERNAL_ERROR, |s| s.tick())
}

/// Polls input and runs the guest-owned §3.5 loop (0..=4 ticks).
#[no_mangle]
pub extern "C" fn frame() -> i32 {
    with(status::INTERNAL_ERROR, |s| s.frame())
}

/// Pointer to the 32-byte committed state hash, 0 before init.
#[no_mangle]
pub extern "C" fn state_hash_ptr() -> i32 {
    with(0, |s| ptr(s.state_hash().as_ptr()))
}

/// Committed world tick, -1 before init.
#[no_mangle]
pub extern "C" fn world_tick() -> i64 {
    with(-1, |s| s.world().tick() as i64)
}

/// Pointer to the hashed state bytes (tag, 0x00, body), 0 before init.
#[no_mangle]
pub extern "C" fn state_bytes_ptr() -> i32 {
    with(0, |s| ptr(s.state_bytes().as_ptr()))
}

/// Length of the hashed state bytes, 0 before init.
#[no_mangle]
pub extern "C" fn state_bytes_len() -> i32 {
    with(0, |s| s.state_bytes().len() as i32)
}

/// Pointer to the node records (16 bytes each), 0 before init.
#[no_mangle]
pub extern "C" fn sprout_nodes_ptr() -> i32 {
    with(0, |s| ptr(s.world().nodes().as_ptr()))
}

/// Number of node records, 0 before init.
#[no_mangle]
pub extern "C" fn sprout_nodes_count() -> i32 {
    const _: () = assert!(NODE_BYTES == 16);
    with(0, |s| s.world().nodes().len() as i32)
}

/// Pointer to the 16-byte meta record, 0 before init.
#[no_mangle]
pub extern "C" fn sprout_meta_ptr() -> i32 {
    with(0, |s| ptr(s.world().meta().as_ptr()))
}
