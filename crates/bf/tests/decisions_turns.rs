//! The one judge of the human's quoted words, the rule of how a name is held, the
//! switch of a session, the recording of a message and the audit view.

use crate::common;
use bf::decisions::audit::{rows, Scope};
use bf::decisions::{
    holds_name, holds_space, judge, names_space_loosely, Decide, Kind, Named, Thing,
};
use bf::state::fold::State;
use bf::state::fold::Turn;
use common::*;
use serde_json::json;

fn turn(seq: u64, text: &str, intent: &str, session: &str) -> Turn {
    Turn {
        seq,
        text: text.into(),
        at: String::new(),
        used: false,
        transcript: String::new(),
        prompt: String::new(),
        session: session.into(),
        space: "default".into(),
        intent: intent.into(),
        count: seq,
        mark: false,
        notice: false,
        after_notice: false,
        no_id: false,
        conductor: false,
        unsealed: false,
        asked: String::new(),
        picked: false,
        sent: String::new(),
        comment: String::new(),
        said_at: 0,
        came_at: 0,
        sent_from: None,
        by_meaning: false,
        carried: false,
    }
}

fn state(turns: Vec<Turn>) -> State {
    State {
        turns,
        ..State::default()
    }
}

fn refused(r: Result<Turn, bf::refusal::Fail>) -> String {
    match r {
        Err(e) => e.to_string(),
        Ok(t) => panic!("expected a refusal, took message {}", t.seq),
    }
}

#[test]
fn name_is_held_in_the_examples_of_d52() {
    for w in [
        "bring back billing.",
        "move to space billing.",
        "billing,",
        "billing's",
        "(billing)",
        "`billing`",
        "Billing",
        "bring back billing",
    ] {
        assert!(holds_name(w, "billing"), "{w}");
    }
    for w in [
        "billing.toml",
        "billing.v2",
        ".billing",
        "billing-v2",
        "billing_v2",
        "billing_id",
        "my_billing",
        "docs/billing/x",
        "`docs\\billing\\x`",
        "billing\\x",
        "billing\u{e9}",
        "billing\u{0301}",
        "billing\u{0436}",
        "billing./run",
        "`billing.\\run`",
    ] {
        assert!(!holds_name(w, "billing"), "{w}");
    }
}

#[test]
fn a_spaces_name_counts_with_the_word_space_beside_it() {
    assert!(holds_space("move to space billing.", "billing"));
    assert!(holds_space("the billing space", "billing"));
    assert!(holds_space("the default space", "default"));
    assert!(holds_space("space `billing`", "billing"));
    assert!(!holds_space("use the default settings", "default"));
    assert!(!holds_space("move to billing", "billing"));
    assert!(!holds_space("space billing_v2", "billing"));
}

#[test]
fn another_space_is_named_looser_but_default_still_needs_the_word() {
    assert!(names_space_loosely("accept billing's rules", "billing"));
    assert!(names_space_loosely(
        "accept the policy for billing.",
        "billing"
    ));
    assert!(!names_space_loosely("keep the default budget", "default"));
    assert!(names_space_loosely("the default space", "default"));
}

fn gate_thing<'a>(st: &'a State, intent: &str) -> Thing<'a> {
    let mut t = Thing::new(st, "G-1", "default", Some(intent));
    t.listed_seq = 1;
    t
}

#[test]
fn a_message_of_one_intent_decides_nothing_in_another() {
    let st = state(vec![
        turn(2, "approve alpha", "alpha", "s1"),
        turn(3, "approve beta", "beta", "s2"),
    ]);
    // The message of the first intent is refused for the second, naming the intent it belongs to.
    let e = refused(judge(&gate_thing(&st, "beta"), Kind::Gate, "approve alpha"));
    assert!(e.contains("alpha"), "{e}");
    let ok = judge(&gate_thing(&st, "alpha"), Kind::Gate, "approve alpha").unwrap();
    assert_eq!(ok.seq, 2);
    // Settling a finding, releasing, amending and a merge are refused alike.
    for k in [Kind::Finding, Kind::Release, Kind::Amend, Kind::Merge] {
        let e = refused(judge(&gate_thing(&st, "beta"), k, "approve alpha"));
        assert!(e.contains("alpha"), "{e}");
    }
}

#[test]
fn a_message_is_used_once_and_only_after_the_engine_asked() {
    let mut used = turn(2, "approve it", "alpha", "s1");
    used.used = true;
    let st = state(vec![used]);
    assert!(!refused(judge(&gate_thing(&st, "alpha"), Kind::Gate, "approve it")).is_empty());
    let st = state(vec![turn(1, "approve it", "alpha", "s1")]);
    let mut t = gate_thing(&st, "alpha");
    t.listed_seq = 1;
    assert!(!refused(judge(&t, Kind::Gate, "approve it")).is_empty());
    t.listed_seq = 0;
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
}

