//! Canonical snapshot encoding, state hash, and verified decode
//! (RFC 0.2.2 §7.3, §8). Exact byte layout: `SPEC.md` §3.

use crate::fixed::Vec3;
use crate::ids::{tagged_hash, BranchId, EntityId, InstanceId, SnapshotId, WorldId, STATE_TAG};
use crate::kernel::{check_laws, check_state_budgets, Body, Slot, TickError, WorldState};
use crate::manifest::{WorldManifest, PROFILE_A_ID, PROFILE_A_VERSION};
use crate::rng::Rng;
use crate::spatial::{QuatA, Spatial, TransformA, WorldPosA, ROOT_INDEX};
use crate::Fixed;
use sha2::{Digest, Sha256};

/// Snapshot record magic.
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"VWSN";
/// Snapshot record major version.
pub const SNAPSHOT_MAJOR: u16 = 1;
/// Snapshot record minor version of a world without the spatial extension.
pub const SNAPSHOT_MINOR: u16 = 0;
/// Snapshot record minor version of a spatial world (1.1: spatial section).
pub const SNAPSHOT_MINOR_SPATIAL: u16 = 1;
/// World Kernel major version (transition function `F`).
pub const KERNEL_MAJOR: u16 = 1;
/// World Kernel minor version (worlds without the spatial extension).
pub const KERNEL_MINOR: u16 = 0;
/// World Kernel minor version of spatial worlds (1.1 = 1.0 + spatial
/// commands, spin and HierarchyPropagation).
pub const KERNEL_MINOR_SPATIAL: u16 = 1;
/// Spatial section header (snapshot 1.1): spatial_count u32, reserved u32.
pub const SPATIAL_HEADER_LEN: usize = 8;
/// One spatial record (snapshot 1.1, `SPEC.md` §10.9).
pub const SPATIAL_LEN: usize = 136;
/// Length of the fixed header before the slot table.
pub const HEADER_LEN: usize = 168;
/// Length of one slot record.
pub const SLOT_LEN: usize = 36;
/// Length of the trailing state hash.
pub const HASH_LEN: usize = 32;

/// Restore / decode failure. On any error the current state is untouched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// Length is not exactly `HEADER_LEN + SLOT_LEN * slot_count + HASH_LEN`.
    BadLength,
    /// Magic is not `VWSN`.
    BadMagic,
    /// Unknown major record version.
    UnsupportedMajor(u16),
    /// Unknown minor record version.
    UnsupportedMinor(u16),
    /// A reserved byte at this offset is non-zero.
    ReservedNonZero(usize),
    /// Snapshot belongs to a different WorldId.
    WorldMismatch,
    /// Execution profile id/version differs.
    ProfileMismatch,
    /// Kernel version differs.
    KernelMismatch,
    /// Slot count exceeds the manifest's `max_entities`.
    TooManySlots,
    /// Slot record at this table position is malformed.
    InvalidSlot(u32),
    /// Declared live count does not match the slot table.
    LiveCountMismatch,
    /// Reconstructed state violates a world law or budget.
    Invalid(TickError),
    /// Spatial record at this position of the spatial section is malformed
    /// (order, index, liveness, or root sentinel).
    InvalidSpatial(u32),
    /// Bytes are not the canonical encoding of the decoded state (including
    /// stored global transforms that differ from HierarchyPropagation).
    NonCanonical,
    /// Recomputed hash differs from the declared hash.
    HashMismatch,
}

/// Byte sink for the canonical body: a `Vec` (snapshot) or a running hash
/// (state hash, no buffer).
trait Out {
    fn extend_from_slice(&mut self, b: &[u8]);
    fn push(&mut self, b: u8) {
        self.extend_from_slice(&[b]);
    }
}

impl Out for Vec<u8> {
    fn extend_from_slice(&mut self, b: &[u8]) {
        Vec::extend_from_slice(self, b);
    }
}

impl Out for Sha256 {
    fn extend_from_slice(&mut self, b: &[u8]) {
        self.update(b);
    }
}

