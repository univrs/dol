//! Held-key state → the kernel's velocity command (Profile A input).
//!
//! `InputEvent.code` for key events is a USB HID usage ID on the Keyboard
//! page 0x07, the numbering the UI Events `KeyboardEvent.code` values map to
//! (`"KeyW"` → 0x1A). A browser host translates `code`, never `key`, so the
//! layout does not change the command.
//!
//! Movement is world-axis aligned, not camera-relative: the camera is
//! presentation state and must not reach authoritative input.

use world_kernel::Vec3;

use crate::sim::SPEED_RAW;

/// HID usage IDs (Keyboard page 0x07) the cube reads.
pub mod hid {
    /// `KeyA`.
    pub const A: u32 = 0x04;
    /// `KeyD`.
    pub const D: u32 = 0x07;
    /// `KeyS`.
    pub const S: u32 = 0x16;
    /// `KeyW`.
    pub const W: u32 = 0x1A;
    /// `ArrowRight`.
    pub const RIGHT: u32 = 0x4F;
    /// `ArrowLeft`.
    pub const LEFT: u32 = 0x50;
    /// `ArrowDown`.
    pub const DOWN: u32 = 0x51;
    /// `ArrowUp`.
    pub const UP: u32 = 0x52;
}

const KEYS: [u32; 8] = [
    hid::W,
    hid::A,
    hid::S,
    hid::D,
    hid::UP,
    hid::LEFT,
    hid::DOWN,
    hid::RIGHT,
];

/// Bitmask of held movement keys (bit i = `KEYS[i]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys(u8);

impl Keys {
    fn bit(code: u32) -> Option<u8> {
        KEYS.iter().position(|&k| k == code).map(|i| 1 << i)
    }

    /// `key_down`. Other codes are ignored.
    pub fn press(&mut self, code: u32) {
        if let Some(b) = Self::bit(code) {
            self.0 |= b;
        }
    }

    /// `key_up`. Other codes are ignored.
    pub fn release(&mut self, code: u32) {
        if let Some(b) = Self::bit(code) {
            self.0 &= !b;
        }
    }

    /// Focus lost: release everything.
    pub fn clear(&mut self) {
        self.0 = 0;
    }

    fn held(&self, a: u32, b: u32) -> i32 {
        let m = Self::bit(a).unwrap_or(0) | Self::bit(b).unwrap_or(0);
        i32::from(self.0 & m != 0)
    }

    /// Quantized velocity: ±[`SPEED_RAW`] per axis. D/→ = +x, A/← = −x,
    /// W/↑ = −z (forward), S/↓ = +z. y is always 0. Opposite keys cancel.
    pub fn velocity(&self) -> Vec3 {
        let x = self.held(hid::D, hid::RIGHT) - self.held(hid::A, hid::LEFT);
        let z = self.held(hid::S, hid::DOWN) - self.held(hid::W, hid::UP);
        Vec3::from_raw(x * SPEED_RAW, 0, z * SPEED_RAW)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_quantized_axes() {
        let mut k = Keys::default();
        assert_eq!(k.velocity(), Vec3::ZERO);
        k.press(hid::W);
        k.press(hid::D);
        assert_eq!(k.velocity(), Vec3::from_raw(SPEED_RAW, 0, -SPEED_RAW));
        k.press(hid::UP); // same axis twice: still one unit
        k.release(hid::W);
        assert_eq!(k.velocity(), Vec3::from_raw(SPEED_RAW, 0, -SPEED_RAW));
        k.press(hid::LEFT); // opposite keys cancel
        assert_eq!(k.velocity(), Vec3::from_raw(0, 0, -SPEED_RAW));
        k.press(0x29); // Escape: ignored
        k.clear();
        assert_eq!(k.velocity(), Vec3::ZERO);
    }
}
