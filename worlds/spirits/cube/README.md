# Cube Spirit (`cube.wasm`)

RFC 0003 Phase P4, "Minimal presentation: cube, camera, input". One gold cube on a teal ground plane. WASD or the arrow keys move it, and dragging with the primary pointer button orbits the camera. The guest runs the Track A reference kernel (`worlds/kernel`) inside the module, imports only from `vudo_world_v1`, and follows the `world.core.v1` export convention.

Since P5 the cube is built on the shared Spirit runtime (`../runtime`). `src/content.rs` implements `Content`, and the runtime supplies the exports, the frame loop, logging, snapshot/restore/replay and the inspector. The port did not change the world: the golden state hash is the same.

The P4 exit criterion is "presentation works without changing kernel hashes". `worlds/host/native/tests/spirit_cube.rs` checks it against the committed binary.

## Artifact

| | |
|---|---|
| File | `worlds/spirits/cube/cube.wasm` (committed) |
| SHA-256 | `4756eb70bff874b5fddb3a47ceaca33016c3f0562e68b956cc1f421aa05564e1` |
| Toolchain | Rust 1.99.1, `wasm32-unknown-unknown` (pinned in `rust-toolchain.toml`) |
| WASM features | MVP + sign-extension, bulk-memory, mutable-global, saturating float-to-int, multi-value, reference-types (rustc defaults; Wasmtime 27 and current browsers accept them) |
| std | Minimal `std`. The kernel uses `alloc` collections and `sha2`, and on `wasm32-unknown-unknown` std adds no imports. `#![no_std]` would need its own allocator and panic handler and was not worth it. |

## Build

