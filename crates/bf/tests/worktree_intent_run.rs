//! J17: one stage of an intent runs from a session in a git worktree of a workspace. The records stay
//! in the main checkout; what a role writes by hand (its drafts, the idea) lies in the session's
//! worktree, in folders the engine made and git ignores, and the command that takes it writes the record
//! in the main checkout. A quote check reads only the asking session's own messages, the note about the
//! hook that records them reads every log of the workspace, and a creation with
//! `--do-not-make-current` leaves the workspace's current intent where it was.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The worktree session, and a second session in the main checkout.
const A: &str = "0b6f1c3e-aaaa-bbbb-cccc-00000000000a";
const B: &str = "0b6f1c3e-aaaa-bbbb-cccc-00000000000b";

/// A workspace (its flat first intent current) with a git worktree at `.claude/worktrees/w1`.
fn with_worktree() -> (Fx, PathBuf) {
    let fx = Fx::workspace(&["app"]);
    let exclude = fx.root.join(".git/info/exclude");
    let mut ex = fs::read_to_string(&exclude).unwrap_or_default();
    ex.push_str("/.claude/worktrees/\n");
    fs::write(&exclude, ex).unwrap();
    fx.commit_all("start");
    git(
        &fx.root,
        &["worktree", "add", "-q", ".claude/worktrees/w1", "-b", "w1"],
    );
    let wt = fs::canonicalize(fx.root.join(".claude/worktrees/w1")).unwrap();
    // The first command of the fixture records its current intent: the flat first one.
    assert_eq!(fx.bf(&["status"]).code, 0);
    (fx, wt)
}

