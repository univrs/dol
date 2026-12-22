# counter-rule

A world Spirit written in DOL whose rule breaks at a known tick: the first
test of executable rules (roadmap L3, [RFC 0007](../../RFC/0007-executable-rules.md)).

- `counter.dol`: `COUNT` counts 0–9 and wraps, one step per tick. On tick 7
  a planted glitch adds 11, so `COUNT` is 18 for that tick only.
  `rule counter.in_range { holds { COUNT >= 0 && COUNT < 10 } }` is violated
  once. The world calls `check_rules(TICK)` after each committed tick, and
  its VCIL v3 log holds one `0x8001 rule_violation` event at tick 7 with
  subject 0 (`counter.in_range` sorts before `counter.nonnegative`).
- `counter-ok.wasm`: the same world with `GLITCH_TICK = 0`, a tick that
  never comes. Its log holds input records only.

The state hash is SHA-256 over a 44-byte record (see `commit` in
`counter.dol`). The SHA-256 library is a verbatim copy of
`tests/fixtures/sha256.dol` until DOL has imports.

```bash
./build.sh            # rebuild counter.wasm and counter-ok.wasm
./build.sh --check    # fail if either differs from the committed file
```

Tests: `tests/rules_run.rs` (drift, and the compiler's rule checks) and
`worlds/host/native/tests/spirit_counter_rule.rs` (the native host runs
both worlds and decodes their logs).
