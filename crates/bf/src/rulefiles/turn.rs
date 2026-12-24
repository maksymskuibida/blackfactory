//! The rule files at the start and at the end of a turn. The start notes what each file holds, so that the end knows
//! what the turn changed. Only that goes back. A change that the start finds stays in the file: it shows on the
//! list for the human and is not accepted.

use super::propose::{
    changes, finish, keep_and_put_back, other_form, settle_since, state, states, write_down,
    Change, Kept,
};
use super::quick::{self, Quick};
use super::watch::{is_raw, keep_branch, stands_for_other, Watch};
use super::{sha_of, told};
use crate::around::hooktable::safe_name;
use crate::around::way;
use crate::hook::MakeCx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

/// The wait for all locks of one hook.
const WAIT_MS: u64 = 1_000;
/// How long another session leaves a change alone that the judge was asked about, in seconds.
const ASK_SECS: u64 = 3_600;

/// What the start of a turn found.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Note {
    /// The hash of each rule file. A path that is not here had no file.
    files: BTreeMap<String, String>,
    /// The texts that were not the accepted ones, and what stands for a file that is no text.
    texts: BTreeMap<String, Option<String>>,
    /// At which version of the quick copy the text of each of those was accepted.
    #[serde(default)]
    versions: BTreeMap<String, u64>,
    /// The section on the way of building, for a policy that is deleted.
    section: Option<String>,
    /// The turn ended, and the note holds what its end left.
    ended: bool,
}

/// What the end of a turn says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub human: Option<String>,
    pub claude: Option<String>,
}

fn note_file(p: &Project, session: &str) -> PathBuf {
    let name = safe_name(session).unwrap_or("none");
    quick::dir(p)
        .join("rule-turns")
        .join(format!("{name}.json"))
}

fn found_file(p: &Project) -> PathBuf {
    quick::dir(p).join("rulefiles.found")
}

fn failed_file(p: &Project) -> PathBuf {
    quick::dir(p).join("rulefiles.failed")
}

