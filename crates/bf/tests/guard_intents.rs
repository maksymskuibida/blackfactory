//! U-14 (C-6, R-12, D-53, TH-7, TH-8, TH-11, T-4): the one signed guard table with a section for each
//! intent, and the guard that fences a worker of one intent from every other intent. Every test builds on
//! the two-intent fixture of `tests/common/` (`TwoIntents`): `alpha` and `beta` of the space `default`.

mod common;
use bf::session::files::{self, Place};
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The session id of a call from a session the table has no row for.
const UNTIED: &str = "<untied>";

fn hook(
    w: &TwoIntents,
    cwd: &Path,
    session: &str,
    agent: Option<&str>,
    tool: &str,
    input: Value,
) -> (bool, String) {
    // A session with no file is free (D-53): these tests judge a tied session, so a session no test tied
    // is tied to `alpha` here. A test of a free session ties it to no intent, or passes `UNTIED`.
    if !session.is_empty() && session != UNTIED {
        let a = w.project("default", "alpha");
        if files::read(&a, session).ok().flatten().is_none() {
            tie(&a, session, Some("alpha"));
        }
    }
    let mut payload = json!({
        "tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy(),
        "session_id": if session == UNTIED { "untied" } else { session },
    });
    if let Some(a) = agent {
        payload["agent_type"] = json!(a);
    }
    let o = w.bf_stdin(&["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => (true, String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            (
                h["permissionDecision"].as_str() != Some("deny"),
                h["permissionDecisionReason"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            )
        }
    }
}

fn write_ok(w: &TwoIntents, cwd: &Path, session: &str, file: &Path) -> (bool, String) {
    hook(
        w,
        cwd,
        session,
        None,
        "Write",
        json!({"file_path": file.to_string_lossy()}),
    )
}

fn bash(w: &TwoIntents, cwd: &Path, session: &str, cmd: &str) -> (bool, String) {
    hook(w, cwd, session, None, "Bash", json!({"command": cmd}))
}

fn table(p: &Project) -> Value {
    serde_json::from_str(&fs::read_to_string(p.guard_path()).unwrap()).unwrap()
}

fn section(t: &Value, intent: &str) -> Value {
    t["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["intent"] == intent)
        .unwrap_or_else(|| panic!("no section of {intent}: {t}"))
        .clone()
}

/// Sign a table again with the key, as the engine does, and put it in place.
fn resign(p: &Project, t: &mut Value) {
    t.as_object_mut().unwrap().remove("sig");
    let key = p.read_key().unwrap();
    let sig = bf::util::hmac_sha256_hex(key.as_bytes(), serde_json::to_string(&t).unwrap().as_bytes());
    t["sig"] = json!(sig);
    fs::write(p.guard_path(), serde_json::to_string_pretty(&t).unwrap()).unwrap();
}

fn start(p: &Project) -> PathBuf {
    bf::run::unit_start(p, "U-1").unwrap();
    p.work_dir().join("U-1")
}

fn tie(p: &Project, id: &str, intent: Option<&str>) {
    let to = Place {
        space: "default".into(),
        intent: intent.map(str::to_string),
    };
    // The session's file is written as the human's words would leave it, and the guard table renewed.
    files::write(
        p,
        id,
        &files::SessionFile {
            space: Some(to.space),
            intent: to.intent,
            ..Default::default()
        },
    )
    .unwrap();
    p.write_guard().unwrap();
}

#[test]
fn guard_intents_the_table_holds_a_section_for_each_intent_with_its_own_rows() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    let t = table(&b);
    assert_eq!(t["v"], 2);
    for (intent, wc) in [("alpha", &wa), ("beta", &wb)] {
        let s = section(&t, intent);
        assert_eq!(s["space"], "default");
        assert!(s["count"].as_u64().unwrap() > 0, "{s}");
        assert!(!s["hash"].as_str().unwrap().is_empty());
        let rows = s["worktrees"].as_array().unwrap();
        let unit = rows.iter().find(|r| r["id"] == "U-1").unwrap();
        assert_eq!(unit["path"], wc.to_string_lossy().as_ref());
        assert_eq!(unit["space"], "default");
        assert_eq!(unit["intent"], intent);
        assert_eq!(
            unit["branch"],
            format!("bf/default/{intent}/U-1").as_str()
        );
    }
}

#[test]
fn guard_intents_a_second_intent_acting_leaves_the_first_intents_in_flight_copies_in_the_table() {
    // FU-93: `write_guard` once listed only the acting intent's working copies.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    // The section's count lags the head by the events a command appends after it writes the table; the
    // rows are what must stay.
    let before = section(&table(&a), "alpha")["worktrees"].clone();
    let wb = start(&b);
    let t = table(&b);
    assert_eq!(
        section(&t, "alpha")["worktrees"],
        before,
        "alpha's rows were changed"
    );
    let paths: Vec<String> = t["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["worktrees"].as_array().unwrap().clone())
        .map(|r| r["path"].as_str().unwrap().to_string())
        .collect();
    assert!(paths.contains(&wa.to_string_lossy().to_string()));
    assert!(paths.contains(&wb.to_string_lossy().to_string()));
    // Each builder writes a file of its own unit's list, and both writes are allowed.
    for (wc, sid) in [(&wa, "sa"), (&wb, "sb")] {
        let (ok, why) = write_ok(&w, wc, sid, &wc.join("src/hello.txt"));
        assert!(ok, "{why}");
    }
}

#[test]
fn guard_intents_a_builder_of_one_intent_is_denied_a_write_into_the_other_intents_copy() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    // The same number in both intents: told apart by the path and the intent, never by the ID.
    let theirs = wb.join("src/hello.txt");
    let (ok, why) = write_ok(&w, &wa, "sa", &theirs);
    assert!(!ok);
    assert!(why.contains("another intent"), "{why}");
    let (ok, _) = hook(
        &w,
        &wa,
        "sa",
        None,
        "Edit",
        json!({"file_path": theirs.to_string_lossy()}),
    );
    assert!(!ok);
    let (ok, _) = bash(&w, &wa, "sa", &format!("echo x > {}", theirs.display()));
    assert!(!ok);
    // The other way round, too.
    let (ok, _) = write_ok(&w, &wb, "sb", &wa.join("src/hello.txt"));
    assert!(!ok);
    // A builder agent whose folder is the workspace root is told by its session's intent.
    let (ok, why) = hook(
        &w,
        &w.root,
        "sa",
        Some("builder"),
        "Write",
        json!({"file_path": theirs.to_string_lossy()}),
    );
    assert!(!ok, "{why}");
    // The checkpoint copies of the other intent are closed as well.
    let (ok, _) = write_ok(&w, &wa, "sa", &b.work_dir().join("K-1/src/hello.txt"));
    assert!(!ok);
    // A path under the work folder that no row names is closed.
    let (ok, _) = write_ok(&w, &w.root, "sa", &b.work_dir().join("U-9/src/x.txt"));
    assert!(!ok);
    let (ok, _) = write_ok(&w, &w.root, "sa", &w.root.join(".bf/work/default/zeta/U-1/x"));
    assert!(!ok);
}

#[test]
fn guard_intents_a_builder_is_denied_the_other_intents_records_receipts_pages_and_drafts() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let _ = start(&b);
    for p in [&a, &b] {
        for f in [
            p.records_dir().join("R-1.toml"),
            p.receipts_dir().join("x.json"),
            p.pages_dir().join("x.html"),
            p.drafts_dir().join("x.md"),
            p.idea_path(),
        ] {
            let (ok, why) = write_ok(&w, &wa, "sa", &f);
            assert!(!ok, "{} must be denied: {why}", f.display());
        }
    }
    let theirs = b.drafts_dir().join("x.md");
    let (ok, _) = bash(&w, &wa, "sa", &format!("echo x > {}", theirs.display()));
    assert!(!ok);
}

