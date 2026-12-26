//! Kernel-input log `VCIL`: one record per committed tick, carrying that
//! tick's kernel command (not raw input events). Little-endian.
//!
//! ```text
//! Header (48 bytes)
//!   0  [u8;4]  magic "VCIL"
//!   4  u16     version        1, 2 or 3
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
//! **v3** (roadmap V2, 2026-12-21): records whose `kind` has bit 15 set are
//! *event* records. They are never kernel input (replay skips them), do not
//! count toward the consecutive-tick rule, and follow the input record of
//! the tick they belong to, any number per tick, in the order recorded. An
//! event before the first input record has tick 0 (rule checks after an
//! `init` that commits no tick). Events count toward [`MAX_RECORDS`] and
//! `dropped` like other records. Event layout:
//!
//! ```text
//!   0  u64     tick           the committed tick it belongs to
//!   8  u16     kind           0x8001 rule_violation, 0x8002 rule_failure,
//!                             0x8003 norm_refusal, 0x8004 obligation_missed,
//!                             0x8005 observable, 0x8006 action_refused,
//!                             0x8007 sanction_applied
//!  10  u16     aux            rule_failure: 1 trap, 2 out of fuel, 3 bad
//!                             return value; norm_refusal: status code;
//!                             obligation_missed: 0, or 1 when the
//!                             obligation table was full; else 0
//!  12  u32     subject        rule_*: index of the rule among the module's
//!                             `dol_rule.` exports in byte order of their
//!                             names; norm_refusal: world ABI function index;
//!                             obligation_missed, action_refused,
//!                             sanction_applied: norm index (RFC 0008 §8);
//!                             observable: an id the Spirit chooses
//!  16  u32     reserved = 0
//!  20  i32[3]  value          observable: payload; obligation_missed and
//!                             sanction_applied: actor low, actor high, due
//!                             tick low; action_refused: actor low, actor
//!                             high, action index; else 0
//! ```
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
/// Version 3 (adds event records).
pub const VERSION_3: u16 = 3;
/// Bit 15 of `kind`: an event record, never kernel input (v3).
pub const EVENT_BIT: u16 = 0x8000;
/// v3 event: a rule check returned 0.
pub const EVENT_RULE_VIOLATION: u16 = 0x8001;
/// v3 event: a rule check trapped (aux 1), ran out of fuel (2) or returned
/// a value other than 0 or 1 (3).
pub const EVENT_RULE_FAILURE: u16 = 0x8002;
/// v3 event: a host call refused by a norm; aux is the status code.
pub const EVENT_NORM_REFUSAL: u16 = 0x8003;
/// v3 event: an obligation's deadline passed.
pub const EVENT_OBLIGATION_MISSED: u16 = 0x8004;
/// v3 event: a value the Spirit observes, with an id of its choosing.
pub const EVENT_OBSERVABLE: u16 = 0x8005;
/// v3 event: a norm refused a model action (RFC 0008 §8).
pub const EVENT_ACTION_REFUSED: u16 = 0x8006;
/// v3 event: a missed obligation's sanction ran (RFC 0008 §8).
pub const EVENT_SANCTION_APPLIED: u16 = 0x8007;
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
/// Reserved: a DOL world's recorded `command` (RFC 0010 §3.5). Spirits
/// never use it and their decoder rejects it, so no later Rust kind can
/// take this number.
pub const KIND_COMMAND: u16 = 4;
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

    /// v3 event record (`kind` is one of the `EVENT_*` kinds).
    pub fn event(tick: u64, kind: u16, aux: u16, subject: u32, value: [i32; 3]) -> LogRecord {
        LogRecord {
            tick,
            kind,
            aux,
            entity: EntityId {
                index: subject,
                generation: 0,
            },
            vector: value,
        }
    }

    /// Whether this is an event record (bit 15 of `kind`), not kernel input.
    pub fn is_event(&self) -> bool {
        self.kind & EVENT_BIT != 0
    }

    /// An event's subject (rule index, ABI function index or observable
    /// id); it shares the bytes of `entity.index`.
    pub fn subject(&self) -> u32 {
        self.entity.index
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
        if self.is_event() {
            let aux_ok = match self.kind {
                EVENT_RULE_FAILURE => (1..=3).contains(&self.aux),
                EVENT_NORM_REFUSAL => true,
                EVENT_OBLIGATION_MISSED => self.aux <= 1,
                _ => self.aux == 0,
            };
            let carries_values = matches!(
                self.kind,
                EVENT_OBSERVABLE
                    | EVENT_OBLIGATION_MISSED
                    | EVENT_ACTION_REFUSED
                    | EVENT_SANCTION_APPLIED
            );
            return version >= VERSION_3
                && (EVENT_RULE_VIOLATION..=EVENT_SANCTION_APPLIED).contains(&self.kind)
                && aux_ok
                && self.entity.generation == 0
                && (carries_values || self.vector == [0; 3]);
        }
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

/// Why [`InputLog::push_event`] refused an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventError {
    /// `kind` lacks bit 15: an input record, not an event.
    NotAnEvent,
    /// Unknown event kind, or a field the kind does not allow.
    Invalid,
    /// The log is v1 or v2, which cannot hold events.
    NoEventLog,
    /// [`MAX_RECORDS`] reached; the event is counted in `dropped`.
    Full,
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

    /// Append a v3 event record. The caller supplies the committed tick it
    /// belongs to.
    pub fn push_event(&mut self, rec: &LogRecord) -> Result<(), EventError> {
        if !rec.is_event() {
            return Err(EventError::NotAnEvent);
        }
        if u16_at(&self.bytes, 4) < VERSION_3 {
            return Err(EventError::NoEventLog);
        }
        if !rec.valid(VERSION_3) {
            return Err(EventError::Invalid);
        }
        if self.record_count() >= MAX_RECORDS {
            self.push(rec); // counts it as dropped
            return Err(EventError::Full);
        }
        self.push(rec);
        Ok(())
    }

    /// Records not stored after the cap.
    pub fn dropped(&self) -> u32 {
        u32_at(&self.bytes, 12)
    }

    #[cfg(test)]
    fn fill_for_test(&mut self, count: u32) {
        self.bytes[8..12].copy_from_slice(&count.to_le_bytes());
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
    /// Format version (1, 2 or 3).
    pub version: u16,
    /// WorldId of the recording world.
    pub world_id: WorldId,
    /// Input records, ticks consecutive.
    pub records: Vec<LogRecord>,
    /// v3 event records, in log order (never kernel input).
    pub events: Vec<LogRecord>,
}

/// Decode and validate a `VCIL` v1, v2 or v3 image.
pub fn decode(b: &[u8]) -> Result<DecodedLog, LogError> {
    if b.len() < HEADER_BYTES {
        return Err(LogError::Length);
    }
    let version = u16_at(b, 4);
    if b[0..4] != MAGIC
        || !(VERSION_1..=VERSION_3).contains(&version)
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
    let mut events: Vec<LogRecord> = Vec::new();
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
        if rec.is_event() {
            let tick = records.last().map_or(0, |p| p.tick);
            if !rec.valid(version) || rec.tick != tick {
                return Err(LogError::Record { index });
            }
            events.push(rec);
            continue;
        }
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
        events,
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

    fn ev(tick: u64, kind: u16, aux: u16, subject: u32, value: [i32; 3]) -> LogRecord {
        LogRecord::event(tick, kind, aux, subject, value)
    }

    #[test]
    fn v3_event_records_decode_apart_from_inputs() {
        let id = WorldId([3; 32]);
        let e = EntityId {
            index: 0,
            generation: 0,
        };
        let mut log = InputLog::new(VERSION_3, id);
        // Checks after an init that commits no tick record at tick 0.
        log.push_event(&ev(0, EVENT_RULE_VIOLATION, 0, 2, [0; 3]))
            .unwrap();
        log.push(&LogRecord::spawn(1, [1, 2, 3]));
        log.push_event(&ev(1, EVENT_RULE_FAILURE, 1, 0, [0; 3]))
            .unwrap();
        log.push_event(&ev(1, EVENT_OBSERVABLE, 0, 77, [5, -6, 7]))
            .unwrap();
        log.push(&LogRecord::moving(2, e, 9, 1, 100));
        log.push_event(&ev(2, EVENT_NORM_REFUSAL, 0xFFFF, 12, [0; 3]))
            .unwrap();
        log.push_event(&ev(2, EVENT_OBLIGATION_MISSED, 0, 3, [0; 3]))
            .unwrap();
        assert_eq!(log.record_count(), 7, "events are records");

        let d = decode(log.bytes()).unwrap();
        assert_eq!(d.version, VERSION_3);
        assert_eq!(
            d.records.iter().map(|r| r.tick).collect::<Vec<_>>(),
            [1, 2],
            "replay sees only input records"
        );
        assert_eq!(
            d.events
                .iter()
                .map(|r| (r.tick, r.kind, r.subject()))
                .collect::<Vec<_>>(),
            [
                (0, EVENT_RULE_VIOLATION, 2),
                (1, EVENT_RULE_FAILURE, 0),
                (1, EVENT_OBSERVABLE, 77),
                (2, EVENT_NORM_REFUSAL, 12),
                (2, EVENT_OBLIGATION_MISSED, 3),
            ],
            "events keep their ticks and recorded order"
        );
        assert_eq!(d.events[2].vector, [5, -6, 7]);
    }

    #[test]
    fn v3_event_rules_are_enforced_on_decode() {
        let id = WorldId([3; 32]);
        let with = |recs: &[LogRecord]| {
            let mut log = InputLog::new(VERSION_3, id);
            for r in recs {
                if r.is_event() {
                    log.push_event(r).unwrap();
                } else {
                    log.push(r);
                }
            }
            log
        };
        let at = |i: usize| HEADER_BYTES + i * RECORD_BYTES;
        let base = with(&[
            LogRecord::none(1),
            ev(1, EVENT_RULE_FAILURE, 2, 0, [0; 3]),
            LogRecord::none(2),
        ]);
        assert!(decode(base.bytes()).is_ok());
        let edit = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut b = base.bytes().to_vec();
            f(&mut b);
            decode(&b)
        };
        let bad = Err(LogError::Record { index: 1 });
        // Unknown event kind.
        assert_eq!(edit(&|b| b[at(1) + 8] = 0x08), bad);
        // rule_failure reason outside 1..=3.
        assert_eq!(edit(&|b| b[at(1) + 10] = 0), bad);
        assert_eq!(edit(&|b| b[at(1) + 10] = 4), bad);
        // Reserved field.
        assert_eq!(edit(&|b| b[at(1) + 16] = 1), bad);
        // A value on a kind that is not an observable.
        assert_eq!(edit(&|b| b[at(1) + 20] = 1), bad);
        // An event for a tick other than the preceding input record's.
        assert_eq!(edit(&|b| b[at(1)] = 2), bad);
        // Tick 0 is only for events before the first input record.
        assert_eq!(edit(&|b| b[at(1)] = 0), bad);
        // The same event bytes in a v2 log.
        assert_eq!(edit(&|b| b[4] = 2), bad);
        // Events do not count toward consecutive ticks: 1, event, 2 is fine,
        // and an input gap is still a gap.
        assert_eq!(edit(&|b| b[at(2)] = 3), Err(LogError::Record { index: 2 }));
    }

    /// RFC 0008 §8: the norm events a world writes carry values, and
    /// obligation_missed allows aux 1 (the table was full).
    #[test]
    fn v3_norm_events_carry_their_values() {
        let id = WorldId([3; 32]);
        let mut log = InputLog::new(VERSION_3, id);
        log.push(&LogRecord::none(1));
        for (kind, aux) in [
            (EVENT_ACTION_REFUSED, 0),
            (EVENT_OBLIGATION_MISSED, 0),
            (EVENT_OBLIGATION_MISSED, 1),
            (EVENT_SANCTION_APPLIED, 0),
        ] {
            log.push_event(&ev(1, kind, aux, 2, [3, 0, 14])).unwrap();
        }
        let decoded = decode(log.bytes()).expect("valid v3 log");
        assert_eq!(decoded.records.len(), 1);
        assert_eq!(decoded.events.len(), 4);
        assert!(decoded.events.iter().all(|e| e.vector == [3, 0, 14]));
        for (kind, aux) in [
            (EVENT_OBLIGATION_MISSED, 2),
            (EVENT_ACTION_REFUSED, 1),
            (EVENT_SANCTION_APPLIED, 1),
            (EVENT_RULE_VIOLATION, 0),
        ] {
            let vector = if kind == EVENT_RULE_VIOLATION {
                [1, 0, 0]
            } else {
                [0; 3]
            };
            assert_eq!(
                log.push_event(&ev(1, kind, aux, 0, vector)),
                Err(EventError::Invalid),
                "{kind:#x} aux {aux}"
            );
        }
    }

    #[test]
    fn push_event_refuses_inputs_old_versions_and_a_full_log() {
        let id = WorldId([3; 32]);
        let mut v3 = InputLog::new(VERSION_3, id);
        assert_eq!(
            v3.push_event(&LogRecord::none(0)),
            Err(EventError::NotAnEvent)
        );
        assert_eq!(
            v3.push_event(&ev(0, EVENT_RULE_FAILURE, 0, 0, [0; 3])),
            Err(EventError::Invalid)
        );
        let mut v2 = InputLog::new(VERSION_2, id);
        assert_eq!(
            v2.push_event(&ev(0, EVENT_RULE_VIOLATION, 0, 0, [0; 3])),
            Err(EventError::NoEventLog)
        );
        assert_eq!(v2.record_count(), 0);

        v3.fill_for_test(MAX_RECORDS);
        assert_eq!(
            v3.push_event(&ev(0, EVENT_RULE_VIOLATION, 0, 0, [0; 3])),
            Err(EventError::Full)
        );
        assert_eq!(v3.dropped(), 1, "a refused event past the cap is dropped");
    }
}
