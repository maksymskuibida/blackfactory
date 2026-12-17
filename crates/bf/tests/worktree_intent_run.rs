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

/// The guard's answer for an agent of a session whose project folder and current folder are `cwd`.
fn guard_agent(fx: &Fx, cwd: &Path, session: &str, agent: &str, input: Value) -> String {
    let payload = json!({"tool_name": "Write", "tool_input": input, "cwd": cwd.to_string_lossy(),
        "session_id": session, "agent_type": agent, "agent_id": "agent-1"});
    let o = fx.bf_env(
        cwd,
        &["guard", "--root", &cwd.to_string_lossy()],
        &payload.to_string(),
        &[("BF_TEST_UNTIED", "1")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "pass".into(),
        s => serde_json::from_str::<Value>(s).unwrap()["hookSpecificOutput"]
            ["permissionDecision"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    }
}

/// One unit and one checkpoint with its review on, the plan approved and the run started, all from the
/// main checkout; session A is tied to the flat first intent from the worktree.
fn planned_run(fx: &Fx, wt: &Path) {
    let recs: &[(&str, &str)] = &[
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A greeting\"\nacceptance=[\"src/hello.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Greeting\"\ndelivers=[\"R-1\"]\nfiles=[\"src/hello.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"hello\"\nhow=\"command\"\ncommand=\"test -f src/hello.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"hello again\"\nhow=\"command\"\ncommand=\"ls src/hello.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"All\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
    ];
    for (k, t) in recs {
        let o = fx.put(k, t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    fx.commit_all("records");
    fx.must(&[
        "checks",
        "propose",
        "checkpoint-review=on",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    fx.human("Yes, the checkpoint review is on.");
    fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    typed(fx, wt, A, "Use intent first.");
    let o = as_session(fx, wt, A, &["intent", "use", "first", "--quote", "Use intent first."]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The records of `planned_run`, a plan and a run of the intent `second`, conducted by session B from
/// the main checkout; session A is tied to `second` from the worktree.
fn planned_second(fx: &Fx, wt: &Path) {
    let say = |words: &str, args: &[&str]| {
        typed(fx, &fx.root, B, words);
        let o = as_session(fx, &fx.root, B, args);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    let run = |args: &[&str]| {
        let o = as_session(fx, &fx.root, B, args);
        assert_eq!(o.code, 0, "{}", o.all());
    };
    say("Start second as a new intent now.", &["intent", "new", "second", "--quote", "Start second as a new intent now."]);
    let recs: &[(&str, &str)] = &[
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A greeting\"\nacceptance=[\"src/hello.txt exists\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"Greeting\"\ndelivers=[\"R-1\"]\nfiles=[\"src/hello.txt\"]\nfull_suite=\"Test fixture.\"\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"hello\"\nhow=\"command\"\ncommand=\"test -f src/hello.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"hello again\"\nhow=\"command\"\ncommand=\"ls src/hello.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"All\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n"),
    ];
    let f = fx.root.join(".bf/drafts/rec.toml");
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    for (k, t) in recs {
        fs::write(&f, t).unwrap();
        run(&["record", "put", k, "--file", &f.to_string_lossy()]);
    }
    fx.commit_all("records");
    run(&[
        "checks",
        "propose",
        "checkpoint-review=off:the test does not exercise it",
        "idea-review=off:the test does not exercise it",
        "requirements-review=off:the test does not exercise it",
        "architecture-review=off:the test does not exercise it",
        "plan-review=off:the test does not exercise it",
        "--scope",
        "default",
    ]);
    say("Yes, these check settings.", &["checks", "set", "--quote", "these check settings"]);
    run(&["gate", "open", "plan"]);
    say("I approve the plan.", &["gate", "approve", "plan", "--quote", "I approve the plan."]);
    run(&["run", "start"]);
    run(&["checks", "wave", "propose", "none"]);
    say("No wave checks for this run.", &["checks", "wave", "set", "--quote", "No wave checks"]);
    run(&["checks", "unit", "propose", "none"]);
    say("No checks for every unit in this run.", &["checks", "unit", "set", "--quote", "No checks for every unit"]);
    typed(fx, wt, A, "Use intent second.");
    let o = as_session(fx, wt, A, &["intent", "use", "second", "--quote", "Use intent second."]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_build_runs_from_a_worktree_session_with_its_copies_in_the_worktree() {
    let (fx, wt) = with_worktree();
    planned_run(&fx, &wt);
    let main_work = fx.root.join(".bf/work");

    // The unit starts from the worktree: its copy and its checkpoint's lie below the worktree's `.bf/`,
    // at the main checkout's place, and nowhere in the main checkout.
    let o = as_session(&fx, &wt, A, &["unit", "start", "U-1", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let wc = PathBuf::from(o.json()["working_copy"].as_str().unwrap());
    assert_eq!(wc, wt.join(".bf/work/U-1"));
    assert!(!wc.starts_with(&main_work), "{}", wc.display());
    assert!(wt.join(".bf/work/K-1/.git").exists());
    assert!(!main_work.join("U-1").exists() && !main_work.join("K-1").exists());
    // It is a worktree of the code repository, and the worktree's own branch sees nothing of it.
    assert!(git(&fx.repo_dir("app"), &["worktree", "list"]).contains(&wc.to_string_lossy().to_string()));
    assert_eq!(git(&wt, &["status", "--porcelain"]), "", "the worktree changed");

    // The builder writes in its copy, with exactly the rights it has in a main-checkout copy.
    let file = wc.join("src/hello.txt");
    let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": file.to_string_lossy(), "content": "x"}));
    assert!(d == "pass" || d == "allow", "{d}");
    for p in [
        wt.join(".bf/work/K-1/src/hello.txt"),
        wt.join(".bf/work/U-9/x"),
        wt.join(".bf/work/x"),
        wt.join(".bf/guard.json"),
        wt.join("factory/config.toml"),
        wc.join(".git/config"),
    ] {
        let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": p.to_string_lossy(), "content": "x"}));
        assert_eq!(d, "deny", "{}", p.display());
    }
    // The same places of the main checkout are refused to it as well.
    for p in [main_work.join("K-1/src/hello.txt"), main_work.join("U-1/src/hello.txt")] {
        let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": p.to_string_lossy(), "content": "x"}));
        assert_eq!(d, "deny", "{}", p.display());
    }

    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(&file, "U-1\n").unwrap();
    // A command run inside the copy finds the workspace and the unit.
    let o = fx.bf_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());

    // The main checkout finds the copy where it lies: its next step names it, and it reports and lands.
    let n = fx.must(&["next", "--json"]).json();
    assert!(n.to_string().contains(&wc.to_string_lossy().to_string()), "{n}");
    assert!(!n.to_string().contains("move-copy"), "{n}");
    fx.must(&["report", "U-1", "--result", "built"]);
    let o = as_session(&fx, &wt, A, &["report", "U-1", "--result", "built", "--role", "reviewer"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = as_session(&fx, &wt, A, &["unit", "land", "U-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!wc.exists(), "a landed copy is removed");

    // The checkpoint's review copy is made below the worktree too, and its probe runs there.
    let o = as_session(&fx, &wt, A, &["brief", "K-1", "--role", "reviewer", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let review = wt.join(".bf/work/K-1-review");
    assert!(review.join("src/hello.txt").is_file(), "{}", o.all());
    assert!(!main_work.join("K-1-review").exists());
    let o = fx.bf_in(&review, &["evidence", "run", "--probe", "K-1", "--", "test", "-f", "src/hello.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_in(&review, &["evidence", "run", "X-2", "--", "ls", "src/hello.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.bf_stdin(
        &wt,
        &["report", "K-1", "--role", "reviewer", "--result", "findings", "--findings", "-"],
        &json!({"areas": [{"area": "the greeting", "how": "read"}], "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());

    // A command inside the checkpoint's copy in the worktree finds it, and it closes from the main
    // checkout, which finds its copy where it lies.
    let k = wt.join(".bf/work/K-1");
    assert_eq!(fs::read_to_string(k.join("src/hello.txt")).unwrap(), "U-1\n");
    let st = fx.must_in(&k, &["status", "--json"]).json();
    assert_eq!(st["intent"], "first", "{st}");
    let o = fx.merge_checkpoint("K-1");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        fs::read_to_string(fx.repo_dir("app").join("src/hello.txt")).unwrap(),
        "U-1\n"
    );
    let d = fx.bf(&["doctor"]);
    assert!(!d.stdout.contains("PROBLEM"), "{}", d.stdout);
    assert_eq!(git(&wt, &["status", "--porcelain"]), "", "the worktree changed");
}

/// The `move-copy` steps `bf next` gives a session (none: a command with no session), by copy.
fn move_steps(fx: &Fx, cwd: &Path, session: &str) -> Vec<Value> {
    let o = if session.is_empty() {
        fx.bf_in(cwd, &["next", "--json"])
    } else {
        as_session(fx, cwd, session, &["next", "--json"])
    };
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    v["directives"]
        .as_array()
        .unwrap_or_else(|| panic!("{v}"))
        .iter()
        .filter(|d| d["action"] == "move-copy")
        .cloned()
        .collect()
}

fn moved_events(fx: &Fx) -> Vec<Value> {
    fs::read_to_string(fx.root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["kind"] == "copy.moved")
        .collect()
}

#[test]
fn a_unit_started_in_the_main_checkout_is_moved_to_the_worktree_session_by_one_logged_command() {
    let (fx, wt) = with_worktree();
    planned_run(&fx, &wt);
    // The live case: the unit started with its copies in the main checkout, which the worktree session
    // cannot write. A builder wrote around the host's refusal; that edit nobody committed may go.
    let wc_old = PathBuf::from(fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"].as_str().unwrap());
    assert_eq!(wc_old, fx.root.join(".bf/work/U-1"));
    fs::create_dir_all(wc_old.join("src")).unwrap();
    fs::write(wc_old.join("src/hello.txt"), "around\n").unwrap();

    // The main checkout's own session sees nothing to move; the worktree session's next step names the
    // command for each copy, and its doctor names them as a problem.
    assert!(move_steps(&fx, &fx.root, "").is_empty());
    let steps = move_steps(&fx, &wt, A);
    let named: Vec<&str> = steps.iter().map(|d| d["copy"].as_str().unwrap()).collect();
    assert_eq!(named, vec!["U-1", "K-1"], "{steps:?}");
    assert_eq!(steps[0]["command"], "bf repair copy U-1 --move");
    let d = as_session(&fx, &wt, A, &["doctor"]);
    assert!(d.stdout.contains("bf repair copy U-1 --move"), "{}", d.stdout);

    // One logged command each makes the copy again in the worktree, from the same branch.
    for id in ["U-1", "K-1"] {
        let o = as_session(&fx, &wt, A, &["repair", "copy", id, "--move", "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.json()["to"], wt.join(".bf/work").join(id).to_string_lossy().as_ref());
        assert!(!fx.root.join(".bf/work").join(id).exists(), "{id}");
        assert!(wt.join(".bf/work").join(id).join(".git").exists(), "{id}");
    }
    let ev = moved_events(&fx);
    assert_eq!(ev.len(), 2, "{ev:?}");
    assert_eq!(ev[0]["copy"], "U-1");
    assert_eq!(ev[0]["from"], wc_old.to_string_lossy().as_ref());
    assert_eq!(ev[0]["files"][0]["path"], "src/hello.txt", "{ev:?}");
    assert!(ev[0]["files"][0]["hash"].as_str().is_some_and(|h| !h.is_empty()));
    assert!(move_steps(&fx, &wt, A).is_empty());
    // A second run has nothing to do and says so.
    let o = as_session(&fx, &wt, A, &["repair", "copy", "U-1", "--move"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("already lies where this session writes"), "{}", o.stderr);

    // The build goes on in the new copy.
    let wc = wt.join(".bf/work/U-1");
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "U-1\n").unwrap();
    let o = fx.bf_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    for a in [
        &["report", "U-1", "--result", "built"][..],
        &["report", "U-1", "--result", "built", "--role", "reviewer"][..],
        &["unit", "land", "U-1"][..],
    ] {
        let o = as_session(&fx, &wt, A, a);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let k = wt.join(".bf/work/K-1");
    assert_eq!(fs::read_to_string(k.join("src/hello.txt")).unwrap(), "U-1\n");
}

#[test]
fn copies_of_a_removed_worktree_are_named_and_made_again_from_their_branches() {
    let (fx, wt) = with_worktree();
    planned_run(&fx, &wt);
    let o = as_session(&fx, &wt, A, &["unit", "start", "U-1", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let wc = wt.join(".bf/work/U-1");
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "committed\n").unwrap();
    git(&wc, &["add", "-A"]);
    git(&wc, &["commit", "-q", "-m", "work"]);
    fs::write(wc.join("src/extra.txt"), "never committed\n").unwrap();

    // The session's worktree goes, with the copies in it.
    git(&fx.root, &["worktree", "remove", "--force", &wt.to_string_lossy()]);
    assert!(!wt.exists());

    // The doctor and the next step of the main checkout name each lost copy and the command.
    let d = fx.bf(&["doctor"]);
    assert!(d.stdout.contains("PROBLEM"), "{}", d.stdout);
    assert!(d.stdout.contains("bf repair copy U-1 --move"), "{}", d.stdout);
    assert!(d.stdout.contains("bf repair copy K-1 --move"), "{}", d.stdout);
    let steps = move_steps(&fx, &fx.root, "");
    assert!(steps.iter().all(|s| s["lost"] == true), "{steps:?}");
    assert_eq!(steps.len(), 2, "{steps:?}");

    // A new worktree session makes them again in its own worktree; the committed work is back.
    git(&fx.root, &["worktree", "add", "-q", ".claude/worktrees/w2", "-b", "w2"]);
    let w2 = fs::canonicalize(fx.root.join(".claude/worktrees/w2")).unwrap();
    for id in ["U-1", "K-1"] {
        let o = as_session(&fx, &w2, A, &["repair", "copy", id, "--move", "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.json()["to"], w2.join(".bf/work").join(id).to_string_lossy().as_ref());
    }
    let wc2 = w2.join(".bf/work/U-1");
    assert_eq!(fs::read_to_string(wc2.join("src/hello.txt")).unwrap(), "committed\n");
    assert!(!wc2.join("src/extra.txt").exists());
    let ev = moved_events(&fx);
    assert_eq!(ev.len(), 2, "{ev:?}");
    assert!(ev.iter().all(|e| e["lost"] == true), "{ev:?}");
    let d = fx.bf(&["doctor"]);
    assert!(!d.stdout.contains("bf repair copy"), "{}", d.stdout);
    assert!(move_steps(&fx, &fx.root, "").is_empty());
}

#[test]
fn two_worktree_sessions_of_two_intents_do_not_reach_each_others_copies() {
    let (fx, wt) = with_worktree();
    planned_run(&fx, &wt);
    let o = as_session(&fx, &wt, A, &["unit", "start", "U-1", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let wc = wt.join(".bf/work/U-1");

    // Session B, in a second worktree, conducts a second intent.
    git(&fx.root, &["worktree", "add", "-q", ".claude/worktrees/w2", "-b", "w2"]);
    let w2 = fs::canonicalize(fx.root.join(".claude/worktrees/w2")).unwrap();
    typed(&fx, &w2, B, "Start second and keep the current intent.");
    let o = as_session(
        &fx,
        &w2,
        B,
        &["intent", "new", "second", "--quote", "Start second and keep the current intent", "--do-not-make-current"],
    );
    assert_eq!(o.code, 0, "{}", o.all());

    // B's builder writes nothing in A's copy, nor at the same place below its own worktree.
    for p in [wc.join("src/hello.txt"), w2.join(".bf/work/U-1/src/hello.txt"), w2.join(".bf/work/x")] {
        let d = guard_agent(&fx, &w2, B, "builder", json!({"file_path": p.to_string_lossy(), "content": "x"}));
        assert_eq!(d, "deny", "{}", p.display());
    }
    // Neither session is told to move the other's copy, and B's intent records no copy.
    assert!(move_steps(&fx, &w2, B).is_empty());
    assert!(move_steps(&fx, &wt, A).is_empty());
    let st = as_session(&fx, &w2, B, &["status", "--json"]).json();
    assert_eq!(st["intent"], "second", "{st}");
    assert!(!st.to_string().contains(&wc.to_string_lossy().to_string()), "{st}");
    let theirs = fs::read_to_string(fx.state_dir().join("intents/default/second/copies.json"))
        .unwrap_or_default();
    assert!(!theirs.contains("U-1") && !theirs.contains(&wt.to_string_lossy().to_string()), "{theirs}");
    // A's builder still writes in its own copy.
    let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": wc.join("src/hello.txt").to_string_lossy(), "content": "x"}));
    assert!(d == "pass" || d == "allow", "{d}");
}

#[test]
fn a_named_intents_copies_move_to_the_worktree_at_the_same_place() {
    let (fx, wt) = with_worktree();
    planned_second(&fx, &wt);
    let rel = ".bf/work/default/second";
    // Started from the main checkout, as the live run was; the worktree session moves both copies.
    let o = as_session(&fx, &fx.root, B, &["unit", "start", "U-1", "--json"]).json();
    assert_eq!(o["working_copy"], fx.root.join(rel).join("U-1").to_string_lossy().as_ref());
    let steps = move_steps(&fx, &wt, A);
    assert_eq!(steps.len(), 2, "{steps:?}");
    for id in ["U-1", "K-1"] {
        let o = as_session(&fx, &wt, A, &["repair", "copy", id, "--move", "--json"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(o.json()["to"], wt.join(rel).join(id).to_string_lossy().as_ref());
    }
    // The builder writes in the moved copy; the intent's folder of copies itself stays closed.
    let wc = wt.join(rel).join("U-1");
    let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": wc.join("src/hello.txt").to_string_lossy(), "content": "x"}));
    assert!(d == "pass" || d == "allow", "{d}");
    let d = guard_agent(&fx, &wt, A, "builder", json!({"file_path": wt.join(rel).join("x").to_string_lossy(), "content": "x"}));
    assert_eq!(d, "deny");
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/hello.txt"), "U-1\n").unwrap();
    let o = fx.bf_in(&wc, &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/hello.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    for a in [
        &["report", "U-1", "--result", "built"][..],
        &["report", "U-1", "--result", "built", "--role", "reviewer"][..],
        &["unit", "land", "U-1"][..],
    ] {
        let o = as_session(&fx, &wt, A, a);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    assert_eq!(fs::read_to_string(wt.join(rel).join("K-1/src/hello.txt")).unwrap(), "U-1\n");
}
