//! What Claude wrote in the chat of a session, read from its transcript.

use super::Transcripts;
use crate::store::Project;
use crate::util;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader};

/// The texts that the main session wrote into the chat from this second on. `None` when no transcript of it is found.
pub(crate) fn since(p: &Project, session: &str, from: u64) -> Option<String> {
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
                add(&line, from, &mut said);
            }
        }
    }
    Some(said)
}

fn add(line: &str, from: u64, said: &mut String) {
    let Ok(row) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let at = row["timestamp"].as_str().and_then(util::secs_of);
    let is_ours = row["type"] == "assistant" && row["isSidechain"] != true;
    if !is_ours || at.is_none_or(|at| at < from) {
        return;
    }
    let parts = row["message"]["content"].as_array().into_iter().flatten();
    for text in parts.filter_map(|c| c["text"].as_str()) {
        said.push_str(text);
        said.push('\n');
    }
}
