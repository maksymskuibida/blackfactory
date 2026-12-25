//! The look at a space's files with its memo of stamps and its one replay of the workspace log (C-67,
//! D-246): a file found equal is not read again while its stamp stands, a forged memo is not used, a
//! write the engine did not make is found whatever its size and its change time, and the look leaves
//! the state a full replay of the log gives.

use crate::common;
use bf::events;
use bf::loadstats::{get_at, Kind};
use bf::spacefiles::{self, Change};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

const SPACE: &str = "default";

fn accept(fx: &Fx, space: &str, rel: &str, text: &str) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    spacefiles::write(
        &p,
        &lock,
        space,
        &[Change::put(rel, text.as_bytes().to_vec())],
        "space.edit.accepted",
        json!({"change": "t"}),
    )
    .unwrap();
}

fn in_force(fx: &Fx, space: &str, rel: &str) -> PathBuf {
    spacefiles::space_dir(&fx.project(), space).join(rel)
}

/// The memo of a space, wherever the state folder keeps it.
fn memo_path(fx: &Fx, space: &str) -> PathBuf {
    fn walk(dir: &std::path::Path, space: &str, out: &mut Option<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                walk(&path, space, out);
            } else if path.file_name().is_some_and(|n| n == "look.stamps")
                && path
                    .parent()
                    .and_then(|d| d.file_name())
                    .is_some_and(|n| n == space)
            {
                *out = Some(path);
            }
        }
    }
    let mut found = None;
    walk(&fx.project().state_dir(), space, &mut found);
    found.unwrap_or_else(|| panic!("no look.stamps of {space}"))
}

/// The stamps are kept only for files whose times are 2 seconds behind the look.
fn settle() {
    std::thread::sleep(std::time::Duration::from_millis(2300));
}

fn put_backs(fx: &Fx) -> Vec<Value> {
    events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .into_iter()
        .filter(|e| e["kind"] == "space.edit.put_back")
        .collect()
}

/// A rewrite of the same size, the modification time put back to what it was.
fn rewrite_same_size(path: &std::path::Path, text: &str) {
    let before = fs::metadata(path).unwrap();
    assert_eq!(before.len() as usize, text.len());
    fs::write(path, text).unwrap();
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(before.modified().unwrap()).unwrap();
}

fn settled_fixture() -> Fx {
    let fx = Fx::new();
    accept(&fx, SPACE, "documents/stamp1.md", "aaaa\n");
    accept(&fx, SPACE, "documents/stamp2.md", "cccc\n");
    settle();
    spacefiles::look(&fx.project());
    fx
}

#[test]
fn a_file_rewritten_with_its_size_and_modification_time_kept_is_found_and_put_back() {
    let fx = settled_fixture();
    memo_path(&fx, SPACE);
    assert!(put_backs(&fx).is_empty());
    let file = in_force(&fx, SPACE, "documents/stamp1.md");
    rewrite_same_size(&file, "bbbb\n");
    spacefiles::look(&fx.project());
    assert_eq!(fs::read_to_string(&file).unwrap(), "aaaa\n");
    let put = put_backs(&fx);
    assert_eq!(put.len(), 1, "{put:?}");
    assert_eq!(put[0]["path"], "documents/stamp1.md");
    assert_eq!(put[0]["word"], "changed");
}

#[test]
fn a_memo_with_a_forged_entry_or_a_changed_byte_is_not_used() {
    let fx = settled_fixture();
    let memo = memo_path(&fx, SPACE);
    let file = in_force(&fx, SPACE, "documents/stamp1.md");
    rewrite_same_size(&file, "bbbb\n");
    // The memo made to say what the rewritten file shows now, with the tag it had.
    let text = fs::read_to_string(&memo).unwrap();
    let (tag, body) = text.split_once('\n').unwrap();
    let mut v: Value = serde_json::from_str(body).unwrap();
    let now = fs::metadata(&file).unwrap();
    {
        use std::os::unix::fs::MetadataExt;
        for row in v["entries"].as_array_mut().unwrap() {
            if row[0] == "documents/stamp1.md" {
                row[3] = json!(now.ctime() * 1_000_000_000 + now.ctime_nsec());
                row[4] = json!(now.ino());
            }
        }
    }
    let forged = format!("{tag}\n{v}");
    fs::write(&memo, &forged).unwrap();
    spacefiles::look(&fx.project());
    assert_eq!(fs::read_to_string(&file).unwrap(), "aaaa\n");
    assert_eq!(put_backs(&fx).len(), 1);
    // The memo is made again, whole and under its tag.
    let again = fs::read_to_string(&memo).unwrap();
    assert_ne!(again, forged);
    // A changed byte of the tag: the memo is not used, the look makes it again.
    let mut bytes = again.clone().into_bytes();
    bytes[0] = if bytes[0] == b'0' { b'1' } else { b'0' };
    fs::write(&memo, &bytes).unwrap();
    spacefiles::look(&fx.project());
    assert_eq!(fs::read_to_string(&memo).unwrap(), again);
}

