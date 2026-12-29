//! MISSION64 (DOL-064) G3: the reusable `ui` library in `worlds/lib/ui/`
//! (ui.frame, ui.box, ui.text, ui.hit, and the generated ui.font).
//!
//! Each test writes a small world that imports the library with `use`
//! (ADR-015), resolves and compiles it, and runs it in a stub host that
//! records every world.render.v1 call.

#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use wasmtime::{Caller, Config, Engine, Instance, Linker, Module, Store};

const FONT: &str = include_str!("../worlds/lib/ui/font.dol");

/// The frozen ABI functions the library may import, and nothing else.
const ALLOWED: [&str; 7] = [
    "host_time_monotonic_us",
    "host_surface_info",
    "host_input_poll",
    "host_gpu_create_mesh",
    "host_gpu_create_texture",
    "host_gpu_create_material",
    "host_gpu_submit",
];

/// A world whose frame() runs `body` between begin_frame and submit_frame,
/// importing what it uses from the library with `use`.
fn world(body: &str) -> String {
    format!(
        "use ui.frame.{{ begin_frame, submit_frame, frame_ticks }}\n\
         use ui.box.{{ quad, panel }}\n\
         use ui.text.{{ draw_int }}\n\
         use ui.hit.{{ hit_rect }}\n\n\
         sex var TICK: i64 = 0\nsex fun init() -> i32 {{\n    return 0\n}}\n\
         sex fun tick() -> i32 {{\n    TICK = TICK + 1\n    return 0\n}}\n\
         sex fun frame() -> i32 {{\n    begin_frame()\n{body}\n    submit_frame()\n    return 0\n}}\n\
         sex fun world_tick() -> i64 {{\n    return TICK\n}}\n"
    )
}

/// Writes `src` under this repo's target/ (so `use` finds `worlds/lib` as
/// the nearest ancestor's), then resolves and compiles it.
fn compile(src: &str) -> Vec<u8> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-lib-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "world-{}-{}.dol",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, src).unwrap();
    let file = resolve_file(&path).expect("resolves");
    let mut c = WasmCompiler::new().with_memory_pages(8);
    let wasm = c.compile_file(&file).expect("compiles");
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    let _ = std::fs::remove_file(&path);
    wasm
}

#[derive(Default)]
struct Host {
    /// Signed screen-space area of each mesh's triangles after the y-down
    /// projection; positive = counter-clockwise, the hosts' front face.
    windings: Vec<f32>,
    /// Microseconds host_time_monotonic_us returns next; each call adds step_us.
    now_us: i64,
    step_us: i64,
    /// (kind, button code, x, y) events handed out on the next poll.
    events: Vec<(u16, u32, i32, i32)>,
    meshes: usize,
    textures: Vec<Vec<u8>>,
    /// (texture, rgba8, alpha mode) of each created material.
    materials: Vec<(u32, u32, u8)>,
    packets: Vec<Vec<u8>>,
    next: u32,
}

fn bytes(c: &mut Caller<'_, Host>, ptr: i32, len: i32) -> Vec<u8> {
    let mem = c.get_export("memory").unwrap().into_memory().unwrap();
    mem.data(&*c)[ptr as usize..(ptr + len) as usize].to_vec()
}

