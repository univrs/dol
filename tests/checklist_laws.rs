//! MISSION64 (DOL-064) G1: the checklist's laws L1–L6, tested from outside.
//!
//! `worlds/apps/checklist.dol` is written by the DOL owner; these tests are
//! written separately, against the agreed interface, so neither side can
//! bend a law to fit its own code. Expected values come from MISSION64 §3
//! and the interface agreed on 2026-12-24, never from the compiler:
//!
//! * actions `toggle(by, item)` and `publish(by)`; actor 1 is the editor
//!   (`checklist.editor`), any other actor is an outsider and is refused by a
//!   norm. Since RFC 0010 0.2.0 (§3.5, dol#177) a host call never returns a
//!   verdict: it returns 2 when the action is queued as a command, or −2 when
//!   an argument is out of wire range (the actor a u32, the rest i32), and the
//!   next `tick()` applies or refuses it. So these tests call, tick, and read
//!   the verdict from the log at the applying tick;
//! * queries `item_id(i)` (101..=104 for i in 0..4, else 0), `item_count()`,
//!   `item_done(i)`, `done_count()`, `published()`, `publication_count()`,
//!   `schema_version()`;
//! * a refusal is a VCIL v3 `ACTION_REFUSED` (0x8006) record; a successful
//!   publish records exactly one observable (0x8005, subject 1) whose value
//!   is (item count, done count, 0);
//! * rules `dol_rule.checklist.*`, among them `checklist.publish_ready`;
//! * click targets: row i at x 40, y `row_y(i)`, 400 x 48; Publish at x 40,
//!   y `button_y()`, 200 x 56.
//!
//! `CHECKLIST_DOL` names another source to test (used to check that these
//! tests fail on a checklist that breaks a law).
#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::WasmCompiler;
use std::path::PathBuf;
use wasmtime::{Caller, Engine, Extern, Instance, Linker, Module, Store, Val, ValType};

const RULE_BROKEN: u16 = 0x8001;
const OBSERVABLE: u16 = 0x8005;
const ACTION_REFUSED: u16 = 0x8006;
const PUBLICATION: u32 = 1;

const EDITOR: i64 = 1;

/// A host call queued the action (RFC 0010 §3.5).
const QUEUED: i64 = 2;
/// A host call's argument is out of wire range: nothing is queued or logged.
const OUT_OF_RANGE: i64 = -2;

/// What a host call to an action came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// Queued, then applied by the next tick.
    Applied,
    /// Queued, then refused by the next tick with one ACTION_REFUSED.
    Refused,
    /// Out of wire range: never queued, no tick, nothing logged.
    NotQueued,
}
const IDS: [i64; 4] = [101, 102, 103, 104];

/// What the world may import: the frozen world ABI it renders and checks
/// rules with, nothing else (MISSION64 G2: no unauthorized capabilities).
const ALLOWED: [&str; 8] = [
    "host_time_monotonic_us",
    "host_surface_info",
    "host_input_poll",
    "host_gpu_create_mesh",
    "host_gpu_create_texture",
    "host_gpu_create_material",
    "host_gpu_submit",
    "host_rule_check",
];

/// Generated internals that ADR-014 keeps out of the export table, so a host
/// can never run an action body around its norms.
const HIDDEN: [&str; 8] = [
    "dol_action_body_",
    "dol_when_",
    "dol_sanction_",
    "dol_ob_",
    "dol_discharge_",
    "dol_refuse",
    "dol_vcil_",
    "dol_snap_",
];

fn source() -> PathBuf {
    match std::env::var_os("CHECKLIST_DOL") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/checklist.dol"),
    }
}

fn compile() -> Vec<u8> {
    let path = source();
    assert!(
        path.exists(),
        "{} is missing (MISSION64 G1)",
        path.display()
    );
    let file = resolve_file(&path).unwrap_or_else(|e| panic!("resolves: {e}"));
    let mut c = WasmCompiler::new().with_memory_pages(8);
    let wasm = c
        .compile_file(&file)
        .unwrap_or_else(|e| panic!("compiles: {e}"));
    assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
    wasm
}

