//! The hook table: the entries Claude registers, and which of them an event calls for.
//!
//! The table is one small file in the project's state folder, written only by the commands that add and
//! remove entries, and never read from the repository: a cloned project cannot bring a hook that runs a
//! command. This module takes the state folder as a parameter and looks nowhere else.
//!
//! The reading path is the fast path of every hook call: a missing file is no table, and nothing here
//! locks, writes or replays a log to find that out.

use crate::shellparse;
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The file of the table, in the state folder.
pub const FILE: &str = "hooks.table.json";
/// The version of the format this engine writes and reads.
pub const VERSION: u32 = 1;
/// The most entries a table holds.
pub const MAX_ENTRIES: usize = 200;
/// The longest text of a reminder or a notice, in characters.
pub const MAX_TEXT: usize = 2000;
/// The longest command of a command action, in characters.
pub const MAX_COMMAND: usize = 2000;
/// A stop of one session within this many seconds of one that was turned back is let through.
pub const STOP_GAP_SECS: u64 = 5;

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

/// The events whose answer carries no text to Claude, so a reminder or a notice on them says nothing.
pub const MUTE_EVENTS: &[&str] = &["permission", "elicitation", "idle", "session-end"];

/// The engine actions an entry may name.
pub const ENGINE_ACTIONS: &[&str] = &["ledger", "checklist", "cleanup-list"];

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
    /// A pattern over the words of one command (`git push*`). Empty: any command.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub command: String,
    pub action: Action,
    pub scope: Scope,
    pub end: End,
    /// The intent the entry was added for, as `space/intent`; empty when added with no intent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub intent: String,
    /// Who added it: the identity the engine saw.
    pub by: String,
    pub at: String,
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

/// The path of the table.
pub fn path(state: &Path) -> PathBuf {
    state.join(FILE)
}

/// Reads the table of a state folder. One `open` and a read of a small file; nothing else.
pub fn read(state: &Path) -> Read {
    let text = match std::fs::read_to_string(path(state)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(e) => {
            return Read::Ignored(t(
                "around.hooks.table.unreadable",
                &[("why", &e.to_string())],
            ))
        }
    };
    match serde_json::from_str::<Table>(&text) {
        Ok(tb) if tb.version == VERSION => Read::Table(tb),
        Ok(tb) => Read::Ignored(t(
            "around.hooks.table.version",
            &[("version", &tb.version.to_string())],
        )),
        Err(e) => Read::Ignored(t("around.hooks.table.broken", &[("why", &e.to_string())])),
    }
}

/// The entries a hook call may use: none for a missing or ignored table.
pub fn entries(state: &Path) -> Vec<Entry> {
    match read(state) {
        Read::Table(t) => t.entries,
        _ => Vec::new(),
    }
}

/// Writes the table atomically. The caller holds the table's lock.
pub fn write(state: &Path, table: &Table) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(table).map_err(std::io::Error::other)?;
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
    /// A match on an event that has no tool or command.
    MatchNeedsToolEvent(String),
}

