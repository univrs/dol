//! Kernel-input log `VCIL`: one record per committed tick, carrying that
//! tick's kernel command (not raw input events). Little-endian.
//!
//! ```text
//! Header (48 bytes)
//!   0  [u8;4]  magic "VCIL"
//!   4  u16     version        1 or 2
//!   6  u16     record_size = 32
//!   8  u32     record_count
//!  12  u32     dropped        records not stored after the cap (replay needs 0)
//!  16  [u8;32] world_id       WorldId of the Spirit's manifest
//! Record (32 bytes, record i at 48 + 32·i)
//!   0  u64     tick
//!   8  u16     kind           0 none, 1 spawn, 2 set_velocity, 3 move (v2)
//!  10  u16     aux            v2 move: heading (2^16 per turn); else 0
//!  12  u32     entity_index       set_velocity / move target, else 0
//!  16  u32     entity_generation  set_velocity / move target, else 0
//!  20  i32[3]  vector         spawn: position; set_velocity: velocity
//!                             (Q16.16); move: [intent bits, speed Q16.16, 0];
//!                             none: 0
//! ```
//!
//! **v1** (the cube): kinds 0–2, `aux` = 0, and the records of a log
//! recorded from `init` have ticks 1, 2, 3, ….
//! **v2** (the orrery and later Spirits): adds kind 3 `move`; `aux` carries
//! its heading. In both versions the ticks of consecutive records are
//! consecutive; a log started after a `restore` to tick N begins at N + 1
//! and replays from that snapshot.
//!
//! Every record maps to kernel inputs with player [`PLAYER`] and sequence 0
//! (see each Spirit's `Content::inputs`).

use world_kernel::{EntityId, WorldId};

/// Magic bytes.
pub const MAGIC: [u8; 4] = *b"VCIL";
/// Version 1 (kinds 0–2).
pub const VERSION_1: u16 = 1;
/// Version 2 (adds `move`).
pub const VERSION_2: u16 = 2;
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
/// v2: `Command::Move { entity, heading: aux, intent: vector[0], speed:
/// vector[1] }`.
pub const KIND_MOVE: u16 = 3;
/// Player key of the single local player (PlayerKeyBytes) of every Spirit.
pub const PLAYER: [u8; 32] = [0xC0; 32];

/// One decoded record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRecord {
    /// Committed tick.
    pub tick: u64,
    /// `KIND_*`.
    pub kind: u16,
    /// Kind-specific 16-bit field (move: heading).
    pub aux: u16,
    /// Target entity.
    pub entity: EntityId,
    /// Kind-specific vector (raw i32 per component).
    pub vector: [i32; 3],
}

const NO_ENTITY: EntityId = EntityId {
    index: 0,
    generation: 0,
};

impl LogRecord {
    /// No command on `tick`.
    pub fn none(tick: u64) -> LogRecord {
        LogRecord {
            tick,
            kind: KIND_NONE,
            aux: 0,
            entity: NO_ENTITY,
            vector: [0; 3],
        }
    }

    /// Spawn at `position` (Q16.16 raw) on `tick`.
    pub fn spawn(tick: u64, position: [i32; 3]) -> LogRecord {
        LogRecord {
            kind: KIND_SPAWN,
            vector: position,
            ..LogRecord::none(tick)
        }
    }

    /// Set `entity`'s velocity (Q16.16 raw) on `tick`.
    pub fn set_velocity(tick: u64, entity: EntityId, velocity: [i32; 3]) -> LogRecord {
        LogRecord {
            kind: KIND_SET_VELOCITY,
            entity,
            vector: velocity,
            ..LogRecord::none(tick)
        }
    }

    /// v2: move `entity` with `intent` bits at `speed` (Q16.16 raw) along
    /// `heading`.
    pub fn moving(tick: u64, entity: EntityId, heading: u16, intent: u8, speed: i32) -> LogRecord {
        LogRecord {
            tick,
            kind: KIND_MOVE,
            aux: heading,
            entity,
            vector: [i32::from(intent), speed, 0],
        }
    }

    fn encode(&self) -> [u8; RECORD_BYTES] {
        let mut b = [0u8; RECORD_BYTES];
        b[0..8].copy_from_slice(&self.tick.to_le_bytes());
        b[8..10].copy_from_slice(&self.kind.to_le_bytes());
        b[10..12].copy_from_slice(&self.aux.to_le_bytes());
        b[12..16].copy_from_slice(&self.entity.index.to_le_bytes());
        b[16..20].copy_from_slice(&self.entity.generation.to_le_bytes());
        for (i, c) in self.vector.iter().enumerate() {
            b[20 + 4 * i..24 + 4 * i].copy_from_slice(&c.to_le_bytes());
        }
        b
    }

