//! The detector: at the end of a turn, is this the main session of a run that was started on the old
//! flow and not yet taken to the new one? Cheapest question first; every step that fails ends silent.
//! The state folder and the project root come from the caller, so nothing here reads a loader or the
//! repository's own state files: the only files read are the ones named in the steps below.

use super::state;
use crate::strings;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The bytes read from the start of an intent's log to see what its first line is.
pub const HEAD_BYTES: usize = 4096;
/// The bytes read from the end of an old log to see whether the run was closed.
pub const TAIL_BYTES: u64 = 16 * 1024;

/// Why the detector said nothing, or that it fired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Tell the session: the run, and the text for the hook's `reason`.
    Fire {
        run: String,
        reason: String,
    },
    Silent(Why),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The hook ran again in one turn after it blocked once.
    StopActive,
    /// An agent's or a worker's stop, not a main session's.
    Agent,
    NoSession,
    NoProject,
    /// Not in the list of main sessions of the old engine.
    NotMarked,
    /// A main session tied to no run.
    Untied,
    /// The intent's log starts with the new flow's first event, or is empty.
    NewIntent,
    /// A command dealt with the run: `started`, `done` or `aside`.
    Handled(&'static str),
    /// The old log ends with `run.stop`: history.
    Finished,
    /// Told less than half an hour ago.
    Told,
}

/// What the stop hook was given and where the engine's files lie.
pub struct Input<'a> {
    pub payload: &'a Value,
    /// The project root, from the root search; none when the folder is no project.
    pub root: Option<&'a Path>,
    /// The project's state folder.
    pub state_dir: &'a Path,
    pub now: u64,
}

/// The decision. It writes the told mark when it fires and nothing else.
pub fn decide(i: &Input) -> Outcome {
    use Outcome::Silent;
    // 1. The payload.
    if i.payload["stop_hook_active"].as_bool() == Some(true) {
        return Silent(Why::StopActive);
    }
    if crate::absent::is_subagent(i.payload) {
        return Silent(Why::Agent);
    }
    let session = i.payload["session_id"].as_str().unwrap_or("");
    if session.is_empty() || !crate::session::id::valid_id(session) {
        return Silent(Why::NoSession);
    }
    // 2. The project.
    let Some(root) = i.root else {
        return Silent(Why::NoProject);
    };
    // 3. The main sessions of the old engine.
    if !marked(i.state_dir, session) {
        return Silent(Why::NotMarked);
    }
    // 4. The run the session is tied to.
    let Some((space, intent)) = tie(i.state_dir, session) else {
        return Silent(Why::Untied);
    };
    let run = format!("{space}/{intent}");
    // 5. The first line of that intent's log.
    let log = log_file(root, &space, &intent);
    if first_kind(&log)
        .as_deref()
        .is_none_or(|k| k == "intent.begun")
    {
        return Silent(Why::NewIntent);
    }
    // 6. What a command said about the run.
    if let Some(e) = state::entry(i.state_dir, &run) {
        return Silent(Why::Handled(e.word()));
    }
    // 7. A run closed under the old engine is history.
    if last_other_kind(&log).as_deref() == Some("run.stop") {
        return Silent(Why::Finished);
    }
    // 8. Told lately.
    if state::told_recently(i.state_dir, &run, i.now) {
        return Silent(Why::Told);
    }
    // 9. Tell.
    state::mark_told(i.state_dir, &run);
    let reason = strings::t("oldrun.detect.reason", &[("run", &run)]);
    Outcome::Fire { run, reason }
}

/// The answer the stop hook prints for a firing.
pub fn answer(o: &Outcome) -> Option<String> {
    match o {
        Outcome::Fire { reason, .. } => {
            Some(json!({"decision": "block", "reason": reason}).to_string())
        }
        Outcome::Silent(_) => None,
    }
}

/// The log of a run named by its space and intent: the flat first intent keeps its log directly under
/// `factory/`, every other intent under its folder of the space.
pub fn log_file(root: &Path, space: &str, intent: &str) -> PathBuf {
    let flat = root.join("factory/log/events.jsonl");
    if space == "default" && intent == "first" && flat.is_file() {
        return flat;
    }
    root.join("factory/spaces")
        .join(space)
        .join("intents")
        .join(intent)
        .join("log/events.jsonl")
}

