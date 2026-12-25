# G3 evidence: the ui library in the browser player (interim)

**Result:** draws and takes a click in the real VUDO browser host. Run 2026-12-24 ~20:05 CST on GamezHub.

**What ran:**
- A demo world: a panel, a checkbox, the label "Tests pass", a 0/1 flag, and the tick count. A click on the row toggles the flag.
- It was compiled from `worlds/lib/ui/*.dol` plus the demo, joined because `use` is not resolved yet, with `dol compile --memory-pages 8 --deny-fallback` at branch `feat/dol-064-ui`.
- It was served by `vudo serve --wasm` (vudo `4abf481d`) on 127.0.0.1.
- Headless Chromium with WebGPU disabled, so the host used its WebGL2 backend. Headless WebGPU on this machine loses its device: principle_zero does the same, so it is not caused by this library.

**What it shows** (`g3-ui-lib-browser.png`, after one click on the row):
- the HUD tick advances (`frame_ticks`);
- the checkbox is filled and the flag reads 1 (`hit_rect` got the browser click through `host_input_poll`);
- glyphs have square corners (4 x 4 texel atlas).

**Not yet shown:**
- the checklist itself;
- laws L1–L6;
- a WebGPU run on a real GPU.

The label is written byte by byte in the demo, because DOL strings cannot be read in WASM yet (ADR-016).
