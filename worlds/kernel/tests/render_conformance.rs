//! RenderPacket v1 encoder (RFC 0003 §14.2, P4; `SPEC.md` §9).
//!
//! * `r01`: golden packet bytes for a fixed scenario.
//! * `r02`: every field sits at the offset `worlds/abi/vudo-world-v1.toml`
//!   declares (parsed here, not copied).
//! * `r05`: §21.1 item 10 extended to real packets: building packets with
//!   arbitrary camera and alpha never changes a state hash.

#![allow(clippy::needless_range_loop)] // offset arithmetic reads clearer indexed

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::*;
use world_kernel::kernel::{FRAME_HEADER_BYTES, RENDER_ITEM_BYTES, RENDER_LIGHT_BYTES};
use world_kernel::render::{presentation_translation, IDENTITY_ROTATION, LIGHT_DIRECTIONAL};
use world_kernel::*;

const MESH_CUBE: u32 = (1 << 26) | 1;
const MESH_GROUND: u32 = (1 << 26) | 2;
const MAT_CUBE: u32 = (3 << 26) | 1;
const MAT_GROUND: u32 = (3 << 26) | 2;

const VIEW: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 0.8, -0.6, 0.0, //
    0.0, 0.6, 0.8, 0.0, //
    -1.5, -2.25, -20.0, 1.0,
];
const PROJECTION: [f32; 16] = [
    1.25, 0.0, 0.0, 0.0, //
    0.0, 2.0, 0.0, 0.0, //
    0.0, 0.0, -1.0, -1.0, //
    0.0, 0.0, -0.125, 0.0,
];

fn ground() -> RenderItem {
    RenderItem {
        mesh: MESH_GROUND,
        material: MAT_GROUND,
        translation: [0.0, 0.0, 0.0],
        rotation: IDENTITY_ROTATION,
        scale: [32.0, 1.0, 32.0],
    }
}

fn sun() -> RenderLight {
    RenderLight {
        kind: LIGHT_DIRECTIONAL,
        color_rgba8: 0xFFD8_ECF3,
        vector: [-0.375, -1.0, -0.25],
        intensity: 1.5,
        range: 0.0,
    }
}

