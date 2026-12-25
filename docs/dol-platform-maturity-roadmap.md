# DOL platform maturity roadmap

Written 2026-12-21, refreshed 2026-12-22. The living copy is the Claude Doc [DOL platform maturity roadmap](https://claude.ai/artifact/VkEGypgBvd6PqnbDYzZYGm); this file is a snapshot of it, committed to dol, vudo and network so work in each repo follows one order and refreshed at milestones. Progress so far is in the status section below.

## How to read this

The platform reaches the directive’s maturity in six phases, and rules that execute come first because norms, experiments and replay checks all depend on them. The pipeline under them (DOL source to WASM Spirit, run in the VUDO VM, published to DOLOS hosts on nexus.univrs.io) already works end to end, so almost every step extends code that exists.

Each step below has an id (L for DOL, D for DOLOS, C for CLI tools, V for VUDO VM) and four lines:

- **Serves:** the directive goal it moves forward.
- **Needs:** the steps that must land first.
- **Done when:** a test or observable result, in the style of the Spirit Hosting Plan’s exit oracles.
- **Already there:** partial code and where it lives, when there is some.

The directive goals, in the words used below: **ontology** (DOL describes a domain), **rules** (invariants that run), **norms** (obligation, permission, prohibition), **experiments** (test, record and repeat a virtual system), **possible worlds** (branch a run and compare), **scale** (many agents, still replayable), **hub** (other formal and general-purpose languages, Lean first).

Read at dol `341b3d8` (0.8.5, released 2026-12-20), vudo `d3ea347` and network `5c02b78` (2026-12-21), building on the [directive review](dol-vudo-network-directive-review-2026-12-20.md).

## Status on 2026-12-21, 11:30 AM Central

Phase 0 is done (its last piece, `Map` in L1, merged in dol #117 at 17:32 UTC), and Phase 1 has started from the runtime side: the VM can record events in a world log and DOLOS can show them, but nothing in DOL emits a rule violation yet. Read from the three repos at 17:30 UTC; nothing was merged, rerun or commented on.

| Step | State | Where |
| --- | --- | --- |
| L1 WASM through HIR | Done: `as` casts and `pub`, records in free functions, enums with data, `Map` | dol #112, #114, #115, #117 |
| L2 Lean plan phase L0 | Done: `prop` type, `fun` bodies type-checked by default, generics kept through HIR | dol #110, #108, #109 |
| L11 Clean the compiler crate | Done: `vudo-*` crates, `network` and `swarm` archived; `dol-*` crates tested in CI | dol #107 |
| L14 Contracts on `fun` | New step, added in roadmap PR dol #104; waits for an RFC and L4 | dol #104, #118 open |
| C1 One `vudo`, current compiler | Done: dol’s tool installs as `dol`; `vudo version --full` | dol #106, vudo #42 |
| V1 One ABI file, one wasmtime | Done: VM tests read dol’s ABI file, `vudo_vm/abi` deleted, wasmtime 36.0.25 in all three repos | vudo #41, #43, #46; dol #111; network #84 |
| D1 Current VM and compiler | Done: dol 0.8.5 and current VM; CI fails on a stale dol or VM pin | network #77, #78, #83; vudo #37, #40; dol #105 |
| D2 Hosting ledger | Done | network #82 |
| V2 Record events in the world log | Done: VCIL v3 event records and `vcil_record_event` | dol #113, vudo #47 |
| D3 Surface rule and norm events | Done: events stored, sent and shown with their ticks | network #85 |
| L3 Rules that run | Done: `holds { … }` checks run after each committed tick; a broken rule is a recorded event | dol #123 |
| L4 Lean codegen and proof gate | Done: `dol-check --verify`; the credit escrow trait is proved in Lean with no `sorry` | dol #130 |
| L5 Deontic layer | RFC 0008 accepted. Roles, actions and norms compile into the world; refusals, missed obligations and sanctions are recorded events; `permit spirit` becomes `dol.capabilities.v1`. First world: `worlds/spirits/commons-grazing/`. V4 (vudo) is next | dol #141, #142 |
| Snapshot export for V6 phase 2 | Done: RFC 0009, a world that defines `restored()` gets `snapshot`/`restore` over its named state, restorable into a changed module | dol #143 |
| Generics in WASM | Generic `fun` and `gen` (records, enums) monomorphized; rigid type parameters with `Eq`/`Ord` bounds | dol #146 |
| Option/Result in WASM | Built-in `Option`/`Result`, their methods, strict `?`; records hold sum types | Option/Result PR |
| V3, L13, C2 to C4 | V3 in progress (vudo #49); the rest not started |  |

**Blocked or worth watching.**

- Nothing emits rule events yet: V2 and D3 are working plumbing that waits for L3 and V3. On 2026-12-22 you chose to run rule checks inside each world, so both can start.
- Roadmap PRs dol #104 (now with L14 and the trusted-base note) and vudo #39 are green and mergeable, waiting on you; network #80 is merged. dol #118 (`docs/TRUSTED_BASE.md`) waits on its CI.
- CI: dol main shows red after #114 and #115, but every job passed except the macOS test job, which GitHub cancelled after 15 minutes because no runner picked it up. dol’s runs started at 17:22 UTC are still queued. I can’t see the Actions billing page, so I can’t confirm the 100% minutes report; vudo and network were last green at 15:50 UTC. The generics PR (#109) failed once at 05:37 UTC, then passed twice before it merged, and main was green after it.

**Next three steps.**

1. **L3 with V3:** a predicate form for `rule`, compiled into the world's own commit loop and logging through `vcil_record_event`. First test: a counter world whose broken rule appears on the nexus dashboard through D3. This is the first half of the Phase 1 gate.
2. **L4 Lean codegen:** `src/codegen/lean.rs` does not exist yet (today’s generators are Rust, TypeScript and JSON Schema). Its blockers, `prop` and generics, merged in #110 and #109, and it also unblocks L14.
3. **Align the plan:** merge the roadmap PRs (dol #104, vudo #39) and #118, so every session reads the same plan with L14.

## Phase order

Six phases run in order, each closed by a gate a test can show, and two tracks start beside them: the GPU track through MLIR and Mojo after Phase 0, and the language hub after Phase 1.

Rules that run come first; every later phase builds on them.

```mermaid
flowchart TD
  P0["Phase 0 · Align the pipeline<br/>L1, L2, L11 · V1 · D1, D2 · C1<br/>Gate: DOLOS and vudo run the same compiler, VM commit and ABI file"]
  P1["Phase 1 · Rules that run<br/>L3, L4, L13 · V2, V3 · D3 · C2, C3, C4<br/>Gate: a broken rule is a recorded event, and one law is proved in Lean"]
  P2["Phase 2 · Norms and contracts<br/>L5, L14 · V4 · C4 refusals (D6 waits for RFC 0005 phase 3)<br/>Gate: every permission traces to a capability check and a recorded event"]
  P3["Phase 3 · Experiments and run records<br/>L6, L7 · V5 · D4, D5 · C5, C6<br/>Gate: one run record replays to identical hashes on two nexus nodes"]
  P4["Phase 4 · Possible worlds<br/>L8 · V6 · D11 · C7, C10<br/>Gate: two branches of one run show where and how they diverge"]
  P5["Phase 5 · Many agents<br/>L9 · V7, V8 · D7, D8, D9, D10<br/>Gate: many agents across nodes replay to the same hashes"]
  GPU["GPU via MLIR and Mojo (side track)<br/>L12 · V9, V10<br/>One kernel, many GPUs; results kept replayable"]
  HUB["Language hub (side track)<br/>L10 · C8, C9<br/>SMT-LIB, then OWL, SHACL, then Python, Julia, TLA+"]
  P0 --> P1 --> P2 --> P3 --> P4 --> P5
  P0 -.-> GPU
  P1 -.-> HUB
```

Step ids: L DOL, V VUDO VM, D DOLOS, C CLI tools. Dashed tracks run alongside.\
Phase 0 · Align the pipeline · L1, L2, L11 · V1 · D1, D2 · C1 · Gate: DOLOS and vudo run the same compiler, VM commit and ABI file\
Phase 1 · Rules that run · L3, L4, L13 · V2, V3 · D3 · C2, C3, C4 · Gate: a broken rule is a recorded event, and one law is proved in Lean\
Phase 2 · Norms and contracts · L5, L14 · V4 · C4 refusals (D6 waits for RFC 0005 phase 3) · Gate: every permission traces to a capability check and a recorded event\
Phase 3 · Experiments and run records · L6, L7 · V5 · D4, D5 · C5, C6 · Gate: one run record replays to identical hashes on two nexus nodes\
Phase 4 · Possible worlds · L8 · V6 · D11 · C7, C10 · Gate: two branches of one run show where and how they diverge\
Phase 5 · Many agents · L9 · V7, V8 · D7, D8, D9, D10 · Gate: many agents across nodes replay to the same hashes\
Language hub · L10 · C8, C9 · SMT-LIB, then OWL, SHACL · then Python, Julia, TLA+\
GPU via MLIR and Mojo · L12 · V9, V10 · One kernel, many GPUs · Results kept replayable

Phase 0 needs nothing and can start today. Within a phase, the DOL, VM, DOLOS and CLI steps land together, since each one is the other’s test.

## DOL: language and compiler

DOL needs fifteen additions, and the first three are about making what it already parses actually compile and run: a model that declares a rule today gets a binary that ignores it.

1. **L1 Route the WASM backend through HIR and close the missing features.** Add `Map`, payload patterns, records in free functions, `as` casts, and keep `pub` and generics instead of dropping them.
   - Serves: ontology, experiments (every model has to compile to run).
   - Needs: nothing.
   - Done when: the examples that use these features compile to WASM and run in `vudo run`; a test fails if a parsed `pub` or generic parameter is missing from HIR.
   - Already there: `src/wasm/hir_emit.rs`, `src/hir/`, `src/lower/`.
2. **L2 Finish the Lean plan’s phase L0.** Add a `prop` type kept apart from `bool`, enforce the typechecker on `fun` bodies, and parse generic functions.
   - Serves: rules, hub.
   - Needs: nothing.
   - Done when: the L0.6 to L0.8 oracles in `docs/design/DOL-LEAN4-ALIGNMENT.md` pass, including `return "hello" + true` from `-> i64` failing.
   - Already there: `implies` as an operator (`src/pratt.rs`), laws kept in the AST, whole-file parsing (`parse_file_all` in `src/lib.rs`).
3. **L3 Executable rules.** A small predicate language for `rule` statements, compiled into the world itself and checked inside its own commit loop on every committed tick. A violation is logged through `vcil_record_event` as a recorded event, not a crash.
   - Serves: rules.
   - Needs: L1, L2, V2; V3 records what the checks log.
   - Done when: a counter world with a rule records a violation event at the exact tick it breaks, and the same world without the violation records none.
   - Already there: the `Rule` AST (`src/ast.rs`), lowered in `src/lower/decl.rs` but ignored by the WASM backend; design in Lean plan L3.8.
4. **L4 Lean codegen and proof gate (Lean plan L1 and L2).** Add `src/codegen/lean.rs`: `gen` to `structure`, `law` and decidable `rule` to propositions, then `dol-check --verify`.
   - Serves: rules, hub.
   - Needs: L2.
   - Done when: one real DOL trait is fully proved with no `sorry`, and the gate fails on an added `sorry` or axiom. Before anything is called proved, `docs/TRUSTED_BASE.md` (dol #118) lists what each claim rests on: what is proved, what is trusted (the DOL front end, the Lean codegen, the Lean kernel and its pinned toolchain; for runtime claims the WASM emitter, wasmtime and the VUDO host functions), what is only tested, and the known holes. DOL’s agent instructions gain one rule: write the contract or law first, and never weaken one to get a proof or a build through.
   - Already there: `lean/` with hand-written proofs (LWW merge, credit conservation) and a CI gate with fixtures in `lean/GateFixtures`.
5. **L5 Deontic layer.** An RFC, then syntax for obligation, permission and prohibition over roles and actions, with deadlines, precedence between conflicting norms, and violation and sanction records. Permissions lower to a capability manifest and RFC 0005 delegations.
   - Serves: norms.
   - Needs: L3; RFC 0005 phase 3 for delegation.
   - Done when: a worked model (a commons with grazing quotas) compiles, a prohibited action is refused at run time with a recorded event, and an unmet obligation records a violation at its deadline.
   - Already there: none in DOL; 24 capabilities in the VM and RFC 0005 (Draft 0.1.4, delegation marked FUTURE) to compile onto.
6. **L6 `experiment` declaration.** Names the ontology, initial state, parameters, seed, tick count and observables, and lowers to a world Spirit plus a driver script.
   - Serves: experiments.
   - Needs: L1, L3.
   - Done when: an experiment written only in DOL runs with `vudo` and produces the same state hash as the hand-written world Spirit it replaces.
   - Already there: world Spirits written in DOL alone since 0.8.4 (`worlds/spirits/world-dol`), the `vudo-world-script/1` format.
7. **L7 Units of measure and declared precision** on `gen` fields.
   - Serves: experiments (real science).
   - Needs: L1.
   - Done when: adding metres to seconds is a compile error, and a run record lists each observable’s unit and precision.
   - Already there: fixed-point arithmetic in `worlds/kernel/src/fixed.rs`.
8. **L8 Possible worlds.** Syntax to fork a run from a snapshot under a changed ontology, norm set or parameter, with `evo` carrying the lineage.
   - Serves: possible worlds.
   - Needs: L6, V6.
   - Done when: a model declares a variant of a norm, and both branches run from one snapshot and report their diverging state hashes.
   - Already there: branch and epoch ids in `worlds/kernel/src/ids.rs` and `effects.rs` (RFC 0003).
9. **L9 Deterministic actors and mailboxes.** Messages ordered by (tick, sender, sequence), compiled to sequential ticks inside one world and to separate sandboxes across nodes.
   - Serves: scale.
   - Needs: L1, an RFC beside RFC 0003, V7.
   - Done when: a model with many agents exchanging messages replays to identical hashes run sequentially and run spread over sandboxes.
   - Already there: none in the language.
10. **L10 Language hub bridges, in order.** SMT-LIB (norm consistency, counterexamples), then OWL 2 and SHACL import and export, then Python and Julia output, then TLA+ for state-machine properties.
    - Serves: hub, ontology.
    - Needs: L2 for all; L5 for SMT over norms.
    - Done when: each bridge states the DOL fragment it translates, refuses the rest with a precise message, and has round-trip or differential tests; `dol-check` reports a norm set as satisfiable or gives a counterexample.
    - Already there: JSON Schema, Rust and TypeScript generators in `src/codegen/`.
11. **L11 Clean the compiler crate.** Decide where the 19 unbuilt crates under `crates/` go (10 `vudo-*` to vudo or network, or archived; 9 `dol-*` into a workspace with CI), and move `src/network` and `src/swarm` out of the compiler.
    - Serves: keeps the pipeline honest.
    - Needs: nothing.
    - Done when: every crate under `crates/` is built by some CI job or is gone.
12. **L12 GPU backend: finish MLIR and target Mojo.** Finish the HIR-to-MLIR lowering (loops, branches, memory), add data-parallel kernels through MLIR’s GPU dialects, and emit Mojo so one kernel runs on NVIDIA, AMD and Apple GPUs. Beside it, put the LLVM backend in CI and add deterministic SIMD and component-model output.
    - Serves: scale, experiments (large simulations on GPUs).
    - Needs: L1; V10 before Spirits call GPU kernels; V5 before GPU results go in run records.
    - Done when: an `mlir` CI job with LLVM 18 builds and tests the lowering; one DOL kernel runs on a GPU through Mojo and matches a CPU run in deterministic mode; a replay of a run that used the GPU succeeds on a node with no GPU.
    - Already there: `src/mlir` (about 2,900 lines, lowering to `arith`, `func` and `scf`; loops, `break`, `continue` and `scf.if` still TODO in `codegen.rs`), `llvm-backend/` (beta), `crates/dol-codegen-wit`.
13. **L13 Four source targets from one HIR: Rust, TypeScript, JSON and Mojo.** Every model emits readable code in each target, including its rules as checks, so a scientist can use a DOL ontology from the language they already work in. `dol-codegen -t mojo` joins `rust`, `typescript` and `jsonschema`, and differential tests run one model in every target and compare results.
    - Serves: ontology, hub, and the GPU route (Mojo).
    - Needs: L1 (all four read HIR); L3 for rules as checks.
    - Done when: one model with a rule emits all four targets from HIR; the Rust, TypeScript and Mojo outputs compute the same results and flag the same rule violation; the JSON output validates the same sample data.
    - Already there, target by target:
      - Rust: the most mature. `src/codegen/rust.rs` (about 5,000 lines, AST-based) with golden and unit tests, plus a newer HIR-based `hir_rust.rs` (about 950 lines). Step: retire the AST generator into the HIR one.
      - TypeScript: types and function signatures only. `typescript.rs` (about 700 lines, AST-based) writes `// TODO: implement` as every function body, and a rule becomes a comment naming its `holds` checks (0.9; before, a stub that always returned `true`). Step: port to HIR and emit bodies.
      - JSON: JSON Schema for types, with each rule's check count kept as `x-dol-checks` metadata (`jsonschema.rs`, about 800 lines). Step: port to HIR, express rules as schema keywords where JSON Schema can, and add plain JSON for experiment settings and run records.
      - Mojo: none yet. Step: a new HIR emitter for types, functions and rule checks first; GPU kernels follow in L12.
    - Where Mojo sits: Mojo source is emitted straight from HIR, like Rust and TypeScript, so it does not wait for MLIR to be finished. The MLIR path (L12) is the second route to the same GPUs, and where DOL itself analyses kernels for deterministic mode.
14. **L14 Contracts on `fun` (#116).** `requires { … }` and `ensures { … }` on a function, with `prop` bodies, so #110’s one-way `bool` to `prop` rule applies. Each lowers to a Lean theorem (`∀ …, pre → post`) that the L4 gate checks. WASM gets no runtime check, except a decidable contract the author asks for with `decide`, which compiles like an L3 rule check and records a violation event.
    - Serves: rules, hub.
    - Needs: L2 (`prop`), L4 (Lean codegen and gate); L3 for the optional runtime check.
    - Done when: one function with a contract that names its result and the state before the call is proved in Lean with no `sorry`; the same function with a wrong `ensures` fails the gate; and a `decide`d contract that breaks at run time is a recorded event.
    - Open design point, settled in an RFC before code: how a postcondition names the result and the state before the call (Rattle uses `result` and `.now`).
    - Not a goal: Rattle or AnTT as a backend. Rattle targets x86-64 Linux only and is an unaudited research preview; Lean stays the verification backend. AnTT may later check the generated Lean a second time, and would then appear in the run record’s `checked_by`.
    - Already there: `docs/TRUSTED_BASE.md` in dol #118 (open), which states that no DOL source is proved today and lists what each claim rests on.
15. **L15 Language cleanup for 0.9 ("option 2", approved 2026-12-23).** Before 1.0 the language may break anything that is not innovative, useful or functional. First cut: remove what compiles to nothing.
    - Serves: every user; one meaning per construct, so the docs, the parser and the backends agree.
    - Needs: nothing. The release needs its own GO.
    - Done in the 0.9 branch (`feat/v09-no-prose`):
      - Prose statements (`x has y`, `x is s`, `derives from`, a `requires` phrase, `emits`, `matches`, `never`, `each`, `all`) and `has` before a field are parse errors that say what to write instead.
      - A rule holds `holds { … }` checks and docs only; a rule with no check is an error, and a nested `rule` or `law` is an error.
      - Missing docs on a gen, trait, rule, system or evo is a validation error.
      - Rust and TypeScript no longer emit a fake validator that always returns `true`.
      - `dol-migrate 0.8-to-0.9` (`Parser::legacy`) rewrites fields, trait states and prose into docs, and lists what needs a person.
      - Kept on purpose: trait `law` (Lean proves it) and `uses`. learn and vudo hide them until 0.9 ships.
      - The 0.8 spellings (`gene`, `constraint`, `evolves`, `exegesis`, `Int64`, `String`, `List<T>`, …) are errors naming the replacement; the migrator renames them. A law's `exegesis { }` clause is gone.
    - Done when: every `.dol` file in the repo either parses under 0.9 or is listed below; all CI jobs are green; learn and vudo teach only 0.9 syntax.
    - Next candidates, not started (each needs its own decision):
      - `#[test]` before a `fun` silently skips the function and produces a placeholder gen: parse it, or make it an error.
      - 30 `.dol` files in the repo that do not parse even as 0.8 (biology examples among them): fix, or delete them.
      - The 56 ontology declarations in `dol/` that have no real docs: write them, since missing docs are now an error.
      - Rust codegen turns `uses some.gen` into a supertrait bound on a struct, which is not valid Rust.

## DOLOS: Spirit hosting on the mesh

DOLOS already stores, names, fetches and runs signed Spirits, including world Spirits; what it lacks is a way to share and check experiments, and a way to run more than one thing at a time. DOLOS lives in network’s `mycelial-node` (`src/spirit_host/`), so these steps land there.

1. **D1 Run the current VM and compiler.** Move the `vudo_vm` and `spirit_runtime` pin off `9f229ed` (2026-12-05) to vudo main, move `dol` from `=0.8.3` to 0.8.5, and add a CI check that fails when a pin falls behind a release.
   - Serves: keeps the pipeline honest.
   - Needs: V1.
   - Done when: the node’s tests pass on the new pins, and the check fails on a deliberately stale pin.
   - Already there: the pins in `crates/mycelial-node/Cargo.toml`.
2. **D2 Refresh the Spirit Hosting Plan ledger.** Mark H2d-3 done (vudo shipped publish, fetch and summon to nexus on 2026-12-05), add rows for the steps below, and keep `ROADMAP.md` in line.
   - Serves: keeps the pipeline honest.
   - Needs: nothing.
   - Done when: every row in `docs/SPIRIT-HOSTING-PLAN.md` matches main.
3. **D3 Surface rule and norm events.** Turn the violation and refusal events from world runs into stored instance events and `spirit_*` WebSocket events.
   - Serves: rules, norms.
   - Needs: V3, V4.
   - Done when: a world deployed on a node that breaks a rule shows the violation, with its tick, over the API and on the dashboard.
   - Already there: lifecycle and `spirit_lifecycle` WebSocket events (`spirit_host/lifecycle.rs`).
4. **D4 Store and announce run records.** Content-addressed and signed like packages: `POST /api/records`, announced on gossipsub, named in the Kademlia DHT, fetched over request-response.
   - Serves: experiments.
   - Needs: V5.
   - Done when: a record published on node A is resolved and fetched by name on node C, and a tampered record is never stored.
   - Already there: the whole package path (H2a to H2c) in `spirit_host/packages.rs`.
5. **D5 Replay and verify across nodes.** A node fetches a record and its Spirit, replays it with `WorldDriver`, compares state hashes, and publishes a signed agreement or disagreement.
   - Serves: experiments.
   - Needs: D4, V5.
   - Done when: one record replays to identical hashes on two nexus nodes, and a record with one changed input byte is reported as disagreeing.
   - Already there: world runs in `spirit_host/mod.rs` through `WorldDriver`; cross-host state-hash agreement in vudo’s God’s Eye demo.
6. **D6 Check delegated authority before granting.** When a norm grants a permission through an RFC 0005 delegation, the node verifies the delegation chain before it grants the capability.
   - Serves: norms.
   - Needs: L5, RFC 0005 phase 3.
   - Done when: a Spirit with a revoked or forged delegation is never granted the capability.
   - Already there: capability grants at deploy; principal identity groundwork in dol’s `worlds/identity`.
7. **D7 Run many instances per node.** A bounded worker pool replaces one `spawn_blocking` run at a time, with epoch interruption beside fuel, so one long run cannot hold a node.
   - Serves: scale.
   - Needs: V8.
   - Done when: N instances run in parallel without overdrawing credits, and a run past its time budget is stopped and charged.
   - Already there: credit escrow that already refuses concurrent overdraw (`h1c_concurrent_runs_never_overdraw`).
8. **D8 Spirit-to-Spirit messages across nodes.** Carry the VM’s mailbox messages over the mesh in the same (tick, sender, sequence) order, and implement `host_network_connect` and `host_network_listen`, which fail on purpose today.
   - Serves: scale.
   - Needs: V7, L9.
   - Done when: two agents on two nodes exchange messages and a replay of either node reaches the same hashes.
   - Already there: `host_network_broadcast` and receive over gossipsub.
9. **D9 Scheduler (plan phase S).** Place instances by capacity, credits and locality.
   - Serves: scale.
   - Needs: D7.
   - Done when: the plan’s oracle holds: filter and score unit tests, and no instance is ever booked twice.
10. **D10 Migration (plan phase M).** Move a running instance with its snapshot between nodes.
    - Serves: scale, experiments (a run survives a node going down).
    - Needs: D9, V6.
    - Done when: a counter keeps its value across a move and two active copies never exist.
11. **D11 Host branches of a run.** Store forks of a run record and show branches side by side on nexus.univrs.io.
    - Serves: possible worlds.
    - Needs: D5, V6, L8.
    - Done when: two branches of one run are listed with their shared parent snapshot and their diverging hashes.

## CLI tools

The CLI is where a scientist meets the platform, so each language step needs a command that runs it and reports what was proved, checked or only simulated. Two tool sets exist: the `dol-*` binaries in dol (`dol-parse`, `dol-check`, `dol-codegen`, `dol-build`, `dol-test`, `dol-mcp`, `dol-migrate`) and the `vudo` CLI in vudo (21 subcommands, including `build`, `run`, `test`, `serve`, `sign`, `publish`, `fetch`, `summon`).

1. **C1 One `vudo` command, on the current compiler.** Remove or rename dol’s second `vudo` binary (`src/bin/vudo.rs`, 748 lines), move `vudo_cli` from `dol` 0.8.3 to 0.8.5, and add `vudo version --full` that prints compiler version, VM commit and world ABI version.
   - Serves: keeps the pipeline honest; every run record needs these three values.
   - Needs: V1.
   - Done when: only one `vudo` binary is installed by either repo, and the version line matches the run record fields.
2. **C2 Report rules and laws in `dol-check`.** For each `rule`, `law` and `where`: executed, translated to Lean, or not translatable, with a precise message.
   - Serves: rules.
   - Needs: L3.
   - Done when: every rule in `examples/**` gets one of those three results, and a rule the compiler drops is reported, not silent.
3. **C3 `dol-codegen -t lean` and `dol-check --verify`.** Generate Lean, run `lake build`, apply the axiom gate, and print proved, open and failed per law.
   - Serves: rules, hub.
   - Needs: L4.
   - Done when: the Lean plan’s L2 exit criteria pass through the CLI.
   - Already there: the Lean CI gate and its fixtures in `lean/`.
4. **C4 Violations in `vudo run` and `vudo test`.** `run` prints rule violations and norm refusals with their tick; `test` can assert that a world has none, or exactly the expected ones.
   - Serves: rules, norms.
   - Needs: V3, L3; V4 for refusals.
   - Done when: a golden test fails when a new violation appears.
   - Already there: world mode in `vudo run` (`--ticks`, `--frames`, `--script`, `--replay`) and `[[test.golden]]` hash tests in `vudo test` (`vudo_cli/src/commands/run.rs`, `test.rs`).
5. **C5 `vudo experiment run`, `replay` and `verify`.** Run an `experiment` declaration, write a signed run record, replay a record locally, and verify that a replay matches its hashes.
   - Serves: experiments.
   - Needs: L6, V5.
   - Done when: `run` then `verify` succeeds on the same machine and on a second machine, and fails after one input byte changes.
   - Already there: `vudo run --replay` on a VCIL log.
6. **C6 Share records with the mesh.** `vudo publish` and `vudo fetch` for run records, and `vudo verify --remote` that asks a nexus node to replay a record and returns its signed answer.
   - Serves: experiments.
   - Needs: C5, D4, D5.
   - Done when: a record published from one machine is verified by a nexus node and the answer is shown locally.
   - Already there: `publish`, `fetch` and `summon` for packages against a node (`commands/publish.rs`, `fetch.rs`, `summon.rs`).
7. **C7 `vudo branch` and `vudo diff`.** Fork a recorded run from a snapshot with a changed parameter or norm set, and compare branches tick by tick on the declared observables.
   - Serves: possible worlds.
   - Needs: L8, V6.
   - Done when: `diff` names the first tick where two branches diverge and the observables that differ.
8. **C8 Norm checks in `dol-check`.** Translate a norm set to SMT-LIB and report it satisfiable, or print a counterexample.
   - Serves: norms, hub.
   - Needs: L5, L10.
   - Done when: two conflicting norms with no precedence give a counterexample naming both.
9. **C9 `dol export` and `dol import` for OWL 2 and SHACL.** Round-trip `gen` and `trait` to OWL classes so a model can reuse an existing scientific ontology.
   - Serves: ontology, hub.
   - Needs: L10.
   - Done when: a published ontology imports, compiles to a Spirit and exports back with the same classes.
10. **C10 Agents and editors see the new layers.** `dol-mcp` and the language server (`src/lsp/`) expose rules, norms, experiments and run records, and show norm conflicts as diagnostics.
    - Serves: all goals, for AI agents and people writing models.
    - Needs: C2, C5, C8.
    - Done when: an agent can call one MCP tool to run an experiment and get back its record and violations.
    - Already there: `dol-mcp` (`src/mcp/`, `src/bin/dol-mcp.rs`) and `src/lsp/`.

## VUDO VM

The VM already has the hardest parts (deterministic ticks, VCIL replay, state hashes, 24 capabilities), so its steps mostly expose what it records and enforce what DOL now declares. The code is in vudo’s `vudo/vudo_vm`.

1. **V1 One world ABI file and one wasmtime.** Keep `vudo-world-v1.toml` in one repo and test the other against it; the two copies disagree today on whether the compiler accepts `vudo_world_v1`. Align dol’s runtime feature (wasmtime 21) with the VM (wasmtime 27), and update the README’s capability count and lifecycle to the code.
   - Serves: keeps the pipeline honest.
   - Needs: nothing. This unblocks D1 and C1.
   - Done when: a change to the ABI file in one repo fails the other repo’s CI until both match.
   - Already there: `tests/world_abi_signatures.rs` checks the VM’s records against the TOML (`vudo_vm/src/world/records.rs`).
2. **V2 Record events in the world log.** A host function a world Spirit calls to record an event (rule violation, norm refusal, observable value) at the current tick; events go into the VCIL log and the `Outcome`.
   - Serves: rules, experiments.
   - Needs: V1.
   - Done when: a replay reproduces the same events at the same ticks, and an event that was not in the original run fails the replay.
   - Already there: `input_log`, `state_hash` and `Outcome` in `vudo_vm/src/world/driver.rs`.
3. **V3 Record the rule checks each world runs.** Rule checks run inside each world (decided on 2026-12-22). The driver records each violation the world logs through V2 without stopping the run, and frames that commit several ticks stay allowed.
   - Serves: rules.
   - Needs: V2; L3 supplies the checks.
   - Done when: a world that breaks a rule keeps running and records the violation; a check that traps is a recorded failure, not a crash.
4. **V4 Enforce norms through capabilities.** Load the capability manifest that DOL compiles from norms, refuse prohibited host calls, and record each refusal and each missed obligation deadline as an event.
   - Serves: norms.
   - Needs: V2, L5.
   - Done when: a prohibited call returns a refusal and leaves a recorded event; a permitted one never does.
   - Already there: 24 capability types with scopes and grants (`vudo_vm/src/capability.rs`, `world/capability.rs`).
5. **V5 Emit a signed run record.** Bundle module hash, DOL source hash, compiler version, VM commit, seed, parameters, VCIL log, state hashes at checkpoints and recorded events into one content-addressed record, signed with the Spirit runtime’s Ed25519 keys.
   - Serves: experiments.
   - Needs: V2, C1 for the version fields.
   - Done when: `replay_vcil` on a record reproduces every checkpoint hash, and a record whose VM commit differs from the running VM is flagged before replay.
   - Already there: `replay_vcil`, `vcil_last_tick`, `state_hash_hex`; Ed25519 signing in `spirit_runtime`.
6. **V6 Fork from a snapshot.** Start a driver from a stored snapshot with a changed module, parameter or norm set, on a new branch id.
   - Serves: possible worlds; also migration (D10).
   - Needs: V5.
   - Done when: a fork with no change reproduces the parent’s later hashes, and a fork with one change diverges and records its parent.
   - Already there: `snapshot.rs`, branch and epoch ids in dol’s `worlds/kernel` (RFC 0003).
7. **V7 Spirits that create and call each other.** Implement `SpawnSandbox` and `CrossSandboxCall` as host functions, with a mailbox ordered by (tick, sender, sequence).
   - Serves: scale.
   - Needs: L9’s RFC for the ordering contract.
   - Done when: a parent spawns children that exchange messages, and the run replays to identical hashes.
   - Already there: both capabilities are declared (`capability.rs`, `sandbox.rs`) but no host function implements them.
8. **V8 Epoch interruption beside fuel.** Stop a run by wall-clock budget as well as fuel, so hosts can run many instances safely.
   - Serves: scale.
   - Needs: nothing.
   - Done when: a Spirit that loops in a host call is stopped by its epoch budget and reported as failed.
   - Already there: fuel metering (`vudo_vm/src/fuel.rs`).
9. **V9 Deterministic SIMD, threads for non-world Spirits, components.** Relaxed SIMD stays off; world Spirits stay single-threaded so replay holds.
   - Serves: scale.
   - Needs: L9, L12.
   - Done when: a SIMD world replays identically on x86-64 and ARM64, and a world Spirit that asks for threads is refused.
10. **V10 C-ABI host modules.** An RFC and a loader for Mojo GPU kernels from L12 first, then accelerators and MPI as host modules behind capabilities, with a rule that none of them enters the deterministic kernel.
    - Serves: scale, hub (scientific codes in C and C++).
    - Needs: V7.
    - Done when: a Mojo GPU kernel runs as a host module behind a capability, and a world that calls it records its results as inputs, so replay does not need the hardware.
    - Already there: proposed `host_gpu_*` rendering functions in the world ABI (`world.render.v1`).

## Decisions on the open choices

You kept picks 1, 2, 3 and 5 and reversed pick 4, so MLIR stays as the GPU route through Mojo. Picks 1 to 3 make Phase 0 smaller and let Phase 2 start sooner; the run record pick adds two fields to Phase 3 that cannot be added to old runs later.

1. **The world ABI file: dol owns it.**
   - Why: dol’s `tests/worlds_abi_source.rs` already declares `worlds/abi/vudo-world-v1.toml` the authoritative copy and checks it entry by entry against the compiler. vudo’s demos already vendor dol’s copy, and vudo CI already checks every vendored demo file against dol main (`DEMOS_STRICT_DRIFT=1`). Only `vudo_vm/abi/` keeps its own copy, and it differs from dol’s in its header comment alone, the one about 0.8.3 rejecting `vudo_world_v1`.
   - Change: point `vudo_vm`’s ABI tests at a vendored copy and add it to the existing drift check, then delete `vudo_vm/abi/`.
   - Effect on order: V1 becomes a small change in vudo alone, so it can be the first Phase 0 step.
2. **The 10 `vudo-*` crates in dol: archive all of them.**
   - Why: no workspace or CI builds them; together they hold about 34,000 lines that overlap what lives elsewhere (`vudo-p2p` with network’s libp2p, `vudo-credit` with network’s ENR credit escrow, `vudo-identity` with RFC 0005). Moving them into vudo or network would bring code that no CI compiles into crates that are tested today.
   - Change: move them under dol’s existing `archive/` with a short note of what each held, so their ideas (identity, CRDT state) can feed RFC 0005 and the Lean plan’s CRDT laws later.
   - Effect on order: L11 shrinks to the `dol-*` crates and the `src/network` and `src/swarm` move.
3. **RFC 0005 delegation: keep it FUTURE, and start L5 now on plain capability grants.**
   - Why: norms inside a model govern simulated agents, which the world kernel can enforce without signatures. Delegation governs real principals on nexus (who may publish, summon or pay), and RFC 0005 says no per-user concept exists in vudo or the node yet, with its Phase 0 still in progress. Tying the deontic layer to that would hold Phase 2 behind several RFC phases that have not started.
   - Change: compile permissions into a manifest shaped like a subset of RFC 0005 §9’s delegation fields (`host_caps`, `fuel_max`, `nbf` and `exp` for deadlines), so a delegation can later wrap it without a format change.
   - Effect on order: D6 leaves Phase 2 and waits for RFC 0005 Phase 3; Phase 2 becomes L5, V4 and the refusal half of C4.
4. **MLIR: decided on 2026-12-21 to finish it and use it to target Mojo for GPUs.** You reversed my pick to archive it.
   - Why this route works: Mojo runs one kernel source on NVIDIA, AMD and Apple GPUs ([Modular](https://modular.com/llms.txt)), so DOL reaches several GPU vendors through one target instead of a backend per vendor. DOL’s `src/mlir` already lowers to the `arith`, `func` and `scf` dialects; loops, `break`, `continue` and `scf.if` are still TODO in `codegen.rs`.
   - Change: finish the lowering on upstream MLIR dialects first, add data-parallel kernels through MLIR’s GPU dialects, and emit Mojo, which L13 also adds as a source target beside Rust, TypeScript and JSON. I couldn’t find a stable public Mojo MLIR dialect that another compiler can target, so the first Mojo backend generates Mojo source; it can move to an MLIR-level handoff if Modular publishes one.
   - Replay: GPU floating-point results can differ between cards and driver versions, so a GPU kernel never runs inside the deterministic kernel. Either its outputs are recorded in the VCIL log as inputs, so a replay reads them back without a GPU, or it runs in a deterministic mode (fixed-point or integer math, fixed reduction order) checked against a CPU run. The run record names the mode each kernel used.
   - Effect on order: the hardware track becomes a GPU track that can start after Phase 0, since it needs only L1’s HIR path. GPU results enter run records from Phase 3. CI gets a job with LLVM 18 so the `mlir` feature stops going untested, while docs.rs keeps building without it.
5. **Run records: version 1 carries units and a checked-by list from the start.**
   - Why: a published record is content-addressed, so a field missing from version 1 can never be added to the runs made with it. A scientific reader needs to know the units of each observable and whether a law was proved in Lean, solved by SMT, or only simulated.
   - Change: split the record into a hashed core and a signed envelope. The core holds schema version; DOL source, module and ABI hashes; compiler version and VM commit; seed, parameters and the VCIL log; checkpoint state hashes, recorded events and observables with unit and precision (explicitly `unspecified` until L7 lands); and `checked_by`, the list of backends and their results (empty until L4). The envelope holds signer, host node, wall-clock time and replay attestations, so two nodes that replay one run produce identical cores.
   - Effect on order: C2 and C3 must print machine-readable results in Phase 1 so V5 can fill `checked_by`; L7 moves to the start of Phase 3, beside V5.
6. **Rule checks: run them inside each world (decided on 2026-12-22).**
   - Why: the checks ship inside the signed Spirit, so every host and every replay runs the same checks, and frames that commit several ticks keep working. Having the VM call each `dol_rule.` export after every tick works today, but it forces one tick per frame and makes every host run the checks.
   - Change: L3 compiles each rule into the world's commit loop, and a violation is logged through `vcil_record_event` with the rule's index as its subject. V3 records those events and turns a check that traps, runs out of fuel or returns a bad value into a recorded rule failure.
   - Effect on order: L3 and V3 can start now; V3 no longer depends on the per-tick hook in `set_event_source`.
