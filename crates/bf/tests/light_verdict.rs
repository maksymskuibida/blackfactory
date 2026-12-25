//! `bf verdict ask`, `bf verdict give` and `bf change file` of the one flow, called through the library:
//! an approved promise is edited, the judge's token is issued to the asker, the judge's answer is taken
//! only from a bound judge agent that is not the asker and only for the pairs that are still current, and
//! the deciding function turns the verdicts into a note or an open change.

use crate::common;
use bf::flow::decide::{decide, Note, Standing};
use bf::flowcmd::verdict;
use bf::flowcmd::word::{self, WordIn};
use bf::flowcmd::{change, gate, gather, openlist};
use bf::context::caller::{Caller, Lack};
use bf::refusal::Fail;
use bf::statecache::Cx;
use common::*;
use serde_json::json;
use std::fs;
use std::path::Path;

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n  more: on a phone\n- N-2 | promise | Nothing is shown in English.\n";
const EDITED: &str = "# Design\n\n- N-1 | promise | The page loads in one second.\n  more: on a phone\n- N-2 | promise | Nothing is shown in English.\n";
const EDITED_AGAIN: &str = "# Design\n\n- N-1 | promise | The page loads in two seconds.\n  more: on a phone\n- N-2 | promise | Nothing is shown in English.\n";

fn write_design(p: &bf::store::Project, text: &str) {
    let dir = p.records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

/// A project whose design gate the human approved, with the judge's role file installed.
fn approved(fx: &Fx) -> bf::store::Project {
    let p = fx.project();
    write_design(&p, DESIGN);
    gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    bf::run::page_set(&p, "gate-plan", "https://example.com/pages/plan").unwrap();
    let said = fx.human("Yes, I approve the plan.");
    assert_eq!(said.code, 0, "{}", said.stderr);
    let word = WordIn {
        quote: "I approve the plan".into(),
        gate: Some(("plan".into(), vec![])),
        ..WordIn::default()
    };
    word::record(&mut Cx::new(&p), &word).unwrap();
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md"),
        d.join("judge.md"),
    )
    .unwrap();
    p
}

fn append(p: &bf::store::Project, kind: &str, payload: serde_json::Value) {
    gather::append(&mut Cx::new(p), vec![(kind.to_string(), payload)]).unwrap();
}

fn standing(p: &bf::store::Project) -> (gather::Gathered, Standing) {
    let g = gather::gather(&mut Cx::new(p), None, gather::Want::default()).unwrap();
    let st = decide(&g.input());
    (g, st)
}

fn kinds(p: &bf::store::Project) -> Vec<String> {
    bf::events::load_log(p)
        .unwrap()
        .events
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or("").to_string())
        .collect()
}

/// The caller of a call as the guard names it.
fn by(agent: &str, agent_type: &str) -> verdict::Called {
    Ok(Caller {
        session: "main".into(),
        agent: agent.into(),
        agent_type: agent_type.into(),
    })
}

/// `bf verdict ask` from the main session.
fn ask(p: &bf::store::Project) -> verdict::AskDone {
    verdict::ask(&mut Cx::new(p), &by("", "")).unwrap()
}

/// `bf verdict give` from the judge agent `judge-1` of the main session.
fn give(p: &bf::store::Project, token: &str, items: &str) -> Result<verdict::Given, Fail> {
    verdict::give(&mut Cx::new(p), &by("judge-1", "judge"), token, items)
}

fn refused<T: std::fmt::Debug>(r: Result<T, Fail>) -> bf::refusal::Refusal {
    match r {
        Err(Fail::Refused(r)) => r,
        other => panic!("a refusal was expected, got {other:?}"),
    }
}

/// One line more than `before`: the refused try. No verdict was written.
fn only_a_refused_try(p: &bf::store::Project, before: usize) {
    let all = kinds(p);
    assert_eq!(all.len(), before + 1, "{all:?}");
    assert_eq!(all.last().unwrap(), "verdict.refused");
    assert!(!all.contains(&"verdict.given".to_string()), "{all:?}");
}

