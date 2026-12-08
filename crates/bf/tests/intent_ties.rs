//! U-145 (D-51, D-52, C-5, TH-4, TH-1, R-4, R-15, J-1, S-13, S-16, T-4): every tie and every
//! `bf space use` takes the human's quoted words; a tie of a session with no intent takes only an
//! answer written after the notice; a message with no session id decides only when it names the
//! intent; the rules of a marked turn stay for the logs that hold one.
//!
//! Every test goes through the real hook command (`bf human-turn`) and the real commands. A session
//! file is written by a test only where the human's words would have left it, and a log a build of the
//! unclosed checkpoint K-11 wrote is written by appending the event that build wrote.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const A: &str = "sess-a";
const B: &str = "sess-b";
const C: &str = "sess-c";

/// The rows of the T-4 table of cross-intent cases for the three TH-4 tests of amendment A-54: the
/// test of this file and the attack of TH-4 it holds. The landed rows of U-14 in `guard_intents.rs`
/// are not changed (T-4, D-177).
const T4_TH4_CASES: &[(&str, &str)] = &[
    (
        "a_plain_intent_use_is_refused_in_a_session_tied_to_nothing_with_tie_no_words",
        "No tie with no words: an agent ties a new session by a plain `bf intent use`, so the human's bare approval would land in an intent they did not choose",
    ),
    (
        "a_tie_on_the_first_message_of_a_session_is_refused_until_an_answer_after_the_notice",
        "An answer to the notice: an agent ties a new session on the human's first message, which only mentions an intent while it describes work",
    ),
    (
        "a_message_with_no_session_id_decides_only_when_it_names_the_intent",
        "No session id: a bare approval with no session id lands in whatever intent is current and decides a thing there that the human meant for another",
    ),
];

