//! The session's file and its ties (component: session files): `sessions/<id>.json` in
//! the state folder, the move on the human's words and the conductor list. The engine ties nothing on
//! its own: a session with no file is given a file with no space and no intent, and stays tied to
//! nothing until the human's words move it.
//! The judging of a move's words is not here: the caller (the judge of words) hands the log and
//! the number of the message it used, and this module only writes what that gives.

use super::id::valid_id;
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::strings;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

const OLD_SECONDS: u64 = 30 * 24 * 3600;

/// What the session's file holds: its space and intent (or the space and no intent, or neither), the
/// conductor mark, and the bytes of the transcripts already read for the cost. A file of an older build
/// may hold a `mark`: it is read and ignored, and never written again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionFile {
    pub space: Option<String>,
    pub intent: Option<String>,
    #[serde(default)]
    pub conductor: bool,
    #[serde(default)]
    pub transcripts: serde_json::Map<String, Value>,
    /// Whether this session was already counted once as a piece of work with an unknown cost.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unknown_counted: bool,
    #[serde(default)]
    pub saved_at: u64,
    /// When the session first met the engine in this project, in seconds. Nought: the file is older than
    /// this field, so the time is not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first_seen: u64,
    /// The tie rests on words that do not name the intent (`intents::by_meaning`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_meaning: bool,
    /// Such a tie was moved once on words without a name, which is all that is allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moved_by_meaning: bool,
    /// The line about such a tie that the human was not shown yet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to_say: String,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A place a session works: a space and an intent, or a space and no intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub space: String,
    pub intent: Option<String>,
}

/// The message of the human a move used: the log it lies in and its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub log: String,
    pub number: u64,
}

impl SessionFile {
    /// Works on another place from now on, on the human's word or on what the log says. What was noted of a tie on words
    /// that do not name the intent is over.
    pub fn goes_to(&mut self, space: Option<String>, intent: Option<String>) {
        (self.space, self.intent) = (space, intent);
        (self.by_meaning, self.moved_by_meaning) = (false, false);
        self.to_say = String::new();
    }

    pub fn place(&self) -> Option<Place> {
        self.space.as_ref().map(|s| Place {
            space: s.clone(),
            intent: self.intent.clone(),
        })
    }
}

fn sessions_dir(p: &Project) -> PathBuf {
    p.state_dir().join("sessions")
}

/// The path of a session's file, after the rule for a name, so no path is built from a bad id.
pub fn path(p: &Project, id: &str) -> R<PathBuf> {
    if !valid_id(id) {
        return Err(from_key("cli.refusal.session_id_form", &[]));
    }
    Ok(sessions_dir(p).join(format!("{id}.json")))
}

/// The session's file, or none when it has none.
pub fn read(p: &Project, id: &str) -> R<Option<SessionFile>> {
    read_in(&p.state_dir(), id)
}

/// The session's file in a state folder, or none. A workspace with several intents and none chosen
/// opens no project, but the session's file lies in the state folder all the same.
pub fn read_in(state_dir: &std::path::Path, id: &str) -> R<Option<SessionFile>> {
    if !valid_id(id) {
        return Err(from_key("cli.refusal.session_id_form", &[]));
    }
    let f = state_dir.join("sessions").join(format!("{id}.json"));
    match fs::read_to_string(&f) {
        Ok(t) => Ok(serde_json::from_str::<SessionFile>(&t).ok().map(|mut f| {
            f.conductor |= marked_ids_in(state_dir).iter().any(|x| x == id);
            f
        })),
        Err(_) => Ok(None),
    }
}

/// Write the session's file (atomically).
pub fn write(p: &Project, id: &str, f: &SessionFile) -> R<()> {
    let mut f = f.clone();
    f.saved_at = util::now_secs();
    let text = serde_json::to_string_pretty(&f)?;
    util::atomic_write(&path(p, id)?, text.as_bytes())?;
    Ok(())
}

/// Take the line that the human is to be shown, so that it is shown once.
pub fn take_to_say(p: &Project, id: &str) -> Option<String> {
    let is_owed = |f: &SessionFile| !f.to_say.is_empty();
    read(p, id).ok().flatten().filter(is_owed)?;
    let taken = update(p, id, |f| Ok(std::mem::take(&mut f.to_say)));
    taken.ok().filter(|text| !text.is_empty())
}

/// Run `body` on the session's file under the lock of the session files and write the file back when
/// it changed. A session with no file is given an empty one first.
pub fn update<T>(p: &Project, id: &str, body: impl FnOnce(&mut SessionFile) -> R<T>) -> R<T> {
    locked(p, || {
        let existing = read(p, id)?;
        let before = existing.clone();
        let mut f = existing.unwrap_or_else(|| SessionFile {
            conductor: in_marked_list(p, id),
            first_seen: util::now_secs(),
            ..SessionFile::default()
        });
        let r = body(&mut f)?;
        if before.as_ref() != Some(&f) {
            write(p, id, &f)?;
        }
        Ok(r)
    })
}

/// Hold the lock of the session files while `body` runs. It is a leaf lock of the state folder: it waits
/// as long as every other lock, is refused the same way, writes its holder and is listed by `bf doctor`.
pub(crate) fn locked<T>(p: &Project, body: impl FnOnce() -> R<T>) -> R<T> {
    let _held = crate::lock::state_leaf(
        p,
        "sessions.lock",
        &strings::t("sweep_core.session_files.locked.1", &[]),
    )?;
    body()
}

// ---- the conductor mark ----------------------------------------------------------------------------

pub(crate) fn marked_path(p: &Project) -> PathBuf {
    p.state_dir().join("marked.json")
}

/// The ids that carried the conductor mark, kept for good.
pub fn marked_ids(p: &Project) -> Vec<String> {
    marked_ids_in(&p.state_dir())
}

fn marked_ids_in(state_dir: &std::path::Path) -> Vec<String> {
    fs::read_to_string(state_dir.join("marked.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v["ids"].as_array().map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
        })
        .unwrap_or_default()
}

pub(crate) fn in_marked_list(p: &Project, id: &str) -> bool {
    marked_ids(p).iter().any(|x| x == id)
}

/// Remove the files older than 30 days. It prints nothing and never shortens the marked list.
pub fn remove_old(p: &Project) {
    let Ok(rd) = fs::read_dir(sessions_dir(p)) else {
        return;
    };
    let now = std::time::SystemTime::now();
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|d| d.as_secs() > OLD_SECONDS);
        if old && e.path().extension().and_then(|x| x.to_str()) == Some("json") {
            let _ = fs::remove_file(e.path());
        }
    }
}
