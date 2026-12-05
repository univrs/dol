//! RFC 0003 P5 spatial conformance (`SPEC.md` §10): WorldPosA
//! normalization (ties, carries, borrows), the O2 quaternion arithmetic,
//! CORDIC sin/cos, hierarchy propagation, cycle rejection, the jitter test,
//! snapshot 1.1, and a 10,000-tick spatial replay hash.
//!
//! Golden files live in `worlds/conformance/spatial/` (see its README).
//! Text vectors are one case per line, decimal integers, so an independent
//! implementation can diff them directly. `WORLD_KERNEL_BLESS=1 cargo test
//! --test spatial_conformance` rewrites them.

mod common;

use std::fmt::Write as _;
use std::path::PathBuf;

use common::{assert_golden, HOST, ONE, PLAYER_A, PLAYER_B};
use sha2::{Digest, Sha256};
use world_kernel::manifest::{PROFILE_A_ID, PROFILE_A_VERSION};
use world_kernel::render::{sector_relative, spatial_item, KindStyle, SpatialView};
use world_kernel::spatial::{
    intent, isqrt_u128, move_delta, sin_cos, HALF_SECTOR_RAW, QUAT_ONE, SECTOR_EDGE_RAW,
};
use world_kernel::systems::{command_system, spatial_systems};
use world_kernel::*;

// ---------------------------------------------------------------------------
// Fixtures.

/// The spatial fixture manifest (`SPEC.md` §10.12).
fn manifest() -> WorldManifest {
    WorldManifest {
        name: "conformance.spatial".to_string(),
        profile_id: PROFILE_A_ID,
        profile_version: PROFILE_A_VERSION,
        tick_rate_hz: 60,
        max_catchup_steps: 4,
        budgets: Budgets {
            initial_wasm_pages: 16,
            persistent_arena_bytes: 65536,
            simulation_arena_bytes: 65536,
            frame_arena_bytes: 65536,
            max_entities: 64,
            max_components: 256,
            max_staged_effects: 8,
            max_render_items: 128,
            max_lights: 4,
            max_uploads_per_frame: 4,
            max_fuel_per_tick: 4096,
        },
        bounds: Fixed::from_raw(256 * ONE),
        gravity: Vec3::ZERO,
        rng_seed: 0x5EED_0000_0000_0005,
        spatial: Some(SpatialConfig {
            max_hierarchy_depth: 8,
        }),
    }
}

fn systems() -> Vec<System> {
    let mut s = vec![command_system()];
    s.extend(spatial_systems());
    s
}

fn world() -> World {
    let m = manifest();
    let inst = InstanceId::derive(&m.world_id(), &HOST, 0);
    World::initialize(m, inst, systems()).expect("valid spatial fixture")
}

fn rec(tick: u64, player: [u8; 32], sequence: u32, command: Command) -> InputRecord {
    InputRecord {
        tick,
        player,
        sequence,
        command,
    }
}

fn id(index: u32, generation: u32) -> EntityId {
    EntityId { index, generation }
}

fn tick(w: &mut World, inputs: Vec<InputRecord>) -> Result<TickReport, TickError> {
    w.execute_tick(inputs, &mut Outbox::default())
}

fn pos(sector: [i64; 3], local_m: [i32; 3]) -> WorldPosA {
    WorldPosA::new(sector, local_m.map(|m| m * ONE)).unwrap()
}

fn tf(pos: WorldPosA, rot: QuatA, scale_raw: i32) -> TransformA {
    TransformA {
        pos,
        rot,
        scale: Fixed::from_raw(scale_raw),
    }
}

fn spawn(parent: Option<EntityId>, local: TransformA, kind: u32, spin: i32) -> Command {
    Command::SpawnSpatial {
        parent,
        local,
        kind,
        spin_rate: spin,
    }
}

/// 3·10^8 m along +X: sector 292968, local 768 m − 1024 m = −256 m.
fn far_offset() -> WorldPosA {
    WorldPosA::from_metres([300_000_000, 0, 0]).unwrap()
}

