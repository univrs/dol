# DOL, VUDO and network: directive review

Dec 20, 2026 · @Sepahsalar

## Summary

The three repos already form one working pipeline: DOL source compiles to a WASM Spirit, runs in the VUDO VM, and is published to and run by DOLOS hosts on the nexus.univrs.io mesh. What DOL lacks for this channel’s goal is above that pipeline, not in it: rules that execute, a deontic layer (obligation, permission, prohibition), and a way to declare an experiment so a virtual system can be simulated, recorded and replayed.

**Refined directive in brief.** This channel develops DOL into a language for ontologies with enforceable deontic rules, whose models run as deterministic, recordable and replayable simulations on VUDO and DOLOS, for real scientific use and for exploring possible worlds. It also keeps the contracts between univrs/dol, univrs/vudo and univrs/network true and tested, and flags where docs and plans disagree with code.

**Top next items**

1. Make `rule` executable: lower rule statements to checks that run each world tick and to Lean propositions.
2. Add a deontic layer to DOL that maps onto VUDO capabilities and RFC 0005 delegated authority.
3. Add an experiment declaration plus a signed run record, built on the VCIL replay and state-hash agreement that already exist.
4. Add deterministic concurrency: a DOL actor and mailbox model, Spirit-to-Spirit calls in the VM, and parallel hosting on each node.
5. Keep one world ABI file and close the version-pin drift between the three repos.
6. Decide what happens to the 19 crates under dol/crates that no workspace or CI builds.