fn put_u32(c: &mut Caller<'_, Host>, at: i32, v: u32) {
    let mem = c.get_export("memory").unwrap().into_memory().unwrap();
    mem.data_mut(&mut *c)[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
}

fn handle(c: &mut Caller<'_, Host>, out: i32) -> i32 {
    c.data_mut().next += 1;
    let h = c.data().next;
    put_u32(c, out, h);
    0
}

fn run(src: &str, events: Vec<(u16, u32, i32, i32)>, frames: usize) -> Host {
    run_clocked(src, events, frames, 0)
}

fn run_clocked(src: &str, events: Vec<(u16, u32, i32, i32)>, frames: usize, step_us: i64) -> Host {
    run_metered(src, events, frames, step_us).0
}

/// Also returns the fuel each frame() call used.
fn run_metered(
    src: &str,
    events: Vec<(u16, u32, i32, i32)>,
    frames: usize,
    step_us: i64,
) -> (Host, Vec<u64>) {
    let host = Host {
        events,
        step_us,
        ..Host::default()
    };
    let (mut store, inst) = start(&compile(src), host);
    let frame = inst.get_typed_func::<(), i32>(&mut store, "frame").unwrap();
    let mut used = vec![];
    for _ in 0..frames {
        let before = store.get_fuel().unwrap();
        assert_eq!(frame.call(&mut store, ()).unwrap(), 0);
        used.push(before - store.get_fuel().unwrap());
    }
    (store.into_data(), used)
}

/// Instantiates `wasm` in the stub host `host` and runs init().
fn start(wasm: &[u8], host: Host) -> (Store<Host>, Instance) {
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).unwrap();
    let module = Module::new(&engine, wasm).expect("valid module");
    for i in module.imports() {
        assert_eq!(i.module(), "vudo_world_v1");
        assert!(ALLOWED.contains(&i.name()), "imports {}", i.name());
    }
    let mut linker = Linker::new(&engine);
    let w = "vudo_world_v1";
    linker
        .func_wrap(
            w,
            "host_surface_info",
            |mut c: Caller<'_, Host>, p: i32, _l: i32| {
                put_u32(&mut c, p + 8, 800);
                put_u32(&mut c, p + 12, 600);
                0
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_time_monotonic_us",
            |mut c: Caller<'_, Host>| -> i64 {
                let now = c.data().now_us;
                c.data_mut().now_us += c.data().step_us;
                now
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_input_poll",
            |mut c: Caller<'_, Host>, bp: i32, _bc: i32, _rp: i32, _rl: i32| {
                let ev = std::mem::take(&mut c.data_mut().events);
                put_u32(&mut c, bp + 8, ev.len() as u32);
                for (i, (kind, code, x, y)) in ev.iter().enumerate() {
                    let e = bp + 16 + 32 * i as i32;
                    put_u32(&mut c, e, u32::from(*kind));
                    put_u32(&mut c, e + 4, *code);
                    put_u32(&mut c, e + 24, *x as u32);
                    put_u32(&mut c, e + 28, *y as u32);
                }
                0
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_gpu_create_mesh",
            |mut c: Caller<'_, Host>, p: i32, l: i32, o: i32| {
                let b = bytes(&mut c, p, l);
                let (nv, ni) = (u32_at(&b, 12) as usize, u32_at(&b, 16) as usize);
                let at = |v: usize| (f32_at(&b, 24 + 32 * v), -f32_at(&b, 28 + 32 * v));
                for t in 0..ni / 3 {
                    let ix: Vec<usize> = (0..3)
                        .map(|k| u32_at(&b, 24 + 32 * nv + 4 * (3 * t + k)) as usize)
                        .collect();
                    let (a, b2, c2) = (at(ix[0]), at(ix[1]), at(ix[2]));
                    let area = (b2.0 - a.0) * (c2.1 - a.1) - (c2.0 - a.0) * (b2.1 - a.1);
                    c.data_mut().windings.push(area);
                }
                c.data_mut().meshes += 1;
                handle(&mut c, o)
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_gpu_create_texture",
            |mut c: Caller<'_, Host>, p: i32, l: i32, o: i32| {
                let b = bytes(&mut c, p, l);
                c.data_mut().textures.push(b);
                handle(&mut c, o)
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_gpu_create_material",
            |mut c: Caller<'_, Host>, p: i32, l: i32, o: i32| {
                let b = bytes(&mut c, p, l);
                let tex = u32::from_le_bytes(b[8..12].try_into().unwrap());
                let rgba = u32::from_le_bytes(b[12..16].try_into().unwrap());
                c.data_mut().materials.push((tex, rgba, b[18]));
                handle(&mut c, o)
            },
        )
        .unwrap();
    linker
        .func_wrap(
            w,
            "host_gpu_submit",
            |mut c: Caller<'_, Host>, p: i32, l: i32| {
                let b = bytes(&mut c, p, l);
                c.data_mut().packets.push(b);
                0
            },
        )
        .unwrap();
    let mut store = Store::new(&engine, host);
    store.set_fuel(u64::MAX).unwrap();
    let inst: Instance = linker.instantiate(&mut store, &module).expect("links");
    let init = inst.get_typed_func::<(), i32>(&mut store, "init").unwrap();
    assert_eq!(init.call(&mut store, ()).unwrap(), 0);
    (store, inst)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// (mesh, material, centre x, centre y, layer z, width, height) of each item.