#[test]
fn an_older_message_with_no_intent_reads_as_the_first_intents() {
    let mut old = turn(2, "approve it", "", "");
    old.space = String::new();
    let st = state(vec![old]);
    assert!(judge(&gate_thing(&st, "first"), Kind::Gate, "approve it").is_ok());
}

#[test]
fn content_that_changed_since_it_was_listed_is_refused() {
    let st = state(vec![turn(2, "approve it", "alpha", "s1")]);
    let mut t = gate_thing(&st, "alpha");
    t.listed_hash = Some("aaa".into());
    t.current_hash = Some("bbb".into());
    let e = refused(judge(&t, Kind::Gate, "approve it"));
    assert!(e.contains("G-1"), "{e}");
    t.current_hash = Some("aaa".into());
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
}

#[test]
fn a_marked_message_names_the_intent_while_two_are_open() {
    let mut m = turn(2, "approve it", "alpha", "s1");
    m.mark = true;
    let st = state(vec![m]);
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    let e = refused(judge(&t, Kind::Gate, "approve it"));
    assert!(e.contains("alpha"), "{e}");
    // With one intent open the mark binds nothing.
    t.intents_open = 1;
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
    // And a message that holds the name decides.
    let mut m = turn(2, "approve it for alpha", "alpha", "s1");
    m.mark = true;
    let st = state(vec![m]);
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    assert!(judge(&t, Kind::Gate, "approve it for alpha").is_ok());
    // Creating is never held by the mark.
    let mut m = turn(2, "new work please", "alpha", "s1");
    m.mark = true;
    let st = state(vec![m]);
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    assert!(judge(&t, Kind::Create, "new work please").is_ok());
}

#[test]
fn name_same_wait_asks_for_the_name_when_the_step_waits_twice() {
    let st = state(vec![turn(2, "approve it", "alpha", "s1")]);
    let mut t = gate_thing(&st, "alpha");
    t.same_wait = 2;
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
    t.name_same_wait = true;
    let e = refused(judge(&t, Kind::Gate, "approve it"));
    assert!(e.contains("alpha"), "{e}");
    t.same_wait = 1;
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
}

#[test]
fn a_message_that_names_another_thing_is_refused() {
    let st = state(vec![turn(2, "accept F-3 please", "alpha", "s1")]);
    let mut t = Thing::new(&st, "F-2", "default", Some("alpha"));
    t.read_as = vec![Named::id("F-2")];
    t.others = vec![Named::id("F-3")];
    let e = refused(judge(&t, Kind::Finding, "accept F-3 please"));
    assert!(e.contains("F-3"), "{e}");
    t.read_as = vec![Named::id("F-3")];
    t.others = vec![Named::id("F-2")];
    assert!(judge(&t, Kind::Finding, "accept F-3 please").is_ok());
}

#[test]
fn a_policy_of_one_space_is_refused_with_words_that_name_another() {
    let st = state(vec![
        turn(2, "accept billing's policy", "", "s1"),
        turn(3, "keep the default budget, I accept it", "", "s1"),
        turn(4, "accept the policy for billing.", "", "s1"),
    ]);
    let mut t = Thing::new(&st, "policy", "docs", None);
    t.read_as = vec![Named::space("docs")];
    t.others = vec![Named::space("billing"), Named::space("default")];
    t.waiting = vec!["docs".into()];
    for q in ["accept billing's policy", "accept the policy for billing."] {
        let e = refused(judge(&t, Kind::Policy, q));
        assert!(e.contains("billing"), "{e}");
    }
    // The default space's name counts only with the word space, so these words are taken.
    assert!(judge(&t, Kind::Policy, "keep the default budget, I accept it").is_ok());
}

#[test]
fn words_that_name_none_decide_only_when_every_waiting_thing_is_decided() {
    let st = state(vec![turn(2, "I accept it", "", "s1")]);
    let mut t = Thing::new(&st, "policy", "docs", None);
    t.waiting = vec!["docs".into(), "billing".into()];
    t.decides_all = false;
    let e = refused(judge(&t, Kind::Policy, "I accept it"));
    assert!(e.contains("docs") && e.contains("billing"), "{e}");
    // Policy changes in two spaces: words that name none are refused, whatever the command decides.
    t.decides_all = true;
    let e = refused(judge(&t, Kind::Policy, "I accept it"));
    assert!(e.contains("docs") && e.contains("billing"), "{e}");
    // One space waits: the words are taken when the command decides every thing that waits.
    let mut one = Thing::new(&st, "policy", "docs", None);
    one.waiting = vec!["docs".into()];
    one.decides_all = true;
    assert!(judge(&one, Kind::Policy, "I accept it").is_ok());
    // Proposed rules wait in two spaces.
    let mut rules = Thing::new(&st, "rules", "docs", None);
    rules.waiting = vec!["r1".into(), "r2".into()];
    rules.waiting_spaces = 2;
    rules.decides_all = true;
    assert!(judge(&rules, Kind::Rules, "I accept it").is_err());
    // Words that name the space are taken while two wait.
    let st = state(vec![turn(2, "accept the policy of space docs", "", "s1")]);
    let mut t = Thing::new(&st, "policy", "docs", None);
    t.waiting = vec!["docs".into(), "billing".into()];
    t.decides_all = false;
    t.read_as = vec![Named::space("docs")];
    assert!(judge(&t, Kind::Policy, "accept the policy of space docs").is_ok());
}