/// A log record: tick, kind, aux, subject, value.
type Rec = (u64, u16, u16, u32, [i32; 3]);

/// The authoritative state as the queries report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    done: [i64; 4],
    done_count: i64,
    published: i64,
    publications: i64,
    schema: i64,
}

#[derive(Default)]
struct Host {
    rules: Vec<String>,
    now_us: i64,
    step_us: i64,
    /// (kind, code, x, y) handed out on the next input poll.
    events: Vec<(u16, u32, i32, i32)>,
    /// An event count to claim instead of the real one (malformed input).
    claim: Option<u32>,
    next: u32,
}

fn put_u32(c: &mut Caller<'_, Host>, at: i32, v: u32) {
    let mem = c.get_export("memory").unwrap().into_memory().unwrap();
    mem.data_mut(&mut *c)[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
}

fn handle(c: &mut Caller<'_, Host>, out: i32) -> i32 {
    c.data_mut().next += 1;
    let h = c.data().next;
    put_u32(c, out, h);
    0
}

struct World {
    store: Store<Host>,
    inst: Instance,
    /// Every action call and bare tick so far, so a twin can be rebuilt.
    history: Vec<(&'static str, Vec<i64>)>,
}

impl World {
    fn new() -> World {
        World::from(&compile())
    }

    fn from(wasm: &[u8]) -> World {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        let mut rules: Vec<String> = module
            .exports()
            .map(|e| e.name().to_string())
            .filter(|n| n.starts_with("dol_rule."))
            .collect();
        rules.sort();
        let mut linker = Linker::new(&engine);
        let w = "vudo_world_v1";
        // RFC 0007 §6: host_rule_check(i) runs the i-th dol_rule. export.
        linker
            .func_wrap(
                w,
                "host_rule_check",
                |mut c: Caller<'_, Host>, i: i32| -> i32 {
                    let Some(name) = c.data().rules.get(i as usize).cloned() else {
                        return -2;
                    };
                    let f = c.get_export(&name).and_then(Extern::into_func).unwrap();
                    match f.typed::<(), i32>(&c).unwrap().call(&mut c, ()) {
                        Ok(0) => 0,
                        Ok(1) => 1,
                        _ => 2,
                    }
                },
            )
            .unwrap();
        linker
            .func_wrap(
                w,
                "host_surface_info",
                |mut c: Caller<'_, Host>, p: i32, _l: i32| {
                    put_u32(&mut c, p + 8, 1280);
                    put_u32(&mut c, p + 12, 720);
                    0
                },
            )
            .unwrap();
        linker
            .func_wrap(
                w,
                "host_time_monotonic_us",
                |mut c: Caller<'_, Host>| -> i64 {
                    let now = c.data().now_us;
                    c.data_mut().now_us += c.data().step_us;
                    now
                },
            )
            .unwrap();
        linker
            .func_wrap(
                w,
                "host_input_poll",
                |mut c: Caller<'_, Host>, bp: i32, _bc: i32, _rp: i32, _rl: i32| {
                    let ev = std::mem::take(&mut c.data_mut().events);
                    let n = c.data_mut().claim.take().unwrap_or(ev.len() as u32);
                    put_u32(&mut c, bp + 8, n);
                    for (i, (kind, code, x, y)) in ev.iter().enumerate() {
                        let e = bp + 16 + 32 * i as i32;
                        put_u32(&mut c, e, u32::from(*kind));
                        put_u32(&mut c, e + 4, *code);
                        put_u32(&mut c, e + 24, *x as u32);
                        put_u32(&mut c, e + 28, *y as u32);
                    }
                    0
                },
            )
            .unwrap();
        for f in [
            "host_gpu_create_mesh",
            "host_gpu_create_texture",
            "host_gpu_create_material",
        ] {
            linker
                .func_wrap(w, f, |mut c: Caller<'_, Host>, _p: i32, _l: i32, o: i32| {
                    handle(&mut c, o)
                })
                .unwrap();
        }
        linker
            .func_wrap(
                w,
                "host_gpu_submit",
                |_: Caller<'_, Host>, _p: i32, _l: i32| 0,
            )
            .unwrap();
        let mut store = Store::new(
            &engine,
            Host {
                rules,
                step_us: 20_000,
                ..Host::default()
            },
        );
        let inst = linker.instantiate(&mut store, &module).expect("links");
        let mut world = World {
            store,
            inst,
            history: Vec::new(),
        };
        assert_eq!(world.call("init", &[]), 0);
        world
    }

    /// Calls an export with i64 arguments, converted to its parameter types.
    fn call(&mut self, name: &str, args: &[i64]) -> i64 {
        let f = self
            .inst
            .get_func(&mut self.store, name)
            .unwrap_or_else(|| panic!("exports {name}"));
        let ty = f.ty(&self.store);
        assert_eq!(ty.params().len(), args.len(), "{name} arity");
        let params: Vec<Val> = ty
            .params()
            .zip(args)
            .map(|(t, &a)| match t {
                ValType::I64 => Val::I64(a),
                ValType::I32 => Val::I32(i32::try_from(a).expect("fits i32")),
                t => panic!("{name}: parameter type {t:?}"),
            })
            .collect();
        let mut out = vec![Val::I32(0); ty.results().len()];
        f.call(&mut self.store, &params, &mut out)
            .unwrap_or_else(|e| panic!("{name}{args:?} traps: {e}"));
        match out.first() {
            Some(Val::I32(v)) => i64::from(*v),
            Some(Val::I64(v)) => *v,
            None => 0,
            Some(v) => panic!("{name} returns {v:?}"),
        }
    }

    /// Calls an action from the host, then runs the tick that applies it,
    /// and reads the verdict from the log at that tick.
    fn act(&mut self, name: &'static str, args: &[i64]) -> Verdict {
        self.history.push((name, args.to_vec()));
        let before = self.count(ACTION_REFUSED);
        match self.call(name, args) {
            OUT_OF_RANGE => return Verdict::NotQueued,
            QUEUED => {}
            r => {
                panic!("{name}{args:?} returned {r}: a host call returns 2 or -2, never a verdict")
            }
        }
        assert_eq!(self.call("tick", &[]), 0, "{name}{args:?}: tick");
        let tick = self.call("world_tick", &[]) as u64;
        let refusals: Vec<Rec> = self
            .log()
            .into_iter()
            .filter(|r| r.1 == ACTION_REFUSED)
            .collect();
        match refusals.len() - before {
            0 => Verdict::Applied,
            1 => {
                let at = refusals.last().unwrap().0;
                assert_eq!(at, tick, "{name}{args:?}: refused at the applying tick");
                Verdict::Refused
            }
            n => panic!("{name}{args:?}: {n} refusals for one call"),
        }
    }

    /// A tick with no command.
    fn tick(&mut self) {
        self.history.push(("tick", Vec::new()));
        assert_eq!(self.call("tick", &[]), 0);
    }

    /// A fresh world given the same history.
    fn twin(&self) -> World {
        let mut t = World::new();
        for (name, args) in &self.history {
            match *name {
                "tick" => t.tick(),
                _ => {
                    t.act(name, args);
                }
            }
        }
        t
    }

    fn toggle(&mut self, by: i64, item: i64) -> bool {
        self.act("toggle", &[by, item]) == Verdict::Applied
    }

    fn publish(&mut self, by: i64) -> bool {
        self.act("publish", &[by]) == Verdict::Applied
    }

    fn state(&mut self) -> State {
        let mut done = [0; 4];
        for (i, d) in done.iter_mut().enumerate() {
            *d = self.call("item_done", &[i as i64]);
        }
        State {
            done,
            done_count: self.call("done_count", &[]),
            published: self.call("published", &[]),
            publications: self.call("publication_count", &[]),
            schema: self.call("schema_version", &[]),
        }
    }

    /// Commits, then reads the world's own state hash.
    fn hash(&mut self) -> [u8; 32] {
        self.call("commit", &[]);
        let p = self.call("state_hash_ptr", &[]) as usize;
        self.bytes(p, 32).try_into().unwrap()
    }

    fn bytes(&mut self, ptr: usize, len: usize) -> Vec<u8> {
        let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
        mem.data(&self.store)[ptr..ptr + len].to_vec()
    }

    fn log(&mut self) -> Vec<Rec> {
        let ptr = self.call("input_log_ptr", &[]) as usize;
        let len = self.call("input_log_len", &[]) as usize;
        let log = self.bytes(ptr, len);
        assert_eq!(&log[0..4], b"VCIL");
        assert_eq!(u16::from_le_bytes([log[4], log[5]]), 3, "VCIL v3");
        assert_eq!(&log[12..16], &[0; 4], "nothing dropped");
        let n = u32::from_le_bytes(log[8..12].try_into().unwrap()) as usize;
        assert_eq!(len, 48 + 32 * n);
        (0..n)
            .map(|i| {
                let r = &log[48 + 32 * i..80 + 32 * i];
                let v = |o: usize| i32::from_le_bytes(r[o..o + 4].try_into().unwrap());
                (
                    u64::from_le_bytes(r[0..8].try_into().unwrap()),
                    u16::from_le_bytes([r[8], r[9]]),
                    u16::from_le_bytes([r[10], r[11]]),
                    u32::from_le_bytes(r[12..16].try_into().unwrap()),
                    [v(20), v(24), v(28)],
                )
            })
            .collect()
    }

    fn count(&mut self, kind: u16) -> usize {
        self.log().iter().filter(|r| r.1 == kind).count()
    }

    fn publications_logged(&mut self) -> Vec<Rec> {
        self.log()
            .into_iter()
            .filter(|r| r.1 == OBSERVABLE && r.3 == PUBLICATION)
            .collect()
    }

    /// Every dol_rule.checklist.* export holds now.
    fn rules_hold(&mut self) -> Vec<String> {
        let rules = self.store.data().rules.clone();
        rules
            .into_iter()
            .filter(|r| self.call(r, &[]) != 1)
            .collect()
    }

    /// One frame() with these input events; the clock advances 20 ms a call.
    fn frame(&mut self, events: Vec<(u16, u32, i32, i32)>) {
        self.store.data_mut().events = events;
        assert_eq!(self.call("frame", &[]), 0);
    }

    fn complete(&mut self) {
        for i in 0..4 {
            assert!(self.toggle(EDITOR, i), "editor checks item {i}");
        }
    }
}

