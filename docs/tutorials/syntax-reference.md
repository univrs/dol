# DOL Syntax Reference (dol 0.8.2)

This page describes the DOL syntax that the parser in the `dol` crate **0.8.2** accepts
(`src/lexer.rs` and `src/parser.rs`). It only lists what actually parses. Things that
appear in older docs but do not parse are listed under
[Not yet supported](#not-yet-supported-in-082). Constructs that parse but are thrown away are
listed under [Accepted but ignored](#accepted-but-ignored).

The language is versioned by the `dol` crate. "DOL 2.0" is the historical name for the
expression-capable generation of the language (functions, control flow, pattern matching,
lambdas, pipes, meta-programming). It is not a version number, and there is no separate
"DOL 2.0" specification. For the grammar in EBNF form, see
[`docs/grammar.ebnf`](../grammar.ebnf) ("DOL language as implemented by dol 0.8.2").

Every ```` ```dol ```` block on this page parses as a whole file with
`metadol::parse_file_all`. Blocks marked *fragment* contain statements or expressions. They
were checked by wrapping them in a `fun`.

> **Checking your own files.** `dol-parse` and `dol-check` only parse the **first**
> declaration in a file and silently ignore the rest. To check a whole file, call
> `metadol::parse_file_all` from Rust.

## Contents

1. [Lexical elements](#lexical-elements)
2. [Keywords](#keywords)
3. [Types](#types)
4. [Declarations](#declarations)
5. [Ontology statements](#ontology-statements)
6. [Functions and statements](#functions-and-statements)
7. [Expressions and operators](#expressions-and-operators)
8. [Side effects (`sex`)](#side-effects-sex)
9. [Modules and imports](#modules-and-imports)
10. [Attributes and annotations](#attributes-and-annotations)
11. [Spellings removed in 0.9](#spellings-removed-in-09)
12. [Accepted but ignored](#accepted-but-ignored)
13. [Not yet supported in 0.8.2](#not-yet-supported-in-082)

---

## Lexical elements

### Identifiers

An identifier starts with a letter or `_` and continues with letters, digits, `_` and `.`.
The dot is part of the identifier, so `container.exists` and `self.count` are each a
**single token**. This is how qualified names like `domain.property` work.

```dol
gen container.exists {
    identity: string
}
```

A lone `_` is the wildcard token.

### Literals

| Kind | Examples | Notes |
|------|----------|-------|
| Integer | `0`, `42` | Decimal only |
| Float | `3.14`, `0.5` | No exponent form |
| String | `"hello"`, `"a\nb"` | Double-quoted, single line. Escapes: `\n \t \r \" \\` |
| Char | `'a'`, `'\n'` | |
| Bool | `true`, `false` | |
| Null | `null` | |
| Version | `0.1.0`, `1.2.3` | Exactly three numeric parts. Used after `@` and in `requires` |

Number formats that look valid but are **mis-lexed without an error**: `1e9`, `1_000` and `0x10`.
For example, `1e9` becomes the integer `1` followed by an identifier `e9`. Don't use them.

### Comments

Line comments start with `//` or `--`. There are no block comments.

```dol
// a comment
-- also a comment
gen Example {
    x: i64 // trailing comment
}
```

---

## Keywords

Preferred (v0.9) keywords:

| Group | Keywords |
|-------|----------|
| Declarations | `gen`, `trait`, `rule`, `system`, `evo`, `docs`, `type`, `fun`, `const`, `module` / `mod`, `use` |
| Ontology | `uses`, `requires` (system versions), `extends`, `holds` (in a rule) |
| Removed in 0.9 | `has`, `is`, `derives from`, `emits`, `matches`, `never`, `each`, `all`: still lexed, so a prose statement is a clear error |
| Evolution | `adds`, `deprecates`, `removes`, `because`, `migrate` |
| Control flow | `if`, `else`, `match`, `for`, `in`, `while`, `loop`, `break`, `continue`, `return`, `where` |
| Bindings | `let`, `val`, `var`, `const` |
| Effects | `sex`, `extern` |
| Visibility | `pub` |
| Traits and systems | `law`, `state` |
| Logic | `forall` |
| Other | `as`, `this`, `true`, `false`, `null` |

These words are reserved by the lexer but **have no grammar rule** in 0.8.2. Using them
causes a parse error: `impl`, `spirit` (except inside `pub(spirit)`), `config`, `mut`, `not`,
`exists`, `implies`, `given`, `when`, `then`, `always`, `test`, `no`.
(`given`, `when` and `then` belong to the separate `.dol.test` format that `dol-test` reads.)

Many keywords can still be used as field names, parameter names and struct-field names, for
example `type: string` or `fun test()`. `docs`, `gen` and `evo` cannot be used this way.

---

## Types

| Type | Syntax |
|------|--------|
| Signed integers | `i8`, `i16`, `i32`, `i64`, `i128` |
| Unsigned integers | `u8`, `u16`, `u32`, `u64`, `u128` |
| Floats | `f32`, `f64` |
| Boolean | `bool` |
| String | `string` |
| Unit | `()` |
| Never | `!` |
| Generic application | `Vec<T>`, `Option<T>`, `Result<T, E>`, `Map<K, V>`, any `Name<...>` |
| Tuple | `(i64, string)` |
| Function | `(i64, i64) -> bool` |
| Named | any identifier, e.g. `Point` |
| Inline enum | `enum { A, B(i64), C { x: i64 }, D = 3 }` |

```dol
gen TypeShowcase {
    id: u64
    name: string
    ratio: f64
    active: bool
    tags: Vec<string>
    parent: Option<u64>
    lookup: Map<string, Vec<i64>>
    pair: (i64, string)
    predicate: (i64) -> bool
    status: enum { Pending, Running, Stopped }
}
```

Type names like `Vec` and `Map` are not checked: the parser accepts any `Name<...>`.

---

## Declarations

A file is an optional `module` line, then `use` lines, then any number of declarations.
Top-level declarations: `gen`, `type`, `trait`, `rule`, `system`, `evo`, `fun`, `sex fun`,
`sex var`, `sex extern fun`, `const`, plus `docs { }`, `use`, and `mod` blocks.

### Documentation (`docs`)

A `docs { ... }` block can appear:
- **after** a `gen`/`trait`/`rule`/`system`/`evo` body, where it becomes that declaration's
  documentation;
- as the **last item inside** the body;
- **standalone** at top level. A standalone block is skipped and is not attached to the next
  declaration.

The docs text is free prose. Avoid `{` and `}` inside it, because nested braces end the block
early.

```dol
gen point {
    x: f64
    y: f64
}

docs {
    A point in the plane.
}

gen size {
    width: f64
    height: f64

    docs {
        Docs can also be the last item inside the body.
    }
}
```

The parser does not require `docs`. The validator does, on a `gen`, `trait`, `rule`,
`system` or `evo`: missing docs are an error.
A `fun` or `const` may have docs but needs none.

### `gen` (genes) and `type`

```dol
gen container.exists {
    identity: string
    state: string
    id: u64
    name: string = "unnamed"
    replicas: u32 = 1 where replicas > 0
}

docs {
    A container is an isolated unit with an identity and a state.
}

gen managed.container extends container.exists {
    owner: string
}

docs {
    Extends adds fields to an existing gen.
}

type Meters {
    value: f64
}
```

`type Name { ... }` is an alias for `gen` and produces the same AST. A gen body can also hold
functions (`fun`, `pub fun`, `sex fun`).

```dol
gen counter {
    value: i64 = 0

    fun get() -> i64 {
        return value
    }

    sex fun increment() {
        value = value + 1
    }
}

docs {
    A counter with a pure getter and a side-effecting increment.
}
```

### `trait`

```dol
trait container.lifecycle {
    uses container.exists
    fun is_created() -> bool
    fun is_started() -> bool
    fun is_stopped() -> bool
    law idempotent_stop(x: i64) { x == x }
}

docs {
    Lifecycle states for a container.
}
```

A trait holds `uses`, `fun` signatures (or default bodies) and laws. A state the
trait can be in is a query: `fun is_started() -> bool` (0.8's `container is started`).
A `law name(params) { expr }` must have a single expression as its body; `dol-check --verify`
proves it in Lean.

### `rule` (constraints)

```dol
sex var RESTARTS: i64 = 0
sex var MAX_RESTARTS: i64 = 5

rule container.integrity {
    holds { RESTARTS >= 0 }
    holds { RESTARTS <= MAX_RESTARTS }
}

docs {
    A container never restarts more than its limit.
}
```

A rule holds one or more `holds { <bool expression> }` checks over world state, and
docs; nothing else. A world runs every check after each committed tick and logs a broken
one as a rule-violation event. A rule with no check is an error, because it would compile
to nothing: put its sentence in a `docs` block instead.

### `role`, `action` and `norm` (RFC 0008)

```dol
sex var PLOT: i64 = 0
const QUOTA: i64 = 40
sex var FINES: i64 = 0

role commons.herder(a: i64) {
    holds { a >= 1 && a <= 3 }
}

docs {
    A herder keeps cattle on the commons.
}

action graze(by: i64, head: i64) {
    PLOT = PLOT + head
}

action report(by: i64) {
}

norm commons.quota {
    prohibit commons.herder to graze(by, head) when { PLOT + head > QUOTA }
}

docs {
    The plot never carries more than the quota.
}

norm commons.report_grazing {
    oblige commons.herder to report(by) after graze(by, head) within 10 ticks else {
        FINES = FINES + 1
    }
}

docs {
    A herder reports each grazing within ten ticks, or is fined.
}

norm commons.host {
    permit spirit to use world.time.v1 fuel 50_000_000
}

docs {
    The world needs a clock and nothing else from its host.
}
```

- A **role** is a read-only check over an actor id (an `i64`).
- An **action** is a `sex fun` whose first parameter is the actor; all its parameters are
  `i64`. Calling it runs the norm check first and returns `true` if it ran, `false` if a norm
  refused it.
- A **norm** holds one clause. `permit`/`prohibit <role> to <action>(…) [when { … }]`: a
  prohibition that applies refuses the call and records an `action_refused` event; a
  permission matters only through `overrides`, and where a permission and a prohibition both
  apply without one overriding the other, the prohibition wins (the compiler warns).
  `oblige <role> to <action>(…) after <action>(…) within N ticks [else { … }]`: the first
  action creates an obligation, due N ticks later; the required action by the same actor,
  with the same values for names both mention, discharges it; past its due tick it records
  `obligation_missed`, then runs the sanction and records `sanction_applied`.
  `permit spirit to use <family>, … [fuel N] [valid from N until N]` is the module's host
  grant: the WASM custom section `dol.capabilities.v1`.
- A world with norms calls `begin_tick(tick)` at the start of each tick, before its actions,
  and `check_rules(tick)` after them. See `worlds/spirits/commons-grazing/`.

### Snapshot and restore (RFC 0009)

A world that defines the hook `sex fun restored()` gets four exports:
`snapshot()`, `snapshot_ptr()`, `scratch_ptr(len)` and `restore(len)`. The
snapshot holds the world's named state: every `sex var` by name and type,
the committed tick, and open obligations keyed by their norm. So it restores
into a changed module, where a variable the module adds keeps its
initializer. Restore is all-or-nothing: an unknown or retyped variable, or
an obligation of a norm the module lacks, refuses the whole snapshot. After
a restore, `restored()` runs, so the world can rebuild what it derives from
its state, such as its hash:

```dol
sex fun restored() {
    commit()
}
```

A world with `restored()` keeps its state in scalar `sex var`s (integers,
floats, `bool`); `mem_static` buffers are not saved.

### `system`

```dol
system univrs.orchestrator @ 0.1.0 {
    requires container.lifecycle >= 0.0.1
    requires node.discovery >= 0.0.1
    uses auth.gate
    state tick: u64 = 0
}

docs {
    The orchestrator composes lifecycle and discovery.
}
```

The `@ version` after a system name is optional. Inside a system body, a line that starts with
`requires` must be a versioned requirement: `requires name >= | > | = X.Y.Z`.

### `evo` (evolutions)

```dol
evo container.lifecycle @ 0.0.2 > 0.0.1 {
    adds fun is_paused() -> bool
    adds pause_reason: string
    deprecates fun is_zombie() -> bool
    removes legacy_flag
    because "Operators need to pause containers without stopping them"
    migrate {
        let note = "no data migration needed"
    }
}

docs {
    Adds a paused state.
}
```

The form is `evo Name @ new_version > parent_version { ... }`. Both versions are required.
`adds` and `deprecates` take a field, a `fun` or a `uses`. `removes` takes a name. `because` takes a string.

### `fun`

```dol
fun add(a: i64, b: i64) -> i64 {
    return a + b
}

pub fun greet(name: string) -> string {
    return "hello, " + name
}

fun noop() {
}
```

The return type is optional.

#### Generics

A function or `gen` can take type parameters:

```dol
gen Pair<A, B> {
    first: A
    second: B
}

gen Maybe<T> {
    type: enum { Nothing, Just(T) }
}

fun swap<A, B>(p: Pair<A, B>) -> Pair<B, A> {
    return Pair { first: p.second, second: p.first }
}

fun max_of<T: Ord>(a: T, b: T) -> T {
    if a > b {
        return a
    }
    return b
}
```

Type parameters are strict, as in Rust:

- A value of type `T` can only be passed, returned, stored and matched. `+`, `as`, field access and calls on it are type errors.
- A bound adds operators: `T: Eq` allows `==` and `!=`; `T: Ord` adds `<`, `<=`, `>` and `>=`. Numbers meet both bounds; `bool` and `string` meet `Eq`. No other bound is accepted yet. A function's type parameter can't have a default type.
- A call chooses its type arguments. They come first from the type the call is expected to have (a `let` annotation, a parameter or a `return`), then from the arguments, with literals last. So `let a: u8 = id(5)` makes `T` a `u8`, and `same(2.5, true)` is an error. There is no `f::<T>()` syntax. When nothing fixes a type, compilation asks for an annotation: `let m: Maybe<i64> = Maybe.Nothing`.

The WASM compiler makes one copy per list of type arguments, as Rust does. A generic function that is never called emits nothing. The copies are exported under names like `max_of<i64>`. Still unsupported: methods on a generic `gen`, generic methods, bounds on a `gen`'s parameters, and polymorphic recursion (a function calling itself with an ever larger type). Each of these is a compile error.

#### String bytes: `str_len` and `str_byte`

`str_len(s)` is the length of the string `s` in bytes, and `str_byte(s, i)` is its byte at index `i`, from 0 to 255. Both return `i64`, and `i` must be an `i64`. They count UTF-8 bytes, not characters: `str_len("é")` is 2. `str_byte` traps when `i` is negative or not less than `str_len(s)`, as Rust's indexing panics. A user function with either name takes precedence (ADR-016).

```dol
fun sum_bytes(s: string) -> i64 {
    let i = 0
    let sum = 0
    while i < str_len(s) {
        sum = sum + str_byte(s, i)
        i = i + 1
    }
    return sum
}
```

#### `Option` and `Result`

`Option<T>` and `Result<T, E>` are built in, with Rust's spelling. Their variants are written without the type name, and `Some`, `None`, `Ok`, `Err`, `Option` and `Result` are reserved:

```dol
fun half(x: i64) -> Option<i64> {
    if x % 2 == 1 {
        return None
    }
    return Some(x / 2)
}

fun quarter(x: i64) -> Option<i64> {
    let h = half(x)?
    return half(h)
}

fun parse(x: i64) -> Result<i64, string> {
    if x < 0 {
        return Err("negative")
    }
    return Ok(x * 2)
}
```

- They are generic enums like `Maybe<T>` above: `match` takes `Some(v)`, `None`, `Ok(v)` and `Err(e)`, and when nothing fixes a type argument, compilation asks for an annotation (`let x: Option<i64> = None`, `let r: Result<i64, string> = Ok(3)`).
- Methods: `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap_or(d)`, `unwrap()` and `expect("message")`. `unwrap` and `expect` trap on `None` or `Err`. `unwrap_or` evaluates `d` even when there is a value, as Rust does.
- `e?` gives the value inside `e` or returns early, as in Rust. It needs an `Option` in a function that returns an `Option`, or a `Result` in a function that returns a `Result` with the same error type. Error types are never converted; anything else is a compile error.
- A record field can hold an `Option`, a `Result` or any other enum.

### `const`

```dol
const MAX_RETRIES: u32 = 3
const GREETING = "hello"
```

---

## Ontology statements

A `gen` or `type` body holds fields and functions; a `trait` adds `uses` and laws; a
`system` holds `requires`, `uses` and `state`; an `evo` holds `adds`/`deprecates` (each
followed by a field, `fun` or `uses`), `removes`, `because` and `migrate`.

| Statement | Form |
|-----------|------|
| Field | `name: Type [= default] [where expr]`, with optional `@crdt(...)` / `@personal` |
| Uses | `uses qualified.name` |
| Function | `fun name(params) [-> T] [{ body }]` |
| Law (trait) | `law name(params) { expr }` |
| Check (rule) | `holds { bool expression }` |

### Removed in 0.9

The prose statements (`subject has property`, `subject is state`, `derives from`,
`requires` with a phrase, `emits`, `matches`, `never`, `each …`, `all …`) and `has` before
a field compiled to nothing, so 0.9 removed them. Each is a parse error that names what to
write instead; `dol-migrate 0.8-to-0.9` rewrites them:

| 0.8 | 0.9 |
|-----|-----|
| `has created_at: u64 = 0` | `created_at: u64 = 0` |
| `identity has public_key` | `public_key: string` (a typed field), or a sentence in `docs` |
| `container is started` (trait) | `fun is_started() -> bool` |
| `private_key never leaves` | a sentence in `docs`; to check it, a rule's `holds { … }` or a trait `law` |

```dol
gen identity.cryptographic {
    public_key: string
    fingerprint: string
    created_at: u64 = 0
}

docs {
    A cryptographic identity. It derives from an ed25519 keypair made with
    secure randomness; signatures match the public key; the private key
    never leaves; a rotation emits key_rotated.
}
```

---

## Functions and statements

Statements inside a function body. Semicolons are optional.

<!-- fragment: checked wrapped in a fun -->
```dol
let a = 1
let b: i64 = 2
let c: i64
val d = 3
var e: i64 = 4
const F: i64 = 5
c = a + b
e = e + 1
for i in 0..10 {
    e = e + i
}
while e > 100 {
    e = e - 1
}
loop {
    break
}
if a > 0 {
    return 1
} else if a < 0 {
    return -1
} else {
    return 0
}
```

| Statement | Notes |
|-----------|-------|
| `let x [: T] [= expr]` | The value can be omitted when a type is given |
| `val x [: T] [= expr]` | Same as `let` |
| `var x [: T] = expr` | Parsed like `let`; mutability is not tracked |
| `const X [: T] = expr` | Inside a function |
| `target = expr` | Assignment to a name, field (`a.b = 1`) or index (`a[i] = 1`) |
| `for x in expr { }` | Any expression parses after `in`. The WASM backend only compiles ranges (`a..b`) |
| `while cond { }`, `loop { }` | |
| `break`, `continue`, `return [expr]` | |
| any expression | `if`, `match`, calls, `sex { }` blocks, ... |

---

## Expressions and operators

### Operators by precedence (loosest first)

| Precedence | Operators | Associativity |
|------------|-----------|---------------|
| 1 | `:=` (bind) | right |
| 2 | `\|>` (pipe) | left |
| 3 | `@` (apply) | left |
| 4 | `>>` (compose) | right |
| 5 | `->` | right |
| 6 | `..` (range) | none |
| 7 | `\|\|` | left |
| 8 | `&&` (also a single `&`) | left |
| 9 | `==`, `!=` | none |
| 10 | `<`, `>`, `<=`, `>=` | none |
| 11 | `+`, `-` | left |
| 12 | `*`, `/`, `%` | left |
| 13 | `^` (power) | right |
| 14 | `as` (cast to a type) | left |
| 15 | `.` (member) | left |

Prefix operators: `-x`, `!x`, `*x` (deref), `'x` (quote), `?Type` (reflect), `!{ expr }` (eval).
Postfix operators: calls `f(a, b)`, indexing `a[i]`, and `expr?` (try).

<!-- fragment: checked wrapped in a fun -->
```dol
let sum = 1 + 2 * 3
let pow = 2 ^ 10
let ok = a >= 0 && b != 0 || !done
let r = 0..10
let n = x as f64
let s = "hello, " + name
let m = point.distance(other)
let v = xs.map(|x| x * 2).filter(|x| x > 1)
let first = xs[0]
let value = parse(input)?
```

### Lambdas, pipes and composition

<!-- fragment: checked wrapped in a fun -->
```dol
let inc = |x: i64| x + 1
let dbl = |x: i64| -> i64 { x * 2 }
let both = inc >> dbl
let out = 5 |> inc |> dbl
```

#### Lambdas in the WASM backend

Checked on 2026-12-24 against `tests/closures.rs` and `tests/wasm_execution.rs`
(`hir_differential`). The test that backs each statement is named in brackets.

**What works** (HIR emitter only):

- A lambda with typed parameters compiles, is a value of function type `(A) -> B`, and can be
  called, passed to a function and returned from one
  [`non_capturing_lambda_called_indirectly`, `lambda_passed_to_higher_order_function`,
  `closure_escapes_its_defining_function`].
- A lambda can capture locals, including other closures and lists and tuples. A capture is a
  copy of the value, so assigning a captured scalar after the capture is a compile error
  [`capturing_closure`, `nested_closures`, `closures_over_collections`,
  `assigning_a_captured_scalar_is_rejected`].
- **Immediately-invoked lambda (IIFE).** `(|x: i64| x + 1)(41)` returns `42`; a block body with a
  declared result type and a captured local work the same way [`iife_expression_body_returns_its_value`,
  `iife_block_body_with_return_type_returns_its_value`, `iife_can_capture_a_local`].
- **The unit IIFE.** `(|| {})()` and `(| | ())()` run and yield unit. As a statement this is fine
  [`iife_with_unit_result_is_a_statement`, `iife_whose_body_is_the_unit_literal`]. You cannot bind
  the unit result with `let` [`binding_a_unit_iife_result_is_rejected`].
- A zero-parameter lambda is written `|| 42` (ADR-018). Where an operand is expected, `||`
  is an empty parameter list; after an operand it is still logical or, so `a || b` is unchanged
  and `a || || 1` is an error [`acceptance_double_bar_empty_parameter_list`,
  `double_bar_is_an_empty_parameter_list_only_in_operand_position`,
  `guard_logical_or_in_every_position`]. `| | 42`, with a space, still works
  [`empty_parameter_list_with_a_space_between_the_bars_works`].
- **A named function is a value** of its function type (ADR-018): `let g = inc` and
  `apply(inc, 1)` work, and the type checker checks it like any other value. A local of the
  same name shadows the function [`acceptance_named_function_as_value`,
  `local_shadows_a_function_used_as_a_value`, `function_value_is_type_checked`].

<!-- fragment: checked wrapped in a fun -->
```dol
let a = (|x: i64| x + 1)(41)
let z = || 42
let b = z()
```

DOL has no statement terminator, so a line that starts with `(` continues the previous
expression: `z()` followed by a line `(|| {})()` parses as the call `z()(|| {})()`, which
fails to compile [`parenthesised_line_continues_the_previous_expression`]. Put a unit IIFE
first in its block, or call it through a name.

**What does not work:**

- A lambda parameter without a type: `|x| x + 1` is rejected [`lambda_parameter_needs_a_type_annotation`].
- The old AST emitter has no lambdas at all [`ast_emitter_rejects_every_lambda`]. The compiler
  uses it only when the HIR emitter declines a function, so in practice a lambda that the HIR
  emitter rejects fails to compile.

**A lambda may not capture a map or record** (ADR-017). Capturing one would share it with
the code that created it, so it is a compile error that names the variable:
``closure captures `p` of record type `Point`; pass it as a parameter (ADR-017)``. Pass the
record or map as a parameter instead [`rejected_read_of_a_captured_record_written_later`,
`rejected_closure_insert_into_a_captured_map`, `guard_record_passed_as_argument_still_works`].
Numbers, booleans, strings, lists, tuples and closures are still captured by copy.

**Function types say whether they perform effects** (ADR-019). `(A) -> B` is pure;
`sex (A) -> B` may perform effects. A lambda is effectful when its body calls a `sex fun`
or an effectful function value, or reads or writes a `sex var`; creating a lambda is not an
effect. A pure function type is accepted where an effectful one is expected, never the
reverse, so an effectful closure cannot reach a pure parameter, an annotated `let` or a pure
result, and a pure function may not call a parameter of type `sex (A) -> B`. The effect is
erased in WASM: both are the same `i64` closure
[`acceptance_effectful_closure_rejected_by_pure_parameter`,
`effectful_closure_into_sex_parameter_runs`, `effects_cannot_reach_a_pure_function_type`,
`pure_function_cannot_call_an_effectful_parameter`,
`guard_shadowing_and_unused_effectful_lambdas_stay_pure`].

<!-- fragment: checked -->
```dol
sex fun apply_fx(g: sex (i64) -> i64, x: i64) -> i64 {
    return g(x)
}
```

A pure function that calls a `sex fun` directly by name is still accepted
[`today_pure_function_calls_a_sex_fun_directly`]; that is the ADR-006 gap, not part of ADR-019.

**Closures stay inside the module** (ADR-020). A closure is an instance-local `i64` (table
slot and environment pointer), so a function whose parameters or result hold a function type
is compiled and callable inside the module but not exported, and the compiler warns:
``warning: `mk` is not exported: its signature holds a closure, which has no meaning outside
the module (ADR-020)``. A host cannot pass a callback in or receive one until closures have a
portable identity (a later ADR) [`acceptance_closure_signatures_are_not_exported`,
`closure_signatures_stay_inside_the_module_with_a_warning`,
`guard_internal_closures_still_work_when_boundary_is_closed`].

### `if` and `match`

<!-- fragment: checked wrapped in a fun -->
```dol
let sign = if n > 0 { 1 } else if n < 0 { -1 } else { 0 }

let label = match opt {
    Some(v) if v > 100 => "big",
    Some(v) => "small",
    None => "none"
}

let kind = match code {
    1 | 2 => "low",
    (a, b) => "pair",
    _ => "other"
}
```

Patterns: `_`, literals, identifiers, constructors `Some(x)`, tuples `(a, b)`, or-patterns
`a | b`, and guards `if cond`. A match arm can be `pattern => expr` or `pattern { block }`.

### Collections, tuples and struct literals

<!-- fragment: checked wrapped in a fun -->
```dol
let list = [1, 2, 3]
let pair = (1, "one")
let unit = ()
let p = Point { x: 1.0, y: 2.0 }
let m = Map::new()
```

A struct literal needs a capitalised type name: `Point { x: 1 }`.

### Logic and meta-programming

<!-- fragment: checked wrapped in a fun -->
```dol
let all_equal = forall x: i64. x == x
let q = 'expr
let e = !{ 1 + 2 }
let t = ?Point
let i = [| add a b |]
let m = #stringify(x)
```

These forms parse into the AST. The WASM backend compiles lambdas (next subsection). It still
**cannot compile** `sex { }` blocks, quote/eval/reflect, idiom brackets or `this`. It also
cannot compile `for` loops over anything other than a range or a list. The tuple, list, cast and
`?` parts of this list were not re-checked when the lambda text was corrected. See
[`docs/DOL-STATUS-2026-11.md`](../DOL-STATUS-2026-11.md) §5 and the tests in
`tests/wasm_execution.rs`.

> **No type checking.** `fun f() -> i64 { return "hello" + true }` parses and passes
> validation in 0.8.2.

---

## Side effects (`sex`)

`sex` marks side-effecting code.

```dol
sex var REQUEST_COUNT: i64 = 0

sex fun log_line(msg: string) {
    println(msg)
}

sex fun host_log(level: i32, ptr: i32, len: i32)

sex extern fun c_abs(x: i32) -> i32

fun tick() -> i64 {
    sex {
        log_line("tick")
    }
    return 0
}
```

- `sex fun name(...) { ... }`: a side-effecting function.
- `sex fun host_*(...)` **without a body**: in 0.8.2 this is a host import. The WASM backend
  imports it from module `vudo` with the VUDO VM's signature (`src/wasm/host_abi.rs`). A
  bodiless `sex fun` the VM doesn't provide is a compile error.
- `sex extern [ "abi" ] fun name(...) [-> T]`: parses, but the AST stores it only as a
  placeholder.
- `sex var NAME: T = value`: a mutable global.
- `sex { ... }`: a side-effect block inside a function. Its body holds `let`/`var`
  statements and expressions; plain assignment (`x = 1`) is not accepted inside it.

---

## Modules and imports

```dol
module app.main @ 1.0.0

use std.io
use app::{Point, Size}

fun main() -> i32 {
    return 0
}
```

`parse_file_all` skips the `module` line and `use` lines. To keep them in the AST, use
`metadol::parse_dol_file`. The `use` forms are:

- `use a.b`
- `use a::b`
- `use a::{X, Y as Z}`
- `use a::*`
- `use @org/pkg`
- `pub use ...`

### `use` when compiling to WASM

`dol compile app.dol` resolves `use` (ADR-015); the library function `metadol::wasm::modules::resolve_file` does the same, and `resolve_source` does it from a bundle of sources in memory (keys like `ui/frame.dol`), for the browser compiler. Only one form is accepted, a brace list:

```dol
module app

use ui.text.{ draw_int, text_width as width }
```

- `use a.b.{ … }` loads `a/b.dol`. It is looked up first in the entry file's directory, then in `worlds/lib` of the nearest ancestor directory that has one. The file must start with `module a.b`.
- An imported item must be `pub`, as in Rust. A module's `sex var` can't be imported: write a `pub` function that reads or changes it.
- A library may hold `trait`s (ADR-015 amendment). The `fun`s of a `pub trait` are imported by name like module functions: `use music.harmony.{ Ratio, same }`. The trait's `law`s stay in the library, where `dol-check --verify` proves them; they are not merged into the world. A library trait holds only `fun`s and `law`s, can't be generic yet, and its `fun` names share the module's namespace. A host import (a bodiless `sex fun`) can be declared in several modules with the same signature; it is merged once.
- Only what the program uses is compiled: each imported item, and what it needs from its own module. Library declarations get their module's name, such as `ui::text::draw_int`, so a library helper never clashes with a name in the app. They are exported under that name.
- These are compile errors, each naming the file and line of the `use`:
  - an unknown module or item;
  - a header that doesn't match the path;
  - a private item;
  - an import cycle;
  - a name defined twice (rename one with `as`);
  - `*`, `pub use` and module aliases;
  - registry, git and URL imports (`use @org/pkg`).
- `WasmCompiler::compile_file` on an already-parsed file does not resolve imports. It still warns that a `use` has no effect.

---

## Attributes and annotations

```dol
#[wasm_export]
pub fun add(a: i64, b: i64) -> i64 {
    return a + b
}

gen document {
    @crdt(immutable) id: string
    @crdt(lww) title: string
    @crdt(peritext) body: string
    @crdt(or_set) tags: Vec<string>
    @crdt(pn_counter, min_value=0) views: i64
    @personal author_email: string
}

docs {
    A collaborative document.
}
```

The valid `@crdt` strategies are `immutable`, `lww`, `or_set`, `pn_counter`, `peritext`, `rga`
and `mv_register`. Any other name is a parse error. `@crdt` produces a real `CrdtAnnotation` in
the AST.

---

## Spellings removed in 0.9

The pre-0.8 keywords and type names were deprecated in 0.8 and are parse errors in 0.9.
Each error names the replacement, for example
`` DOL 0.9 removed `gene`: write `gen` ``. To convert files, run
`dol-migrate 0.8-to-0.9 <path>`. A law's `exegesis { }` clause is removed too: put its
sentence in the trait's docs block.

| Removed | Use instead |
|------------|-------------|
| `gene` | `gen` |
| `constraint` | `rule` |
| `evolves` | `evo` |
| `exegesis` | `docs` |
| `Int8`..`Int64`, `UInt8`..`UInt64` | `i8`..`i64`, `u8`..`u64` |
| `Float32`, `Float64` | `f32`, `f64` |
| `Bool`, `String` | `bool`, `string` |
| `Void` | `()` |
| `List<T>`, `Optional<T>` | `Vec<T>`, `Option<T>` |

---

## Accepted but ignored

These constructs parse in 0.8.2 but have no effect, or are dropped from the AST:

- **Visibility on declarations**: `pub`, `pub(spirit)` and `pub(crate)` are accepted, but the
  AST always records `Private`. Inside a gen body, `pub fun` is the exception: it is kept.
- **Generic parameters on `rule` and `system`** are skipped. On `fun`, `gen`, `type` and
  `trait` they are kept (see [Generics](#generics)).
- **A `rule name { ... }` nested inside a gen body**: the body is discarded. Only the name is
  kept, as a `requires` statement.
- **A `law` inside a gen body** is skipped. A `law` inside a `trait` is parsed.
- **`mod name { ... }` blocks** in the middle of a file are skipped entirely. As the **first**
  item of a file, `mod name { ... }` is a parse error.
- **`#[test]` functions** are skipped.
- **`docs` blocks** written inside a body before other statements, or standalone at top level,
  are skipped.
- **`state` declarations in `system`** and **`migrate` blocks in `evo`** are parsed and then
  dropped.

---

## Not yet supported in 0.8.2

These forms appear in older docs and examples but **do not parse**:

| Construct | Status |
|-----------|--------|
| `let mut x = ...` | Parse error. Use `let x` or `var x`; mutability is not tracked |
| `x += 1` (also `-=`, `*=`, `/=`) | Parse error. Write `x = x + 1` |
| `&T` (reference types) | Parse error |
| `[T]` (array types) | Parse error. Use `Vec<T>` |
| `*T` (pointer types, e.g. `*Void`) | Parse error |
| `fun id<T>(x: T)` | Function generics: parse error |
| `impl X { }` | Parse error |
| top-level `spirit X { }` | Parse error |
| `extern fun ...` / `extern sex fun ...` | Parse error. Use `sex extern fun` or a bodiless `sex fun` |
| `fun f() -> T with IO` | Effect rows: parse error |
| `gen name @ 1.0.0 { }` | Versioned gen headers: parse error. Only `system` takes `@ version` |
| `evo A > B { }` (no `@`), `added ...` | Parse error. Use `evo A @ new > old { adds ... }` |
| `gen A evolves B { }` | Parse error |
| `type X is enum { }` | Parse error. Use `has kind: enum { ... }` |
| `` `x `` and `~x` (quasi-quote) | Parse error |
| `a implies b` | Lexed, then rejected as an invalid binary operator |
| `container uses network` (subject form of `uses`) | Parse error. `uses` takes no subject |
| `provides`, `exists`, `not` | No grammar rule |
| Struct patterns with field shorthand, e.g. `Shape.Circle { r } =>` | Parse error |
| `1e9`, `1_000`, `0x10` | Mis-lexed without an error (see [Literals](#literals)) |

---

## File extensions

| Extension | Purpose |
|-----------|---------|
| `.dol` | DOL source file |
| `.dol.test` | Test spec read by `dol-test` (a separate format) |
