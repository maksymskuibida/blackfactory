//! What the rows of the guard's signed table say: where the state folder is, which intent a session is tied to, and where
//! the pass of a call goes. It refuses nothing.

use crate::base::args::Args;
use crate::base::opened::note_opened;
use serde_json::Value;
use std::path::{Path, PathBuf};

thread_local! {
    /// The session id of the payload judged now, empty when the payload has none.
    static SESSION: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Note whose call is judged from here on.
pub(crate) fn judge_session(payload: &Value) {
    let id = payload["session_id"].as_str().unwrap_or("").to_string();
    SESSION.with(|s| *s.borrow_mut() = id);
}

/// What the table says of the session judged now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Tie {
    /// A table in today's form holds no sessions: today's rules.
    Legacy,
    /// Tied to an intent of a space.
    Intent {
        space: String,
        intent: String,
        conductor: bool,
    },
    /// Tied to a space and no intent.
    Space { space: String, conductor: bool },
    /// Tied to nothing, or a session the table has no row for.
    Outside,
}

/// The intent entry a path is in the drafts, the pages or the idea file of.
pub(crate) fn entry_of_path<'a>(table: &'a Value, rel: &str) -> Option<(&'a Value, bool)> {
    let low = rel.to_lowercase();
    for e in table["intents"].as_array()? {
        for key in ["drafts", "pages"] {
            let d = e[key]
                .as_str()
                .unwrap_or("")
                .trim_end_matches('/')
                .to_lowercase();
            if !d.is_empty() && (low == d || low.starts_with(&format!("{d}/"))) {
                return Some((e, false));
            }
        }
        let idea = e["idea"].as_str().unwrap_or("").to_lowercase();
        if !idea.is_empty() && low == idea {
            return Some((e, true));
        }
    }
    None
}

fn session_tie(table: &Value) -> Tie {
    let Some(intents) = table["intents"].as_array() else {
        return Tie::Legacy;
    };
    let sid = SESSION.with(|s| s.borrow().clone());
    if sid.is_empty() {
        // A payload with no session id, which the harness never sends: with one intent in the workspace
        // it is that intent's, as today's rules always read it; with several it is outside every one.
        if let [only] = intents.as_slice() {
            return Tie::Intent {
                space: only["space"].as_str().unwrap_or("").to_string(),
                intent: only["intent"].as_str().unwrap_or("").to_string(),
                conductor: false,
            };
        }
        return Tie::Outside;
    }
    let Some(row) = table["sessions"]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(sid.as_str())))
    else {
        return Tie::Outside;
    };
    let conductor = row["conductor"].as_bool().unwrap_or(false);
    match (row["space"].as_str(), row["intent"].as_str()) {
        (Some(s), Some(i)) => Tie::Intent {
            space: s.to_string(),
            intent: i.to_string(),
            conductor,
        },
        (Some(s), None) => Tie::Space {
            space: s.to_string(),
            conductor,
        },
        _ => Tie::Outside,
    }
}

pub(crate) fn state_dir(table: &Value) -> &str {
    table["state_dir"].as_str().unwrap_or("")
}

/// The key of the table's project, whose state folder is `sd`: from the one function that gives it.
pub(crate) fn table_key(table: &Value, sd: &str) -> Option<String> {
    let key = crate::key::read(Path::new(sd), Path::new(table["root"].as_str()?))?;
    let file = crate::key::file(Path::new(sd));
    if file.is_file() {
        note_opened(&file);
    }
    Some(key)
}

/// The project's state folder as the call finds it, by the one resolver of C-3: `BF_STATE_HOME`, else
/// `XDG_STATE_HOME`, else the account's home from the account database, never `HOME`, with the table's
/// project id under it (T-2, D-48). It reads the key and files the pass there. At most one account lookup,
/// and none when a state variable is set. A table that names no state id (a bare table of a test)
/// keeps its own folder; with no home and no variable the folder is none, so no key is found.
pub fn state_dir_at_call(table: &Value) -> String {
    let id = table["state_id"].as_str().unwrap_or("");
    if id.is_empty() {
        return state_dir(table).to_string();
    }
    match crate::store::layout::state_base() {
        Some((b, _)) => b.join(id).to_string_lossy().to_string(),
        None => String::new(),
    }
}

/// The space and the intent that one call of the engine names, when it names one.
fn named_intent(table: &Value, args: &Args) -> Option<(String, String)> {
    let intent = args.flag("intent")?.to_string();
    let space = args.flag("space").map(str::to_string).or_else(|| {
        let mut spaces = table["intents"].as_array()?.iter().filter_map(|e| {
            (e["intent"].as_str() == Some(intent.as_str()))
                .then(|| e["space"].as_str().map(str::to_string))
                .flatten()
        });
        match (spaces.next(), spaces.next()) {
            (Some(s), None) => Some(s),
            _ => None,
        }
    })?;
    Some((space, intent))
}

/// The folder of an intent in the project's state folder, or that folder itself for the flat first intent.
fn intent_dir(table: &Value, sd: &str, space: &str, intent: &str) -> PathBuf {
    let flat = row_of(table, space, intent)
        .and_then(|e| e["flat"].as_bool())
        .unwrap_or(
            space == crate::store::layout::DEFAULT_SPACE
                && intent == crate::store::layout::FIRST_INTENT,
        );
    if flat {
        PathBuf::from(sd)
    } else {
        Path::new(sd).join("intents").join(space).join(intent)
    }
}

fn row_of<'a>(table: &'a Value, space: &str, intent: &str) -> Option<&'a Value> {
    table["intents"]
        .as_array()?
        .iter()
        .find(|e| e["space"].as_str() == Some(space) && e["intent"].as_str() == Some(intent))
}

/// Where the pass of one call that names its caller goes: the folder of the intent the call names, else of the one
/// the session is tied to. A session tied to none, and an intent the table does not know, take the project's state
/// folder, where the command looks too.
pub(crate) fn caller_pass_dir(table: &Value, sd: &str, args: &Args) -> PathBuf {
    let of = |space: &str, intent: &str| {
        row_of(table, space, intent).map(|_| intent_dir(table, sd, space, intent))
    };
    let dir = match named_intent(table, args) {
        Some((space, intent)) => of(&space, &intent),
        None if args.flag("intent").is_some() => None,
        None => match session_tie(table) {
            Tie::Intent { space, intent, .. } => of(&space, &intent),
            _ => None,
        },
    };
    dir.unwrap_or_else(|| PathBuf::from(sd))
}