fn items(packet: &[u8]) -> Vec<(u32, u32, f32, f32, f32, f32, f32)> {
    (0..u32_at(packet, 8) as usize)
        .map(|i| {
            let o = 184 + 48 * i;
            (
                u32_at(packet, o),
                u32_at(packet, o + 4),
                f32_at(packet, o + 8),
                f32_at(packet, o + 12),
                f32_at(packet, o + 16),
                f32_at(packet, o + 36),
                f32_at(packet, o + 40),
            )
        })
        .collect()
}

#[test]
fn an_empty_frame_is_one_well_formed_packet_with_the_pixel_camera_and_headlight() {
    let h = run(&world(""), vec![], 1);
    assert_eq!(h.packets.len(), 1);
    let p = &h.packets[0];
    assert_eq!(p.len(), 184 + 32, "header and one light, no items");
    assert_eq!(
        u32_at(p, 4) as usize,
        p.len(),
        "Header.size is the packet length"
    );
    assert_eq!((u32_at(p, 8), u32_at(p, 12)), (0, 1), "no items, one light");
    // x in [0, 800] and y in [0, 600] (down) map onto [-1, 1] x [1, -1]
    assert_eq!(
        (f32_at(p, 112), f32_at(p, 132)),
        (2.0 / 800.0, -2.0 / 600.0)
    );
    assert_eq!((f32_at(p, 160), f32_at(p, 164)), (-1.0, 1.0));
    // the headlight: directional, white, straight into the screen
    assert_eq!((u32_at(p, 184), u32_at(p, 188)), (1, 0xffff_ffff));
    assert_eq!(
        (f32_at(p, 192), f32_at(p, 196), f32_at(p, 200)),
        (0.0, 0.0, -1.0)
    );
}

#[test]
fn a_panel_is_four_edges_and_a_fill_at_pixel_positions_in_rgba8() {
    let h = run(
        &world("    panel(20, 20, 300, 120, 0x20242c, 0xc9b37e, 2, 0)"),
        vec![],
        1,
    );
    let it = items(&h.packets[0]);
    assert_eq!(it.len(), 5);
    let geo: Vec<_> = it.iter().map(|i| (i.2, i.3, i.5, i.6)).collect();
    assert_eq!(
        geo,
        vec![
            (170.0, 21.0, 300.0, 2.0),
            (170.0, 139.0, 300.0, 2.0),
            (21.0, 80.0, 2.0, 116.0),
            (319.0, 80.0, 2.0, 116.0),
            (170.0, 80.0, 296.0, 116.0),
        ]
    );
    // colours are bytes R, G, B, A: 0xRRGGBB 0xc9b37e is rgba8 0xff7eb3c9
    assert_eq!(h.materials, vec![(0, 0xff7e_b3c9, 0), (0, 0xff2c_2420, 0)]);
    assert_eq!(h.meshes, 1, "every box is the one unit quad");
}

#[test]
fn text_is_one_masked_glyph_per_character_on_one_atlas() {
    let h = run(
        &world("    let x = draw_int(-305, 40, 40, 3, 0xf3ecd8, 1)"),
        vec![],
        1,
    );
    let it = items(&h.packets[0]);
    assert_eq!(it.len(), 4, "-305 is four glyphs");
    for (k, i) in it.iter().enumerate() {
        assert_eq!((i.2, i.3), (40.0 + 18.0 * k as f32 + 9.0, 52.0), "cell {k}");
        assert_eq!((i.5, i.6), (18.0, 24.0), "6 x 8 cell at scale 3");
        assert!(i.4 > 0.0, "layer 1 is in front of layer 0");
    }
    assert_eq!(h.textures.len(), 1, "one atlas");
    assert_eq!(h.meshes, 95, "a mesh per printable ASCII glyph");
    let atlas_handle = h.meshes as u32 + 1;
    assert_eq!(
        h.materials,
        vec![(atlas_handle, 0xffd8_ecf3, 1)],
        "alpha mask in the text colour"
    );
}

