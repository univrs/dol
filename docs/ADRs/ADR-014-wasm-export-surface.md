# ADR-014: The WASM export surface hides compiler-generated internals

| Field | Value |
|-------|-------|
| **Status** | Proposed (MISSION64 freeze exception; needs maintainer approval) |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |

## Context

`WasmCompiler::compile_file` exports every function it emits, under its own name (`src/wasm/compiler.rs`, export section). That includes the functions the compiler generates for norms (RFC 0008), rules and snapshots. The guarded entry point `publish(by)` checks the norms and then calls `dol_action_body_publish(by)`. The body is exported too, so a host or a malformed driver can call it directly and skip the guard. MISSION64 §3 requires the publication guard at the authoritative transition boundary, with direct calls tested (law L4/L5).

**Minimal reproduction:** `tests/mission64_g0.rs::baseline_exports_the_unguarded_action_body`. A world with `prohibit app.user to publish(by) when { DONE < 4 }`: `publish(1)` returns 0 and changes nothing, but `dol_action_body_publish(1)` sets `PUBLISHED`.

The same holds for:
- `dol_sanction_<i>`: applies a sanction without a violation;
- `dol_ob_*` and `dol_discharge_<i>`: creates or discharges obligations;
- `dol_refuse`, `dol_vcil_push`: write log events;
- `dol_when_<i>`;
- `dol_snap_*`: the snapshot helpers, which write state.

`commons.wasm` today exports `dol_action_body_graze`, `dol_sanction_2`, `dol_ob_add`, `dol_discharge_2` and others.

**Existing mechanisms cannot fix it:** the export list is not configurable, and `pub` does not change it. Every function is exported whether or not it is `pub`.

### Options considered

| Option | Closes the norm bypass | Closes user-helper bypass | Changes exports of existing worlds |
|--------|------|------|------|
| **A. Do not export generated internals** | ✅ | ❌ | only `dol_*` internals |
| **B. Export only `pub` functions and the ABI's names** | ✅ | ✅ | yes, every world |
| **C. Leave it; tell hosts not to call them** | ❌ | ❌ | no |

## Decision

**Proposed: A for the mission, B recorded as follow-up after MISSION64.**

The compiler stops exporting functions whose names it generated:
- `dol_action_body_`, `dol_when_`, `dol_sanction_`, `dol_ob_`, `dol_discharge_`, `dol_refuse`;
- `dol_vcil_base`, `dol_vcil_push`;
- `dol_snap_*`.

It still exports everything a host or the ABI uses:
- the action wrappers;
- `dol_role.<name>` and `dol_rule.<name>`;
- `begin_tick`, `check_rules`, `vcil_record_event`;
- `snapshot`, `snapshot_ptr`, `scratch_ptr`, `restore`;
- `input_log_ptr`, `input_log_len`;
- all user-written functions.

### Why not B now

B is the Rust-strict answer: a user helper that mutates state is also a bypass. But it changes every world's exports. Today's worlds call user functions such as `day`, `step` and `grazed` from hosts and tests, so B needs a migration that is out of scope under the freeze. The checklist can meet L4/L5 under A by keeping every state change inside actions.

## Compatibility

- **Hosts:** no host calls these internals. A search of `univrs-vudo`, `univrs-vudo-main`, `vudo-vcil`, `vudo.univrs.io` and `network` finds no call to `dol_action_body_*`, `dol_ob_*`, `dol_snap_*`, `dol_sanction_*`, `dol_when_*`, `dol_refuse`, `dol_discharge_*` or `dol_vcil_*`.
- **Committed artifacts:** worlds with norms, rules or snapshots get a smaller export section. So `commons.wasm` and any other affected `.wasm` are rebuilt, and vudo's vendored copies re-synced (its drift check will flag them).
- **Worlds without generated code:** they compile to the same bytes.

## Bounded patch

1. One filter in the export loop of `compile_file`, driven by `deontic::GENERATED_PREFIXES` plus the snapshot and VCIL helper names. Internal calls are untouched.
2. Rebuild the affected committed `.wasm` files with their `build.sh`.

## Regression tests

- `tests/mission64_g0.rs::generated_internals_are_not_exported` (ignored until the patch; un-ignored by it).
- `baseline_exports_the_unguarded_action_body` is deleted by the patch.
- The existing L5 and snapshot suites must pass unchanged.
