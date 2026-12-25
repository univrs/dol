//! `ui.kit` (MISSION64 G3), tested from outside: layout slots, buttons and
//! toggles drawn and hit-tested as the module's documented contract says.
//! Expected values come from that contract (agreed 2026-12-24), never from
//! the compiler or the module's own code:
//!
//! * `column(x, y, w, h, gap)` / `row(…)` lay out w × h slots down / across,
//!   `gap` apart; `slot_x()`, `slot_y()` give the current slot; `skip()`
//!   moves past one; each component draws in the current slot, then advances.
//! * `button(label, enabled)`: a panel over the slot (edge 0xc9b37e, width 2,
//!   layer 1); fill 0x1d2b4f and text 0xf7e7ce when enabled, fill 0xd9d6cf and
//!   text 0x8a877f when not; text at x + 2h/5, centred vertically, scale
//!   max(1, h/16), layer 2. Returns the hit over the slot, enabled or not.
//! * `toggle(label, on)`: an ivory (0xfffdf6) panel over the slot; a box of
//!   side h/2 at (x + h/4, y + h/4) edged navy, layer 2; when on, a navy quad
//!   of side h/4 centred in the box, layer 3; the label at x + h, layer 2.
//!   Returns the hit over the slot.
#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store};

const KIT: &str = include_str!("../worlds/lib/ui/kit.dol");

const EDGE: u32 = 0xc9b37e;
const NAVY: u32 = 0x1d2b4f;
const CREAM: u32 = 0xf7e7ce;
const MUTED_FILL: u32 = 0xd9d6cf;
const MUTED_TEXT: u32 = 0x8a877f;
const IVORY: u32 = 0xfffdf6;
/// A colour no component uses: tests draw a marker quad in it on a hit.
const MARKER: u32 = 0x00ff00;

/// The rgba8 value the library gives a 0xRRGGBB colour (bytes R, G, B, A).
fn rgba(rgb: u32) -> u32 {
    0xff00_0000 | (rgb & 0xff) << 16 | (rgb & 0xff00) | (rgb >> 16 & 0xff)
}

/// A world whose frame() runs `body` between begin_frame and submit_frame.
fn world(body: &str) -> String {
    format!(
        "use ui.frame.{{ begin_frame, submit_frame }}\n\
         use ui.box.{{ quad }}\n\
         use ui.kit.{{ column, row, slot_x, slot_y, skip, button, toggle }}\n\n\
         sex var TICK: i64 = 0\nsex fun init() -> i32 {{\n    return 0\n}}\n\
         sex fun tick() -> i32 {{\n    TICK = TICK + 1\n    return 0\n}}\n\
         sex fun frame() -> i32 {{\n    begin_frame()\n{body}\n    submit_frame()\n    return 0\n}}\n\
         sex fun world_tick() -> i64 {{\n    return TICK\n}}\n"
    )
}

fn compile(src: &str) -> Vec<u8> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ui-kit-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "world-{}-{}.dol",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, src).unwrap();
    let file = resolve_file(&path).unwrap_or_else(|e| panic!("resolves: {e}"));
    let mut c = WasmCompiler::new().with_memory_pages(8);
    let wasm = c
        .compile_file(&file)
        .unwrap_or_else(|e| panic!("compiles: {e}"));
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    let _ = std::fs::remove_file(&path);
    wasm
}

#[derive(Default)]
struct Host {
    events: Vec<(u16, u32, i32, i32)>,
    /// rgba8 and alpha mode of each material, by handle.
    materials: HashMap<u32, (u32, u8)>,
    packets: Vec<Vec<u8>>,
    next: u32,
}

/// One drawn item: material colour (rgba8), alpha mode, centre x, y, z,
/// width, height.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Item {
    rgba: u32,
    alpha: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    h: f32,
}

fn mem(c: &mut Caller<'_, Host>) -> wasmtime::Memory {
    c.get_export("memory").unwrap().into_memory().unwrap()
}

