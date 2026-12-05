//! Generation-tagged handles (§10.8) and per-host instance tags.
//!
//! Layout of the u32 (LSB = bit 0), mirrored in `[world_v1.handles]`:
//!
//! | bits   | field      | width |
//! |--------|------------|-------|
//! | 0..15  | index      | 16    |
//! | 16..21 | generation | 6     |
//! | 22..27 | instance   | 6     |
//! | 28..31 | family     | 4     |

use std::sync::Mutex;

use crate::status::{Status, RESOURCE_LIMIT, STALE_HANDLE};

/// Bit position of the generation field.
pub const GENERATION_SHIFT: u32 = 16;
/// Bit position of the instance field.
pub const INSTANCE_SHIFT: u32 = 22;
/// Bit position of the family field.
pub const FAMILY_SHIFT: u32 = 28;
/// Highest generation; a slot freed at this generation is retired.
pub const MAX_GENERATION: u8 = 63;
/// Highest instance tag (tag 0 is never assigned).
pub const MAX_INSTANCE_TAG: u8 = 63;
/// Highest slot index.
pub const MAX_INDEX: u32 = 0xFFFF;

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
    /// Owning instance tag.
    pub instance: u8,
    /// Slot generation.
    pub generation: u8,
    /// Slot index.
    pub index: u16,
}

/// Packs handle fields into the wire u32.
pub fn encode(p: HandleParts) -> u32 {
    (u32::from(p.family & 0xF) << FAMILY_SHIFT)
        | (u32::from(p.instance & 0x3F) << INSTANCE_SHIFT)
        | (u32::from(p.generation & 0x3F) << GENERATION_SHIFT)
        | u32::from(p.index)
}

/// Unpacks a wire u32.
pub fn decode(h: u32) -> HandleParts {
    HandleParts {
        family: (h >> FAMILY_SHIFT) as u8 & 0xF,
        instance: (h >> INSTANCE_SHIFT) as u8 & 0x3F,
        generation: (h >> GENERATION_SHIFT) as u8 & 0x3F,
        index: h as u16,
    }
}

struct Slot<T> {
    generation: u8,
    value: Option<T>,
}

/// A per-instance, per-family table of host resources.
pub struct HandleTable<T> {
    family: u8,
    slots: Vec<Slot<T>>,
    free: Vec<u16>,
    live: usize,
    budget: usize,
}

impl<T> HandleTable<T> {
    /// An empty table for `family` holding at most `budget` live entries.
    pub fn new(family: u8, budget: usize) -> Self {
        Self {
            family,
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
            budget: budget.min(MAX_INDEX as usize + 1),
        }
    }

    /// Number of live entries.
    pub fn live(&self) -> usize {
        self.live
    }

    /// Fails with RESOURCE_LIMIT if one more entry would exceed the budget.
    pub fn check_budget(&self) -> Status<()> {
        let exhausted = self.free.is_empty() && self.slots.len() > MAX_INDEX as usize;
        if self.live >= self.budget || exhausted {
            return Err(RESOURCE_LIMIT);
        }
        Ok(())
    }

