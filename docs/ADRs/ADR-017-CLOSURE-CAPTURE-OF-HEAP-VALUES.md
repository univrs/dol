# ADR-017: Capturing a Map or Record in a Closure

| Field | Value |
|-------|-------|
| **Status** | Accepted 2026-12-24 (Amir), option A, transitive; implemented in the capture PR |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer approval required: MISSION64 §2 freeze, correctness exception) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |
| **Related** | ADR-018, ADR-019, ADR-020; `docs/MISSION64.md` §2 |

## Context

A lambda that mentions a variable of an enclosing function captures it. The HIR emitter
(`src/wasm/hir_emit.rs`, "Closures") says captures are by value, and that by-value capture is
kept indistinguishable from by-reference capture by refusing assignment to a captured variable.
That holds for scalars, closures, lists and tuples, which are immutable. It does not hold for
maps and records. Both are heap pointers in WASM and are mutable (`p.x = 1`, `m.insert(k, v)`),
so the copied pointer makes the closure and its creator share one mutable object.

Amir's standing rule: never be less strict than Rust and Lean.

### Minimal reproduction

```dol
gen Point {
    x: i64
    y: i64
}

docs {
    A point.
}

fun f() -> i64 {
    let p = Point { x: 1, y: 2 }
    let g = |d: i64| p.x + d
    p.x = 100
    return g(0)
}
```

`f()` returns `100`. A by-value capture would give `1`. Rust cannot express this program: `g`
borrows `p`, so `p.x = 100` while `g` is live is error E0506, and a `move` closure moves `p`.
In Lean, `p` is immutable, so there is no write to observe.

### Evidence (run on `origin/main` 493f1f14)

All rows are HIR-emitter results; the old AST emitter rejects every lambda
("Lambda expressions not yet supported in WASM compilation"), so there is nothing to compare
on that path. Tests are in `tests/closures.rs`.

| Case | Result | Test |
|------|--------|------|
| Record, creator writes after capture | closure sees the write (`100`) | `today_captured_record_is_shared_with_the_creator` |
| Record, closure writes | creator sees it (`606`) | `today_closure_write_to_captured_record_is_visible_outside` |
| Map, creator inserts after capture | closure sees the entry (`20`) | `today_captured_map_is_shared_with_the_creator` |
| Map, closure inserts | creator's `len()` grows (`212`) | `today_closure_insert_into_captured_map_is_visible_outside` |
| Record, closure returned, owner writes later | escaped closure sees it (`900`) | `today_escaped_closure_observes_owner_writes_to_a_record` |
| Map, closure returned, owner inserts later | escaped closure sees it (`77`) | `today_escaped_closure_observes_owner_writes_to_a_map` |
| Scalar, assigned after capture | compile error | `assigning_a_captured_scalar_is_rejected` |

So the same syntax gives copy semantics for `i64` and shared-mutable semantics for a record.
There is no memory-safety failure: the bump allocator never frees, so a captured pointer does not
dangle. The defect is semantic: the compiler documents one rule and implements two.

The same aliasing exists outside closures: `let q = p; q.x = 9` changes `p.x`
(function `aliasing` in the `records` module of `tests/wasm_execution.rs`, asserting 9: "records are references"). That is the language's current record model,
and this ADR does not change it. The VUDO spec `docs/spec/compose/lambda.spec.md` states
"By default, variables are captured by reference (shared)" with `move` for ownership transfer,
so the shared behaviour matches that spec for records and maps, and the scalar rule does not.

## Why existing mechanisms cannot satisfy the need

Nothing in the type checker or validator distinguishes mutable heap values from immutable ones,
and DOL has no `move`, `&` or ownership (`&T` does not parse). The only existing guard, the
"assignment to a captured variable" check, looks at assignments to the variable itself, not
writes through it.

## Options

