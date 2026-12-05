//! Spatial Profile A (RFC 0003 §4.3, §12; open decision O2): sector
//! positions, fixed-point quaternions, transforms, the hierarchy component,
//! and authoritative movement. Integer only; the normative text is
//! `SPEC.md` §10.
//!
//! * [`WorldPosA`]: `i64` sector per axis (1024 m edge) plus a Q16.16 local
//!   offset normalized into `[-512 m, 512 m)`. Exactly `+512 m` carries to
//!   the next sector at `-512 m`.
//! * [`QuatA`] (O2): four `i32` components xyzw in **Q2.30**
//!   (`real = raw / 2^30`). Products are exact in `i128`; every operation
//!   that drops bits rounds **half up** (add half, then arithmetic shift,
//!   i.e. ties toward +∞).
//! * [`TransformA`]: position, rotation, uniform Q16.16 scale (> 0).
//! * [`sin_cos`]: a 39-step integer CORDIC on binary angles
//!   (2^32 units per turn). [`QuatA::from_yaw`] takes 2^16 units per turn.
//!
//! Rotation of a position delta is exact in `i128` up to the documented
//! rounding, for every delta whose components are below 2^95 raw (far more
//! than the full `i64` sector range).

use crate::fixed::{ArithError, Fixed};
use crate::ids::EntityId;

/// log2 of the sector edge in Q16.16 raw units (1024 m · 2^16 = 2^26).
pub const SECTOR_SHIFT: u32 = 26;
/// Sector edge, Q16.16 raw (1024 m).
pub const SECTOR_EDGE_RAW: i128 = 1 << SECTOR_SHIFT;
/// Half a sector, Q16.16 raw (512 m). Local coordinates lie in
/// `[-HALF_SECTOR_RAW, HALF_SECTOR_RAW)`.
pub const HALF_SECTOR_RAW: i32 = 1 << (SECTOR_SHIFT - 1);
/// Quaternion fractional bits (Q2.30).
pub const QUAT_FRAC_BITS: u32 = 30;
/// 1.0 in Q2.30.
pub const QUAT_ONE: i32 = 1 << QUAT_FRAC_BITS;
/// Squared norm of a unit quaternion in raw units (2^60).
pub const QUAT_NORM_SQ_ONE: i128 = 1 << (2 * QUAT_FRAC_BITS);
/// World-law tolerance on `|q|² − 2^60` for stored rotations (2^50, a
/// relative error of about 1e-3). CORDIC yaw quaternions and normalized
/// products are within a few units of 2^60.
pub const QUAT_NORM_TOLERANCE: i128 = 1 << 50;
/// Binary-angle units per turn of [`QuatA::from_yaw`] input angles.
pub const YAW_UNITS_PER_TURN: u32 = 1 << 16;
/// `1/√2` in Q16.16, `round(2^16/√2)`: diagonal movement factor.
pub const INV_SQRT2_Q16: i64 = 46341;
/// Root parent sentinel in wire records (`parent_index`).
pub const ROOT_INDEX: u32 = u32::MAX;
/// Hard ceiling on the manifest's `max_hierarchy_depth`.
pub const MAX_HIERARCHY_DEPTH_LIMIT: u32 = 32;

/// `floor(n / d)` for `d > 0`.
fn floor_div(n: i128, d: i128) -> i128 {
    let q = n / d;
    if n % d != 0 && n < 0 {
        q - 1
    } else {
        q
    }
}

/// Round half up (ties toward +∞) of `v / 2^k`, `k ≥ 1`: `(v + 2^(k−1)) >> k`.
fn round_shift(v: i128, k: u32) -> Result<i128, ArithError> {
    v.checked_add(1i128 << (k - 1))
        .map(|s| s >> k)
        .ok_or(ArithError::Overflow)
}

