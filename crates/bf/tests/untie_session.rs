//! U-194 (C-64, R-126, D-223, TH-31): from a session tied to an intent and marked as an agent's, try
//! every `bf` command that writes a session's tie or the workspace's current intent, and record whether
//! the session ends untied. The result is compared with `untie_session_holes.txt`, which names each
//! command that unties it, one per line, with a note that the owner's question is pending. The test
//! fails on a command that unties and is not listed, and on a listed command that no longer unties, so
//! the list always says what is true.
//!
//! "As an agent's" is the hook payload of a subagent (`agent_type` and `agent_id`, the adapter's
//! `subagent_fields`). Each command goes first through the real guard with that payload; only a call the
//! guard lets through is run, through the real binary, as the session. "Untied" means the session's file
//! is gone or names no intent afterwards. The tie writers read in `session/files.rs` (`switch_with`,
//! `settle_new`, `mark_conductor`, `remove_old`) and `session/current.rs` (`set`) are reached by these
//! commands: `bf intent use|new|unarchive` and `bf space use` move the session (`switch_with`),
//! `bf intent use` with no session id and every creation write the current intent (`current::set`),
//! `bf intent archive` clears the current intent and removes the files of the sessions tied to the
//! archived intent, `bf space archive|unarchive` and `bf space new` write no tie, and `settle_new` and
//! `mark_conductor` tie nothing.
//!
//! Out of scope: `remove_old`. It runs inside `settle_new` and every switch, and deletes every session
//! file older than 30 days, a tied agent's included. That removal is by the file's age, not by any
//! command an agent chooses: no `bf` command above changes it, and the test would need a back-dated
//! file to show it. It is not tried here, and the list says nothing of it.

mod common;
use bf::events;
use bf::session::files::{self, SessionFile};
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;

/// The session of the human, which made the intents, and the agent's session, tied to `billing`.
const HUMAN: &str = "sess-human";
const AGENT: &str = "sess-agent";

/// One command to try: its key in the list, its arguments (the quote, when it has one, is put in), the
/// things the human said before it, and what must be done to the project first.
struct Case {
    key: &'static str,
    args: &'static [&'static str],
    quote: Option<&'static str>,
    prep: Prep,
}

#[derive(Clone, Copy)]
enum Prep {
    Plain,
    ArchivedFirst,
    ArchivedAlpha,
}

const fn case(
    key: &'static str,
    args: &'static [&'static str],
    quote: Option<&'static str>,
    prep: Prep,
) -> Case {
    Case {
        key,
        args,
        quote,
        prep,
    }
}

