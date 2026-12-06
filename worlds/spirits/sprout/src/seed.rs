//! The seed input (`world.dol` `sprout.seed`, `seed-script.mjs`).
//!
//! The 32 seed bytes arrive as [`PARTS`] key_down events whose code is
//! [`CODE_BASE`] + part (0x5EED0000.., outside the HID keyboard page). Part
//! `p` carries bytes `8p..8p+4` as the little-endian i32 `x` and bytes
//! `8p+4..8p+8` as the little-endian i32 `y`.

use crate::world_dol::seed as s;

/// Seed encoding version (`sprout.seed.format_version`).
pub const FORMAT_VERSION: u32 = s::FORMAT_VERSION;
/// Event kind that carries a seed part (`key_down`).
pub const EVENT_KIND: u16 = s::EVENT_KIND;
/// Code of part 0; part `p` is `CODE_BASE + p`.
pub const CODE_BASE: u32 = s::CODE_BASE;
/// Number of parts (8 bytes each).
pub const PARTS: usize = s::PARTS as usize;

const _: () = assert!(PARTS * 8 == 32 && CODE_BASE == 0x5EED_0000);

/// One seed-part event: `(kind, code, x, y)`.
pub type PartEvent = (u16, u32, i32, i32);

/// The [`PARTS`] events that carry `seed`, in part order.
pub fn events(seed: &[u8; 32]) -> [PartEvent; PARTS] {
    let word = |at: usize| i32::from_le_bytes([seed[at], seed[at + 1], seed[at + 2], seed[at + 3]]);
    let mut out = [(0, 0, 0, 0); PARTS];
    for (p, e) in out.iter_mut().enumerate() {
        *e = (
            EVENT_KIND,
            CODE_BASE + p as u32,
            word(8 * p),
            word(8 * p + 4),
        );
    }
    out
}

/// Collects seed parts from input events until all have arrived.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Collector {
    bytes: [u8; 32],
    mask: u8,
}

impl Collector {
    /// Takes one input event; anything that is not a seed part is ignored.
    /// A repeated part overwrites the earlier one.
    pub fn event(&mut self, kind: u16, code: u32, x: i32, y: i32) {
        if kind != EVENT_KIND || code < CODE_BASE || code - CODE_BASE >= PARTS as u32 {
            return;
        }
        let p = (code - CODE_BASE) as usize;
        self.bytes[8 * p..8 * p + 4].copy_from_slice(&x.to_le_bytes());
        self.bytes[8 * p + 4..8 * p + 8].copy_from_slice(&y.to_le_bytes());
        self.mask |= 1 << p;
    }

    /// The seed, once every part has arrived.
    pub fn seed(&self) -> Option<[u8; 32]> {
        (u32::from(self.mask) == (1 << PARTS) - 1).then_some(self.bytes)
    }
}

/// Parses 64 hex digits (an optional `0x` prefix is allowed).
pub fn from_hex(hex: &str) -> Option<[u8; 32]> {
    let h = hex.strip_prefix("0x").unwrap_or(hex).as_bytes();
    if h.len() != 64 {
        return None;
    }
    let nib = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = nib(h[2 * i])? << 4 | nib(h[2 * i + 1])?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_in_any_order() {
        let seed: [u8; 32] = core::array::from_fn(|i| (i * 37 + 200) as u8);
        let ev = events(&seed);
        assert_eq!(ev[0].1, 0x5EED_0000);
        assert_eq!(ev[3].1, 0x5EED_0003);
        let mut c = Collector::default();
        for &(k, code, x, y) in ev.iter().rev() {
            assert_eq!(c.seed(), None);
            c.event(1, 0x1A, 5, 5); // a real key: ignored
            c.event(k, code, x, y);
        }
        assert_eq!(c.seed(), Some(seed));
    }

    #[test]
    fn other_events_are_ignored() {
        let mut c = Collector::default();
        c.event(2, CODE_BASE, 1, 1); // key_up
        c.event(1, CODE_BASE + 4, 1, 1); // part 4 does not exist
        c.event(3, CODE_BASE + 1, 1, 1); // pointer
        assert_eq!(c, Collector::default());
    }

    #[test]
    fn hex() {
        let s = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        let b = from_hex(s).unwrap();
        assert_eq!(b[31], 0x1f);
        assert_eq!(from_hex(&format!("0x{s}")), Some(b));
        assert_eq!(from_hex(&s[1..]), None);
        assert_eq!(from_hex(&s.replace('0', "g")), None);
    }
}
