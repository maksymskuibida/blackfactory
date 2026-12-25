//! The hook table as data: its entries, the quick copy of them in the state folder, and what makes a new entry one.
//!
//! The entries are sealed lines of the workspace log (`events::hooklog`). What a hook reads is the quick copy. An older
//! engine kept the table in the state folder alone, in [`FILE`]: it is read until its entries have their lines.

use crate::shell;
use crate::shell::path_patterns;
use crate::shell::words::{command_fits, command_words, pattern_words};
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The quick copy of the table, in the state folder.
pub const COPY: &str = "hooks.copy.json";
/// The file in which an engine of before kept the table, in the state folder.
pub const FILE: &str = "hooks.table.json";
/// The version of the format this engine writes. Version 2 added the refusing action, the match on a path,
/// the event `watch` and the engine action `pulse`.
pub const VERSION: u32 = 2;
/// The oldest version it still reads: every table of it is a table of today.
pub const OLDEST_VERSION: u32 = 1;
/// The most entries a table holds.
pub const MAX_ENTRIES: usize = 200;
/// The longest text of a reminder or a notice, in characters.
pub const MAX_TEXT: usize = 2000;
/// The longest command of a command action, in characters.
pub const MAX_COMMAND: usize = 2000;
/// The events an entry may name: the engine's names for the harness's hooks.
pub const EVENTS: &[&str] = &[
    "permission",
    "elicitation",
    "stop",
    "subagent-stop",
    "ask-answer",
    "idle",
    "start",
    "prompt",
    "pre-tool",
    "post-tool",
    "pre-compact",
    "session-end",
];

/// The event of the engine's own watch. No hook of the harness calls it, so it is not one of `EVENTS`.
pub const WATCH: &str = "watch";

/// The events whose answer carries no text to Claude, so a reminder or a notice on them says nothing.
pub const MUTE_EVENTS: &[&str] = &[
    "permission",
    "elicitation",
    "idle",
    "pre-compact",
    "session-end",
];

