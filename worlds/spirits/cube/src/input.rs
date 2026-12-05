//! Held keys → the kernel's velocity command (Profile A input).
//!
//! Movement is world-axis aligned, not camera-relative: the cube's camera is
//! presentation state and must not reach authoritative input. (The orrery
//! Spirit shows the other option: a quantized heading carried in the
//! logged command.)

use spirit_runtime::input::hid;
use spirit_runtime::Keys;

use crate::sim::SPEED_RAW;

/// Quantized velocity (Q16.16 raw): ±[`SPEED_RAW`] per axis. D/→ = +x,
/// A/← = −x, W/↑ = −z (forward), S/↓ = +z. y is always 0. Opposite keys
/// cancel.
pub fn velocity(keys: &Keys) -> [i32; 3] {
    let x = keys.any(&[hid::D, hid::RIGHT]) - keys.any(&[hid::A, hid::LEFT]);
    let z = keys.any(&[hid::S, hid::DOWN]) - keys.any(&[hid::W, hid::UP]);
    [x * SPEED_RAW, 0, z * SPEED_RAW]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_quantized_axes() {
        let mut k = Keys::default();
        assert_eq!(velocity(&k), [0; 3]);
        k.press(hid::W);
        k.press(hid::D);
        assert_eq!(velocity(&k), [SPEED_RAW, 0, -SPEED_RAW]);
        k.press(hid::UP); // same axis twice: still one unit
        k.release(hid::W);
        assert_eq!(velocity(&k), [SPEED_RAW, 0, -SPEED_RAW]);
        k.press(hid::LEFT); // opposite keys cancel
        assert_eq!(velocity(&k), [0, 0, -SPEED_RAW]);
        k.press(0x29); // Escape: ignored
        k.clear();
        assert_eq!(velocity(&k), [0; 3]);
    }
}