    /// Field rules of `version` (see the module docs).
    fn valid(&self, version: u16) -> bool {
        let max_kind = if version == VERSION_1 {
            KIND_SET_VELOCITY
        } else {
            KIND_MOVE
        };
        let targets = matches!(self.kind, KIND_SET_VELOCITY | KIND_MOVE);
        self.kind <= max_kind
            && (self.kind == KIND_MOVE || self.aux == 0)
            && (targets || self.entity == NO_ENTITY)
            && (self.kind != KIND_NONE || self.vector == [0; 3])
            && (self.kind != KIND_MOVE
                || ((0..=15).contains(&self.vector[0]) && self.vector[2] == 0))
    }
}

/// Malformed log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogError {
    /// Shorter than the header, or length ≠ header + count × 32.
    Length,
    /// Wrong magic, unsupported version, or wrong record size.
    Format,
    /// `dropped` ≠ 0: the log is incomplete and cannot be replayed.
    Truncated,
    /// Unknown kind, nonzero reserved/unused field, or a tick that does
    /// not follow the previous record's, in record `index`.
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
    /// Empty log of `version` for `world_id`.
    pub fn new(version: u16, world_id: WorldId) -> InputLog {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + 3600 * RECORD_BYTES);
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&version.to_le_bytes());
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

    /// Drop every record (after a restore the log restarts at the
    /// restored tick + 1).
    pub fn clear(&mut self) {
        self.bytes.truncate(HEADER_BYTES);
        self.bytes[8..16].fill(0);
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

/// A decoded log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedLog {
    /// Format version (1 or 2).
    pub version: u16,
    /// WorldId of the recording world.
    pub world_id: WorldId,
    /// Records, ticks consecutive.
    pub records: Vec<LogRecord>,
}

/// Decode and validate a `VCIL` v1 or v2 image.
pub fn decode(b: &[u8]) -> Result<DecodedLog, LogError> {
    if b.len() < HEADER_BYTES {
        return Err(LogError::Length);
    }
    let version = u16_at(b, 4);
    if b[0..4] != MAGIC
        || !(version == VERSION_1 || version == VERSION_2)
        || u16_at(b, 6) as usize != RECORD_BYTES
    {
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
    let mut records: Vec<LogRecord> = Vec::with_capacity(count);
    for index in 0..count {
        let r = &b[HEADER_BYTES + index * RECORD_BYTES..][..RECORD_BYTES];
        let v = |at: usize| u32_at(r, at) as i32;
        let rec = LogRecord {
            tick: u64::from_le_bytes(r[0..8].try_into().expect("8 bytes")),
            kind: u16_at(r, 8),
            aux: u16_at(r, 10),
            entity: EntityId {
                index: u32_at(r, 12),
                generation: u32_at(r, 16),
            },
            vector: [v(20), v(24), v(28)],
        };
        let follows = records
            .last()
            .is_none_or(|p| p.tick.checked_add(1) == Some(rec.tick));
        if !rec.valid(version) || !follows || rec.tick == 0 {
            return Err(LogError::Record { index });
        }
        records.push(rec);
    }
    Ok(DecodedLog {
        version,
        world_id,
        records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_rejections() {
        let id = WorldId([7; 32]);
        let mut log = InputLog::new(VERSION_1, id);
        let a = LogRecord::spawn(1, [1, -2, 3]);
        let e = EntityId {
            index: 0,
            generation: 0,
        };
        let b = LogRecord::set_velocity(2, e, [-8192, 0, 8192]);
        log.push(&a);
        log.push(&b);
        assert_eq!(log.bytes().len(), HEADER_BYTES + 2 * RECORD_BYTES);
        let d = decode(log.bytes()).unwrap();
        assert_eq!((d.version, d.world_id, d.records), (1, id, vec![a, b]));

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
        // Tick gap.
        let mut bad = log.bytes().to_vec();
        bad[HEADER_BYTES + RECORD_BYTES] = 3;
        assert_eq!(decode(&bad), Err(LogError::Record { index: 1 }));
        // A v1 log cannot carry a move.
        let mut v1 = InputLog::new(VERSION_1, id);
        v1.push(&LogRecord::moving(1, e, 5, 1, 100));
        assert_eq!(decode(v1.bytes()), Err(LogError::Record { index: 0 }));
        // v2 move roundtrip, starting after a restore at tick 40.
        let mut v2 = InputLog::new(VERSION_2, id);
        let m = LogRecord::moving(41, e, 0xBEEF, 9, 6554);
        v2.push(&m);
        v2.push(&LogRecord::none(42));
        let d = decode(v2.bytes()).unwrap();
        assert_eq!(d.records[0], m);
        v2.clear();
        assert_eq!(decode(v2.bytes()).unwrap().records, vec![]);
        // Reserved intent bits are rejected.
        let mut v2 = InputLog::new(VERSION_2, id);
        v2.push(&LogRecord::moving(1, e, 0, 16, 1));
        assert_eq!(decode(v2.bytes()), Err(LogError::Record { index: 0 }));
    }
}
