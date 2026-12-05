//! Q16.16 fixed-point arithmetic for Profile A (RFC 0.2.2 §4.2–4.3).
//!
//! `real = raw / 2^16`, stored in an `i32` (two's complement).
//!
//! Normative behavior (see `SPEC.md` §4):
//!
//! * **Rounding**: every operation that discards fractional bits rounds
//!   toward negative infinity (floor). This applies to multiplication,
//!   division, right shifts, and conversion to integer, for positive and
//!   negative values alike.
//! * **Overflow**: `checked_*` operations return `Err(ArithError::Overflow)`
//!   when the exact floored result does not fit in `i32`. Authoritative paths
//!   use these. `saturating_*` variants clamp to [`Fixed::MIN`] / [`Fixed::MAX`]
//!   and are only used where a system explicitly chooses saturation.
//! * **Division by zero**: always `Err(ArithError::DivisionByZero)`, including
//!   the saturating variant.
//! * **Shifts**: shift amounts `>= 32` are `Err(ArithError::InvalidShift)`.
//!   Left shift is checked for overflow; right shift is arithmetic (floor).

/// Number of fractional bits.
pub const FRAC_BITS: u32 = 16;

/// Arithmetic failure. Never silently enters authoritative state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ArithError {
    /// The exact (floored) result does not fit in the representation.
    Overflow,
    /// Division by zero.
    DivisionByZero,
    /// Shift amount outside `0..32`.
    InvalidShift,
}

/// A Q16.16 signed fixed-point number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed(i32);

/// Floor division on i64 (rounds toward negative infinity). `d != 0`.
fn floor_div(n: i64, d: i64) -> i64 {
    let q = n / d;
    if n % d != 0 && ((n < 0) != (d < 0)) {
        q - 1
    } else {
        q
    }
}

fn narrow(v: i64) -> Result<Fixed, ArithError> {
    i32::try_from(v)
        .map(Fixed)
        .map_err(|_| ArithError::Overflow)
}

fn saturate(v: i64) -> Fixed {
    Fixed(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
}

impl Fixed {
    /// 0.0
    pub const ZERO: Fixed = Fixed(0);
    /// 1.0
    pub const ONE: Fixed = Fixed(1 << FRAC_BITS);
    /// Smallest value, -32768.0.
    pub const MIN: Fixed = Fixed(i32::MIN);
    /// Largest value, 32767.99998474.
    pub const MAX: Fixed = Fixed(i32::MAX);

    /// Construct from the raw two's-complement bits.
    pub const fn from_raw(raw: i32) -> Fixed {
        Fixed(raw)
    }

    /// The raw two's-complement bits.
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// Exact conversion from an integer. Valid range is `-32768..=32767`.
    pub fn from_int(v: i32) -> Result<Fixed, ArithError> {
        narrow((v as i64) << FRAC_BITS)
    }

    /// `num / den` as Q16.16, floored.
    pub fn from_ratio(num: i32, den: i32) -> Result<Fixed, ArithError> {
        if den == 0 {
            return Err(ArithError::DivisionByZero);
        }
        narrow(floor_div((num as i64) << FRAC_BITS, den as i64))
    }

    /// Integer part, floored (e.g. `-0.5 -> -1`).
    pub const fn to_int_floor(self) -> i32 {
        self.0 >> FRAC_BITS
    }

    /// Checked addition.
    pub fn checked_add(self, rhs: Fixed) -> Result<Fixed, ArithError> {
        self.0
            .checked_add(rhs.0)
            .map(Fixed)
            .ok_or(ArithError::Overflow)
    }

    /// Checked subtraction.
    pub fn checked_sub(self, rhs: Fixed) -> Result<Fixed, ArithError> {
        self.0
            .checked_sub(rhs.0)
            .map(Fixed)
            .ok_or(ArithError::Overflow)
    }

    /// Checked negation (`MIN` overflows).
    pub fn checked_neg(self) -> Result<Fixed, ArithError> {
        self.0.checked_neg().map(Fixed).ok_or(ArithError::Overflow)
    }

    /// Checked multiplication, floored.
    pub fn checked_mul(self, rhs: Fixed) -> Result<Fixed, ArithError> {
        narrow((self.0 as i64 * rhs.0 as i64) >> FRAC_BITS)
    }

    /// Checked division, floored.
    pub fn checked_div(self, rhs: Fixed) -> Result<Fixed, ArithError> {
        if rhs.0 == 0 {
            return Err(ArithError::DivisionByZero);
        }
        narrow(floor_div((self.0 as i64) << FRAC_BITS, rhs.0 as i64))
    }

    /// Saturating addition.
    pub fn saturating_add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_add(rhs.0))
    }

    /// Saturating subtraction.
    pub fn saturating_sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_sub(rhs.0))
    }

    /// Saturating multiplication, floored before clamping.
    pub fn saturating_mul(self, rhs: Fixed) -> Fixed {
        saturate((self.0 as i64 * rhs.0 as i64) >> FRAC_BITS)
    }

    /// Saturating division, floored before clamping. Division by zero is
    /// still an error.
    pub fn saturating_div(self, rhs: Fixed) -> Result<Fixed, ArithError> {
        if rhs.0 == 0 {
            return Err(ArithError::DivisionByZero);
        }
        Ok(saturate(floor_div(
            (self.0 as i64) << FRAC_BITS,
            rhs.0 as i64,
        )))
    }

    /// Checked left shift of the raw value (multiply by `2^n`).
    pub fn checked_shl(self, n: u32) -> Result<Fixed, ArithError> {
        if n >= 32 {
            return Err(ArithError::InvalidShift);
        }
        narrow((self.0 as i64) << n)
    }

    /// Arithmetic right shift of the raw value (divide by `2^n`, floored).
    pub fn checked_shr(self, n: u32) -> Result<Fixed, ArithError> {
        if n >= 32 {
            return Err(ArithError::InvalidShift);
        }
        Ok(Fixed(self.0 >> n))
    }

    /// Clamp into `[lo, hi]`. Requires `lo <= hi`.
    pub fn clamp(self, lo: Fixed, hi: Fixed) -> Fixed {
        Fixed(self.0.clamp(lo.0, hi.0))
    }
}