    /// Stores `value` and returns its handle.
    pub fn insert(&mut self, instance: u8, value: T) -> Status<u32> {
        self.check_budget()?;
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    generation: 0,
                    value: None,
                });
                (self.slots.len() - 1) as u16
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.value = Some(value);
        self.live += 1;
        Ok(encode(HandleParts {
            family: self.family,
            instance,
            generation: slot.generation,
            index,
        }))
    }

    fn locate(&self, instance: u8, handle: u32) -> Status<usize> {
        let p = decode(handle);
        if handle == 0 || p.family != self.family || p.instance != instance {
            return Err(STALE_HANDLE);
        }
        match self.slots.get(p.index as usize) {
            Some(s) if s.generation == p.generation && s.value.is_some() => Ok(p.index as usize),
            _ => Err(STALE_HANDLE),
        }
    }

    /// The live entry for `handle`, or STALE_HANDLE.
    pub fn get(&self, instance: u8, handle: u32) -> Status<&T> {
        let i = self.locate(instance, handle)?;
        Ok(self.slots[i].value.as_ref().unwrap())
    }

    /// Mutable access to the live entry for `handle`, or STALE_HANDLE.
    pub fn get_mut(&mut self, instance: u8, handle: u32) -> Status<&mut T> {
        let i = self.locate(instance, handle)?;
        Ok(self.slots[i].value.as_mut().unwrap())
    }

    /// Removes the entry and invalidates `handle`. The slot's generation
    /// is bumped; a slot already at [`MAX_GENERATION`] is retired forever.
    pub fn remove(&mut self, instance: u8, handle: u32) -> Status<T> {
        let i = self.locate(instance, handle)?;
        let slot = &mut self.slots[i];
        let value = slot.value.take().unwrap();
        self.live -= 1;
        if slot.generation < MAX_GENERATION {
            slot.generation += 1;
            self.free.push(i as u16);
        }
        Ok(value)
    }
}

/// Live-tag bitmap and the next tag to try (round-robin).
struct Tags {
    live: u64,
    next: u8,
}

static TAGS: Mutex<Tags> = Mutex::new(Tags { live: 0, next: 1 });

/// A process-unique tag for one live instance; released on drop.
#[derive(Debug)]
pub struct InstanceTag(u8);

impl InstanceTag {
    /// Takes the next free tag after the last one handed out, so a freed
    /// tag is reused as late as possible. `None` if 63 instances are live.
    pub fn acquire() -> Option<Self> {
        let mut t = TAGS.lock().unwrap_or_else(|e| e.into_inner());
        for k in 0..MAX_INSTANCE_TAG {
            let tag = (t.next - 1 + k) % MAX_INSTANCE_TAG + 1;
            if t.live & (1 << tag) == 0 {
                t.live |= 1 << tag;
                t.next = tag % MAX_INSTANCE_TAG + 1;
                return Some(Self(tag));
            }
        }
        None
    }

    /// The tag value (1..=63).
    pub fn get(&self) -> u8 {
        self.0
    }
}

impl Drop for InstanceTag {
    fn drop(&mut self) {
        let mut t = TAGS.lock().unwrap_or_else(|e| e.into_inner());
        t.live &= !(1 << self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrip() {
        let p = HandleParts {
            family: 15,
            instance: 63,
            generation: 63,
            index: 0xFFFF,
        };
        assert_eq!(encode(p), u32::MAX);
        assert_eq!(decode(encode(p)), p);
        let q = HandleParts {
            family: 1,
            instance: 2,
            generation: 3,
            index: 4,
        };
        assert_eq!(decode(encode(q)), q);
    }

    #[test]
    fn generation_retires_slot_instead_of_wrapping() {
        let mut t = HandleTable::new(FAMILY_MESH, 4);
        let mut h = t.insert(1, ()).unwrap();
        for _ in 0..MAX_GENERATION {
            t.remove(1, h).unwrap();
            let next = t.insert(1, ()).unwrap();
            assert_eq!(decode(next).index, decode(h).index);
            h = next;
        }
        assert_eq!(decode(h).generation, MAX_GENERATION);
        t.remove(1, h).unwrap();
        let fresh = t.insert(1, ()).unwrap();
        assert_ne!(decode(fresh).index, decode(h).index, "retired slot reused");
        assert_eq!(t.get(1, h).unwrap_err(), STALE_HANDLE);
    }

    #[test]
    fn budget_is_enforced() {
        let mut t = HandleTable::new(FAMILY_TEXTURE, 2);
        t.insert(1, 0u8).unwrap();
        t.insert(1, 0u8).unwrap();
        assert_eq!(t.insert(1, 0u8), Err(RESOURCE_LIMIT));
    }
}
