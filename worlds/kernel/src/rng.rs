//! Deterministic PRNG: SplitMix64 (Steele, Lea, Flood 2014).
//!
//! State is a single `u64`, included verbatim in snapshots and the state hash.
//!
//! ```text
//! next():
//!   state = state + 0x9E3779B97F4A7C15            (wrapping)
//!   z = state
//!   z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9      (wrapping)
//!   z = (z ^ (z >> 27)) * 0x94D049BB133111EB      (wrapping)
//!   return z ^ (z >> 31)
//! ```

/// SplitMix64 generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Create from a seed (the seed is the initial state).
    pub const fn from_state(state: u64) -> Rng {
        Rng { state }
    }

    /// Current state (serialized into snapshots).
    pub const fn state(&self) -> u64 {
        self.state
    }

    /// Next 64-bit output.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_reference_vectors_seed_zero() {
        let mut r = Rng::from_state(0);
        assert_eq!(r.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(r.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(r.next_u64(), 0x06C4_5D18_8009_454F);
        assert_eq!(r.state(), 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(3));
    }
}
