//! The workspace's current intent (component: session, C-3, D-51): the intent a command and a message
//! that carry no session id act on. It is kept in one file, `current.json`, in the workspace's state
//! folder, outside the project, and is set only on the human's words: by every creation of an intent
//! that does not say `--do-not-make-current`, and by a switch with no session id on the words of a
//! message with no session id. Archiving the current intent leaves none.
//!
//! No file, a file that cannot be read, or a file that names an intent that is archived or gone gives
//! none current. The flat first intent of an old project is never read as current: no path of this
//! module gives it (D-51, K-11 finding r2.4).

use crate::events::{self, Event, Scope};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The event written at every change of the current intent, to the workspace log.
pub const EVENT: &str = "intent.current.set";

/// The file of the current intent in a state folder.
pub fn file_in(state_dir: &Path) -> PathBuf {
    state_dir.join("current.json")
}

/// What the file says, with nothing checked against the registry: the space and the intent it names,
/// or none for no file, an unreadable file and a file that says none.
pub fn read_in(state_dir: &Path) -> Option<(String, String)> {
    let text = std::fs::read_to_string(file_in(state_dir)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let space = v.get("space")?.as_str()?.to_string();
    let intent = v.get("intent")?.as_str()?.to_string();
    (!space.is_empty() && !intent.is_empty()).then_some((space, intent))
}

/// The workspace's current intent: what the file names, when that intent exists and is not archived.
/// None on every project that holds no record, an old one included (D-51).
pub fn workspace_current(p: &Project) -> R<Option<(String, String)>> {
    workspace_current_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn workspace_current_cx(cx: &mut Cx) -> R<Option<(String, String)>> {
    let Some((space, intent)) = read_in(&cx.project().state_dir()) else {
        return Ok(None);
    };
    let reg = cx.registry_now()?;
    Ok(reg
        .intent(&space, &intent)
        .is_some_and(|i| !i.archived)
        .then_some((space, intent)))
}

/// The same for a command that has only the workspace's root so far. A log that cannot be replayed
/// leaves the file's word as it is: the command that reads the log says why it is broken.
pub fn of_root(root: &Path) -> Option<(String, String)> {
    let dir = Project::state_dir_of_root(root)?;
    let named = read_in(&dir)?;
    match Project::discover_workspace(root) {
        Ok(mut p) => {
            p.state_base = dir.parent().map(Path::to_path_buf);
            match workspace_current(&p) {
                Ok(c) => c,
                Err(_) => Some(named),
            }
        }
        Err(_) => Some(named),
    }
}

/// Write the file: the new current intent, or none. The caller holds the workspace lock.
pub(crate) fn write(p: &Project, to: Option<(&str, &str)>) -> R<()> {
    let v = match to {
        Some((s, i)) => json!({"space": s, "intent": i}),
        None => json!({"space": Value::Null, "intent": Value::Null}),
    };
    std::fs::create_dir_all(p.state_dir())?;
    crate::util::atomic_write(
        &file_in(&p.state_dir()),
        serde_json::to_string_pretty(&v)?.as_bytes(),
    )?;
    Ok(())
}

/// What a change rests on, written into its event.
pub enum Source<'a> {
    /// The message of the human whose words a switch with no session id used: its log and number, the
    /// quote and the name the words were read as.
    Words(&'a crate::intents::Said, &'a str),
    /// The event of the creation or the archiving that made the change, by its kind and number.
    Event(&'a str, u64),
}

/// Set the current intent, or none, and write the one `intent.current.set` event for it, at one step
/// under the workspace lock the caller holds (D-51).
pub fn set(p: &Project, to: Option<(&str, &str)>, source: Source) -> R<()> {
    set_cx(&mut Cx::uncached(p), to, source)
}

/// The same for a command that has its context.
pub fn set_cx(cx: &mut Cx, to: Option<(&str, &str)>, source: Source) -> R<()> {
    // The file and its event change together or not at all: an event that cannot be written gives the
    // file back as it was.
    if let Source::Words(said, _) = &source {
        crate::intents::mark_used_cx(
            cx,
            &said.log,
            said.seq,
            &said.decision,
            &said.thing,
            &said.hash,
        )?;
    }
    let p = cx.project();
    let file = file_in(&p.state_dir());
    let old = std::fs::read(&file).ok();
    write(p, to)?;
    let mut data = json!({
        "space": to.map(|t| t.0),
        "intent": to.map(|t| t.1),
        "set": to.is_some(),
    });
    match source {
        Source::Words(said, name) => {
            data["log"] = json!(said.log);
            data["message"] = json!(said.seq);
            data["quote"] = json!(said.quote);
            data["read_as"] = json!(name);
        }
        Source::Event(kind, seq) => {
            data["source"] = json!({"kind": kind, "seq": seq});
        }
    }
    if let Err(e) = events::append_to(p, &Scope::Workspace, Event::new(EVENT, data)) {
        let _ = match &old {
            Some(bytes) => crate::util::atomic_write(&file, bytes),
            None => std::fs::remove_file(&file),
        };
        return Err(e);
    }
    Ok(())
}
