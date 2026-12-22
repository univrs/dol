//! Per-instance host state and the `vudo_world_v1` operations.
//!
//! Each `op_*` method implements one import after the capability gate. It
//! validates every argument before changing any state (the TOML
//! `side_effect_rule`), so an error return has no effect.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::capability::{effective_state, CapState, CapabilityPolicy, Decision, Family};
use crate::guest::{disjoint, le, Guest, HEADER_SIZE};
use crate::handles::{
    decode, HandleTable, InstanceId, FAMILY_ASSET_REQUEST, FAMILY_MATERIAL, FAMILY_MESH,
    FAMILY_TEXTURE,
};
use crate::records::*;
use crate::status::*;

/// Monotonic clock source.
#[derive(Debug, Clone)]
pub enum Clock {
    /// Real monotonic time since the instance was created.
    System(Instant),
    /// Test clock advanced by hand (microseconds).
    Manual(Arc<AtomicI64>),
}

impl Clock {
    /// A manual clock at 0 and a handle to advance it.
    pub fn manual() -> (Clock, ManualClock) {
        let cell = Arc::new(AtomicI64::new(0));
        (Clock::Manual(cell.clone()), ManualClock(cell))
    }

    fn raw_us(&self) -> i64 {
        match self {
            Clock::System(origin) => {
                i64::try_from(origin.elapsed().as_micros()).unwrap_or(i64::MAX)
            }
            Clock::Manual(cell) => cell.load(Ordering::SeqCst),
        }
    }
}

/// Handle to advance a [`Clock::Manual`].
#[derive(Debug, Clone)]
pub struct ManualClock(Arc<AtomicI64>);

impl ManualClock {
    /// Moves the clock forward by `us` microseconds.
    pub fn advance_us(&self, us: i64) {
        self.0.fetch_add(us, Ordering::SeqCst);
    }

    /// Sets the raw clock value (may go backwards; the host clamps it).
    pub fn set_us(&self, us: i64) {
        self.0.store(us, Ordering::SeqCst);
    }
}

/// Values reported by `host_surface_info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    /// Width in physical pixels.
    pub width_px: u32,
    /// Height in physical pixels.
    pub height_px: u32,
    /// Device pixel ratio x 1000.
    pub scale_milli: u32,
    /// Refresh rate in millihertz, 0 = unknown.
    pub refresh_mhz: u32,
}

/// Host configuration for one instance.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// Headless surface.
    pub surface: Surface,
    /// Families the host implements but cannot currently provide.
    pub unavailable: HashSet<Family>,
    /// Clock source.
    pub clock: Clock,
    /// Polls that return PENDING before an asset request resolves.
    pub asset_latency_polls: u32,
    /// Asset request deadline.
    pub asset_timeout_us: i64,
    /// Live resources per GPU family.
    pub gpu_budget: usize,
    /// Outstanding asset requests.
    pub max_pending_assets: usize,
    /// Queued input events before the oldest is dropped.
    pub input_queue_cap: usize,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            surface: Surface {
                width_px: 1280,
                height_px: 720,
                scale_milli: 1000,
                refresh_mhz: 60_000,
            },
            unavailable: HashSet::new(),
            clock: Clock::System(Instant::now()),
            asset_latency_polls: 1,
            asset_timeout_us: crate::abi::spec().async_ops.default_timeout_us,
            gpu_budget: 4096,
            max_pending_assets: 64,
            input_queue_cap: 1024,
        }
    }
}

/// An input event queued by the embedder (§17.1 order is the host's job).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEvent {
    /// Event kind (see `InputEvent` record notes).
    pub kind: u16,
    /// Modifier bitmask.
    pub modifiers: u16,
    /// Key or button code.
    pub code: u32,
    /// X value.
    pub x: i32,
    /// Y value.
    pub y: i32,
}

/// What the in-memory asset store holds for a content hash.
#[derive(Debug, Clone)]
pub enum AssetSource {
    /// Bytes are available.
    Bytes(Vec<u8>),
    /// Never resolves (exercises the timeout policy).
    Stalled,
}

/// A copied, validated GPU resource (headless fake keeps the bytes).
#[derive(Debug, Clone)]
pub struct GpuResource {
    /// Copied descriptor bytes.
    pub desc: Vec<u8>,
}