| Option | Strictness vs Rust and Lean | Cost | Notes |
|--------|-----------------------------|------|-------|
| **A. Reject** capture of a map or record, with a compile error | Strictest. Stricter than Rust (which allows a shared borrow of an unmodified value) | Small: a type check at lambda lifting | Pass the value as a parameter instead |
| B. Copy at capture | Not Rust semantics (Rust would move or borrow). Lean-compatible (values) | Deep copy of a map is O(n); the copy diverges silently from the original; `let q = p` still aliases, so copy at capture alone is inconsistent | Surprising for a handle-like value |
| C. Freeze: capture is a read-only view | Needs an immutability notion the type system lacks, and a way to forbid later writes by the creator, which needs borrow tracking | Large; a new type-system feature | Out of scope under the freeze |
| D. Keep sharing, document it | Weaker than Rust: permits data races on logical state | None | Rejected by the standing rule |

## Decision

**Accepted 2026-12-24 (Amir): option A**, transitive. As built, the HIR emitter rejects a capture
whose type is a record, a map, or a sum type with one in a payload, with
``closure captures `p` of record type `Point`; pass it as a parameter (ADR-017)``. Lists and
tuples hold only scalars in the WASM backend, so they are never rejected. Sum types holding a
record cannot be built in WASM yet, so that branch is not reachable today. The table above was
the behaviour before; its `today_*` tests became the `rejected_*` tests in `tests/closures.rs`.

### Original recommendation

**Recommend Option A.** A lambda that captures a variable whose type is a `Map`, a `gen`
(record) or a type that contains one is a compile error:
`closure captures \`p\` of record type \`Point\`; pass it as a parameter`.

Why:

1. It is the only option that is never less strict than Rust and Lean, and needs no new type
   machinery. Rust rejects exactly the unsafe cases (write while borrowed). Rejecting every case
   is stricter, and can be relaxed later when DOL has ownership.
2. It is reversible. Accepting more programs later is compatible. Changing a silently shared value
   to a copied one later would change the meaning of programs.
3. The workaround is already supported. A lambda can take a record or map as a parameter
   (`guard_record_passed_as_argument_still_works`).
4. Today's tests and examples do not capture a record or map: the closure tests capture scalars,
   lists, tuples and closures. The only lambda in `examples/` is in a doc comment.

Decision needed from Amir: A (recommended), or B/C, or D with an explicit exception to the rule.
Also: whether "contains" is transitive (a tuple or list holding a record). Recommend yes.

## Compatibility

Breaking for programs that capture a map or record. Those programs relied on sharing the
object, which is the defect. Pre-1.0, breaking a non-functional behaviour is allowed
(project policy). No stored artifacts change: the closure layout, ABI and host contracts are
untouched. Closures that capture scalars, lists, tuples and closures are unaffected.

## Bounded patch

In `src/wasm/hir_emit.rs`, in the lambda lifting step where free variables are computed
(`emit_lambda`, using `free_vars`): for each captured variable whose emitter type is a record
or map pointer, or a list/tuple containing one, return `unsupported(...)` with the message
above. No change to the closure ABI, the parser, the type checker or the export section. About
20 lines plus tests.

Not in the patch: the general aliasing of `let q = p`; ownership; `move`.

## Regression tests

`tests/closures.rs`:

- `acceptance_capturing_a_record_is_rejected` (`#[ignore]`d until accepted)
- `acceptance_capturing_a_map_is_rejected` (`#[ignore]`d until accepted)
- `guard_record_passed_as_argument_still_works` (passes today, must keep passing)
- the six `today_*` tests are replaced by rejection tests when the patch lands

## Consequences

- Positive: removes the only place where closure capture is observably not by value.
- Negative: capturing a record, such as an app state, requires passing it explicitly.
- Neutral: the VUDO `lambda.spec.md` capture section (by reference, `move`) describes a
  language DOL does not implement; it should be revised separately.

## Changelog

| Date | Change |
|------|--------|
| 2026-12-24 | Proposed |
