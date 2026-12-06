# Sprout Spirit (`sprout.wasm`)

A visitor's secret 32-byte seed grows a unique gold mycelial network. The seed arrives as world input. On the next tick a spore germinates and sends out 1 to 7 arms. The arms curl, branch and slow down, and the network settles within six seconds. Every host that runs the same session reaches the same state hash: the native host, `vudo run` and `vudo test`, the browser host, and a nexus node. imagine.univrs.io uses this to show "Your Spirit is born" next to the matching node run.

The Spirit uses neither the world kernel nor the Spirit runtime. Its state is a node array, and the kernel's per-tick full-state hash would cost far more than the fuel budget allows. It keeps the `world.core.v1` export convention and the state hash mechanism of the kernel and `hello-dol`: SHA-256 over the kernel's state domain tag and sprout's own record (see "State hash").

## Artifact

| | |
|---|---|
| File | `worlds/spirits/sprout/sprout.wasm` (committed, 53,639 bytes) |
| SHA-256 | `b34f53ce7a51f6b5301fa17e6e9f5fe173afb80d7ad9884cdae7a3d959d799d3` |
| Toolchain | Rust 1.99.1, `wasm32-unknown-unknown` (pinned in `rust-toolchain.toml`) |
| Imports | `host_time_monotonic_us`, `host_input_poll` (`vudo_world_v1`); capabilities `world_time`, `world_input` |
| Arithmetic | Integer and fixed point only. No float runs in the guest. |
| Session | `SPROUT_TICKS` = 360 ticks (6 s at 60 Hz), at most 7.2M fuel on the vudo driver |

## Build

