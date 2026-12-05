# World Kernel v1 — Track A Reference Specification

Status: P1 draft (RFC 0.2.2 milestone "World Kernel v1 — Headless, Deterministic, Restorable").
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
| 52 | 4 | u32 | max_render_items | declared only (host) |
| 56 | 4 | u32 | max_lights | declared only (host) |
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
2. Candidate = clone of the committed state, `candidate.tick = T`.
3. Inputs are sorted by `(tick, player_key_bytes, sequence)` and frozen. Every record must
   have `tick == T` (late/early input policy: **Reject**); duplicate `(player, sequence)` is
   rejected; Spawn/SetVelocity velocities must be within ±4.0 per axis.
4. Authoritative systems run sequentially in schedule order (§5.4) on the candidate.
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
Stale entity handles in commands fail the tick.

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
their body type is `fn(&WorldState, &mut PresentationFrame)`: it cannot obtain mutable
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
