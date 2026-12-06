//! Integer shift and bitwise built-ins (RFC 0004 D3a).
//!
//! DOL has no bit operators: `>>` is function composition, `^` is power,
//! `&` / `||` are logical and `|` delimits lambdas and sum types. Shifts and
//! bitwise operations are therefore built-in functions, called like any
//! other function. Their names are reserved: a program cannot define a
//! function with one of these names.
//!
//! Every operand and result is a DOL integer (`i64` inside functions). The
//! 64-bit forms operate on all 64 bits. The `*32` forms operate on the low
//! 32 bits of each operand and return the 32-bit result **zero-extended**,
//! the canonical `u32` value in `[0, 2^32)`. `wrap32(x)` reduces any integer
//! to that form (so `wrap32(a + b)` is a wrapping `u32` add) and `sext32(x)`
//! reinterprets it as a signed 32-bit value.
//!
//! Shift and rotate counts are taken modulo the width (64 or 32), as in
//! WASM and Rust's `wrapping_shl`: `shl(1, 64) == 1`, `shl32(1, 33) == 2`.
//! A negative count is reduced the same way (`-1` is `63` or `31`).
//!
//! | built-in | result |
//! |---|---|
//! | `shl(a, n)` | `a << n` (64-bit) |
//! | `shr_u(a, n)` | logical right shift (zeros shifted in) |
//! | `shr_s(a, n)` | arithmetic right shift (sign bit shifted in) |
//! | `rotl(a, n)`, `rotr(a, n)` | 64-bit rotate |
//! | `bit_and(a, b)`, `bit_or(a, b)`, `bit_xor(a, b)` | bitwise and / or / xor |
//! | `bit_not(a)` | bitwise complement (all 64 bits) |
//! | `shl32(a, n)` | `u32` left shift |
//! | `shr_u32(a, n)` | `u32` logical right shift |
//! | `shr_s32(a, n)` | `i32` arithmetic right shift, as a `u32` bit pattern |
//! | `rotl32(a, n)`, `rotr32(a, n)` | `u32` rotate |
//! | `wrap32(a)` | low 32 bits, zero-extended (`a mod 2^32`) |
//! | `sext32(a)` | low 32 bits, sign-extended |

#[cfg(feature = "wasm-compile")]
use wasm_encoder::Instruction;

/// One integer bit built-in (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BitIntrinsic {
    Shl,
    ShrU,
    ShrS,
    Rotl,
    Rotr,
    And,
    Or,
    Xor,
    Not,
    Shl32,
    ShrU32,
    ShrS32,
    Rotl32,
    Rotr32,
    Wrap32,
    Sext32,
}

impl BitIntrinsic {
    /// Every built-in with its DOL name.
    pub(crate) const ALL: [(&'static str, BitIntrinsic); 16] = [
        ("shl", Self::Shl),
        ("shr_u", Self::ShrU),
        ("shr_s", Self::ShrS),
        ("rotl", Self::Rotl),
        ("rotr", Self::Rotr),
        ("bit_and", Self::And),
        ("bit_or", Self::Or),
        ("bit_xor", Self::Xor),
        ("bit_not", Self::Not),
        ("shl32", Self::Shl32),
        ("shr_u32", Self::ShrU32),
        ("shr_s32", Self::ShrS32),
        ("rotl32", Self::Rotl32),
        ("rotr32", Self::Rotr32),
        ("wrap32", Self::Wrap32),
        ("sext32", Self::Sext32),
    ];

    /// The built-in called `name`, if any.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
    }

    /// Number of (integer) arguments.
    pub(crate) fn arity(self) -> usize {
        match self {
            Self::Not | Self::Wrap32 | Self::Sext32 => 1,
            _ => 2,
        }
    }

    /// Whether the operation works on the low 32 bits of its operands.
    #[cfg(feature = "wasm-compile")]
    fn is_32(self) -> bool {
        matches!(
            self,
            Self::Shl32
                | Self::ShrU32
                | Self::ShrS32
                | Self::Rotl32
                | Self::Rotr32
                | Self::Wrap32
                | Self::Sext32
        )
    }

