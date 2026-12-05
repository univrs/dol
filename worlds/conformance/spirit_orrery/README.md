# Orrery Spirit goldens (P5)

| File | Content | Checked by |
|---|---|---|
| `script_state_hash.hex` | State hash (`SPEC.md` §3.4, snapshot 1.1) of the orrery world after the scripted session, at committed tick 739 | `worlds/host/native/tests/spirit_orrery.rs::o02` |
| `inspector_frame_t121_sha256.hex` | SHA-256 of the InspectorFrame v1 bytes (64 + 80 × 1,064 = 85,184 bytes) at tick 121, after 120 ticks of W+D walking with the initial camera, with the star focused | `…::o07` |

## The session

`script(0)` in `tests/spirit_orrery.rs` runs the committed `worlds/spirits/orrery/orrery.wasm` on the native host with a manual clock:

- **Frames:** 700 calls to `frame()`. The clock advances by the cube's repeating 7-step pattern of 16.667, 16.666, 8, 33.334, 16.667, 25 and 4 ms. One 300 ms hitch at frame 333 is clamped to 250 ms, and 11 owed ticks are then dropped by the catch-up limit.
- **Direct ticks:** `tick()` is also called after every 50th frame (14 extra ticks).
- **Input:** HID codes and pointer events, pushed before the frame.

  | frames | events | what it exercises |
  |---|---|---|
  | 10–90 | W held | walking along heading 0 (−Z) |
  | 99–121 | primary drag, 200 px right | orbit: yaw −1 rad, which changes the quantized heading |
  | 130–300 | Shift + W, then + D from 220 | running along the new heading, then diagonally |
  | 310–360 | wheel +20 lines per frame | log zoom out to the 10^10 m limit |
  | 370 | G | top-down God view |
  | 399–421 | secondary drag, 300 px left | pan the focus across sectors, which stops following |
  | 430 | F | follow the avatar again |
  | 440–470 | wheel −40 lines per frame | zoom in to the 1 m limit |
  | 480–560 | A held | strafe left |
  | 560–600 | S held, then focus lost at 600 | walking back; losing focus releases the keys |

The same final hash is required in each of these cases:

- **`o03`:** render denied (`CAPABILITY_DENIED`) or unavailable (`RESOURCE_UNAVAILABLE`). The input log is identical too.
- **`o04`:** headless native replay of the guest's `VCIL` v2 log through `orrery_spirit::replay` (wasm32 and x86-64 agree bit for bit). Also an in-guest replay: a fresh instance, `set_replay` with the log, then `tick()` with no input.
- **`o05`:** `snapshot` at tick 739, then `restore` into a fresh instance. Both continue for 200 identical ticks and match. The restored instance's log, which restarts after `restore`, replays from the snapshot to the same hash.
- **`o06`:** three variants add `set_focus` and `inspect` calls, wheel zoom, God-view toggles, pitch drags while walking, yaw drags out and back while standing, and free orbiting after the last step. The view matrices differ, but the hash and the input log do not.

As a control, `o06` drops the orbit at frames 99–121. The run then goes along heading 0 and the hash differs: the camera heading steers authoritative movement only through the logged `Move` command.

`o02` also checks every packet. The host recorded each one, so each passed full validation. Each packet holds 1,025 spatial items (every kind except the 39 frame entities) and 2 lights, and the mesh and material handle families are checked. The camera sector follows the eye across sectors, and the avatar sits 0.5 m above the ground.

The hash depends only on the kernel and the orrery's manifest, systems and input mapping. It does not depend on the wasm bytes. To regenerate, run `WORLD_KERNEL_BLESS=1 cargo test --test spirit_orrery o02 o07` in `worlds/host/native`. Do this only when the kernel version, the orrery world, the input mapping or the InspectorFrame layout changes. The inspector golden also depends on the camera's default pose (it is in the header).