Commits analyzed: dol \`68c5247\` (0.8.4, 2026-12-20), vudo \`7f81e43\` (2026-12-19), network \`5198669\` (2026-12-20). A later review reports only what changed since these.

## Repo by repo

All three repos are active this month, and each has real tests in CI; the weak spots are the parts outside CI and the docs that describe them.

| Repo | What it is | Crates that matter | Maturity | Activity |
| --- | --- | --- | --- | --- |
| [univrs/dol](https://github.com/univrs/dol) | The language: parser, validator, HIR, code generators (Rust, TypeScript, JSON Schema, WASM), MCP server, Lean proofs, world kernel RFCs | Root crate `dol` 0.8.4 (lib `metadol`); side workspaces `dol-abi` and `worlds/` (kernel, native host, world Spirits); `lean/` | About 2,860 test functions in the root crate; WASM backend covers a subset of the language; 19 crates under `crates/` are in no workspace and no CI | 430 commits; 0.8.4 released 2026-12-20 with world Spirits written in DOL alone |
| [univrs/vudo](https://github.com/univrs/vudo) | The runtime: VUDO VM sandbox, Spirit packages, the `vudo` CLI and browser demos | `vudo_vm` (wasmtime 27, fuel, memory, 24 capabilities, world host and replay driver), `spirit_runtime` (manifest, Ed25519 signing, registry, pricing), `vudo_cli` (uses `dol` 0.8.3), `vudo_repl` | About 520 test functions; every demo is a blocking CI gate | 69 commits; Nexus Polis Commons demo 2026-12-19 |
| [univrs/network](https://github.com/univrs/network) | The mesh: libp2p nodes, DOLOS Spirit host, ENR economics, dashboard at nexus.univrs.io | `mycelial-node` (Spirit host, package store, cluster view), `mycelial-network` (gossipsub, Kademlia, QUIC), `mycelial-state` (SQLite), `mycelial-core`, `mycelial-protocol`, `mycelial-meshtastic` (LoRa bridge) | About 627 test functions; `mycelial-wasm` is a 45-line stub | Active daily; site reconciler and dependency security fixes 2026-12-18 to 2026-12-19 |

**Where DOLOS and nexus live.** DOLOS is not a repo. It is the name for the Spirit-hosting layer inside network’s `mycelial-node` (`spirit_host` module, Spirit gossipsub topics, `/dolos/...` DHT names). nexus.univrs.io is network’s deployment: a GCP bootstrap node with the dashboard, plus peers on Hetzner, AWS and Azure. dol’s status doc mentions a separate nexus repo with OWL and TTL ontologies; I couldn’t list the univrs organization from here, so that repo is unverified.

## How the pieces fit

A DOL Spirit travels left to right: compiled in dol, built, signed and run locally by vudo, then published to DOLOS hosts that fetch it across the mesh and run it in the same VUDO VM.

*Diagram: One Spirit pipeline across three repos, held together by pins (Spirit pipeline · 3 repos, 6 stages, 3 version seams)*

The VUDO VM is the one component every path shares, which is why its version pin in network and the ABI file it implements are the seams to watch.

## Mismatches, drift and dead code

The pipeline works, but three seams can break it silently: a copied ABI file, lagging version pins, and plans that describe an older state of the code.

| Finding | Where | Why it matters |
| --- | --- | --- |
| The world ABI file `vudo-world-v1.toml` exists in two repos and the copies disagree: dol’s says the compiler accepts `vudo_world_v1` since RFC 0004 D2, vudo’s says 0.8.3 still rejects it | `dol/worlds/abi`, `vudo/vudo/vudo_vm/abi` | The ABI is the contract between compiler and VM; two sources of truth drift |
| vudo and network both lock `dol` 0.8.3; 0.8.4 shipped on 2026-12-20 with the world emitter and changed `u64` and `&&` semantics | `vudo_cli` and `mycelial-node` Cargo.lock | The VM and the mesh test against an older compiler than the one people use |
| network pins `vudo_vm` and `spirit_runtime` to git rev `9f229ed` (2026-12-05), 15 commits behind vudo main | `mycelial-node/Cargo.toml` | The VM that DOLOS runs is not the VM that `vudo run` runs |
| 19 crates under `dol/crates` are in no workspace and no CI: 9 `dol-*` (codegen, macros, reflection, CRDT test) and 10 `vudo-*` local-first crates (iroh P2P, credit, identity, planetserve, storage, AI) | `dol/crates` | The `vudo-*` crates overlap network’s libp2p and credit code and vudo’s runtime; nothing proves they still build |
| Two `vudo` binaries: `dol/src/bin/vudo.rs` (748 lines) and `vudo/vudo_cli` (about 10,800 lines) | dol, vudo | Same command name, different behaviour |
| Hyphal `network` and `swarm` modules (about 2,200 lines) live inside the compiler crate | `dol/src/network`, `dol/src/swarm` | Mesh logic in the language crate duplicates network’s job |
| The Spirit Hosting Plan ledger is dated 2026-11-20 and marks H2d-3 (`vudo sign/publish/summon`) Not started; vudo shipped publish, fetch and summon to nexus on 2026-12-05 (PRs 22 and 27) | `network/docs/SPIRIT-HOSTING-PLAN.md` | The plan is the main map of DOLOS progress |
| dol’s status audit says nexus.univrs.io has no DOL dependency; network CI now compiles DOL Spirits and nexus hosts DOL worlds | `dol/docs/DOL-STATUS-2026-11.md` | A reader concludes the integration doesn’t exist |
| vudo’s README says 14 capability types and a lifecycle of Created, Initializing, Running, Suspended, Terminated; the code has 24 capabilities and Initializing, Ready, Running, Paused, Terminated, Failed | `vudo/README.md` vs `vudo_vm/src` | Public claims behind the code |
| network’s workspace still names the old repo `mycelial-p2p-bootstrap`, and ROADMAP.md shows phase bars from the bootstrap period | `network/Cargo.toml`, `ROADMAP.md` | Minor, but it confuses crate metadata |

## Gaps in DOL against the goal

DOL can declare an ontology today, and the world kernel can already run it deterministically and replay it; the missing layer is the one that says what agents in that ontology must, may and must not do, and that turns a model into a repeatable experiment.

**What exists to build on.** `gen`, `trait`, `rule`, `system` and `evo` declarations with mandatory `docs`; `law` propositions inside traits; a deterministic world kernel with committed ticks, fixed-point arithmetic, a seeded RNG and snapshots (RFC 0003); VCIL input-log replay in `vudo_vm`’s world driver; cross-host state-hash agreement in the God’s Eye demo; 24 runtime capabilities in the VM; principal identity and delegated authority drafted in RFC 0005; Lean proofs for LWW merge and credit conservation.

| Rank | Gap | Today | What filling it needs |
| --- | --- | --- | --- |
| 1 | Rules don’t execute | `rule` statements are prose-like lines (`matches`, `never`); the WASM backend ignores them, a `rule` inside a `gen` is discarded, and `law` is never checked | A small predicate language for rule statements; DOL lowers each rule to a check that runs every committed tick and to a Lean proposition. A violation becomes a recorded event, not a crash |
| 2 | No deontic layer | DOL has no way to say must, may or must not; permissions exist only as VM capabilities granted outside DOL | Deontic declarations over roles and actions (obligation, permission, prohibition), with deadlines, precedence between conflicting norms, and violation and sanction records. Permissions compile to VUDO capabilities and RFC 0005 delegations, so the runtime enforces what the ontology states |
| 3 | No experiment declaration | A world Spirit is hand-written against the low-level `vudo_world_v1` ABI with raw memory; `vudo run` and `vudo serve` take scripts | An `experiment` (or `sim`) declaration that names the ontology, initial state, parameters, seed, tick count and observables, and lowers to a world Spirit plus a driver script |
| 4 | No run record | Replay logs, snapshot hashes and package hashes exist but are not tied together or published | A signed, content-addressed run record: DOL source hash, compiler version, VM rev, seed, VCIL input log, snapshot hashes and observed outputs. DOLOS stores and announces it like a package, so anyone can replay a run on another node and compare hashes |
| 5 | Possible worlds are not in the language | RFC 0003 defines branches and epochs in the kernel; DOL has no syntax for them | A way to fork a run from a snapshot under a changed ontology or norm set, and to compare branches side by side. `evo` can carry the version lineage between the original and the variant |
| 6 | The executable subset is too small for rich models | WASM lacks `Map`, payload patterns, records in free functions and `as` casts; `pub` and generics are parsed then dropped; type checking is gradual | Route the WASM backend through HIR and close these features first, because every model above has to compile to run |
| 7 | No scientific numerics | Fixed-point is the kernel default and `f64` is exact in world Spirits, but DOL has no units or uncertainty | Units of measure and declared numeric precision on `gen` fields, so a model states its physics and a replay can prove it reproduced the same numbers |

## DOL as a hub for formal and general-purpose languages

The design principle in dol’s own Lean plan generalises: DOL should not rebuild each language’s engine, but translate its ontology and rules into the language that is best at each job, and record which ones checked a model. Lean is the first such backend, and it is further along as a design than as code.

**Where Lean stands today.** [DOL-LEAN4-ALIGNMENT.md](https://github.com/univrs/dol/blob/main/docs/design/DOL-LEAN4-ALIGNMENT.md) is an accepted direction (2026-11-21). A pinned Lean project sits beside the compiler in `lean/`, with hand-written proofs (LWW merge, credit conservation) and a CI gate that rejects `sorry` and extra axioms. DOL does not generate Lean yet: `src/codegen/lean.rs` is step L1 of that plan, and `forall`, `implies` and `exists` still have no meaning in the compiler.

| Role in the goal | Languages | DOL today | First bridge |
| --- | --- | --- | --- |
| Proof of rules and laws | Lean 4; later Rocq, Isabelle, Agda | Hand-written Lean proofs and CI gate; no codegen | Lean codegen (planned L1): `gen` to `structure`, `law` to `theorem` |
| Automatic consistency checks of norms | SMT-LIB (Z3, cvc5) | None | Translate a rule and norm set to SMT-LIB and ask whether it can be satisfied, or find a counterexample |
| Ontology and knowledge interchange | OWL 2, RDF, SHACL, Datalog | JSON Schema output only | Export and import `gen` and `trait` as OWL classes, so DOL models can use existing scientific ontologies |
| Deontic and normative rules | Catala, LegalRuleML | None | Borrow their semantics for obligation, permission and exceptions when designing DOL’s deontic layer |
| Temporal and concurrency properties | TLA+, Alloy | None | Check that a simulation’s state machine never reaches a forbidden state |
| Physical and agent simulation | Modelica and FMI, SysML v2, agent-based models | World kernel with fixed-point ticks | Co-simulation through FMI, with DOL owning the ontology and the run record |
| General-purpose execution | Rust, TypeScript, WASM, WIT; LLVM native (beta, out of CI); MLIR (stub) | Working, quality varies | Python and Julia output for scientific users |

**How to keep it manageable.** Every bridge works from one semantic core (the HIR, with a `prop` type kept apart from `bool` as the Lean plan proposes). Each bridge states which fragment of DOL it translates faithfully, refuses the rest with a precise message, and has round-trip or differential tests. A run record then lists which backends checked the model, so a reader knows what was proved, what was solved and what was only simulated.

**Suggested order.** Lean codegen first, because it is designed and gated already. SMT-LIB second, because it checks a norm set automatically without a person writing a proof. OWL third, because it connects DOL to ontologies that already exist.

## Concurrency and hardware targets

Concurrency today lives in the hosts, not in the language: DOL has no way to express threads, tasks, channels or processes, each Spirit runs single-threaded in its own sandbox, and all parallelism and messaging happen in network’s Rust code. Keeping Spirits sequential is what makes deterministic replay possible, so the goal is a concurrency model in DOL that scales to any number of agents while staying replayable.

**Concurrency at each level, today**

| Level | Today | Where |
| --- | --- | --- |
| Threads inside one Spirit | None. DOL has no thread, async, actor or channel syntax; emitted WASM has no shared memory or atomics; the VM does not enable WASM threads. RFC 0003 requires world Spirits to run sequentially until a parallel scheduler has a proven deterministic contract | `dol/src/parser.rs`, `dol/src/wasm/alloc.rs` (`shared: false`), `vudo_vm/src/sandbox.rs`, `worlds/RFC/0003` (Profile A) |
| Messages between Spirits on one node | Declared only: the `SpawnSandbox` and `CrossSandboxCall` capabilities exist, but no host function implements them | `vudo_vm/src/capability.rs`, `vudo_vm/src/sandbox.rs` |
| Processes and IPC on one machine | Each node is one tokio process; Spirit runs go through `spawn_blocking`; an instance takes one run at a time and refuses a second with 409. No IPC between local processes other than the network stack | `mycelial-node/src/spirit_host/mod.rs` |
| Networked processes | `host_network_broadcast` and `host_network_recv` over gossipsub; `host_network_connect` and `host_network_listen` are declared but fail on purpose; request-response for package fetch; Kademlia; an OpenRaft module for the credit ledger; TCP, QUIC and WebSocket transports | `vudo_vm/src/linker.rs`, `mycelial-network/src/behaviour.rs`, `mycelial-network/src/raft` |
| Many agents across the cluster | The scheduler (phase S) and migration (phase M) are Not started | `network/docs/SPIRIT-HOSTING-PLAN.md` |

**Hardware targets, today**

| Target | Today | Where |
| --- | --- | --- |
| WASM on any CPU | The main path. Core WASM only: no threads, no SIMD, no component model output (a WIT generator exists outside CI). The VM uses wasmtime 27 while dol’s own runtime feature uses wasmtime 21 | `dol/src/wasm`, `dol/crates/dol-codegen-wit`, `dol/Cargo.toml` |
| Native CPU | LLVM 18 backend through inkwell for x86-64, ARM64 and RISC-V 64. Beta, needs a manual LLVM install, not in CI | `dol/llvm-backend/crates/dol-codegen-llvm` |
| MLIR | About 2,900 lines with many stub markers, feature-gated, not in CI. This is the natural route to GPU and accelerator dialects, but it does not work yet | `dol/src/mlir` |
| GPU | Rendering only: proposed `host_gpu_*` functions in the world ABI submit meshes and materials to the host. No GPU compute target | `worlds/abi/vudo-world-v1.toml` (`world.render.v1`) |
| ASICs and other accelerators | None |  |

**Where C and C++ help, and where they don’t.** Rust already reaches most CPU architectures through LLVM, so the compiler and VM can stay in Rust. C and C++ matter at the edges, where the ecosystems are written in them: MLIR and LLVM passes (MLIR is C++, and `melior` wraps only its C API), GPU compute stacks such as CUDA, HIP and SYCL, vendor accelerator SDKs, and HPC runtimes such as MPI and OpenMP. I suggest bringing these in only behind a stable C ABI, as host modules a Spirit reaches through capability-gated host functions, and keeping them out of the deterministic kernel so replay still holds.

**Gaps against the goal, ranked**

1. **No concurrency model in DOL.** Add deterministic actors: each Spirit or agent has a mailbox, and messages are ordered by (tick, sender, sequence), so a run with thousands of agents still replays to the same hashes. The same model compiles to sequential ticks inside a world and to parallel sandboxes across nodes. Files: `dol/src/ast.rs`, `dol/src/parser.rs`, `worlds/RFC/0003`.
2. **Spirits can’t create or call each other on one node.** Implement `SpawnSandbox` and `CrossSandboxCall` as host functions, then carry the same message type across nodes on `host_network_*`. Files: `vudo_vm/src/linker.rs`, `vudo_vm/src/sandbox.rs`.
3. **A node runs Spirits one blocking call at a time.** Add a bounded worker pool for parallel instances, with epoch interruption alongside fuel, then build the scheduler (phase S). Files: `mycelial-node/src/spirit_host/mod.rs`.
4. **WASM output is core-only.** Add deterministic SIMD (relaxed SIMD stays off, as RFC 0003 says), threads and shared memory for non-world Spirits only, and component-model output through the existing WIT generator; align wasmtime versions. Files: `dol/src/wasm`, `dol/crates/dol-codegen-wit`.
5. **Native and accelerator backends are outside CI.** Put the LLVM backend in CI, then decide whether to finish MLIR as the route to GPU and accelerators or remove it. Files: `dol/llvm-backend`, `dol/src/mlir`.
6. **No plan for C and C++ at the edges.** Write a short RFC for C-ABI host modules (GPU compute, accelerators, MPI) behind capabilities, with a rule that none of them enters the deterministic kernel.

## Refined directive

This channel develops DOL into a design ontology language whose models carry enforceable deontic rules and run as deterministic simulations that can be tested, recorded and replayed, for real scientific use and for exploring new possibilities. It builds on the pipeline that already works (DOL compiler, VUDO VM, DOLOS hosts on nexus.univrs.io), keeps the contracts between univrs/dol, univrs/vudo and univrs/network true and tested, and flags where docs and plans disagree with code.

**In scope.** DOL syntax and semantics for ontology, rules, deontic norms, experiments and possible worlds; the WASM backend and host ABIs that make them run; the VUDO world kernel, capabilities and replay driver; DOLOS publishing, fetching and running Spirits and run records on the mesh.

**Out of scope unless they change a contract.** The LLVM and MLIR backends, the Rust and TypeScript generators, the dashboard’s look, the LoRa bridge, and the marketing and learning sites.

**Crates and files to watch**

| Crate or file | Repo | Why |
| --- | --- | --- |
| `dol` (`src/parser.rs`, `src/ast.rs`, `src/validator.rs`, `src/hir`, `src/wasm`) | dol | Where rules, norms and experiments would enter the language and be compiled |
| `worlds/kernel`, `worlds/RFC/0003` and `0005` | dol | Determinism, replay, branches, and authority |
| `worlds/abi/vudo-world-v1.toml`, `src/wasm/host_abi.rs` | dol | The compiler side of the ABI |
| `lean/DolLean` | dol | Where rule proofs land |
| `vudo_vm` (`capability.rs`, `world/driver.rs`, `linker.rs`) | vudo | Enforcement of permissions and the replay driver |
| `spirit_runtime`, `vudo_cli` | vudo | Package format, signing, publish and summon |
| `mycelial-node` (`spirit_host`, `cluster.rs`), `mycelial-network` | network | DOLOS hosting, distribution, and where run records would live |

**Questions this channel keeps answering**

1. Which DOL declarations change what runs, and which are only documentation? (Today: `rule` and `law` are documentation.)
2. Can every deontic statement in a model be traced to a runtime check or capability, and every violation to a recorded event?
3. Given a run record, does a replay on a different node reach the same state hashes at every committed tick?
4. Does each function in the world ABI file have a matching compiler entry and VM linker entry, with one copy of the file?
5. Which `dol` version and which vudo commit does each consumer lock, and how far behind the latest are they?
6. Which test proves the end-to-end path today: DOL source, build, sign, publish to nexus, summon on another node, replay?
7. Which status docs and plans are older than the code they describe?

## Next items, ranked

Start with executable rules, because norms, experiments and replay checks all need rules that run.

1. **Executable rules.** Design a predicate form for `rule` statements and lower it to a per-tick check in world Spirits and to a Lean proposition. First test: a counter world with a `rule` that a violation records instead of passing silently. This is the base for every item after it.
2. **Deontic layer, first cut.** Write an RFC for obligation, permission and prohibition over roles and actions, with how permissions map to VUDO capabilities and RFC 0005 delegations. One worked model (for example a commons with grazing quotas) keeps it concrete.
3. **Experiment declaration and run record.** Specify the `experiment` declaration and the run record format on top of VCIL replay and state hashes, then prove one record replays to identical hashes on two nexus nodes.
4. **Deterministic concurrency.** Write an RFC for a DOL actor and mailbox model ordered by (tick, sender, sequence), implement `SpawnSandbox` and `CrossSandboxCall` in `vudo_vm`, and give `mycelial-node` a worker pool so a node runs many Spirits at once. This is what lets an experiment hold any number of agents and still replay.
5. **One ABI file, current pins.** Make `vudo-world-v1.toml` a single source that the other repo tests against, move vudo and network to `dol` 0.8.4, update network’s `vudo_vm` pin, align wasmtime versions, and add a check that fails when a pin falls behind a release.
6. **Clean the edges.** Decide whether the 10 `vudo-*` crates in dol move to vudo or network or are archived; add a root workspace for the `dol-*` crates that stay; remove dol’s second `vudo` binary; put the LLVM backend in CI; refresh the Spirit Hosting Plan ledger, dol’s status audit and vudo’s README against the code.

Items 1 to 4 fill the language and concurrency gaps above. Items 5 and 6 keep the pipeline they run on honest. GPU, accelerator and C or C++ work follows once item 4 settles the concurrency model.