#[test]
fn guard_intents_a_session_writes_the_drafts_and_pages_of_its_own_intent_and_no_other() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    // Tied to the space and no intent, and a session the table has no row for.
    tie(&a, "sn", None);
    for (sid, own, other) in [("sa", &a, &b), ("sb", &b, &a)] {
        for f in [own.drafts_dir().join("n.md"), own.pages_dir().join("p.html")] {
            let (ok, why) = write_ok(&w, &w.root, sid, &f);
            assert!(ok, "{sid} writes {}: {why}", f.display());
        }
        for f in [other.drafts_dir().join("n.md"), other.pages_dir().join("p.html")] {
            let (ok, _) = write_ok(&w, &w.root, sid, &f);
            assert!(!ok, "{sid} must not write {}", f.display());
        }
        // Not the intent's folder as a whole: its locks, briefs and summary stay closed.
        for name in ["engine.lock", "briefs/U-1-builder.md", "summary.md"] {
            let (ok, _) = write_ok(&w, &w.root, sid, &own.intent_lock_path(name));
            assert!(!ok, "{sid} must not write {name}");
        }
        // A folder whose name only starts like the drafts folder is not the drafts folder.
        let like = PathBuf::from(format!("{}x/n.md", own.drafts_dir().display()));
        let (ok, _) = write_ok(&w, &w.root, sid, &like);
        assert!(!ok, "{}", like.display());
    }
    // A session tied to no intent is free: it writes any intent's drafts, pages and idea file.
    for sid in ["sn", UNTIED] {
        for p in [&a, &b] {
            for f in [p.drafts_dir().join("n.md"), p.pages_dir().join("p.html"), p.idea_path()] {
                let (ok, why) = write_ok(&w, &w.root, sid, &f);
                assert!(ok, "{sid} writes {}: {why}", f.display());
            }
        }
    }
}

#[test]
fn guard_intents_the_idea_file_is_written_from_the_main_checkout_by_its_own_intents_session() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    let (ok, why) = write_ok(&w, &w.root, "sa", &a.idea_path());
    assert!(ok, "{why}");
    let (ok, _) = write_ok(&w, &w.root, "sb", &a.idea_path());
    assert!(!ok);
    // Not from a working copy, though the session is the intent's own.
    let (ok, _) = write_ok(&w, &wa, "sa", &a.idea_path());
    assert!(!ok);
    // No other path under `factory/`.
    let (ok, _) = write_ok(&w, &w.root, "sa", &a.records_dir().join("R-1.toml"));
    assert!(!ok);
    let (ok, _) = write_ok(&w, &w.root, "sa", &w.root.join("factory/spaces/default/checks.json"));
    assert!(!ok);
    // A space's files in force are closed to every session.
    for f in [
        "factory/spaces/default/rules.toml",
        "factory/spaces/default/template.md",
        "factory/spaces/default/docs/a.md",
    ] {
        for sid in ["sa", "sb", "unknown"] {
            let (ok, _) = write_ok(&w, &w.root, sid, &w.root.join(f));
            assert!(!ok, "{sid} {f}");
        }
    }
}

#[test]
fn guard_intents_a_spaces_edit_copy_is_open_to_a_session_tied_to_no_intent_and_closed_to_a_tied_one() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    tie(&a, "sp", None);
    tie(&a, "sa", Some("alpha"));
    tie(&a, "sc", None);
    files::mark_conductor(&a, "sc").unwrap();
    let f = w.root.join(".bf/spaces/default/edit/rules.toml");
    for sid in ["sp", "sc", UNTIED] {
        let (ok, why) = write_ok(&w, &w.root, sid, &f);
        assert!(ok, "{sid}: {why}");
    }
    let (ok, _) = write_ok(&w, &w.root, "sa", &f);
    assert!(!ok);
    // The copy is closed to a session tied to an intent, from a working copy as well.
    let wa = start(&a);
    let (ok, _) = write_ok(&w, &wa, "sa", &f);
    assert!(!ok);
}

#[test]
fn guard_intents_a_section_older_than_its_intents_log_is_built_again() {
    // A command killed between its log and the table leaves a stale section; the next renewal, even by
    // another intent's command, builds it again (TH-7).
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    start(&b);
    let old = section(&table(&b), "alpha");
    bf::events::append(&a, "note", json!({"text": "the table was not written"})).unwrap();
    let head = bf::events::read_head(&a).unwrap();
    assert_ne!(head.count, old["count"].as_u64().unwrap());
    b.write_guard().unwrap();
    let s = section(&table(&b), "alpha");
    assert_eq!(s["count"].as_u64().unwrap(), head.count);
    assert_eq!(s["hash"], head.last_hash.as_str());
}

#[test]
fn guard_intents_two_renewing_commands_leave_both_sections_current() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    start(&b);
    let run = |p: Project| {
        std::thread::spawn(move || {
            for i in 0..1000 {
                if i % 50 == 0 {
                    bf::events::append(&p, "note", json!({"text": format!("n{i}")})).unwrap();
                }
                p.write_guard().unwrap();
            }
        })
    };
    let (ta, tb) = (run(a.clone()), run(b.clone()));
    ta.join().unwrap();
    tb.join().unwrap();
    // One more renewal by each reads the table the other left.
    a.write_guard().unwrap();
    let t = table(&a);
    for (p, intent) in [(&a, "alpha"), (&b, "beta")] {
        let head = bf::events::read_head(p).unwrap();
        let s = section(&t, intent);
        assert_eq!(s["count"].as_u64().unwrap(), head.count, "{intent}");
        assert_eq!(s["hash"], head.last_hash.as_str(), "{intent}");
    }
}

#[test]
fn guard_intents_a_second_intents_work_changes_no_file_of_the_first() {
    // T-4: hash every file of the first intent, drive the second, hash again.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    let state = a.state_dir();
    let mine = [
        w.root.join("factory/spaces/default/intents/alpha"),
        w.root.join(".bf/intents/default/alpha"),
        a.work_dir(),
        state.join("intents/default/alpha"),
    ];
    let snapshot = || {
        let mut v: Vec<(String, Vec<u8>)> = Vec::new();
        fn walk(p: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            if p.is_dir() {
                let mut es: Vec<_> = fs::read_dir(p).unwrap().flatten().collect();
                es.sort_by_key(|e| e.file_name());
                for e in es {
                    if e.file_name() == ".git" {
                        continue;
                    }
                    walk(&e.path(), out);
                }
            } else if let Ok(b) = fs::read(p) {
                out.push((p.to_string_lossy().to_string(), b));
            }
        }
        for m in &mine {
            walk(m, &mut v);
        }
        v
    };
    let before = snapshot();
    let wb = start(&b);
    fs::create_dir_all(wb.join("src")).unwrap();
    fs::write(wb.join("src/hello.txt"), "beta\n").unwrap();
    b.write_guard().unwrap();
    assert_eq!(snapshot(), before, "a file of the first intent changed");
}

