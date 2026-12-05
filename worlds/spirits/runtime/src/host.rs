//! The slice of `vudo_world_v1` every Spirit imports, behind a trait so the
//! same guest logic runs in wasm (real imports, [`crate::wasm`]) and in
//! native tests (fakes).

use crate::status::SUCCESS;

/// The `vudo_world_v1` imports a Spirit uses. Each returns the import's
/// status; buffers are already aligned as the TOML requires.
pub trait Imports {
    /// `host_time_monotonic_us`: µs ≥ 0, or a negative status.
    fn time_monotonic_us(&mut self) -> i64;
    /// `host_input_poll` into `buf` (8-aligned) with the ResultRecord.
    fn input_poll(&mut self, buf: &mut [u64], result: &mut [u32; 6]) -> i32;
    /// `host_surface_info`.
    fn surface_info(&mut self, out: &mut [u32; 6]) -> i32;
    /// `host_gpu_create_mesh`.
    fn gpu_create_mesh(&mut self, desc: &[u32], handle: &mut u32) -> i32;
    /// `host_gpu_create_material`.
    fn gpu_create_material(&mut self, desc: &[u32], handle: &mut u32) -> i32;
    /// `host_gpu_submit` (`packet` is 8-aligned).
    fn gpu_submit(&mut self, packet: &[u8]) -> i32;
}

/// GPU resource creation as seen by `Content::create_resources`.
pub trait Gpu {
    /// Create a mesh from a MeshDesc v1 (see [`crate::mesh`]).
    fn mesh(&mut self, desc: &[u32]) -> Result<u32, i32>;
    /// Create a material from a MaterialDesc v1.
    fn material(&mut self, desc: &[u32]) -> Result<u32, i32>;
}

impl<H: Imports> Gpu for H {
    fn mesh(&mut self, desc: &[u32]) -> Result<u32, i32> {
        let mut out = 0;
        match self.gpu_create_mesh(desc, &mut out) {
            SUCCESS => Ok(out),
            st => Err(st),
        }
    }
    fn material(&mut self, desc: &[u32]) -> Result<u32, i32> {
        let mut out = 0;
        match self.gpu_create_material(desc, &mut out) {
            SUCCESS => Ok(out),
            st => Err(st),
        }
    }
}