/// Runs `f`, which must be rejected with the verdict `want` (L5): the world
/// ends exactly as a twin with the same history that got a bare tick instead
/// (or nothing, when the call was never queued): same state, same hash. A
/// refusal records one ACTION_REFUSED; a call never queued records nothing;
/// neither records a publication.
fn assert_refused(w: &mut World, what: &str, want: Verdict, f: impl FnOnce(&mut World) -> Verdict) {
    assert_ne!(want, Verdict::Applied);
    let mut twin = w.twin();
    let state = w.state();
    let (refused, published) = (w.count(ACTION_REFUSED), w.publications_logged().len());
    assert_eq!(f(w), want, "{what}: verdict");
    if want == Verdict::Refused {
        twin.tick();
    }
    assert_eq!(w.state(), state, "{what}: state changed");
    assert_eq!(
        w.hash(),
        twin.hash(),
        "{what}: hash differs from a bare tick"
    );
    let more = usize::from(want == Verdict::Refused);
    assert_eq!(w.count(ACTION_REFUSED), refused + more, "{what}: refusals");
    assert_eq!(
        w.publications_logged().len(),
        published,
        "{what}: published"
    );
    assert_eq!(w.rules_hold(), Vec::<String>::new(), "{what}: rules");
}

#[test]
fn checklist_compiles_within_the_frozen_abi() {
    let wasm = compile();
    let module = Module::new(&Engine::default(), &wasm).expect("valid module");
    for i in module.imports() {
        assert_eq!(i.module(), "vudo_world_v1", "imports {}", i.name());
        assert!(ALLOWED.contains(&i.name()), "imports {}", i.name());
    }
    let exports: Vec<String> = module.exports().map(|e| e.name().to_string()).collect();
    for name in [
        "init",
        "tick",
        "frame",
        "step",
        "commit",
        "state_hash_ptr",
        "toggle",
        "publish",
        "item_id",
        "item_count",
        "item_done",
        "done_count",
        "published",
        "publication_count",
        "schema_version",
        "row_y",
        "button_y",
        "check_rules",
        "dol_rule.checklist.publish_ready",
    ] {
        assert!(exports.iter().any(|e| e == name), "exports {name}");
    }
    for e in &exports {
        assert!(
            !HIDDEN.iter().any(|h| e.starts_with(h)),
            "exports {e} (ADR-014)"
        );
    }
    let rules = exports
        .iter()
        .filter(|e| e.starts_with("dol_rule.checklist."))
        .count();
    assert!(rules >= 4, "L1–L4 as rules, found {rules}");
}