    /// Instructions emitted after each `i64` argument is pushed.
    #[cfg(feature = "wasm-compile")]
    pub(crate) fn arg_instructions(self) -> &'static [Instruction<'static>] {
        if self.is_32() {
            &[Instruction::I32WrapI64]
        } else {
            &[]
        }
    }

    /// Instructions emitted after all arguments: they leave one `i64`.
    #[cfg(feature = "wasm-compile")]
    pub(crate) fn op_instructions(self) -> Vec<Instruction<'static>> {
        use Instruction as I;
        let op32 = |op: I<'static>| vec![op, I::I64ExtendI32U];
        match self {
            Self::Shl => vec![I::I64Shl],
            Self::ShrU => vec![I::I64ShrU],
            Self::ShrS => vec![I::I64ShrS],
            Self::Rotl => vec![I::I64Rotl],
            Self::Rotr => vec![I::I64Rotr],
            Self::And => vec![I::I64And],
            Self::Or => vec![I::I64Or],
            Self::Xor => vec![I::I64Xor],
            Self::Not => vec![I::I64Const(-1), I::I64Xor],
            Self::Shl32 => op32(I::I32Shl),
            Self::ShrU32 => op32(I::I32ShrU),
            Self::ShrS32 => op32(I::I32ShrS),
            Self::Rotl32 => op32(I::I32Rotl),
            Self::Rotr32 => op32(I::I32Rotr),
            Self::Wrap32 => vec![I::I64ExtendI32U],
            Self::Sext32 => vec![I::I64ExtendI32S],
        }
    }

    /// Reference semantics on DOL integers (used by the interpreter).
    /// `a` holds exactly [`arity`](Self::arity) values.
    pub(crate) fn eval(self, a: &[i64]) -> i64 {
        use BitIntrinsic::*;
        let x = a[0];
        let n = a.get(1).copied().unwrap_or(0) as u32;
        let (x32, n32) = (x as u32, n);
        match self {
            Shl => x.wrapping_shl(n),
            ShrU => (x as u64).wrapping_shr(n) as i64,
            ShrS => x.wrapping_shr(n),
            Rotl => x.rotate_left(n % 64),
            Rotr => x.rotate_right(n % 64),
            And => x & a[1],
            Or => x | a[1],
            Xor => x ^ a[1],
            Not => !x,
            Shl32 => i64::from(x32.wrapping_shl(n32)),
            ShrU32 => i64::from(x32.wrapping_shr(n32)),
            ShrS32 => i64::from((x32 as i32).wrapping_shr(n32) as u32),
            Rotl32 => i64::from(x32.rotate_left(n32 % 32)),
            Rotr32 => i64::from(x32.rotate_right(n32 % 32)),
            Wrap32 => i64::from(x32),
            Sext32 => i64::from(x32 as i32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_round_trip() {
        for (name, op) in BitIntrinsic::ALL {
            assert_eq!(BitIntrinsic::from_name(name), Some(op));
        }
        assert_eq!(BitIntrinsic::from_name("shr"), None);
    }

    #[test]
    fn reference_semantics() {
        use BitIntrinsic::*;
        assert_eq!(Shl.eval(&[1, 64]), 1);
        assert_eq!(ShrU.eval(&[-1, 60]), 15);
        assert_eq!(ShrS.eval(&[-16, 2]), -4);
        assert_eq!(Rotr32.eval(&[1, 1]), 0x8000_0000);
        assert_eq!(Shl32.eval(&[0xFFFF_FFFF, 4]), 0xFFFF_FFF0);
        assert_eq!(ShrS32.eval(&[0x8000_0000, 31]), 0xFFFF_FFFF);
        assert_eq!(Wrap32.eval(&[-1]), 0xFFFF_FFFF);
        assert_eq!(Sext32.eval(&[0xFFFF_FFFF]), -1);
        assert_eq!(Not.eval(&[0]), -1);
    }
}