#[test]
fn a_session_tied_to_nothing_decides_nothing_of_a_space() {
    let mut m = turn(2, "accept the policy of space docs", "", "s1");
    m.space = String::new();
    let st = state(vec![m]);
    let mut t = Thing::new(&st, "policy", "docs", None);
    t.session = Some("s1".into());
    for k in [Kind::Policy, Kind::Rules, Kind::SpaceFiles] {
        let e = refused(judge(&t, k, "accept the policy of space docs"));
        assert!(e.contains("docs"), "{e}");
    }
    // It may still create.
    assert!(judge(&t, Kind::Create, "accept the policy of space docs").is_ok());
}

#[test]
fn a_change_of_a_spaces_files_takes_only_its_own_session_without_a_conductor_mark() {
    let mut c = turn(2, "accept the change", "", "s1");
    c.conductor = true;
    let st = state(vec![
        turn(2, "accept the change", "", "s2"),
        turn(3, "accept the change in an intent", "alpha", "s1"),
        c,
    ]);
    let mut t = Thing::new(&st, "edit", "docs", None);
    t.session = Some("s1".into());
    // Another session, an intent's log and the conductor mark are each refused.
    assert!(judge(&t, Kind::SpaceFiles, "accept the change").is_err());
    assert!(judge(&t, Kind::SpaceFiles, "accept the change in an intent").is_err());
    let st = state(vec![turn(2, "accept the change", "", "s1")]);
    let mut t = Thing::new(&st, "edit", "docs", None);
    t.session = Some("s1".into());
    assert!(judge(&t, Kind::SpaceFiles, "accept the change").is_ok());
}

#[test]
fn a_marked_message_for_a_space_holds_the_spaces_name() {
    let mut m = turn(2, "accept the policy", "", "s1");
    m.mark = true;
    let st = state(vec![m]);
    let t = Thing::new(&st, "policy", "docs", None);
    let e = refused(judge(&t, Kind::Policy, "accept the policy"));
    assert!(e.contains("docs"), "{e}");
    let mut m = turn(2, "accept the policy of space docs", "", "s1");
    m.mark = true;
    let st = state(vec![m]);
    let t = Thing::new(&st, "policy", "docs", None);
    assert!(judge(&t, Kind::Policy, "accept the policy of space docs").is_ok());
}

#[test]
fn the_human_absent_flag_is_a_decision_of_a_turn_in_its_intent() {
    let st = state(vec![turn(2, "I am away, go on", "alpha", "s1")]);
    let t = gate_thing(&st, "beta");
    for k in [Kind::AbsentSet, Kind::AbsentStay, Kind::AbsentRelease] {
        assert!(judge(&t, k, "I am away, go on").is_err());
    }
    let t = gate_thing(&st, "alpha");
    assert!(judge(&t, Kind::AbsentSet, "I am away, go on").is_ok());
}

#[test]
fn the_words_of_a_message_still_go_through_the_old_checks() {
    assert!(bf::decisions::judge_words("is it fine?", Decide::Approve, "is it fine?").is_err());
    assert!(bf::decisions::judge_words("ok", Decide::Approve, "no such words").is_err());
}