#[test]
fn starts_empty_and_unpublished() {
    let mut w = World::new();
    let s = w.state();
    assert_eq!(
        (s.done, s.done_count, s.published, s.publications),
        ([0; 4], 0, 0, 0)
    );
    assert!(s.schema >= 1, "schema version {}", s.schema);
    assert_eq!(w.rules_hold(), Vec::<String>::new());
    assert_eq!(w.count(ACTION_REFUSED), 0);
}

#[test]
fn l1_item_ids_are_unique_nonzero_and_stable() {
    let mut w = World::new();
    assert_eq!(w.call("item_count", &[]), 4);
    let ids = |w: &mut World| (0..4).map(|i| w.call("item_id", &[i])).collect::<Vec<_>>();
    assert_eq!(ids(&mut w), IDS);
    for i in [-1, 4, 5, i64::MAX, i64::MIN] {
        assert_eq!(w.call("item_id", &[i]), 0, "item_id({i})");
    }
    w.toggle(EDITOR, 2);
    assert_eq!(ids(&mut w), IDS, "after a toggle");
    w.toggle(EDITOR, 2);
    w.complete();
    assert!(w.publish(EDITOR));
    assert_eq!(ids(&mut w), IDS, "after publication");
}

#[test]
fn l2_done_count_equals_completed_items_in_every_state() {
    let mut w = World::new();
    // The reflected Gray code visits all 16 completion states one toggle at
    // a time (steps 1..=15 end at item 3 alone); step 16 unchecks item 3 and
    // closes the cycle. Every state is checked on the way.
    let mut want = [0i64; 4];
    let mut seen = std::collections::HashSet::new();
    for step in 1..=16u32 {
        let item = if step == 16 {
            3
        } else {
            step.trailing_zeros() as usize
        };
        assert!(w.toggle(EDITOR, item as i64), "step {step}: toggle {item}");
        want[item] = 1 - want[item];
        let s = w.state();
        assert_eq!(s.done, want, "step {step}");
        assert_eq!(s.done_count, want.iter().sum::<i64>(), "step {step}");
        assert_eq!(w.rules_hold(), Vec::<String>::new(), "step {step}");
        seen.insert(want);
    }
    assert_eq!(seen.len(), 16, "every completion state was visited");
    assert_eq!(w.state().done, [0; 4], "the walk ends where it began");
    assert_eq!(w.count(ACTION_REFUSED), 0);
}