```bash
cd worlds/spirits/sprout
./build.sh          # build, overwrite sprout.wasm, print its SHA-256
./build.sh --check  # rebuild and fail if it differs from the committed sprout.wasm
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

The build is reproducible in the same way as the cube's (cube README, "Reproducible build"). The bytes above were rebuilt identically from a copy of `worlds/` under `/tmp`. Any edit to `src/` changes the bytes, because panic locations carry line numbers. When that happens, rebuild, commit the binary and update the SHA-256 above. An edit that does not change behaviour leaves the goldens unchanged.

## World (`world.dol`, RFC 0004 D0)

[`world.dol`](world.dol) declares the world in DOL:

- the `Node` and `Meta` record shapes;
- the manifest facts: 60 Hz, a 250 ms clamp, 4 catch-up ticks, the exports and the two capability families;
- the limits: 512 nodes and 48 growing tips;
- the seed encoding and the session;
- the growth law, as the ranges the seed picks from;
- eight suggested gold palettes.

`build.rs` parses it with `metadol` through `../world-dol` and writes the consts to `$OUT_DIR/world_dol.rs`, which `src/lib.rs` includes as `sprout_spirit::world_dol`. `tests/world_dol.rs` checks the compiled values, the malformed-file errors, and that `seed-script.mjs` agrees with the seed and session tables.

## Seed input (`seed-script.mjs`, format version 1)

`seed-script.mjs` is a dependency-free ES module for browsers and Node:

```js
import { seedScript, SPROUT_TICKS, SPROUT_FORMAT_VERSION } from './seed-script.mjs';
const script = seedScript('<64 hex digits>');   // vudo-world-script/1 JSON
```

The same JSON is accepted by `vudo test`, `vudo run --script`, the browser host, and a nexus node (`POST /api/spirits` with `"kind": "world"` and `"script"`).

- **Steps.** The session has `SPROUT_TICKS + 1` = 361 steps, each with `dt_us = 16667`.
- **Seed events.** Step 0 carries four `key_down` events (kind 1) with `code = 0x5EED0000 + p`, for `p` = 0..3. Event `p` holds seed bytes `8p..8p+3` as the little-endian i32 `x` and bytes `8p+4..8p+7` as the little-endian i32 `y`. `modifiers` is 0.
- **Real keys.** HID keyboard codes are at most 0xFFFF, so a real key can never look like a seed part. The guest ignores every other event.
- **Timing.** The first `frame()` starts the guest clock and polls the seed. Every later frame runs exactly one tick. 16667 µs × 60 is 1,000,020 accumulator units, and the 20-unit remainder never adds up to an extra tick in one session.
- **Germination.** Tick 1 commits the seed and germinates the spore. The session ends on tick 360.

Seed rules:

- The parts may arrive in any order and across several polls. The tick after the last part arrives commits the seed.
- A world is seeded once. Later seed events are ignored.
- Without the seed (no input, or input denied) the world stays unseeded and only ticks.

## Exports

| export | signature | meaning |
|---|---|---|
| `memory` | memory | linear memory |
| `init` | `() -> i32` | Creates the unseeded world at tick 0. Reads neither the clock nor input. A second call returns −2. |
| `tick` | `() -> i32` | Polls input, then runs one tick. Returns −6 before `init`. |
| `frame` | `() -> i32` | Polls input, then runs the RFC 0003 §3.5 loop on `host_time_monotonic_us`: the first frame only starts the clock, a frame is clamped to 250 ms, at most 4 ticks run, and owed whole ticks beyond that are dropped. Without a clock it runs no tick. |
| `state_hash_ptr` | `() -> i32` | Pointer to the 32-byte committed state hash; 0 before `init` |
| `world_tick` | `() -> i64` | Committed tick; −1 before `init` |
| `state_bytes_ptr`, `state_bytes_len` | `() -> i32` | The hashed bytes (tag, 0x00, body), an oracle for hosts and tests |
| `sprout_nodes_ptr`, `sprout_nodes_count` | `() -> i32` | The node records, in birth order |
| `sprout_meta_ptr` | `() -> i32` | The 16-byte meta record |

Pointers stay valid until the next call into the guest. Read them right away. Exports must not be re-entered.

### Node record (16 bytes, little-endian, at most 512)

| offset | type | field |
|---|---|---|
| 0 | i32 | `x`, Q16.16 world space, −1.0..1.0 (the disc of radius 0.94 around the origin) |
| 4 | i32 | `y`, same |
| 8 | u16 | `parent`, 0xFFFF for the spore (node 0) |
| 10 | u16 | `birth_tick`, the world tick it appeared on |
| 12 | u8 | `generation`: 0 spore, 1 arm, +1 per branch |
| 13 | u8 | `flags`: bit 0 = a growing tip sits on this node |
| 14 | u16 | reserved, 0 |

Nodes are only ever appended, and every parent comes before its children. The only field that changes after birth is `flags` bit 0. It is set while a tip grows from the node and cleared when the tip moves on or stops. In the settled network every flag is 0. A renderer draws a line from each node to its parent. For "alive" growth it can animate by `birth_tick` and mark flagged nodes as glowing tips.

### Meta record (16 bytes)

| offset | type | field |
|---|---|---|
| 0 | u8 | `palette`, 0–7 (`world.dol` `sprout.look` suggests one gold per index) |
| 1 | u8 | `arms`, 1–7 |
| 2 | u8 | `symmetry`: the rotational symmetry order, which divides `arms`. It equals `arms` for a mandala and is 1 when every arm grows its own way. |
| 3 | u8 | reserved, 0 |
| 4 | u32 | `seed_tag`, the first 4 seed bytes as a little-endian u32 |
| 8 | 8 bytes | reserved, 0 |

The whole record is zero until the seed is committed.

## Growth (`src/grow.rs`)

The seed drives splitmix64, which picks the parameters:

- the number of arms (weighted toward 3–6) and the symmetry. About 40 % of multi-arm seeds are mandalas, and 4 and 6 arms may also grow in symmetric halves or thirds;
- the palette and the base heading;
- the reach, node spacing, steady curl, random wander, branch angle, rhythm (every n-th node may branch) and branch chance;
- the speed and life of a branch relative to its parent, whether branches curl the same way or the other way, the deepest generation, and a heartbeat pulse.

Fewer arms get denser, faster and longer-lived branches, so a lone arm fills the space. Its spore sits behind the centre so the network is centred.

Each tick, every tip does the following:

1. Its curl relaxes toward its bias and wanders randomly. It turns by that curl and moves `v0 · ease · pulse`, where `ease = (e² + 3e)/4` and `e = (345 − age)/345`. Growth is fast at first, then slower, and stops by age 345.
2. Each `seg` of distance it lays a node. Some nodes branch at the branch angle, and the parent is deflected the other way.

A tip stops beyond radius 0.94, below the minimum speed, when its life runs out, or when its arm's node budget is spent.

Budgets:

- Each arm owns `511 / arms` nodes and `48 / arms` tips. One arm can never starve another, and the arms of a mandala stay exact rotated copies.
- A branch is born only if its projected nodes fit the arm's budget next to the projected nodes of the arm's live tips. Growth therefore never runs out mid-session.

All positions are Q8.24 inside the guest. Sine and cosine come from a quarter-wave table that an integer Taylor series builds at compile time.

## State hash

`state_hash = SHA-256(state bytes)`. The state bytes are laid out like the kernel's `world_hash` v1 (RFC 0003 §8.4) and like `hello-dol`'s record: `"vudo.world.state.v1"`, then `0x00`, then sprout's own body. All integers are little-endian.

| offset | bytes | field |
|---|---|---|
| 0 | 19 | `vudo.world.state.v1` |
| 19 | 1 | `0x00` |
| 20 | 4 | `SPRT` |
| 24 | 2 + 2 | major 1, minor 0 |
| 28 | 8 | tick |
| 36 | 8 | seed tick (0 = unseeded) |
| 44 | 32 | seed (zero while unseeded) |
| 76 | 16 | meta record |
| 92 | 4 | node count |
| 96 | 4 | tip count |
| 100 | 14 + 2 | nodes laid per arm (7 × u16), 2 bytes of zero padding |
| 116 | 16 × nodes | the node records |
| … | 44 × tips | growing tips: x, y, heading, curl, bias, v0, dist, rng, life (u32 each), head, steps (u16), arm, generation (u8), 2 bytes zero |

The parameters are a pure function of the seed, so the seed stands for them in the hash.

The state changes only in ticks. The guest hashes when a host first asks for the hash after a tick, so the fuel of a session does not depend on how often a host reads it. Hosts see the same value either way.

- An unseeded world hashes differently from every seeded one, because the seed tick differs.
- Two different seeds give different hashes: the seed itself is part of the body.

## Goldens

`tests/goldens.json` lists the seeds. Their sessions are committed as `tests/<name>.script.json`; `node tests/gen-scripts.mjs --check` checks that these equal `seedScript(seed)`. `vudo.toml` pins the same values for `vudo test`.

| name | seed | arms / symmetry / palette | nodes | tick | state hash | fuel (vudo driver) |
|---|---|---|---|---|---|---|
| zero | `00…00` | 4 / 1 / 7 | 383 | 360 | `954484328eef0a91170429b84af6c1a3dfc37cc1d62fff24ccc74671cf890117` | 4,252,551 |
| ramp | `000102…1e1f` | 6 / 1 / 2 | 492 | 360 | `081d3c56ca01b2e4015ce56da0b72ad48f0d03c453ed04a2978d293fe9f1ecd8` | 5,212,481 |
| random-mandala | `d6e4dcb9…98b86f` | 4 / 4 / 4 | 509 | 360 | `486f7a78b08f191b052bcedfd295491a1701ecb3a60f9f96ce23a29aae9c12ad` | 4,192,765 |
| random-lone | `e2e77d8a…cb6054` | 1 / 1 / 1 | 301 | 360 | `3ce01362ec42839fdbd17428295085b1832360af0a8c7c32302efebbcbe3411b` | 4,815,773 |
| unseeded, `init` + `tick()` × 600 | none | 0 / 0 / 0 | 0 | 600 | `7f2e045ebc513e85308d5addbae5843f7c7ffe924ef532c9fe44a08876c56d5f` | 127,428 |

Fuel is the whole session (`init`, 361 frames and the hash) as `vudo run` reports it. Over 520 random seeds the median was about 5.1M and the maximum 7.14M. The tips cap (48) bounds the worst case. Nodes cap a run at 50M.

## Tests

| where | command | checks |
|---|---|---|
| this crate | `cargo test` | trig table, seed encoding, frame loop, seed commit rules, input buffer growth, hash caching, network invariants over 48 seeds, arm, palette and symmetry coverage, mandala symmetry, determinism, `world.dol` drift |
| native host | `cargo test --test spirit_sprout` in `worlds/host/native` | imports and exports against the ABI TOML and `world.dol`; every golden on the reference host under 10M fuel; the rlib reaches the same hash; negative oracles (a wrong hash or tick fails, one-bit seed flips never collide, unseeded differs); hash = SHA-256 of the state bytes; record layout; input denied stays unseeded |
| vudo CLI | `vudo test` in this directory | the `[[test.golden]]` set |
| browser host | `node tests/browser-host.mjs --vudo <univrs/vudo checkout>` | every golden through `demos/_shared/vudo-host.js` + `spirit-run.js`, driven like `demos/cube/run.mjs`; `seedScript` equals the committed scripts; headless replay of the host-input log; node and meta records; negative oracles |

## Preview

```bash
node preview.mjs --png <seedHex>...   # or: node preview.mjs --random 6
```

The script runs `sprout.wasm` on a minimal clock-and-input host shim through `seedScript(seed)`. It writes the settled network to `/tmp/sprout-preview-<first 8 hex digits>.svg`, plus a `.png` with `--png`.
