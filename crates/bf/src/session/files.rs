//! The session's file and its ties (component: session files, C-3, D-51): `sessions/<id>.json` in
//! the state folder, the move on the human's words and the conductor list. The engine ties nothing on
//! its own: a session with no file is given a file with no space and no intent, and stays tied to
//! nothing until the human's words move it.
//! The judging of a move's words is not here: the caller (the judge of words, C-5) hands the log and
//! the number of the message it used, and this module only writes what that gives.

use super::id::valid_id;
use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::strings;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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

/// The message of the human a move used: the log it lies in and its number (C-5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub log: String,
    pub number: u64,
}

impl SessionFile {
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
/// opens no project, but the session's file lies in the state folder all the same (R-4).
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

/// The ids of every session file in the state folder.
pub fn ids(p: &Project) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(sessions_dir(p)) {
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) == Some("json") {
                if let Some(id) = path.file_stem().and_then(|x| x.to_str()) {
                    if valid_id(id) {
                        out.push(id.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out
}

/// Run `body` on the session's file under the lock of the session files and write the file back when
/// it changed. A session with no file is given an empty one first (C-9).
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

/// Record the path of the session's own transcript, which the message hook gives (C-9).
/// The hook writes no session file and changes none (D-51): the path of the session's transcript is
/// kept in a note of its own, which the reading of the session's cost follows.
pub fn note_transcript(p: &Project, id: &str, path: &str) -> R<()> {
    if !valid_id(id) {
        return Ok(());
    }
    if pending_transcript(p, id).as_deref() == Some(path) {
        return Ok(());
    }
    let dir = p.state_dir().join("transcript-paths");
    fs::create_dir_all(&dir)?;
    util::atomic_write(&dir.join(id), path.as_bytes())?;
    Ok(())
}

/// The transcript path of every session the hook noted one for: the only transcripts the cost count
/// looks beside (a session's own folder holds its subagents' transcripts).
pub fn noted_transcripts(p: &Project) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(p.state_dir().join("transcript-paths")) {
        for e in rd.flatten() {
            if let Ok(t) = fs::read_to_string(e.path()) {
                let t = t.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The transcript path the hook noted for a session that had no file then.
pub fn pending_transcript(p: &Project, id: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    fs::read_to_string(p.state_dir().join("transcript-paths").join(id))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// Hold the lock of the session files while `body` runs. It is a leaf lock of the state folder: it waits
/// as long as every other lock, is refused the same way, writes its holder and is listed by `bf doctor`.
fn locked<T>(p: &Project, body: impl FnOnce() -> R<T>) -> R<T> {
    let _held = crate::lock::state_leaf(
        p,
        "sessions.lock",
        &strings::t("sweep_core.session_files.locked.1", &[]),
    )?;
    body()
}

fn scope_of(place: &Option<Place>) -> Scope {
    match place {
        Some(Place {
            space,
            intent: Some(i),
        }) => Scope::Intent {
            space: space.clone(),
            intent: i.clone(),
        },
        _ => Scope::Workspace,
    }
}

fn place_json(place: &Option<Place>) -> Value {
    match place {
        Some(pl) => json!({"space": pl.space, "intent": pl.intent}),
        None => Value::Null,
    }
}

/// Write `session.switched` to the log the session leaves and to the one it enters (once when they
/// are the same), each with the log and the number of the message used.
fn write_switched(
    p: &Project,
    id: &str,
    from: &Option<Place>,
    to: &Option<Place>,
    words: &Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<()> {
    let data = json!({
        "session": id,
        "from": place_json(from),
        "to": place_json(to),
        "log": words.as_ref().map(|w| w.log.clone()),
        "message": words.as_ref().map(|w| w.number),
    });
    // The message is marked used in its own log first, then the decision is written (D-52).
    if let Some(w) = words {
        // One mark for one message: a creation that moves the session already marked it (D-52).
        let thing = to
            .as_ref()
            .map(|t| match &t.intent {
                Some(i) => format!("intent:{}/{i}", t.space),
                None => format!("space:{}", t.space),
            })
            .unwrap_or_default();
        let (d, th, h) = key.unwrap_or(("switch", thing.as_str(), ""));
        crate::intents::mark_used(p, &w.log, w.number, d, th, h)?;
    }
    // The log a session with no intent leaves is the workspace log, where its messages lay (D-52).
    let (a, b) = (scope_of(to), scope_of(from));
    events::append_to(p, &a, Event::new("session.switched", data.clone()))?;
    if a != b {
        events::append_to(p, &b, Event::new("session.switched", data))?;
    }
    Ok(())
}

/// A session with no file is given its file, with no space and no intent: it is tied to nothing, and
/// the file is there so that the bytes of its transcripts read for the cost are known (C-9). It ties
/// nothing and writes no event and no mark. Old files are removed under the lock.
pub fn settle_new(p: &Project, id: &str) -> R<SessionFile> {
    let f = settle_new_locked(p, id)?;
    renew_table(p);
    Ok(f)
}

/// The guard table holds each session's space, intent and conductor mark (D-53), so a tie, a move and a
/// mark renew it, after the session files' own lock is let go and under the workspace lock the renewal
/// takes. The move of a decision renews it while the decision's own hold (the workspace lock, then the lock
/// of the session's log) is still held: the workspace lock is taken again as the same hold, so the order
/// is kept; the conductor mark is set after the log's lock is let go. A table that still cannot be renewed keeps the old rows until the next
/// command that changes state renews it: a session's old row stands until then, for a switch as well.
fn renew_table(p: &Project) {
    let _ = p.write_guard();
}

fn settle_new_locked(p: &Project, id: &str) -> R<SessionFile> {
    locked(p, || {
        if let Some(f) = read(p, id)? {
            return Ok(f);
        }
        let f = SessionFile {
            conductor: in_marked_list(p, id),
            first_seen: util::now_secs(),
            ..SessionFile::default()
        };
        write(p, id, &f)?;
        remove_old(p);
        Ok(read(p, id)?.unwrap_or(f))
    })
}

/// Tie or move a session to a place. `words` is the message the judge of words used for it, with its
/// log and number: every tie and every move is made on the human's words, so with none the call is
/// refused and nothing is written, and the engine writes no `session.switched` event with no message
/// (D-51, D-52).
pub fn switch(p: &Project, id: &str, to: &Place, words: Option<Words>) -> R<SessionFile> {
    switch_with(p, id, to, words, None)
}

/// The same, with the kind of decision and the thing the message's mark holds when a decision of the
/// registry already took the message (a creation that moves the session).
pub fn switch_with(
    p: &Project,
    id: &str,
    to: &Place,
    words: Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<SessionFile> {
    let f = switch_locked(p, id, to, words, key)?;
    renew_table(p);
    Ok(f)
}

fn switch_locked(
    p: &Project,
    id: &str,
    to: &Place,
    words: Option<Words>,
    key: Option<(&str, &str, &str)>,
) -> R<SessionFile> {
    super::refuse_switch_in_working_copy(p)?;
    locked(p, || {
        let cur = read(p, id)?.unwrap_or_default();
        let from = cur.place();
        let Some(words) = words else {
            let goes = format!("{} {}", to.space, to.intent.clone().unwrap_or_default());
            let goes = goes.trim();
            return Err(match from.as_ref().filter(|f| f.intent.is_some()) {
                Some(f) => {
                    let on = format!("{} {}", f.space, f.intent.clone().unwrap_or_default());
                    from_key("cli.refusal.move_no_words", &[("on", &on), ("to", goes)])
                }
                None => from_key(
                    "cli.refusal.tie_no_words",
                    &[
                        ("to", goes),
                        ("name", to.intent.as_deref().unwrap_or(&to.space)),
                    ],
                ),
            });
        };
        // The work up to the switch counts for the place the session leaves (C-9, D-58).
        let mut cur = cur;
        let _ = crate::cost::read_session(p, id, &mut cur);
        let mut f = cur;
        f.space = Some(to.space.clone());
        f.intent = to.intent.clone();
        write_switched(p, id, &from, &Some(to.clone()), &Some(words), key)?;
        write(p, id, &f)?;
        remove_old(p);
        Ok(read(p, id)?.unwrap_or(f))
    })
}

// ---- the conductor mark ----------------------------------------------------------------------------

fn marked_path(p: &Project) -> PathBuf {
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

fn in_marked_list(p: &Project, id: &str) -> bool {
    marked_ids(p).iter().any(|x| x == id)
}

/// Set the conductor mark: the id goes into the list in the state folder, which is the leaf lock of
/// this module (so it may be taken from inside the log's lock), and into the session's file. It is
/// never cleared, and a read of the file takes the list into account, so a file written at the same
/// moment by another command cannot lose it.
pub fn mark_conductor(p: &Project, id: &str) -> R<()> {
    let lock = crate::lock::state_leaf(
        p,
        "marked.lock",
        &strings::t("sweep_core.session_files.mark_conductor.1", &[]),
    )?;
    let mut ids = marked_ids(p);
    if ids.iter().any(|x| x == id) {
        return Ok(());
    }
    ids.push(id.to_string());
    ids.sort();
    util::atomic_write(
        &marked_path(p),
        serde_json::to_string_pretty(&json!({"ids": ids}))?.as_bytes(),
    )?;
    if let Some(mut f) = read(p, id)? {
        f.conductor = true;
        write(p, id, &f)?;
    }
    drop(lock);
    renew_table(p);
    Ok(())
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
            // The work of a session counts before its file goes (C-9, D-51).
            if let Some(id) = e.path().file_stem().and_then(|x| x.to_str()) {
                if let Ok(Some(mut f)) = read(p, id) {
                    let _ = crate::cost::read_session(p, id, &mut f);
                }
            }
            let _ = fs::remove_file(e.path());
        }
    }
}