/// The human's typed message, as the prompt hook delivers it from `cwd` for a session tied to nothing.
fn typed(fx: &Fx, cwd: &Path, session: &str, text: &str) {
    let tr = fx.transcript_root().join(format!("{session}.jsonl"));
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut t = fs::read_to_string(&tr).unwrap_or_default();
    t.push_str(&format!("{line}\n"));
    fs::write(&tr, t).unwrap();
    let payload = json!({
        "session_id": session, "transcript_path": tr.to_string_lossy(),
        "cwd": cwd.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text
    });
    let o = fx.bf_env(
        cwd,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A command of a session, run in `cwd`.
fn as_session(fx: &Fx, cwd: &Path, session: &str, args: &[&str]) -> Out {
    fx.bf_env(cwd, args, "", &[("BF_SESSION", session)])
}

/// The guard's answer for a session whose project folder and current folder are `cwd`.
fn guard(fx: &Fx, cwd: &Path, session: &str, tool: &str, input: Value) -> (String, String) {
    let payload = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy(),
        "session_id": session});
    let o = fx.bf_env(
        cwd,
        &["guard", "--root", &cwd.to_string_lossy()],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => ("pass".into(), String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            (
                h["permissionDecision"].as_str().unwrap_or("").to_string(),
                h["permissionDecisionReason"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            )
        }
    }
}

fn current_intent(fx: &Fx) -> Value {
    let p = fx.project();
    let text = fs::read_to_string(bf::session::current::file_in(&p.state_dir())).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_stage_of_an_intent_runs_from_a_worktree_session() {
    let (fx, wt) = with_worktree();
    let before = current_intent(&fx);
    assert_eq!(before["intent"], "first", "{before}");

    // Session B, in the main checkout, has a message that holds the words. Session A has none of its own:
    // its quote is refused plainly, and B's message is neither taken nor shown (finding 1).
    typed(&fx, &fx.root, B, "Start second as a new intent now.");
    let o = as_session(
        &fx,
        &wt,
        A,
        &["intent", "new", "second", "--quote", "Start second as a new intent now."],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("this session"), "{}", o.all());
    assert!(!o.all().contains("as a new intent now"), "{}", o.all());

    // With a message of its own that does not hold them, B's words are still refused as another
    // session's, and B's message is not shown.
    typed(&fx, &wt, A, "Start second and keep the current intent as it is.");
    let o = as_session(
        &fx,
        &wt,
        A,
        &["intent", "new", "second", "--quote", "Start second as a new intent now."],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("another session"), "{}", o.all());
    assert!(!o.all().contains("as a new intent now"), "{}", o.all());

    // Words in no message: the refusal shows A's own latest message, never B's.
    let o = as_session(
        &fx,
        &wt,
        A,
        &["intent", "new", "second", "--quote", "words nobody typed"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("keep the current intent"), "{}", o.all());
    assert!(!o.all().contains("as a new intent now"), "{}", o.all());

    // The intent is made on A's own words, from the worktree; the current intent stays (finding 3).
    let o = as_session(
        &fx,
        &wt,
        A,
        &[
            "intent",
            "new",
            "second",
            "--quote",
            "Start second and keep the current intent",
            "--do-not-make-current",
            "--json",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["session_moved"], true);
    assert_eq!(current_intent(&fx), before);
    assert!(fx
        .root
        .join("factory/spaces/default/intents/second")
        .is_dir());

    // The hand-in folders: in the worktree, at the main checkout's places below `.bf/`, made now.
    let h = as_session(&fx, &wt, A, &["hand-in", "--json"]).json();
    assert_eq!(h["intent"], "second", "{h}");
    let drafts = PathBuf::from(h["drafts"].as_str().unwrap());
    let idea = PathBuf::from(h["idea"].as_str().unwrap());
    assert_eq!(h["worktree"], wt.to_string_lossy().as_ref(), "{h}");
    assert_eq!(
        drafts,
        wt.join(".bf/intents/default/second/drafts"),
        "{h}"
    );
    assert!(drafts.is_dir() && PathBuf::from(h["pages"].as_str().unwrap()).is_dir());
    assert!(idea.starts_with(&drafts), "{h}");
    // From the main checkout, the same command names the main checkout's folders.
    let hm = as_session(&fx, &fx.root, A, &["hand-in", "--json"]).json();
    assert_eq!(
        hm["drafts"],
        fx.root
            .join(".bf/intents/default/second/drafts")
            .to_string_lossy()
            .as_ref()
    );
    assert!(hm["worktree"].is_null());

    // The guard opens exactly those folders to the session tied to the intent (findings 4 and 5).
    let draft = drafts.join("R-1.toml");
    let (d, why) = guard(
        &fx,
        &wt,
        A,
        "Write",
        json!({"file_path": draft.to_string_lossy(), "content": "x"}),
    );
    assert!(d == "pass" || d == "allow", "{d}: {why}");
    // A session tied to another intent does not write them.
    typed(&fx, &fx.root, B, "Use intent first.");
    let o = as_session(&fx, &fx.root, B, &["intent", "use", "first", "--quote", "Use intent first."]);
    assert_eq!(o.code, 0, "{}", o.all());
    let (d, _) = guard(
        &fx,
        &wt,
        B,
        "Write",
        json!({"file_path": draft.to_string_lossy(), "content": "x"}),
    );
    assert_eq!(d, "deny");
    // The copy's other private files and its factory records stay closed.
    for rel in [
        ".bf/guard.json",
        ".bf/intents/default/second/briefs/x.md",
        ".bf/intents/default/second/drafts/../briefs/x.md",
        "factory/spaces/default/intents/second/idea.md",
        "factory/spaces/default/intents/second/records/R-9.toml",
    ] {
        let (d, _) = guard(
            &fx,
            &wt,
            A,
            "Write",
            json!({"file_path": wt.join(rel).to_string_lossy(), "content": "x"}),
        );
        assert_eq!(d, "deny", "{rel}");
    }
    // A shell write into the drafts is judged the same way.
    let (d, why) = guard(
        &fx,
        &wt,
        A,
        "Bash",
        json!({"command": format!("echo x > {}", drafts.join("n.md").display())}),
    );
    assert!(d == "pass" || d == "allow", "{d}: {why}");
    let (d, _) = guard(
        &fx,
        &wt,
        A,
        "Bash",
        json!({"command": format!("echo x > {}", wt.join(".bf/guard.json").display())}),
    );
    assert_eq!(d, "deny");
    // The knowledge writer writes its draft there too, which its own fence allows.
    let payload = json!({"tool_name": "Write", "tool_input": {"file_path":
        drafts.join("knowledge-app.md").to_string_lossy(), "content": "x"},
        "cwd": wt.to_string_lossy(), "session_id": A, "agent_type": "knowledge-writer",
        "agent_id": "agent-1"});
    let o = fx.bf_env(
        &wt,
        &["guard", "--root", &wt.to_string_lossy()],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert!(!o.stdout.contains("\"deny\""), "{}", o.all());
    // The main checkout's intent drafts are judged by their place there, and the shared drafts folder
    // is refused with the folder the session writes named.
    let (d, why) = guard(
        &fx,
        &wt,
        A,
        "Write",
        json!({"file_path": fx.root.join(".bf/intents/default/second/drafts/R-1.toml")
            .to_string_lossy(), "content": "x"}),
    );
    assert!(d == "pass" || d == "allow", "{d}: {why}");
    let (d, why) = guard(
        &fx,
        &wt,
        A,
        "Write",
        json!({"file_path": fx.root.join(".bf/drafts/idea-questions.json")
            .to_string_lossy(), "content": "x"}),
    );
    assert_eq!(d, "deny");
    assert!(why.contains("bf hand-in"), "{why}");
    assert!(!why.contains("factory records"), "{why}");

    // The designer's hand-in is taken from the worktree and recorded in the main checkout.
    let id = as_session(&fx, &wt, A, &["id", "new", "requirement", "--json"]).json()["id"]
        .as_str()
        .unwrap()
        .to_string();
    fs::write(
        &draft,
        format!("id=\"{id}\"\nkind=\"requirement\"\ntitle=\"Fast\"\nacceptance=[\"quick\"]\n"),
    )
    .unwrap();
    let o = as_session(
        &fx,
        &wt,
        A,
        &["record", "put", "requirement", "--file", &draft.to_string_lossy()],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let rec = fx.root.join(format!(
        "factory/spaces/default/intents/second/records/{id}.toml"
    ));
    assert!(rec.is_file(), "{}", rec.display());

    // The idea goes the same way.
    fs::write(&idea, "# Second\n\nMake it fast.\n").unwrap();
    let o = as_session(
        &fx,
        &wt,
        A,
        &["hand-in", "idea", "--file", &idea.to_string_lossy()],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let main_idea = fx.root.join("factory/spaces/default/intents/second/idea.md");
    assert!(fs::read_to_string(&main_idea)
        .unwrap()
        .contains("Make it fast"));

    // The status of the worktree session holds no false note about the hook (finding 2).
    let st = as_session(&fx, &wt, A, &["status", "--json"]).json();
    assert_eq!(st["intent"], "second", "{st}");
    assert_eq!(st["human_turns_note"], "", "{st}");

    // Nothing reaches a commit of the worktree's branch, and the current intent never moved.
    assert_eq!(git(&wt, &["status", "--porcelain"]), "", "the worktree changed");
    assert_eq!(current_intent(&fx), before);
}

#[test]
fn the_hook_note_reads_the_workspace_log_too() {
    // A session in the main checkout makes an intent on its words, which lie in the workspace log; the
    // new intent's own log holds work and no message. The hook is loaded all the same.
    let (fx, _) = with_worktree();
    typed(&fx, &fx.root, B, "Start second, please.");
    let o = as_session(
        &fx,
        &fx.root,
        B,
        &["intent", "new", "second", "--quote", "Start second, please."],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        as_session(&fx, &fx.root, B, &["id", "new", "requirement"]).code,
        0
    );
    let st = as_session(&fx, &fx.root, B, &["status", "--json"]).json();
    assert_eq!(st["intent"], "second", "{st}");
    assert_eq!(st["human_turns_note"], "", "{st}");
}
