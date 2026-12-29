# Changelog

All notable changes to DOL (Design Ontology Language) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Releases 0.2.3, 0.3.1, 0.4.0, 0.4.1, 0.6.0, 0.7.0, 0.7.1 and 0.7.2 were tagged without changelog
entries; see `git log` between the tags for their changes. Dates below are git tag dates
(0.8.x: crates.io publish dates).

## [Unreleased]

### Added
- `principle_two` snapshots and restores (RFC 0009). Its `restored()` hook calls the ui library's `ui_restored()`, so a restored world builds its own glyph atlas on a new host, then recommits its state hash. Its library calls now run in the tick (ADR-021), so the init-time ratio and mood tables are gone; state, sound and VUDO's goldens are unchanged. `tests/principle_two_world.rs`: a world restored at tick 150 runs on like the whole run (same hash at every tick, same log), and builds its own atlas.
- `worlds/apps/orrery_choir.dol`, "The Orrery Choir": Principle 2's second room. Up to 48 bodies in four sections (bass, pads, melody, pulse) orbit a sun in 3D. Each sounds as it passes the front, retuned every two bars by a chord progression that mood and form choose, so the music emerges from the motion and the harmony is composed. Pads sound inverted triads; a full downbeat thins the melody to stay within 64 notes and records the drop. Every note also flashes, rings and lights the room in its pitch's colour on the circle of fifths. Acts are recorded commands (`tick_command`); four rules (`choir.no_motion_no_sound`, `harmony_holds`, `narrative_only_grows`, `within_caps`). `tests/orrery_choir_world.rs`: 10 tests, including a 1,200-tick narrative that replays to the same hash at every tick and the same log.
- `principle_two` takes its acts through `tick_command` (RFC 0010 §3.5): each act is the tick's command record, so a live narrative replays exactly from its log. `tests/principle_two_world.rs` replays a 900-tick narrative with nine acts to the same state hash at every tick and the same log, sound included.
- **Replay for DOL worlds (RFC 0010 §3.5, accepted 0.2.1).** A world that calls `tick_command(tick, code, subject, a0, a1, a2)` writes each tick's command to the log as input kind `4 command`. A segment of that log replays in a fresh instance (or after `restore`) to the same state and the same events:
  - **Generated exports:** `set_replay(len)` decodes a segment from the scratch buffer, which now holds 2^16 records. `world_tick()` is the committed-tick counter. `command_subject()` and `command_arg(i)` read the applied command.
  - **Host action calls are queued:** an action the host calls outside a tick returns `2` (queued), or `-4` when its 64 slots are full, never a verdict. The command runs at the next tick, before the world's own command (`tick_command` then returns `-1`), and its refusal is logged at that tick. Inside a tick, an action still runs at once.
  - **Compile-time checks:** a world that defines `world_tick`, calls `tick_command` without `check_rules`, or has a host-callable action with more than four arguments does not compile.
  - **Other changes:** the checklist moved onto `tick_command` (still 64 lines). The Rust runtime reserves `KIND_COMMAND = 4`. `tests/replay.rs` and the checklist's replay test are the oracle: same state hash at every tick, same log.
- `worlds/apps/principle_two.dol`, "Orbits that sing": the Principle 2 world (music_specs §8 step 4), built on `music.harmony` and `music.emotion`. Four lights orbit at simple ratios of the root, each sounding a note as it crosses the top (RFC 0010 sound events), with rules for no motion, no sound; a simple ratio holds a form; and the narrative only grows. Acts are commands, one per tick, in the shape of RFC 0010 §3.5. The library calls run once in `init` into integer tables, because a tick must not allocate (RFC 0003 M5). `tests/principle_two_world.rs` runs 3,000 ticks.
- The rest of the Narrative Design primitives (music_specs §8 step 1), with 21 more laws proved in Lean:
  - `music.rhythm`: a steady `Pulse` returns after one period, and silence has no beat. A polyrhythm is a `music.harmony` `Ratio` over a bar: `lead` and `follow` meet on the downbeat, and a 3:2 bar has three and two onsets. Rhythm and pitch share one `Ratio`.
  - `music.timbre`: the sound ABI's five timbres as harmonic weights. A sine is one partial, a square has only odd partials, noise has none, the fundamental is full, and no partial is louder.
  - `music.envelope`: attack, decay, sustain and release. A sound begins in silence, a hard attack starts full, the sustain holds, and the sound is silent after the release.
  - `music.voice`: `Note` in the ABI's units and the sound kinds. A clamped note is always valid, and a valid note is unchanged.
  - `music.emotion`: (arousal, valence) to tempo, loudness, register, attack, mode and timbre. Valence decides the mode, and profile laws pin the directions for joy, tenderness, sadness, anger and fear.
- `dol-check --verify` translates `use`: a library's Lean module imports the Lean modules of the libraries it uses (`import DolLean.Gen.Music.Harmony`) and refers to their items by their Lean names (`LeanCodegen::generate_with`).
- The Lean generator translates signed `/` and `%` by a positive constant. Lean's `Int64` division truncates like WASM's `div_s`/`rem_s`, and only a divisor of 0 or −1 traps.
- The Narrative Design primitives, step 1 of `worlds/lib/music/music_specs.md` §8, as `worlds/lib` libraries whose laws are proved in Lean by `dol-check --verify` (19 laws, with hand-written proofs in `lean/DolLean/Proofs/{Play,Principle,Music}`):
  - `play.frame`: `Actor`, `Act` and `Narrative`; the narrative only grows, time runs forward, and an Act from the past changes nothing.
  - `principle.change` (Principle 0, Being): a change counts once, rest changes nothing, the past is kept.
  - `principle.motion` (Principle 1, Life): a cycle stays in its period, returns after one period, never stands still when longer than one tick; a period of 0 is rest.
  - `music.harmony`: `Ratio` and the named intervals; stacking is free of order, a unison adds nothing, octaves double, fifth + fourth = octave, major + minor third = fifth; `pitch_mhz` for the sound ABI.
  Worlds load them with `use` (`tests/music_libs.rs` runs each in WASM), and each guard (`fits`) is shown necessary by a counterexample theorem. `rhythm`, `envelope`, `timbre`, `voice` and `emotion` follow.