#[test]
fn the_ask_lists_both_texts_of_the_edit_and_records_who_asked() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let (_, st) = standing(&p);
    assert_eq!(st.needs_verdict, ["N-1"]);
    let a = ask(&p);
    assert_eq!(a.items.len(), 1);
    let item = &a.items[0];
    assert_eq!(item.id, "N-1");
    assert!(item.was.contains("in a second"), "{}", item.was);
    assert!(item.now.contains("in one second"), "{}", item.now);
    assert_ne!(item.from, item.to);
    assert!(!a.token.is_empty());
    let text = verdict::ask_text(&a);
    assert!(text.contains(&a.token) && text.contains("in one second"), "{text}");
    let log = bf::events::load_log(&p).unwrap();
    let asked = log.events.last().unwrap();
    assert_eq!(asked["kind"], "verdict.asked");
    assert_eq!(asked["asker"], "main/");
}

#[test]
fn an_ask_with_no_pass_of_the_guard_is_refused_and_issues_nothing() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let before = kinds(&p).len();
    let r = refused(verdict::ask(&mut Cx::new(&p), &Err(Lack::None)));
    assert!(r.because.contains("no pass"), "{}", r.because);
    assert_eq!(kinds(&p).len(), before);
}

#[test]
fn a_good_fix_ends_the_need_for_a_verdict_and_shows_as_a_note() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    let got = give(&p, &a.token, "- N-1 | fix | Only the wording of the time changed.").unwrap();
    assert_eq!(got.fixes, ["N-1"]);
    assert!(verdict::given_text(&got).contains("N-1"));
    let (g, st) = standing(&p);
    assert!(st.needs_verdict.is_empty());
    assert!(st.open_changes.is_empty());
    assert!(st
        .notes
        .iter()
        .any(|n| matches!(n, Note::Fix { id, .. } if id == "N-1")));
    let lists = openlist::lists(&g, &st);
    let note = lists.notes.iter().find(|e| e.kind == "fix").unwrap();
    assert!(note
        .parts
        .iter()
        .any(|(k, v)| k == "who" && v == "main/judge-1"));
    let log = bf::events::load_log(&p).unwrap();
    let v = log.events.last().unwrap();
    assert_eq!(v["kind"], "verdict.given");
    assert_eq!(v["by_judge"], true);
}

#[test]
fn a_good_change_is_an_open_change_and_its_filing_shows_how_to_take_it_back() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    give(&p, &a.token, "- N-1 | change | The time limit is not the same.").unwrap();
    let (_, st) = standing(&p);
    assert!(st.needs_verdict.is_empty());
    assert_eq!(
        st.open_changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["N-1"]
    );

    let f = change::file(&mut Cx::new(&p), "N-1", "Put the old limit back.", "One hour.").unwrap();
    assert!(change::filed_text(&f).contains("N-1"));
    let (g, st) = standing(&p);
    let lists = openlist::lists(&g, &st);
    let e = lists.open.iter().find(|e| e.id == "chg-N-1").unwrap();
    let part = |n: &str| {
        e.parts
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    assert_eq!(part("undo"), "Put the old limit back.");
    assert_eq!(part("cost"), "One hour.");
    assert!(part("why").contains("not the same"));

    // Only an open change can be filed, and a filing needs both sentences.
    let r = refused(change::file(&mut Cx::new(&p), "N-2", "x", "y"));
    assert!(r.refused.contains("N-2"));
    let r = refused(change::file(&mut Cx::new(&p), "N-1", "Put it back.", " "));
    assert!(r.because.contains("costs"), "{}", r.because);
}

