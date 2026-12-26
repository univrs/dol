# Music specs: the primitives of Narrative Design

> **Status:** design spec, approved by Ardeshir on 2026-12-25. Not implemented yet.
> **Revision 5 (2026-12-25):** RFC 0010 (dol#173) is now the normative source for §7, and this section follows it:
> - The tick length is a generated export, `world_tick_us()`. `0x8100` stays reserved.
> - Caps are 64 notes, 32 definitions and 1,024 events per tick.
> - A streaming log replaces the log-cap trade-off.
> - Ardeshir approved the ADR-015 amendment, implemented in dol#172, so the library-trait blocker is resolved.
> **Revision 4 (2026-12-25):** after the DOL review, which compiled the sketches:
> - Library traits need an ADR-015 amendment, waiting on Ardeshir. That is the one open blocker.
> - Laws need hand-written Lean proofs.
> - `same` needs a `fits()` guard.
> - Rhythm is a function of the tick, not a Strudel query.
> - The sketch syntax is fixed (newline fields, a `docs` block on every gen and trait).
> **Revision 3 (2026-12-25):** after the nexus and second VUDO reviews: per-tick cap refusals are not counted in `dropped`; the clock is re-emitted at the start of every log; sound kinds move to their own range `0x8100–0x81FF` so DOLOS can filter them; the record hash wording is fixed; no `sound_hash` field; timing: MISSION64 G3 has passed, so sound lands when ready (§7, "Nexus").
> **Revision 2 (2026-12-25):** §7 is rewritten after the VUDO host review. Sound is now VCIL events in the world's own log, not host imports. The old shape broke three requirements (§7, "Why events").
> **Author:** Elixir, the design arm (elixir.univrs.io), at Ardeshir's direction.
> **Copies:** this same text is in univrs/dol (`worlds/lib/music/music_specs.md`) and univrs/vudo (`docs/spec/music_specs.md`). Change both together. Elixir keeps the vocabulary.
> **For:** the DOL 0.9 → 1.0 session (libraries and the world ABI) and the VUDO / nexus session (hosts).

## 1. Why

Univrs designs worlds from first principles. The first two are already playable on elixir.univrs.io, vudo.univrs.io/play and nexus:

- **Principle 0, Being:** change, or nothing changing, as the change of a thing. ("A thing is what keeps its past.")
- **Principle 1, Life:** motion of a being over time. ("A form holds while everything in it changes.")

**Principle 2, Dimensionality,** is *manifesting meaning at the convergence of Life, Being and Change*. Its first medium is **sound**. Every sound is movement in time. Instinctive actors carry emotional states, and those states show as movement. The movement becomes heartbeats, cries, shouts, songs and noise. The world witnesses the sound, and other actors perceive it as meaning. Designing with that whole chain is **Narrative Design**.

So the goal is that playgrounds **sing, shout and dance to a rhythm** that actors feed them as beats, tones and pitches. The principles must be written in code once, as primitives that every playground can `use`, rather than rewritten by hand in each one. Today Principles 0 and 1 are each about 1,200 lines of hand-written fixed-point code. The principles appear in them only as rule names such as `one.change_goes_on`.

## 2. Decisions (approved)

1. **Primitives first.** We write the vocabulary and its laws before building the Principle 2 playground. The playground is the first thing built on them.
2. **No new language keywords.** Everything here is a library, made from features DOL already has: `gen` records and enums, `trait`s with `fun`s and `law`s, `rule`s with `holds`, lambdas and closures, and `use`.
   - This is how the JavaScript music ecosystem works (§9): Tonal, Strudel, Tone.js and Elementary add no language features.
   - A language change is justified only by an abstraction that makes higher levels simpler without complicating the core. Nothing here needs one.
3. **The principles are laws, and the laws are proved.** Each principle is a `trait` whose `law`s are proved in Lean by `dol-check --verify`, as `credit.escrow` is today. That is the abstraction that earns its place: the principles are not only named, they are proved.
   - **Library traits (ADR-015 amendment, approved by Ardeshir 2026-12-25).** A library module loaded with `use` may now hold a `pub trait`. Its funs are importable with `use`, and its laws stay in the library for `dol-check --verify`. The implementation is univrs/dol#172. Before the amendment, libraries could hold only funs, consts, gens and `sex var`s.
   - **What "proved" costs.** `dol-check --verify` generates each law's statement in Lean (`u64` becomes `UInt64`, wrapping as in WASM). The gate then needs a **hand-written proof theorem for every law**, as in `lean/DolLean/Proofs/Credit/Escrow.lean`, with the module imported by DolLean. Every law in §4 needs proof-writing time.
4. **Sound is witnessed by the world, and played by the host.** A world never computes audio samples. It records *what sounds* as events in its own log, the narrative, and the host plays them (§7), in the way of Elementary and Tone.js. Sound never changes the state hash, so a world that is denied sound, or played silent, is the same world.
5. **Play is shared.** Many actors share one Play, each acting from within their own Scene. The primitives assume many actors from day one. The first playground may run with one actor.

## 3. The frame: Play, Scene, Actor, Act, Narrative

| Word | Meaning | In DOL / VUDO |
|---|---|---|
| **Play(ground)** | The shared space where play happens. What the code calls a *world*. | A VUDO world (`vudo_world_v1`). The ABI keeps its name. "Play" is the design vocabulary. |
| **Scene** | The Play as one actor perceives it, from their own perspective and seeing their own role. | A `gen`: the actor's view (what they see, hear and can act on), computed from the shared state. |
| **Actor** | Anyone who acts: a person, or an instinctive being in the Play (a creature, a light, a heart). | A `gen` with an id, a role and an inner state (§6). |
| **Act** | One action by an actor at a tick: a tap, a key, a beat fed in, a nudge, a cry. | An input or event in the world's VCIL log, carrying the actor's id. |
| **Narrative** | A series of Scenes and Acts by Actors in a shared Play, stretching across time. | The world's event log, which already replays exactly. A narrative can be replayed, watched from a larger perspective or continued. |

Sketch (not yet compiled):

```dol
module play @ 0.1.0

pub gen Actor {
    id: u32
    role: u32        // index into the Play's roles
}

docs {
    Anyone who acts in the Play. A Scene is not stored: it is a pure
    function of the shared state and one Actor, so every actor's view
    of the same Play always agrees.
}

pub gen Act {
    tick: u64
    actor: u32       // Actor.id
    kind: u32        // tap, key, beat, nudge, voice ...
    value: i64
}

docs {
    One action by one actor at one tick. The narrative is the series of Acts.
}
```

**Law of the frame (rule in every Play):** *the narrative only grows.* Acts are never removed or reordered. This is Principle 0's "the past is kept", applied to the Play itself.

## 4. The ladder: each principle built from the one below

### Rung 0 · Being (`principle.change`)

- A *thing* has a *state*.
- A *change* moves it from one state to the next.
- The *past is kept*: a thing's history only grows.
- *Rest* is no change.

```dol
pub gen Thing {
    state: u64
    changes: u64
}

docs {
    A thing and the count of its changes: what it is, and how much past it keeps.
}

trait principle.change {
    docs {
        Being: a change moves a thing to a new state; rest changes nothing;
        the past is kept.
    }

    fun change(t: Thing, to: u64) -> Thing {
        if to == t.state { return t }      // rest: nothing changes
        return Thing { state: to, changes: t.changes + 1 }
    }
    // The past is kept (with a fits() guard as in credit.escrow, so u64 never wraps).
    law the_past_is_kept(t: Thing, to: u64) {
        fits(t) implies change(t, to).changes >= t.changes
    }
}
```

### Rung 1 · Life (`principle.motion`)

- Motion is change over time: a *path* traced at a *rate*.
- Motion that returns to where it began is a *cycle*. It has a *period*: the number of ticks to return.
- Life keeps moving: change is owed again within a deadline. This is already a rule in Principle 1 (`one.change_goes_on`).

### Rung 2 · Dimensionality (`music.*`)

| Primitive | What it is | Built from |
|---|---|---|
| **Vibration** | A cycle in a medium. It travels as **pressure**. | a cycle (rung 1) |
| **Frequency** | Cycles per second: what we hear as **pitch**. Carried in the ABI as millihertz (§7). Exact ratios live in the library's `Ratio`, not in the ABI. | a vibration's period |
| **Ratio / Interval** | Two frequencies compared, `num:den`. A simple ratio is an interval: 2:1 octave, 3:2 fifth, 4:3 fourth, 5:4 major third, 6:5 minor third. | two frequencies |
| **Rhythm** | A cycle of acts: a pattern that is a function of the **tick**. It returns the next note's fields, or a count with an accessor, or it records its note events directly through `vcil_record_event`. (A Strudel-style `query(t₀, t₁)` that returns a list of events does not compile to WASM today: there are no list-typed parameters or results, no lists of records and no `Option<record>`, closures can't capture records (ADR-017), and closures aren't exported (ADR-020).) | a cycle, and Acts |
| **Envelope** | The shape of one sound in time: attack, decay, sustain, release. A cry rises and breaks, and a shout attacks hard. | change over a sound's life |
| **Timbre** | The mix of cycles inside one sound: its partials (harmonics). It is why a voice and a bell differ at the same pitch. | many vibrations at once |
| **Loudness** | The pressure's strength, in permille (0–1000) for the ABI. | a vibration's amplitude |
| **Voice** | An actor's sound: a heartbeat, a cry, a shout, a song, a noise. It is a timbre, an envelope and a pitch contour. | all of the above |
| **Emotion** | An actor's inner state as arousal and valence (§6), which drives how its voice sounds. | §6 |
| **Manifestation** | How one motion is perceived: as sound, colour, form, feeling and number (§5). | everything |

**The bridge between rungs 1 and 2: rhythm and pitch are one thing at two speeds.** Below about 20 Hz a repeating cycle is heard as a pulse, a rhythm. Above it, the same cycle is heard as a pitch (Warren; §9). So a 3:2 polyrhythm and a perfect fifth are the *same ratio*, heard at different time scales. That is how motion (Life) becomes meaning (Dimensionality), and it belongs in the library as one `Ratio` used by both rhythm and harmony.

Sketch of harmony with laws Lean can state. Integers only: Lean refuses division and floats, so ratios compare by cross-multiplying. Ratio is `u64` and wraps like WASM, so `same` is a true equivalence only while the products fit in 64 bits. `stacking_order_is_free` holds even under wrapping, because multiplication mod 2^64 commutes. Any law that relates `same` to "equal intervals" carries a `fits()` guard, as `credit.escrow` does. The DOL session checked this shape: as free `pub` items, a world can `use music.harmony.{ Ratio, same, stack }`, and fifth + fourth = octave returns 1 in wasmtime.

```dol
module music.harmony @ 0.1.0

pub gen Ratio {
    num: u64
    den: u64
}

docs {
    Two frequencies compared, num:den. A simple ratio is an interval.
}

trait music.harmony {
    docs {
        Harmony: intervals compare by cross-multiplying and add by multiplying.
    }

    fun same(a: Ratio, b: Ratio) -> bool { return a.num * b.den == b.num * a.den }
    fun stack(a: Ratio, b: Ratio) -> Ratio {          // add two intervals
        return Ratio { num: a.num * b.num, den: a.den * b.den }
    }
    law stacking_order_is_free(a: Ratio, b: Ratio) { same(stack(a, b), stack(b, a)) }
    // fifth + fourth = octave: (3/2)·(4/3) = 2/1
    law fifth_and_fourth_make_an_octave() {
        same(stack(Ratio { num: 3, den: 2 }, Ratio { num: 4, den: 3 }), Ratio { num: 2, den: 1 })
    }
}
```

**Laws for the library to carry** (proved where they are integer statements):

- *No motion, no sound:* a vibration with no cycle has no loudness. (rule)
- *A simple ratio holds a form:* when two cycles share a simple ratio, the combined path closes into a figure (a Lissajous or rose curve). When they don't, it drifts. (rule, checked in the world)
- *Octaves are doublings*, and *intervals add by multiplying* (above). (laws, Lean)
- *Rhythm and pitch share one Ratio.* (law: the same `Ratio` value, by construction)
- *The narrative only grows.* (rule, §3)

## 5. The mathematics of music the library encodes

- **Frequency and period:** f = 1 / T. In ticks, period = ticks per cycle.
- **Octave:** 2:1. Every octave doubles the frequency.
- **Just intervals:** small whole-number ratios (above). Consonance comes from simple ratios. Physically, Plomp and Levelt (1965) tie dissonance to roughness: two tones closer together than the ear's critical band beat against each other. Beating happens at |f₁ − f₂|.
- **Exactness:** the ABI rounds a frequency to the nearest millihertz. 440 · 4/3 Hz is 586,667 mHz, which is off by at most 0.5 mHz and inaudible. Laws are stated on `Ratio`, never on millihertz.
- **Equal temperament:** the semitone is 2^(1/12). An interval in **cents** is 1200 · log₂(f₂/f₁), with 100 cents to a semitone. Cents are for display. Exact ratios are for laws.
- **Harmonic series:** f, 2f, 3f, 4f … the partials of a natural timbre. Their weights are the timbre.
- **Form from ratio:** two perpendicular cycles in ratio a:b trace a closed Lissajous figure with a and b lobes. This is the visible face of an interval.
- **Rhythm ↔ pitch:** the same ratio below and above about 20 Hz (§4).

**Manifestations (Elixir's design conventions, not research claims):**

| Perceived as | Mapping |
|---|---|
| Sound | the voice itself |
| Colour | pitch class sets hue, with the 12 pitch classes placed around the colour wheel in circle-of-fifths order, so chords that sound close also look close. Loudness sets brightness. |
| Form | the interval's Lissajous or rose figure |
| Feeling | arousal and valence (§6), shown as motion and texture: a calm form breathes slowly, a tense one trembles |
| Number | the ratio, the interval's name and its cents, shown beside the scene |

## 6. Emotion, in music's own words

Emotion is placed on Russell's circumplex (1980): **arousal** (calm ↔ excited) and **valence** (unpleasant ↔ pleasant). Speech and music use the same acoustic code for emotion (Juslin and Laukka 2003, a review of 104 vocal and 41 music studies). That is why one vocabulary can serve heartbeats, cries, songs and music.

**Arousal is carried by time and energy.**

| Cue | Low arousal | High arousal |
|---|---|---|
| Tempo (heartbeat, pulse) | slow | fast |
| Loudness | soft | loud |
| Pitch height (register) | low | high |
| Attack (envelope) | slow, soft onsets | fast, sharp onsets |
| Articulation | legato (joined) | staccato (separated) |

**Valence is carried by harmony and mode.**

| Cue | Unpleasant | Pleasant |
|---|---|---|
| Mode | minor (6:5 third) | major (5:4 third) |
| Consonance | rough: tones within a critical band, beating | smooth: simple ratios |
| Timbre | harsh, noisy | warm, clear |

Evidence for the tables:
- Mode and tempo are the strongest musical cues, followed by register, dynamics, articulation and timbre (Juslin and Lindström 2010; Gabrielsson and Lindström 2010).
- Happiness goes with fast tempo, high register and major mode, and sadness reverses all three.
- Cues combine largely additively, which is what lets a library compute a voice from (arousal, valence).
- Major thirds are more common in excited speech and minor thirds in subdued speech (Bowling et al. 2010). That ties the musical mode back to the instinctive voice.

**The basic emotions as cue profiles.** These are research-grounded directions, not exact values. Exact numbers are a design choice that gets tuned by ear:

| Emotion | Circumplex | Tempo | Loudness | Register | Attack | Mode / harmony | Timbre |
|---|---|---|---|---|---|---|---|
| Joy | high arousal, pleasant | fast | loud | high | quick | major, consonant | bright |
| Tenderness | low arousal, pleasant | slow | soft | middle | soft | major, consonant | warm |
| Sadness | low arousal, unpleasant | slow | soft | low | slow | minor | dull |
| Anger | high arousal, unpleasant | fast | loud | middle–high | sharp | rough, dissonant | harsh |
| Fear | high arousal, unpleasant | fast, irregular | soft–varying | high | sudden | minor, unstable | thin |

**Instinctive voices** are short gestures read through the same cues:
- A **heartbeat** is a rhythm whose tempo is arousal.
- A **cry** is a rising then breaking pitch contour with a sharp attack.
- A **shout** is loud with a hard attack.
- A **song** is a voice held in consonant intervals.

In code, `music.emotion` is one pure function from `(arousal, valence)` (each an `i32` in −1000…1000) to a voice: tempo, loudness, register, envelope, mode and timbre weights.

## 7. VUDO: sound as events in the narrative (`world.sound.v1`)

The world ABI is owned by univrs/dol (`worlds/abi/vudo-world-v1.toml`). univrs/vudo vendors it and implements the hosts. A new deniable family, **`world.sound.v1`**, maps to a new `CapabilityType::WorldSound`. It is appended to `CapabilityType` in `vudo_vm/src/capability.rs`. (`sandbox.rs` has no world variants: world families map only through `capability.rs`.) WorldSound gates only whether a host **plays** sound. It never changes what the world does or records.

### The shape: VCIL v3 event kinds, not imports

A world records sound with the existing optional export `vcil_record_event(kind, aux, subject, v0, v1, v2)`. Every value fits the 32-byte record. **RFC 0010 (`worlds/RFC/0010-sound-and-streaming-log.md`, univrs/dol) is the normative ABI text. Where this section and the RFC differ, the RFC wins.** **Sound owns its own kind range, `0x8100–0x81FF`**, so any host can tell sound from rare events (rule violations, refusals, observables) by the range alone. The numbers inside the range are proposed; DOL owns the final assignment.

| Kind | Meaning | Fields |
|---|---|---|
| `0x8100` | reserved. The tick length is **not** an event: the compiler generates an export `world_tick_us() -> i32` from a declared `WORLD_TICK_US` constant. (A clock event failed replay: a segment cut live has no clock record, but its replay would re-emit one after `restore()`, so the in-order event comparison breaks.) | — |
| `0x8101` envelope | defines envelope `subject` | `aux` = sustain ‰, `v0` = attack µs, `v1` = decay µs, `v2` = release µs |
| `0x8102` voice | defines voice `subject` | `v0` = timbre (0 sine, 1 triangle, 2 saw, 3 square, 4 noise, or a partials table from world.asset), `v1` = envelope id |
| `0x8103` note | plays a note on voice `subject` | `aux` = loudness ‰, `v0` = pitch mHz, `v1` = offset µs after its tick, `v2` = length µs |

- **The guest picks its own small ids**, 0 to 255, for envelopes and voices. Nothing comes back from the host, so a denied host can't leak into state.
- **The kernel stamps each event with the committed tick.** Sound is therefore part of the narrative itself, witnessed by the world, and replays with it.

### Why events (the VUDO host review, 2026-12-25)

The first draft proposed three host imports. That shape broke three requirements:

1. **"Called only from tick()" cannot be enforced.** Under the guest-owned loop (world.core.v1), the browser and native drivers call only `frame()`, and the guest commits ticks inside it. A host import can't tell commit time from presentation time, and doesn't know the committed tick. Events are stamped by the guest's kernel at the committed tick, so the question disappears.
2. **Returned handles break "denied = identical world".** A granted host would return 1, 2, 3 and a denied one −1, so a world storing a handle would hash differently. Guest-chosen ids fix that. Worlds must also not branch on whether sound is granted. The music library never calls `host_capability_query` for sound.
3. **The host needs the tick length** to turn ticks into audio time, but the tick rate lives in the guest's manifest. The generated `world_tick_us()` export provides it, and the host reads it once.

### Requirements

1. **Same narrative, same sound.** The sound events are a function of the narrative only. Test: a `tick()`-driven run and frame-script runs at different frame rates produce the same sound events.
2. **Negative oracle: denied is identical.** In CI, run the same narrative with WorldSound granted and denied. The state hashes must be equal, and so must the recorded events. Sound events are part of the run **record**, so they change the record hash (RunCore holds the log). They never change the **state** hash.
3. **Sound in goldens for free.** The replay driver already compares events in order and fails on the first difference, so a narrative's sound is checked against its golden like `state_hash`. In VUDO's segment record design, sound-range events stay in the log but out of `RunCore.events`; the segment core carries a **sound event count and sha256** instead. (A note-heavy segment with its sound events inline would be about 9.3 MiB, over nexus's 8 MiB.) RunCore is `deny_unknown_fields`, so a core that sets any of the new fields (`sound_event_count`, `sound_events_sha256`, `segment`) uses schema **`vudo.run.core/2`**. A plain run keeps `vudo.run.core/1` and is byte-identical to today. Nodes check the schema before strict deserialising, so an old node refuses a `/2` core with a clear schema error. The network pin bump reaches all 4 nodes before any shared world records sound or segments. A WAV render for listening is optional.
4. **Scheduling.** The host plays a note at anchor + (tick − anchor_tick) · tick_us + offset_us + a fixed lookahead of about 50–100 ms. It drops notes already in the past, so a tab returning from the background doesn't play a burst.
5. **Caps, enforced inside the world.** Per tick: **64 notes, 32 definitions** (voices and envelopes) and **1,024 events of any kind**. `vcil_record_event` is the guest kernel's export, not a host import, so the DOL runtime enforces the caps inside the world, which is why they are identical on every host. The caps are part of the ABI. An event past a cap returns `RESOURCE_LIMIT`, is **not stored, and is not counted in `dropped`**. That is safe because the refusal is deterministic and a replay meets it again.
6. **No tick length, no sound.** A host that can't read `world_tick_us()` plays nothing.
7. **Browser host.** It uses the Web Audio API and reads the new log records after each `frame()`. The `AudioContext` must start or resume inside a user gesture (autoplay policy), so sound starts on the first Act. Until then the world runs silent but records everything.

### The log: streaming, with no length limit (RFC 0010)

The binding limit was the DOL world's own 16,384-record log buffer, not 2^20. RFC 0010 solves it with a **streaming log** rather than a bigger buffer:
- The host drains the records it has read, so a narrative has no length limit.
- Long narratives are stored as **segments**: a snapshot (RFC 0009) plus the records after it.

### Nexus (DOLOS hosting), from the nexus review

- **No audio on nexus itself.** nexus.univrs.io has no browser world host; its Spirits menu links to vudo.univrs.io/play. The Web Audio host, and later the microphone grant, belong to /play (VUDO session).
- **The node filters the sound range.** The node turns every logged event into a stored RunEvent and broadcasts each one as a `spirit_event` WebSocket message, a path built for rare events. Kinds in `0x8100–0x81FF` are kept out of that list and broadcast. The node counts and hashes them instead.
- **The grant.** The node's exhaustive capability match (`to_vm`) needs one new `WorldSound` arm at the VM pin bump. A headless DOLOS host may grant WorldSound (nothing plays) and stores the grant, so a hosted world runs exactly as it does on /play.
- **Timing: MISSION64 G3 has passed** (dol#166, `1046fc56`, evidence in `docs/missions/evidence/g3-checklist.md`), so Ardeshir's hold on new VUDO and network features no longer applies. vudo's `world.sound.v1` lands after DOL's ABI step (§8 step 2), in step with the node's pin bump. Network's vm-pin check goes red when vudo main moves past its pin, so the node's `0x8100–0x81FF` filter and `WorldSound` arm go in one network PR at that pin bump, on Ardeshir's GO.

### Delivery notes

- vudo.univrs.io/play runs a pinned copy of the browser host that is older than vudo#58. Sound reaches the site only after that copy is re-synced.

### Later stages (not in v1)

- **Listening.** The host hears the microphone, or a dropped-in song, and detects onsets (beats) and pitch. These are delivered as **Acts** in the input log, so a replay is exact without the audio. The microphone is a separate, visitor-granted capability.
- **Shared play over nexus.** Acts from many actors in one Play need one agreed order (tick, sender, sequence) before gossip can carry them and replays still agree. This is roadmap D8 / L9, not a sound feature, and is planned there. `world.network.v1` is not yet wired to the mesh.

## 8. Who builds what, in order

1. **DOL session: the libraries**, in `worlds/lib/`, loaded with `use` (ADR-015). No language change.
   - `play`: Actor, Act, Scene, Narrative (§3)
   - `principle`: `change` and `motion` (§4, rungs 0–1)
   - `music`: `harmony`, `rhythm`, `envelope`, `timbre`, `voice` and `emotion` (§4–6)

   Done when the laws in §4 are proved by `dol-check --verify`, with a hand-written Lean proof for each, and Principles 0 and 1 could be rewritten on `principle` (the rewrite is not required). Library traits come from the ADR-015 amendment (dol#172).
   The DOL session does this after the ADR-018 to ADR-020 work Ardeshir assigned on 2026-12-25.
2. **DOL session: add `world.sound.v1`** to `vudo-world-v1.toml` and the conformance fixtures, as an additive family. Specified in RFC 0010 (dol#173): the sound event kinds, `world_tick_us()`, the per-tick caps and the streaming log.
3. **VUDO session: implement `world.sound.v1`.**
   - native host: sound events in replay and goldens, and the granted-versus-denied negative oracle
   - browser host: Web Audio scheduling from the log with lookahead, starting on the first Act
   - the capability grant (`WorldSound`, appended to `CapabilityType` in `vudo_vm/src/capability.rs`; `sandbox.rs` has no world variants)
   - re-sync the pinned browser host on vudo.univrs.io/play
   - with the Nexus Univrs session, in one network PR at the vm-pin bump after VUDO's segment record design lands:
     - the node filters the whole `0x8100–0x81FF` block, reserved kinds included, and adds the `WorldSound` grant arm
     - it stores segments as one `run_records` row each, plus an index table, added by a new table and never by `ALTER`
     - it caps stored events per instance, keeping the last N and counting the rest
     - it raises the `/api/records` body limit, for example to 8 MiB
   - Network-shared segments hold **at most 2^16 records**, and are cut earlier if their core would pass **6 MiB** (VUDO's segment design). That fits nexus's ~8 MiB `/api/records` limit and libp2p's 10 MiB response cap.
   - nexus and vudo.univrs.io/play can then run worlds that sing
4. **Elixir: the Principle 2 playground, "Orbits that sing"**, built on the libraries and the family. Lights orbit a centre.
   - **Pitch:** each orbit's rate is its pitch, and actors drag a light to retune it.
   - **Form:** simple ratios lock into a figure.
   - **Colour:** hue follows the circle of fifths.
   - **Rhythm:** actors tap or play keys, which become beats and pitches as Acts.
   - **Number:** a side panel names the ratio and the interval.
5. **Later:** listening (§7), shared play over nexus, and more voices and creatures.

Steps 1 and 2 can start now and run in parallel. Step 3 needs step 2.

## 9. Sources

**JavaScript music libraries (how music is built without language features)**
- Tone.js: Transport, Part and Sequence. https://tonejs.github.io/docs/14.7.58/Transport, https://github.com/Tonejs/Tone.js, https://ipytone.readthedocs.io/en/stable/timeline.html
- Strudel (TidalCycles in JS): patterns as functions of time, queried by a scheduler. McLean and Roos, 2023: https://zenodo.org/records/7842142/files/mclean_roos_strudel.pdf. Technical manual: https://strudel.tidalcycles.org/technical-manual/repl
- Elementary Audio: sound as a function of state, rendered in WASM. https://elementary.audio/docs/motivation, https://elementary.audio/docs
- Tonal: music theory as pure functions. https://github.com/tonaljs/tonal
- faustwasm: https://github.com/Fr0stbyteR/faustwasm. Glicol (Rust → WASM, AudioWorklet): https://github.com/chaosprint/glicol/blob/main/README.md
- Web Audio API (W3C Recommendation 2021, 1.1 draft): https://www.w3.org/TR/webaudio/. Autoplay and user gestures: https://developer.mozilla.org/en-US/docs/Web/API/Web_Audio_API/Best_practices

**Emotion in music and voice**
- Russell, J. A. (1980). A circumplex model of affect. *J. Personality and Social Psychology* 39(6), 1161–1178. https://pdodds.w3.uvm.edu/research/papers/others/1980/russell1980a.pdf
- Juslin, P. N. and Laukka, P. (2003). Communication of emotions in vocal expression and music performance: different channels, same code? *Psychological Bulletin* 129(5), 770–814. doi:10.1037/0033-2909.129.5.770
- Juslin, P. N. and Lindström, E. (2010). Musical expression of emotions: modelling listeners' judgements of composed and performed features. *Music Analysis* 29. Summary in Eerola, Friberg and Bresin (2013): https://www.frontiersin.org/articles/10.3389/fpsyg.2013.00487/pdf
- Gabrielsson, A. and Lindström, E. (2010). The role of structure in the musical expression of emotions. In Juslin and Sloboda (eds.), *Handbook of Music and Emotion*. Oxford.
- Bowling, D. L., Gill, K., Choi, J. D., Prinz, J. and Purves, D. (2010). Major and minor music compared to excited and subdued speech. *JASA* 127(1), 491–503. doi:10.1121/1.3268504. https://pmc.ncbi.nlm.nih.gov/articles/PMC3303771

**Psychoacoustics and the mathematics of music**
- Plomp, R. and Levelt, W. J. M. (1965). Tonal consonance and critical bandwidth. *JASA* 38, 548–560. doi:10.1121/1.1909741. https://www.mpi.nl/publications/item66382/tonal-consonance-and-critical-bandwidth
- Lower limit of pitch, about 20 Hz (Warren and Bashford 1981; Guttman and Pruzansky 1962), and the shift from pulse to pitch: https://auditory.org/postings/2000/100.html, https://www.pdn.cam.ac.uk/node/469
- Helmholtz, H. von (1863). *On the Sensations of Tone*: beats and roughness, the harmonic series.
