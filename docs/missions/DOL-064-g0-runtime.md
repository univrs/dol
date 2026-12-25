# DOL-064 G0: runtime inventory and the UI library proposal

The runtime half of G0 for [MISSION64](../MISSION64.md). The commits it was read at are in [mission.lock.md](mission.lock.md). Everything here was read from code; nothing was built or run for it, so every gate stays NOT RUN.

**Decision recorded (Ardeshir, 2026-12-24):** the checklist is drawn by a reusable DOL UI library (option A below). It uses only the frozen world ABI and sits outside the 64-line budget. `checklist.dol` imports it with `use`.

## 1. What the checklist needs from the runtime

- Draw boxes (card, toggles, progress bar, button) and text (title, four labels, "n of 4", "Publish"/"Published").
- Take pointer clicks and map them to items and the button.
- Know the canvas size, so it can lay out in pixels.
- Commit state on ticks, so laws are checked at the transition boundary (L1–L6), and replay to the same hashes.

## 2. Inventory

| Need | Native: VUDO VM, `vudo run` | Browser: `/play`, `vudo serve`, shared host | Evidence |
| --- | --- | --- | --- |
| Meshes, textures, materials, destroy, submit (`host_gpu_*`) | Implemented | Implemented; WebGPU first, WebGL2 fallback | vudo `demos/_shared/vudo-host.js:877-885`, `gpu-webgpu.js:186-202`, `gpu-webgl2.js:121-134` |
| Alpha mask and blend | Not drawn (no window) | Drawn | `gpu-shaders.js:77`, `gpu-webgl2.js:214-223` |
| Text | **No ABI function** | **No ABI function** | `worlds/abi/vudo-world-v1.toml`: render is meshes, textures, materials only |
| Input events (`host_input_poll`) | Implemented; scripted input in `vudo run --script` | Keyboard, pointer, buttons, wheel; canvas-relative physical pixels | `vudo-world-v1.toml` `InputEvent`; `demos/_shared/browser-io.js:7-13, 87-89` |
| Canvas size (`host_surface_info`) | Implemented | Implemented, follows resize and devicePixelRatio | `SurfaceInfo` (width_px, height_px, scale_milli); `browser-io.js:72-78` |
| Interactive window | **None**: `--render` feeds a fake GPU, headless | Yes | vudo `vudo_cli/src/commands/run.rs:63-66` |
| Rule and norm events, replay, state hash | Implemented (V2, V3, L5) | Implemented (`/play` verifies and runs signed packages) | principle rooms, vudo#55 |
| Snapshot and restore (G4) | In dol, RFC 0009 (#143), for worlds that define `restored()` | Not wired into the player yet | dol `6fc15fd4` |

### Findings

1. **Interactive G3 runs in the browser.** The native VM has no window, so the one-command demo is `vudo serve` and a browser on localhost, or `/play` after publishing. Headless runs (`vudo run --script`, `vudo test`) carry the L1–L6 tests, including clicks as scripted input events.
2. **The ABI has no text.** Text has to be drawn from a glyph texture (option A). Adding a text capability would change the frozen ABI (option C, rejected).
3. **Lighting is host-fixed.** Colour = material × (host ambient + world lights), then tone-mapped (`gpu-shaders.js:107-113`). Flat UI quads stay even only if the library adds one directional light along the view direction. Exact brand colours are not guaranteed. No "unlit" material exists; adding one would be an ABI change, and the mission does not need it.
4. **The browser samples textures with linear filtering** (`gpu-webgpu.js:127`). A bitmap font stays crisp only when drawn at whole-number scales of its pixel size; the library picks the scale from `host_surface_info`.
5. **Pointer and layout units agree.** Both are physical pixels, so with an orthographic projection set in pixels, hit-testing is a plain rectangle test with no conversion.

## 3. The reference: Blood's checklist

anomalyco/blood `pkg/ui/examples/checklist.blood` at `10f7fb7393`, 64 lines.

- Almost all of its UI is a reusable library: `ui.View` (immediate-mode layout with `col`, `row`, `text`, `rect`), `ui.Style`, `ui.Theme.dark()`, and `ui.kit.switch` / `ui.kit.button`. The app holds state, a message enum, `draw` and `on`. Option A has the same split.
- **It differs from DOL-064 in two places:**
  - a toggle after publishing sets `published = false`, where L4 forbids mutating a published checklist;
  - Publish is refused only by disabling the button (`disabled: done < 4 || s.published`), while MISSION64 §3 requires the guard at the transition itself.
- So a like-for-like comparison is the UI and the line count. The laws are where DOL adds what Blood does not check.

## 4. Proposal: the `ui` library (option A)

Location: `worlds/lib/ui/` in dol, found by the `use` resolution the DOL session is implementing. Paths are dotted, braces only, and the second place searched is `<repo>/worlds/lib`. It is generic: it holds no checklist state, item names or publication policy (MISSION64 §4).

| Module | Gives | Built on |
| --- | --- | --- |
| `ui.frame` | `begin_frame`, `submit_frame`: orthographic projection in pixels from `host_surface_info`, one headlight, clear colour | `host_surface_info`, `host_gpu_submit` |
| `ui.box` | `quad`, `panel`: solid or bordered rectangles, one shared unit mesh, scaled per item | `host_gpu_create_mesh`, `host_gpu_create_material` |
| `ui.text` | `glyph_atlas`, `draw_text`, `text_width`: an ASCII bitmap font in one RGBA texture, a quad per glyph, alpha mask | `host_gpu_create_texture`, `host_gpu_create_material` |
| `ui.hit` | `hit_rect`: has a button press landed in a rectangle this frame | `host_input_poll` events, already polled by the world |

A widget kit (`ui.kit`: toggle, button, progress bar) can come after these four, if `checklist.dol` is over budget without it. Like Blood's `ui.kit`, it would stay generic.

### Questions for the language side (DOL session, its G0)

- Can a DOL module hold the font as a constant byte array, and pass a pointer to it to `host_gpu_create_texture`? If not, the atlas can be generated at `init` from a compact constant.
- `String` interpolation for "n of 4", or a small `ui.text` helper for numbers?
- How loops over a fixed-size item array lower to WASM.

### Not in this proposal

- New ABI functions;
- a native window;
- changes to the browser host. It already implements everything the four modules use.

## 5. G0 status (runtime half)

| Item | Status | Evidence |
| --- | --- | --- |
| Pin commits and toolchain | PASS | [mission.lock.md](mission.lock.md) |
| Inspect the Blood reference | PASS | §3 |
| Runtime capability inventory | PASS (read from code) | §2 |
| Reproducible baseline build | PASS | [evidence/g0-baseline.md](evidence/g0-baseline.md): vudo builds, 8/8 demos and drift checks pass at the locked commits |
| Unsupported features and blockers | Listed | §2 findings; the `use` exception is on the language side |
