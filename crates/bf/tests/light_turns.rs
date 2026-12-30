//! Which message of the human decides what, in the one flow: the message is of this intent, it was written
//! after the engine asked, it is used once, and its words are the ones quoted. The rules of the names, the
//! switch of a session, what the prompt hook stores of a message, and the audit view.

use crate::common;
use bf::decisions::audit::{rows, Scope};
use bf::decisions::{
    holds_name, holds_space, judge, judge_words, names_space_loosely, switch_turn, Decide, Kind,
    Named, Thing,
};
use bf::state::fold::State;
use bf::state::fold::Turn;
use bf::flow::decide::{decide, Act, Standing};
use bf::flowcmd::events::word_recorded;
use bf::flowcmd::gate;
use bf::flowcmd::gather::{gather, Want};
use bf::flowcmd::word::{record, WordDone, WordIn};
use bf::refusal::Fail;
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const DESIGN: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | Nothing is shown in English.\n";
const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const PAGE: &str = "https://example.com/pages/x";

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

fn refused<T: std::fmt::Debug>(r: Result<T, Fail>) -> String {
    match r {
        Err(e) => e.to_string(),
        Ok(t) => panic!("a refusal was expected, got {t:?}"),
    }
}

/// A gate of an intent, listed at position 1 of its log.
fn gate_thing<'a>(st: &'a State, intent: &str) -> Thing<'a> {
    let mut t = Thing::new(st, "plan", "default", Some(intent));
    t.listed_seq = 1;
    t
}

// ---- the rule of the names ----

#[test]
fn a_name_is_held_as_a_whole_word_and_never_inside_another_name() {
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
    for w in ["move to space billing.", "the billing space", "space `billing`"] {
        assert!(holds_space(w, "billing"), "{w}");
    }
    assert!(holds_space("the default space", "default"));
    assert!(!holds_space("use the default settings", "default"));
    assert!(!holds_space("move to billing", "billing"));
    assert!(!holds_space("space billing_v2", "billing"));
}

#[test]
fn another_space_is_named_looser_but_default_still_needs_the_word() {
    assert!(names_space_loosely("change billing's files", "billing"));
    assert!(names_space_loosely("accept the change for billing.", "billing"));
    assert!(!names_space_loosely("keep the default budget", "default"));
    assert!(names_space_loosely("the default space", "default"));
}

// ---- one message, one intent, one use ----

/// Two intents of the one flow, each with a design in its records and the gate `plan` opened and linked.
struct Two {
    fx: Fx,
}

impl Two {
    fn new() -> Two {
        let fx = Fx::light_intent();
        let words = "Please start new work, beta.";
        assert_eq!(fx.human(words).code, 0);
        fx.must(&["intent", "new", "beta", "--quote", words]);
        let w = Two { fx };
        for i in ["first", "beta"] {
            let p = w.p(i);
            fs::create_dir_all(p.records_dir()).unwrap();
            fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
            open_and_link(&p, "plan");
        }
        w
    }
    fn p(&self, intent: &str) -> Project {
        let mut p = Project::discover_in(&self.fx.root, "default", intent).unwrap();
        p.state_base = Some(self.fx.state_base.clone());
        p.reload_policy().unwrap();
        p
    }
}

fn open_and_link(p: &Project, name: &str) {
    gate::open(&mut Cx::new(p), name, "design", None).unwrap();
    bf::run::page_set(p, &format!("gate-{name}"), PAGE).unwrap();
}

