//! The hook table: the entries Claude registers, and which of them an event calls for.
//!
//! The entries are sealed lines of the workspace log (`events::hooklog`). What a hook reads is a quick copy of
//! them, one small file in the project's state folder. An older engine kept the table in that folder alone, in
//! `FILE`: it is read until its entries have their lines. This module takes the state folder as a parameter and
//! looks nowhere else, so a cloned project cannot bring a hook that runs a command.
//!
//! The reading path is the fast path of every hook call: a missing file is no table, and nothing here
//! locks, writes or replays a log to find that out.

pub use crate::base::names::safe_name;
use crate::shell::path_patterns;
use crate::shell::words::word_fits;
pub use crate::shell::words::{command_words, pattern_words, words_fit};
pub use crate::state::hooks::{
    add, as_json, copy_path, entries, entry_json, entry_of, is_there, is_tool_event, parsed, path,
    read, read_copy, remove, write, write_copy, Action, AddError, End, Entry, Line, New, QuickCopy,
    Read, Scope, Table, COPY, ENGINE_ACTIONS, EVENTS, FILE, MAX_COMMAND, MAX_ENTRIES, MAX_TEXT,
    MUTE_EVENTS, OLDEST_VERSION, PULSE, VERSION, WATCH,
};
pub use crate::state::reached::{mark_reached, never_called};
use crate::util;
use std::path::Path;

/// A stop of one session within this many seconds of one that was turned back is let through.
pub const STOP_GAP_SECS: u64 = 5;

/// What this engine reads and does not act on yet: the command that adds entries turns it away as unknown, so
/// that nobody registers an entry that does nothing. Each `OFFERED` stands in the file of its part.
pub fn not_offered(new: &New) -> Option<AddError> {
    if new.event == WATCH && !crate::around::watch::OFFERED {
        return Some(AddError::UnknownEvent(new.event.clone()));
    }
    match &new.action {
        Action::Engine { name } if name == PULSE && !crate::around::pulse::OFFERED => {
            Some(AddError::UnknownEngineAction(name.clone()))
        }
        _ => None,
    }
}

/// The events the command names, in the order of the document.
pub fn offered_events() -> Vec<&'static str> {
    let watch = crate::around::watch::OFFERED.then_some(WATCH);
    EVENTS.iter().copied().chain(watch).collect()
}

/// The engine actions the command names.
pub fn offered_actions() -> Vec<&'static str> {
    let offered = |a: &&str| *a != PULSE || crate::around::pulse::OFFERED;
    ENGINE_ACTIONS.iter().copied().filter(offered).collect()
}

/// What a hook call knows about itself. Everything is plain data the dispatcher already has.
#[derive(Debug, Default, Clone)]
pub struct Call<'a> {
    pub event: &'a str,
    pub tool: &'a str,
    /// The command line of a Bash-like call; empty for other tools.
    pub command: &'a str,
    /// The file the call writes, relative to each folder it may be named from (`paths::written`); empty for a
    /// call that writes none, a shell command included.
    pub paths: &'a [String],
    pub session: &'a str,
    /// The id of the agent that makes the call; empty for a session.
    pub agent: &'a str,
    /// The role of the agent that makes the call, when the dispatcher resolved one.
    pub role: &'a str,
    /// The intent the session is tied to, as `space/intent`.
    pub intent: &'a str,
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

/// Whether an entry is about the call: the event, the tool, the command, the path, the scope, the intent. Whether
/// it has ended is not asked here. `line` is the command line the entry is held against.
fn matches(e: &Entry, call: &Call, line: &Line) -> bool {
    if e.event != call.event || !scope_fits(&e.scope, call) {
        return false;
    }
    if !tool_fits(&e.tool, call.tool) {
        return false;
    }
    if !e.command.is_empty() && !line.fits(&e.command) {
        return false;
    }
    if !e.path.is_empty() && !call.paths.iter().any(|p| path_patterns::fits(&e.path, p)) {
        return false;
    }
    // An entry made for one intent speaks only in a session tied to it.
    e.intent.is_empty() || call.intent.is_empty() || e.intent == call.intent
}

/// Whether an entry applies to the call: it is about the call and has not ended. `gate_approved` says whether a
/// named gate is approved; it is asked only for an entry that ends at one.
fn applies(
    e: &Entry,
    call: &Call,
    line: &Line,
    gate_approved: &dyn Fn(&Entry, &str) -> bool,
) -> bool {
    matches(e, call, line)
        && match &e.end {
            End::Gate { name } => !gate_approved(e, name),
            _ => true,
        }
}

