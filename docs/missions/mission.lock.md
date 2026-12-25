# DOL-064 mission lock

The baseline for [MISSION64](../MISSION64.md), recorded at G0 kickoff on 2026-12-24 (19:30 CST). Every gate's evidence names these commits. A gate run on later commits records its own commits beside these.

Runtime half: written by the VUDO session. Language half: the DOL session, below.

## Repositories

| Repo | Commit (main) | Date | Note |
| --- | --- | --- | --- |
| univrs/dol | `6fc15fd4d2` | 2026-12-24 | dol 0.9.0; world snapshot/restore (#143) merged |
| univrs/vudo | `4abf481d99` | 2026-12-24 | VUDO VM, `vudo` CLI, demos and the shared browser host (`demos/_shared/`) |
| univrs/network | `523c06d953` | 2026-12-24 | DOLOS node; publish, fetch and summon for G6 |
| univrs/vudo.univrs.io | `c509a0719c` | 2026-12-24 | `/play` player; demos synced from vudo `861d2c6` |

Reference app (inspected, not a dependency): anomalyco/blood `dev` at `10f7fb7393`, `pkg/ui/examples/checklist.blood` (64 lines).

## Versions

| Part | Version | Where it is pinned |
| --- | --- | --- |
| DOL compiler (crate `dol`) | 0.9.0 | dol `Cargo.toml`; vudo and network depend on `0.9.0` |
| World ABI | `vudo_world_v1` | `worlds/abi/vudo-world-v1.toml` (dol owns it; vudo vendors it, checked for drift) |
| wasmtime | 36.0.19 (vudo, dol), 36.0.25 (network lock) | `Cargo.toml` / `Cargo.lock` |
| Rust | rustc 1.99.1 (2026-10-13) | GamezHub toolchain |
| Node | v22.22.0 | runs the vudo demo runners and browser smoke tests |

## Freeze

From this lock until G8, or until a maintainer revises the mission, the surfaces in MISSION64 §2 are frozen at these commits. Exceptions are recorded as ADRs in `docs/ADRs/`.

| Exception | Owner | State |
| --- | --- | --- |
| The WASM compiler resolves `use` (a lowering repair: `use` is in the grammar, the AST, `dol-build` and the Rust generator, but `src/wasm/compiler.rs` only warns) | DOL session | fixed: [ADR-015](../ADRs/ADR-015-wasm-use-resolution.md), accepted and implemented |
| `dol_action_body_publish` can be called directly, skipping the publish guard (with the other generated internals) | DOL session | fixed: [ADR-014](../ADRs/ADR-014-wasm-export-surface.md), accepted and implemented |
| A world cannot read a string's bytes (`str_len`, `str_byte`) | DOL session | fixed: [ADR-016](../ADRs/ADR-016-wasm-string-bytes.md), accepted and implemented |

## Language (DOL session, G0)

The language baseline is later than the runtime pin above: generics (#146) and `Option`/`Result` (#149) landed between the two, as ordered before the mission began. Inventory and answers: [DOL-064-g0-language.md](DOL-064-g0-language.md).

| Part | Pin | Note |
| --- | --- | --- |
| univrs/dol (language baseline) | `493f1f14` | dol 0.9.0 on crates.io, plus #146 (generics in WASM) and #149 (`Option`/`Result`, strict `?`) |
| Rust | rustc 1.99.1 (58cf8f9c3 2026-10-13); MSRV 1.84.0 in CI | |
| Grammar | `docs/grammar.ebnf` at the pin | frozen |
| Type checker | `src/typechecker.rs` at the pin | frozen except correctness fixes |
| WASM emitters | `src/wasm/` at the pin (HIR emitter, AST fallback) | lowering repairs only |
| Acceptance tests | `tests/mission64_g0.rs` | run with `--features cli,serde,wasm,vudo` |
