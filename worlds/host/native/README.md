# vudo-world-host-native

This is the native reference host for the `vudo_world_v1` ABI (RFC 0.2.2 Phase P3a). It runs on Wasmtime 27, the same version as the univrs-vudo VM. The crate is standalone and has its own empty `[workspace]`.

```bash
cd worlds/host/native
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

## Source of truth

`worlds/abi/vudo-world-v1.toml` is embedded at build time (`src/abi.rs`). `linker::new_linker` registers all 16 imports, asks Wasmtime for the type of each one, and compares them with the TOML. It returns an error on any of these:

- a differing signature
- a TOML function that is not registered
- a registered function the TOML does not declare

This is §20.1. `a02` also checks the following against the host's Rust constants:

- record offset tables (fields tile `[0, size)` with natural alignment)
- status codes
- the handle bit layout
- capability states
- async state codes

The ABI is still `status = "proposed"`. Freeze C (§22.3) needs the browser half of `a09` green. Until then nothing is frozen, and no Appendix C declaration may be added.

## What is implemented

| function | family | native behaviour |
|----------|--------|------------------|
| `host_capability_query` | world.core.v1 | Implemented. Always granted, so a guest can always learn why something else is unavailable. |
| `host_time_monotonic_us` | world.time.v1 | Implemented. Microseconds since the instance was created, clamped so it never decreases. Not wall-clock, unlike legacy `host_time_now`. |
| `host_input_poll` | world.input.v1 | Implemented. The embedder queues events with `HostState::push_input`. The snapshot is atomic: it is either written whole or the call returns BUFFER_TOO_SMALL with `required`. |
| `host_pointer_lock` | world.input.v1 | Implemented headless. It only records the flag. |
| `host_surface_info` | world.render.v1 | Implemented headless. Values come from `HostConfig::surface`. |
| `host_gpu_create_mesh/texture/material` | world.render.v1 | Headless fake. Descriptors are fully validated and copied, and a generation-tagged handle is returned. |
| `host_gpu_destroy` | world.render.v1 | Implemented. Invalidates the handle and bumps the slot generation. |
| `host_gpu_submit` | world.render.v1 | Headless fake. Copies the packet, then validates the copy, then records it (`HostState::submitted_packets`). It never keeps a guest pointer (§14.2). |
| `host_asset_request` / `host_asset_poll` | world.asset.v1 | Implemented against an in-memory SHA-256 content store. Supports the full REQUESTED, PENDING, READY/FAILED, CONSUMED lifecycle, plus timeout, cancel and integrity checks. |
| `host_world_fetch` | world.network.v1 | Implemented against an in-memory WorldId store, synchronously. |
| `host_physics_move_character` | world.physics.v1 | **Unavailable** (state REGISTERED, returns RESOURCE_UNAVAILABLE). A fake no-collision answer would silently change world semantics (§11.2), and no physics adapter has passed §13.2. |
| `host_physics_raycast` | world.physics.v1 | **Unavailable**, for the same reason. |
| `host_crypto_verify` | world.identity.v1 | **Unavailable** (REGISTERED). The status contract now has `-11 SIGNATURE_INVALID` for a well-formed signature that does not verify (ABI review, 2026-12-05), and the host's status table includes it. No Ed25519 implementation is wired in yet. |

`world.storage.v1` has no v1 functions. A query reports it as REGISTERED.

## Capability model (§11)

Each instance has a `CapabilityPolicy` (Granted / Denied / Undecided per family) and a set of families the host implements but cannot currently provide (`HostConfig::unavailable`). The effective state is resolved in this order:

1. Not implemented gives **REGISTERED**.
2. Denied gives **DENIED**. This is checked before unavailability so a denied guest cannot fingerprint host hardware.
3. Cannot provide gives **UNAVAILABLE**.
4. Granted gives **GRANTED**.
5. Anything else gives **IMPLEMENTED**.

Calls return CAPABILITY_DENIED (-1) for IMPLEMENTED or DENIED, and RESOURCE_UNAVAILABLE (-3) for REGISTERED or UNAVAILABLE. `set_policy` and `set_unavailable` can only run between guest calls, which is the §11.3 boundary.

## Handles (§10.8)

A handle is a u32 with this bit layout:

| bits | field |
|------|-------|
| 0–15 | index |
| 16–25 | generation |
| 26–31 | family |

The host rejects null, unknown, destroyed, consumed, wrong-family, other-instance and stale-generation handles with STALE_HANDLE.

The process keeps one slot table per family (`handles::shared`), shared by every `HostState`. Each live slot records its owning `InstanceId`, a process-unique counter that is never reused. A handle presented by an instance that does not own the slot is rejected. This check is exact: it holds even when the handle's index, generation and family match a live slot of another instance. Instances consume no handle bits, so there is no limit on live instances. The index space is shared, so one family holds at most 65536 live handles per process. Dropping a `HostState` frees every slot it still owns.

When a slot that has reached generation 1023 is freed, the slot is retired rather than wrapped, so a stale handle can never alias a newer one (no ABA). `handles.rs` unit tests cover 1023 reuses followed by retirement, 5000 allocations with no repeated handle, and exact owner rejection.

## Conformance (`tests/abi_conformance.rs`)

| test | §21.4 item | evidence |
|------|------------|----------|
| `a01_every_import_links` | 1 | Every import links. Wrong-signature, removed (`host_frame_reset`) and legacy-name imports do not. |
| `a02_signatures_match_abi_source` | 2 | Linker vs TOML, record tables, codes, and handle layout all match. |
| `a03_invalid_pointers_rejected` | 3 | Fixtures, a guest without memory, and failed calls that leave no partial side effects. |
| `a04_invalid_lengths_rejected` | 4 | Fixtures and texture dimensions. |
| `a05_unsupported_record_versions_rejected` | 5 | Fixtures and output-record versions. |
| `a06_denial_distinguishable_from_unavailability` | 6 | Fixtures, REGISTERED families, and a runtime policy change. |
| `a07_stale_handles_rejected` | 7 | Fixtures, cross-instance handles (mesh, material texture, asset request), forged generations on all 10 bits, 2100 create/destroy cycles with no repeated or aliasing handle, and 100 live instances at once. |
| `a08_async_operations_follow_contract` | 8 | Fixtures, budget, policy change mid-request, and clock monotonicity. |
| `a09_native_host_passes_all_shared_fixtures` | 9 (native half) | All 83 fixtures pass and every item is covered. |
| `a09_browser_host_passes_all_shared_fixtures` | 9 (browser half) | **Ignored**. P3b has not happened. Forcing it with `--ignored` fails on purpose. |
| `a10_host_copies_render_packet` | 10 | The guest submits and then overwrites the packet inside the same wasm call. The recorded copy is unchanged. |

The shared fixtures and their format are in `worlds/conformance/abi/` (see its README).

## P4: the cube Spirit (`tests/spirit_cube.rs`)

This test runs the committed guest `worlds/spirits/cube/cube.wasm` (see its README for the exports, the input contract and the `VCIL` log). Each run instantiates it with this host and a `Clock::manual()`. It feeds a scripted session through `HostState::push_input`, then calls `frame()` 600 times and `tick()` 12 times against the headless fake GPU.

| test | evidence |
|------|----------|
| `c01_imports_and_exports_are_exact` | Imports are exactly six `vudo_world_v1` functions from the TOML, and the linker's TOML check accepts them. Exports are `memory init tick frame state_hash_ptr world_tick snapshot snapshot_ptr input_log_ptr input_log_len render_status`. |
| `c02_scripted_session_validates_and_matches_golden` | Every `host_gpu_submit` returns SUCCESS. The host records only packets that pass its full validation (copy, header, counts, sizes, finite floats, alpha, live handles), and all 600 are recorded. Frame ids are sequential, alpha is in [0, 1), and the cube stays on the ground and inside the bounds. The final hash matches `worlds/conformance/spirit_cube/script_state_hash.hex` at tick 634. |
| `c03_render_denied_or_unavailable_gives_same_hash` | With `world.render.v1` DENIED or UNAVAILABLE, no resources or packets are created and `render_status` is -1 or -3. The tick, the hash and the snapshot are the same as the granted run (§11.2). |
| `c04_headless_replay_of_kernel_input_log` | `cube_spirit::sim::replay` on the guest's log, natively and with no host, reproduces the hash and snapshot. A corrupted log is rejected. |
| `c05_mouse_look_never_changes_the_hash` | Three different orbit/wheel event streams change the view matrix but not the hash or the input log. As a control, denying input changes the hash. |
| `c06_world_id_ptr_is_the_kernel_world_id` | The optional `world_id_ptr` export returns 0 before `init`, then the 32 bytes of `cube_spirit::sim::manifest().world_id()` (§9.2), the same bytes as the `VCIL` header. Reading it does not change the hash. |

`cube-spirit` is a dev-dependency, used only for the replay. A changed `cube.wasm` must be rebuilt with `worlds/spirits/cube/build.sh`, and CI checks for drift.

Since P5 the cube runs on the shared Spirit runtime and exports the runtime exports (`c01`; see `worlds/spirits/runtime/README.md`), 18 with `memory` since the optional `world_id_ptr` was added. Its golden hash did not change.

## P5: the orrery Spirit (`tests/spirit_orrery.rs`)

This test runs the committed `worlds/spirits/orrery/orrery.wasm`, a spatial world with 1,064 entities across sectors (see its README). The scripted session is 700 `frame()` calls and 14 `tick()` calls with a manual clock. It walks, runs and strafes relative to the camera heading, orbits, zooms to 10^10 m, toggles the God view, pans and follows. The session is described in `worlds/conformance/spirit_orrery/README.md`.

| test | evidence |
|------|----------|
| `o01_imports_and_exports_are_exact` | Same six imports as the cube. Exports: the 18 runtime exports (`memory init tick frame state_hash_ptr world_tick snapshot snapshot_ptr scratch_ptr restore input_log_ptr input_log_len set_replay set_focus inspect inspect_ptr render_status world_id_ptr`). |
| `o02_scripted_session_validates_and_matches_golden` | All 700 packets pass host validation, each with 1,025 spatial items and 2 lights. The camera sector follows the eye, and the final hash at tick 739 matches `spirit_orrery/script_state_hash.hex`. |
| `o03_render_denied_or_unavailable_gives_same_hash` | Same tick, hash, snapshot and log with render DENIED or UNAVAILABLE. |
| `o04_headless_and_in_guest_replay_of_the_log` | The `VCIL` v2 log replays natively (`orrery_spirit::replay`) and in a fresh guest through `set_replay` to the same hash. A corrupted log is rejected. |
| `o05_snapshot_restore_continue_equals_uninterrupted` | A snapshot restored through `scratch_ptr` + `restore` into a fresh instance continues for 200 ticks exactly like the original. Its restarted log replays from the snapshot. A truncated snapshot is rejected without changing anything. |
| `o06_focus_inspect_and_camera_never_change_the_hash` | Three variants add `set_focus`/`inspect` calls and presentation-only camera input. The views differ, but the hash and log do not. As a control, removing the orbit that sets the walking heading changes the hash. |
| `o07_inspector_frame_matches_golden` | InspectorFrame v1 at tick 121: header, record kinds and flags, and the SHA-256 of the bytes against `spirit_orrery/inspector_frame_t121_sha256.hex`. `inspect` does not change the hash. |
| `o08_world_id_ptr_is_the_kernel_world_id` | The optional `world_id_ptr` export returns 0 before `init`, then the 32 bytes of `orrery_spirit::world::manifest().world_id()` (§9.2), the same bytes as the `VCIL` header, after the scripted session and after a `restore`. Reading it does not change the hash. |

`orrery-spirit` and `spirit-runtime` are dev-dependencies, used only for replay.

## RFC 0004 D2: the hello-dol Spirit (`tests/spirit_hello_dol.rs`)

This test runs the committed `worlds/spirits/hello-dol/hello.wasm`. It is the first world Spirit compiled by `dol` straight from DOL (Track B), with no Rust involved; see its README. The dol repo's `tests/wasm_execution.rs` (`hello_dol_world`) checks that the committed binary matches the compiler's output.

| test | evidence |
|------|----------|
| `h01_imports_only_world_v1_and_exports_the_world_contract` | Five imports, all from `vudo_world_v1`, all in the TOML, and linked through the TOML-checked linker. `init`, `frame`, `tick` and `state_hash_ptr` are `() -> i32`, and `world_tick` is `() -> i64`. |
| `h02_scripted_session_validates_and_matches_golden` | 600 frames with keys, uneven frame times and a 300 ms hitch. All 600 packets pass host validation. The session ends at tick 621 with the hash in `spirit_hello_dol/script_state_hash.hex`. |
| `h03_render_denied_or_unavailable_gives_same_hash` | Same tick and hash with render DENIED or UNAVAILABLE. As a control, denying input changes the hash. |
| `h04_headless_ticks_match_golden_and_are_deterministic` | `init` + `tick()` x 600 gives `spirit_hello_dol/ticks_600_state_hash.hex` (`9a8bfb78…`, hello-dol 0.2.0), the same hash `vudo run --ticks 600` prints through the shared WorldDriver. |
| `h05_state_hash_is_sha256_of_the_state_record` | The guest hash is SHA-256 (`sha2`) of the 52-byte state record. The record is rebuilt in Rust for `init` and the headless ticks, and read from `state_bytes_ptr` and checked field by field for the scripted session. |
| `h06_headless_fuel_stays_well_under_budget` | `init` + 600 ticks use 14,224,716 fuel, under half of the 50,000,000 budget. |

## What P3b must do (univrs-vudo)

P3b means the VUDO VM linker (`vudo/vudo_vm/src/linker.rs`) and the browser host (`vudo-host.ts`).

1. **Register the `vudo_world_v1` namespace beside the legacy `vudo` one.** Don't touch the 16 legacy imports. Check the registrations against `worlds/abi/vudo-world-v1.toml` the same way `linker::diff_against_abi` does: fail on any differing, missing or extra function.
2. **Follow the TOML validation order.** That means `[[world_v1.validation]]` steps 1–15:
   - Capability gate first.
   - Then every memory range in parameter order: negative pointer is OUT_OF_BOUNDS, negative length INVALID_ARGUMENT, overflow or bounds OUT_OF_BOUNDS, misalignment INVALID_ARGUMENT. Two non-empty output ranges must not overlap.
   - Then record headers, then body fields, then handles, then budgets.
   - A failed validation writes nothing and changes nothing.
3. **Use the same record layouts and the same handle encoding.**
   - Records are little-endian with the 8-byte Header and a guest-pre-filled output header.
   - Handles are `index:u16 | generation:u10 | family:u6`. Keep one slot table per family for the whole host and record the owning instance in each slot, so cross-instance rejection is exact.
4. **Implement the same async lifecycle.**
   - Latency counted in polls, a deadline from the monotonic clock, `ResultRecord.state`, cancel through Header.flags bit 0, and a FAILED result reported once and then CONSUMED.
   - For fixtures, the browser test harness needs a manual clock and a content store it can seed.
5. **Copy RenderPackets before returning** from `host_gpu_submit`. Validate the copy, not guest memory.
6. **Run `worlds/conformance/abi/fixtures.json` unmodified.** Then un-ignore `a09_browser_host_passes_all_shared_fixtures`, or replace it with a check that compares the browser results file against the fixtures.
7. **Port the native-only checks** listed in the fixtures README:
   - cross-instance handles
   - budgets
   - policy change between calls
   - a guest without memory
   - packet copy under mutation
8. **Decide physics and crypto.**
   - A browser host may report physics REGISTERED or UNAVAILABLE as well.
   - `host_crypto_verify` may now be implemented (`-11 SIGNATURE_INVALID` exists). Until a host does, it stays REGISTERED.

## Open items before Freeze C

- O3 (resolved, ABI review 2026-12-05): RenderPacket v1 is 184 bytes, not the provisional 176, because of the common Header and `interpolation_alpha` with 8-byte alignment. The offset table is in the TOML and checked by `a02`. Since P4 the kernel encoder (`worlds/kernel/SPEC.md` §9) writes it, and the cube Spirit submits it through this host.
- O2 (decided, P5): the authoritative quaternion is four `i32` components (xyzw) in Q2.30. Rounding is half up, and products are exact in `i128`. Normalization is deterministic integer: isqrt, then a rounded division. Yaw comes from a 39-step integer CORDIC. The spec is `worlds/kernel/SPEC.md` §10.3–§10.5, with goldens in `worlds/conformance/spatial/`. The InspectorFrame `rot` field uses this encoding.
- v1 has no `host_asset_cancel` import. Cancellation is a ResultRecord flag on `host_asset_poll`. A dedicated import would be an additive extension.
- Physics records (WorldPosA, Q16.16) are defined but have no implementation to exercise them.
