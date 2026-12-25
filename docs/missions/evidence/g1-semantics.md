# G1 evidence: checklist semantics and the laws L1–L6

**Result: PASS.** The compiler accepts `worlds/apps/checklist.dol`, and L1–L6 pass their positive and negative tests ([MISSION64](../../MISSION64.md) §6, G1). Run on 2026-12-24, 21:45–22:05 CST, on GamezHub.

## Who wrote what

The DOL owner wrote `worlds/apps/checklist.dol`. A separate session wrote `tests/checklist_laws.rs`, against an interface agreed before either was written, so neither side could fit a law to its own code. Both landed in #156.

## Commits and environment

| | |
| --- | --- |
| dol | `07ebae6cbc` (main, #156 merged) |
| `worlds/apps/checklist.dol` | 104 lines, sha256 `f64a29e3aed8d32b…` |
| `tests/checklist_laws.rs` | sha256 `cfe1930c955c0b9a…` |
| vudo (browser player) | `vudo serve` built at `4abf481d`, the G0 lock commit (`vudo version --full`: dol 0.9.0, vm 4abf481d) |
| Toolchain | rustc 1.99.1, node v22.22.0, wasmtime 36.0.25 (Cargo.lock), Linux 6.6.87.2 (WSL2) |
| CI for #156 | [CI](https://github.com/univrs/dol/actions/runs/51715184813), HIR CI and Local-First CI all succeeded; 22 checks green |

These are later than the G0 lock (`mission.lock.md`), as that file asks a gate to record.

## 1. Compile

```
dol compile --memory-pages 8 --deny-fallback worlds/apps/checklist.dol -o checklist.wasm
```

| What | Expected | Actual |
| --- | --- | --- |
| Accepted, no fallback | yes | yes (0.04 s, debug build) |
| WASM size | observation | 17,552 bytes, sha256 `9578cdf63c8ded68…` |
| Imports | frozen `vudo_world_v1` only | the 7 render, input and clock functions, plus `host_rule_check` |
| Generated internals exported (ADR-014) | none | none; `dol_rule.checklist.*` (5) and `dol_role.checklist.*` (2) only |

## 2. Law tests (positive)

```
cargo test --features wasm --test checklist_laws
```

12 passed, 0 failed (0.65 s test time; 57 s including the build). CI runs the same file in its WASM job.

| Test | Law | What it shows |
| --- | --- | --- |
| `checklist_compiles_within_the_frozen_abi` | G2 | imports limited to the frozen ABI; required exports present; no ADR-014 internals |
| `starts_empty_and_unpublished` | | nothing done, not published, rules hold, no refusals |
| `l1_item_ids_are_unique_nonzero_and_stable` | L1 | ids 101–104, 0 outside the range, unchanged by toggles and publication |
| `l2_done_count_equals_completed_items_in_every_state` | L2 | all 16 completion states, visited by a Gray-code walk |
| `l3_publication_needs_every_item_complete` | L3 | every incomplete state, the empty one included, is refused; a complete one publishes with one record (0x8005, subject 1, value [4, 4, 0]) |
| `l4_a_published_checklist_refuses_every_toggle` | L4 | each toggle after publication is refused |
| `l5_rejected_events_change_nothing` | L5 | outsiders (0, 2, −1, i64::MIN, i64::MAX) and unknown items (−1, 4, 104, i64::MAX, i64::MIN) are refused. Each refusal records one 0x8006 and leaves state, state hash, publication records and rules unchanged |
| `l6_repeated_publish_creates_one_publication` | L6 | publish attempts 2–5 return false; state and hash unchanged; exactly one publication record |
| `rules_are_checked_each_tick_and_never_broken` | L1–L4 as rules | ticks before and after publication; no 0x8001 |
| `the_same_events_give_the_same_hash` | | deterministic; the hash sees the items and the publication |
| `clicks_toggle_rows_and_publish` | G3 | clicks on the agreed rectangles toggle, uncheck and publish; an early Publish click is refused |
| `malformed_input_changes_nothing` | §9 | unknown kinds, button 2, releases, moves, off-canvas and edge presses, and claimed event counts of i32::MAX and u32::MAX. After 16 frames the hash equals that of a world given no input |

## 3. Negative tests: each law broken on purpose

```
python3 -I docs/missions/evidence/g1-mutants.py <dol checkout> [cargo target dir]
```

The script breaks `worlds/apps/checklist.dol` one law at a time and runs the law tests against each copy. Each broken copy fails the test named for its law:

| Broken copy | Result | Failing tests include |
| --- | --- | --- |
| L1: every id 101 | 9 failed | `l1_item_ids_…` (and the `unique_ids` rule fails everywhere) |
| L2: count skips item 3 | 9 failed | `l2_done_count_…` |
| L3: publish when incomplete | 3 failed | `l3_publication_…`, `l5_rejected_…` |
| L3: no publication record | 3 failed | `l3_publication_…`, `l6_repeated_…` |
| L4: toggles allowed after publication | 1 failed | `l4_a_published_…` |
| L5: outsiders may toggle | 1 failed | `l5_rejected_…` |
| L5: unknown items accepted | 1 failed | `l5_rejected_…` |
| L6: a second publish allowed | 2 failed | `l6_repeated_…` |
| Click: wrong row geometry | 1 failed | `clicks_toggle_…` |

## 4. In the browser player (supporting G3)

`vudo serve` served the compiled checklist, and headless Chromium played it (WebGL2 backend, as in [g3-ui-lib-browser.md](g3-ui-lib-browser.md)). `g1-checklist-play.mjs` clicked the agreed rectangles and read the world's own queries after each click. It keeps the instance by wrapping the page's `WebAssembly.instantiate`, which is test-only and leaves the world unchanged.

| Click | Items | Count | Published | Publications | Events |
| --- | --- | --- | --- | --- | --- |
| Publish, empty | 0000 | 0 | 0 | 0 | 1 refusal |
| Rows 0, 1, 2, 3 | 1111 | 4 | 0 | 0 | 1 refusal |
| Row 1 again | 1011 | 3 | 0 | 0 | 1 refusal |
| Publish, 3 of 4 | 1011 | 3 | 0 | 0 | 2 refusals |
| Row 1 | 1111 | 4 | 0 | 0 | 2 refusals |
| Publish, 4 of 4 | 1111 | 4 | 1 | 1 | 2 refusals, 1 publication |
| Row 0 after publication | 1111 | 4 | 1 | 1 | 3 refusals, 1 publication |
| Publish again | 1111 | 4 | 1 | 1 | 4 refusals, 1 publication |

No rule failed at any step. The screenshots are `g1-checklist-three-done.png` (row 102 unchecked, count 3) and `g1-checklist-published.png` (all four done, count 4, darker button).

To repeat: `vudo serve --path <dir> --wasm checklist.wasm --port <p>`, then `node g1-checklist-play.mjs <p> <out-prefix>` with Playwright on `NODE_PATH`.

## Not covered, and limits

- **Empty checklist as data:** the checklist has four fixed items, so a zero-item checklist can't be built at run time. The "nonempty" half of L3 is present in the `publish_ready` rule and the publish norm (`item_count() > 0`), but it is not executed.
- **Click test:** its last frame presses Publish and row 0 together. The checklist keeps one request per frame, so only Publish is applied there. L4 is covered directly by `l4_a_published_…`.
- **Labels:** rows show item ids, because a DOL string's bytes can't be read in WASM yet (ADR-016, awaiting approval). Publication is visible only as the darker button.
- **Budget:** the source is 104 lines against the 64-line budget, which is a G3 item.
- **Exports:** `use` resolution exports the merged library functions (35 of 67 exports). The DOL owner is following this up.
- **Not run:**
  - restart and replay (G4);
  - two nodes (G5);
  - a WebGPU run on a real GPU.