#[test]
fn the_atlas_holds_the_public_domain_5x7_glyphs() {
    let h = run(
        &world("    let x = draw_int(4, 0, 0, 1, 0xffffff, 1)"),
        vec![],
        1,
    );
    let t = &h.textures[0];
    // 4 x 4 texels per font pixel, so the host's linear filtering only rounds
    // a quarter of a font pixel at each corner.
    assert_eq!((u32_at(t, 8), u32_at(t, 12), u32_at(t, 16)), (384, 192, 1));
    assert_eq!(t.len(), 24 + 384 * 192 * 4);
    let cell = (b'4' - 32) as usize;
    let on = |r: usize, c: usize| {
        t[24 + (((cell / 16) * 32 + r) * 384 + (cell % 16) * 24 + c) * 4 + 3] == 255
    };
    let rows: Vec<String> = (0..8)
        .map(|r| {
            (0..6)
                .map(|c| if on(r * 4, c * 4) { '#' } else { '.' })
                .collect()
        })
        .collect();
    assert_eq!(
        rows,
        ["..#...", ".##...", "#.#...", "####..", "..#...", "..#...", "......", "......"]
    );
    // Every glyph texel is opaque white (on) or white with alpha 0 (off), so
    // the host's filtering never darkens an edge. Cell 95 holds no glyph
    // (codes 32..=126 fill cells 0..=94) and stays zero.
    for (i, px) in t[24..].chunks(4).enumerate() {
        let v = u32::from_le_bytes(px.try_into().unwrap());
        let cell = (i / 384) / 32 * 16 + (i % 384) / 24;
        if cell == 95 {
            assert_eq!(v, 0, "unused cell texel {i}");
        } else {
            assert!(v == 0xffff_ffff || v == 0x00ff_ffff, "texel {i}: {v:#x}");
        }
    }
    if let Ok(p) = std::env::var("DOL_ATLAS_DUMP") {
        std::fs::write(p, t).unwrap();
    }
    // every texel of a font pixel agrees
    for r in 0..32 {
        for c in 0..24 {
            assert_eq!(on(r, c), on(r / 4 * 4, c / 4 * 4), "texel ({r}, {c})");
        }
    }
}

const BUTTON: &str =
    "    if hit_rect(20, 20, 300, 120) == 1 {\n        quad(0, 0, 1, 1, 0xffffff, 0)\n    }";

#[test]
fn a_primary_press_inside_the_rectangle_is_a_hit() {
    let h = run(&world(BUTTON), vec![(4, 0, 100, 60)], 1);
    assert_eq!(items(&h.packets[0]).len(), 1);
}

#[test]
fn other_events_and_presses_outside_or_on_the_far_edge_are_not_hits() {
    for ev in [
        vec![],
        vec![(4, 2, 100, 60)],                  // secondary button
        vec![(3, 0, 100, 60), (5, 0, 100, 60)], // move, release
        vec![(4, 0, 320, 60)],                  // x == x + w: outside, the rectangle is [x, x + w)
        vec![(4, 0, 100, 140)],                 // y == y + h
        vec![(4, 0, 19, 60)],
    ] {
        let h = run(&world(BUTTON), ev.clone(), 1);
        assert_eq!(items(&h.packets[0]).len(), 0, "{ev:?}");
    }
}

#[test]
fn a_click_counts_in_its_own_frame_only() {
    let h = run(&world(BUTTON), vec![(4, 0, 100, 60)], 2);
    assert_eq!(items(&h.packets[0]).len(), 1);
    assert_eq!(items(&h.packets[1]).len(), 0);
}

#[test]
fn later_frames_create_no_gpu_resources() {
    let body = "    panel(20, 20, 300, 120, 0x20242c, 0xc9b37e, 2, 0)\n    let x = draw_int(42, 40, 40, 3, 0xf3ecd8, 1)";
    let one = run(&world(body), vec![], 1);
    let three = run(&world(body), vec![], 3);
    assert_eq!(three.packets.len(), 3);
    assert_eq!(
        (three.meshes, three.textures.len(), three.materials.len()),
        (one.meshes, one.textures.len(), one.materials.len())
    );
    assert_eq!(
        items(&three.packets[2]),
        items(&one.packets[0]),
        "the same frame draws the same items"
    );
}

#[test]
fn the_font_module_is_generated_and_complete() {
    let font = FONT;
    assert!(font.contains("GENERATED by worlds/lib/ui/gen-font.mjs"));
    assert!(font.contains("Public domain"));
    assert_eq!(font.matches("    mem_store_i64(t + ").count(), 95);
}

