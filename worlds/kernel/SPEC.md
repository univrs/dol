# World Kernel v1 — Track A Reference Specification

Status: P1 draft (RFC 0.2.2 milestone "World Kernel v1 — Headless, Deterministic, Restorable"),
plus the P2 Memory Model v1 draft (§8) and the P4 RenderPacket v1 encoder (§9).
Kernel version 1.0, snapshot record 1.0, manifest record 1.0, Profile A id 1 version 1.

This document is the normative byte-level contract for the Track A reference kernel in
`worlds/kernel/`. It exists so an independent implementation (RFC §I10), including the
future Track B DOL→WASM kernel, can reproduce the golden vectors in `worlds/conformance/`.

Conventions: all integers are little-endian two's complement. Offsets are bytes from the
start of the record. `||` is concatenation. There is no implicit padding anywhere; every
gap is an explicit reserved field that MUST be zero on encode and is rejected if non-zero
on decode.

## 1. Domain tags and hashes

All hashes are SHA-256. A tagged hash is:

```
tagged_hash(tag, payload) = SHA-256(tag || 0x00 || payload)
```

| Tag (ASCII, no terminator) | Use |
|---|---|
| `vudo.world.manifest.v1` | `WorldId = tagged_hash(tag, canonical_manifest)` |
| `vudo.world.state.v1` | `StateHash = SnapshotId = tagged_hash(tag, snapshot_body)` |
| `vudo.world.instance.v1` | `InstanceId::derive = tagged_hash(tag, world_id[32] \|\| host_id[32] \|\| nonce:u64)` |
| `vudo.world.branch.v1` | root `BranchId = tagged_hash(tag, instance_id[32] \|\| [0u8;32] \|\| 0:u64)` |

32-byte identities (`WorldId`, `InstanceId`, `SnapshotId`, `BranchId`, `HostId`) are opaque
byte strings, serialized in their natural byte order (byte 0 first). No limb reordering.

## 2. Manifest canonical encoding (record `VWMF` 1.0)

Fixed layout followed by the UTF-8 name. Every field is always present: there are no
optional fields, no defaults, no unknown fields, and no field reordering. Deterministic
CBOR (RFC §9.3) is deferred; this encoding is what `WorldId` v1 hashes.

| Offset | Size | Type | Field | Validation |
|---:|---:|---|---|---|
| 0 | 4 | bytes | magic `"VWMF"` | |
| 4 | 2 | u16 | major = 1 | |
| 6 | 2 | u16 | minor = 0 | |
| 8 | 4 | u32 | profile_id | = 1 |
| 12 | 4 | u32 | profile_version | = 1 |
| 16 | 4 | u32 | tick_rate_hz | = 60 |
| 20 | 4 | u32 | max_catchup_steps | ≥ 1 |
| 24 | 4 | u32 | initial_wasm_pages | ≤ 65536 |
| 28 | 4 | u32 | persistent_arena_bytes | sum of 3 arenas ≤ pages × 65536 |
| 32 | 4 | u32 | simulation_arena_bytes | (see above) |
| 36 | 4 | u32 | frame_arena_bytes | (see above) |
| 40 | 4 | u32 | max_entities | ≤ 2^20; enforced as slot capacity |
| 44 | 4 | u32 | max_components | enforced: 2 × live ≤ max |
| 48 | 4 | u32 | max_staged_effects | enforced per tick |
| 52 | 4 | u32 | max_render_items | enforced per frame (§8.5) |
| 56 | 4 | u32 | max_lights | enforced per RenderPacket (§9.4) |
| 60 | 4 | u32 | max_uploads_per_frame | declared only (host) |
| 64 | 8 | u64 | max_fuel_per_tick | enforced |
| 72 | 4 | i32 | bounds (Q16.16 raw) | 0 < bounds ≤ 16384.0 |
| 76 | 12 | 3×i32 | gravity x, y, z (Q16.16 raw) | each \|c\| ≤ 4.0 |
| 88 | 8 | u64 | rng_seed | any |
| 96 | 2 | u16 | name_len | ≤ 64 |
| 98 | 2 | u16 | reserved | = 0 |
| 100 | name_len | UTF-8 | name | no normalization; bytes as given |