fn put_vec3(out: &mut impl Out, v: Vec3) {
    for c in [v.x, v.y, v.z] {
        out.extend_from_slice(&c.raw().to_le_bytes());
    }
}

fn put_transform(out: &mut impl Out, t: &TransformA) {
    for v in t.pos.sector {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in t.pos.local {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in t.rot.raw() {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&t.scale.raw().to_le_bytes());
}

/// Body length for `slots` slot records and `spatial` spatial records
/// (`None` = no spatial section, snapshot 1.0).
fn body_len(slots: usize, spatial: Option<usize>) -> usize {
    HEADER_LEN + SLOT_LEN * slots + spatial.map_or(0, |m| SPATIAL_HEADER_LEN + SPATIAL_LEN * m)
}

/// Canonical body: every snapshot byte except the trailing hash.
fn encode_body(world: &WorldId, inst: &InstanceId, br: &BranchId, s: &WorldState) -> Vec<u8> {
    let spatial = s.is_spatial().then(|| s.spatial_count());
    let mut out = Vec::with_capacity(body_len(s.slots.len(), spatial) + HASH_LEN);
    write_body(&mut out, world, inst, br, s);
    debug_assert_eq!(out.len(), body_len(s.slots.len(), spatial));
    out
}

fn write_body(
    out: &mut impl Out,
    world: &WorldId,
    inst: &InstanceId,
    br: &BranchId,
    s: &WorldState,
) {
    let spatial = s.is_spatial();
    let (minor, kernel_minor) = if spatial {
        (SNAPSHOT_MINOR_SPATIAL, KERNEL_MINOR_SPATIAL)
    } else {
        (SNAPSHOT_MINOR, KERNEL_MINOR)
    };
    out.extend_from_slice(&SNAPSHOT_MAGIC);
    out.extend_from_slice(&SNAPSHOT_MAJOR.to_le_bytes());
    out.extend_from_slice(&minor.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&world.0);
    out.extend_from_slice(&inst.0);
    out.extend_from_slice(&br.0);
    out.extend_from_slice(&s.tick.to_le_bytes());
    out.extend_from_slice(&PROFILE_A_ID.to_le_bytes());
    out.extend_from_slice(&PROFILE_A_VERSION.to_le_bytes());
    out.extend_from_slice(&KERNEL_MAJOR.to_le_bytes());
    out.extend_from_slice(&kernel_minor.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&s.rng.state().to_le_bytes());
    put_vec3(out, s.gravity);
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(s.slots.len() as u32).to_le_bytes());
    out.extend_from_slice(&(s.live_count() as u32).to_le_bytes());
    for (i, slot) in s.slots.iter().enumerate() {
        out.extend_from_slice(&(i as u32).to_le_bytes());
        out.extend_from_slice(&slot.generation.to_le_bytes());
        out.push(slot.body.is_some() as u8);
        out.extend_from_slice(&[0u8; 3]);
        let b = slot.body.unwrap_or_default();
        put_vec3(out, b.position);
        put_vec3(out, b.velocity);
    }
    if !spatial {
        return;
    }
    // Snapshot 1.1 spatial section (`SPEC.md` §10.9).
    out.extend_from_slice(&(s.spatial_count() as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    for (i, slot) in s.slots.iter().enumerate() {
        let Some(sp) = &slot.spatial else { continue };
        out.extend_from_slice(&(i as u32).to_le_bytes());
        out.extend_from_slice(&sp.kind.to_le_bytes());
        let (pi, pg) = sp
            .parent
            .map_or((ROOT_INDEX, 0), |p| (p.index, p.generation));
        out.extend_from_slice(&pi.to_le_bytes());
        out.extend_from_slice(&pg.to_le_bytes());
        put_transform(out, &sp.local);
        put_transform(out, &sp.global);
        out.extend_from_slice(&sp.spin_phase.to_le_bytes());
        out.extend_from_slice(&sp.spin_rate.to_le_bytes());
    }
}

fn hash_body(body: &[u8]) -> SnapshotId {
    SnapshotId(tagged_hash(STATE_TAG, &[body]))
}

/// Authoritative state hash:
/// `SHA-256("vudo.world.state.v1" || 0x00 || canonical_body)`.
/// Streams the body into the hash: no buffer is allocated.
pub fn state_hash(world: &WorldId, inst: &InstanceId, br: &BranchId, s: &WorldState) -> SnapshotId {
    let mut h = Sha256::new();
    h.update(STATE_TAG);
    h.update([0u8]);
    write_body(&mut h, world, inst, br, s);
    SnapshotId(h.finalize().into())
}

/// Snapshot bytes: canonical body followed by its 32-byte state hash.
pub fn encode(world: &WorldId, inst: &InstanceId, br: &BranchId, s: &WorldState) -> Vec<u8> {
    let mut out = encode_body(world, inst, br, s);
    let h = hash_body(&out);
    out.extend_from_slice(&h.0);
    out
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let v: [u8; N] = self.b[self.pos..self.pos + N]
            .try_into()
            .expect("len checked");
        self.pos += N;
        v
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }
    fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.take())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take())
    }
    fn vec3(&mut self) -> Vec3 {
        Vec3::from_raw(self.i32(), self.i32(), self.i32())
    }
    fn i64(&mut self) -> i64 {
        i64::from_le_bytes(self.take())
    }
    fn transform(&mut self) -> TransformA {
        let sector = [self.i64(), self.i64(), self.i64()];
        let local = [self.i32(), self.i32(), self.i32()];
        let rot = QuatA::from_raw([self.i32(), self.i32(), self.i32(), self.i32()]);
        let scale = Fixed::from_raw(self.i32());
        TransformA {
            pos: WorldPosA { sector, local },
            rot,
            scale,
        }
    }
    fn reserved<const N: usize>(&mut self) -> Result<(), RestoreError> {
        let at = self.pos;
        match self.take::<N>().iter().position(|&x| x != 0) {
            Some(i) => Err(RestoreError::ReservedNonZero(at + i)),
            None => Ok(()),
        }
    }
}

