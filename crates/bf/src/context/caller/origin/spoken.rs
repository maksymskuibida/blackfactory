//! What Claude wrote in the chat of a session and which tools it called, read from its transcript.

use super::Transcripts;
use crate::store::Project;
use crate::util;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::ops::RangeInclusive;
use std::path::Path;

/// The texts that the main session wrote into the chat from this second on. `None` when no transcript of it is found.
pub(crate) fn since(p: &Project, session: &str, from: u64) -> Option<String> {
    between(p, session, from, u64::MAX)
}

/// The same up to the second `to`.
pub(crate) fn between(p: &Project, session: &str, from: u64, to: u64) -> Option<String> {
    let files = Transcripts::of(p).files(session).into_iter();
    let files: Vec<File> = files.filter_map(|f| File::open(f).ok()).collect();
    if files.is_empty() {
        return None;
    }
    let mut said = String::new();
    for file in files {
        // A line that is no text ends nothing: the rest is read all the same.
        for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            if line.contains("\"assistant\"") {
                add(&line, from..=to, &mut said);
            }
        }
    }
    Some(said)
}

fn add(line: &str, when: RangeInclusive<u64>, said: &mut String) {
    let Ok(row) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let at = row["timestamp"].as_str().and_then(util::secs_of);
    let is_ours = row["type"] == "assistant" && row["isSidechain"] != true;
    if !is_ours || at.is_none_or(|at| !when.contains(&at)) {
        return;
    }
    let parts = row["message"]["content"].as_array().into_iter().flatten();
    for text in parts.filter_map(|c| c["text"].as_str()) {
        said.push_str(text);
        said.push('\n');
    }
}

/// The folders in which the main session made tool calls that are finished, each with the second of its last one. A call that
/// has no result yet may still wait for its hooks.
pub(crate) fn finished_calls(p: &Project, session: &str) -> BTreeMap<String, u64> {
    let mut all = Transcripts::of(p);
    // The prompt hook notes a folder that the harness was moved to, and a session with no hooks has none.
    let moved = std::env::var_os(crate::adapter::DATA.config_variable);
    let name = Path::new(crate::adapter::DATA.transcript_dir).file_name();
    all.roots
        .extend(moved.zip(name).map(|(at, name)| Path::new(&at).join(name)));
    let mut finished: BTreeMap<String, u64> = BTreeMap::new();
    let files = all.files(session).into_iter();
    for file in files.filter_map(|f| File::open(f).ok()) {
        let mut called: BTreeMap<String, (String, u64)> = BTreeMap::new();
        for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            // Most lines are neither, and a transcript can be large.
            if !line.contains("\"tool_use\"") && !line.contains("\"tool_result\"") {
                continue;
            }
            let Ok(row) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if row["isSidechain"] == true {
                continue;
            }
            let at = row["timestamp"].as_str().and_then(util::secs_of);
            let made = row["cwd"].as_str().map(str::to_string).zip(at);
            for part in row["message"]["content"].as_array().into_iter().flatten() {
                let id = |key: &str| part[key].as_str().unwrap_or("").to_string();
                if part["type"] == "tool_use" {
                    called.extend(made.clone().map(|made| (id("id"), made)));
                }
                if part["type"] == "tool_result" {
                    if let Some((dir, at)) = called.remove(&id("tool_use_id")) {
                        let last = finished.entry(dir).or_default();
                        *last = at.max(*last);
                    }
                }
            }
        }
    }
    finished
}
