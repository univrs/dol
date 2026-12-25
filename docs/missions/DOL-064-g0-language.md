# DOL-064 G0: language inventory and exceptions

The language half of [MISSION64](../MISSION64.md) G0, written by the DOL session. The runtime half is [DOL-064-g0-runtime.md](DOL-064-g0-runtime.md). Every claim below about what compiles is checked by `tests/mission64_g0.rs` or by an existing suite named here, at dol `493f1f14`.

## 1. Commands

```sh
cargo build --release --features vudo --bin dol    # the `dol` CLI
dol check checklist.dol                             # parse + type check (the gate `compile` also runs)
dol compile checklist.dol -o checklist.wasm         # WASM for VUDO
cargo test --features cli,serde,wasm,vudo --test mission64_g0
```

## 2. What the checklist needs, and whether it compiles to WASM today

| Need (MISSION64 §3) | DOL construct | Today | Evidence |
| --- | --- | --- | --- |
| Item completion flags, publication status, schema version | `sex var` of `bool` / `i64` | Yes | `wasm_execution::static_region`, commons world |
| Four items with stable identities | four scalar `sex var`s, or an `i64` bitmask | Yes; a global `Vec` with an initializer is not supported | `gaps_at_the_baseline_are_compile_errors` |
| Labels | string literals, passed to host imports | Yes: `str_len` and `str_byte` read their bytes (ADR-016) | `string_length_and_bytes`, `wasm_execution::string_bytes` |
| Completed count, eligibility | `fun` over the flags; `for` over a local `Vec<bool>` or a range | Yes | `loops_over_a_local_vec_and_a_range` |
| Toggle and Publish events | `action` + `role` + `norm` (RFC 0008) | Yes; refusals are VCIL events | `wasm_execution::deontic_norms`, commons world |
| Publication guard at the transition boundary (L3–L5) | a `prohibit` norm on `publish` | Yes: the wrapper enforces it, and since ADR-014 the body is not exported | `generated_internals_are_not_exported` |
| Laws L1–L6 as executable checks | `rule … holds { }` (RFC 0007), checked after each committed tick | Yes | `rules_run` |
| No duplicate publication (L6) | a `bool` set once inside the guarded action | Yes | `generated_internals_are_not_exported` |
| Durable state (G4) | `restored()` hook → snapshot/restore (RFC 0009) | Yes | `wasm_execution::world_snapshot` |
| Drawing and input (G3) | bodiless `sex fun host_gpu_*`, `host_input_poll` (world ABI v1) | Yes | `wasm_host_abi`, `worlds_abi_source` |
| Reusable `ui` library | `use ui.text.{ … }` | Yes since ADR-015: `dol compile` resolves it | `use_imports_resolve_from_the_entry_directory`, `tests/use_resolution.rs` |
| `Option` / `Result`, generics | built in / monomorphized | Yes | dol #149, #146 |

## 3. Answers to the runtime half's questions (§4 of DOL-064-g0-runtime.md)

1. **A constant byte array for the font, passed as a pointer to `host_gpu_create_texture`.** There is no constant byte array: a `const` or `sex var` of type `Vec` does not compile, and a `Vec` cannot be cast to a pointer. What works: `mem_static` gives static memory, and `mem_store_u8` writes bytes into it at `init`. The font can be packed into `i64` constants and unpacked there, then the address passed. Tested by `raw_static_memory_holds_bytes`.
2. **Number to text for "n of 4".** Not supported: there is no `to_string`, no `string + i64`, and no way to read a string's bytes. Draw digits from the number (`n % 10`, `n / 10`) as the runtime half already plans with `draw_int`. Reading a label's bytes is ADR-016.
3. **Loops over a fixed-size array.** `for x in xs` over a local `Vec` of numbers or `bool`, `xs.len()`, `xs[i]` and `for i in 0..n` all lower to WASM loops through the HIR emitter. Not supported: a `Vec` of records or strings, and a global `Vec` with an initializer. Keep item state in scalar `sex var`s and build a local `Vec<bool>` when a loop is clearer.

## 4. Exceptions (MISSION64 §2)

Each has a minimal reproduction, alternatives, a compatibility assessment, a bounded patch and regression tests in its ADR. Each also has an ignored acceptance test in `tests/mission64_g0.rs` that fails on the baseline.

| ADR | Exception | Blocks | Kind |
| --- | --- | --- | --- |
| [ADR-014](../ADRs/ADR-014-wasm-export-surface.md) | Generated internals (`dol_action_body_*`, sanctions, obligation and snapshot helpers) are exported; a direct call skips the publish guard | G1 L4/L5 | export surface: accepted and implemented |
| [ADR-015](../ADRs/ADR-015-wasm-use-resolution.md) | `use` is not resolved in the WASM path | G3 (the `ui` library) | lowering repair: accepted and implemented |
| [ADR-016](../ADRs/ADR-016-wasm-string-bytes.md) | A string's bytes cannot be read (`str_len`, `str_byte`) | G3 labels (a workaround exists) | additive built-ins: accepted and implemented |

## 5. G0 status (language half)

| Item | Status | Evidence |
| --- | --- | --- |
| Pin compiler and toolchain | PASS | [mission.lock.md](mission.lock.md), language section |
| Parser, checker, lowering and WASM inventory | PASS | §2 |
| Executable acceptance tests before implementation | PASS | `tests/mission64_g0.rs`: 4 pass, 3 ignored exceptions that fail today |
| Unsupported features and exact blockers | Listed | §2, §3, §4 |
