# RFC 0010: Sound events and the streaming log (`world.sound.v1`)

Version 0.1.0 · Draft · 2026-12-25 · Builds on RFC 0003 (0.2.2) §3.5, RFC 0007 (0.1.1), RFC 0008 (0.1.2), RFC 0009 (0.1.0) · Design input: `worlds/lib/music/music_specs.md` §7 (revision 4)

## 1. Summary

Worlds record what sounds as VCIL v3 events in their own log. Hosts play those events and never feed anything back (music_specs §7). This RFC fixes three things the spec left to DOL:

1. **The sound event kinds** and their fields, in the range `0x8100–0x81FF`.
2. **Per-tick caps**, enforced inside the world.
3. **How long a narrative can be.** Amir's direction (2026-12-25): "raise the limit to as much as needed, or be able to clean up memory and recapture on the fly what we need, for entire orchestrations of music to work in sync with the World playing Scenes." The answer here is a **streaming log**:
   - The host drains the records it has read, so the world's buffer never fills.
   - The host keeps the narrative as **segments** that start at snapshots, so a narrative has no length limit and any part of it can be replayed.

## 2. Where the limit really is

- **In the world.** A DOL world keeps its log in a static buffer of `RULE_LOG_RECORDS` = **16,384** records (512 KiB; `src/wasm/rules.rs`). That buffer runs out first.
  - With one input record per tick at 60 Hz, it is full after about 4.5 minutes, with no sound at all.
  - With 8 notes per tick, it is full in about 30 seconds.
  - The Rust Spirit runtime's cap is 2^20 records.
- **What happens when it is full.** The world refuses further records and counts them in `dropped`, and a log with `dropped ≠ 0` won't replay.
- **Hosts only read.** Today a host reads `input_log_ptr` and `input_log_len` and never frees anything, so the whole narrative must fit in the guest's memory.

Making the buffer larger only postpones the problem: memory grows with play time. Draining removes it.

## 3. The streaming log

### 3.1 The export

A new optional export in `world.core.v1`:

| Export | Meaning |
|---|---|
| `input_log_drain(count: i32) -> i32` | The host has stored the first `count` records of the log. The world removes them and moves the rest to the front; the header's `record_count` falls by `count`. Returns `SUCCESS`. Returns `INVALID_ARGUMENT` when `count` is negative or larger than `record_count`, and nothing changes. |

- **What does not change.** The header, the record layout and the version (3) are unchanged. `dropped` is never reset by a drain.
- **Where the narrative lives.** The host knows how many records it has drained, so a record's position in the narrative is the number drained before it plus its index in the window. The narrative is the drained records, in order, followed by the window.
- **Optional, and the guest opts in.** A world that does not export `input_log_drain` keeps today's behaviour. A host that never drains keeps today's behaviour too. The DOL compiler adds the export to every world that has the rule log (RFC 0007).

### 3.2 The host contract

- After every `frame()`, and after every `tick()` a headless driver runs, a host that records the narrative:
  - reads `[input_log_ptr, input_log_ptr + input_log_len)`;
  - appends its records to its own store;
  - calls `input_log_drain(record_count)`.
- This holds even when no audio is being played: sound is a record, not output.

### 3.3 Why draining cannot change what the world does

What the world records must never depend on when the host drains, or a live run and its replay would differ. The rule is that a correctly draining host never fills the window:

- A tick writes at most one input record plus `EVENTS_PER_TICK` events (§5).
- `frame()` runs at most `MAX_CATCH_UP` ticks (RFC 0003 §3.5 default: 4).
- So a frame writes at most `MAX_CATCH_UP · (1 + EVENTS_PER_TICK)` records: 4 · (1 + 1,024) = **4,100**. That is under the 16,384-record window.
- A host that drains after every call therefore never sees the window full. A full window means the host stopped draining. That is a host fault, and it is reported as today: `dropped` counts, and replay refuses the log.

The compiler checks the window against the bound. A world whose `MAX_CATCH_UP` and caps don't fit fails to compile, with an error naming the numbers. No world can configure either one today, so this cannot happen yet.

### 3.4 Segments: narratives as long as needed

A host may cut the narrative into segments:

- At a tick T, after the tick has committed, the host calls `snapshot()` (RFC 0009) and stores the snapshot as the start of a new segment.
- **Segment.** A segment is the snapshot at tick T plus the records after T. It replays on its own with `replay_from(snapshot, records)`, and a run's full narrative is its segments in order.
- **Recapture on the fly.** Once a later segment's snapshot is stored, a host may archive or discard older segments, keeping only what it needs.
- **Hosts choose when to cut.** Choosing is host policy, for example every 2^16 records, or at Scene changes. Cutting never changes the world: `snapshot()` doesn't change the state hash, and the world isn't restored.
- **The host's own cap.** The Rust runtime's 2^20-record cap, and any host store limit, now apply per segment, not per narrative.
- **Clock in every segment.** A segment is a log in its own right, so its first event must be a clock event (§4). When the host cuts a segment, the clock event it needs is the last one already recorded. The host stores it with the snapshot, so each segment can place its notes. After a `restore()`, the world re-emits the clock itself (§4).

Sharing segments over nexus and choosing what a node keeps is for VUDO and Nexus. This RFC defines only what a segment is.

## 4. Sound event kinds (`0x8100–0x81FF`)