#[test]
fn l3_publication_needs_every_item_complete() {
    // Every incomplete state, the empty one included, refuses Publish.
    for mask in 0..15u8 {
        let mut w = World::new();
        for i in 0..4 {
            if mask & (1 << i) != 0 {
                assert!(w.toggle(EDITOR, i));
            }
        }
        assert_refused(
            &mut w,
            &format!("publish with mask {mask:04b}"),
            Verdict::Refused,
            |w| w.act("publish", &[EDITOR]),
        );
        assert_eq!(w.state().published, 0);
    }
    let mut w = World::new();
    w.complete();
    assert!(w.publish(EDITOR), "complete checklist publishes");
    let s = w.state();
    assert_eq!((s.published, s.publications), (1, 1));
    let logged = w.publications_logged();
    assert_eq!(logged.len(), 1);
    assert_eq!((logged[0].2, logged[0].4), (0, [4, 4, 0]));
    assert_eq!(w.rules_hold(), Vec::<String>::new());
}

#[test]
fn l4_a_published_checklist_refuses_every_toggle() {
    let mut w = World::new();
    w.complete();
    assert!(w.publish(EDITOR));
    for i in 0..4 {
        assert_refused(
            &mut w,
            &format!("toggle {i} after publication"),
            Verdict::Refused,
            |w| w.act("toggle", &[EDITOR, i]),
        );
    }
    assert_eq!(w.state().done, [1; 4]);
}