/// What a new entry is, before it has an id.
#[derive(Debug, Clone)]
pub struct New {
    pub event: String,
    pub tool: String,
    pub command: String,
    pub action: Action,
    pub scope: Scope,
    pub end: End,
    pub intent: String,
    pub by: String,
    pub at: String,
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
    if !EVENTS.contains(&new.event.as_str()) {
        return Err(AddError::UnknownEvent(new.event));
    }
    if table.entries.len() >= MAX_ENTRIES {
        return Err(AddError::TableFull(MAX_ENTRIES));
    }
    match &new.action {
        Action::Reminder { text } | Action::Notice { text } => {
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
        }
        Action::Engine { name } => {
            if !ENGINE_ACTIONS.contains(&name.as_str()) {
                return Err(AddError::UnknownEngineAction(name.clone()));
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
    if (!new.tool.is_empty() || !new.command.is_empty()) && !is_tool_event(&new.event) {
        return Err(AddError::MatchNeedsToolEvent(new.event));
    }
    if !new.tool.is_empty() && !tool_name_ok(&new.tool) {
        return Err(AddError::BadMatch(new.tool));
    }
    if !new.command.is_empty() && pattern_words(&new.command).is_empty() {
        return Err(AddError::BadMatch(new.command));
    }
    let id = format!("H-{}", table.next);
    table.next += 1;
    table.entries.push(Entry {
        id: id.clone(),
        event: new.event,
        tool: new.tool,
        command: new.command,
        action: new.action,
        scope: new.scope,
        end: new.end,
        intent: new.intent,
        by: new.by,
        at: new.at,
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

/// What a hook call knows about itself. Everything is plain data the dispatcher already has.
#[derive(Debug, Default, Clone)]
pub struct Call<'a> {
    pub event: &'a str,
    pub tool: &'a str,
    /// The command line of a Bash-like call; empty for other tools.
    pub command: &'a str,
    pub session: &'a str,
    /// The role of the agent that makes the call, when the dispatcher resolved one.
    pub role: &'a str,
    /// The intent the session is tied to, as `space/intent`.
    pub intent: &'a str,
}

/// The words of a pattern: whitespace apart. A word is text with `*` standing for any run of characters.
pub fn pattern_words(pattern: &str) -> Vec<&str> {
    pattern.split_whitespace().collect()
}

/// Whether one word of a command fits one word of a pattern.
fn word_fits(pattern: &str, word: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == word;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !word.starts_with(first) || word.len() < first.len() + last.len() {
        return false;
    }
    if !word.ends_with(last) {
        return false;
    }
    let mut at = first.len();
    let end = word.len() - last.len();
    for mid in &parts[1..parts.len() - 1] {
        match word[at..end].find(mid) {
            Some(i) => at += i + mid.len(),
            None => return false,
        }
    }
    true
}

/// Whether the words of one command fit a pattern. The pattern's words are matched from the program word
/// on; a last pattern word of `*` alone fits any rest, none included.
pub fn words_fit(pattern: &str, words: &[String]) -> bool {
    let pw = pattern_words(pattern);
    if pw.is_empty() {
        return false;
    }
    let words = command_words(words);
    let open_end = pw.last() == Some(&"*");
    let fixed = if open_end { pw.len() - 1 } else { pw.len() };
    if words.len() < fixed || (!open_end && words.len() != fixed) {
        return false;
    }
    pw[..fixed].iter().zip(&words).all(|(p, w)| word_fits(p, w))
}

/// The words of a simple command from its program word on, with the options of `git` that come before
/// its subcommand left out (`git -C dir push` reads as `git push`).
pub fn command_words(words: &[String]) -> Vec<String> {
    let start = shellparse::program_index(words).unwrap_or(0);
    let rest = &words[start.min(words.len())..];
    let program = rest
        .first()
        .map(|w| w.rsplit('/').next().unwrap_or(w).to_string())
        .unwrap_or_default();
    let mut out = vec![program.clone()];
    let mut i = 1;
    if program == "git" {
        while i < rest.len() {
            let w = rest[i].as_str();
            match w {
                "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => i += 2,
                _ if w.starts_with("--git-dir=")
                    || w.starts_with("--work-tree=")
                    || w.starts_with("--namespace=")
                    || w == "--no-pager"
                    || w == "--no-replace-objects"
                    || w == "--bare"
                    || w == "--paginate"
                    || w == "-P"
                    || w == "-p" =>
                {
                    i += 1
                }
                _ => break,
            }
        }
    }
    out.extend(rest.iter().skip(i).cloned());
    out
}

/// Whether any command of the line fits the pattern.
pub fn line_fits(pattern: &str, line: &str) -> bool {
    shellparse::commands(line)
        .iter()
        .any(|p| words_fit(pattern, &p.words))
}

fn tool_fits(tools: &str, tool: &str) -> bool {
    tools.is_empty() || tools.split('|').any(|t| word_fits(t, tool))
}

/// Whether an entry's scope takes in the call.
pub fn scope_fits(scope: &Scope, call: &Call) -> bool {
    match scope {
        Scope::Everyone => true,
        Scope::Session { id } => !call.session.is_empty() && id == call.session,
        Scope::Role { role } => !call.role.is_empty() && role == call.role,
    }
}

/// Whether an entry applies to the call: the event, the tool, the command, the scope, the end.
/// `gate_approved` says whether a named gate is approved; it is asked only for an entry that ends at one.
pub fn applies(e: &Entry, call: &Call, gate_approved: &dyn Fn(&str) -> bool) -> bool {
    if e.event != call.event || !scope_fits(&e.scope, call) {
        return false;
    }
    if !tool_fits(&e.tool, call.tool) {
        return false;
    }
    if !e.command.is_empty() && (call.command.is_empty() || !line_fits(&e.command, call.command)) {
        return false;
    }
    // An entry made for one intent speaks only in a session tied to it.
    if !e.intent.is_empty() && !call.intent.is_empty() && e.intent != call.intent {
        return false;
    }
    match &e.end {
        End::Gate { name } => !gate_approved(name),
        _ => true,
    }
}

/// The entries of the table that fire for a call, in table order.
pub fn select<'a>(
    table: &'a [Entry],
    call: &Call,
    gate_approved: &dyn Fn(&str) -> bool,
) -> Vec<&'a Entry> {
    table
        .iter()
        .filter(|e| applies(e, call, gate_approved))
        .collect()
}

/// The ids of the fired entries that end when they have fired.
pub fn spent(fired: &[&Entry]) -> Vec<String> {
    fired
        .iter()
        .filter(|e| e.end == End::Once)
        .map(|e| e.id.clone())
        .collect()
}

/// Whether a stop of a session may be turned back with a reminder: once in a turn.
/// A stop that the host says is already a continuation after a hook is never turned back; a stop of the
/// same session within `STOP_GAP_SECS` of the last one turned back is let through too.
pub fn stop_may_turn_back(
    stop_hook_active: bool,
    last_turned_back_secs: Option<u64>,
    now_secs: u64,
) -> bool {
    if stop_hook_active {
        return false;
    }
    match last_turned_back_secs {
        Some(at) => now_secs.saturating_sub(at) >= STOP_GAP_SECS,
        None => true,
    }
}

/// A session id as a file name: letters, digits, `-` and `_` only, or `None`.
pub fn safe_name(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(s)
}

/// The mark of a stop turned back: the second of the day it happened, kept in `stop-fired/<session>`.
pub fn read_stop_mark(state: &Path, session: &str) -> Option<u64> {
    let name = safe_name(session)?;
    std::fs::read_to_string(state.join("stop-fired").join(name))
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub fn write_stop_mark(state: &Path, session: &str, now_secs: u64) -> std::io::Result<()> {
    let Some(name) = safe_name(session) else {
        return Ok(());
    };
    util::atomic_write(
        &state.join("stop-fired").join(name),
        now_secs.to_string().as_bytes(),
    )
}

/// Marks that the harness called an event, once. One `stat` when it is marked already.
pub fn mark_reached(state: &Path, event: &str) {
    let Some(name) = safe_name(event) else {
        return;
    };
    let dir = state.join("hooks.reached");
    let file = dir.join(name);
    if file.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(file);
}

/// The events that the harness has never called, among the engine's own.
pub fn unreached(state: &Path, events: &[&'static str]) -> Vec<&'static str> {
    events
        .iter()
        .copied()
        .filter(|e| !state.join("hooks.reached").join(e).exists())
        .collect()
}

/// The ids of the gates of a set, for callers that hold the approved names as a set.
pub fn approved_in(set: &BTreeSet<String>) -> impl Fn(&str) -> bool + '_ {
    move |g| set.contains(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn new(event: &str, action: Action) -> New {
        New {
            event: event.into(),
            tool: String::new(),
            command: String::new(),
            action,
            scope: Scope::Everyone,
            end: End::Always,
            intent: String::new(),
            by: "s1".into(),
            at: "2026-12-22T04:00:00Z".into(),
        }
    }

    fn rem(text: &str) -> Action {
        Action::Reminder { text: text.into() }
    }

    fn call<'a>(event: &'a str) -> Call<'a> {
        Call {
            event,
            ..Call::default()
        }
    }

    fn never(_: &str) -> bool {
        false
    }

    #[test]
    fn a_pattern_fits_the_words_of_one_command() {
        assert!(words_fit("git push*", &words("git push")));
        assert!(words_fit("git push *", &words("git push origin main")));
        assert!(words_fit("git push*", &words("git push")));
        assert!(!words_fit("git push", &words("git push origin")));
        assert!(!words_fit("git push *", &words("git status")));
        assert!(words_fit("cargo *", &words("cargo")));
        assert!(words_fit("c*go build", &words("cargo build")));
        assert!(!words_fit("", &words("git")));
    }

    #[test]
    fn the_options_before_a_git_subcommand_do_not_hide_it() {
        assert!(words_fit("git push *", &words("git -C /tmp/x push origin")));
        assert!(words_fit("git push*", &words("git --no-pager -c a=b push")));
        assert!(words_fit("git push*", &words("/usr/bin/git push")));
        assert!(!words_fit("git push*", &words("git -C /tmp/push status")));
    }

    #[test]
    fn a_wrapper_or_an_assignment_before_the_program_does_not_hide_it() {
        assert!(line_fits("git push *", "FOO=1 git push origin"));
        assert!(line_fits("git push *", "cd /tmp/x && git push origin main"));
        assert!(line_fits("git push *", "echo hi; (git push origin)"));
        assert!(!line_fits("git push *", "echo git push origin"));
    }

    #[test]
    fn a_missing_table_is_the_empty_one_and_costs_no_write() {
        let dir = tempdir("missing");
        assert_eq!(read(&dir), Read::Missing);
        assert!(entries(&dir).is_empty());
        assert!(!dir.join("hooks.reached").exists());
    }

    #[test]
    fn a_table_of_another_version_or_a_broken_file_is_ignored_with_a_reason() {
        let dir = tempdir("ignored");
        std::fs::write(path(&dir), r#"{"version":9,"next":1,"entries":[]}"#).unwrap();
        assert!(matches!(read(&dir), Read::Ignored(_)));
        std::fs::write(path(&dir), "not json").unwrap();
        assert!(matches!(read(&dir), Read::Ignored(_)));
        assert!(entries(&dir).is_empty());
    }

    #[test]
    fn the_table_is_read_from_the_state_folder_only() {
        // The module is given one folder and opens one file in it; a table beside a code repository, in
        // the project folder or in the harness folder is never looked at.
        let state = tempdir("state");
        let project = tempdir("project");
        let mut t = Table::default();
        add(&mut t, new("stop", rem("remember"))).unwrap();
        write(&project, &t).unwrap();
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        write(&project.join(".claude"), &t).unwrap();
        assert_eq!(read(&state), Read::Missing);
        assert_eq!(entries(&state).len(), 0);
    }

    #[test]
    fn the_table_survives_a_write_and_a_read() {
        let dir = tempdir("roundtrip");
        let mut t = Table::default();
        let id = add(&mut t, new("stop", rem("check the list"))).unwrap();
        assert_eq!(id, "H-1");
        let mut n = new(
            "pre-tool",
            Action::Notice {
                text: "mind".into(),
            },
        );
        n.tool = "Bash".into();
        n.command = "git push *".into();
        n.scope = Scope::Session { id: "s1".into() };
        n.end = End::Gate {
            name: "design".into(),
        };
        assert_eq!(add(&mut t, n).unwrap(), "H-2");
        write(&dir, &t).unwrap();
        assert_eq!(read(&dir), Read::Table(t));
    }

    #[test]
    fn ids_are_not_reused_after_a_removal() {
        let mut t = Table::default();
        add(&mut t, new("stop", rem("a"))).unwrap();
        add(&mut t, new("stop", rem("b"))).unwrap();
        assert!(remove(&mut t, "H-2"));
        assert!(!remove(&mut t, "H-2"));
        assert_eq!(add(&mut t, new("stop", rem("c"))).unwrap(), "H-3");
    }

    #[test]
    fn an_entry_that_says_nothing_or_cannot_speak_is_not_added() {
        let mut t = Table::default();
        assert_eq!(
            add(&mut t, new("nope", rem("x"))),
            Err(AddError::UnknownEvent("nope".into()))
        );
        assert_eq!(
            add(&mut t, new("idle", rem("x"))),
            Err(AddError::MuteEvent("idle".into()))
        );
        assert_eq!(
            add(&mut t, new("stop", rem("  "))),
            Err(AddError::EmptyText)
        );
        assert_eq!(
            add(&mut t, new("stop", Action::Notice { text: "x".into() })),
            Err(AddError::NoticeNeedsPreTool)
        );
        assert_eq!(
            add(
                &mut t,
                new(
                    "stop",
                    Action::Engine {
                        name: "nuke".into()
                    }
                )
            ),
            Err(AddError::UnknownEngineAction("nuke".into()))
        );
        assert_eq!(
            add(&mut t, new("stop", Action::Command { argv: " ".into() })),
            Err(AddError::EmptyCommand)
        );
        let mut m = new("stop", rem("x"));
        m.command = "git *".into();
        assert_eq!(
            add(&mut t, m),
            Err(AddError::MatchNeedsToolEvent("stop".into()))
        );
        let long = "x".repeat(MAX_TEXT + 1);
        assert_eq!(
            add(&mut t, new("stop", rem(&long))),
            Err(AddError::TextTooLong(MAX_TEXT + 1))
        );
        assert!(t.entries.is_empty());
        assert_eq!(t.next, 1);
    }

    #[test]
    fn the_table_has_a_size_and_says_so_when_it_is_full() {
        let mut t = Table::default();
        for _ in 0..MAX_ENTRIES {
            add(&mut t, new("stop", rem("x"))).unwrap();
        }
        assert_eq!(
            add(&mut t, new("stop", rem("x"))),
            Err(AddError::TableFull(MAX_ENTRIES))
        );
    }

    #[test]
    fn only_the_entries_of_the_event_fire() {
        let mut t = Table::default();
        add(&mut t, new("stop", rem("a"))).unwrap();
        add(&mut t, new("start", rem("b"))).unwrap();
        let hit = select(&t.entries, &call("stop"), &never);
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].id, "H-1");
        assert!(select(&t.entries, &call("prompt"), &never).is_empty());
    }

    #[test]
    fn a_tool_and_a_command_narrow_an_entry() {
        let mut t = Table::default();
        let mut e = new("pre-tool", Action::Notice { text: "n".into() });
        e.tool = "Bash".into();
        e.command = "git push *".into();
        add(&mut t, e).unwrap();
        let mut c = call("pre-tool");
        c.tool = "Bash";
        c.command = "git push origin main";
        assert_eq!(select(&t.entries, &c, &never).len(), 1);
        c.command = "git status";
        assert!(select(&t.entries, &c, &never).is_empty());
        c.command = "";
        assert!(select(&t.entries, &c, &never).is_empty());
        c.tool = "Write";
        c.command = "git push origin main";
        assert!(select(&t.entries, &c, &never).is_empty());
    }

    #[test]
    fn a_session_scope_and_a_role_scope_take_in_only_their_own() {
        let mut t = Table::default();
        let mut a = new("stop", rem("a"));
        a.scope = Scope::Session { id: "s1".into() };
        let mut b = new("stop", rem("b"));
        b.scope = Scope::Role {
            role: "verifier".into(),
        };
        add(&mut t, a).unwrap();
        add(&mut t, b).unwrap();
        let mut c = call("stop");
        assert!(select(&t.entries, &c, &never).is_empty());
        c.session = "s1";
        assert_eq!(select(&t.entries, &c, &never).len(), 1);
        c.session = "s2";
        c.role = "verifier";
        assert_eq!(select(&t.entries, &c, &never)[0].id, "H-2");
    }

    #[test]
    fn an_entry_made_for_one_intent_speaks_only_in_that_intent() {
        let mut t = Table::default();
        let mut e = new("stop", rem("a"));
        e.intent = "default/first".into();
        add(&mut t, e).unwrap();
        let mut c = call("stop");
        c.intent = "default/second";
        assert!(select(&t.entries, &c, &never).is_empty());
        c.intent = "default/first";
        assert_eq!(select(&t.entries, &c, &never).len(), 1);
        // A session tied to no intent hears every entry of the project.
        c.intent = "";
        assert_eq!(select(&t.entries, &c, &never).len(), 1);
    }

    #[test]
    fn an_entry_until_a_gate_stops_when_the_gate_is_approved() {
        let mut t = Table::default();
        let mut e = new("stop", rem("a"));
        e.end = End::Gate {
            name: "design".into(),
        };
        add(&mut t, e).unwrap();
        let asked = std::cell::Cell::new(0);
        let open = |_: &str| {
            asked.set(asked.get() + 1);
            false
        };
        assert_eq!(select(&t.entries, &call("stop"), &open).len(), 1);
        assert_eq!(asked.get(), 1);
        let done = |g: &str| g == "design";
        assert!(select(&t.entries, &call("stop"), &done).is_empty());
        // An entry with no gate never asks.
        let mut u = Table::default();
        add(&mut u, new("stop", rem("a"))).unwrap();
        let asked = std::cell::Cell::new(0);
        let open = |_: &str| {
            asked.set(asked.get() + 1);
            false
        };
        select(&u.entries, &call("stop"), &open);
        assert_eq!(asked.get(), 0);
    }

    #[test]
    fn an_entry_that_ends_once_is_listed_as_spent_when_it_fires() {
        let mut t = Table::default();
        let mut e = new("stop", rem("a"));
        e.end = End::Once;
        add(&mut t, e).unwrap();
        add(&mut t, new("stop", rem("b"))).unwrap();
        let fired = select(&t.entries, &call("stop"), &never);
        assert_eq!(spent(&fired), vec!["H-1".to_string()]);
    }

    #[test]
    fn a_stop_is_turned_back_once_in_a_turn() {
        assert!(stop_may_turn_back(false, None, 100));
        assert!(!stop_may_turn_back(true, None, 100));
        assert!(!stop_may_turn_back(false, Some(98), 100));
        assert!(stop_may_turn_back(false, Some(90), 100));
        assert!(!stop_may_turn_back(true, Some(1), 100));
    }

    #[test]
    fn the_stop_mark_is_kept_per_session_and_only_for_a_safe_name() {
        let dir = tempdir("stopmark");
        assert_eq!(read_stop_mark(&dir, "s1"), None);
        write_stop_mark(&dir, "s1", 77).unwrap();
        assert_eq!(read_stop_mark(&dir, "s1"), Some(77));
        assert_eq!(read_stop_mark(&dir, "s2"), None);
        write_stop_mark(&dir, "../x", 1).unwrap();
        assert_eq!(read_stop_mark(&dir, "../x"), None);
        assert!(!dir.join("x").exists());
    }

    #[test]
    fn an_event_is_marked_reached_once_and_listed_until_then() {
        let dir = tempdir("reached");
        assert_eq!(unreached(&dir, &["stop", "start"]), vec!["stop", "start"]);
        mark_reached(&dir, "stop");
        mark_reached(&dir, "stop");
        mark_reached(&dir, "../bad");
        assert_eq!(unreached(&dir, &["stop", "start"]), vec!["start"]);
    }

    fn tempdir(name: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("bf-around-{}-{}-{n}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