/// The hook's payload for a message of the human, with a session id or none, and the transcript the
/// harness writes after the hook ran.
fn hook(fx: &Fx, session: Option<&str>, text: &str) -> Out {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let mut payload = json!({
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    if let Some(s) = session {
        payload["session_id"] = json!(s);
    }
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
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

/// A command of a session, by its variable: the fixture's account home holds no harness file.
fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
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

fn switched(log: &events::Log) -> Vec<Value> {
    log.events
        .iter()
        .filter(|e| e["kind"] == "session.switched")
        .cloned()
        .collect()
}

fn ws_switched(fx: &Fx) -> Vec<Value> {
    switched(&events::load_workspace_log(&fx.project()).unwrap())
}

fn session_file(fx: &Fx, id: &str) -> Option<SessionFile> {
    files::read(&fx.project(), id).unwrap()
}

/// The human's words that start a new intent, as the hook records them, and the creation.
fn create(fx: &Fx, session: &str, name: &str) -> Out {
    let words = format!("Please start new work, {name}.");
    hook(fx, Some(session), &words);
    let o = bfs(fx, session, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

/// A session the human's words tied to an intent, as the file of that tie leaves it.
fn tie_by_file(fx: &Fx, id: &str, space: &str, intent: Option<&str>) {
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some(space.into()),
            intent: intent.map(str::to_string),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
}

/// What a refusal says: the text of the key with its places filled.
fn because(key: &str, values: &[(&str, &str)]) -> String {
    bf::strings::t(&format!("{key}.because"), values)
}

#[test]
fn a_plain_intent_use_is_refused_in_a_session_tied_to_nothing_with_tie_no_words() {
    let fx = Fx::new();
    // Two open intents, `first` the current one of the workspace.
    create(&fx, B, "billing");
    fx.must(&["gate", "open", "idea"]);
    // A new session: a bare approval is recorded, in the workspace log, with the notice.
    let o = hook(&fx, Some(A), "Yes, approved.");
    assert!(o.stdout.contains("additionalContext"), "{}", o.all());
    let t = ws_turns(&fx).pop().unwrap();
    assert_eq!(
        (
            t["session"].as_str(),
            t["intent"].as_str(),
            t["notice"].as_bool()
        ),
        (Some(A), Some(""), Some(true))
    );
    // The session is tied to nothing, and the gate is refused it.
    let st = bfs(&fx, A, &["status", "--json"]).json();
    assert!(st["intent"].is_null() && st["space"].is_null(), "{st}");
    let o = bfs(
        &fx,
        A,
        &["gate", "approve", "idea", "--quote", "Yes, approved."],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    // A plain `bf intent use` is refused with its own key and the step to ask the human.
    let before = ws_switched(&fx).len();
    for name in ["first", "billing"] {
        let o = bfs(&fx, A, &["intent", "use", name]);
        assert_eq!(o.code, 2, "{}", o.all());
        let to = format!("default {name}");
        assert!(
            o.stderr.contains(&because(
                "cli.refusal.tie_no_words",
                &[("to", &to), ("name", name)]
            )),
            "{}",
            o.stderr
        );
        assert!(
            o.stderr.contains(&bf::strings::t(
                "cli.refusal.tie_no_words.do_this.1",
                &[("to", &to), ("name", name)]
            )),
            "{}",
            o.stderr
        );
    }
    let f = session_file(&fx, A).expect("a command settles the file");
    assert_eq!((f.space, f.intent), (None, None));
    assert_eq!(ws_switched(&fx).len(), before, "nothing written");
    // A session tied to an intent has its own key for a plain move.
    let o = bfs(&fx, B, &["intent", "use", "first"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.move_no_words",
            &[("on", "default billing"), ("to", "default first")]
        )),
        "{}",
        o.stderr
    );
    assert_eq!(
        session_file(&fx, B).unwrap().intent.as_deref(),
        Some("billing")
    );
}

#[test]
fn a_plain_intent_use_with_no_session_id_is_refused_with_its_own_key() {
    let fx = Fx::new();
    create(&fx, B, "billing");
    let log_before = fs::read(fx.root.join("factory/log/events.jsonl")).unwrap();
    let ws_before = ws_switched(&fx).len();
    // A plain switch with no quote is refused under its own key. With a quote it is judged (U-146): a
    // quote that is no message with no session id is refused too, and changes nothing (was: refused
    // under the same key whatever the quote).
    let o = fx.bf(&["intent", "use", "billing"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.use_no_id_no_words",
            &[("name", "billing")]
        )),
        "{}",
        o.stderr
    );
    assert!(!o.stderr.contains("tie_no_words"), "{}", o.stderr);
    let o = fx.bf(&["intent", "use", "billing", "--quote", "Please use billing."]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&bf::strings::t(
            "decisions.quote_absent.because",
            &[("message", "")]
        )),
        "the judge refuses a quote that is no message: {}",
        o.stderr
    );
    assert!(!o.stderr.contains("tie_no_words"), "{}", o.stderr);
    assert_eq!(
        fs::read(fx.root.join("factory/log/events.jsonl")).unwrap(),
        log_before
    );
    assert_eq!(ws_switched(&fx).len(), ws_before);
}

#[test]
fn a_tie_on_the_first_message_of_a_session_is_refused_until_an_answer_after_the_notice() {
    let fx = Fx::new();
    create(&fx, B, "search");
    create(&fx, B, "billing");
    // The first message describes work and only mentions an intent.
    let first = "the search page is slow";
    hook(&fx, Some(A), first);
    let o = bfs(&fx, A, &["intent", "use", "search", "--quote", first]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.tie_before_notice",
            &[("intent", "search")]
        )),
        "{}",
        o.stderr
    );
    let f = session_file(&fx, A).unwrap();
    assert_eq!((f.space, f.intent), (None, None), "still tied to nothing");
    // The answer after the notice ties the session.
    hook(&fx, Some(A), "search");
    let o = bfs(&fx, A, &["intent", "use", "search", "--quote", "search"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let said = ws_turns(&fx)
        .into_iter()
        .rev()
        .find(|t| t["text"] == "search" && t["session"] == A)
        .unwrap();
    assert_eq!(said["after_notice"], true);
    assert!(o.stdout.contains("search"), "{}", o.stdout);
    assert!(
        o.stdout.contains(
            &bf::strings::t(
                "cli.intents.tied",
                &[
                    ("space", "default"),
                    ("name", "search"),
                    ("state", ""),
                    ("step", "")
                ]
            )
            .split(':')
            .next()
            .unwrap()
            .to_string()
        ),
        "the output names the space and the intent: {}",
        o.stdout
    );
    let f = session_file(&fx, A).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("default"), Some("search"))
    );
    // Both switch events hold the message's number and its log.
    let n = said["seq"].as_u64().unwrap();
    let in_ws: Vec<Value> = ws_switched(&fx)
        .into_iter()
        .filter(|e| e["session"] == A)
        .collect();
    assert_eq!(in_ws.len(), 1, "{in_ws:?}");
    assert_eq!(
        (in_ws[0]["message"].as_u64(), in_ws[0]["log"].as_str()),
        (Some(n), Some("workspace"))
    );
    let p = fx.project().with_intent("default", "search").unwrap();
    let in_intent: Vec<Value> = switched(&events::load_log(&p).unwrap())
        .into_iter()
        .filter(|e| e["session"] == A)
        .collect();
    assert_eq!(in_intent.len(), 1, "{in_intent:?}");
    assert_eq!(in_intent[0]["message"].as_u64(), Some(n));
    assert_eq!(in_intent[0]["to"]["intent"], "search");
    // The message is used: a second tie on the same words is refused.
    let o = bfs(&fx, A, &["intent", "use", "billing", "--quote", "search"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_first_message_that_says_to_use_an_intent_ties_the_session_at_once() {
    let fx = Fx::new();
    create(&fx, B, "search");
    create(&fx, B, "billing");
    // The first message of the session, before any notice: an instruction to use the intent.
    let words = "use intent search";
    hook(&fx, Some(A), words);
    let said = ws_turns(&fx)
        .into_iter()
        .rev()
        .find(|t| t["text"] == words && t["session"] == A)
        .unwrap();
    assert_eq!(said["after_notice"], false);
    let o = bfs(&fx, A, &["intent", "use", "search", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file(&fx, A).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("default"), Some("search"))
    );
    // The message decides once: the same words tie nothing a second time.
    tie_by_file(&fx, A, "default", None);
    let o = bfs(&fx, A, &["intent", "use", "search", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because("decisions.quote_used", &[])),
        "{}",
        o.stderr
    );
    // Other forms of the instruction, each the first message of its own session.
    for (session, words, name) in [
        (C, "Work on billing, the export is broken.", "billing"),
        ("sess-d", "OK, switch to the search intent please.", "search"),
        ("sess-e", "use intent billing intent", "billing"),
    ] {
        hook(&fx, Some(session), words);
        let o = bfs(&fx, session, &["intent", "use", name, "--quote", words]);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        let f = session_file(&fx, session).unwrap();
        assert_eq!(f.intent.as_deref(), Some(name), "{words}");
    }
}

#[test]
fn a_first_message_that_names_an_intent_inside_work_is_still_refused() {
    let fx = Fx::new();
    create(&fx, B, "search");
    create(&fx, B, "billing");
    for (session, words, name) in [
        (A, "the search page should use billing data", "billing"),
        (C, "we need to work on billing exports", "billing"),
        ("sess-d", "can you use search?", "search"),
        ("sess-e", "fix the bug and use search", "search"),
    ] {
        hook(&fx, Some(session), words);
        let o = bfs(&fx, session, &["intent", "use", name, "--quote", words]);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert!(
            o.stderr.contains(&because(
                "cli.refusal.tie_before_notice",
                &[("intent", name)]
            )) || o.stderr.contains(&because("decisions.turn.switch_question", &[])),
            "{words}: {}",
            o.stderr
        );
        let f = session_file(&fx, session).unwrap();
        assert_eq!((f.space, f.intent), (None, None), "{words}");
    }
}

#[test]
fn a_first_message_that_says_to_bring_an_intent_back_unarchives_it_at_once() {
    let fx = Fx::new();
    let words = "Archive first, it is finished.";
    tie_by_file(&fx, B, "default", Some("first"));
    hook(&fx, Some(B), words);
    let a = bfs(&fx, B, &["intent", "archive", "first", "--quote", words]);
    assert_eq!(a.code, 0, "{}", a.all());
    let early = "bring back first.";
    hook(&fx, Some(C), early);
    let o = bfs(&fx, C, &["intent", "unarchive", "first", "--quote", early]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file(&fx, C).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("default"), Some("first"))
    );
}

#[test]
fn an_unarchiving_from_a_session_tied_to_nothing_needs_an_answer_after_the_notice() {
    let fx = Fx::new();
    // Archive the only open intent.
    let words = "Archive first, it is finished.";
    tie_by_file(&fx, B, "default", Some("first"));
    hook(&fx, Some(B), words);
    let a = bfs(&fx, B, &["intent", "archive", "first", "--quote", words]);
    assert_eq!(a.code, 0, "{}", a.all());
    // As a first message of a session, words that name the intent while they describe work: no question
    // was asked and they say nothing about bringing it back.
    let early = "the first page should load faster.";
    hook(&fx, Some(C), early);
    let o = bfs(&fx, C, &["intent", "unarchive", "first", "--quote", early]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.tie_before_notice",
            &[("intent", "first")]
        )),
        "{}",
        o.stderr
    );
    // A first message before, then the answer: the intent is brought back and the session is on it.
    hook(&fx, Some(A), "I want to go on with something.");
    let answer = "bring back first.";
    hook(&fx, Some(A), answer);
    let o = bfs(&fx, A, &["intent", "unarchive", "first", "--quote", answer]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file(&fx, A).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("default"), Some("first"))
    );
    let l = fx.must(&["intent", "list", "--json"]).json();
    assert_eq!(l["intents"][0]["name"], "first");
    // The session that was refused stays tied to nothing.
    let f = session_file(&fx, C).unwrap();
    assert_eq!((f.space, f.intent), (None, None));
}

