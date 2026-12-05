> **RFC 0002** · Version 0.2.1 · Status: Draft · Supersedes RFC 0001 (0.1.0) · Superseded by RFC 0003 (0.2.2)

# World Kernel & Multiverse Architecture — RFC 0.2.1 (merged, rebased on DOL v0.8.3)

**Status:** Draft. Supersedes the RFC 0.2.0 merge from 5 Dec 2026.
**Merges:** Plan v1 ("DOL v0.8.3 for a Multiverse of 3D Worlds"), the code review of Plan v1 against the 0.8.3 source, and the ChatGPT RFC "World Kernel & Multiverse Execution Architecture" v0.1.0.
**Baseline:** DOL **0.8.3**. It was tagged on GitHub on 2026-12-04 and published to crates.io on 2026-12-05. The docs.rs build for 0.8.3 failed, so docs.rs still shows 0.8.2 text.
**Conventions:** MUST, SHOULD and MAY follow RFC 2119. Status tags:
- **[0.8.3]** means it ships in the tagged release.
- **[PROPOSED]** means it is not implemented.
- **[VERIFY]** means it is unconfirmed and belongs in Phase 0.

---

## 0. What changed from RFC 0.2.0

The 0.2.0 merge used sources from before the release. It said the latest tag was v0.8.2 and that key fixes existed only on `main`. That is now wrong. Checking it against the v0.8.3 tag (CHANGELOG, `src/wasm/host_abi.rs`, `layout.rs`, `alloc.rs`) gives these changes.

