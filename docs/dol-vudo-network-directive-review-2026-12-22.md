# DOL, VUDO and network: directive review, follow-up

Dec 22, 2026 · follows the 2026-12-20 review (same path, `docs/dol-vudo-network-directive-review-2026-12-20.md`)

As the first review asked, this one reports only what changed since the commits it analyzed: dol `68c5247`, vudo `7f81e43`, network `5198669`. Commits analyzed now: dol `0c96110`, vudo `db68c5a`, network `6f8020c`. Work since then has followed the [DOL platform maturity roadmap](dol-platform-maturity-roadmap.md) (2026-12-21, refreshed 2026-12-22), so roadmap step ids (L, V, D, C) are given where they apply.

## Summary

The pipeline seams the first review worried about are closed: one ABI file, current pins with CI checks that fail when they fall behind, one wasmtime, and the dead code archived. The language gained most of the executable subset it lacked. Rules still do not execute, but the channel they will report through now exists end to end: a world can record a rule violation at its tick, a replay fails if the events differ, and the mesh stores the events, sends them out and shows them on the dashboard. The next item is the same as on 2026-12-20, executable rules, and it is under way: on 2026-12-22 the rule checks were decided to run inside each world (roadmap decision 6), and both halves, L3 in the compiler and V3 in the VM, have started.

## Mismatches, drift and dead code: status

| 2026-12-20 finding | Now | Where it was fixed |
| --- | --- | --- |
| Two copies of `vudo-world-v1.toml` that disagree | **Fixed.** One file, owned by dol. vudo's VM tests read a vendored copy, and vudo CI fails when that copy drifts from dol main. The two are byte-identical today (blob `b0060e3`, with the VCIL v3 notes) | vudo #41 |
| vudo and network lock `dol` 0.8.3 | **Fixed.** Both lock 0.8.5, the newest release. A weekly and per-PR check fails when either falls behind crates.io; dol's release job notifies both repos | vudo #36, #37; network #78; dol #105 |
| network pins `vudo_vm` to `9f229ed` | **Fixed.** Pinned to vudo main `db68c5a`. A new `vm-pin` check fails when vudo main changes the VM crates after the pin; it caught the stale pin on real data the day it merged | network #84, #83, #85 |
| 19 crates under `dol/crates` outside any workspace and CI | **Fixed.** The 10 `vudo-*` crates and their dependents are archived; the 8 `dol-*` crates have a workspace and a CI job | dol #107 (L11) |
| Two `vudo` binaries | **Fixed.** dol installs its own tool as `dol` | dol #106 (C1) |
| Mesh `network` and `swarm` modules inside the compiler | **Fixed.** Archived | dol #107 |
| Spirit Hosting Plan ledger dated 2026-11-20 | **Fixed.** Every row checked against main; the roadmap's D steps added | network #82 (D2) |
| vudo README: 14 capabilities, wrong lifecycle | **Fixed.** 24 capability types and the six real states | vudo #46 (V1) |
| dol's status audit says nexus has no DOL dependency | **Still open.** `docs/DOL-STATUS-2026-11.md` was last changed 2026-11-27 | — |
| network's workspace names `mycelial-p2p-bootstrap`; ROADMAP.md phase bars | **Half open.** ROADMAP.md now points to the hosting plan and the roadmap; `Cargo.toml` still names the old repo | network #82 |

**New since 2026-12-20:**
- **wasmtime is one version everywhere: 36.0.25** in the VM, the node, dol's runtime feature and the native host. This closed 14 security advisories, 3 of them critical (vudo #43, network #84, dol #111).
- **`vudo info` no longer invents data.** For remote Spirits it printed a fixed made-up version, creator, download count and rating, against the no-simulated-success rule. It now shows only the node's verified manifest (vudo #44).
- **The demos' cube lost its "matches nexus" badge** (161 → 160 checks) because the cube's bytes changed with VCIL v3. A new recorded nexus run would restore it.

## Gaps in DOL against the goal: status