#[test]
fn the_audit_rows_of_an_intent_hold_its_decisions_only() {
    let events = vec![
        json!({"seq": 1, "kind": "human.turn", "text": "approve alpha", "intent": "alpha", "space": "default", "at": "2026-01-02T10:00:00Z"}),
        json!({"seq": 2, "kind": "human.turn", "text": "approve beta\nplease", "intent": "beta", "space": "default", "at": "2026-01-02T10:00:00Z"}),
        json!({"seq": 3, "kind": "gate.approve", "gate": "G-1", "turn": 1, "quote": "approve alpha", "at": "2026-01-03T10:00:00Z"}),
        json!({"seq": 4, "kind": "gate.approve", "gate": "G-1", "turn": 2, "quote": "approve beta", "at": "2026-01-04T10:00:00Z"}),
        json!({"seq": 5, "kind": "session.switched", "turn": 1, "from_intent": "alpha", "from_space": "default", "to_intent": "beta", "to_space": "default", "at": "2026-01-05T10:00:00Z"}),
    ];
    let a = rows(
        &events,
        &Scope::Intent {
            space: "default".into(),
            intent: "alpha".into(),
        },
    );
    assert_eq!(a.len(), 2);
    assert_eq!(a[0]["kind"], "session.switched");
    assert_eq!(a[1]["quote"], "approve alpha");
    assert_eq!(a[1]["message"], "approve alpha");
    assert_eq!(a[1]["day"], "2026-01-03");
    let b = rows(
        &events,
        &Scope::Intent {
            space: "default".into(),
            intent: "beta".into(),
        },
    );
    assert_eq!(b.len(), 2);
    assert_eq!(b[1]["message"], "approve beta\nplease");
    assert_eq!(b[1]["ids"], json!(["G-1"]));
}

#[test]
fn a_session_tied_to_nothing_archives_no_intent_and_unarchives_one_only_by_its_name() {
    // Written before the notice was given with an earlier message, and only mentions the intent while
    // it describes work: no answer to it.
    let mut w = turn(2, "the billing export is slow.", "", "s1");
    w.space = String::new();
    let st = state(vec![w]);
    let t = Thing::new(&st, "billing", "default", Some("billing"));
    let e = refused(judge(&t, Kind::Unarchive, "the billing export is slow."));
    assert!(
        e.contains("before the human was asked which intent to choose"),
        "{e}"
    );
    // Written before the notice, but a clause that only says to bring the intent back: taken at once.
    let mut m = turn(2, "bring back billing.", "", "s1");
    m.space = String::new();
    let st = state(vec![m.clone()]);
    let t = Thing::new(&st, "billing", "default", Some("billing"));
    assert!(judge(&t, Kind::Unarchive, "bring back billing.").is_ok());
    m.after_notice = true;
    let st = state(vec![m]);
    let mut t = Thing::new(&st, "billing", "default", Some("billing"));
    t.session = Some("s1".into());
    // Archiving an intent is refused for a session tied to nothing.
    let e = refused(judge(&t, Kind::Archive, "bring back billing."));
    assert!(e.contains("default"), "{e}");
    // Unarchiving by its name is taken.
    assert!(judge(&t, Kind::Unarchive, "bring back billing.").is_ok());
    // Words that hold the name only inside an identifier are refused with the name looked for.
    let mut m = turn(2, "bring back billing_v2 and billing.toml", "", "s1");
    m.space = String::new();
    let st = state(vec![m]);
    let mut t = Thing::new(&st, "billing", "default", Some("billing"));
    t.session = Some("s1".into());
    let e = refused(judge(
        &t,
        Kind::Unarchive,
        "bring back billing_v2 and billing.toml",
    ));
    assert!(e.contains("billing"), "{e}");
    // The space's name with the word space is needed when the name is in more than one space.
    let mut m = turn(2, "bring back billing.", "", "s1");
    m.space = String::new();
    m.after_notice = true;
    let st = state(vec![m]);
    let mut t = Thing::new(&st, "billing", "docs", Some("billing"));
    t.unarchive_ambiguous = true;
    let e = refused(judge(&t, Kind::Unarchive, "bring back billing."));
    assert!(e.contains("docs"), "{e}");
    let st = state(vec![turn(2, "bring back billing in space docs.", "", "s1")]);
    let mut t = Thing::new(&st, "billing", "docs", Some("billing"));
    t.unarchive_ambiguous = true;
    assert!(judge(&t, Kind::Unarchive, "bring back billing in space docs.").is_ok());
}

#[test]
fn the_audit_of_the_first_intent_of_an_old_project_says_no_message_created_it() {
    let fx = Fx::new();
    let a = fx.must(&["audit"]);
    assert!(a.stdout.contains("no message created it"), "{}", a.stdout);
    // The creation block is the oldest, and it shows no quote.
    assert!(
        a.stdout.trim_end().ends_with("no message created it"),
        "{}",
        a.stdout
    );
    let j = fx.must(&["audit", "--json"]).json();
    let row = j["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "intent.created")
        .unwrap_or_else(|| panic!("{j}"));
    assert_eq!(row["no_message"], true);
}

#[test]
fn the_audit_refuses_a_space_or_an_intent_that_does_not_exist() {
    let fx = Fx::new();
    let o = fx.bf(&["audit", "--space", "nosuchspace"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("nosuchspace"), "{}", o.all());
    let o = fx.bf(&["audit", "--space", "default", "--intent", "ghost"]);
    assert_ne!(o.code, 0);
}

