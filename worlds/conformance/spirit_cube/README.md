# Cube Spirit goldens (P4)

| File | Content | Checked by |
|---|---|---|
| `script_state_hash.hex` | State hash (`SPEC.md` §3.4) of the cube world after the scripted session, at committed tick 634 | `worlds/host/native/tests/spirit_cube.rs::c02` |

## The session

`script(0)` in `tests/spirit_cube.rs` runs the committed `worlds/spirits/cube/cube.wasm` on the native host with a manual clock:

- **Frames:** 600 calls to `frame()`. The clock advances by a repeating 7-step pattern of 16.667, 16.666, 8, 33.334, 16.667, 25 and 4 ms. One 300 ms hitch at frame 333 is clamped to 250 ms, and 11 owed ticks are then dropped by the catch-up limit.
- **Direct ticks:** `tick()` is also called after every 50th frame (12 extra ticks).
- **Keys** (HID codes, pushed before the frame):

  | frame | event |
  |---|---|
  | 30 | W down |
  | 120 | D down |
  | 200 | W up |
  | 260 | D up |
  | 300 | S and ← down |
  | 420 | S and ← up |
  | 450 | → down |
  | 500 | focus lost (releases →) |
  | 520 | A down |
  | 590 | A up |

The same final hash is required in each of these cases:

- render denied (`CAPABILITY_DENIED`) or unavailable (`RESOURCE_UNAVAILABLE`): `c03`
- headless native replay of the guest's `VCIL` kernel-input log through `cube_spirit::sim::replay`, which also shows wasm32 and x86-64 agree bit for bit: `c04`
- three different mouse-look event streams (orbit drags, wheel). The view matrices differ, but the hash and the input log do not: `c05`

As a control, `c05` also denies input. The cube never moves, and the hash differs.

The hash depends only on the kernel and the cube's manifest, systems and input mapping. It does not depend on the wasm bytes, so rebuilding `cube.wasm` must not change it. To regenerate, run `WORLD_KERNEL_BLESS=1 cargo test --test spirit_cube c02` in `worlds/host/native`. Do this only when the kernel version, the cube world, or the input mapping changes.
