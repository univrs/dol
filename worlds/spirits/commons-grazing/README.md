# commons-grazing

A world Spirit written in DOL whose model is governed by norms: the first
test of the deontic layer (roadmap L5, [RFC 0008](../../RFC/0008-deontic-norms.md)).

- `commons.dol` declares two roles, two actions and four norms. The roles are
  `commons.herder` (herders 1, 2 and 3) and `commons.warden` (herder 1).
  The actions are `graze(by, plot, head)` and `report(by)`. The norms:
  - `commons.quota`: no herder grazes a plot past 40 head.
  - `commons.warden_relief`: the warden may, overriding the quota.
  - `commons.report_grazing`: a herder reports each grazing within ten ticks, or is fined.
  - `commons.host`: the Spirit needs `world.time.v1` from its host, with at most
    50,000,000 fuel. This one becomes the `dol.capabilities.v1` custom section.
- A scripted day:

  | Tick | What happens | Recorded |
  |---|---|---|
  | 1 | herder 2 grazes 30 head on plot 1 | |
  | 2 | herder 2 reports | |
  | 3 | herder 3 tries 20 more on plot 1 | `0x8006 action_refused` (norm 1, actor 3, action 0); plot 1 stays at 30 |
  | 4 | herder 3 grazes plot 2 | |
  | 5 | the warden takes plot 1 to 50 | nothing: the relief overrides the quota |
  | 6 | the warden reports | |
  | 15 | herder 3 never reported | `0x8004 obligation_missed`, then `0x8007 sanction_applied` (norm 2, actor 3, due 14); herder 3's fine is 1 |

- `commons-free.wasm`: the same world with everything between the norm
  markers cut out. Its log holds input records only, and plot 1 ends at 70.

Each tick the world calls `begin_tick(TICK)`, runs that tick's actions,
calls `check_rules(TICK)` (which finds missed obligations and runs their
sanctions), then commits. The state hash is SHA-256 over a 68-byte record
(see `commit` in `commons.dol`). The SHA-256 library is a verbatim copy of
`tests/fixtures/sha256.dol` until DOL has imports. The state is in plain
globals because DOL cannot keep a `Map` in a global yet.

Both worlds define `restored()`, so they export `snapshot`, `snapshot_ptr`,
`scratch_ptr` and `restore` ([RFC 0009](../../RFC/0009-world-snapshot.md)).
A snapshot holds the six globals, the committed tick and any open
obligation; `restored()` calls `commit()` to rebuild the hash. Restored at
any tick and run on, commons reaches the same hashes as an uninterrupted
run. The twin takes commons' state only when no obligation is open: at
tick 10 herder 3's report is still owed, so the twin refuses that snapshot.

```bash
./build.sh            # rebuild commons.wasm and commons-free.wasm
./build.sh --check    # fail if either differs from the committed file
```

Tests: `tests/wasm_execution.rs` (`deontic_norms`: drift, the day's events
and state, the capabilities section, and the compiler's norm checks;
`world_snapshot`: restore and continue, the open obligation, the twin) and
`worlds/host/native/tests/spirit_commons_grazing.rs` (the native host runs
both worlds and decodes their logs with the Spirit runtime).
