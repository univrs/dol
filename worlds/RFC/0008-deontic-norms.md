# RFC 0008: Deontic norms

Version 0.1.2 · Accepted · 2026-12-24 (0.1.1: VM-side review for V4; 0.1.2: accepted, and §13 records L5 as built) · Roadmap steps L5 (dol) and V4 (vudo) · Builds on RFC 0003 (0.2.2), RFC 0005 (0.1.4) §9, RFC 0007 (0.1.1)

## 1. Summary

DOL can say what an agent in a model **may**, **must not** and **must**
do. A `norm` grants a permission, states a prohibition or imposes an
obligation on a **role** for an **action**, under a condition, with a
deadline for obligations and a sanction when one is missed. Norms run
inside the world, as rule checks do (RFC 0007): a prohibited action is
refused and recorded, and an obligation still open at its deadline is
recorded as missed and its sanction runs. Permissions over the host (what
the Spirit itself may call) compile to a capability manifest shaped like
RFC 0005 §9's delegation fields, which the VM enforces (V4).

```dol
sex var GRAZED: Map<i64, i64> = Map.new()     // plot -> head of cattle today
sex var FINES: Map<i64, i64> = Map.new()      // herder -> fines
sex var HERDERS: Map<i64, i64> = Map.new()    // herder -> home plot
sex var WARDEN: i64 = 1
const QUOTA: i64 = 40

role commons.herder(a: i64) {
    holds { HERDERS.contains_key(a) }
}
docs { A herder keeps cattle on the commons. }

role commons.warden(a: i64) {
    holds { a == WARDEN }
}
docs { The warden looks after the commons. }

action graze(by: i64, plot: i64, head: i64) {
    GRAZED.insert(plot, GRAZED.get_or(plot, 0) + head)
}

action report(by: i64) { }

norm commons.quota {
    prohibit commons.herder to graze(by, plot, head)
        when { GRAZED.get_or(plot, 0) + head > QUOTA }
}
docs { No plot carries more than the quota in a day. }

norm commons.warden_relief {
    permit commons.warden to graze(by, plot, head)
    overrides commons.quota
}
docs { The warden may move cattle onto a full plot, e.g. in a storm. }

norm commons.report_grazing {
    oblige commons.herder to report(by)
        after graze(by, plot, head)
        within 10 ticks
        else { FINES.insert(by, FINES.get_or(by, 0) + 1) }
}
docs { A herder reports each grazing within ten ticks, or is fined. }

norm commons.host {
    permit spirit to use world.time.v1, world.render.v1
    fuel 50_000_000
}
docs { The commons world needs a clock and a screen, nothing else. }
```

## 2. Decisions taken (2026-12-24)

1. **Model norms are enforced in the world**, compiled into the Spirit
   like rule checks (decision 6). Host permissions go to the VM as a
   capability manifest (decision 3).
2. **A model action no norm mentions is permitted.** Host capabilities
   are denied unless permitted.
3. **Precedence**: an explicit `overrides` decides; otherwise a
   prohibition wins over a permission. `dol-check` warns about a permit
   and a prohibit on one action with no override between them.
4. **A missed obligation** records `obligation_missed`; a norm's optional
   `else { … }` block runs as its sanction and records `sanction_applied`.

## 3. Two layers

| | Model norms | Host norms |
|---|---|---|
| Govern | simulated agents in the model (herders, the warden) | the Spirit itself, as a principal on a host |
| Over | roles and `action`s declared in DOL | world ABI capability families |
| Enforced by | the compiled world, like rule checks | the VM (V4), from the manifest |
| Refusal | the action body does not run; `action_refused` event | the host call returns `CAPABILITY_DENIED`; `norm_refusal` event |
| Default | permitted unless prohibited | denied unless permitted |

The model layer is the deontic layer proper: it is what a scientist writes
about the system being simulated, and decision 6's reasons apply (the
checks ship in the signed Spirit, so every host and every replay enforces
the same norms). The host layer is the capability manifest of decision 3.
Only `permit` exists on the host layer; there are no host obligations.

## 4. Syntax

