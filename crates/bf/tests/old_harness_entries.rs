//! Every hook entry the harness of before the switch installed is still answered, with no error: the
//! frozen copy of its settings and of the stop script (`fixtures/old_harness`, never changed with the
//! live harness files) is run as the harness would run it, in a project of the old shape, in one of
//! the one flow and in none. And a hook of a session tied to a run of the old flow writes nothing to
//! that run's log or spool.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SETTINGS: &str = include_str!("fixtures/old_harness/settings.fragment.json");
const MAP_STALE: &str = include_str!("fixtures/old_harness/map-stale.sh");

/// Every command of the frozen settings: the status line and each hook entry, with the event it is
/// registered for.
fn entries() -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(SETTINGS).unwrap();
    let mut out = vec![(
        "statusLine".to_string(),
        v["statusLine"]["command"].as_str().unwrap().to_string(),
    )];
    for (event, groups) in v["hooks"].as_object().unwrap() {
        for g in groups.as_array().unwrap() {
            for h in g["hooks"].as_array().unwrap() {
                out.push((event.clone(), h["command"].as_str().unwrap().to_string()));
            }
        }
    }
    out
}

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Run one entry's command as the harness does: through a shell, in the project's folder, with the
/// project folder in `CLAUDE_PROJECT_DIR` and `bf` on the path, the payload on standard input.
fn run_entry(fx: &Fx, bin_dir: &Path, command: &str, stdin: &str) -> Ran {
    use std::io::Write;
    let path = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut child = hermetic(Command::new("sh"))
        .arg("-c")
        .arg(command)
        .current_dir(&fx.root)
        .env("PATH", path)
        .env("CLAUDE_PROJECT_DIR", &fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).ok();
    let o = child.wait_with_output().unwrap();
    Ran {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

/// A folder with `bf` (the engine under test) and the stop script of the frozen harness, as a project
/// of before the switch would hold it under `.claude/hooks`.
fn install(fx: &Fx) -> tempfile::TempDir {
    let bin_dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(bin(), bin_dir.path().join("bf")).unwrap();
    let hooks = fx.root.join(".claude/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("map-stale.sh"), MAP_STALE).unwrap();
    bin_dir
}

fn payload(event: &str, root: &Path, session: Option<&str>) -> String {
    let mut v = json!({
        "cwd": root.to_string_lossy(),
        "hook_event_name": event,
        "permission_mode": "default",
        "transcript_path": "",
        "tool_name": "Bash",
        "tool_input": {"command": "ls"},
        "prompt": "go on",
        "message": "Claude is waiting for your input",
        "stop_hook_active": false,
    });
    if let Some(s) = session {
        v["session_id"] = json!(s);
    }
    v.to_string()
}

fn answered_without_error(what: &str, r: &Ran) {
    assert_eq!(r.code, 0, "{what}: exit {} {}{}", r.code, r.stdout, r.stderr);
    assert!(r.stderr.is_empty(), "{what}: stderr {}", r.stderr);
    let out = r.stdout.trim();
    // The status line prints one line of text; every hook prints one JSON object or nothing.
    if !out.is_empty() && !what.starts_with("statusLine") {
        let v: Value = serde_json::from_str(out)
            .unwrap_or_else(|e| panic!("{what}: stdout is not one JSON object ({e}): {out}"));
        assert!(v.is_object(), "{what}: {out}");
    }
}

fn every_entry(fx: &Fx, session: Option<&str>) {
    let bin_dir = install(fx);
    for (event, command) in entries() {
        let status_line = event == "statusLine";
        let guard = command.contains("bf guard");
        let realistic = payload(&event, &fx.root, session);
        let what = format!("{event}: {command}");
        answered_without_error(&what, &run_entry(fx, bin_dir.path(), &command, &realistic));
        // Garbage and nothing on standard input: the hook ends quietly. The guard alone refuses what it
        // cannot read.
        if !guard && !status_line {
            for junk in ["", "not json at all", "[1, 2"] {
                answered_without_error(
                    &format!("{what} with {junk:?}"),
                    &run_entry(fx, bin_dir.path(), &command, junk),
                );
            }
        }
    }
}

#[test]
fn every_old_entry_is_answered_in_a_project_of_the_old_shape() {
    let fx = Fx::new();
    every_entry(&fx, None);
    every_entry(&fx, Some("s-old-1"));
}

#[test]
fn every_old_entry_is_answered_in_an_intent_of_the_one_flow() {
    let fx = Fx::light_intent();
    every_entry(&fx, None);
    every_entry(&fx, Some("s-light-1"));
}

#[test]
fn every_old_entry_is_answered_where_there_is_no_project() {
    let fx = Fx::new();
    let empty = tempfile::tempdir().unwrap();
    let bin_dir = install(&fx);
    let hooks = empty.path().join(".claude/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("map-stale.sh"), MAP_STALE).unwrap();
    for (event, command) in entries() {
        let mut c = hermetic(Command::new("sh"));
        let path = format!(
            "{}:{}",
            bin_dir.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        c.arg("-c")
            .arg(&command)
            .current_dir(empty.path())
            .env("PATH", path)
            .env("CLAUDE_PROJECT_DIR", empty.path())
            .env("BF_STATE_HOME", &fx.state_base)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        {
            use std::io::Write;
            let p = payload(&event, empty.path(), Some("s-none-1"));
            child.stdin.take().unwrap().write_all(p.as_bytes()).ok();
        }
        let o = child.wait_with_output().unwrap();
        let r = Ran {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        };
        if command.contains("bf guard") {
            continue;
        }
        answered_without_error(&format!("{event}: {command} with no project"), &r);
    }
}

/// Every file of the intent's log folder and of the spool of the turns, with its bytes.
fn snapshot(fx: &Fx) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, only_turns: bool, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, only_turns, out);
            } else if !only_turns || p.to_string_lossy().contains("/turns/") {
                out.insert(p.clone(), fs::read(&p).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    // The log folder of the intent in hand (its log, head and sidecars) and the spool of the turns.
    if let Some(dir) = fx.project().log_path().parent() {
        walk(dir, false, &mut out);
    }
    walk(&fx.state_base, true, &mut out);
    out
}

#[test]
fn a_session_of_a_run_of_the_old_flow_writes_nothing_in_any_hook() {
    let fx = Fx::new().old_run();
    // The session is tied to the run of the old flow, as the engine of before tied it.
    let p = fx.project();
    let file = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: Some(p.intent().to_string()),
        ..Default::default()
    };
    bf::session::files::write(&p, "s-old-1", &file).unwrap();
    // The picture is taken before the first hook runs.
    let before = snapshot(&fx);
    assert!(!before.is_empty());
    every_entry(&fx, None);
    every_entry(&fx, Some("s-old-1"));
    let after = snapshot(&fx);
    let changed: Vec<_> = after
        .iter()
        .filter(|(k, v)| before.get(*k) != Some(v))
        // The lock of the spool, which the whole workspace shares, is an empty file and no write to the run.
        .filter(|(k, v)| !(k.ends_with("turns/follow.lock") && v.is_empty()))
        .map(|(k, _)| k.display().to_string())
        .chain(
            before
                .keys()
                .filter(|k| !after.contains_key(*k))
                .map(|k| format!("gone: {}", k.display())),
        )
        .collect();
    assert!(
        changed.is_empty(),
        "the hooks wrote to a run of the old flow: {changed:?}"
    );
}

#[test]
fn the_check_above_would_see_a_write() {
    // The same hook in an intent of the one flow writes the human's word to its log, so the snapshot above
    // compares something.
    let fx = Fx::new();
    let before = snapshot(&fx);
    let o = fx.human("a word of the human");
    assert_eq!(o.code, 0, "{}", o.all());
    let after = snapshot(&fx);
    assert_ne!(before, after);
}
