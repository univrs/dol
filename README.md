# DOL — Design Ontology Language

[![CI](https://github.com/univrs/dol/actions/workflows/ci.yml/badge.svg)](https://github.com/univrs/dol/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/dol.svg)](https://crates.io/crates/dol)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![Rust Version](https://img.shields.io/badge/rust-1.84%2B-orange.svg)](https://www.rust-lang.org)

> [!CAUTION]
> DOL is an experimental research project. It changes often, has no stability guarantees, and is not production software. No support is provided (see [SUPPORT.md](SUPPORT.md)). Read [Known limitations](#known-limitations) before relying on it.

DOL is a declarative DSL for ontology-first development. You declare what a system *is* — genes (data shapes), traits (behaviours), rules (invariants), systems (compositions) and evolutions (version lineage), each with a `docs` block — and the toolchain parses, validates and generates code from it. The language also has functions, pattern matching, effects (`sex`) and meta-programming.

This README describes **crate `dol` v0.9.0** (library name `metadol`). For the current release notes see [CHANGELOG.md](CHANGELOG.md); for a line-by-line audit see [docs/DOL-STATUS-2026-11.md](docs/DOL-STATUS-2026-11.md) (a dated 2026-11-20 snapshot, partly reconciled 2026-11-26, before 0.8.3).

> **About "DOL 2.0".** Older docs call the language "DOL 2.0". That is a historical name for the generation of the language that added expressions (functions, `match`, lambdas, pipes, quote/eval, `sex` effects) on top of the original declarative DOL 1.x. It is not a version number and there is no separate DOL 2.0 specification. The only enforced version is the crate version.

---

## What's new in 0.9.0: a cleaner language (breaking)

0.9 removes what never did anything and what was spelled two ways. Run `dol-migrate 0.8-to-0.9 <path>` first: it rewrites what it can and lists what needs a person.

- **Fields are `name: type`**, without `has`.
- **Prose statements are errors** (`x has y`, `x is s`, `derives from`, `requires`, `each`, `all`, …). They compiled to nothing; the migrator moves their text into the `docs` block, and turns a trait's `x is s` into `fun is_s() -> bool`.
- **A rule needs `holds` checks**: one without would compile to nothing.
- **A `docs` block is required** on a gen, trait, rule, system and evo (by the validator; the WASM compiler does not require it).
- **The 0.8 spellings are errors**: `gene`, `constraint`, `evolves`, `exegesis`, and `Int64`, `String`, `Bool`, `Void`, `List<T>`, `Optional<T>`, … Each error names the replacement.
- **Lean 4**: `dol-check --verify` translates a file to Lean and checks that every law is proved.

Details: [changelog](CHANGELOG.md#090---2026-12-23).

## What's new in 0.8.5

API documentation on [docs.rs](https://docs.rs/dol). Earlier releases have none there, because the docs build asked for the `mlir` feature, which needs an LLVM version docs.rs does not have. The language and compiler are unchanged from 0.8.4 ([changelog](CHANGELOG.md#085---2026-12-20)).

## What's new in 0.8.4: world Spirits in DOL

A world Spirit can now be written and compiled in DOL alone, with no Rust: 0.8.4 is the first release with the `vudo_world_v1` host functions, raw memory, bit and float built-ins, and exact `i32` exports. [`worlds/spirits/hello-dol`](https://github.com/univrs/dol/tree/main/worlds/spirits/hello-dol) is a complete example.

Code that reads a global now compiles like any other code, `const` works, and several wrong results are fixed:

```dol
const LIMIT: u64 = 10

sex var CALLS: i64 = 0

pub fun ratio(x: u64) -> u64 {
    CALLS = CALLS + 1
    if x != 0 && LIMIT / x > 1 {
        return LIMIT / x
    }
    return 0
}
```

Two results differ from 0.8.3: `u64` values are unsigned in `/`, `%` and comparisons, and `&&`/`||` evaluate their right side only when needed. `dol compile --deny-fallback` lists any function that still needs the old code generator. See [CHANGELOG.md](CHANGELOG.md#084---2026-12-20).

### The VUDO host ABI

DOL-compiled Spirits now link and run in the VUDO VM. A bodiless `sex fun host_*` declaration compiles to a WebAssembly import from module `vudo`, with the exact signature the VM linker registers (`src/wasm/host_abi.rs`). There are 16 host functions:

| Area | Functions |
|------|-----------|
| Time / random | `host_time_now`, `host_random_bytes` |
| Logging | `host_log` |
| Storage | `host_storage_read`, `host_storage_write`, `host_storage_delete` |
| Network | `host_network_connect`, `host_network_listen`, `host_network_broadcast`, `host_network_recv` |
| Credit | `host_credit_balance`, `host_credit_transfer`, `host_credit_reserve`, `host_credit_release`, `host_credit_consume`, `host_credit_available` |

```dol
sex fun host_log(level: i64, msg: string) -> i64

sex fun hello() -> i64 {
    return host_log(2, "hello from DOL")
}
```

A `string` argument lowers to a `(ptr, len)` pair, and modules that import pointer-taking host functions export `memory`. Declaring a `host_*` function the VM does not provide, or with the wrong arity or parameter types, is a compile error.

---

## Installation

All command-line tools are behind the `cli` feature:

```bash
cargo install dol --features cli
```

This installs `dol-parse`, `dol-check`, `dol-test`, `dol-codegen`, `dol-migrate`, `dol-mcp`, `dol-build` and `dol-build-crate`. There is no single `dol` binary. Without `--features cli`, no DOL tools are installed.

From source:

```bash
git clone https://github.com/univrs/dol.git
cd dol
cargo build --features cli --bins
```

Requires Rust 1.84 or later.

To use DOL as a library:

```toml
[dependencies]
dol = "0.9.0"                                          # parser, validator, codegen, transforms
# dol = { version = "0.9.0", features = ["wasm-compile"] }  # + direct WASM compiler
```

The library is imported as `metadol`, not `dol`.

### Cargo features

| Feature | Enables |
|---------|---------|
| *(default)* | Lexer, parser, AST, validator, typechecker, HIR lowering, Rust/TypeScript/JSON Schema codegen, macros, reflection, transforms |
| `cli` | The command-line tools (implies `serde`) |
| `serde` | Serialization of the AST; required by the MCP server |
| `wasm-compile` | Direct DOL → WASM compiler (`metadol::compile_source`, `WasmCompiler`); browser-compatible |
| `wasm-runtime` | WASM execution via `wasmtime` (native only) |
| `wasm` | `wasm-compile` + `wasm-runtime` |
| `mlir`, `wasm-mlir` | Experimental MLIR backend. Needs MLIR/LLVM development headers; not built in CI |
| `vudo` | The `dol` binary (`dol compile`, `dol run`, `dol check`, `dol repl`). Up to 0.8.5 it was named `vudo`; the VUDO CLI in univrs/vudo is now the only `vudo`. |

---

## Quick start

Create `example.dol`:

```dol
gen user.account {
    id: u64
    email: string
    active: bool
}

docs {
    A user account is an authenticated entity with a unique id,
    an email address and an active flag.
}

trait user.authenticatable {
    uses user.account
    fun authenticate(token: string) -> bool
    fun is_locked() -> bool
}

docs {
    An authenticatable account checks a login token, and can be locked.
}

sex var FAILED_LOGINS: i64 = 0
sex var LOCK_AFTER: i64 = 5

rule user.lockout {
    holds { FAILED_LOGINS >= 0 }
    holds { FAILED_LOGINS <= LOCK_AFTER }
}

docs {
    Failed logins are counted, and never pass the lockout limit: the
    world checks both after every tick and logs a rule violation if
    one breaks.
}
```

Generate code from it:

```bash
dol-codegen --target rust example.dol         # Rust structs/traits
dol-codegen --target typescript example.dol   # TypeScript
dol-codegen --target jsonschema example.dol   # JSON Schema
```

`dol-codegen`, `dol-parse` and `dol-check` all read every declaration in the file (as of 0.8.3 the CLIs use `parse_dol_file`, which keeps all declarations; the pre-0.8.3 first-declaration-only behavior is fixed).

### As a library

```rust
use metadol::{parse_file_all, validate};

let source = std::fs::read_to_string("example.dol")?;
let decls = parse_file_all(&source)?; // every declaration in the file

for decl in &decls {
    let result = validate(decl);
    println!("{}: valid = {}", decl.name(), result.is_valid());
}
```

Use `parse_file_all` (or `metadol::parse_dol_file`, which also returns `module`/`use` headers). `metadol::parse_file` returns only the first declaration.

---

## The language (v0.9)

### Keywords

| Keyword | Removed in 0.9 |
|---------|----------------|
| `gen` | `gene` |
| `rule` | `constraint` |
| `evo` | `evolves` |
| `docs` | `exegesis` |

The 0.8 spellings are parse errors in 0.9 that name the replacement; `dol-migrate 0.8-to-0.9` renames them.

Other top-level declarations: `type`, `trait`, `system`, `fun`, `sex`, `const`, `use`, `mod`/`module`.

### Removed in 0.9: prose statements

Before 0.9 a body could hold English-like statements: `container has identity`, `container is running`, `x derives from y`, `x requires y`, `x emits e`, `x matches y`, `x never changes`, `each …` and `all …`, as well as `has` before a field. None of them compiled to anything: the Rust and TypeScript output for a rule was a validator that always returned `true`. In 0.9 each is a parse error that says what to write instead:

| 0.8 | 0.9 |
|-----|-----|
| `has id: u64` | `id: u64` |
| `container has identity` | a typed field `identity: string`, or a sentence in `docs` |
| `container is running` (in a trait) | `fun is_running() -> bool` |
| any other prose statement | a sentence in `docs`; to check it, a rule's `holds { … }` or a trait `law` |
| a `rule` with no `holds` | an error: give it a check, or keep its sentence in `docs` |
| a `rule` or `law` inside a gen or system | a top-level `rule`; a `law` in a trait |

`dol-migrate 0.8-to-0.9` does these rewrites for you and lists the ones that need a person.

### Types

Types follow Rust naming: `i8`…`i128`, `u8`…`u128`, `f32`, `f64`, `bool`, `string`, `()`, `Vec<T>`, `Option<T>`. The 0.8 names (`Int64`, `UInt64`, `String`, `Bool`, `Void`, `List<T>`, `Optional<T>`, …) are parse errors in 0.9; `dol-migrate 0.8-to-0.9` renames them.

### Ontology declarations

Write each `docs { }` block **after** the closing brace of its declaration. A `gen`, `trait`, `rule`, `system` or `evo` must have one: missing docs are an error. A `fun` or `const` may have docs but needs none; meaning lives in its types. Short docs are a warning.

```dol
system user.directory @ 0.1.0 {
    requires user.account >= 0.1.0
    requires user.authenticatable >= 0.1.0
}

docs {
    The directory composes accounts and authentication.
}

evo user.account @ 0.2.0 > 0.1.0 {
    adds display_name: string
    because "users asked for a visible name"
}

docs {
    Version 0.2.0 adds a display name to accounts.
}
```

### Functions and control flow

```dol
fun classify(n: i64) -> string {
    match n {
        0 => "zero",
        x if x < 0 => "negative",
        _ => "positive"
    }
}

fun sum_to(limit: i64) -> i64 {
    var total: i64 = 0
    for i in 0..limit {
        total = total + i
    }
    return total
}

fun pipeline(x: i64) -> i64 {
    val double = |v: i64| v * 2
    return x |> double
}
```

The parser also accepts `if`/`else`, `while`, `loop`/`break`, `?`, method calls, struct literals, tuples, function types such as `(i64) -> bool`, `::` paths, and the `>>` composition operator.

### CRDT annotations

```dol
gen chat.message {
    @crdt(lww)
    text: string

    @crdt(or_set)
    reactions: Set<string>

    @crdt(pn_counter)
    likes: i64
}

docs {
    A chat message whose text is last-writer-wins, whose reactions
    are an add-wins set and whose like count is a PN-counter.
}
```

The validator checks that each strategy fits its field type. The MCP tool `recommend_crdt` suggests strategies.

### Meta-programming

The core library implements quote (`'expr`), eval (`!expr`), reflection (`?Type`), idiom brackets (`[| f x y |]`) and macros (`#name(...)`):

```dol
fun meta() -> i64 {
    val expr = '(1 + 2 * 3)
    val result = !expr
    return result
}
```

There are 20 built-in macros: `#derive`, `#stringify`, `#concat`, `#env`, `#option_env`, `#cfg`, `#file`, `#line`, `#column`, `#include_str`, `#assert`, `#assert_eq`, `#assert_ne`, `#debug_assert`, `#format`, `#dbg`, `#todo`, `#unreachable`, `#compile_error`, `#vec`.

Meta-programming is evaluated by the in-library interpreter. The WASM backend does not support it yet.

---

## Command-line tools

All need `--features cli`.

| Tool | What it does |
|------|--------------|
| `dol-parse` | Parse files and print a summary (`--format pretty\|json\|compact\|debug`), with `--tree-shake`. Parses the whole file and lists every declaration (`--format json` emits a `declarations` array per file). |
| `dol-check` | Validation gate for CI: `--require-exegesis`, `--strict`, `--typecheck`, `--ci`. Parses and checks every declaration in the file; unparseable trailing content is an error. |
| `dol-test` | Generate Rust tests from `.dol.test` files (`generate`, `validate`, `plan`). |
| `dol-codegen` | Generate Rust, TypeScript or JSON Schema (`--target rust\|typescript\|jsonschema`). |
| `dol-migrate` | Rewrite syntax: `0.8-to-0.9` (fields without `has`, prose statements into `docs`, trait `is` into state queries; what it cannot rewrite it lists for a person), `0.7-to-0.8` and `0.2-to-0.3`. `--dry-run` / `--diff` preview only (add `--write` to apply with a diff); with neither flag files are rewritten in place. Comments, strings and `docs` bodies are never changed. |
| `dol-mcp` | Model Context Protocol server over stdio (`dol-mcp serve`), plus `dol-mcp manifest` and `dol-mcp tool <name> key=value`. |
| `dol-build` | Spirit project → Rust → `wasm32` + JS bindings. **Experimental:** it fails on all 9 example Spirits in `examples/spirits/`. |
| `dol-build-crate` | Generate a Rust crate from DOL files (used by the self-hosting bootstrap). **Experimental.** |

### MCP tools

`dol-mcp` exposes these tools by name: `parse`, `typecheck`, `compile_rust`, `compile_typescript`, `compile_wasm`, `eval`, `reflect`, `format`, `list_macros`, `expand_macro`, `validate_schema`, `recommend_crdt`, `explain_strategy`, `generate_example`, `generate_schema_from_description`, `validate_and_suggest`, `get_suggestions`.

`compile_wasm` and `format` currently return "not yet implemented". The server handles the JSON-RPC methods `initialize` (which returns the tool manifest) and `tools/call`; it does not implement `tools/list`.

```bash
dol-mcp tool parse 'source=gen point { x: i64 }'
```

---

## Compiling to WebAssembly

With the `wasm-compile` feature, `metadol::compile_source` compiles DOL source directly to a WASM module:

```rust
let source = r#"
sex fun host_log(level: i64, msg: string) -> i64

sex fun hello() -> i64 {
    return host_log(2, "hello from DOL")
}
"#;
let spirit = metadol::compile_source(source, "hello.dol")?;
std::fs::write("hello.wasm", &spirit.wasm)?;
```

The resulting module imports `vudo.host_log` and runs in the VUDO VM (`univrs/vudo`). The WASM backend covers a subset of the language; see below.

---

## AST transforms

```rust
use metadol::transform::{ConstantFolding, DeadCodeElimination, IdiomDesugar, PassPipeline};

let mut pipeline = PassPipeline::new();
pipeline
    .add(ConstantFolding::new())
    .add(DeadCodeElimination::new())
    .add(IdiomDesugar::new());
let optimized = pipeline.run_all(decls)?;
```

| Pass | Path | Description |
|------|------|-------------|
| `ConstantFolding` | `metadol::transform` | Evaluate constant expressions |
| `DeadCodeElimination` | `metadol::transform` | Remove unreachable code |
| `IdiomDesugar` | `metadol::transform` | Rewrite `[\| f x y \|]` to `f <$> x <*> y` |
| `Simplify` | `metadol::transform::passes` | Simplify expressions (double negation, identity operations) |
| `TreeShaking` | `metadol::transform` | Drop declarations unreachable from the roots (used by `dol-parse --tree-shake`) |

---

## Component status (v0.9.0)

| Component | Status | Notes |
|-----------|--------|-------|
| Lexer, parser, AST | Real | Some syntax is parsed then discarded (see below) |
| Validator | Real, shallow | Checks naming, docs and CRDT strategies; does **not** enforce types |
| Typechecker | Gradual | `dol-check --typecheck` enforces primitive type mismatches in function bodies and resolves undeclared type names; user-defined/generic/tuple/numeric-width checks are not yet enforced |
| HIR lowering | Real | Used by the WASM backend for free functions (HIR emitter); gene methods and functions that use records fall back to the older AST emitter |
| Direct WASM backend + VUDO host ABI | Beta | Subset of the language |
| Rust codegen | Real, quality varies | Output does not always compile standalone |
| TypeScript / JSON Schema codegen | Real, quality varies | Emits typed `has x: T` fields (0.8.3); previously these were silently dropped |
| `dol-migrate`, `dol-test` | Real | |
| `dol-mcp` | Real | `compile_wasm` and `format` are stubs |
| Macros, reflection, quote/eval | Real in the library | Not supported by the WASM backend |
| `dol-build` (Spirit → Rust → WASM) | Experimental | Fails on the example Spirits |
| LLVM native backend (`llvm-backend/`) | Beta | Separate crate, not published, not in CI; needs a manual LLVM 18 setup |
| MLIR backend (`mlir` feature) | Experimental | Largely stubs; not in CI |
| `dol` binary | Builds | With `--features vudo` |
| Automerge codegen (`crates/dol-codegen-rust`) | Experimental | Separate unpublished crate, not wired into any CLI |
| Self-hosting (`dol/*.dol`) | Not working | The sources parse, but the generated Rust crate does not compile |

---

## Known limitations

- **`dol-parse` and `dol-check` parse the whole file** (fixed in 0.8.3): every declaration is reported and unparseable trailing content is an error. The library `metadol::parse_file`/`parse_and_validate` still return only the first declaration — use `metadol::parse_dol_file` / `parse_file_all` for whole-file parsing.
- **Type enforcement is gradual.** `dol-check --typecheck` (and `ValidationOptions { typecheck: true }`) now checks `fun` bodies for primitive type mismatches — `let x: T = e` and `return e` against the declared type — and resolves type names declared nowhere. Not yet enforced: user-defined, generic, tuple and function types; numeric widths and signedness (`n: u32 = -1` passes); and field access (`a.b`). Those have `#[ignore]`d tests in `tests/type_enforcement.rs`.
- **Parsed but discarded:** `pub` visibility, generic parameters on `gen`/`trait`, the contents of `mod x { … }`, and a `docs` block placed inside a `gen` body that has fields (put `docs` after the closing brace instead).
- **Not parseable** (even though some older docs show it): `let mut`, `+=`, `&T`, `[T]`, generic functions `fun id<T>(…)`, `impl`, top-level `spirit`, `extern`, `with IO` effect annotations, quasi-quote, versioned headers like `gen name @1.0.0 {`, and float exponents such as `1e9`.
- **WASM is a subset.** Not supported: sized integers below 64 bits (`i32` is exact only in exports), `as` casts, fixed arrays, records in free functions, patterns with a payload (`Some(x)`), or-patterns, `Map`, `sex { }` blocks, `?`, quote/eval and other meta-programming, idiom brackets and `this`. `f32` is computed as `f64`. Lists and tuples cannot be nested, passed or returned. Imports are not resolved: a `use` gives a warning and has no effect. Strings cannot be joined (`+` is a compile error). `println` is unknown. Purely declarative files compile to an empty module.
- **Self-hosting does not work.** The bootstrap sources in `dol/` parse, but the crate generated from them fails to compile.
- **MLIR is experimental** and does not build without MLIR headers.
- `docs/grammar.ebnf` is out of date: it describes only the original declarative language. The de facto specification is `src/lexer.rs`, `src/parser.rs` and [CHANGELOG.md](CHANGELOG.md).

---

## Testing

```bash
cargo test                             # default features
cargo test --features cli,serde,wasm   # CLI and WASM, including doctests
```

For 0.9.0, `cargo test --features cli,serde,wasm` ran 2,856 tests (including doctests) with 0 failures. These counts cover the root crate only. The crates under `crates/`, `apps/`, `llvm-backend/` and `benchmarks/` are not part of a Cargo workspace and are not built in CI.

---

## Roadmap (planned, not implemented)

None of the following exists yet:

- Type errors failing validation by default.
- `Some`/`None`, `Ok`/`Err` and `?` in WASM; sized integers, `as` casts and imports between files (planned for 0.8.5).
- Fixed arrays, records in every function, and joining strings in WASM.
- A specification and grammar for the language as implemented.
- A self-hosting compiler.
- A package registry for Spirits.
- A language server (an LSP completion library exists in `src/lsp`, but no server).

---

## Documentation

- [docs/DOL-STATUS-2026-11.md](docs/DOL-STATUS-2026-11.md) — dated status audit (2026-11-20 snapshot, reconciled 2026-11-26; older than this release; see CHANGELOG.md)
- [CHANGELOG.md](CHANGELOG.md) — release history
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — architecture reference (written for v0.8.0)
- [docs/tutorials/](docs/tutorials/) — tutorials (some examples predate v0.8 syntax)
- [API docs on docs.rs](https://docs.rs/dol)
- [learn.univrs.io](https://learn.univrs.io) — learning site for the Univrs ecosystem

---

## Contributing

This project is not accepting external contributions or pull requests.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

---

DOL is part of the [Univrs](https://github.com/univrs) ecosystem. DOL-compiled Spirits run in the VUDO VM, the application layer of DOLOS.
