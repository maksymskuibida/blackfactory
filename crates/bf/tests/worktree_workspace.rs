//! A session started in a git worktree of a workspace (C-1): the engine resolves the workspace through
//! git's common folder to the main checkout and acts there, its `factory/`, its state folder, its code
//! repositories and its human turns. It never reads the worktree's copy of `factory/`, and the guard
//! protects that copy like the real one.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

/// A workspace whose main checkout's log holds events its last commit does not, and a git worktree of
/// it at `.claude/worktrees/w1`, where the app starts a session. The worktree's copy of `factory/` is
/// the committed one, so its log is shorter than the state head.
fn with_worktree() -> (Fx, PathBuf) {
    let fx = Fx::workspace(&["app"]);
    fs::create_dir_all(fx.root.join(".claude/agents")).unwrap();
    fs::write(
        fx.root.join(".claude/agents/implementer.md"),
        "# implementer\n",
    )
    .unwrap();
    fs::write(fx.root.join(".claude/settings.json"), "{}\n").unwrap();
    // The app's worktrees are ignored by the main checkout's git.
    let exclude = fx.root.join(".git/info/exclude");
    let mut ex = fs::read_to_string(&exclude).unwrap_or_default();
    ex.push_str("/.claude/worktrees/\n");
    fs::write(&exclude, ex).unwrap();
    fx.commit_all("instructions");
    let wt = add_worktree(&fx, ".claude/worktrees/w1", "w1");
    // Events after the worktree was made: the main checkout's log is longer than the committed copy.
    assert_eq!(human_in(&fx, &fx.root, "First words.").code, 0);
    (fx, wt)
}

fn add_worktree(fx: &Fx, at: &str, branch: &str) -> PathBuf {
    git(&fx.root, &["worktree", "add", "-q", at, "-b", branch]);
    fs::canonicalize(fx.root.join(at)).unwrap()
}

/// The human's typed message as the prompt hook delivers it, from a session whose folder is `cwd`.
fn human_in(fx: &Fx, cwd: &Path, text: &str) -> Out {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": cwd.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(cwd, &["human-turn"], &payload.to_string());
    let line = json!({"type": "user", "message": {"role": "user", "content": text}});
    let mut t = fs::read_to_string(&tr).unwrap_or_default();
    t.push_str(&format!("{line}\n"));
    fs::write(&tr, t).unwrap();
    o
}

fn log_lines(root: &Path) -> usize {
    fs::read_to_string(root.join("factory/log/events.jsonl"))
        .unwrap()
        .lines()
        .count()
}

/// The worktree holds no change and no private folder: nothing was written into the copy.
fn copy_untouched(wt: &Path) {
    assert_eq!(
        git(wt, &["status", "--porcelain"]),
        "",
        "the worktree changed"
    );
    assert!(!wt.join(".bf").exists(), "a private folder in the worktree");
}