/// A Q16.16 3-vector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Vec3 {
    /// X component.
    pub x: Fixed,
    /// Y component.
    pub y: Fixed,
    /// Z component.
    pub z: Fixed,
}

impl Vec3 {
    /// The zero vector.
    pub const ZERO: Vec3 = Vec3::from_raw(0, 0, 0);

    /// Construct from raw Q16.16 components.
    pub const fn from_raw(x: i32, y: i32, z: i32) -> Vec3 {
        Vec3 {
            x: Fixed(x),
            y: Fixed(y),
            z: Fixed(z),
        }
    }

    /// Component-wise checked addition.
    pub fn checked_add(self, rhs: Vec3) -> Result<Vec3, ArithError> {
        Ok(Vec3 {
            x: self.x.checked_add(rhs.x)?,
            y: self.y.checked_add(rhs.y)?,
            z: self.z.checked_add(rhs.z)?,
        })
    }

    /// Component-wise clamp into `[-limit, limit]`. Requires `limit >= 0`.
    pub fn clamp_abs(self, limit: Fixed) -> Vec3 {
        let lo = Fixed(-limit.0);
        Vec3 {
            x: self.x.clamp(lo, limit),
            y: self.y.clamp(lo, limit),
            z: self.z.clamp(lo, limit),
        }
    }