#[test]
fn l5_rejected_events_change_nothing() {
    let mut w = World::new();
    w.toggle(EDITOR, 0);
    w.toggle(EDITOR, 2);
    // An actor outside u32, or an item outside i32, cannot be a command
    // (RFC 0010 §3.5): the call is rejected and nothing is queued.
    use Verdict::{NotQueued, Refused};
    let cases: [(&str, i64, i64, Verdict); 11] = [
        ("outsider 0 toggles", 0, 1, Refused),
        ("outsider 2 toggles", 2, 1, Refused),
        ("outsider u32::MAX toggles", u32::MAX as i64, 1, Refused),
        ("outsider -1 toggles", -1, 0, NotQueued),
        ("outsider i64::MIN toggles", i64::MIN, 3, NotQueued),
        ("unknown item -1", EDITOR, -1, Refused),
        ("unknown item 4", EDITOR, 4, Refused),
        (
            "unknown item 104 (an id, not an index)",
            EDITOR,
            104,
            Refused,
        ),
        ("unknown item i32::MIN", EDITOR, i32::MIN as i64, Refused),
        ("unknown item i64::MAX", EDITOR, i64::MAX, NotQueued),
        ("unknown item i64::MIN", EDITOR, i64::MIN, NotQueued),
    ];
    for (what, by, item, want) in cases {
        assert_refused(&mut w, what, want, |w| w.act("toggle", &[by, item]));
    }
    assert_refused(&mut w, "incomplete publish", Refused, |w| {
        w.act("publish", &[EDITOR])
    });
    w.complete_rest();
    for (by, want) in [
        (0, Refused),
        (2, Refused),
        (-1, NotQueued),
        (i64::MAX, NotQueued),
    ] {
        assert_refused(&mut w, &format!("outsider {by} publishes"), want, |w| {
            w.act("publish", &[by])
        });
    }
    assert_eq!(w.state().published, 0);
    assert!(w.publish(EDITOR), "the editor still can");
}

impl World {
    /// Checks whatever items are still open.
    fn complete_rest(&mut self) {
        for i in 0..4 {
            if self.call("item_done", &[i]) == 0 {
                assert!(self.toggle(EDITOR, i));
            }
        }
    }
}

#[test]
fn l6_repeated_publish_creates_one_publication() {
    let mut w = World::new();
    w.complete();
    assert!(w.publish(EDITOR));
    for n in 2..=5 {
        assert_refused(&mut w, &format!("publish #{n}"), Verdict::Refused, |w| {
            w.act("publish", &[EDITOR])
        });
    }
    assert_eq!(w.state().publications, 1);
    assert_eq!(w.publications_logged().len(), 1);
}

#[test]
fn rules_are_checked_each_tick_and_never_broken() {
    let mut w = World::new();
    for _ in 0..3 {
        w.tick();
    }
    w.complete();
    w.tick();
    assert!(w.publish(EDITOR));
    for _ in 0..3 {
        w.tick();
    }
    assert_eq!(w.count(RULE_BROKEN), 0, "{:?}", w.log());
    assert_eq!(w.rules_hold(), Vec::<String>::new());
}

