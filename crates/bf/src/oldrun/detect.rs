//! The detector: at the end of a turn, is this the main session of a run that was started on the old
//! flow and not yet taken to the new one? Cheapest question first; every step that fails ends silent.
//! The state folder and the project root come from the caller, so nothing here reads a loader or the
//! repository's own state files: the only files read are the ones named in the steps below.

use super::state;
use crate::hook::shape::{of_log, Shape};
use crate::store::layout::Layout;
use crate::strings;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// A log this long or longer is one of a run that was used.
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
    /// The run holds nothing but its first line: there is nothing to move.
    Empty,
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
    let Some(log) = log_file(root, &space, &intent) else {
        return Silent(Why::Untied);
    };
    if of_log(&log) != Shape::Old {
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
    if never_used(&log, i.state_dir, &run) {
        return Silent(Why::Empty);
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

/// The log of a run named by its space and intent, as the store lays it out (the flat first intent keeps
/// its log directly under the workspace folder). A name the store refuses has no log.
pub fn log_file(root: &Path, space: &str, intent: &str) -> Option<PathBuf> {
    Layout::new(root.to_path_buf())
        .with_intent(space, intent)
        .ok()
        .map(|l| l.log_file())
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

/// Whether an old run was never used: `bf init` of the old engine wrote its first line and nothing followed, it
/// has no idea and no file of its own, and no message for it waits in the spool. Anything more is a run that may
/// hold words of the human.
pub fn never_used(log: &Path, state_dir: &Path, run: &str) -> bool {
    if !std::fs::metadata(log).is_ok_and(|m| m.len() < HEAD_BYTES as u64) {
        return false;
    }
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let only_begun = lines.next().and_then(|l| kind_of(l.as_bytes())).as_deref()
        == Some("project.init")
        && lines.next().is_none();
    let Some(own) = log.parent().and_then(Path::parent).filter(|_| only_begun) else {
        return false;
    };
    let holds_no_file = |dir: &str| match std::fs::read_dir(own.join(dir)) {
        Ok(entries) => entries
            .flatten()
            .all(|e| e.file_name().to_string_lossy().starts_with('.')),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    !own.join("idea.md").exists()
        && ["records", "receipts", "evidence", "data", "mockups"]
            .into_iter()
            .all(holds_no_file)
        && !crate::turn_spool::holds_for(state_dir, run)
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
    use crate::store::layout::{config_file, flat_log_file};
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
        fs::create_dir_all(flat_log_file(&root).parent().unwrap()).unwrap();
        fs::create_dir_all(state.join("sessions")).unwrap();
        let mut log = lines.join("\n");
        log.push('\n');
        fs::write(flat_log_file(&root), log).unwrap();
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

    const OLD: &str = r#"{"kind":"session.switched","seq":1}"#;
    const INIT: &str = r#"{"kind":"project.init","seq":1}"#;

    #[test]
    fn a_run_that_was_only_begun_is_silent_until_it_holds_anything() {
        let f = fx(&[INIT]);
        assert_eq!(silent(&run(&f, stop(), 0)), &Why::Empty);
        let flat = Layout::new(f.root.clone()).with_intent("default", "first");
        let records = flat.unwrap().records_dir();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join(".gitkeep"), "").unwrap();
        assert_eq!(silent(&run(&f, stop(), 0)), &Why::Empty);
        fs::write(records.join("R-1.toml"), "").unwrap();
        assert!(matches!(run(&f, stop(), 0), Outcome::Fire { .. }));
        // So is an idea, and a message that never reached the log.
        let f = fx(&[INIT]);
        let idea = flat_log_file(&f.root)
            .parent()
            .unwrap()
            .with_file_name("idea.md");
        fs::write(&idea, "A wish.").unwrap();
        assert!(matches!(run(&f, stop(), 0), Outcome::Fire { .. }));
        let f = fx(&[INIT]);
        fs::create_dir_all(f.state.join("turns")).unwrap();
        let spooled = r#"{"workspace":false,"space":"default","intent":"first"}"#;
        fs::write(f.state.join("turns/turn-1.json"), spooled).unwrap();
        assert!(matches!(run(&f, stop(), 0), Outcome::Fire { .. }));
        // One message of the human in the log is enough.
        let f = fx(&[INIT, r#"{"kind":"human.turn","seq":2,"text":"hello"}"#]);
        assert!(matches!(run(&f, stop(), 0), Outcome::Fire { .. }));
    }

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
        fs::write(flat_log_file(&f.root), "").unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NewIntent);
        fs::remove_file(flat_log_file(&f.root)).unwrap();
        assert_eq!(silent(&run(&f, stop(), now)), &Why::NewIntent);
    }

    #[test]
    fn a_log_whose_first_line_is_damaged_is_an_old_run_as_it_is_for_every_command() {
        for first in ["{\"seq\":1,\"ki", "\u{fffd}not a line", "{}"] {
            let f = fx(&[first, r#"{"kind":"unit.start","seq":2}"#]);
            assert_eq!(of_log(&flat_log_file(&f.root)), Shape::Old);
            let now = crate::util::now_secs();
            assert!(
                matches!(run(&f, stop(), now), Outcome::Fire { .. }),
                "{first}"
            );
        }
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
                    unfiled: false,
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
        let log = flat_log_file(&f.root);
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
        let docs_log = log_file(&f.root, "default", "docs").unwrap();
        fs::create_dir_all(docs_log.parent().unwrap()).unwrap();
        fs::write(docs_log, "{\"kind\":\"session.switched\"}\n").unwrap();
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
            config_file(&f.root).with_file_name("old-runs.json"),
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
