//! Three-arena memory model (RFC 0.2.2 §6, `SPEC.md` §8).
//!
//! Track A keeps Rust-managed storage, but every byte the kernel needs is
//! charged to an explicit budgeted [`Arena`] with a logical base address in
//! the world's declared linear memory (`initial_wasm_pages × 64 KiB`). Track B
//! must reproduce the same layout, charges, and failures with real memory.
//!
//! Allocation never panics: an unsatisfiable request is a defined
//! [`ArenaError`] and the cursor is left unchanged. Resets are arena-local;
//! there is no global heap rewind (§6.4).

use crate::manifest::{ManifestError, WorldManifest};

/// Bytes per WASM page.
pub const PAGE_BYTES: u64 = 65536;
/// Largest permitted allocation alignment.
pub const MAX_ALIGN: u32 = 4096;

/// Ownership and lifetime declaration of an arena (§6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    /// World or instance lifetime. Never reset by the kernel.
    Persistent,
    /// Tick lifetime. Reset after commit or rollback.
    Simulation,
    /// Render-frame lifetime. Reset after the host confirms consumption.
    Frame,
}

/// Allocation failure. Never an address; the cursor is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArenaError {
    /// The request does not fit the remaining capacity, or its size or end
    /// address is not representable (overflow / 32-bit wraparound).
    ResourceLimit {
        /// Arena that refused the request.
        lifetime: Lifetime,
        /// Requested size in bytes (saturated to `u64::MAX` on overflow).
        requested: u64,
    },
    /// Alignment is zero, not a power of two, or above [`MAX_ALIGN`].
    InvalidAlignment {
        /// Arena that refused the request.
        lifetime: Lifetime,
        /// Requested alignment.
        align: u32,
    },
}

/// A bump arena over a logical address range `[base, base + capacity)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arena {
    lifetime: Lifetime,
    base: u32,
    capacity: u32,
    cursor: u32,
    high_water: u32,
}

impl Arena {
    /// A new empty arena. `base + capacity` may equal 2^32 but not exceed it;
    /// [`ArenaLayout::new`] checks this against the memory budget.
    pub const fn new(lifetime: Lifetime, base: u32, capacity: u32) -> Arena {
        Arena {
            lifetime,
            base,
            capacity,
            cursor: 0,
            high_water: 0,
        }
    }

    /// Lifetime tag.
    pub fn lifetime(&self) -> Lifetime {
        self.lifetime
    }
    /// Logical base address.
    pub fn base(&self) -> u32 {
        self.base
    }
    /// Capacity in bytes.
    pub fn capacity(&self) -> u32 {
        self.capacity
    }
    /// Bytes in use (offset of the next free byte from `base`).
    pub fn cursor(&self) -> u32 {
        self.cursor
    }
    /// Largest cursor ever reached. Not cleared by [`reset`](Self::reset).
    pub fn high_water(&self) -> u32 {
        self.high_water
    }
    /// One past the last byte: `base + capacity` (may be 2^32).
    pub fn end(&self) -> u64 {
        self.base as u64 + self.capacity as u64
    }

    /// Allocate `size` bytes aligned to `align` (a power of two ≤
    /// [`MAX_ALIGN`]) on the absolute logical address. Returns the address.
    ///
    /// `addr = ceil((base + cursor) / align) · align`; the request fits iff
    /// `addr + size ≤ base + capacity`. Computed in 64 bits, so neither the
    /// align nor the add can wrap. Zero-size requests are valid and return the
    /// aligned address, which must itself be `< 2^32`.
    pub fn alloc(&mut self, size: u64, align: u32) -> Result<u32, ArenaError> {
        if align == 0 || !align.is_power_of_two() || align > MAX_ALIGN {
            return Err(ArenaError::InvalidAlignment {
                lifetime: self.lifetime,
                align,
            });
        }
        let limit = ArenaError::ResourceLimit {
            lifetime: self.lifetime,
            requested: size,
        };
        let mask = align as u64 - 1;
        let at = self.base as u64 + self.cursor as u64;
        let addr = at.checked_add(mask).ok_or(limit)? & !mask;
        let end = addr.checked_add(size).ok_or(limit)?;
        if end > self.end() || addr > u32::MAX as u64 {
            return Err(limit);
        }
        self.cursor = (end - self.base as u64) as u32;
        self.high_water = self.high_water.max(self.cursor);
        Ok(addr as u32)
    }

