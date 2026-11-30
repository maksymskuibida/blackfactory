//! The session's file and its ties (component: session files, C-3, D-51): `sessions/<id>.json` in
//! the state folder, the first tie, the move on the human's words, the marks and the conductor list.
//! The judging of a move's words is not here: the caller (the judge of words, C-5) hands the log and
//! the number of the message it used, and this module only writes what that gives.

use super::id::valid_id;
use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const OLD_SECONDS: u64 = 30 * 24 * 3600;

/// What the session's file holds: its space and intent (or the space and no intent, or neither),
/// the mark of a tie with no words, the conductor mark, and the bytes of the transcripts already read
/// for the cost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionFile {
    pub space: Option<String>,
    pub intent: Option<String>,
    #[serde(default)]
    pub mark: bool,
    #[serde(default)]
    pub conductor: bool,
    #[serde(default)]
    pub transcripts: serde_json::Map<String, Value>,
    #[serde(default)]
    pub saved_at: u64,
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

/// Hold the lock of the session files while `body` runs.
fn locked<T>(p: &Project, body: impl FnOnce() -> R<T>) -> R<T> {
    let dir = p.state_dir();
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("sessions.lock"))?;
    lock.lock().map_err(|e| {
        crate::refusal::err(crate::strings::t(
            "cli.session.lock_sessions",
            &[("why", &e.to_string())],
        ))
    })?;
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
/// are the same), each with the log and the number of the message, or none for a tie with no words.
fn write_switched(
    p: &Project,
    id: &str,
    from: &Option<Place>,
    to: &Option<Place>,
    words: &Option<Words>,
) -> R<()> {
    let data = json!({
        "session": id,
        "from": place_json(from),
        "to": place_json(to),
        "log": words.as_ref().map(|w| w.log.clone()),
        "message": words.as_ref().map(|w| w.number),
    });
    // A tie from nothing leaves no log: the event lies in the log the session enters only.
    let (a, b) = (scope_of(to), scope_of(from));
    events::append_to(p, &a, Event::new("session.switched", data.clone()))?;
    if from.is_some() && a != b {
        events::append_to(p, &b, Event::new("session.switched", data))?;
    }
    Ok(())
}

/// The first tie of a session with no file: to the workspace's current intent, with no words and the
/// mark set. With no open intent the session is tied to nothing, with no mark and no event, and its
/// file is written all the same so that its cost is known. Old files are removed under the lock.
pub fn first_tie(p: &Project, id: &str, current: &Option<Place>) -> R<SessionFile> {
    let f = first_tie_locked(p, id, current)?;
    renew_table(p);
    Ok(f)
}

/// The guard table holds each session's space, intent and conductor mark (D-53), so a tie, a move and a
/// mark renew it, after the session files' own lock is let go and under the workspace lock the renewal
/// takes. A caller never holds a lock that ranks after the workspace lock here (the mark is set after
/// the log's lock is let go). A table that still cannot be renewed keeps the old rows until the next
/// command that changes state renews it: a session's old row stands until then, for a switch as well.
fn renew_table(p: &Project) {
    let _ = p.write_guard();
}

fn first_tie_locked(p: &Project, id: &str, current: &Option<Place>) -> R<SessionFile> {
    locked(p, || {
        if let Some(f) = read(p, id)? {
            return Ok(f);
        }
        let f = SessionFile {
            space: current.as_ref().map(|c| c.space.clone()),
            intent: current.as_ref().and_then(|c| c.intent.clone()),
            mark: current.as_ref().is_some_and(|c| c.intent.is_some()),
            conductor: in_marked_list(p, id),
            ..SessionFile::default()
        };
        if current.as_ref().is_some_and(|c| c.intent.is_some()) {
            write_switched(p, id, &None, current, &None)?;
        }
        write(p, id, &f)?;
        remove_old(p);
        Ok(read(p, id)?.unwrap_or(f))
    })
}

/// Tie a session that is tied to nothing to the current intent once one is open, with the mark set,
/// as a first tie (D-51).
pub fn tie_from_nothing(p: &Project, id: &str, current: &Option<Place>) -> R<Option<SessionFile>> {
    let f = tie_from_nothing_locked(p, id, current)?;
    if f.is_some() {
        renew_table(p);
    }
    Ok(f)
}

fn tie_from_nothing_locked(
    p: &Project,
    id: &str,
    current: &Option<Place>,
) -> R<Option<SessionFile>> {
    let Some(cur) = current.as_ref().filter(|c| c.intent.is_some()) else {
        return Ok(None);
    };
    locked(p, || {
        let Some(mut f) = read(p, id)? else {
            return Ok(None);
        };
        if f.space.is_some() {
            return Ok(None);
        }
        f.space = Some(cur.space.clone());
        f.intent = cur.intent.clone();
        f.mark = true;
        write_switched(p, id, &None, current, &None)?;
        write(p, id, &f)?;
        remove_old(p);
        Ok(Some(read(p, id)?.unwrap_or(f)))
    })
}

/// Tie or move a session to a place. `words` is the message the judge of words used for it, with its
/// log and number; with none, only the tie the agent may make is made, with the mark set: a session
/// with no file or tied to nothing to any intent, a session tied to a space and no intent to an intent
/// of its own space. Everything else needs words and is refused until they are given (D-51, D-52).
pub fn switch(p: &Project, id: &str, to: &Place, words: Option<Words>) -> R<SessionFile> {
    let f = switch_locked(p, id, to, words)?;
    renew_table(p);
    Ok(f)
}

fn switch_locked(p: &Project, id: &str, to: &Place, words: Option<Words>) -> R<SessionFile> {
    super::refuse_switch_in_working_copy(p)?;
    locked(p, || {
        let cur = read(p, id)?.unwrap_or_default();
        let from = cur.place();
        if words.is_none() {
            let to_intent = to.intent.is_some();
            let free = to_intent
                && match &cur {
                    c if c.space.is_none() => true,
                    c if c.intent.is_none() => c.space.as_deref() == Some(to.space.as_str()),
                    _ => false,
                };
            if !free {
                let on = from
                    .as_ref()
                    .map(|f| format!("{} {}", f.space, f.intent.clone().unwrap_or_default()))
                    .unwrap_or_default();
                let goes = format!("{} {}", to.space, to.intent.clone().unwrap_or_default());
                return Err(from_key(
                    "cli.refusal.move_no_words",
                    &[("on", on.trim()), ("to", goes.trim())],
                ));
            }
        }
        let mut f = cur;
        f.space = Some(to.space.clone());
        f.intent = to.intent.clone();
        f.mark = words.is_none();
        write_switched(p, id, &from, &Some(to.clone()), &words)?;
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
    let dir = p.state_dir();
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("marked.lock"))?;
    lock.lock().map_err(|e| {
        crate::refusal::err(crate::strings::t(
            "cli.session.lock_marked",
            &[("why", &e.to_string())],
        ))
    })?;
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
            let _ = fs::remove_file(e.path());
        }
    }
}
