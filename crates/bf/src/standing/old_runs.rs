//! Which runs of the old flow lie in a project, and which of them still wait to be moved.

use crate::oldrun::state;
use crate::project::runs::log_file;
use crate::store::shape::{of_log, Shape};
use serde_json::Value;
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

/// The old runs that still wait: neither marked moved nor set aside, not closed by the old engine, and holding
/// something to move.
pub fn unhandled(root: &Path, state_dir: &Path) -> Vec<String> {
    old_runs(root)
        .into_iter()
        .filter(|(run, log)| {
            !matches!(
                state::entry(state_dir, run),
                Some(state::Entry::Done { .. } | state::Entry::Aside { .. })
            ) && last_other_kind(log).as_deref() != Some("run.stop")
                && !never_used(log, state_dir, run)
        })
        .map(|(run, _)| run)
        .collect()
}

/// A log this long or longer is one of a run that was used.
pub(crate) const HEAD_BYTES: usize = 4096;

/// The bytes read from the end of an old log to see whether the run was closed.
pub(crate) const TAIL_BYTES: u64 = 16 * 1024;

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

pub(crate) fn read_up_to(f: &mut File, buf: &mut [u8]) -> usize {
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
pub(crate) fn kind_of(line: &[u8]) -> Option<String> {
    if let Ok(v) = serde_json::from_slice::<Value>(line) {
        return v["kind"].as_str().map(str::to_string);
    }
    let text = String::from_utf8_lossy(line);
    let at = text.find("\"kind\":\"")? + 8;
    let end = text[at..].find('"')?;
    Some(text[at..at + end].to_string())
}