/// The normative 10,000-tick spatial script (`SPEC.md` §10.12).
fn script(t: u64) -> Vec<InputRecord> {
    let mut v = Vec::new();
    let avatar = id(3, 0);
    match t {
        1 => {
            // 0: sun, a spinning root.
            v.push(rec(
                1,
                PLAYER_A,
                0,
                spawn(None, TransformA::IDENTITY, 1, 1 << 22),
            ));
            // 1: planet 3·10^8 m out, scale 2, own spin.
            v.push(rec(
                1,
                PLAYER_A,
                1,
                spawn(
                    Some(id(0, 0)),
                    tf(far_offset(), QuatA::IDENTITY, 2 * ONE),
                    2,
                    -(1 << 24),
                ),
            ));
            // 2: moon 5 km from the planet (10 km after the planet's scale).
            v.push(rec(
                1,
                PLAYER_A,
                2,
                spawn(
                    Some(id(1, 0)),
                    tf(pos([0; 3], [5000, 10, -7]), QuatA::from_yaw(9000), ONE / 2),
                    3,
                    0,
                ),
            ));
            // 3: avatar far from the origin.
            v.push(rec(
                1,
                PLAYER_B,
                0,
                spawn(
                    None,
                    TransformA::at(pos([1 << 40, 7, -(1 << 40)], [511, 0, -512])),
                    5,
                    0,
                ),
            ));
        }
        2500 => v.push(rec(
            t,
            PLAYER_A,
            0,
            Command::SetParent {
                child: avatar,
                parent: Some(id(2, 0)),
            },
        )),
        5000 => v.push(rec(
            t,
            PLAYER_A,
            0,
            Command::SetParent {
                child: avatar,
                parent: None,
            },
        )),
        7000 => v.push(rec(t, PLAYER_A, 0, Command::Despawn(id(2, 0)))),
        7001 => v.push(rec(
            t,
            PLAYER_A,
            0,
            spawn(
                Some(id(1, 0)),
                TransformA::at(pos([0; 3], [-300, 0, 0])),
                3,
                77,
            ),
        )),
        _ => {}
    }
    if t > 1 {
        let bits = [
            intent::FORWARD,
            intent::FORWARD | intent::RIGHT,
            intent::LEFT,
            0,
            intent::BACK | intent::LEFT,
            intent::FORWARD | intent::BACK,
        ][(t / 97 % 6) as usize];
        v.push(rec(
            t,
            PLAYER_B,
            1,
            Command::Move {
                entity: avatar,
                heading: (t.wrapping_mul(977) & 0xFFFF) as u16,
                intent: bits,
                speed: Fixed::from_raw(3 * ONE / 2),
            },
        ));
    }
    v
}

fn run_to(w: &mut World, to: u64) {
    while w.tick() < to {
        let t = w.tick() + 1;
        tick(w, script(t)).unwrap_or_else(|e| panic!("tick {t}: {e:?}"));
    }
}

fn conformance(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../conformance")
        .join(rel)
}