    /// Allocate `count` records of `stride` bytes. The multiplication is
    /// checked: overflow is a `ResourceLimit`, never a short allocation.
    pub fn alloc_array(&mut self, count: u64, stride: u32, align: u32) -> Result<u32, ArenaError> {
        let size = count
            .checked_mul(stride as u64)
            .ok_or(ArenaError::ResourceLimit {
                lifetime: self.lifetime,
                requested: u64::MAX,
            })?;
        self.alloc(size, align)
    }

    /// Arena-local reset: the cursor returns to 0. Touches no other arena and
    /// no general heap.
    pub fn reset(&mut self) {
        self.cursor = 0;
    }
}

/// Layout failure for an explicitly placed set of arenas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// Two arenas share at least one byte.
    Overlap(Lifetime, Lifetime),
    /// An arena extends beyond `pages × 64 KiB`.
    ExceedsMemory(Lifetime),
}

/// The three non-overlapping arenas of a world (§6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaLayout {
    /// Persistent arena.
    pub persistent: Arena,
    /// Simulation arena.
    pub simulation: Arena,
    /// Frame arena.
    pub frame: Arena,
}

impl ArenaLayout {
    /// Validate an explicit placement: every arena lies inside
    /// `pages × 64 KiB` and no two arenas overlap (empty arenas never overlap).
    pub fn new(
        persistent: Arena,
        simulation: Arena,
        frame: Arena,
        pages: u32,
    ) -> Result<ArenaLayout, LayoutError> {
        let memory = pages as u64 * PAGE_BYTES;
        let all = [persistent, simulation, frame];
        for a in &all {
            if a.end() > memory {
                return Err(LayoutError::ExceedsMemory(a.lifetime));
            }
        }
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let disjoint = a.capacity == 0
                    || b.capacity == 0
                    || a.end() <= b.base as u64
                    || b.end() <= a.base as u64;
                if !disjoint {
                    return Err(LayoutError::Overlap(a.lifetime, b.lifetime));
                }
            }
        }
        Ok(ArenaLayout {
            persistent,
            simulation,
            frame,
        })
    }

    /// The v1 layout derived from the manifest budgets: persistent at 0,
    /// simulation directly after it, frame directly after that. The fit check
    /// is the manifest's own (`ArenasExceedMemory`).
    pub fn from_manifest(manifest: &WorldManifest) -> Result<ArenaLayout, ManifestError> {
        manifest.validate()?;
        let b = &manifest.budgets;
        let p = b.persistent_arena_bytes;
        let s = b.simulation_arena_bytes;
        // validate() guarantees p + s + f ≤ pages × 64 KiB ≤ 2^32, so every
        // base below is representable.
        let sim_base = p;
        let frame_base = p.checked_add(s).ok_or(ManifestError::ArenasExceedMemory)?;
        ArenaLayout::new(
            Arena::new(Lifetime::Persistent, 0, p),
            Arena::new(Lifetime::Simulation, sim_base, s),
            Arena::new(Lifetime::Frame, frame_base, b.frame_arena_bytes),
            b.initial_wasm_pages,
        )
        .map_err(|_| ManifestError::ArenasExceedMemory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_and_align() {
        let mut a = Arena::new(Lifetime::Simulation, 3, 32);
        assert_eq!(a.alloc(1, 1), Ok(3));
        assert_eq!(a.alloc(4, 8), Ok(8)); // 4 → 8, padding counted
        assert_eq!(a.cursor(), 9);
        assert_eq!(a.alloc(0, 1), Ok(12));
        a.reset();
        assert_eq!(a.cursor(), 0);
        assert_eq!(a.high_water(), 9);
        assert!(matches!(
            a.alloc(1, 3),
            Err(ArenaError::InvalidAlignment { align: 3, .. })
        ));
        assert!(matches!(
            a.alloc(1, 8192),
            Err(ArenaError::InvalidAlignment { .. })
        ));
    }
}
