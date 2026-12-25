//! The logs as they lay there when `bf init --new-key` made a new key. No line of them has a good seal under it, and only
//! this note tells them from lines that somebody without any key wrote.

use super::load::{parse_lines, whole_text};
use crate::refusal::R;
use crate::store::head::Place;
use crate::store::Project;
use crate::util;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const FILE: &str = "before-new-key.json";

/// By the log: how many bytes, and their hash.
type Logs = BTreeMap<String, (usize, String)>;

fn file(p: &Project) -> PathBuf {
    p.state_dir().join(FILE)
}

fn name_of(p: &Project, place: Place) -> String {
    let path = place.log_path(p);
    let below = path.strip_prefix(&p.root).unwrap_or(&path);
    below.to_string_lossy().into_owned()
}

fn text_of(p: &Project, place: Place) -> R<Vec<u8>> {
    match place.log_path(p).is_file() {
        true => Ok(whole_text(p, place)?.0),
        false => Ok(Vec::new()),
    }
}

pub(crate) fn note(places: &[(Project, Place)]) -> R<()> {
    let Some((p, _)) = places.first() else {
        return Ok(());
    };
    let mut logs = Logs::new();
    for (q, place) in places {
        let text = text_of(q, *place)?;
        logs.insert(name_of(q, *place), (text.len(), util::sha256_hex(&text)));
    }
    util::atomic_write(&file(p), serde_json::to_string(&logs)?.as_bytes())?;
    Ok(())
}

/// How many lines that can be read the log had then. None of them counts when the log was changed since.
pub(crate) fn lines_of(p: &Project, place: Place) -> R<usize> {
    let note = fs::read_to_string(file(p)).unwrap_or_default();
    let logs: Logs = serde_json::from_str(&note).unwrap_or_default();
    let Some((len, hash)) = logs.get(&name_of(p, place)) else {
        return Ok(0);
    };
    let text = text_of(p, place)?;
    if text.len() < *len || util::sha256_hex(&text[..*len]) != *hash {
        return Ok(0);
    }
    let lines: Vec<String> = String::from_utf8_lossy(&text[..*len])
        .lines()
        .map(str::to_string)
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    Ok(parse_lines(&lines, None).into_iter().flatten().count())
}
