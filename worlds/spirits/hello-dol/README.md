# hello-dol

`hello-dol` is the first world Spirit written in DOL and compiled by `dol` straight to a `vudo_world_v1` WASM guest (Track B, RFC 0004 D2). It contains no Rust.

Version: **0.2.0**. Its state hash is SHA-256, written in DOL with the integer bit built-ins (RFC 0004 D3a). Version 0.1.0 used a placeholder digest.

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
| `state_bytes_ptr` | `() -> i32` | Pointer to the 52 bytes that were hashed (an oracle for hosts and tests). |
| `world_tick` | `() -> i64` | Committed tick. |

Imports, all from `vudo_world_v1`:
- `host_time_monotonic_us`
- `host_input_poll`
- `host_gpu_create_mesh`
- `host_gpu_create_material`
- `host_gpu_submit`

The compiler still exports every function (there is no visibility control yet, RFC 0004 D3), so helpers such as `step`, `commit`, `sha256` and `last_submit_status` are exported too.

## World

The world is a gold triangle on a line. Holding D (HID `0x07`) moves it one step right per tick, and holding A (`0x04`) moves it one step left. Its position is clamped to [-60, 60]. Losing focus releases both keys.

The committed state is `(TICK, POS, PRESSES)`. Rendering is presentation only: the hash is identical whether `world.render` is granted, denied or unavailable.

## State hash

After every tick (and in `init`), `commit()` writes the committed state as a 52-byte record and hashes it with SHA-256. The SHA-256 is written in DOL in `hello.dol`; it is a verbatim copy of dol's `tests/fixtures/sha256.dol`, which `tests/wasm_execution.rs` checks against the `sha2` crate. The record follows the shape of the kernel's `world_hash` v1 (RFC 0003 §8.4, `worlds/kernel/src/snapshot.rs` `state_hash`), which is `SHA-256(domain tag || 0x00 || canonical body)`:

| offset | bytes | field |
|---|---|---|
| 0 | 19 | `vudo.world.state.v1`, the kernel's state domain tag |
| 19 | 1 | `0x00` |
| 20 | 4 | `HDOL`, body magic (a hello-dol state record) |
| 24 | 2 | major `1` (u16) |
| 26 | 2 | minor `0` (u16) |
| 28 | 8 | `TICK` (u64) |
| 36 | 8 | `POS` (i64) |
| 44 | 8 | `PRESSES` (u64) |

All integers are little-endian. The body is hello-dol's own record, not a kernel snapshot body (`VWSN`): hello-dol has no WorldId, entity slots or RNG to encode. The buffers are `mem_static`, so hashing allocates nothing. `worlds/host/native/tests/spirit_hello_dol.rs` (`h05`) rebuilds the record in Rust and checks the guest hash with `sha2`.

Fuel for `init` + 600 headless ticks is 14,224,716 (Wasmtime fuel, `h06`), about 23,700 per tick. Version 0.1.0 used 75,974. The node budget is 50,000,000.

## Goldens

Both goldens are in `worlds/conformance/spirit_hello_dol/` and are checked by `worlds/host/native/tests/spirit_hello_dol.rs` (version 0.2.0; 0.1.0 pinned `4a077a2d…` and `db7c395b…`):

| session | tick | state hash |
|---|---|---|
| `init` + `tick()` x 600 (`vudo run --ticks 600`) | 600 | `9a8bfb78…` |
| scripted 600-frame session (keys, uneven frame times, 300 ms hitch) | 621 | `6d73ffc8…` |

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
- **Bit operations are built-in functions** (`shl32`, `rotr32`, `bit_xor`, `wrap32`, … ; D3a), not operators. 32-bit words are integers in `[0, 2^32)`, and `wrap32` reduces a sum modulo 2^32. The input code still reads u16 fields as two bytes (`lo + hi * 256`).
