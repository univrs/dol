# Phase 0 verification: DOL 0.8.3

This is the Phase 0 check from RFC 0.2.2 §24, run against `dol` 0.8.3 (tag `v0.8.3` = `698894c`). The probes ran at HEAD `811d0f8`, which has the same `src/`, `tests/` and `Cargo.toml` as the tag.

- The machine-readable results are in [`report.toml`](report.toml).
- The ABI source of truth is [`../../abi/vudo-world-v1.toml`](../../abi/vudo-world-v1.toml).
- Each report line cites a test. Run them with:

```bash
cargo test --features wasm --test worlds_p0_probes --test worlds_abi_source
```

`worlds_abi_source::p0_report_cites_only_existing_tests` fails if the report cites a test that does not exist. A `*_bug` test asserts today's wrong behavior, so it goes red once the compiler is fixed. When that happens, update the report.

**These tests are not in CI yet.** `ci.yml` runs only `wasm_execution` and `wasm_host_abi` with `--features wasm`, so CI needs to add these two `--test` targets.

## Summary

| # | Item | Status |
|---|------|--------|
| 1 | Pin commit | pass |
| 2 | crates.io / docs.rs timestamps | deferred (network) |
| 3 | f32/f64 on HIR and AST | partial |
| 4 | Emitter path per function | partial |
| 5 | Lists, tuples, closures, genes, host imports | partial |
| 6 | Allocator exhaustion / overflow | pass (B1, B2 fixed after the probe run) |
| 7 | Configurable heap / pages | partial (was **fail**; `with_memory_pages` and B3 fixed in RFC 0004 D2) |
| 8 | `host_time_now` unit / monotonicity | partial (wall-clock ns, not monotonic) |
| 9 | README `host_log` | pass |
| 10 | `host_network_recv` | pass |
| 11 | `init` / `tick` / `frame` exports | pass |
| 12 | Fuel per 60 Hz tick | deferred (needs vudo_vm) |
| 13 | Fixed-point primitives | partial |
| 14 | Limb byte order | pass |
| 15 | First ABI conformance report | partial |
| 16 | docs.rs fix | deferred (network) |

## What blocks Track B

1. **Memory safety (item 7).**
   - The heap is fixed at 1024..65536 in one page, and there is no build option to change it.
   - String literals over about 1 KiB overlap the heap.

   These break M5. No arena model can be built on top until they are fixed. Item 6 (B1, B2) is fixed; see "What works".
2. **Implicit allocation (item 5).** Each list, tuple, or capturing closure allocates on every evaluation, and nothing is ever freed. A per-tick use exhausts the 64 KiB heap after a few thousand ticks.
3. **No emitter report (item 4).** `hir_routed_functions()` shows which functions went through the HIR emitter, but the fallback reason is discarded, so the §19.2 report cannot be generated.
4. **Arithmetic gaps (items 3, 13).**
   - There are no `as` casts and no shift operators.
   - `i32` and `f32` are widened to 64 bits at the WASM level.
   - Several valid-looking sources compile to modules that fail validation: f32 or i32 parameters on the AST path, f32 gene-field reads, and a trailing `if`/`else` where both branches return. `compile_file` returns `Ok` for these modules anyway. (Update, RFC 0004 D2: i32 parameters are fixed (B5), and every emitted module is now validated, so the rest are compile errors (B7).)
5. **Host interaction.** A function that calls a host import goes through the AST emitter, and the AST emitter cannot emit lists or tuples. DOL also cannot reserve a buffer for `host_network_recv`.

## What works

- Allocation failure is defined (§6.5, B1 and B2 fixed). The allocator returns 0 for any request whose aligned end would exceed `HEAP_END` or wrap 2^32, and leaves `HEAP_BASE` unchanged. Every compiler-generated allocation (gene constructors, struct literals, lists, tuples, closure environments) traps with `unreachable` on null instead of writing through address 0. The host maps the trap to `RESOURCE_LIMIT`. Regression tests run in CI in `tests/wasm_execution.rs` (`mod allocation_failure`).

- f64 literals, arithmetic and comparisons are bit-exact on both emitters.
- i64 wraps, and signed division truncates toward zero. Both behave the same on HIR and AST, which is enough for Q16.16 if rescaling is frozen as truncating division.
- The 16 legacy `vudo` imports match the compiler table, the RFC, and the emitted imports exactly.
- The README `host_log` form and `host_network_recv` compile, link and run.
- `init`, `tick` and `frame` are exported and callable, and `sex var` state persists between calls.
- u64 limbs are stored little-endian in declaration order.

## Deferred

- Fuel and `host_time_now` behavior at runtime need the VUDO VM. The VM uses Wasmtime 27; this repo has Wasmtime 21.
- crates.io and docs.rs status need network access.
- §21.4 ABI items 3–10 (invalid pointers, stale handles, async lifecycle, and so on) need a host implementation of `vudo_world_v1`, and none exists yet.
