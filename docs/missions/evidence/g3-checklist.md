# G3 evidence: the interactive checklist (interim)

**Result: FAIL (interim).** The interaction half passes. The source budget fails at 111 lines against 64, and two product requirements in MISSION64 §3 are not visible yet. Run on 2026-12-24, 22:25–22:40 CST, on GamezHub. This file will be updated when those three items are done.

| G3 criterion ([MISSION64](../../MISSION64.md) §5) | Status |
| --- | --- |
| All toggles, count and Publish work | PASS |
| Invalid direct publish rejected | PASS |
| Source budget passes | FAIL: 111 lines against 64 |
| "Publish is enabled only when every item is complete" (§3) | OPEN: refused correctly, but the button looks the same when disabled |
| "Successful publication is visible" (§3) | OPEN: the only sign is a slightly darker button |

## Commits and environment

| | |
| --- | --- |
| dol | `71e4c7fd` (main, #161: item labels and the Publish caption) |
| `worlds/apps/checklist.dol` | 111 lines, sha256 `1844d6c837216863…` |
| WASM | `dol compile --memory-pages 8 --deny-fallback`: 17,904 bytes, sha256 `1deb44a12880786a…` |
| vudo (browser player) | `vudo serve` at `4abf481d` (the G0 lock) |
| Browser | headless Chromium (Playwright), WebGL2 backend, 950 × 534 canvas |
| Toolchain | as in [g1-semantics.md](g1-semantics.md) |

## What ran

`g3-checklist-play.mjs` plays the checklist through `vudo serve`. It clicks the agreed rectangles, and also calls the world's exports directly from the page, as any host or page script could. After each step it reads the world's own queries and log. It keeps the instance by wrapping the page's `WebAssembly.instantiate`, which is test-only and leaves the world unchanged.

No generated internals (`dol_action_body_*`, `dol_when_*`, …) are exported, so a page cannot bypass the norms.

| Step | Returns | Items | Count | Published | Publications | Refusals |
| --- | --- | --- | --- | --- | --- | --- |
| Direct `publish(1)`, empty | false | 0000 | 0 | 0 | 0 | 1 |
| Direct `publish(2)`, outsider | false | 0000 | 0 | 0 | 0 | 2 |
| Direct `toggle(1, 7)`, unknown item | false | 0000 | 0 | 0 | 0 | 3 |
| Direct `toggle(2, 0)`, outsider | false | 0000 | 0 | 0 | 0 | 4 |
| Click Publish, empty | | 0000 | 0 | 0 | 0 | 5 |
| Click rows 0, 1, 2, 3 | | 1111 | 4 | 0 | 0 | 5 |
| Click row 1 again | | 1011 | 3 | 0 | 0 | 5 |
| Click Publish, 3 of 4 | | 1011 | 3 | 0 | 0 | 6 |
| Click row 1 | | 1111 | 4 | 0 | 0 | 6 |
| Click Publish, 4 of 4 | | 1111 | 4 | **1** | **1** | 6 |
| Click row 0, published | | 1111 | 4 | 1 | 1 | 7 |
| Click Publish again | | 1111 | 4 | 1 | 1 | 8 |
| Direct `publish(1)` again | false | 1111 | 4 | 1 | 1 | 9 |
| Direct `toggle(1, 0)`, published | false | 1111 | 4 | 1 | 1 | 10 |

Each refusal is one VCIL `ACTION_REFUSED` (0x8006). The one publication is one observable (0x8005). No rule failed at any step.

The screenshots are `g3-checklist-three-done.png` ("Build it" unchecked, count 3) and `g3-checklist-published.png` (all done, count 4). The labels "Write the spec", "Build it", "Tests pass", "Ship it" and the "Publish" caption are drawn with `ui.text.draw_str` (ADR-016, #160).

To repeat: `vudo serve --path <dir> --wasm checklist.wasm --port <p>`, then `node g3-checklist-play.mjs <p> <out-prefix>` with Playwright on `NODE_PATH`.

## Open for G3

- **Budget:** 111 lines against 64. The DOL owner is shortening it.
- **Disabled state:** Publish should look disabled until every item is done.
- **Publication visible:** for example, a "Published" caption after publication.
- **Not run:** a WebGPU run on a real GPU; the headless runs here use the WebGL2 backend.