/// A look that comes right after a write keeps no stamp of the file, so a rewrite in the same moment, which
/// could show the same times, is still found by the next look.
#[test]
fn a_file_rewritten_right_after_the_look_is_read_and_put_back_by_the_next_look() {
    let fx = Fx::new();
    accept(&fx, SPACE, "documents/stamp1.md", "aaaa\n");
    spacefiles::look(&fx.project());
    let file = in_force(&fx, SPACE, "documents/stamp1.md");
    rewrite_same_size(&file, "bbbb\n");
    assert!(put_backs(&fx).is_empty());
    spacefiles::look(&fx.project());
    assert_eq!(fs::read_to_string(&file).unwrap(), "aaaa\n");
    assert_eq!(put_backs(&fx).len(), 1);
}

#[test]
fn a_file_rewritten_while_the_look_runs_is_read_and_put_back_by_the_next_look() {
    let fx = Fx::new();
    accept(&fx, SPACE, "documents/stamp1.md", "aaaa\n");
    settle();
    let mut child = hermetic(Command::new(bin()))
        .args(["doctor"])
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_HOLD_AT", "look.stamps")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let mut held = String::new();
    err.read_line(&mut held).unwrap();
    assert!(held.contains("look.stamps"), "{held}");
    // The look has read the file and waits before it writes its memo.
    let file = in_force(&fx, SPACE, "documents/stamp1.md");
    rewrite_same_size(&file, "bbbb\n");
    drop(child.stdin.take());
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut err, &mut rest).unwrap();
    child.wait_with_output().unwrap();
    assert!(put_backs(&fx).is_empty());
    spacefiles::look(&fx.project());
    assert_eq!(fs::read_to_string(&file).unwrap(), "aaaa\n");
    assert_eq!(put_backs(&fx).len(), 1);
}

fn second_space(fx: &Fx, name: &str) {
    let words = format!("Make a new space called {name}.");
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": words,
        "session_id": "sess-new"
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
        json!({"type": "user", "message": {"role": "user", "content": words}})
    );
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()))
        .unwrap();
    let o = fx.bf_env(
        &fx.root,
        &["space", "new", name, "--quote", &words],
        "",
        &[("BF_SESSION", "sess-new")],
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

fn two_spaces_with_put_backs() -> Fx {
    let fx = Fx::new();
    second_space(&fx, "docs");
    for space in [SPACE, "docs"] {
        accept(&fx, space, "documents/x1.md", "one\n");
        accept(&fx, space, "documents/x2.md", "two\n");
    }
    for space in [SPACE, "docs"] {
        fs::write(in_force(&fx, space, "documents/x1.md"), "changed\n").unwrap();
        fs::write(in_force(&fx, space, "documents/x2.md"), "also changed\n").unwrap();
    }
    fx
}

#[test]
fn two_spaces_with_put_backs_in_one_look_leave_the_state_of_a_full_replay() {
    let fx = two_spaces_with_put_backs();
    let p = fx.project();
    let (_, st) = spacefiles::look_state(&p);
    let st = st.unwrap();
    let log = events::load_workspace_log(&p).unwrap();
    assert!(log.chain_ok, "{:?}", log.chain_error);
    let full = bf::state::workspace::replay_log(&log);
    assert_eq!(format!("{st:?}"), format!("{full:?}"));
    assert_eq!(st.count as usize, log.events.len());
    assert_eq!(put_backs(&fx).len(), 4);
    for space in [SPACE, "docs"] {
        assert_eq!(
            fs::read_to_string(in_force(&fx, space, "documents/x1.md")).unwrap(),
            "one\n"
        );
    }
}

#[test]
fn one_look_replays_the_workspace_log_once() {
    let fx = two_spaces_with_put_backs();
    let p = fx.project();
    let before = get_at(Kind::LogLoads, events::head::Place::Workspace);
    let (_, st) = spacefiles::look_state(&p);
    let after = get_at(Kind::LogLoads, events::head::Place::Workspace);
    assert!(st.is_some());
    assert_eq!(after - before, 1);
    assert_eq!(put_backs(&fx).len(), 4);
}

/// One look of the workspace is one walk of file facts, whatever the number of
/// spaces, and a workspace with no space has none.
#[test]
fn one_look_counts_one_walk_of_file_facts_on_known_files() {
    let fx = settled_fixture();
    let p = fx.project();
    let before = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    spacefiles::look(&p);
    let after = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    assert_eq!(
        after - before,
        1,
        "one space with two known files, nothing changed"
    );
}

#[test]
fn one_look_of_two_spaces_counts_one_walk_of_file_facts() {
    let fx = two_spaces_with_put_backs();
    let p = fx.project();
    let before = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    spacefiles::look_state(&p);
    let after = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    assert_eq!(after - before, 1, "two spaces, four put backs");
}

#[test]
fn a_look_of_a_workspace_with_no_space_counts_no_walk_of_file_facts() {
    let fx = Fx::new();
    let p = fx.project();
    let (_, st) = spacefiles::look_state(&p);
    let spaces = st.map(|s| s.spaces.len()).unwrap_or(0);
    assert_eq!(spaces, 0, "the fixture holds a space");
    let before = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    spacefiles::look(&p);
    let after = get_at(Kind::FileFactWalks, events::head::Place::Intent);
    assert_eq!(after - before, 0);
}
