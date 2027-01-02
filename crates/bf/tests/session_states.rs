//! What the panel reads of each session: the ledger and the state files as data, the mark that says a text changed, the
//! tie for reading that grants nothing, and the one reminder for each text.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const WORKER: &str = "worker-1";

/// A workspace with two open intents, and a job in the first.
fn workspace() -> TwoIntents {
    let w = TwoIntents::new();
    put(&w, "jobs/map", "# The seat map\nfor: a builder\nbranch: map\n\nDraw it.\n");
    w
}

fn at(w: &TwoIntents, rel: &str) -> PathBuf {
    w.root.join("factory/spaces/default/intents/alpha").join(rel)
}

fn put(w: &TwoIntents, rel: &str, text: &str) {
    let path = at(w, rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn by(w: &TwoIntents, session: &str, args: &[&str]) -> Out {
    w.bf_env(args, &[("CLAUDE_CODE_SESSION_ID", session)])
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

fn panel(w: &TwoIntents, session: &str, words: &[&str]) -> Value {
    ok(by(w, session, &[words, &["--json", "--panel"]].concat())).json()
}

fn ledger(w: &TwoIntents) -> Value {
    ok(w.bf_env(&["ledger", "--intent", "alpha", "--json"], &[])).json()
}

fn hook(w: &TwoIntents, event: &str, more: Value) -> Value {
    let mut payload = json!({"session_id": WORKER, "cwd": w.root.to_string_lossy()});
    for (k, v) in more.as_object().unwrap() {
        payload[k] = v.clone();
    }
    let o = ok(w.bf_stdin(&["hook", event], &payload.to_string()));
    serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
}

/// The end of a turn, which is never turned back, and the start of the next one with what it says of the state.
fn next(w: &TwoIntents) -> String {
    let end = hook(w, "stop", json!({}));
    assert_ne!(end["decision"], "block", "{end}");
    let start = hook(w, "prompt", json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    let said = start["hookSpecificOutput"]["additionalContext"].as_str().unwrap_or("").to_string();
    let lines = said.lines().filter(|l| l.contains("still says what it said") || l.contains("does not say so"));
    lines.collect::<Vec<_>>().join("\n")
}

fn edits(w: &TwoIntents, file: &Path) {
    hook(w, "post-tool", json!({"tool_name": "Edit", "tool_input": {"file_path": file.to_string_lossy()}}));
}

fn runs(w: &TwoIntents, command: &str) {
    hook(w, "post-tool", json!({"tool_name": "Bash", "tool_input": {"command": command}}));
}

/// The worker writes the state of the job with a file tool.
fn says(w: &TwoIntents, text: &str) {
    put(w, "states/map", text);
    edits(w, &at(w, "states/map"));
}

#[test]
fn a_line_with_no_known_form_stands_as_written_in_the_data() {
    let w = workspace();
    put(&w, "ledger.md", "# Hall\nnow: Comparing.\n\nA loose sentence.\n\n## Open\n- Q-1 | half an item\n- Which one?\n  waits: you\n");
    let v = ledger(&w);
    assert_eq!(v["title"], "Hall");
    assert_eq!(v["head"], json!([["now", "Comparing."]]));
    let loose = &v["sections"][0]["groups"][0]["items"][0];
    assert_eq!((&loose["sentence"], &loose["as_written"]), (&json!("A loose sentence."), &json!(true)));
    let items = &v["sections"][1]["groups"][0]["items"];
    assert_eq!(items[0]["sentence"], "Q-1 | half an item");
    // A plain sentence that waits for the human is on their list, with no id in front.
    assert_eq!(v["engine"]["waiting"], json!(["Which one?"]), "{}", v["engine"]);
}

#[test]
fn a_letter_in_another_encoding_hides_nothing() {
    let w = workspace();
    fs::write(at(&w, "ledger.md"), b"# Caf\xe9\n\n- One.\n").unwrap();
    let v = ledger(&w);
    assert!(v["title"].as_str().unwrap().starts_with("Caf"), "{v}");
    assert_eq!(v["sections"][0]["groups"][0]["items"][0]["sentence"], "One.");
}

#[test]
fn the_data_holds_every_job_with_its_hand_back_and_its_state() {
    let w = workspace();
    put(&w, "jobs/done", "# Sign in\nstate: closed\n");
    put(&w, "handbacks/done", "state: done\nat: 2026-05-04T10:00:00Z\nwaits: a reader\n");
    put(&w, "states/map", "# Map\nnow: Drawing.\n- The ground floor.\n  state: done\n");
    put(&w, "states/nobody", "now: Lost.\n");
    let v = ledger(&w);
    let jobs = v["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2, "{v}");
    let (done, map) = (&jobs[0], &jobs[1]);
    assert_eq!((&done["title"], &done["open"]), (&json!("Sign in"), &json!(false)));
    assert_eq!(done["handback"], json!({"state": "done", "at": "2026-05-04T10:00:00Z", "waits": "a reader"}));
    assert!(done["state"].is_null() && map["handback"].is_null());
    assert_eq!((&map["for"], &map["branch"]), (&json!("a builder"), &json!("map")));
    assert!(map["read"].is_null(), "no session read it yet");
    assert_eq!(map["state"]["head"], json!([["now", "Drawing."]]));
    assert_eq!(map["state"]["worked_after"], false);
    assert!(map["state"]["written"].is_string());
    assert_eq!(v["states_without_job"][0]["name"], "nobody");
    ok(by(&w, WORKER, &["job", "show", "map", "--intent", "alpha"]));
    assert!(ledger(&w)["jobs"][1]["read"].is_string());
}

#[test]
fn the_time_of_a_text_is_that_of_its_commit_and_not_of_the_copy() {
    let w = workspace();
    put(&w, "states/map", "now: Drawing.\n");
    git(&w.root, &["add", "-A", "factory"]);
    let old = ["-c", "user.name=a", "-c", "user.email=a@example.org", "commit", "-qm", "x"];
    let out = std::process::Command::new("git").args(old).current_dir(&w.root)
        .env("GIT_COMMITTER_DATE", "2026-05-04T10:00:00Z").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let written = || ledger(&w)["jobs"][0]["state"]["written"].as_str().unwrap().to_string();
    assert_eq!(written(), "2026-05-04T10:00:00Z");
    put(&w, "states/map", "now: Testing.\n");
    assert!(written().as_str() > "2026-05-05", "an edit counts at its own time");
}

#[test]
fn the_mark_of_the_status_changes_with_each_text_and_only_then() {
    let w = workspace();
    let mark = || ok(w.bf_env(&["status", "--intent", "alpha", "--json"], &[])).json()["texts"].clone();
    let mut last = mark();
    assert_eq!(mark(), last);
    for rel in ["ledger.md", "jobs/map", "handbacks/map", "states/map"] {
        put(&w, rel, "# New\n");
        let now = mark();
        assert_ne!(now, last, "{rel}");
        last = now;
    }
}

#[test]
fn a_job_or_an_intent_named_once_ties_the_panels_reads() {
    let w = workspace();
    let none = panel(&w, WORKER, &["status"]);
    assert!(none["intent"].is_null() && none["open_intents"].is_array(), "{none}");
    ok(by(&w, WORKER, &["job", "show", "map", "--intent", "alpha"]));
    for words in [&["status"][..], &["progress"], &["waiting"], &["ledger"], &["cleanup", "list"]] {
        assert_eq!(panel(&w, WORKER, words)["intent"], "alpha", "{words:?}");
    }
    assert_eq!(panel(&w, WORKER, &["ledger"])["session"], json!({"job": null, "own": false}), "it only looked");
    says(&w, "now: Drawing.\n");
    assert_eq!(panel(&w, WORKER, &["ledger"])["session"], json!({"job": "map", "own": false}));
    // A command that names another intent moves the tie and leaves the job where it is.
    ok(by(&w, WORKER, &["next", "--intent", "beta"]));
    let moved = panel(&w, WORKER, &["ledger"]);
    assert_eq!((&moved["intent"], &moved["session"]["job"]), (&json!("beta"), &Value::Null));
    ok(by(&w, WORKER, &["next", "--intent", "alpha"]));
    assert_eq!(panel(&w, WORKER, &["ledger"])["session"]["job"], "map");
    // Another session is tied to nothing by it.
    assert!(panel(&w, "another", &["status"])["intent"].is_null());
}

#[test]
fn the_tie_for_reading_grants_nothing() {
    let w = workspace();
    ok(by(&w, WORKER, &["job", "show", "map", "--intent", "alpha"]));
    let commands: [&[&str]; 14] = [
        &["gate", "open", "design", "--kind", "design"],
        &["gate", "approve", "design", "--quote", "Yes."],
        &["gate", "list"],
        &["word", "--quote", "Yes."],
        &["word", "--absent"],
        &["verdict", "give", "P-1", "--kind", "fix"],
        &["change", "file", "P-1", "--undo", "x", "--redo-cost", "y"],
        &["decision", "add", "--note", "--what", "x"],
        &["verify", "start"],
        &["cleanup", "add", "other", "x", "--why", "y"],
        &["job", "handback", "map"],
        &["next"],
        &["status"],
        &["ledger"],
    ];
    let log = at(&w, "log/events.jsonl");
    let before = fs::read(&log).unwrap();
    for words in commands {
        let as_ever = by(&w, "never-tied", words);
        // With the panel's flag too: it is for the reads alone, and for those only as data.
        let is_read = matches!(words, ["status"] | ["ledger"]);
        for more in [&[][..], &["--panel"]] {
            if !more.is_empty() && !is_read {
                let o = by(&w, WORKER, &[words, more].concat());
                assert!(o.code == 2 && o.all().contains("no option"), "{words:?}: {}", o.all());
                continue;
            }
            let tied = by(&w, WORKER, &[words, more].concat());
            assert_eq!((tied.code, tied.all()), (as_ever.code, as_ever.all()), "{words:?} {more:?}");
            assert!(!tied.all().contains("intent: alpha"), "{words:?} {more:?}: {}", tied.all());
        }
    }
    assert_eq!(fs::read(&log).unwrap(), before, "nothing was written to the intent");
    let p = w.project("default", "alpha");
    let own = bf::session::files::read(&p, WORKER).unwrap();
    assert!(own.is_none_or(|f| f.intent.is_none()), "the session's own tie is untouched");
}

#[test]
fn the_sessions_own_tie_wins_and_a_gone_intent_ties_nobody() {
    let w = workspace();
    ok(by(&w, WORKER, &["job", "show", "map", "--intent", "alpha"]));
    let p = w.project("default", "beta");
    let own = bf::session::files::SessionFile {
        space: Some("default".into()),
        intent: Some("beta".into()),
        ..Default::default()
    };
    bf::session::files::write(&p, WORKER, &own).unwrap();
    let v = panel(&w, WORKER, &["ledger"]);
    assert_eq!((&v["intent"], &v["session"]), (&json!("beta"), &json!({"job": null, "own": true})));
    let tie = w.root.join(".bf/reading").join("lost.json");
    fs::write(tie, r#"{"space":"default","intent":"gone"}"#).unwrap();
    assert!(panel(&w, "lost", &["status"])["intent"].is_null());
}

#[test]
fn a_session_hears_once_when_it_worked_for_two_turns_and_its_state_stayed_the_same() {
    let w = workspace();
    let code = w.root.join("main.txt");
    says(&w, "now: Reading the job.\n");
    edits(&w, &code);
    assert_eq!(next(&w), "", "the state was written in this turn");
    assert_eq!(next(&w), "", "a turn without work");
    edits(&w, &code);
    assert_eq!(ledger(&w)["jobs"][0]["state"]["worked_after"], false);
    assert_eq!(next(&w), "", "one turn with work");
    assert_eq!(ledger(&w)["jobs"][0]["state"]["worked_after"], true);
    runs(&w, "cd app && git commit -qm x");
    let said = next(&w);
    assert!(said.contains("If you are the one working on the job map"), "{said}");
    assert!(said.contains("intents/alpha/states/map"), "{said}");
    edits(&w, &code);
    assert_eq!(next(&w), "", "once for the same text");
    // A new text, also one that the shell wrote, begins the count again.
    put(&w, "states/map", "now: Testing.\n");
    assert_eq!(ledger(&w)["jobs"][0]["state"]["worked_after"], false);
    edits(&w, &code);
    assert_eq!(next(&w), "");
    edits(&w, &code);
    assert_eq!(next(&w), "");
    edits(&w, &code);
    assert!(next(&w).contains("states/map"));
}

#[test]
fn an_end_that_was_turned_back_counts_once() {
    let w = workspace();
    says(&w, "now: Drawing.\n");
    next(&w);
    let code = w.root.join("main.txt");
    edits(&w, &code);
    hook(&w, "stop", json!({}));
    edits(&w, &code);
    hook(&w, "stop", json!({"stop_hook_active": true}));
    assert_eq!(next(&w), "");
}

#[test]
fn a_look_an_agent_and_a_file_elsewhere_are_no_work_of_the_session() {
    let w = workspace();
    says(&w, "now: Drawing.\n");
    next(&w);
    let file = w.root.join("main.txt").to_string_lossy().into_owned();
    for _ in 0..3 {
        runs(&w, "git status && git log");
        edits(&w, Path::new("/elsewhere/file.txt"));
        let input = json!({"file_path": file});
        hook(&w, "post-tool", json!({"tool_name": "Edit", "tool_input": input, "agent_id": "a1"}));
        assert_eq!(next(&w), "");
    }
    // A job that was handed back has no state to write.
    for _ in 0..2 {
        edits(&w, Path::new(&file));
        hook(&w, "stop", json!({}));
    }
    put(&w, "handbacks/map", "state: done\n");
    assert_eq!(next(&w), "");
}

#[test]
fn a_lead_hears_of_its_ledger_only_where_there_is_one() {
    let w = workspace();
    let p = w.project("default", "alpha");
    let own = bf::session::files::SessionFile {
        space: Some("default".into()),
        intent: Some("alpha".into()),
        ..Default::default()
    };
    bf::session::files::write(&p, WORKER, &own).unwrap();
    let code = w.root.join("main.txt");
    let works = |turns: usize| -> Vec<String> {
        let turn = |_| {
            edits(&w, &code);
            next(&w)
        };
        (0..turns).map(turn).collect()
    };
    assert_eq!(works(4), ["", "", "", ""], "an open job and no ledger");
    // A ledger that the shell wrote in the first turn that is seen is not taken for an older one.
    put(&w, "ledger.md", "# Work\n");
    let said = works(3);
    assert_eq!(said[..2], ["", ""]);
    assert!(said[2].contains("intents/alpha/ledger.md") && !said[2].contains("the job"), "{said:?}");
    assert_eq!(ledger(&w)["ledger"]["worked_after"], false, "nobody saw it write the ledger");
    // A state that it writes for a job is not its own: what it hears stays about its ledger.
    says(&w, "now: Drawing.\n");
    put(&w, "ledger.md", "# Work\nnow: Reading.\n");
    edits(&w, &at(&w, "ledger.md"));
    let said = works(3);
    assert!(said[2].contains("intents/alpha/ledger.md") && !said[2].contains("states/map"), "{said:?}");
    assert_eq!(ledger(&w)["ledger"]["worked_after"], true);
}

#[test]
fn a_job_read_without_naming_the_intent_ties_a_session_and_an_agent_ties_nobody() {
    let fx = Fx::light_intent();
    let dir = fx.project().layout.jobs_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("map"), "# The seat map\n").unwrap();
    let reads = |agent: &str, session: &str| {
        let mut call = json!({
            "session_id": session, "cwd": fx.root.to_string_lossy(), "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_input": {"command": "bf job show map"},
        });
        if !agent.is_empty() {
            call["agent_id"] = json!(agent);
            call["agent_type"] = json!("builder");
        }
        let root = fx.root.to_string_lossy().to_string();
        let untied = [("BF_TEST_UNTIED", "1")];
        ok(fx.bf_env(&fx.root, &["guard", "--root", &root], &call.to_string(), &untied));
        let env = [("CLAUDE_CODE_SESSION_ID", session)];
        ok(fx.bf_env(&fx.root, &["job", "show", "map"], "", &env));
        let o = ok(fx.bf_env(&fx.root, &["status", "--json", "--panel"], "", &env));
        o.json()["intent"].clone()
    };
    assert!(reads("a1", "s-of-the-agent").is_null());
    assert_eq!(reads("", "s-worker"), fx.project().intent());
}

#[test]
fn a_look_at_a_job_is_no_work_on_it() {
    // A conductor with no intent of its own, and its worker on the job.
    let w = workspace();
    put(&w, "jobs/door", "# The door\n");
    put(&w, "states/map", "now: Drawing.\n");
    let code = w.root.join("main.txt");
    for job in ["map", "map", "map", "door", "map"] {
        let shown = ok(by(&w, WORKER, &["job", "show", job, "--intent", "alpha"])).stdout;
        assert!(shown.contains("If you work on") && shown.contains(&format!("states/{job}")), "{shown}");
        edits(&w, &code);
        assert_eq!(next(&w), "", "{job}");
    }
    let worked_after = || ledger(&w)["jobs"][1]["state"]["worked_after"].clone();
    assert_eq!(worked_after(), false);
    assert!(panel(&w, WORKER, &["ledger"])["session"]["job"].is_null());
    // An agent that writes the state does not make the job its session's.
    let input = json!({"file_path": at(&w, "states/map").to_string_lossy()});
    hook(&w, "post-tool", json!({"tool_name": "Edit", "tool_input": input, "agent_id": "a1"}));
    for _ in 0..3 {
        edits(&w, &code);
        assert_eq!(next(&w), "");
    }
    assert!(panel(&w, WORKER, &["ledger"])["session"]["job"].is_null());
    assert_eq!(worked_after(), false);
    // A session that works on one and then looks at another keeps its own.
    says(&w, "now: Testing.\n");
    next(&w);
    ok(by(&w, WORKER, &["job", "show", "door", "--intent", "alpha"]));
    edits(&w, &code);
    next(&w);
    edits(&w, &code);
    assert!(next(&w).contains("working on the job map"));
    assert_eq!(panel(&w, WORKER, &["ledger"])["session"]["job"], "map");
}

#[test]
fn a_session_that_wrote_the_states_of_two_open_jobs_works_on_none_that_is_known() {
    let w = workspace();
    put(&w, "jobs/door", "# The door\n");
    let code = w.root.join("main.txt");
    says(&w, "now: Drawing.\n");
    put(&w, "states/door", "now: Measuring.\n");
    edits(&w, &at(&w, "states/door"));
    ok(by(&w, WORKER, &["next", "--intent", "alpha"]));
    let job = || panel(&w, WORKER, &["ledger"])["session"]["job"].clone();
    for _ in 0..3 {
        edits(&w, &code);
        assert_eq!(next(&w), "");
    }
    assert!(job().is_null());
    // The first is handed back, so it is the second.
    put(&w, "handbacks/map", "state: done\n");
    assert_eq!(job(), "door");
    let said: Vec<String> = (0..3).map(|_| { edits(&w, &code); next(&w) }).collect();
    assert!(said[2].contains("states/door"), "{said:?}");
}

#[test]
fn a_read_of_the_panel_uses_up_no_news_of_a_changed_job() {
    let w = workspace();
    ok(by(&w, WORKER, &["job", "show", "map", "--intent", "alpha"]));
    put(&w, "jobs/map", "# The seat map\n\nDraw it twice.\n");
    for words in [["status", "--json", "--panel"], ["ledger", "--json", "--panel"]] {
        let o = ok(by(&w, WORKER, &words));
        assert!(!o.stderr.contains("map"), "{}", o.stderr);
    }
    let own = || ok(by(&w, WORKER, &["status", "--intent", "alpha"])).stderr;
    let said = own();
    assert!(said.contains("map") && said.contains("diff"), "{said}");
    assert!(!own().contains("diff"), "once for each text");
}

#[test]
fn the_panels_reads_give_the_line_in_plain_words_the_page_of_a_gate_and_the_last_runs() {
    let fx = Fx::light_intent();
    let records = fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n## S\n\n- N-1 | promise | It works.\n").unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    let status = || fx.must(&["status", "--json"]).json();
    assert!(status()["gates"][0]["page"].is_null());
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    assert_eq!(status()["gates"][0]["page"], "https://example.com/pages/plan");
    assert!(status()["progress_plain"].as_str().unwrap().starts_with("design not approved yet"));
    let checks = || fx.must(&["ledger", "--json"]).json()["checks"].clone();
    assert_eq!(checks(), json!([]));
    fx.must(&["pulse", "record", "style", "passed"]);
    fx.must(&["pulse", "record", "style", "failed"]);
    let last = checks();
    assert_eq!((&last[0]["name"], &last[0]["passed"]), (&json!("style"), &json!(false)), "{last}");
    assert!(last[0]["at"].is_string() && last[1].is_null());
}
