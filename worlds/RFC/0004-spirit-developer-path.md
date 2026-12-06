> **RFC 0004** · Version 0.1.0 · Status: Accepted 2026-12-05 (joint: univrs-dol/vudo session + univrs-network session); living document, steps updated as they land · Builds on RFC 0003 (0.2.2)

# Spirit Developer Path: `.dol` → `vudo` → local / browser → marketplace → nexus

## 0. Goal

A creator writes a world in DOL and gets it running, published and playable without knowing the internals:

```
vudo new my-world --template world   # scaffolds vudo.toml, src/world.dol (+ src/main.dol)
vudo check                           # parse + typecheck + ABI/manifest validation
vudo build                           # → my-world.wasm + emitter report
vudo test                            # real: replay, golden hash, packet validity
vudo run --ticks 600                 # headless; prints the committed state hash
vudo serve                           # localhost player: renderer, HUD, replay, inspector
vudo publish                         # sign + publish to the node in vudo.toml
# → playable at vudo.univrs.io/play/<author>/my-world@0.1.0, listed in the Imaginarium,
#   summonable on nexus.univrs.io
```

Every command reads one project file, `vudo.toml` (§4 C2). "As easy as clicking buttons or handing vudo a config file" is the acceptance bar.

## 1. Gap map (2026-12-05, ground truth)

| # | Stage | Today | Gap |
|---|---|---|---|
| 1 | Author `.dol` | `gen`, `law`/`rule`, `system`, `evo`, `const`; `dol-check --typecheck` | No world `.dol` exists; cube and orrery are Rust (Track A) |
| 2 | `.dol` → `.wasm` (Track B, direct) | `vudo build` compiles `src/main.dol` with dol **0.8.2** to the legacy `vudo` ABI | Cannot import `vudo_world_v1` (`src/wasm/host_abi.rs:15`, `compiler.rs:1869`). `i32` lowered to `i64` (`compiler.rs:2247`). No raw memory, no buffer pointers, no fixed arrays or static tables. No shifts or bit ops (`>>` lexes as compose). 64 KB never-freeing heap (B3, item 7). Invalid modules return `Ok` (B7) |
| 3 | `.dol` → Rust (`dol-build`) | Emits a wasm-bindgen crate | Generated Rust often does not compile; field types dropped; `system`/`rule`/`evo` become stubs; all 9 tests `#[ignore]` |
| 4 | `vudo run` | One export, one call; VM links both ABIs | No frame loop; `world_*` capabilities rejected by the CLI; `Sandbox` hides `HostState::world`; `vudo test` is fake; `vudo search` hard-coded |
| 5 | Browser | `univrs-vudo/demos/_shared` (host, WebGPU/WebGL2, inspector, timeline) | Static demos only; no `vudo serve`; no player that loads an arbitrary package |
| 6 | Package / publish | `SignedPackage` (manifest + wasm + Ed25519/SHA-256); publish/summon client on the unmerged H2d-3 branch | Manifest has no world capabilities, ABI or exports fields; CLI has no auth for the nexus gate |
| 7 | nexus.univrs.io | mycelial-node `spirit_host`: signed content-addressed store, DHT names, `POST /api/spirits`; live, empty, Basic auth | One-shot invoke only (`main` once, fuel-billed); node vudo_vm pinned at `fb1b7b20`, before the world ABI; no public read path or CORS; no listing UI or search. See §1.1 |
| 8 | Imaginarium | Design only (`nexus/Phases5_8/VUDO-PLATFORM-ARCHITECTURE.md:662-960`) | Everything; creators are not paid (only node fuel is metered) |

### 1.1 Stage 7: verified facts (univrs-network session, 2026-12-05)

