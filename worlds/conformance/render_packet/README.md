# RenderPacket v1 goldens (P4)

The golden files are lowercase hex with a trailing newline, using the same convention as `world_hash/`.

| File | Content | Checked by |
|---|---|---|
| `small_world_tick3.hex` | Full RenderPacket v1 bytes (408 = 184 + 4 × 48 + 32). Built by `World::build_render_packet` from the kernel fixture world at tick 3: 3 bodies plus 1 ground item, 1 directional light, `frame_id` 42, `camera_sector` (1, 0, −1), alpha 0.25. | `worlds/kernel/tests/render_conformance.rs::r01` |

The scenario is defined in `worlds/kernel/SPEC.md` §9.4. The layout comes from `worlds/abi/vudo-world-v1.toml` (`RenderPacket`, `RenderItem`, `RenderLight`). Test `r02` reads the field offsets from the TOML and checks every field of this packet against them.

The packet is Profile B output. Its floats come from a pinned algorithm (§9.3, f64 intermediate, one rounding to f32), so they are reproducible in Rust on every target. A Track B or browser encoder only has to produce a packet that validates. It does not have to match these bytes, because packets are never hashed. Only the authoritative goldens in `world_hash/`, `world_snapshot/` and `spirit_cube/` are cross-implementation contracts.

To regenerate, run `WORLD_KERNEL_BLESS=1 cargo test --test render_conformance` in `worlds/kernel`. Do this only when the RenderPacket record version changes.