/// The answer of the guard hook as the harness calls it: `bf guard --root "$CLAUDE_PROJECT_DIR"`.
fn guard(fx: &Fx, project_dir: &Path, cwd: &Path, tool: &str, input: Value) -> (String, String) {
    let payload = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy(),
        "session_id": SESSION});
    let o = fx.bf_stdin(
        cwd,
        &["guard", "--root", &project_dir.to_string_lossy()],
        &payload.to_string(),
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

#[test]
fn the_layout_resolves_a_worktree_copy_to_the_main_checkout() {
    use bf::store::layout::{self, Checkout};
    let (fx, wt) = with_worktree();
    match layout::checkout_of(&wt.join("factory")) {
        Checkout::Main { start, copy, root } => {
            assert_eq!(root, fx.root);
            assert_eq!(copy, wt);
            assert_eq!(start, fx.root.join("factory"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(layout::checkout_of(&fx.root), Checkout::Here);
    assert_eq!(layout::project_root(&wt), Some(fx.root.clone()));
    assert_eq!(layout::worktree_copies(&fx.root), vec![wt.clone()]);
    // A code repository is not a copy of the workspace.
    assert_eq!(layout::checkout_of(&fx.repo_dir("app")), Checkout::Here);
    // A worktree whose workspace has a project id of its own is a workspace of its own.
    let other = add_worktree(&fx, ".claude/worktrees/w2", "w2");
    let cfg = other.join("factory/config.toml");
    let text = fs::read_to_string(&cfg).unwrap();
    let id = text
        .lines()
        .find_map(|l| l.strip_prefix("project_id = "))
        .unwrap()
        .to_string();
    fs::write(&cfg, text.replace(&id, "\"00aa00aa00aa00aa\"")).unwrap();
    assert_eq!(layout::checkout_of(&other), Checkout::Here);
    assert_eq!(layout::worktree_copies(&fx.root), vec![wt.clone()]);
    // A copy from an older branch that names no project id is still a copy.
    let no_id: String = text
        .lines()
        .filter(|l| !l.starts_with("project_id"))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&cfg, no_id).unwrap();
    assert!(matches!(layout::checkout_of(&other), Checkout::Main { .. }));
}

#[test]
fn read_commands_from_a_worktree_answer_as_from_the_main_checkout() {
    let (fx, wt) = with_worktree();
    // The committed copy's log is shorter than the state head: reading it was the refusal.
    assert!(log_lines(&wt) < log_lines(&fx.root));
    for args in [
        &["status", "--json"][..],
        &["log", "--verify"][..],
        &["repo", "list", "--json"][..],
        &["record", "list", "--json"][..],
        &["next", "--json"][..],
        &["map", "stale"][..],
        &["intent", "list", "--json"][..],
        &["policy", "diff"][..],
        &["progress"][..],
    ] {
        let main = fx.bf_in(&fx.root, args);
        let here = fx.bf_in(&wt, args);
        assert_eq!(here.code, main.code, "{args:?}\n{}", here.all());
        assert_eq!(here.stdout, main.stdout, "{args:?}");
    }
    // A folder below the copy is the same folder of the main checkout.
    let deep = fx.bf_in(&wt.join("factory"), &["status", "--json"]);
    assert_eq!(
        deep.stdout,
        fx.bf_in(&fx.root.join("factory"), &["status", "--json"])
            .stdout
    );
    // The code repositories are the main checkout's, which the worktree does not hold.
    let repos = fx.bf_in(&wt, &["repo", "list", "--json"]).stdout;
    assert!(
        repos.contains(&fx.repo_dir("app").to_string_lossy().to_string()),
        "{repos}"
    );
    copy_untouched(&wt);
}

#[test]
fn write_commands_from_a_worktree_change_the_main_checkout_only() {
    let (fx, wt) = with_worktree();
    let before_copy = log_lines(&wt);
    let before_main = log_lines(&fx.root);
    let o = fx.bf_in(&wt, &["page", "set", "plan", "https://example.com/pages/plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(log_lines(&fx.root) > before_main, "not in the main log");
    assert_eq!(log_lines(&wt), before_copy);
    // `bf init` again from the worktree is `bf init` of the main checkout.
    let o = fx.bf_in(&wt, &["init", "--workspace"]);
    assert_eq!(o.code, 0, "{}", o.all());
    copy_untouched(&wt);
    assert_eq!(fx.must(&["log", "--verify"]).code, 0);
}

#[test]
fn a_human_turn_from_a_worktree_is_recorded_in_the_main_checkout_and_quoted_there() {
    let (fx, wt) = with_worktree();
    let before_main = log_lines(&fx.root);
    let before_copy = log_lines(&wt);
    let o = human_in(&fx, &wt, "I am away from now on.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(log_lines(&fx.root) > before_main, "not in the main log");
    assert_eq!(log_lines(&wt), before_copy, "written into the copy");
    let log = fs::read_to_string(fx.root.join("factory/log/events.jsonl")).unwrap();
    assert!(log.contains("human.turn"), "{log}");
    assert!(!log.contains("human.turn.rejected"), "{log}");
    // The decision from the worktree quotes the turn recorded there.
    let o = fx.bf_in(&wt, &["word", "--absent", "--quote", "I am away from now on."]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The flag stands in the main checkout.
    let st = bf::state::fold::replay(&fx.project()).unwrap();
    assert!(st.absent.on, "the flag is not set in the main checkout");
    assert!(st.turns.iter().any(|t| t.used), "the turn is not used");
    copy_untouched(&wt);
}

#[test]
fn every_hook_from_a_worktree_answers_as_from_the_main_checkout() {
    let (fx, wt) = with_worktree();
    for event in [
        "start",
        "stop",
        "permission",
        "elicitation",
        "idle",
        "ask-answer",
    ] {
        let payload = |cwd: &Path| {
            json!({"session_id": SESSION, "cwd": cwd.to_string_lossy(), "hook_event_name": event})
                .to_string()
        };
        let main = fx.bf_stdin(&fx.root, &["hook", event], &payload(&fx.root));
        let here = fx.bf_stdin(&wt, &["hook", event], &payload(&wt));
        assert_eq!(here.code, main.code, "{event}: {}", here.all());
        assert_eq!(here.stdout, main.stdout, "{event}");
    }
    // The status line names the same intent and the same state.
    let line = |cwd: &Path| {
        fx.bf_stdin(
            cwd,
            &["progress"],
            &json!({"session_id": SESSION, "cwd": cwd.to_string_lossy()}).to_string(),
        )
        .stdout
    };
    assert_eq!(line(&wt), line(&fx.root));
    copy_untouched(&wt);
}

#[test]
fn the_guard_from_a_worktree_uses_the_main_checkouts_table() {
    let (fx, wt) = with_worktree();
    // The main checkout's log stays protected for a session in the worktree.
    let (d, _) = guard(
        &fx,
        &wt,
        &wt,
        "Write",
        json!({"file_path": fx.root.join("factory/log/events.jsonl").to_string_lossy(), "content": "x"}),
    );
    assert_eq!(d, "deny");
    // The main checkout's table judged it: the state folder is refused as the table names it, and no
    // missing table is the reason.
    let (d, why) = guard(
        &fx,
        &wt,
        &wt,
        "Read",
        json!({"file_path": fx.state_dir().join("key").to_string_lossy()}),
    );
    assert_eq!(d, "deny");
    assert!(!why.contains("guard table"), "{why}");
    // An ordinary file of the worktree is written as in the main checkout.
    let (d, why) = guard(
        &fx,
        &wt,
        &wt,
        "Write",
        json!({"file_path": wt.join("notes/plan.md").to_string_lossy(), "content": "x"}),
    );
    assert_ne!(d, "deny", "{why}");
    let (d, why) = guard(&fx, &wt, &wt, "Bash", json!({"command": "git status"}));
    assert_ne!(d, "deny", "{why}");
}

#[test]
fn the_guard_protects_the_worktrees_copy_of_factory_like_the_real_one() {
    let (fx, wt) = with_worktree();
    for rel in [
        "factory/log/events.jsonl",
        "factory/receipts/rc-1.toml",
        ".bf/guard.json",
    ] {
        let file = wt.join(rel).to_string_lossy().to_string();
        // From the worktree's own session, and from a session in the main checkout.
        for (dir, cwd) in [(&wt, &wt), (&fx.root, &fx.root)] {
            let (d, why) = guard(
                &fx,
                dir,
                cwd,
                "Write",
                json!({"file_path": file, "content": "x"}),
            );
            assert_eq!(d, "deny", "{rel} from {}", cwd.display());
            assert!(why.contains("worktree"), "{rel}: {why}");
        }
    }
    // A relative path, the shell, and a delete of the whole folder.
    let (d, why) = guard(
        &fx,
        &wt,
        &wt,
        "Edit",
        json!({"file_path": "factory/log/events.jsonl"}),
    );
    assert_eq!(d, "deny", "{why}");
    // Removing a whole worktree folder takes nothing the engine reads.
    for cmd in [
        format!("rm -rf {}", wt.display()),
        "rm -rf .claude/worktrees".to_string(),
    ] {
        let (d, why) = guard(&fx, &fx.root, &fx.root, "Bash", json!({ "command": cmd }));
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
    for cmd in [
        "echo x > factory/log/events.jsonl",
        "rm -rf factory",
        "rm factory/log/events.jsonl",
        "cp /dev/null .bf/guard.json",
    ] {
        let (d, _) = guard(&fx, &wt, &wt, "Bash", json!({ "command": cmd }));
        assert_eq!(d, "deny", "{cmd}");
    }
}

/// The passes that say who runs a command, wherever the state folder keeps them.
fn passes(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(passes(&p));
        } else if e.file_name().to_string_lossy().starts_with("caller-pass-") {
            out.push(p);
        }
    }
    out
}

/// A worktree whose workspace names a project id of its own is the project the engine works on there. The guard
/// closes that one and leaves the passes for it, and the main checkout stays closed too.
#[test]
fn the_guard_judges_a_worktree_that_is_a_workspace_of_its_own() {
    let (fx, _) = with_worktree();
    let own = add_worktree(&fx, ".claude/worktrees/w2", "w2");
    let cfg = own.join("factory/config.toml");
    let id = fx.project().config.project_id;
    let text = fs::read_to_string(&cfg).unwrap();
    assert!(text.contains(&id), "{text}");
    fs::write(&cfg, text.replace(&id, "00aa00aa00aa00aa")).unwrap();
    let o = fx.bf_in(&own, &["init", "--workspace", "--new-key"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let state = fx.state_base.join("00aa00aa00aa00aa");
    assert!(state.join("key").exists());
    let ask = |rooted: bool, tool: &str, input: Value| {
        if rooted {
            return guard(&fx, &own, &own, tool, input).0;
        }
        let payload = json!({"tool_name": tool, "tool_input": input,
            "cwd": own.to_string_lossy(), "session_id": SESSION});
        let o = fx.bf_stdin(&own, &["guard"], &payload.to_string());
        let denied = o.stdout.contains("\"deny\"");
        String::from(if denied { "deny" } else { "pass" })
    };
    for rooted in [true, false] {
        for root in [&own, &fx.root] {
            for rel in [
                "factory/log/events.jsonl",
                "factory/receipts/rc-1.toml",
                ".bf/guard.json",
            ] {
                let file = root.join(rel).to_string_lossy().to_string();
                let write = json!({"file_path": file, "content": "x"});
                assert_eq!(ask(rooted, "Write", write), "deny", "{rooted} {file}");
                let shell = json!({"command": format!("echo x > {file}")});
                assert_eq!(ask(rooted, "Bash", shell), "deny", "{rooted} {file}");
            }
        }
        let note = own.join("notes.md").to_string_lossy().to_string();
        assert_ne!(ask(rooted, "Write", json!({"file_path": note})), "deny");
        passes(&state).iter().for_each(|f| fs::remove_file(f).unwrap());
        assert_ne!(
            ask(rooted, "Bash", json!({"command": "bf verify start"})),
            "deny"
        );
        assert!(!passes(&state).is_empty(), "no pass for the project of the worktree");
        assert!(passes(&fx.state_dir()).is_empty(), "a pass for the main checkout, which the call is not about");
    }
    // The harness may name the main checkout while the session works in the worktree.
    let file = own.join("factory/log/events.jsonl").to_string_lossy().to_string();
    let write = json!({"file_path": file, "content": "x"});
    assert_eq!(guard(&fx, &fx.root, &own, "Write", write).0, "deny");
}

#[test]
fn a_worktree_beside_the_workspace_resolves_the_same_way() {
    let (fx, _) = with_worktree();
    let side = add_worktree(&fx, "../ws-side", "side");
    for args in [&["status", "--json"][..], &["repo", "list", "--json"][..]] {
        assert_eq!(
            fx.bf_in(&side, args).stdout,
            fx.bf_in(&fx.root, args).stdout,
            "{args:?}"
        );
    }
    let (d, _) = guard(
        &fx,
        &side,
        &side,
        "Write",
        json!({"file_path": side.join("factory/log/events.jsonl").to_string_lossy(), "content": "x"}),
    );
    assert_eq!(d, "deny");
    copy_untouched(&side);
}

#[test]
fn doctor_names_the_workspace_it_acts_on_and_warns_of_other_instructions() {
    let (fx, wt) = with_worktree();
    let main = fx.bf(&["doctor", "--json"]).json();
    assert_eq!(main["checkout"]["root"], fx.root.to_string_lossy().as_ref());
    assert!(main["checkout"]["worktree"].is_null());
    let v = fx.bf_in(&wt, &["doctor", "--json"]).json();
    assert_eq!(v["checkout"]["root"], fx.root.to_string_lossy().as_ref());
    assert_eq!(v["checkout"]["worktree"], wt.to_string_lossy().as_ref());
    assert_eq!(v["checkout"]["instructions_differ"], json!([]));
    assert_eq!(v["ok"], main["ok"]);
    let text = fx.bf_in(&wt, &["doctor"]).stdout;
    assert!(
        text.contains(&fx.root.to_string_lossy().to_string()) && text.contains("worktree"),
        "{text}"
    );
    // The main checkout's instructions were installed again; the worktree runs the committed ones.
    fs::write(
        fx.root.join(".claude/agents/implementer.md"),
        "# implementer 2\n",
    )
    .unwrap();
    fs::write(fx.root.join(".claude/agents/verifier.md"), "# verifier\n").unwrap();
    let v = fx.bf_in(&wt, &["doctor", "--json"]).json();
    assert_eq!(
        v["checkout"]["instructions_differ"],
        json!(["agents/implementer.md", "agents/verifier.md"])
    );
    // A warning, never a problem.
    assert_eq!(v["ok"], main["ok"]);
    let text = fx.bf_in(&wt, &["doctor"]).stdout;
    assert!(text.contains("agents/verifier.md"), "{text}");
}
