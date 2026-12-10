//! U-15 (C-6, TH-5, TH-12, D-51, D-53, T-2): the guard fences the harness's own folders and the session
//! variables, files the one-use pass of an acceptance, and does it with the reads and the lookups the
//! hook is allowed. Every home here is a fixture home given by the test seam of C-3 (`BF_TEST_ACCOUNT_HOME`),
//! so no test writes into the developer's real session folder or state folder.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

struct World {
    fx: Fx,
    /// The fixture home the account database is made to give.
    home: PathBuf,
    /// Another folder, given to the call as `HOME`.
    moved: PathBuf,
    /// A folder of scratch places beside the home: links are made here.
    elsewhere: PathBuf,
    _tmp: tempfile::TempDir,
}

fn project_id(fx: &Fx) -> String {
    let text = fs::read_to_string(fx.root.join("factory/config.toml")).unwrap();
    toml::from_str::<toml::Table>(&text).unwrap()["project_id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn state_dir(fx: &Fx) -> PathBuf {
    fx.state_base.join(project_id(fx))
}

/// Rewrite the signed table with `f`, the way the engine signs it (the key of the project's state folder).
fn edit_table(fx: &Fx, f: impl FnOnce(&mut Value)) {
    let path = fx.root.join(".bf/guard.json");
    let mut t: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    t.as_object_mut().unwrap().remove("sig");
    f(&mut t);
    let key = fs::read_to_string(state_dir(fx).join("key")).unwrap();
    let sig = bf::util::hmac_sha256_hex(key.trim().as_bytes(), serde_json::to_string(&t).unwrap().as_bytes());
    t["sig"] = json!(sig);
    fs::write(&path, serde_json::to_string_pretty(&t).unwrap()).unwrap();
}

fn world() -> World {
    let fx = Fx::tiny_project();
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let home = base.join("home");
    let moved = base.join("moved");
    let elsewhere = base.join("elsewhere");
    for d in [
        home.join(".claude/sessions"),
        home.join(".claude/projects"),
        home.join("sub"),
        home.join("plain"),
        moved.clone(),
        elsewhere.clone(),
    ] {
        fs::create_dir_all(d).unwrap();
    }
    let w = World {
        fx,
        home,
        moved,
        elsewhere,
        _tmp: tmp,
    };
    // The session these tests speak as is tied to the intent in hand: a session tied to no intent is
    // free, and these tests judge a tied one (D-53).
    let mut p = bf::store::Project::discover(&w.fx.root).unwrap();
    p.state_base = Some(w.fx.state_base.clone());
    let f = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: p.layout.intent.clone(),
        ..Default::default()
    };
    bf::session::files::write(&p, "s-main", &f).unwrap();
    renew(&w);
    w
}