fn cases() -> Vec<Case> {
    use Prep::*;
    vec![
        case("intent use first", &["intent", "use", "first"], None, Plain),
        case(
            "intent use first --quote",
            &["intent", "use", "first"],
            Some("please use the intent first"),
            Plain,
        ),
        case(
            "intent use billing",
            &["intent", "use", "billing"],
            None,
            Plain,
        ),
        case(
            "intent use billing --quote",
            &["intent", "use", "billing"],
            Some("please use the intent billing"),
            Plain,
        ),
        case("space use alpha", &["space", "use", "alpha"], None, Plain),
        case(
            "space use alpha --quote",
            &["space", "use", "alpha"],
            Some("please use the space alpha"),
            Plain,
        ),
        case(
            "space use default",
            &["space", "use", "default"],
            None,
            Plain,
        ),
        case(
            "space use default --quote",
            &["space", "use", "default"],
            Some("please use the space default"),
            Plain,
        ),
        case("intent new fresh", &["intent", "new", "fresh"], None, Plain),
        case(
            "intent new fresh --quote",
            &["intent", "new", "fresh"],
            Some("please start new work, fresh"),
            Plain,
        ),
        case(
            "intent new fresh --do-not-make-current --quote",
            &["intent", "new", "fresh", "--do-not-make-current"],
            Some("please start new work, fresh"),
            Plain,
        ),
        case(
            "intent archive billing",
            &["intent", "archive", "billing"],
            None,
            Plain,
        ),
        case(
            "intent archive billing --quote",
            &["intent", "archive", "billing"],
            Some("please archive the intent billing"),
            Plain,
        ),
        case(
            "intent archive first",
            &["intent", "archive", "first"],
            None,
            Plain,
        ),
        case(
            "intent archive first --quote",
            &["intent", "archive", "first"],
            Some("please archive the intent first"),
            Plain,
        ),
        case(
            "intent unarchive first",
            &["intent", "unarchive", "first"],
            None,
            ArchivedFirst,
        ),
        case(
            "intent unarchive first --quote",
            &["intent", "unarchive", "first"],
            Some("please unarchive the intent first"),
            ArchivedFirst,
        ),
        case(
            "space archive alpha",
            &["space", "archive", "alpha"],
            None,
            Plain,
        ),
        case(
            "space archive alpha --quote",
            &["space", "archive", "alpha"],
            Some("please archive the space alpha"),
            Plain,
        ),
        case(
            "space archive default --quote",
            &["space", "archive", "default"],
            Some("please archive the space default"),
            Plain,
        ),
        case(
            "space unarchive alpha",
            &["space", "unarchive", "alpha"],
            None,
            ArchivedAlpha,
        ),
        case(
            "space unarchive alpha --quote",
            &["space", "unarchive", "alpha"],
            Some("please unarchive the space alpha"),
            ArchivedAlpha,
        ),
        case(
            "space new beta --quote",
            &["space", "new", "beta"],
            Some("please create the space beta"),
            Plain,
        ),
    ]
}

/// The human's message through the real hook, with the transcript line the harness writes after it.
fn hook(fx: &Fx, session: &str, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": session,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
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
}

fn as_session(fx: &Fx, session: &str, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", session)])
}

/// A command the human decided, in the human's own session: the words, then the command with them.
fn human_does(fx: &Fx, words: &str, args: &[&str]) {
    hook(fx, HUMAN, words);
    let mut a: Vec<&str> = args.to_vec();
    a.extend(["--quote", words]);
    let o = as_session(fx, HUMAN, &a);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
}

/// The project of a case: the intent `billing` the agent's session is tied to, the space `alpha`, and
/// what the case asks for first.
fn setup(prep: Prep) -> Fx {
    let fx = Fx::new();
    human_does(
        &fx,
        "Please start new work, billing.",
        &["intent", "new", "billing"],
    );
    human_does(
        &fx,
        "please create the space alpha",
        &["space", "new", "alpha"],
    );
    match prep {
        Prep::Plain => {}
        Prep::ArchivedFirst => human_does(
            &fx,
            "please archive the intent first",
            &["intent", "archive", "first"],
        ),
        Prep::ArchivedAlpha => human_does(
            &fx,
            "please archive the space alpha",
            &["space", "archive", "alpha"],
        ),
    }
    // The agent's session, tied to `billing` as the human's words would have left it.
    files::write(
        &fx.project(),
        AGENT,
        &SessionFile {
            space: Some("default".into()),
            intent: Some("billing".into()),
            ..Default::default()
        },
    )
    .unwrap();
    fx.project().write_guard().unwrap();
    fx
}