#[test]
fn every_triangle_faces_the_camera_after_the_y_down_projection() {
    // The hosts cull back faces (counter-clockwise is front), and the pixel
    // projection flips y, so the meshes are wound clockwise in y-down space.
    let h = run(&world("    panel(20, 20, 300, 120, 0x20242c, 0xc9b37e, 2, 0)\n    let x = draw_int(42, 40, 40, 3, 0xf3ecd8, 1)"), vec![], 1);
    assert_eq!(h.windings.len(), 2 * 96, "two triangles per mesh");
    assert!(
        h.windings.iter().all(|a| *a > 0.0),
        "{:?}",
        h.windings.iter().filter(|a| **a <= 0.0).count()
    );
}

/// A world that runs frame_ticks() ticks per frame and draws its tick count.
const CLOCKED: &str = "    let n = frame_ticks()\n    let i = 0\n    while i < n {\n        TICK = TICK + 1\n        i = i + 1\n    }\n    let x = draw_int(TICK, 0, 0, 1, 0xffffff, 1)";

fn ticks_drawn(h: &Host) -> Vec<usize> {
    h.packets.iter().map(|p| items(p).len()).collect()
}

#[test]
fn frame_ticks_runs_60_ticks_per_second_of_host_clock() {
    // 50 ms per frame: 3 ticks a frame at 60 Hz, none on the first frame
    // (it only starts the clock). TICK is drawn, so its digit count shows it.
    let h = run_clocked(&world(CLOCKED), vec![], 5, 50_000);
    assert_eq!(ticks_drawn(&h), vec![1, 1, 1, 1, 2], "0, 3, 6, 9, 12");
}

#[test]
fn frame_ticks_never_runs_more_than_four_ticks_in_one_frame() {
    // A one-second stall must not run 60 ticks at once.
    let h = run_clocked(&world(CLOCKED), vec![], 3, 1_000_000);
    assert_eq!(
        ticks_drawn(&h),
        vec![1, 1, 1],
        "0, 4, 8: at most four per frame"
    );
}

#[test]
fn building_the_atlas_and_drawing_stay_well_inside_the_fuel_budget() {
    // Spirits run with fuel 50_000_000 (manifest [resources]); the first
    // frame builds the atlas and 96 meshes, later frames only draw.
    let body = "    panel(20, 20, 300, 120, 0x20242c, 0xc9b37e, 2, 0)\n    let x = draw_int(1234567890, 40, 40, 3, 0xf3ecd8, 1)";
    let (_, used) = run_metered(&world(body), vec![], 2, 0);
    eprintln!("fuel per frame: {used:?}");
    // The atlas fill is two 8-byte stores per texel row of a font pixel:
    // ~0.72M here (wasmtime fuel), down from ~2.84M with one store per texel.
    assert!(used[0] < 1_000_000, "first frame {}", used[0]);
    assert!(used[1] < 200_000, "later frame {}", used[1]);
}

#[test]
fn only_what_the_world_uses_is_compiled() {
    // A world that imports only boxes gets no text atlas, no glyph meshes and
    // no texture import: the resolver merges the imported items and what
    // they need, nothing else.
    let only = |imports: &str, body: &str| {
        world(body).replacen(
            "use ui.box.{ quad, panel }\nuse ui.text.{ draw_int }\nuse ui.hit.{ hit_rect }",
            imports,
            1,
        )
    };
    let boxes = only("use ui.box.{ quad }", "    quad(0, 0, 10, 10, 0xffffff, 0)");
    let text = only(
        "use ui.text.{ draw_int }",
        "    let x = draw_int(7, 0, 0, 1, 0xffffff, 1)",
    );
    assert_ne!(boxes, world(""), "the import lines were replaced");
    let engine = Engine::default();
    let imports = |src: &str| -> Vec<String> {
        Module::new(&engine, compile(src))
            .unwrap()
            .imports()
            .map(|i| i.name().to_string())
            .collect()
    };
    assert!(!imports(&boxes).contains(&"host_gpu_create_texture".to_string()));
    assert!(imports(&text).contains(&"host_gpu_create_texture".to_string()));
    assert!(compile(&boxes).len() < compile(&text).len());
    let h = run(&boxes, vec![], 1);
    assert_eq!((h.meshes, h.textures.len()), (1, 0));
}

