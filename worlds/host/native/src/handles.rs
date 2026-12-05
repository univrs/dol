//! Generation-tagged handles (§10.8) in host-wide, owner-tracked slot tables.
//!
//! Layout of the u32 (LSB = bit 0), mirrored in `[world_v1.handles]`:
//!
//! | bits   | field      | width |
//! |--------|------------|-------|
//! | 0..15  | index      | 16    |
//! | 16..25 | generation | 10    |
//! | 26..31 | family     | 6     |
//!
//! The host process keeps ONE [`SlotTable`] per family, shared by every
//! instance. Each live slot records its owning [`InstanceId`], so a handle
//! presented by any other instance is rejected with STALE_HANDLE exactly,
//! even when its index, generation and family all match a live slot. A
//! slot freed at [`MAX_GENERATION`] is retired, never reused (no ABA).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::status::{Status, RESOURCE_LIMIT, STALE_HANDLE};

/// Bit position of the generation field.
pub const GENERATION_SHIFT: u32 = 16;
/// Bit position of the family field.
pub const FAMILY_SHIFT: u32 = 26;
/// Highest generation; a slot freed at this generation is retired.
pub const MAX_GENERATION: u16 = 1023;
/// Highest slot index.
pub const MAX_INDEX: u32 = 0xFFFF;

const GENERATION_MASK: u32 = 0x3FF;
const FAMILY_MASK: u32 = 0x3F;

/// Mesh handle family.
pub const FAMILY_MESH: u8 = 1;
/// Texture handle family.
pub const FAMILY_TEXTURE: u8 = 2;
/// Material handle family.
pub const FAMILY_MATERIAL: u8 = 3;
/// Asset request handle family.
pub const FAMILY_ASSET_REQUEST: u8 = 4;
/// Physics body handle family (reserved; physics is not implemented here).
pub const FAMILY_PHYSICS_BODY: u8 = 5;

/// A decoded handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandleParts {
    /// Resource family (0 = null).
    pub family: u8,
    /// Slot generation.
    pub generation: u16,
    /// Slot index.
    pub index: u16,
}

/// Packs handle fields into the wire u32.
pub fn encode(p: HandleParts) -> u32 {
    ((u32::from(p.family) & FAMILY_MASK) << FAMILY_SHIFT)
        | ((u32::from(p.generation) & GENERATION_MASK) << GENERATION_SHIFT)
        | u32::from(p.index)
}

/// Unpacks a wire u32.
pub fn decode(h: u32) -> HandleParts {
    HandleParts {
        family: ((h >> FAMILY_SHIFT) & FAMILY_MASK) as u8,
        generation: ((h >> GENERATION_SHIFT) & GENERATION_MASK) as u16,
        index: h as u16,
    }
}

/// Identity of one VM instance in this host process. Never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InstanceId(u64);

impl InstanceId {
    /// A fresh, process-unique id.
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug)]
struct Slot {
    generation: u16,
    /// `None` when free or retired.
    owner: Option<InstanceId>,
}

/// One family's slot table. The host keeps one per family for the whole
/// process (see [`shared`]); tests may build private ones.
#[derive(Debug)]
pub struct SlotTable {
    family: u8,
    slots: Vec<Slot>,
    free: Vec<u16>,
    live: usize,
}

impl SlotTable {
    /// An empty table for `family`.
    pub const fn new(family: u8) -> Self {
        Self {
            family,
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    /// Live slots across all instances.
    pub fn live(&self) -> usize {
        self.live
    }

    /// True if no slot is free and the index space is used up.
    pub fn is_full(&self) -> bool {
        self.free.is_empty() && self.slots.len() > MAX_INDEX as usize
    }

    /// Allocates a slot owned by `owner` and returns its handle.
    pub fn alloc(&mut self, owner: InstanceId) -> Status<u32> {
        if self.is_full() {
            return Err(RESOURCE_LIMIT);
        }
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    owner: None,
                });
                (self.slots.len() - 1) as u16
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.owner = Some(owner);
        self.live += 1;
        Ok(encode(HandleParts {
            family: self.family,
            generation: slot.generation,
            index,
        }))
    }