/// Round half up of `n / d` for `d > 0`: `floor((2n + d) / 2d)`.
fn div_round(n: i128, d: i128) -> Result<i128, ArithError> {
    let two_n = n.checked_mul(2).ok_or(ArithError::Overflow)?;
    let num = two_n.checked_add(d).ok_or(ArithError::Overflow)?;
    let den = d.checked_mul(2).ok_or(ArithError::Overflow)?;
    Ok(floor_div(num, den))
}

fn narrow(v: i128) -> Result<i32, ArithError> {
    i32::try_from(v).map_err(|_| ArithError::Overflow)
}

/// Exact floor square root of a `u128` (bitwise, digit by digit, 64
/// iterations). Normative algorithm (`SPEC.md` §10.4).
pub fn isqrt_u128(n: u128) -> u128 {
    let mut rem = n;
    let mut root: u128 = 0;
    let mut bit: u128 = 1 << 126;
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if rem >= root + bit {
            rem -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

/// CORDIC arctangent table: `round(atan(2^-i) / 2π · 2^40)` for
/// i = 0..=38, in fine angle units (2^40 per turn), computed with 80-digit
/// decimal arithmetic, round half even (generator: `SPEC.md` §10.5).
pub const CORDIC_ATAN: [i64; 39] = [
    137438953472,
    81134951838,
    42869480287,
    21761217566,
    10922836750,
    5466743129,
    2734038620,
    1367102738,
    683561799,
    341782203,
    170891265,
    85445653,
    42722829,
    21361415,
    10680707,
    5340354,
    2670177,
    1335088,
    667544,
    333772,
    166886,
    83443,
    41722,
    20861,
    10430,
    5215,
    2608,
    1304,
    652,
    326,
    163,
    81,
    41,
    20,
    10,
    5,
    3,
    1,
    1,
];
/// CORDIC gain compensation `K = Π 1/√(1 + 2^-2i)` (limit) at 2^40:
/// `round(K · 2^40)`.
pub const CORDIC_K_Q40: i64 = 667_681_663_043;

/// Deterministic integer `(sin, cos)` of a binary angle (`2^32` units per
/// turn), both Q2.30. Normative algorithm (`SPEC.md` §10.5):
///
/// 1. `q = angle >> 30` (quadrant), `r = (angle & (2^30 − 1)) << 8`
///    (`[0°, 90°)` in fine units, 2^40 per turn).
/// 2. CORDIC rotation mode with `x = K·2^40`, `y = 0`, `z = r` (`i64`), for
///    `i = 0..=38`: if `z ≥ 0` { `x' = x − (y >> i)`, `y' = y + (x >> i)`,
///    `z −= ATAN[i]` } else { `x' = x + (y >> i)`, `y' = y − (x >> i)`,
///    `z += ATAN[i]` } (`>>` arithmetic, i.e. floor).
/// 3. `c = round_half_up(x / 2^10)`, `s = round_half_up(y / 2^10)`.
/// 4. Quadrant: 0 → `(s, c)`, 1 → `(c, −s)`, 2 → `(−s, −c)`, 3 → `(−c, s)`
///    as `(sin, cos)`.
pub fn sin_cos(angle: u32) -> (i32, i32) {
    let quadrant = angle >> 30;
    let r = i64::from(angle & ((1 << 30) - 1)) << 8;
    let (mut x, mut y, mut z) = (CORDIC_K_Q40, 0i64, r);
    for (i, a) in CORDIC_ATAN.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if z >= 0 {
            x -= dx;
            y += dy;
            z -= a;
        } else {
            x += dx;
            y -= dy;
            z += a;
        }
    }
    // |x|, |y| < 2^41: the rounding shift cannot overflow and the result
    // fits i32 (≤ 2^30 + a few units).
    let c = ((x + (1 << 9)) >> 10) as i32;
    let s = ((y + (1 << 9)) >> 10) as i32;
    match quadrant {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Authoritative world position (RFC 0003 §12.2).
///
/// The represented point is `sector · 1024 m + local`, per axis, where
/// `local` is Q16.16. A normalized position has every `local` in
/// `[-512 m, 512 m)` (raw `[-2^25, 2^25)`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WorldPosA {
    /// Sector coordinate per axis.
    pub sector: [i64; 3],
    /// Q16.16 local offset from the sector centre, per axis.
    pub local: [i32; 3],
}

/// Normalize one axis from its exact total raw value `t = sector·2^26 +
/// local`: `sector = floor((t + 2^25) / 2^26)`, `local = t − sector·2^26`.
fn normalize_axis(t: i128) -> Result<(i64, i32), ArithError> {
    let shifted = t
        .checked_add(i128::from(HALF_SECTOR_RAW))
        .ok_or(ArithError::Overflow)?;
    let sector = shifted >> SECTOR_SHIFT;
    let local = t - (sector << SECTOR_SHIFT);
    Ok((
        i64::try_from(sector).map_err(|_| ArithError::Overflow)?,
        local as i32,
    ))
}

impl WorldPosA {
    /// The origin: sector 0, local 0.
    pub const ORIGIN: WorldPosA = WorldPosA {
        sector: [0; 3],
        local: [0; 3],
    };

    /// Build and normalize from any sector and any `i32` local offset
    /// (carry and borrow as needed). Overflow of an `i64` sector fails.
    pub fn new(sector: [i64; 3], local: [i32; 3]) -> Result<WorldPosA, ArithError> {
        WorldPosA::from_total_raw(WorldPosA { sector, local }.total_raw())
    }

    /// From whole metres (`i64` per axis), normalized.
    pub fn from_metres(m: [i64; 3]) -> Result<WorldPosA, ArithError> {
        WorldPosA::from_total_raw([
            i128::from(m[0]) << 16,
            i128::from(m[1]) << 16,
            i128::from(m[2]) << 16,
        ])
    }

    /// Exact total per axis in Q16.16 raw units: `sector·2^26 + local`.
    pub fn total_raw(self) -> [i128; 3] {
        let t = |a: usize| (i128::from(self.sector[a]) << SECTOR_SHIFT) + i128::from(self.local[a]);
        [t(0), t(1), t(2)]
    }

    /// Normalize exact totals into a [`WorldPosA`] (deterministic carry and
    /// borrow; `+512 m` exactly carries to the next sector at `−512 m`).
    /// A sector outside `i64` is `Overflow`.
    pub fn from_total_raw(t: [i128; 3]) -> Result<WorldPosA, ArithError> {
        let (sx, lx) = normalize_axis(t[0])?;
        let (sy, ly) = normalize_axis(t[1])?;
        let (sz, lz) = normalize_axis(t[2])?;
        Ok(WorldPosA {
            sector: [sx, sy, sz],
            local: [lx, ly, lz],
        })
    }

    /// True if every local axis lies in `[-512 m, 512 m)`.
    pub fn is_normalized(self) -> bool {
        self.local
            .iter()
            .all(|&l| (-HALF_SECTOR_RAW..HALF_SECTOR_RAW).contains(&l))
    }

    /// `self + delta` (delta in exact Q16.16 raw units), normalized.
    pub fn checked_add_raw(self, delta: [i128; 3]) -> Result<WorldPosA, ArithError> {
        let t = self.total_raw();
        let add = |a: usize| t[a].checked_add(delta[a]).ok_or(ArithError::Overflow);
        WorldPosA::from_total_raw([add(0)?, add(1)?, add(2)?])
    }

    /// Exact difference `self − other` in Q16.16 raw units. Integer sector
    /// delta first (RFC 0003 §12.2); never overflows (`|result| < 2^91`).
    pub fn delta_raw(self, other: WorldPosA) -> [i128; 3] {
        let d = |a: usize| {
            ((i128::from(self.sector[a]) - i128::from(other.sector[a])) << SECTOR_SHIFT)
                + (i128::from(self.local[a]) - i128::from(other.local[a]))
        };
        [d(0), d(1), d(2)]
    }
}

/// Authoritative rotation (O2): unit quaternion, components xyzw, each an
/// `i32` in Q2.30 (`real = raw / 2^30`, range `[-2, 2)`).
///
/// `q` and `−q` are both valid encodings of the same rotation; no sign
/// canonicalization is applied. Composition `a.checked_mul(b)` applies `b`
/// first, then `a` (Hamilton product, RFC 0003 §12.1 glTF order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuatA {
    /// x (Q2.30).
    pub x: i32,
    /// y (Q2.30).
    pub y: i32,
    /// z (Q2.30).
    pub z: i32,
    /// w (Q2.30).
    pub w: i32,
}

impl Default for QuatA {
    fn default() -> Self {
        QuatA::IDENTITY
    }
}

impl QuatA {
    /// The identity rotation `(0, 0, 0, 1)`.
    pub const IDENTITY: QuatA = QuatA {
        x: 0,
        y: 0,
        z: 0,
        w: QUAT_ONE,
    };

    /// From raw Q2.30 components `[x, y, z, w]`.
    pub const fn from_raw(c: [i32; 4]) -> QuatA {
        QuatA {
            x: c[0],
            y: c[1],
            z: c[2],
            w: c[3],
        }
    }

    /// Raw components `[x, y, z, w]`.
    pub const fn raw(self) -> [i32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// Rotation about +Y by `angle · 2π / 2^16` (right-handed:
    /// positive angles turn +Z toward +X; heading 0 faces −Z, 16384 faces
    /// −X). Equal to [`from_turn`](Self::from_turn)`(angle << 16)`, i.e.
    /// `(0, sin(θ/2), 0, cos(θ/2))` with [`sin_cos`] on the binary
    /// half-angle `angle << 15`. Not renormalized.
    pub fn from_yaw(angle: u16) -> QuatA {
        QuatA::from_turn(u32::from(angle) << 16)
    }

    /// Rotation about +Y by a full-resolution binary angle (2^32 units per
    /// turn): `(0, s, 0, c)` with `(s, c) = sin_cos(phase >> 1)` (the
    /// half-angle, 2^32 units per turn). Used by spin. Not renormalized.
    pub fn from_turn(phase: u32) -> QuatA {
        let (s, c) = sin_cos(phase >> 1);
        QuatA {
            x: 0,
            y: s,
            z: 0,
            w: c,
        }
    }

    /// Hamilton product `self · rhs` (apply `rhs`, then `self`). Each
    /// component is the exact `i128` sum of four `i64` products, rounded
    /// half up at 2^30, then narrowed (overflow fails). Not renormalized.
    pub fn checked_mul(self, rhs: QuatA) -> Result<QuatA, ArithError> {
        let (ax, ay, az, aw) = (
            i128::from(self.x),
            i128::from(self.y),
            i128::from(self.z),
            i128::from(self.w),
        );
        let (bx, by, bz, bw) = (
            i128::from(rhs.x),
            i128::from(rhs.y),
            i128::from(rhs.z),
            i128::from(rhs.w),
        );
        let k = QUAT_FRAC_BITS;
        Ok(QuatA {
            x: narrow(round_shift(aw * bx + ax * bw + ay * bz - az * by, k)?)?,
            y: narrow(round_shift(aw * by - ax * bz + ay * bw + az * bx, k)?)?,
            z: narrow(round_shift(aw * bz + ax * by - ay * bx + az * bw, k)?)?,
            w: narrow(round_shift(aw * bw - ax * bx - ay * by - az * bz, k)?)?,
        })
    }

    /// Conjugate `(−x, −y, −z, w)` (the inverse of a unit quaternion).
    /// Negating `i32::MIN` overflows.
    pub fn checked_conjugate(self) -> Result<QuatA, ArithError> {
        let n = |v: i32| v.checked_neg().ok_or(ArithError::Overflow);
        Ok(QuatA {
            x: n(self.x)?,
            y: n(self.y)?,
            z: n(self.z)?,
            w: self.w,
        })
    }

    /// Exact squared norm in raw units (`2^60` for a unit quaternion).
    pub fn norm_sq(self) -> i128 {
        self.raw()
            .iter()
            .map(|&c| i128::from(c) * i128::from(c))
            .sum()
    }

    /// World law: `| |q|² − 2^60 | ≤ QUAT_NORM_TOLERANCE`.
    pub fn is_unit(self) -> bool {
        (self.norm_sq() - QUAT_NORM_SQ_ONE).abs() <= QUAT_NORM_TOLERANCE
    }

    /// Deterministic renormalization (`SPEC.md` §10.4):
    /// `N = Σc²` (exact, `1 ≤ N ≤ 2^64`), `b = bit_length(N)`,
    /// `k = (126 − b) & !1` (even), `s = isqrt(N · 2^k)` ([`isqrt_u128`]),
    /// `c' = round_half_up(c · 2^(30 + k/2) / s)`. The zero quaternion is
    /// `DivisionByZero`.
    pub fn normalize(self) -> Result<QuatA, ArithError> {
        let n = self.norm_sq();
        if n == 0 {
            return Err(ArithError::DivisionByZero);
        }
        let bits = 128 - (n as u128).leading_zeros();
        let k = (126 - bits) & !1;
        // N · 2^k < 2^126 fits u128; s < 2^63; c · 2^(30 + k/2) < 2^125.
        let s = isqrt_u128((n as u128) << k) as i128;
        let shift = QUAT_FRAC_BITS + k / 2;
        let c =
            |v: i32| -> Result<i32, ArithError> { narrow(div_round(i128::from(v) << shift, s)?) };
        Ok(QuatA {
            x: c(self.x)?,
            y: c(self.y)?,
            z: c(self.z)?,
            w: c(self.w)?,
        })
    }

    /// Rotation matrix in Q2.30, row-major `m[row][col]`, column vectors
    /// (`v' = M·v`). Each entry is the exact Q4.60 expression rounded half
    /// up to Q2.30:
    ///
    /// ```text
    /// [1−2(yy+zz)   2(xy−zw)    2(xz+yw)]
    /// [2(xy+zw)    1−2(xx+zz)   2(yz−xw)]
    /// [2(xz−yw)     2(yz+xw)   1−2(xx+yy)]
    /// ```
    pub fn matrix(self) -> Result<[[i32; 3]; 3], ArithError> {
        let (x, y, z, w) = (
            i128::from(self.x),
            i128::from(self.y),
            i128::from(self.z),
            i128::from(self.w),
        );
        let one = QUAT_NORM_SQ_ONE;
        let e = |v: i128| -> Result<i32, ArithError> { narrow(round_shift(v, QUAT_FRAC_BITS)?) };
        Ok([
            [
                e(one - 2 * (y * y + z * z))?,
                e(2 * (x * y - z * w))?,
                e(2 * (x * z + y * w))?,
            ],
            [
                e(2 * (x * y + z * w))?,
                e(one - 2 * (x * x + z * z))?,
                e(2 * (y * z - x * w))?,
            ],
            [
                e(2 * (x * z - y * w))?,
                e(2 * (y * z + x * w))?,
                e(one - 2 * (x * x + y * y))?,
            ],
        ])
    }

    /// Rotate an exact Q16.16 raw delta: `v'_r = round_half_up(Σ_c m[r][c] ·
    /// v_c / 2^30)` with [`matrix`](Self::matrix), all in checked `i128`.
    /// Exact for `|v_c| < 2^95`; larger deltas fail with `Overflow`.
    pub fn rotate(self, v: [i128; 3]) -> Result<[i128; 3], ArithError> {
        let m = self.matrix()?;
        let row = |r: usize| -> Result<i128, ArithError> {
            let mut acc: i128 = 0;
            for (c, vc) in v.iter().enumerate() {
                let p = i128::from(m[r][c])
                    .checked_mul(*vc)
                    .ok_or(ArithError::Overflow)?;
                acc = acc.checked_add(p).ok_or(ArithError::Overflow)?;
            }
            round_shift(acc, QUAT_FRAC_BITS)
        };
        Ok([row(0)?, row(1)?, row(2)?])
    }
}

/// Authoritative transform (RFC 0003 §12.3): translation, rotation, uniform
/// scale, composed T·R·S. Scale is Q16.16 and must be positive (negative
/// and zero scale are rejected by the world law `scale_positive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TransformA {
    /// Position. For a child, an offset in the parent's frame (sector
    /// part included, so offsets of any size are exact).
    pub pos: WorldPosA,
    /// Rotation (O2 encoding).
    pub rot: QuatA,
    /// Uniform scale, Q16.16, > 0.
    pub scale: Fixed,
}

impl Default for TransformA {
    fn default() -> Self {
        TransformA::IDENTITY
    }
}

impl TransformA {
    /// Origin, identity rotation, scale 1.
    pub const IDENTITY: TransformA = TransformA {
        pos: WorldPosA::ORIGIN,
        rot: QuatA::IDENTITY,
        scale: Fixed::ONE,
    };

    /// At `pos`, identity rotation, scale 1.
    pub fn at(pos: WorldPosA) -> TransformA {
        TransformA {
            pos,
            ..TransformA::IDENTITY
        }
    }

    /// Parent-child composition `parent ∘ local` (`SPEC.md` §10.6):
    ///
    /// ```text
    /// d     = local.pos.total_raw()                       exact i128
    /// d'    = round_half_up(d · parent.scale / 2^16)      per axis
    /// pos   = normalize(parent.pos.total_raw() + parent.rot.rotate(d'))
    /// rot   = normalize(parent.rot · local.rot)
    /// scale = round_half_up(parent.scale · local.scale / 2^16)
    /// ```
    pub fn compose(&self, local: &TransformA) -> Result<TransformA, ArithError> {
        let d = local.pos.total_raw();
        let ps = i128::from(self.scale.raw());
        let mut scaled = [0i128; 3];
        for (o, v) in scaled.iter_mut().zip(d) {
            *o = round_shift(v.checked_mul(ps).ok_or(ArithError::Overflow)?, 16)?;
        }
        let r = self.rot.rotate(scaled)?;
        let pos = self.pos.checked_add_raw(r)?;
        let rot = self.rot.checked_mul(local.rot)?.normalize()?;
        let scale = Fixed::from_raw(narrow(round_shift(
            ps * i128::from(local.scale.raw()),
            16,
        )?)?);
        Ok(TransformA { pos, rot, scale })
    }
}

/// Movement intent bits of [`move_delta`] (`Command::Move`).
pub mod intent {
    /// Forward (−Z at heading 0).
    pub const FORWARD: u8 = 1;
    /// Back (+Z at heading 0).
    pub const BACK: u8 = 2;
    /// Left (−X at heading 0).
    pub const LEFT: u8 = 4;
    /// Right (+X at heading 0).
    pub const RIGHT: u8 = 8;
    /// Every defined bit; the others are reserved and must be zero.
    pub const ALL: u8 = FORWARD | BACK | LEFT | RIGHT;
}

/// Authoritative displacement of one `Move` (`SPEC.md` §10.7): in the
/// heading frame, `x = (right − left)·s`, `z = (back − forward)·s`, `y = 0`,
/// with `s = speed`, or `round_half_up(speed · 46341 / 2^16)` (1/√2) when
/// both axes are non-zero; then rotated by [`QuatA::from_yaw`]`(heading)`.
/// Opposite bits cancel. Returns exact Q16.16 raw deltas.
pub fn move_delta(heading: u16, bits: u8, speed: Fixed) -> Result<[i128; 3], ArithError> {
    let has = |b: u8| i128::from(bits & b != 0);
    let ix = has(intent::RIGHT) - has(intent::LEFT);
    let iz = has(intent::BACK) - has(intent::FORWARD);
    if ix == 0 && iz == 0 {
        return Ok([0; 3]);
    }
    let mut s = i128::from(speed.raw());
    if ix != 0 && iz != 0 {
        s = round_shift(s * i128::from(INV_SQRT2_Q16), 16)?;
    }
    QuatA::from_yaw(heading).rotate([ix * s, 0, iz * s])
}

/// The spatial component of a live entity: hierarchy link, local and
/// global transform, a kind tag, and a yaw spin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spatial {
    /// Application tag (Spirit-defined; e.g. the orrery's star = 1). Hashed.
    pub kind: u32,
    /// Transform relative to the parent (or the world for a root).
    pub local: TransformA,
    /// Spin phase in binary angle units (2^32 per turn).
    pub spin_phase: u32,
    /// Spin per tick (binary angle units). When non-zero, `core.sim.spin`
    /// adds it to `spin_phase` (wrapping) and sets
    /// `local.rot = QuatA::from_turn(spin_phase)` every tick.
    pub spin_rate: i32,
    pub(crate) parent: Option<EntityId>,
    pub(crate) global: TransformA,
}

