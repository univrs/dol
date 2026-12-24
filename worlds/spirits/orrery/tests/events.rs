//! VCIL v3 event records (roadmap V2): the orrery writes v3 logs, records
//! events at the committed tick, and replay ignores them.

use orrery_spirit::content::Orrery;
use spirit_runtime::fake::FakeHost;
use spirit_runtime::log::{self, *};
use spirit_runtime::replay::replay;
use spirit_runtime::status::{INVALID_ARGUMENT, SUCCESS};
use spirit_runtime::Runtime;

type Spirit = Runtime<Orrery, FakeHost>;

#[test]
fn events_are_logged_at_the_committed_tick_and_replay_skips_them() {
    let mut s = Spirit::init(FakeHost::default()).unwrap();
    let after_init = s.world_tick();
    assert_eq!(s.record_event(EVENT_OBSERVABLE, 0, 7, [1, -2, 3]), SUCCESS);
    assert_eq!(s.tick(), SUCCESS);
    assert_eq!(s.record_event(EVENT_RULE_VIOLATION, 0, 0, [0; 3]), SUCCESS);
    assert_eq!(s.record_event(EVENT_RULE_FAILURE, 2, 1, [0; 3]), SUCCESS);
    assert_eq!(s.tick(), SUCCESS);

    let d = log::decode(s.input_log()).expect("a valid v3 log");
    assert_eq!(d.version, VERSION_3);
    let events: Vec<_> = d
        .events
        .iter()
        .map(|e| (e.tick, e.kind, e.aux, e.subject(), e.vector))
        .collect();
    assert_eq!(
        events,
        [
            (after_init, EVENT_OBSERVABLE, 0, 7, [1, -2, 3]),
            (after_init + 1, EVENT_RULE_VIOLATION, 0, 0, [0; 3]),
            (after_init + 1, EVENT_RULE_FAILURE, 2, 1, [0; 3]),
        ]
    );
    let replayed = replay::<Orrery>(s.input_log()).expect("replay skips events");
    assert_eq!(replayed.state_hash(), s.world().state_hash());
}

#[test]
fn record_event_refuses_input_kinds_and_invalid_fields() {
    let mut s = Spirit::init(FakeHost::default()).unwrap();
    let before = s.input_log().to_vec();
    for (kind, aux, value) in [
        (KIND_SPAWN, 0, [0; 3]),
        (0x8008, 0, [0; 3]),
        (EVENT_RULE_FAILURE, 0, [0; 3]),
        (EVENT_RULE_VIOLATION, 0, [1, 0, 0]),
    ] {
        assert_eq!(
            s.record_event(kind, aux, 0, value),
            INVALID_ARGUMENT,
            "{kind:#x}"
        );
    }
    assert_eq!(s.input_log(), before, "a refused event changes nothing");
}