    /// The slot index of `handle` if it is live and owned by `owner`;
    /// otherwise STALE_HANDLE (null, wrong family, unknown, freed, retired,
    /// stale generation, or owned by another instance).
    pub fn index_of(&self, owner: InstanceId, handle: u32) -> Status<u16> {
        let p = decode(handle);
        if handle == 0 || p.family != self.family {
            return Err(STALE_HANDLE);
        }
        match self.slots.get(p.index as usize) {
            Some(s) if s.owner == Some(owner) && s.generation == p.generation => Ok(p.index),
            _ => Err(STALE_HANDLE),
        }
    }

    /// Frees `handle` (owned by `owner`) and returns its slot index.
    pub fn free(&mut self, owner: InstanceId, handle: u32) -> Status<u16> {
        let i = self.index_of(owner, handle)?;
        self.release(i);
        Ok(i)
    }

    /// Frees slot `i`: bumps its generation, or retires it at
    /// [`MAX_GENERATION`].
    fn release(&mut self, i: u16) {
        let slot = &mut self.slots[i as usize];
        if slot.owner.take().is_none() {
            return;
        }
        self.live -= 1;
        if slot.generation < MAX_GENERATION {
            slot.generation += 1;
            self.free.push(i);
        }
    }
}

static SHARED: [Mutex<SlotTable>; 5] = [
    Mutex::new(SlotTable::new(FAMILY_MESH)),
    Mutex::new(SlotTable::new(FAMILY_TEXTURE)),
    Mutex::new(SlotTable::new(FAMILY_MATERIAL)),
    Mutex::new(SlotTable::new(FAMILY_ASSET_REQUEST)),
    Mutex::new(SlotTable::new(FAMILY_PHYSICS_BODY)),
];

/// The process-wide slot table for `family` (1..=5).
///
/// # Panics
///
/// Panics for a family code the ABI does not define.
pub fn shared(family: u8) -> MutexGuard<'static, SlotTable> {
    SHARED[usize::from(family) - 1]
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// One instance's view of a family: its values, keyed by slot index, over
/// the shared [`SlotTable`]. Dropping it frees every slot it still owns.
pub struct HandleTable<T> {
    family: u8,
    owner: InstanceId,
    values: HashMap<u16, T>,
    budget: usize,
}

impl<T> HandleTable<T> {
    /// An empty view of `family` for `owner`, holding at most `budget`
    /// live entries.
    pub fn new(family: u8, owner: InstanceId, budget: usize) -> Self {
        Self {
            family,
            owner,
            values: HashMap::new(),
            budget,
        }
    }

    /// Number of live entries this instance owns.
    pub fn live(&self) -> usize {
        self.values.len()
    }

    /// Fails with RESOURCE_LIMIT if one more entry would exceed this
    /// instance's budget or the host-wide index space.
    pub fn check_budget(&self) -> Status<()> {
        if self.values.len() >= self.budget || shared(self.family).is_full() {
            return Err(RESOURCE_LIMIT);
        }
        Ok(())
    }

    /// Stores `value` and returns its handle.
    pub fn insert(&mut self, value: T) -> Status<u32> {
        if self.values.len() >= self.budget {
            return Err(RESOURCE_LIMIT);
        }
        let h = shared(self.family).alloc(self.owner)?;
        self.values.insert(decode(h).index, value);
        Ok(h)
    }

    fn locate(&self, handle: u32) -> Status<u16> {
        shared(self.family).index_of(self.owner, handle)
    }

    /// The live entry for `handle`, or STALE_HANDLE.
    pub fn get(&self, handle: u32) -> Status<&T> {
        let i = self.locate(handle)?;
        self.values.get(&i).ok_or(STALE_HANDLE)
    }

    /// Mutable access to the live entry for `handle`, or STALE_HANDLE.
    pub fn get_mut(&mut self, handle: u32) -> Status<&mut T> {
        let i = self.locate(handle)?;
        self.values.get_mut(&i).ok_or(STALE_HANDLE)
    }

    /// Removes the entry and invalidates `handle`.
    pub fn remove(&mut self, handle: u32) -> Status<T> {
        let i = shared(self.family).free(self.owner, handle)?;
        self.values.remove(&i).ok_or(STALE_HANDLE)
    }
}

