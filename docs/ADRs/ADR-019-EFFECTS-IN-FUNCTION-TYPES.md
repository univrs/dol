# ADR-019: Effects and Required Capabilities in Function Types

| Field | Value |
|-------|-------|
| **Status** | Accepted (2026-12-25); Option 1 implemented |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer approval required: type system, frozen by MISSION64 §2) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |
| **Related** | ADR-006 (SEX system), ADR-017, ADR-018, ADR-020 |

## Context

`sex` marks effectful code (ADR-006). A function type `(A) -> B` carries no effect. A pure
function that takes a closure parameter therefore cannot know whether it is pure, and the
caller can pass a closure that performs effects.

ADR-006 records that effect propagation is not enforced anywhere in the compile pipeline: the
standalone `SexLinter` in `src/sex/lint.rs` is not run by the parser, validator, `dol-check` or
the compilers. This ADR is about the part the linter cannot see even if it were run: effects
that flow through a value of function type.

### Minimal reproduction

```dol
sex var n: i64 = 0

sex fun bump() {
    n = n + 1
}

fun pure_apply(g: (i64) -> i64, x: i64) -> i64 {
    return g(x)
}

fun f() -> i64 {
    return pure_apply(|x: i64| -> i64 {
        bump()
        x
    }, 1)
}
```

Compiles and runs; `f()` returns 1 and `n` is 1 afterwards
(`today_pure_function_accepts_a_closure_that_performs_an_effect`).
Rust analogues: a `const fn` cannot call a non-const closure; Lean tracks effects in the type
(`IO`, `Id`), so `Nat → Nat` cannot hide an `IO` action. Never less strict than those.

## Why existing mechanisms cannot satisfy the need

There is no effect row on function types (`fun f() with IO` does not parse, per ADR-006), and
the type checker has no effect component. A check done only inside `pure_apply` cannot work:
the body is pure, and the effect arrives with the argument.

## Options

1. **Effect bit on function types.** `(A) -> B` is pure; `sex (A) -> B` (or the spelling
   Amir chooses) is effectful. A pure function type is a subtype of the effectful one, not the
   reverse. A lambda's effect is the join of the effects of the calls in its body. Enough
   to close the hole, small to implement.
2. **Effect rows with capabilities.** `(A) -> B with {Net, Clock}`: names the capability
   (the VUDO host imports in module `vudo`). A pure function receives only closures with an empty
   row; a function with row R receives closures with a row within R. This answers
   "required capabilities" and lines up with host ABI imports. Larger: needs a row syntax and
   a row inference for lambdas.
3. Lint only: run the `SexLinter` across closure arguments. Cannot see through a value stored
   in a variable or a record field.

## Decision

Accepted by Amir on 2026-12-25: Option 1, spelled `sex (A) -> B`, applied to closures only. The direct-call gap (a pure `fun` calling a `sex fun` by name, ADR-006) is left for its own ADR.

### As proposed

Phase the work: Option 1 first (one bit, mapped from the existing `sex` marker, no new
capability names); Option 2 only after the host ABI has a stable capability list. Decisions for
Amir: the spelling of an effectful function type; whether effect checking applies first to
closures only or also to direct calls from pure to `sex` functions (the ADR-006 gap, E001 to
E004), which this ADR does not fix but should not contradict.

## Compatibility

Breaking for programs that pass effectful closures to pure parameters, which is the hole. Pure
closures into pure parameters are unaffected (`guard_pure_closure_still_accepted_by_pure_parameter`).
Existing `(A) -> B` annotations mean "pure": an effectful function value must be written with the
new marker. No ABI change: the effect is erased at the WASM level (same `i64` closure).

## Bounded patch

- Type representation: add an effect flag to the function type in the type checker and the HIR
  type (`src/typechecker`, `src/hir`). Parse the marker in the type grammar (one production,
  `docs/grammar.ebnf` line 319).
- Lambda typing: compute the flag from the body (a call to a `sex fun`, or to a value whose type
  is effectful).
- Argument check: pure parameter, effectful argument is `error: closure performs an effect but
  parameter \`g\` is pure`.
- No emitter change.

## Regression tests

`tests/closures.rs`:

- `acceptance_effectful_closure_rejected_by_pure_parameter` (`#[ignore]`d)
- `guard_pure_closure_still_accepted_by_pure_parameter` (passes today)
- `today_pure_function_accepts_a_closure_that_performs_an_effect` is inverted when the patch lands

## Consequences

- Positive: purity of a function with closure parameters means something.
- Negative: higher-order library code needs the effect marker where it forwards effectful
  closures. Effect polymorphism (a `map` that is pure iff its argument is) is not provided by
  Option 1; it needs Option 2's rows.
- Neutral: no runtime cost.

## Changelog

| Date | Change |
|------|--------|
| 2026-12-24 | Proposed |
| 2026-12-25 | Accepted and implemented (Option 1). As built, in the type checker: a lambda is effectful if its body calls an effectful callee (a `sex fun`, an action, or a value of type `sex (A) -> B`) or reads or writes a file-level `sex var` that no local shadows. Subtyping applies everywhere types are compared (arguments, annotated `let`, results, assignments). A pure function may not call a parameter or local of effectful type; that is a call through a closure, so it is in scope. The flag is in `TypeExpr::Function` and `Type::Function` and is erased when lowering to HIR. |