fn params<'a>(extra: &'a [RenderItem], lights: &'a [RenderLight]) -> PacketParams<'a> {
    PacketParams {
        frame_id: 42,
        camera_sector: [1, 0, -1],
        view: VIEW,
        projection: PROJECTION,
        alpha: 0.25,
        entity: EntityStyle {
            mesh: MESH_CUBE,
            material: MAT_CUBE,
            scale: [1.0, 1.0, 1.0],
        },
        extra_items: extra,
        lights,
        spatial: None,
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

/// `name -> (type, offset)` for one `[[world_v1.records]]` entry of the ABI
/// source of truth, plus its `size`.
fn toml_record(name: &str) -> (usize, HashMap<String, (String, usize)>) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../abi/vudo-world-v1.toml");
    let text = std::fs::read_to_string(path).expect("ABI TOML");
    let block = text
        .split("[[world_v1.records]]")
        .find(|b| b.lines().any(|l| l.trim() == format!("name = \"{name}\"")))
        .unwrap_or_else(|| panic!("record {name} not in TOML"));
    let line = |key: &str| {
        block
            .lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .unwrap_or_else(|| panic!("{name}.{key}"))
            .trim()
            .to_string()
    };
    let size: usize = line("size = ").parse().unwrap();
    let fields = line("fields = ");
    let mut map = HashMap::new();
    for f in fields.trim_matches(['[', ']']).split(',') {
        let f = f.trim().trim_matches('"');
        let (name, rest) = f.split_once(':').unwrap();
        let (ty, off) = rest.split_once('@').unwrap();
        map.insert(name.to_string(), (ty.to_string(), off.parse().unwrap()));
    }
    (size, map)
}

/// Fixture world at tick 3: three live bodies, all moving.
fn tick3() -> World {
    let mut w = world();
    run_to(&mut w, 3, &mut Outbox::default());
    w
}

#[test]
fn r01_golden_packet_bytes() {
    let mut w = tick3();
    let (extra, lights) = ([ground()], [sun()]);
    let frame_base = w.frame_arena().base();
    let frame = w.build_render_packet(&params(&extra, &lights)).unwrap();
    let packet = frame.packet().to_vec();
    let addr = frame.packet_address();
    assert_eq!(packet.len(), 184 + 48 * 4 + 32);
    assert_eq!(
        frame.packet().as_ptr() as usize % 8,
        0,
        "packet is 8-aligned"
    );
    // The packet is exactly the frame arena's contents: header at the base,
    // items and lights contiguous after it.
    assert_eq!(addr, frame_base);
    assert_eq!(w.frame_arena().cursor() as usize, packet.len());
    assert_golden("render_packet/small_world_tick3.hex", &packet);
    // Deterministic: a second world produces the same bytes.
    let mut again = tick3();
    let b = again.build_render_packet(&params(&extra, &lights)).unwrap();
    assert_eq!(b.packet(), &packet[..]);
}

#[test]
fn r02_layout_matches_abi_toml() {
    let (hsize, h) = toml_record("RenderPacket");
    let (isize, item) = toml_record("RenderItem");
    let (lsize, light) = toml_record("RenderLight");
    assert_eq!(
        (hsize, isize, lsize),
        (
            FRAME_HEADER_BYTES as usize,
            RENDER_ITEM_BYTES as usize,
            RENDER_LIGHT_BYTES as usize
        )
    );
    let off = |m: &HashMap<String, (String, usize)>, f: &str| m[f].1;

    let mut w = tick3();
    let (extra, lights) = ([ground()], [sun()]);
    let p = params(&extra, &lights);
    let b = w.build_render_packet(&p).unwrap().packet().to_vec();

    // Header (common Header at 0: version, flags, size).
    let hdr = off(&h, "header");
    assert_eq!(&b[hdr..hdr + 2], &1u16.to_le_bytes());
    assert_eq!(&b[hdr + 2..hdr + 4], &0u16.to_le_bytes());
    assert_eq!(u32_at(&b, hdr + 4) as usize, b.len());
    assert_eq!(u32_at(&b, off(&h, "item_count")), 4);
    assert_eq!(u32_at(&b, off(&h, "light_count")), 1);
    let fid = off(&h, "frame_id");
    assert_eq!(u64::from_le_bytes(b[fid..fid + 8].try_into().unwrap()), 42);
    let cs = off(&h, "camera_sector");
    for (i, s) in [1i64, 0, -1].iter().enumerate() {
        let at = cs + 8 * i;
        assert_eq!(i64::from_le_bytes(b[at..at + 8].try_into().unwrap()), *s);
    }
    for i in 0..16 {
        assert_eq!(f32_at(&b, off(&h, "view_matrix") + 4 * i), VIEW[i]);
        assert_eq!(
            f32_at(&b, off(&h, "projection_matrix") + 4 * i),
            PROJECTION[i]
        );
    }
    assert_eq!(f32_at(&b, off(&h, "interpolation_alpha")), 0.25);
    assert_eq!(u32_at(&b, off(&h, "reserved")), 0);

    // Items at hsize, stride isize: three entities in canonical order, then
    // the ground.
    let prev = w.previous_state().clone();
    let state = w.state().clone();
    let ents: Vec<_> = state.entities().collect();
    assert_eq!(ents.len(), 3);
    for (i, (id, body)) in ents.iter().enumerate() {
        let at = hsize + i * isize;
        assert_eq!(u32_at(&b, at + off(&item, "mesh")), MESH_CUBE);
        assert_eq!(u32_at(&b, at + off(&item, "material")), MAT_CUBE);
        let want = presentation_translation(
            Some(prev.body(*id).unwrap().position),
            body.position,
            0.25,
            [1, 0, -1],
        );
        for k in 0..3 {
            assert_eq!(f32_at(&b, at + off(&item, "translation") + 4 * k), want[k]);
            assert_eq!(f32_at(&b, at + off(&item, "scale") + 4 * k), 1.0);
        }
        for k in 0..4 {
            assert_eq!(
                f32_at(&b, at + off(&item, "rotation") + 4 * k),
                IDENTITY_ROTATION[k]
            );
        }
    }
    let g = hsize + 3 * isize;
    assert_eq!(u32_at(&b, g + off(&item, "mesh")), MESH_GROUND);
    assert_eq!(f32_at(&b, g + off(&item, "scale")), 32.0);
    // Light after the items.
    let l = hsize + 4 * isize;
    assert_eq!(u32_at(&b, l + off(&light, "kind")), LIGHT_DIRECTIONAL);
    assert_eq!(u32_at(&b, l + off(&light, "color_rgba8")), 0xFFD8_ECF3);
    assert_eq!(f32_at(&b, l + off(&light, "vector")), -0.375);
    assert_eq!(f32_at(&b, l + off(&light, "intensity")), 1.5);
    assert_eq!(f32_at(&b, l + off(&light, "range")), 0.0);
    assert_eq!(u32_at(&b, l + off(&light, "reserved")), 0);
    assert_eq!(l + lsize, b.len());
}

#[test]
fn r03_interpolation_uses_previous_and_current_committed() {
    let mut w = tick3();
    let prev = w.previous_state().clone();
    assert_eq!(prev.tick(), 2);
    let cur = w.state().clone();
    let mut p = params(&[], &[]);
    p.camera_sector = [0; 3];
    for (alpha, want) in [(0.0f32, &prev), (1.0, &cur)] {
        p.alpha = alpha;
        let b = w.build_render_packet(&p).unwrap().packet().to_vec();
        w.confirm_frame_consumed().unwrap();
        for (i, (_, body)) in want.entities().enumerate() {
            let at = 184 + 48 * i + 8;
            let raw = [body.position.x, body.position.y, body.position.z];
            for k in 0..3 {
                assert_eq!(f32_at(&b, at + 4 * k), raw[k].raw() as f32 / 65536.0);
            }
        }
    }
    // After initialization and after a restore, previous == committed.
    let fresh = world();
    assert_eq!(fresh.previous_state(), fresh.state());
    let snap = w.snapshot();
    w.restore(&snap).unwrap();
    assert_eq!(w.previous_state(), w.state());
    // A spawned entity has no previous position: rendered where it is.
    let mut w = world();
    run_to(&mut w, 1, &mut Outbox::default());
    assert_eq!(w.previous_state().live_count(), 0);
    p.alpha = 0.0;
    let b = w.build_render_packet(&p).unwrap().packet().to_vec();
    let first = w.state().entities().next().unwrap().1.position;
    assert_eq!(f32_at(&b, 184 + 8 + 4), first.y.raw() as f32 / 65536.0);
}

#[test]
fn r04_producer_rules_enforced() {
    let mut w = tick3();
    let hash = w.state_hash();
    let (extra, lights) = ([ground()], [sun()]);
    let base = params(&extra, &lights);
    let mut bad_view = base;
    bad_view.view[5] = f32::NAN;
    let mut bad_proj = base;
    bad_proj.projection[0] = f32::INFINITY;
    let mut bad_alpha = base;
    bad_alpha.alpha = 1.5;
    let mut neg_alpha = base;
    neg_alpha.alpha = -0.0001;
    let mut nan_alpha = base;
    nan_alpha.alpha = f32::NAN;
    let mut bad_scale = base;
    bad_scale.entity.scale[1] = f32::NEG_INFINITY;
    let mut bad_extra = [ground()];
    bad_extra[0].rotation[3] = f32::NAN;
    let bad_items = params(&bad_extra, &lights);
    let mut bad_light = [sun()];
    bad_light[0].kind = 3;
    let bad_kind = params(&extra, &bad_light);
    for p in [
        bad_view, bad_proj, bad_alpha, neg_alpha, nan_alpha, bad_scale, bad_items, bad_kind,
    ] {
        assert_eq!(
            w.build_render_packet(&p).unwrap_err(),
            FrameError::InvalidPresentation
        );
        assert_eq!(w.frame_arena().cursor(), 0);
        assert_eq!(w.confirm_frame_consumed(), Err(FrameError::NoFrame));
    }
    // Light budget: manifest max_lights = 4.
    let five = [sun(); 5];
    assert_eq!(
        w.build_render_packet(&params(&extra, &five)).unwrap_err(),
        FrameError::RenderLightLimit
    );
    // Item budget: 3 entities + 62 extra > 64.
    let many = [ground(); 62];
    assert_eq!(
        w.build_render_packet(&params(&many, &lights)).unwrap_err(),
        FrameError::RenderItemLimit
    );
    assert_eq!(w.frame_arena().cursor(), 0);
    // Frame arena too small for the lights: RESOURCE_LIMIT, nothing pending.
    let mut m = manifest();
    m.budgets.frame_arena_bytes = (FRAME_HEADER_BYTES + 4 * RENDER_ITEM_BYTES) as u32;
    let inst = instance(&m);
    let mut small = World::initialize(m, inst, systems::core_systems()).unwrap();
    run_to(&mut small, 3, &mut Outbox::default());
    assert!(matches!(
        small.build_render_packet(&params(&extra, &lights)),
        Err(FrameError::ResourceLimit(_))
    ));
    assert_eq!(small.frame_arena().cursor(), 0);
    // Pending frame blocks the next one; confirmation releases it.
    w.build_render_packet(&base).unwrap();
    assert_eq!(
        w.build_render_packet(&base).unwrap_err(),
        FrameError::NotConsumed
    );
    assert_eq!(w.build_frame().unwrap_err(), FrameError::NotConsumed);
    w.confirm_frame_consumed().unwrap();
    assert_eq!(w.frame_arena().cursor(), 0);
    assert_eq!(w.state_hash(), hash);
}

/// Deterministic "arbitrary" presentation values (xorshift; not the kernel
/// PRNG, which is authoritative state).
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn any(&mut self) -> f32 {
        (self.unit() - 0.5) * 2.0e4
    }
}