#[test]
fn a_verdict_from_the_asker_is_refused_and_no_verdict_is_written() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    // The judge agent asks for itself.
    let a = verdict::ask(&mut Cx::new(&p), &by("judge-1", "judge")).unwrap();
    let before = kinds(&p).len();
    let r = refused(give(&p, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("identity that asked"), "{}", r.because);
    only_a_refused_try(&p, before);
    assert_eq!(standing(&p).1.needs_verdict, ["N-1"]);
}

#[test]
fn a_wrong_or_spent_token_is_refused() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    let before = kinds(&p).len();
    let r = refused(give(&p, "not-the-token", "- N-1 | fix | Wording."));
    assert!(r.because.contains("token"), "{}", r.because);
    assert_eq!(kinds(&p).len(), before);

    give(&p, &a.token, "- N-1 | fix | Wording.").unwrap();
    let after = kinds(&p).len();
    let r = refused(give(&p, &a.token, "- N-1 | change | Second thoughts."));
    assert!(r.because.contains("token"), "{}", r.because);
    assert_eq!(kinds(&p).len(), after);
}

#[test]
fn a_caller_that_is_not_a_bound_judge_is_refused() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    let before = kinds(&p).len();
    // No pass of the guard at all.
    let nobody = Err(Lack::None);
    let r = refused(verdict::give(&mut Cx::new(&p), &nobody, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("no pass"), "{}", r.because);
    only_a_refused_try(&p, before);
    // A pass of another agent type.
    let a = ask(&p);
    let before = kinds(&p).len();
    let builder = by("builder-1", "builder");
    let r = refused(verdict::give(&mut Cx::new(&p), &builder, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("bound judge"), "{}", r.because);
    only_a_refused_try(&p, before);
    // The judge's role file differs from the one the harness ships.
    let a = ask(&p);
    let before = kinds(&p).len();
    fs::write(fx.root.join(".claude/agents/judge.md"), "changed\n").unwrap();
    let r = refused(give(&p, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("differs"), "{}", r.because);
    only_a_refused_try(&p, before);
}

#[test]
fn a_verdict_for_a_stale_pair_is_refused_and_a_new_ask_is_needed() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    write_design(&p, EDITED_AGAIN);
    let before = kinds(&p).len();
    let r = refused(give(&p, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("N-1") && r.because.contains("after the ask"), "{}", r.because);
    only_a_refused_try(&p, before);

    let b = ask(&p);
    assert_ne!(a.token, b.token);
    // The new ask ends the token of the old one.
    let r = refused(give(&p, &a.token, "- N-1 | fix | Wording."));
    assert!(r.because.contains("token"), "{}", r.because);
    give(&p, &b.token, "- N-1 | change | Two seconds is a new limit.").unwrap();
    assert!(standing(&p).1.needs_verdict.is_empty());
}

#[test]
fn the_items_name_exactly_the_pairs_of_the_ask() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    let a = ask(&p);
    let mut a = a;
    for (items, word) in [
        ("- N-1 | fix | Wording.\n- N-2 | fix | Also.", "N-2"),
        ("- N-1 | fix |", "N-1"),
        ("- N-1 | perhaps | Unsure.", "perhaps"),
    ] {
        let before = kinds(&p).len();
        let r = refused(give(&p, &a.token, items));
        assert!(r.because.contains(word) || r.refused.contains(word), "{items}: {}", r.because);
        only_a_refused_try(&p, before);
        // The try used the token up.
        let r = refused(give(&p, &a.token, "- N-1 | fix | Wording."));
        assert!(r.because.contains("token"), "{}", r.because);
        a = ask(&p);
    }
    give(&p, &a.token, "- N-1 | fix | Wording.").unwrap();
}

#[test]
fn an_edit_taken_back_needs_no_verdict() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    assert_eq!(standing(&p).1.needs_verdict, ["N-1"]);
    write_design(&p, DESIGN);
    assert!(standing(&p).1.needs_verdict.is_empty());
    let r = refused(verdict::ask(&mut Cx::new(&p), &by("", "")));
    assert!(r.because.contains("no approved promise was edited"), "{}", r.because);
}

