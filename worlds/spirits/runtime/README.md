# Spirit runtime (`spirit-runtime`)

Shared runtime for world Spirits (RFC 0003 P5). A world Spirit is a `vudo_world_v1` guest around the Track A kernel (`worlds/kernel`). The Spirit writes only its **content**: the world (manifest, systems, log record → kernel input) and its presentation (resources, camera, packet). This crate supplies everything else:

| Module | Provides |
|---|---|
| `spirit` | `Content` trait; `Runtime<C, H>`: the guest-owned §3.5 fixed-step loop in `frame()`, input polling, VCIL logging, snapshot / restore / in-guest replay, packet submission, capability-failure behaviour |
| `export` | `export_spirit!(Type)`: the 19 `world.core.v1` exports, including the optional `world_id_ptr` and `vcil_record_event` (wasm32 only) |
| `wasm` | the six `vudo_world_v1` imports (wasm32 only) |
| `host` | `Imports` (the host calls) and `Gpu` (mesh/material creation), so `Runtime` also runs natively against `fake::FakeHost` |
| `input` | `host_input_poll` decoding, `InputEvent` kinds, HID usage IDs, held `Keys` |
| `log` | `VCIL` kernel-input log, v1, v2 and v3 (event records) |
| `replay` | headless replay (`replay`, `replay_from(snapshot, log)`) for native hosts and tests |
| `inspect` | InspectorFrame v1 encoder |
| `mesh` | MeshDesc/MaterialDesc builders: cube, ground quad, icosphere, `rgba8` |
| `camera`, `godcam` | the cube's orbit camera; the God's-eye camera over sectors (log zoom 1 m to 10^10 m, orbit, pan, follow, top-down, quantized heading) |

## How to write a new world Spirit

1. **Create the crate** next to `cube/` and `orrery/`:

   ```text
   worlds/spirits/myworld/
     Cargo.toml            [lib] crate-type = ["cdylib", "rlib"]
                           deps: world-kernel = { path = "../../kernel" },
                                 spirit-runtime = { path = "../runtime" }
     rust-toolchain.toml   copy from cube/ (pins the compiler: reproducible bytes)
     build.sh              exec "$(dirname "$0")/../build-spirit.sh" myworld myworld-spirit myworld.wasm "$@"
     src/lib.rs
   ```

   Then add `"spirits/myworld"` to `members` in `worlds/Cargo.toml`. The workspace root is `worlds/`, so the kernel path hashed into symbol names is always `kernel`. That keeps the build reproducible.

2. **Define the authoritative world.** Everything in this step must be integer-only and identical in the guest and in headless replay.
   - **Manifest:** a `WorldManifest` with Profile A, 60 Hz and budgets. Add `spatial: Some(SpatialConfig { max_hierarchy_depth })` for transforms and hierarchy (kernel `SPEC.md` §10). Size the arenas for the slot records: 36 bytes each, 172 when spatial.
   - **Systems:** `systems::command_system()`, plus `systems::spatial_systems()` for a spatial world. HierarchyPropagation is mandatory there. Add your own `System`s with declared access.
   - **Instance:** `World::initialize(manifest, InstanceId::derive(&world_id, &HostId([0; 32]), 0), systems)`.
   - **Input mapping:** `fn inputs(&LogRecord) -> Vec<InputRecord>`, which turns one logged record into kernel commands. It must be pure.

3. **Implement `Content`** (`src/content.rs`):

   | item | contract |
   |---|---|
   | `const LOG_VERSION` | `log::VERSION_1` (`none`, `spawn`, `set_velocity`) or `VERSION_2` (adds `move` with a heading) |
   | `new_world()` | the fresh tick-0 world from step 2 |
   | `genesis()` | the record of tick 1 (e.g. `LogRecord::none(1)` when a world system builds the scene on tick 1) |
   | `inputs(rec)` | step 2's mapping |
   | `new(&World)` | presentation state after the genesis tick |
   | `command(&mut self, &World, &Keys, tick)` | live input becomes **the record of `tick`**. Only what is quantized into the record may reach the kernel. A camera-relative Spirit puts its heading into the record, and replay never reads the camera. |
   | `event(&mut self, &World, &Event)` | every input event (pointer, wheel, buttons, keys, focus), after the runtime updated `Keys` |
   | `create_resources(&mut dyn Gpu)` | meshes and materials. An `Err(status)` disables rendering for the instance's lifetime, and ticks continue. |
   | `packet(&mut self, &World, alpha, aspect, frame_id)` | `PacketParams`: `camera_sector`, view, projection, entity style, extra items, lights and the optional `SpatialView` (kind → mesh/material, eye, size floor, distance compression) |
   | `camera()`, `set_focus()`, `focus()`, `restored()` | optional: InspectorFrame camera, the `set_focus` export, the FOCUS flag, and dropping stale references after `restore` |