impl<T> Drop for HandleTable<T> {
    fn drop(&mut self) {
        let mut t = shared(self.family);
        for &i in self.values.keys() {
            t.release(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrip() {
        let p = HandleParts {
            family: 63,
            generation: 1023,
            index: 0xFFFF,
        };
        assert_eq!(encode(p), u32::MAX);
        assert_eq!(decode(encode(p)), p);
        let q = HandleParts {
            family: 1,
            generation: 3,
            index: 4,
        };
        assert_eq!(encode(q), (1 << 26) | (3 << 16) | 4);
        assert_eq!(decode(encode(q)), q);
    }

    #[test]
    fn slot_survives_1023_reuses_then_retires() {
        let me = InstanceId::next();
        let mut t = SlotTable::new(FAMILY_MESH);
        let mut h = t.alloc(me).unwrap();
        for _ in 0..MAX_GENERATION {
            t.free(me, h).unwrap();
            let next = t.alloc(me).unwrap();
            assert_eq!(decode(next).index, decode(h).index);
            assert_eq!(t.index_of(me, next), Ok(decode(h).index));
            h = next;
        }
        assert_eq!(decode(h).generation, MAX_GENERATION);
        // The 1024th free retires the slot.
        t.free(me, h).unwrap();
        let fresh = t.alloc(me).unwrap();
        assert_ne!(decode(fresh).index, decode(h).index, "retired slot reused");
        assert_eq!(t.index_of(me, h), Err(STALE_HANDLE));
        assert_eq!(t.live(), 1);
    }

    #[test]
    fn stale_handle_never_aliases() {
        let me = InstanceId::next();
        let mut t = SlotTable::new(FAMILY_TEXTURE);
        let mut seen = std::collections::HashSet::new();
        let mut old = Vec::new();
        for _ in 0..5000 {
            let h = t.alloc(me).unwrap();
            assert!(seen.insert(h), "handle {h:#x} issued twice");
            t.free(me, h).unwrap();
            old.push(h);
        }
        let live = t.alloc(me).unwrap();
        assert!(seen.insert(live));
        for h in old {
            assert_eq!(t.index_of(me, h), Err(STALE_HANDLE), "{h:#x} aliases");
        }
    }

    #[test]
    fn other_instance_rejected_exactly() {
        let (a, b) = (InstanceId::next(), InstanceId::next());
        let mut t = SlotTable::new(FAMILY_MATERIAL);
        let h = t.alloc(a).unwrap();
        // Same index, generation and family as a live slot, wrong owner.
        assert_eq!(t.index_of(b, h), Err(STALE_HANDLE));
        assert_eq!(t.free(b, h), Err(STALE_HANDLE));
        assert_eq!(t.index_of(a, h), Ok(decode(h).index));
        let hb = t.alloc(b).unwrap();
        assert_ne!(decode(hb).index, decode(h).index, "index space is shared");
        assert_eq!(t.index_of(a, hb), Err(STALE_HANDLE));
    }

    #[test]
    fn index_space_exhaustion_is_resource_limit() {
        let me = InstanceId::next();
        let mut t = SlotTable::new(FAMILY_MESH);
        for _ in 0..=MAX_INDEX {
            t.alloc(me).unwrap();
        }
        assert!(t.is_full());
        assert_eq!(t.alloc(me), Err(RESOURCE_LIMIT));
    }

    #[test]
    fn budget_is_enforced() {
        let mut t = HandleTable::new(FAMILY_TEXTURE, InstanceId::next(), 2);
        t.insert(0u8).unwrap();
        t.insert(0u8).unwrap();
        assert_eq!(t.insert(0u8), Err(RESOURCE_LIMIT));
    }

    #[test]
    fn dropping_an_instance_frees_its_slots() {
        // Physics bodies are never allocated by the host, so this test owns
        // the shared table for that family.
        let mut t = HandleTable::new(FAMILY_PHYSICS_BODY, InstanceId::next(), 8);
        let h = t.insert(()).unwrap();
        assert_eq!(shared(FAMILY_PHYSICS_BODY).live(), 1);
        drop(t);
        assert_eq!(shared(FAMILY_PHYSICS_BODY).live(), 0);
        let mut u = HandleTable::new(FAMILY_PHYSICS_BODY, InstanceId::next(), 8);
        let h2 = u.insert(()).unwrap();
        assert_eq!(decode(h2).index, decode(h).index);
        assert_eq!(decode(h2).generation, decode(h).generation + 1);
        assert_eq!(u.get(h), Err(STALE_HANDLE));
    }
}