/// Record a message of the human in the log of the project's intent, as the hook does.
fn say(p: &Project, text: &str) {
    let payload = json!({
        "session_id": SESSION,
        "cwd": p.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    let (ok, _) = bf::gates::human_turn(p, &payload).unwrap();
    assert!(ok, "the message was not recorded: {text}");
    typed_row(p.policy.human.transcript_root.as_ref(), SESSION, text);
}

fn approve(p: &Project, gate: &str, quote: &str) -> Result<WordDone, Fail> {
    record(
        &mut Cx::new(p),
        &WordIn {
            quote: quote.into(),
            gate: Some((gate.into(), vec![])),
            ..WordIn::default()
        },
    )
}

fn standing(p: &Project) -> Standing {
    let g = gather(&mut Cx::new(p), None, Want::default()).unwrap();
    decide(&g.input())
}

fn words_of(p: &Project) -> usize {
    let log = bf::events::load_log(p).unwrap();
    log.events
        .iter()
        .filter(|e| e["kind"] == "word.recorded")
        .count()
}

#[test]
fn a_message_of_one_intent_decides_nothing_in_another() {
    let w = Two::new();
    let (first, beta) = (w.p("first"), w.p("beta"));
    say(&first, "I approve the plan.");
    // The refusal names the intent the message belongs to, and nothing is written.
    let e = refused(approve(&beta, "plan", "I approve the plan"));
    assert!(e.contains("first"), "{e}");
    assert_eq!(words_of(&beta), 0);
    assert!(!standing(&beta).design_approved);
    approve(&first, "plan", "I approve the plan").unwrap();
    assert!(standing(&first).design_approved);
    assert!(!standing(&beta).design_approved);
    // The judge itself says the same of every kind that lies in an intent.
    let st = state(vec![turn(2, "approve alpha", "alpha", "s1")]);
    for k in [Kind::Gate, Kind::AbsentSet, Kind::AbsentRelease] {
        let e = refused(judge(&gate_thing(&st, "beta"), k, "approve alpha"));
        assert!(e.contains("alpha"), "{e}");
        assert_eq!(judge(&gate_thing(&st, "alpha"), k, "approve alpha").unwrap().seq, 2);
    }
}

#[test]
fn a_message_is_used_once_and_only_after_the_engine_asked() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    say(&p, "I approve whatever comes.");
    open_and_link(&p, "plan");
    open_and_link(&p, "second");
    // Written before the gate was shown.
    refused(approve(&p, "plan", "I approve whatever comes"));
    assert_eq!(words_of(&p), 0);
    say(&p, "I approve it.");
    approve(&p, "plan", "I approve it").unwrap();
    // The same message decides nothing more.
    refused(approve(&p, "second", "I approve it"));
    assert_eq!(words_of(&p), 1);
    let st = standing(&p);
    assert!(st.gates.iter().any(|g| g.name == "second" && !g.approved));
}

#[test]
fn an_older_message_with_no_intent_reads_as_the_first_intents() {
    let mut old = turn(2, "approve it", "", "");
    old.space = String::new();
    let st = state(vec![old]);
    assert!(judge(&gate_thing(&st, "first"), Kind::Gate, "approve it").is_ok());
}

#[test]
fn a_gate_that_was_opened_again_is_not_approved_on_the_words_for_the_older_page() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    let file = p.records_dir().join("design.md");
    fs::write(&file, DESIGN).unwrap();
    open_and_link(&p, "plan");
    say(&p, "I approve the plan.");
    fs::write(&file, DESIGN.replace("in a second", "in a minute")).unwrap();
    open_and_link(&p, "plan");
    refused(approve(&p, "plan", "I approve the plan"));
    assert!(!standing(&p).design_approved);
    say(&p, "Fine, I approve the new plan.");
    approve(&p, "plan", "I approve the new plan").unwrap();
    assert!(standing(&p).design_approved);
    // The judge itself: a thing whose content is not the one that was listed is listed again.
    let st = state(vec![turn(2, "approve it", "alpha", "s1")]);
    let mut t = gate_thing(&st, "alpha");
    t.listed_hash = Some("aaa".into());
    t.current_hash = Some("bbb".into());
    assert!(refused(judge(&t, Kind::Gate, "approve it")).contains("plan"));
    t.current_hash = Some("aaa".into());
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
}