/// Compare `text` with the golden text file (bless with
/// `WORLD_KERNEL_BLESS=1`).
fn assert_golden_text(rel: &str, text: &str) {
    let path = conformance(rel);
    if std::env::var_os("WORLD_KERNEL_BLESS").is_some() {
        std::fs::write(&path, text).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden {}:\n{text}", path.display()));
    if want != text {
        for (i, (a, b)) in want.lines().zip(text.lines()).enumerate() {
            assert_eq!(a, b, "{rel} line {}", i + 1);
        }
        panic!("{rel}: line count differs");
    }
}

fn q_str(q: QuatA) -> String {
    let r = q.raw();
    format!("{} {} {} {}", r[0], r[1], r[2], r[3])
}

fn p_str(p: WorldPosA) -> String {
    format!(
        "{} {} {} {} {} {}",
        p.sector[0], p.sector[1], p.sector[2], p.local[0], p.local[1], p.local[2]
    )
}

fn t_str(t: &TransformA) -> String {
    format!("{} {} {}", p_str(t.pos), q_str(t.rot), t.scale.raw())
}

fn q_f64(q: QuatA) -> [f64; 4] {
    q.raw().map(|c| c as f64 / QUAT_ONE as f64)
}

// ---------------------------------------------------------------------------
// §10.2 normalization.

#[test]
fn sp01_normalization_ties_carries_borrows() {
    let h = HALF_SECTOR_RAW;
    let e = SECTOR_EDGE_RAW as i64;
    let cases: Vec<([i64; 3], [i32; 3])> = vec![
        ([0; 3], [0; 3]),
        ([0; 3], [h, -h, h - 1]), // tie carries, −512 m stays, 511.99998 m stays
        ([0; 3], [h + 1, -h - 1, 2 * h]), // carry, borrow, exactly one sector
        ([0; 3], [i32::MAX, i32::MIN, -1]), // ±32768 m: across 32 sectors
        ([7, -7, 0], [3 * h, -3 * h, 3 * h - 1]),
        ([1 << 40, -(1 << 40), 1 << 40], [h, -h - 1, h]),
        ([i64::MAX, i64::MIN, 0], [h - 1, -h, 0]),
        ([i64::MAX - 1, i64::MIN + 1, 0], [h, -h - 1, 0]),
        ([-1, 1, 1000], [-1, 1, -(i32::MAX)]),
    ];
    let mut text = String::new();
    for (sector, local) in cases {
        let p = WorldPosA::new(sector, local).unwrap();
        assert!(p.is_normalized());
        // The represented point never changes.
        assert_eq!(p.total_raw(), WorldPosA { sector, local }.total_raw());
        writeln!(
            text,
            "new {} {} {} {} {} {} -> {}",
            sector[0],
            sector[1],
            sector[2],
            local[0],
            local[1],
            local[2],
            p_str(p)
        )
        .unwrap();
    }
    // Ties per axis: exactly +512 m carries to −512 m of the next sector;
    // exactly −512 m stays.
    let tie = WorldPosA::new([4; 3], [h, h, h]).unwrap();
    assert_eq!((tie.sector, tie.local), ([5; 3], [-h; 3]));
    let low = WorldPosA::new([4; 3], [-h; 3]).unwrap();
    assert_eq!((low.sector, low.local), ([4; 3], [-h; 3]));
    // Walking across many sectors in 0.75 m steps is exact.
    let mut p = WorldPosA::ORIGIN;
    let step = 3 * ONE as i128 / 4;
    for _ in 0..100_000 {
        p = p.checked_add_raw([step, -step, step / 3]).unwrap();
    }
    assert_eq!(
        p.total_raw(),
        [100_000 * step, -100_000 * step, 100_000 * (step / 3)]
    );
    writeln!(text, "walk 100000x[0.75,-0.75,0.25] -> {}", p_str(p)).unwrap();
    // Integer sector deltas.
    let a = WorldPosA::new([1 << 40, 0, -3], [5, -h, 0]).unwrap();
    let b = WorldPosA::new([(1 << 40) - 2, 0, 2], [-5, h - 1, 0]).unwrap();
    let d = a.delta_raw(b);
    assert_eq!(
        d,
        [2 * e as i128 + 10, -(2 * h as i128 - 1), -5 * e as i128]
    );
    writeln!(text, "delta {} {} {}", d[0], d[1], d[2]).unwrap();
    // Checked overflow.
    assert_eq!(
        WorldPosA::new([i64::MAX, 0, 0], [h, 0, 0]),
        Err(ArithError::Overflow)
    );
    assert_eq!(
        WorldPosA::new([i64::MIN, 0, 0], [-h - 1, 0, 0]),
        Err(ArithError::Overflow)
    );
    assert_golden_text("spatial/normalize.txt", &text);
}

// ---------------------------------------------------------------------------
// §10.3–10.4 quaternions.

fn quat_inputs() -> Vec<QuatA> {
    let mut v = vec![
        QuatA::IDENTITY,
        QuatA::from_yaw(1),
        QuatA::from_yaw(16384),
        QuatA::from_yaw(32768),
        QuatA::from_yaw(54321),
        // Arbitrary-axis rotation (normalized from a non-unit input).
        QuatA::from_raw([300_000_000, -500_000_000, 700_000_000, 400_000_000])
            .normalize()
            .unwrap(),
        QuatA::from_raw([-QUAT_ONE / 2, QUAT_ONE / 2, QUAT_ONE / 2, QUAT_ONE / 2]),
    ];
    v.push(v[5].checked_mul(v[4]).unwrap().normalize().unwrap());
    v
}

#[test]
fn sp02_quaternion_multiply_normalize_rotate() {
    let qs = quat_inputs();
    let mut text = String::new();
    for (i, a) in qs.iter().enumerate() {
        assert!(a.is_unit(), "input {i}");
        writeln!(text, "q{i} {}", q_str(*a)).unwrap();
    }
    // Multiply: Hamilton product, rounding half up, against f64.
    for (i, a) in qs.iter().enumerate() {
        for (j, b) in qs.iter().enumerate() {
            let m = a.checked_mul(*b).unwrap();
            let (fa, fb) = (q_f64(*a), q_f64(*b));
            let want = [
                fa[3] * fb[0] + fa[0] * fb[3] + fa[1] * fb[2] - fa[2] * fb[1],
                fa[3] * fb[1] - fa[0] * fb[2] + fa[1] * fb[3] + fa[2] * fb[0],
                fa[3] * fb[2] + fa[0] * fb[1] - fa[1] * fb[0] + fa[2] * fb[3],
                fa[3] * fb[3] - fa[0] * fb[0] - fa[1] * fb[1] - fa[2] * fb[2],
            ];
            for (k, w) in want.iter().enumerate() {
                let got = m.raw()[k] as f64 / QUAT_ONE as f64;
                assert!((got - w).abs() <= 1.0 / QUAT_ONE as f64, "mul {i}·{j}");
            }
            writeln!(text, "mul q{i} q{j} {}", q_str(m)).unwrap();
        }
    }
    // Composition order: a·b applies b first.
    let (a, b) = (qs[2], qs[5]);
    let v = [1000i128 * ONE as i128, -20 * ONE as i128, 3 * ONE as i128];
    let two_step = a.rotate(b.rotate(v).unwrap()).unwrap();
    let composed = a.checked_mul(b).unwrap().rotate(v).unwrap();
    for k in 0..3 {
        assert!((two_step[k] - composed[k]).abs() <= 4, "order");
    }
    // Normalize: deterministic, idempotent on its own output, error ≤ 2^-30.
    let raw = [
        [1, 0, 0, 0],
        [3, 4, 0, 0],
        [QUAT_ONE, QUAT_ONE, QUAT_ONE, QUAT_ONE],
        [i32::MAX, i32::MIN, i32::MAX, i32::MIN],
        [-7, 11, -13, 17],
        [QUAT_ONE + 12345, -54321, 999, -1],
    ];
    for r in raw {
        let n = QuatA::from_raw(r).normalize().unwrap();
        assert!(n.is_unit());
        assert!((n.norm_sq() - (1i128 << 60)).abs() < 1i128 << 33, "{r:?}");
        let len = r.iter().map(|&c| (c as f64).powi(2)).sum::<f64>().sqrt();
        for k in 0..4 {
            let want = r[k] as f64 / len * QUAT_ONE as f64;
            assert!((n.raw()[k] as f64 - want).abs() <= 1.0, "{r:?}");
        }
        writeln!(
            text,
            "normalize {} {} {} {} -> {}",
            r[0],
            r[1],
            r[2],
            r[3],
            q_str(n)
        )
        .unwrap();
    }
    assert_eq!(
        QuatA::from_raw([0; 4]).normalize(),
        Err(ArithError::DivisionByZero)
    );
    // Conjugate is the inverse.
    for q in &qs {
        let c = q.checked_conjugate().unwrap();
        let p = q.checked_mul(c).unwrap().normalize().unwrap();
        assert!((p.raw()[3] - QUAT_ONE).abs() <= 2 && p.raw()[..3].iter().all(|v| v.abs() <= 2));
    }
    assert_eq!(
        QuatA::from_raw([i32::MIN, 0, 0, 0]).checked_conjugate(),
        Err(ArithError::Overflow)
    );
    // Rotate: the matrix, and deltas up to 10^9 m and the full sector range.
    let deltas: [[i128; 3]; 5] = [
        [ONE as i128, 0, 0],
        [0, 0, -(ONE as i128)],
        [1_000_000_000 * ONE as i128, 3, -(999_999_999 * ONE as i128)],
        [
            (i64::MAX as i128) << 26,
            (i64::MIN as i128) << 26,
            12345 << 26,
        ],
        [-1, 1, 0],
    ];
    for (i, q) in qs.iter().enumerate() {
        let m = q.matrix().unwrap();
        writeln!(
            text,
            "matrix q{i} {}",
            m.iter()
                .flatten()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        )
        .unwrap();
        for (j, d) in deltas.iter().enumerate() {
            let r = q.rotate(*d).unwrap();
            // f64 reference within the documented bound:
            // |err| ≤ |d|·4·2^-30 + 1 raw.
            let f = q_f64(*q);
            let rm = [
                [
                    1.0 - 2.0 * (f[1] * f[1] + f[2] * f[2]),
                    2.0 * (f[0] * f[1] - f[2] * f[3]),
                    2.0 * (f[0] * f[2] + f[1] * f[3]),
                ],
                [
                    2.0 * (f[0] * f[1] + f[2] * f[3]),
                    1.0 - 2.0 * (f[0] * f[0] + f[2] * f[2]),
                    2.0 * (f[1] * f[2] - f[0] * f[3]),
                ],
                [
                    2.0 * (f[0] * f[2] - f[1] * f[3]),
                    2.0 * (f[1] * f[2] + f[0] * f[3]),
                    1.0 - 2.0 * (f[0] * f[0] + f[1] * f[1]),
                ],
            ];
            let mag = d.iter().map(|v| (*v as f64).abs()).fold(0.0, f64::max);
            for k in 0..3 {
                let want: f64 = (0..3).map(|c| rm[k][c] * d[c] as f64).sum();
                let bound = mag * 4.0 / QUAT_ONE as f64 + 1.0 + want.abs() * 1e-15;
                assert!(
                    (r[k] as f64 - want).abs() <= bound,
                    "rotate q{i} d{j} axis {k}: {} vs {want}",
                    r[k]
                );
            }
            writeln!(text, "rotate q{i} d{j} {} {} {}", r[0], r[1], r[2]).unwrap();
        }
    }
    // Large offsets: 10^9 m rotated by a quarter yaw lands within 2 m.
    let r = QuatA::from_yaw(16384)
        .rotate([0, 0, -1_000_000_000 * ONE as i128])
        .unwrap();
    assert!((r[0] + 1_000_000_000 * ONE as i128).abs() < 2 * ONE as i128);
    // Beyond 2^95 raw the rotation fails instead of wrapping.
    assert_eq!(
        QuatA::IDENTITY.rotate([i128::MAX / 2, 0, 0]),
        Err(ArithError::Overflow)
    );
    assert_golden_text("spatial/quaternion.txt", &text);
}

// ---------------------------------------------------------------------------
// §10.5 sin/cos and yaw.

#[test]
fn sp03_cordic_sin_cos_and_yaw_table() {
    let mut text = String::new();
    let mut worst = 0f64;
    let mut angles: Vec<u32> = vec![
        0,
        1,
        2,
        1 << 15,
        1 << 29,
        (1 << 30) - 1,
        1 << 30,
        (1 << 30) + 1,
        1 << 31,
        3 << 30,
        u32::MAX,
        0x1234_5678,
        0x9ABC_DEF0,
    ];
    angles.extend((0..64).map(|k| k * 0x0400_0000 + 0x0012_3457 * k));
    for &a in &angles {
        let (s, c) = sin_cos(a);
        let th = a as f64 / 4294967296.0 * std::f64::consts::TAU;
        let es = (s as f64 - th.sin() * QUAT_ONE as f64).abs();
        let ec = (c as f64 - th.cos() * QUAT_ONE as f64).abs();
        worst = worst.max(es).max(ec);
        writeln!(text, "sincos {a} {s} {c}").unwrap();
    }
    // Cardinal angles are exact.
    assert_eq!(sin_cos(0), (0, QUAT_ONE));
    assert_eq!(sin_cos(1 << 30), (QUAT_ONE, 0));
    assert_eq!(sin_cos(1 << 31), (0, -QUAT_ONE));
    assert_eq!(sin_cos(3 << 30), (-QUAT_ONE, 0));
    // Every yaw quaternion: unit within tolerance, within 2 units of f64,
    // and the whole table hashes to a golden (Track B cross-check).
    let mut h = Sha256::new();
    for a in 0..=u16::MAX {
        let q = QuatA::from_yaw(a);
        assert!(q.is_unit());
        assert!((q.norm_sq() - (1i128 << 60)).abs() < 1i128 << 34);
        let th = a as f64 / 65536.0 * std::f64::consts::PI; // half angle
        let ey = (q.y as f64 - th.sin() * QUAT_ONE as f64).abs();
        let ew = (q.w as f64 - th.cos() * QUAT_ONE as f64).abs();
        worst = worst.max(ey).max(ew);
        for c in q.raw() {
            h.update(c.to_le_bytes());
        }
    }
    assert!(worst <= 2.0, "CORDIC error {worst} units of 2^-30");
    writeln!(text, "max_abs_error_units {worst:.3}").unwrap();
    assert_golden_text("spatial/sincos.txt", &text);
    let digest: [u8; 32] = h.finalize().into();
    assert_golden("spatial/yaw_table_sha256.hex", &digest);
}

#[test]
fn sp04_isqrt_and_move_delta() {
    for n in [0u128, 1, 3, 4, 99, 1 << 64, (1 << 96) + 12345, u128::MAX] {
        let r = isqrt_u128(n);
        assert!(r * r <= n && (r + 1).checked_mul(r + 1).is_none_or(|s| s > n));
    }
    let s = Fixed::from_raw(ONE);
    // Heading 0: forward is −Z, right is +X.
    assert_eq!(
        move_delta(0, intent::FORWARD, s).unwrap(),
        [0, 0, -(ONE as i128)]
    );
    assert_eq!(
        move_delta(0, intent::RIGHT, s).unwrap(),
        [ONE as i128, 0, 0]
    );
    // Opposite bits cancel; diagonal is scaled by 1/√2.
    assert_eq!(
        move_delta(0, intent::FORWARD | intent::BACK, s).unwrap(),
        [0; 3]
    );
    assert_eq!(
        move_delta(0, intent::FORWARD | intent::LEFT, s).unwrap(),
        [-46341, 0, -46341]
    );
    // Heading 16384 (a quarter turn) faces −X.
    let d = move_delta(16384, intent::FORWARD, s).unwrap();
    assert!((d[0] + ONE as i128).abs() <= 1 && d[1] == 0 && d[2].abs() <= 1);
}

// ---------------------------------------------------------------------------
// §10.6 hierarchy propagation.

#[test]
fn sp05_hierarchy_propagation() {
    let mut w = world();
    let root_pos = pos([1 << 40, -3, 1 << 41], [100, 0, -200]);
    let inputs = vec![
        rec(
            1,
            PLAYER_A,
            0,
            spawn(
                None,
                tf(root_pos, QuatA::from_yaw(12000), 3 * ONE / 2),
                1,
                0,
            ),
        ),
        rec(
            1,
            PLAYER_A,
            1,
            spawn(
                Some(id(0, 0)),
                tf(far_offset(), QuatA::from_yaw(40000), ONE),
                2,
                1 << 20,
            ),
        ),
        rec(
            1,
            PLAYER_A,
            2,
            spawn(
                Some(id(1, 0)),
                tf(pos([0; 3], [-37, 2, 600]), quat_inputs()[5], ONE / 4),
                3,
                0,
            ),
        ),
    ];
    tick(&mut w, inputs).unwrap();
    let mut text = String::new();
    for t in 1..=4 {
        if t > 1 {
            tick(&mut w, vec![]).unwrap();
        }
        for (e, sp) in w.state().spatial_entities() {
            writeln!(
                text,
                "tick {t} entity {} local {} global {}",
                e.index,
                t_str(&sp.local),
                t_str(sp.global())
            )
            .unwrap();
        }
    }
    // f64 cross-check of the grandchild's global position relative to the
    // root (|error| ≤ 2 m at 4.5·10^8 m: the Q2.30 matrix rounding bound).
    let s = w.state();
    let g = |i| *s.spatial(id(i, 0)).unwrap().global();
    let l = |i| s.spatial(id(i, 0)).unwrap().local;
    let rotf = |q: QuatA, v: [f64; 3]| {
        let [x, y, z, ww] = q_f64(q);
        let t = [
            2.0 * (y * v[2] - z * v[1]),
            2.0 * (z * v[0] - x * v[2]),
            2.0 * (x * v[1] - y * v[0]),
        ];
        [
            v[0] + ww * t[0] + (y * t[2] - z * t[1]),
            v[1] + ww * t[1] + (z * t[0] - x * t[2]),
            v[2] + ww * t[2] + (x * t[1] - y * t[0]),
        ]
    };
    let m = |p: WorldPosA| p.total_raw().map(|v| v as f64 / 65536.0);
    let (r, p1, p2) = (g(0), l(1), l(2));
    let a = rotf(r.rot, m(p1.pos).map(|v| v * 1.5));
    let b = rotf(g(1).rot, m(p2.pos).map(|v| v * 1.5));
    let want = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let got = g(2).pos.delta_raw(r.pos).map(|v| v as f64 / 65536.0);
    for k in 0..3 {
        assert!(
            (got[k] - want[k]).abs() < 2.0,
            "axis {k}: {got:?} vs {want:?}"
        );
    }
    assert_eq!(g(0), l(0), "a root's global is its local verbatim");
    assert_eq!(g(2).scale.raw(), 3 * ONE / 8);
    assert_golden_text("spatial/hierarchy.txt", &text);
}

// ---------------------------------------------------------------------------
// §10.6 cycle rejection and hierarchy edits.

#[test]
fn sp06_cycle_rejection_and_hierarchy_edits() {
    let mut w = world();
    tick(&mut w, script(1)).unwrap();
    let before = (w.state_hash(), w.snapshot());
    let fails = |w: &mut World, child: EntityId, parent: Option<EntityId>| {
        let t = w.tick() + 1;
        tick(
            w,
            vec![rec(t, PLAYER_A, 0, Command::SetParent { child, parent })],
        )
    };
    // Self-parenting and parenting under a descendant are cycles.
    for (child, parent) in [(0, 0), (0, 2), (1, 2), (0, 1)] {
        let r = fails(&mut w, id(child, 0), Some(id(parent, 0)));
        assert_eq!(
            r,
            Err(TickError::Spatial(SpatialError::Cycle {
                child: id(child, 0),
                parent: id(parent, 0)
            })),
            "{child} under {parent}"
        );
        assert_eq!((w.state_hash(), w.snapshot()), before, "state unchanged");
    }
    // Stale parents and non-spatial entities are rejected.
    assert_eq!(
        fails(&mut w, id(3, 0), Some(id(9, 0))),
        Err(TickError::Entity(EntityError::Stale(id(9, 0))))
    );
    // A parent with children cannot be despawned.
    let t = w.tick() + 1;
    assert_eq!(
        tick(
            &mut w,
            vec![rec(t, PLAYER_A, 0, Command::Despawn(id(1, 0)))]
        ),
        Err(TickError::Spatial(SpatialError::HasChildren(id(1, 0))))
    );
    // Depth limit (8): a chain of 9 links fails.
    let mut w = world();
    let chain: Vec<InputRecord> = (0..10)
        .map(|i| {
            let parent = (i > 0).then(|| id(i - 1, 0));
            rec(1, PLAYER_A, i, spawn(parent, TransformA::IDENTITY, 0, 0))
        })
        .collect();
    assert_eq!(
        tick(&mut w, chain.clone()),
        Err(TickError::Spatial(SpatialError::TooDeep(id(9, 0))))
    );
    tick(&mut w, chain[..9].to_vec()).unwrap();
    // A valid re-parent elsewhere in the tree is accepted, and the edit
    // keeps the child's local transform.
    let mut w = world();
    tick(&mut w, script(1)).unwrap();
    let local = w.state().spatial(id(3, 0)).unwrap().local;
    fails(&mut w, id(3, 0), Some(id(1, 0))).unwrap();
    let s = w.state().spatial(id(3, 0)).unwrap();
    assert_eq!((s.parent(), s.local), (Some(id(1, 0)), local));
    // A forged snapshot with a cycle is rejected on restore.
    let mut snap = w.snapshot();
    let n = 168 + 36 * w.state().slot_count() + 8; // spatial record 0
    let rec0 = n; // entity 0 (sun): parent_index @8, parent_generation @12
    snap[rec0 + 8..rec0 + 12].copy_from_slice(&2u32.to_le_bytes());
    snap[rec0 + 12..rec0 + 16].copy_from_slice(&0u32.to_le_bytes());
    let mut fresh = world();
    let r = fresh.restore(&snap);
    assert!(
        matches!(
            r,
            Err(RestoreError::Invalid(TickError::Spatial(
                SpatialError::TooDeep(_)
            )))
        ),
        "{r:?}"
    );
}

// ---------------------------------------------------------------------------
// The jitter test.

#[test]
fn sp07_jitter_far_motion_is_bit_identical_and_presentation_is_sub_mm() {
    let far = [1i64 << 40, -(1i64 << 40), 1 << 40];
    let mut sums = Vec::new();
    for origin in [[0i64; 3], far, far.map(|v| -v)] {
        let mut w = world();
        let start = pos(origin, [500, 1, -500]);
        tick(
            &mut w,
            vec![
                rec(1, PLAYER_A, 0, spawn(None, TransformA::at(start), 5, 0)),
                rec(
                    1,
                    PLAYER_A,
                    1,
                    spawn(None, TransformA::at(pos(origin, [0; 3])), 1, 3 << 20),
                ),
                rec(
                    1,
                    PLAYER_A,
                    2,
                    spawn(
                        Some(id(1, 0)),
                        TransformA::at(pos([0; 3], [300, 0, 40])),
                        3,
                        0,
                    ),
                ),
            ],
        )
        .unwrap();
        let mut trace = Vec::new();
        for t in 2..=1200u64 {
            let mv = rec(
                t,
                PLAYER_A,
                0,
                Command::Move {
                    entity: id(0, 0),
                    heading: (t * 1301 % 65536) as u16,
                    intent: [1, 9, 8, 10, 2, 6, 4, 5][(t / 50 % 8) as usize],
                    speed: Fixed::from_raw(4 * ONE - 3),
                },
            );
            tick(&mut w, vec![mv]).unwrap();
            for (_, sp) in w.state().spatial_entities() {
                let g = sp.global();
                // Local motion relative to the origin sector.
                let d = g.pos.delta_raw(WorldPosA {
                    sector: origin,
                    local: [0; 3],
                });
                trace.push((d, g.rot, g.scale));
            }
        }
        sums.push(trace);
    }
    assert_eq!(sums[0], sums[1], "motion at sector +2^40 equals the origin");
    assert_eq!(sums[0], sums[2], "motion at sector -2^40 equals the origin");

    // Presentation: within 4 km of the eye the camera-relative f32 error is
    // below 1 mm (0.5 mm bound), at any absolute distance.
    let mut worst = 0f64;
    for (k, base) in [
        [0i64; 3],
        far,
        far.map(|v| -v),
        [i64::MAX / 2, i64::MIN / 2, 977],
        [i64::MAX - 8, i64::MIN + 8, 0],
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..400i64 {
            let local = [
                ((j * 7919 + k as i64 * 131) % 1024 - 512) as i32 * ONE + (j as i32 * 4099) % ONE,
                ((j * 104729) % 1024 - 512) as i32 * ONE + (j as i32 * 7) % ONE,
                ((j * 31) % 1024 - 512) as i32 * ONE - (j as i32 * 65521) % ONE,
            ];
            let entity = WorldPosA::new(base, local).unwrap();
            // The camera sits in a neighbouring sector, up to 4 km away.
            let cam_sector = [
                base[0].saturating_add(j % 3 - 1),
                base[1].saturating_sub(j % 2),
                base[2],
            ];
            let eye_local = [
                ((j * 37) % 1000 - 500) as f32 + 0.25,
                1.5,
                ((j * 53) % 1000 - 500) as f32,
            ];
            let exact = entity.delta_raw(WorldPosA {
                sector: cam_sector,
                local: [0; 3],
            });
            let t = sector_relative(None, entity, 1.0, cam_sector).map(|v| v as f32);
            let view = SpatialView {
                styles: &[],
                eye: eye_local,
                min_scale_per_metre: 0.0,
                compress_beyond: 10_000.0,
            };
            let cur = TransformA::at(entity);
            let (ti, _, _) = spatial_item(None, &cur, 1.0, cam_sector, &view);
            assert_eq!(ti, t, "no compression inside R");
            for a in 0..3 {
                let exact_m = exact[a] as f64 / 65536.0;
                let rel_exact = exact_m - eye_local[a] as f64;
                if rel_exact.abs() > 4000.0 {
                    continue;
                }
                // The GPU computes t − eye in f32 (view translation).
                let rel_f32 = (t[a] - eye_local[a]) as f64;
                worst = worst.max((rel_f32 - rel_exact).abs());
                worst = worst.max((t[a] as f64 - exact_m).abs());
            }
        }
    }
    assert!(worst < 0.0005, "presentation error {worst} m");
}

// ---------------------------------------------------------------------------
// Snapshot 1.1 and the 10,000-tick replay.

#[test]
fn sp08_snapshot_v1_1_golden_roundtrip_and_validation() {
    let m = manifest();
    assert_golden("spatial/manifest_world_id.hex", &m.world_id().0);
    let b = m.canonical_bytes();
    assert_eq!(&b[4..8], &[1, 0, 1, 0], "manifest 1.1");
    assert_eq!(b.len(), 100 + m.name.len() + 8);
    let mut w = world();
    run_to(&mut w, 3);
    let snap = w.snapshot();
    assert_eq!(&snap[4..8], &[1, 0, 1, 0], "snapshot 1.1");
    assert_eq!(&snap[128..132], &[1, 0, 1, 0], "kernel 1.1");
    let slots = w.state().slot_count();
    assert_eq!(snap.len(), 168 + 36 * slots + 8 + 136 * 4 + 32);
    assert_golden("spatial/small_spatial_world_snapshot.hex", &snap);
    // Roundtrip.
    let mut fresh = world();
    assert_eq!(fresh.restore(&snap), Ok(w.state_hash()));
    assert_eq!(fresh.snapshot(), snap);
    // Every single-bit flip in the spatial section is rejected.
    let start = 168 + 36 * slots;
    for byte in start..snap.len() {
        let mut bad = snap.clone();
        bad[byte] ^= 0x10;
        assert!(fresh.restore(&bad).is_err(), "flip at {byte}");
    }
    // A forged global (consistent hash) is NonCanonical.
    let at = start + 8 + 72; // record 0 global sector x
    let mut forged = snap.clone();
    forged[at] ^= 1;
    let body = &forged[..forged.len() - 32];
    let mut h = Sha256::new();
    h.update(b"vudo.world.state.v1\0");
    h.update(body);
    let hash: [u8; 32] = h.finalize().into();
    let n = forged.len();
    forged[n - 32..].copy_from_slice(&hash);
    assert_eq!(fresh.restore(&forged), Err(RestoreError::NonCanonical));
    // A 1.0 snapshot is refused by a spatial world and vice versa.
    let mut minor0 = snap.clone();
    minor0[6] = 0;
    assert_eq!(
        fresh.restore(&minor0),
        Err(RestoreError::UnsupportedMinor(0))
    );
    let mut flat = common::world();
    assert_eq!(flat.restore(&snap), Err(RestoreError::UnsupportedMinor(1)));
}

#[test]
fn sp09_ten_thousand_tick_spatial_replay() {
    let mut w = world();
    run_to(&mut w, 5000);
    let mid = w.snapshot();
    run_to(&mut w, 10_000);
    assert_golden("spatial/ten_thousand_ticks.hex", &w.state_hash().0);
    // Replay from the tick-5000 snapshot reaches the same hash.
    let mut r = world();
    r.restore(&mid).unwrap();
    run_to(&mut r, 10_000);
    assert_eq!(r.state_hash(), w.state_hash());
    assert_eq!(r.snapshot(), w.snapshot());
    // And a straight second run.
    let mut again = world();
    run_to(&mut again, 10_000);
    assert_eq!(again.state_hash(), w.state_hash());
}

// ---------------------------------------------------------------------------
// Input validation, schedule rule, presentation isolation.

#[test]
fn sp10_input_validation_schedule_and_presentation_isolation() {
    // Spatial commands in a world without the extension.
    let mut flat = common::world();
    let mv = |intent, speed| Command::Move {
        entity: id(0, 0),
        heading: 0,
        intent,
        speed: Fixed::from_raw(speed),
    };
    assert_eq!(
        tick(&mut flat, vec![rec(1, PLAYER_A, 0, mv(1, ONE))]),
        Err(TickError::Input(InputError::SpatialDisabled))
    );
    let mut w = world();
    tick(&mut w, script(1)).unwrap();
    for (intent, speed, err) in [
        (0x10, ONE, InputError::InvalidIntent),
        (1, 4 * ONE + 1, InputError::SpeedLimit),
        (1, -1, InputError::SpeedLimit),
    ] {
        assert_eq!(
            tick(&mut w, vec![rec(2, PLAYER_A, 0, mv(intent, speed))]),
            Err(TickError::Input(err))
        );
    }
    // A spatial world must schedule HierarchyPropagation.
    let m = manifest();
    let inst = InstanceId::derive(&m.world_id(), &HOST, 0);
    assert!(matches!(
        World::initialize(m, inst, vec![command_system()]),
        Err(InitError::Schedule(ScheduleError::MissingSystem(_)))
    ));
    // Arena accounting: 172-byte slot records.
    assert_eq!(w.slot_address(1).unwrap() - w.slot_address(0).unwrap(), 172);
    // Spatial packets never change hashes or snapshots.
    let styles = [
        KindStyle {
            kind: 1,
            mesh: 1 << 26 | 1,
            material: 3 << 26 | 1,
        },
        KindStyle {
            kind: 5,
            mesh: 1 << 26 | 2,
            material: 3 << 26 | 2,
        },
    ];
    let mut plain = world();
    let mut seen = world();
    for t in 1..=300u64 {
        tick(&mut plain, script(t)).unwrap();
        tick(&mut seen, script(t)).unwrap();
        let params = PacketParams {
            frame_id: t,
            camera_sector: [1 << 40, 7, -(1 << 40)],
            view: [0.5; 16],
            projection: [0.25; 16],
            alpha: (t % 7) as f32 / 7.0,
            entity: EntityStyle {
                mesh: 0,
                material: 0,
                scale: [1.0; 3],
            },
            extra_items: &[],
            lights: &[],
            spatial: Some(SpatialView {
                styles: &styles,
                eye: [3.0, 2.0, 1.0],
                min_scale_per_metre: 0.01,
                compress_beyond: 5000.0,
            }),
        };
        let frame = seen.build_render_packet(&params).unwrap();
        let p = frame.packet();
        // Sun and avatar are drawn (kinds 1 and 5); planet and moon are not.
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 2);
        assert_eq!(p.len(), 184 + 2 * 48);
        for f in p[48..].chunks(4).take((p.len() - 48) / 4) {
            assert!(f32::from_le_bytes(f.try_into().unwrap()).is_finite());
        }
        seen.confirm_frame_consumed().unwrap();
        assert_eq!(seen.state_hash(), plain.state_hash());
    }
    assert_eq!(seen.snapshot(), plain.snapshot());
    let _ = PLAYER_B;
}
