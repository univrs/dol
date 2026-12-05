//! Canonical snapshot encoding, state hash, and verified decode
//! (RFC 0.2.2 §7.3, §8). Exact byte layout: `SPEC.md` §3.

use crate::fixed::Vec3;
use crate::ids::{tagged_hash, BranchId, InstanceId, SnapshotId, WorldId, STATE_TAG};
use crate::kernel::{check_laws, check_state_budgets, Body, Slot, TickError, WorldState};
use crate::manifest::{WorldManifest, PROFILE_A_ID, PROFILE_A_VERSION};
use crate::rng::Rng;
use sha2::{Digest, Sha256};

/// Snapshot record magic.
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"VWSN";
/// Snapshot record major version.
pub const SNAPSHOT_MAJOR: u16 = 1;
/// Snapshot record minor version.
pub const SNAPSHOT_MINOR: u16 = 0;
/// World Kernel major version (transition function `F`).
pub const KERNEL_MAJOR: u16 = 1;
/// World Kernel minor version.
pub const KERNEL_MINOR: u16 = 0;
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
    /// Bytes are not the canonical encoding of the decoded state.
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

/// Canonical body: every snapshot byte except the trailing hash.
fn encode_body(world: &WorldId, inst: &InstanceId, br: &BranchId, s: &WorldState) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + SLOT_LEN * s.slots.len() + HASH_LEN);
    write_body(&mut out, world, inst, br, s);
    debug_assert_eq!(out.len(), HEADER_LEN + SLOT_LEN * s.slots.len());
    out
}

fn write_body(
    out: &mut impl Out,
    world: &WorldId,
    inst: &InstanceId,
    br: &BranchId,
    s: &WorldState,
) {
    out.extend_from_slice(&SNAPSHOT_MAGIC);
    out.extend_from_slice(&SNAPSHOT_MAJOR.to_le_bytes());
    out.extend_from_slice(&SNAPSHOT_MINOR.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&world.0);
    out.extend_from_slice(&inst.0);
    out.extend_from_slice(&br.0);
    out.extend_from_slice(&s.tick.to_le_bytes());
    out.extend_from_slice(&PROFILE_A_ID.to_le_bytes());
    out.extend_from_slice(&PROFILE_A_VERSION.to_le_bytes());
    out.extend_from_slice(&KERNEL_MAJOR.to_le_bytes());
    out.extend_from_slice(&KERNEL_MINOR.to_le_bytes());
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
    let minor = r.u16();
    if minor != SNAPSHOT_MINOR {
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
    if r.u16() != KERNEL_MAJOR || r.u16() != KERNEL_MINOR {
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
    if bytes.len() != HEADER_LEN + SLOT_LEN * slot_count as usize + HASH_LEN {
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
        slots.push(Slot { generation, body });
    }
    let declared = SnapshotId(r.take());
    let state = WorldState {
        tick,
        slots,
        gravity,
        rng,
    };
    if state.live_count() != live_count as usize {
        return Err(RestoreError::LiveCountMismatch);
    }
    check_laws(&state, manifest).map_err(RestoreError::Invalid)?;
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