4. **Export**, in `src/lib.rs`: `spirit_runtime::export_spirit!(crate::content::MyWorld);`.

5. **Test natively.** `Runtime::<MyWorld, FakeHost>::init(FakeHost::default())` runs the whole guest without wasm. Drive it with `host_mut().push(kind, code, x, y)`, `tick()`, `frame()` and `host_mut().now`. Assert on `world()`, `state_hash()`, `input_log()` and `replay::replay::<MyWorld>(log)`. See `cube/src/content.rs` and `orrery/src/content.rs`.

6. **Build and commit** with `./build.sh`, which builds, overwrites `myworld.wasm` and prints its SHA-256. CI runs `./build.sh --check`. Any edit to the kernel, the runtime or the Spirit changes the bytes, because panic locations carry line numbers. Rebuild and commit them together. A native host test in `worlds/host/native/tests/` pins the session hash.

## Exports (`world.core.v1`)

Every pointer stays valid until the next call into the guest. Exports must not be re-entered. Statuses: 0 SUCCESS, −1 CAPABILITY_DENIED, −2 INVALID_ARGUMENT, −3 RESOURCE_UNAVAILABLE, −5 VERSION_MISMATCH, −6 INTERNAL_ERROR, −8 BUFFER_TOO_SMALL, −10 NOT_FOUND.

| export | signature | meaning |
|---|---|---|
| `memory` | memory | linear memory |
| `init` | `() -> i32` | Creates the world, runs and logs the genesis tick, creates GPU resources and reads the surface. A render failure does not fail `init`. A second call returns −2. |
| `tick` | `() -> i32` | Polls input, then runs exactly one authoritative tick (the next replay record, or live input). It is logged only if committed. −6 if the kernel rejected it. |
| `frame` | `() -> i32` | Polls input, then runs the §3.5 accumulator from `host_time_monotonic_us`: 250 ms clamp, at most `max_catchup_steps` ticks, owed whole ticks beyond that dropped. Then builds, submits and releases one RenderPacket with the interpolation alpha. Without a clock it runs no tick and uses alpha 1. Returns 0 even when rendering is unavailable. |
| `state_hash_ptr` | `() -> i32` | 32-byte committed state hash (0 before `init`) |
| `world_tick` | `() -> i64` | committed tick (−1 before `init`) |
| `world_id_ptr` | `() -> i32` | optional (vudo-world-v1.toml world.core.v1 notes): the 32-byte WorldId the kernel derived from the manifest (RFC 0003 §9.2), the same bytes as the `VCIL` header; 0 before `init`. Hosts must not require it. |
| `snapshot` | `() -> i32` | captures the canonical snapshot and returns its length |
| `snapshot_ptr` | `() -> i32` | bytes of the last `snapshot()` |
| `scratch_ptr` | `(len: i32) -> i32` | a guest buffer of `len` bytes (≤ 64 MiB) for the host to fill before `restore` / `set_replay`; 0 for a bad length |
| `restore` | `(len: i32) -> i32` | Restores the snapshot in `scratch[..len]`, all-or-nothing. −2 if malformed, foreign or the hash mismatches; −5 for an unsupported version. On success the log restarts at the restored tick + 1, any replay is cancelled, and the content drops stale references. |
| `input_log_ptr`, `input_log_len` | `() -> i32` | the VCIL log since `init` (or since the last `restore`) |
| `set_replay` | `(len: i32) -> i32` | Decodes the VCIL log in `scratch[..len]`. The following ticks consume its records instead of live input until it runs out. Records at or before the committed tick are skipped, and the next one must be for the next tick. −2 for a malformed or foreign log, a gap, or a newer version. |
| `vcil_record_event` | `(kind, aux, subject, v0, v1, v2: i32) -> i32` | optional (roadmap V2): appends a v3 event record at the committed tick, for the VM's rule results and norm refusals. 0; −2 for a kind without bit 15, an unknown event kind or a field the kind does not allow; −3 when the log is v1/v2 or full (a refused event past the cap counts in `dropped`). Never changes the hash. |
| `set_focus` | `(index: i32, generation: i32) -> i32` | Presentation: the camera follows the entity. `(0xFFFFFFFF, 0)` clears it. −10 for a dead entity. Never changes the hash. |
| `inspect` | `() -> i32` | builds the InspectorFrame and returns its length; never changes the hash |
| `inspect_ptr` | `() -> i32` | bytes of the last InspectorFrame |
| `render_status` | `() -> i32` | status of the last render-family call (resource creation, then each submit) |

Imports, all `vudo_world_v1`: `host_time_monotonic_us`, `host_input_poll`, `host_surface_info`, `host_gpu_create_mesh`, `host_gpu_create_material`, `host_gpu_submit`.

## Kernel-input log (`VCIL`)

