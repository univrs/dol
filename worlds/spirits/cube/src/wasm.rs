//! `cube.wasm` boundary: `vudo_world_v1` imports and the exports listed in
//! `README.md`. wasm32 only. The guest is single-threaded; exports must not
//! be re-entered (a host import never calls back into the guest).

use core::cell::RefCell;

use crate::spirit::{Imports, Spirit};
use crate::status::{INTERNAL_ERROR, INVALID_ARGUMENT, SUCCESS};

#[link(wasm_import_module = "vudo_world_v1")]
extern "C" {
    fn host_time_monotonic_us() -> i64;
    fn host_input_poll(buf_ptr: i32, buf_cap: i32, result_ptr: i32, result_len: i32) -> i32;
    fn host_surface_info(out_ptr: i32, out_len: i32) -> i32;
    fn host_gpu_create_mesh(desc_ptr: i32, desc_len: i32, handle_out_ptr: i32) -> i32;
    fn host_gpu_create_material(desc_ptr: i32, desc_len: i32, handle_out_ptr: i32) -> i32;
    fn host_gpu_submit(packet_ptr: i32, packet_len: i32) -> i32;
}

/// Pointers and lengths are i32 (§10.4); wasm32 addresses fit.
fn ptr<T>(p: *const T) -> i32 {
    p as usize as i32
}
fn len(bytes: usize) -> i32 {
    i32::try_from(bytes).unwrap_or(i32::MAX)
}

struct WasmHost;

impl Imports for WasmHost {
    fn time_monotonic_us(&mut self) -> i64 {
        // SAFETY: no arguments; the host returns a value.
        unsafe { host_time_monotonic_us() }
    }
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32 {
        // SAFETY: both ranges are live, exclusively borrowed guest memory
        // of the stated sizes; the host validates them before writing.
        unsafe {
            host_input_poll(
                ptr(buf.as_mut_ptr()),
                len(buf.len() * 8),
                ptr(result.as_mut_ptr()),
                24,
            )
        }
    }
    fn surface_info(&mut self, out: &mut [u32; 6]) -> i32 {
        // SAFETY: as above.
        unsafe { host_surface_info(ptr(out.as_mut_ptr()), 24) }
    }
    fn gpu_create_mesh(&mut self, desc: &[u32], handle: &mut u32) -> i32 {
        // SAFETY: the host only reads `desc` and writes one u32 to `handle`.
        unsafe { host_gpu_create_mesh(ptr(desc.as_ptr()), len(desc.len() * 4), ptr(handle)) }
    }
    fn gpu_create_material(&mut self, desc: &[u32], handle: &mut u32) -> i32 {
        // SAFETY: as above.
        unsafe { host_gpu_create_material(ptr(desc.as_ptr()), len(desc.len() * 4), ptr(handle)) }
    }
    fn gpu_submit(&mut self, packet: &[u8]) -> i32 {
        // SAFETY: the host copies `packet` before returning (§14.2).
        unsafe { host_gpu_submit(ptr(packet.as_ptr()), len(packet.len())) }
    }
}

struct Global(RefCell<Option<Spirit<WasmHost>>>);
// SAFETY: wasm32-unknown-unknown without threads: one thread only.
unsafe impl Sync for Global {}
static SPIRIT: Global = Global(RefCell::new(None));

fn with<R>(missing: R, f: impl FnOnce(&mut Spirit<WasmHost>) -> R) -> R {
    match SPIRIT.0.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map_or(missing, f),
        Err(_) => missing,
    }
}

/// world.core.v1: called once after instantiation. INVALID_ARGUMENT if
/// called twice.
#[no_mangle]
pub extern "C" fn init() -> i32 {
    let Ok(mut g) = SPIRIT.0.try_borrow_mut() else {
        return INTERNAL_ERROR;
    };
    if g.is_some() {
        return INVALID_ARGUMENT;
    }
    match Spirit::init(WasmHost) {
        Ok(s) => {
            *g = Some(s);
            SUCCESS
        }
        Err(st) => st,
    }
}

/// world.core.v1: poll input and run exactly one authoritative tick.
#[no_mangle]
pub extern "C" fn tick() -> i32 {
    with(INTERNAL_ERROR, |s| s.tick())
}

/// world.core.v1: fixed-step accumulator + one presentation frame.
#[no_mangle]
pub extern "C" fn frame() -> i32 {
    with(INTERNAL_ERROR, |s| s.frame())
}

/// Pointer to the 32-byte committed state hash, 0 before `init`.
#[no_mangle]
pub extern "C" fn state_hash_ptr() -> i32 {
    with(0, |s| ptr(s.state_hash().as_ptr()))
}

/// Committed world tick, -1 before `init`.
#[no_mangle]
pub extern "C" fn world_tick() -> i64 {
    with(-1, |s| s.world_tick() as i64)
}

/// Capture the canonical snapshot; returns its length (read it at
/// `snapshot_ptr()`), or INTERNAL_ERROR before `init`.
#[no_mangle]
pub extern "C" fn snapshot() -> i32 {
    with(INTERNAL_ERROR, |s| len(s.take_snapshot().len()))
}

/// Pointer to the bytes captured by the last `snapshot()`.
#[no_mangle]
pub extern "C" fn snapshot_ptr() -> i32 {
    with(0, |s| ptr(s.snapshot().as_ptr()))
}

/// Pointer to the `VCIL` kernel-input log.
#[no_mangle]
pub extern "C" fn input_log_ptr() -> i32 {
    with(0, |s| ptr(s.input_log().as_ptr()))
}

/// Length in bytes of the `VCIL` kernel-input log.
#[no_mangle]
pub extern "C" fn input_log_len() -> i32 {
    with(0, |s| len(s.input_log().len()))
}

/// Status of the last render-family operation (0 = rendering works).
#[no_mangle]
pub extern "C" fn render_status() -> i32 {
    with(INTERNAL_ERROR, |s| s.render_status())
}