impl Spatial {
    /// A root component with `local` as its transform.
    pub fn new(kind: u32, local: TransformA) -> Spatial {
        Spatial {
            kind,
            local,
            spin_phase: 0,
            spin_rate: 0,
            parent: None,
            global: local,
        }
    }

    /// Parent, `None` for a root.
    pub fn parent(&self) -> Option<EntityId> {
        self.parent
    }

    /// Global transform computed by the last HierarchyPropagation (for
    /// committed state: of the committed tick).
    pub fn global(&self) -> &TransformA {
        &self.global
    }
}

/// Spatial failures (all fail the tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialError {
    /// The world's manifest does not enable spatial components.
    Disabled,
    /// The entity has no spatial component.
    NotSpatial(EntityId),
    /// The edit would make `child` its own ancestor.
    Cycle {
        /// Child being re-parented.
        child: EntityId,
        /// Requested parent.
        parent: EntityId,
    },
    /// The chain above this entity exceeds `max_hierarchy_depth`.
    TooDeep(EntityId),
    /// Despawn of an entity that still has spatial children.
    HasChildren(EntityId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isqrt_exact() {
        for n in [
            0u128,
            1,
            2,
            3,
            4,
            15,
            16,
            17,
            1 << 64,
            (1 << 96) - 1,
            u128::MAX,
        ] {
            let r = isqrt_u128(n);
            assert!(r * r <= n);
            assert!((r + 1).checked_mul(r + 1).is_none_or(|sq| sq > n));
        }
    }

    #[test]
    fn normalize_ties_and_borrows() {
        let h = HALF_SECTOR_RAW;
        let p = WorldPosA::new([0; 3], [h, -h, h - 1]).unwrap();
        assert_eq!(p.sector, [1, 0, 0]);
        assert_eq!(p.local, [-h, -h, h - 1]);
        let p = WorldPosA::new([5, -5, 0], [-h - 1, 3 * h, i32::MIN]).unwrap();
        assert_eq!(p.sector, [4, -3, -32]);
        assert_eq!(p.local, [h - 1, -h, 0]);
        assert!(WorldPosA::new([i64::MAX, 0, 0], [h, 0, 0]).is_err());
        assert!(WorldPosA::new([i64::MIN, 0, 0], [-h, 0, 0]).is_ok());
        assert!(WorldPosA::new([i64::MIN, 0, 0], [-h - 1, 0, 0]).is_err());
    }

    #[test]
    fn quarter_turns_are_exact_enough() {
        assert_eq!(sin_cos(0), (0, QUAT_ONE));
        let (s, c) = sin_cos(1 << 30);
        assert_eq!((s, c), (QUAT_ONE, 0));
        let q = QuatA::from_yaw(0);
        assert_eq!(q, QuatA::IDENTITY);
        assert!(QuatA::from_yaw(12345).is_unit());
        let id = QuatA::IDENTITY;
        assert_eq!(id.checked_mul(id).unwrap(), id);
        assert_eq!(id.normalize().unwrap(), id);
        assert_eq!(id.rotate([1, -2, 3]).unwrap(), [1, -2, 3]);
        assert_eq!(
            QuatA::from_raw([0; 4]).normalize(),
            Err(ArithError::DivisionByZero)
        );
    }
}
