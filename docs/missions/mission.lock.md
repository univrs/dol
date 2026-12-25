# DOL-064 mission lock

The baseline for [MISSION64](../MISSION64.md), recorded at G0 kickoff on 2026-12-24 (19:30 CST). Every gate's evidence names these commits. A gate run on later commits records its own commits beside these.

Runtime half: written by the VUDO session. The language half (compiler feature inventory and the `use` resolution exception) is added by the DOL session at its G0.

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
| The WASM compiler resolves `use` (a lowering repair: `use` is in the grammar, the AST, `dol-build` and the Rust generator, but `src/wasm/compiler.rs` only warns) | DOL session | to be filed at its G0 |
| `dol_action_body_publish` can be called directly, skipping the publish guard | DOL session | to be filed at its G0 |