Total size: `100 + name_len`. Alignment: none required (byte stream).

The manifest does not contain its own `WorldId` or any signature. The system set is
not part of the v1 manifest (the reference world always uses `core_systems()`); binding
the system set to `WorldId` is deferred.

## 3. Snapshot encoding (record `VWSN` 1.0)

`snapshot = body || state_hash[32]`, where `state_hash = tagged_hash("vudo.world.state.v1", body)`.

### 3.1 Header (168 bytes)

| Offset | Size | Type | Field | Validation on decode |
|---:|---:|---|---|---|
| 0 | 4 | bytes | magic `"VWSN"` | exact |
| 4 | 2 | u16 | major = 1 | other → `UnsupportedMajor` |
| 6 | 2 | u16 | minor = 0 | other → `UnsupportedMinor` |
| 8 | 8 | — | reserved | all zero |
| 16 | 32 | bytes | world_id | = restoring world's `WorldId` |
| 48 | 32 | bytes | instance_id | adopted on restore |
| 80 | 32 | bytes | branch_id | adopted on restore |
| 112 | 8 | u64 | world_tick | |
| 120 | 4 | u32 | profile_id = 1 | exact |
| 124 | 4 | u32 | profile_version = 1 | exact |
| 128 | 2 | u16 | kernel_major = 1 | exact |
| 130 | 2 | u16 | kernel_minor = 0 | exact |
| 132 | 4 | — | reserved | all zero |
| 136 | 8 | u64 | rng_state (SplitMix64) | |
| 144 | 12 | 3×i32 | gravity resource x, y, z (Q16.16) | |
| 156 | 4 | — | reserved | all zero |
| 160 | 4 | u32 | slot_count | ≤ manifest `max_entities` |
| 164 | 4 | u32 | live_count | = number of slots with alive flag |

### 3.2 Slot table (`slot_count` × 36 bytes, starting at offset 168)

Slots are in ascending index order; slot `i` starts at `168 + 36·i`. Dead slots are kept so
that generations survive snapshot/restore.

| Offset (rel.) | Size | Type | Field | Validation |
|---:|---:|---|---|---|
| 0 | 4 | u32 | index | = i |
| 4 | 4 | u32 | generation | |
| 8 | 1 | u8 | flags | 0 = dead, 1 = alive; other → invalid |
| 9 | 3 | — | reserved | all zero |
| 12 | 12 | 3×i32 | position x, y, z (Q16.16) | dead → all zero |
| 24 | 12 | 3×i32 | velocity x, y, z (Q16.16) | dead → all zero |

### 3.3 Trailer

| Offset | Size | Field |
|---:|---:|---|
| 168 + 36·slot_count | 32 | state_hash |

Total size MUST equal `168 + 36·slot_count + 32` exactly.

### 3.4 Hash input sequence

The state hash input is, in order: `"vudo.world.state.v1"`, `0x00`, then the body bytes
above, which contain in order: format magic and version, world_id, instance_id, branch_id,
world_tick, execution profile id and version, kernel version, rng_state, authoritative
resources (gravity), and the entity/component table. It contains no presentation data,
no `ExecutionEpoch`, no host identity, no timestamps, and no addresses. The `HostId` is
not authoritative state.

`ExecutionEpoch` is runtime execution history: it is not in the snapshot or the hash,
so replaying the same history on a later epoch produces the same hash.

### 3.5 Restore (RFC §8.3) — all-or-nothing

1. Format: length ≥ 200, magic, major, minor, reserved bytes.
2. Compatibility: world_id, profile id/version, kernel version.
3. Canonical form: slot_count ≤ max_entities, exact total length, each slot's index,
   flags, reserved bytes, zero payload for dead slots, live_count.
