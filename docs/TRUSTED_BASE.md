# Trusted base

What a claim about a DOL model rests on: what is proved, what is trusted
without proof, what is only tested, and the holes we know of. Any doc,
release note or run record that calls something *verified* or *proved*
must be true under this page. Roadmap step L4 keeps it current; issue #116
asked for it, after the threat model of Anthropic's Rattle
(`rattle/docs/THREAT_MODEL.md`).

Last checked against `main` on 2026-12-21.

## The short version

**No DOL source is proved today.** The proofs in `lean/` are about
hand-written Lean models of DOL and Rust code. Nothing checks that the
models match the code, except a person reading both. Generating Lean from
DOL is roadmap step L4. Contracts on `fun` are step L14.

## What is proved

The Lean gate proves these, with no `sorry`, no extra axioms, no
`native_decide`, and no `@[implemented_by]` or `@[extern]`. The checks are
`lean/scripts/verify.sh` and CI job `lean.yml`. The gate's own self-test
rejects one fixture for each of those cases.

| Module | Claim | About |
|---|---|---|
| `DolLean.Crdt.Lww` | Last-writer-wins merge is idempotent and associative, and commutative for coherent writes. It is not commutative without coherence. | a Lean model of `@crdt(lww)` |
| `DolLean.Economics.Conservation` | No ledger operation creates credits except a recorded `fund`. Totals are conserved through transfer, reserve, commit and release, and over any run of operations. | a Lean model of the univrs-enr credit ledger |
| `DolLean.Examples.Ledger` | Type-checks only. | the design doc's example |

Modelling gaps these proofs do not cover:
- Conservation uses `Nat` balances. The Rust code uses saturating `u64`, which can lose credits at `u64::MAX`.
- The fee sink is a modelling assumption.

## What is trusted, not proved

| Part | Why it is trusted | What would reduce the trust |
|---|---|---|
| Lean kernel, toolchain v4.36.0 (`lean/lean-toolchain`), and the three standard axioms: `propext`, `Classical.choice`, `Quot.sound` | Every proof rests on them | Nothing planned; the kernel is small and widely used |
| The Lean models in `lean/` | Matched to the DOL and Rust code by hand | L4 generates them from DOL; differential tests run each model against its code |
| DOL front end: lexer, parser, validator, typechecker, HIR lowering | Not proved; parses and checks every claim's source | Tests below. A second front end is not planned |
| Lean codegen (L4, not yet written) | Will be trusted to translate faithfully | Differential tests between the generated Lean's executable definitions and the WASM output on the same inputs |
| The `bool`/`prop` boundary (#110) | A `prop` becomes a `bool` only through `decide`. Rust, TypeScript and JSON Schema output treat a `prop` as a plain boolean, so outside Lean a `prop` is only checked, never proved | Nothing: by design |

## What is only tested

These are runtime claims, such as "this world reaches state hash H at tick
T". No proof covers them.

| Part | Tests |
|---|---|
| WASM emitter (`src/wasm/hir_emit.rs`, with the AST emitter as fallback) | `tests/wasm_execution.rs`: per-feature execution tests, differential tests (`hir_differential`; `Map` against Rust's `BTreeMap`); the P0 conformance probes in `worlds/conformance/p0/` |
| World Spirits and the VCIL log | Golden state hashes (`worlds/spirits/hello-dol/build.sh --check`, native host tests for hello, cube and orrery); replay tests |
| wasmtime, browsers and the VUDO VM host functions | The same goldens, run on each host. The world ABI is checked entry by entry against `worlds/abi/vudo-world-v1.toml` |

## Known holes

- **Two emitters.** A function the HIR emitter cannot compile falls back
  to the older AST emitter, which has different semantics: shadowing, and
  invalid modules for `i32` record fields. `--deny-fallback` and the
  fallback report show where. Removing the AST emitter is planned.
- **Floats across hosts.** NaN bit patterns can differ between hosts, and
  matter if a world hashes a NaN.
- **Integer widths.** `i32` and the other sized integers are held as
  `i64` until roadmap step L1b. Overflow at those widths is not modelled
  yet.
- **Example files.** 48 files under `examples/` do not pass `dol-check`,
  so examples are not evidence of anything.
- **Unproved laws.** `law` and `rule` declarations in DOL source are
  parsed and type-checked but neither proved (L4) nor run (L3).

## Not part of the base

Rattle and AnTT are not DOL backends. Rattle targets x86-64 Linux only and
is an unaudited research preview; Lean stays DOL's verification backend.
If AnTT ever checks DOL's generated Lean a second time, its result would
be listed beside Lean's in the run record's `checked_by`, not in place of
it.