| Rank | Gap | Now |
| --- | --- | --- |
| 1 | Rules don't execute | **Half the path exists.** VCIL v3 event records (dol #113) and the VM driver (vudo #47, V2) let a world record a rule violation at its committed tick. A replay that records an extra, missing or different event fails. DOLOS stores, broadcasts and shows those events (network #85, D3; live on all four nodes). **In progress:** compiling `rule` to checks (L3) and running them (V3), on the 2026-12-22 decision that checks run inside each world. RFC 0007 and the `host_rule_check` import (dol #120) let the world's own commit loop ask the host to run each `dol_rule.<name>` check in isolation: the world logs a violation, the host logs a check that traps, runs out of its fuel budget or returns a bad value as a rule_failure, and the world keeps running. Frames that commit several ticks stay allowed. Compiled checks are loop-free and cannot trap |
| 2 | No deontic layer | Unchanged in code. Decided: norms start on plain capability grants, and RFC 0005 delegation stays future (roadmap L5, V4) |
| 3 | No experiment declaration | Unchanged (L6) |
| 4 | No run record | Unchanged in code. Decided: run records carry units and a checked-by list from version 1 (V5, D4, D5) |
| 5 | Possible worlds not in the language | Unchanged (L8, V6, D11) |
| 6 | Executable subset too small | **Mostly closed** through the HIR emitter: `as` casts and `pub` kept (dol #112), records in free functions (#114), enums with data (#115), `Map<K, V>` (#117). Generics are kept through HIR (#109); `fun` bodies are type-checked by default (#108); `prop` is a type apart from `bool` (#110). These are breaking changes, so the next release should be 0.9.0 |
| 7 | No scientific numerics | Unchanged; units enter with run records (V5) |

**Added to the plan since 2026-12-20:** contracts on `fun` (`requires`/`ensures` with `old()` and `result`, RFC 0006 in dol #119, still open; roadmap L14), and a trusted-base note for verification claims (dol #118). The roadmap's Phase 2 is now "Norms and contracts" (dol #104, vudo #39, network #86).

## DOL as a hub: status

Unchanged in code: there is no Lean codegen yet (`src/codegen/lean.rs` does not exist), and no SMT-LIB or OWL bridge. The `prop` type (dol #110) is the first piece of the semantic core the Lean bridge needs. Decided: Rust, TypeScript, JSON and Mojo codegen all come from HIR (L13).

## Concurrency and hardware targets: status

| 2026-12-20 | Now |
| --- | --- |
| Threads, messages, processes, many agents | Unchanged (roadmap Phase 5: L9, V7, V8, D7 to D10) |
| wasmtime 27 in the VM, 21 in dol | **Aligned: 36.0.25 everywhere** |
| LLVM backend outside CI | Still outside CI (dol CI uses LLVM only for coverage tooling) |
| MLIR: stubs | Decided: finish MLIR as the GPU route through Mojo (L12); C-ABI host modules behind capabilities (V10). No code yet |

**New mesh behaviour:**
- **libp2p 0.57**, and a node now redials a disconnected bootstrap even while it has other peers (network #75, #76, #79).
- **Proved live:** after a GCP restart, all three peers rejoined within 4 seconds.

## Questions this channel keeps answering: today's answers

1. **Which declarations change what runs?** `rule` and `law` are still documentation; the event path their checks will use is in place.
2. **Can every deontic statement be traced to a check, and every violation to a recorded event?** The recorded-event half exists (VCIL v3, `spirit_event`). The deontic layer does not.
3. **Does a replay on another node reach the same hashes?** Within one host, yes, and now with matching events. Across nodes from a published run record: not yet (roadmap Phase 3 gate).
4. **One ABI file, with compiler and VM entries?** Yes: one copy, with drift failing vudo CI. `vcil_record_event` is documented in the file's world.core notes.
5. **Which versions do consumers lock?** `dol` 0.8.5 (the newest release) in vudo and network; network's VM is vudo main `db68c5a`. CI fails if either falls behind.
6. **Which test proves the end-to-end path?** Pieces are tested separately: DOL build in vudo; publish, fetch and summon against a mock node; world runs and events on a node. There is still no single test from DOL source through nexus to a replay on another node; that is the Phase 3 gate.
7. **Which docs are older than the code?**
   - dol's `DOL-STATUS-2026-11.md`
   - network's `Cargo.toml` repository field
   - this review's predecessor: its findings table is now mostly fixed

## Next items, ranked

1. **Finish L3 and V3.** L3 compiles `rule` to loop-free `dol_rule.` checks run from the world's commit loop; V3 runs them through `host_rule_check` in the VM and the browser host. First test: a counter world whose broken rule appears on the nexus dashboard through D3. With L4's first Lean proof, that closes roadmap Phase 1.
2. **Release dol 0.9.0** once L1's breaking changes settle, so vudo and network test against the compiler people use; the pin checks will flag it the same day.
3. **Norms and contracts (Phase 2):** L5 and V4 on plain capability grants; RFC 0006 contracts (L14).
4. **Run records (Phase 3):** V5, D4, D5, with units and checked-by from version 1; the gate is one record replaying to identical hashes on two nexus nodes.
5. **Small cleanups still open:**
   - dol's status audit
   - network's `Cargo.toml` repository name
   - the LLVM backend in CI, or an explicit decision to leave it out