4. Reconstruct the state; validate world laws (§5.3) and state budgets.
5. Re-encode the reconstructed state; it must equal the input body byte-for-byte
   (`NonCanonical` otherwise), then recompute the hash.
6. Compare with the trailer (`HashMismatch` otherwise).
7. Only now replace committed state, instance, branch, and hash; advance the epoch.

Any error leaves the world exactly as it was (epoch included).

## 4. Profile A arithmetic (Q16.16)

`real = raw / 2^16`, `raw: i32`. Range `[-32768.0, 32767.99998474]`, resolution `2^-16`.

| Topic | Decision |
|---|---|
| Rounding (all ops that drop bits) | **Floor: round toward negative infinity.** Same rule for positive and negative values. |
| Multiplication | `floor((a·b) / 2^16)` computed exactly in i64 (`(a as i64 * b as i64) >> 16`). |
| Division | `floor((a · 2^16) / b)` computed exactly in i64. `1/3 → 21845`, `-1/3 → -21846`. |
| `from_ratio(n, d)` | `floor((n · 2^16) / d)`. |
| `to_int_floor` | `raw >> 16` (arithmetic): `-0.5 → -1`. |
| Overflow (authoritative) | `checked_*` return `Err(Overflow)` if the exact floored result is outside i32. A failed op fails the tick. |
| Saturation | Explicit `saturating_add/sub/mul/div` clamp the exact floored result to `[MIN, MAX]`. Only used where a system chooses it explicitly. Core systems use `clamp_abs` for the speed limit, not saturating ops. |
| Division by zero | Always `Err(DivisionByZero)`, also for `saturating_div`. |
| Negation | `checked_neg(MIN)` → `Err(Overflow)`. |
| Shifts | Amount ≥ 32 → `Err(InvalidShift)`. `shl` is checked for overflow; `shr` is arithmetic (floor). |
| Integer conversion | `from_int(v)` exact, valid for `-32768..=32767`, else `Err(Overflow)`. |
| Floats | None. The crate contains no `f32`/`f64`. |

Golden vectors are the unit tests in `src/fixed.rs`.

## 5. Kernel semantics

### 5.1 PRNG

SplitMix64. State `u64`, initialized from `manifest.rng_seed`.
`state += 0x9E3779B97F4A7C15; z = state; z = (z ^ z>>30)·0xBF58476D1CE4E5B9;
z = (z ^ z>>27)·0x94D049BB133111EB; return z ^ z>>31` (all wrapping).
Seed 0 → `0xE220A8397B1DCDAF, 0x6E789E6AA1B965F4, 0x06C45D188009454F`.

### 5.2 Entities

`EntityId = (index: u32, generation: u32)`. Canonical iteration order is ascending
`(index, generation)`; at most one generation is live per index. Spawn uses the
lowest-index dead slot (keeping its generation), else appends a slot with generation 0.
Despawn increments the slot generation with a checked add; generation exhaustion fails
the tick (`GenerationExhausted`). Slots never shrink. A handle is stale if its slot is
out of range, dead, or has a different generation; stale handles are rejected.

### 5.3 Tick (RFC §3.2)

`execute_tick(inputs, sink)` computes logical tick `T = committed_tick + 1`:

1. BEGIN.
2. Candidate = copy of the committed state, `candidate.tick = T`. The state image is
   charged to the simulation arena (§8.3).
3. The input buffer is charged to the simulation arena (§8.3), then inputs are sorted
   (stable) by `(tick, player_key_bytes, sequence)` and frozen. Every record must
   have `tick == T` (late/early input policy: **Reject**); duplicate `(player, sequence)` is
   rejected; Spawn/SetVelocity velocities must be within ±4.0 per axis.
4. Authoritative systems run sequentially in schedule order (§5.4) on the candidate.
   A Spawn that needs a new slot when the slot table already holds `max_entities`
   slots fails immediately with `EntityBudget` (the slot table never grows past its
   reservation). Each staged effect is charged to the simulation arena after the
   `max_staged_effects` check.
