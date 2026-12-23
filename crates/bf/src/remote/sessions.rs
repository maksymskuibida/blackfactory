//! Two main sessions on one intent: what a joined log leaves, and until when it is said. The line `log.joined` in
//! that log names both. This machine says it until a later sync of its own joins nothing in that log; the
//! lines it is through with are kept by their first seal in the state folder.

use super::sync::Joined;
use crate::events::{Place, FIRST_SEAL, LOG_JOINED};
use crate::store::{layout, Project};
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;

const FILE: &str = "joined-over.json";

/// What one line `log.joined` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Two {
    pub log: String,
    pub sessions: Vec<String>,
    seal: String,
}

fn file(p: &Project) -> PathBuf {
    p.state_dir().join(FILE)
}

fn over(p: &Project) -> BTreeSet<String> {
    std::fs::read_to_string(file(p))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// The newest line of a log that names two sessions. The text of the log is read as it stands: what this says is a
/// hint, and only a line with the words of its kind is parsed.
fn newest(p: &Project) -> Option<Two> {
    let text = std::fs::read_to_string(p.log_path()).ok()?;
    let mut lines = text.lines().rev().filter(|l| l.contains(LOG_JOINED));
    let e = lines.find_map(|l| {
        let e: Value = serde_json::from_str(l).ok()?;
        (e["kind"] == LOG_JOINED).then_some(e)
    })?;
    let text = |k: &str| e[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    Some(Two {
        log: Place::Intent.show(p),
        sessions: serde_json::from_value(e["sessions"].clone()).ok()?,
        seal: text(FIRST_SEAL).or_else(|| text("h"))?,
    })
}

/// The lines that still hold, the newest of each intent's log. What cannot be read is none.
pub fn standing(p: &Project) -> Vec<Two> {
    let over = over(p);
    layout::intents_of(&p.root)
        .into_iter()
        .filter_map(|(space, intent)| newest(&p.clone().with_intent(&space, &intent).ok()?))
        .filter(|t| !over.contains(&t.seal))
        .collect()
}

/// The sessions to name in the checklist of the intent in hand.
pub fn for_checklist(p: &Project) -> Vec<String> {
    if !p.layout.has_intent() {
        return Vec::new();
    }
    let of = newest(p).filter(|t| !over(p).contains(&t.seal));
    of.map(|t| t.sessions).unwrap_or_default()
}

/// After a sync that went through: a line that stood before it is over when the sync joined nothing in its log. A
/// failure to note it only says the line once more.
pub fn settle(p: &Project, before: &[Two], joined: &[Joined]) {
    let done = before
        .iter()
        .filter(|t| !joined.iter().any(|j| j.log == t.log))
        .map(|t| t.seal.clone());
    let mut all = over(p);
    let was = all.len();
    all.extend(done);
    if all.len() > was {
        let _ = util::atomic_write(&file(p), json!(all).to_string().as_bytes());
    }
}
