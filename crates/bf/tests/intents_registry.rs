//! U-12 (C-2, R-2, R-3, R-7, R-15, R-19, D-18, D-29, S-12, S-13): the registry of spaces and intents,
//! `bf intent` and `bf space`. Every test runs the engine as a child process on a fixture project
//! with a session id from `BF_SESSION`.

mod common;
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
fn a_project_of_today_lists_its_first_intent_in_the_default_space() {
    let fx = Fx::new();
    let o = bfs(&fx, &["intent", "list", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(names(&o), vec!["first"]);
    assert_eq!(o.json()["intents"][0]["space"], "default");
    assert_eq!(o.json()["intents"][0]["state"], "design");
    assert_eq!(o.json()["intents"][0]["merged"], false);
    let s = bfs(&fx, &["space", "list", "--json"]);
    assert_eq!(s.code, 0, "{}", s.all());
    assert_eq!(s.json()["spaces"][0]["name"], "default");
    assert_eq!(s.json()["spaces"][0]["design"], 1);
    assert_eq!(s.json()["spaces"][0]["spend_known"], false);
    let t = bfs(&fx, &["intent", "list"]);
    assert!(t.stdout.contains("first"), "{}", t.stdout);
}

#[test]
fn creating_an_intent_takes_the_quote_writes_a_head_of_zero_and_moves_the_session() {
    let fx = Fx::new();
    // A creation with no session writes the head and moves nobody.
    say(&fx, "Please also start the work called ledger.");
    let l = fx.bf(&[
        "intent",
        "new",
        "ledger",
        "--quote",
        "Please also start the work called ledger.",
    ]);
    assert_eq!(l.code, 0, "{}", l.all());
    let h = fx.state_dir().join("intents/default/ledger/head.json");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(h).unwrap()).unwrap();
    // The head counts the one event that gave the intent its space's default check settings (R-18),
    // which the fixture has decided; nothing else is in the log at creation.
    let log = fs::read_to_string(
        fx.root
            .join("factory/spaces/default/intents/ledger/log/events.jsonl"),
    )
    .unwrap();
    let kinds: Vec<String> = log
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(kinds, vec!["checks.inherited".to_string()]);
    assert_eq!(v["count"], 1);
    let o = new_intent(&fx, "billing", "Please start a new piece of work, billing.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("billing"), "{}", o.stdout);
    assert!(o.stdout.contains("Words: Please start a new piece of work"));
    // The head lies in the state folder with a count of zero.
    // The workspace log holds the event with the quote and the whole message.
    let ws = fs::read_to_string(fx.root.join("factory/spaces/log/events.jsonl")).unwrap();
    assert!(ws.contains("intent.created"), "{ws}");
    assert!(ws.contains("Please start a new piece of work, billing."));
    // The session works on the new intent, which is in design.
    let l = bfs(&fx, &["intent", "list", "--json"]);
    assert_eq!(names(&l), vec!["billing", "first", "ledger"]);
    let cur: Vec<_> = l.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["current"] == true)
        .map(|r| r["name"].clone())
        .collect();
    assert_eq!(cur, vec![serde_json::json!("billing")]);
    assert_eq!(state_of(&fx, "billing"), "design");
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
    // The same message again is used.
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
            "--space", "default", "--intent", "beta", "gate", "open", "idea",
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
    // written after the notice came with an earlier message (A-54).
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

fn build_all(fx: &Fx) {
    fx.build_unit(
        "U-1",
        "src/hello.txt",
        "X-1",
        &["test", "-f", "src/hello.txt"],
    );
    fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
    fx.must_in(
        &fx.work("K-1"),
        &[
            "evidence",
            "run",
            "X-3",
            "--",
            "ls",
            "src/hello.txt",
            "src/bye.txt",
        ],
    );
    fx.must(&["checkpoint", "close", "K-1"]);
}

fn first_row(fx: &Fx) -> serde_json::Value {
    fx.must(&["intent", "list", "--all", "--json"]).json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "first")
        .unwrap()
        .clone()
}

#[test]
fn a_test_run_ends_complete_and_not_merged_and_a_new_run_on_it_is_refused() {
    let fx = Fx::new();
    fx.tiny();
    assert_eq!(first_row(&fx)["state"], "design");
    fx.start_test_run();
    assert_eq!(first_row(&fx)["state"], "building");
    build_all(&fx);
    // Every checkpoint is closed, but a run is still active: building.
    assert_eq!(first_row(&fx)["state"], "building");
    fx.must(&["run", "stop"]);
    let r = first_row(&fx);
    assert_eq!(r["state"], "complete");
    assert_eq!(r["merged"], false);
    let o = fx.refused(&["run", "start"]);
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("new intent"), "{}", o.stderr);
    // The idea template of the space, the main commit and the note of unmerged work.
    let tdir = fx.root.join("factory/spaces/default/templates");
    fs::create_dir_all(&tdir).unwrap();
    fs::write(tdir.join("idea.md"), "# The idea\n\nWhat and why.\n").unwrap();
    say(&fx, "Start the alpha work now.");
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
    assert!(
        o.stdout.contains("first"),
        "the note names first: {}",
        o.stdout
    );
    assert!(o.stdout.contains("not in the new one"), "{}", o.stdout);
    let idea = fx.root.join("factory/spaces/default/intents/alpha/idea.md");
    assert_eq!(
        fs::read_to_string(idea).unwrap(),
        "# The idea\n\nWhat and why.\n"
    );
    let ws = fs::read_to_string(fx.root.join("factory/spaces/log/events.jsonl")).unwrap();
    let ev: serde_json::Value = ws
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|e| e["kind"] == "intent.created")
        .unwrap();
    let main = git(&fx.root, &["rev-parse", "main"]);
    assert_eq!(ev["main"]["code"].as_str().unwrap(), main.trim());
}