5. Staged effects receive ids `(InstanceId, BranchId, T, sequence)`, sequence = staging order.
6. World laws: every live position axis in `[-bounds, bounds]`; every live velocity axis
   in `[-4.0, 4.0]`.
7. Budgets: `slot_count ≤ max_entities`, `2·live ≤ max_components`,
   `staged ≤ max_staged_effects`, and fuel (1 per input record + 1 per live entity per
   core system; checked as it is consumed) `≤ max_fuel_per_tick`.
8. Candidate hash (§3.4).
9. COMMIT: candidate and hash become committed.
10. Each effect is handed to `EffectSink::publish(commit_record, effect)`. Sink errors are
    counted in the report and never roll back the commit.
11. Report `(tick, epoch, hash)`.

Any failure in steps 1–8 drops the candidate and the staged effects, leaves the committed
state and hash untouched, increments `ExecutionEpoch`, and appends a `FailureRecord`
`(epoch, attempted tick, error)`. A successful restore also increments the epoch.
Stale entity handles in commands fail the tick. An arena allocation failure is
`TickError::ResourceLimit` (RESOURCE_LIMIT) and takes this same path. After commit or
rollback the simulation arena is reset.

Core systems (`src/systems.rs`), in schedule order:

| Id | Phase | Behavior (per live entity in canonical order unless noted) |
|---|---|---|
| `core.input.apply_commands` | Input | per frozen input: Spawn / Despawn / SetVelocity / Emit(stage effect) |
| `core.presim.jitter` | PreSimulation | `vel.x += (rng.next() & 0x1FF) - 256` raw, then clamp each axis to ±4.0 |
| `core.sim.gravity` | Simulation | `vel += gravity` (checked), then clamp ±4.0 |
| `core.physics.integrate` | Physics | `pos += vel` (checked) |
| `core.post.confine` | PostSimulation | per axis: if `p > b`: `p = b`, and if `v > 0`, `v = -v`; if `p < -b`: `p = -b`, and if `v < 0`, `v = -v` |
| `core.present.extract` | Presentation | read-only: emits `(EntityId, position)` items |

### 5.4 Scheduling (RFC §5.3)

Phases in order: Input, PreSimulation, Simulation, Physics, PostSimulation,
HierarchyPropagation, Snapshot, Presentation. Within a phase: graph from explicit
same-phase deps; Kahn's algorithm with a ready set ordered by bytewise id (ties broken
by smallest id); leftover nodes → `Cycle`. Deps on an earlier phase are allowed (and
trivially satisfied); deps on a later phase, unknown deps, and duplicate ids are rejected.

**Conflict policy: explicit ordering required.** Two systems in the same phase conflict
if one writes an `Access` the other reads or writes. Conflicting systems MUST be connected
by a (possibly transitive) dependency path, otherwise the schedule is rejected with
`UnorderedConflict`. The id tie-break never silently orders conflicting systems.

**Presentation isolation.** Presentation systems MUST NOT declare writes (rejected), and
their body type is `fn(&WorldState, &mut PresentationFrame) -> Result<(), FrameError>`
(they run in `build_frame`, §8.5): it cannot obtain mutable
access to authoritative state. Authoritative bodies in the Presentation phase, or
Presentation bodies in an authoritative phase, are rejected at `initialize`.
Declared reads/writes are used for scheduling only; per-access runtime enforcement for
authoritative systems is deferred.

### 5.5 Effects

Classes (wire `u8`): Presentation 1, Device 2, Storage 3, Network 4, Identity 5,
Economic 6. `Outbox` is the reference idempotent host sink: it executes each `EffectId`
at most once and counts duplicates. Replay from a snapshot regenerates identical ids
(same instance, branch, tick, sequence) and is therefore deduplicated. Capability
gating of effects is not modeled in v1: every staged effect is treated as permitted.