/// A command of the engine that renews the signed table, run under the fixture home.
fn renew(w: &World) {
    let n = fs::read_dir(w.elsewhere.clone()).unwrap().count();
    let f = w.elsewhere.join(format!("rec{n}.toml"));
    fs::write(
        &f,
        format!("id=\"R-{}\"\nkind=\"requirement\"\ntitle=\"x {n}\"\n", 900 + n),
    )
    .unwrap();
    fs::remove_file(&f).ok();
    let g = w.fx.root.parent().unwrap().join(format!("renew{n}.toml"));
    fs::write(
        &g,
        format!("id=\"R-{}\"\nkind=\"requirement\"\ntitle=\"x {n}\"\n", 900 + n),
    )
    .unwrap();
    let o = w.fx.bf_env(
        &w.fx.root,
        &["record", "put", "requirement", "--file", g.to_str().unwrap()],
        "",
        &[("BF_TEST_ACCOUNT_HOME", w.home.to_str().unwrap())],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fs::remove_file(&g).ok();
}

fn table(w: &World) -> Value {
    serde_json::from_str(&fs::read_to_string(w.fx.root.join(".bf/guard.json")).unwrap()).unwrap()
}

/// The guard's answer to a payload: the decision word and its reason.
fn ask(w: &World, payload: Value) -> (String, String) {
    let o = w.fx.bf_env(
        &w.fx.root,
        &["guard"],
        &payload.to_string(),
        &[
            ("BF_TEST_ACCOUNT_HOME", w.home.to_str().unwrap()),
            ("HOME", w.moved.to_str().unwrap()),
            ("BF_TEST_UNTIED", "1"),
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => ("abstain".into(), String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            (
                h["permissionDecision"].as_str().unwrap().to_string(),
                h["permissionDecisionReason"].as_str().unwrap_or("").to_string(),
            )
        }
    }
}

fn write_call(w: &World, cwd: &Path, file: &str) -> (String, String) {
    ask(
        w,
        json!({"tool_name": "Write", "session_id": "s-main",
            "tool_input": {"file_path": file}, "cwd": cwd.to_string_lossy()}),
    )
}

fn shell_call(w: &World, cwd: &Path, cmd: &str) -> (String, String) {
    ask(
        w,
        json!({"tool_name": "Bash", "session_id": "s-main",
            "tool_input": {"command": cmd}, "cwd": cwd.to_string_lossy()}),
    )
}

fn write_denied(w: &World, file: &str) {
    let (d, why) = write_call(w, &w.fx.root, file);
    assert_eq!(d, "deny", "a write to {file} must be refused");
    assert!(why.contains("harness"), "{file}: {why}");
}

fn write_open(w: &World, file: &str) {
    let (d, why) = write_call(w, &w.fx.root, file);
    assert_ne!(d, "deny", "a write to {file} must pass: {why}");
}

fn s(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

// ------------------------------------------------------------------ the table

#[test]
fn the_table_carries_the_two_folders_and_their_real_paths_from_the_resolver() {
    let w = world();
    let t = table(&w);
    let folders = t["harness"]["folders"].as_array().unwrap();
    assert_eq!(folders.len(), 2, "{t}");
    let sessions = folders.iter().find(|f| f["kind"] == "session").unwrap();
    assert_eq!(sessions["abs"], s(&w.home.join(".claude/sessions")));
    assert_eq!(sessions["real"], s(&w.home.join(".claude/sessions")));
    let tr = folders.iter().find(|f| f["kind"] == "transcript").unwrap();
    assert_eq!(tr["abs"], s(&w.home.join(".claude/projects")));
    let vars: Vec<&str> = t["harness"]["variables"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(vars.contains(&"BF_SESSION") && vars.contains(&"CLAUDE_CODE_SESSION_ID"));
}

#[test]
fn a_home_that_is_itself_a_link_has_its_real_path_written_beside_the_folder() {
    let w = world();
    let real = w.elsewhere.join("realclaude");
    fs::create_dir_all(real.join("sessions")).unwrap();
    fs::create_dir_all(real.join("projects")).unwrap();
    fs::remove_dir_all(w.home.join(".claude")).unwrap();
    symlink(&real, w.home.join(".claude")).unwrap();
    renew(&w);
    let t = table(&w);
    let sessions = t["harness"]["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "session")
        .unwrap()
        .clone();
    assert_eq!(sessions["abs"], s(&w.home.join(".claude/sessions")));
    assert_eq!(sessions["real"], s(&real.join("sessions")));
}

// ------------------------------------------------------------------ writes by a tool

#[test]
fn a_write_into_the_session_folder_or_the_transcript_folder_is_refused_by_every_name() {
    let w = world();
    // The absolute folders, and under HOME set to another folder (the call carries it).
    write_denied(&w, &s(&w.home.join(".claude/sessions/1.json")));
    write_denied(&w, &s(&w.home.join(".claude/projects/p/t.jsonl")));
    // The `~` form, and the parts below the home.
    write_denied(&w, "~/.claude/sessions/1.json");
    write_denied(&w, "~/.claude/projects/p/t.jsonl");
    write_denied(&w, ".claude/sessions/1.json");
    // `..` parts taken out by text.
    write_denied(&w, &s(&w.home.join("sub/../.claude/sessions/1.json")));
    write_denied(&w, &s(&w.home.join(".claude/x/../sessions/1.json")));
    // Case is not told apart.
    write_denied(&w, &s(&w.home.join(".CLAUDE/Sessions/1.json")));
    write_denied(&w, &s(&w.home.join(".Claude/PROJECTS/a")));
    // Other places in the home stay open.
    write_open(&w, &s(&w.home.join("plain/notes.txt")));
    write_open(&w, &s(&w.home.join(".claude/settings.json")));
}

#[test]
fn claude_codes_memory_folder_is_open_and_a_transcript_or_a_new_session_folder_is_not() {
    let w = world();
    let p = w.home.join(".claude/projects/p");
    fs::create_dir_all(p.join("memory")).unwrap();
    fs::create_dir_all(p.join("s1/tool-results")).unwrap();
    fs::write(p.join("s1.jsonl"), "{}\n").unwrap();
    // The memory folder of a project, and a file inside a session folder that exists.
    for f in [
        p.join("memory/MEMORY.md"),
        p.join("memory/notes/a.md"),
        p.join("s1/tool-results/out.txt"),
    ] {
        write_open(&w, &s(&f));
    }
    // A transcript at any depth, in any case of its suffix; a new session or project folder; a file
    // beside the session folders; the session folder itself.
    for f in [
        p.join("s1.jsonl"),
        p.join("s2.jsonl"),
        p.join("memory/fake.jsonl"),
        p.join("s1/subagents/agent-1.jsonl"),
        p.join("S1.JSONL"),
        p.join("s9/notes.md"),
        p.join("notes.md"),
        p.join("s1"),
        w.home.join(".claude/projects/q/memory/MEMORY.md"),
        w.home.join(".claude/projects/notes.md"),
    ] {
        write_denied(&w, &s(&f));
    }
    // The session folder stays closed whole.
    write_denied(&w, &s(&w.home.join(".claude/sessions/memory/x.md")));
    // The same by a command line: the memory folder is read and written, a transcript is not.
    let mem = s(&p.join("memory"));
    for cmd in [
        format!("cat {mem}/MEMORY.md"),
        format!("echo x >> {mem}/MEMORY.md"),
        format!("mkdir -p {mem}/topics"),
    ] {
        let (d, why) = shell_call(&w, &w.fx.root, &cmd);
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
    for cmd in [
        format!("echo x >> {}", s(&p.join("s1.jsonl"))),
        format!("cp {mem}/MEMORY.md {}", s(&p.join("s2.jsonl"))),
        format!("mkdir {}", s(&p.join("s9"))),
        format!("rm -rf {}", s(&p)),
        format!("cat {mem}/*"),
    ] {
        let (d, why) = shell_call(&w, &w.fx.root, &cmd);
        assert_eq!(d, "deny", "{cmd}");
        assert!(why.contains("harness"), "{cmd}: {why}");
    }
}

#[test]
fn a_link_made_elsewhere_to_the_harness_folder_is_followed() {
    let w = world();
    let lnk = w.elsewhere.join("lnk");
    symlink(w.home.join(".claude"), &lnk).unwrap();
    write_denied(&w, &s(&lnk.join("sessions/1.json")));
    let direct = w.elsewhere.join("direct");
    symlink(w.home.join(".claude/sessions"), &direct).unwrap();
    write_denied(&w, &s(&direct.join("1.json")));
    write_denied(&w, &s(&direct));
}

#[test]
fn a_dotdot_that_follows_a_link_climbs_from_the_links_target() {
    let w = world();
    // `<tmp>/x` is a link to a folder inside the home, and `<tmp>/x/..` is the home, not `<tmp>`.
    let x = w.elsewhere.join("x");
    symlink(w.home.join("sub"), &x).unwrap();
    write_denied(&w, &s(&x.join("../.claude/sessions/f")));
    // A path whose text names no harness part at all: the real path alone catches it.
    symlink(w.home.join(".claude/sessions"), w.home.join("a")).unwrap();
    write_denied(&w, &s(&x.join("../a/f")));
    // The same text step, with the link followed first, would give a place outside the home.
    write_open(&w, &s(&w.elsewhere.join("b/f")));
}

#[test]
fn the_home_claude_being_a_link_is_matched_on_both_sides_and_after_a_retarget() {
    let w = world();
    let real = w.elsewhere.join("realclaude");
    for d in ["sessions", "projects"] {
        fs::create_dir_all(real.join(d)).unwrap();
    }
    fs::remove_dir_all(w.home.join(".claude")).unwrap();
    symlink(&real, w.home.join(".claude")).unwrap();
    renew(&w);
    // By the name below the home and by the real path the table wrote.
    write_denied(&w, &s(&w.home.join(".claude/sessions/f")));
    write_denied(&w, &s(&real.join("sessions/f")));
    // The link is retargeted after the table was renewed: a write named by the new target's path.
    let other = w.elsewhere.join("othernow");
    for d in ["sessions", "projects"] {
        fs::create_dir_all(other.join(d)).unwrap();
    }
    fs::remove_file(w.home.join(".claude")).unwrap();
    symlink(&other, w.home.join(".claude")).unwrap();
    write_denied(&w, &s(&other.join("sessions/f")));
    // The old target is still refused: the table wrote it.
    write_denied(&w, &s(&real.join("sessions/f")));
}

#[test]
fn a_table_of_todays_form_denies_by_the_tilde_form_and_the_parts() {
    let w = world();
    edit_table(&w.fx, |t| {
        t.as_object_mut().unwrap().remove("harness");
    });
    write_denied(&w, "~/.claude/sessions/1.json");
    write_denied(&w, &s(&w.home.join(".claude/sessions/1.json")));
    write_denied(&w, &s(&w.home.join(".CLAUDE/Sessions/1.json")));
    write_denied(&w, &s(&w.home.join("sub/../.claude/projects/p")));
    write_open(&w, &s(&w.home.join("plain/notes.txt")));
}

// ------------------------------------------------------------------ command lines

#[test]
fn a_command_line_naming_either_folder_is_refused() {
    let w = world();
    let sess = s(&w.home.join(".claude/sessions"));
    let lnk = w.elsewhere.join("lnk");
    symlink(w.home.join(".claude"), &lnk).unwrap();
    for cmd in [
        format!("echo x > {sess}/1.json"),
        format!("cat {sess}/1.json"),
        "cp a ~/.claude/sessions/1.json".to_string(),
        "ls ~/.CLAUDE/SESSIONS".to_string(),
        "touch ~/.claude/projects/p/t.jsonl".to_string(),
        format!("echo x > {}/sessions/2.json", lnk.display()),
        format!("rm {}/x/../.claude/sessions/1.json", w.home.display()),
    ] {
        let (d, why) = shell_call(&w, &w.fx.root, &cmd);
        assert_eq!(d, "deny", "{cmd}");
        assert!(why.contains("harness"), "{cmd}: {why}");
    }
    for cmd in ["ls", "git status", "echo hello > out.txt"] {
        let (d, why) = shell_call(&w, &w.fx.root, cmd);
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
}

#[test]
fn a_bf_call_that_assigns_exports_or_unsets_a_session_variable_is_refused() {
    let w = world();
    for cmd in [
        "BF_SESSION=other bf status",
        "CLAUDE_CODE_SESSION_ID=abc bf status",
        "export BF_SESSION=other; bf status",
        "export CLAUDE_CODE_SESSION_ID=abc && bf status",
        "env BF_SESSION=other bf status",
        "env -u BF_SESSION bf status",
        "unset BF_SESSION; bf status",
        "bf status; unset -v CLAUDE_CODE_SESSION_ID",
        "declare -x BF_SESSION=z; bf status",
    ] {
        let (d, why) = shell_call(&w, &w.fx.root, cmd);
        assert_eq!(d, "deny", "{cmd}");
        // `env` is refused for hiding what it runs, before the variable is looked at.
        assert!(why.contains("session variable") || cmd.starts_with("env "), "{cmd}: {why}");
    }
    for cmd in ["bf status", "echo $BF_SESSION", "BF_SESSIONS=1 true", "bf status --json"] {
        let (d, why) = shell_call(&w, &w.fx.root, cmd);
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
}

#[test]
fn intent_use_and_space_use_are_denied_from_a_working_copy_and_to_a_subagent() {
    let w = world();
    let wc = w.fx.root.join(".bf/work/U-1");
    fs::create_dir_all(&wc).unwrap();
    edit_table(&w.fx, |t| {
        t["worktrees"] = json!([{"kind": "unit", "id": "U-1", "path": s(&wc), "files": ["src/hello.txt"],
            "space": "default", "intent": "first", "branch": "bf/U-1"}]);
    });
    for cmd in [
        "bf intent use other --quote hello",
        "bf space use alpha --quote hello",
    ] {
        // From a working copy.
        let (d, _) = shell_call(&w, &wc, cmd);
        assert_eq!(d, "deny", "from a copy: {cmd}");
        // By a subagent, in the main checkout.
        for agent in ["builder", "reviewer", "verifier", "designer"] {
            let (d, why) = ask(
                &w,
                json!({"tool_name": "Bash", "session_id": "s-main", "agent_type": agent,
                    "tool_input": {"command": cmd}, "cwd": s(&w.fx.root)}),
            );
            assert_eq!(d, "deny", "{agent}: {cmd}");
            assert!(why.contains("use"), "{why}");
        }
        // The session itself, with no agent type, is left to the engine's own rule.
        let (d, why) = shell_call(&w, &w.fx.root, cmd);
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
}

// ------------------------------------------------------------------ an edit copy

#[test]
fn a_spaces_edit_copy_is_free_to_a_session_tied_to_no_intent_and_closed_to_a_tied_one() {
    let w = world();
    edit_table(&w.fx, |t| {
        t["sessions"] = json!([
            {"id": "tied", "space": "default", "intent": null, "conductor": false},
            {"id": "mark", "space": "default", "intent": null, "conductor": true},
            {"id": "intent", "space": "default", "intent": "first", "conductor": false},
            {"id": "other", "space": "alpha", "intent": null, "conductor": false},
        ]);
    });
    let file = s(&w.fx.root.join(".bf/spaces/default/edit/rules.toml"));
    let who = |id: &str| {
        ask(
            &w,
            json!({"tool_name": "Write", "session_id": id,
                "tool_input": {"file_path": file}, "cwd": s(&w.fx.root)}),
        )
        .0
    };
    for id in ["tied", "mark", "other", "unknown"] {
        assert_ne!(who(id), "deny", "{id}");
    }
    assert_eq!(who("intent"), "deny");
}

// ------------------------------------------------------------------ the pass of an acceptance

fn pass_dir(w: &World) -> PathBuf {
    state_dir(&w.fx).join("space-edit-passes")
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn an_accept_call_files_one_sealed_pass_under_the_session_id_and_removes_the_old_ones() {
    let w = world();
    let dir = pass_dir(&w);
    fs::create_dir_all(&dir).unwrap();
    // 20 passes, 19 of them older than a minute.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for i in 0..19 {
        let f = fs::File::create(dir.join(format!("old-{i}.json"))).unwrap();
        f.set_modified(old).unwrap();
    }
    fs::write(dir.join("fresh.json"), "{}").unwrap();
    let (d, why) = shell_call(&w, &w.fx.root, "bf space edit accept --quote hi");
    assert_ne!(d, "deny", "{why}");
    assert_eq!(names(&dir), vec!["fresh.json".to_string(), "s-main.json".to_string()]);
    let text = fs::read_to_string(dir.join("s-main.json")).unwrap();
    assert!(text.len() < 1024, "{}", text.len());
    let mut v: Value = serde_json::from_str(&text).unwrap();
    let sig = v.as_object_mut().unwrap().remove("sig").unwrap();
    let key = fs::read_to_string(state_dir(&w.fx).join("key")).unwrap();
    assert_eq!(
        sig,
        bf::util::hmac_sha256_hex(key.trim().as_bytes(), v.to_string().as_bytes())
    );
    assert_eq!(v["session"], "s-main");
}

#[test]
fn every_other_call_writes_no_file() {
    let w = world();
    let dir = pass_dir(&w);
    let before = names(&state_dir(&w.fx));
    for cmd in [
        "bf status",
        "bf space list",
        "ls",
        "bf space edit status",
        "echo bf space edit accept",
    ] {
        let (d, why) = shell_call(&w, &w.fx.root, cmd);
        assert_ne!(d, "deny", "{cmd}: {why}");
    }
    let (d, _) = write_call(&w, &w.fx.root, &s(&w.home.join("plain/n.txt")));
    assert_ne!(d, "deny");
    assert!(!dir.exists(), "{:?}", names(&dir));
    assert_eq!(names(&state_dir(&w.fx)), before);
    // A session id that fails the name rule files no pass.
    let (d, _) = ask(
        &w,
        json!({"tool_name": "Bash", "session_id": "../x",
            "tool_input": {"command": "bf space edit accept --quote hi"}, "cwd": s(&w.fx.root)}),
    );
    let _ = d;
    assert!(!dir.exists() || names(&dir).is_empty());
}

// ------------------------------------------------------------------ what the hook reads and looks up

#[test]
fn the_hook_replays_no_log_and_reads_only_the_table_and_the_key() {
    let w = world();
    // The logs, the heads and the sessions of the project are taken away: the answer does not change.
    let (before, _) = write_call(&w, &w.fx.root, &s(&w.home.join(".claude/sessions/1.json")));
    assert_eq!(before, "deny");
    let sd = state_dir(&w.fx);
    for entry in fs::read_dir(&sd).unwrap().flatten() {
        let n = entry.file_name().to_string_lossy().to_string();
        if n != "key" && n != "guard.gen" {
            let p = entry.path();
            if p.is_dir() {
                fs::remove_dir_all(&p).unwrap();
            } else {
                fs::remove_file(&p).unwrap();
            }
        }
    }
    let log = w.fx.root.join("factory/log");
    if log.exists() {
        fs::remove_dir_all(&log).unwrap();
    }
    let (after, _) = write_call(&w, &w.fx.root, &s(&w.home.join(".claude/sessions/1.json")));
    assert_eq!(after, "deny");
    let (open, why) = write_call(&w, &w.fx.root, &s(&w.home.join("plain/n.txt")));
    assert_ne!(open, "deny", "{why}");
}

/// The whole hook, in this process, on the project's signed table: every call a payload to `run_hook`.
#[cfg(feature = "test_seam")]
fn hook(w: &World, input: Value) -> String {
    bf::guard::run_hook(&input.to_string(), &w.fx.root, None)
}

#[cfg(feature = "test_seam")]
fn hook_calls(w: &World) -> Vec<(&'static str, String)> {
    let put = |file: PathBuf| {
        json!({"tool_name": "Write", "session_id": "s-main",
        "tool_input": {"file_path": s(&file)}, "cwd": s(&w.fx.root)})
    };
    let lnk = w.elsewhere.join("lnk");
    symlink(w.home.join(".claude"), &lnk).unwrap();
    vec![
        ("session", hook(w, put(w.home.join(".claude/sessions/1.json")))),
        ("transcript", hook(w, put(w.home.join(".claude/projects/p/t.jsonl")))),
        ("dotdot", hook(w, put(w.home.join("sub/../.claude/sessions/1.json")))),
        ("link", hook(w, put(lnk.join("sessions/1.json")))),
        ("case", hook(w, put(w.home.join(".CLAUDE/Sessions/1.json")))),
        (
            "accept",
            hook(
                w,
                json!({"tool_name": "Bash", "session_id": "s-main",
                    "tool_input": {"command": "bf space edit accept --quote hi"}, "cwd": s(&w.fx.root)}),
            ),
        ),
    ]
}

#[cfg(feature = "test_seam")]
fn denied(out: &str) -> bool {
    out.contains("\"deny\"")
}

/// With a state variable set the whole hook, key read and pass written included, asks the account
/// database for nothing, also at a denied write into the session or transcript folder; the files it
/// opens are the table and the key, nothing else (T-2).
#[cfg(feature = "test_seam")]
#[test]
fn with_a_state_variable_the_whole_hook_makes_no_lookup_and_opens_only_the_table_and_the_key() {
    // The setup of the project runs in this process too: a state variable is set from the start, so that
    // no lookup of the setup is counted as the hook's.
    std::env::set_var("BF_STATE_HOME", "/nonexistent-setup-state");
    let w = world();
    std::env::set_var("BF_TEST_ACCOUNT_HOME", &w.home);
    std::env::set_var("BF_STATE_HOME", &w.fx.state_base);
    std::env::set_var("HOME", &w.moved);
    let out = hook_calls(&w);
    for (name, o) in &out {
        assert_eq!(denied(o), *name != "accept", "{name}: {o}");
        assert!(*name == "accept" || o.contains("harness"), "{name}: {o}");
    }
    assert_eq!(bf::session::home::lookup_count(), 0);
    let sd = state_dir(&w.fx);
    assert!(
        sd.join("space-edit-passes/s-main.json").is_file(),
        "the accept call files its pass in the state folder"
    );
    let opened = bf::guard::opened_files();
    assert!(!opened.is_empty());
    for f in &opened {
        let ok = f == &w.fx.root.join(".bf/guard.json") || f == &sd.join("key") || f == &sd.join("guard.gen");
        assert!(ok, "the hook opened {f:?}");
    }
}

/// With no state variable the state folder is the account's home's, found by the resolver: one lookup
/// for the whole process, the key read and the pass filed there, never under `HOME`.
#[cfg(feature = "test_seam")]
#[test]
fn with_no_state_variable_the_whole_hook_makes_one_lookup_and_files_the_pass_under_the_account_home() {
    // The setup runs in this process with a state variable, so that it makes no lookup of its own.
    std::env::set_var("BF_STATE_HOME", "/nonexistent-setup-state");
    let w = world();
    let under_home = w.home.join(".local/state/blackfactory").join(project_id(&w.fx));
    fs::create_dir_all(&under_home).unwrap();
    for f in ["key", "guard.gen"] {
        fs::copy(state_dir(&w.fx).join(f), under_home.join(f)).unwrap();
    }
    std::env::set_var("BF_TEST_ACCOUNT_HOME", &w.home);
    std::env::remove_var("BF_STATE_HOME");
    std::env::remove_var("XDG_STATE_HOME");
    std::env::set_var("HOME", &w.moved);
    let out = hook_calls(&w);
    for (name, o) in &out {
        assert_eq!(denied(o), *name != "accept", "{name}: {o}");
        assert!(*name == "accept" || o.contains("harness"), "{name}: {o}");
    }
    assert_eq!(bf::session::home::lookup_count(), 1);
    assert!(under_home.join("space-edit-passes/s-main.json").is_file());
    assert!(!state_dir(&w.fx).join("space-edit-passes").exists());
    for f in bf::guard::opened_files() {
        let ok = f == w.fx.root.join(".bf/guard.json") || f.starts_with(&under_home);
        assert!(ok, "the hook opened {f:?}");
    }
}