```bash
cd worlds/spirits/cube
./build.sh          # builds and overwrites cube.wasm, prints its SHA-256
./build.sh --check  # rebuilds and fails if the result differs from the committed cube.wasm
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

### Reproducible build

The output is byte-identical on rebuild and in any checkout path. This was checked with a clean `target/` and with a copy of `worlds/` under `/tmp`. Four things make that work:

- `rust-toolchain.toml` pins rustc 1.99.1.
- `worlds/Cargo.lock` pins `sha2` and its dependencies.
- `build.sh` remaps the `worlds/` and `$CARGO_HOME` prefixes in panic-location strings to `/worlds` and `/cargo`.
- The Cargo workspace root is `worlds/Cargo.toml`, not this directory. Cargo hashes a path dependency's location into symbol names. Relative to `worlds/`, the kernel is always `kernel`. From this directory it would be an absolute path, and function order in the module would change.
- The `build.rs` build-dependency `world-dol` uses the published `dol = "=0.8.3"` parser, not a path to the repository root. Build dependencies also feed the symbol-name hash, and the repository root is outside `worlds/`, so a path there would be hashed as an absolute path.

Panic-location strings include kernel line numbers. So **any edit to `worlds/kernel/src`, `worlds/spirits/runtime/src` or this crate changes `cube.wasm`**. Rebuild, commit the new binary and update the SHA-256 above. CI runs `./build.sh --check` and fails on drift.

## Imports (all `vudo_world_v1`, TOML signatures)

| import | signature | use |
|---|---|---|
| `host_time_monotonic_us` | `() -> i64` | drives the fixed-step frame loop |
| `host_input_poll` | `(buf_ptr, buf_cap, result_ptr, result_len: i32) -> i32` | key and pointer events. The buffer starts at 2064 bytes and grows to `required` on BUFFER_TOO_SMALL. |
| `host_surface_info` | `(out_ptr, out_len: i32) -> i32` | aspect ratio for the projection |
| `host_gpu_create_mesh` | `(desc_ptr, desc_len, handle_out_ptr: i32) -> i32` | cube and ground meshes in `init` |
| `host_gpu_create_material` | `(desc_ptr, desc_len, handle_out_ptr: i32) -> i32` | cube and ground materials in `init` |
| `host_gpu_submit` | `(packet_ptr, packet_len: i32) -> i32` | one RenderPacket per `frame()` |

The cube does not call `host_pointer_lock`, `host_capability_query`, `host_gpu_destroy`, `host_gpu_create_texture`, physics, asset, network or identity imports. A host may still provide them.

## Exports

| export | signature | meaning |
|---|---|---|
| `memory` | memory | linear memory (world.core.v1) |
| `init` | `() -> i32` | Called once after instantiation. It creates the world and runs tick 1, which spawns the cube at (0, 0.5, 0) and is logged. It then creates two meshes and two materials and reads the surface. Returns 0. A render failure does **not** fail `init` (see `render_status`). A second call returns INVALID_ARGUMENT (-2). |
| `tick` | `() -> i32` | Polls input, then runs exactly one authoritative tick. Returns 0, or INTERNAL_ERROR (-6) if the kernel rejected the tick (nothing committed, nothing logged) or `init` was not called. |
| `frame` | `() -> i32` | Polls input, advances the §3.5 accumulator from `host_time_monotonic_us` (running 0 to 4 ticks), then builds, submits and releases one RenderPacket with the interpolation alpha. Returns 0, including when rendering is unavailable. Returns -6 if a tick failed. |
| `state_hash_ptr` | `() -> i32` | Pointer to the 32-byte committed state hash (`SPEC.md` §3.4). 0 before `init`. |
| `world_tick` | `() -> i64` | Committed tick. -1 before `init`. |
| `world_id_ptr` | `() -> i32` | Optional. Pointer to the 32-byte WorldId (RFC 0003 §9.2, the `VCIL` header's `world_id`). 0 before `init`. |
| `snapshot` | `() -> i32` | Captures the canonical snapshot (`SPEC.md` §3) and returns its length. -6 before `init`. |
| `snapshot_ptr` | `() -> i32` | Pointer to the bytes from the last `snapshot()`. |
| `input_log_ptr` | `() -> i32` | Pointer to the `VCIL` kernel-input log (below). |
| `input_log_len` | `() -> i32` | Length of that log in bytes. |
| `render_status` | `() -> i32` | Status of the last render-family call: resource creation in `init`, then each `host_gpu_submit`. 0 means packets are being accepted. |
| `scratch_ptr`, `restore`, `set_replay` | `(len: i32) -> i32` | P5 runtime exports: restore a snapshot, or replay a `VCIL` log, from a host-filled guest buffer (`../runtime/README.md`) |
| `set_focus` | `(index, generation: i32) -> i32` | Presentation only. A live entity is accepted (the orbit camera always targets the cube). |
| `inspect`, `inspect_ptr` | `() -> i32` | InspectorFrame v1: one kind-0 body record for the cube |

Pointers stay valid until the next call into the guest, so read them right away. Exports must not be re-entered.

### Host loop

Call `init()` once. Then call `frame()` on every display frame (`requestAnimationFrame`), and the guest decides how many ticks to run. A host without a clock, or a headless harness, may call `tick()` directly. Mixing both is allowed (the native test does it). Without a clock, `frame()` runs no tick and renders the latest state with alpha 1.

The frame loop is RFC 0003 §3.5:

- The accumulator is exact integer microseconds × 60, and one tick is 1,000,000 units.
- Frame time is clamped to 250 ms.
- At most `max_catchup_steps` (4) ticks run per frame.
- The first `frame()` only starts the clock.
- Overload policy: whole ticks that are still owed after the catch-up limit are dropped and the fraction is kept. Simulation slows down, and the tick length never changes.
- `alpha = remainder / 1,000,000` goes into the packet.

## Input contract (`InputEvent`, Profile A for keys, Profile B for the pointer)

| kind | used fields | effect |
|---|---|---|
| 1 key_down, 2 key_up | `code` = **USB HID usage ID, Keyboard page 0x07** | W `0x1A`, A `0x04`, S `0x16`, D `0x07`, ↑ `0x52`, ← `0x50`, ↓ `0x51`, → `0x4F`. A browser host maps `KeyboardEvent.code` to these IDs (`"KeyW"` → 0x1A), never `key`, so the keyboard layout has no effect. Other codes are ignored. |
| 3 pointer_move | `x`, `y` absolute surface pixels | while button 0 is held: yaw −= dx·0.005, pitch += dy·0.005 (clamped to ±1.48 rad) |
| 4 button_down, 5 button_up | `code` = DOM `MouseEvent.button` (0 primary) | button 0 starts and stops orbiting |
| 6 wheel | `y` in 1/1000 lines | distance × (1 + y/10000), clamped to [2, 80] m |
| 7 focus | `x` = 0 lost | releases all keys and stops orbiting |

Held keys are sampled once per tick and become the kernel command `SetVelocity(cube, v)`, recorded on **every** tick:

- D/→ gives +x and A/← gives −x.
- W/↑ gives −z (forward) and S/↓ gives +z.
- Each held axis is ±1/8 m per tick (7.5 m/s), Q16.16 raw ±8192. Opposite keys cancel, y is 0, and the kernel's ±4.0 velocity bound applies.

Movement is world-axis aligned. Rotating it by the camera yaw would let presentation state change authoritative input (§4.1).

A key pressed and released between two ticks is not seen, because input is state-sampled.

## RenderPacket content (`worlds/kernel/SPEC.md` §9)

- **Items:**
  1. The cube: interpolated position, identity rotation, scale 1.
  2. The ground: translation 0, scale (32, 1, 32).
- **One directional light:** colour `#f3ecd8`, direction (−0.4, −1, −0.3), intensity 1.
- **Camera:**
  - `camera_sector` = (0, 0, 0). Translations are metres from the sector origin.
  - The view is a right-handed look-at that orbits the cube's interpolated position. The defaults are yaw 0.6, pitch 0.5 and distance 14 m.
  - Projection: 60° vertical FOV, near 0.1, far 500, aspect from `host_surface_info` (16:9 if unavailable).
  - The projection maps depth to clip z in **[0, 1]** (WebGPU/wgpu convention). Matrices are column-major with column vectors. A WebGL2 backend must remap z.
