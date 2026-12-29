# ui: a small 2D interface library for DOL worlds

The reusable UI library for [MISSION64](../../../docs/MISSION64.md) (DOL-064), option A in [DOL-064-g0-runtime.md](../../../docs/missions/DOL-064-g0-runtime.md) §4. It draws flat boxes and bitmap text and reads clicks. It uses only the frozen world ABI (`world.render.v1`, `world.input.v1`, `world.time.v1`, `host_surface_info`) and adds no host function.

It is generic: no checklist state, labels or publication policy lives here. Under the mission's line-count contract (MISSION64 §4) it is a disclosed dependency, not application lines.

## Modules

| Module | File | Gives |
| --- | --- | --- |
| `ui.frame` | `frame.dol` | `begin_frame()`, `submit_frame()`, `frame_ticks()`, `ui_width()`, `ui_height()` (canvas pixels), `ui_frame_restored()` |
| `ui.box` | `box.dol` | `quad(x, y, w, h, rgb, layer)`, `panel(x, y, w, h, fill, edge, bw, layer)`, `ui_box_restored()` |
| `ui.text` | `text.dol` | `draw_str(s, x, y, scale, rgb, layer)`, `draw_bytes(ptr, len, x, y, scale, rgb, layer)`, `draw_int(n, x, y, scale, rgb, layer)`, `text_width(len, scale)`, `ui_restored()` |
| `ui.hit` | `hit.dol` | `hit_rect(x, y, w, h)`: 1 if a primary-button press this frame lies in `[x, x+w) x [y, y+h)` |
| `ui.kit` | `kit.dol` | generic components: `column(x, y, w, h, gap)` and `row(…)` layouts, `button(label, enabled)` and `toggle(label, on)` widgets that take the next slot and return 1 on a click, `slot_x()`, `slot_y()`, `skip()`. `enabled` only changes the look: the click is reported, so the world's norms decide |
| `ui.font` | `font.dol` | the 5x7 glyph table, **generated** by `gen-font.mjs` from the public-domain X11 misc-fixed `5x7.bdf` |

Units are physical pixels with (0, 0) at the top left, the same as pointer events. Colours are `0xRRGGBB`. `layer` orders items front to back (higher is in front). Text cells are 6 x 8 font pixels at `scale` screen pixels each.

## A frame

```text
use ui.frame.{ begin_frame, submit_frame, frame_ticks }
use ui.box.{ panel }
use ui.text.{ draw_int }
use ui.hit.{ hit_rect }

sex fun frame() -> i32 {
    let n = frame_ticks()          // live play: the world runs its own 60 Hz ticks
    while n > 0 {
        step()
        n = n - 1
    }
    begin_frame()                  // canvas size, this frame's clicks, empty packet
    if hit_rect(40, 100, 420, 56) == 1 {
        ASK_TOGGLE = 1             // a request, applied by the next tick
    }
    panel(40, 100, 420, 56, 0xffffff, 0xc9b37e, 2, 1)
    let x = draw_int(COUNT, 40, 40, 4, 0x1d2b4f, 2)
    submit_frame()                 // camera, headlight, host_gpu_submit
    return 0
}
```

A click only asks. The world applies the request in its next tick through its actions and norms, so the guard is at the transition, never at the button (MISSION64 §3).

## Using it

- **Importing:** a world imports what it uses: `use ui.box.{ quad, panel }`, and so on (ADR-015). `dol compile` and `metadol::wasm::modules::resolve_file` find the modules under the nearest `worlds/lib`. Only imported items and what they need are compiled, so a world that draws no text carries no atlas.
- **Library state:** a module's state is reached through its functions, such as `ui_width()` and `ui_click_count()`, never its `sex var`s.
- **Memory:** the glyph atlas takes about 300 KB of static memory. Compile with `--memory-pages 8` (or `WasmCompiler::with_memory_pages(8)`).
- **Fuel:** the first frame builds the atlas and 96 meshes, about 0.72M fuel. Later frames cost about 6k plus the items drawn (`tests/ui_lib.rs`).
- **Strings:** `draw_str("Publish", …)` draws a string literal, one cell per UTF-8 byte (ADR-016); bytes outside printable ASCII draw as `?`. Centre it with `text_width(str_len(s), scale)`. `draw_bytes` draws bytes from memory, and `draw_int` numbers.

- **Snapshots (RFC 0009):** the library's GPU handle caches and its clock are presentation state that belongs to the host that ran the world. A world with snapshots calls `ui_restored()` from its `restored()`, so the next frame makes the atlas, meshes and materials on the new host and restarts the clock. A world without `ui.text` calls `ui_box_restored()`, or `ui_frame_restored()` if it only uses `ui.frame`. `frame_ticks` also treats a clock that goes back as no time passing.

## Host behaviour it relies on

These are checked in vudo `demos/_shared/`:
- **Back faces are culled** with counter-clockwise front faces. The y-down projection flips winding, so quads are wound clockwise in mesh space.
- **Lighting is host-fixed.** Colour = material x (ambient + lights), tone-mapped, so `submit_frame` adds one white headlight into the screen.
- **Textures are filtered linearly.** The atlas stores 4 x 4 texels per font pixel, so glyph corners stay square.

## Rebuilding the font

```sh
curl -sSfLO https://gitlab.freedesktop.org/xorg/font/misc-misc/-/raw/master/5x7.bdf
node worlds/lib/ui/gen-font.mjs 5x7.bdf > worlds/lib/ui/font.dol
```

The source BDF's SHA-256 is recorded in `font.dol`.
