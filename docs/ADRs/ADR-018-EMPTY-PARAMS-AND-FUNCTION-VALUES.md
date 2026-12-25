# ADR-018: `||` as an Empty Parameter List, and Named Functions as Values

| Field | Value |
|-------|-------|
| **Status** | Accepted (2026-12-25) |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer approval required: touches grammar, frozen by MISSION64 §2) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |
| **Related** | ADR-017, ADR-019 |

## Context

Amir asked what the immediately-invoked function expression (IIFE) is in DOL, and what
`(|| {})()` returns. Today:

- `(|x: i64| x + 1)(41)` compiles on the HIR emitter and returns `42`
  (`iife_expression_body_returns_its_value`).
- The zero-parameter form needs a space: `(| | {})()` runs and yields unit, usable as a statement
  (`iife_with_unit_result_is_a_statement`); `(| | 42)()` returns 42
  (`empty_parameter_list_with_a_space_between_the_bars_works`). Binding a unit result with `let`
  is unsupported (`binding_a_unit_iife_result_is_rejected`).
- `(|| 42)()` is a parse error, because `||` lexes as logical or
  (`double_bar_is_not_an_empty_parameter_list`; `docs/grammar.ebnf` header lists it as rejected).
- A named function is not a value: `let g = inc` fails with "Unknown identifier: inc", and so
  does `apply(inc, 1)` (`named_function_cannot_be_used_as_a_value`).

So the IIFE exists; only its zero-parameter spelling and function values are missing. This is a
grammar and name-resolution change, so it is a freeze exception.

### Minimal reproduction

```dol
fun inc(x: i64) -> i64 {
    return x + 1
}

fun f() -> i64 {
    let a = (|| 42)()      // parse error
    let g = inc            // Unknown identifier: inc
    return g(a)
}
```

## Why existing mechanisms cannot satisfy the need

`| |` already works, so a zero-parameter lambda is expressible. It is easy to mistype as `||`, and
the VUDO spec (`docs/spec/compose/lambda.spec.md`) and Rust spell it `||`.
For function values, `|x: i64| inc(x)` works, but it needs the parameter list and types repeated,
and the type annotation is mandatory.

## Options

1. **Do nothing; document `| |` and the wrapper.** Costs nothing. Leaves a sharp edge.
2. **Accept `||` only at the start of an expression** (where an operand is expected) as an empty
   parameter list. Binary `a || b` is unchanged: after an operand, `||` is still logical or.
   Rust does this. The parser already knows which position it is in.
3. Change logical or to another token. Breaks existing programs. Rejected.
4. For function values: resolve an identifier that names a top-level function to a closure value
   with a null environment (low 32 bits: table slot; high 32 bits: 0). A reference to a function
   that is not in the table adds it. No new syntax.

## Decision

Accepted by Amir on 2026-12-25: options 2 and 4, and `(|| {})()` returns unit.

### As proposed

Options 2 and 4. Decisions for Amir: (a) whether to do both or only 2; (b) what `(|| {})()`
returns: recommend unit, with `let u = (|| {})()` allowed once unit bindings are allowed (a
separate emitter gap, not part of this ADR).

## Compatibility

Option 2: `||` in operand position was a parse error, so no valid program changes. Option 4:
an identifier that is a function name was an error in value position. A local variable with
the same name shadows the function, as it does for calls. Grammar: `lambda` gains the
alternative `'||' [ '->' type ] expression`. A precedence note: `a || || 1` stays an error.

## Bounded patch

- `src/parser.rs`: in primary-expression parsing, accept the `||` token as an empty parameter
  list. Roughly 15 lines.
- `src/hir` lowering and `src/wasm/hir_emit.rs`: lower a bare reference to a top-level function
  to a closure value (null environment, table slot of the function's wrapper that takes the
  environment as first parameter). Roughly 40 lines.
- `docs/grammar.ebnf` and `docs/tutorials/syntax-reference.md` updated in the same patch.
- No type-checker rule changes beyond giving a function name its function type.

## Regression tests

`tests/closures.rs`:

- `acceptance_double_bar_empty_parameter_list` (`#[ignore]`d)
- `acceptance_named_function_as_value` (`#[ignore]`d)
- `guard_logical_or_is_unchanged` (passes today, must keep passing)
- `double_bar_is_not_an_empty_parameter_list` and `named_function_cannot_be_used_as_a_value`
  are inverted when the patch lands

Also needed with the patch: a parser test for `a || b` in every precedence position.

## Consequences

- Positive: `(|| e)()` and `(|| {})()` work. Passing `inc` to a higher-order function works.
- Negative: two ways to write an empty parameter list (`| |` stays valid).
- Neutral: the newline hazard stays. A line starting with `(` continues the previous
  expression (`parenthesised_line_continues_the_previous_expression`). It affects IIFE statements
  and is a lexical rule, not part of this ADR.

## Changelog

| Date | Change |
|------|--------|
| 2026-12-24 | Proposed |
| 2026-12-25 | Accepted: options 2 and 4. As built: a function value's table slot holds a wrapper that ignores the environment and calls the function; each reference gets its own slot. Function types in signatures stay known to the gradual type checker, so a mismatched function value is a type error. |