Kinds in this range are sound. A host can therefore tell them apart from rule, norm and observable events by the range alone; the nexus node filters on it (music_specs §7, "Nexus"). Field types are those of the v3 event record.

| Kind | Name | `aux` | `subject` | `v0` | `v1` | `v2` |
|---|---|---|---|---|---|---|
| `0x8100` | clock | 0 | 0 | tick length in µs, 1 … 1,000,000 | 0 | 0 |
| `0x8101` | envelope | sustain ‰, 0 … 1,000 | envelope id, 0 … 255 | attack µs ≥ 0 | decay µs ≥ 0 | release µs ≥ 0 |
| `0x8102` | voice | 0 | voice id, 0 … 255 | timbre: 0 sine, 1 triangle, 2 saw, 3 square, 4 noise | envelope id, 0 … 255 | 0 |
| `0x8103` | note | loudness ‰, 0 … 1,000 | voice id, 0 … 255 | pitch in mHz, 1 … 2^31 − 1 | offset µs after its tick, 0 … tick length | length µs ≥ 1 |

- **Validation.** A field outside its range, or a nonzero field the table marks 0, is `INVALID_ARGUMENT`, and nothing is recorded.
- **Ids.** The guest picks its own ids, and the host never returns one.
  - A note on an undefined voice, or a voice whose envelope is undefined, is recorded anyway, and hosts play nothing for it.
  - The world doesn't check this, because doing so would make sound definitions part of its state.
- **Timbre.** Partials tables from `world.asset` (music_specs §7) are a later kind in this range and are not part of v1.
- **The clock.** The world declares its tick length with `const WORLD_TICK_US: i64 = …`.
  - The compiler's log prelude records the clock event first in every log: at `init` (tick 0) and again after a `restore()`.
  - A world that records sound without declaring `WORLD_TICK_US` fails to compile.
  - A world may not record `0x8100` itself: that is `INVALID_ARGUMENT`.
- **Kind numbers.** `0x8104–0x81FF` are reserved for later sound kinds.

## 5. Per-tick caps (enforced in the world)

| Cap | Value | Past the cap |
|---|---|---|
| `SOUND_NOTES_PER_TICK` | 64 notes | `RESOURCE_LIMIT` (−4): not recorded, **not** counted in `dropped` |
| `SOUND_DEFS_PER_TICK` | 32 envelope and voice definitions | `RESOURCE_LIMIT` (−4), as above |
| `EVENTS_PER_TICK` | 1,024 events of every kind | `RESOURCE_LIMIT` (−4), as above |

- **Where they are enforced.** The caps are enforced by `vcil_record_event` inside the world, so they are the same on every host. The counters reset when the next tick begins.
- **Why `dropped` doesn't change.** A cap refusal depends only on the world's own calls, so a replay meets it again, and `dropped` stays reserved for host faults.
- **The values.**
  - 64 notes per tick is 3,840 notes per second at 60 Hz, enough for full orchestration.
  - `EVENTS_PER_TICK` exists for the bound in §3.3. Before this RFC, rule and norm events had no cap. A world refusing more than 1,024 actions in one tick now gets `RESOURCE_LIMIT` for the extras instead of filling its log.

## 6. `world.sound.v1`

- **The family.** `world.sound.v1` is a new deniable family with no imports. It maps to `CapabilityType::WorldSound`, appended at the end of both enums in `vudo_vm` (`capability.rs`, `sandbox.rs`).
- **What it gates.** It gates only whether a host **plays** sound. A world records sound events whether the capability is granted or not, and never asks: the music library never calls `host_capability_query` for sound.
- **Denied runs.** The state hash and the recorded events are identical with WorldSound granted or denied. That is the negative oracle in music_specs §7, requirement 2.

## 7. Compatibility

- **Additive for hosts.** `input_log_drain` and `world.sound.v1` are optional, and a host that knows neither keeps working.
- **Existing records.** Events below `0x8100` are unchanged.
- **Breaking for one case.** A world that records more than 1,024 events in a single tick gets `RESOURCE_LIMIT` (§5). No committed world does this.
- **The DOL prelude.** Its `vcil_record_event` gains the sound kinds and the caps. Worlds that record no sound and don't drain compile to the same log behaviour, plus the drain export.

## 8. Work, once accepted

**DOL (this session):**
- the prelude: the drain export, sound kinds, caps, the clock from `WORLD_TICK_US` at init and after restore, and the compile-time bound check;
- `worlds/abi/vudo-world-v1.toml`: the `world.core.v1` notes, the `world.sound.v1` family and the status rows;
- conformance fixtures;
- tests: a live frame-script run and a `tick()` run produce the same events, and so do granted and denied runs.

**VUDO:**
- hosts drain after every call and store segments;
- `replay_from` takes a segment;
- the Web Audio host (music_specs §7, requirements 4, 6 and 7);
- `WorldSound`.

**Nexus:**
- filter the sound range from broadcast;
- store segments;
- a `WorldSound` arm at the pin bump.

## 9. Decisions for Amir

1. Accept the streaming log (§3), or prefer a fixed, larger buffer.
2. The cap values in §5, including the new overall `EVENTS_PER_TICK`.
3. The kind numbers and field ranges in §4.
4. The clock from a declared `WORLD_TICK_US` constant (§4).
