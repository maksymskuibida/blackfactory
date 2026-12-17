//! U-11, C-5: the one judge of the human's quoted words (D-52), the rule of how a name is held, the
//! switch of a session, the recording of a message and the audit view.

mod common;
use bf::decisions::audit::{rows, Scope};
use bf::decisions::{
    holds_name, holds_space, judge, names_space_loosely, switch_turn, Decide, Kind, Named, Thing,
};
use bf::events::{State, Turn};
use common::*;
use serde_json::json;

fn turn(seq: u64, text: &str, intent: &str, session: &str) -> Turn {
    Turn {
        seq,
        text: text.into(),
        at: String::new(),
        used: false,
        transcript: String::new(),
        session: session.into(),
        space: "default".into(),
        intent: intent.into(),
        count: seq,
        mark: false,
        notice: false,
        after_notice: false,
        no_id: false,
        conductor: false,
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
fn a_switch_takes_words_of_the_same_session_that_hold_the_name() {
    let st = state(vec![
        turn(2, "go to billing.", "alpha", "s1"),
        turn(3, "go to billing.toml", "alpha", "s1"),
        turn(4, "move now to billing", "alpha", "s2"),
        turn(5, "switch over to billing", "beta", "s1"),
        turn(6, "should I go to billing?", "alpha", "s1"),
    ]);
    let target = Named::id("billing");
    let ok = switch_turn(&st, "s1", "alpha", &target, "go to billing.").unwrap();
    assert_eq!(ok.seq, 2);
    assert_eq!(ok.intent, "alpha");
    let e = refused(switch_turn(
        &st,
        "s1",
        "alpha",
        &target,
        "go to billing.toml",
    ));
    assert!(e.contains("billing"), "{e}");
    // Words of another session, and words in the log of another intent, are refused.
    assert!(switch_turn(&st, "s1", "alpha", &target, "move now to billing").is_err());
    assert!(switch_turn(&st, "s2", "alpha", &target, "move now to billing").is_ok());
    assert!(switch_turn(&st, "s1", "alpha", &target, "switch over to billing").is_err());
    assert!(switch_turn(&st, "s1", "alpha", &target, "should I go to billing?").is_err());
    // A space's name needs the word space beside it.
    let sp = Named::space("billing");
    assert!(switch_turn(&st, "s1", "alpha", &sp, "go to billing.").is_err());
    let st = state(vec![turn(2, "move to space billing.", "", "s1")]);
    assert!(switch_turn(&st, "s1", "", &sp, "move to space billing.").is_ok());
    let mut used = turn(2, "move to space billing.", "", "s1");
    used.used = true;
    let st = state(vec![used]);
    assert!(switch_turn(&st, "s1", "", &sp, "move to space billing.").is_err());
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
fn the_hook_records_the_session_the_space_and_the_count() {
    let fx = Fx::new();
    let o = fx.human("hello there");
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    let log = std::fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    let ev: serde_json::Value = log
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .rfind(|e| e["kind"] == "human.turn")
        .unwrap();
    assert_eq!(ev["session"], "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab");
    assert_eq!(ev["space"], "default");
    // The count is that of the workspace log (U-9 gave it a file of its own, which a project of an
    // old kind has not yet), so it is what the workspace log holds now and not the intent's own log.
    let ws = bf::events::workspace_count(&fx.project()).unwrap();
    assert_eq!(ev["count"].as_u64().unwrap(), ws, "{ev}");
    // The hook ties nothing and writes no mark since amendment A-54 (D-51); the turn holds the notice's
    // two fields, false here because the session is tied to an intent.
    assert!(ev.get("mark").is_none(), "{ev}");
    assert_eq!(
        (ev["notice"].as_bool(), ev["after_notice"].as_bool()),
        (Some(false), Some(false))
    );
    assert_eq!(ev["conductor"], false);
}

#[test]
fn the_hook_stores_the_count_of_the_workspace_log_and_not_that_of_the_intents_log() {
    use bf::events::{self, Event, Scope, NEW_KINDS};
    let fx = Fx::new();
    let p = fx.project();
    // Two or more events of the workspace, so its count is above zero.
    for k in NEW_KINDS.iter().take(3) {
        events::append_to(&p, &Scope::Workspace, Event::new(k, json!({"n": 1}))).unwrap();
    }
    let ws = events::workspace_count(&p).unwrap();
    assert!(ws >= 3, "{ws}");
    let o = fx.human("hello there");
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    let log = events::load_log(&p).unwrap();
    let ev = log
        .events
        .iter()
        .rfind(|e| e["kind"] == "human.turn")
        .unwrap();
    let stored = ev["count"].as_u64().unwrap();
    assert!(stored > 0, "{ev}");
    assert_eq!(stored, ws, "{ev}");
    // It is the workspace log's count and not the intent log's length.
    assert_ne!(stored, log.events.len() as u64, "{ev}");
    assert_ne!(stored, log.events.len() as u64 - 1, "{ev}");
}

#[test]
fn the_audit_command_lists_a_decision_with_the_whole_message() {
    let fx = Fx::new();
    fx.must(&["gate", "open", "idea"]);
    fx.human("I approve the idea.\nIt is what I meant.");
    let o = fx.must(&["gate", "approve", "idea", "--quote", "I approve the idea."]);
    assert!(o.stdout.contains("I approve the idea."), "{}", o.stdout);
    let a = fx.must(&["audit"]);
    assert!(a.stdout.contains("I approve the idea."), "{}", a.stdout);
    assert!(a.stdout.contains("It is what I meant."), "{}", a.stdout);
    let j = fx.must(&["audit", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&j.stdout).unwrap();
    let row = v["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "gate.approve")
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(row["quote"], "I approve the idea.");
    assert_eq!(row["message"], "I approve the idea.\nIt is what I meant.");
}

#[test]
fn a_session_tied_to_nothing_archives_no_intent_and_unarchives_one_only_by_its_name() {
    // Written before the notice was given with an earlier message, and only mentions the intent while
    // it describes work: no answer to it (A-54).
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

/// Record a message of the human in the log of the project's intent, through the hook's command.
fn record(p: &bf::store::Project, text: &str) {
    let payload = json!({
        "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
        "cwd": p.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    let (ok, _) = bf::gates::human_turn(p, &payload).unwrap();
    assert!(ok, "the message was not recorded: {text}");
}

fn set_name_same_wait(w: &TwoIntents, on: bool) {
    let f = w.root.join("factory/policy.toml");
    let t = std::fs::read_to_string(&f).unwrap();
    let line = format!("name_same_wait = {on}\n");
    let t = if t.contains("[human]\n") {
        t.replacen("[human]\n", &format!("[human]\n{line}"), 1)
    } else {
        format!("{t}\n[human]\n{line}")
    };
    std::fs::write(&f, t).unwrap();
}

#[test]
fn the_gate_paths_run_the_judge_and_the_setting_asks_for_the_intents_name() {
    let w = TwoIntents::new();
    set_name_same_wait(&w, true);
    // The human accepts the changed policy, as the engine asks.
    let a0 = w.project("default", "alpha");
    record(&a0, "Yes, I accept the new policy.");
    bf::gates::accept_policy(&a0, "Yes, I accept the new policy.").unwrap();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    assert!(a.policy.human.name_same_wait);
    bf::gates::open(&a, "idea", None).unwrap();
    bf::gates::open(&b, "idea", None).unwrap();
    // The message is recorded for alpha: it decides nothing in beta.
    record(&a, "I approve it.");
    let e = bf::gates::approve(&b, "idea", false, "I approve it.").unwrap_err();
    // The refusal names the intent the message belongs to (R-8).
    assert!(e.to_string().contains("alpha"), "{e}");
    assert!(e.to_string().contains("default"), "{e}");
    assert_eq!(b.intent(), "beta");
    // The same step waits in both intents and the setting is on: alpha's own gate needs its name.
    let e = bf::gates::approve(&a, "idea", false, "I approve it.").unwrap_err();
    assert!(e.to_string().contains("alpha"), "{e}");
    record(&a, "I approve the idea of alpha.");
    let g = bf::gates::approve(&a, "idea", false, "I approve the idea of alpha.").unwrap();
    assert_eq!(g.status, "approved");
    // Beta's gate is still open, and the setting is read from the policy file.
    let st = bf::events::replay(&b).unwrap();
    assert!(st.gates.iter().any(|g| g.status == "open"));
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

#[test]
fn a_gate_whose_records_changed_since_it_was_listed_is_not_approved_on_old_words() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    std::fs::write(a.idea_path(), "# The idea\nA small tool.\n").unwrap();
    bf::gates::open(&a, "idea", None).unwrap();
    record(&a, "I approve the idea.");
    // What the human was shown changed after the listing: the approval is refused.
    std::fs::write(a.idea_path(), "# The idea\nA different tool.\n").unwrap();
    let e = bf::gates::approve(&a, "idea", false, "I approve the idea.").unwrap_err();
    assert!(e.to_string().contains("changed"), "{e}");
    // Put back, the same words decide it.
    std::fs::write(a.idea_path(), "# The idea\nA small tool.\n").unwrap();
    let g = bf::gates::approve(&a, "idea", false, "I approve the idea.").unwrap();
    assert_eq!(g.status, "approved");
}

#[test]
fn a_settle_of_one_finding_refuses_words_that_name_another() {
    let fx = Fx::tiny_run();
    fx.must(&["unit", "start", "U-1"]);
    for id in ["F-1", "F-2"] {
        let o = fx.put(
            "finding",
            &format!("id=\"{id}\"\nkind=\"finding\"\ntitle=\"t {id}\"\nunit=\"U-1\"\nseverity=\"high\"\n"),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    bf::events::append(
        &fx.project(),
        "unit.report",
        json!({"unit": "U-1", "result": "findings", "from": "review", "to": "parked",
               "findings": ["F-1", "F-2"], "round": 1, "content": "c", "head": "h", "covered": "all"}),
    )
    .unwrap();
    bf::events::append(
        &fx.project(),
        "unit.park",
        json!({"unit": "U-1", "reason": "more than 3 review rounds"}),
    )
    .unwrap();
    let words = "I accept F-2 as it is";
    fx.human(words);
    let o = fx.bf(&["unit", "accept", "U-1", "F-1", "--reason", "the human gave this reason for the accept", "--quote", words]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("F-2"), "{}", o.all());
    // Words that name the finding it settles are taken, and the audit shows what they were read as.
    let words = "I accept F-1 as it is";
    fx.human(words);
    fx.must(&["unit", "accept", "U-1", "F-1", "--reason", "the human gave this reason for the accept", "--quote", words]);
    let j = fx.must(&["audit", "--json"]).json();
    let row = j["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "unit.finding.accept")
        .unwrap_or_else(|| panic!("{j}"));
    assert_eq!(row["read_as"], json!(["F-1"]));
}

/// The hook's payload for a message of the human in a session, through the real hook command, with the
/// transcript line the harness writes after the hook ran.
fn say(fx: &Fx, session: &str, text: &str, untied: bool) -> Out {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let env: &[(&str, &str)] = if untied {
        &[("BF_TEST_UNTIED", "1")]
    } else {
        &[]
    };
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), env);
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    writeln!(f, "{line}").unwrap();
    o
}

#[test]
fn a_decision_runs_through_the_real_untied_path_notice_message_tie_then_decision() {
    // No fixture tie anywhere: the session starts tied to nothing, the hook gives the notice, the
    // answer is a later message, `bf intent use` ties on it, and only then a decision is taken.
    let fx = Fx::new();
    let sid = "sess-real-untied";
    let by = |args: &[&str]| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", sid)]);

    let o = say(&fx, sid, "Hello, I want to work on something.", true);
    assert!(o.stdout.contains("additionalContext"), "{}", o.all());
    // Tied to nothing: a command that needs an intent is refused and writes nothing to an intent.
    let before = bf::events::load_log(&fx.project()).unwrap().events.len();
    let o = by(&["gate", "open", "idea"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        bf::events::load_log(&fx.project()).unwrap().events.len(),
        before
    );
    // The human's answer to the notice, a later message that names the intent, ties the session.
    let words = "Please work on first.";
    say(&fx, sid, words, true);
    let o = by(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = bf::session::files::read(&fx.project(), sid)
        .unwrap()
        .unwrap();
    assert_eq!(f.intent.as_deref(), Some("first"));
    // Tied: the decision runs in that intent, on a message written after the tie.
    let o = by(&["gate", "open", "idea"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let approve = "I approve the idea.";
    say(&fx, sid, approve, true);
    let o = by(&["gate", "approve", "idea", "--quote", approve]);
    assert_eq!(o.code, 0, "{}", o.all());
    let a = by(&["audit", "--json"]).json();
    assert!(a.to_string().contains(approve), "{a}");
}
