//! U-12 (C-2, R-2, R-3, R-7, R-15, R-19, D-18, D-29, S-12, S-13): the registry of spaces and intents,
//! `bf intent` and `bf space`. Every test runs the engine as a child process on a fixture project
//! with a session id from `BF_SESSION`.

use crate::common;
use common::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const SESSION: &str = "sess-reg";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

/// The human's message, recorded by the hook for the session of these tests.
fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = serde_json::json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn new_intent(fx: &Fx, name: &str, words: &str) -> Out {
    say(fx, words);
    bfs(fx, &["intent", "new", name, "--quote", words])
}

fn names(o: &Out) -> Vec<String> {
    o.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}

/// Every file under a folder with its bytes, for a before and after diff.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    fn walk(d: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(rd) = fs::read_dir(d) else { return };
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((p.clone(), fs::read(&p).unwrap()));
            }
        }
    }
    walk(dir, &mut out);
    out
}

fn state_of(fx: &Fx, name: &str) -> String {
    let o = bfs(fx, &["intent", "list", "--all", "--json"]);
    o.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap()["state"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn creating_is_refused_without_quote_with_a_foreign_quote_a_question_a_used_message_or_a_bad_name()
{
    let fx = Fx::new();
    let o = bfs(&fx, &["intent", "new", "alpha"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    say(&fx, "Start the alpha work now.");
    let o = bfs(
        &fx,
        &["intent", "new", "alpha", "--quote", "words nobody wrote"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Should we start alpha?");
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "alpha",
            "--quote",
            "Should we start alpha?",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let told = fx
        .project()
        .state_dir()
        .join(format!("sessions/{SESSION}.json"));
    let place = fs::read_to_string(&told).ok();
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "alpha",
            "--quote",
            "Start the alpha work now.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The same message again is used. The session is put back where it wrote it, so that the engine looks in the
    // log that holds the message.
    match &place {
        Some(t) => fs::write(&told, t).unwrap(),
        None => fs::remove_file(&told).unwrap(),
    }
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "beta",
            "--quote",
            "Start the alpha work now.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let why = bf::strings::t("decisions.quote_used.because", &[]);
    assert!(o.stderr.contains(&why), "{}", o.stderr);
    // A name taken, a reserved name and a name that breaks the rule.
    say(&fx, "Start the work called alpha again.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "alpha",
            "--quote",
            "Start the work called alpha again.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("alpha"), "{}", o.stderr);
    say(&fx, "Start the work called first.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "first",
            "--quote",
            "Start the work called first.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let o = bfs(
        &fx,
        &[
            "intent",
            "new",
            "Bad_Name",
            "--quote",
            "Start the work called first.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
}

/// One message makes one intent. The session works on the new one from then on, whose log does not hold the message.
#[test]
fn a_second_intent_on_one_message_is_refused_and_the_refusal_says_what_the_message_made() {
    let fx = Fx::new();
    let words = "Make two intents, alpha and beta.";
    assert_eq!(new_intent(&fx, "alpha", words).code, 0);
    let again = || bfs(&fx, &["intent", "new", "beta", "--quote", words]);
    let made = "a message decides once. They were taken to create the intent alpha in the space default.";
    let o = again();
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains(made), "{}", o.stderr);
    // The same after another message of the human, and for words that would move the session.
    say(&fx, "How far is it?");
    let o = again();
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(made), "{}", o.stderr);
    let o = bfs(&fx, &["intent", "use", "first", "--quote", words]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains(made), "{}", o.stderr);
    assert_eq!(names(&bfs(&fx, &["intent", "list", "--json"])), vec!["alpha", "first"]);
    // A new message makes the second one.
    assert_eq!(new_intent(&fx, "beta", "Yes, beta too.").code, 0);
}

#[test]
fn words_nobody_used_and_words_of_another_session_keep_their_own_refusal() {
    let fx = Fx::new();
    let words = "Make the intent alpha.";
    assert_eq!(new_intent(&fx, "alpha", words).code, 0);
    let used = bf::strings::t("decisions.quote_used.because", &[]);
    let o = bfs(&fx, &["intent", "new", "beta", "--quote", "words nobody wrote"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.stderr.contains(&used), "{}", o.stderr);
    let args = ["intent", "new", "beta", "--quote", words];
    let o = fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", "sess-other")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.stderr.contains(&used) && !o.stderr.contains("alpha in"), "{}", o.stderr);
    // Words that differ from a free message only in their letters are a wrong copy of that one.
    say(&fx, "make the intent alpha. And beta.");
    let o = bfs(&fx, &args);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!o.stderr.contains(&used), "{}", o.stderr);
}

#[test]
fn a_message_that_a_word_or_a_move_took_is_refused_with_what_it_was_taken_for() {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Make the intent alpha.").code, 0);
    let refused = |words: &str, what: &str| {
        let o = bfs(&fx, &["intent", "new", "beta", "--quote", words]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains(what), "{}", o.stderr);
    };
    say(&fx, "I am away now.");
    let o = bfs(&fx, &["word", "--quote", "I am away now.", "--absent"]);
    assert_eq!(o.code, 0, "{}", o.all());
    refused("I am away now.", "They were recorded with `bf word`: The human is away.");
    say(&fx, "Go to the intent first.");
    let o = bfs(&fx, &["intent", "use", "first", "--quote", "Go to the intent first."]);
    assert_eq!(o.code, 0, "{}", o.all());
    refused("Go to the intent first.", "They were taken to move to the intent first in the space default.");
}

#[test]
fn archiving_leaves_the_files_of_the_other_intent_unchanged_and_unarchiving_brings_it_back() {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    assert_eq!(new_intent(&fx, "beta", "Start the beta work.").code, 0);
    let alpha = fx.root.join("factory/spaces/default/intents/alpha");
    let before = snapshot(&alpha);
    let before_first = snapshot(&fx.root.join("factory/records"));
    say(&fx, "Archive beta, it is given up.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "beta",
            "--quote",
            "Archive beta, it is given up.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(
        o.stdout.contains("nothing of it was deleted"),
        "{}",
        o.stdout
    );
    assert_eq!(snapshot(&alpha), before, "alpha changed");
    assert_eq!(snapshot(&fx.root.join("factory/records")), before_first);
    assert!(fx.root.join("factory/spaces/default/intents/beta").is_dir());
    let l = bfs(&fx, &["intent", "list", "--json"]);
    assert_eq!(names(&l), vec!["alpha", "first"]);
    let all = bfs(&fx, &["intent", "list", "--all", "--json"]);
    assert_eq!(names(&all), vec!["alpha", "beta", "first"]);
    // Work commands of the archived intent are refused with the way back; reads still answer.
    let w = fx.bf_env(
        &fx.root,
        &[
            "--space", "default", "--intent", "beta", "gate", "open", "idea", "--kind", "design",
        ],
        "",
        &[("BF_SESSION", SESSION)],
    );
    assert_eq!(w.code, 2, "{}", w.all());
    assert!(w.stderr.contains("unarchive"), "{}", w.stderr);
    let r = fx.bf_env(
        &fx.root,
        &["--space", "default", "--intent", "beta", "status", "--json"],
        "",
        &[("BF_SESSION", SESSION)],
    );
    assert_eq!(r.code, 0, "{}", r.all());
    // Unarchiving needs the human's words that name it.
    let o = bfs(&fx, &["intent", "unarchive", "beta"]);
    assert_eq!(o.code, 2);
    // The session was tied to nothing when beta was archived: the answer that brings it back is
    // written after the notice came with an earlier message.
    say(&fx, "I would like to go on with something.");
    say(&fx, "Bring back beta please.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "unarchive",
            "beta",
            "--quote",
            "Bring back beta please.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let l = bfs(&fx, &["intent", "list", "--json"]);
    assert_eq!(names(&l), vec!["alpha", "beta", "first"]);
    assert_eq!(state_of(&fx, "beta"), "design");
}

#[test]
fn a_move_to_an_intent_takes_words_that_name_it() {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    // No words: refused, nothing changes.
    let o = bfs(&fx, &["intent", "use", "first"]);
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Go back to the other one.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "use",
            "first",
            "--quote",
            "Go back to the other one.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Go back to first.");
    let o = bfs(
        &fx,
        &["intent", "use", "first", "--quote", "Go back to first."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Left alpha"), "{}", o.stdout);
    let o = bfs(&fx, &["intent", "use", "nothing-here"]);
    assert_eq!(o.code, 2);
}

#[test]
fn a_space_is_created_listed_and_archived_only_when_its_intents_are_archived() {
    let fx = Fx::new();
    say(&fx, "Make a new space called docs.");
    let o = bfs(
        &fx,
        &[
            "space",
            "new",
            "docs",
            "--quote",
            "Make a new space called docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("factory/spaces/docs"), "{}", o.stdout);
    // It moves no session.
    let l = bfs(&fx, &["space", "list", "--json"]);
    let cur: Vec<_> = l.json()["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["current"] == true)
        .map(|r| r["name"].clone())
        .collect();
    assert_eq!(cur, vec![serde_json::json!("default")]);
    // A second space of that name, the default space and a bad name are refused.
    say(&fx, "Make the space docs again.");
    let o = bfs(
        &fx,
        &[
            "space",
            "new",
            "docs",
            "--quote",
            "Make the space docs again.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Archive the default space.");
    let o = bfs(
        &fx,
        &[
            "space",
            "archive",
            "default",
            "--quote",
            "Archive the default space.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    // An intent in the new space blocks archiving until it is archived.
    say(&fx, "Start the manual in space docs.");
    let o = bfs(
        &fx,
        &[
            "--space",
            "docs",
            "intent",
            "new",
            "manual",
            "--quote",
            "Start the manual in space docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    say(&fx, "Archive the space docs.");
    let o = bfs(
        &fx,
        &[
            "space",
            "archive",
            "docs",
            "--quote",
            "Archive the space docs.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("manual"), "{}", o.stderr);
    // The count by state shows in the list.
    let l = bfs(&fx, &["space", "list", "--json"]);
    let docs = l.json()["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "docs")
        .unwrap()
        .clone();
    assert_eq!(docs["design"], 1);
}

#[test]
fn a_space_use_needs_words_with_the_word_space_beside_the_name() {
    let fx = Fx::new();
    say(&fx, "Make a new space called docs.");
    assert_eq!(
        bfs(
            &fx,
            &[
                "space",
                "new",
                "docs",
                "--quote",
                "Make a new space called docs."
            ]
        )
        .code,
        0
    );
    let o = bfs(&fx, &["space", "use", "docs"]);
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Go to docs now.");
    let o = bfs(&fx, &["space", "use", "docs", "--quote", "Go to docs now."]);
    assert_eq!(o.code, 2, "{}", o.all());
    say(&fx, "Go to space docs now.");
    let o = bfs(
        &fx,
        &["space", "use", "docs", "--quote", "Go to space docs now."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("space docs"), "{}", o.stdout);
    let o = bfs(&fx, &["space", "use", "nothing"]);
    assert_eq!(o.code, 2);
}

#[test]
fn the_audit_view_of_an_intent_shows_the_quote_and_message_of_its_creation() {
    let fx = Fx::new();
    assert_eq!(
        new_intent(&fx, "alpha", "Start the alpha work now, thanks.").code,
        0
    );
    let o = bfs(
        &fx,
        &["--space", "default", "--intent", "alpha", "audit", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let s = o.stdout;
    assert!(s.contains("intent.created"), "{s}");
    assert!(s.contains("Start the alpha work now, thanks."), "{s}");
}

// ---- the lists on the fixture of an old project ----

#[test]
fn the_lists_read_the_old_project_as_the_first_intent_of_the_default_space() {
    use crate::old_project::{hash_tree, OldProject};
    let op = OldProject::copy();
    let before = hash_tree(&op.root.join("factory"));
    let o = op.run(&["intent", "list", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert_eq!(v["intents"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["intents"][0]["name"], "first");
    assert_eq!(v["intents"][0]["space"], "default");
    let s = op.run(&["space", "list", "--json"]);
    assert_eq!(s.code, 0, "{}", s.all());
    assert_eq!(s.json()["spaces"].as_array().unwrap().len(), 1);
    assert_eq!(s.json()["spaces"][0]["name"], "default");
    let t = op.run(&["intent", "list"]);
    assert!(t.stdout.contains("first"), "{}", t.stdout);
    assert_eq!(hash_tree(&op.root.join("factory")), before);
}

// ---- states, merged mark, the note, the idea template, the main commit, all spaces ----

// ---- archiving at a quiet point, tokens, archived spaces, all spaces ----

// ---- a workspace with no intent ----

fn no_intent_workspace() -> Fx {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    // The flat first intent is gone: the workspace holds one intent, alpha, in the new layout.
    for d in ["records", "receipts", "evidence", "log"] {
        let _ = fs::remove_dir_all(fx.root.join("factory").join(d));
    }
    fx
}

#[test]
fn with_every_intent_archived_a_session_is_in_no_space_and_a_creation_or_unarchiving_ties_it() {
    let fx = no_intent_workspace();
    // The session of alpha archives it; then it is tied to nothing.
    say(&fx, "Archive alpha, it is given up.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "alpha",
            "--quote",
            "Archive alpha, it is given up.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = bfs(&fx, &["intent", "list"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("space: none"), "{}", o.stdout);
    assert!(o.stdout.contains("1 intents are archived"), "{}", o.stdout);
    let s = bfs(&fx, &["space", "list", "--json"]);
    assert_eq!(s.code, 0, "{}", s.all());
    assert!(s.json()["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["current"] == false));
    // From nothing an archiving of a space or of an intent is refused with steps.
    say(&fx, "Archive the space default.");
    let o = bfs(
        &fx,
        &[
            "space",
            "archive",
            "default",
            "--quote",
            "Archive the space default.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert_four_parts(&o.stderr);
    // The unarchiving on words that name the intent brings it back and ties the session to it.
    say(&fx, "Bring back alpha.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "unarchive",
            "alpha",
            "--quote",
            "Bring back alpha.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("now works on alpha"), "{}", o.stdout);
    let l = bfs(&fx, &["intent", "list", "--json"]);
    assert_eq!(names(&l), vec!["alpha"]);
    assert_eq!(l.json()["intents"][0]["current"], true);
}

#[test]
fn a_creation_from_a_session_tied_to_nothing_works_and_moves_it() {
    let fx = no_intent_workspace();
    say(&fx, "Archive alpha, it is given up.");
    assert_eq!(
        bfs(
            &fx,
            &[
                "intent",
                "archive",
                "alpha",
                "--quote",
                "Archive alpha, it is given up."
            ]
        )
        .code,
        0
    );
    let _ = bfs(&fx, &["intent", "list"]);
    say(&fx, "Start the beta work.");
    let o = bfs(
        &fx,
        &["intent", "new", "beta", "--quote", "Start the beta work."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("now works on beta"), "{}", o.stdout);
}

#[test]
fn a_run_of_the_old_flow_is_shown_with_its_state_and_is_not_named_as_work_left_out() {
    let fx = Fx::new().old_run();
    let o = bfs(&fx, &["intent", "list"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let state = bf::strings::t("cli.intent.state.old", &[]);
    assert!(!state.is_empty() && o.stdout.contains(&state), "{}", o.all());
    let o = new_intent(&fx, "alpha", "Start the alpha work now.");
    assert_eq!(o.code, 0, "{}", o.all());
    let out = bf::strings::t("cli.intents.created.not_included", &[]);
    assert!(!o.stdout.contains(&out), "{}", o.all());
}

/// The settings of a new space come from the default space's file as it is now, and a note on a retired key goes
/// with the key, whatever a copy that an engine of before took as accepted still says.
#[test]
fn a_new_space_and_the_notes_read_the_policy_file_as_it_is_now() {
    let fx = Fx::new();
    let p = fx.project();
    let file = fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&file).unwrap();
    let old = text.replace("[exec]", "[exec]\ncompile_cache = \"\"");
    assert_ne!(old, text);
    fs::write(p.accepted_policy_path(), &old).unwrap();
    fs::write(&file, &old).unwrap();
    assert_eq!(bf::context::policy_notes::notes(&p).len(), 1);
    let ask = text.replace("sync = \"auto\"", "sync = \"ask\"");
    assert_ne!(ask, text);
    fs::write(&file, &ask).unwrap();
    assert!(bf::context::policy_notes::notes(&p).is_empty());
    let words = "Make a new space called docs.";
    say(&fx, words);
    let o = bfs(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let made = fs::read_to_string(fx.root.join("factory/spaces/docs/policy.toml")).unwrap();
    assert!(made.contains("sync = \"ask\""), "{made}");
}