fn put_u32(c: &mut Caller<'_, Host>, at: i32, v: u32) {
    let m = mem(c);
    m.data_mut(&mut *c)[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
}

fn bytes(c: &mut Caller<'_, Host>, p: i32, l: i32) -> Vec<u8> {
    let m = mem(c);
    m.data(&*c)[p as usize..(p + l) as usize].to_vec()
}

fn handle(c: &mut Caller<'_, Host>, out: i32) -> u32 {
    c.data_mut().next += 1;
    let h = c.data().next;
    put_u32(c, out, h);
    h
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

/// Runs `body` for one frame with these input events; returns the drawn
/// items and the fuel the frame used.
fn draw(body: &str, events: Vec<(u16, u32, i32, i32)>) -> (Vec<Item>, u64) {
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).unwrap();
    let module = Module::new(&engine, compile(&world(body))).expect("valid module");
    let mut linker = Linker::new(&engine);
    let w = "vudo_world_v1";
    linker
        .func_wrap(
            w,
            "host_surface_info",
            |mut c: Caller<'_, Host>, p: i32, _l: i32| {
                put_u32(&mut c, p + 8, 1280);
                put_u32(&mut c, p + 12, 720);
                0
            },
        )
        .unwrap();
    linker
        .func_wrap(w, "host_time_monotonic_us", |_: Caller<'_, Host>| -> i64 {
            0
        })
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
    for f in ["host_gpu_create_mesh", "host_gpu_create_texture"] {
        linker
            .func_wrap(w, f, |mut c: Caller<'_, Host>, _p: i32, _l: i32, o: i32| {
                handle(&mut c, o);
                0
            })
            .unwrap();
    }
    linker
        .func_wrap(
            w,
            "host_gpu_create_material",
            |mut c: Caller<'_, Host>, p: i32, l: i32, o: i32| {
                let b = bytes(&mut c, p, l);
                let h = handle(&mut c, o);
                c.data_mut().materials.insert(h, (u32_at(&b, 12), b[18]));
                0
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
    for i in module.imports() {
        assert_eq!(i.module(), w, "imports {}", i.name());
    }
    let mut store = Store::new(
        &engine,
        Host {
            events,
            ..Host::default()
        },
    );
    store.set_fuel(u64::MAX).unwrap();
    let inst = linker.instantiate(&mut store, &module).expect("links");
    let call = |store: &mut Store<Host>, name: &str| {
        inst.get_typed_func::<(), i32>(&mut *store, name)
            .unwrap()
            .call(&mut *store, ())
            .unwrap()
    };
    assert_eq!(call(&mut store, "init"), 0);
    let before = store.get_fuel().unwrap();
    assert_eq!(call(&mut store, "frame"), 0);
    let used = before - store.get_fuel().unwrap();
    let host = store.into_data();
    let p = &host.packets[0];
    let items = (0..u32_at(p, 8) as usize)
        .map(|i| {
            let o = 184 + 48 * i;
            let (rgba, alpha) = host.materials[&u32_at(p, o + 4)];
            Item {
                rgba,
                alpha,
                x: f32_at(p, o + 8),
                y: f32_at(p, o + 12),
                z: f32_at(p, o + 16),
                w: f32_at(p, o + 36),
                h: f32_at(p, o + 40),
            }
        })
        .collect();
    (items, used)
}

/// The opaque quads in this colour.
fn quads(items: &[Item], rgb: u32) -> Vec<Item> {
    items
        .iter()
        .copied()
        .filter(|i| i.rgba == rgba(rgb) && i.alpha == 0)
        .collect()
}

/// The glyphs (alpha-masked items) in this colour, left to right.
fn glyphs(items: &[Item], rgb: u32) -> Vec<Item> {
    let mut g: Vec<Item> = items
        .iter()
        .copied()
        .filter(|i| i.rgba == rgba(rgb) && i.alpha == 1)
        .collect();
    g.sort_by(|a, b| a.x.total_cmp(&b.x));
    g
}

/// The panel fill over a slot with a 2-pixel edge: centred, inset by the edge.
fn fill_of(x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
    (x + w / 2.0, y + h / 2.0, w - 4.0, h - 4.0)
}

fn geom(i: &Item) -> (f32, f32, f32, f32) {
    (i.x, i.y, i.w, i.h)
}

fn press(x: i32, y: i32) -> (u16, u32, i32, i32) {
    (4, 0, x, y)
}

#[test]
fn kit_is_generic() {
    // The kit knows nothing of any one app (MISSION64 G3, the maintainer's
    // brief): no checklist state, no publish rule.
    let code: String = KIT
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for word in ["checklist", "publish", "item", "done_count"] {
        assert!(!code.contains(word), "ui.kit code mentions {word:?}");
    }
    assert!(KIT.contains("module ui.kit"));
    for import in KIT.lines().filter(|l| l.starts_with("use ")) {
        assert!(import.starts_with("use ui."), "{import}");
    }
}