## 6. Conformance fixtures

Golden files are lowercase hex with a trailing newline.

| File | Content |
|---|---|
| `worlds/conformance/world_hash/manifest_world_id.hex` | `WorldId` of the fixture manifest |
| `worlds/conformance/world_hash/empty_world.hex` | tick-0 state hash of the fixture world |
| `worlds/conformance/world_hash/ten_thousand_ticks.hex` | state hash after the 10,000-tick script |
| `worlds/conformance/world_hash/small_world.hex` | state hash of the small world |
| `worlds/conformance/world_snapshot/small_world.hex` | full snapshot bytes of the small world |
| `worlds/conformance/render_packet/small_world_tick3.hex` | RenderPacket v1 bytes, §9.4 scenario |

The cube Spirit golden (`worlds/conformance/spirit_cube/`) is checked by
`worlds/host/native/tests/spirit_cube.rs`; see that directory's README.

Fixture manifest (`tests/common/mod.rs::manifest`): name `"conformance.small"`, profile 1/1,
60 Hz, catch-up 4, pages 16, arenas 65536 each, max_entities 16, max_components 32,
max_staged_effects 8, max_render_items 64, max_lights 4, max_uploads_per_frame 4,
max_fuel_per_tick 1000, bounds 256.0, gravity `(0, -1024 raw, 0)`,
rng_seed `0x5EED000000000001`.

Instance: `InstanceId::derive(world_id, HostId([0x11; 32]), 0)`; branch: root.
Players: `A = [0xAA; 32]`, `B = [0xBB; 32]`. Units below are Q16.16 reals.

Input script (`script(tick)`):

| Tick | Records `(player, seq, command)` |
|---|---|
| 1 | `(A,0) Spawn pos(0,10,0) vel(1,0,0)`; `(A,1) Spawn pos(-5,20,3) vel(0,0.5,-0.25)`; `(B,0) Spawn pos(100,50,-100) vel(-2,1,0.75)` |
| 2500 | `(B,0) Despawn (0,0)` |
| 2600 | `(B,0) Spawn pos(0,0,0) vel(0.25,3,0)` (reuses index 0, generation 1) |
| 4000 | `(A,0) SetVelocity (2,0) → (0,3,0)` |
| every multiple of 1000 | `(A,7) Emit Network payload=tick` |

Small world: script ticks 1–3, then tick 4 with `(A,0) Despawn (1,0)` → three slots,
slot 1 dead with generation 1.

## 7. Versioning

Any change to the bytes of §2/§3, the hash input, the arithmetic rules, the PRNG, the
scheduling rules, or the core systems changes golden vectors and requires a new kernel,
profile, or record version. Golden files can be regenerated with
`WORLD_KERNEL_BLESS=1 cargo test` only as part of such a version bump.

## 8. Memory model (RFC §6, Memory Model v1 draft)

Track A allocates with Rust, so its arenas are an **accounting model**: every byte the
kernel needs during a tick or frame is charged to a budgeted arena at a logical address
in the world's declared linear memory. Track B MUST reproduce the same layout, the same
charges in the same order, and the same failures, using real linear memory. Arenas are
not authoritative state: they are not in the snapshot, the state hash, or `WorldId`.
No golden vector depends on them.

### 8.1 Layout

Linear memory budget `M = initial_wasm_pages × 65536` bytes. The manifest check
(`ArenasExceedMemory`, §2) guarantees `persistent + simulation + frame ≤ M`. The v1 layout
is contiguous, in this order, starting at logical address 0:

| Arena | Base | Capacity | Lifetime | Reset |
|---|---|---|---|---|
| Persistent | `0` | `persistent_arena_bytes` | world instance | never by the kernel (world destruction) |
| Simulation | `persistent_arena_bytes` | `simulation_arena_bytes` | one tick | after commit **and** after rollback |
| Frame | `persistent + simulation` | `frame_arena_bytes` | one frame | when the host confirms consumption |