/// A RenderPacket the host copied out of guest memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedPacket {
    /// The packet bytes, owned by the host.
    pub bytes: Vec<u8>,
    /// `frame_id` from the header.
    pub frame_id: u64,
    /// Number of render items.
    pub item_count: u32,
    /// Number of lights.
    pub light_count: u32,
}

#[derive(Debug)]
enum AssetState {
    Requested,
    Pending { polls: u32 },
    Ready(Vec<u8>),
    Failed(i32),
}

#[derive(Debug)]
struct AssetRequest {
    hash: [u8; 32],
    deadline_us: i64,
    state: AssetState,
}

/// Async lifecycle codes written to `ResultRecord.state`.
pub mod lifecycle {
    /// Synchronous call.
    pub const NONE: u32 = 0;
    /// Accepted, not yet observed.
    pub const REQUESTED: u32 = 1;
    /// In flight.
    pub const PENDING: u32 = 2;
    /// Data available.
    pub const READY: u32 = 3;
    /// Terminal failure (reported in the same call as CONSUMED).
    pub const FAILED: u32 = 4;
    /// Handle retired.
    pub const CONSUMED: u32 = 5;
}

/// Wasmtime store data: everything one guest instance can reach.
pub struct HostState {
    instance: InstanceId,
    policy: CapabilityPolicy,
    config: HostConfig,
    last_time_us: i64,
    input: VecDeque<(u32, i64, InputEvent)>,
    input_dropped: u32,
    next_sequence: u32,
    pointer_locked: bool,
    meshes: HandleTable<GpuResource>,
    textures: HandleTable<GpuResource>,
    materials: HandleTable<GpuResource>,
    packets: Vec<RecordedPacket>,
    assets: HashMap<[u8; 32], AssetSource>,
    requests: HandleTable<AssetRequest>,
    worlds: HashMap<[u8; 32], Vec<u8>>,
    rule_exports: Vec<String>,
}

impl HostState {
    /// New per-instance state. Handles live in the host-wide slot tables
    /// (see [`crate::handles`]); dropping the state frees its slots.
    pub fn new(policy: CapabilityPolicy, config: HostConfig) -> Self {
        let instance = InstanceId::next();
        Self {
            instance,
            policy,
            meshes: HandleTable::new(FAMILY_MESH, instance, config.gpu_budget),
            textures: HandleTable::new(FAMILY_TEXTURE, instance, config.gpu_budget),
            materials: HandleTable::new(FAMILY_MATERIAL, instance, config.gpu_budget),
            requests: HandleTable::new(FAMILY_ASSET_REQUEST, instance, config.max_pending_assets),
            config,
            last_time_us: 0,
            input: VecDeque::new(),
            input_dropped: 0,
            next_sequence: 1,
            pointer_locked: false,
            packets: Vec::new(),
            assets: HashMap::new(),
            worlds: HashMap::new(),
            rule_exports: Vec::new(),
        }
    }

    /// Note the guest's `dol_rule.*` exports, sorted by the bytes of their
    /// names, so `host_rule_check(i)` can find rule `i` (RFC 0007). Call it
    /// with the module before instantiating; a guest whose rules were not
    /// noted gets INVALID_ARGUMENT for every index.
    pub fn set_rule_exports(&mut self, module: &wasmtime::Module) {
        let mut names: Vec<String> = module
            .exports()
            .map(|e| e.name().to_string())
            .filter(|n| n.starts_with("dol_rule."))
            .collect();
        names.sort();
        self.rule_exports = names;
    }