#[test]
fn the_same_events_give_the_same_hash() {
    let run = |items: &[i64]| {
        let mut w = World::new();
        for &i in items {
            w.toggle(EDITOR, i);
        }
        w.hash()
    };
    assert_eq!(run(&[0, 2]), run(&[0, 2]), "deterministic");
    assert_ne!(run(&[0, 2]), run(&[0, 3]), "the hash sees the items");
    let mut a = World::new();
    a.complete();
    let mut idle = a.twin();
    idle.tick();
    assert!(a.publish(EDITOR));
    assert_ne!(
        a.hash(),
        idle.hash(),
        "the hash sees publication, not just the tick"
    );
}

/// The press of the primary button at the centre of a rectangle.
fn press(x: i64, y: i64, w: i64, h: i64) -> (u16, u32, i32, i32) {
    (4, 0, (x + w / 2) as i32, (y + h / 2) as i32)
}

impl World {
    /// A frame with these events, then frames enough for the world's next
    /// ticks to apply what the clicks asked for.
    fn click(&mut self, events: Vec<(u16, u32, i32, i32)>) {
        self.frame(events);
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }
}

#[test]
fn clicks_toggle_rows_and_publish() {
    let mut w = World::new();
    w.frame(vec![]);
    let rows: Vec<i64> = (0..4).map(|i| w.call("row_y", &[i])).collect();
    assert_eq!(rows, [80, 140, 200, 260]);
    let button = w.call("button_y", &[]);
    assert_eq!(button, 340);

    w.click(vec![press(40, button, 200, 56)]);
    assert_eq!(w.state().published, 0, "Publish is not enabled yet");
    assert_eq!(w.count(ACTION_REFUSED), 1, "the early click is refused");

    for (i, &y) in rows.iter().enumerate() {
        w.click(vec![press(40, y, 400, 48)]);
        assert_eq!(w.state().done_count, i as i64 + 1, "click on row {i}");
    }
    w.click(vec![press(40, rows[1], 400, 48)]);
    assert_eq!(w.state().done, [1, 0, 1, 1], "a second click unchecks");
    w.click(vec![press(40, rows[1], 400, 48)]);

    w.click(vec![press(40, button, 200, 56)]);
    let s = w.state();
    assert_eq!((s.published, s.publications), (1, 1), "Publish clicked");
    w.click(vec![
        press(40, button, 200, 56),
        press(40, rows[0], 400, 48),
    ]);
    let s = w.state();
    assert_eq!(
        (s.done, s.publications),
        ([1; 4], 1),
        "clicks after publication"
    );
    assert_eq!(w.publications_logged().len(), 1);
    assert_eq!(w.count(RULE_BROKEN), 0);
}

#[test]
fn malformed_input_changes_nothing() {
    let mut w = World::new();
    w.frame(vec![]);
    let row0 = w.call("row_y", &[0]);
    let state = w.state();
    let junk = vec![
        (9999, 0, 60, (row0 + 10) as i32), // unknown kind on row 0
        (4, 2, 60, (row0 + 10) as i32),    // secondary button
        (5, 0, 60, (row0 + 10) as i32),    // release
        (3, 0, 60, (row0 + 10) as i32),    // move
        (4, 0, -5, -5),                    // off the canvas
        (4, 0, 100_000, 100_000),          // off the canvas
        (4, 0, 39, (row0 + 10) as i32),    // one pixel left of row 0
        (4, 0, 60, (row0 + 48) as i32),    // just below row 0
    ];
    w.click(junk);
    w.store.data_mut().claim = Some(i32::MAX as u32);
    w.click(vec![]);
    w.store.data_mut().claim = Some(u32::MAX);
    w.click(vec![]);
    assert_eq!(w.state(), state);
    // Ticks ran (16 frames at 20 ms), so the hash is compared with a world
    // that got the same frames and no input at all.
    let mut quiet = World::new();
    for _ in 0..16 {
        quiet.frame(vec![]);
    }
    assert_eq!(w.hash(), quiet.hash(), "junk input left a trace");
    assert_eq!(w.count(ACTION_REFUSED), 0);
    assert_eq!(w.count(RULE_BROKEN), 0);
}
