//! The text of the idea file of an old run. The human approved the file, and the log holds its hash and its title
//! only. A text counts as the approved one when its hash is the approved one, so nothing here is a guess.

use super::facts::{Facts, Text, IDEA_FILE};
use crate::gitx;
use crate::util::sha256_hex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Put the approved text of the idea file into the facts, from the file in `dir` or from any commit that touched it.
pub fn fill(f: &mut Facts, dir: &Path) {
    let approved = f.approved.iter_mut().filter(|a| a.id == IDEA_FILE);
    let dropped = f.dropped.iter_mut().filter(|d| d.id == IDEA_FILE);
    let judged = f.changed_by_judge.iter_mut().filter(|c| c.id == IDEA_FILE);
    let mut lists: Vec<&mut Vec<Text>> = approved
        .map(|a| &mut a.texts)
        .chain(dropped.map(|d| &mut d.texts))
        .chain(judged.map(|c| &mut c.texts))
        .collect();
    let wanted: BTreeSet<String> = lists
        .iter()
        .flat_map(|list| list.iter())
        .filter(|t| !t.removed && t.record.is_none())
        .map(|t| t.hash.clone())
        .collect();
    if wanted.is_empty() {
        return;
    }
    let found = texts(dir, &wanted);
    for t in lists.iter_mut().flat_map(|list| list.iter_mut()) {
        if t.record.is_none() {
            t.record = found.get(&t.hash).cloned();
        }
    }
    for a in f.approved.iter_mut().filter(|a| a.id == IDEA_FILE) {
        if a.record.is_none() {
            a.record = found.get(&a.hash).cloned();
        }
    }
    for c in f.changed_by_judge.iter_mut().filter(|c| c.id == IDEA_FILE) {
        let last = c.texts.last().filter(|t| !t.removed);
        c.record = c.record.take().or(last.and_then(|t| t.record.clone()));
    }
}

/// The record of each wanted hash that some text of the file has.
fn texts(dir: &Path, wanted: &BTreeSet<String>) -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    let mut take = |text: &str| {
        let hash = sha256_hex(text.as_bytes());
        if wanted.contains(&hash) {
            found.insert(hash, record(text));
        }
        found.len() == wanted.len()
    };
    if std::fs::read_to_string(dir.join(IDEA_FILE)).is_ok_and(|text| take(&text)) {
        return found;
    }
    let args = [
        "log",
        "--all",
        "--full-history",
        "--format=%H",
        "--",
        IDEA_FILE,
    ];
    let commits = gitx::must(dir, &args).unwrap_or_default();
    for commit in commits.lines() {
        // The hash is that of every byte, so the text is taken with the blank space at its ends.
        let how = gitx::How {
            whole: true,
            ..Default::default()
        };
        let shown = gitx::run_how(dir, &["show", &format!("{commit}:./{IDEA_FILE}")], how);
        if shown.is_ok_and(|o| o.ok && take(&o.stdout)) {
            break;
        }
    }
    found
}

fn record(text: &str) -> Value {
    let title = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    json!({"id": IDEA_FILE, "kind": "idea", "title": title, "text": text})
}