#[test]
fn records_edited_after_the_page_was_shown_are_not_approved_by_the_words_for_the_page() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    let file = p.records_dir().join("design.md");
    fs::write(&file, DESIGN).unwrap();
    open_and_link(&p, "plan");
    say(&p, "I approve the plan.");
    let shown = gather(&mut Cx::new(&p), None, Want::default()).unwrap();
    fs::write(&file, DESIGN.replace("in a second", "in a minute")).unwrap();
    // The words cover what the page showed: the edit stands apart, as a difference with no verdict.
    approve(&p, "plan", "I approve the plan").unwrap();
    let st = standing(&p);
    let was = shown.promises.iter().find(|x| x.id == "N-1").unwrap();
    assert_eq!(st.approved.get("N-1"), Some(&was.fp));
    assert_eq!(st.needs_verdict, ["N-1"]);
    // Put back, nothing differs.
    fs::write(&file, DESIGN).unwrap();
    assert!(standing(&p).needs_verdict.is_empty());
}

#[test]
fn a_marked_message_names_the_intent_while_two_are_open() {
    let marked = |text: &str| {
        let mut m = turn(2, text, "alpha", "s1");
        m.mark = true;
        state(vec![m])
    };
    let st = marked("approve it");
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    let e = refused(judge(&t, Kind::Gate, "approve it"));
    assert!(e.contains("alpha"), "{e}");
    // With one intent open the mark binds nothing.
    t.intents_open = 1;
    assert!(judge(&t, Kind::Gate, "approve it").is_ok());
    // A message that holds the name decides.
    let st = marked("approve it for alpha");
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    assert!(judge(&t, Kind::Gate, "approve it for alpha").is_ok());
    // Creating is never held by the mark.
    let st = marked("new work please");
    let mut t = gate_thing(&st, "alpha");
    t.intents_open = 2;
    assert!(judge(&t, Kind::Create, "new work please").is_ok());
}

