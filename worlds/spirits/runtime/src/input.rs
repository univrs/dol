//! `host_input_poll` decoding, the HID key map, and the held-key set.
//!
//! Key events carry a USB HID usage ID on the Keyboard page 0x07, the
//! numbering `KeyboardEvent.code` maps to (`"KeyW"` → 0x1A). A browser host
//! translates `code`, never `key`, so the keyboard layout does not change
//! any command. Pointer buttons use DOM `MouseEvent.button` numbering.

/// `InputEvent.kind` values (TOML `InputEvent`).
pub mod kind {
    /// Key pressed (`code` = HID usage).
    pub const KEY_DOWN: u16 = 1;
    /// Key released.
    pub const KEY_UP: u16 = 2;
    /// Pointer moved (`x`, `y` absolute surface pixels).
    pub const POINTER_MOVE: u16 = 3;
    /// Pointer button pressed (`code` = DOM button).
    pub const BUTTON_DOWN: u16 = 4;
    /// Pointer button released.
    pub const BUTTON_UP: u16 = 5;
    /// Wheel (`y` in 1/1000 lines; positive = away from the user / zoom out).
    pub const WHEEL: u16 = 6;
    /// Focus (`x` = 1 gained, 0 lost).
    pub const FOCUS: u16 = 7;
}

/// HID usage IDs (Keyboard page 0x07) used by the Spirits.
pub mod hid {
    /// `KeyA`.
    pub const A: u32 = 0x04;
    /// `KeyD`.
    pub const D: u32 = 0x07;
    /// `KeyF`.
    pub const F: u32 = 0x09;
    /// `KeyG`.
    pub const G: u32 = 0x0A;
    /// `KeyS`.
    pub const S: u32 = 0x16;
    /// `KeyW`.
    pub const W: u32 = 0x1A;
    /// `Space`.
    pub const SPACE: u32 = 0x2C;
    /// `ArrowRight`.
    pub const RIGHT: u32 = 0x4F;
    /// `ArrowLeft`.
    pub const LEFT: u32 = 0x50;
    /// `ArrowDown`.
    pub const DOWN: u32 = 0x51;
    /// `ArrowUp`.
    pub const UP: u32 = 0x52;
    /// `ShiftLeft`.
    pub const LEFT_SHIFT: u32 = 0xE1;
    /// `ShiftRight`.
    pub const RIGHT_SHIFT: u32 = 0xE5;
}

/// DOM `MouseEvent.button` numbers.
pub mod button {
    /// Primary (left).
    pub const PRIMARY: u32 = 0;
    /// Auxiliary (middle).
    pub const MIDDLE: u32 = 1;
    /// Secondary (right).
    pub const SECONDARY: u32 = 2;
}

/// One decoded `InputEvent` (sequence and timestamp are not used).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// [`kind`] value.
    pub kind: u16,
    /// Modifier bits: 1 Shift, 2 Ctrl, 4 Alt, 8 Meta.
    pub modifiers: u16,
    /// HID usage (keys) or DOM button (buttons).
    pub code: u32,
    /// x (pixels; focus: 1 gained, 0 lost).
    pub x: i32,
    /// y (pixels; wheel: 1/1000 line).
    pub y: i32,
}

/// Held keys: one bit per HID usage 0..=255.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys([u64; 4]);

impl Keys {
    /// `key_down`. Codes above 255 are ignored.
    pub fn press(&mut self, code: u32) {
        if code < 256 {
            self.0[(code / 64) as usize] |= 1 << (code % 64);
        }
    }

    /// `key_up`.
    pub fn release(&mut self, code: u32) {
        if code < 256 {
            self.0[(code / 64) as usize] &= !(1 << (code % 64));
        }
    }

    /// Focus lost: release everything.
    pub fn clear(&mut self) {
        self.0 = [0; 4];
    }

    /// Is `code` held?
    pub fn held(&self, code: u32) -> bool {
        code < 256 && self.0[(code / 64) as usize] & (1 << (code % 64)) != 0
    }

    /// `1` if any of `codes` is held, else `0`.
    pub fn any(&self, codes: &[u32]) -> i32 {
        i32::from(codes.iter().any(|&c| self.held(c)))
    }
}

/// Decode the events of an InputSnapshot written by `host_input_poll` into
/// `buf` (8-aligned words): header 16 bytes (`count` in word 1), then
/// 32-byte events.
pub fn events(buf: &[u64]) -> impl Iterator<Item = Event> + '_ {
    let count = buf.get(1).map_or(0, |w| (w & 0xFFFF_FFFF) as usize);
    let n = count.min(buf.len().saturating_sub(2) / 4);
    (0..n).map(move |i| {
        let w = &buf[2 + 4 * i..6 + 4 * i];
        Event {
            kind: (w[0] & 0xFFFF) as u16,
            modifiers: ((w[0] >> 16) & 0xFFFF) as u16,
            code: (w[0] >> 32) as u32,
            x: w[3] as u32 as i32,
            y: (w[3] >> 32) as u32 as i32,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_events() {
        let mut k = Keys::default();
        k.press(hid::W);
        k.press(hid::RIGHT_SHIFT);
        k.press(999);
        assert!(k.held(hid::W) && k.held(0xE5) && !k.held(hid::A));
        assert_eq!(k.any(&[hid::A, hid::W]), 1);
        k.release(hid::W);
        assert_eq!(k.any(&[hid::A, hid::W]), 0);
        k.clear();
        assert_eq!(k, Keys::default());
        let buf = [
            0,
            1,
            6 | (1 << 16) | (7u64 << 32),
            0,
            0,
            5 | (u64::from(-3i32 as u32) << 32),
        ];
        let e: Vec<_> = events(&buf).collect();
        assert_eq!(
            e,
            vec![Event {
                kind: 6,
                modifiers: 1,
                code: 7,
                x: 5,
                y: -3
            }]
        );
    }
}