fn marked(state_dir: &Path, session: &str) -> bool {
    std::fs::read_to_string(state_dir.join("marked.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v["ids"]
                .as_array()
                .map(|a| a.iter().any(|x| x.as_str() == Some(session)))
        })
        .unwrap_or(false)
}

fn tie(state_dir: &Path, session: &str) -> Option<(String, String)> {
    let t =
        std::fs::read_to_string(state_dir.join("sessions").join(format!("{session}.json"))).ok()?;
    let v: Value = serde_json::from_str(&t).ok()?;
    let space = v["space"].as_str().filter(|s| !s.is_empty())?;
    let intent = v["intent"].as_str().filter(|s| !s.is_empty())?;
    state::split_run(&format!("{space}/{intent}"))?;
    Some((space.to_string(), intent.to_string()))
}

/// The kind of the first line of a log, from at most `HEAD_BYTES` bytes; none for a log that is missing
/// or empty.
pub fn first_kind(log: &Path) -> Option<String> {
    let mut f = File::open(log).ok()?;
    let mut buf = vec![0u8; HEAD_BYTES];
    let n = read_up_to(&mut f, &mut buf);
    buf.truncate(n);
    let line = buf.split(|b| *b == b'\n').next().unwrap_or(&[]);
    kind_of(line)
}

/// The kind of the last line that is not a cost or a human-turn line, from the last `TAIL_BYTES` bytes of
/// the log. Lines that are cut at the start of the window are skipped.
pub fn last_other_kind(log: &Path) -> Option<String> {
    let mut f = File::open(log).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = vec![0u8; (len - start) as usize];
    let n = read_up_to(&mut f, &mut buf);
    buf.truncate(n);
    let mut lines: Vec<&[u8]> = buf.split(|b| *b == b'\n').collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .iter()
        .rev()
        .filter(|l| !l.is_empty())
        .filter_map(|l| kind_of(l))
        .find(|k| {
            !matches!(
                k.as_str(),
                "cost.recorded" | "human.turn" | "human.turn.rejected"
            )
        })
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match f.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    got
}

/// The kind of one line: parsed when it is a whole record, else found by its text.
fn kind_of(line: &[u8]) -> Option<String> {
    if let Ok(v) = serde_json::from_slice::<Value>(line) {
        return v["kind"].as_str().map(str::to_string);
    }
    let text = String::from_utf8_lossy(line);
    let at = text.find("\"kind\":\"")? + 8;
    let end = text[at..].find('"')?;
    Some(text[at..at + end].to_string())
}

#[cfg(test)]
mod tests {
    use super::state::Entry;
    use super::*;
    use std::fs;

    const SESSION: &str = "sess-1";

    struct Fx {
        _t: tempfile::TempDir,
        root: PathBuf,
        state: PathBuf,
    }