#[test]
fn the_setting_asks_for_the_intents_name_when_the_step_waits_twice() {
    let w = Two::new();
    // The same kind of gate waits in both intents, and the setting is off: the words decide.
    let (first, beta) = (w.p("first"), w.p("beta"));
    say(&first, "I approve it.");
    approve(&first, "plan", "I approve it").unwrap();
    open_and_link(&first, "second");
    // With the setting on, the words need the name of the intent.
    let file = w.fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&file).unwrap_or_default();
    let line = "name_same_wait = true\n";
    let text = if text.contains("[human]\n") {
        text.replacen("[human]\n", &format!("[human]\n{line}"), 1)
    } else {
        format!("{text}\n[human]\n{line}")
    };
    fs::write(&file, text).unwrap();
    // The command reads the file as it is.
    let by = |intent: &str, gate: &str, quote: &str| {
        w.fx.bf(&["gate", "approve", gate, "--quote", quote, "--space", "default", "--intent", intent])
    };
    say(&first, "I approve this one too.");
    let o = by("first", "second", "I approve this one too");
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("first"), "{}", o.stderr);
    assert_eq!(words_of(&first), 1);
    say(&first, "I approve the second one of first.");
    let o = by("first", "second", "I approve the second one of first");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(words_of(&first), 2);
    // Now it waits in one intent only, and the words alone decide again.
    say(&beta, "I approve it here.");
    let o = by("beta", "plan", "I approve it here");
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_message_that_names_another_thing_is_refused() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    let file = p.records_dir().join("design.md");
    fs::write(&file, DESIGN).unwrap();
    open_and_link(&p, "plan");
    say(&p, "I approve the plan.");
    approve(&p, "plan", "I approve the plan").unwrap();
    fx.must(&["judge", "mode", "strict"]);
    let edited = DESIGN
        .replace("in a second", "in a minute")
        .replace("in English", "in French");
    fs::write(&file, edited).unwrap();
    for what in ["One table.", "Two files."] {
        fx.must(&[
            "decision", "add", "--important", "--what", what, "--why", "Less code.", "--undo",
            "Split it.", "--redo-cost", "An hour.",
        ]);
    }
    fx.shows(&["next"]);
    let word = |quote: &str, args: &[&str]| fx.bf(&[&["word", "--quote", quote][..], args].concat());
    let not = |quote: &str, args: &[&str], other: &str| {
        let before = words_of(&p);
        let o = word(quote, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.stderr.contains(other), "{args:?}: {}", o.stderr);
        assert_eq!(words_of(&p), before);
    };
    // A change, an entry of the list to keep, one to redo: the words name the other one.
    say(&p, "N-2 is fine.");
    not("N-2 is fine", &["--change", "N-1"], "N-2");
    let o = word("N-2 is fine", &["--change", "N-2"]);
    assert_eq!(o.code, 0, "{}", o.all());
    say(&p, "Keep D-2 please.");
    not("Keep D-2 please", &["--keep", "D-1"], "D-2");
    not("Keep D-2 please", &["--redo", "D-1"], "D-2");
    let o = word("Keep D-2 please", &["--keep", "D-2"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let st = standing(&p);
    assert_eq!(st.open_changes.len(), 1);
    assert_eq!(st.open_changes[0].id, "N-1");
    assert_eq!(st.open_list.len(), 2, "{:?}", st.open_list);
    // A gate: the words name another one that waits.
    open_and_link(&p, "alpha");
    open_and_link(&p, "omega");
    say(&p, "Yes, omega is approved.");
    let e = refused(approve(&p, "alpha", "omega is approved"));
    assert!(e.contains("omega"), "{e}");
    approve(&p, "omega", "omega is approved").unwrap();
}

// ---- decisions of a space ----

#[test]
fn a_session_tied_to_nothing_decides_nothing_of_a_space() {
    let words = "accept the change in space docs";
    let mut m = turn(2, words, "", "s1");
    m.space = String::new();
    let st = state(vec![m]);
    let mut t = Thing::new(&st, "edit", "docs", None);
    t.session = Some("s1".into());
    let e = refused(judge(&t, Kind::SpaceFiles, words));
    assert!(e.contains("docs"), "{e}");
    // It may still create.
    assert!(judge(&t, Kind::Create, words).is_ok());
}

#[test]
fn a_change_of_a_spaces_files_takes_only_its_own_session_without_a_conductor_mark() {
    let mut c = turn(4, "accept the change as conductor", "", "s1");
    c.conductor = true;
    let st = state(vec![
        turn(2, "accept the change", "", "s2"),
        turn(3, "accept the change in an intent", "alpha", "s1"),
        c,
        turn(5, "accept my change", "", "s1"),
    ]);
    let mut t = Thing::new(&st, "edit", "docs", None);
    t.session = Some("s2".into());
    assert!(judge(&t, Kind::SpaceFiles, "accept my change").is_err());
    t.session = Some("s1".into());
    // The log of an intent and the conductor mark are each refused.
    for q in ["accept the change in an intent", "accept the change as conductor"] {
        assert!(judge(&t, Kind::SpaceFiles, q).is_err(), "{q}");
    }
    assert!(judge(&t, Kind::SpaceFiles, "accept my change").is_ok());
}

#[test]
fn a_marked_message_for_a_space_holds_the_spaces_name() {
    let marked = |text: &str| {
        let mut m = turn(2, text, "", "s1");
        m.mark = true;
        state(vec![m])
    };
    let try_it = |st: &State, quote: &str| {
        let mut t = Thing::new(st, "edit", "docs", None);
        t.session = Some("s1".into());
        judge(&t, Kind::SpaceFiles, quote)
    };
    let e = refused(try_it(&marked("accept the change"), "accept the change"));
    assert!(e.contains("docs"), "{e}");
    let words = "accept the change of space docs";
    assert!(try_it(&marked(words), words).is_ok());
}

#[test]
fn a_session_tied_to_nothing_archives_no_intent_and_unarchives_one_only_by_its_name() {
    let said = |text: &str, after_notice: bool| {
        let mut w = turn(2, text, "", "s1");
        w.space = String::new();
        w.after_notice = after_notice;
        state(vec![w])
    };
    let thing = |st| {
        let mut t = Thing::new(st, "billing", "default", Some("billing"));
        t.session = Some("s1".into());
        t
    };
    // Written before the notice was given, and it only mentions the intent: no answer to the notice.
    let words = "the billing export is slow.";
    let st = said(words, false);
    let e = refused(judge(&thing(&st), Kind::Unarchive, words));
    assert!(
        e.contains("before the human was asked which intent to choose"),
        "{e}"
    );
    // Written before it, but it only says to bring the intent back: taken at once.
    let back = "bring back billing.";
    let st = said(back, false);
    assert!(judge(&thing(&st), Kind::Unarchive, back).is_ok());
    // Archiving is refused for a session tied to nothing, unarchiving by the name is taken.
    let st = said(back, true);
    let e = refused(judge(&thing(&st), Kind::Archive, back));
    assert!(e.contains("default"), "{e}");
    assert!(judge(&thing(&st), Kind::Unarchive, back).is_ok());
    // The name inside another name is not the name.
    let inside = "bring back billing_v2 and billing.toml";
    let st = said(inside, false);
    let e = refused(judge(&thing(&st), Kind::Unarchive, inside));
    assert!(e.contains("billing"), "{e}");
    // The space's name too when the name lies in more than one space.
    let two = |st: &State, quote: &str| {
        let mut t = Thing::new(st, "billing", "docs", Some("billing"));
        t.unarchive_ambiguous = true;
        judge(&t, Kind::Unarchive, quote)
    };
    let e = refused(two(&said(back, true), back));
    assert!(e.contains("docs"), "{e}");
    let words = "bring back billing in space docs.";
    let st = state(vec![turn(2, words, "", "s1")]);
    assert!(two(&st, words).is_ok());
}

// ---- the absent flag, the switch, the words ----

#[test]
fn the_absent_flag_is_a_decision_of_a_turn_in_its_intent() {
    let w = Two::new();
    let (first, beta) = (w.p("first"), w.p("beta"));
    say(&first, "I am leaving now, go on.");
    let away = |p: &Project| {
        record(
            &mut Cx::new(p),
            &WordIn {
                quote: "I am leaving now".into(),
                absent: Some(true),
                ..WordIn::default()
            },
        )
    };
    refused(away(&beta));
    assert!(!standing(&beta).absent);
    away(&first).unwrap();
    assert!(standing(&first).absent);
    assert!(!standing(&beta).absent);
    let st = state(vec![turn(2, "I am away, go on", "alpha", "s1")]);
    for k in [Kind::AbsentSet, Kind::AbsentStay, Kind::AbsentRelease] {
        assert!(judge(&gate_thing(&st, "beta"), k, "I am away, go on").is_err());
        assert!(judge(&gate_thing(&st, "alpha"), k, "I am away, go on").is_ok());
    }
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
    let from_alpha = |session: &str, quote: &str| switch_turn(&st, session, "alpha", &target, quote);
    let ok = from_alpha("s1", "go to billing.").unwrap();
    assert_eq!((ok.seq, ok.intent.as_str()), (2, "alpha"));
    let e = refused(from_alpha("s1", "go to billing.toml"));
    assert!(e.contains("billing"), "{e}");
    // Words of another session, words in the log of another intent, and a question.
    assert!(from_alpha("s1", "move now to billing").is_err());
    assert!(from_alpha("s2", "move now to billing").is_ok());
    assert!(from_alpha("s1", "switch over to billing").is_err());
    assert!(from_alpha("s1", "should I go to billing?").is_err());
    // A space's name needs the word space beside it, and a used message moves nothing.
    let space = Named::space("billing");
    assert!(switch_turn(&st, "s1", "alpha", &space, "go to billing.").is_err());
    let words = "move to space billing.";
    let mut one = turn(2, words, "", "s1");
    assert!(switch_turn(&state(vec![one.clone()]), "s1", "", &space, words).is_ok());
    one.used = true;
    assert!(switch_turn(&state(vec![one]), "s1", "", &space, words).is_err());
}

#[test]
fn the_words_of_a_message_go_through_the_one_check() {
    assert!(judge_words("is it fine?", Decide::Approve, "is it fine?").is_err());
    assert!(judge_words("ok", Decide::Approve, "no such words").is_err());
    assert!(judge_words("ok", Decide::Approve, "").is_err());
    assert!(judge_words("ok, go on", Decide::Approve, "go on").is_ok());
}

// ---- what the hook stores ----

fn last_turn(p: &Project) -> Value {
    let log = bf::events::load_log(p).unwrap();
    let ev = log.events.iter().rfind(|e| e["kind"] == "human.turn");
    ev.unwrap().clone()
}

#[test]
fn the_hook_records_the_session_the_space_and_the_count() {
    let fx = Fx::light_intent();
    let o = fx.human("hello there");
    assert_eq!(o.code, 0, "{}", o.all());
    let ev = last_turn(&fx.project());
    assert_eq!(ev["text"], "hello there");
    assert_eq!(ev["session"], SESSION);
    assert_eq!(ev["space"], "default");
    let ws = bf::state::workspace::workspace_count(&fx.project()).unwrap();
    assert_eq!(ev["count"].as_u64(), Some(ws), "{ev}");
    // No mark, and the notice's two fields are false, since the session is tied to an intent.
    assert!(ev.get("mark").is_none(), "{ev}");
    assert_eq!(
        (ev["notice"].as_bool(), ev["after_notice"].as_bool()),
        (Some(false), Some(false))
    );
    assert_eq!(ev["conductor"], false);
}

#[test]
fn the_hook_stores_the_count_of_the_workspace_log_and_not_that_of_the_intents_log() {
    use bf::events::{self, Event, Scope as Place, NEW_KINDS};
    let fx = Fx::light_intent();
    let p = fx.project();
    for k in NEW_KINDS.iter().take(3) {
        bf::context::record::append_to(&p, &Place::Workspace, Event::new(k, json!({"n": 1}))).unwrap();
    }
    for text in ["one", "two", "three", "four", "five"] {
        fx.human(text);
    }
    let ws = bf::state::workspace::workspace_count(&p).unwrap();
    assert!(ws >= 3, "{ws}");
    let ev = last_turn(&p);
    let stored = ev["count"].as_u64().unwrap();
    assert_eq!(stored, ws, "{ev}");
    let len = events::load_log(&p).unwrap().events.len() as u64;
    assert!(stored != len && stored != len - 1, "{ev}");
}

// ---- the audit view ----

#[test]
fn the_audit_rows_of_an_intent_hold_its_decisions_only() {
    let approve = |seq: u64, turn: u64, quote: &str| {
        let act = Act::ApproveGate {
            gate: "plan".into(),
            except: vec![],
        };
        let mut line = word_recorded(turn, quote, 0, &[act]);
        line["seq"] = json!(seq);
        line["kind"] = json!("word.recorded");
        line["at"] = json!(format!("2026-01-0{seq}T10:00:00Z"));
        line
    };
    let events = vec![
        json!({"seq": 1, "kind": "human.turn", "text": "approve alpha", "intent": "alpha", "space": "default", "at": "2026-01-02T10:00:00Z"}),
        json!({"seq": 2, "kind": "human.turn", "text": "approve beta\nplease", "intent": "beta", "space": "default", "at": "2026-01-02T10:00:00Z"}),
        approve(3, 1, "approve alpha"),
        approve(4, 2, "approve beta"),
        json!({"seq": 5, "kind": "session.switched", "turn": 1, "from_intent": "alpha", "from_space": "default", "to_intent": "beta", "to_space": "default", "at": "2026-01-05T10:00:00Z"}),
    ];
    let of = |intent: &str| {
        let scope = Scope::Intent {
            space: "default".into(),
            intent: intent.into(),
        };
        rows(&events, &scope)
    };
    let a = of("alpha");
    assert_eq!(a.len(), 2);
    assert_eq!(a[0]["kind"], "session.switched");
    assert_eq!(a[1]["quote"], "approve alpha");
    assert_eq!(a[1]["message"], "approve alpha");
    assert_eq!(a[1]["day"], "2026-01-03");
    let b = of("beta");
    assert_eq!(b.len(), 2);
    assert_eq!(b[1]["message"], "approve beta\nplease");
    assert_eq!(b[1]["ids"], json!(["plan"]));
}

fn design_shown(fx: &Fx) {
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", PAGE]);
}

#[test]
fn the_audit_command_lists_a_word_with_the_whole_message() {
    let fx = Fx::light_intent();
    design_shown(&fx);
    fx.human("I approve the plan.\nIt is what I meant.");
    let o = fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    assert!(o.stdout.contains("I approve the plan."), "{}", o.stdout);
    let text = fx.must(&["audit"]).stdout;
    assert!(text.contains("I approve the plan."), "{text}");
    assert!(text.contains("It is what I meant."), "{text}");
    let v = fx.must(&["audit", "--json"]).json();
    let row = v["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "word.recorded")
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(row["quote"], "I approve the plan.");
    assert_eq!(row["message"], "I approve the plan.\nIt is what I meant.");
    assert_eq!(row["ids"], json!(["plan"]));
}

#[test]
fn the_audit_of_an_intent_no_message_created_says_so() {
    let fx = Fx::light_intent();
    let text = fx.must(&["audit"]).stdout;
    assert!(text.trim_end().ends_with("no message created it"), "{text}");
    let v = fx.must(&["audit", "--json"]).json();
    let row = v["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "intent.created")
        .unwrap_or_else(|| panic!("{v}"));
    assert_eq!(row["no_message"], true);
}

#[test]
fn the_audit_refuses_a_space_or_an_intent_that_does_not_exist() {
    let fx = Fx::light_intent();
    let o = fx.bf(&["audit", "--space", "nosuchspace"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("nosuchspace"), "{}", o.all());
    let o = fx.bf(&["audit", "--space", "default", "--intent", "ghost"]);
    assert_ne!(o.code, 0);
    assert!(o.all().contains("ghost"), "{}", o.all());
}

// ---- the whole way of a session that starts tied to nothing ----

/// A message of the human through the real hook command, with the transcript line written after it.
fn say_in(fx: &Fx, session: &str, text: &str) -> Out {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let untied = [("BF_TEST_UNTIED", "1")];
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload.to_string(), &untied);
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    writeln!(f, "{line}").unwrap();
    o
}

#[test]
fn a_decision_runs_through_the_real_path_notice_message_tie_then_word() {
    let fx = Fx::light_intent();
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    let sid = "sess-real-untied";
    let by = |args: &[&str]| fx.bf_env(&fx.root, args, "", &[("BF_SESSION", sid)]);
    let count = || bf::events::load_log(&fx.project()).unwrap().events.len();

    let o = say_in(&fx, sid, "Hello, I want to work on something.");
    assert!(o.stdout.contains("additionalContext"), "{}", o.all());
    // Tied to nothing: a command that needs an intent is refused and writes nothing to an intent.
    let before = count();
    let o = by(&["gate", "open", "plan", "--kind", "design"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(count(), before);
    // The answer to the notice, a later message that names the intent, ties the session.
    let words = "Please work on first.";
    say_in(&fx, sid, words);
    let o = by(&["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let file = bf::session::files::read(&p, sid).unwrap().unwrap();
    assert_eq!(file.intent.as_deref(), Some("first"));
    // Tied: the word is taken in that intent, from a message written after the tie.
    for args in [
        &["gate", "open", "plan", "--kind", "design"][..],
        &["page", "set", "gate-plan", PAGE][..],
    ] {
        let o = by(args);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let approve = "I approve the plan.";
    say_in(&fx, sid, approve);
    let o = by(&["gate", "approve", "plan", "--quote", approve]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(standing(&p).design_approved);
    let a = by(&["audit", "--json"]).json();
    assert!(a.to_string().contains(approve), "{a}");
}
