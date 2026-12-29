//! The engine ties no session on its own; the hook records the
//! message of a session with no intent in the workspace log and gives the notice that asks the agent
//! to ask the human which intent to choose; every turn holds whether the notice came first and no mark;
//! a payload with no session id is a message with no session id.
//!
//! Every test goes through the real hook command (`bf human-turn`) and the real commands, never through
//! a turn built by hand. A session file is written by a test only where the human's words would have
//! left it (a tie), and the guard table is not involved.

use crate::common;
use bf::events;
use bf::session::files::{self, SessionFile};
use bf::session::notice;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const A: &str = "sess-a";
const B: &str = "sess-b";

/// The hook's payload for a message of the human, with a session id or none, and the transcript the
/// harness writes after the hook ran.
fn hook_in(
    root: &std::path::Path,
    fx: &Fx,
    session: Option<&str>,
    text: &str,
    extra: &[(&str, &str)],
) -> Out {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let mut payload = json!({
        "transcript_path": tr.to_string_lossy(),
        "cwd": root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    if let Some(s) = session {
        payload["session_id"] = json!(s);
    }
    let o = fx.bf_env(root, &["human-turn"], &payload.to_string(), extra);
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
    o
}

fn hook(fx: &Fx, session: Option<&str>, text: &str) -> Out {
    hook_in(
        &fx.root.clone(),
        fx,
        session,
        text,
        &[("BF_TEST_UNTIED", "1")],
    )
}

/// A command of a session, by its variable: the fixture's account home holds no harness file.
fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

/// The notice the hook printed: the harness's JSON form with `additionalContext`.
fn notice_of(o: &Out) -> Option<String> {
    let v: Value = serde_json::from_str(o.stdout.trim()).ok()?;
    assert_eq!(
        v["hookSpecificOutput"]["hookEventName"], "UserPromptSubmit",
        "{}",
        o.stdout
    );
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .map(str::to_string)
}

fn turns(log: &events::Log) -> Vec<Value> {
    log.events
        .iter()
        .filter(|e| e["kind"] == "human.turn")
        .cloned()
        .collect()
}

fn ws_turns(fx: &Fx) -> Vec<Value> {
    turns(&events::load_workspace_log(&fx.project()).unwrap())
}

fn intent_turns(fx: &Fx) -> Vec<Value> {
    turns(&events::load_log(&fx.project()).unwrap())
}

fn session_file(fx: &Fx, id: &str) -> Option<SessionFile> {
    files::read(&fx.project(), id).unwrap()
}

/// The human's words that start a new intent, as the hook records them for the session, and the creation.
fn create(fx: &Fx, session: &str, name: &str) -> Out {
    let words = format!("Please start new work, {name}.");
    let h = hook(fx, Some(session), &words);
    assert_eq!(h.code, 0, "{}", h.all());
    let o = bfs(fx, session, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

fn names_listed(text: &str) -> Vec<String> {
    let key = bf::strings::raw("cli.hook.no_intent_notice.item").unwrap();
    let head = key.split('{').next().unwrap();
    text.lines()
        .filter(|l| l.starts_with(head))
        .map(|l| {
            l.trim_start_matches(head)
                .split(' ')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn a_new_session_is_tied_to_nothing_with_one_or_several_open_intents_and_with_a_current_one() {
    let fx = Fx::new().light();
    // One open intent, which is also the workspace's current one in this build: the hook ties nothing.
    let o = hook(&fx, Some(A), "Hello, I want to work on something.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        session_file(&fx, A).is_none(),
        "the hook writes no file and ties nothing"
    );
    assert!(notice_of(&o).is_some(), "{}", o.stdout);
    // The commands of the session settle its file, with no space and no intent, and tie nothing.
    for args in [&["status", "--json"][..], &["next", "--json"][..]] {
        let o = bfs(&fx, A, args);
        assert_ne!(o.code, 1, "{}", o.all());
        let f = session_file(&fx, A).expect("a command writes the file");
        assert_eq!((f.space, f.intent), (None, None), "{}", o.all());
    }
    let st = bfs(&fx, A, &["status", "--json"]).json();
    assert!(st["space"].is_null() && st["intent"].is_null(), "{st}");
    // A command with no session id acts on the workspace's current intent, which serves it alone.
    let none = fx.must(&["status", "--json"]).json();
    assert_eq!(none["intent"], "first", "{none}");
    assert!(
        intent_turns(&fx).iter().all(|t| t["session"] != A),
        "no message of the session lies in the intent's log"
    );
    let log = events::load_log(&fx.project()).unwrap();
    assert!(
        log.events
            .iter()
            .all(|e| e["kind"] != "session.switched" || e["session"] != A),
        "no tie of this session, so no switch event for it"
    );

    // Several open intents, one of them made current by its creation in another session.
    create(&fx, B, "billing");
    let o = hook(&fx, Some("sess-c"), "Hello from another session.");
    assert!(session_file(&fx, "sess-c").is_none());
    let text = notice_of(&o).expect("the notice");
    assert_eq!(names_listed(&text), vec!["billing", "first"], "{text}");
    for s in ["sess-c", A] {
        let st = bfs(&fx, s, &["status", "--json"]).json();
        assert!(st["intent"].is_null() && st["space"].is_null(), "{s}: {st}");
        let f = session_file(&fx, s).unwrap();
        assert_eq!((f.space, f.intent), (None, None), "{s}");
    }
    // The creating session is tied to its new intent by the creation's own words.
    assert_eq!(
        session_file(&fx, B).unwrap().intent.as_deref(),
        Some("billing")
    );
}

#[test]
fn a_session_tied_to_nothing_stays_so_when_another_session_creates_an_intent() {
    let fx = Fx::new().light();
    hook(&fx, Some(A), "First message of a session.");
    bfs(&fx, A, &["status", "--json"]);
    let before = session_file(&fx, A).unwrap();
    assert_eq!((before.space.clone(), before.intent.clone()), (None, None));
    create(&fx, B, "billing");
    // Its next command that needs an intent is not given the new intent, and it is still tied to nothing.
    let st = bfs(&fx, A, &["status", "--json"]).json();
    assert!(st["intent"].is_null(), "{st}");
    assert_eq!(session_file(&fx, A).unwrap(), before);
    // Its next message comes with the notice, which now names that intent among the open ones.
    let o = hook(&fx, Some(A), "And a second message.");
    let text = notice_of(&o).expect("the notice");
    assert!(
        names_listed(&text).contains(&"billing".to_string()),
        "{text}"
    );
    assert_eq!(session_file(&fx, A).unwrap(), before);
}

#[test]
fn the_message_of_a_session_with_no_intent_lies_in_the_workspace_log_with_the_notice() {
    let fx = Fx::new().light();
    let before_intent = intent_turns(&fx).len();
    let o = hook(&fx, Some(A), "I would like to do some work.");
    assert_eq!(o.code, 0, "{}", o.all());
    let ws = ws_turns(&fx);
    assert_eq!(ws.len(), 1, "{ws:?}");
    let t = &ws[0];
    assert_eq!(t["session"], A);
    assert_eq!(
        (t["intent"].as_str(), t["space"].as_str()),
        (Some(""), Some(""))
    );
    assert_eq!(t["text"], "I would like to do some work.");
    assert_eq!(
        intent_turns(&fx).len(),
        before_intent,
        "the intent's log holds nothing of it"
    );
    // The hook prints the harness's JSON form, and the notice is the line of the key and the open intents.
    let text = notice_of(&o).expect("the notice");
    assert!(
        text.starts_with(&bf::strings::t("cli.hook.no_intent_notice", &[])),
        "{text}"
    );
    assert!(text.contains("bf intent use"), "{text}");
    assert!(text.contains("bf intent new"), "{text}");
    assert_eq!(names_listed(&text), vec!["first"], "{text}");
    assert!(
        !text.contains(&bf::strings::t(
            "cli.hook.no_intent_notice.space",
            &[("space", "default")]
        )),
        "a session tied to nothing has no space line"
    );
    // The hook wrote no tie.
    assert!(session_file(&fx, A).is_none());

    // A session tied to a space and no intent: the workspace log with its space, and the space's line.
    files::write(
        &fx.project(),
        B,
        &SessionFile {
            space: Some("default".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let o = hook(&fx, Some(B), "Let us change the space's files.");
    let ws = ws_turns(&fx);
    let t = ws.last().unwrap();
    assert_eq!(
        (
            t["session"].as_str(),
            t["space"].as_str(),
            t["intent"].as_str()
        ),
        (Some(B), Some("default"), Some(""))
    );
    let text = notice_of(&o).expect("the notice");
    assert!(
        text.contains(&bf::strings::t(
            "cli.hook.no_intent_notice.space",
            &[("space", "default")]
        )),
        "{text}"
    );
    assert_eq!(
        session_file(&fx, B).unwrap().space.as_deref(),
        Some("default"),
        "the hook leaves the tie as it was"
    );
}

#[test]
fn the_notice_lists_at_most_twenty_open_intents_and_the_number_of_the_others() {
    let fx = Fx::new().light();
    // `first` and 22 more: 23 open in all.
    for i in 1..=22 {
        create(&fx, B, &format!("work{i:02}"));
    }
    let o = hook(&fx, Some(A), "A new session asks.");
    let text = notice_of(&o).expect("the notice");
    let listed = names_listed(&text);
    assert_eq!(listed.len(), notice::MAX_LISTED, "{text}");
    assert_eq!(listed[0], "first");
    let others = bf::strings::t("cli.hook.no_intent_notice.others", &[("count", "3")]);
    assert!(text.lines().any(|l| l == others), "{text}");
    // With exactly twenty open there is no line for the others.
    let fx = Fx::new().light();
    for i in 1..=19 {
        create(&fx, B, &format!("work{i:02}"));
    }
    let text = notice_of(&hook(&fx, Some(A), "A new session asks.")).unwrap();
    assert_eq!(names_listed(&text).len(), 20, "{text}");
    assert!(!text.contains(&bf::strings::t(
        "cli.hook.no_intent_notice.others",
        &[("count", "0")]
    )));
    assert!(!text.contains("more open intents"), "{text}");
}

#[test]
fn the_notice_with_no_open_intent_and_for_a_session_in_a_space_uses_its_own_keys() {
    let fx = Fx::new().light();
    // Archive the only intent: no intent is open.
    let words = "Archive first, it is finished.";
    files::write(
        &fx.project(),
        B,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    hook(&fx, Some(B), words);
    let a = bfs(&fx, B, &["intent", "archive", "first", "--quote", words]);
    assert_eq!(a.code, 0, "{}", a.all());
    let o = hook(&fx, Some(A), "A session after the archiving.");
    let text = notice_of(&o).expect("the notice");
    let none_open = bf::strings::t("cli.hook.no_intent_notice.none_open", &[]);
    assert!(text.lines().any(|l| l == none_open), "{text}");
    assert!(names_listed(&text).is_empty(), "{text}");
    let main = bf::strings::t("cli.hook.no_intent_notice", &[]);
    assert!(text.starts_with(&main), "{text}");
    assert!(!text.contains(&bf::strings::t(
        "cli.hook.no_intent_notice.space",
        &[("space", "default")]
    )));
    // The same session tied to a space and no intent: its own line names the space, then the list.
    files::write(
        &fx.project(),
        "sess-s",
        &SessionFile {
            space: Some("default".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let text = notice_of(&hook(&fx, Some("sess-s"), "Edit the space.")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], main);
    assert_eq!(
        lines[1],
        bf::strings::t("cli.hook.no_intent_notice.space", &[("space", "default")])
    );
    assert_eq!(lines[2], none_open);
    assert_eq!(lines.len(), 3, "{text}");
}

/// Small work needs no intent, so the notice sends nobody to the human with a question about one.
#[test]
fn the_notice_asks_nothing_about_intents_for_a_question_or_a_small_fix() {
    let main = bf::strings::t("cli.hook.no_intent_notice", &[]);
    let small = main.find("A question or a small fix that changes no promise needs none").expect(&main);
    let ties = main.find("also without its name, tie the session on it").expect(&main);
    let asks = main.find("When you cannot tell, ask in a question box").expect(&main);
    assert!(small < ties && ties < asks, "{main}");
    assert!(main.contains("ask nothing about intents"), "{main}");
    assert!(main.contains("When their message is about other work, tie nothing."), "{main}");
    let none_open = bf::strings::t("cli.hook.no_intent_notice.none_open", &[]);
    let taken = none_open.find("take it as it stands").expect(&none_open);
    assert!(taken < none_open.find("ask the human").expect(&none_open), "{none_open}");
}

#[test]
fn an_empty_notice_key_hides_only_its_line() {
    // A key with no text gives an empty text and the build refuses an empty text, so a test cannot
    // empty a key of the compiled table: it gives the notice's builder a lookup that answers empty for
    // one key at a time, as the table does for a key that has no text.
    let table = |skip: &'static str| {
        move |k: &str, v: &[(&str, &str)]| {
            if k == skip {
                String::new()
            } else {
                bf::strings::t(k, v)
            }
        }
    };
    let open: Vec<(String, String)> = (0..22)
        .map(|i| ("docs".to_string(), format!("w{i:02}")))
        .collect();
    let full = notice::lines(&bf::strings::t, Some(&open), Some("docs"));
    assert_eq!(full.len(), 1 + 1 + 20 + 1, "{full:?}");
    let keys = [
        "cli.hook.no_intent_notice",
        "cli.hook.no_intent_notice.space",
        "cli.hook.no_intent_notice.item",
        "cli.hook.no_intent_notice.others",
    ];
    for key in keys {
        let l = notice::lines(&table(key), Some(&open), Some("docs"));
        let hidden = if key.ends_with("item") { 20 } else { 1 };
        assert_eq!(l.len(), full.len() - hidden, "{key}: {l:?}");
        assert!(l.iter().all(|x| !x.is_empty()));
    }
    // No open intent: the none-open key hides only its own line.
    let l = notice::lines(
        &table("cli.hook.no_intent_notice.none_open"),
        Some(&[]),
        Some("docs"),
    );
    assert_eq!(l.len(), 2, "{l:?}");
    let l = notice::lines(&bf::strings::t, Some(&[]), None);
    assert_eq!(l.len(), 2, "{l:?}");
    // Every key has a text in the table the hook reads.
    for key in keys.iter().chain(&["cli.hook.no_intent_notice.none_open"]) {
        assert!(
            bf::strings::raw(key).is_some_and(|t| !t.is_empty()),
            "{key}"
        );
    }
}

#[test]
fn no_notice_for_a_session_tied_to_an_intent() {
    let fx = Fx::new().light();
    files::write(
        &fx.project(),
        A,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let o = hook(&fx, Some(A), "Go on with the work.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        notice_of(&o).is_none() || !notice_of(&o).unwrap().contains("bf intent use"),
        "{}",
        o.stdout
    );
    assert!(
        !o.stdout
            .contains(&bf::strings::t("cli.hook.no_intent_notice", &[])),
        "{}",
        o.stdout
    );
    let t = intent_turns(&fx);
    let t = t.last().unwrap();
    assert_eq!(
        (
            t["session"].as_str(),
            t["notice"].as_bool(),
            t["after_notice"].as_bool()
        ),
        (Some(A), Some(false), Some(false))
    );
    assert!(ws_turns(&fx).is_empty());
}

#[test]
fn a_turn_holds_notice_and_after_notice_and_no_mark() {
    let fx = Fx::new().light();
    hook(&fx, Some(A), "One.");
    hook(&fx, Some(A), "Two.");
    hook(&fx, Some(B), "Three, of another session.");
    hook(&fx, Some(A), "Four.");
    let ws = ws_turns(&fx);
    let flags: Vec<(String, bool, bool)> = ws
        .iter()
        .map(|t| {
            (
                t["text"].as_str().unwrap().to_string(),
                t["notice"].as_bool().unwrap(),
                t["after_notice"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        flags,
        vec![
            ("One.".to_string(), true, false),
            ("Two.".to_string(), true, true),
            ("Three, of another session.".to_string(), true, false),
            ("Four.".to_string(), true, true),
        ]
    );
    assert!(
        ws.iter().all(|t| t.get("mark").is_none()),
        "no turn holds a mark: {ws:?}"
    );
    // The replay reads the two fields.
    let st = bf::state::fold::replay_log(&events::load_workspace_log(&fx.project()).unwrap());
    let seen: Vec<(bool, bool)> = st
        .turns
        .iter()
        .map(|t| (t.notice, t.after_notice))
        .collect();
    assert_eq!(
        seen,
        vec![(true, false), (true, true), (true, false), (true, true)]
    );
    assert!(st.turns.iter().all(|t| !t.mark));
    // Once the human's words tie the session, its messages lie in the intent's log, where an earlier
    // message of the workspace log is no earlier message of that log.
    files::write(
        &fx.project(),
        A,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    hook(&fx, Some(A), "Five.");
    let t = intent_turns(&fx);
    let t = t.last().unwrap();
    assert_eq!(
        (t["notice"].as_bool(), t["after_notice"].as_bool()),
        (Some(false), Some(false))
    );
    assert!(t.get("mark").is_none());
}

#[test]
fn a_turn_holds_the_conductor_mark_of_its_session_file() {
    let fx = Fx::new().light();
    let p = fx.project();
    // Tied to nothing, and tied to an intent, each with the conductor mark in its file; a third without.
    bf::session::marks::settle_new(&p, A).unwrap();
    bf::session::marks::mark_conductor(&p, A).unwrap();
    files::write(
        &p,
        B,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    bf::session::marks::mark_conductor(&p, B).unwrap();
    bf::session::marks::settle_new(&p, "sess-plain").unwrap();
    hook(&fx, Some(A), "From the conductor tied to nothing.");
    hook(&fx, Some(B), "From the conductor tied to an intent.");
    hook(&fx, Some("sess-plain"), "From a session with no mark.");
    // A session with no file at all has no mark either, whatever commands other sessions ran.
    hook(&fx, Some("sess-nofile"), "From a session with no file.");
    let by_session = |ts: &[Value], s: &str| {
        ts.iter().find(|t| t["session"] == s).unwrap()["conductor"].as_bool()
    };
    let ws = ws_turns(&fx);
    assert_eq!(by_session(&ws, A), Some(true));
    assert_eq!(by_session(&ws, "sess-plain"), Some(false));
    assert_eq!(by_session(&ws, "sess-nofile"), Some(false));
    assert_eq!(by_session(&intent_turns(&fx), B), Some(true));
}

#[test]
fn a_payload_with_no_session_id_lands_in_the_current_intent_or_the_workspace_log_with_the_notice() {
    // The flat first intent of an old project is the workspace's current intent in this build: the
    // message lies in its log, with no session id and no notice.
    let fx = Fx::new().light();
    let o = hook(&fx, None, "A message from a harness that gives no id.");
    assert_eq!(o.code, 0, "{}", o.all());
    let t = intent_turns(&fx);
    let t = t.last().unwrap();
    assert_eq!(t["session"], "");
    assert_eq!(
        (t["notice"].as_bool(), t["intent"].as_str()),
        (Some(false), Some("first"))
    );
    assert!(ws_turns(&fx).is_empty());
    assert!(
        !o.stdout
            .contains(&bf::strings::t("cli.hook.no_intent_notice", &[])),
        "{}",
        o.stdout
    );
    // An empty id and a blank one are no id either.
    for blank in ["", "  "] {
        let o = hook(&fx, Some(blank), "Blank id.");
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(intent_turns(&fx).last().unwrap()["session"], "");
    }

    // Where no intent is current, it lies in the workspace log with no intent id and no space, with the
    // notice, and whether the notice came first is read among the messages with no id.
    let w = TwoIntents::new();
    let payload = |text: &str| {
        json!({"cwd": w.root.to_string_lossy(), "hook_event_name": "UserPromptSubmit", "prompt": text})
            .to_string()
    };
    let hook_w = |text: &str| w.bf_stdin(&["human-turn"], &payload(text));
    let first = hook_w("One message, no id.");
    assert_eq!(first.code, 0, "{}", first.all());
    let text = notice_of(&first).expect("the notice");
    assert!(
        text.starts_with(&bf::strings::t("cli.hook.no_intent_notice", &[])),
        "{text}"
    );
    let second = hook_w("Another message, no id.");
    assert!(notice_of(&second).is_some());
    let log = events::load_workspace_log(&w.project("default", "alpha")).unwrap();
    let ts = turns(&log);
    assert_eq!(ts.len(), 2, "{ts:?}");
    for t in &ts {
        assert_eq!(
            (
                t["session"].as_str(),
                t["intent"].as_str(),
                t["space"].as_str()
            ),
            (Some(""), Some(""), Some(""))
        );
        assert_eq!(t["notice"], true);
    }
    assert_eq!(
        (
            ts[0]["after_notice"].as_bool(),
            ts[1]["after_notice"].as_bool()
        ),
        (Some(false), Some(true))
    );
    // A message of a session with an id is no earlier message with no id.
    let third = w.bf_stdin(
        &["human-turn"],
        &json!({"session_id": "sess-x", "cwd": w.root.to_string_lossy(), "hook_event_name": "UserPromptSubmit", "prompt": "With an id."}).to_string(),
    );
    assert_eq!(third.code, 0, "{}", third.all());
    let ts = turns(&events::load_workspace_log(&w.project("default", "alpha")).unwrap());
    assert_eq!(ts[2]["session"], "sess-x");
    assert_eq!(ts[2]["after_notice"], false);
}

#[test]
fn a_payload_with_no_session_id_is_refused_when_the_policy_lists_sessions() {
    let fx = Fx::new().light();
    fx.set_policy("sessions = []", "sessions = [\"sess-listed\"]");
    let before = (intent_turns(&fx).len(), ws_turns(&fx).len());
    let o = hook_in(
        &fx.root.clone(),
        &fx,
        None,
        "A message with no id.",
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        (intent_turns(&fx).len(), ws_turns(&fx).len()),
        before,
        "nothing recorded"
    );
    let rejected = |fx: &Fx| {
        events::load_log(&fx.project())
            .unwrap()
            .events
            .iter()
            .filter(|e| e["kind"] == "human.turn.rejected")
            .count()
    };
    let n = rejected(&fx);
    assert!(n >= 1, "the refusal is written down as before");
    // A session that is listed is recorded; one that is not, is refused as before.
    let ok = hook(&fx, Some("sess-listed"), "A listed session.");
    assert_eq!(ok.code, 0, "{}", ok.all());
    assert_eq!(ws_turns(&fx).last().unwrap()["session"], "sess-listed");
    hook(&fx, Some("sess-other"), "An unlisted session.");
    assert!(ws_turns(&fx).iter().all(|t| t["session"] != "sess-other"));
}

#[test]
fn a_log_with_a_marked_turn_replays_as_before() {
    let fx = Fx::light_intent();
    let p = fx.project();
    // A log an unreleased build wrote: a turn with `mark = true`, none of the
    // notice's fields.
    bf::context::record::append(
        &p,
        "human.turn",
        json!({"text": "Old marked words.", "session": A, "cwd": fx.root.to_string_lossy(), "transcript": "absent",
            "space": "default", "intent": "first", "count": 0, "mark": true, "conductor": false}),
    )
    .unwrap();
    let st = bf::state::fold::replay(&p).unwrap();
    let old = st
        .turns
        .iter()
        .find(|t| t.text == "Old marked words.")
        .unwrap();
    assert!(old.mark, "the replay still reads the mark");
    assert!(
        !old.notice && !old.after_notice,
        "a turn with no such field reads them as false"
    );
    // A message the hook records after it holds no mark, and the old one is untouched.
    files::write(
        &p,
        A,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("first".into()),
            ..Default::default()
        },
    )
    .unwrap();
    hook(&fx, Some(A), "A new message.");
    let st = bf::state::fold::replay(&fx.project()).unwrap();
    let new = st
        .turns
        .iter()
        .find(|t| t.text == "A new message.")
        .unwrap();
    assert!(!new.mark);
    assert!(
        st.turns
            .iter()
            .find(|t| t.text == "Old marked words.")
            .unwrap()
            .mark
    );
}

// ---- what a session tied to nothing reaches ---------------

/// The text a refusal of a session that works on no intent carries.
fn no_intent_text() -> String {
    bf::strings::raw("cli.refusal.session_no_intent.because")
        .unwrap()
        .to_string()
}

fn untied_bf(fx: &Fx, dir: &std::path::Path, args: &[&str]) -> Out {
    fx.bf_env(dir, args, "", &[("BF_SESSION", A)])
}

#[test]
fn the_reads_a_session_tied_to_nothing_is_spared_open_no_intent_and_write_nothing_with_tokens_on() {
    let fx = Fx::new().light();
    let log_path = fx.root.join("factory/log/events.jsonl");
    let tokens_path = fx.project().tokens_path();
    let log_before = fs::read(&log_path).unwrap();
    let tokens_before = fs::read(&tokens_path).ok();
    let open = notice::open_intents(&fx.project()).unwrap();
    assert!(!open.is_empty());
    for args in [&["next", "--json"][..], &["status", "--json"][..]] {
        let o = untied_bf(&fx, &fx.root, args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        let v = o.json();
        assert!(v["space"].is_null() && v["intent"].is_null(), "{v}");
        let listed: Vec<(String, String)> = v["open_intents"]
            .as_array()
            .unwrap_or_else(|| panic!("{args:?}: {v}"))
            .iter()
            .map(|i| {
                (
                    i["space"].as_str().unwrap().to_string(),
                    i["intent"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(listed, open, "{args:?}");
        for k in ["directives", "run", "units", "gates"] {
            assert!(v.get(k).is_none(), "{args:?}: the first intent's {k}: {v}");
        }
    }
    for args in [
        &["next"][..],
        &["status"][..],
        &["log"][..],
        &["log", "--json"][..],
    ] {
        let o = untied_bf(&fx, &fx.root, args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.all());
        assert!(!o.stdout.contains("U-1"), "{args:?}: {}", o.stdout);
        if !args.contains(&"--json") {
            assert_eq!(
                o.stdout.lines().next().unwrap(),
                "space: none  intent: none",
                "{args:?}"
            );
        }
    }
    // The check is one of the workspace log and says so. It is never answered from the first intent.
    let o = untied_bf(&fx, &fx.root, &["log", "--verify"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("workspace"), "{}", o.all());
    let v = untied_bf(&fx, &fx.root, &["log", "--verify", "--json"]).json();
    assert!(v["events"].is_null(), "{v}");
    // A form that reads the intent's own log is refused, not answered from the first intent.
    let o = untied_bf(&fx, &fx.root, &["log", "--whole", "1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        fs::read(&log_path).unwrap(),
        log_before,
        "no intent log written"
    );
    assert_eq!(
        fs::read(&tokens_path).ok(),
        tokens_before,
        "no token issued"
    );
}

#[test]
fn head_accept_and_policy_accept_are_refused_for_a_session_tied_to_nothing() {
    let fx = Fx::new().light();
    let log_path = fx.root.join("factory/log/events.jsonl");
    // Another session's message that a decision could use, in the first intent's log.
    let words = "accept the log";
    let h = fx.human(words);
    assert_eq!(h.code, 0, "{}", h.all());
    let before = fs::read(&log_path).unwrap();
    let o = untied_bf(&fx, &fx.root, &["head", "accept", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(&no_intent_text()), "{}", o.stderr);
    let words = "accept the policy as it stands";
    fx.human(words);
    let before2 = fs::read(&log_path).unwrap();
    let o = untied_bf(&fx, &fx.root, &["policy", "accept", "--quote", words]);
    // The one flow has no policy acceptance: the old word is answered and changes nothing.
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(
        fs::read(&log_path).unwrap(),
        before2,
        "the log is not rewritten"
    );
    assert_ne!(before, before2, "only the human's own turn was added");
}

#[test]
fn the_stop_and_start_hooks_give_a_session_tied_to_nothing_nothing_of_the_first_intents_flag() {
    let fx = Fx::new().light();
    let tied = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    fx.human("/factory:human-absent");
    let hook_cmd = |event: &str, session: Option<&str>| {
        let mut payload = json!({"cwd": fx.root.to_string_lossy()});
        if let Some(s) = session {
            payload["session_id"] = json!(s);
        }
        let o = fx.bf_env(
            &fx.root,
            &["hook", event],
            &payload.to_string(),
            &[("BF_SESSION", A)],
        );
        assert_eq!(o.code, 0, "{}", o.all());
        o
    };
    // The session the human's words tied to the intent is told at its start; the one flow turns no stop back
    // over work that is ready.
    assert_eq!(hook_cmd("stop", Some(tied)).stdout.trim(), "");
    let started = hook_cmd("start", Some(tied));
    assert!(
        started.stdout.contains("human absent since"),
        "{}",
        started.stdout
    );
    // A session that works on no intent, with a file or none, is given nothing from that intent, and
    // its stop passes without marking the head as seen.
    for _ in 0..2 {
        assert_eq!(hook_cmd("stop", Some(A)).stdout.trim(), "");
        assert_eq!(hook_cmd("start", Some(A)).stdout.trim(), "");
        bfs(&fx, A, &["status", "--json"]);
    }
    assert!(session_file(&fx, A).is_some());
    assert_eq!(hook_cmd("ask-answer", Some(A)).stdout.trim(), "");
    // A payload with no session id is the current intent's: the flag's lines still reach it.
    let o = hook_cmd("start", None);
    assert!(o.stdout.contains("human absent since"), "{}", o.stdout);
}

#[test]
fn the_permission_elicitation_and_idle_hooks_give_a_session_tied_to_nothing_nothing_of_the_flag() {
    let fx = Fx::new().light();
    let tied = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    fx.human("/factory:human-absent");
    let journal = fx.project().intent_state_file("waits.journal");
    let hook_cmd = |event: &str, session: &str| {
        let payload =
            json!({"cwd": fx.root.to_string_lossy(), "session_id": session, "message": "waiting"});
        let o = fx.bf_env(
            &fx.root,
            &["hook", event],
            &payload.to_string(),
            &[("BF_SESSION", A)],
        );
        assert_eq!(o.code, 0, "{}", o.all());
        o
    };
    // The session tied to the intent is answered as before.
    assert!(!hook_cmd("permission", tied).stdout.trim().is_empty());
    hook_cmd("idle", tied);
    let written = std::fs::read_to_string(&journal).unwrap();
    assert!(written.contains("waiting"), "{written}");
    // A session tied to nothing, with a file or none, is answered nothing and journals nothing.
    for _ in 0..2 {
        assert_eq!(hook_cmd("permission", A).stdout.trim(), "");
        assert_eq!(hook_cmd("elicitation", A).stdout.trim(), "");
        hook_cmd("idle", A);
        bfs(&fx, A, &["status", "--json"]);
    }
    assert!(session_file(&fx, A).is_some());
    assert_eq!(std::fs::read_to_string(&journal).unwrap(), written);
}