fn read_json<T: Default + serde::de::DeserializeOwned>(file: &std::path::Path) -> T {
    fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(file: &std::path::Path, v: &T) {
    if let Ok(text) = serde_json::to_vec(v) {
        let _ = util::atomic_write(file, &text);
    }
}

/// The watch with the roots of the accepted policy, or of the file before the first sight.
pub fn watch_of(p: &Project, q: &Quick) -> Option<Watch> {
    let policy = match q.begun() {
        true => q.policy(),
        false => super::watch::advice_now(p),
    };
    Watch::open(p, policy.as_deref())
}

/// The accepted texts with what needs no verdict taken in, or the copy as it lies there when that fails.
fn settled(p: &Project, noted: Option<&Note>) -> Quick {
    settle_since(p, noted.map(|n| &n.files))
        .or_else(|_| quick::fresh(p))
        .ok()
        .or_else(|| quick::read(&quick::dir(p)))
        .unwrap_or_default()
}

fn read_note(p: &Project, session: &str) -> Option<Note> {
    let text = fs::read(note_file(p, session)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Whether the section on the way of building is another one than when the turn started. It reads no log.
pub fn way_edited(p: &Project, session: &str) -> bool {
    read_note(p, session).is_some_and(|note| note.section != way::section(p))
}

/// The end of the turn went through. What the session's next turn finds is not its own change.
pub fn over(p: &Project, session: &str) {
    if let Some(mut note) = read_note(p, session).filter(|n| !n.ended) {
        note.ended = true;
        write_json(&note_file(p, session), &note);
    }
}

type Found = BTreeSet<(String, String, String)>;

fn key_of(c: &Change) -> (String, String, String) {
    (c.path.clone(), c.old_sha(), c.new_sha())
}

/// The start of a turn. It gives the line that tells the session of rules that changed.
///
/// A prompt comes in the middle of a turn too, and nothing tells the two apart but the end that did not come. So
/// while the last turn has not ended, its note stays: in doubt a change goes back, because its text is kept. For the
/// same reason a prompt that no human typed (`by_host`) looks at nothing anew: what changed since the last end may
/// be the work of the session's own task.
pub fn start(p: &Project, session: &str, by_host: bool, make_cx: &MakeCx) -> Option<String> {
    let _cap = crate::lock::cap_wait(WAIT_MS);
    let mut q = settled(p, None);
    keep_branch(p, None);
    if let Some(w) = watch_of(p, &q) {
        finish(p, &w, &q);
        let brought: Vec<Change> = changes(&w, &q)
            .into_iter()
            .filter(|c| !other_form(&w, c) && super::carry::came_by_git(p, &q, c))
            .collect();
        if !brought.is_empty() {
            let _ = keep_and_put_back(p, &w, &q, "", &brought, None);
            q = settled(p, None);
        }
        let left = changes(&w, &q);
        let old = read_note(p, session);
        let begins = old.as_ref().is_none_or(|n| n.ended && !by_host);
        let now: Found = left.iter().map(key_of).collect();
        let mut found: Found = read_json(&found_file(p));
        found.retain(|k| now.contains(k));
        if begins {
            found.extend(now);
        }
        if !found.is_empty() || found_file(p).exists() {
            write_json(&found_file(p), &found);
        }
        let note = match old {
            Some(old) if !begins => Note {
                ended: false,
                ..old
            },
            _ => note_of(&w, &q, &left),
        };
        write_json(&note_file(p, session), &note);
    }
    told::notice_in(&quick::dir(p), session, || Some(make_cx(p)))
}

/// When the text of the file was accepted, as the quick copy counts. A text that was accepted again after another one
/// has a new version.
fn version_of(q: &Quick, path: &str) -> u64 {
    q.files.get(path).map_or(0, |h| h.version)
}

fn note_of(w: &Watch, q: &Quick, left: &[Change]) -> Note {
    let all = states(w, q);
    let advice = fs::read_to_string(w.top.join(super::watch::advice_path(&w.prefix)));
    let mut texts: BTreeMap<String, Option<String>> = left
        .iter()
        .map(|c| (c.path.clone(), c.new.clone()))
        .collect();
    for (path, now) in &all {
        if is_raw(now.as_deref()) {
            let _ = w.keep_bytes(path, now.as_deref());
            if q.accepted(path) != *now {
                texts.insert(path.clone(), now.clone());
            }
        }
    }
    let versions = texts
        .keys()
        .map(|path| (path.clone(), version_of(q, path)))
        .collect();
    Note {
        versions,
        files: all
            .into_iter()
            .map(|(path, now)| (path, sha_of(now.as_deref())))
            .collect(),
        texts,
        section: advice.ok().and_then(|text| way::split(&text).1),
        ended: false,
    }
}

/// A text that did not go back into its file: the change stays there, so it is one that the human has to see.
pub fn note_stuck(p: &Project, stuck: &[&Change]) {
    if stuck.is_empty() {
        return;
    }
    show_as_found(p, stuck.iter().copied());
    let why = t("rulefiles.stuck.why", &[]);
    let all = stuck.iter().map(|c| (c.path.clone(), why.clone()));
    note_failed(p, all.collect());
}

/// Show the changes on the list for the human, as what stands in a file and is not accepted.
pub fn show_as_found<'a>(p: &Project, changes: impl Iterator<Item = &'a Change>) {
    let mut found: Found = read_json(&found_file(p));
    found.extend(changes.map(key_of));
    write_json(&found_file(p), &found);
}

fn note_failed(p: &Project, new: Vec<(String, String)>) {
    let mut all: Vec<(String, String)> = read_json(&failed_file(p));
    all.retain(|(path, _)| !new.iter().any(|(n, _)| n == path));
    all.extend(new);
    write_json(&failed_file(p), &all);
}

/// The changes that no turn made: each that a turn's start found and that still stands. One in the rules of an archived
/// space stays in the file and waits for the space to come back: until then nobody is asked about it.
pub fn outside(p: &Project, w: &Watch, q: &Quick) -> Vec<Change> {
    let found: Found = read_json(&found_file(p));
    if found.is_empty() {
        return Vec::new();
    }
    changes(w, q)
        .into_iter()
        .filter(|c| found.contains(&key_of(c)) && !super::rule::is_archived(q, &c.path))
        .collect()
}

/// The files whose change could not be written down or taken back and still stands, each with the reason.
pub fn failed(p: &Project, w: &Watch, q: &Quick) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = read_json(&failed_file(p));
    if !all.is_empty() {
        let left = changes(w, q);
        all.retain(|(path, _)| left.iter().any(|c| c.path == *path));
    }
    all
}

/// Whether a session asked the judge about exactly this change less than an hour ago and has no answer yet.
fn asked_by<'a>(q: &'a Quick, c: &Change) -> Option<&'a str> {
    let since = util::rfc3339(util::now_secs().saturating_sub(ASK_SECS));
    q.asks
        .iter()
        .filter(|a| a.open && a.at > since)
        .find(|a| {
            a.pairs
                .iter()
                .any(|x| x.path == c.path && x.old_sha == c.old_sha() && x.new_sha == c.new_sha())
        })
        .map(|a| a.who.split('/').next().unwrap_or(""))
}