Arenas never overlap (an empty arena overlaps nothing). An explicit placement
(`ArenaLayout::new`) is rejected if two arenas share a byte (`Overlap`) or one ends past
`M` (`ExceedsMemory`). A layout whose frame base would be exactly 2^32 (only possible
with an empty frame arena and `M = 2^32`) is rejected as `ArenasExceedMemory`.
Address 0 is a valid persistent address, not a null sentinel.

### 8.2 Allocation rule

Each arena has `base`, `capacity`, `cursor` (bytes used), and a `high_water` mark
(largest cursor ever, not cleared by reset). `alloc(size, align)`:

1. `align` must be a power of two in `1..=4096`, else `InvalidAlignment` (never rounded).
2. `addr = ceil((base + cursor) / align) · align` — alignment is on the **absolute**
   logical address, and padding is consumed.
3. Fail with `ResourceLimit` unless `addr + size ≤ base + capacity` and `addr < 2^32`.
   All arithmetic is done without wraparound (Track A: 64-bit; Track B MUST use checked
   or widened arithmetic — the current DOL bump allocator's missing wrap guard is exactly
   what this forbids). Zero-size requests are valid and follow the same rule.
4. On success `cursor = addr + size − base`; on failure nothing changes.

`alloc_array(count, stride, align)` computes `count × stride` with overflow checking;
overflow is `ResourceLimit`. Failure is always a returned error, never an address; the
kernel never panics on an arena failure. Reset is arena-local (`cursor = 0`); there is no
general heap rewind (§6.4).

### 8.3 Charges

Accounting sizes are fixed per record kind (they are budgeting strides, not frozen wire
formats):

| Record | Bytes | Align | Contents |
|---|---:|---:|---|
| State record | 32 | 8 | tick u64, rng u64, gravity 3×i32, 4 reserved |
| Slot record | 36 | 4 | = snapshot slot record (§3.2) |
| Input record | 64 | 8 | player 32, sequence u32, command tag u32, payload 24 (tick implicit after freeze) |
| Staged effect | 16 | 8 | class u8, 7 reserved, payload u64 |
| Frame header | 184 | 8 | RenderPacket v1 header (TOML `RenderPacket`, §9) |
| Render item | 48 | 4 | RenderPacket v1 item (TOML `RenderItem`, §9) |
| Render light | 32 | 4 | RenderPacket v1 light (TOML `RenderLight`, §9) |

These three are the frozen wire sizes of `worlds/abi/vudo-world-v1.toml`, not just budgeting
strides: the P2 draft used the RFC 0002 provisional 176-byte header with 16-byte alignment,
which P4 replaced with the 184-byte header the ABI review accepted. With 8/4/4 alignment
the items and lights follow the header with no padding, so a packet occupies exactly
`[base, base + packet_len)` of the frame arena.

A **state image** is one state record followed by `max_entities` slot records.

- **Persistent** (at `initialize`, once): one state image. Slot `i`'s record lives at
  `32 + 36·i` for `i < max_entities` for the whole world lifetime; spawn, despawn, failed
  ticks, and restore never move it. Persistent cursor after init = `32 + 36·max_entities`.
- **Simulation** (per tick, in this order): one state image (the candidate), then
  `n_inputs × 64` (before sorting and validation), then 16 per staged effect at staging
  time (after the `max_staged_effects` check). Any failure is `ResourceLimit` → the tick
  fails via the §5.3 failure path with a `FailureRecord`; committed state is unchanged.
- **Frame** (per `build_frame`): 184 for the header, then 48 per render item. A
  `build_render_packet` (§9) then charges 48 per extra (static) item and 32 per light.

`initialize` rejects (`InitError::Arena`) a manifest whose persistent arena cannot hold the
state image, whose simulation arena cannot hold the state image (every tick would fail),
or whose frame arena cannot hold the header.

### 8.4 Tick lifetime

The simulation arena is reset at the end of every `execute_tick`, after publishing on
commit and after recording the failure on rollback. Between ticks its cursor is 0.