    /// True if every component lies in `[-limit, limit]`.
    pub fn within(self, limit: Fixed) -> bool {
        [self.x, self.y, self.z]
            .iter()
            .all(|c| c.0 >= -limit.0 && c.0 <= limit.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ArithError::*;

    const fn r(raw: i32) -> Fixed {
        Fixed::from_raw(raw)
    }

    #[test]
    fn conversions() {
        assert_eq!(Fixed::from_int(1), Ok(r(65536)));
        assert_eq!(Fixed::from_int(-1), Ok(r(-65536)));
        assert_eq!(Fixed::from_int(32767), Ok(r(0x7FFF_0000)));
        assert_eq!(Fixed::from_int(-32768), Ok(Fixed::MIN));
        assert_eq!(Fixed::from_int(32768), Err(Overflow));
        assert_eq!(Fixed::from_int(-32769), Err(Overflow));
        assert_eq!(Fixed::from_ratio(1, 3), Ok(r(21845)));
        assert_eq!(Fixed::from_ratio(-1, 3), Ok(r(-21846)));
        assert_eq!(Fixed::from_ratio(1, 0), Err(DivisionByZero));
        assert_eq!(r(-32768).to_int_floor(), -1); // -0.5 -> -1
        assert_eq!(r(32768).to_int_floor(), 0); // 0.5 -> 0
        assert_eq!(r(-65536).to_int_floor(), -1);
        assert_eq!(r(-65537).to_int_floor(), -2);
        assert_eq!(Fixed::MIN.to_int_floor(), -32768);
        assert_eq!(Fixed::MAX.to_int_floor(), 32767);
    }

    #[test]
    fn add_sub_neg() {
        assert_eq!(r(1).checked_add(r(-2)), Ok(r(-1)));
        assert_eq!(Fixed::MAX.checked_add(r(1)), Err(Overflow));
        assert_eq!(Fixed::MIN.checked_sub(r(1)), Err(Overflow));
        assert_eq!(Fixed::MAX.saturating_add(r(1)), Fixed::MAX);
        assert_eq!(Fixed::MIN.saturating_sub(r(1)), Fixed::MIN);
        assert_eq!(Fixed::MIN.checked_neg(), Err(Overflow));
        assert_eq!(Fixed::MAX.checked_neg(), Ok(r(-i32::MAX)));
    }

    #[test]
    fn mul_floor_golden() {
        // 1.5 * -2.25 = -3.375 exactly
        assert_eq!(r(98304).checked_mul(r(-147456)), Ok(r(-221184)));
        // smallest positive * smallest positive = 2^-32 -> floor 0
        assert_eq!(r(1).checked_mul(r(1)), Ok(r(0)));
        // smallest positive * smallest negative = -2^-32 -> floor -1 raw
        assert_eq!(r(1).checked_mul(r(-1)), Ok(r(-1)));
        assert_eq!(r(-1).checked_mul(r(-1)), Ok(r(0)));
        assert_eq!(Fixed::MAX.checked_mul(Fixed::ONE), Ok(Fixed::MAX));
        assert_eq!(Fixed::MIN.checked_mul(Fixed::ONE), Ok(Fixed::MIN));
        assert_eq!(Fixed::MIN.checked_mul(r(-65536)), Err(Overflow));
        assert_eq!(Fixed::MAX.checked_mul(Fixed::MAX), Err(Overflow));
        assert_eq!(Fixed::MIN.saturating_mul(r(-65536)), Fixed::MAX);
        assert_eq!(Fixed::MAX.saturating_mul(r(-131072)), Fixed::MIN);
    }

    #[test]
    fn div_floor_golden() {
        let one = Fixed::ONE;
        let three = r(196608);
        assert_eq!(one.checked_div(three), Ok(r(21845)));
        assert_eq!(r(-65536).checked_div(three), Ok(r(-21846)));
        assert_eq!(one.checked_div(r(-196608)), Ok(r(-21846)));
        assert_eq!(r(-65536).checked_div(r(-196608)), Ok(r(21845)));
        assert_eq!(r(7).checked_div(r(2 << 16)), Ok(r(3)));
        assert_eq!(r(-7).checked_div(r(2 << 16)), Ok(r(-4)));
        assert_eq!(one.checked_div(Fixed::ZERO), Err(DivisionByZero));
        assert_eq!(one.saturating_div(Fixed::ZERO), Err(DivisionByZero));
        assert_eq!(Fixed::MIN.checked_div(r(-65536)), Err(Overflow));
        assert_eq!(Fixed::MIN.saturating_div(r(-65536)), Ok(Fixed::MAX));
        assert_eq!(Fixed::MAX.checked_div(r(1)), Err(Overflow));
        assert_eq!(Fixed::MAX.saturating_div(r(-1)), Ok(Fixed::MIN));
    }

    #[test]
    fn shifts() {
        assert_eq!(r(-1).checked_shr(1), Ok(r(-1)));
        assert_eq!(r(-3).checked_shr(1), Ok(r(-2)));
        assert_eq!(r(3).checked_shr(1), Ok(r(1)));
        assert_eq!(Fixed::MIN.checked_shr(31), Ok(r(-1)));
        assert_eq!(r(1).checked_shr(32), Err(InvalidShift));
        assert_eq!(r(1).checked_shl(30), Ok(r(1 << 30)));
        assert_eq!(r(1).checked_shl(31), Err(Overflow));
        assert_eq!(r(-1).checked_shl(31), Ok(Fixed::MIN));
        assert_eq!(r(0x4000_0000).checked_shl(1), Err(Overflow));
        assert_eq!(r(1).checked_shl(32), Err(InvalidShift));
    }

    #[test]
    fn vec3_helpers() {
        let v = Vec3::from_raw(10, -10, 0);
        assert_eq!(v.clamp_abs(r(5)), Vec3::from_raw(5, -5, 0));
        assert!(v.within(r(10)));
        assert!(!v.within(r(9)));
        assert_eq!(
            Vec3::from_raw(i32::MAX, 0, 0).checked_add(Vec3::from_raw(1, 0, 0)),
            Err(Overflow)
        );
    }
}