| # | 0.2.0 said | v0.8.3 reality | Effect on this RFC |
|---|---|---|---|
| R1 | No v0.8.3. Target "v0.8.2 + main@commit" | v0.8.3 tagged 2026-12-04, on crates.io 2026-12-05 | Baseline is `dol = "0.8.3"`. Contradiction C10 is closed |
| R2 | 15 host functions | **16.** `host_network_recv` was added in #58, not substituted | ABI table updated (§5). Each "15" in Plan v1 becomes 16 |
| R3 | Typecheck, string/u64 fields and the gene + host-import fix exist only on `main` | All three ship in 0.8.3: `dol-check --typecheck`, #50, and the struct-literal/import fix | Phase 1 can typecheck against a tagged release |
| R4 | "The WASM backend does not use HIR" | 0.8.3 adds a HIR→WASM function-body emitter with per-function AST fallback (#54). It covers loops (#53), lists, tuples and for-in-list (#56), and lambdas and closures (#57) | The HIR/AST split is now **per function**. §13 rules say which constructs stay on which path |
| R5 | f32/f64 gene fields unconfirmed | `WasmFieldType::F32` (4 B, 4-aligned) and `F64` (8 B, 8-aligned) exist, with size tests | Layout is solved. Float **emission and arithmetic** on both emitters is still [VERIFY] |
| R6 | Inline vs pointer nested genes unknown | **Inline.** A nested gene adds its `total_size` and its alignment. `&Gene` is a 4-byte pointer | `Transform` can be 40 flat bytes. The §4 layouts are achievable today |
| R7 | "Allocator never frees" | Worse than that. The heap ends at **one 64 KB page** by default (`HEAP_END` = 65536). `alloc` returns **0 (null)** when exhausted, never emits `memory.grow`, and has no 32-bit wrap check | New hard rule M5 (§4). Per-frame allocation in Track B kills a world within seconds |
| R8 | README still shows pre-0.8 syntax | Fixed on 4 Dec. Old names appear only in the deprecation table. Current syntax is `gen`, `docs` and lowercase types | Drop the staleness claim. Rebuild the playground against 0.8.3 |
| R9 | `dol-parse`/`dol-check` read only the first declaration | Fixed. Both parse whole files and emit a `declarations` array. `metadol::parse_file` still returns only the first declaration | Tooling MUST call the CLI or the whole-file API, never `parse_file` |
| R10 | `vudo` binary broken | Compiles again in 0.8.3 | Track B tooling is unblocked |

### Corrections to Plan v1 that carry into this merge
- **Bug:** `host_log` was declared `host_log(msg: string) -> i32`. The ABI is `(level: i32, ptr: i32, len: i32) -> i32`. The README's canonical DOL form is `sex fun host_log(level: i64, msg: string) -> i64`, which lowers the string to pointer and length. Section 13 uses the README form.
- `host_network_broadcast` returns **i64**, not i32. Declaring i32 truncates the result.
- `host_world_fetch` was in Plan v1's table but missing from its DOL code. Plan v1's intro said "about 14" new functions while its table listed 15. The reconciled list (§5) has **16 new functions**, which gives 32 in total.

---

## 1. Principle and planes
A world is a Spirit. A host provides the means to experience the world, and no host owns it. The architecture has five planes:
1. Ontology and deontology (DOL).
2. World execution (VUDO VM).
3. Physical substrate (host adapters).
4. Identity and distribution (VUDO, Mycelium, ENR).
5. Experience and composition (clients).

Hosts MUST NOT silently redefine declared semantics. A host that cannot honour one MUST return `RESOURCE_UNAVAILABLE` or `VERSION_MISMATCH`.

## 2. World Kernel
- The kernel MUST be able to initialise, tick, snapshot, restore and hash using only `host_log` plus time supplied as input. It needs no renderer, physics engine or network.
- Primitives: World, WorldState, WorldConfig, EntityId{index u32, generation u32}, Component, Resource, System, Event, Query, WorldTick (u64, monotonic), WorldSnapshot, WorldHash, Capability, WorldManifest.
- Each system MUST declare its reads, writes, phase, dependencies, capabilities and determinism class.
- Phases run in this order: Input, PreSimulation, Simulation, Physics, PostSimulation, HierarchyPropagation, Snapshot, Presentation.
- Each component MUST declare `persistent | transient` and `deterministic | presentation`. Presentation components are excluded from WorldHash and from snapshots (Q10).
- The canonical iteration order is ascending (index, generation), whatever the storage layout (Q1).

## 3. Determinism
- **Profile A (authoritative):**
  - 60 Hz fixed step.
  - Counter-based RNG seeded from WorldConfig.
  - Input ordered by (tick, player key bytes, sequence).
  - A trap rolls the tick back to the last snapshot.
- **Deterministic Float Subset (DFS).** Profile A MAY use f32/f64 only if all five conditions hold:
  - (a) The VM pins NaN canonicalization and forbids relaxed SIMD.
  - (b) Transcendental functions come from one software library compiled into the guest.
  - (c) Track A does not contract operations into FMA.
  - (d) Float-to-int conversion saturates.
  - (e) `arithmetic.dol` and `transform_math.dol` match bit-for-bit across Track A native, Track A wasm and Track B.
- If DFS fails in Phase 0, Profile A uses Q16.16 for local offsets and Q32.32 where positions need it. f32 then becomes Profile B only.
- **Profile B (presentation):** f32/f64, interpolation, GPU work and prediction. A→B conversion is free. B→A is allowed only through quantized input.
- **Game loop:**
  - Accumulator with dt = 1/60 s.
  - Frame time clamped to 250 ms.
  - At most 4 catch-up steps by default (configurable).
  - Interpolation alpha = accumulator / dt.

## 4. Memory and layout
- There are three arenas:
  - **Persistent:** world state.
  - **Simulation:** per tick.
  - **Frame:** per rendered frame.
- The host MUST copy any guest packet before returning from the call.
- Internal gene layout is not a stable ABI. Only records marked `@layout(stable, v)` [PROPOSED attribute] are. Each one documents its field order, widths, alignment, padding, endianness (little) and version.
- **Layout facts [0.8.3]:**

  | Type | Size and alignment |
  |---|---|
  | i32 | 4/4 |
  | i64 | 8/8 |
  | f32 | 4/4 |
  | f64 | 8/8 |
  | enum | i32 |
  | `string`, `Vec`, `List`, `Option` | 4-byte pointer |
  | Nested gene | inline (its own size and alignment) |
  | `&Gene` | 4-byte pointer |
  | Fixed-size arrays | none |
  | Non-empty tuples | layout error |
- **Target records:**

  | Record | Composition | Size | Feasible today? |
  |---|---|---|---|
  | Vec3 | 3 × f32 | 12 B | yes (layout) |
  | Quat | 4 × f32, xyzw | 16 B | yes |
  | Transform | t Vec3, r Quat, s Vec3 (inline) | 40 B | yes |
  | WorldPos | 3 × i64 sector + Vec3 local + 4 B pad | 40 B (8-aligned) | yes |
  | RenderItem | mesh u32, material u32, Transform | 48 B | yes |
  | PublicKey | 32 raw bytes | 32 B | **no arrays.** Interim: 4 × u64 limbs |
  | Signature | 64 raw bytes | 64 B | interim: 8 × u64 limbs |
  | WorldHash | algo u8 + 32 B | 40 B (8-aligned) | interim: `algo: u32` + 4 × u64 |

- **M5 (new, normative). Track B worlds MUST NOT allocate from the general heap during `frame` or a tick until region arenas land.**
  - The 0.8.3 allocator stops at 64 KB by default and returns null. It never grows memory and never frees.
  - All per-frame and per-tick buffers (RenderPacket, input frame, scratch space) MUST be reserved in `init` and reused with explicit write cursors.
  - Track B builds MUST raise the heap end with `emit_globals_with_end` and set the initial page count to match the manifest's memory budget.
  - Interim cost: RenderPacket header 176 B + 48 B × items. 1,000 items is about 47 KB, which already overflows a default 64 KB heap once world state is counted.
  - List, tuple and closure use in hot paths is restricted for the same reason (§13).
- `host_frame_reset` [PROPOSED] is an interim shim that rewinds a guest-declared frame region. It is deprecated once DOL region allocation lands.

## 5. Host capability families and ABI
- **Families:** `vudo.world.{time,input,render,physics,asset,storage,identity,network}.v1`, each versioned independently.
- **Capability states:** registered, implemented, granted, denied, unavailable.
- **Status codes:**

  | Code | Name |
  |---|---|
  | 0 | SUCCESS |
  | −1 | CAPABILITY_DENIED |
  | −2 | INVALID_ARGUMENT |
  | −3 | RESOURCE_UNAVAILABLE |
  | −4 | RESOURCE_LIMIT |
  | −5 | VERSION_MISMATCH |
  | −6 | INTERNAL_ERROR |
  | +1 | PENDING [PROPOSED] |

- **Rule:** no ABI function takes or returns a float. The comment in `host_abi.rs` says "The VM ABI has no float parameters or results". Floats travel only inside records in linear memory.
- **Types:** pointers and lengths are i32, handles are u32 carried as i32, times are i64.

### 5.1 Existing ABI [0.8.3] — 16 functions, import module `vudo`. MUST be preserved
| # | Function | WASM signature | Browser host today |
|---|---|---|---|
| 1 | host_time_now | () → i64 | ✅ |
| 2 | host_random_bytes | (i32, i32) → i32 | ✅ |
| 3 | host_log | (i32 level, i32 ptr, i32 len) → i32 | ✅ |
| 4 | host_storage_read | (i32, i32, i32, i32) → i32 | −1 |
| 5 | host_storage_write | (i32, i32, i32, i32) → i32 | −1 |
| 6 | host_storage_delete | (i32, i32) → i32 | −1 |
| 7 | host_network_connect | (i32, i32) → i64 | −1 |
| 8 | host_network_listen | (i32) → i64 | −1 |
| 9 | host_network_broadcast | (i32, i32) → **i64** | −1 |
| 10 | host_network_recv *(new in 0.8.3, #58)* | (i32, i32) → i32 | −1 |
| 11 | host_credit_balance | (i32) → i64 | −1 |
| 12 | host_credit_transfer | (i32, i32, i64) → i32 | −1 |
| 13 | host_credit_reserve | (i32, i64) → i64 | −1 |
| 14 | host_credit_release | (i64) → i32 | −1 |
| 15 | host_credit_consume | (i64) → i32 | −1 |
| 16 | host_credit_available | (i32) → i64 | −1 |

[VERIFY] the unit and monotonicity of `host_time_now`. If it is monotonic and in µs, `host_time_monotonic_us` below is redundant and should be dropped.

### 5.2 Proposed additions — 16 functions, total 32
| Function | Family | Signature |
|---|---|---|
| host_capability_query | meta | (name_ptr, name_len, version) → state or <0 |
| host_time_monotonic_us | time | () → i64 *(drop if #1 suffices)* |
| host_frame_reset | meta (shim) | () → i32 |
| host_input_poll | input | (out_ptr, out_cap) → bytes or <0 |
| host_pointer_lock | input | (enable) → i32 |
| host_surface_size | render | (out_ptr) → i32; writes {w u32, h u32, scale f32} |
| host_gpu_create_mesh | render | (desc_ptr, desc_len, out_handle_ptr) → i32 |
| host_gpu_create_texture | render | (desc_ptr, desc_len, out_handle_ptr) → i32 |
| host_gpu_create_material | render | (desc_ptr, desc_len, out_handle_ptr) → i32 |
| host_gpu_destroy | render | (handle) → i32 |
| host_gpu_submit | render | (packet_ptr, packet_len) → i32 |
| host_physics_move_character | physics | (req_ptr, req_len, out_ptr) → i32 |
| host_physics_raycast | physics | (req_ptr, out_ptr) → i32 |
| host_asset_load | asset | (hash_ptr, kind, out_handle_ptr) → i32 / PENDING |
| host_world_fetch | identity/network | (world_id_ptr, out_ptr, out_cap) → i32 |
| host_crypto_verify | identity | (pk_ptr, ctx_ptr, ctx_len, msg_ptr, msg_len, sig_ptr) → i32 |

- Every addition MUST land in `src/wasm/host_abi.rs`, the VM `linker.rs` and the browser `vudo-host.ts` in the same change, along with a conformance test.
- The three files SHOULD be generated from one source, `abi/vudo-world-v1.toml`.
- **Guest exports [PROPOSED, no convention exists in 0.8.3]:** `init() -> i32` and `frame(dt_us: i64) -> i32`.

## 6. Rendering
- The Spirit says what to draw. The host decides how.
- **RenderPacket v1** (stable layout):
  - Header: `{version u16, flags u16, item_count u32, light_count u32, frame_id u64, camera_sector i64×3, view f32×16, proj f32×16, alpha f32}`, 176 B.
  - Followed by 48 B items, then the lights.
- Transforms are camera-relative. The sector delta MUST be subtracted in integers before conversion to float.
- Hosts use wgpu: WebGPU first, with a lazily loaded WebGL2 path.
- The baseline pipeline MUST NOT need compute shaders or indirect draws, because WebGL2 lacks both.
- Coordinates follow glTF 2.0: right-handed, +Y up, metres, xyzw quaternions, T·R·S order.

## 7. Spatial
- **WorldPos** = sector i64×3 (1,024 m edge) + local f32×3 in [−512, 512). It is normalized after every write, with carry and borrow into the sector.
- **Terrain chunks** are 32 m and sector-aligned (32 × 32 chunks per sector face). They stream in concentric boxes, capped by `max_uploads_per_frame`.
- The hierarchy rejects cycles when an edit is made.
- Physics adapters declare their engine, version and determinism class. Rapier built with `enhanced-determinism` (and without SIMD or parallel features) counts as "versioned-deterministic". Anything else is "presentation".

## 8. Identity
- **WorldId** = SHA-256(domain_tag ‖ canonical(manifest without derived fields)), stored as 32 raw bytes. Hex appears only in the presentation layer.
- **Signatures** are pure Ed25519 over `SHA-256("univrs.vudo.<purpose>.v1" ‖ 0x00 ‖ canonical_bytes)`, with one tag per purpose (manifest, edit-op, snapshot, presence).
- **Roles:** creator, owner, admins, editors, participants, observers, revoked. Ownership never implies authorization.
- **Canonical form:**
  - RFC 8949 §4.2.1 deterministic CBOR for signed definitions.
  - The documented little-endian fixed layout for state hashing.

## 9. Evolution
`evo` gains executable migrations, run as: snapshot → migrate → validate laws → hash → commit or roll back. Migrations are DOL systems that run in a privileged `Migration` phase under the `world.migrate` capability (Q8). The 0.8.3 `dol-migrate --diff` / `--write` covers **source** migration only. **State** migration is [PROPOSED].

## 10. Multiverse
- **WorldGraph states:** Defined → Available → Verified → Loaded → Active → Suspended → Archived.
- **Portals:** rigid transforms only (scale = 1), plus `min_clearance_m`. They inherit no permissions.
- **Budget:** one Active world per client. Loaded neighbours stay paused at their last snapshot.

## 11. Distribution
- Worlds are local-first. Each of the following uses its own protocol:
  - Input, per tick (Profile A).
  - Presence: PoseSnapshot at 10–20 Hz, interpolated about 100 ms behind (Profile B).
  - Events.
  - Content-addressed definitions.
  - Edits.
- **Edit op envelope:**
  - op id = (author key, per-author counter).
  - Causal dependencies.
  - A typed merge rule: LWW register, OR-set, or move-tree.
  - A signature.
  - A replay window.
- Lamport or HLC ordering is only a tie-break.
- Tombstones are garbage-collected only after every replica acknowledges them.
- State hashes are compared every 60 ticks. One owner-designated authoritative host per instance (Q9).
- The transport today is `host_network_connect`, `listen`, `broadcast` and `recv` [0.8.3]. In the browser these are denied until a **capability-grant UI** exists, which is a product decision as well as an engineering task.

## 12. Security
- The runtime mediates every capability.
- Fuel is budgeted per category: simulation, render-build and migration.
- The manifest declares memory pages, maximum entities and uploads per frame. Memory pages feed directly into the M5 heap sizing.
- Each world runs in its own VM instance.

## 13. DOL emitter rules for 0.8.3 and illustrative modules

**Path rules (from the 0.8.3 known limitations):**
- **HIR→WASM handles:** loops, lists, tuples, for-in-list, and closures with typed parameters and no string captures.
- **HIR-deferred:** nested collections, collections as parameters or returns, empty or mixed lists, **element assignment** and range `for`. A function using any of these falls back to the AST emitter, and the AST emitter **errors on lambdas**. In practice:
  - ECS column writes (`col[i] = v`) cannot use the HIR path today.
  - Kernel storage MUST use per-entity gene records written through pointers or fields.
  - Alternatively, kernel storage stays in Track A until HIR element assignment lands.
  - Hot functions MUST NOT mix lambdas with element assignment.
- **`dol-check --typecheck` is advisory.** It does not distinguish numeric widths or signedness, and field access is untyped. It will not catch f32/i32 or i32/i64 mix-ups, so the conformance suite MUST.
- MLIR and native LLVM do not support the new HIR nodes. **Track B is the direct WASM emitter only.**

**Illustrative code.** It has not been run through the checker, and Phase 0 MUST run `dol-check --typecheck` on every block. The interim forms avoid fixed arrays.

```dol
// src/host.dol — README-canonical host imports (fixes Plan v1's host_log bug)
sex fun host_log(level: i64, msg: string) -> i64
sex fun host_time_now() -> i64
sex fun host_network_broadcast(msg: string) -> i64       // returns i64, not i32
sex fun host_network_recv(buf: i32, cap: i32) -> i32      // new in 0.8.3 (#58); [VERIFY] DOL-level param form
// [PROPOSED] — compile errors until added to host_abi.rs + linker + vudo-host.ts:
// sex fun host_capability_query(name: string, version: u32) -> i32
// sex fun host_gpu_submit(ptr: i32, len: i32) -> i32
// sex fun host_world_fetch(id_ptr: i32, out: i32, cap: i32) -> i32

// src/kernel.dol
gen worlds.kernel.EntityId {
  has index: u32
  has generation: u32
  docs { Generational handle; a stale generation MUST be rejected. }
}
gen worlds.kernel.Digest32 { has a: u64  has b: u64  has c: u64  has d: u64 }   // interim for [u8; 32]
gen worlds.kernel.WorldHash { has algo: u32  has digest: Digest32 }          // 1 = SHA-256, 2 = BLAKE3 (reserved)

// src/math.dol — inline nesting confirmed in 0.8.3 layout; float ops [VERIFY]
gen worlds.math.Vec3 { has x: f32  has y: f32  has z: f32 }                   // 12 B
gen worlds.math.Quat { has x: f32  has y: f32  has z: f32  has w: f32 }       // 16 B
gen worlds.math.Transform { has t: Vec3  has r: Quat  has s: Vec3 }           // 40 B inline
gen worlds.math.WorldPos {
  has sx: i64  has sy: i64  has sz: i64
  has local: Vec3
  rule normalized { this.local.x >= -512.0 && this.local.x < 512.0 }      // likewise y, z
}

// src/identity.dol — raw bytes via limbs until fixed arrays exist
gen worlds.identity.PublicKey { has k: Digest32 }
gen worlds.identity.Signature { has lo: Digest32  has hi: Digest32 }

// src/player.dol — quantized authoritative input (C6)
gen worlds.player.InputFrame {
  has tick: u64
  has yaw: u32       // u16 range, 65536 units per turn
  has pitch: i32     // i16 range
  has buttons: u32
}

// src/realm.dol
gen worlds.realm.Portal {
  has from_world: Digest32
  has to_world: Digest32
  has transform: Transform        // rule: scale == 1
  has min_clearance_m: f32
}
rule worlds.realm.PortalsResolve { forall p: Portal. exists m: WorldManifest. m.id == p.to_world }
```
The other Plan v1 modules (ecs, time, input, render, physics, terrain, net) carry over with the same changes: determinism tags, limb-encoded keys, capability guards, and no per-frame allocation (M5).

## 14. Repository tree
```
worlds/
  RFC/0001-world-kernel.md … 0008-*.md
  manifest.toml   Spirit.dol          # dol = "0.8.3" pinned, plus commit hash
  abi/vudo-world-v1.toml              # single source → host_abi.rs, linker.rs, vudo-host.ts
  src/  main kernel entity component system event query snapshot hash
        math ecs time input render physics player terrain identity realm net host (.dol)
  host/web (wgpu WebGPU + lazy WebGL2)   host/native (wgpu + optional Rapier)
  conformance/ arithmetic value_layout entity_identity transform_math deterministic_tick
               world_snapshot canonical_serialization world_hash law_evaluation portal_math
               capability_denial memory_lifetime heap_budget (.dol) + golden vectors
  examples/ empty cube terrain portal
  bench/ hash_sha256_vs_blake3 ecs_storage fuel_per_tick heap_per_frame
```

## 15. Roadmap
| Phase | Weeks | Content | Exit test |
|---|---|---|---|
| P0 Verify (rescoped) | 1 | See §15.1 | DFS-or-Q16.16 decision recorded; 13 conformance stubs pass `dol-check --typecheck` |
| P1 World Kernel | 2–3 | Kernel, storage (Track A first), events, snapshot, hash, law property tests | 10,000 ticks give an identical hash on Track A native, Track A wasm and Track B |
| P2 Rendering host | 2–3 | time, input and render families; RenderPacket v1; web and native hosts | Lit textured cube, ground plane and mouse-look camera at 60 Hz. With render denied the world still ticks. Track B heap stays flat |
| P3 Spatial | 3–4 | Sectors, terrain streaming, kernel mover, Rapier adapter | Walk, jump and climb slopes across 4 km with collision and **no visible jitter** |
| P4 Identity and evolution | 2–3 | CBOR, WorldId, signatures, state migrations | Export → verify → import gives the same hash on another host |
| P5 Multiverse | 3–4 | WorldGraph, portals, budgets | Round trip through a portal between two independently authored signed worlds |
| P6 Distribution | 3–5 | Presence over `broadcast`/`recv`, input replication, edit CRDT, reconciliation, grant UI | Two nodes run the same world. Injected divergence is detected and repaired |

The total is **15–23 weeks.** P0 shrank because 0.8.3 already answers the layout, nested-gene, typecheck and gene-plus-import questions.
- Track A (`dol-build` → Rust → wasm-bindgen, with a Rust/wgpu shell) is the prototype from P1 onward.
- Track B (direct DOL → WASM → VUDO) MUST pass the same conformance suite before each phase exits.
- Moving hot paths into DOL is continuous work, gated on HIR element assignment and arenas.

### 15.1 Phase 0 checklist against the 0.8.3 tag
1. Pin `dol = "0.8.3"` and record the tag's commit in `manifest.toml` and in conformance output.
2. Check f32/f64 **emission and arithmetic** on the HIR and AST emitters, including literals, `+ - * /`, comparisons and `as` casts. Layout is already confirmed.
3. Run `arithmetic.dol` and `transform_math.dol` bit-for-bit across the three targets, with VUDO's Wasmtime NaN-canonicalization and relaxed-SIMD settings recorded.
4. Check `Vec<f32>` as a gene field, `.len()` inside `rule`, struct-literal gen construction (`FixedStep { … }`), and field access on the HIR path.
5. **Heap budget:** measure bytes allocated per tick and per frame on Track B, and prove `emit_globals_with_end` with a manifest-sized heap. Add `heap_budget.dol`: alloc returns null at the limit and the world reports `RESOURCE_LIMIT` rather than corrupting memory. Also cover the missing 32-bit wrap check.
6. Find the unit and monotonicity of `host_time_now`.
7. Prototype the `init` / `frame` export convention.
8. Measure the fuel cost of a 60 Hz MVP tick.
9. Benchmark SHA-256 vs BLAKE3 inside the guest.
10. Verify the README `host_log(level: i64, …)` form links against the ABI's `i32` level. The 0.8.2 notes say mismatches are compile errors.
11. Fix the failed docs.rs build for 0.8.3, so published docs match the release.

## 16. MVP acceptance tests
1. An empty world hashes the same across 3 runs.
2. 10,000 ticks give an equal hash on all three targets.
3. Snapshot at tick 5,000, restore and continue: the hash at tick 10,000 equals an uninterrupted run.
4. Canonical serialization matches the golden vectors byte for byte.
5. WorldId recomputes, its signature verifies under its domain tag, and flipping one bit fails verification.
6. With render denied, `present` returns −1, the kernel keeps ticking, and nothing traps.
7. A stale EntityId is rejected.
8. A 1 s frame spike is clamped to 250 ms and limited to the configured number of catch-up steps.
9. **Memory:** Track B linear memory and heap pointer stay flat over 216,000 frames (one hour at 60 Hz). This is the test that M5 makes pass.
10. Fuel per tick stays within the manifest budget.
11. Cube, ground and first-person look render at 60 Hz on WebGPU and on WebGL2.
12. Every `rule` in kernel, math and identity yields a passing property test on Track A.

## 17. Decision log (Q1–Q10)
| Q | Decision | Change from 0.2.0 |
|---|---|---|
| Q1 ECS storage | Per-entity inline gene records with a sparse-set index for the MVP. Canonical order by EntityId. Columnar or archetype storage later, behind the same Query API | Changed. 0.8.3 has no HIR element assignment and no fixed arrays, so column writes are not expressible on Track B today |
| Q2 Physics | In-guest kernel mover (Profile A), plus a Rapier adapter with `enhanced-determinism` pinned. Fixed-point only if DFS fails | — |
| Q3 WIT | Keep the core-module `vudo` ABI. Write it in an IDL that could emit WIT. Revisit after the Component Model reaches 1.0 | Reinforced. 0.8.3 extended the linker ABI (#58) |
| Q4 Serialization | Deterministic CBOR (RFC 8949 §4.2.1) for signed definitions. Fixed little-endian layout for state | — |
| Q5 State hash | SHA-256, with an `algo` tag that reserves BLAKE3 | — |
| Q6 Multi-world | One Active world per client. Per-world fuel and **heap** budgets | Heap budget added (M5) |
| Q7 Laws vs runtime | Laws become property tests on Track A. Selected laws become debug assertions. `--typecheck` is advisory only | `--typecheck` is now tagged but is width-blind |
| Q8 Migration | DOL systems in a privileged Migration phase | — |
| Q9 Authority | One authoritative host per instance | — |
| Q10 Component classes | Each component declares deterministic or presentation | — |

## 18. Language requests to DOL (reprioritised against 0.8.3)
- **P0**
  - Region or frame arenas, plus heap growth or a configurable heap end in the build CLI.
  - Fixed-size arrays (`[u8; 32]`, `[f32; 16]`).
  - HIR element assignment.
  - A stable `@layout` attribute.
  - Exported entry points (`init`, `frame`).
  - Confirmed f32/f64 emission on both emitters.
- **P1**
  - Width- and signedness-aware typechecking.
  - Typed field access.
  - Range `for` and nested collections on HIR.
  - String captures in closures.
  - Canonical serialization codegen.
  - A deterministic-profile lint.
  - Executable `evo`.
- **P2:** law evaluation profiles, non-relaxed SIMD, and law-to-test generation.
- **Done in 0.8.3:**
  - Gene plus host-import correctness.
  - string/u64 gene fields.
  - Inline nested genes.
  - f32/f64 layout.
  - Whole-file parse.
  - Tagged `--typecheck`.
  - HIR loops, lists, tuples and closures.

## 19. Risk register (updated)
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| **64 KB heap exhausted, alloc returns null** | High | High | M5. Raise the heap end. Reserve buffers in `init`. Test #9 and `heap_budget.dol` |
| Float emission differs between emitters or tracks | Medium | High | DFS, with a Q16.16 fallback |
| HIR/AST per-function fallback hides slow or erroring paths | High | High | Lint which emitter each hot function uses. Keep storage in Track A until element assignment lands |
| Width-blind typechecker lets numeric mix-ups through | High | Medium | Conformance golden vectors |
| ABI drift across the three host files | Medium | High | One IDL source |
| Browser network denied (no grant UI) | High | Medium (P6) | Product decision before P6 |
| WebGPU unavailable on some platforms | Medium | Medium | WebGL2 fallback with no compute |
| Rapier determinism lost | Medium | High | Pin version and features; the kernel mover is authoritative |
| Scope overrun | High | Medium | MVP gate after P2 |

## 20. Remaining open items
- Plan v2 in the ChatGPT share was never readable. The pasted RFC v0.1.0 was treated as Plan v2.
- I could not fetch the v0.8.3 GitHub release page (rate-limited). Release facts come from the tagged `CHANGELOG.md`, from `host_abi.rs`, `layout.rs` and `alloc.rs` at tag `v0.8.3`, and from docs.rs. crates.io could not be fetched directly. docs.rs confirms 0.8.3 was published on 2026-12-05.
- External findings in 0.2.0 still stand: WebGPU coverage, wgpu WebGL2 limits, Rapier `enhanced-determinism`, WASM NaN and relaxed-SIMD nondeterminism, WASI 0.3 and the pre-1.0 Component Model, CBOR vs JCS, SHA-256 vs BLAKE3, ECS benchmarks, Ed25519 domain separation, and CRDT tombstones.


---

# Appendix A — Review of RFC v0.1.0 against Plan v1 (from the research, updated for 0.8.3)

## A.1 Where the RFC improves on Plan v1
| Area | Plan v1 | RFC v0.1.0 | Assessment |
|---|---|---|---|
| Architecture | Spirit = simulation; host = GPU, input and physics | Five planes. The World Kernel MUST run without a renderer, physics or network | RFC is better: the kernel can be tested headless and survives capability denial |
| Determinism | Fixed 60 Hz accumulator only | S₍n+1₎ = F(Sₙ, Iₙ, C, R), with Profile A for authoritative state and Profile B for presentation | RFC is better: Plan v1 never defined what must be reproducible |
| Memory | Bump allocator leaks every frame | Persistent, simulation and frame arenas; packets copied synchronously; documented layouts | RFC is better. In 0.8.3 this is critical, not optional (rule M5) |
| Host ABI | About 14 functions, added in lock-step | Versioned families, five capability states, seven status codes | RFC is better |
| Identity | Hex-string keys | 32-byte raw SHA-256 IDs, canonical serialization, domain separation | RFC is better |
| Networking | Lamport-ordered CRDT edits | Separate protocols; op IDs, tombstones, replay protection | RFC is better |
| Evolution | Schema `evo` only | Executable state migration | RFC is better |
| Verification | Rust property tests | Shared conformance suite across both build tracks | RFC is better |

## A.2 Where the RFC regresses
- **No executable DOL.** Plan v1 had code for 12 modules. RFC 0.2.1 §13 restores it, adapted to 0.8.3.
- **Weaker conventions.** The RFC drops the Rapier controller parameters, the 32 m chunks and `max_uploads_per_frame`. They are restored in §7.
- **Weaker exit test.** "4 km with collision" leaves out "without jitter". The criterion is restored in §15.
- **Gaps in the RFC itself.**
  - It mentions a capability query but never defines a function for it. Fixed with `host_capability_query`.
  - It has no PENDING status for asynchronous asset loads. Fixed with +1.
  - `host_frame_reset` had no role. It is now an interim shim.

## A.3 Contradictions and how they were resolved
| # | Contradiction | Resolution |
|---|---|---|
| C1 | 1,024 m sectors vs 32 m chunks | Treated as two layers: chunks are sector-aligned, 32 per sector edge. At ±512 m, f32 spacing is about 0.061 mm |
| C2 | f32 local offsets vs Profile A integer arithmetic | Deterministic Float Subset (DFS), with a Q16.16 fallback decided in Phase 0 |
| C3 | Hex keys vs raw bytes | Raw bytes. Until DOL has arrays they are stored as u64 groups, because 0.8.3 has no fixed-size arrays |
| C4 | Lamport ordering vs CRDT rigor | Lamport ordering becomes a tie-break only. Merges use typed LWW, OR-set or move-tree rules |
| C5 | Phase order | Identity comes before the multiverse |
| C6 | Is the f32 first-person controller authoritative? | Input is quantized and the mover is authoritative. Smoothing is presentation-only |
| C7 | Rapier vs a kernel that runs without physics | A kernel mover is authoritative; Rapier is an adapter |
| C8 | `host_frame_reset` vs frame arenas | Interim shim until DOL has region arenas |
| C9 | Compile errors vs an "unavailable" state | Both. The set of functions is fixed at link time per ABI version; grants are checked at runtime |
| C10 | Version target | **Closed: DOL 0.8.3 (tagged 2026-12-04)** |

# Appendix B — External claims the research checked (still valid)
- **WebGPU:** ships in Chrome and Edge 113+, Firefox 141 on Windows, Firefox on Apple-silicon macOS, and Safari 26. Firefox on Linux and Android is not yet stable, so the WebGL2 fallback is still needed.
- **wgpu on WebGL2:** no compute shaders and no indirect draws. The WebGL2 backend adds about 560 KB (brotli) to the bundle, so load it lazily.
- **Rapier:** the `enhanced-determinism` feature gives cross-platform determinism on IEEE-754 platforms, including WASM. It cannot be combined with the SIMD or parallel features.
- **WASM floats:** NaN bit patterns and relaxed SIMD are not deterministic. Wasm 3.0 has a deterministic profile that canonicalizes NaNs. `memory.grow` can fail.
- **WASI and the Component Model:** WASI 0.3 was ratified in June 2026. The Component Model has no 1.0 release yet, so keep the core-module `vudo` ABI.
- **Serialization:** RFC 8949 §4.2 deterministic CBOR is an Internet Standard (STD 94). dCBOR and CDE are still drafts. JCS has hard float-formatting edge cases.
- **Hashing:** SHA-256 and BLAKE3 have equal security. SHA-256 is faster on small inputs and on arm64; BLAKE3 is faster on large inputs on x86. Measure inside the guest.
- **ECS storage:** archetype storage is about 7.4 ms vs 13.8 ms for sparse sets at 50,000 entities. There is no significant difference below about 1,000 entities.
- **Ed25519:** Ed25519ctx has poor library support. Use pure Ed25519 over H(context ‖ message).
- **Fixed timestep:** the Gaffer on Games accumulator with a 0.25 s clamp.
- **CRDTs:** Loro's Movable Tree prevents cycles when merging hierarchies. Garbage-collect tombstones only after every replica has acknowledged them.

# Appendix C — Sources
**DOL 0.8.3 (primary):**
- https://raw.githubusercontent.com/univrs/dol/v0.8.3/CHANGELOG.md
- https://raw.githubusercontent.com/univrs/dol/v0.8.3/src/wasm/host_abi.rs
- https://raw.githubusercontent.com/univrs/dol/v0.8.3/src/wasm/layout.rs
- https://raw.githubusercontent.com/univrs/dol/v0.8.3/src/wasm/alloc.rs
- https://docs.rs/crate/dol/latest
- https://github.com/univrs/dol/releases/tag/v0.8.3 (rate-limited, not read)
- https://crates.io/crates/dol (not reachable)

**Earlier releases and PRs:**
- https://github.com/univrs/dol/releases/tag/v0.8.2
- https://github.com/univrs/dol/pull/49
- https://github.com/univrs/dol/pull/50
- https://github.com/univrs/dol/pull/51

**External references:**
- https://web.dev/blog/webgpu-supported-major-browsers
- https://docs.rs/wgpu/latest/wgpu/struct.DownlevelFlags.html
- https://github.com/OpenAgentsInc/openagents/issues/12237
- https://rapier.rs/docs/user_guides/javascript/getting_started/
- https://github.com/WebAssembly/design/blob/main/Nondeterminism.md
- https://github.com/WebAssembly/relaxed-simd/blob/main/proposals/relaxed-simd/Overview.md
- https://bytecodealliance.org/articles/WASI-0.3
- https://component-model.bytecodealliance.org/reference/faq.html
- https://datatracker.ietf.org/wg/cbor/documents/
- https://datatracker.ietf.org/doc/rfc8785/
- https://kerkour.com/fast-secure-hash-function-sha256-sha512-sha3-blake3
- https://www.rfc-editor.org/rfc/rfc8032.html
- https://docs.oasis.io/core/crypto/
- https://gafferongames.com/post/fix_your_timestep/
- https://docs.rs/big_space/latest/big_space/
- https://loro.dev/blog/v1.0
