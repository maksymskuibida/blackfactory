//! The text of the idea file of an old run. The human approved the file, and the log holds its hash and its title
//! only. A text counts as the approved one when its hash is the approved one, so nothing here is a guess. It is looked
//! for in the file beside the log and in every `idea.md` of the history of that repository, wherever it lay.

use super::facts::{Facts, Text, IDEA_FILE};
use crate::gitx;
use crate::strings::t;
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
    let (found, _) = texts(dir, &wanted);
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

/// What to say when the human approved a text of the idea file that these facts do not hold, and nothing when they do.
/// `log` is the log of the old run, which the folder of the file lies above.
pub fn lost(f: &Facts, log: &Path) -> Option<String> {
    let (hash, readable) = sought(f, log)?;
    let hash = [("hash", hash)];
    Some(if readable {
        t("oldrun.idea.lost", &hash)
    } else {
        t("oldrun.idea.git_unread", &hash)
    })
}

/// Whether git could not be read for the approved text of the idea file, so that nobody knows whether it has it.
pub fn unread_by_git(f: &Facts, log: &Path) -> bool {
    sought(f, log).is_some_and(|(_, readable)| !readable)
}

/// The hash of an approved text of the idea file that these facts do not hold, and whether git could be read for it.
fn sought<'a>(f: &'a Facts, log: &Path) -> Option<(&'a str, bool)> {
    let mut approved = f.approved.iter();
    let idea = approved.find(|a| a.id == IDEA_FILE && a.record.is_none())?;
    let dir = log.parent().and_then(Path::parent)?;
    let (_, readable) = texts(dir, &BTreeSet::from([idea.hash.clone()]));
    Some((&idea.hash, readable))
}

/// The record of each wanted hash that some text of the file has, and whether git could be read for them.
fn texts(dir: &Path, wanted: &BTreeSet<String>) -> (BTreeMap<String, Value>, bool) {
    let mut found = BTreeMap::new();
    let mut take = |text: &str| {
        let hash = sha256_hex(text.as_bytes());
        if wanted.contains(&hash) {
            found.insert(hash, record(text));
        }
        found.len() == wanted.len()
    };
    if std::fs::read_to_string(dir.join(IDEA_FILE)).is_ok_and(|text| take(&text)) {
        return (found, true);
    }
    // The hash is that of every byte, so the text is taken with the blank space at its ends.
    let how = gitx::How {
        whole: true,
        ..Default::default()
    };
    let every = [":(top,glob)**/", IDEA_FILE].concat();
    let args = [
        "log",
        "--all",
        "--full-history",
        "-m",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--format=",
        "--",
        &every,
    ];
    let Ok(changes) = gitx::must(dir, &args) else {
        return (found, false);
    };
    // A line is `:mode mode blob blob status<TAB>path`, and the second blob is what the commit put there.
    let blobs = changes.lines().filter_map(|l| l.split(' ').nth(3));
    let blobs: BTreeSet<&str> = blobs.filter(|x| x.chars().any(|c| c != '0')).collect();
    let mut readable = true;
    for blob in blobs {
        match gitx::run_how(dir, &["cat-file", "blob", blob], how) {
            Ok(o) if o.ok => {
                if take(&o.stdout) {
                    break;
                }
            }
            _ => readable = false,
        }
    }
    (found, readable)
}

fn record(text: &str) -> Value {
    let title = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    json!({"id": IDEA_FILE, "kind": "idea", "title": title, "text": text})
}