- The Lean generator translates unsigned `/` and `%` where the divisor cannot be 0: a nonzero constant, or a divisor an enclosing `if` rules out zero for (`if d == 0 { return … }`, `if d != 0`, `if d > 0`). Division that may trap, and all signed division, is still refused.
- A library's Lean module is named by its `module` header (`DolLean.Gen.Principle.Change`), so libraries with the same file name don't collide.
- `metadol::wasm::modules::resolve_source(name, source, modules)`: `use` resolution without a file system, for the browser compiler on vudo.univrs.io/play. Modules come from a bundle of sources keyed by path (`ui/frame.dol`), as `worlds/lib` holds them, and the result is the same as resolving the same files on disk (the checklist compiles to identical bytes either way).
- The streaming log and sound events (RFC 0010, accepted 2026-12-25). A world that calls `check_rules(tick)` now also exports `input_log_drain(count)`, so a host that drains after every call records a narrative of any length in the same 16,384-record window, and the kinds `0x8101` envelope, `0x8102` voice and `0x8103` note through `vcil_record_event`, each field checked (INVALID_ARGUMENT otherwise). Per tick at most 1,024 events, 64 notes and 32 definitions; past a cap the call is RESOURCE_LIMIT and does not count in `dropped`. `const WORLD_TICK_US: i64 = N` (1–1,000,000) declares the tick length, exported as `world_tick_us()`; a world that records sound without it does not compile. `worlds/abi/vudo-world-v1.toml` gains the `world.sound.v1` family (playback only; no imports) and a norm may permit it. The committed `counter-rule` and `commons-grazing` worlds are rebuilt with the larger prelude.
- A library module loaded with `use` may hold `trait`s (ADR-015 amendment): the `fun`s of a `pub trait` are imported by name like module functions, and the trait's `law`s stay in the library for `dol-check --verify`. This lets the music primitives (`worlds/lib/music/music_specs.md`) keep each principle and its proved laws in one library trait.
- `|| e` is a lambda with no parameters (ADR-018), wherever an operand is expected: `(|| 42)()` returns 42 and `(|| {})()` runs as a statement. After an operand `||` is still logical or, so `a || b` is unchanged. `| |` with a space still works.
- A named function is a value of its function type (ADR-018): `let g = inc` and `apply(inc, 1)` compile in the WASM backend, as a closure with no environment. A local of the same name shadows the function. The type checker now keeps function types in signatures, so passing a function of the wrong type is an error naming both types.
- `ui.kit` (`worlds/lib/ui/kit.dol`): generic DOL components for browser worlds on the `ui` library: `column` and `row` layouts, `button(label, enabled)` and `toggle(label, on)`. No application state or policy: a widget reports clicks and the world decides. `world.kernel` gains `next_tick`, `current_tick` and `commit_words`.
- The MISSION64 checklist is rebuilt on `ui.kit` in **64 lines** (the G3 budget). Publish is drawn muted until every item is done and reads "Published" after publication. Its laws, norms, interface and state hash are unchanged: `checklist_laws` 12/12, and all nine G1 mutants are still caught.
- The MISSION64 checklist draws its four item labels ("Write the spec", "Build it", "Tests pass", "Ship it") and a "Publish" caption with `draw_str` (ADR-016), and the done count at the top right.
- `str_len(s)` and `str_byte(s, i)` in the WASM backend (ADR-016, MISSION64): a string's length and bytes as `i64`, counting UTF-8 bytes. `str_byte` traps on an index outside `[0, str_len(s))`; the type checker requires a `string` and an `i64` index; a user function of the same name takes precedence.
- `worlds/apps/checklist.dol`, the MISSION64 G1 checklist: four items with stable ids, toggles, a done count and Publish, built with `use` on the `ui` library and two new generic modules, `worlds/lib/world/kernel.dol` (the committed-state hash) and `worlds/lib/world/sha256.dol`. L1–L4 and L6 are rules (`dol_rule.checklist.*`, checked after each tick). Outsiders, unknown items, an early or second publish and toggles after publication are refused by norms (0x8006); a publication records one observable (0x8005, subject 1). 103 lines: over the 64-line budget, which is a G3 gate.
- `dol compile` resolves `use` (ADR-015, MISSION64). `use ui.text.{ draw_int, text_width as width }` loads `ui/text.dol` from the entry file's directory, or else from the nearest `worlds/lib`, whose `module` line must match. Only brace lists of `pub` items are accepted, and a module's `sex var` cannot be imported. Only what the program uses is merged, under module-qualified names (`ui::text::draw_int`), so library helpers never clash with the app; identical host imports are merged once. An unknown module or item, a mismatched header, a private item, a cycle, a duplicate name, `*`, `pub use` and registry, git or URL sources are errors naming the `use` line. The library entry point is `metadol::wasm::modules::resolve_file`.
- Deontic norms (roadmap L5, RFC 0008). Three declarations:
  - `role name(a: i64) { holds { … } }`: a read-only check over an actor id. Exported as `dol_role.<name>`.
  - `action f(actor: i64, …) { … }`: a `sex fun` whose calls the norms check. It returns `true` if it ran and `false` if a norm refused it.
  - `norm name { … }`, with one clause:
    - `permit`/`prohibit <role> to <action>(…) [when { … }]`;
    - `oblige <role> to <action>(…) after <action>(…) within N ticks [else { … }]`;
    - `permit spirit to use <family>, … [fuel N] [valid from N until N]`.

  How they compile to WASM:
  - A prohibition refuses the call and records `0x8006 action_refused`. `overrides` lifts a prohibition, transitively; where a permission and a prohibition both remain, the prohibition wins, and the compiler warns.
  - A missed obligation records `0x8004 obligation_missed` at its due tick + 1, then runs its sanction and records `0x8007 sanction_applied`. Obligations live in a 4,096-entry table, and a full table records the miss at once (aux 1).
  - `permit spirit` becomes the custom section `dol.capabilities.v1`: deterministic CBOR `{host_caps, fuel_max, nbf, exp}`, RFC 0005 §9's field names.
  - Mistakes are compile errors: an unknown role or action, wrong arity, a `when` that could write state or trap, an `overrides` cycle, an unknown ABI family, a sanction that calls an action.
  - A world with norms calls the new built-in `begin_tick(tick)` before each tick's actions, so their events follow that tick's input record. `check_rules(tick)` then scans for missed obligations before it runs the rule checks.

  First world: `worlds/spirits/commons-grazing/`. A herder's grazing over the quota is refused at tick 3, the warden's relief overrides the quota, and a herder who never reports is fined at tick 15. Its twin without norms records none of these events.
- The Spirit runtime's VCIL v3 decoder accepts the RFC 0008 §8 fields: kinds `0x8006` and `0x8007`, values on `0x8004`/`0x8006`/`0x8007`, and aux 1 on `0x8004`. `cube.wasm` and `orrery.wasm` link the runtime, so they are rebuilt.
- Snapshot and restore for DOL worlds (RFC 0009), for forks with a changed module (V6 phase 2). A world that defines `sex fun restored()` gets `snapshot`, `snapshot_ptr`, `scratch_ptr` and `restore`, in the shape hand-written worlds use. The snapshot holds named state: each `sex var` by name, type and value, the committed tick, and open obligations keyed by their norm. So it restores into a changed module, where a variable the module adds keeps its initializer. Restore is strict and all-or-nothing: an unknown or retyped variable, or an obligation of a norm the module lacks, refuses the snapshot and changes nothing. Afterwards the log restarts at the restored tick + 1 and `restored()` runs, so the world can rebuild its state hash. Worlds without the hook compile to the same bytes as before. The commons world opts in.
- `tests/worlds_abi_source.rs` pins each `[[world_v1.functions]]` entry's index: a `norm_refusal` event names a host call by that index (RFC 0008 §9), so the list is append-only.
- Generics compile to WASM. Generic `fun`s and generic `gen` records and enums (`gen Pair<A, B>`, `gen Maybe<T> { type: enum { Nothing, Just(T) } }`) get one copy per list of type arguments, as in Rust; uncalled generics emit nothing. A call takes its type arguments from the expected type (`let`, parameter, `return`), then the arguments, then literals; a type nothing fixes is a compile error that asks for an annotation.
- `Option<T>` and `Result<T, E>` are built in and compile to WASM, with Rust's spelling: `Some(x)`, `None`, `Ok(x)`, `Err(e)` (the names are reserved). Methods `is_some`, `is_none`, `is_ok`, `is_err`, `unwrap_or`, and `unwrap`/`expect`, which trap on `None` or `Err`. `e?` returns early as in Rust: only on an `Option` in a function returning an `Option`, or on a `Result` in one returning a `Result` with the same error type; there is no error conversion. The type checker now types `e?` as the value inside `e` and enforces these rules.

### Changed
- **Breaking: records are values (ADR-021), with Rust's `Copy`-struct semantics.** `let b = a`, assignment, arguments, `match` bindings, and storing into a map, a sum or a global all copy, so a write through one name no longer shows through another. Records are made on a 16 KiB record stack, not the bump heap. Each loop iteration and each call that doesn't return a record frees it, so a world can compute records every tick: 10^6 `cues`/`third`/`stack` calls now run in one memory page. Before, the heap ran out within a few hundred frames, as the Design Elixir session found on `principle_two`. Modules that declare records reserve 16 KiB more static memory. Deep recursion that runs out of record stack traps.
- `ui.text` builds its glyph atlas about 4× cheaper: 0.72M fuel instead of 2.84M under wasmtime fuel metering, measured on `ui_lib`'s first frame. Each texel row of a font pixel is now two 8-byte stores, written inline, instead of a nested loop of 4-byte stores behind a call per font pixel. The atlas bytes are unchanged, checked byte for byte. Worlds that draw text (the checklist, `principle_two`) compile to new bytes. Reported by the Design Elixir session: the first frame of every text world cost about 52M fuel in VUDO's VM.
- **Breaking:** a function whose parameters or result hold a function type (a closure) is no longer exported from WASM (ADR-020), and `dol compile` warns, naming it. It still compiles and works inside the module. A closure is an instance-local `i64`, so a host could only ever pass a forged or meaningless value.
- **Breaking:** function types carry an effect bit (ADR-019). `(A) -> B` is pure and `sex (A) -> B` may perform effects; a lambda that calls a `sex fun` or an effectful function value, or reads or writes a `sex var`, is effectful. An effectful closure passed to a pure parameter, bound to a pure annotated `let` or returned as a pure function is a type error, and a pure function may not call a parameter of effectful type. Write `sex (A) -> B` where effects are intended. No change to WASM output. `ast::TypeExpr::Function` and `typechecker::Type::Function` gain an `effectful` field.
- **Breaking:** a lambda that captures a map or record (or a sum value holding one) is a compile error in the WASM backend (ADR-017): `closure captures `p` of record type `Point`; pass it as a parameter (ADR-017)`. Before, the capture shared the value with its creator, so writes on either side leaked to the other. Pass it as a parameter. Scalars, strings, lists, tuples and closures are still captured by copy.
- WASM modules no longer export the functions the compiler generates for norms, rules and snapshots (ADR-014, breaking for hosts that called them; none in univrs do). Calling `dol_action_body_f` directly used to run action `f` without its norms; the same held for sanctions (`dol_sanction_*`), obligations (`dol_ob_*`, `dol_discharge_*`), `dol_refuse`, `dol_vcil_base`/`dol_vcil_push` and the snapshot helpers (`dol_snap_*`). Still exported: user functions, action wrappers, `dol_role.*`, `dol_rule.*`, and the world ABI's `check_rules`, `begin_tick`, `input_log_ptr`, `input_log_len`, `vcil_record_event`, `snapshot`, `snapshot_ptr`, `scratch_ptr` and `restore`. `commons.wasm`, `commons-free.wasm`, `counter.wasm` and `counter-ok.wasm` are rebuilt.
- Type parameters are rigid, as in Rust (breaking). The type checker used to treat a `T` as unknown, so it accepted `same(3, 2.5)` and `a > b` on an unbounded `T`. Now arguments must agree on `T`, and an operator on `T` needs a bound: `T: Eq` for `==` and `!=`, `T: Ord` for comparisons too. Arithmetic, `as`, field access and calls on a `T` are errors. Only `Eq` and `Ord` are accepted as bounds.

