# Trusted base

What a claim about a DOL model rests on: what is proved, what is trusted
without proof, what is only tested, and the holes we know of. Any doc,
release note or run record that calls something *verified* or *proved*
must be true under this page. Roadmap step L4 keeps it current; issue #116
asked for it, after the threat model of Anthropic's Rattle
(`rattle/docs/THREAT_MODEL.md`).

Last checked against `main` on 2026-12-22.

## The short version

**One DOL source is proved:** the credit escrow trait,
`examples/traits/credit.escrow.dol`. `dol` generates its Lean
(`dol-check --verify`, roadmap L4), and hand-written proofs show all eight of
its laws. The claim rests on the DOL front end and the Lean codegen
translating it faithfully, which are trusted, not proved. The other proofs
in `lean/` are about hand-written Lean models of DOL and Rust code; nothing
checks that those models match the code, except a person reading both.
Contracts on `fun` are step L14.

## What is proved

The Lean gate proves these, with no `sorry`, no extra axioms, no
`native_decide`, and no `@[implemented_by]` or `@[extern]`. The checks are
`lean/scripts/verify.sh` and CI job `lean.yml`. The gate's own self-test
rejects one fixture for each of those cases.

| Module | Claim | About |
|---|---|---|
| `DolLean.Crdt.Lww` | Last-writer-wins merge is idempotent and associative, and commutative for coherent writes. It is not commutative without coherence. | a Lean model of `@crdt(lww)` |
| `DolLean.Economics.Conservation` | No ledger operation creates credits except a recorded `fund`. Totals are conserved through transfer, reserve, commit and release, and over any run of operations. | a Lean model of the univrs-enr credit ledger |
| `DolLean.Proofs.Credit.Escrow` | Reserve, commit and release conserve `spendable + reserved + consumed = funded`; a reservation never raises `spendable`; none of them changes `funded`. If the real (unbounded) total of the three states is below 2^64, it stays below after each operation, so from an account that starts that way no balance ever wraps, and `reserved` in particular never does; Lean also proves that without that condition `reserved` can wrap. Funding adds credits to `spendable` and `funded` and conserves the total; it has no limit yet, and Lean proves a large enough amount wraps `spendable` down. Arithmetic is `UInt64` and wraps as in WASM. `scripts/CheckLaws.lean` checks that each theorem proves exactly the statement generated for its law. | DOL source: the generated `DolLean.Gen.Credit.Escrow` |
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
| Lean codegen, `src/codegen/lean.rs` (L4) | Trusted to translate faithfully. It keeps exact integer widths, and refuses, with a reason, what Lean would model differently: division where the divisor may be 0 (WASM traps, Lean gives 0) and signed division by anything but a positive constant (`MIN / -1` traps in WASM); unsigned `/` and `%` are translated only by a nonzero constant or under an `if` that rules the divisor out being 0; `use` is translated as a Lean `import` of the other library's generated module; floats, loops, recursion, effects, casts | Readable output with one Lean name per DOL name; golden tests pin the escrow output and the `worlds/lib` libraries' (`tests/music_libs.rs`); the refusal tests in `tests/lean_codegen.rs`, including division that may trap. Not yet: differential tests between the generated Lean and the WASM output on the same inputs |
| The gate scripts, `lean/scripts/CheckAxioms.lean` and `CheckLaws.lean` | They decide what counts as proved | Their self-test (`verify.sh --self-test`) rejects one fixture per case: `sorry`, a custom axiom, `native_decide`, `@[implemented_by]`, `@[extern]`, a law with no proof, a theorem that proves another statement, a generated module that nothing imports |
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
- **Integer widths on the old emitter.** The HIR emitter wraps `i8` to
  `u32` at their widths (L1b, #127); the AST emitter refuses them.
- **Record types in the checker.** The DOL type checker is gradual: a
  `gen` record's fields and an unresolved name are `Unknown`, so it accepts
  some ill-typed code that Rust and Lean reject. Lean rejects such code
  when it builds the generated module, so a proof cannot rest on it.
- **Lean and WASM are not compared.** The escrow laws are proved about
  the generated Lean definitions. Nothing yet runs the same DOL functions
  in WASM against them.
- **Example files.** 48 files under `examples/` do not pass `dol-check`,
  so examples are not evidence of anything.
- **Unproved laws and rules.** Except the escrow laws, `law`
  declarations are type-checked but not proved. A `rule` with `holds`
  checks runs in a world (L3) and is stated in Lean as a decidable
  predicate over the world state; no proof yet says a rule keeps holding.

## Not part of the base

Rattle and AnTT are not DOL backends. Rattle targets x86-64 Linux only and
is an unaudited research preview; Lean stays DOL's verification backend.
If AnTT ever checks DOL's generated Lean a second time, its result would
be listed beside Lean's in the run record's `checked_by`, not in place of
it.