```text
Header (48 bytes)
  0  [u8;4]  magic "VCIL"
  4  u16     version        1, 2 or 3
  6  u16     record_size = 32
  8  u32     record_count
 12  u32     dropped        records not stored after 2^20; replay requires 0
 16  [u8;32] world_id
Record (32 bytes at 48 + 32·i)
  0  u64     tick           consecutive
  8  u16     kind           0 none, 1 spawn, 2 set_velocity, 3 move (v2 only)
                            4 reserved: DOL `command` (RFC 0010 §3.5)
 10  u16     aux            move: heading (2^16 per turn); else 0
 12  u32     entity_index       set_velocity / move target, else 0
 16  u32     entity_generation  set_velocity / move target, else 0
 20  i32[3]  vector         spawn: position; set_velocity: velocity (Q16.16);
                            move: [intent bits, speed Q16.16, 0]; none: 0
```

**v3 event records** (roadmap V2). A record whose `kind` has bit 15 set is an event, never kernel input: replay skips it, and it does not count toward consecutive ticks. Events follow the input record of the tick they belong to, any number per tick, in the order recorded; an event before the first input record has tick 0. They count toward the cap and `dropped` like other records.

```text
  0  u64     tick           the committed tick it belongs to
  8  u16     kind           0x8001 rule_violation, 0x8002 rule_failure,
                            0x8003 norm_refusal, 0x8004 obligation_missed,
                            0x8005 observable; 0x8101 envelope, 0x8102
                            voice, 0x8103 note (RFC 0010)
 10  u16     aux            rule_failure: 1 trap, 2 out of fuel, 3 bad return
                            value; norm_refusal: status code; envelope:
                            sustain ‰; note: loudness ‰; else 0
 12  u32     subject        rule_*: index among the module's `dol_rule.`
                            exports in byte order; norm_*: world ABI function
                            index; observable: an id the Spirit chooses;
                            envelope, voice: its id; note: voice id (0–255)
 16  u32     reserved = 0
 20  i32[3]  value          observable payload; envelope: attack, decay,
                            release µs; voice: timbre, envelope id, 0;
                            note: pitch mHz, offset µs, length µs; else 0
```

**Streaming** (RFC 0010). A DOL world that calls `check_rules` also exports `input_log_drain(count)`, which removes the first `count` records once the host has stored them; hosts drain after `init()`, every `frame()` and every `tick()`, so a narrative has no length limit while the window stays 16,384 records. Per tick a world records at most 1,024 events, 64 notes and 32 envelope and voice definitions; past a cap the call returns RESOURCE_LIMIT (−4), records nothing and does not count in `dropped`. A world that records sound declares `const WORLD_TICK_US: i64 = …` (1–1,000,000), exported as `world_tick_us()`.

Spirits record their own observables with `Runtime::record_event`; the VM records rule results and refusals through `vcil_record_event`. The orrery writes v3; the cube stays on v1, so it refuses events (−3). A replay driver compares the events of the original and regenerated logs, in order, and fails on the first difference.

Records map to `InputRecord { tick, player: [0xC0; 32], sequence: 0, command }` through the Spirit's `inputs`. A log from `init` starts at tick 1. A log after `restore` to tick N starts at N + 1 and replays with `replay_from(Some(snapshot), log)`. Decoding rejects wrong magic, version or size, a wrong length, `dropped ≠ 0`, unknown kinds, kinds beyond the version, and nonzero reserved fields. Replay also rejects a foreign `world_id`, tick gaps, and ticks the kernel rejects.

## InspectorFrame v1

A presentation-only dump of every live entity. Building it never touches authoritative state. Little-endian.

```text
Header (64 bytes)
  0  [u8;4]  magic "VINS"
  4  u16     version = 1
  6  u16     record_size = 80
  8  u32     count
 12  u32     reserved = 0
 16  u64     tick                committed world tick
 24  i64[3]  camera_sector
 48  i32[3]  camera_local        Q16.16
 60  u32     reserved = 0
Record (80 bytes, canonical entity order)
  0  u32     index
  4  u32     generation
  8  u32     parent_index        0xFFFFFFFF = root
 12  u32     kind                0 = body without a spatial component; Spirit-defined
                                 otherwise (orrery: 1 star, 2 planet, 3 moon,
                                 4 asteroid, 5 avatar, 6 ground, 7 frame)
 16  i64[3]  sector              global
 40  i32[3]  local               global, Q16.16
 52  i32     scale               global, Q16.16
 56  i32[4]  rot                 global, xyzw, Q2.30
 72  u32     flags               1 FOCUS, 2 SPINNING
 76  u32     reserved = 0
```

## Reproducible build

`../build-spirit.sh <dir> <package> <file.wasm> [--check]` builds with the pinned toolchain, `--locked`, `SOURCE_DATE_EPOCH=0` and `--remap-path-prefix` for `worlds/` and `$CARGO_HOME`. It then copies the result, or with `--check` compares it against the committed binary.

## Tests

`cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` (from `worlds/`, `-p spirit-runtime`).