### 8.5 Frame lifetime and presentation

`build_frame()` runs the Presentation systems against **committed** state only and writes
into the frame arena. Each item is appended with `PresentationFrame::push`, which enforces
`max_render_items` (`RenderItemLimit`) and charges the frame arena (`ResourceLimit`).

- While a built frame is pending, `build_frame()` returns `NotConsumed` and the pending
  frame is unchanged. Ticks may run while a frame is pending; they never touch the frame.
- `confirm_frame_consumed()` is the host's statement that it copied the frame (RFC §14.2:
  the host copies before returning and keeps no pointer into guest memory). It resets the
  frame arena. Without a pending frame it returns `NoFrame`.
- Any other build failure discards the partial frame and resets the frame arena; no frame
  is pending afterwards.
- Frames never affect authoritative state, the hash, or the other arenas.
- `build_render_packet(params)` (§9) follows the same pending/confirm/failure rules.

### 8.6 Hot paths (Track A reading of M5)

After `initialize`, a tick or frame performs **no heap allocation** in kernel-owned code.
Hot-path buffers are reserved at init from the manifest maxima: committed and candidate
slot tables (`max_entities`), staged effects and effect intents (`max_staged_effects`),
and frame items (`max_render_items`). The candidate is overwritten in place and swapped
with the committed state on commit; inputs are sorted in place with a stable insertion
sort; the state hash is streamed into SHA-256 without a buffer; systems iterate slots in
place. `World::hot_path_capacities()` exposes the buffer capacities, and test `m09`
checks both that they never change and, with a counting global allocator, that a
committed tick and a frame allocate nothing. Excluded: the caller's input `Vec`
(host-owned, charged to the simulation arena), `EffectSink` implementations (host side),
`snapshot()`/`restore()` (not hot paths), and the `failures()` diagnostic log, which
grows by one record per failed tick.

### 8.7 Track A / Track B contract

Track B conforms to the memory model when, for the same manifest and inputs:

1. Its three arenas have the bases and capacities of §8.1 inside a linear memory of at
   least `initial_wasm_pages` pages.
2. It charges §8.3 in the same order, with the same alignment rule, so cursors and
   high-water marks after each tick and frame equal Track A's.
3. Every allocation failure surfaces as RESOURCE_LIMIT through the tick failure path
   (§6.5): no null dereference, no partial commit, committed state still valid.
4. Simulation resets after commit and rollback; frame resets only on host confirmation;
   persistent never resets; no general heap rewind exists.
5. Over 216,000 ticks with one frame each (test `m08`), every cursor stays within its
   capacity and returns to its post-init value per lifetime.

Track B may lay out bytes inside a charge however it likes, but MUST NOT allocate outside
these arenas after initialization.

## 9. RenderPacket v1 encoder (P4, RFC 0003 §14.2)

`World::build_render_packet(&PacketParams)` (`src/render.rs`) builds a frame from
**committed** state and encodes it as the `vudo_world_v1` RenderPacket v1 record, exactly
as `[[world_v1.records]]` `RenderPacket`, `RenderItem` and `RenderLight` in
`worlds/abi/vudo-world-v1.toml` declare (test `r02` parses the TOML offsets). The packet
bytes are the frame arena contents (§8.3): header at the arena's header charge, then the
items, then the lights. `PresentationFrame::packet()` returns them 8-byte aligned in
memory; the host copies them in `host_gpu_submit`, then the guest calls
`confirm_frame_consumed()`.

### 9.1 Profiles

This is the only kernel module that uses floating point (Profile B, RFC 0003 §4.1). It
reads `World::state()` and `World::previous_state()` and writes only the frame. Test `r06`
fails if any other `src/` file mentions a float type. Nothing in `PacketParams` (camera,
alpha, frame id, handles, lights) can reach the snapshot, the hash, or `WorldId`; test `r05`
builds packets with arbitrary values on every tick of the 3,000-tick script and compares
hashes and snapshots with a world that builds none (§21.1 item 10 on real packets).

