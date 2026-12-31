//! Which runs of the old flow lie in a project, and which intent waits for one that was not moved to its end.

use crate::project::runs::log_file;
use crate::store::shape::{of_log, Shape};
use crate::store::Project;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Every run of the project that was started on the old flow, as `space/intent`, with its log.
pub fn old_runs(root: &Path) -> Vec<(String, std::path::PathBuf)> {
    crate::store::layout::intents_of(root)
        .into_iter()
        .filter_map(|(space, intent)| {
            let log = log_file(root, &space, &intent)?;
            (of_log(&log) == Shape::Old).then(|| (format!("{space}/{intent}"), log))
        })
        .collect()
}

/// The old runs whose move to the intent `to` was started and neither finished nor set aside, by the lines of the workspace
/// log. The engine that wrote these lines held the new records against the approved words before it opened a gate on
/// them. This one cannot, so no gate of that intent may stand on them.
pub fn half_moved(workspace: &[Value], to: &str) -> Vec<String> {
    let mut last: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for line in workspace {
        let run = line["run"].as_str().unwrap_or("");
        match line["kind"].as_str() {
            Some("oldrun.started") => last.insert(run, line["to"].as_str()),
            Some("oldrun.done" | "oldrun.aside") => last.insert(run, None),
            _ => None,
        };
    }
    let here = last.into_iter().filter(|(_, there)| *there == Some(to));
    here.map(|(run, _)| run.to_string()).collect()
}

/// How far the move of an old run came, by its last line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Started,
    SetAside,
    Done,
}

/// The lines of moves in the workspace log, for what is shown and not decided. The status line asks for them at every
/// refresh, so the log is searched as bytes, and only the lines of a move are read.
fn lines_of_moves(p: &Project) -> Vec<Value> {
    let log = std::fs::read(p.workspace_log_path()).unwrap_or_default();
    let has = |line: &[u8]| memchr::memmem::find(line, b"\"oldrun.").is_some();
    if !has(&log) {
        return Vec::new();
    }
    let of_moves = log.split(|b| *b == b'\n').filter(|l| has(l));
    of_moves
        .filter_map(|l| serde_json::from_slice(l).ok())
        .collect()
}

/// The old runs of the project that somebody moved or set aside.
pub fn moves_of(p: &Project) -> BTreeMap<String, Move> {
    let mut out = BTreeMap::new();
    for line in lines_of_moves(p) {
        let state = match line["kind"].as_str() {
            Some("oldrun.started") => Move::Started,
            Some("oldrun.aside") => Move::SetAside,
            Some("oldrun.done") => Move::Done,
            _ => continue,
        };
        out.insert(line["run"].as_str().unwrap_or("").to_string(), state);
    }
    out
}

/// Whether the project holds a run of the old flow, or its log says that one was moved or set aside. The folder of a moved run
/// can be gone while its worktrees and clones are still there.
pub fn holds_any(p: &Project) -> bool {
    !old_runs(&p.root).is_empty() || !moves_of(p).is_empty()
}

/// Whether the last engine that moves old runs would still ask for this one: the engine that wrote its log did not close it.
/// A run whose log is not here is not closed.
pub fn is_unclosed(root: &Path, run: &str) -> bool {
    let log = run
        .split_once('/')
        .and_then(|(space, intent)| log_file(root, space, intent));
    log.and_then(|log| last_other_kind(&log)).as_deref() != Some("run.stop")
}

/// The bytes read from the end of an old log to see whether the run was closed.
const TAIL_BYTES: u64 = 16 * 1024;

/// The kind of the last line that is not a cost or a human-turn line, from the last `TAIL_BYTES` bytes of
/// the log. Lines that are cut at the start of the window are skipped.
fn last_other_kind(log: &Path) -> Option<String> {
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

/// [`half_moved`] for the intent in hand, for what is shown.
pub fn half_moved_here(p: &Project) -> Vec<String> {
    match p.layout.has_intent() {
        true => half_moved(&lines_of_moves(p), &[p.space(), p.intent()].join("/")),
        false => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_move_is_half_done_from_its_last_start_until_it_is_finished_or_set_aside() {
        let start = |run: &str, to: &str| json!({"kind": "oldrun.started", "run": run, "to": to});
        let end = |kind: &str, run: &str| json!({"kind": kind, "run": run});
        let mut log = vec![start("s/a", "s/new"), start("s/b", "s/other")];
        assert_eq!(half_moved(&log, "s/new"), ["s/a"]);
        assert!(half_moved(&log, "s/none").is_empty());
        log.push(end("oldrun.done", "s/a"));
        assert!(half_moved(&log, "s/new").is_empty());
        // Started once more, and then to another intent.
        log.push(start("s/a", "s/new"));
        assert_eq!(half_moved(&log, "s/new"), ["s/a"]);
        log.push(start("s/a", "s/other"));
        assert!(half_moved(&log, "s/new").is_empty());
        assert_eq!(half_moved(&log, "s/other"), ["s/a", "s/b"]);
        log.push(end("oldrun.aside", "s/b"));
        assert_eq!(half_moved(&log, "s/other"), ["s/a"]);
    }
}
