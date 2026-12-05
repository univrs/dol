//! Kernel-input log `VCIL` v1: one record per committed tick, carrying the
//! kernel command of that tick (not raw input events). Little-endian.
//!
//! ```text
//! Header (48 bytes)
//!   0  [u8;4]  magic "VCIL"
//!   4  u16     version = 1
//!   6  u16     record_size = 32
//!   8  u32     record_count
//!  12  u32     dropped   records not stored after the cap (replay needs 0)
//!  16  [u8;32] world_id  WorldId of the cube manifest
//! Record (32 bytes, record i at 48 + 32·i)
//!   0  u64     tick      committed tick; record i has tick i + 1
//!   8  u16     kind      0 none, 1 spawn, 2 set_velocity
//!  10  u16     reserved  = 0
//!  12  u32     entity_index       set_velocity target (0 otherwise)
//!  16  u32     entity_generation  set_velocity target (0 otherwise)
//!  20  i32[3]  vector    Q16.16: spawn position or velocity (0 for none)
//! ```
//!
//! Every kernel input has player `sim::PLAYER` and sequence 0.

use world_kernel::{EntityId, Vec3, WorldId};

/// Magic bytes.
pub const MAGIC: [u8; 4] = *b"VCIL";
/// Format version.
pub const VERSION: u16 = 1;
/// Header size.
pub const HEADER_BYTES: usize = 48;
/// Record size.
pub const RECORD_BYTES: usize = 32;
/// Records kept before `dropped` starts counting (32 MiB, about 4.9 h at
/// 60 Hz).
pub const MAX_RECORDS: u32 = 1 << 20;
/// No command this tick.
pub const KIND_NONE: u16 = 0;
/// `Command::Spawn { position: vector, velocity: 0 }`.
pub const KIND_SPAWN: u16 = 1;
/// `Command::SetVelocity(entity, vector)`.
pub const KIND_SET_VELOCITY: u16 = 2;

/// One decoded record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRecord {
    /// Committed tick.
    pub tick: u64,
    /// `KIND_*`.
    pub kind: u16,
    /// Target entity (set_velocity).
    pub entity: EntityId,
    /// Position (spawn) or velocity (set_velocity).
    pub vector: Vec3,
}

const NO_ENTITY: EntityId = EntityId {
    index: 0,
    generation: 0,
};

impl LogRecord {
    /// Spawn the cube at `position` on `tick`.
    pub fn spawn(tick: u64, position: Vec3) -> LogRecord {
        LogRecord {
            tick,
            kind: KIND_SPAWN,
            entity: NO_ENTITY,
            vector: position,
        }
    }

    /// Set `entity`'s velocity on `tick`.
    pub fn set_velocity(tick: u64, entity: EntityId, velocity: Vec3) -> LogRecord {
        LogRecord {
            tick,
            kind: KIND_SET_VELOCITY,
            entity,
            vector: velocity,
        }
    }

    fn encode(&self) -> [u8; RECORD_BYTES] {
        let mut b = [0u8; RECORD_BYTES];
        b[0..8].copy_from_slice(&self.tick.to_le_bytes());
        b[8..10].copy_from_slice(&self.kind.to_le_bytes());
        b[12..16].copy_from_slice(&self.entity.index.to_le_bytes());
        b[16..20].copy_from_slice(&self.entity.generation.to_le_bytes());
        let v = [self.vector.x, self.vector.y, self.vector.z];
        for (i, c) in v.iter().enumerate() {
            b[20 + 4 * i..24 + 4 * i].copy_from_slice(&c.raw().to_le_bytes());
        }
        b
    }
}

/// Malformed log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogError {
    /// Shorter than the header, or length ≠ header + count × 32.
    Length,
    /// Wrong magic, version, or record size.
    Format,
    /// `dropped` ≠ 0: the log is incomplete and cannot be replayed.
    Truncated,
    /// Unknown kind or nonzero reserved/unused field in record `index`.
    Record {
        /// Record index.
        index: usize,
    },
}

