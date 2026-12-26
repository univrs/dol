# ADR-021: Value Records (Rust `Copy` Semantics for Scalar Records)

| Field | Value |
|-------|-------|
| **Status** | Accepted (Amir, 2026-12-25 21:55: copy semantics, "the same route as Rust") |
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

**A record whose fields all have scalar types is a value type.** The scalar types are `i64`, `u64`, `f64`, `bool`, and enums without data, including nested value records once nested records are supported. Such a record is:

- **Represented as its fields.** It lives in one WASM local per field and is never allocated.
- **Returned by value.** A function that returns it has one WASM result per field (multi-value, a WASM 2.0 core feature that wasmtime and browsers support).
- **Passed by value.** Each field is a separate parameter.
- **Copied on assignment.** `let b = a`, passing an argument, storing in a list or map, and capture by a closure all copy it. `b.x = 9` changes `b` only. In the example above, `f()` returns 1.

A record with any non-scalar field (`string`, a list, a map, a closure) is **not** a value type. It keeps today's heap representation until the arenas of RFC 0003 §6.2.

### Rust's other rules, and where DOL stands on them

The decision is to follow Rust. Two of Rust's neighbouring rules are not covered here and are recorded as gaps, not as design:

1. **`mut` bindings.** Rust rejects `b.x = 9` unless `b` was declared `let mut b`. DOL has no `mut` yet (the parser rejects it), so all bindings are effectively mutable. Under "never less strict than Rust" that's a gap, to be closed by its own ADR: add `let mut`, and make assignment to a non-`mut` binding or its fields a type error.
2. **Moves for non-`Copy` records.** In Rust, a struct with a `String` field moves, and using it after `let b = a` is an error. DOL's heap records still alias. Until arenas or moves exist, that difference stays documented, and this ADR doesn't change it.

## Consequences

- **Exports:**
  - An exported function that takes or returns a value record has one WASM parameter or result per field, in declaration order.
  - The frozen world ABI (MISSION64 §2) uses only scalars, so it's unaffected.
  - A host that calls a record-returning export gets several results instead of a pointer. No committed world exports one: checked with `rg "-> [A-Z]"` over `worlds/apps` and `worlds/spirits/*/*.dol` at implementation time.
- **`sex var` of a record type:** stored as one global per field (or a fixed `mem_static` slot), never on the heap.
- **Snapshots (RFC 0009):** a record `sex var` is saved field by field, under the variable's name plus the field name. A snapshot from before this change that holds a record pointer is refused (strict restore).
- **Lean:** no change. Generated structures were already values.
- **Music libraries:** `cues()`, `pitch_mhz()`, `stack()`, `clamp()` and the rest become free to call every tick. #183's init-time tables can go once this lands.

## Implementation plan

1. **Type check:** mark a record as *value* when every field is scalar. Reject nothing new.
2. **HIR emitter:**
   - `VTy::Record` gains a value form, held as a list of locals.
   - Literals write the locals. Field reads pick a local, and field writes set it.
   - `let` and assignment copy the locals.
   - Function types use multi-value results, and calls bind the results to fresh locals.
3. **Lists, maps and closures** that hold a value record store its fields inline: N × 8 bytes per element, or N captured slots.
4. **Tests:**
   - The aliasing example returns 1 (a negative oracle).
   - A loop that calls a record-returning function 10^6 times leaves the heap pointer unchanged.
   - The music libraries' WASM tests pass unchanged.
   - #183's world runs 10^5 frames calling `cues()` every tick.
5. **Docs:** syntax reference, CHANGELOG, and the record row in `docs/TRUSTED_BASE.md` if it applies.
