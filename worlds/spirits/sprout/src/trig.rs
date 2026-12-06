//! Integer sine and cosine of binary angles (2^32 per turn), Q16.16.
//!
//! The quarter-wave table is built at compile time from an integer Taylor
//! series, so no float ever runs, in the guest or in the build.

/// Entries per quarter turn.
const QUARTER: usize = 1024;

/// `round(sin(k/4096 turn) * 65536)` for k in 0..=1024.
pub static SIN_Q16: [i32; QUARTER + 1] = table();

const fn table() -> [i32; QUARTER + 1] {
    // 2*pi in Q32: 6.283185307179586 * 2^32.
    const TWO_PI_Q32: i128 = 26_986_075_409;
    let mut t = [0i32; QUARTER + 1];
    let mut k = 0;
    while k <= QUARTER {
        let x = TWO_PI_Q32 * k as i128 / (4 * QUARTER as i128);
        let x2 = (x * x) >> 32;
        let mut term = x;
        let mut sum = x;
        let mut n: i128 = 1;
        while n < 12 {
            term = -((term * x2) >> 32) / ((2 * n) * (2 * n + 1));
            sum += term;
            n += 1;
        }
        t[k] = ((sum + (1 << 15)) >> 16) as i32;
        k += 1;
    }
    t
}

/// `sin(a)` in Q16.16 for a binary angle `a` (2^32 per turn).
pub fn sin(a: u32) -> i32 {
    let idx = (a >> 20) as usize; // 4096 steps per turn
    let i = idx & (QUARTER - 1);
    match idx >> 10 {
        0 => SIN_Q16[i],
        1 => SIN_Q16[QUARTER - i],
        2 => -SIN_Q16[i],
        _ => -SIN_Q16[QUARTER - i],
    }
}

/// `cos(a)` in Q16.16.
pub fn cos(a: u32) -> i32 {
    sin(a.wrapping_add(1 << 30))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_endpoints_and_accuracy() {
        assert_eq!(SIN_Q16[0], 0);
        assert_eq!(SIN_Q16[QUARTER], 65536);
        assert_eq!(SIN_Q16[QUARTER / 2], 46341); // sin 45 deg = 0.70711
        assert!(SIN_Q16.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(sin(0), 0);
        assert_eq!(cos(0), 65536);
        assert_eq!(sin(1 << 30), 65536);
        assert_eq!(sin(1 << 31), 0);
        assert_eq!(sin(3 << 30), -65536);
        assert_eq!(cos(1 << 31), -65536);
        // 1/12 turn: table step 341 of 4096 is 29.97 degrees, sin 0.49956.
        assert_eq!(sin(u32::MAX / 12 + 1), 32739);
    }
}
