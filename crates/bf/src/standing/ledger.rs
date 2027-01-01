//! Claude's own ledger file, as it stands or as it read last.

use super::ledger_view::read;
use super::waiting::Wait;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(crate) const FILE: &str = "ledger.md";

/// The ledger as it stands, or the last version that read.
pub(crate) struct Ledger {
    /// `None` with no file yet, or a file that never read.
    pub view: Option<Value>,
    /// The sentence that says why the file cannot be read as text. No line of a text is a fault.
    pub fault: Option<String>,
}

impl Ledger {
    /// The items that wait for the human.
    pub fn waits(&self) -> Vec<Wait> {
        let text = |i: &Value, key: &str| i[key].as_str().unwrap_or("").to_string();
        self.view
            .iter()
            .flat_map(|v| v["waiting_for_you"].as_array().into_iter().flatten())
            .map(|i| Wait::Ledger {
                id: text(i, "id"),
                sentence: text(i, "sentence"),
            })
            .collect()
    }
}

/// The text of a note of a session, or `None` with no file yet. A letter in another encoding hides nothing: its place is
/// marked and the rest stands. Only what is no text at all does not read.
pub(crate) fn text_of(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.contains(&0) => Err(std::io::ErrorKind::InvalidData.into()),
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Where the last version that read is kept, in the state folder: a read of the status writes nothing
/// into the project.
fn kept(p: &Project) -> PathBuf {
    let name = ["ledger", p.space(), p.intent(), "json"].join(".");
    p.state_dir().join(name)
}

pub(crate) fn read_ledger(p: &Project) -> Ledger {
    ledger_of(p, true)
}

/// The ledger as `read_ledger` gives it, with no copy kept of a version that reads.
pub(crate) fn peek_ledger(p: &Project) -> Ledger {
    ledger_of(p, false)
}

fn ledger_of(p: &Project, keep: bool) -> Ledger {
    let last = || {
        let text = std::fs::read_to_string(kept(p)).ok()?;
        serde_json::from_str(&text).ok()
    };
    let none = Ledger {
        view: None,
        fault: None,
    };
    // A fault, with what the reader gets instead: the last version that read, or nothing.
    let at_fault = |why: String| {
        let view = last();
        let shown = if view.is_some() {
            "around.ledger.shows_last"
        } else {
            "around.ledger.shows_none"
        };
        Ledger {
            view,
            fault: Some([why, t(shown, &[])].join(" ")),
        }
    };
    let text = match text_of(&p.layout.intent_git().join(FILE)) {
        Ok(Some(text)) => text,
        Ok(None) => return none,
        Err(e) => return at_fault(t("around.ledger.unreadable", &[("why", &e.to_string())])),
    };
    let view = serde_json::to_value(read(&text)).ok();
    let new = |v: &&Value| keep && last().as_ref() != Some(*v);
    if let Some(view) = view.as_ref().filter(new) {
        // Without the kept copy a later fault has nothing to fall back to, and no more.
        let _ = std::fs::create_dir_all(p.state_dir());
        let _ = crate::util::atomic_write(&kept(p), view.to_string().as_bytes());
    }
    Ledger { view, fault: None }
}
