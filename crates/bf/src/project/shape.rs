//! The shape of an intent's log: one of the one flow, which says so on its first line, or one the old
//! flow wrote. A hook of the one flow writes nothing to a log of the old shape: the run it belongs to
//! is taken over by the migration, never by a hook.

use crate::store::Project;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// The kind of the first line of an intent's log (the one flow).
pub const INTENT_BEGUN: &str = "intent.begun";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// No log yet, or an empty one: the first write makes it a log of the one flow.
    Empty,
    /// The first line is `intent.begun`.
    Light,
    /// The first line is anything else.
    Old,
}

/// The longest first line that is read; a longer one is not a line of either shape.
const FIRST_LINE_MAX: u64 = 64 * 1024;

/// The shape of the log at `path`, from its first line only.
pub fn of_log(path: &Path) -> Shape {
    std::fs::File::open(path).map_or(Shape::Empty, of_text)
}

/// The same for the text of a log.
pub fn of_text(f: impl std::io::Read) -> Shape {
    let mut line = String::new();
    let mut start = BufReader::new(f.take(FIRST_LINE_MAX));
    let mut n = start.read_line(&mut line);
    let holds_nothing = matches!(n, Ok(0));
    // A blank line is no line of a log. A text of nothing else is no empty one either.
    while matches!(n, Ok(n) if n > 0) && line.trim().is_empty() {
        line.clear();
        n = start.read_line(&mut line);
    }
    match n {
        Ok(0) if holds_nothing => Shape::Empty,
        Ok(_) => {
            let kind = serde_json::from_str::<serde_json::Value>(line.trim())
                .ok()
                .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_string));
            if kind.as_deref() == Some(INTENT_BEGUN) {
                Shape::Light
            } else {
                Shape::Old
            }
        }
        Err(_) => Shape::Old,
    }
}

/// The shape of the log of the intent `p` is open on; a project with no intent has no log to write.
pub fn of(p: &Project) -> Shape {
    if !p.layout.has_intent() {
        return Shape::Empty;
    }
    of_log(&p.log_path())
}

/// Whether the intent `p` is open on is a run of the old flow whose log is the one the engine last wrote. A
/// log put back over a newer one is not: its last line is not the one the head in the state folder names,
/// and the check of the log refuses it. A log that goes on after the line its head names is whole, as it is for
/// the engine: a process ended between the two writes. Only the first and the last line are read, and the rest
/// where the last is not the one.
pub fn is_old_run(p: &Project) -> bool {
    if !p.layout.has_intent() || of(p) != Shape::Old {
        return false;
    }
    let Some(head) = crate::store::head::read_head(p).filter(|h| h.count > 0) else {
        return true;
    };
    let is_heads = |line: &str| {
        serde_json::from_str::<serde_json::Value>(line)
            .is_ok_and(|v| v["h"].as_str() == Some(head.last_hash.as_str()))
    };
    let log = p.log_path();
    last_line(&log).is_some_and(|l| is_heads(&l))
        || std::fs::read_to_string(&log).is_ok_and(|text| {
            let at = usize::try_from(head.count).unwrap_or(usize::MAX) - 1;
            text.lines().nth(at).is_some_and(is_heads)
        })
}

/// The last whole line of a file, read from its end.
pub(crate) fn last_line(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut back = 4096u64;
    loop {
        let from = len.saturating_sub(back);
        f.seek(SeekFrom::Start(from)).ok()?;
        let mut bytes = Vec::new();
        (&mut f).take(len - from).read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_end();
        match text.rfind('\n') {
            Some(i) => return Some(text[i + 1..].to_string()),
            None if from == 0 => return Some(text.to_string()),
            None => back *= 8,
        }
    }
}

/// Whether a hook of the one flow may write to the intent `p` is open on.
pub fn writable(p: &Project) -> bool {
    p.layout.has_intent() && of(p) != Shape::Old
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("events.jsonl");
        std::fs::write(&f, text).unwrap();
        (d, f)
    }

    #[test]
    fn a_missing_or_empty_log_is_empty() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(of_log(&d.path().join("none.jsonl")), Shape::Empty);
        let (_d, f) = log("");
        assert_eq!(of_log(&f), Shape::Empty);
    }

    #[test]
    fn the_first_line_decides() {
        let (_d, f) =
            log("{\"seq\":1,\"kind\":\"intent.begun\"}\n{\"seq\":2,\"kind\":\"human.turn\"}\n");
        assert_eq!(of_log(&f), Shape::Light);
        let (_d, f) =
            log("{\"seq\":1,\"kind\":\"project.init\"}\n{\"seq\":2,\"kind\":\"intent.begun\"}\n");
        assert_eq!(of_log(&f), Shape::Old);
    }

    #[test]
    fn a_first_line_that_is_not_json_is_old() {
        let (_d, f) = log("not json\n");
        assert_eq!(of_log(&f), Shape::Old);
    }
}