### Fixed
- `mem_static` inside an `as` cast (and inside `?`, `forall` and `exists`) is laid out in the static region. Before, the scan skipped those expressions, so `return host_gpu_create_mesh(d, n, mem_static("m", 8, 8)) as i64` fell back to the old emitter, which can't compile casts. Found by the Design Elixir session in orrery_choir.
- **ui library after an RFC 0009 restore:** a world that used `ui.*` and was restored into a fresh instance drew nothing, because the snapshot carried the parent host's GPU handles and clock. The Design Elixir session found this on VUDO's host. New `ui_restored()` (ui.text), `ui_box_restored()` and `ui_frame_restored()` forget the handle caches and the clock; a world calls one from its `restored()`. `frame_ticks` also treats a host clock that goes back as no time passing, instead of stalling until it catches up.
- `restore` in a world that calls `tick_command` clears the out-of-tick action queue and the one-command-per-tick guard (RFC 0010 0.2.2). Before, an instance that had run tick T + 1 and then restored to T refused tick T + 1's command (−2), and host calls queued before the restore were applied after it.
- `dol compile` gives the same bytes for the same source. Record constructors were emitted in `HashMap` order (randomly seeded per map), so a world with two or more records could compile to different function indices. Behaviour was the same, but pins, vendor locks and module hashes couldn't be reproduced. `GeneLayoutRegistry::names()` is now sorted, and an audit of `src/wasm` and the Lean generator found no other map iteration that reaches output. Found by the VUDO session on `principle_two`.
- A world that calls `tick_command` and declares no `action`s compiles. The compiler's empty action dispatcher had an empty body, so it was read as a host import ("Unknown host function `dol_run_action`"). Found by the Design Elixir session on `principle_two`.
- Member access after any expression takes keyword-like field names, as after a name: `change(t, x).state` parses (it was a parse error, while `t.state` was not).
- A record field can hold an enum `gen`, with or without data: the WASM compiler used to try to embed it inline and fail. It now stores a pointer for a sum and the tag for a plain enum, in either declaration order.
- A `holds` check may read a map as `M.get_or(k, d)`, `M.contains_key(k)` or `M.len()`. Written that way, the name lexes as one qualified identifier, which the check previously refused.

## [0.9.0] - 2026-12-23

### Added
- Fields are written `name: type`, without `has` (approved 2026-12-23): `sender: string`, `n: u64 = 5 where n > 0`, `@crdt(lww) title: string`, `@personal email: string`. A name followed by `:` is always a field, so a keyword can name one (`docs: string`, `exegesis`, `law`, `rule`, `uses`, `each`, `all`). `dol-migrate 0.8-to-0.9` removes the `has`, driven by the parser: it deletes exactly the bytes the parser marked, so prose, strings and comments are never touched. All 734 `has` fields in the repo's own `.dol` files were migrated this way; each of the 72 files parses to the same AST as before, and `dol-check` gives the same result on all 228.
- Lean codegen: a final bare expression is the function's value, as in Rust and in DOL's WASM output, including an `if`/`else` whose branches end in one (a final `if` without `else` is refused: it has no value). Top-level functions go in a namespace named after the file (`hello.dol` gives `Hello.main`), because Lean reserves a top-level `main` for `IO` programs; this also keeps two files' functions apart.
- `fund` on the credit escrow trait: puts new credits into an account (`spendable` and `funded` both grow). No limit or starting amount yet. Its law `fund_conserves` is proved. Lean also proves why a limit will be needed: funding the 64-bit maximum into an account with one credit wraps `spendable` to 0 while conservation still holds, so `total_never_overflows` covers reserve, commit and release only.
- Two more proved laws on the credit escrow trait: `total_never_overflows` (if the real total `spendable + reserved + consumed` fits in 64 bits, it still fits after reserve, commit and release, so no reachable balance ever wraps and conservation holds as a real equality) and `reserved_never_wraps`. "Fits" is written in `u64` itself (`fits(e)`: no addition in the total wrapped), so the laws stay at exact widths. Lean also proves the condition is needed: without it, reserving one credit can wrap `reserved` from the maximum to 0.
- Lean 4 code generation and a proof gate (roadmap L4; Lean plan L1/L2). `dol-check --verify <file>` translates a DOL file to Lean (`src/codegen/lean.rs`), writes it to `lean/DolLean/Gen/`, and runs the gate: the build must pass, no proof may use `sorry` or extra axioms, and every law must be proved by its theorem. A `gen` becomes a `structure`, a pure `fun` a `def`, a `law` a `def <law>_stmt : Prop`, proved separately as `theorem <law> : <law>_stmt` (`lean/scripts/CheckLaws.lean` checks that binding, and that every generated module is imported), and a `rule` with `holds` checks a decidable predicate over the world state. Integers keep their exact widths (`u64` is `UInt64`, wrapping as in WASM), in laws too. What Lean would model differently from WASM is refused with the reason: division (WASM traps on zero, Lean gives 0), floats, loops, recursion, effects and casts, among others. First proved DOL trait: `examples/traits/credit.escrow.dol`, whose five laws (reserve, commit and release conserve credits; a reservation never overdraws; `funded` never changes) are proved in `lean/DolLean/Proofs/Credit/Escrow.lean`.
- Sized integers compile to WASM (roadmap L1b): `i8`, `i16`, `i32`, `u8`, `u16` and `u32` wrap at their width after every operation, like Rust's `wrapping_*`, with unsigned `/ % < <= > >=` on the unsigned ones. Inside the module each lives in an `i64` in canonical form (sign- or zero-extended); at the export boundary each is a WASM `i32`, as wasm-bindgen passes Rust's, and an argument out of range is brought into range the way `as` would (300 for a `u8` is 44). `as` casts to and from them follow Rust: integer to a narrower type keeps the low bits then extends, float to integer is toward zero and saturates (NaN is 0). Negating an unsigned sized integer is an error, as in Rust. `f32` is still held as an `f64`, so a cast to it stays an error. The world binaries (`hello.wasm`, `counter.wasm`) are byte-identical.
- `prop` and `decide` compile to WASM, the way Lean treats them. A `prop` has no value at run time: a `fun … -> prop` is erased (no code, no export). `decide(p)` is a `bool` and compiles exactly when `p` is decidable: comparisons and other `bool` expressions, `&&`, `||`, `!`, `&`, `implies` (as `!a || b`), and calls to `prop` functions whose body is one decidable expression, each of which gets a private decision procedure `dol_decide_<name>`. A rule's `holds` check may decide a prop too, so one statement is both a Lean proposition and a runtime guard (Lean plan L3.8). `forall`/`exists` over an unbounded type, an opaque `prop` parameter, and a `prop` function whose body is not one expression are compile errors that name the reason; a `prop` that nothing decides is simply erased, so proof-only content never stops a module compiling.
- Executable rules (roadmap L3, RFC 0007). A `rule` can carry `holds { <bool expression> }` checks. Each checked rule compiles to an export `dol_rule.<name>() -> i32`. A world calls the built-in `check_rules(tick)` after each committed tick, and a broken rule becomes a VCIL v3 `0x8001 rule_violation` event at that tick in a log the compiler gives the world (`input_log_ptr`, `input_log_len`, `vcil_record_event`; 16,384 records). A check that could trap, loop, call a `sex fun` or write state is a compile error, and checked rules that nothing runs are a warning. First world: `worlds/spirits/counter-rule/`, whose rule breaks at tick 7.
- World ABI import `host_rule_check(rule_index) -> i32` in `world.core.v1` (roadmap L3/V3, RFC 0007). A world calls it from its commit loop for each rule. The host runs the world's `dol_rule.*` export as a nested call, returning 1 (holds) or 0 (violated: the world logs `0x8001`). If the check traps or returns a bad value, the host logs a `0x8002 rule_failure` itself and returns 2, so a broken check never aborts a tick. The native host implements it (`HostState::set_rule_exports`).
- RFC 0007, executable rules (draft): `holds { … }` checks in `rule`, `check_rules(tick)`, and the event log the compiler will give DOL worlds.
- Generic functions parse: `fun id<T>(x: T) -> T`, with bounds (`K: Hash + Eq`) and defaults (Lean plan L0.8, roadmap step L2). `examples/spirits/chemistry/lib.dol` and `physics/lib.dol` parse for the first time.
- A `prop` type, kept apart from `bool` (Lean plan L0.6, roadmap step L2). `forall`, `exists` and `implies` are props, and `&&`, `||` and `!` give a prop when an operand is one. A `bool` may be used where a `prop` is expected; a `prop` becomes a `bool` only through `decide(...)`, and the error says so. Rust, TypeScript and JSON Schema output treat a `prop` as a boolean.
- `metadol::VERSION`, the crate version, for run records and `vudo version --full`.
- Records in free functions compile through the HIR emitter (roadmap step L1): `Point { y: 2, x: 1 }` (fields by name, in any order, each exactly once), `p.x`, `p.x = 7`, and records as parameters and results. Records are references: a copy of `p` sees writes through `p`. Fields may be `i64`, `u64`, `f64`, `bool`, `string` or an enum; a record with an `i32`/`f32` field, a nested record or `extends` still takes the old path. HIR has a new `HirExpr::Record`, in place of a call to the type with the field values in source order (which lost the names).
- Enums declared in DOL compile to WASM (roadmap step L1). A `gen` whose only field has an inline enum type is a sum type: `gen Shape { type: enum { Circle(i64), Rect { w: i64, h: i64 }, Empty } }`. Build values with qualified variant names (`Shape.Circle(2)`, `Shape.Rect { w: 2, h: 5 }`, `Shape.Empty`) and take them apart with `match`: tuple patterns bind by position (`Shape.Circle(r)`), struct patterns by field name in any order (`Shape.Rect { h, w }`, `{ w: width, h: 5 }`), with wildcards, literals and guards; a pattern may name the variant bare (`Circle(r)`). An enum without data is an `i32` discriminant on both emitters (before, an enum declared in DOL source was not registered at all, so `Color.Red` was an unknown identifier); one with data is a pointer to a block holding the variant's tag and fields. A wrong arity, an unknown or missing field, or a pattern from another type is an error with that reason.
- `Map<K, V>` compiles to WASM (roadmap step L1), for integer keys (`i64`, `u64`) and any value a record field can hold. A map changes in place and keeps its keys in ascending order, so iterating gives the same order for the same contents, whatever order they were inserted in. Create one with `Map.new()`, which takes its types from where it goes (`let m: Map<i64, Pt> = Map.new()`, a parameter, a result or a record field). Operations: `m.insert(k, v)`, `m.remove(k)` (returns whether `k` was there), `m[k]` (traps if `k` is missing), `m.get_or(k, default)`, `m.contains_key(k)`, `m.len()`, `for k in m.keys()` and `for v in m.values()`. Lookup is a linear scan for now. A record field may now hold a map.
- VCIL v3 event records (roadmap V2): a log record whose `kind` has bit 15 set is an event (rule violation, rule failure, norm refusal, missed obligation, observable) at a committed tick, never kernel input; replay skips it. Spirits record their own with `Runtime::record_event`, and the VM records rule results and refusals through the new optional `vcil_record_event` export (world.core.v1, additive). The orrery writes v3 logs; the cube stays on v1 and refuses events. `cube.wasm` and `orrery.wasm` are rebuilt with the new export; their state hashes are unchanged.
- `as` casts compile to WASM between `i64`, `u64`, `f64` and `bool`, with Rust's `as` meaning: integer casts keep the bits, float to integer truncates toward zero and saturates (NaN is 0), `bool` is 0 or 1 (roadmap step L1). Casting to `bool` or from a string is an error. Casts to `i8`..`u32` and `f32` are errors until sized integers wrap at their width. HIR has a new `HirExpr::Cast`, in place of a call to a function named `cast`.

