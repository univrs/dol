# RFC 0010: Sound events and the streaming log (`world.sound.v1`)

Version 0.2.2 · Accepted (Amir, 2026-12-25: 0.1.2, and the §3.5 amendment at 20:25 CST) · 2026-12-25 · Builds on RFC 0003 (0.2.2) §3.5, RFC 0007 (0.1.1), RFC 0008 (0.1.2), RFC 0009 (0.1.0) · Design input: `worlds/lib/music/music_specs.md` §7 (revision 4)

## 1. Summary

Worlds record what sounds as VCIL v3 events in their own log. Hosts play those events and never feed anything back (music_specs §7). This RFC fixes three things the spec left to DOL:

1. **The sound event kinds** and their fields, in the range `0x8100–0x81FF`, and how a host learns the tick length.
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

- **Every** host drains, whether or not it keeps the narrative. A host that doesn't drain lets a music world fill its window and go silent with `dropped ≠ 0`.
- After `init()`, every `frame()` and every `tick()` (replay ticks included), the host:
  - reads `[input_log_ptr, input_log_ptr + input_log_len)`;
  - keeps or discards those records (a recording host appends them to its own store; /play may discard them);
  - calls `input_log_drain(record_count)`.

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
- **Segment.** A segment is the snapshot at tick T plus the records after T. A run's full narrative is its segments in order. A segment replays on its own by restoring the snapshot and feeding the records through `set_replay`.
  - **DOL worlds can't replay yet.** VUDO's replay driver needs the exports `scratch_ptr`, `set_replay`, `world_tick` and `tick`. The DOL compiler generates `snapshot`, `snapshot_ptr`, `scratch_ptr` and `restore` (RFC 0009), but not `set_replay` or `world_tick`. This RFC adds both to the DOL prelude (§8), with the same meaning as in the Rust Spirit runtime (`worlds/spirits/runtime/README.md`). Replay also needs the log to hold what each tick applied, which today it does not: §3.5.
  - **A segment must fit the world's scratch buffer.** `set_replay` decodes one whole log from scratch, so the scratch buffer bounds a segment's length. Hosts cut segments within it, for example at most 2^16 records (2 MiB), and the compiler sizes a world's scratch buffer to hold at least that. A chunked replay feed can come later.
- **Recapture on the fly.** Once a later segment's snapshot is stored, a host may archive or discard older segments, keeping only what it needs.
- **Hosts choose when to cut.** Choosing is host policy, for example every 2^16 records, or at Scene changes. Cutting never changes the world: `snapshot()` doesn't change the state hash, and the world isn't restored.
- **The host's own cap.** The Rust runtime's 2^20-record cap, and any host store limit, now apply per segment, not per narrative.
- **Run records.** VUDO's `RunCore.vcil_log` holds one log today, so run records must hold segments, for example a core per segment that names the previous core's sha256, as V6's ForkPoint names its parent. The design belongs to VUDO (§8).

Sharing segments over nexus and choosing what a node keeps is for VUDO and Nexus. This RFC defines only what a segment is.

### 3.5 Recorded commands: replay for DOL worlds (amendment, accepted)

**The gap.** A Rust Spirit turns host input into commands in `frame()` and writes each tick's command as that tick's input record, so replay feeds the records back and the ticks redo the same work. A DOL world reads host input directly (`host_input_poll` in `ui.frame`), and the prelude writes a `none` input record for every tick. The log says *that* a tick ran, not *what it applied*, so `set_replay` would have nothing to feed back.

**The rule.** A DOL world changes its state only inside ticks, and each tick applies at most one **command**, which the prelude writes as the tick's input record. Everything a frame reads (input, time, surface size) only shapes the next command and what is drawn. Replay feeds the recorded commands back; the frame path does not run.

The checklist already has this shape: the UI writes an intent (`ASK`) in `frame()`, and `step()` applies it inside the tick. The amendment makes the intent pass through the log.

**The command record.** A new VCIL v3 input kind, `4 command`, for DOL worlds. It is input, not an event (bit 15 clear), so replay consumes it and it counts as the tick's record. Hosts never decode input kinds (VUDO's driver and browser player treat every record without bit 15 as input), and the Rust runtime uses 0–3, so kind 4 is reserved in `worlds/spirits/runtime/README.md` and the runtime's `log.rs` so that no later Rust kind reuses it:

```text
  0  u64     tick        the tick that applies it
  8  u16     kind        4 command (0 none = a tick with no command)
 10  u16     aux         command code: 1 … 0xFEFF the world's,
                         0xFF00 … 0xFFFE a queued action
 12  u32     subject     an argument (an item, an entity, a voice …)
 16  u32     reserved = 0
 20  i32[3]  args        three more arguments
```