/// The end of a turn: what the turn changed and no verdict covers is kept as a proposal, and the text from before
/// goes back.
pub fn end(p: &Project, session: &str) -> Said {
    let _cap = crate::lock::cap_wait(WAIT_MS);
    let noted = read_note(p, session);
    let q = settled(p, noted.as_ref());
    let Some(w) = watch_of(p, &q) else {
        return Said::default();
    };
    finish(p, &w, &q);
    let file = note_file(p, session);
    let Some(note) = noted else {
        write_json(&file, &note_of(&w, &q, &changes(&w, &q)));
        return Said::default();
    };
    // What another session asks about, and what could not be written down, keeps its old note, so that the next end
    // looks at it again.
    let mut stays: Vec<Change> = Vec::new();
    let mut back = Vec::new();
    // What came in another form than a text is shown and left as it is.
    let mut other: Vec<Change> = Vec::new();
    for mut c in changes(&w, &q) {
        let before = note.files.get(&c.path).cloned().unwrap_or_default();
        // The file is as the start found it, and it was not the accepted text then: no work of this turn. When it was, the
        // accepted text changed in this turn and the turn then undid that, which is a change like any other.
        if before == c.new_sha() && note.texts.contains_key(&c.path) {
            continue;
        }
        if other_form(&w, &c) {
            other.push(c);
            continue;
        }
        // The text that the start found goes back while the same text is accepted. One that was accepted meanwhile is
        // the newer word, and what the start found is then kept as a proposal.
        let same = note.versions.get(&c.path) == Some(&version_of(&q, &c.path));
        if let Some(text) = note.texts.get(&c.path).filter(|_| same) {
            c.back = text.clone();
        }
        match asked_by(&q, &c) {
            Some(who) if who != session => stays.push(c),
            _ => back.push(c),
        }
    }
    let mut said = Said::default();
    match keep_and_put_back(p, &w, &q, session, &back, note.section.as_deref()) {
        Ok(kept) => said = words(p, &q, &kept),
        Err(e) => {
            let why = e.to_string();
            let why = why.lines().next().unwrap_or("").to_string();
            let failed = back.iter().map(|c| (c.path.clone(), why.clone()));
            note_failed(p, failed.collect());
            stays.extend(back);
        }
    }
    let more = |before: Option<String>, line: String| match before {
        Some(before) => Some(format!("{before}\n{line}")),
        None => Some(line),
    };
    if !other.is_empty() {
        show_as_found(p, other.iter());
        let files: Vec<&str> = other.iter().map(|c| c.path.as_str()).collect();
        let files = files.join(", ");
        let line = |key: &str| t(key, &[("files", &files)]);
        said.human = more(said.human, line("rulefiles.other.human"));
        said.claude = more(said.claude, line("rulefiles.other.claude"));
    }
    if let Some(line) = keep_overwritten(p, &w, session, &note) {
        said.human = more(said.human, line);
    }
    let q = quick::fresh(p).unwrap_or(q);
    let mut next = note_of(&w, &q, &changes(&w, &q));
    for c in &stays {
        next.files.remove(&c.path);
        next.texts.remove(&c.path);
        if let Some(sha) = note.files.get(&c.path) {
            next.files.insert(c.path.clone(), sha.clone());
        }
        if let Some(text) = note.texts.get(&c.path) {
            next.texts.insert(c.path.clone(), text.clone());
        }
        next.versions.remove(&c.path);
        if let Some(version) = note.versions.get(&c.path) {
            next.versions.insert(c.path.clone(), *version);
        }
    }
    write_json(&file, &next);
    said
}