#[test]
fn r05_packets_never_change_state_hashes() {
    // §21.1 item 10 on real packets: the same input script with and
    // without packets, and with two different arbitrary cameras, gives the
    // same hash after every tick and the same snapshot bytes at the end.
    let mut plain = world();
    let mut cam_a = world();
    let mut cam_b = world();
    let mut noise_a = Noise(0x9E37_79B9_7F4A_7C15);
    let mut noise_b = Noise(0xD1B5_4A32_D192_ED03);
    let (extra, lights) = ([ground()], [sun()]);
    let mut out = Outbox::default();
    for t in 1..=3000u64 {
        plain.execute_tick(script(t), &mut out).unwrap();
        for (w, n) in [(&mut cam_a, &mut noise_a), (&mut cam_b, &mut noise_b)] {
            w.execute_tick(script(t), &mut Outbox::default()).unwrap();
            // Some ticks leave the frame pending across the next tick.
            if t % 7 == 3 {
                continue;
            }
            let _ = w.confirm_frame_consumed();
            let mut p = params(&extra, &lights);
            p.frame_id = n.next();
            p.camera_sector = [n.next() as i64 >> 20, 0, -(n.next() as i64 >> 20)];
            p.view = std::array::from_fn(|_| n.any());
            p.projection = std::array::from_fn(|_| n.any());
            p.alpha = n.unit();
            p.entity.scale = [n.any(), n.any(), n.any()];
            let before = w.state_hash();
            let packet = w.build_render_packet(&p).unwrap().packet();
            assert_eq!(packet.len(), 184 + 48 * (w.state().live_count() + 1) + 32);
            assert_eq!(w.state_hash(), before);
        }
        assert_eq!(cam_a.state_hash(), plain.state_hash(), "tick {t}");
        assert_eq!(cam_b.state_hash(), plain.state_hash(), "tick {t}");
    }
    assert_eq!(cam_a.snapshot(), plain.snapshot());
    assert_eq!(cam_b.snapshot(), plain.snapshot());
}

#[test]
fn r06_no_floats_outside_render_module() {
    // Profile A code must not use floating point (RFC 0003 §4.2). Only the
    // Profile B encoder may.
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == "render.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for word in ["f32", "f64"] {
            assert!(
                !text.contains(word),
                "{} mentions {word}: floats belong in render.rs only",
                path.display()
            );
        }
        checked += 1;
    }
    assert!(checked >= 10);
}