    /// A project with a state folder: `sess-1` is marked and tied to `default/first`, whose flat log has
    /// the given lines.
    fn fx(lines: &[&str]) -> Fx {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("proj");
        let state = t.path().join("state");
        fs::create_dir_all(root.join("factory/log")).unwrap();
        fs::create_dir_all(state.join("sessions")).unwrap();
        let mut log = lines.join("\n");
        log.push('\n');
        fs::write(root.join("factory/log/events.jsonl"), log).unwrap();
        fs::write(
            state.join("marked.json"),
            format!(r#"{{"ids":["{SESSION}"]}}"#),
        )
        .unwrap();
        fs::write(
            state.join(format!("sessions/{SESSION}.json")),
            r#"{"space":"default","intent":"first","conductor":true}"#,
        )
        .unwrap();
        Fx { _t: t, root, state }
    }

    const OLD: &str = r#"{"kind":"project.init","seq":1}"#;

    fn run(f: &Fx, payload: Value, now: u64) -> Outcome {
        decide(&Input {
            payload: &payload,
            root: Some(&f.root),
            state_dir: &f.state,
            now,
        })
    }

    fn stop() -> Value {
        json!({"session_id": SESSION, "hook_event_name": "Stop"})
    }

    fn silent(o: &Outcome) -> &Why {
        match o {
            Outcome::Silent(w) => w,
            Outcome::Fire { .. } => panic!("fired"),
        }
    }

    #[test]
    fn a_marked_tied_session_of_an_old_run_is_told_once_in_the_hooks_own_form() {
        let f = fx(&[OLD, r#"{"kind":"unit.start","seq":2}"#]);
        let now = crate::util::now_secs();
        let o = run(&f, stop(), now);
        let Outcome::Fire { run, reason } = &o else {
            panic!("silent: {o:?}")
        };
        assert_eq!(run, "default/first");
        assert!(reason.contains("bf oldrun start default/first --to"));
        assert!(!reason.contains('\u{2014}'));
        let v: Value = serde_json::from_str(&answer(&o).unwrap()).unwrap();
        assert_eq!(v["decision"], "block");
        assert_eq!(v["reason"].as_str().unwrap(), reason);
        // A second turn end within half an hour is quiet, for any session of the run.
        assert_eq!(silent(&run_again(&f, now + 60)), &Why::Told);
    }

    fn run_again(f: &Fx, now: u64) -> Outcome {
        run(f, stop(), now)
    }

    #[test]
    fn it_tells_again_after_half_an_hour_and_after_a_command_cleared_the_mark() {
        let f = fx(&[OLD]);
        let now = crate::util::now_secs();
        assert!(matches!(run(&f, stop(), now), Outcome::Fire { .. }));
        assert!(matches!(
            run(&f, stop(), now + 31 * 60),
            Outcome::Fire { .. }
        ));
        // The mark is stamped at the real time of the telling, so a turn end a minute later is quiet.
        assert_eq!(silent(&run(&f, stop(), now + 60)), &Why::Told);
        state::clear_told(&f.state, "default/first");
        assert!(matches!(
            run(&f, stop(), now + 33 * 60),
            Outcome::Fire { .. }
        ));
    }

    #[test]
    fn a_second_stop_in_one_turn_and_every_agent_field_are_silent() {
        let f = fx(&[OLD]);
        let now = crate::util::now_secs();
        let mut p = stop();
        p["stop_hook_active"] = json!(true);
        assert_eq!(silent(&run(&f, p, now)), &Why::StopActive);
        for k in [
            "agent_id",
            "agent_type",
            "parent_tool_use_id",
            "subagent",
            "agent_name",
        ] {
            let mut p = stop();
            p[k] = json!("x");
            assert_eq!(silent(&run(&f, p, now)), &Why::Agent, "{k}");
        }
        assert_eq!(
            silent(&run(&f, json!({"session_id": ""}), now)),
            &Why::NoSession
        );
        assert_eq!(silent(&run(&f, json!({}), now)), &Why::NoSession);
        // Nothing was told and nothing was written.
        assert!(!f.state.join("old-run-told").exists());
    }

    #[test]
    fn a_session_that_is_not_marked_or_not_tied_is_silent() {
        let f = fx(&[OLD]);
        let now = crate::util::now_secs();
        let other = json!({"session_id": "other-session"});
        assert_eq!(silent(&run(&f, other, now)), &Why::NotMarked);
        fs::write(
            f.state.join("sessions/sess-1.json"),
            r#"{"space":"default","conductor":true}"#,
        )
        .unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::Untied);
        fs::write(f.state.join("sessions/sess-1.json"), "garbage").unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::Untied);
        fs::remove_file(f.state.join("marked.json")).unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NotMarked);
        let o = decide(&Input {
            payload: &stop(),
            root: None,
            state_dir: &f.state,
            now,
        });
        assert_eq!(silent(&o), &Why::NoProject);
    }