#[test]
fn a_merged_checkpoint_marks_the_intent_merged() {
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    fx.must(&["gate", "open", "plan"]);
    fx.human("approved");
    fx.must(&["gate", "approve", "plan", "--quote", "approved"]);
    build_all(&fx);
    fx.merge_checkpoint("K-1");
    fx.must(&["run", "stop"]);
    let r = first_row(&fx);
    assert_eq!(r["state"], "complete");
    assert_eq!(r["merged"], true);
}

// ---- archiving at a quiet point, tokens, archived spaces, all spaces ----

#[test]
fn an_archive_is_refused_while_a_unit_is_in_flight_and_names_it() {
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    fx.must(&["gate", "open", "plan"]);
    fx.human("approved");
    fx.must(&["gate", "approve", "plan", "--quote", "approved"]);
    fx.must(&["unit", "start", "U-1"]);
    say(&fx, "Archive first, we stop here.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "first",
            "--quote",
            "Archive first, we stop here.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("U-1"), "{}", o.stderr);
}

#[test]
fn a_token_of_an_archived_intent_is_gone_after_it_is_unarchived() {
    let fx = Fx::new();
    assert_eq!(new_intent(&fx, "alpha", "Start the alpha work.").code, 0);
    let tokens = fx.state_dir().join("intents/default/alpha/tokens.json");
    fs::write(&tokens, r#"{"U-1:builder":"abc"}"#).unwrap();
    say(&fx, "Archive alpha for now.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "alpha",
            "--quote",
            "Archive alpha for now.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fs::read_to_string(&tokens).unwrap().trim(), "{}");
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
    assert_eq!(fs::read_to_string(&tokens).unwrap().trim(), "{}");
}

#[test]
fn an_archived_space_leaves_the_list_takes_no_intent_and_comes_back_with_its_intents_archived() {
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
    // All spaces: a column with the space and one group each.
    let all = bfs(&fx, &["intent", "list", "--all-spaces"]);
    assert!(
        all.stdout.contains("docs") && all.stdout.contains("manual"),
        "{}",
        all.stdout
    );
    assert!(all.stdout.contains("first"), "{}", all.stdout);
    let j = bfs(&fx, &["intent", "list", "--all-spaces", "--json"]);
    assert_eq!(names(&j), vec!["first", "manual"]);
    // The session works on manual; archive it, then the space, from a session tied to default.
    say(&fx, "Archive manual please.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "archive",
            "manual",
            "--quote",
            "Archive manual please.",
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
    assert_eq!(o.code, 0, "{}", o.all());
    let l = bfs(&fx, &["space", "list", "--json"]);
    assert!(l.json()["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["name"] != "docs"));
    let l = bfs(&fx, &["space", "list", "--all"]);
    assert!(
        l.stdout.contains("docs") && l.stdout.contains("archived"),
        "{}",
        l.stdout
    );
    // No intent is created in it; the refusal names the way back.
    say(&fx, "Start the guide in space docs.");
    let o = bfs(
        &fx,
        &[
            "--space",
            "docs",
            "intent",
            "new",
            "guide",
            "--quote",
            "Start the guide in space docs.",
        ],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("unarchive"), "{}", o.stderr);
    say(&fx, "Bring back the space docs.");
    let o = bfs(
        &fx,
        &[
            "space",
            "unarchive",
            "docs",
            "--quote",
            "Bring back the space docs.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("still archived"), "{}", o.stdout);
    let all = bfs(&fx, &["intent", "list", "--all-spaces", "--all", "--json"]);
    let m = all.json()["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "manual")
        .unwrap()
        .clone();
    assert_eq!(m["archived"], true);
    say(&fx, "Bring back manual.");
    let o = bfs(
        &fx,
        &[
            "intent",
            "unarchive",
            "manual",
            "--quote",
            "Bring back manual.",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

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