- **Meshes:**
  - Vertex format 2: position, normal and uv, stride 32.
  - Front faces are counter-clockwise from outside.
  - The cube is a unit cube centred at the origin: 24 vertices and 36 indices.
  - The ground is a unit quad in y = 0 facing +Y: 4 vertices and 6 indices.
- **Materials:** untextured and opaque. The cube is `#e8c25a` (metallic 64, roughness 112) and the ground is `#143c3c` (0, 230). `base_color_rgba8` has byte 0 = R.

## Capability failures (RFC 0003 §11.2)

| missing | behaviour |
|---|---|
| world.render.v1 (denied or unavailable at `init`) | No resources and no packets for the life of the instance. `render_status` returns the creation status (-1 or -3). Ticks continue and the state hash is unchanged. |
| world.render.v1 (a submit fails later) | That frame is dropped and `render_status` reports the status. The frame arena is released anyway, because the host keeps no pointer (§14.2). |
| world.input.v1 | No events, so the cube stands still and the camera stays where it is. |
| world.time.v1 | `frame()` runs no tick, so the host drives `tick()`. |

## Kernel-input log (`VCIL` v1)

`input_log_ptr` / `input_log_len` expose a complete little-endian image. It holds one record per **committed** tick, including the spawn tick 1. Each record is the kernel command, not raw events.

```text
Header (48 bytes)
  0  [u8;4]  magic "VCIL"
  4  u16     version = 1
  6  u16     record_size = 32
  8  u32     record_count
 12  u32     dropped        records not stored after 2^20 (~4.9 h); replay requires 0
 16  [u8;32] world_id       WorldId of the cube manifest
Record i (32 bytes at 48 + 32·i)
  0  u64     tick           = i + 1
  8  u16     kind           0 none, 1 spawn, 2 set_velocity
 10  u16     reserved       = 0
 12  u32     entity_index       set_velocity target, else 0
 16  u32     entity_generation  set_velocity target, else 0
 20  i32[3]  vector         Q16.16: spawn position, or velocity; 0 for none
```

Each record becomes one `InputRecord { tick, player: [0xC0; 32], sequence: 0, command }`.

To replay a browser session headlessly, save the log bytes and call `cube_spirit::sim::replay(&bytes)` (rlib). It needs no host and no capabilities. The resulting `World::state_hash()` and `snapshot()` equal the guest's. `replay` rejects wrong magic, version or record size, a wrong length, `dropped ≠ 0`, unknown kinds, nonzero reserved or unused fields, a foreign `world_id`, tick gaps, and kernel-rejected ticks.

The log restarts after a successful `restore` (its first record is the restored tick + 1). `spirit_runtime::replay::replay_from(Some(snapshot), log)` replays such a log.

## World (`world.dol`, RFC 0004 D0)

The world is declared in DOL in [`world.dol`](world.dol): the body shape, the manifest facts (name and version from the `module` header, 60 Hz, catch-up, seed, bounds, gravity, the exports and the capability families), the budgets, the cube entity, its speed and spawn point, and the look (colours, materials, ground scale, sun). `build.rs` parses it with `metadol` through `../world-dol` and writes the consts to `$OUT_DIR/world_dol.rs`, which `src/lib.rs` includes as `cube_spirit::world_dol`. The Rust code holds no copy of these values. A malformed `world.dol` fails the build with `world.dol:<line>:<column>: <problem>`.

`tests/world_dol.rs` compares the compiled manifest and constants with a fresh parse of `world.dol`, and checks the malformed-file errors. `worlds/host/native/tests/spirit_cube.rs` (`c01`) checks the declared exports and capability families against `cube.wasm`. To check the file with the DOL tools: `cargo run --features cli --bin dol-check -- worlds/spirits/cube/world.dol --typecheck` from the repository root.

The behaviour (input mapping, camera, packet) stays in Rust until the DOL compiler can target `vudo_world_v1` (RFC 0004 D2/D3).

## World (`src/sim.rs`, values from `world.dol`)

- Manifest `spirit.cube`: Profile A 1/1, 60 Hz, catch-up 4, 1 page.
- Arenas: 16 KiB each.
- Limits: max_entities 4, max_components 8, max_staged_effects 1, max_render_items 4, max_lights 2, fuel 64.
- Bounds ±15.5 m, gravity 0, rng_seed `0xC0BE5EED00000001`.
- Systems: `core_systems()`. The jitter system gives the cube a small authoritative x wobble, so the RNG appears in every hash.
- Instance: `InstanceId::derive(world_id, HostId([0; 32]), 0)`. v1 has no import that supplies an instance identity.

## Golden

`worlds/conformance/spirit_cube/script_state_hash.hex` holds the state hash after the scripted session in `tests/spirit_cube.rs` (tick 634). See that directory's README.