#[test]
fn a_column_stacks_slots_down_with_the_gap() {
    let (it, _) = draw(
        "    column(40, 80, 400, 48, 12)\n    let a = toggle(\"A\", false)\n    let b = toggle(\"B\", false)\n    let c = toggle(\"C\", false)",
        vec![],
    );
    // Slot-wide fills only: the toggle's box may be filled ivory too.
    let fills: Vec<_> = quads(&it, IVORY)
        .iter()
        .filter(|i| i.w > 100.0)
        .map(geom)
        .collect();
    assert_eq!(
        fills,
        [80.0, 140.0, 200.0]
            .map(|y| fill_of(40.0, y, 400.0, 48.0))
            .to_vec()
    );
}

#[test]
fn a_row_places_slots_across_and_skip_leaves_one_empty() {
    let (it, _) = draw(
        "    row(10, 20, 100, 40, 5)\n    let a = button(\"A\", true)\n    skip()\n    let c = button(\"C\", true)",
        vec![],
    );
    let fills: Vec<_> = quads(&it, NAVY).iter().map(geom).collect();
    assert_eq!(
        fills,
        [
            fill_of(10.0, 20.0, 100.0, 40.0),
            fill_of(220.0, 20.0, 100.0, 40.0)
        ]
    );
}

#[test]
fn slot_x_and_slot_y_report_the_current_slot() {
    // A marker quad drawn at (slot_x(), slot_y()) after one button sits at
    // the second slot of the column.
    let (it, _) = draw(
        "    column(30, 50, 200, 40, 10)\n    let a = button(\"A\", true)\n    quad(slot_x(), slot_y(), 10, 10, 0x00ff00, 5)",
        vec![],
    );
    let m: Vec<_> = quads(&it, MARKER).iter().map(geom).collect();
    assert_eq!(m, [(35.0, 105.0, 10.0, 10.0)]);
}

#[test]
fn an_enabled_button_is_navy_with_cream_text_placed_and_scaled_by_its_height() {
    // h = 40: text at x + 16, scale 2 (40 / 16), 16 px tall, so its top is
    // at y + 12. A glyph's centre is 3 x 4 font pixels into its cell.
    let (it, _) = draw(
        "    column(100, 200, 300, 40, 0)\n    let a = button(\"Go\", true)",
        vec![],
    );
    assert_eq!(
        quads(&it, NAVY).iter().map(geom).collect::<Vec<_>>(),
        [fill_of(100.0, 200.0, 300.0, 40.0)]
    );
    assert_eq!(quads(&it, EDGE).len(), 4, "a 4-edge border");
    let g = glyphs(&it, CREAM);
    assert_eq!(g.len(), 2, "two glyphs: G, o");
    assert_eq!((g[0].x, g[0].y), (116.0 + 6.0, 212.0 + 8.0));
    assert_eq!((g[0].w, g[0].h), (12.0, 16.0), "scale 2");
    assert_eq!(g[1].x, g[0].x + 12.0);
    let fill = quads(&it, NAVY)[0];
    assert!(fill.z > 0.0 && g[0].z > fill.z, "text over the fill");
    assert!(quads(&it, MUTED_FILL).is_empty() && glyphs(&it, MUTED_TEXT).is_empty());
}

#[test]
fn a_disabled_button_is_muted_and_a_tiny_one_keeps_scale_one() {
    let (it, _) = draw(
        "    column(0, 0, 120, 12, 0)\n    let a = button(\"No\", false)",
        vec![],
    );
    assert_eq!(quads(&it, MUTED_FILL).len(), 1);
    assert!(quads(&it, NAVY).is_empty() && glyphs(&it, CREAM).is_empty());
    let g = glyphs(&it, MUTED_TEXT);
    assert_eq!(g.len(), 2);
    assert_eq!(
        (g[0].w, g[0].h),
        (6.0, 8.0),
        "h 12 / 16 rounds to 0: scale 1"
    );
}