#[test]
fn guard_intents_an_archived_intents_section_is_dropped() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    assert!(table(&a)["sections"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["intent"] == "alpha"));
    let (ok, why) = write_ok(&w, &wa, "sa", &wa.join("src/hello.txt"));
    assert!(ok, "{why}");
    bf::events::append_to(
        &a,
        &bf::events::Scope::Workspace,
        bf::events::Event::new(
            "intent.archived",
            json!({"space": "default", "intent": "alpha"}),
        ),
    )
    .unwrap();
    // Any renewal drops the section and the intent's entry: its working copies are closed.
    b.write_guard().unwrap();
    let t = table(&b);
    assert!(!t["sections"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["intent"] == "alpha"));
    assert!(!t["intents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["intent"] == "alpha"));
    let (ok, _) = write_ok(&w, &wa, "sa", &wa.join("src/hello.txt"));
    assert!(!ok, "the archived intent's copy must be closed");
}

#[test]
fn guard_intents_the_human_absent_entry_is_read_for_the_intent_of_the_session() {
    // R-74 acceptance 10: a session of the second intent asks as before while the first intent's flag is on.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    // The first intent's flag is on: the table is signed again with that section changed (the engine's own
    // writing of the entry is proved with the flag's tests, in `absent_flag`).
    let mut t = table(&a);
    for s in t["sections"].as_array_mut().unwrap() {
        if s["intent"] == "alpha" {
            s["absent"]["on"] = json!(true);
        }
    }
    assert_eq!(section(&t, "beta")["absent"]["on"], false);
    resign(&a, &mut t);
    let ask = json!({"questions": [{"question": "q", "header": "h", "multiSelect": false,
        "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}]}]});
    let (ok, _) = hook(&w, &w.root, "sa", None, "AskUserQuestion", ask.clone());
    assert!(!ok, "the first intent's flag is on");
    let (ok, why) = hook(&w, &w.root, "sb", None, "AskUserQuestion", ask);
    assert!(ok, "the second intent's session asks as before: {why}");
}

#[test]
fn guard_intents_a_working_copy_may_name_only_its_own_branch() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let _ = start(&b);
    for cmd in [
        "git branch -D bf/default/beta/U-1",
        "git branch -f bf/default/beta/K-1 HEAD",
        "git branch -m bf/default/alpha/U-1 bf/default/beta/U-9",
        "git branch -m renamed",
        "git branch other",
        "git checkout -b other",
        "git checkout -B bf/default/beta/U-1",
        "git switch -c other",
        "git switch -C bf/default/beta/U-1",
        "git branch -d bf/U-1",
        "git stash",
        "git stash list",
        "git stash pop",
        "git fetch . HEAD:bf/default/beta/U-1",
    ] {
        let (ok, why) = bash(&w, &wa, "sa", cmd);
        assert!(!ok, "must be denied: {cmd}\n{why}");
    }
    for cmd in [
        "git branch",
        "git branch --list",
        "git branch -a",
        "git branch --show-current",
        "git branch -vv",
        "git status --short",
        "git log --oneline -3",
        "git diff",
        "git add -A",
    ] {
        let (ok, why) = bash(&w, &wa, "sa", cmd);
        assert!(ok, "must pass: {cmd}\n{why}");
    }
}

#[test]
fn guard_intents_the_table_names_each_working_copys_own_branch_by_its_full_name() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    start(&b);
    let t = table(&b);
    for intent in ["alpha", "beta"] {
        for row in section(&t, intent)["worktrees"].as_array().unwrap() {
            let id = row["id"].as_str().unwrap();
            assert_eq!(row["branch"], format!("bf/default/{intent}/{id}").as_str());
        }
    }
}

#[test]
fn guard_intents_a_command_line_naming_a_lock_file_or_the_places_is_denied() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    let r = w.root.display().to_string();
    let places = bf::evidence::places_dir(&a).display().to_string();
    for cmd in [
        format!("cat {r}/.bf/locks/workspace.lock"),
        format!("flock {r}/.bf/locks/repo-code.lock true"),
        format!("rm {r}/.bf/locks/workspace.lock"),
        format!("touch {r}/.bf/intents/default/beta/engine.lock"),
        format!("echo x > {r}/.bf/engine.lock"),
        format!("ls {places}"),
        format!("rm -rf {places}/heavy-1"),
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", &cmd);
        assert!(!ok, "must be denied from the root: {cmd}\n{why}");
        let (ok, _) = bash(&w, &wa, "sa", &cmd);
        assert!(!ok, "must be denied from a working copy: {cmd}");
    }
    let (ok, _) = bash(&w, &w.root, "sa", "cat .bf/locks/workspace.lock");
    assert!(!ok);
    // A lock file of the code under work is the work, not the engine's.
    let (ok, why) = bash(&w, &wa, "sa", "cat Cargo.lock");
    assert!(ok, "{why}");
    let (ok, why) = bash(&w, &wa, "sa", &format!("cat {}/Cargo.lock", wa.display()));
    assert!(ok, "{why}");
}

fn signed_ckfix(state: &Path, key: &str, checkpoint: &str, files: &[&str]) {
    let body = json!({"checkpoint": checkpoint, "files": files, "existing": []});
    let sig = bf::util::hmac_sha256_hex(key.trim().as_bytes(), body.to_string().as_bytes());
    fs::create_dir_all(state).unwrap();
    fs::write(
        state.join("ckfix.json"),
        json!({"body": body, "sig": sig}).to_string(),
    )
    .unwrap();
}

#[test]
fn guard_intents_an_open_fix_of_a_second_intent_is_overlaid_on_its_own_copy_only() {
    // FU-93: the guard reads each intent's `ckfix.json`, so two intents with a checkpoint `K-1` each
    // keep their own fix's file set.
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let state = base.join("state");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("key"), "k").unwrap();
    let sa = state.join("intents/default/alpha");
    let sb = state.join("intents/default/beta");
    signed_ckfix(&sb, "k", "K-1", &["src/fixed.rs", "tests/"]);
    let mut t = json!({
        "state_dir": state.to_string_lossy(),
        "worktrees": [
            {"kind": "checkpoint", "id": "K-1", "path": "/w/alpha/K-1", "files": [], "state": sa.to_string_lossy()},
            {"kind": "checkpoint", "id": "K-1", "path": "/w/beta/K-1", "files": [], "state": sb.to_string_lossy()},
        ],
    });
    bf::ckfix::overlay(&mut t);
    assert_eq!(t["worktrees"][0]["files"], json!([]));
    assert_eq!(t["worktrees"][0]["sync"], Value::Null);
    assert_eq!(t["worktrees"][1]["files"], json!(["src/fixed.rs", "tests/"]));
    assert_eq!(t["worktrees"][1]["sync"], true);
    // A file signed with another key changes nothing.
    signed_ckfix(&sa, "other", "K-1", &["src/x.rs"]);
    bf::ckfix::overlay(&mut t);
    assert_eq!(t["worktrees"][0]["files"], json!([]));
    // A row of a table in today's form reads the workspace's own state folder.
    signed_ckfix(&state, "k", "K-1", &["src/old.rs"]);
    let mut old = json!({
        "state_dir": state.to_string_lossy(),
        "worktrees": [{"kind": "checkpoint", "id": "K-1", "path": "/w/K-1", "files": []}],
    });
    bf::ckfix::overlay(&mut old);
    assert_eq!(old["worktrees"][0]["files"], json!(["src/old.rs"]));
}

#[test]
fn guard_intents_the_rows_of_a_checkpoint_fix_come_from_its_intents_own_state() {
    // The engine side: the overlay file of an intent that is not the flat first one lies in that
    // intent's folder of the state, and the table's row of its checkpoint names that folder.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    start(&b);
    let t = table(&b);
    for intent in ["alpha", "beta"] {
        let s = section(&t, intent);
        let p = w.project("default", intent);
        assert_eq!(
            s["state"],
            p.state_dir().join("intents/default").join(intent).to_string_lossy().as_ref()
        );
        assert_eq!(
            bf::ckfix::overlay_path(&p).parent().unwrap().to_string_lossy(),
            s["state"].as_str().unwrap()
        );
    }
}

#[test]
fn guard_intents_a_table_in_todays_form_is_the_first_intents_until_a_second_has_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf/work/U-1")).unwrap();
    let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
        "deny_commands": [], "work_prefix": root.join(".bf/work").to_string_lossy(),
        "worktrees": [{"kind": "unit", "id": "U-1", "path": root.join(".bf/work/U-1").to_string_lossy(), "files": ["src/a.txt"]}]});
    fs::write(root.join(".bf/guard.json"), t.to_string()).unwrap();
    let fx = Fx::new();
    let call = |file: &Path| {
        let payload = json!({"tool_name": "Write", "tool_input": {"file_path": file.to_string_lossy()},
            "cwd": root.join(".bf/work/U-1").to_string_lossy(), "session_id": "s"});
        let o = fx.bf_stdin(&root, &["guard"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    let own = root.join(".bf/work/U-1/src/a.txt");
    assert!(!call(&own).contains("deny"), "the first intent's row works");
    assert!(call(&root.join(".bf/work/U-1/factory/policy.toml")).contains("deny"));
    // A second intent has working copies: the old form no longer verifies.
    fs::create_dir_all(root.join(".bf/work/default/beta/U-1")).unwrap();
    let out = call(&own);
    assert!(out.contains("deny"), "{out}");
    assert!(out.contains("older engine"), "{out}");
}

#[test]
fn guard_intents_a_session_tied_to_no_intent_is_not_guarded_and_a_tied_one_is() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let _ = start(&a);
    let wb = start(&b);
    tie(&a, "sa", Some("alpha"));
    tie(&a, "sp", None);
    let state = a.state_dir();
    let calls = |sid: &str| -> Vec<(&'static str, bool)> {
        let key = state.join("key");
        vec![
            ("write into the state folder", write_ok(&w, &w.root, sid, &key).0),
            (
                "write into another intent's drafts",
                write_ok(&w, &w.root, sid, &b.drafts_dir().join("n.md")).0,
            ),
            (
                "shell line into another intent's copy",
                bash(&w, &w.root, sid, &format!("echo x > {}/src/hello.txt", wb.display())).0,
            ),
            (
                "read of the state folder",
                hook(
                    &w,
                    &w.root,
                    sid,
                    None,
                    "Read",
                    json!({"file_path": key.to_string_lossy()}),
                )
                .0,
            ),
        ]
    };
    for sid in [UNTIED, "sp"] {
        for (what, ok) in calls(sid) {
            assert!(ok, "{sid}: {what} must be allowed");
        }
    }
    for (what, ok) in calls("sa") {
        assert!(!ok, "a tied session: {what} must be refused");
    }
}

#[test]
fn guard_intents_a_builder_of_a_session_tied_to_no_intent_is_free() {
    // A conductor that works only with `--intent` flags is never tied: it and its builders are free.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    let run = |cwd: &Path, file: &Path| {
        hook(
            &w,
            cwd,
            UNTIED,
            Some("builder"),
            "Write",
            json!({"file_path": file.to_string_lossy()}),
        )
        .0
    };
    assert!(run(&w.root, &wa.join("src/hello.txt")));
    assert!(run(&w.root, &wb.join("src/hello.txt")));
    assert!(run(&wa, &wb.join("src/hello.txt")));
    assert!(run(&wb, &wa.join("src/other.txt")));
}

