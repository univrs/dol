# ADR-016: `str_len` and `str_byte` read a string's bytes in WASM

| Field | Value |
|-------|-------|
| **Status** | Accepted 2026-12-24 (Amir), option A; implemented in the string-bytes PR |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |

## Context

A WASM world cannot read the bytes of a `string`. A literal lowers to an `i32` pointer to a length-prefixed buffer (a 4-byte length, then UTF-8), but:
- `s.len()` is an unknown function;
- `s as i64` is refused ("cast of a non-scalar value");
- `mem_load_*(s)` is refused (a `Str` argument).

The VUDO session's `ui.text` (MISSION64 G3) needs a label's bytes to draw glyphs such as "Tests pass". Reported by the VUDO DOL compiler setup session, 2026-12-24.

**Minimal reproduction:** `tests/mission64_g0.rs::string_length_and_bytes` (ignored) and `gaps_at_the_baseline_are_compile_errors`.

**Existing mechanisms cannot fix it:** no typed path from a `string` to its bytes exists. The workaround is to pass labels as byte arrays written with `mem_store_u8`. That works, but it moves label text out of the app's DOL into numeric data.

### Options considered

| Option | Safe | Pointer arithmetic in app code |
|--------|------|------|
| **A. Two built-ins: `str_len(s) -> i64`, `str_byte(s, i) -> i64`, which traps out of range** | ✅ | none |
| B. `s as i64` gives the pointer | ❌ (reads any memory) | yes |
| C. Iterate a string (`for b in s.bytes()`) | ✅ | none, but it is a new method family |

## Decision

**Proposed: A.**

- These are two built-in functions, like `decide` and `mem_load_u8`; there is no new syntax.
- `str_byte` traps when `i < 0` or `i >= str_len(s)`, as Rust's indexing panics.
- Both are checked by the type checker: `string` in, `i64` out.

### Why not B

A pointer cast makes every string a raw address. That is less strict than Rust and Lean, and lets app code read past the string.

## Compatibility

Purely additive: the two names are new. A user function with either name keeps working, because user definitions take precedence, as with `decide`.

## Bounded patch

- Two arms in the HIR emitter's built-in calls: a load of the length prefix, and a bounds check plus `i32.load8_u`.
- Two entries in the type checker's built-ins.
- No ABI change.

## Regression tests

- `string_length_and_bytes`, un-ignored by the patch.
- New tests:
  - an empty string;
  - a multibyte UTF-8 label (bytes, not characters);
  - an out-of-range index traps;
  - a non-string argument is a type error.
