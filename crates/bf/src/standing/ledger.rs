//! Claude's own ledger file, as it stands or as it read last.

use super::ledger_view::ledger_view;
use super::waiting::Wait;
use crate::facts::gather::fault_words;
use crate::flow::page::parse;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::path::PathBuf;

pub(crate) const FILE: &str = "ledger.md";

/// The ledger as it stands, or the last version that read.
pub(crate) struct Ledger {
    /// `None` with no file yet, or a file that never read.
    pub view: Option<Value>,
    /// The sentence that names the line the file does not read at.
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
    let text = match std::fs::read_to_string(p.layout.intent_git().join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return none,
        Err(e) => return at_fault(t("around.ledger.unreadable", &[("why", &e.to_string())])),
    };
    match parse(FILE, &text) {
        Ok(page) => {
            let view = serde_json::to_value(ledger_view(&page)).ok();
            let new = |v: &&Value| keep && last().as_ref() != Some(*v);
            if let Some(view) = view.as_ref().filter(new) {
                // Without the kept copy a later fault has nothing to fall back to, and no more.
                let _ = std::fs::create_dir_all(p.state_dir());
                let _ = crate::util::atomic_write(&kept(p), view.to_string().as_bytes());
            }
            Ledger { view, fault: None }
        }
        Err(e) => at_fault(t(
            "around.ledger.fault",
            &[
                ("line", &e.line.to_string()),
                ("why", &fault_words(&e.fault)),
            ],
        )),
    }
}
