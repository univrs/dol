# Orrery Spirit (`orrery.wasm`)

RFC 0003 Phase P5, "Spatial: sectors, transforms, movement". This is the God's-eye showcase world: a seeded star system built as a fixed-point transform hierarchy that spans sectors out to 1.3·10^9 m, with an avatar walking on a ground patch, and a camera that zooms from 1 m to 10^10 m without jitter. It runs on the shared Spirit runtime (`../runtime`, whose README covers the exports, the log and the InspectorFrame) and on the kernel's spatial extension (`worlds/kernel/SPEC.md` §10).

`worlds/host/native/tests/spirit_orrery.rs` checks it against the committed binary. The goldens are in `worlds/conformance/spirit_orrery/`.

## Artifact

| | |
|---|---|
| File | `worlds/spirits/orrery/orrery.wasm` (committed) |
| SHA-256 | `c2b3bf0ef9848ad76caf9394448132f9235cb14146919a43012c7090a9dfaf89` |
| Toolchain | Rust 1.99.1, `wasm32-unknown-unknown` (pinned in `rust-toolchain.toml`) |
| Imports | the six `vudo_world_v1` calls of the runtime (time, input poll, surface info, create mesh, create material, submit) |
| Exports | the 18 `world.core.v1` exports of `export_spirit!`, including the optional `world_id_ptr` (runtime README) |
| Log | `VCIL` v2 |

```bash
cd worlds/spirits/orrery
./build.sh          # build, overwrite orrery.wasm, print its SHA-256
./build.sh --check  # CI drift check
```

## World definition (`world.dol`, RFC 0004 D0)

The world is declared in DOL in [`world.dol`](world.dol): the component shapes (`Spatial`, `TransformA`, `WorldPosA`, `QuatA`, `Planet`), the manifest facts (name and version from the `module` header, 60 Hz, catch-up, seed, hierarchy depth, the exports and the capability families), the budgets, the kinds and fixed entities, avatar speeds, the ground patch, the star, the planet catalogue, the belt, and the look (colours, materials, lights, mesh detail, camera start). `build.rs` parses it with `metadol` through `../world-dol` and writes the consts to `$OUT_DIR/world_dol.rs`, which `src/lib.rs` includes as `orrery_spirit::world_dol`. `src/world.rs` is the genesis algorithm and reads every number it uses from there. A malformed `world.dol` fails the build with `world.dol:<line>:<column>: <problem>`.

`tests/world_dol.rs` compares the manifest, the catalogue and the spawned system with a fresh parse of `world.dol`, and checks the malformed-file errors. `worlds/host/native/tests/spirit_orrery.rs` (`o01`) checks the declared exports and capability families against `orrery.wasm`. The build-dependency uses the published `dol = "=0.8.3"` parser, so the build stays independent of the checkout path (cube README, "Reproducible build").

## World (`src/world.rs`)

The manifest is `spirit.orrery`: Profile A, 60 Hz, catch-up 4, 16 pages, persistent and simulation arenas of 294,912 bytes each, frame arena 81,920. Limits are max_entities 1536, max_components 4608, max_render_items 1536, max_lights 4 and fuel 8192 per tick. The seed is `0x0DDE5EED00000005`. The spatial extension is on, with `max_hierarchy_depth` 8.

Systems are `command_system()`, `spatial_systems()` (spin, then HierarchyPropagation), and `orrery.presim.genesis`. Genesis runs in PreSimulation on tick 1 only and builds the whole system from the world RNG, at 1 fuel per entity. Tick 1's log record is `none`.

| index | kind | entity |
|---|---|---|
| 0 | 6 ground | root, a 64 m patch centred at (512 m, −20,480 m, 70,000 m). x = 512 m is exactly a sector tie, so it normalizes to sector 1, local −512 m. |
| 1 | 5 avatar | root, 0.5 m above the ground centre; walks with `Move` |
| 2 | 1 star | root at the origin, radius 30 km, spins |
| … | per planet | **tilt** (7, inclination about +X) → **orbit pivot** (7, spins at the orbital rate, seeded phase) → **planet** (2, at the orbit radius along the pivot's +X, scaled to its radius, own spin) |
| … | per moon | **moon pivot** (7, child of the planet, spin = moon rate − planet spin) → **moon** (3). The offset and size are stored in planet radii, so the planet's scale carries them. |
| … | belt | tilt (7) → 8 band pivots (7; inner bands are faster) → 125 asteroids each (4: seeded radius 2.2–2.9·10^8 m, angle, height ±1,500 km, size 150–900 m, tumble) |

That makes 1,064 entities: 8 planets (orbits 2·10^7 to 1.3·10^9 m), 14 moons, 1,000 asteroids and 39 invisible frames. Orbits are parent rotation plus child offset, and every global transform is the exact §10.6 composition. Nothing is integrated, so an orbit cannot drift.

## Controls

| input | effect |
|---|---|
| W/↑, S/↓, A/←, D/→ | walk relative to the camera's quantized heading (2^16 units per turn), 0.1 m per tick |
| Shift | run, 0.4 m per tick |
| wheel | logarithmic zoom, 1.1× per line, 1 m to 10^10 m |
| primary drag | orbit (yaw/pitch) |
| secondary drag | pan the focus across sectors with integer sector math; stops following |
| F | follow the avatar |
| G | toggle the top-down God view |
| `set_focus(index, gen)` | follow any spatial entity (`0xFFFFFFFF, 0` clears) |

Each tick, held movement keys become `LogRecord::moving(tick, avatar, heading, intent, speed)`, which maps to the kernel command `Move`. With no movement keys the record is `none`. Camera input alone never changes the log or the hash, but the heading in effect while walking does: it is part of the command. Space is not bound.

## Presentation

- **Camera** (`godcam`): the eye is `focus + distance · back`, normalized into a sector. That sector is the packet's `camera_sector`, so every translation is small at any distance. Near plane = 0.002 × distance, and the far plane covers the compressed image of 10^25 m.
- **Spatial items:** every non-frame kind is drawn. The size floor is 0.0015 × eye distance, so far bodies stay visible from a God's-eye zoom. Distance compression starts beyond `max(1 km, 8 × distance)`.
- **Meshes:** an icosphere (3 subdivisions) for the star, planets and moons; an icosphere (1) for asteroids; a cube for the avatar; a quad for the ground.
- **Colours by kind** (Univrs palette): star `#f4d77c`, planet `#3c8c8c`, moon `#f3ecd8`, asteroid `#b9a06c`, avatar `#e8c25a`, ground `#143c3c`.
- **Lights:** the star is a point light. Its position is sector-relative and compressed like the bodies. A dim fill directional light is also added.

## Tests

`cargo test -p orrery-spirit` (from `worlds/`) covers genesis counts and distances, camera-relative quantized walking plus replay, key cancelling, focus and God view, and the inspector. Native host: `cargo test --test spirit_orrery` in `worlds/host/native`.