/// §8.3 steps 1–6: validate format, compatibility, and canonical form,
/// reconstruct the state, recompute and compare the hash. Pure.
pub(crate) fn decode_and_verify(
    bytes: &[u8],
    world_id: &WorldId,
    manifest: &WorldManifest,
) -> Result<(InstanceId, BranchId, WorldState, SnapshotId), RestoreError> {
    if bytes.len() < HEADER_LEN + HASH_LEN {
        return Err(RestoreError::BadLength);
    }
    let mut r = Reader { b: bytes, pos: 0 };
    // 1. Format.
    if r.take::<4>() != SNAPSHOT_MAGIC {
        return Err(RestoreError::BadMagic);
    }
    let major = r.u16();
    if major != SNAPSHOT_MAJOR {
        return Err(RestoreError::UnsupportedMajor(major));
    }
    let spatial = manifest.spatial.is_some();
    let (want_minor, want_kernel_minor) = if spatial {
        (SNAPSHOT_MINOR_SPATIAL, KERNEL_MINOR_SPATIAL)
    } else {
        (SNAPSHOT_MINOR, KERNEL_MINOR)
    };
    let minor = r.u16();
    if minor != want_minor {
        return Err(RestoreError::UnsupportedMinor(minor));
    }
    r.reserved::<8>()?;
    // 2. World and execution-profile compatibility.
    if WorldId(r.take()) != *world_id {
        return Err(RestoreError::WorldMismatch);
    }
    let inst = InstanceId(r.take());
    let branch = BranchId(r.take());
    let tick = r.u64();
    if r.u32() != PROFILE_A_ID
        || r.u32() != PROFILE_A_VERSION
        || manifest.profile_id != PROFILE_A_ID
        || manifest.profile_version != PROFILE_A_VERSION
    {
        return Err(RestoreError::ProfileMismatch);
    }
    if r.u16() != KERNEL_MAJOR || r.u16() != want_kernel_minor {
        return Err(RestoreError::KernelMismatch);
    }
    r.reserved::<4>()?;
    let rng = Rng::from_state(r.u64());
    let gravity = r.vec3();
    r.reserved::<4>()?;
    let slot_count = r.u32();
    let live_count = r.u32();
    if slot_count > manifest.budgets.max_entities {
        return Err(RestoreError::TooManySlots);
    }
    let slots_end = HEADER_LEN + SLOT_LEN * slot_count as usize;
    let spatial_count = if spatial {
        if bytes.len() < slots_end + SPATIAL_HEADER_LEN + HASH_LEN {
            return Err(RestoreError::BadLength);
        }
        let c = u32::from_le_bytes(bytes[slots_end..slots_end + 4].try_into().expect("4"));
        if c > slot_count {
            return Err(RestoreError::BadLength);
        }
        Some(c as usize)
    } else {
        None
    };
    if bytes.len() != body_len(slot_count as usize, spatial_count) + HASH_LEN {
        return Err(RestoreError::BadLength);
    }
    // 3. Canonical representation; 4. reconstruct.
    let mut slots = Vec::with_capacity(slot_count as usize);
    for i in 0..slot_count {
        let bad = RestoreError::InvalidSlot(i);
        if r.u32() != i {
            return Err(bad);
        }
        let generation = r.u32();
        let flags = r.take::<1>()[0];
        r.reserved::<3>()?;
        let body = Body {
            position: r.vec3(),
            velocity: r.vec3(),
        };
        let body = match flags {
            1 => Some(body),
            0 if body == Body::default() => None,
            _ => return Err(bad),
        };
        slots.push(Slot {
            generation,
            body,
            spatial: None,
        });
    }
    if let Some(count) = spatial_count {
        r.u32(); // spatial_count, read above
        r.reserved::<4>()?;
        let mut next = 0u32;
        for k in 0..count {
            let index = r.u32();
            let bad = RestoreError::InvalidSpatial(k as u32);
            // Ascending, unique, on a live slot.
            if index < next || index >= slot_count || slots[index as usize].body.is_none() {
                return Err(bad);
            }
            next = index + 1;
            let kind = r.u32();
            let (pi, pg) = (r.u32(), r.u32());
            let parent = match (pi, pg) {
                (ROOT_INDEX, 0) => None,
                (ROOT_INDEX, _) => return Err(bad),
                (index, generation) => Some(EntityId { index, generation }),
            };
            let local = r.transform();
            let global = r.transform();
            let mut sp = Spatial::new(kind, local);
            sp.parent = parent;
            sp.global = global;
            sp.spin_phase = r.u32();
            sp.spin_rate = r.i32();
            slots[index as usize].spatial = Some(sp);
        }
    }
    let declared = SnapshotId(r.take());
    let state = WorldState {
        tick,
        slots,
        gravity,
        rng,
        spatial: manifest.spatial,
    };
    if state.live_count() != live_count as usize {
        return Err(RestoreError::LiveCountMismatch);
    }
    check_laws(&state, manifest).map_err(RestoreError::Invalid)?;
    // Globals must be exactly what HierarchyPropagation computes from the
    // locals (this also validates parents, depth and acyclicity).
    for (i, slot) in state.slots.iter().enumerate() {
        let Some(sp) = &slot.spatial else { continue };
        let g = state.compute_global(i).map_err(RestoreError::Invalid)?;
        if g != sp.global {
            return Err(RestoreError::NonCanonical);
        }
    }
    check_state_budgets(&state, manifest).map_err(RestoreError::Invalid)?;
    // 5. Recompute from the reconstructed state; 6. compare.
    let body = encode_body(world_id, &inst, &branch, &state);
    if body[..] != bytes[..bytes.len() - HASH_LEN] {
        return Err(RestoreError::NonCanonical);
    }
    let hash = hash_body(&body);
    if hash != declared {
        return Err(RestoreError::HashMismatch);
    }
    Ok((inst, branch, state, hash))
}