```
role_decl   = "role" qualified_name "(" ident ":" type ")" "{" "holds" block "}" docs
action_decl = "action" ident "(" ident ":" type { "," param } ")" [ "->" type ] block
norm_decl   = "norm" qualified_name "{" norm_clause [ overrides ] "}" docs
norm_clause = ( "permit" | "prohibit" ) subject "to" action_ref [ when ]
            | "oblige" subject "to" action_ref trigger "within" int "ticks" [ sanction ]
            | "permit" "spirit" "to" "use" family { "," family } [ "fuel" int ] [ window ]
subject     = qualified_name                 (a role)
action_ref  = ident "(" ident { "," ident } ")"
when        = "when" block
trigger     = "after" action_ref
sanction    = "else" block
overrides   = "overrides" qualified_name { "," qualified_name }
window      = "valid" "from" int "until" int          (Unix seconds: nbf, exp)
```

- `role`, `action`, `norm`, `permit`, `prohibit`, `oblige`, `overrides`,
  `within`, `after` and `spirit` are keywords only where the grammar
  expects them, as `holds` is (RFC 0007), so existing names stay legal.
- A norm holds one clause. Separate norms keep precedence (§6) and
  events (§8) about one thing each.
- `docs` is required on `role` and `norm` (0.9's rule for declarations).
- An **action** is a `sex fun` whose first parameter is the actor, an
  `i64` id the model chooses. Only actions can be the subject of norms;
  calling one runs the norm check first (§5). An action returns `bool`
  to its caller when it has no declared result: `true` if it ran, `false` if a norm refused it. With a
  declared result `T` it returns `Option<T>` (needs Option in WASM, so the
  first implementation allows only actions without a result).
- `action_ref` names the action's parameters by position. The names are
  new bindings, visible in `when` and `else`; the arity must match.
- In `oblige … to A(x…) after T(y…)`, a name that appears in both binds
  them: `report(by) after graze(by, plot, head)` is discharged only by the
  same `by`.

## 5. Semantics

**A role** is a predicate over an actor id. Its `holds` block follows
RFC 0007 §4: read-only, loop-free, cannot trap.

**When an action is called** by actor `a` with arguments `args`, before
its body runs:

1. **Applicable norms.** A `permit` or `prohibit` norm on this action
   applies if its role holds for `a` and its `when` holds for `args` (no
   `when` means true). `when` follows RFC 0007 §4 and reads the state
   before the action.
2. **Precedence** (§6) removes the norms that an applicable norm
   overrides.
3. **Verdict.** If a `prohibit` remains, the action is refused: its body
   does not run, an `action_refused` event is recorded (§8), and the call
   returns `false`. Otherwise the body runs and the call returns `true`.
   So a `permit` matters only by overriding a prohibition; model actions
   are permitted unless prohibited (§3).
4. **Obligations.** After the body runs:
   - every `oblige` norm whose trigger is this action, whose role holds
     for `a`, adds a pending obligation `(norm, a, bindings, due =
     tick + within)`;
   - every pending obligation whose required action is this one, for the
     same actor and bound values, is discharged, the oldest first. One
     call discharges one obligation per norm.
   A refused action triggers and discharges nothing.

**At each committed tick**, `check_rules(tick)` (RFC 0007 §5) also checks
obligations: each pending obligation with `due < tick` is missed. In due
order, then norm index, then creation order, it records
`obligation_missed`, runs the sanction block (if any) and records
`sanction_applied`, and is removed. A sanction is a block of statements
with the norm's bindings in scope. It may write state, but may not call
actions, so sanctions are not themselves subject to norms.

**Capacity.** Pending obligations live in a static table of 4,096
entries. A trigger that finds the table full records
`obligation_missed` at once with aux 1 (overflow) and runs the sanction,
so no obligation disappears unrecorded.

## 6. Precedence between conflicting norms

1. **Explicit overrides.** `overrides n` removes `n` when both apply. The
   override graph must be acyclic (a compile error otherwise), and
   overriding is transitive.
2. **Prohibition wins a tie.** A `permit` and a `prohibit` that both
   remain after step 1 give a refusal. This is the safe default; an author
   who wants the permission to win says so with `overrides`.
3. **Static warning.** `dol-check` warns when a `permit` and a `prohibit`
   name the same action and neither overrides the other, since their
   `when` conditions may overlap. Deciding whether they can overlap is a
   satisfiability question; the SMT-LIB backend (directive review §3) can
   answer it later.

Specificity ("the more specific norm wins", lex specialis) is not
inferred: DOL would have to decide which of two predicates is narrower.
Catala reaches the same rule by making exceptions explicit, which is what
`overrides` does.

## 7. Compilation

Like rules (RFC 0007 §8), norms desugar on the AST into DOL the existing
emitters compile:

- each role becomes a pure function `dol_role.<name>(a: i64) -> bool`;
- each action `f` becomes the wrapper `f` (the norm check of §5, then
  the body, then the obligation bookkeeping) around a private
  `dol_action_body.f`;
- the pending-obligation table and its scan are a DOL prelude on
  `mem_static`, beside the VCIL log, and `check_rules` calls the scan;
- **norm index**: a norm's position among the module's norms sorted by
  the bytes of their qualified names, as for rules. **Action index**:
  likewise among actions.

**The host manifest.** The `permit spirit` clauses of a module
(at most one norm may carry them) compile to a WASM custom section
`dol.capabilities.v1` whose content is deterministic CBOR (RFC 0003 §9.3):

```
{ "host_caps": [family name…, sorted, deduplicated],
  "fuel_max": uint,            (omitted when not given)
  "nbf": uint, "exp": uint }   (Unix seconds; omitted when not given)
```

The field names and meanings are RFC 0005 §9's, so a delegation can later
wrap the same map without a format change (decision 3). The section is
inside the module bytes and therefore inside the signed package hash. A
module without a `permit spirit` clause has no section, and the VM keeps
today's behaviour, so existing Spirits are unaffected.

## 8. Events

All events are VCIL v3 event records (RFC 0007 §5, `log.rs`). The kinds
exist; this RFC fixes their fields and adds two.

| kind | name | written by | aux | subject | value[0] | value[1] | value[2] |
|---|---|---|---|---|---|---|---|
| 0x8003 | `norm_refusal` | VM (host layer) | status code | world ABI function index (§9) | 0 | 0 | 0 |
| 0x8004 | `obligation_missed` | world | 0, or 1 overflow | norm index | actor (low 32 bits) | actor (high 32 bits) | due tick (low 32 bits) |
| 0x8006 | `action_refused` | world | 0 | norm index of the prohibition (lowest if several) | actor (low) | actor (high) | action index |
| 0x8007 | `sanction_applied` | world | 0 | norm index | actor (low) | actor (high) | due tick (low) |

Two changes to v3's field rules (`log.rs` `valid`): kinds `0x8004`,
`0x8006` and `0x8007` carry values, and `0x8004` allows aux 1. No released
Spirit emits these kinds, so the change stays within VCIL v3. The vudo
decoder accepts the same range (V4).

## 9. VM side (V4)

**The grant.** When `dol.capabilities.v1` is present, the effective grant
is the intersection of its `host_caps` with the capabilities the signed
Spirit manifest declares (RFC 0005 §9 rule 4). The grant is part of the
run: the run record carries it (a `capabilities` field in V5's core,
sorted, omitted when empty so existing record hashes stay), and a replay
or fork runs with exactly the recorded grant, so it records the same
`norm_refusal` events.

**Fuel.** `fuel_max` caps whichever budget the host uses (RFC 0005 §9
rule 3): a session budget gives `min(max_fuel, fuel_max, resources.fuel)`,
and a per-call refill gives `min(fuel_per_call, fuel_max, resources.fuel)`.

**The window.** `[nbf, exp]` is checked once, when a live run starts.
Replay and fork never check it, so an old run can still be replayed after
`exp`.

**A family that is not granted.** Today the world driver refuses, at
load, a module that imports an implemented family it was not granted
(`DriverError::CapabilityDenied`; render is exempt). That stays the rule
for modules without the section, so existing Spirits are unaffected. With
the section, the driver links each imported family that is not granted to
stubs instead:

- each stub returns `CAPABILITY_DENIED`, and fuel bounds a guest that
  keeps calling it;
- the VM buffers the refusal and writes `norm_refusal` in `after_commit`,
  at the tick the frame committed, where rule events are written. Calling
  the guest's `vcil_record_event` from inside the import would re-enter
  the guest and stamp the previous tick;
- at most one `norm_refusal` is written per (tick, function index), so a
  guest that polls a denied clock every frame does not fill the log.

A granted call records nothing (roadmap V4: "a permitted one never does").

**Function index.** The subject of `norm_refusal` is the function's
position among the `[[world_v1.functions]]` entries of
`worlds/abi/vudo-world-v1.toml`, counted from 0. From this RFC on, that
list is append-only: a new function goes at the end, and none is removed
or reordered, so an index never changes meaning. L5 adds a test that pins
the current order.

**Model norms** need no VM change: their events are ordinary world events
that V2 already collects.

## 10. Lean and SMT

A norm is also a proposition: `prohibit R to A when C` says no executed
`A` by a member of `R` has `C` in its pre-state. With L4 this becomes a
`Prop` over traces that a proof can establish for a given world, and with
the SMT backend `dol-check` can test a norm set for conflicts (§6.3) and
for obligations that can never be discharged. Both are later steps; the
runtime events are the first evidence.

## 11. Steps and tests

1. This RFC (dol).
2. L5 in dol:
   - parse `role`, `action` and `norm`; validate arity, bindings, the
     override graph and §5's restrictions on `holds`, `when` and `else`;
   - desugar to roles, action wrappers and the obligation prelude;
   - emit `dol.capabilities.v1`;
   - first world: `worlds/spirits/commons-grazing/`, the model of §1 with
     a scripted day where a herder exceeds the quota at a known tick and
     another never reports.
3. V4 in vudo: the manifest, the intersection, `norm_refusal` events and
   the widened decoder.
4. C4 (refusals): `vudo run` prints refused host calls.

**Done when** (roadmap L5 and V4):
- the commons world records `action_refused` at the tick the herder
  exceeds the quota, and the quota is not exceeded in the state;
- the warden's grazing on a full plot is not refused;
- the herder who never reports gets `obligation_missed` and
  `sanction_applied` at tick due + 1, and the fine is in the state;
- with the same inputs and no norms the world records none of these
  events;
- a host call outside the manifest returns `CAPABILITY_DENIED` and
  records `norm_refusal` at the tick its frame committed; a granted call
  records nothing; a module without the section is refused at load as
  today;
- a replay with the recorded grant reproduces the same events.

## 12. Open questions

1. **Obligations without a trigger.** "Every herder reports by tick 100"
   needs the set of role members, which a role predicate does not list.
   A later version may let a role enumerate a map's keys.
2. **Repeated obligations.** `every N ticks` is not in this version.
3. **Delegation.** When RFC 0005 Phase 3 lands, `dol.capabilities.v1`
   becomes the innermost delegation of a chain; nothing in this RFC
   changes.
4. **Ticks and wall-clock time.** Model deadlines are ticks; the host
   window `[nbf, exp]` is wall-clock time, because a host enforces it
   before any tick exists, and only when a live run starts (§9).

## 13. As built (L5 in dol, 0.1.2)

L5 implements §4–§8 in `src/wasm/deontic.rs`; `worlds/spirits/commons-grazing/`
is the §11 world. Where the text above left a choice open, the build
decided:

1. **`begin_tick(tick)`.** An event must follow its tick's input record
   (VCIL v3), so an action needs the input record written before it runs.
   A world with permit, prohibit or oblige norms calls the built-in
   `begin_tick(tick)` at the start of each tick and `check_rules(tick)`
   after its actions; either missing is a compile error. `check_rules`
   writes the input record only if `begin_tick` did not, then finds missed
   obligations, then runs the rule checks, so the checks see the
   sanctions' effects. A world commits after `check_rules`.
2. **Parameters.** Every parameter of an action is an `i64`, the first
   being the actor. An obligation stores its trigger's arguments, at most
   five.
3. **Discharge.** Within one call, obligations are discharged before new
   ones are created, so a call never discharges what it creates. Only an
   obligation not yet past due (`due >= tick`) can be discharged: acting
   late does not erase a miss. The required action's actor must be named
   as the trigger's actor (`report(by) after graze(by, …)`); otherwise it
   is a compile error.
4. **Scope.** A sanction sees the trigger's bindings only: a name that
   only the required action binds has no value when the obligation is
   missed.
5. **Overrides** relate a permit or prohibit norm to another on the same
   action; anything else (an obligation, a host grant, another action) is
   a compile error.
6. **Indices.** The norm index counts every norm, the host grant included.
   Roles are exported as `dol_role.<name>(a: i64) -> i32`.
7. **The §6.3 warning** comes from the compiler (`dol compile`);
   `dol-check` does not run the norm analysis yet.
8. **Maps in globals** do not compile to WASM yet, so the commons world
   keeps its state in plain globals read through pure functions; §1's
   example waits on that.
9. **`vcil_record_event`** in a DOL world still accepts kinds
   0x8001–0x8005 only: the VM records `norm_refusal` through it, and the
   world writes 0x8004, 0x8006 and 0x8007 itself. The Spirit runtime's
   decoder accepts §8's fields; `cube.wasm` and `orrery.wasm`, which link
   it, were rebuilt.