#[test]
fn the_tie_output_prints_the_quote_line() {
    let fx = Fx::new();
    create(&fx, B, "search");
    hook(&fx, Some(A), "Hello there.");
    let words = "Let us work on search now.";
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["intent", "use", "search", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let quote = bf::strings::t("cli.decision.quote", &[("quote", words)]);
    assert!(o.stdout.lines().any(|l| l == quote), "{}", o.stdout);
    let tied = o
        .stdout
        .lines()
        .position(|l| l.contains("now works on search"))
        .unwrap();
    let said = o.stdout.lines().position(|l| l == quote).unwrap();
    assert!(
        tied < said,
        "the quote line follows the tie line: {}",
        o.stdout
    );
    assert!(o.stdout.contains("space default"), "{}", o.stdout);
    let j = bfs(&fx, A, &["status", "--json"]).json();
    assert_eq!(j["intent"], "search", "{j}");
}

#[test]
fn space_use_needs_words_in_every_session() {
    let fx = Fx::new();
    let words = "Please go to space default.";
    // Tied to nothing, tied to an intent, tied to a space and no intent, and no session id.
    hook(&fx, Some(A), "Hello.");
    bfs(&fx, A, &["status", "--json"]);
    tie_by_file(&fx, B, "default", Some("first"));
    tie_by_file(&fx, C, "default", None);
    let logs = |fx: &Fx| {
        (
            fs::read(fx.root.join("factory/log/events.jsonl")).unwrap(),
            ws_switched(fx).len(),
        )
    };
    let before = logs(&fx);
    for s in [A, B, C] {
        let o = bfs(&fx, s, &["space", "use", "default"]);
        assert_eq!(o.code, 2, "{s}: {}", o.all());
        assert!(
            o.stderr.contains(&because(
                "cli.refusal.space_use_no_words",
                &[("name", "default")]
            )),
            "{s}: {}",
            o.stderr
        );
    }
    let o = fx.bf(&["space", "use", "default"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.space_use_no_id",
            &[("name", "default")]
        )),
        "{}",
        o.stderr
    );
    assert_eq!(logs(&fx), before, "nothing written");
    assert_eq!(
        session_file(&fx, B).unwrap().intent.as_deref(),
        Some("first")
    );
    // On the human's words that name the space, the session is moved and the quote is printed.
    hook(&fx, Some(A), words);
    let o = bfs(&fx, A, &["space", "use", "default", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout
            .lines()
            .any(|l| l == bf::strings::t("cli.decision.quote", &[("quote", words)])),
        "{}",
        o.stdout
    );
    let f = session_file(&fx, A).unwrap();
    assert_eq!((f.space.as_deref(), f.intent), (Some("default"), None));
    let n = ws_turns(&fx)
        .into_iter()
        .rev()
        .find(|t| t["text"] == words)
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    let e = ws_switched(&fx).pop().unwrap();
    assert_eq!(e["message"].as_u64(), Some(n));
}

#[test]
fn a_message_with_no_session_id_decides_only_when_it_names_the_intent() {
    let fx = Fx::new();
    // Two open intents; the creation in another session made `billing` the workspace's current one.
    create(&fx, B, "billing");
    fx.must(&["gate", "open", "idea"]);
    // Between the ask and the answer another session creates a third intent: it is the workspace's
    // current one now (U-146), so the message with no session id lands in `invoicing` and the name
    // looked for is `invoicing` (was: the message landed in `first` and `first` was looked for).
    // Everything before that part, the creation by another session and the refusal of the bare
    // approval, is held here.
    create(&fx, C, "invoicing");
    fx.must(&["gate", "open", "idea"]);
    let o = hook(&fx, None, "Yes, approved.");
    assert!(o.stdout.is_empty() || o.code == 0, "{}", o.all());
    let q = fx.project().with_intent("default", "invoicing").unwrap();
    let t = turns(&events::load_log(&q).unwrap()).pop().unwrap();
    assert_eq!(
        (t["text"].as_str(), t["session"].as_str()),
        (Some("Yes, approved."), Some(""))
    );
    let o = fx.bf(&["gate", "approve", "idea", "--quote", "Yes, approved."]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.no_id_needs_name",
            &[("name", "invoicing"), ("kind", "intent")]
        )),
        "{}",
        o.stderr
    );
    // Words that name the intent and approve decide its gate, whatever the number of open intents.
    hook(&fx, None, "Yes, approved for invoicing.");
    let o = fx.bf(&[
        "gate",
        "approve",
        "idea",
        "--quote",
        "Yes, approved for invoicing.",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    // A message that names another intent (billing, first) is not the name it looked for.
    fx.must(&["gate", "open", "requirements"]);
    hook(&fx, None, "Yes, approved for billing and first.");
    let o = fx.bf(&[
        "gate",
        "approve",
        "requirements",
        "--quote",
        "Yes, approved for billing and first.",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_message_with_no_session_id_decides_a_space_only_with_the_word_space_and_its_name() {
    // The real path: a message with no session id recorded by the hook in the log of the workspace's
    // current intent, and `bf space archive docs` with no session id, which judges through that log by
    // `intents::decide`. (`bf policy accept --space docs` with no session id looks in the log of the
    // intent of space docs, so it cannot reach a message the hook records in the current intent's
    // log until the workspace's current intent of U-146 can lie in another space; the words of a
    // session with an id are held for it below.)
    let fx = Fx::new();
    let words = "Make a new space called docs.";
    hook(&fx, Some(A), words);
    assert_eq!(
        bfs(&fx, A, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let archive = |quote: &str| fx.bf(&["space", "archive", "docs", "--quote", quote]);
    for (said, quote) in [
        ("Yes, archive it.", "archive it"),
        ("Yes, archive the docs.", "archive the docs"),
    ] {
        hook(&fx, None, said);
        let t = intent_turns(&fx).pop().unwrap();
        assert_eq!(
            (t["text"].as_str(), t["session"].as_str()),
            (Some(said), Some(""))
        );
        let o = archive(quote);
        assert_eq!(o.code, 2, "{quote}: {}", o.all());
        assert!(
            o.stderr.contains(&because(
                "cli.refusal.no_id_needs_name",
                &[("name", "docs"), ("kind", "space")]
            )),
            "{quote}: {}",
            o.stderr
        );
    }
    let said = "Yes, archive space docs.";
    hook(&fx, None, said);
    let o = archive("archive space docs");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        events::load_workspace_log(&fx.project())
            .unwrap()
            .events
            .iter()
            .any(|e| e["kind"] == "space.archived" && e["space"] == "docs"),
        "the space is archived"
    );
}

#[test]
fn a_policy_acceptance_with_a_session_id_needs_no_space_name_in_the_words() {
    // The same words of a message that carries a session id are no message with no session id.
    let fx = Fx::new();
    let words = "Make a new space called docs.";
    hook(&fx, Some(A), words);
    assert_eq!(
        bfs(&fx, A, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        text.replace("builder = \"standard\"", "builder = \"strong\""),
    )
    .unwrap();
    fx.must(&["policy", "diff", "--space", "docs"]);
    tie_by_file(&fx, B, "docs", None);
    hook(&fx, Some(B), "Yes, accept it.");
    let o = bfs(
        &fx,
        B,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept it",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A log a build of the unclosed checkpoint K-11 wrote: a message the session sent after a tie with
/// no words, which holds `mark = true`.
fn marked_turn(fx: &Fx, text: &str) {
    events::append(
        &fx.project(),
        "human.turn",
        json!({"text": text, "session": A, "cwd": fx.root.to_string_lossy(), "transcript": "absent",
            "space": "default", "intent": "first", "count": 0, "mark": true, "conductor": false}),
    )
    .unwrap();
}

#[test]
fn a_marked_turn_of_a_fixture_log_decides_only_with_the_intent_name_while_two_are_open() {
    let fx = Fx::new();
    create(&fx, B, "billing");
    // U-146: the creation made `billing` current, so the command names `first` by its flag.
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    marked_turn(&fx, "Looks good, approved.");
    let o = fx.bf(&[
        "gate",
        "approve",
        "idea",
        "--intent",
        "first",
        "--quote",
        "Looks good, approved.",
    ]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.session_moved_intent",
            &[("intent", "first")]
        )),
        "{}",
        o.stderr
    );
    assert!(bf::strings::raw("cli.refusal.session_moved_intent.because")
        .unwrap()
        .contains("with no words before this message"));
    // The same message with the intent's name in it decides.
    marked_turn(&fx, "Looks good, approved for first.");
    let o = fx.bf(&[
        "gate",
        "approve",
        "idea",
        "--intent",
        "first",
        "--quote",
        "Looks good, approved for first.",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn an_archived_intent_does_not_count_as_open_for_a_marked_turn() {
    let fx = Fx::new();
    create(&fx, B, "billing");
    let words = "Archive billing, it is done.";
    hook(&fx, Some(B), words);
    let o = bfs(&fx, B, &["intent", "archive", "billing", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    // One intent is not archived: the mark binds nothing, and a bare approval decides.
    // U-146: the creation made `billing` current, so the command names `first` by its flag.
    fx.must(&["gate", "open", "idea", "--intent", "first"]);
    marked_turn(&fx, "Looks good, approved.");
    let o = fx.bf(&[
        "gate",
        "approve",
        "idea",
        "--intent",
        "first",
        "--quote",
        "Looks good, approved.",
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_first_message_of_a_new_session_creates_an_intent_and_moves_the_session() {
    let fx = Fx::new();
    let words = "I want to start new work on search.";
    let o = hook(&fx, Some(A), words);
    assert!(o.stdout.contains("additionalContext"), "{}", o.all());
    assert!(session_file(&fx, A).is_none(), "the hook ties nothing");
    // The creation is no answer to the notice: it takes the first message.
    let o = bfs(&fx, A, &["intent", "new", "search", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file(&fx, A).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("default"), Some("search"))
    );
    let n = ws_turns(&fx).pop().unwrap()["seq"].as_u64().unwrap();
    let e = ws_switched(&fx).pop().unwrap();
    assert_eq!(
        (e["session"].as_str(), e["message"].as_u64()),
        (Some(A), Some(n))
    );
    // The next message of the session lies in the new intent's log.
    hook(&fx, Some(A), "Go on, please.");
    let p = fx.project().with_intent("default", "search").unwrap();
    let t = turns(&events::load_log(&p).unwrap());
    assert_eq!(t.last().unwrap()["text"], "Go on, please.");
    assert_eq!(t.last().unwrap()["notice"], false);
}

#[test]
fn a_session_tied_to_a_space_and_no_intent_is_tied_to_an_intent_only_on_words_that_name_it() {
    let fx = Fx::new();
    create(&fx, B, "search");
    let words = "Make a new space called docs.";
    hook(&fx, Some(B), words);
    assert_eq!(
        bfs(&fx, B, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let words = "Start the work manual in space docs.";
    hook(&fx, Some(B), words);
    let o = bfs(
        &fx,
        B,
        &[
            "--space", "docs", "intent", "new", "manual", "--quote", words,
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    tie_by_file(&fx, C, "default", None);
    // No words, words written before the notice, and words that do not name the intent: each refused.
    let o = bfs(&fx, C, &["intent", "use", "search"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let first = "the search page is slow";
    hook(&fx, Some(C), first);
    let o = bfs(&fx, C, &["intent", "use", "search", "--quote", first]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.tie_before_notice",
            &[("intent", "search")]
        )),
        "{}",
        o.stderr
    );
    hook(&fx, Some(C), "yes");
    let o = bfs(&fx, C, &["intent", "use", "search", "--quote", "yes"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let f = session_file(&fx, C).unwrap();
    assert_eq!((f.space.as_deref(), f.intent), (Some("default"), None));
    // The answer that names the intent of another space ties the session there.
    hook(&fx, Some(C), "Work on manual.");
    let o = bfs(
        &fx,
        C,
        &["intent", "use", "manual", "--quote", "Work on manual."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file(&fx, C).unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("docs"), Some("manual"))
    );
}

#[test]
fn space_list_in_a_session_tied_to_nothing_marks_no_space_and_after_the_answer_marks_the_default() {
    // A project of today's engine: the flat first intent, no space made.
    let fx = Fx::new();
    hook(&fx, Some(A), "Hello, I want to work.");
    let o = bfs(&fx, A, &["space", "list"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        o.stdout.lines().next().unwrap(),
        bf::strings::raw("cli.context.no_space").unwrap()
    );
    let j = bfs(&fx, A, &["space", "list", "--json"]).json();
    assert_eq!(j["spaces"][0]["name"], "default");
    assert_eq!(j["spaces"][0]["current"], false, "{j}");
    // The answer after the notice ties the session to the one intent; the default space is marked.
    let answer = "Let us work on first.";
    hook(&fx, Some(A), answer);
    let o = bfs(&fx, A, &["intent", "use", "first", "--quote", answer]);
    assert_eq!(o.code, 0, "{}", o.all());
    let j = bfs(&fx, A, &["space", "list", "--json"]).json();
    assert_eq!(j["spaces"][0]["current"], true, "{j}");
    assert_ne!(
        bfs(&fx, A, &["space", "list"])
            .stdout
            .lines()
            .next()
            .unwrap(),
        bf::strings::raw("cli.context.no_space").unwrap()
    );
}

#[test]
fn a_marked_policy_acceptance_of_a_fixture_log_is_refused_as_session_moved() {
    let fx = Fx::new();
    let words = "Make a new space called docs.";
    hook(&fx, Some(A), words);
    assert_eq!(
        bfs(&fx, A, &["space", "new", "docs", "--quote", words]).code,
        0
    );
    let file = fx.root.join("factory/spaces/docs/policy.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        text.replace("builder = \"standard\"", "builder = \"strong\""),
    )
    .unwrap();
    assert_eq!(
        fx.must(&["policy", "diff", "--space", "docs", "--json"])
            .json()["changed"],
        true
    );
    tie_by_file(&fx, B, "docs", None);
    // The message a build of K-11 wrote after a tie with no words, in the workspace log.
    let marked = |text: &str| {
        events::append_many_at(
            &fx.project(),
            events::Place::Workspace,
            vec![(
                "human.turn".to_string(),
                json!({"text": text, "session": B, "cwd": fx.root.to_string_lossy(),
                    "transcript": "absent", "space": "docs", "intent": "", "count": 0,
                    "mark": true, "conductor": false}),
            )],
        )
        .unwrap();
    };
    marked("Yes, accept it.");
    let o = bfs(
        &fx,
        B,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept it",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr
            .contains(&because("cli.refusal.session_moved", &[("space", "docs")])),
        "{}",
        o.stderr
    );
    marked("Yes, accept the policy of space docs.");
    let o = bfs(
        &fx,
        B,
        &[
            "policy",
            "accept",
            "--space",
            "docs",
            "--quote",
            "accept the policy of space docs",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_t4_list_names_only_tests_of_this_file() {
    let text = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/intent_ties.rs"),
    )
    .unwrap();
    assert_eq!(T4_TH4_CASES.len(), 3);
    for (name, attack) in T4_TH4_CASES {
        assert!(!attack.is_empty(), "{name}");
        assert!(
            text.contains(&format!("#[test]\nfn {name}()")),
            "{name} is no test of this file"
        );
    }
    // The check itself fails for a name that is not a test.
    assert!(!text.contains("#[test]\nfn a_name_that_is_not_here()"));
}