#[test]
fn a_button_reports_a_click_inside_its_slot_enabled_or_not() {
    let body = |enabled: &str| {
        format!(
            "    column(100, 200, 300, 40, 0)\n    if button(\"Go\", {enabled}) == 1 {{\n        quad(0, 0, 10, 10, 0x00ff00, 5)\n    }}"
        )
    };
    for enabled in ["true", "false"] {
        let hit = |x, y| !quads(&draw(&body(enabled), vec![press(x, y)]).0, MARKER).is_empty();
        assert!(hit(100, 200), "{enabled}: top-left pixel");
        assert!(hit(399, 239), "{enabled}: bottom-right pixel");
        assert!(!hit(400, 220), "{enabled}: right of the slot");
        assert!(!hit(250, 240), "{enabled}: below the slot");
        assert!(!hit(99, 220), "{enabled}: left of the slot");
    }
}

#[test]
fn a_toggle_shows_its_state_in_a_box_and_puts_the_label_after_it() {
    // Slot (40, 80, 400 x 48): box side 24 at (52, 92), centre (64, 104);
    // the on mark is 12 x 12 at that centre; the label starts at x 88.
    let body =
        |on: &str| format!("    column(40, 80, 400, 48, 0)\n    let t = toggle(\"Ship it\", {on})");
    let (off, _) = draw(&body("false"), vec![]);
    let (on, _) = draw(&body("true"), vec![]);
    let marks = |it: &[Item]| -> Vec<(f32, f32, f32, f32)> {
        quads(it, NAVY)
            .iter()
            .filter(|i| i.w == i.h && i.w > 4.0)
            .map(geom)
            .collect()
    };
    assert_eq!(marks(&off), [], "off: no mark");
    assert_eq!(
        marks(&on),
        [(64.0, 104.0, 12.0, 12.0)],
        "on: one centred mark"
    );
    let mark = quads(&on, NAVY).into_iter().find(|i| i.w == 12.0).unwrap();
    let edges = quads(&on, NAVY).len() - 1;
    assert_eq!(edges, 4, "the box is edged navy");
    // The box's edges enclose exactly the 24 x 24 square at (52, 92).
    let boxed: Vec<_> = quads(&on, NAVY)
        .into_iter()
        .filter(|i| i.w != 12.0)
        .collect();
    let left = boxed
        .iter()
        .map(|i| i.x - i.w / 2.0)
        .fold(f32::MAX, f32::min);
    let top = boxed
        .iter()
        .map(|i| i.y - i.h / 2.0)
        .fold(f32::MAX, f32::min);
    let right = boxed
        .iter()
        .map(|i| i.x + i.w / 2.0)
        .fold(f32::MIN, f32::max);
    let bottom = boxed
        .iter()
        .map(|i| i.y + i.h / 2.0)
        .fold(f32::MIN, f32::max);
    assert_eq!((left, top, right, bottom), (52.0, 92.0, 76.0, 116.0));
    let panel = quads(&on, IVORY).into_iter().find(|i| i.w > 100.0).unwrap();
    assert_eq!(geom(&panel), fill_of(40.0, 80.0, 400.0, 48.0));
    assert!(
        boxed[0].z > panel.z && mark.z > boxed[0].z,
        "panel, box, mark"
    );
    let label = glyphs(&on, NAVY);
    assert_eq!(label.len(), 6, "\"Ship it\" without the space");
    assert_eq!(label[0].x - label[0].w / 2.0, 88.0, "label starts at x + h");
}

#[test]
fn a_toggle_reports_a_click_inside_its_slot_only() {
    let body = "    column(40, 80, 400, 48, 12)\n    let a = toggle(\"A\", false)\n    if toggle(\"B\", true) == 1 {\n        quad(0, 0, 10, 10, 0x00ff00, 5)\n    }";
    let hit = |x, y| !quads(&draw(body, vec![press(x, y)]).0, MARKER).is_empty();
    assert!(hit(41, 141), "inside the second slot");
    assert!(!hit(41, 100), "the first slot is not the second");
    assert!(!hit(41, 132), "in the gap");
    assert!(!hit(41, 188), "below the second slot");
}

#[test]
fn a_screen_of_components_stays_well_inside_the_fuel_budget() {
    let (_, used) = draw(
        "    column(40, 80, 400, 48, 12)\n    let a = toggle(\"Write the spec\", true)\n    let b = toggle(\"Build it\", false)\n    let c = toggle(\"Tests pass\", true)\n    let d = toggle(\"Ship it\", false)\n    let e = button(\"Publish\", false)",
        vec![],
    );
    // The first frame builds the text atlas; the world budget is 50M.
    assert!(used < 5_000_000, "first frame used {used}");
}