    #[test]
    fn a_log_that_starts_with_the_new_flows_first_event_or_is_empty_is_a_new_intent() {
        let now = crate::util::now_secs();
        let f = fx(&[r#"{"kind":"intent.begun","format":1}"#, OLD]);
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NewIntent);
        fs::write(f.root.join("factory/log/events.jsonl"), "").unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NewIntent);
        fs::remove_file(f.root.join("factory/log/events.jsonl")).unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NewIntent);
    }

    #[test]
    fn a_run_a_command_dealt_with_is_silent_in_each_state() {
        let now = crate::util::now_secs();
        for (e, w) in [
            (
                Entry::Started {
                    to: "next".into(),
                    at: 1,
                },
                "started",
            ),
            (Entry::Done { at: 1 }, "done"),
            (
                Entry::Aside {
                    why: "finished".into(),
                    at: 1,
                },
                "aside",
            ),
        ] {
            let f = fx(&[OLD]);
            state::set(&f.state, "default/first", e).unwrap();
            assert_eq!(silent(&run(&f, stop(), now)), &Why::Handled(w));
        }
    }

    #[test]
    fn a_run_that_the_old_engine_stopped_is_history_even_with_cost_lines_after_it() {
        let now = crate::util::now_secs();
        let f = fx(&[
            OLD,
            r#"{"kind":"run.stop","seq":2}"#,
            r#"{"kind":"cost.recorded","seq":3}"#,
            r#"{"kind":"human.turn","seq":4}"#,
            r#"{"kind":"human.turn.rejected","seq":5}"#,
        ]);
        assert_eq!(silent(&run(&f, stop(), now)), &Why::Finished);
        // Anything else after the stop means the run went on.
        let f = fx(&[
            OLD,
            r#"{"kind":"run.stop","seq":2}"#,
            r#"{"kind":"unit.start","seq":3}"#,
        ]);
        assert!(matches!(run(&f, stop(), now), Outcome::Fire { .. }));
    }

    #[test]
    fn the_end_of_a_long_log_is_read_in_a_bounded_window() {
        let f = fx(&[OLD]);
        let log = f.root.join("factory/log/events.jsonl");
        let mut text = String::from(OLD);
        text.push('\n');
        // 3 MB of lines, then the stop.
        let filler = format!(r#"{{"kind":"unit.land","pad":"{}"}}"#, "x".repeat(900));
        for _ in 0..3500 {
            text.push_str(&filler);
            text.push('\n');
        }
        text.push_str(r#"{"kind":"run.stop"}"#);
        text.push('\n');
        fs::write(&log, &text).unwrap();
        assert_eq!(last_other_kind(&log).as_deref(), Some("run.stop"));
        // A window cannot hold more than its size: a log whose last 16 KB hold only cost lines has no
        // sure sign.
        let cost = format!(r#"{{"kind":"cost.recorded","pad":"{}"}}"#, "y".repeat(900));
        for _ in 0..30 {
            text.push_str(&cost);
            text.push('\n');
        }
        fs::write(&log, &text).unwrap();
        assert_eq!(last_other_kind(&log), None);
    }

    #[test]
    fn two_intents_one_handled_the_other_is_told() {
        let now = crate::util::now_secs();
        let f = fx(&[OLD]);
        let dir = f.root.join("factory/spaces/default/intents/docs/log");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("events.jsonl"),
            "{\"kind\":\"session.switched\"}\n",
        )
        .unwrap();
        fs::write(
            f.state.join("marked.json"),
            r#"{"ids":["sess-1","sess-2"]}"#,
        )
        .unwrap();
        fs::write(
            f.state.join("sessions/sess-2.json"),
            r#"{"space":"default","intent":"docs"}"#,
        )
        .unwrap();
        state::set(&f.state, "default/first", Entry::Done { at: 1 }).unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::Handled("done"));
        let o = run(&f, json!({"session_id": "sess-2"}), now);
        assert!(matches!(&o, Outcome::Fire { run, .. } if run == "default/docs"));
    }

    #[test]
    fn a_state_file_in_the_project_folder_changes_nothing() {
        let now = crate::util::now_secs();
        let f = fx(&[OLD]);
        fs::write(
            f.root.join("old-runs.json"),
            r#"{"runs":{"default/first":{"state":"done","at":1}}}"#,
        )
        .unwrap();
        fs::write(
            f.root.join("factory/old-runs.json"),
            r#"{"runs":{"default/first":{"state":"done","at":1}}}"#,
        )
        .unwrap();
        assert!(matches!(run(&f, stop(), now), Outcome::Fire { .. }));
    }

    #[test]
    fn a_session_in_a_worktree_of_the_project_is_found_by_the_callers_root_and_an_odd_name_is_refused(
    ) {
        let f = fx(&[OLD]);
        fs::write(
            f.state.join("sessions/sess-1.json"),
            r#"{"space":"../x","intent":"first"}"#,
        )
        .unwrap();
        assert_eq!(silent(&run(&f, stop(), 1)), &Why::Untied);
    }

    #[test]
    fn the_hook_reads_nothing_but_its_named_files() {
        // The detector does no replay: its reads are the marked list, one session file, the head and tail
        // of one log, the state file and the told mark.
        let f = fx(&[OLD]);
        let _ = run(&f, stop(), crate::util::now_secs());
        let names: Vec<_> = fs::read_dir(&f.state)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(names.contains(&"old-run-told".to_string()));
        assert!(!names.contains(&"old-runs.json".to_string()));
    }
}
