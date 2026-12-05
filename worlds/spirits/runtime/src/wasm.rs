//! wasm32 boundary: the `vudo_world_v1` imports ([`WasmHost`]) and the
//! [`export_spirit!`](crate::export_spirit) macro that emits the
//! `world.core.v1` exports. The guest is single-threaded; exports must not
//! be re-entered (a host import never calls back into the guest).

use crate::host::Imports;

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
pub fn ptr<T>(p: *const T) -> i32 {
    p as usize as i32
}

/// A byte length as i32 (saturating).
pub fn len(bytes: usize) -> i32 {
    i32::try_from(bytes).unwrap_or(i32::MAX)
}

/// The real imports.
pub struct WasmHost;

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