/// The engine actions an entry may name.
pub const ENGINE_ACTIONS: &[&str] = &["ledger", "checklist", "cleanup-list", PULSE];
/// The engine action that hands over one line when a slow place shows. It belongs to the event `stop`.
pub const PULSE: &str = "pulse";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Action {
    /// A text handed back to Claude in the event's own form.
    Reminder { text: String },
    /// A text shown when a matching command is about to run. Never blocks.
    Notice { text: String },
    /// An action of the engine by name.
    Engine { name: String },
    /// Any command, run by the shell in the project folder.
    Command { argv: String },
    /// Stops a matching call before it runs, with what is off limits and why.
    Refuse { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Scope {
    Everyone,
    Session { id: String },
    Role { role: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum End {
    /// Removed when it has fired.
    Once,
    /// Until the named gate is approved.
    Gate {
        name: String,
    },
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub event: String,
    /// A tool name, or several joined by `|`. Empty: any tool.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool: String,
    /// A pattern over the words of one command (`git push *`). Empty: any command.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    /// A pattern over the file a tool call writes (`paths::fits`). Empty: any call.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    pub action: Action,
    pub scope: Scope,
    pub end: End,
    /// The intent the entry was added for, as `space/intent`; empty when added with no intent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub intent: String,
    /// Who added it: the identity the engine saw.
    pub by: String,
    pub at: String,
    /// Fields this engine does not know. They are kept as they are, and an entry that has one refuses
    /// nothing: what it was meant to narrow cannot be told.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
    /// The same inside `action`, `scope` and `end`, by the name of the part. `parsed` finds them and `as_json`
    /// puts them back.
    #[serde(skip)]
    pub unknown_inside: BTreeMap<String, BTreeMap<String, Value>>,
}

/// The parts of an entry that are objects of their own.
const PARTS: &[&str] = &["action", "scope", "end"];

impl Entry {
    pub fn is_refusal(&self) -> bool {
        matches!(self.action, Action::Refuse { .. })
    }

    /// Whether the entry may stop a call: a refusal of which every field is known.
    pub fn may_stop(&self) -> bool {
        self.is_refusal() && self.is_understood()
    }

    /// Whether every field of the entry is one this engine knows.
    pub fn is_understood(&self) -> bool {
        self.unknown.is_empty() && self.unknown_inside.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    pub version: u32,
    /// The number the next entry takes.
    pub next: u64,
    pub entries: Vec<Entry>,
}

impl Default for Table {
    fn default() -> Table {
        Table {
            version: VERSION,
            next: 1,
            entries: Vec::new(),
        }
    }
}

/// What reading the table file gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    /// No file: the empty table.
    Missing,
    Table(Table),
    /// A file of another version or that does not parse: ignored, with the reason for `hooks list`.
    Ignored(String),
}

/// The quick copy of the table, with the entries that ended here and have no line for that yet: the id and why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuickCopy {
    pub table: Table,
    pub ended: BTreeMap<String, String>,
}

/// The path of the quick copy.
pub fn copy_path(state: &Path) -> PathBuf {
    state.join(COPY)
}

/// The quick copy, or none when there is no file or it does not read.
pub fn read_copy(state: &Path) -> Option<QuickCopy> {
    let raw: Value = serde_json::from_str(&std::fs::read_to_string(copy_path(state)).ok()?).ok()?;
    Some(QuickCopy {
        table: parsed(&raw["table"]).ok()?,
        ended: serde_json::from_value(raw["ended"].clone()).unwrap_or_default(),
    })
}

/// Writes the quick copy atomically. The caller holds its lock.
pub fn write_copy(state: &Path, copy: &QuickCopy) -> std::io::Result<()> {
    let table = as_json(&copy.table).map_err(std::io::Error::other)?;
    let whole = serde_json::json!({"table": table, "ended": copy.ended});
    let text = serde_json::to_string_pretty(&whole).map_err(std::io::Error::other)?;
    util::atomic_write(&copy_path(state), text.as_bytes())
}

/// Whether the state folder holds a table at all. One or two looks at the folder.
pub fn is_there(state: &Path) -> bool {
    copy_path(state).exists() || path(state).exists()
}

/// One entry as its line holds it, and back.
pub fn entry_json(entry: &Entry) -> Value {
    let one = Table {
        entries: vec![entry.clone()],
        ..Table::default()
    };
    as_json(&one).map_or(Value::Null, |mut v| v["entries"][0].take())
}

pub fn entry_of(raw: &Value) -> Option<Entry> {
    let whole = serde_json::json!({"version": VERSION, "next": 1, "entries": [raw]});
    parsed(&whole).ok()?.entries.pop()
}

/// The path of the older table.
pub fn path(state: &Path) -> PathBuf {
    state.join(FILE)
}

/// The table of a file, with the fields it holds and this engine does not know.
pub fn parsed(raw: &Value) -> serde_json::Result<Table> {
    let mut table = Table::deserialize(raw)?;
    for (i, e) in table.entries.iter_mut().enumerate() {
        let known = serde_json::to_value(&*e)?;
        for part in PARTS {
            let Some(fields) = raw["entries"][i][part].as_object() else {
                continue;
            };
            let unknown: BTreeMap<String, Value> = fields
                .iter()
                .filter(|(k, _)| known[part].get(k.as_str()).is_none())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !unknown.is_empty() {
                e.unknown_inside.insert(part.to_string(), unknown);
            }
        }
    }
    Ok(table)
}

/// The table as it stands in its file, the fields this engine does not know included.
pub fn as_json(table: &Table) -> serde_json::Result<Value> {
    let mut v = serde_json::to_value(table)?;
    for (i, e) in table.entries.iter().enumerate() {
        for (part, fields) in &e.unknown_inside {
            for (k, x) in fields {
                v["entries"][i][part][k] = x.clone();
            }
        }
    }
    Ok(v)
}

/// Reads the table of a state folder: the quick copy, or the older file where there is no copy yet. A read of one
/// small file; nothing else.
pub fn read(state: &Path) -> Read {
    let (file, is_copy) = match copy_path(state) {
        copy if copy.exists() => (copy, true),
        _ => (path(state), false),
    };
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(e) => {
            return Read::Ignored(t(
                "around.hooks.table.unreadable",
                &[("why", &e.to_string())],
            ))
        }
    };
    let raw = serde_json::from_str::<Value>(&text);
    match raw.and_then(|v| parsed(if is_copy { &v["table"] } else { &v })) {
        // An older table is one of today's from here on, so the next write gives it today's version.
        Ok(tb) if (OLDEST_VERSION..=VERSION).contains(&tb.version) => Read::Table(Table {
            version: VERSION,
            ..tb
        }),
        Ok(tb) => Read::Ignored(t(
            "around.hooks.table.version",
            &[("version", &tb.version.to_string())],
        )),
        Err(e) => Read::Ignored(t("around.hooks.table.broken", &[("why", &e.to_string())])),
    }
}

/// The entries a hook call may use: none for a missing or ignored table, and none that ended here.
pub fn entries(state: &Path) -> Vec<Entry> {
    let Read::Table(mut table) = read(state) else {
        return Vec::new();
    };
    // Only an entry that ends can have ended, so the table of most projects is read once.
    if table.entries.iter().any(|e| e.end != End::Always) {
        let ended = read_copy(state).unwrap_or_default().ended;
        table.entries.retain(|e| !ended.contains_key(&e.id));
    }
    table.entries
}

/// Writes the table as an engine of before did, atomically.
pub fn write(state: &Path, table: &Table) -> std::io::Result<()> {
    let text = as_json(table)
        .and_then(|v| serde_json::to_string_pretty(&v))
        .map_err(std::io::Error::other)?;
    util::atomic_write(&path(state), text.as_bytes())
}

/// Why an entry was not added. A plain input error names the thing; none of these is a rule.
#[derive(Debug, PartialEq, Eq)]
pub enum AddError {
    UnknownEvent(String),
    /// A reminder or a notice on an event whose answer carries no text.
    MuteEvent(String),
    /// A notice on an event that is not before a tool call.
    NoticeNeedsPreTool,
    EmptyText,
    TextTooLong(usize),
    UnknownEngineAction(String),
    EmptyCommand,
    CommandTooLong(usize),
    TableFull(usize),
    /// A pattern or a tool name that cannot be read.
    BadMatch(String),
    /// A command pattern whose first word begins with a wildcard, so that it names no program.
    OpenMatch(String),
    /// A command pattern that no command can fit, with the patterns that its commands do fit.
    DeadMatch(String, Vec<String>),
    /// A match on an event that has no tool or command.
    MatchNeedsToolEvent(String),
    /// A refusing entry on an event that is not before a tool call.
    RefuseNeedsPreTool,
    /// A refusing entry that names no tool, no command and no path.
    RefuseNeedsMatch,
    /// An engine action on the event `watch`, which takes reminders and commands.
    WatchAction,
    /// The action `pulse` on an event other than `stop`.
    PulseNeedsStop(String),
}

/// What a new entry is, before it has an id.
#[derive(Debug, Clone)]
pub struct New {
    pub event: String,
    pub tool: String,
    pub command: String,
    pub path: String,
    pub action: Action,
    pub scope: Scope,
    pub end: End,
    pub intent: String,
    pub by: String,
    pub at: String,
}

impl New {
    fn action_refuses(&self) -> bool {
        matches!(self.action, Action::Refuse { .. })
    }
}

/// Whether the event names a tool call, so a match on a tool or a command means something.
pub fn is_tool_event(event: &str) -> bool {
    matches!(
        event,
        "pre-tool" | "post-tool" | "permission" | "ask-answer"
    )
}

/// Checks a new entry and puts it in the table with the next id. Returns the id.
pub fn add(table: &mut Table, new: New) -> Result<String, AddError> {
    if !EVENTS.contains(&new.event.as_str()) && new.event != WATCH {
        return Err(AddError::UnknownEvent(new.event));
    }
    if table.entries.len() >= MAX_ENTRIES {
        return Err(AddError::TableFull(MAX_ENTRIES));
    }
    match &new.action {
        Action::Reminder { text } | Action::Notice { text } | Action::Refuse { text } => {
            if new.action_refuses() && new.event != "pre-tool" {
                return Err(AddError::RefuseNeedsPreTool);
            }
            if MUTE_EVENTS.contains(&new.event.as_str()) {
                return Err(AddError::MuteEvent(new.event));
            }
            if text.trim().is_empty() {
                return Err(AddError::EmptyText);
            }
            let n = text.chars().count();
            if n > MAX_TEXT {
                return Err(AddError::TextTooLong(n));
            }
            if matches!(new.action, Action::Notice { .. }) && new.event != "pre-tool" {
                return Err(AddError::NoticeNeedsPreTool);
            }
            let unmatched = [&new.tool, &new.command, &new.path];
            if new.action_refuses() && unmatched.iter().all(|m| m.is_empty()) {
                return Err(AddError::RefuseNeedsMatch);
            }
        }
        Action::Engine { name } => {
            if !ENGINE_ACTIONS.contains(&name.as_str()) {
                return Err(AddError::UnknownEngineAction(name.clone()));
            }
            if new.event == WATCH {
                return Err(AddError::WatchAction);
            }
            if name == PULSE && new.event != "stop" {
                return Err(AddError::PulseNeedsStop(new.event));
            }
        }
        Action::Command { argv } => {
            if argv.trim().is_empty() {
                return Err(AddError::EmptyCommand);
            }
            let n = argv.chars().count();
            if n > MAX_COMMAND {
                return Err(AddError::CommandTooLong(n));
            }
        }
    }
    let matches = !new.tool.is_empty() || !new.command.is_empty() || !new.path.is_empty();
    if matches && !is_tool_event(&new.event) {
        return Err(AddError::MatchNeedsToolEvent(new.event));
    }
    if !new.tool.is_empty() && !tool_name_ok(&new.tool) {
        return Err(AddError::BadMatch(new.tool));
    }
    if !new.command.is_empty() && pattern_words(&new.command).is_empty() {
        return Err(AddError::BadMatch(new.command));
    }
    // The first word is held against the program alone, so such a pattern finds nothing further on in the line.
    if new.command.trim_start().starts_with('*') {
        return Err(AddError::OpenMatch(new.command));
    }
    if !new.command.is_empty() && !fits_itself(&new.command) {
        let forms = forms_that_fit(&new.command);
        return Err(AddError::DeadMatch(new.command, forms));
    }
    if !new.path.is_empty() && !path_patterns::pattern_ok(&new.path) {
        return Err(AddError::BadMatch(new.path));
    }
    let id = format!("H-{}", table.next);
    table.next += 1;
    table.entries.push(Entry {
        id: id.clone(),
        event: new.event,
        tool: new.tool,
        command: new.command,
        path: new.path,
        action: new.action,
        scope: new.scope,
        end: new.end,
        intent: new.intent,
        by: new.by,
        at: new.at,
        unknown: BTreeMap::new(),
        unknown_inside: BTreeMap::new(),
    });
    Ok(id)
}

/// Takes an entry out. Returns whether it was there.
pub fn remove(table: &mut Table, id: &str) -> bool {
    let before = table.entries.len();
    table.entries.retain(|e| e.id != id);
    table.entries.len() != before
}

fn tool_name_ok(s: &str) -> bool {
    s.split('|').all(|t| {
        !t.is_empty()
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '*' | ':' | '.'))
    })
}

