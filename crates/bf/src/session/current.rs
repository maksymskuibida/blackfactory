//! The workspace's current intent (component: session, C-3, D-51): the intent a command and a message
//! that carry no session id act on. It is kept in one file, `current.json`, in the workspace's state
//! folder, outside the project, and is set only on the human's words: by every creation of an intent
//! that does not say `--do-not-make-current`, and by a switch with no session id on the words of a
//! message with no session id. Archiving the current intent leaves none.
//!
//! No file, a file that cannot be read, or a file that names an intent that is archived or gone gives
//! none current. The flat first intent of an old project is never read as current: no path of this
//! module gives it (D-51, K-11 finding r2.4).

use crate::refusal::R;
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