/// The first refusing entry that stops a call, in table order. One with a field this engine does not know refuses
/// nothing.
///
/// `gate_approved` gets the entry whose gate it is, because the gate is one of the entry's intent and not of the
/// caller's. `None` is a gate that could not be looked up, and lets the call through. `free` says whether the
/// caller is free of this one entry, for example because it set it: the entries after it are still asked. Both are
/// asked only for an entry that matches. An entry that ends `once` is taken out by whoever acts on the answer.
///
/// `lines` are the command lines the call runs, one of which has to fit; one empty line for a call that runs none.
pub fn refusing<'a>(
    table: &'a [Entry],
    call: &Call,
    lines: &[Line],
    gate_approved: &mut dyn FnMut(&Entry, &str) -> Option<bool>,
    free: &mut dyn FnMut(&Entry) -> bool,
) -> Option<&'a Entry> {
    table
        .iter()
        .filter(|e| e.may_stop() && lines.iter().any(|l| matches(e, call, l)))
        .find(|e| {
            let stands = match &e.end {
                End::Gate { name } => gate_approved(e, name) == Some(false),
                _ => true,
            };
            stands && !free(e)
        })
}

/// The entries of the table that fire for a call, in table order. A refusing entry never fires: it answers
/// before the call (`hook::refuse`).
pub fn select<'a>(
    table: &'a [Entry],
    call: &Call,
    gate_approved: &dyn Fn(&Entry, &str) -> bool,
) -> Vec<&'a Entry> {
    let line = Line::new(call.command);
    table
        .iter()
        .filter(|e| !e.is_refusal() && applies(e, call, &line, gate_approved))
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