    /// Name of the export of rule `index`, if there is one.
    pub(crate) fn rule_export(&self, index: i32) -> Option<String> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.rule_exports.get(i).cloned())
    }

    // ----- embedder API --------------------------------------------------

    /// This instance's identity in the host-wide handle tables.
    pub fn instance_id(&self) -> InstanceId {
        self.instance
    }

    /// Changes a family's policy. Wasmtime only lets the embedder do this
    /// between guest calls, which is the §11.3 execution boundary.
    pub fn set_policy(&mut self, family: Family, decision: Decision) {
        self.policy.set(family, decision);
    }

    /// Marks a family as (un)available on this host.
    pub fn set_unavailable(&mut self, family: Family, unavailable: bool) {
        if unavailable {
            self.config.unavailable.insert(family);
        } else {
            self.config.unavailable.remove(&family);
        }
    }

    /// Effective §11.1 state of `family`.
    pub fn capability_state(&self, family: Family) -> CapState {
        effective_state(
            family,
            family.native_implements(),
            self.config.unavailable.contains(&family),
            self.policy.decision(family),
        )
    }

    /// Queues an input event; drops the oldest when the queue is full.
    pub fn push_input(&mut self, event: InputEvent) {
        if self.input.len() >= self.config.input_queue_cap {
            self.input.pop_front();
            self.input_dropped = self.input_dropped.saturating_add(1);
        }
        let t = self.now_us();
        self.input.push_back((self.next_sequence, t, event));
        self.next_sequence = self.next_sequence.wrapping_add(1);
    }

    /// Adds asset bytes to the content-hash store; returns the SHA-256.
    pub fn insert_asset(&mut self, bytes: &[u8]) -> [u8; 32] {
        let hash: [u8; 32] = Sha256::digest(bytes).into();
        self.assets.insert(hash, AssetSource::Bytes(bytes.to_vec()));
        hash
    }

    /// Stores raw `source` under `hash` without checking it (tests use this
    /// for stalled requests and integrity failures).
    pub fn insert_asset_raw(&mut self, hash: [u8; 32], source: AssetSource) {
        self.assets.insert(hash, source);
    }

    /// Registers a world definition for `host_world_fetch`.
    pub fn insert_world(&mut self, world_id: [u8; 32], bytes: Vec<u8>) {
        self.worlds.insert(world_id, bytes);
    }

    /// Every RenderPacket accepted so far, as owned copies.
    pub fn submitted_packets(&self) -> &[RecordedPacket] {
        &self.packets
    }

    /// Whether the guest holds pointer lock.
    pub fn pointer_locked(&self) -> bool {
        self.pointer_locked
    }

    /// Live (mesh, texture, material) counts.
    pub fn live_gpu_resources(&self) -> (usize, usize, usize) {
        (
            self.meshes.live(),
            self.textures.live(),
            self.materials.live(),
        )
    }

    /// Outstanding asset requests.
    pub fn live_asset_requests(&self) -> usize {
        self.requests.live()
    }

    // ----- internals -----------------------------------------------------

    /// Capability gate (validation step 1).
    pub fn gate(&self, family: Family) -> Status<()> {
        self.capability_state(family).gate()
    }

    fn now_us(&mut self) -> i64 {
        let t = self.config.clock.raw_us().max(self.last_time_us).max(0);
        self.last_time_us = t;
        t
    }

    // ----- operations ----------------------------------------------------

    /// `host_capability_query`.
    pub fn op_capability_query(
        &mut self,
        g: &mut Guest<'_>,
        name_ptr: i32,
        name_len: i32,
        version: i32,
        out_ptr: i32,
        out_len: i32,
    ) -> Status<i32> {
        let name_r = g.range(name_ptr, name_len, 1)?;
        let out = g.range(out_ptr, out_len, CAPABILITY_INFO.align)?;
        g.check_out(&out, CAPABILITY_INFO.size, 0)?;
        let max_name = limit("max_capability_name");
        if name_r.is_empty() || name_r.len() > max_name {
            return Err(INVALID_ARGUMENT);
        }
        let name = std::str::from_utf8(&g.bytes[name_r]).map_err(|_| INVALID_ARGUMENT)?;
        let version = version as u32;
        let (status, state, max_version) =
            match Family::ALL.into_iter().find(|f| f.query_name() == name) {
                None => (NOT_FOUND, CapState::Unknown, 0),
                Some(_) if version != 1 => (VERSION_MISMATCH, CapState::Unknown, 1),
                Some(f) => (SUCCESS, self.capability_state(f), 1),
            };
        g.put_u32(out.start + 8, state as u32);
        g.put_u32(out.start + 12, version);
        g.put_u32(out.start + 16, max_version);
        g.put_u32(out.start + 20, 0);
        Ok(status)
    }

    /// `host_time_monotonic_us`.
    pub fn op_time_monotonic_us(&mut self) -> i64 {
        self.now_us()
    }

    /// `host_input_poll`.
    pub fn op_input_poll(
        &mut self,
        g: &mut Guest<'_>,
        buf_ptr: i32,
        buf_cap: i32,
        res_ptr: i32,
        res_len: i32,
    ) -> Status<i32> {
        let buf = g.range(buf_ptr, buf_cap, INPUT_SNAPSHOT.align)?;
        let res = g.range(res_ptr, res_len, RESULT_RECORD.align)?;
        disjoint(&buf, &res)?;
        g.check_out(&res, RESULT_RECORD.size, 0)?;
        let required = INPUT_SNAPSHOT.size + INPUT_EVENT.size * self.input.len();
        let required32 = u32::try_from(required).map_err(|_| INTERNAL_ERROR)?;
        if buf.len() < required {
            g.write_result(&res, BUFFER_TOO_SMALL, 0, required32, lifecycle::NONE);
            return Ok(BUFFER_TOO_SMALL);
        }
        let b = buf.start;
        g.bytes[b..b + 2].copy_from_slice(&1u16.to_le_bytes());
        g.bytes[b + 2..b + 4].copy_from_slice(&0u16.to_le_bytes());
        g.put_u32(b + 4, required32);
        g.put_u32(b + 8, self.input.len() as u32);
        g.put_u32(b + 12, self.input_dropped);
        for (i, (seq, t, e)) in self.input.drain(..).enumerate() {
            let at = b + INPUT_SNAPSHOT.size + i * INPUT_EVENT.size;
            let mut rec = [0u8; 32];
            rec[0..2].copy_from_slice(&e.kind.to_le_bytes());
            rec[2..4].copy_from_slice(&e.modifiers.to_le_bytes());
            rec[4..8].copy_from_slice(&e.code.to_le_bytes());
            rec[8..12].copy_from_slice(&seq.to_le_bytes());
            rec[16..24].copy_from_slice(&t.to_le_bytes());
            rec[24..28].copy_from_slice(&e.x.to_le_bytes());
            rec[28..32].copy_from_slice(&e.y.to_le_bytes());
            g.bytes[at..at + 32].copy_from_slice(&rec);
        }
        self.input_dropped = 0;
        g.write_result(&res, SUCCESS, required32, required32, lifecycle::NONE);
        Ok(SUCCESS)
    }

    /// `host_pointer_lock`.
    pub fn op_pointer_lock(&mut self, enable: i32) -> Status<i32> {
        match enable {
            0 | 1 => {
                self.pointer_locked = enable == 1;
                Ok(SUCCESS)
            }
            _ => Err(INVALID_ARGUMENT),
        }
    }

    /// `host_surface_info`.
    pub fn op_surface_info(&mut self, g: &mut Guest<'_>, ptr: i32, len: i32) -> Status<i32> {
        let out = g.range(ptr, len, SURFACE_INFO.align)?;
        g.check_out(&out, SURFACE_INFO.size, 0)?;
        let s = self.config.surface;
        g.put_u32(out.start + 8, s.width_px);
        g.put_u32(out.start + 12, s.height_px);
        g.put_u32(out.start + 16, s.scale_milli);
        g.put_u32(out.start + 20, s.refresh_mhz);
        Ok(SUCCESS)
    }

    /// Shared front half of the three `host_gpu_create_*` imports: ranges,
    /// header, and an owned copy of the descriptor.
    fn gpu_desc(
        g: &Guest<'_>,
        desc_ptr: i32,
        desc_len: i32,
        out_ptr: i32,
        layout: &RecordLayout,
    ) -> Status<(Vec<u8>, usize)> {
        let desc = g.range(desc_ptr, desc_len, layout.align)?;
        let out = g.range(out_ptr, 4, 4)?;
        g.check_in(&desc, layout.size, layout.variable, 0)?;
        Ok((g.bytes[desc].to_vec(), out.start))
    }

    /// `host_gpu_create_mesh`.
    pub fn op_gpu_create_mesh(
        &mut self,
        g: &mut Guest<'_>,
        desc_ptr: i32,
        desc_len: i32,
        out_ptr: i32,
    ) -> Status<i32> {
        let (d, out) = Self::gpu_desc(g, desc_ptr, desc_len, out_ptr, &MESH_DESC)?;
        validate_mesh(&d)?;
        let h = self.meshes.insert(GpuResource { desc: d })?;
        g.put_u32(out, h);
        Ok(SUCCESS)
    }

    /// `host_gpu_create_texture`.
    pub fn op_gpu_create_texture(
        &mut self,
        g: &mut Guest<'_>,
        desc_ptr: i32,
        desc_len: i32,
        out_ptr: i32,
    ) -> Status<i32> {
        let (d, out) = Self::gpu_desc(g, desc_ptr, desc_len, out_ptr, &TEXTURE_DESC)?;
        let (w, h, format) = (le::u32(&d, 8), le::u32(&d, 12), le::u32(&d, 16));
        let max = limit("max_texture_dim") as u32;
        if !(1..=max).contains(&w) || !(1..=max).contains(&h) || !(1..=2).contains(&format) {
            return Err(INVALID_ARGUMENT);
        }
        let want = TEXTURE_DESC.size as u64 + u64::from(w) * u64::from(h) * 4;
        if le::u32(&d, 20) != 0 || want != d.len() as u64 {
            return Err(INVALID_ARGUMENT);
        }
        let handle = self.textures.insert(GpuResource { desc: d })?;
        g.put_u32(out, handle);
        Ok(SUCCESS)
    }

    /// `host_gpu_create_material`.
    pub fn op_gpu_create_material(
        &mut self,
        g: &mut Guest<'_>,
        desc_ptr: i32,
        desc_len: i32,
        out_ptr: i32,
    ) -> Status<i32> {
        let (d, out) = Self::gpu_desc(g, desc_ptr, desc_len, out_ptr, &MATERIAL_DESC)?;
        if d[18] > 2 || d[19] != 0 || le::u32(&d, 20) != 0 {
            return Err(INVALID_ARGUMENT);
        }
        let tex = le::u32(&d, 8);
        if tex != 0 {
            self.textures.get(tex)?;
        }
        let handle = self.materials.insert(GpuResource { desc: d })?;
        g.put_u32(out, handle);
        Ok(SUCCESS)
    }

    /// `host_gpu_destroy`.
    pub fn op_gpu_destroy(&mut self, handle: i32) -> Status<i32> {
        let h = handle as u32;
        match decode(h).family {
            FAMILY_MESH => self.meshes.remove(h)?,
            FAMILY_TEXTURE => self.textures.remove(h)?,
            FAMILY_MATERIAL => self.materials.remove(h)?,
            _ => return Err(STALE_HANDLE),
        };
        Ok(SUCCESS)
    }

    /// `host_gpu_submit`. Copies first, then validates the copy, so the
    /// recorded packet can never observe later guest writes (§14.2).
    pub fn op_gpu_submit(&mut self, g: &mut Guest<'_>, ptr: i32, len: i32) -> Status<i32> {
        let r = g.range(ptr, len, RENDER_PACKET.align)?;
        let packet = g.bytes[r].to_vec();
        let p = self.validate_packet(packet)?;
        self.packets.push(p);
        Ok(SUCCESS)
    }

    fn validate_packet(&self, b: Vec<u8>) -> Status<RecordedPacket> {
        if b.len() < HEADER_SIZE {
            return Err(INVALID_ARGUMENT);
        }
        if le::u16(&b, 0) != 1 {
            return Err(VERSION_MISMATCH);
        }
        if le::u32(&b, 4) as usize != b.len() || le::u16(&b, 2) != 0 || b.len() < RENDER_PACKET.size
        {
            return Err(INVALID_ARGUMENT);
        }
        let (items, lights) = (le::u32(&b, 8), le::u32(&b, 12));
        if u64::from(items) > limit("max_render_items") as u64
            || u64::from(lights) > limit("max_render_lights") as u64
        {
            return Err(INVALID_ARGUMENT);
        }
        let total = (RENDER_PACKET.size as u64)
            .checked_add(u64::from(items) * RENDER_ITEM.size as u64)
            .and_then(|t| t.checked_add(u64::from(lights) * RENDER_LIGHT.size as u64))
            .ok_or(INVALID_ARGUMENT)?;
        if total != b.len() as u64 || le::u32(&b, 180) != 0 {
            return Err(INVALID_ARGUMENT);
        }
        // view, projection, interpolation_alpha
        let alpha = le::f32(&b, 176);
        if !le::finite(&b, 48, 33) || !(0.0..=1.0).contains(&alpha) {
            return Err(INVALID_ARGUMENT);
        }
        let item0 = RENDER_PACKET.size;
        let light0 = item0 + items as usize * RENDER_ITEM.size;
        for i in 0..items as usize {
            if !le::finite(&b, item0 + i * RENDER_ITEM.size + 8, 10) {
                return Err(INVALID_ARGUMENT);
            }
        }
        for i in 0..lights as usize {
            let at = light0 + i * RENDER_LIGHT.size;
            let kind = le::u32(&b, at);
            if !(1..=2).contains(&kind) || le::u32(&b, at + 28) != 0 || !le::finite(&b, at + 8, 5) {
                return Err(INVALID_ARGUMENT);
            }
        }
        for i in 0..items as usize {
            let at = item0 + i * RENDER_ITEM.size;
            self.meshes.get(le::u32(&b, at))?;
            self.materials.get(le::u32(&b, at + 4))?;
        }
        Ok(RecordedPacket {
            frame_id: le::u64(&b, 16),
            item_count: items,
            light_count: lights,
            bytes: b,
        })
    }

    /// `host_asset_request`.
    pub fn op_asset_request(
        &mut self,
        g: &mut Guest<'_>,
        hash_ptr: i32,
        hash_len: i32,
        out_ptr: i32,
    ) -> Status<i32> {
        let hr = g.range(hash_ptr, hash_len, 1)?;
        let out = g.range(out_ptr, 4, 4)?;
        if hr.len() != limit("content_hash_len") {
            return Err(INVALID_ARGUMENT);
        }
        let hash: [u8; 32] = g.bytes[hr].try_into().unwrap();
        self.requests.check_budget()?;
        let deadline_us = self.now_us().saturating_add(self.config.asset_timeout_us);
        let h = self.requests.insert(AssetRequest {
            hash,
            deadline_us,
            state: AssetState::Requested,
        })?;
        g.put_u32(out.start, h);
        Ok(SUCCESS)
    }

    /// `host_asset_poll`. See `[world_v1.async]` in the ABI TOML.
    pub fn op_asset_poll(
        &mut self,
        g: &mut Guest<'_>,
        handle: i32,
        buf_ptr: i32,
        buf_cap: i32,
        res_ptr: i32,
        res_len: i32,
    ) -> Status<i32> {
        let buf = g.range(buf_ptr, buf_cap, 1)?;
        let res = g.range(res_ptr, res_len, RESULT_RECORD.align)?;
        disjoint(&buf, &res)?;
        let cancel_flag = crate::abi::spec().async_ops.cancel_flag;
        let hdr = g.check_out(&res, RESULT_RECORD.size, cancel_flag)?;
        let h = handle as u32;
        self.requests.get(h)?;

        if hdr.flags & cancel_flag != 0 {
            self.requests.remove(h)?;
            g.write_result(&res, SUCCESS, 0, 0, lifecycle::CONSUMED);
            return Ok(SUCCESS);
        }

        let now = self.now_us();
        let latency = self.config.asset_latency_polls;
        let req = self.requests.get_mut(h)?;
        let polls = match req.state {
            AssetState::Requested => 1,
            AssetState::Pending { polls } => polls + 1,
            _ => 0,
        };
        if matches!(
            req.state,
            AssetState::Requested | AssetState::Pending { .. }
        ) {
            req.state = if now >= req.deadline_us {
                AssetState::Failed(RESOURCE_UNAVAILABLE)
            } else if polls <= latency {
                AssetState::Pending { polls }
            } else {
                match self.assets.get(&req.hash) {
                    None => AssetState::Failed(NOT_FOUND),
                    Some(AssetSource::Stalled) => AssetState::Pending { polls },
                    Some(AssetSource::Bytes(b)) => {
                        let digest: [u8; 32] = Sha256::digest(b).into();
                        if digest == req.hash {
                            AssetState::Ready(b.clone())
                        } else {
                            AssetState::Failed(INTERNAL_ERROR)
                        }
                    }
                }
            };
        }

        match std::mem::replace(&mut req.state, AssetState::Requested) {
            s @ (AssetState::Requested | AssetState::Pending { .. }) => {
                req.state = s;
                g.write_result(&res, PENDING, 0, 0, lifecycle::PENDING);
                Ok(PENDING)
            }
            AssetState::Ready(bytes) => {
                let n = u32::try_from(bytes.len()).map_err(|_| INTERNAL_ERROR)?;
                if buf.len() < bytes.len() {
                    req.state = AssetState::Ready(bytes);
                    g.write_result(&res, BUFFER_TOO_SMALL, 0, n, lifecycle::READY);
                    return Ok(BUFFER_TOO_SMALL);
                }
                g.bytes[buf.start..buf.start + bytes.len()].copy_from_slice(&bytes);
                self.requests.remove(h)?;
                g.write_result(&res, SUCCESS, n, n, lifecycle::CONSUMED);
                Ok(SUCCESS)
            }
            AssetState::Failed(code) => {
                self.requests.remove(h)?;
                g.write_result(&res, code, 0, 0, lifecycle::CONSUMED);
                Ok(code)
            }
        }
    }

    /// `host_world_fetch` against the in-memory definition store.
    #[allow(clippy::too_many_arguments)]
    pub fn op_world_fetch(
        &mut self,
        g: &mut Guest<'_>,
        id_ptr: i32,
        id_len: i32,
        buf_ptr: i32,
        buf_cap: i32,
        res_ptr: i32,
        res_len: i32,
    ) -> Status<i32> {
        let id = g.range(id_ptr, id_len, 1)?;
        let buf = g.range(buf_ptr, buf_cap, 1)?;
        let res = g.range(res_ptr, res_len, RESULT_RECORD.align)?;
        disjoint(&buf, &res)?;
        g.check_out(&res, RESULT_RECORD.size, 0)?;
        if id.len() != limit("world_id_len") {
            return Err(INVALID_ARGUMENT);
        }
        let key: [u8; 32] = g.bytes[id].try_into().unwrap();
        let Some(def) = self.worlds.get(&key) else {
            g.write_result(&res, NOT_FOUND, 0, 0, lifecycle::NONE);
            return Ok(NOT_FOUND);
        };
        let n = u32::try_from(def.len()).map_err(|_| INTERNAL_ERROR)?;
        if buf.len() < def.len() {
            g.write_result(&res, BUFFER_TOO_SMALL, 0, n, lifecycle::NONE);
            return Ok(BUFFER_TOO_SMALL);
        }
        g.bytes[buf.start..buf.start + def.len()].copy_from_slice(def);
        g.write_result(&res, SUCCESS, n, n, lifecycle::NONE);
        Ok(SUCCESS)
    }
}

fn validate_mesh(d: &[u8]) -> Status<()> {
    let (format, vc, ic) = (le::u32(d, 8), le::u32(d, 12), le::u32(d, 16));
    let stride: u64 = match format {
        1 => 12,
        2 => 32,
        _ => return Err(INVALID_ARGUMENT),
    };
    if vc == 0
        || u64::from(vc) > limit("max_mesh_vertices") as u64
        || u64::from(ic) > limit("max_mesh_indices") as u64
        || ic % 3 != 0
        || le::u32(d, 20) != 0
    {
        return Err(INVALID_ARGUMENT);
    }
    let verts = MESH_DESC.size;
    let idx = verts as u64 + u64::from(vc) * stride;
    if idx + u64::from(ic) * 4 != d.len() as u64 {
        return Err(INVALID_ARGUMENT);
    }
    if !le::finite(d, verts, (u64::from(vc) * stride / 4) as usize) {
        return Err(INVALID_ARGUMENT);
    }
    let idx = idx as usize;
    if (0..ic as usize).any(|i| le::u32(d, idx + 4 * i) >= vc) {
        return Err(INVALID_ARGUMENT);
    }
    Ok(())
}

fn limit(name: &str) -> usize {
    crate::abi::spec().limits[name] as usize
}