#[test]
fn guard_intents_a_session_in_the_main_checkout_tied_to_one_intent_writes_no_copy_of_another() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let _ = start(&a);
    let wb = start(&b);
    tie(&a, "sa", Some("alpha"));
    let (ok, why) = write_ok(&w, &w.root, "sa", &wb.join("src/hello.txt"));
    assert!(!ok, "a listed file of another intent's copy: {why}");
    assert!(why.contains("another intent"), "{why}");
    let (ok, why) = bash(&w, &w.root, "sa", &format!("echo x > {}/src/hello.txt", wb.display()));
    assert!(!ok, "{why}");
}

#[test]
fn guard_intents_a_bare_lock_name_is_denied_when_the_command_runs_in_the_engines_folder() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    for cmd in [
        "cd .bf && flock engine.lock true",
        "cd .bf/locks && rm workspace.lock",
        "cd .bf && echo x > log.lock",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // The code under work keeps its own lock file.
    let (ok, why) = bash(&w, &wa, "sa", "cd src && cat Cargo.lock");
    assert!(ok, "{why}");
    let (ok, why) = bash(&w, &wa, "sa", "rm -f Cargo.lock");
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_a_session_with_no_row_is_free_to_ask_while_a_tied_one_is_not_when_the_flag_is_on() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    tie(&a, "sa", Some("alpha"));
    let mut t = table(&a);
    for s in t["sections"].as_array_mut().unwrap() {
        if s["intent"] == "alpha" {
            s["absent"]["on"] = json!(true);
        }
    }
    resign(&a, &mut t);
    let ask = json!({"questions": [{"question": "q", "header": "h", "multiSelect": false,
        "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}]}]});
    let (ok, why) = hook(&w, &w.root, UNTIED, None, "AskUserQuestion", ask.clone());
    assert!(ok, "a session tied to no intent asks: {why}");
    let (ok, _) = hook(&w, &w.root, "sa", None, "AskUserQuestion", ask);
    assert!(!ok, "a tied session asks while the flag is on");
}

#[test]
fn guard_intents_the_conductor_mark_reaches_the_table_from_a_command_that_appends_and_changes_no_freedom() {
    // The mark is set by the first event of the session's command; the table is renewed once the log's
    // lock is let go. A session tied to no intent is free with or without the mark.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    tie(&a, "sess-cond", None);
    let f = w.root.join(".bf/spaces/default/edit/rules.toml");
    let (ok, why) = write_ok(&w, &w.root, "sess-cond", &f);
    assert!(ok, "{why}");
    let o = w.bf_env(
        &["--space", "default", "--intent", "alpha", "unit", "start", "U-1"],
        &[("BF_SESSION", "sess-cond")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let t = table(&a);
    let row = t["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "sess-cond")
        .unwrap_or_else(|| panic!("{t}"));
    assert_eq!(row["conductor"], true, "{row}");
    let (ok, _) = write_ok(&w, &w.root, "sess-cond", &f);
    assert!(ok, "a session tied to no intent stays free with the mark");
}

#[test]
fn guard_intents_a_stamp_is_never_newer_than_the_rows_it_stands_on() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    start(&a);
    let writer = {
        let a = a.clone();
        std::thread::spawn(move || {
            for i in 0..100 {
                bf::events::append(&a, "note", json!({"text": format!("n{i}")})).unwrap();
            }
        })
    };
    for _ in 0..100 {
        b.write_guard().unwrap();
        let s = section(&table(&b), "alpha");
        let lines = fs::read_to_string(a.log_path()).unwrap().lines().count() as u64;
        assert!(s["count"].as_u64().unwrap() <= lines);
    }
    writer.join().unwrap();
    b.write_guard().unwrap();
    let head = bf::events::read_head(&a).unwrap();
    assert_eq!(section(&table(&b), "alpha")["count"].as_u64().unwrap(), head.count);
}

#[test]
fn guard_intents_a_fix_names_the_probe_files_its_review_asked_for_and_no_other_path() {
    // R-41, D-72: the files come from the probes the engine stored with the findings.
    let mut f = bf::events::CkFixOpen {
        findings: vec![
            json!({"title": "t", "probe": "p1", "probe_file": "tests/p1.rs", "probe_stored": "evidence/p1.rs"}),
            // Never stored by the engine, or not a path inside the copy: no file.
            json!({"title": "u", "probe": "p2", "probe_file": "tests/p2.rs"}),
            json!({"title": "v", "probe": "p3", "probe_file": "../x.rs", "probe_stored": "evidence/p3.rs"}),
            json!({"title": "w", "probe": "p4", "probe_file": "/etc/x", "probe_stored": "evidence/p4.rs"}),
            json!({"title": "x", "probe_file": "tests/p5.rs", "probe_stored": "evidence/p5.rs"}),
        ],
        ..Default::default()
    };
    assert_eq!(bf::ckfix::probe_files(&f), vec!["tests/p1.rs".to_string()]);
    // A fix that went through a review round: the findings now to fix are replaced, and the findings
    // the fix was opened for keep their probe files in the rows.
    let origin = json!({"title": "o", "probe": "p0", "probe_file": "tests/p0.rs", "probe_stored": "evidence/p0.rs"});
    f.origin_findings = vec![origin];
    f.findings = vec![
        json!({"title": "n", "probe": "p6", "probe_file": "tests/p6.rs", "probe_stored": "evidence/p6.rs"}),
    ];
    assert_eq!(
        bf::ckfix::probe_files(&f),
        vec!["tests/p6.rs".to_string(), "tests/p0.rs".to_string()]
    );
}

#[test]
fn guard_intents_a_session_outside_every_intent_is_free_to_write_any_copy_and_an_empty_id_is_not() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    tie(&a, "sp", None);
    // No row and a space only: free. An empty session id, which the harness never sends, is judged as
    // before: it writes no listed file of either copy.
    for (sid, free) in [(UNTIED, true), ("sp", true), ("", false)] {
        for f in [wa.join("src/hello.txt"), wb.join("src/hello.txt")] {
            let (ok, why) = write_ok(&w, &w.root, sid, &f);
            assert_eq!(ok, free, "{sid:?} wrote {}: {why}", f.display());
            let (ok, _) = bash(&w, &w.root, sid, &format!("echo x > {}", f.display()));
            assert_eq!(ok, free, "{sid:?} by the shell: {}", f.display());
        }
    }
}

#[test]
fn guard_intents_with_one_intent_at_work_an_untied_builder_makes_a_new_file_in_its_copy() {
    // The normal flow of a workspace with one intent: a conductor that works with `--intent` flags is
    // never tied, and its builder adds a file that is on no list.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    for sid in ["untied", ""] {
        for cwd in [&w.root, &wa] {
            let (ok, why) = hook(
                &w,
                cwd,
                sid,
                Some("builder"),
                "Write",
                json!({"file_path": wa.join("src/new_test.rs").to_string_lossy()}),
            );
            assert!(ok, "{sid:?} from {}: {why}", cwd.display());
        }
    }
}

#[test]
fn guard_intents_a_pattern_cannot_name_the_lock_folder_or_a_lock_file() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    for cmd in [
        "flock .bf/lo*/workspace.lo? true",
        "cd .bf/lo* && flock workspace.lo? true",
        "cd .bf && flock engine.loc? true",
        "cd .bf && flock workspace.lo* true",
        "cd .bf && rm [el]*.lock",
        "rm .bf/locks/work*",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // The briefs, a word `locks` and a lock file of the code stay open.
    for cmd in [
        "ls .bf/briefs/*",
        "cd .bf && grep -r locks briefs",
        "ls .bf/intents/default/alpha/drafts/locks",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    let (ok, why) = bash(&w, &wa, "sa", "ls Cargo.l*");
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_a_session_tied_to_an_archived_intent_still_meets_a_flag_that_is_on() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    let mut t = table(&a);
    // The first intent has no section any more (archived); the second's flag is on.
    let rest: Vec<Value> = t["sections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["intent"] != "alpha")
        .cloned()
        .map(|mut s| {
            s["absent"]["on"] = json!(true);
            s
        })
        .collect();
    t["sections"] = json!(rest);
    resign(&a, &mut t);
    let ask = json!({"questions": [{"question": "q", "header": "h", "multiSelect": false,
        "options": [{"label": "a", "description": "d"}, {"label": "b", "description": "d"}]}]});
    let (ok, _) = hook(&w, &w.root, "sa", None, "AskUserQuestion", ask);
    assert!(!ok);
}

#[test]
fn guard_intents_a_unit_of_each_of_two_intents_starts_at_the_same_moment() {
    // R-12: both start together; each working copy then allows its own writes and denies the other's.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
    let go = |p: Project| {
        let gate = gate.clone();
        std::thread::spawn(move || {
            gate.wait();
            bf::run::unit_start(&p, "U-1").unwrap();
        })
    };
    let (ta, tb) = (go(a.clone()), go(b.clone()));
    ta.join().unwrap();
    tb.join().unwrap();
    let (wa, wb) = (a.work_dir().join("U-1"), b.work_dir().join("U-1"));
    tie(&a, "sa", Some("alpha"));
    tie(&b, "sb", Some("beta"));
    assert!(write_ok(&w, &wa, "sa", &wa.join("src/hello.txt")).0);
    assert!(write_ok(&w, &wb, "sb", &wb.join("src/hello.txt")).0);
    assert!(!write_ok(&w, &wa, "sa", &wb.join("src/hello.txt")).0);
    assert!(!write_ok(&w, &wb, "sb", &wa.join("src/hello.txt")).0);
    let t = table(&a);
    for intent in ["alpha", "beta"] {
        assert!(section(&t, intent)["worktrees"].as_array().unwrap().len() >= 2, "{intent}");
    }
}

#[test]
fn guard_intents_a_line_of_two_hundred_kilobytes_of_brace_groups_is_judged_and_the_guard_survives() {
    // F-859: the count of spellings is one pass, so a very long line neither runs long nor overflows
    // the stack (the extended timing test holds the time).
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let flat = "{a,b}".repeat(40_000);
    let nested = "{a,{b,c}}".repeat(22_000);
    let deep = format!("{}x{}", "{".repeat(100_000), "}".repeat(100_000));
    for groups in [&flat, &nested, &deep] {
        let line = format!("echo y {groups}; rm .bf/locks/workspace.lock");
        assert!(line.len() > 190_000);
        let (ok, why) = bash(&w, &w.root, "sa", &line);
        assert!(!ok, "{why}");
        let (ok, why) = bash(&w, &w.root, "sa", &format!("echo y {groups}"));
        assert!(ok, "{why}");
    }
    // A long word that could name a lock is refused for it.
    let (ok, _) = bash(
        &w,
        &w.root,
        "sa",
        &format!("flock .bf/{flat}workspace.lock true"),
    );
    assert!(!ok);
}

#[test]
fn guard_intents_a_heavy_line_is_answered_for_every_agent_type_with_and_without_the_root_flag() {
    // F-863: the deadline holds for the whole decision, not for the shell pass alone, so an agent type
    // (whose own checks read the line first), the human-absent flag and the project search that runs
    // without `--root` are all inside it. Each call must come back refused.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    start(&a);
    let heavy = format!(
        "echo {}; rm .bf/locks/workspace.lock",
        "$(echo a)x".repeat(30_000)
    );
    let root = w.root.to_string_lossy().to_string();
    for absent in [false, true] {
        if absent {
            let mut t = table(&a);
            for s in t["sections"].as_array_mut().unwrap() {
                s["absent"]["on"] = json!(true);
            }
            resign(&a, &mut t);
        }
        for agent in [None, Some("builder"), Some("reviewer"), Some("designer"), Some("verifier")] {
            if absent && !matches!(agent, None | Some("builder")) {
                continue;
            }
            for with_root in [false, true] {
                let mut payload = json!({"tool_name": "Bash", "tool_input": {"command": heavy},
                    "cwd": root, "session_id": "sa"});
                if let Some(t) = agent {
                    payload["agent_type"] = json!(t);
                }
                let args: Vec<&str> = if with_root {
                    vec!["guard", "--root", &root]
                } else {
                    vec!["guard"]
                };
                let o = w.bf_stdin(&args, &payload.to_string());
                assert_eq!(o.code, 0, "{}", o.all());
                assert!(
                    o.stdout.contains("deny"),
                    "{agent:?} root={with_root} absent={absent}: {}",
                    o.stdout
                );
            }
        }
    }
}

/// Run `bf guard` in the workspace with a fault made in its judge (the test seam), and give back the
/// exit code and what it printed.
fn guard_with_fault(w: &TwoIntents, fault: &str, cmd: &str) -> (i32, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
        "cwd": w.root.to_string_lossy(), "session_id": "sa", "agent_type": "builder"})
    .to_string();
    let mut c = Command::new(bin());
    c.arg("guard")
        .current_dir(&w.root)
        .env("BF_STATE_HOME", &w.state_base)
        .env("BF_GUARD_TEST_CHILD", fault)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(payload.as_bytes()).ok();
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}

#[test]
fn guard_intents_every_way_the_judge_can_end_badly_gives_exactly_one_refusal() {
    // F-864: the hook's own process judges nothing; it runs the judge as a child and answers for it.
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    for fault in ["abort", "exit3", "silent", "garbage", "two", "allow", "alloc"] {
        let (code, out) = guard_with_fault(&w, fault, "echo hello");
        assert_eq!(code, 0, "{fault}: {out}");
        assert_eq!(out.trim().lines().count(), 1, "{fault}: {out}");
        let v: Value = serde_json::from_str(out.trim()).unwrap_or_else(|_| panic!("{fault}: {out}"));
        assert_eq!(
            v["hookSpecificOutput"]["permissionDecision"], "deny",
            "{fault}: {out}"
        );
    }
    // With no fault the same call is allowed: the answer is the judge's own.
    let (code, out) = guard_with_fault(&w, "none", "echo hello");
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "{}");
}

#[test]
fn guard_intents_a_stray_judge_variable_cannot_make_the_hook_its_own_judge() {
    // The judge is told by a hidden argument; an empty or leaked `BF_GUARD_JUDGE` changes nothing.
    use std::io::Write;
    use std::process::{Command, Stdio};
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": "echo hi"},
        "cwd": w.root.to_string_lossy(), "session_id": "sa"})
    .to_string();
    for value in ["", "1", "0"] {
        let mut c = Command::new(bin());
        c.arg("guard")
            .current_dir(&w.root)
            .env("BF_STATE_HOME", &w.state_base)
            .env("BF_GUARD_JUDGE", value)
            .env("BF_GUARD_TEST_CHILD", "abort")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().unwrap();
        child.stdin.take().unwrap().write_all(payload.as_bytes()).ok();
        let o = child.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout).to_string();
        assert_eq!(o.status.code(), Some(0), "{value:?}: {out}");
        assert_eq!(out.trim().lines().count(), 1, "{value:?}: {out}");
        assert!(out.contains("deny"), "{value:?}: {out}");
    }
}