/// Whether the text can be the type of an agent. One that came with a plugin holds a colon.
pub fn is_role(s: &str) -> bool {
    s.split(':').all(|part| safe_name(part).is_some())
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

/// Whether a command line runs a command that fits the pattern.
pub fn runs(command: &str, pattern: &str) -> bool {
    Line::new(command).fits(pattern)
}

/// Keeps that the command of an entry ran past its time, for `bf hooks list`.
pub fn mark_stopped(state: &Path, id: &str) {
    if let Some(name) = safe_name(id) {
        let _ = util::atomic_write(&state.join("hooks.stopped").join(name), b"");
    }
}

/// The command ran to its end this time.
pub fn clear_stopped(state: &Path, id: &str) {
    if let Some(name) = safe_name(id) {
        let _ = std::fs::remove_file(state.join("hooks.stopped").join(name));
    }
}

pub fn was_stopped(state: &Path, id: &str) -> bool {
    safe_name(id).is_some_and(|n| state.join("hooks.stopped").join(n).exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::PathBuf;

    /// Whether any command of the line fits the pattern.
    fn line_fits(pattern: &str, line: &str) -> bool {
        Line::new(line).fits(pattern)
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    fn new(event: &str, action: Action) -> New {
        New {
            event: event.into(),
            tool: String::new(),
            command: String::new(),
            path: String::new(),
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

    fn never(_: &Entry, _: &str) -> bool {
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
        let open = |_: &Entry, _: &str| {
            asked.set(asked.get() + 1);
            false
        };
        assert_eq!(select(&t.entries, &call("stop"), &open).len(), 1);
        assert_eq!(asked.get(), 1);
        let done = |_: &Entry, g: &str| g == "design";
        assert!(select(&t.entries, &call("stop"), &done).is_empty());
        // An entry with no gate never asks.
        let mut u = Table::default();
        add(&mut u, new("stop", rem("a"))).unwrap();
        let asked = std::cell::Cell::new(0);
        let open = |_: &Entry, _: &str| {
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
        assert_eq!(
            never_called(&dir, &["stop", "start"]),
            vec!["stop", "start"]
        );
        mark_reached(&dir, "stop");
        mark_reached(&dir, "stop");
        mark_reached(&dir, "../bad");
        assert_eq!(never_called(&dir, &["stop", "start"]), vec!["start"]);
    }

    fn tempdir(name: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("bf-around-{}-{}-{n}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn refuse(tool: &str, command: &str, path: &str) -> New {
        let mut n = new("pre-tool", Action::Refuse { text: "off".into() });
        (n.tool, n.command, n.path) = (tool.into(), command.into(), path.into());
        n
    }

    #[test]
    fn a_table_of_version_1_reads_and_the_next_write_gives_it_todays_version() {
        let dir = tempdir("v1");
        let old = r#"{"version":1,"next":5,"entries":[{"id":"H-4","event":"stop",
            "action":{"kind":"reminder","text":"x"},"scope":{"kind":"everyone"},
            "end":{"kind":"always"},"by":"s","at":"2026-01-01T00:00:00Z"}]}"#;
        std::fs::write(path(&dir), old).unwrap();
        let Read::Table(mut t) = read(&dir) else {
            panic!("a table of version 1 reads")
        };
        assert_eq!((t.version, t.entries[0].id.as_str()), (VERSION, "H-4"));
        assert_eq!(select(&t.entries, &call("stop"), &never).len(), 1);
        assert_eq!(add(&mut t, refuse("Bash", "", "")).unwrap(), "H-5");
        write(&dir, &t).unwrap();
        assert_eq!(read(&dir), Read::Table(t));
    }

    #[test]
    fn a_refusing_entry_needs_a_text_a_match_and_the_event_before_a_tool() {
        let mut t = Table::default();
        assert_eq!(
            add(&mut t, refuse("", "", "")),
            Err(AddError::RefuseNeedsMatch)
        );
        let mut n = refuse("Bash", "", "");
        n.action = Action::Refuse { text: " ".into() };
        assert_eq!(add(&mut t, n), Err(AddError::EmptyText));
        let mut n = refuse("Bash", "", "");
        n.event = "post-tool".into();
        assert_eq!(add(&mut t, n), Err(AddError::RefuseNeedsPreTool));
        assert_eq!(
            add(&mut t, refuse("", "", "../up")),
            Err(AddError::BadMatch("../up".into()))
        );
        for n in [
            refuse("Bash", "", ""),
            refuse("", "git push *", ""),
            refuse("", "", "crates/bf"),
        ] {
            add(&mut t, n).unwrap();
        }
    }

    #[test]
    fn a_command_pattern_that_begins_with_a_wildcard_is_no_entry() {
        let mut t = Table::default();
        for p in ["*frozen*", "*", " * push", "*/git push"] {
            let no = Err(AddError::OpenMatch(p.into()));
            assert_eq!(add(&mut t, refuse("Bash", p, "")), no, "{p}");
        }
        assert!(t.entries.is_empty());
        for p in ["touch frozen*", "touch *frozen*", "c*go build"] {
            add(&mut t, refuse("", p, "")).unwrap();
        }
    }

    #[test]
    fn a_command_pattern_that_no_command_fits_is_no_entry_and_the_form_that_works_is_named() {
        for (p, forms) in [
            ("/usr/bin/git push*", &["git push*"][..]),
            ("./build.sh *", &["build.sh *"]),
            ("cd src && git push*", &["cd src", "git push*"]),
            ("make x; make x", &["make x"]),
            ("git -C src push*", &["git push*"]),
            ("FOO=1 make*", &["make*"]),
            ("echo x > frozen*", &["echo x"]),
            ("git commit -m 'a; b'*", &["git commit -m a**b*"]),
            ("scripts/*", &[]),
        ] {
            let mut t = Table::default();
            let forms: Vec<String> = forms.iter().map(|f| f.to_string()).collect();
            let no = Err(AddError::DeadMatch(p.into(), forms.clone()));
            assert_eq!(add(&mut t, refuse("", p, "")), no, "{p}");
            // No command does fit it, and each form that is named is taken and fits the line.
            assert!(!line_fits(p, p), "{p}");
            for f in forms {
                assert!(line_fits(&f, p), "{f}");
                add(&mut t, refuse("", &f, "")).unwrap();
            }
        }
        for p in [
            "git push *",
            "git push*",
            "git --version",
            "git *",
            "make",
            "npm run *:prod",
            "rm -rf src/*",
            "bf verify run *",
            "cargo test -- --ignored*",
            "echo $HOME*",
            "ls [ab]*",
            "MAKE*",
        ] {
            assert!(add(&mut Table::default(), refuse("", p, "")).is_ok(), "{p}");
        }
    }

    /// The entry that stops a call of somebody who is free of none.
    fn stopped<'a>(table: &'a [Entry], c: &Call) -> Option<&'a Entry> {
        refusing(
            table,
            c,
            &[Line::new(c.command)],
            &mut |_, _| Some(false),
            &mut |_| false,
        )
    }

    #[test]
    fn a_caller_free_of_one_entry_is_stopped_by_the_next() {
        let mut t = Table::default();
        add(&mut t, refuse("Bash", "", "")).unwrap();
        add(&mut t, refuse("Bash", "git push *", "")).unwrap();
        let mut c = call("pre-tool");
        c.tool = "Bash";
        c.command = "git push origin";
        let gate = &mut |_: &Entry, _: &str| Some(false);
        let hit = refusing(&t.entries, &c, &[Line::new(c.command)], gate, &mut |e| {
            e.id == "H-1"
        });
        assert_eq!(hit.unwrap().id, "H-2");
        assert!(refusing(&t.entries, &c, &[Line::new(c.command)], gate, &mut |_| true).is_none());
    }

    #[test]
    fn a_refusing_entry_stands_only_while_its_gate_is_known_to_be_open() {
        let mut t = Table::default();
        let mut n = refuse("Bash", "", "");
        n.end = End::Gate {
            name: "design".into(),
        };
        n.intent = "default/first".into();
        add(&mut t, n).unwrap();
        let mut c = call("pre-tool");
        c.tool = "Bash";
        for (approved, stops) in [(Some(false), true), (Some(true), false), (None, false)] {
            let hit = refusing(
                &t.entries,
                &c,
                &[Line::new(c.command)],
                &mut |e, gate| {
                    assert_eq!((e.intent.as_str(), gate), ("default/first", "design"));
                    approved
                },
                &mut |_| false,
            );
            assert_eq!(hit.is_some(), stops, "{approved:?}");
        }
    }

    #[test]
    fn no_option_of_git_hides_its_subcommand() {
        for line in [
            "git --no-optional-locks push o",
            "git --exec-path=/x push o",
            "git --literal-pathspecs push o",
            "git --no-advice push o",
            "git --config-env=a=b push o",
        ] {
            assert!(line_fits("git push *", line), "{line}");
        }
        assert!(line_fits("git --version", "git --version"));
    }

    #[test]
    fn a_refusing_entry_answers_for_what_it_matches_and_never_fires_as_a_notice() {
        let mut t = Table::default();
        add(&mut t, refuse("", "", "crates/bf")).unwrap();
        add(&mut t, refuse("", "git push *", "")).unwrap();
        let mut c = call("pre-tool");
        c.tool = "Write";
        let inside = ["crates/bf/src/a.rs".to_string()];
        c.paths = &inside;
        assert_eq!(stopped(&t.entries, &c).unwrap().id, "H-1");
        assert!(select(&t.entries, &c, &never).is_empty());
        let outside = ["docs/a.md".to_string()];
        c.paths = &outside;
        assert!(stopped(&t.entries, &c).is_none());
        // A shell command names no file, so a path never matches it.
        c.paths = &[];
        c.tool = "Bash";
        c.command = "git push origin";
        assert_eq!(stopped(&t.entries, &c).unwrap().id, "H-2");
    }

    #[test]
    fn an_entry_with_an_unknown_field_refuses_nothing_and_keeps_the_field() {
        let dir = tempdir("unknown");
        let mut t = Table::default();
        add(&mut t, refuse("Bash", "", "")).unwrap();
        t.entries[0]
            .unknown
            .insert("only_on".into(), serde_json::json!("Monday"));
        write(&dir, &t).unwrap();
        assert_eq!(read(&dir), Read::Table(t));
        let mut c = call("pre-tool");
        c.tool = "Bash";
        assert!(stopped(&entries(&dir), &c).is_none());
        // The same inside each part that is an object of its own.
        for part in ["action", "scope", "end"] {
            let mut t = Table::default();
            add(&mut t, refuse("Bash", "", "")).unwrap();
            assert!(stopped(&t.entries, &c).is_some());
            let mut v = as_json(&t).unwrap();
            v["entries"][0][part]["only_on"] = serde_json::json!("Monday");
            std::fs::write(path(&dir), v.to_string()).unwrap();
            let Read::Table(t) = read(&dir) else {
                panic!("{part}: the table still reads")
            };
            assert!(stopped(&t.entries, &c).is_none(), "{part}");
            write(&dir, &t).unwrap();
            let kept: Value =
                serde_json::from_str(&std::fs::read_to_string(path(&dir)).unwrap()).unwrap();
            assert_eq!(kept, v, "{part}");
        }
    }

    #[test]
    fn the_watch_takes_reminders_and_commands_and_the_pulse_belongs_to_the_stop() {
        let mut t = Table::default();
        let engine = |name: &str| Action::Engine { name: name.into() };
        add(&mut t, new(WATCH, rem("look at the disk"))).unwrap();
        add(&mut t, new(WATCH, Action::Command { argv: "df".into() })).unwrap();
        assert_eq!(
            add(&mut t, new(WATCH, engine("ledger"))),
            Err(AddError::WatchAction)
        );
        assert_eq!(
            add(&mut t, new(WATCH, Action::Notice { text: "x".into() })),
            Err(AddError::NoticeNeedsPreTool)
        );
        add(&mut t, new("stop", engine(PULSE))).unwrap();
        assert_eq!(
            add(&mut t, new("start", engine(PULSE))),
            Err(AddError::PulseNeedsStop("start".into()))
        );
    }

    #[test]
    fn a_star_at_the_end_of_a_pattern_takes_the_rest_of_the_line() {
        assert!(line_fits("git push*", "git push origin main"));
        assert!(line_fits("git push*", "git -C dir push"));
        assert!(!line_fits("git push*", "git pull origin"));
    }
}