/// Append-only log buffer, always a complete `VCIL` image.
#[derive(Clone, Debug)]
pub struct InputLog {
    bytes: Vec<u8>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

impl InputLog {
    /// Empty log for `world_id`.
    pub fn new(world_id: WorldId) -> InputLog {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + 3600 * RECORD_BYTES);
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&(RECORD_BYTES as u16).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&world_id.0);
        InputLog { bytes }
    }

    /// Append a committed tick's record (or count it as dropped past
    /// [`MAX_RECORDS`]).
    pub fn push(&mut self, rec: &LogRecord) {
        let count = self.record_count();
        if count >= MAX_RECORDS {
            let dropped = u32_at(&self.bytes, 12).saturating_add(1);
            self.bytes[12..16].copy_from_slice(&dropped.to_le_bytes());
            return;
        }
        self.bytes.extend_from_slice(&rec.encode());
        self.bytes[8..12].copy_from_slice(&(count + 1).to_le_bytes());
    }

    /// Stored records.
    pub fn record_count(&self) -> u32 {
        u32_at(&self.bytes, 8)
    }

    /// The complete log image.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Decode and validate a `VCIL` v1 image.
pub fn decode(b: &[u8]) -> Result<(WorldId, Vec<LogRecord>), LogError> {
    if b.len() < HEADER_BYTES {
        return Err(LogError::Length);
    }
    if b[0..4] != MAGIC || u16_at(b, 4) != VERSION || u16_at(b, 6) as usize != RECORD_BYTES {
        return Err(LogError::Format);
    }
    let count = u32_at(b, 8) as usize;
    if count
        .checked_mul(RECORD_BYTES)
        .and_then(|n| n.checked_add(HEADER_BYTES))
        != Some(b.len())
    {
        return Err(LogError::Length);
    }
    if u32_at(b, 12) != 0 {
        return Err(LogError::Truncated);
    }
    let world_id = WorldId(b[16..48].try_into().expect("32 bytes"));
    let mut records = Vec::with_capacity(count);
    for index in 0..count {
        let r = &b[HEADER_BYTES + index * RECORD_BYTES..][..RECORD_BYTES];
        let rec = LogRecord {
            tick: u64::from_le_bytes(r[0..8].try_into().expect("8 bytes")),
            kind: u16_at(r, 8),
            entity: EntityId {
                index: u32_at(r, 12),
                generation: u32_at(r, 16),
            },
            vector: Vec3::from_raw(
                u32_at(r, 20) as i32,
                u32_at(r, 24) as i32,
                u32_at(r, 28) as i32,
            ),
        };
        let entity_unused = rec.kind != KIND_SET_VELOCITY && rec.entity != NO_ENTITY;
        let vector_unused = rec.kind == KIND_NONE && rec.vector != Vec3::ZERO;
        if rec.kind > KIND_SET_VELOCITY || u16_at(r, 10) != 0 || entity_unused || vector_unused {
            return Err(LogError::Record { index });
        }
        records.push(rec);
    }
    Ok((world_id, records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_rejections() {
        let id = WorldId([7; 32]);
        let mut log = InputLog::new(id);
        let a = LogRecord::spawn(1, Vec3::from_raw(1, -2, 3));
        let e = EntityId {
            index: 0,
            generation: 0,
        };
        let b = LogRecord::set_velocity(2, e, Vec3::from_raw(-8192, 0, 8192));
        log.push(&a);
        log.push(&b);
        assert_eq!(log.bytes().len(), HEADER_BYTES + 2 * RECORD_BYTES);
        assert_eq!(decode(log.bytes()), Ok((id, vec![a, b])));

        let mut bad = log.bytes().to_vec();
        bad[0] = b'X';
        assert_eq!(decode(&bad), Err(LogError::Format));
        let mut bad = log.bytes().to_vec();
        bad.pop();
        assert_eq!(decode(&bad), Err(LogError::Length));
        let mut bad = log.bytes().to_vec();
        bad[12] = 1;
        assert_eq!(decode(&bad), Err(LogError::Truncated));
        let mut bad = log.bytes().to_vec();
        bad[HEADER_BYTES + 8] = 9;
        assert_eq!(decode(&bad), Err(LogError::Record { index: 0 }));
        let mut bad = log.bytes().to_vec();
        bad[HEADER_BYTES + RECORD_BYTES + 10] = 1;
        assert_eq!(decode(&bad), Err(LogError::Record { index: 1 }));
    }
}