#[test]
fn in_strict_mode_an_edit_needs_no_verdict_and_is_a_change_at_once() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    append(&p, "mode.set", json!({"mode": "strict"}));
    write_design(&p, EDITED);
    let (_, st) = standing(&p);
    assert!(st.needs_verdict.is_empty());
    assert_eq!(
        st.open_changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["N-1"]
    );
    let before = kinds(&p).len();
    refused(verdict::ask(&mut Cx::new(&p), &by("", "")));
    assert_eq!(kinds(&p).len(), before);
}

/// What the guard answers for a shell call of the session `main`, from the agent given.
fn guard(fx: &Fx, agent: Option<(&str, &str)>, command: &str) -> String {
    let mut payload = json!({"tool_name": "Bash", "tool_input": {"command": command},
        "cwd": fx.root.to_string_lossy(), "session_id": "main"});
    if let Some((atype, id)) = agent {
        payload["agent_type"] = json!(atype);
        payload["agent_id"] = json!(id);
    }
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    o.stdout
}

/// The token of `bf verdict ask --json`, on the pass the guard filed.
fn asked(fx: &Fx) -> String {
    let answer = fx.must(&["verdict", "ask", "--json"]).json();
    answer["token"].as_str().unwrap().to_string()
}

fn gives(fx: &Fx, token: &str) -> Out {
    let args = ["verdict", "give", "--token", token, "--file", "-"];
    fx.bf_stdin(&fx.root, &args, "- N-1 | fix | Wording.")
}

/// Whether the guard left a pass for a command, `verdict ask` or `verdict give`.
fn has_pass(fx: &Fx, command: &str) -> bool {
    let files = fs::read_dir(fx.state_dir()).unwrap().flatten();
    let passes = files.filter(|e| e.file_name().to_string_lossy().starts_with("caller-pass-"));
    let mut texts = passes.filter_map(|e| fs::read_to_string(e.path()).ok());
    texts.any(|x| serde_json::from_str::<serde_json::Value>(&x).is_ok_and(|v| v["call"] == command))
}

#[test]
fn the_guard_writes_the_pass_of_the_asker_and_of_the_judge_and_the_whole_turn_goes_through() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);

    let out = guard(&fx, None, "bf verdict ask");
    assert!(!out.contains("\"deny\""), "{out}");
    assert!(has_pass(&fx, "verdict ask"));
    let token = asked(&fx);
    assert!(!has_pass(&fx, "verdict ask"), "the pass is used once");

    let cmd = format!("bf verdict give --token {token} --file -");
    // A caller that is not the judge gets no pass.
    guard(&fx, None, &cmd);
    guard(&fx, Some(("builder", "b-1")), &cmd);
    assert!(!has_pass(&fx, "verdict give"));
    let o = gives(&fx, &token);
    assert!(o.code == 2 && o.all().contains("no pass"), "{}", o.all());

    // That try used the token up, so the judge answers to a new ask, here with the text in the same call.
    guard(&fx, None, "bf verdict ask");
    let token = asked(&fx);
    let cmd = format!("bf verdict give --token {token} --file - <<'EOF'\n- N-1 | fix | Wording.\nEOF");
    let out = guard(&fx, Some(("judge", "judge-1")), &cmd);
    assert!(!out.contains("\"deny\""), "{out}");
    assert!(has_pass(&fx, "verdict give"));
    assert_eq!(gives(&fx, &token).code, 0);
    assert!(!has_pass(&fx, "verdict give"));
    assert!(standing(&p).1.needs_verdict.is_empty());
}

