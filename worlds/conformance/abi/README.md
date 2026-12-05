# vudo_world_v1 ABI fixtures (RFC 0.2.2 §21.4)

`fixtures.json` holds host-neutral cases for the `vudo_world_v1` ABI. Every host runs the same file and must get the same statuses and the same guest memory. Today that is the native reference host (`worlds/host/native`, P3a). The browser host (P3b) is next. §21.4 item 9 (browser/native equivalence) is proven only when both run this file green.

JSON was chosen over TOML so the browser harness needs no parser dependency.

## Running a case

1. Create a fresh guest instance:
   - `memory_pages` (2) pages of zeroed memory, exported as `memory`.
   - Every `vudo_world_v1` import, using the signatures in `worlds/abi/vudo-world-v1.toml`.
   - One export `call_<name>` per import that forwards its arguments.

   The native harness generates this WAT from the TOML (`worlds/host/native/tests/common/mod.rs::guest_wat`).
2. Configure the host from `host_config`:
   - Surface 1280x720, scale 1000, 60000 mHz.
   - A manual monotonic clock starting at 0.
   - Asset latency of 1 pending poll.
   - Asset timeout of 5 s.
   - Policy default: granted.
3. Apply `setup`. Each key is optional:

   | key | meaning |
   |-----|---------|
   | `policy_default` | `granted` / `denied` / `undecided` for every family |
   | `policy` | per family: `{"world.render.v1": "denied"}` |
   | `unavailable` | families the host implements but cannot provide now |
   | `assets` | hex byte strings added to the content store under their SHA-256 |
   | `stalled_assets` | hex SHA-256 hashes that never resolve (timeout tests) |
   | `raw_assets` | `{hash, hex}` stored without checking (integrity failure) |
   | `worlds` | `{id, hex}` WorldId (32 bytes) to definition bytes |
   | `input` | queued events `[kind, modifiers, code, x, y]`, sequence from 1 |
   | `input_queue_cap` | input queue capacity (default 1024); the oldest event is dropped and counted in `dropped` when full |

4. Run `steps` in order:
   - `{"advance_us": N}` moves the manual clock forward.
   - Any other step is a call step:
     - Apply its `write` entries.
     - Snapshot memory.
     - Call `call_<call>` with `args`.
     - Compare the result with `status` (i32 results are widened, so time results compare as i64).
     - If `no_write` is true, memory must equal the snapshot.
     - Every `expect` entry must match memory byte for byte.

Memory entries are `{"at": offset, "<kind>": values}`:

- `<kind>` is one of `u8 u16 u32 i32 u64 i64 f32 hex header`.
- `header` is `[version, flags, size]` (the 8-byte common record header).
- All values are little-endian.
- A value may be the string `"u32@N"`, which means the u32 currently at offset N. Steps use this to pass handles that an earlier step wrote.

The `item` field is the §21.4 item the case evidences. The `id` prefix `aNN_` must match it.

## Memory map used by the cases

| offset | use |
|--------|-----|
| 1024–2047 | input records, names, hashes |
| 2048–4095 | output / result records |
| 4096–4199 | handle slots |
| 8192– | caller buffers, RenderPackets |

## Not covered here (native-only tests)

Some checks need embedder access that a fixture cannot express. They live in `worlds/host/native/tests/abi_conformance.rs`, and P3b must port them:

- Handles from another instance. Slot tables are shared host-wide and record each slot's owner, so this needs two live instances of one host.
- Budget exhaustion.
- Policy changes between calls.
- A guest that exports no memory.
- Recorded-packet inspection after the guest scribbles over its packet.
