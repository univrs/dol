//! Guest linear-memory validation (§10.4 steps 3–11 of `[[world_v1.validation]]`).
//!
//! Every guest pointer goes through [`Guest::range`] before it is read or
//! written. Records then go through [`Guest::check_in`] or
//! [`Guest::check_out`]. Nothing here keeps a reference into guest memory
//! past the current call.

use std::ops::Range;

use crate::status::{Status, BUFFER_TOO_SMALL, INVALID_ARGUMENT, OUT_OF_BOUNDS, VERSION_MISMATCH};

/// Size of the common record header `{version u16, flags u16, size u32}`.
pub const HEADER_SIZE: usize = 8;
/// The only record version v1 hosts accept.
pub const RECORD_VERSION: u16 = 1;

/// The common record header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Record version.
    pub version: u16,
    /// Record flags.
    pub flags: u16,
    /// Total record size in bytes.
    pub size: u32,
}

/// A borrowed view of guest linear memory for the duration of one call.
pub struct Guest<'a> {
    /// The guest's memory bytes.
    pub bytes: &'a mut [u8],
}

impl Guest<'_> {
    /// Validates `(ptr, len)` and returns the byte range.
    ///
    /// Order: negative pointer (OUT_OF_BOUNDS), negative length
    /// (INVALID_ARGUMENT), u32 overflow (OUT_OF_BOUNDS), memory bounds
    /// (OUT_OF_BOUNDS), alignment (INVALID_ARGUMENT, skipped when empty).
    pub fn range(&self, ptr: i32, len: i32, align: usize) -> Status<Range<usize>> {
        if ptr < 0 {
            return Err(OUT_OF_BOUNDS);
        }
        if len < 0 {
            return Err(INVALID_ARGUMENT);
        }
        let (start, n) = (ptr as u32, len as u32);
        let end = start.checked_add(n).ok_or(OUT_OF_BOUNDS)? as usize;
        if end > self.bytes.len() {
            return Err(OUT_OF_BOUNDS);
        }
        if n > 0 && !(start as usize).is_multiple_of(align) {
            return Err(INVALID_ARGUMENT);
        }
        Ok(start as usize..end)
    }

    /// Reads the header at the start of `r` (caller ensures `r.len() >= 8`).
    pub fn header(&self, r: &Range<usize>) -> Header {
        Header {
            version: self.u16(r.start),
            flags: self.u16(r.start + 2),
            size: self.u32(r.start + 4),
        }
    }

    /// Validates an input record header (steps 8, 9, 11).
    ///
    /// `fixed` is the fixed-part size; `variable` allows a longer record.
    pub fn check_in(
        &self,
        r: &Range<usize>,
        fixed: usize,
        variable: bool,
        flags_mask: u16,
    ) -> Status<Header> {
        if r.len() < HEADER_SIZE {
            return Err(INVALID_ARGUMENT);
        }
        let h = self.header(r);
        if h.version != RECORD_VERSION {
            return Err(VERSION_MISMATCH);
        }
        if h.size as usize != r.len() || h.flags & !flags_mask != 0 {
            return Err(INVALID_ARGUMENT);
        }
        if r.len() < fixed || (!variable && r.len() != fixed) {
            return Err(INVALID_ARGUMENT);
        }
        Ok(h)
    }

    /// Validates a guest pre-filled output record header (steps 9–11).
    pub fn check_out(&self, r: &Range<usize>, size: usize, flags_mask: u16) -> Status<Header> {
        if r.len() < HEADER_SIZE {
            return Err(BUFFER_TOO_SMALL);
        }
        let h = self.header(r);
        if h.version != RECORD_VERSION {
            return Err(VERSION_MISMATCH);
        }
        if r.len() < size {
            return Err(BUFFER_TOO_SMALL);
        }
        if h.size as usize != size || h.flags & !flags_mask != 0 {
            return Err(INVALID_ARGUMENT);
        }
        Ok(h)
    }

    /// Writes the body of a ResultRecord v1 at `r` (header left untouched).
    pub fn write_result(
        &mut self,
        r: &Range<usize>,
        status: i32,
        len: u32,
        required: u32,
        state: u32,
    ) {
        self.put_i32(r.start + 8, status);
        self.put_u32(r.start + 12, len);
        self.put_u32(r.start + 16, required);
        self.put_u32(r.start + 20, state);
    }

    /// Reads a little-endian u16.
    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes[at..at + 2].try_into().unwrap())
    }

    /// Reads a little-endian u32.
    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap())
    }

    /// Writes a little-endian u32.
    pub fn put_u32(&mut self, at: usize, v: u32) {
        self.bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// Writes a little-endian i32.
    pub fn put_i32(&mut self, at: usize, v: i32) {
        self.bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// Rejects two non-empty output ranges of one call that overlap.
pub fn disjoint(a: &Range<usize>, b: &Range<usize>) -> Status<()> {
    if !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end {
        return Err(INVALID_ARGUMENT);
    }
    Ok(())
}

/// Little-endian readers over an owned copy of a record.
pub mod le {
    /// u16 at `at`.
    pub fn u16(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
    }
    /// u32 at `at`.
    pub fn u32(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }
    /// u64 at `at`.
    pub fn u64(b: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
    }
    /// f32 at `at`.
    pub fn f32(b: &[u8], at: usize) -> f32 {
        f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }
    /// True if `n` f32 values starting at `at` are all finite.
    pub fn finite(b: &[u8], at: usize, n: usize) -> bool {
        (0..n).all(|i| f32(b, at + 4 * i).is_finite())
    }
}