/// A command line, read once for however many patterns ask about it.
pub struct Line<'a> {
    text: &'a str,
    words: OnceCell<Vec<Vec<String>>>,
}

impl<'a> Line<'a> {
    pub fn new(text: &'a str) -> Line<'a> {
        Line {
            text,
            words: OnceCell::new(),
        }
    }

    /// Whether any command of the line fits the pattern.
    pub fn fits(&self, pattern: &str) -> bool {
        let read = || {
            let commands = shell::commands(self.text).into_iter();
            commands.map(|p| command_words(&p.words)).collect()
        };
        !self.text.is_empty()
            && self
                .words
                .get_or_init(read)
                .iter()
                .any(|w| command_fits(pattern, w))
    }
}

/// Whether a pattern, read as a command line, fits itself. One that does not has something in it that is left out
/// before a command is compared, so it fits no command.
fn fits_itself(pattern: &str) -> bool {
    Line::new(pattern).fits(pattern)
}

/// The patterns that fit the commands of a pattern read as a line, one for each command. One that names no program
/// is left out.
fn forms_that_fit(pattern: &str) -> Vec<String> {
    // What cannot stand in a word of a pattern becomes a star.
    let word = |w: &String| {
        let apart = |c: char| c.is_whitespace() || "'\"\\;&|<>()`#".contains(c);
        w.replace(apart, "*")
    };
    let mut forms: Vec<String> = Vec::new();
    for c in shell::commands(pattern) {
        let words: Vec<String> = command_words(&c.words).iter().map(word).collect();
        let form = words.join(" ");
        if !form.starts_with('*') && fits_itself(&form) && !forms.contains(&form) {
            forms.push(form);
        }
    }
    forms
}