- **The node VM can be updated without code changes** (done in N1). The node pins vudo `fb1b7b20`. vudo main `9af1567` is 8 PRs ahead and includes the world ABI (vudo #12, #14). A throwaway build against `9af1567` compiled unchanged and passed all 83 spirit-host tests. wasmtime is 27 on both sides. Legacy `vudo` imports are unchanged, so existing Spirits are unaffected.
- **The manifest is the upstream blocker.** The VM has 8 World* `CapabilityType`s, but the `spirit_runtime` manifest `Capability` enum has none. The network maps manifest capabilities to VM capabilities with an exhaustive match (`spirit_host/mod.rs:1042`), so adding the variants in D1a forces N2 at compile time.
- **Nodes cannot run world Spirits.** The host calls `main` once under a fuel budget. World Spirits need `init`, then `tick`/`frame` on a host-driven 60 Hz loop.
- **Production state (after N2).** Nodes run network main `1b2f5f2`, tagged `prod-2026-12-05-n2`; binary sha256 `8021e127…fecac3`, built `--locked --release --features spirit-host`; vudo `63c3b6d` (D1a), dol `=0.8.3`. Rollback points: `prod-2026-12-05-n1` → `7ea00ac`, `prod-2026-12-05` → `cc0ab39`. All 4 nodes are in a full mesh.
- **CD is disabled by a guard job (network #48).** The CD path builds images without spirit-host, collides with the ports held by the systemd units, omits `--external-addr`, and overwrites the live nginx config. Re-enabling CD is the last NET step.
- **CORS is already open in the node.** The node's CORS layer is `allow_origin(Any)` (`server/mod.rs:74`). The 401 on `/api/*` comes only from nginx `auth_basic`.
- **Manifest signature coverage.** `Manifest::content_hash()` is what the author's Ed25519 signature covers. It hashes only name, version, author, description, capabilities and resources. It does **not** cover pricing, license, repository or dependencies. The node bills from `manifest.pricing` (`spirit_host/mod.rs:461`), so pricing is unsigned today. This is pre-existing and blocks creator payment (see C1).
- **Old nodes fail closed on world packages.**
  - `Manifest` has no `deny_unknown_fields`, so unknown optional fields still deserialize.
  - A new `Capability` variant fails to deserialize, so an old node rejects the package.
  - New fields in `content_hash` break signature checks on old nodes, which also rejects the package.
  - All four nodes are ours, so N1 + N2 covers the rollout.
- **nginx config has no content drift.** The live `~/nexus-nginx.conf` was byte-identical to `nginx/nexus.conf`; only the filename differs (the guarded `cd.yml` writes `~/nexus.conf`). (Corrected by NET 2026-12-05.)
- **Version facts.**
  - The World Kernel (dol #61, #63–#65) landed on dol `main` after the 0.8.3 release.
  - D2/D3 compiler work ships in a later release (0.8.4 or 0.9), not 0.8.3.
  - The network's dol git pin `9c3bf6bb` is effectively 0.8.3. Switching to `dol = "=0.8.3"` is cleanup only.

## 2. Principles

1. Every step is one PR in one repo, ends with a browser demo where it applies, and adds to the demos CI gate (`univrs-vudo/demos/test-all.mjs`).
2. Track A (Rust) remains the reference oracle (RFC 0003 §19.4). Track B (DOL direct) is conformant only when it reproduces Track A golden hashes.
3. Contracts (§4) are agreed before either side builds against them, and are versioned like the ABI.
4. The step-by-step guide (§6) is written as each step lands and verified by running it, never ahead of reality.
5. **One world driver.** The world lifecycle loop (`init`, `tick`/`frame`, replay, state hash, snapshot) is implemented once, in univrs-vudo (`vudo_vm` or `spirit_runtime`). `vudo run`, `vudo serve` and mycelial-node all call it. No second loop exists in univrs-network.
6. **Rendering-off determinism is the cross-host oracle.** The state hash is independent of rendering (RFC 0003 §21.1 item 10; demos prove it). A headless node can verify a browser session and vice versa. This is the basis for metering and result verification on the mesh.

## 3. Steps and owners

Owners: **DV** = univrs-dol / univrs-vudo / vudo.univrs.io session; **NET** = univrs-network session (confirmed 2026-12-05).

Dependency order: `D0 ∥ D1a ∥ N1` → `D1b ∥ N2` → `D1c`, `N3` → `N4`, `D4c` → `N5/D5`; `D2 → D3` run as the parallel language track.

| Step | Owner | Deliverable | Exit / demo |
|---|---|---|---|
| D0 ✅ | DV | Merged 2026-12-05 (dol #68 → `420e819`). `world.dol` for cube and orrery (components, laws, manifest, tables); `build.rs` reads it via `metadol` and generates Rust consts. DOL becomes the world definition today, with no compiler changes | Same golden hashes; demos show the `.dol` source |
| D1a ✅ | DV | Merged 2026-12-05 (vudo #18 → `63c3b6d`). vudo CLI: dol 0.8.3; world capabilities in manifest and CLI; `Sandbox` world accessor | `vudo run --capabilities world_render` accepted |
| D1b ✅ | DV | Merged 2026-12-05 (vudo #20 → `9f229ed`); shared driver `vudo_vm::world::driver::WorldDriver`. `vudo new --template world`; `vudo run` world mode (`init` + frames/ticks, hash, `--replay`); real `vudo test` | Headless hash equals golden |
| D1c ✅ | DV | Merged 2026-12-06 (vudo #23 → `c70415b`). `vudo serve`: embedded browser player for the built wasm | Local play with HUD and replay |
| D2 ✅ | DV | Merged 2026-12-06 (dol #77, #79–#83 → `16edcca`): world_v1 import table checked against the TOML, exact i32 at the export boundary (B5), `mem_load_*`/`mem_store_*`/`mem_alloc` intrinsics, `mem_static` region + configurable memory (B3), wasmparser validation of every module (B7). Exit met: `worlds/spirits/hello-dol/hello.dol` → `hello.wasm` runs in the native host and `vudo run` with pinned hashes (600 ticks: `4a077a2d…`). Compiler PRs: (1) `vudo_world_v1` import table, (2) exact `i32` at the boundary, (3) raw memory intrinsics, (4) reserved static region + B3, (5) output validation (B7) | `hello.dol` world runs in `vudo run`, `vudo serve`, native host; new demo |
| D3 | DV | Remaining after D2: fixed arrays/arenas and frame-arena reclaiming; u16/u32 and 32-bit wrap inside functions, `as` casts; shift/bit ops (or a hash import, pending ABI decision); f32 (B4); if/else-both-return (B6); export visibility; emitter report (B8); AST emitter gaps (float unary minus, `let` in `if`, untyped float `let`, non-void calls as statements); memory pages in CLI/`vudo.toml`. Original scope: RFC 0003 §25 P0: fixed arrays/arenas, u16/u32, f32 stores, shift/bit ops (or hash import, an ABI decision), configurable memory, export visibility, emitter report (B8) | Cube in DOL reproduces the Rust cube golden hash |
| N1 ✅ | NET | Merged and deployed 2026-12-05 (network #50 → `7ea00ac`, tag `prod-2026-12-05-n1`). Bump mycelial-node vudo `fb1b7b20` → `9af1567`, dev-dep `dol = "=0.8.3"`; redeploy (B-006 method) and tag. No dependency | + `vudo_world_v1` guest links in the node VM. − With no world grant, world calls return CAPABILITY_DENIED; legacy Spirits are unchanged |
| N2 ✅ | NET | Merged and deployed 2026-12-05 (network #51 → `1b2f5f2`, tag `prod-2026-12-05-n2`, pinned to vudo `63c3b6d`); the C4 422 responses are live on all nodes. Map World* manifest capabilities; ABI and exports fields in deploy validation. Depends on D1a | A world grant takes effect; an unknown ABI is rejected |
| N3 ✅ | NET | Deployed and merged 2026-12-05 (network #49 → main `de7d748`; live config byte-identical to the repo). Public read-only `GET /api/packages*` with CORS for vudo.univrs.io; writes stay authenticated. Approved by user 2026-12-05 | Unauthenticated GET → 200 + CORS; unauthenticated POST → 401 |
| N4 ✅ | NET | Live 2026-12-05 (tag `prod-2026-12-05-n4` → `bc46a96`); self-announce `prod-2026-12-05-n4b` → `7675f58` (network #54). Client: `vudo summon --ticks|--script [--golden|--expect-hash] [--local-check]` (vudo #27 → `7035c8c`). Fuel: a run's budget is min(request, signed `resources.fuel`), default 1M, cap 50M; cube ≈ 259k init + ≈ 39.4k/tick (25.2M script). Headless world instances on nodes using the shared driver (§2.5): `init` + `tick`×N, state hash, fuel billed per tick, render Unavailable. Depends on D1b | Vendored `cube.wasm` + scripted input reaches golden `b4bffdcb…` at tick 634 **on a node** |
| D4c ✅ | DV | Merged 2026-12-06: CLI publish/fetch/summon (vudo #22 → `045b15b`), `/play` verified player (vudo.univrs.io #18 → `598f567`, live). First live publish: `first-world@0.1.0`, content hash `f94002ad…`, played VERIFIED at vudo.univrs.io/play. Browser player verifies `SignedPackage` in JS and plays by hash or name at `vudo.univrs.io/play/…`; merge H2d-3 publish/summon with auth. Depends on N3 | Publish from CLI, play from URL |
| N5a | NET | **Workload visibility** (network #56, pending): `GET /api/spirits` items gain kind, package_hash, progress; WS `spirit_progress` every 60 ticks; nexus dashboard "Spirits" panel (name@version, hash, kind, lifecycle, progress, tick, state hash, fuel, credits). Requested by the user 2026-12-06 | Running a Spirit on nexus shows as a live workload on the dashboard |
| N5b | NET | **nexus admin portal** (requested by the user 2026-12-06): cluster-wide view of all nodes (health, version/tag, binary sha, uptime, peers and mesh links, CPU/memory/disk, store size); workloads across the cluster with history that survives restarts; metrics over time (runs, fuel/credits, failures by reason, publish/fetch/resolve rates and 429s, gossip/DHT health); package store and announced catalog per node; auth-gated, audited admin tools (stop/clean instances, re-announce, unlist/remove packages, node identity, drain/restart, credit balances). Admin endpoints separate from the public C3 reads; security design needs user approval | An admin sees and manages everything running on the cluster from nexus.univrs.io |
| N5 / D5 | NET + DV | Imaginarium MVP: listing and search API plus dashboard (NET); listing UI reusing the demo catalog model (DV) | Publish → listed → play / summon |
| D6 | NET + DV | Later: server-authoritative worlds streamed to clients, creator credits, signed settlement | — |

## 4. Contracts (proposals, to be agreed)

- **C1: world Spirit manifest.** Extend `spirit_runtime::Manifest` with optional fields:
  - `abi = "vudo_world_v1"`, where legacy is `"vudo"`.
  - `[world] exports = [...]`, `fixed_hz = 60`.
  - `world_*` capabilities, matching VM `CapabilityType` World* variants.
  - `[presentation] summary, tags, thumbnail`, mirroring `demos/demo.schema.json`.

  **Signing rule (blocking).** Every new field must enter `content_hash()` using the `resources` pattern, where an absent field leaves the hash unchanged so existing signatures still verify. Otherwise a relay or host could alter `abi`, `exports` or `fixed_hz` without breaking the signature. `pricing` moves into the hash the same way. Because `pricing` is currently a non-optional `#[serde(default)]` field with non-zero defaults, it becomes `Option<PricingModel>` (absent ⇒ not hashed; effective price = `unwrap_or_default()` at use). Otherwise every pre-D1a signature would break. A golden test pins the hash of a manifest with no `pricing` key to the pre-D1a value. The node side adapts in N2.

  **Encoding (implemented in D1a, univrs/vudo #18).** If `abi`, `pricing`, `world` and `presentation` are all absent, the legacy preimage is used byte for byte (pinned by goldens). Otherwise the hash is SHA-256 over the tag `0xFF "vudo.manifest.content.v2" 0x00` followed by every field, length-prefixed (u64 LE lengths/counts, 0/1 option bytes, LE integers). Plain appends were rejected as forgeable: an appended segment could be moved into the unprefixed `description`. The layout is documented on `spirit_runtime::CONTENT_HASH_V2_TAG`. Manifests signed before D1a with an explicit `[pricing]` table must be re-signed.

  Capability names must match the VM's `CapabilityType` World* names exactly: `world_time`, `world_input`, `world_render`, `world_physics`, `world_asset`, `world_storage`, `world_identity`, `world_network`. They are appended at the end of the enum.
- **C2: `vudo.toml` project config.** One file drives every command:
  - `[build] track = "rust" | "dol"`, plus sources.
  - `[run]` / `[serve]`: ticks, capabilities, scripted input.
  - `[test]`: goldens.
  - `[publish]` contains:
    - `node = "https://nexus.univrs.io"`;
    - `auth`, a *reference* to an env var or keyring entry, never an inline secret;
    - an optional `providers`, the peer multiaddrs or IDs to try first (fetch already accepts `from`);
    - an optional `pricing`, which is written into the signed manifest (C1).

    The node takes everything else from the manifest.
  - **Publish auth (decided 2026-12-05: (i) now, (ii) for the marketplace):**
    - (i) Basic auth through an env reference. Works today with no node change.
    - (ii) Self-authenticating publish. `POST /api/packages` already verifies both signatures. The node adds an author-key allowlist and rate limits, and nginx drops auth for that route only. There is no shared secret.

    Proposal: (i) now, (ii) for the marketplace.
- **C3: public package read API. Deployed and merged 2026-12-05 (network #49 → `de7d748`, N3).** Public `GET`/`HEAD`/`OPTIONS` on:
  - `/api/packages/<64-hex>`: raw `SignedPackage` JSON; 404 when not stored on this node
  - `/api/packages/resolve?name=author/name@ver`: 400 on a malformed name
  - `/api/packages/announced`: the minimal D5 listing until N5 adds search
  - `/api/packages`: this node's local package list (removable; flagged in #49)

  CORS: `Access-Control-Allow-Origin` is echoed only for `https://vudo.univrs.io` and `http://localhost` / `http://127.0.0.1` on any port, with `Vary: Origin`. Rate limits return 429: reads 10 r/s per client (burst 20); resolve 1 r/s per client (burst 5) plus a 10 r/s global cap, so **players must cache resolve results**. Writes (`POST /api/packages`, `/api/spirits`) and `GET /api/packages/fetch` stay behind Basic auth; the read-only user gets 403 on publish. Rollback: `~/nexus-nginx.conf.prev-n3`.
- **C4: summon of a world Spirit.** Until N4 lands, a node answers a one-shot invoke of a world Spirit with **422** and the body `{"error":"world_spirit_client_run","abi":"vudo_world_v1"}`. A Spirit counts as a world Spirit when the manifest has `abi == "vudo_world_v1"` or the wasm imports `vudo_world_v1`. After N4, summon gains a deploy mode (`kind: "world"`, ticks, …) that creates a headless instance driven by the shared driver (§2.5). This is additive, not a breaking change. Clients must handle both node generations until N2 is deployed everywhere: a pre-N2 node runs a world guest one-shot (its world calls return -1), while an N2 node answers 422. N2 also answers 422 `{"error":"unsupported_abi","abi":"<value>"}` for an unknown ABI.

## 5. Decisions log

| Date | Decision | By |
|---|---|---|
| 2026-12-05 | Hybrid first (D0/D1) while compiler work (D2/D3) proceeds; Track A stays the oracle | DV + NET |
| 2026-12-05 | One world driver in univrs-vudo, shared by CLI, serve and nodes | NET proposal, DV agreed |
| 2026-12-05 | Rendering-off state hash is the cross-host verification oracle | NET proposal, DV agreed |
| 2026-12-05 | D2/D3 compiler features ship in dol 0.8.4/0.9; 0.8.3 is the current published baseline | NET correction |
| 2026-12-05 | New manifest fields (and `pricing`) are covered by `content_hash` using the `resources` pattern | NET requirement, DV agreed |
| 2026-12-05 | C4 uses 422 `world_spirit_client_run` | NET + DV |
| 2026-12-06 | Optional guest export `world_id_ptr` (32-byte WorldId, RFC 0003 §9.2) in world.core.v1 (dol #78); TOML SHA `f6652fea…` | DV |
| 2026-12-06 | Nexus dashboard shows running Spirits as workloads (N5a) | user |
| 2026-12-06 | DOL state hash: shift/bit operators in DOL (option a), not a host hash import (D3a) | user |
| 2026-12-06 | First live world runs on nexus: cube@0.1.0 → `b4bffdcb…`@634 (21,764,988 fuel) and hello-dol@0.1.0 → `4a077a2d…`@600 (75,955 fuel), both identical to the local run | DV, user-approved |
| 2026-12-05 | Publish auth: (i) Basic auth via env reference now; (ii) self-authenticating author-key publish for the marketplace | user |
| 2026-12-05 | C3 approved and deployed (N3, network #49), incl. `GET /api/packages` | user; NET deployed |
| 2026-12-05 | N1 approved: redeploy nodes once the vudo-bump PR is merged | user |

## 6. Developer guide (grows as steps land)

Each section below is added only after the step it documents has merged and the commands were run verbatim on a clean checkout.

### 6.1 Local: create, build, test and run a world (D0 + D1a + D1b)

Verified 2026-12-05 on a clean machine directory, with vudo installed from git at `9f229ed`.

**Prerequisites.** Rust with `rustup`. The template pins its toolchain (`rust-toolchain.toml`, 1.99.1 with the `wasm32-unknown-unknown` target); rustup installs it on first build.

**Install vudo.**

```
cargo install --git https://github.com/univrs/vudo --rev 9f229ed vudo_cli --locked
```

**Create a world project.**

```
vudo new my-world --template world
cd my-world
```

This scaffolds:

| File | Purpose |
|---|---|
| `world.dol` | The world definition in DOL: module name and version, 60 Hz, exports, capabilities, budgets, component shapes and all content constants. `build.rs` turns it into Rust consts (D0) |
| `src/` | The world's behaviour in Rust (Track A), until the compiler work (D2/D3) lets it move into DOL |
| `manifest.toml` | The Spirit manifest: `abi = "vudo_world_v1"`, `[world]` exports and `fixed_hz`, `world_*` capabilities, `[presentation]` (C1) |
| `vudo.toml` | The project file every command reads (C2): `[build]`, `[run]`, `[[test.golden]]` |
| `tests/session.script.json` | A scripted input session used by `vudo run` and the goldens |

**Build, test, run.**

```
vudo check      # validates the project (full DOL typecheck integration still pending)
vudo build      # cargo → wasm32 → my-world.wasm (≈149 KB)
vudo test       # replays each [[test.golden]] headless; exit 1 on any mismatch
vudo run        # drives the [run] session headless, prints Tick and State hash
vudo run --ticks 600
```

Expected `vudo test` output on the unmodified template:

```
golden scripted-session (script ./tests/session.script.json) ... ok (tick 634, b4bffdcbd52d42c1)
golden idle-600-ticks (init + tick() x 600) ... ok (tick 601, a3c13a1817f94adc)
Test result: ok. 2 passed, 0 failed, 2 total
```

Other `vudo run` sessions: `--frames N`, `--script FILE`, `--replay LOG.vcil`, `--save-log LOG.vcil`, and `--render` to run with rendering on (the state hash must not change).

**Change the world.** Edit a value in `world.dol`, for example `has speed_raw: i32 = 16384` (double the cube's speed), then:

```
vudo build
vudo test           # scripted-session FAILS (the cube moves differently); idle-600-ticks still passes
vudo test --bless   # re-pins the goldens in vudo.toml to the new behaviour
vudo test           # 2 passed
```

A mistake in `world.dol` fails the build with its location, e.g. `world.dol:97:3: cube.motion.speed_raw: expected an integer, found string "fast"`.

**Determinism.** The state hash depends only on the world's rules and input, never on the host or on rendering. The same `.wasm` and input reach the same hash in `vudo run`, in the browser demos, in the native reference host and (after N4) on nexus nodes.

### 6.2 Browser: `vudo serve` (D1c)

```
vudo serve            # http://127.0.0.1:8686/, localhost only; rebuilds stale output
vudo serve --open     # also opens the browser
vudo serve --wasm F   # any world .wasm, no project
```

The page replays every `vudo.toml` session headless (the browser `vudo test`), then plays the first one rendered to a GOLDEN MATCH / MISMATCH badge. PLAY LIVE switches to the real clock and input; DENY RENDER proves the hash is rendering-independent. Assets are the univrs-vudo `demos/_shared` host embedded in the binary (one source of truth, drift-tested).

### 6.3 Publish to nexus (D4c, CLI)

```
vudo keygen                       # once; ~/.config/vudo/keys/default.key (0600), never in a project
# vudo.toml: [publish] node = "https://nexus.univrs.io", auth = { env = "NEXUS_AUTH" }
vudo publish --dry-run            # build + sign → <name>.signed.spirit, sends nothing
export NEXUS_AUTH=user:password   # write account; never in vudo.toml (refused if inline)
vudo publish                      # → content hash, DHT name, play URLs
vudo fetch <hash | author/name@ver>   # public GET + local signature verification
```

### 6.4 Play and share (D4c, browser)

`https://vudo.univrs.io/play/<author>/<name>@<ver>` or `/play/<content hash>`. The page verifies in the browser (package SHA-256, signed-package format, name, Ed25519 manifest signature over the legacy or v2 content hash, Ed25519 WASM signature, `abi = vudo_world_v1`) and refuses to run anything unverified. Only capabilities the signed manifest declares are granted.

Verified live 2026-12-06: `first-world@0.1.0` published from the CLI, fetched and verified by `vudo fetch`, and played VERIFIED on WebGL2 at vudo.univrs.io/play.

User-facing tutorials for §6.1–6.4: [univrs-vudo `docs/tutorials/`](https://github.com/univrs/vudo/tree/main/docs/tutorials).

**Known gap:** nexus omits packages it holds itself from `/api/packages/announced` and from resolve providers (gossipsub never delivers a node's own announce), so the `/play` landing list is empty for packages published to nexus. Fix proposed by NET, pending user go.

**Not yet:** running a world on a node (N4: `vudo summon` with `kind: "world"`), writing world behaviour in DOL (D2/D3), Imaginarium listing and search (N5/D5).