#[test]
fn guard_intents_a_judge_that_never_answers_is_ended_and_refused() {
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let (code, out) = guard_with_fault(&w, "hang", "echo hello");
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.trim().lines().count(), 1, "{out}");
    assert!(out.contains("deny"), "{out}");
}

#[test]
fn guard_intents_a_folder_option_is_judged_the_same_inside_and_outside_a_working_copy() {
    // F-865: `env -C`, `make -C`, `tar -C`, `npm --prefix`, `--manifest-path` and `CDPATH`.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    let beta = "../../beta/U-1";
    for cmd in [
        format!("env -C {beta} rm src/a.txt"),
        format!("env --chdir={beta} rm src/a.txt"),
        format!("make -C {beta} all"),
        format!("tar -C {beta} -xf x.tar"),
        format!("npm --prefix {beta} install"),
        format!("cargo build --manifest-path {beta}/Cargo.toml"),
        "CDPATH=../../beta; cd U-1 && rm src/a.txt".to_string(),
        format!("env -C {} rm src/a.txt", wb.display()),
    ] {
        for agent in ["builder", "reviewer"] {
            let (ok, why) = hook(&w, &wa, "sa", Some(agent), "Bash", json!({"command": cmd}));
            assert!(!ok, "{agent}: {cmd}: {why}");
        }
    }
    for cmd in [
        "env -C .bf touch guard.json",
        "env -C .bf flock engine.lock true",
        "CDPATH=.bf; cd locks && touch x",
        "git -C .bf status",
        "tar -C .bf -xf x.tar",
    ] {
        for agent in [None, Some("builder")] {
            let (ok, why) = hook(&w, &w.root, "sa", agent, "Bash", json!({"command": cmd}));
            assert!(!ok, "{agent:?}: {cmd}: {why}");
        }
    }
    // A folder inside the copy, and a plain `cd`, stay open.
    for cmd in ["env -C src ls", "make -C . all", "cd src && ls"] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_a_folder_the_guard_cannot_know_refuses_the_lock_rule_and_the_write_rule() {
    // F-866: `cd -`, `popd`, `pushd +1`, `cd ~-`, `$OLDPWD`, `cd $(...)`.
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    for cmd in [
        "cd - && touch x",
        "popd && touch x",
        "pushd +1 && touch x",
        "cd ~- && touch x",
        "cd $(echo .bf) && touch x",
        "cd - && flock Cargo.lock true",
        "cat ~-/locks/workspace.lock",
        "cat $OLDPWD/locks/workspace.lock",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    let (ok, why) = bash(&w, &w.root, "sa", "cd - && echo hi");
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_the_guard_follows_cd_dash_and_pushd_popd_along_a_line() {
    // F-875: the ordinary round trips of a builder are not unknown folders.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    for cmd in [
        "cd src; cd -; echo x > src/a.txt",
        "pushd src && popd && echo x > src/a.txt",
        "cd src && cd .. && cd - && echo x > a.txt",
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
    // A round trip that leaves the copy is still refused.
    let (ok, why) = hook(
        &w,
        &wa,
        "sa",
        Some("builder"),
        "Bash",
        json!({"command": "cd ../../.. && cd - && echo x > src/a.txt"}),
    );
    assert!(!ok, "{why}");
}

#[test]
fn guard_intents_searching_for_a_lock_name_or_naming_it_in_a_message_is_not_touching_it() {
    // F-875: what a builder does daily. A real operand of a lock stays refused.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    let long_message = format!(
        "git commit -m \"$(cat <<'EOF'\nU-14: judge the lock rule by its spellings\n\n{}\nEOF\n)\"",
        "The engine.lock and workspace.lock names stay out of the way of the rule. ".repeat(60)
    );
    for cmd in [
        "rg -n workspace.lock src",
        "grep -rn engine.lock src",
        "find . -name '*.lock'",
        "git commit -m \"fix engine.lock handling in .bf/locks/workspace.lock\"",
        "git commit -am 'rename workspace.lock'",
        "grep -C 2 engine.lock src/a.txt",
        "T=$(mktemp -d); cp src/a.txt $T/",
        "cargo nextest run --package=bf guard_intents::",
        "CARGO_BUILD_JOBS=4 cargo build --release",
        "git add -A && git status --short",
        "cargo fmt -p bf",
        "rustfmt --edition 2021 src/main.rs",
        "bf evidence run X-20 --unit U-1 -- cargo nextest run --package=bf guard_intents::",
        "bf unit restore U-1 crates/bf/tests/common/fixfx.rs --token abc",
        long_message.as_str(),
    ] {
        {
            let agent = "builder";
            let (ok, why) = hook(&w, &wa, "sa", Some(agent), "Bash", json!({"command": cmd}));
            assert!(ok, "{agent}: {}: {why}", &cmd[..cmd.len().min(80)]);
        }
    }
    // `-C` of git's own commands (copy detection, context lines) is no folder. (Inside a working copy
    // git keeps the older, stricter option list, which this unit does not change.)
    for cmd in [
        "git log -C --stat",
        "git diff -C HEAD~1",
        "git blame -C src/a.txt",
        "git grep -C 3 workspace",
    ] {
        for agent in [None, Some("reviewer")] {
            let (ok, why) = hook(&w, &w.root, "sa", agent, "Bash", json!({"command": cmd}));
            assert!(ok, "{agent:?}: {cmd}: {why}");
        }
    }
    for cmd in [
        "rm .bf/locks/workspace.lock",
        "flock .bf/locks/engine.lock true",
        "touch .bf/engine.lock",
        "echo x > .bf/locks/workspace.lock",
        "cd .bf && rm engine.lock",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_the_standard_folder_options_of_a_build_are_judged_by_where_they_point() {
    // F-876: inside the copy or a temporary folder they pass; into another intent's copy or `.bf`, not.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    let beta = "../../beta/U-1";
    for cmd in [
        "make -C . all".to_string(),
        "make -sC src all".to_string(),
        "make --dir=src all".to_string(),
        "cargo build --target-dir target/x".to_string(),
        "cargo build --target-dir /tmp/bf-target".to_string(),
        "CARGO_TARGET_DIR=/tmp/bf-target cargo build".to_string(),
        "cargo build --manifest-path Cargo.toml".to_string(),
        "git -C . status".to_string(),
        "tar -C /tmp/bf-x -xf /tmp/a.tar".to_string(),
        "tar -cf /tmp/a.tar -C src .".to_string(),
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
    for cmd in [
        format!("make -C {beta} all"),
        format!("make -sC {beta} all"),
        format!("make --dir={beta} all"),
        format!("cargo build --target-dir {beta}/target"),
        format!("CARGO_TARGET_DIR={beta}/target cargo build"),
        format!("cargo build --manifest-path {beta}/Cargo.toml"),
        format!("git -C {beta} status"),
        format!("tar -C {beta} -xf x.tar"),
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(!ok, "{cmd}: {why}");
    }
    for cmd in [
        "make -C .bf all",
        "make -sC .bf all",
        "git -C .bf status",
        "tar -C .bf -xf x.tar",
        "cargo build --target-dir .bf/t",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
}

const KINDS: [Option<&str>; 8] = [
    None,
    Some("builder"),
    Some("reviewer"),
    Some("designer"),
    Some("verifier"),
    Some("fix-designer"),
    Some("knowledge-writer"),
    Some("rule-proposer"),
];

#[test]
fn guard_intents_a_find_that_writes_is_refused_above_the_copies_and_allowed_inside_one() {
    // F-891: from the project folder it would walk into every intent's copy.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    let writes = [
        "find . -name .DS_Store -delete",
        "find . -name \"*.orig\" -delete",
        "find . -name \"*.pyc\" -exec rm -f {} +",
        "find . -name \"*.rs\" -exec sed -i \"\" s/a/b/ {} +",
        "find . -type f -execdir chmod 600 {} ;",
        "find .bf/work -name x -delete",
        "find . -name '*.pyc' -print0 | xargs -0 rm -f",
    ];
    for kind in KINDS {
        for cmd in writes {
            let (ok, why) = hook(&w, &w.root, "sa", kind, "Bash", json!({"command": cmd}));
            assert!(!ok, "{kind:?} {cmd}: {why}");
        }
        let (_, why) = hook(&w, &w.root, "sa", kind, "Bash", json!({"command": writes[0]}));
        // The writer of a note of code knowledge is refused every shell write outside its drafts folder, by
        // its own rule (R-24), which names the drafts folder.
        let named = if kind == Some("knowledge-writer") {
            "drafts folder"
        } else {
            "inside your own copy"
        };
        assert!(why.contains(named), "{why}");
        // Only listing, and a find inside the copy, stay allowed.
        for cmd in ["find . -name '*.rs'", "find . -name '*.orig' -print", "find . -name x -exec cat {} +"] {
            let (ok, why) = hook(&w, &w.root, "sa", kind, "Bash", json!({"command": cmd}));
            assert!(ok, "{kind:?} {cmd}: {why}");
        }
    }
    for cmd in [
        "find . -name '*.pyc' -delete",
        "find src -name '*.orig' -delete",
        "find . -name '*.pyc' -exec rm -f {} +",
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
    // From inside a copy, one that starts above it is refused.
    for cmd in ["find ../.. -name '*.orig' -delete", "find ../../beta -name x -delete"] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(!ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_a_file_list_from_a_walk_above_the_copies_is_refused_for_any_writer() {
    // F-891: `rm $(find .)`, `sed -i ... $(grep -rl ...)`, and a find that execs an unknown program.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    let writes = [
        "rm $(find . -name '*.orig')",
        "rm `find . -name '*.orig'`",
        "for f in $(find . -name '*.orig'); do rm \"$f\"; done",
        "sed -i '' 's/foo/bar/' $(grep -rl foo .)",
        "perl -pi -e 's/a/b/' $(grep -rl foo .)",
        "touch $(find . -name x)",
        "rustfmt $(find . -name '*.rs')",
        "mv $(rg -l foo .) /tmp/x",
        "chmod 600 $(fd -HI orig .)",
        "files=$(find . -name x); rm $files",
        "find . -name '*.rs' -exec rustfmt {} +",
        "find . -name '*.rs' -exec gsed -i s/a/b/ {} +",
        "find . -name '*.go' -exec gofmt -w {} +",
        "find . -name '*.ts' -exec npx prettier --write {} +",
        "find . -name '*.py' -exec black {} +",
        "find . -name '*.txt' -exec dos2unix {} +",
        "find . -name '*.txt' -exec xattr -c {} +",
        "find . -name '*.txt' -exec python3 fix.py {} +",
        "find . -name '*.txt' -ok rm {} ;",
    ];
    let reads = [
        "ls $(find . -name '*.orig')",
        "wc -l $(grep -rl foo .)",
        "echo $(find . -name x)",
        "for f in $(find . -name x); do echo \"$f\"; done",
        "find . -name '*.rs' -exec grep -l foo {} +",
        "find . -name '*.rs' -exec cat {} +",
    ];
    for kind in KINDS {
        for cmd in writes {
            let (ok, why) = hook(&w, &w.root, "sa", kind, "Bash", json!({"command": cmd}));
            assert!(!ok, "{kind:?} {cmd}: {why}");
        }
        for cmd in reads {
            let (ok, why) = hook(&w, &w.root, "sa", kind, "Bash", json!({"command": cmd}));
            assert!(ok, "{kind:?} {cmd}: {why}");
        }
    }
    let (_, why) = bash(&w, &w.root, "sa", "rm $(find . -name '*.orig')");
    assert!(why.contains("inside your own copy"), "{why}");
    for cmd in [
        "rm $(find . -name '*.orig')",
        "sed -i '' 's/foo/bar/' $(grep -rl foo src)",
        "rustfmt $(find src -name '*.rs')",
        "find . -name '*.rs' -exec rustfmt {} +",
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
    for cmd in [
        "rm $(find ../.. -name '*.orig')",
        "sed -i '' s/a/b/ $(grep -rl foo ../..)",
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(!ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_an_exported_cargo_target_dir_is_judged_like_the_prefix_form() {
    // F-878.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    let beta = "../../beta/U-1";
    for cmd in [
        "export CARGO_TARGET_DIR=/tmp/bf-target; cargo build".to_string(),
        "export CARGO_TARGET_DIR=target/x; cargo build".to_string(),
        "env CARGO_TARGET_DIR=/tmp/bf-target cargo build".to_string(),
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(ok, "{cmd}: {why}");
    }
    for cmd in [
        format!("export CARGO_TARGET_DIR={beta}/target; cargo build"),
        format!("declare -x CARGO_TARGET_DIR={beta}/target; cargo build"),
        format!("env CARGO_TARGET_DIR={beta}/target cargo build"),
        format!("CARGO_TARGET_DIR={beta}/target cargo build"),
    ] {
        let (ok, why) = hook(&w, &wa, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(!ok, "{cmd}: {why}");
    }
    for cmd in [
        "export CARGO_TARGET_DIR=.bf/t; cargo build",
        "declare -x CARGO_TARGET_DIR=.bf/t; cargo build",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_the_word_dotglob_in_a_text_is_not_a_change_of_what_globs_match() {
    // F-879.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    for cmd in [
        "echo 'set dotglob'; ls src/*.txt",
        "rg -n dotglob src/*.txt",
        "git commit -m 'explain dotglob' ; ls src/*.txt",
        "echo GLOBIGNORE; ls src/*.txt",
    ] {
        let (ok, why) = bash(&w, &wa, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    for cmd in [
        "shopt -s dotglob; cd ?bf && flock engine.lock true",
        "bash -O dotglob -c 'cd ?bf && flock engine.lock true'",
        "bash -c 'shopt -s dotglob; cd ?bf && flock engine.lock true'",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_dotglob_or_globignore_on_a_line_makes_every_glob_word_undecided() {
    // F-868.
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    for cmd in [
        "shopt -s dotglob; cd ?bf && flock engine.lock true",
        "GLOBIGNORE=x; cd ?bf && flock engine.lock true",
        "bash -O dotglob -c 'cd ?bf && flock engine.lock true'",
        "shopt -s dotglob; ls *.rs",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    let (ok, why) = bash(&w, &w.root, "sa", "ls *.rs");
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_ordinary_lines_that_look_like_lock_paths_are_allowed() {
    // F-869. What stays refused: a variable nothing set, a `$(...)` used as a write target.
    let w = TwoIntents::new();
    let wa = start(&w.project("default", "alpha"));
    for cmd in [
        "D=src; ls $D/locks",
        "D=fixtures; cat $D/engine.lock",
        "ls ../out/{a..z}{0..9}",
    ] {
        let (ok, why) = bash(&w, &wa, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    // The refusal says what to do.
    let (ok, why) = bash(&w, &w.root, "sa", "CDPATH=.bf; cd locks && touch x");
    assert!(!ok);
    assert!(why.contains("Write the path out in full"), "{why}");
}

#[test]
fn guard_intents_a_group_counts_the_same_when_it_is_counted_and_when_it_is_expanded() {
    // F-861: a range of a long number was read as text by the count and expanded by the expansion.
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let zeros = "0".repeat(50);
    for k in [20, 24, 30] {
        let groups = format!("{{{zeros}1..2}}").repeat(k);
        let (ok, why) = bash(&w, &w.root, "sa", &format!("echo x{groups}"));
        assert!(ok, "{k}: {why}");
        let (ok, why) = bash(
            &w,
            &w.root,
            "sa",
            &format!("echo x{groups}; rm .bf/locks/workspace.lock"),
        );
        assert!(!ok, "{k}: {why}");
        // The write-target path expands the same groups; it must come back too.
        let _ = bash(&w, &w.root, "sa", &format!("rm x{groups}"));
    }
}

#[test]
fn guard_intents_a_group_too_big_to_list_that_could_spell_the_engines_folder_is_refused() {
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let fill = "{,}".repeat(8);
    for cmd in [
        format!("python3 -c 'import os,sys; os.remove(sys.argv[1])' .bf/{{engine.lock,x}}{fill}"),
        format!("flock .bf/{{engine.lock,x}}{fill} true"),
        format!("cat .bf/{{locks/workspace.lock,x}}{fill}"),
        format!("ls .bf/{{locks,x}}{fill}"),
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", &cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // A big group of numbers or of names with no dot is no path of the engine.
    for cmd in [format!("echo x{fill}{fill}"), "echo {1..100} {a..z}{a..z}{a..z}".to_string()] {
        let (ok, why) = bash(&w, &w.root, "sa", &cmd);
        assert!(ok, "{cmd}: {why}");
    }
}

#[test]
fn guard_intents_lines_that_made_the_other_passes_run_long_are_decided() {
    // F-862: the lines the review measured; each names a lock file, so each is refused, by its
    // content or, when the guard runs out of its budget, for that.
    let w = TwoIntents::new();
    start(&w.project("default", "alpha"));
    let l = ".bf/locks/workspace.lock";
    let lines = [
        format!("echo {}; rm {l}", "$(echo a)".repeat(8000)),
        format!("{}rm {l}", (0..8000).map(|i| format!("A{i}=x; ")).collect::<String>()),
        format!("{}cd {} && rm {l}", "cd a && ".repeat(700), "../".repeat(700)),
        format!("{}flock engine.lock true", "cd .bf && ".repeat(1000)),
    ];
    for line in lines {
        let (ok, why) = bash(&w, &w.root, "sa", &line);
        assert!(!ok, "{}: {why}", &line[..40]);
    }
}

#[test]
fn guard_intents_a_free_builder_may_step_into_any_copy_and_a_tied_one_may_not_by_a_folder_change() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    let wb = start(&b);
    tie(&a, "sp", None);
    for (sid, free) in [(UNTIED, true), ("sp", true), ("", false)] {
        for to in [&wb, &wa] {
            let t = to.display();
            for cmd in [
                format!("cd {t} && echo x > src/zzz.txt"),
                format!("cd {t} && rm src/a.txt"),
                format!("pushd {t} && rm src/a.txt"),
                format!("(cd {t} && rm src/a.txt)"),
                format!("git -C {t} status"),
                format!("make -C {t} all"),
                format!("env -C {t} touch src/zzz.txt"),
            ] {
                let (ok, why) = hook(&w, &w.root, sid, Some("builder"), "Bash", json!({"command": cmd}));
                assert_eq!(ok, free, "{sid:?}: {cmd}: {why}");
            }
        }
    }
    // A builder tied to alpha cannot enter beta's copy by any folder change; it may enter its own.
    tie(&a, "sa", Some("alpha"));
    let t = wb.display();
    for cmd in [
        format!("pushd {t} && rm src/a.txt"),
        format!("(cd {t} && rm src/a.txt)"),
        format!("git -C {t} status"),
        format!("make -C {t} all"),
        format!("env -C {t} touch src/zzz.txt"),
    ] {
        let (ok, why) = hook(&w, &w.root, "sa", Some("builder"), "Bash", json!({"command": cmd}));
        assert!(!ok, "tied: {cmd}: {why}");
    }
    let cmd = format!("cd {} && echo x > src/zzz.txt", wb.display());
    let (ok, why) = hook(&w, &w.root, "sa", Some("builder"), "Bash", json!({"command": cmd}));
    assert!(!ok, "{why}");
    let cmd = format!("cd {} && echo x > src/hello.txt", wa.display());
    let (ok, why) = hook(&w, &w.root, "sa", Some("builder"), "Bash", json!({"command": cmd}));
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_an_intent_with_only_an_open_checkpoint_fix_counts_as_at_work() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let wa = start(&a);
    // Beta has a checkpoint copy with an open fix and no unit.
    let mut t = table(&b);
    let bsec = t["sections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["intent"] == "beta")
        .unwrap();
    let copy = w.root.join(".bf/work/default/beta/K-1");
    fs::create_dir_all(copy.join("src")).unwrap();
    bsec["worktrees"] = json!([{"space": "default", "intent": "beta", "kind": "checkpoint", "id": "K-1",
        "path": copy.to_string_lossy(), "files": ["src/fixed.rs"], "sync": true,
        "branch": "bf/default/beta/K-1"}]);
    resign(&b, &mut t);
    for sid in [""] {
        for f in [copy.join("src/fixed.rs"), wa.join("src/hello.txt")] {
            let (ok, why) = hook(
                &w,
                &w.root,
                sid,
                Some("builder"),
                "Write",
                json!({"file_path": f.to_string_lossy()}),
            );
            assert!(!ok, "{sid:?} wrote {}: {why}", f.display());
        }
    }
    let (ok, _) = write_ok(&w, &w.root, "", &wa.join("src/hello.txt"));
    assert!(!ok);
}

#[test]
fn guard_intents_with_one_intent_and_its_own_checkpoint_copies_the_flow_stays_as_today() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    for sid in ["untied", ""] {
        let (ok, why) = hook(
            &w,
            &w.root,
            sid,
            Some("builder"),
            "Write",
            json!({"file_path": wa.join("src/new_test.rs").to_string_lossy()}),
        );
        assert!(ok, "{sid:?}: {why}");
    }
}

#[test]
fn guard_intents_brace_lists_and_bracket_classes_cannot_name_a_lock() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let wa = start(&a);
    for cmd in [
        "cd .bf && flock engine.[l]ock true",
        "cd .bf && flock engine.loc[k] true",
        "cd .bf && flock engine.{lock,x} true",
        "flock .bf/engine.{lock,x} true",
        "flock .bf/lo{cks,}/workspace.lock true",
        "flock .bf/{locks,x}/workspace.lock true",
        "cd .bf/lo{cks,} && flock workspace.loc{k,} true",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // A range of letters or numbers can spell a lock too.
    for cmd in [
        "flock .bf/engine.loc{j..l} true",
        "cd .bf && flock workspace.loc{j..l} true",
        "flock .bf/lo{b..d}ks/x true",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // A word the guard cannot judge by its spellings that could reach the engine's folder without
    // spelling it (a glob, or a climb out of the folder) is refused as well.
    let f7 = "{,}".repeat(7);
    for cmd in [
        format!("flock .?f/{{engine.lock,x}}{f7} true"),
        format!("flock .*f/{{engine.lock,x}}{f7} true"),
        format!("flock */{{engine.lock,x}}{f7} true"),
        format!("ls .?f/{{locks,x}}{f7}"),
        // A brace that never closes, or a quoted one, does not hide a group after it.
        "flock x{/../.bf/engine.loc{k,j} true".to_string(),
        "flock x'{'/../.bf/engine.loc{k,j} true".to_string(),
        "python3 -c 'import os,sys; os.remove(sys.argv[1])' x{/../.bf/engine.loc{k,j}".to_string(),
        "ls x{/../.bf/lo{c,x}ks".to_string(),
        // A variable the line set, in the plain form and in the braced one, and one nothing set.
        "D=.bf; flock $D/engine.lock true".to_string(),
        "D=.bf; flock ${D}/engine.lock true".to_string(),
        "D=.bf; cat $D/locks/workspace.lock".to_string(),
        "flock $UNSET/engine.lock true".to_string(),
        "D=.bf; cd $D && flock engine.lock true".to_string(),
        "cd .?f && flock engine.lock true".to_string(),
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", &cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    let (ok, why) = bash(
        &w,
        &wa,
        "sa",
        &format!("flock ../../../../{{engine.lock,x}}{f7} true"),
    );
    assert!(!ok, "{why}");
    // Ordinary words with a big range are not for the engine's folder.
    for cmd in [
        "touch buffer.{1..100}",
        "echo file{1..70}.bak",
        "mkdir -p build/{a..z}{0..9}",
        "D=src; ls $D/main.rs",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    // Stepped ranges too, also inside `bash -c`.
    for cmd in [
        "flock .bf/engine.loc{k..k..1} true",
        "flock .bf/engine.loc{j..l..1} true",
        "cd .bf && flock engine.loc{j..l..1} true",
        "flock .bf/lo{b..d..1}ks/x true",
        "bash -c \"flock .bf/engine.loc{j..l..1} true\"",
        "flock .bf/engine.loc{j..l..0} true",
    ] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(!ok, "{cmd}: {why}");
    }
    // More spellings than the cap are not expanded: a word is refused when a lock could be named, and
    // only then.
    let many = format!("flock .bf/{}workspace.lock true", "{a,b}".repeat(30));
    let (ok, why) = bash(&w, &w.root, "sa", &many);
    assert!(!ok, "{why}");
    for cmd in ["echo {1..100}", "for i in {1..100}; do echo $i; done", "echo {1..3} {a..c}"] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    let many = format!("echo x{}", "{a,b}".repeat(30));
    let (ok, why) = bash(&w, &w.root, "sa", &many);
    assert!(ok, "{why}");
    for cmd in ["ls .bf/briefs/*", "cd .bf && grep -r locks briefs", "ls .bf/{briefs,x}"] {
        let (ok, why) = bash(&w, &w.root, "sa", cmd);
        assert!(ok, "{cmd}: {why}");
    }
    let (ok, why) = bash(&w, &wa, "sa", "ls Cargo.l*");
    assert!(ok, "{why}");
}

#[test]
fn guard_intents_a_tied_session_is_sent_from_the_shared_drafts_to_its_own() {
    // J17 finding 5: a designer of a tied session wrote the workspace's shared `.bf/drafts/` and was told
    // that factory records are the engine's. The refusal now names the folders it writes.
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    tie(&a, "sa", Some("alpha"));
    for rel in [".bf/drafts/idea-questions.json", ".bf/pages/x.html"] {
        let (ok, why) = write_ok(&w, &w.root, "sa", &w.root.join(rel));
        assert!(!ok, "{rel}");
        assert!(why.contains("bf hand-in"), "{rel}: {why}");
        assert!(
            why.contains(&a.layout.root_relative(&a.drafts_dir())),
            "{rel}: {why}"
        );
    }
    // Its own drafts stay open.
    let (ok, why) = write_ok(&w, &w.root, "sa", &a.drafts_dir().join("idea-questions.json"));
    assert!(ok, "{why}");
}