/// An ask that is refused uses its pass up, so the judge cannot ask under the name of the one before.
#[test]
fn a_pass_that_an_ask_left_names_nobody_else() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    // Nothing needs a verdict: the ask is refused, and its pass is gone.
    guard(&fx, None, "bf verdict ask");
    let o = fx.bf(&["verdict", "ask"]);
    assert!(o.code == 2 && !has_pass(&fx, "verdict ask"), "{}", o.all());
    write_design(&p, EDITED);
    // A call inside another program has no pass.
    guard(&fx, Some(("judge", "judge-1")), "sh -c 'bf verdict ask'");
    let o = fx.bf(&["verdict", "ask"]);
    assert!(o.code == 2 && o.all().contains("no pass"), "{}", o.all());
    // Two asks at one moment: neither is taken for the other.
    guard(&fx, None, "bf verdict ask");
    guard(&fx, Some(("judge", "judge-1")), "bf verdict ask");
    let o = fx.bf(&["verdict", "ask"]);
    assert!(o.code == 2 && o.all().contains("at about the same time"), "{}", o.all());
    assert_eq!(fx.bf(&["verdict", "ask"]).code, 2);
    assert!(kinds(&p).iter().all(|k| k != "verdict.asked"));
}

/// A verdict of the judge that stops at its file uses its pass up, so the asker cannot answer as the judge.
#[test]
fn a_pass_that_the_judge_left_serves_nobody_else() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    guard(&fx, None, "bf verdict ask");
    let token = asked(&fx);
    let missing = ["verdict", "give", "--token", &token, "--file", "missing.md"];
    guard(&fx, Some(("judge", "judge-1")), &format!("bf {}", missing.join(" ")));
    assert_ne!(fx.bf(&missing).code, 0);
    assert!(!has_pass(&fx, "verdict give"));
    let cmd = format!("bf verdict give --token {token} --file -");
    guard(&fx, None, &cmd);
    let o = gives(&fx, &token);
    assert!(o.code == 2 && o.all().contains("no pass"), "{}", o.all());
    // One whose call never ran: the asker's own longer line spoils the judge's pass.
    guard(&fx, None, "bf verdict ask");
    let token = asked(&fx);
    let cmd = format!("bf verdict give --token {token} --file -");
    guard(&fx, Some(("judge", "judge-1")), &cmd);
    assert!(has_pass(&fx, "verdict give"));
    guard(&fx, None, &format!("cd . && {cmd}"));
    let o = gives(&fx, &token);
    assert!(o.code == 2 && o.all().contains("at about the same time"), "{}", o.all());
    assert!(kinds(&p).iter().all(|k| k != "verdict.given"));
    assert_eq!(standing(&p).1.needs_verdict, ["N-1"]);
}

/// The asker's longer line, seen before the judge's own call: neither of them records a verdict.
#[test]
fn a_longer_line_of_the_asker_gives_no_verdict_as_the_judge() {
    for line in ["sleep 5; @", "cd . && @", "until @; do sleep 5; done", "sh -c '@'"] {
        let fx = Fx::light_intent();
        let p = approved(&fx);
        write_design(&p, EDITED);
        guard(&fx, None, "bf verdict ask");
        let token = asked(&fx);
        let cmd = format!("bf verdict give --token {token} --file -");
        guard(&fx, None, &line.replace('@', &cmd));
        guard(&fx, Some(("judge", "judge-1")), &cmd);
        let o = gives(&fx, &token);
        assert!(o.code == 2 && o.all().contains("at about the same time"), "{line}: {}", o.all());
        assert!(kinds(&p).iter().all(|k| k != "verdict.given"), "{line}");
    }
}

/// A line of the judge that asks again and again: its later round does not ask under the name of the main session.
#[test]
fn a_judges_line_that_asks_again_does_not_ask_as_the_main_session() {
    let judge = Some(("judge", "judge-1"));
    for line in ["until bf verdict ask; do sleep 5; done", "bf verdict ask; sleep 5; bf verdict ask"] {
        let fx = Fx::light_intent();
        let p = approved(&fx);
        guard(&fx, judge, line);
        let o = fx.bf(&["verdict", "ask"]);
        assert!(o.code == 2 && !o.all().contains("no pass"), "nothing needs a verdict: {}", o.all());
        write_design(&p, EDITED);
        guard(&fx, None, "bf verdict ask");
        let o = fx.bf(&["verdict", "ask"]);
        assert!(o.code == 2 && o.all().contains("at about the same time"), "{line}: {}", o.all());
        assert!(kinds(&p).iter().all(|k| k != "verdict.asked"), "{line}");
    }
}