A tick with code 0 writes a `none` record, as today, so a world that never issues a command logs exactly what it logs now.

**The prelude function.** The world calls it once at the start of a tick, in place of `begin_tick(tick)`:

```text
sex fun tick_command(tick: i64, code: i32, subject: i32, a0: i32, a1: i32, a2: i32) -> i32
```

- **Live:** writes the tick's input record from its arguments (`none` when `code` is 0) and returns `code`.
- **In replay:** ignores its arguments, takes the next input record of the replay log (which `set_replay` has already checked is for `tick`), and returns its code. When the replay log runs out, the world is live again.
- Either way the prelude keeps the applied command, so `command_subject()` and `command_arg(i)` (i = 0, 1, 2) read the rest of it.
- `code` outside 0 … 0xFEFF (the action range above it is the compiler's, see "Actions called outside a tick" below), or a negative `subject`, is INVALID_ARGUMENT (−2): nothing is recorded and the tick applies no command.
- It returns −1 when the tick applied a queued action instead. The world's command then waits (see below).
- `begin_tick(tick)` stays, as `tick_command(tick, 0, 0, 0, 0, 0)`. `check_rules(tick)` is unchanged: it writes the input record only if the tick has none yet.

The checklist's `step()` becomes:

```text
sex fun step() -> i32 {
    let t = next_tick()
    let c = tick_command(t, ASK, 0, 0, 0, 0)
    if c >= 0 { ASK = 0 }
    if c >= 1 && c <= item_count() { let ok = toggle(1, c - 1) }
    if c == 9 { let ok = publish(1) }
    check_rules(t)
    return commit()
}
```

**The generated replay exports**, with the Rust runtime's meanings:

- `world_tick() -> i64`: the **committed** tick, as in the Rust runtime, kept by a counter in the prelude: 0 after `init`, T after `restore` to T, and one more for each committed tick. It must not be derived from the log: after a drain the window holds no input record, and after `restore` the restarted log holds none either. VUDO's replay loop calls `tick()` until `world_tick()` reaches the segment's last tick, and stops on a stall. A world that defines `world_tick` itself (the checklist does) must drop it: it becomes a reserved prelude name.
- `set_replay(len) -> i32`: decodes the VCIL v3 log in `scratch[..len]`. It returns −2, with no change, for a wrong magic, version or record size, `dropped ≠ 0`, an unknown input kind, a gap between input ticks, or a nonzero reserved field. Events are skipped (a replay regenerates them). Input records at or before `world_tick()` are skipped, and the next one must be for `world_tick() + 1`.
- `scratch_ptr` (RFC 0009): a world with `set_replay` gets a scratch buffer of at least 48 + 32 × 2^16 bytes, so a §3.4 segment fits.

**What makes replay exact.**

- Frame reads that reach state only through the command are covered by the log. The number of ticks a frame runs depends on the clock, but each tick writes its own record, so replay runs the same ticks.
- **Actions called outside a tick.** A host may call an action entry point directly (G3's page calls to `publish` and `toggle`). Today a refused call records `0x8006 ACTION_REFUSED` on the frame path, which replay never runs, so the regenerated events would differ at the first one. The proposed rule (§9, question 8): an action called outside a tick is **queued as a command** for the next ticks.
  - **Codes.** The compiler gives each action a code in `0xFF00 … 0xFFFE`, in declaration order. A world's own command codes are `1 … 0xFEFF`, and `tick_command` refuses a world code in the action range (INVALID_ARGUMENT). The action's arguments become the command's subject and args. An action with more than four integer arguments cannot be called from the host (compile error).
  - **The return is never a verdict.** Out of a tick an action returns **2** = queued, for a later tick, or RESOURCE_LIMIT (−4) when the queue (64 commands) is full. It never returns 0 or 1 out of a tick, so a caller can't mistake "queued" for "applied". Inside a tick (called from world code) an action runs at once and returns its verdict, 1 or 0, as today.
  - **Where the verdict goes.** It comes at the tick that applies the command. A refusal is `0x8006` at that tick, and a success is the state change plus any observable. So a host that wants the verdict calls the action, runs a tick, then reads the log: the refusal is at tick N + 1, not at the committed tick of the call.
  - **One command per tick: the queue first.** `tick_command` applies the head of the queue, if any. It runs the action itself, writes the command record with the action's code, and returns **−1**, meaning "this tick applied a queued command, so yours waits". The world keeps its intent for the next tick (`if c >= 0 { ASK = 0 }`), so a click is delayed by the queued page calls, never lost. With an empty queue, `tick_command` applies the world's command as above.
  - **Replay is the same.** When the record's code is in the action range, `tick_command` runs that action and returns −1; otherwise it returns the code. The tick then runs the action, its norms and its refusal events, and replay regenerates them, so G3's "direct calls are refused and logged" still holds. The evidence changes shape: call, tick, then the refusal at tick N + 1.
  - **The alternative:** an out-of-tick call returns false and records nothing. It's simpler, but G3's evidence would become "refused, not logged".
  - **Tests that change:** `tests/checklist_laws.rs` (12 tests) and VUDO's `g3-checklist-play.mjs` call `toggle` and `publish` from the host and assert the verdict at once. Under the queue they assert after a tick. Laws L1–L6 still hold. VUDO updates its tests and the G3 evidence when this is built.
- A world that changes state on the frame path (assigns a committed variable outside a tick), or a tick that reads `host_input_poll` or the clock itself instead of through the command, breaks replay. The oracle is a replay test: a live run's segment, replayed in a fresh instance, reaches the same state hash at every tick and regenerates the same events. Every committed DOL world gets this test. A compile-time check is possible later (§9, question 7).

## 4. Sound event kinds (`0x8100–0x81FF`)

Kinds in this range are sound. A host can therefore tell them apart from rule, norm and observable events by the range alone; the nexus node filters on it (music_specs §7, "Nexus"). Field types are those of the v3 event record.

| Kind | Name | `aux` | `subject` | `v0` | `v1` | `v2` |
|---|---|---|---|---|---|---|
| `0x8100` | reserved (see "The tick length" below) | | | | | |
| `0x8101` | envelope | sustain ‰, 0 … 1,000 | envelope id, 0 … 255 | attack µs ≥ 0 | decay µs ≥ 0 | release µs ≥ 0 |
| `0x8102` | voice | 0 | voice id, 0 … 255 | timbre: 0 sine, 1 triangle, 2 saw, 3 square, 4 noise | envelope id, 0 … 255 | 0 |
| `0x8103` | note | loudness ‰, 0 … 1,000 | voice id, 0 … 255 | pitch in mHz, 1 … 2^31 − 1 | offset µs after its tick, 0 … tick length | length µs ≥ 1 |

- **Validation.** A field outside its range, or a nonzero field the table marks 0, is `INVALID_ARGUMENT`, and nothing is recorded.
- **Ids.** The guest picks its own ids, and the host never returns one.
  - A note on an undefined voice, or a voice whose envelope is undefined, is recorded anyway, and hosts play nothing for it.
  - The world doesn't check this, because doing so would make sound definitions part of its state.
- **Timbre.** Partials tables from `world.asset` (music_specs §7) are a later kind in this range and are not part of v1.
- **The tick length.** The world declares its tick length with `const WORLD_TICK_US: i64 = …` (1 … 1,000,000). The compiler generates an optional export `world_tick_us() -> i32` returning it, and hosts read it once, at load.
  - A world that records sound without declaring `WORLD_TICK_US` fails to compile.
  - Earlier drafts (music_specs §7, revision 4) proposed a `0x8100` clock event, emitted first in every log. It was dropped in the VUDO host review (2026-12-25): a segment cut live has no clock record, while its replay goes through `restore()` and would re-emit one, so the regenerated log would have one extra event and the in-order event comparison would fail. A constant read once has nothing to store with snapshots and nothing to compare.
  - `0x8100` stays reserved; recording it is `INVALID_ARGUMENT`.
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

- **The family.** `world.sound.v1` is a new deniable family with no imports. It maps to `CapabilityType::WorldSound`, appended to `CapabilityType` in `vudo_vm/src/capability.rs` only: world families map through `capability.rs`, and `sandbox.rs`'s `CapabilityType` has no `World*` variants (corrected after vudo#64, which adds it with `Family::Sound` and the `world_sound` manifest name).
- **What it gates.** It gates only whether a host **plays** sound. A world records sound events whether the capability is granted or not, and never asks: the music library never calls `host_capability_query` for sound.
- **Denied runs.** The state hash and the recorded events are identical with WorldSound granted or denied. That is the negative oracle in music_specs §7, requirement 2.

## 7. Compatibility

- **Additive for hosts.** `input_log_drain` and `world.sound.v1` are optional, and a host that knows neither keeps working.
- **Existing records.** Events below `0x8100` are unchanged.
- **Breaking for one case.** A world that records more than 1,024 events in a single tick gets `RESOURCE_LIMIT` (§5). No committed world does this.
- **The DOL prelude.** Its `vcil_record_event` gains the sound kinds and the caps. Worlds that record no sound and don't drain compile to the same log behaviour, plus the drain export.

## 8. Work, once accepted

**DOL (this session):**
- the prelude: the drain export, sound kinds, caps, `world_tick_us()` from `WORLD_TICK_US`, and the compile-time bound check;
- replay for DOL worlds (§3.5): the `4 command` input kind, `tick_command` with `command_subject`/`command_arg`, the generated `set_replay` and the committed-tick counter behind `world_tick`, the out-of-tick action queue (question 8), kind 4 reserved in the Rust runtime's `log.rs`, a scratch buffer that holds a segment of 2^16 records, the checklist moved onto `tick_command`, and a replay test for every committed DOL world;
- `worlds/abi/vudo-world-v1.toml`: the `world.core.v1` notes, the `world.sound.v1` family and the status rows;
- conformance fixtures;
- tests: a live frame-script run and a `tick()` run produce the same events, and so do granted and denied runs.

**VUDO:**
- every host drains after `init()`, every `frame()` and every `tick()`; the driver builds its outcome, events and run records from its own store instead of `input_log()`;
- run records hold segments (§3.4), designed by VUDO;
- replay takes a segment: restore its snapshot, then `set_replay`;
- the Web Audio host (music_specs §7, requirements 4, 6 and 7);
- `WorldSound`.

**Nexus:**
- filter the sound range from broadcast;
- store segments;
- a `WorldSound` arm at the pin bump.

## Changelog

| Version | Change |
|---|---|
| 0.1.0 | Draft |
| 0.1.1 | After the VUDO host review (2026-12-25): every host drains (§3.2); DOL worlds gain `set_replay` and `world_tick` so segments replay (§3.4); segments fit the scratch buffer, 2^16 records; run records hold segments (VUDO); the `0x8100` clock event is replaced by the `world_tick_us()` export (§4). |
| 0.1.2 | Accepted by Amir (2026-12-25): all four §9 decisions. |
| 0.2.0 | Amendment (Draft): §6 corrected: `WorldSound` is in `capability.rs` only (vudo#64). Recorded commands, so DOL worlds replay (§3.5); §8's replay item expanded; §9 questions 5–8. The DOL half of 0.1.2 (drain, sound, caps, `world_tick_us`) is built (dol#176). After the VUDO driver review (2026-12-25): `world_tick` is the committed-tick counter, not derived from the log; kind 4 is reserved in the Rust runtime; host calls to actions outside a tick are queued as commands (question 8), with return 2 = queued (never a verdict), action codes `0xFF00 … 0xFFFE`, the queue before the world's own command, and `tick_command` returning −1 so the world keeps its intent. |
| 0.2.1 | Accepted by Amir (2026-12-25), questions 5–8 as proposed. As built: "inside a tick" means between `begin_tick` and the end of `check_rules`; an out-of-tick action call whose actor is not a u32, or whose other arguments are not i32, returns INVALID_ARGUMENT (−2) and is not queued; the host entry is exported under the action's name and returns i32, while world code still calls the action and gets `bool`; a tick that calls no `tick_command` records kind 0 from `check_rules`; `restore` cancels a replay in progress. |
| 0.2.2 | Restore and replay, as built for segments (§3.4; vudo#72): after `restore` to tick T, `world_tick()` is T and the log restarts at T + 1. `set_replay` skips records at or before T and requires T + 1 next (−2 otherwise). Kind 4 commands replay after a restore as from `init`. `restore` **clears** the out-of-tick action queue and the one-command-per-tick guard: queued host calls are not committed state, so a restored instance runs exactly as a fresh one restored from the same snapshot. |

## 9. Decisions (accepted)

Amir accepted all four on 2026-12-25 (18:45 CST, confirmed directly): the streaming log, so a narrative has no length limit; the caps in §5 as written; the kinds and field ranges in §4; and the tick length through `world_tick_us()`.

### As proposed

1. Accept the streaming log (§3), or prefer a fixed, larger buffer.
2. The cap values in §5, including the new overall `EVENTS_PER_TICK`.
3. The kind numbers and field ranges in §4.
4. The tick length from a declared `WORLD_TICK_US` constant, read through `world_tick_us()` (§4), replacing music_specs' `0x8100` clock event.

### Amendment 0.2.0 (accepted)

Amir accepted questions 5–8 as proposed on 2026-12-25 (20:25 CST), question 8 included: actions called outside a tick are queued as commands.


5. The command record: input kind `4 command` with a 16-bit code, a `u32` subject and three `i32` arguments, written by `tick_command` (§3.5).
6. `world_tick` becomes a generated, reserved name, so the checklist drops its own (its G3 count goes from 64 to 63 lines).
7. Replay exactness checked by a replay test for every committed world (proposed), or also by a compile-time check that no committed variable is assigned on the frame path and that no tick reads input or the clock directly (later, if the tests show a need).
8. Actions called outside a tick: queued as commands, returning 2 = queued, with the verdict logged at the applying tick and the queue before the world's own command (proposed); or refused with false and nothing recorded, which changes G3's evidence to "refused, not logged".
