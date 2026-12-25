# ADR-020: Closure Values at Exported Function Boundaries

| Field | Value |
|-------|-------|
| **Status** | Accepted (2026-12-25); Option 1 implemented |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer approval required: host ABI and export surface, frozen by MISSION64 §2) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |
| **Related** | ADR-017, ADR-019 |

Coordination: another session works on the WASM export section in `src/wasm/compiler.rs`. The
patch below touches that area; land it after, or with, that work.

## Context

A closure value is a single `i64`: environment pointer in the high 32 bits, funcref table slot
in the low 32 bits. The compiler exports every function, including those whose parameters or
result have a function type. The host therefore sees a closure as a plain integer.

Consequences, run on `origin/main` 493f1f14 (`today_closure_value_crosses_the_export_boundary_as_a_raw_i64`):

- `mk(5)` returns `4398046511104` (`0x400_0000_0000`: environment at 1024, slot 0). The value is
  meaningful only inside that instance's memory and table.
- The host can call `apply(0, 1)`. A forged handle with slot 0 and environment 0 runs the first
  lifted function against whatever is at address 0 and returns 1.
- A forged slot beyond the table traps.

There is no cross-instance meaning (a handle from one instance is garbage in another), no
integrity (any `i64` is accepted), and no stable identity across a snapshot/restore (RFC 0009:
the table slot order is a compiler output and the environment pointer is an address).

### Minimal reproduction

```dol
fun apply(g: (i64) -> i64, x: i64) -> i64 {
    return g(x)
}

fun mk(n: i64) -> (i64) -> i64 {
    return |y: i64| y + n
}
```

Instantiate; call `apply(0, 1)` from the host: it returns 1. Call
`apply(0x7fff000000000000, 1)`: it traps.

## Why existing mechanisms cannot satisfy the need

The export adapters (exact-i32 boundary, RFC 0004 D2) convert integer widths only. No
mechanism distinguishes a closure from an integer at the boundary. Capability checks in VUDO
apply to host imports, not to values passed in.

## Options

1. **Refuse** closure-typed parameters and results on exported functions until a portable
   identity exists. The function stays usable inside the module. Smallest and strictest.
2. Export with a handle table: the module keeps a table of live closures and the host passes an
   index. Gives some integrity but no portability, and needs a lifetime story (there is no GC).
3. Portable identity: a closure value is a code hash plus serialized captures. Needs a code hash
   per lifted function, a capture serialization (not defined for maps and records, hence ADR-017),
   and an effect/capability check on deserialization (ADR-019). This is the long-term shape.

## Decision

Accepted by Amir on 2026-12-25: Option 1, as "not exported, plus a compiler warning naming the function". The export surface stays "every function" for now; `pub`-only exports would be a separate ADR.

### As proposed

Option 1 now; Option 3 as a separate ADR after ADR-017 and ADR-019 are decided. Decision for
Amir: whether "refuse" means a compile error, or that the function is compiled and callable
inside the module but not exported (recommended: not exported, plus a compiler warning naming it,
so a module with a higher-order helper still compiles). Also: whether only `pub fun` is the
export surface in future (all functions are exported today).

## Compatibility

Breaking for a host that calls an exported function with a closure parameter or result. The only
such call possible today passes a forged or instance-local integer, so no portable program
depends on it. Spirits and demos in `univrs-vudo` do not use closures (see the report in the PR
description). Internal calls are unaffected
(`guard_internal_closures_still_work_when_boundary_is_closed`).

## Bounded patch

In the export section of `src/wasm/compiler.rs`: skip exporting a function whose signature
contains a function type (directly, or inside a tuple), and emit a warning. About 15 lines. The
function's body and its internal callers are unchanged. Interacts with the export-surface work in
progress, hence the coordination note.

## Regression tests

`tests/closures.rs`:

- `acceptance_closure_signatures_are_not_exported` (`#[ignore]`d)
- `guard_internal_closures_still_work_when_boundary_is_closed` (passes today)
- `today_closure_value_crosses_the_export_boundary_as_a_raw_i64` is inverted when the patch lands

## Consequences

- Positive: no forged closure reaches the table; no instance-local value leaks to the host.
- Negative: a host cannot pass a callback into a DOL function until Option 3 exists.
- Neutral: Option 3 can reuse the same refusal as its "not yet" path.

## Changelog

| Date | Change |
|------|--------|
| 2026-12-24 | Proposed |
| 2026-12-25 | Accepted and implemented (Option 1, not exported plus a warning). The check looks through tuples and generic arguments in parameter and result types. The export-surface work the coordination note mentions (ADR-014) landed first, in #153. |