/// A text that the turn found, that was not accepted and that is in its file no more, is kept as a proposal: an edit
/// by hand that the turn wrote over is in no other place.
fn keep_overwritten(p: &Project, w: &Watch, session: &str, note: &Note) -> Option<String> {
    let q = quick::fresh(p).ok()?;
    let lost: Vec<Change> = note
        .texts
        .iter()
        .map(|(path, text)| Change {
            path: path.clone(),
            old: q.accepted(path),
            new: text.clone(),
            back: state(w, &q, path),
        })
        // What only stood for a link or for bytes was shown as such, and nothing of the human's is in it.
        .filter(|c| !stands_for_other(c.new.as_deref()))
        .filter(|c| w.is_rule(&c.path) && c.new != c.back && c.new != c.old)
        .filter(|c| q.proposal_of(&c.path, &c.old_sha(), &c.new_sha()).is_none())
        .collect();
    if lost.is_empty() {
        return None;
    }
    match write_down(p, session, &lost) {
        Ok(ids) => {
            let files = names(lost.iter().zip(&ids));
            Some(t("rulefiles.overwritten.human", &[("files", &files)]))
        }
        // The next end has a new note, so the text is told of where nothing else can hold it.
        Err(e) => {
            let paths: Vec<&str> = lost.iter().map(|c| c.path.as_str()).collect();
            let places = [("files", paths.join(", ")), ("why", e.to_string())];
            let texts: Vec<String> = lost
                .iter()
                .map(|c| super::watch::shown(c.new.as_deref()))
                .collect();
            let line = t(
                "rulefiles.overwritten.failed",
                &[("files", &places[0].1), ("why", &places[1].1)],
            );
            Some(format!("{line}\n{}", texts.join("\n")))
        }
    }
}

fn names<'a>(all: impl Iterator<Item = (&'a Change, &'a String)>) -> String {
    let all: Vec<String> = all
        .map(|(c, id)| t("rulefiles.back.file", &[("path", &c.path), ("id", id)]))
        .collect();
    all.join(", ")
}

fn words(p: &Project, q: &Quick, kept: &[Kept]) -> Said {
    let (back, stuck): (Vec<&Kept>, Vec<&Kept>) = kept.iter().partition(|k| k.back);
    let list = |of: &[&Kept]| names(of.iter().map(|k| (&k.change, &k.id)));
    let (mut human, mut claude) = (Vec::new(), Vec::new());
    if let Some(first) = back.first() {
        let files = list(&back);
        // A proposal that the human closed before is on no list any more.
        let closed = back.iter().all(|k| {
            q.closed.contains_key(&k.id) || q.proposals.iter().any(|x| x.id == k.id && !x.open)
        });
        let key = match (crate::reader::is_reader(p), closed) {
            (true, _) => "rulefiles.back.claude_reader",
            (false, true) => "rulefiles.back.claude_closed",
            (false, false) => "rulefiles.back.claude",
        };
        human.push(t("rulefiles.back.human", &[("files", &files)]));
        claude.push(t(key, &[("files", &files), ("id", &first.id)]));
    }
    if !stuck.is_empty() {
        let files = list(&stuck);
        human.push(t("rulefiles.stuck.human", &[("files", &files)]));
        claude.push(t("rulefiles.stuck.claude", &[("files", &files)]));
    }
    let joined = |lines: Vec<String>| (!lines.is_empty()).then(|| lines.join("\n"));
    Said {
        human: joined(human),
        claude: joined(claude),
    }
}