### Changed
- **Breaking:** docs policy (approved 2026-12-23): a `gen`, `trait`, `rule`, `system` or `evo` must have a `docs` block. A missing or empty one is a validation error, `ValidationError::MissingDocs`, "gen `x` has no docs block". A `fun` or `const` may have docs but needs none, as with Rust's `missing_docs`: meaning lives in its types. Short docs stay a warning.
- **Breaking:** a rule compiles to what it checks. The Rust and TypeScript generators used to emit a validator for every rule that always returned `true`; now a rule gives its docs and a comment naming its `holds` checks, which run in the world after each tick. JSON Schema records the number of checks (`x-dol-checks`). Trait methods come from the trait's `fun` declarations. Reflection (`gen_type_info`) records typed fields with their real Rust types.
- `WasmCompiler::compile_file` runs the type checker first, the same `fun`-body check `dol-check` runs by default. An ill-typed function is a type error naming the function, never a module: `return x` of a `bool` from a `fun … -> i64` used to compile silently, and a wrong argument, `let` or `if` condition used to surface as "emitted module failed validation … compiler bug". Argument errors now name the callee (``argument 0 of `host_log` has type String``).
- **Breaking:** integer types follow Rust's rules in the type checker, so they reach every backend. Two different integer types do not mix in an operator, a `let`, a `return` or an argument (`i32 + i64`, and `i64 < u64`, which was a warning, are errors that suggest `as`); an integer literal takes the type it meets and must fit it (`let x: u8 = 300` and `return -1` from a `u8` are errors). No implicit numeric conversion at all: an integer and a float, or `f32` and `f64`, do not mix (write `as`), and an integer literal is not a float literal (`x * 2` on an `f64` is an error that suggests `2.0`), as in Rust. Assignment follows the same rule, and the checker no longer treats any two number types as compatible. `examples/hello_world.dol` and the `hello-dol` world gain the `as i64` their `i32` host calls needed (`hello.wasm` is byte-identical).
- **Breaking:** the old (AST) WASM emitter refuses a function that uses a sized integer, since it cannot wrap one; the error says why the HIR emitter could not take the function. Today that affects `gen` methods with sized integers, which still use the old emitter.
- **Breaking:** `&` and `&&` are different operators, with Rust's meaning. `&&` is logical and, short-circuit, on `bool`/`prop` only. `&` is bitwise and on two integers of one type and a non-short-circuit and on two bools (both sides always run), and binds tighter than comparisons, so `x & 1 == 1` is `(x & 1) == 1` and `a > 0 & b > 0` is an error (write `(a > 0) & (b > 0)`). Before, both lexed as logical and, `&` bound looser than `==`, and both emitters lowered either one to `i64.and` on integers. AST and HIR have a new `BinaryOp::BitAnd` / `HirBinaryOp::BitAnd`; `&&` on integers is a type error that suggests `&`.
- The `wasm-runtime` feature runs on wasmtime 36.0.25, the same as the VUDO VM (univrs/vudo #43), up from 21. `wasmparser` moves to 0.236 to match. The native reference host in `worlds/host/native` moves from 27 to 36 too, and its cube and orrery hashes are unchanged (roadmap step V1).
- Generic parameters on `gen` and `trait` declarations are kept, not skipped: the new `Gen::type_params` and `Trait::type_params` fields hold them, and lowering carries them, and those of functions and gen methods, into HIR. Code that builds `Gen` or `Trait` with a struct literal must add `type_params: None`.
- The compiler's own compile/run/check/repl tool is installed as `dol`, no longer as `vudo` (feature `vudo` unchanged). `vudo` is now only the VUDO CLI from univrs/vudo (roadmap step C1).
- The validator type-checks every `fun` body by default, so plain `dol-check` rejects `return "hello" + true` from a function that returns `i64` (Lean plan L0.7, roadmap step L2). Only definite mismatches are reported: names the checker cannot resolve, such as imported functions, stay unknown. Field defaults, rules and undefined type names are still checked only with `--typecheck`. No result in `examples/` changes.
- The ten local-first `vudo-*` crates, `dol-exegesis` (built on `vudo-state`) and the directories that only used them (`apps/gen-registry`, `benchmarks`, `examples/vudo-storage`, `prototypes/eg-walker-dol`, `tests/integration`) moved to `archive/local-first/`. No CI job built them.
- The other eight `dol-*` crates form a workspace in `crates/`, tested by a new CI job. Three of their tests that had broken without anyone noticing are fixed: two used DOL syntax the parser no longer accepts, and a doctest named a type that does not exist.

### Removed
- **Breaking:** the 0.8 spellings, deprecated since 0.8.0, are parse errors in 0.9 that name the replacement: the keywords `gene`, `constraint`, `evolves` and `exegesis` (write `gen`, `rule`, `evo`, `docs`) and the type names `Int8`…`Int64`, `UInt8`…`UInt64`, `Float32`, `Float64`, `Bool`, `String`, `Void`, `List<T>` and `Optional<T>` (write `i8`…`u64`, `f32`, `f64`, `bool`, `string`, `()`, `Vec<T>`, `Option<T>`). `dol-migrate 0.8-to-0.9` renames them in code only, never in docs, strings or comments, and never a field that happens to be named `exegesis`. A law's `exegesis { }` clause is removed as well, since a `docs` block there would be ambiguous with the trait's: the migrator lists it for a person, who moves the sentence into the trait's docs.
- **Breaking:** prose statements, which compiled to nothing (approved 2026-12-23, pre-1.0 cleanup). `subject has property`, `subject is state`, `derives from`, a `requires` phrase, `emits`, `matches`, `never`, `each …` and `all …` are parse errors, and so is `has` before a field. Each error says what to write instead: a typed field, a trait state query `fun is_state() -> bool`, or a sentence in `docs`, checked if need be by a rule's `holds { … }` or a trait `law`. A `rule` must have at least one `holds` check and may hold nothing else, and a `rule` or `law` nested in a gen or system body is an error. `Statement` keeps `HasField`, `Uses` and `Function`; the `Has`, `Is`, `DerivesFrom`, `Requires`, `Emits`, `Matches`, `Never` and `Quantified` variants, the `Quantifier` enum and `Rule::statements` are gone, and so is `Parser::deprecations()`.
- `dol-migrate 0.8-to-0.9` rewrites 0.8 files with `Parser::legacy`, which still reads the old forms and records each rewrite: it drops `has`, turns trait `X is s` into `fun is_s() -> bool`, and moves every other prose statement, a nested rule or law, and an evo's `adds`/`deprecates` prose, into the declaration's `docs` block, word for word. A rule with no check is listed for a person; nothing is deleted silently. When a file has a parse error, the declarations before it are migrated. The repo's own `.dol` files were migrated with it; 30 that do not parse even as 0.8 were left as they are. The cube, orrery and sprout `world.dol` files kept their prose-only laws as docs: their behaviour is Rust, tested by the goldens. `examples/constraints/{container.integrity,greeting_protocol,identity.immutable}.dol` were removed (prose only); `counter_bounds.dol` is now a rule with two `holds` checks.
- `metadol::network` and `metadol::swarm` (the hyphal topology, growth and swarm simulations) and their re-exports (`Topology`, `GrowthSimulator`, `HyphalSwarm` and others). Nothing in the compiler used them. They are in `archive/compiler-sims/` (roadmap step L11).

### Fixed
- A field written without `has` lost its annotations: `@crdt(lww) n: u64` dropped the CRDT strategy, and `@personal email: string` dropped the personal-data mark, with no warning. Both are kept now, and an annotation not followed by a field is a parse error. `where` constraints also work without `has` (`n: u64 where n > 0` was a parse error). And a field named with a keyword (`exegesis: i64`, `law: i64`, `each: i64`) parsed only with `has`, or not at all.
- `test_validate_schema_missing_id` passed by accident: its DOL failed to parse, and the test looked for "id", which matched "expected identifier". The schema now parses, and the test checks for the real missing-`id` warning.
- A trait's laws were never type-checked: `law l(x: i64) { x <= "ten" }` passed. Each law is now checked like a `fun` body and must state a `Prop` or `Bool`.
- The old WASM emitter typed `!x` as an `i64`, though `i32.eqz`/`i64.eqz` give an `i32`, so `!a || b` gave an invalid module.
- The old WASM emitter lowered `!` as `i64.eqz` whatever its operand, so `!(x != 0)` (a bool, an `i32`) gave an invalid module; it now uses `i32.eqz` on a bool.
- `pub` before a top-level `fun`, `gen`, `trait`, `rule`, `system` or `const` was parsed and then dropped, so every declaration was private in the AST and HIR. It is now kept, including `pub(spirit)` and `pub(parent)` (roadmap step L1). Rust output now writes `pub` where the source does.
- `tests/dol_cli_smoke.rs` (was `vudo_cli_smoke.rs`) runs the `dol` binary. It still named `vudo`, which #106 renamed, so it no longer compiled with `--features vudo`. No CI job builds tests with that feature.
- A function with a record parameter (`fun f(p: Point)`) no longer fails the whole module with "Unsupported type for WASM compilation".

## [0.8.5] - 2026-12-20

### Fixed
- The API docs build on docs.rs. The build asked for every feature, including `mlir`, which needs an LLVM version docs.rs does not have, so no recent release has API docs there.

## [0.8.4] - 2026-12-20

### Added
- World Spirits in DOL: the 16 `vudo_world_v1` host functions can be declared as `sex fun`s, checked against the ABI table. A module's exports use exact `i32` signatures where the DOL signature says `i32`.
- Raw memory built-ins for world records: `mem_load_u8/i32/i64/f32/f64`, the matching `mem_store_*`, `mem_alloc`, and `mem_static("name", size, align)` for buffers laid out at compile time. The names are reserved.
- Integer bit built-ins: `shl`, `shr_u`, `shr_s`, `rotl`, `rotr`, `bit_and`, `bit_or`, `bit_xor`, `bit_not`, and the 32-bit `shl32`, `shr_u32`, `shr_s32`, `rotl32`, `rotr32`, `wrap32`, `sext32`. The names are reserved.
- Float built-ins `f64_sqrt`, `f64_from_i64` and `f64_to_i64`. A world Spirit can keep and hash exact f64 state. The names are reserved.
- `vudo compile --memory-pages <PAGES>` sets a module's initial memory, for world Spirits whose static buffers need more than the default.
- `const` works in functions compiled to WASM, including constants defined from other constants. Before, using one was "Unknown identifier".
- `match` in WASM accepts name patterns (`n => n * 2`), guards, and arms of any one type, not only `i64`.
- `vudo compile --deny-fallback` fails if a function needs the old AST emitter, and says why. `WasmCompiler::ast_fallbacks()` and `warnings()` give the same to library users.
- Warnings when `i64` and `u64` are mixed in arithmetic or comparisons, and when a `use` has no effect because WASM compilation does not resolve imports.

### Changed
- Every module is validated before `compile_file` or `compile` returns it. An unsupported construct is now a compile error instead of bytes that fail to load.
- Free functions that use globals, strings, host calls, `match`, range loops, or the memory and float built-ins now go through the HIR emitter, like the rest. A function no longer changes meaning because it reads a global. Gene methods and functions that use records still use the AST emitter.
- `u64` values are unsigned in `/`, `%`, `<`, `<=`, `>` and `>=`. They were signed: `u64::MAX / 2` gave 0.
- Compile errors from the AST emitter also give the reason the HIR emitter declined the function.

### Fixed
- Arithmetic and ordering on strings or booleans is a compile error. It computed on pointers: `"a" + "b"` returned "b". Joining strings is not supported yet.
- `&&` and `||` evaluate their right side only when needed. `x != 0 && 10 / x > 1` trapped at `x = 0`.
- `+`, `-`, `*`, `/`, `%`, `|>`, `@`, `&&` and `||` are left-associative: `a - b - c` is `(a - b) - c` (#72).
- `continue` in `for i in a..b` moves on to the next value. It looped forever.
- In functions that use globals: an inner `let` no longer overwrites an outer variable of the same name, and `let` inside `if`, float negation and float `let` compile.
- An `if`/`else` whose branches both `return` can end a function.
- An `if`/`else` can yield a string.
- `match` guards are honoured. An arm with a guard was always taken. In gene methods, a guard or an arm after `_` is a compile error.
- `match` can yield booleans.
- Calling a function-typed parameter works in a module without lambdas. The module lacked its function table and failed validation.
- The README and API front page describe the release they ship with. 0.8.3 was published with the 0.8.2 README. A test now checks the README and changelog against the crate version.
- The allocator no longer wraps on huge sizes or alignments, returns 0 when memory runs out, and never hands out memory that overlaps string literals.

## [0.8.3] - 2026-12-04

### Added
- `host_network_recv` in the VUDO host ABI table, in lock-step with the VM linker - DOL Spirits can now receive on the mesh, not only connect/listen/broadcast (#58).
- Lambdas and closures on the HIR->WASM path (#57).
- Lists, tuples and `for`-in-list on the HIR emitter path (#56).
- HIR function-body emitter; free functions now route through HIR->WASM with a per-function AST fallback (#54).
- Loops represented in HIR - `loop`/`while`/`for` no longer run exactly once; tuples and lists are first-class in HIR (#53).
- `string` and `u64` in gene layouts and host calls (#50).


### Changed
- Packaging: the published crate now contains only `src/`, `Cargo.toml`, `README.md`, `CHANGELOG.md` and the licence files. dol 0.8.2 shipped 734 files, including internal notes, prototypes and sibling apps.
- The internal `wasm-stress-test` binary now requires `--features cli,wasm`, so `cargo install dol` without `--features cli` no longer installs it.
- README rewritten for v0.8.2.
- `dol-parse` and `dol-check` parse the whole file and report every declaration. Previously they saw only the first declaration and silently ignored the rest of the file, including garbage. Unparseable trailing content is now an error. `dol-parse --format json` lists a `declarations` array per file, replacing the single `declaration_type`/`name` pair.
- `metadol::parse_file` and `parse_and_validate` still return only the first declaration; their docs now say so and point to `parse_dol_file` / `parse_file_all`.
- `ast::Trait` has a new `laws: Vec<LawDecl>` field (serde default: empty). Code that builds `Trait` literals must set it.
- `dol-migrate`: `--diff` is now preview-only, like `--dry-run`. Add `--write` to show the diff and apply it. Plain invocation still rewrites files in place.

### Added
- `a implies b` binary operator: right-associative, binds looser than `||` (Lean-alignment L0.1).
- `exists x: T. p` in expression position (L0.2).
- `law name { ... }` without a parameter list (L0.3). Quantifiers accept several binders: `forall a: A, b: B. p` is `forall a: A. forall b: B. p`.
- Trait laws are kept in the AST, and `dol-parse` shows them (L0.4).
- Type enforcement under `dol-check --typecheck` / `ValidationOptions { typecheck: true }`. Before this, the validator's type pass was an empty placeholder and type-incorrect programs passed. Checking is gradual: names the validator cannot resolve (builtins, host functions, imports) are typed as unknown and accepted. Now enforced:
  - `has field: T = default` against `T`; `where` constraints must be `bool`.
  - `const` / `var` values against their annotation.
  - `fun` bodies (top-level and inside `gen`/`trait`/`rule`/`system`): `let x: T = e`, `return e` against the declared return type, assignment, `if`/`while` conditions, operator operands, and arity and argument types of calls to functions declared in the same file. Fields and sibling functions are visible in method bodies.
  - Type names in field, parameter, return and `const` types that are declared nowhere. `dol-check` resolves names across all files it checks. Files with `use` imports are skipped. Single capital letters are taken to be type variables, because `gen` generic parameters are not kept in the AST.
  - The type checker now understands the lowercase type names the parser emits (`i32`, `u64`, `f64`, `bool`, `string`, `()`). Before this it mapped them to unknown generic types.
- `validator::validate_declarations` and `validator::declared_type_names`. `TypeChecker::gradual`, `TypeChecker::bind`, `TypeChecker::check_function`, `Type::primitive_or_unknown`.
- WASM: `string` and `u64` in gene layouts and signatures. Before this, `has f: string` failed with `Unknown type: string` and any `u64` was `Unsupported type`.
  - A `string` field is a 4-byte i32 pointer to `[len: u32 LE][utf-8 bytes]` in linear memory, the same format as string literals. `String`, `string` and `str` are accepted.
  - `u64` / `UInt64` is an 8-byte, 8-aligned `i64` slot holding the raw 64 bits, and `i64` in parameters, results, locals and host calls. It is never narrowed to `i32`. Arithmetic and comparisons still use signed `i64` instructions, so values ≥ 2^63 compare and divide as negative numbers.
  - A `string` gene field (`m.body`, or `body` inside a method) can be passed straight to a `vudo` host function. It lowers to the ABI's `(ptr + 4, len)` pair, like `string` literals and parameters.
- HIR: `HirExpr::Loop`, `HirExpr::While`, `HirExpr::For`, `HirExpr::Tuple`, `HirExpr::List` and `HirStmt::Continue` (with `HirLoopExpr`, `HirWhileExpr`, `HirForExpr`). `HirExpr` has 17 variants, `HirStmt` 7; code matching on them exhaustively must add arms. The HIR validator reports `continue` outside a loop, and a `for` binding is scoped to the loop body. The MLIR path and the native LLVM backend return a "not yet supported" error for these nodes. The WASM backend still compiles from the AST and is unchanged.
- WASM: HIR function-body emitter (`src/wasm/hir_emit.rs`), the first WASM path that compiles from HIR. `WasmCompiler::compile_file` (and so `compile_source`) now emits **free functions** (no gene context) from their HIR. It covers int/float/bool literals, variables, unary and binary operators, `if`, blocks, `loop`/`while` with `break`/`continue`, `return`, `let`/assignment to locals, and direct calls to free functions in the same file. Loops iterate correctly on this path. If a body uses anything else, that function falls back to the AST emitter: strings, `match`, `for`, field and method access, `sex var` globals, host-import calls, struct literals, collections, lambdas, and parameter/return types other than integer/float/bool. On the HIR path, values are typed per expression rather than defaulting to i64. `let` is block-scoped. Unused call results are dropped. A value-returning body that can fall off its end ends in `unreachable`.
  - Still on the AST emitter: `WasmCompiler::compile` (single declaration), gene methods, constructors, and every fallback function.
  - New API: `WasmCompiler::with_hir_emitter(bool)` (default on; `false` forces the AST emitter) and `WasmCompiler::hir_routed_functions()`.
  - A differential test in `tests/wasm_execution.rs` (`hir_differential`) compiles shared fixtures through both emitters and checks they return the same, pinned results.
- WASM: lists, tuples and `for x in <list>` on the HIR emitter path (free functions in `compile_file`). The AST emitter still rejects all three, so these only compile when the whole function is HIR-routed. Collections are allocated with the existing bump allocator, and `compile_file` adds memory and the allocator when a free function contains a list or tuple literal. A collection value is an `i32` pointer, and element types are tracked at compile time only:
  - **List** `[a, b, c]`: pointer to an 8-byte header `{ ptr: i32 @0, len: i32 @4 }`. `ptr` points to `len` contiguous elements with a stride of 8 bytes for `i64`/`f64` and 4 bytes for `bool` (stored as `i32`). `xs[i]` traps unless `0 <= i < len`. `xs.len()` returns the length as `i64`. Lists are immutable: `xs = [...]` rebinds the local, and copies share the header.
  - **Tuple** `(a, b, ...)`: pointer to a packed struct laid out like a gene (a `GeneLayout` with fields `"0"`, `"1"`, … at size-aligned offsets, total size padded to the largest alignment). Read fields with `t.0`.
  - **`for x in xs`**: evaluates `xs` once, then loops over its header by index. The element is loaded and the index advanced at the top of each iteration, so `continue` moves to the next element. `break` works too.
  - If the allocator returns 0 (heap exhausted; the module has a single 64 KiB page), the function traps instead of writing through a null pointer.
  - Deferred. The HIR emitter rejects these, so the function falls back to the AST emitter, which has no list/tuple support: nested collections (lists of lists or tuples, tuples holding collections), list/tuple parameters and return values, empty list literals, mixed-type lists, and element assignment. Also deferred: generic element types, freeing memory (no GC; the bump allocator never frees), and range `for` on the HIR path (range loops still compile through the AST emitter).
- WASM: lambdas and closures in HIR-emitted free functions (`compile_file` / `compile_source`). Before this, any lambda failed the whole compile with `Lambda expressions not yet supported`.
  - Works: non-capturing and capturing lambdas, calls through a local or parameter (`f(x)`), lambdas passed to functions with function-typed parameters (`fun twice(g: (i64) -> i64, x: i64)`), closures returned from functions (`-> (i64) -> i64`), and nested lambdas. A lambda without a return annotation takes its body's type. Closures can capture lists and tuples and return them, and can be called inside `for x in xs`.
  - Representation: every lambda is lifted to a top-level function `(env: i32, params...) -> result` in a `funcref` table. A closure value is one `i64`: table slot in the low 32 bits, environment pointer in the high 32 bits (0 if nothing is captured). Calls use `call_indirect`. A function type (`(A) -> B`) maps to `i64` in signatures.
  - Captures are by value: creating a capturing closure allocates an 8-byte-per-value environment with the bump allocator and copies the captured locals (a captured list or tuple copies its pointer; collections are immutable). A free function with a capturing lambda therefore gives the module linear memory, the allocator and a `memory` export. This check is conservative: a lambda that only calls a top-level function by name also adds memory. To keep by-value semantics unobservable, assigning a captured variable after the capture (in the lambda or in the enclosing function) is rejected. The function then falls back to the AST emitter, which errors on lambdas. Out of memory traps.
  - Not supported (the function falls back to the AST emitter, which errors on lambdas): untyped lambda parameters, lambdas in gene methods or in `WasmCompiler::compile`, closures capturing or taking strings, closures stored in lists or tuples, list/tuple-typed closure parameters, and naming a top-level function as a value (`twice(square, 3)`). Environments are never freed (bump allocator).
  - Calls from HIR-emitted bodies now check callee signatures derived from HIR, not from the AST types. A free function whose parameter or return type the HIR emitter does not support (for example `string`) can no longer be called from a HIR-routed function; the caller falls back to the AST emitter.

### Not yet enforced (type checking)
Each item below has an `#[ignore]`d test in `tests/type_enforcement.rs`, except where noted.
- Only primitive types (numeric, `bool`, `string`, `()`) are compared. User-defined, generic, tuple and function types are treated as unknown, so `Vec<i64>` vs `Vec<string>` is not caught.
- Numeric widths and signedness: all numeric types are mutually compatible (`has n: u32 = -1` passes).
- Field access (`a.b`, `this.x`) is untyped.
- Not covered by a test: implicit (trailing-expression) returns, effect/purity checking, and names brought in by `use`.

### Fixed
- Loops ran once after AST→HIR lowering. `loop`, `while` and `for` were lowered to plain blocks, so the body ran at most once and the `break` that ended the loop sat outside any loop. `continue` became a call to a function named `continue`. They now lower to the new HIR loop nodes, and HIR→Rust codegen (`HirRustCodegen`, used by `dol-build`) emits real `loop` / `while` / `for` / `continue`. `tests/hir_loop_execution.rs` compiles the generated Rust with `rustc` and checks the body runs N times.
- HIR lowering turned `[a, b]` and `(a, b)` into calls to functions named `list` and `tuple`. They now lower to `HirExpr::List` / `HirExpr::Tuple`, which `HirRustCodegen` emits as `vec![a, b]` and `(a, b)`.
- WASM: struct literals in a module with host imports called the first import instead of the allocator. The allocator sits after the imports, but struct literals always emitted `call 0`. Any gene used alongside a `sex fun` import failed validation.
- Numeric literals `1e9`, `3.0e8`, `1_000`, `0x10`, `0b1010` and `0o17` were split into a number followed by an identifier.
- A `{` or `}` inside a `docs { }` / `exegesis { }` block ended the block early. An unterminated docs block is now an error.
- A `use` line before an `evo` declaration, or mid-file before a `const`, swallowed that declaration. `use` lines are now parsed rather than skipped token by token, and junk after a use path is an error. `parse_dol_file` keeps mid-file `use` declarations.
- `mod x { }` as the first item of a file was a parse error. Block-module bodies are still skipped, not kept in the AST.
- `docs { }` inside a `gen`, `type` or `rule` body was dropped (empty exegesis) and replaced by a placeholder `_skip is _noop` statement.
- Whole-file parsing no longer returns placeholder declarations (`_module_doc`, `_module_decl`, `_use_only`) for file-level docs blocks, trailing `mod` blocks or `use` lines.
- `vudo` binary compiles again (`EvalResult::SpiritLoaded` was not handled in the REPL loop). Smoke tests added.
- `examples/wasm_basic.rs` compiles again (missing `attributes` field), so plain `cargo test --features cli,serde,wasm` builds.
- `dol-migrate` no longer rewrites prose. Line comments, string literals and `docs`/`exegesis` bodies are left untouched, e.g. "gene" stays "gene" in documentation text.
- `dol-codegen -t typescript` and `-t jsonschema` now emit typed `has x: T` fields; they were silently dropped. JSON Schema fields with a default are not marked required.
- Stale "DOL v0.9.0" module docs in `manifest` and `system`.
- `apps/gen-registry`: removed `[[bench]]` and `[[bin]]` entries whose sources do not exist, and fixed API drift so the library and CLI compile. Its integration tests and examples still do not compile.
- `crates/dol-codegen-wit` compiles again (missing `HasField::personal`). Trivial API drift fixed in examples, tests and benches of `dol-reflect`, `vudo-ai`, `vudo-planetserve` and `vudo-state`.
- Dead links to the removed `docs/book/` CRDT guide.
- `docs/security/IMPLEMENTATION-SUMMARY.md` and `bft-test-report.md` no longer claim passing tests or production readiness: the adversarial suite does not compile and BFT voting is simulated. `docs/reports/DOL_Bootstrap_Completion.md` is flagged as a task brief, because self-hosting does not work.

## [0.8.2] - 2026-11-20

Spirit Hosting Plan H0 ("toolchain truth"): DOL-compiled Spirits now link and run in the VUDO VM.

### Changed
- **Host ABI unified with the VUDO VM** (univrs/dol#34). Bodiless `sex fun host_*` declarations import from module `vudo` with the VM linker's exact signatures (`src/wasm/host_abi.rs`). Previously they imported from `loa` and could not link.
- A `sex fun` the VM does not provide (unknown name, wrong arity, float where the host expects an integer) is now a compile error.
- `compile_source` and the Spirit pipeline emit real WASM instead of a placeholder module (univrs/dol#31).

### Added
- String literals, `string` parameters and typed string locals passed to `host_*` functions lower to `(ptr, len)`. Modules that import pointer-taking host functions export `memory`.
- `dol-abi`: `vm_host_functions()` (the 15 VM host functions).
- `dol-build` CLI (DOL → WASM), wasm-bindgen annotations, `dol-abi` crate, LLVM native backend (`dol-native`, beta), meta-programming system, CRDT/Automerge codegen.
  - Note: `dol-abi/`, the LLVM backend (`llvm-backend/`) and the Automerge codegen (`crates/dol-codegen-rust`) are separate crates in this repository. They are not part of the published `dol` crate. Only `dol-abi` is built in CI. The Automerge codegen is not wired into any CLI.

### Known issues
- `dol-parse` and `dol-check` only parse the first declaration in each file.
- The `vudo` binary (`--features vudo`) does not compile.
- Without `--features cli`, `cargo install dol` installs only the internal `wasm-stress-test` binary.

### Deprecated
- `dol-abi::standard_host_functions()` (the 22 `vudo_*` names). Use `vm_host_functions()`.

### Fixed
- Clippy lints that kept the CI `Check` job red.
- MCP doc tests; `.dol` examples updated to v0.8 lowercase type syntax.

### Notes
- Minimum supported Rust version is 1.84.


## [0.8.1] - 2026-01-26

Reconstructed from `git log v0.8.0..v0.8.1`; no changelog entry was written at release time.

### Added
- Module system in the parser: `module path @ version`, `use` with visibility (`pub`, `pub(spirit)`, `pub(parent)`), import sources (local, `@org/package` registry, `@git:`, `@https:`), glob and named imports with aliases (#19).
- File-level validation (`validate_file`, `validate_file_with_options`) for module and `use` declarations (#19).
- Spirit REPL (`src/repl/`) with tree shaking; tree shaking integrated into `WasmCompiler::compile_file` (#19).
- Rust codegen for wasm-bindgen: `#[wasm_export]` → `#[wasm_bindgen]`, `thread_local!` + `RefCell` for `sex var` globals.
- Example Spirits under `examples/spirits/` (scientific modelling, art, Game of Life). Several of these files label themselves "DOL v0.9.0"; no v0.9.0 has been released.
- `docs/ARCHITECTURE.md` (architecture reference written for v0.8.0).

### Changed
- Bootstrap compiler sources in `dol/` updated to v0.8.0 syntax; `List<T>` replaced with `Vec<T>`.

### Fixed
- Parser: `gen` and `docs` keywords are handled when skipping `use` statements.
- `InvalidDeclaration` error message lists the v0.8.0 keywords.
- WASM backend updated for the v0.8.0 `Block`/`SexBlock` AST changes.
- Tests use non-deprecated type names.

## [0.8.0] - 2026-01-17 - "Clarity"

### Language Changes

#### New Preferred Keywords
- `gen` replaces `gene` for genome declarations
- `rule` replaces `constraint` for constraint declarations
- `evo` replaces `evolves` for evolution declarations
- `docs` replaces `exegesis` for documentation blocks

#### Modernized Type Names (Rust-aligned)
- `string` replaces `String`
- `bool` replaces `Bool`
- `i8`, `i16`, `i32`, `i64` replace `Int8`, `Int16`, `Int32`, `Int64`
- `u8`, `u16`, `u32`, `u64` replace `UInt8`, `UInt16`, `UInt32`, `UInt64`
- `f32`, `f64` replace `Float32`, `Float64`
- `()` replaces `Void` for unit type
- `Vec<T>` replaces `List<T>` for vectors

#### Deprecated Syntax (warnings in 0.8, errors in 0.9)
The old keywords and types are deprecated but still supported with compiler warnings.

### New Features

#### Tree Shaking
- Added `TreeShaking` pass for dead code elimination
- Analyzes dependency graphs to identify unreachable declarations
- Public declarations and their transitive dependencies are preserved
- Use `--tree-shake` flag in `dol-parse` CLI

#### CLI Improvements
- `dol-parse --tree-shake` - Enable tree shaking
- `dol-parse --roots <names>` - Specify additional root declarations
- `dol-parse --shake-analyze` - Dry-run to preview eliminations
- Output formats (pretty, JSON, compact, debug) show eliminated declarations

#### Migration Tool
- `dol-migrate 0.7-to-0.8 <path>` - Automatic syntax migration
- `--dry-run` flag to preview changes
- `--diff` flag to show before/after
- `--modernize` flag for return statement updates

### Internal Changes
- Lexer updated with new keywords and type tokens
- Parser supports both old and new syntax
- Deprecation warnings emitted at parse time with source locations
- Type name normalization in codegen

### Migration

```bash
# Auto-migrate your DOL files to v0.8.0 syntax
cargo run --bin dol-migrate --features cli -- 0.7-to-0.8 src/

# Preview changes first
cargo run --bin dol-migrate --features cli -- 0.7-to-0.8 --diff src/
```

## [0.3.0] - 2025-12-27 - "HIR"

### Language Changes

#### New Syntax
- `val` for immutable bindings (replaces `let`)
- `var` for mutable bindings (replaces `let mut`)
- `type` as preferred type declaration keyword
- `extends` for inheritance (replaces `derives from`)
- `forall` as unified quantifier (replaces `each`/`all`)

#### Deprecated Syntax (warnings in 0.3, errors in 0.4)
- `let` → use `val`
- `let mut` → use `var`
- `each` → use `forall`
- `all` (quantifier) → use `forall`
- `module` → use `mod`
- `never` → use `not`
- `derives from` → use `extends`
- `matches` → use `==`

### Internal Changes
- Added HIR (High-level Intermediate Representation)
- Reduced AST complexity from 50+ to 22 node types
- Simplified codegen via canonical HIR forms
- Added migration tool: `dol-migrate 0.2-to-0.3`

### New Modules
- `hir/` - HIR type definitions and utilities
- `lower/` - AST to HIR lowering with desugaring
- `codegen/hir_rust.rs` - HIR-based Rust code generation

### Migration

```bash
# Auto-migrate your DOL files
cargo run --bin dol-migrate --features cli -- 0.2-to-0.3 src/
```

## [0.2.2] - 2025-12-26 - "Bootstrap"

### Added
- **bootstrap.dol** - Wrapper types for DOL parser compatibility (LetStmt, VarStmt, BinaryExpr, CallExpr, etc.)
- Tuple variant with span construction in codegen
- Named wildcard pattern support (`args: _` syntax)
- Missing TokenKind variants (Law, Sex, Quote, Var)

### Fixed
- Recursive type handling with `Box<Block>` indirection
- String scrutinee matching with `.as_str()` conversion
- Type mismatches (CallArg vs Arg, proper clone for ownership)
- Pattern qualification for ambiguous variant names

### Changed
- Removed `Eq` from default derives (f64 doesn't implement Eq)

### Milestone
- **DOL self-hosting bootstrap generates valid Rust** - Generated code from ast.dol, token.dol, and bootstrap.dol compiles successfully (2544 lines, 0 errors)
  - Note (2026-11): this no longer holds. Regenerating the same files with the v0.8.2 toolchain produces code with 19 compile errors, and the crate generated from all of `dol/*.dol` fails with 850 errors. DOL is not self-hosting. See `docs/DOL-STATUS-2026-11.md`.

## [0.2.1] - 2025-12-25 - "Community"

### Added
- **CHANGELOG.md** - Keep a Changelog format with full version history
- **GitHub Issue Templates** (`.github/ISSUE_TEMPLATE/`)
  - Bug report template with DOL code blocks
  - Feature request template with syntax proposals
  - Documentation issue template
  - Template chooser config with helpful links
- **Release Workflow** (`.github/workflows/release.yml`)
  - Automated builds for Linux, macOS (x86_64 + ARM), Windows
  - GitHub Release creation with changelog excerpt
  - crates.io publishing support

### Fixed
- Improved codegen operators with Box for HasField variant

## [0.2.0] - 2025-12-25 - "Meta-Programming"

### Added
- **Quote/Eval System** - AST manipulation at runtime
  - `'expr` captures expression as `Quoted<T>` AST data
  - `!quoted` evaluates quoted AST back to value
  - Quasi-quote (`` `template ``) with unquote (`~splice`) (note: the v0.8.2 parser does not accept this syntax)
- **Reflection System** (`src/reflect.rs`)
  - `?Type` returns `TypeInfo` at runtime
  - `TypeInfo`, `FieldInfo`, `MethodInfo` structs
  - `TypeRegistry` for type introspection
- **Macro System** (`src/macros/`)
  - `#derive(Trait, ...)` - Generate trait implementations
  - `#stringify(expr)` - Convert expression to string
  - `#concat(a, b, ...)` - Concatenate string literals
  - `#env("VAR")` - Read environment variable at compile-time
  - `#cfg(condition)` - Conditional compilation
  - `#assert(cond)` - Runtime assertion
  - `#assert_eq(a, b)` / `#assert_ne(a, b)` - Equality assertions
  - `#format(fmt, ...)` - String formatting
  - `#dbg(expr)` - Debug print (returns value)
  - `#todo(msg)` / `#unreachable()` - Development markers
  - `#file()`, `#line()`, `#column()`, `#module_path()` - Source location
  - `#vec(a, b, c)` - Vector literal
  - `#compile_error(msg)` - Compile-time error
- **Idiom Brackets** - Applicative functor syntax
  - `[| f x y |]` desugars to `f <$> x <*> y`
  - Desugaring pass in `src/transform/desugar_idiom.rs`
- **AST Transform Framework** (`src/transform/`)
  - Visitor pattern for AST traversal
  - Fold pattern for AST transformation
  - Multiple optimization passes
- **SEX System Documentation** (`docs/sex-system.md`)
- **Syntax Reference** (`docs/syntax-reference.md`)
- **Rust Codegen Tests** (`tests/codegen_rust_tests.rs`, `tests/codegen_operators_test.rs`)

### Changed
- Bumped version to 0.2.0
- Test count: 274 passing (reorganized test structure)
- Pratt parser extended with meta-operators (Quote: 135, Eval: 130, Reflect: 135 precedence)

### Fixed
- Reserved keyword collisions (`exists`, `state` renamed in examples)
- Ontology files updated for DOL 2.0 syntax compliance
- Binary expression parsing improvements

## [0.1.0] - 2025-12-24 - "Genesis"

### Added
- **DOL 2.0 Parser** - Full support for modern DOL syntax
  - `module` declarations with versioning (`module name @ 1.0.0`)
  - `pub` visibility modifiers
  - `use` imports with destructuring (`use path.{ items }`)
  - `fun` function declarations with bodies
  - Inline `constraint` blocks
  - `state` declarations in systems
  - `law` declarations in traits
  - Generic type parameters (`<T, U>`)
- **SEX System** - Side Effect eXecution for explicit effect tracking
  - `sex fun` - Functions with side effects
  - `sex var` - Mutable global variables
  - `sex { }` - Inline effect blocks
  - `sex extern` - FFI declarations
  - Effect tracking in typechecker
  - Lint rules (E001-E004, W001-W002)
- **Biology Module** - Biomimicry modeling examples
  - Mycelium network simulation
  - Ecosystem dynamics (Lotka-Volterra)
  - Evolution and speciation
  - Hyphal growth patterns
  - Nutrient transport systems
- **Code Generation**
  - Rust code generator (`src/codegen/rust.rs`)
  - TypeScript code generator (`src/codegen/typescript.rs`)
  - JSON Schema generator (`src/codegen/jsonschema.rs`)
- **CLI Tools**
  - `dol-parse` - Parse DOL files, output JSON AST
  - `dol-test` - Generate tests from `.dol.test` files
  - `dol-check` - Validation gate for CI
  - `dol-codegen` - Code generation CLI
  - `dol-mcp` - MCP server for IDE integration
- **Documentation**
  - EBNF Grammar (`docs/grammar.ebnf`)
  - Language Specification (`docs/specification.md`)
  - 5 Tutorials (`docs/tutorials/01-05`)
  - Publishing Guide (`docs/publish_crate.md`)
- **CI/CD** - GitHub Actions workflow (`.github/workflows/ci.yml`)

### New Keywords
`module`, `use`, `pub`, `fun`, `const`, `var`, `extern`, `sex`, `state`, `law`, `forall`, `migrate`

## [0.0.1] - 2025-12-19 - "Prototype"

### Added
- Initial DOL parser implementation
- Lexer using `logos` crate
- Recursive descent parser
- Basic AST definitions
- Gene, Trait, System, Constraint, Evolution declarations
- Span tracking for error reporting
- Basic validation

---

[Unreleased]: https://github.com/univrs/dol/compare/v0.9.0...HEAD
[0.9.0]: https://github.com/univrs/dol/compare/v0.8.5...v0.9.0
[0.8.5]: https://github.com/univrs/dol/compare/v0.8.4...v0.8.5
[0.8.4]: https://github.com/univrs/dol/compare/v0.8.3...v0.8.4
[0.8.3]: https://github.com/univrs/dol/compare/v0.8.2...v0.8.3
[0.8.2]: https://github.com/univrs/dol/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/univrs/dol/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/univrs/dol/compare/v0.7.2...v0.8.0
[0.3.0]: https://github.com/univrs/dol/compare/v0.2.3...v0.3.0
[0.2.3]: https://github.com/univrs/dol/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/univrs/dol/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/univrs/dol/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/univrs/dol/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/univrs/dol/compare/v0.0.1...v0.1.0
[0.0.1]: https://github.com/univrs/dol/releases/tag/v0.0.1