#[test]
fn library_state_is_reached_only_through_its_functions() {
    // ADR-015: a module's sex vars are not importable.
    let src = world("").replacen(
        "use ui.hit.{ hit_rect }",
        "use ui.hit.{ hit_rect }\nuse ui.frame.{ UI_CLICKS }",
        1,
    );
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-lib-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("private-{}.dol", std::process::id()));
    std::fs::write(&path, src).unwrap();
    let err = resolve_file(&path)
        .map(|_| ())
        .expect_err("a sex var is not importable");
    let _ = std::fs::remove_file(&path);
    assert!(err.to_string().contains("UI_CLICKS"), "{err}");
}

/// A world importing the string and byte text functions as well (ADR-016).
fn text_world(body: &str) -> String {
    world(body).replacen(
        "use ui.text.{ draw_int }",
        "use ui.text.{ draw_int, draw_str, draw_bytes }",
        1,
    )
}

/// The mesh handle of a glyph in a world that draws only text: the 95
/// glyph meshes are the first resources created, in code order.
fn glyph(c: u8) -> u32 {
    u32::from(c) - 32 + 1
}

#[test]
fn draw_str_draws_what_draw_bytes_draws_for_the_same_bytes() {
    let label = "Tests pass";
    let by_str = run(
        &text_world(&format!(
            "    let x = draw_str(\"{label}\", 40, 40, 3, 0xf3ecd8, 1)"
        )),
        vec![],
        1,
    );
    let mut stores = String::from("    let p = mem_static(\"label\", 16, 8)\n");
    for (i, b) in label.bytes().enumerate() {
        stores += &format!("    mem_store_u8(p + {i}, {b})\n");
    }
    let by_bytes = run(
        &text_world(&format!(
            "{stores}    let x = draw_bytes(p, {}, 40, 40, 3, 0xf3ecd8, 1)",
            label.len()
        )),
        vec![],
        1,
    );
    let it = items(&by_str.packets[0]);
    assert_eq!(it, items(&by_bytes.packets[0]));
    let meshes: Vec<u32> = it.iter().map(|i| i.0).collect();
    let want: Vec<u32> = label.bytes().filter(|&b| b != b' ').map(glyph).collect();
    assert_eq!(meshes, want, "one glyph per byte, the space left out");
    assert_eq!(
        it[5].2,
        40.0 + 18.0 * 6.0 + 9.0,
        "'p' sits in cell 6, after the space"
    );
}

#[test]
fn draw_str_returns_the_x_after_the_text_and_draws_other_bytes_as_question_marks() {
    // "é!" is three UTF-8 bytes: C3 A9 21. Each byte is one cell; the two
    // bytes outside printable ASCII draw as '?'. 10 + 3 cells x 6 x 2 = 46,
    // which draw_int then writes at y 100.
    let h = run(
        &text_world(
            "    let x = draw_str(\"é!\", 10, 0, 2, 0xffffff, 1)\n    let y = draw_int(x, 0, 100, 1, 0xffffff, 1)",
        ),
        vec![],
        1,
    );
    let meshes: Vec<u32> = items(&h.packets[0]).iter().map(|i| i.0).collect();
    assert_eq!(
        meshes,
        [
            glyph(b'?'),
            glyph(b'?'),
            glyph(b'!'),
            glyph(b'4'),
            glyph(b'6')
        ]
    );
}

#[test]
fn an_empty_string_draws_nothing_and_returns_x() {
    let h = run(
        &text_world(
            "    let x = draw_str(\"\", 7, 0, 3, 0xffffff, 1)\n    let y = draw_int(x, 0, 100, 1, 0xffffff, 1)",
        ),
        vec![],
        1,
    );
    let meshes: Vec<u32> = items(&h.packets[0]).iter().map(|i| i.0).collect();
    assert_eq!(meshes, [glyph(b'7')], "only draw_int's 7");
}

#[test]
fn a_label_costs_little_fuel_after_the_first_frame() {
    let (_, used) = run_metered(
        &text_world(
            "    let x = draw_str(\"Publish when every item is done\", 40, 40, 3, 0x1d2b4f, 1)",
        ),
        vec![],
        3,
        0,
    );
    assert!(used[2] < 200_000, "a 31-byte label used {} fuel", used[2]);
}

fn call_i32(s: &mut Store<Host>, i: &Instance, name: &str, args: &[i32]) -> i32 {
    let f = i
        .get_func(&mut *s, name)
        .unwrap_or_else(|| panic!("no {name}"));
    let args: Vec<wasmtime::Val> = args.iter().map(|a| wasmtime::Val::I32(*a)).collect();
    let mut out = [wasmtime::Val::I32(0)];
    f.call(&mut *s, &args, &mut out).unwrap();
    out[0].unwrap_i32()
}

