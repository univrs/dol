# hello-dol

`hello-dol` is the first world Spirit written in DOL and compiled by `dol` straight to a `vudo_world_v1` WASM guest (Track B, RFC 0004 D2). It contains no Rust.

```bash
./build.sh            # hello.dol -> hello.wasm (dol's `vudo compile`)
./build.sh --check    # fail if hello.wasm differs from what dol emits now
```

## Contract

| export | type | role |
|---|---|---|
| `init` | `() -> i32` | Resets the state, commits the first hash, and creates a mesh and material if `world.render` allows it. |
| `frame` | `() -> i32` | Polls input, then runs the guest-owned 60 Hz loop from `host_time_monotonic_us`. Frame time is clamped to 250 ms and at most 4 catch-up ticks run per frame. Then it submits one RenderPacket. |
| `tick` | `() -> i32` | One authoritative tick (headless and replay drivers). |
| `state_hash_ptr` | `() -> i32` | Pointer to the 32-byte committed state hash. |
| `world_tick` | `() -> i64` | Committed tick. |

Imports, all from `vudo_world_v1`:
- `host_time_monotonic_us`
- `host_input_poll`
- `host_gpu_create_mesh`
- `host_gpu_create_material`
- `host_gpu_submit`

The compiler still exports every function (there is no visibility control yet, RFC 0004 D3), so helpers such as `step`, `commit` and `last_submit_status` are exported too.

## World

The world is a gold triangle on a line. Holding D (HID `0x07`) moves it one step right per tick, and holding A (`0x04`) moves it one step left. Its position is clamped to [-60, 60]. Losing focus releases both keys.

The committed state is `(TICK, POS, PRESSES)`. Rendering is presentation only: the hash is identical whether `world.render` is granted, denied or unavailable.

**The state hash is not `world_hash` v1.** It is "hello-dol digest v0": four little-endian i64 lanes of a wrapping multiply-add mix. A SHA-256 or world-hash in DOL needs shift and bit operators, or a hash import. That is an ABI decision deferred to D3.

## Goldens

Both goldens are in `worlds/conformance/spirit_hello_dol/` and are checked by `worlds/host/native/tests/spirit_hello_dol.rs`:

| session | tick | state hash |
|---|---|---|
| `init` + `tick()` x 600 (`vudo run --ticks 600`) | 600 | `4a077a2d…` |
| scripted 600-frame session (keys, uneven frame times, 300 ms hitch) | 621 | `db7c395b…` |

To get the headless golden from the VUDO CLI:

```bash
vudo run --ticks 600 --capabilities world_time --capabilities world_input hello.wasm
```

## Language features used (RFC 0004 D2)

- **Imports.** Bodiless `sex fun host_*` declarations import from `vudo_world_v1` with the exact TOML signatures (D2.1).
- **Exports.** `-> i32` exports are exact WASM `i32` (D2.2).
- **Memory access.** `mem_store_*` / `mem_load_*` fill the InputSnapshot, MeshDesc, MaterialDesc, RenderPacket and hash buffers (D2.3).
- **Static buffers.** `mem_static("name", size, align)` reserves every buffer at a fixed address, so `frame()` and `tick()` never allocate (D2.4, M5).
- **Validation.** The compiler validates the module before returning it (D2.5).

## Workarounds for current compiler limits (D3)

- **Negative floats.** Unary minus on floats emits i64 instructions, so negative constants are written `0.0 - x`.
- **Integer to float.** There are no `as` casts. `POS` is converted by storing it with `mem_store_f32` and reading it back with `mem_load_f32`.
- **Locals.** `let` inside `if` blocks is not collected, so every local is declared at function top level.
- **No bit operators.** u16 fields are read as two bytes (`lo + hi * 256`), and record headers are written as `version | flags << 16` = `1`.
