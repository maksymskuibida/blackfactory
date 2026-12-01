//! U-146 (D-51, D-69, R-4, R-9, S-11, S-12, S-20, J-1, TH-5): the workspace's current intent is the
//! human's. Every creation makes its intent current unless it carries `--do-not-make-current`,
//! archiving it leaves none, a switch with no session id sets it on words, and a command with no
//! session id and none current says that no intent is chosen and names the flag `--intent`.
//!
//! Every test goes through the real hook command and the real commands. The fixture's stand-in that
//! makes the flat first intent current (`Fx::stand_in_current`) is left out where a test speaks of a
//! workspace with none current: such a test passes `BF_TEST_NO_CURRENT` on every command.

mod common;
use bf::events;
use bf::session::current;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;

const A: &str = "sess-a";
const B: &str = "sess-b";
const C: &str = "sess-c";

const NC: (&str, &str) = ("BF_TEST_NO_CURRENT", "1");

/// The hook's payload for a message of the human, with a session id or none.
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
        &[("BF_TEST_UNTIED", "1"), NC],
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

/// A command of a session, by its variable.
fn bfs(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session), NC])
}

/// A command with no session id, as the human's own terminal sends it.
fn bare(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[NC])
}

/// The human's words that start a new intent, as the hook records them, and the creation, by a
/// session or by none, with more flags.
fn create_with(fx: &Fx, session: Option<&str>, name: &str, extra: &[&str]) -> Out {
    let words = format!("Please start new work, {name}.");
    hook(fx, session, &words);
    let mut args = vec!["intent", "new", name, "--quote", &words];
    args.extend(extra);
    let o = match session {
        Some(s) => bfs(fx, s, &args),
        None => bare(fx, &args),
    };
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

fn create(fx: &Fx, session: &str, name: &str) -> Out {
    create_with(fx, Some(session), name, &[])
}

/// What `current.json` says, unchecked, and what the engine reads as current.
fn recorded(fx: &Fx) -> Option<(String, String)> {
    current::read_in(&fx.project().state_dir())
}

fn read_as_current(fx: &Fx) -> Option<(String, String)> {
    bf::session::workspace_current(&fx.project()).unwrap()
}

fn pair(space: &str, intent: &str) -> Option<(String, String)> {
    Some((space.to_string(), intent.to_string()))
}

fn ws_events(fx: &Fx, kind: &str) -> Vec<Value> {
    events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}

fn set_events(fx: &Fx) -> Vec<Value> {
    ws_events(fx, "intent.current.set")
}

fn session_file(fx: &Fx, id: &str) -> Option<SessionFile> {
    files::read(&fx.project(), id).unwrap()
}

fn because(key: &str, values: &[(&str, &str)]) -> String {
    bf::strings::t(&format!("{key}.because"), values)
}

fn t(key: &str, values: &[(&str, &str)]) -> String {
    bf::strings::t(key, values)
}

/// A fixture with no intent current, as every project made by today's engine is.
fn untouched() -> Fx {
    let fx = Fx::new();
    let _ = fs::remove_file(current::file_in(&fx.project().state_dir()));
    fx
}

#[test]
fn a_creation_in_any_session_makes_its_intent_current() {
    let fx = untouched();
    // A creation by a session.
    let o = create(&fx, A, "billing");
    assert_eq!(recorded(&fx), pair("default", "billing"));
    assert_eq!(read_as_current(&fx), pair("default", "billing"));
    assert!(
        o.stdout
            .contains(&t("cli.intents.created.current", &[("name", "billing")])),
        "{}",
        o.stdout
    );
    let sets = set_events(&fx);
    assert_eq!(sets.len(), 1, "{sets:?}");
    assert_eq!(sets[0]["intent"], "billing");
    assert_eq!(sets[0]["space"], "default");
    assert_eq!(sets[0]["source"]["kind"], "intent.created");
    let created = ws_events(&fx, "intent.created").pop().unwrap();
    assert_eq!(sets[0]["source"]["seq"], created["seq"]);
    // The session that created it is moved to it, and another session is tied to nothing.
    assert_eq!(
        session_file(&fx, A).unwrap().intent.as_deref(),
        Some("billing")
    );
    // A creation by another session changes the current intent again, and no session's tie.
    create(&fx, B, "search");
    assert_eq!(read_as_current(&fx), pair("default", "search"));
    assert_eq!(
        session_file(&fx, A).unwrap().intent.as_deref(),
        Some("billing")
    );
    // A creation with no session id does too, on a message with no session id.
    create_with(&fx, None, "invoicing", &[]);
    assert_eq!(read_as_current(&fx), pair("default", "invoicing"));
    assert_eq!(set_events(&fx).len(), 3);
    // The next command with no session id acts on it.
    let st = bare(&fx, &["status", "--json"]).json();
    assert_eq!(st["intent"], "invoicing", "{st}");
}

#[test]
fn a_creation_with_do_not_make_current_keeps_the_current_intent_or_none_and_still_moves_its_session(
) {
    let fx = untouched();
    // None current: the flag leaves none, the session still moves, and no event is written.
    let o = create_with(&fx, Some(A), "billing", &["--do-not-make-current"]);
    assert_eq!(recorded(&fx), None, "no record");
    assert_eq!(read_as_current(&fx), None);
    assert_eq!(set_events(&fx).len(), 0);
    assert_eq!(
        session_file(&fx, A).unwrap().intent.as_deref(),
        Some("billing")
    );
    assert!(
        o.stdout.contains(&t(
            "cli.intents.created.current_kept.none",
            &[("name", "billing")]
        )),
        "{}",
        o.stdout
    );
    // One current: the flag leaves it, names it, and the session still moves.
    create(&fx, B, "search");
    assert_eq!(read_as_current(&fx), pair("default", "search"));
    let o = create_with(&fx, Some(C), "invoicing", &["--do-not-make-current"]);
    assert_eq!(read_as_current(&fx), pair("default", "search"));
    assert_eq!(set_events(&fx).len(), 1, "only the creation of search");
    assert_eq!(
        session_file(&fx, C).unwrap().intent.as_deref(),
        Some("invoicing")
    );
    assert!(
        o.stdout.contains(&t(
            "cli.intents.created.current_kept",
            &[("name", "invoicing"), ("current", "search")]
        )),
        "{}",
        o.stdout
    );
    let j = bfs(&fx, C, &["intent", "list", "--json"]).json();
    assert!(j["intents"].is_array(), "{j}");
}

#[test]
fn archiving_the_current_intent_leaves_none_current() {
    let fx = untouched();
    create(&fx, A, "billing");
    create(&fx, B, "search");
    assert_eq!(read_as_current(&fx), pair("default", "search"));
    let words = "Archive search, it is done.";
    hook(&fx, None, words);
    let o = bare(&fx, &["intent", "archive", "search", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout
            .contains(&t("cli.intents.archived.no_current", &[])),
        "{}",
        o.stdout
    );
    // None is current, no other intent was picked, and the file says so.
    assert_eq!(read_as_current(&fx), None);
    assert_eq!(recorded(&fx), None);
    assert!(current::file_in(&fx.project().state_dir()).exists());
    let sets = set_events(&fx);
    assert_eq!(sets.len(), 3, "two creations and the archiving");
    let last = sets.last().unwrap();
    assert!(
        last["intent"].is_null() && last["space"].is_null(),
        "{last}"
    );
    assert_eq!(last["source"]["kind"], "intent.archived");
    let st = bare(&fx, &["status", "--json"]).json();
    assert!(st["intent"].is_null(), "{st}");
    assert_eq!(st["state"], "none-chosen-no-id", "{st}");
    // Archiving an intent that is not current leaves the record alone.
    create(&fx, C, "invoicing");
    let words = "Archive billing, it is done.";
    hook(&fx, None, words);
    let before = set_events(&fx).len();
    let o = bare(&fx, &["intent", "archive", "billing", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        !o.stdout
            .contains(&t("cli.intents.archived.no_current", &[])),
        "{}",
        o.stdout
    );
    assert_eq!(set_events(&fx).len(), before);
    assert_eq!(read_as_current(&fx), pair("default", "invoicing"));
}

#[test]
fn an_old_project_has_no_current_intent() {
    use crate::old_project::OldProject;
    let op = OldProject::copy();
    let mut p = bf::store::Project::discover(&op.root).unwrap();
    p.state_base = Some(op.state_base.clone());
    // No path gives the flat first intent: not the reader of the record, nor the context.
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    let c = bf::session::Ctx::resolve(Some(&op.root), None, None).unwrap();
    assert_eq!(c.intent, None);
    // A record that names an intent that is gone, or archived, gives none as well.
    fs::write(
        current::file_in(&p.state_dir()),
        "{\"space\":\"default\",\"intent\":\"nowhere\"}",
    )
    .unwrap();
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    fs::write(current::file_in(&p.state_dir()), "not json").unwrap();
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    fs::remove_file(current::file_in(&p.state_dir())).unwrap();
    let o = op.run_bare(&["status", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert!(v["intent"].is_null(), "{v}");
    assert_eq!(v["state"], "none-chosen-no-id", "{v}");
    assert_eq!(v["intents"][0]["intent"], "first", "{v}");
}

/// A switch with no session id needs a message with no session id that holds the intent's name; while
/// none is current it must be an answer after the notice.
#[test]
fn a_switch_with_no_session_id_sets_the_current_intent_on_words_of_a_message_with_no_id() {
    let fx = untouched();
    create_with(&fx, Some(A), "billing", &["--do-not-make-current"]);
    assert_eq!(read_as_current(&fx), None);
    // The first message with no id gets the notice; the second answers it.
    let o = hook(&fx, None, "Let us look at the work again.");
    assert!(o.stdout.contains("additionalContext"), "{}", o.stdout);
    let words = "Please go on with billing.";
    hook(&fx, None, words);
    let a_before = session_file(&fx, A).unwrap();
    let o = bare(&fx, &["intent", "use", "billing", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains(&t(
            "cli.intents.current_set",
            &[("name", "billing"), ("space", "default")]
        )),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains(words), "{}", o.stdout);
    assert_eq!(read_as_current(&fx), pair("default", "billing"));
    // One event, to the workspace log, with the message's log and number, and no session switch.
    let sets = set_events(&fx);
    assert_eq!(sets.len(), 1, "{sets:?}");
    assert_eq!(sets[0]["intent"], "billing");
    assert_eq!(sets[0]["log"], "workspace");
    let n = events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == "human.turn" && e["text"] == words)
        .unwrap()["seq"]
        .clone();
    assert_eq!(sets[0]["message"], n);
    assert_eq!(sets[0]["quote"], words);
    assert!(ws_events(&fx, "session.switched")
        .iter()
        .all(|e| e["session"] == A));
    // It changed no session.
    assert_eq!(session_file(&fx, A).unwrap(), a_before);
    // With one current, the words are a message with no id in that intent's log, and need no notice.
    create_with(&fx, Some(B), "search", &["--do-not-make-current"]);
    let words = "Now let us do search.";
    hook(&fx, None, words);
    let o = bare(&fx, &["intent", "use", "search", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(read_as_current(&fx), pair("default", "search"));
    assert_eq!(set_events(&fx).len(), 2);
    assert_eq!(set_events(&fx)[1]["log"], "default/billing");
    // The same words move nothing a second time.
    let o = bare(&fx, &["intent", "use", "billing", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(read_as_current(&fx), pair("default", "search"));
}

#[test]
fn a_switch_with_no_session_id_while_none_is_current_needs_an_answer_after_the_notice() {
    let fx = untouched();
    create_with(&fx, Some(A), "billing", &["--do-not-make-current"]);
    // The first message with no id only mentions the intent while it describes work.
    let first = "the billing page is slow";
    hook(&fx, None, first);
    let o = bare(&fx, &["intent", "use", "billing", "--quote", first]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains(&because(
            "cli.refusal.tie_before_notice",
            &[("intent", "billing")]
        )),
        "{}",
        o.stderr
    );
    assert_eq!(read_as_current(&fx), None);
    assert_eq!(set_events(&fx).len(), 0);
    // An answer after the notice sets it.
    let words = "billing";
    hook(&fx, None, words);
    let o = bare(&fx, &["intent", "use", "billing", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(read_as_current(&fx), pair("default", "billing"));
}

#[test]
fn status_in_a_session_tied_to_nothing_lists_the_open_intents_with_none_current() {
    let fx = untouched();
    create(&fx, B, "billing");
    create(&fx, B, "search");
    hook(&fx, Some(A), "Hello there.");
    let o = bfs(&fx, A, &["status"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains(&t("cli.status.no_space", &[])),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains(&t("cli.status.no_intent_chosen", &[])),
        "{}",
        o.stdout
    );
    for name in ["billing", "search"] {
        assert!(
            o.stdout
                .lines()
                .any(|l| l.contains(name) && l.contains("default")),
            "{name}: {}",
            o.stdout
        );
    }
    let v = bfs(&fx, A, &["status", "--json"]).json();
    assert!(v["space"].is_null() && v["intent"].is_null(), "{v}");
    assert_eq!(v["state"], "none-chosen", "{v}");
    let rows = v["intents"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{v}");
    assert!(
        rows.iter()
            .all(|r| r["current"] == false && r["state"].is_string()),
        "{v}"
    );
}

#[test]
fn status_after_another_session_creates_an_intent_shows_none_chosen_with_no_move_line() {
    let fx = untouched();
    create(&fx, B, "billing");
    hook(&fx, Some(A), "Hello there.");
    assert!(bfs(&fx, A, &["status"]).stdout.contains("billing"));
    create(&fx, B, "search");
    let o = bfs(&fx, A, &["status"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains(&t("cli.status.no_intent_chosen", &[])),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains("search") && o.stdout.contains("billing"),
        "{}",
        o.stdout
    );
    // Nothing marks the new intent as the session's, and no line speaks of a move.
    assert!(!o.stdout.contains("moved"), "{}", o.stdout);
    let f = session_file(&fx, A).unwrap();
    assert_eq!((f.space, f.intent), (None, None));
    let v = bfs(&fx, A, &["status", "--json"]).json();
    assert!(v["intent"].is_null(), "{v}");
}

#[test]
fn status_with_no_session_id_and_no_current_intent_names_the_flag() {
    let fx = untouched();
    let o = bare(&fx, &["status"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout
            .contains(&t("cli.status.no_intent_chosen.no_id", &[])),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout
            .contains(&t("cli.status.no_intent_chosen.no_id.way", &[])),
        "{}",
        o.stdout
    );
    assert!(o.stdout.contains("--intent <name>"), "{}", o.stdout);
    assert!(
        o.stdout
            .lines()
            .any(|l| l.contains("first") && l.contains("default")),
        "{}",
        o.stdout
    );
    assert!(!o.stdout.contains("bf intent use"), "{}", o.stdout);
}

#[test]
fn next_with_no_session_id_is_refused_with_the_flag_step_and_no_intent_use_step() {
    let fx = untouched();
    for args in [&["next"][..], &["gate", "open", "idea"][..]] {
        let o = bare(&fx, args);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.stderr.contains("--intent"), "{}", o.stderr);
        assert!(o.stderr.contains("first (space default)"), "{}", o.stderr);
        assert!(!o.stderr.contains("bf intent use"), "{}", o.stderr);
        assert!(
            o.stderr.contains(&because(
                "cli.refusal.no_intent_chosen.no_id",
                &[("command", args[0]), ("intents", "first (space default)")]
            )),
            "{}",
            o.stderr
        );
    }
}

#[test]
fn a_command_with_no_session_id_and_the_intent_flag_acts_on_that_intent_and_changes_nothing() {
    let fx = untouched();
    let dir = fx.project().state_dir();
    let log = fs::read(fx.root.join("factory/log/events.jsonl")).unwrap();
    let sessions_before = fs::read_dir(dir.join("sessions"))
        .map(|r| r.count())
        .unwrap_or(0);
    let o = bare(&fx, &["status", "--json", "--intent", "first"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["intent"], "first");
    let o = bare(&fx, &["next", "--json", "--intent", "first"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["intent"], "first");
    assert!(!current::file_in(&dir).exists(), "no current intent made");
    let sessions = |d: &std::path::Path| {
        fs::read_dir(d.join("sessions"))
            .map(|r| r.count())
            .unwrap_or(0)
    };
    assert_eq!(sessions(&dir), sessions_before, "no session touched");
    assert_eq!(
        fs::read(fx.root.join("factory/log/events.jsonl")).unwrap(),
        log
    );
    assert_eq!(set_events(&fx).len(), 0);
}

#[test]
fn every_change_of_the_current_intent_writes_one_current_set_event_and_the_flag_writes_none() {
    let fx = untouched();
    let n = |fx: &Fx| set_events(fx).len();
    create(&fx, A, "billing");
    assert_eq!(n(&fx), 1, "a creation");
    create_with(&fx, Some(B), "search", &["--do-not-make-current"]);
    assert_eq!(n(&fx), 1, "the flag");
    let words = "Please go on with search.";
    hook(&fx, None, words);
    assert_eq!(
        bare(&fx, &["intent", "use", "search", "--quote", words]).code,
        0
    );
    assert_eq!(n(&fx), 2, "a switch with no session id");
    let words = "Archive search, it is done.";
    hook(&fx, None, words);
    assert_eq!(
        bare(&fx, &["intent", "archive", "search", "--quote", words]).code,
        0
    );
    assert_eq!(n(&fx), 3, "archiving the current intent");
    // A tie and a move of a session that has an id change nothing there.
    hook(&fx, Some(C), "Hello, what is open?");
    let words = "Work on billing.";
    hook(&fx, Some(C), words);
    let before = n(&fx);
    let o = bfs(&fx, C, &["intent", "use", "billing", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(n(&fx), before);
    // Every event holds the workspace log's scope, never an intent's log, and one per change.
    for p in [("default", "billing"), ("default", "search")] {
        let q = fx.project().with_intent(p.0, p.1).unwrap();
        assert!(events::load_log(&q)
            .unwrap()
            .events
            .iter()
            .all(|e| e["kind"] != "intent.current.set"));
    }
}

#[test]
fn a_script_with_no_session_id_cannot_set_the_current_intent_with_no_words_or_before_the_notice() {
    let fx = untouched();
    create_with(&fx, Some(A), "billing", &["--do-not-make-current"]);
    let log = fs::read(fx.root.join("factory/log/events.jsonl")).unwrap();
    let ws = events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .len();
    // No quote.
    let o = bare(&fx, &["intent", "use", "billing"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(&because(
        "cli.refusal.use_no_id_no_words",
        &[("name", "billing")]
    )));
    // A quote and no recorded message.
    let o = bare(
        &fx,
        &["intent", "use", "billing", "--quote", "billing please"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr
            .contains(&t("decisions.quote_absent.because", &[("message", "")])),
        "the judge refuses a quote that is no message: {}",
        o.stderr
    );
    // A creation with no recorded message.
    let o = bare(
        &fx,
        &[
            "intent",
            "new",
            "search",
            "--quote",
            "Start new work, search.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    // A message with no id written before the notice, while none is current.
    let first = "billing is slow";
    hook(&fx, None, first);
    let ws_after_hook = events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .len();
    let o = bare(&fx, &["intent", "use", "billing", "--quote", first]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(read_as_current(&fx), None);
    assert!(!current::file_in(&fx.project().state_dir()).exists());
    assert_eq!(set_events(&fx).len(), 0);
    assert_eq!(
        events::load_workspace_log(&fx.project())
            .unwrap()
            .events
            .len(),
        ws_after_hook
    );
    assert!(ws_after_hook > ws);
    let _ = log;
}

#[test]
fn doctor_with_no_session_id_and_none_current_prints_none_chosen_no_id() {
    let fx = untouched();
    let o = bare(&fx, &["doctor"]);
    assert!(o.code == 0 || o.code == 2, "{}", o.all());
    assert!(
        o.stdout
            .contains(&t("cli.status.no_intent_chosen.no_id", &[])),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout
            .lines()
            .any(|l| l.contains("first") && l.contains("default")),
        "{}",
        o.stdout
    );
    let first = o.stdout.lines().next().unwrap();
    assert!(
        !first.contains("first"),
        "the context line names no intent: {first}"
    );
    // Also where the session's id is refused and doctor is spared: two variables that differ.
    let o = fx.bf_env(
        &fx.root,
        &["doctor"],
        "",
        &[
            NC,
            ("BF_SESSION", "sess-x"),
            ("CLAUDE_CODE_SESSION_ID", "sess-y"),
        ],
    );
    assert!(
        o.stdout
            .contains(&t("cli.status.no_intent_chosen.no_id", &[])),
        "{}",
        o.all()
    );
}

#[test]
fn the_created_intent_is_marked_as_the_sessions_and_named_current_in_the_list() {
    let fx = untouched();
    create(&fx, A, "billing");
    let j = bfs(&fx, A, &["intent", "list", "--json"]).json();
    let row = j["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "billing")
        .unwrap();
    assert_eq!(
        (&row["current"], &row["workspace_current"]),
        (&json!(true), &json!(true)),
        "{j}"
    );
    let o = bfs(&fx, A, &["intent", "list"]);
    let line = o
        .stdout
        .lines()
        .skip(1)
        .find(|l| l.contains("billing"))
        .unwrap();
    assert!(line.contains(&t("cli.intents.current", &[])), "{line}");
    assert!(
        line.contains(&t("cli.intents.workspace_current", &[])),
        "{line}"
    );
    // A creation that keeps the current intent marks the session's intent and not the workspace's.
    create_with(&fx, Some(B), "search", &["--do-not-make-current"]);
    let j = bfs(&fx, B, &["intent", "list", "--json"]).json();
    let find = |n: &str| {
        j["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == n)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        (
            find("search")["current"].clone(),
            find("search")["workspace_current"].clone()
        ),
        (json!(true), json!(false))
    );
    assert_eq!(
        (
            find("billing")["current"].clone(),
            find("billing")["workspace_current"].clone()
        ),
        (json!(false), json!(true))
    );
}