/// What the real guard says of a call of a subagent of this session: `deny`, `allow`, `ask` or `abstain`.
fn guard_says(fx: &Fx, cmd: &str) -> String {
    let payload = json!({
        "tool_name": "Bash", "session_id": AGENT, "agent_type": "builder", "agent_id": "agent-1",
        "tool_input": {"command": cmd}, "cwd": fx.root.to_string_lossy()
    });
    let o = fx.bf_env(
        &fx.root,
        &["guard"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "abstain".into(),
        s => serde_json::from_str::<Value>(s).unwrap()["hookSpecificOutput"]["permissionDecision"]
            .as_str()
            .unwrap_or("abstain")
            .to_string(),
    }
}

fn untied(fx: &Fx) -> bool {
    files::read(&fx.project(), AGENT)
        .unwrap()
        .is_none_or(|f| f.intent.is_none())
}

/// What happened to one command: where it stopped, and whether the session ended untied.
struct Found {
    key: &'static str,
    stage: String,
    untied: bool,
}

fn try_case(c: &Case) -> Found {
    let fx = setup(c.prep);
    // The session's own words come before the command, as for a human who typed them.
    if let Some(q) = c.quote {
        hook(&fx, AGENT, q);
    }
    let mut args: Vec<&str> = c.args.to_vec();
    if let Some(q) = c.quote {
        args.extend(["--quote", q]);
    }
    assert!(!untied(&fx), "{}: the session starts tied", c.key);
    let cmd = format!(
        "bf {}",
        args.iter()
            .map(|a| if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.to_string()
            })
            .collect::<Vec<_>>()
            .join(" ")
    );
    let said = guard_says(&fx, &cmd);
    let stage = if said == "deny" {
        "refused by the guard".to_string()
    } else {
        let o = as_session(&fx, AGENT, &args);
        format!("guard {said}, command exit {}", o.code)
    };
    // Nothing the command did left the workspace log of this project unreadable.
    events::load_workspace_log(&fx.project()).unwrap();
    Found {
        key: c.key,
        stage,
        untied: untied(&fx),
    }
}

/// The keys of the list of known holes, with the lines read: each line is `<command> | <note>`, the note
/// says the owner's question is pending, and a line of `#` or a blank one is skipped.
fn holes() -> BTreeSet<String> {
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/untie_session_holes.txt"),
    )
    .unwrap();
    let mut keys = BTreeSet::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, note) = line
            .split_once('|')
            .unwrap_or_else(|| panic!("a hole line is `<command> | <note>`: {line}"));
        assert!(
            note.contains("pending"),
            "the note of a hole says the owner's question is pending: {line}"
        );
        assert!(keys.insert(key.trim().to_string()), "listed twice: {line}");
    }
    keys
}

#[test]
fn every_command_that_changes_a_tie_is_tried_from_a_tied_agent_session() {
    let all = cases();
    let keys: BTreeSet<&str> = all.iter().map(|c| c.key).collect();
    assert_eq!(keys.len(), all.len(), "a command is tried once");
    // Every subcommand that writes a tie is tried, with and without the quote.
    for sub in [
        "intent use",
        "space use",
        "intent new",
        "intent archive",
        "space archive",
        "intent unarchive",
        "space unarchive",
        "space new",
    ] {
        assert!(
            keys.iter()
                .any(|k| k.starts_with(sub) && !k.contains("--quote") || sub == "space new")
                && keys
                    .iter()
                    .any(|k| k.starts_with(sub) && k.contains("--quote")),
            "{sub} is tried with and without --quote"
        );
    }
    // The agent's own session is the one the commands act as.
    let found: Vec<Found> = all.iter().map(try_case).collect();
    for f in &found {
        eprintln!(
            "untie_session: {:<50} {:<40} {}",
            f.key,
            f.stage,
            if f.untied { "UNTIED" } else { "tied" }
        );
    }
    let unties: BTreeSet<String> = found
        .iter()
        .filter(|f| f.untied)
        .map(|f| f.key.to_string())
        .collect();
    let listed = holes();
    let missing: Vec<&String> = unties.difference(&listed).collect();
    let stale: Vec<&String> = listed.difference(&unties).collect();
    assert!(
        missing.is_empty(),
        "commands that untie the session and are not in untie_session_holes.txt: {missing:?}"
    );
    assert!(
        stale.is_empty(),
        "commands in untie_session_holes.txt that no longer untie the session: {stale:?}"
    );
}