/// RFC 0009 restore into a fresh instance, on a host that knows none of the
/// parent's GPU handles and whose clock reads earlier than the parent's. The
/// library's handle caches and clock are presentation state: a world that
/// calls `ui_restored()` from its `restored()` rebuilds them and draws, and
/// its ticks keep coming.
#[test]
fn after_a_restore_ui_restored_rebuilds_gpu_resources_and_the_clock() {
    let src = world(CLOCKED).replace(
        "use ui.text.{ draw_int }",
        "use ui.text.{ draw_int, ui_restored }",
    ) + "sex fun restored() {\n    ui_restored()\n}\n";
    let wasm = compile(&src);
    let parent_host = Host {
        now_us: 1_000_000_000_000,
        step_us: 16_667,
        ..Host::default()
    };
    let (mut a, ia) = start(&wasm, parent_host);
    let frame = ia.get_typed_func::<(), i32>(&mut a, "frame").unwrap();
    for _ in 0..30 {
        assert_eq!(frame.call(&mut a, ()).unwrap(), 0);
    }
    let len = call_i32(&mut a, &ia, "snapshot", &[]) as usize;
    let at = call_i32(&mut a, &ia, "snapshot_ptr", &[]) as usize;
    let mem = ia.get_memory(&mut a, "memory").unwrap();
    let snap = mem.data(&a)[at..at + len].to_vec();
    let tick = |s: &mut Store<Host>, i: &Instance| {
        let f = i.get_typed_func::<(), i64>(&mut *s, "world_tick").unwrap();
        f.call(&mut *s, ()).unwrap()
    };
    let parent_ticks = tick(&mut a, &ia);
    assert!(parent_ticks > 20);

    // A fresh host: handles from 1 again, and a clock that starts at 0.
    let fresh = Host {
        step_us: 16_667,
        ..Host::default()
    };
    let (mut b, ib) = start(&wasm, fresh);
    let to = call_i32(&mut b, &ib, "scratch_ptr", &[len as i32]) as usize;
    let mem = ib.get_memory(&mut b, "memory").unwrap();
    mem.data_mut(&mut b)[to..to + len].copy_from_slice(&snap);
    assert_eq!(call_i32(&mut b, &ib, "restore", &[len as i32]), 0);
    let frame = ib.get_typed_func::<(), i32>(&mut b, "frame").unwrap();
    for _ in 0..60 {
        assert_eq!(frame.call(&mut b, ()).unwrap(), 0);
    }
    let ticks = tick(&mut b, &ib);
    let h = b.into_data();
    assert_eq!(
        h.textures.len(),
        1,
        "the restored instance builds its own atlas"
    );
    assert!(h.meshes > 0 && !h.materials.is_empty());
    assert_eq!(h.packets.len(), 60);
    for p in &h.packets {
        let it = items(p);
        assert!(!it.is_empty(), "every frame draws");
        for (mesh, material, ..) in it {
            assert!(mesh >= 1 && mesh <= h.next, "mesh {mesh} is this host's");
            assert!(
                material >= 1 && material <= h.next,
                "material {material} is this host's"
            );
        }
    }
    assert!(
        ticks >= parent_ticks + 55,
        "ticks keep coming after the restore: {parent_ticks} then {ticks}"
    );
}

/// A host clock that goes back (a new host, or a reset monotonic source)
/// counts as no time passing; it does not stall frame_ticks until the clock
/// catches up again.
#[test]
fn frame_ticks_survives_a_clock_that_goes_back() {
    let host = Host {
        now_us: 1_000_000_000,
        step_us: 16_667,
        ..Host::default()
    };
    let (mut s, i) = start(&compile(&world(CLOCKED)), host);
    let frame = i.get_typed_func::<(), i32>(&mut s, "frame").unwrap();
    let tick = i.get_typed_func::<(), i64>(&mut s, "world_tick").unwrap();
    for _ in 0..10 {
        frame.call(&mut s, ()).unwrap();
    }
    let before = tick.call(&mut s, ()).unwrap();
    s.data_mut().now_us = 0;
    for _ in 0..60 {
        frame.call(&mut s, ()).unwrap();
    }
    assert!(tick.call(&mut s, ()).unwrap() >= before + 55);
}
