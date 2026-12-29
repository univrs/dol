# ADR-021: Value Records (Rust `Copy` Semantics for Scalar Records)

| Field | Value |
|-------|-------|
| **Status** | Accepted (Amir, 2026-12-25 21:55: copy semantics, "the same route as Rust"); implemented, representation amended as built (2026-12-26) |
| **Date** | 2026-12-25 |
| **Deciders** | Amir |
| **Supersedes** | N/A |
| **Superseded by** | N/A |
| **Related** | RFC 0003 §6.2 (arenas), ADR-017 (closure capture of heap values), ADR-020 |

## Context

The Design Elixir session's Principle 2 world (dol#183, `worlds/apps/principle_two.dol`) was the first world built on the music libraries. It trapped within a few hundred frames when it called `cues()`, `pitch_mhz()`, `stack()` or `clamp()` every tick: `alloc` returned 0, then `unreachable`.

The cause is in the WASM backend. A record is an `i32` pointer into a bump-allocated heap (`src/wasm/alloc.rs`), and nothing is ever freed. Every `Ratio`, `Cues` or `Note` that a function returns is a new allocation, so a world that computes one per tick runs out of heap, about 117 KB in that world, as measured by the Elixir session. RFC 0003 §6.2 requires separate persistent, simulation and frame arenas. None of them is built.

Records are also shared references today. The HIR emitter compiles this without a fallback, and it returns 9:

```dol
gen P {
    x: i64
    y: i64
}
fun f() -> i64 {
    let a = P { x: 1, y: 2 }
    let b = a
    b.x = 9
    return a.x   // 9 today; 1 in Rust
}
```

That is a second problem. A Rust programmer reads `let b = a` on a small struct as a copy (`#[derive(Clone, Copy)]`). The standing rule is that DOL follows Rust and Lean, and when they differ or the case is ambiguous, Rust decides.

### Requirements

1. **No allocation for small records.** Computing a record every tick must not grow the heap.
2. **Rust semantics.** Assigning or passing a scalar record copies it, as with a `Copy` struct.
3. **Lean unchanged.** Lean structures are already values, so the generated laws and proofs keep their meaning.
4. **Never less strict than Rust.**

### Options Considered

| Option | No heap per tick | Rust semantics | Lifetime rules needed | Covers strings/lists |
|--------|:-:|:-:|:-:|:-:|
| **A. Value records** (chosen) | ✅ | ✅ (`Copy`) | none | ❌ |
| **B. Tick/frame arenas** (RFC 0003 §6.2) | ✅ | ❌ still shared | escape checks into `sex var` | ✅ |
| **C. Scalar forms in the libraries** | ✅ | ❌ unchanged | none | ❌ |

Amir chose A on 2026-12-25. B stays the later fix for strings and lists. C was rejected because every library would have to repeat the pattern, and the record APIs would stay unusable in the hot path.

## Decision

**Records are values, with Rust's `Copy`-struct semantics.** `let b = a`, assignment, passing an argument, a `match` binding, and storing into a map, a sum value or a global all copy the record. `b.x = 9` changes `b` only. In the example above, `f()` returns 1.

**Representation (amended as built, 2026-12-26).** The first draft kept a value record in one WASM local per field, with multi-value returns. That would have rewritten nearly every part of the HIR emitter, which assumes one WASM value per expression. The built design reaches the same semantics the way Rust compiles a struct that doesn't fit in registers, through memory:

- **A record stack.** A module that declares records reserves a 16 KiB static buffer, `dol_record_stack`. Record literals and copies are made there, never on the bump heap. A record is still an `i32` pointer, but only to its own slot.
- **Bounded by structure.**
  - **Loops:** each iteration resets the stack to where it was before the loop.
  - **Calls:** a function that does not return a record resets it when it returns. That covers a host's entry points (`tick`, `frame`).
  - **Record results:** a record-returning function leaves its result for the caller, and the caller's loop or return frees it.
  - **Overflow:** deep recursion can still run out, and that traps like a stack overflow.
- **Copies:**
  - A `let`, an assignment, a parameter on entry and a `match` binding copy into a slot of their own. A fresh literal is bound without a copy.
  - A map value, a sum payload or a global gets a heap copy, because those outlive the stack frames.
  - Lists and tuples hold only scalars. ADR-017 keeps records out of closures.
- **All records, shallow.** A record with a `string`, map or sum field is copied field by field too. Strings are immutable, so sharing one is not observable. A map field is shared between copies, which is the move gap below.

### Rust's other rules, and where DOL stands on them

The decision is to follow Rust. Two of Rust's neighbouring rules are not covered here and are recorded as gaps, not as design:

1. **`mut` bindings.** Rust rejects `b.x = 9` unless `b` was declared `let mut b`. DOL has no `mut` yet (the parser rejects it), so all bindings are effectively mutable. Under "never less strict than Rust" that's a gap, to be closed by its own ADR: add `let mut`, and make assignment to a non-`mut` binding or its fields a type error.
2. **Moves for non-`Copy` records.** In Rust, a struct with a `String` field moves, and using it after `let b = a` is an error. DOL's heap records still alias. Until arenas or moves exist, that difference stays documented, and this ADR doesn't change it.

## Consequences

- **Exports:** an exported record-returning function returns a pointer into the record stack, which has no meaning to the host (compare ADR-020). Each host call to one leaves one record on the stack. The world ABI uses only scalars, and no committed world exports a record-returning function.
- **Memory:**
  - Modules that declare records reserve 16 KiB more static memory, so the heap starts later.
  - A trap during a call leaves the record stack where it was. A host that keeps an instance after a trap should treat it as failed, as RFC 0003 says.
  - Committed world binaries are unchanged, because none declares records.
- **Lean:** no change. Generated structures were already values.
- **Music libraries:** `cues()`, `pitch_mhz()`, `stack()`, `clamp()` and the rest are free to call every tick. #183's init-time tables can go.

## Implementation (as built)

- **Code:**
  - `src/wasm/hir_emit.rs`: the record stack (`rec_alloc`, `rec_mark`/`rec_reset`), copies (`copy_record`, `copy_top`), the frame mark on entry with parameter copies, and the reset at every return and at the top of every loop iteration.
  - `src/wasm/compiler.rs`: reserves the buffer.
- **Tests:** `tests/value_records.rs`, written first. Each failed on main.
  - **Copies:** `let`, assignment, arguments, results, map copies and match bindings.
  - **Memory:** 10^6 returned records in two pages; 200,000 host calls to `tick`.
  - **The finding itself:** 10^6 calls to `cues`, `third` and `stack` through `use`, in one page.
- **Tests changed to the new semantics:**
  - `records::*`: `aliasing` returns 1, and `through_calls` returns 7.
  - The allocation-failure and P0 probes take the heap start from `metadol::wasm::RECORD_STACK_BYTES`.
  - A struct literal no longer exhausts the heap, so its test now checks that record-stack overflow traps without touching the string data.