/// The hook after the tool takes away what its call left.
#[test]
fn the_pass_of_a_call_that_is_over_is_swept() {
    let fx = Fx::light_intent();
    approved(&fx);
    let payload = |event: &str| {
        json!({"tool_name": "Bash", "tool_input": {"command": "bf verdict ask"}, "tool_use_id": "call-1",
            "cwd": fx.root.to_string_lossy(), "session_id": "main", "hook_event_name": event})
        .to_string()
    };
    fx.bf_stdin(&fx.root, &["guard"], &payload("PreToolUse"));
    assert!(has_pass(&fx, "verdict ask"));
    fx.bf_stdin(&fx.root, &["hook", "post-tool"], &payload("PostToolUse"));
    assert!(!has_pass(&fx, "verdict ask"));
}

#[test]
fn the_judge_the_harness_installs_gives_its_verdict_through_the_guard() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    let agents = fx.root.join(".claude/agents");
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents");
    for name in ["implementer.md", "judge.md"] {
        fs::copy(shipped.join(name), agents.join(name)).unwrap();
    }
    write_design(&p, EDITED);
    guard(&fx, None, "bf verdict ask");
    let token = asked(&fx);
    let cmd = format!("bf verdict give --token {token} --file -");
    let out = guard(&fx, Some(("judge", "judge-1")), &cmd);
    assert!(!out.contains("\"deny\""), "{out}");
    assert_eq!(gives(&fx, &token).code, 0);
    assert!(standing(&p).1.needs_verdict.is_empty());
}

/// Tie the session `main` to an intent `other` that lies beside the one in hand.
fn tied_elsewhere(fx: &Fx) {
    let other = fx.project().with_intent("default", "other").unwrap();
    fs::create_dir_all(other.records_dir()).unwrap();
    bf::context::record::append(&other, "scan.run", serde_json::json!({})).unwrap();
    bf::session::files::update(&other, "main", |f| {
        (f.space, f.intent) = (Some("default".into()), Some("other".into()));
        Ok(())
    })
    .unwrap();
    fx.project().write_guard().unwrap();
}

/// A call of an agent of that session, first to the guard and then as the command, with the session as it is tied.
fn from_elsewhere(fx: &Fx, agent: (&str, &str), args: &[&str], stdin: &str) -> Out {
    let call = serde_json::json!({"tool_name": "Bash", "session_id": "main", "cwd": fx.root,
        "agent_type": agent.0, "agent_id": agent.1, "tool_use_id": "t1",
        "tool_input": {"command": format!("bf {}", args.join(" "))}});
    let as_tied = ("BF_TEST_UNTIED", "1");
    let o = fx.bf_env(&fx.root, &["guard"], &call.to_string(), &[as_tied]);
    assert!(o.code == 0 && !o.stdout.contains("\"deny\""), "{}", o.all());
    fx.bf_env(&fx.root, args, stdin, &[as_tied, ("CLAUDE_CODE_SESSION_ID", "main")])
}

#[test]
fn a_judge_of_a_session_tied_to_another_intent_answers_as_the_ask_says() {
    let fx = Fx::light_intent();
    let p = approved(&fx);
    write_design(&p, EDITED);
    guard(&fx, None, "bf verdict ask");
    let token = asked(&fx);
    tied_elsewhere(&fx);
    let give = ["verdict", "give", "--token", &token, "--file", "-"];
    let o = from_elsewhere(&fx, ("judge", "judge-1"), &give, "- N-1 | fix | Wording.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(standing(&p).1.needs_verdict.is_empty());
}