### 9.2 Layout

| Offset | Field | Encoding |
|---:|---|---|
| 0 | Header.version | u16 = 1 |
| 2 | Header.flags | u16 = 0 |
| 4 | Header.size | u32 = `184 + 48·item_count + 32·light_count` |
| 8 | item_count | u32: entity items, then `extra_items` |
| 12 | light_count | u32 |
| 16 | frame_id | u64 (caller's counter) |
| 24 | camera_sector | 3 × i64 |
| 48 | view_matrix | 16 × f32, column-major `m[col*4+row]` |
| 112 | projection_matrix | 16 × f32, column-major |
| 176 | interpolation_alpha | f32 in `[0, 1]` |
| 180 | reserved | u32 = 0 |
| 184 + 48·i | RenderItem i | mesh u32, material u32, translation 3×f32, rotation 4×f32 (xyzw), scale 3×f32 |
| 184 + 48·n + 32·j | RenderLight j | kind u32 (1 directional, 2 point), color_rgba8 u32 (byte 0 = R), vector 3×f32, intensity f32, range f32, reserved u32 = 0 |

All values little-endian. Floats are IEEE-754 binary32 bit patterns.

### 9.3 Items and interpolation

Entity items come from the Presentation systems (`core.present.extract`: canonical
entity order) and all use `params.entity` (mesh, material, scale) with the identity
rotation `(0, 0, 0, 1)`: v1 bodies have no authoritative rotation. `params.extra_items`
(static scenery such as a ground plane) follow, unchanged.

Translations are metres relative to the origin of `camera_sector` (sector edge 1024 m,
RFC 0003 §12.2). v1 bodies live in sector (0, 0, 0). Per axis, with raw Q16.16 values:

```
origin = camera_sector · 1024 · 2^16                    (exact, i128)
c = cur − origin,  p = (prev − origin) if the entity existed last tick else c
t = f32( (f64(p) + f64(c − p) · f64(alpha)) / 65536 )
```

`prev` is the entity's position in `previous_state()`, the committed state of the tick
before the current one (the kernel rotates three state buffers on commit, so there is no
copy and no allocation). It equals the current state after `initialize` and after
`restore`; a failed tick changes neither. The sector delta is computed in integers before
any float conversion, as §12.2 requires. `alpha = 0` renders the previous tick exactly,
`alpha = 1` the current one. `render::presentation_translation` exposes the same function
for guest cameras that follow an entity.

### 9.4 Producer rules and errors

Checked before anything is charged or written:

| Condition | Error |
|---|---|
| A view/projection/scale/extra-item/light float is NaN or infinite; `alpha` not in `[0, 1]`; light kind not 1 or 2 | `InvalidPresentation` |
| entity items + extra items > `max_render_items` or > 65,536 | `RenderItemLimit` |
| lights > `max_lights` or > 256 | `RenderLightLimit` (the manifest's `max_lights` is now enforced per frame) |
| frame arena exhausted | `ResourceLimit` |
| a frame is pending | `NotConsumed` |

Any error leaves no frame pending and the frame arena reset (except `NotConsumed`, which
leaves the pending frame intact). The byte buffer is reserved at `initialize`
(`min(frame_arena_bytes, 184 + 48·max_render_items + 32·max_lights) + 7`), so building a
packet allocates nothing (`m09`).

Golden (`r01`, `worlds/conformance/render_packet/small_world_tick3.hex`): the §6 fixture
world at tick 3, `frame_id` 42, `camera_sector` (1, 0, −1), the `VIEW`/`PROJECTION`
constants of `tests/render_conformance.rs`, `alpha` 0.25, entity style mesh `0x04000001`,
material `0x0C000001`, scale 1; one extra ground item (mesh `0x04000002`, material
`0x0C000002`, scale (32, 1, 32)); one directional light. 408 bytes.
