//! The cleanup list of an intent: what an agent put on the disk that must be taken off or marked as staying
//! before the intent is finished. This module is pure: it folds the events of the list into entries, makes
//! the next key, and turns an entry and what is found on the disk into one line. Whether an entry blocks the
//! finish is the deciding function's word; nothing here decides it.

use crate::standing::sizes::{human, Size};
use crate::strings::t;
use serde_json::{json, Value};

pub const ADDED: &str = "cleanup.added";
pub const REMOVED: &str = "cleanup.removed";
pub const STAYS: &str = "cleanup.stays";

/// The kinds of thing an entry may name. A path, a session name or a process id is the target.
/// The payload names the kind of thing `thing`, because `kind` is the name of the event itself in the log.
pub const KINDS: &[&str] = &[
    "worktree", "build", "copy", "clone", "session", "process", "other",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Put on the disk and not taken off.
    Left,
    /// Marked done: taken off, as far as the log knows.
    Done,
    /// Marked as staying, with a reason.
    Stays,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub kind: String,
    pub target: String,
    pub who: String,
    pub why: String,
    pub state: State,
    /// The reason it stays, once it is marked so.
    pub stays_why: String,
    /// The machine that added a sealed entry. Empty where no event names it.
    pub machine: String,
    /// The thing of a sealed entry lives on the remote.
    pub remote: bool,
}

/// What a look at the disk found for an entry's path. Only an entry whose kind names a path has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Still,
    Gone,
    /// The target is no path (a session or a process).
    NoPath,
}

/// A kind whose target is a path on the disk.
pub fn names_a_path(kind: &str) -> bool {
    matches!(kind, "worktree" | "build" | "copy" | "clone")
}

/// The entries the events leave, in the order they were added. A later event for a key that was never added
/// is ignored, as is a second add of one key.
pub fn fold(events: &[(String, Value)]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (kind, data) in events {
        let text = |k: &str| {
            data.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let key = text("key");
        match kind.as_str() {
            ADDED => {
                if !key.is_empty() && !out.iter().any(|e| e.key == key) {
                    out.push(Entry {
                        key,
                        kind: text("thing"),
                        target: text("target"),
                        who: text("who"),
                        why: text("why"),
                        state: State::Left,
                        stays_why: String::new(),
                        machine: text("machine"),
                        remote: text("place") == "remote",
                    });
                }
            }
            REMOVED => {
                if let Some(e) = out.iter_mut().find(|e| e.key == key) {
                    e.state = State::Done;
                }
            }
            STAYS => {
                if let Some(e) = out.iter_mut().find(|e| e.key == key) {
                    e.state = State::Stays;
                    e.stays_why = text("why");
                }
            }
            _ => {}
        }
    }
    out
}

/// The next key: `C-` and one more than the highest number used.
pub fn next_key(entries: &[Entry]) -> String {
    let top = entries
        .iter()
        .filter_map(|e| e.key.strip_prefix("C-").and_then(|n| n.parse::<u64>().ok()))
        .max()
        .unwrap_or(0);
    format!("C-{}", top + 1)
}

/// Why a new entry is refused, as a typed input error. Nothing here is a rule of the flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    UnknownKind(String),
    EmptyTarget,
    EmptyWhy,
    KeyUsed(String),
    /// A key that holds a sign no id may hold: the pages show an entry by its key.
    BadKey(String),
    UnknownKey(String),
}

/// The event that adds an entry.
pub fn add_event(
    entries: &[Entry],
    kind: &str,
    target: &str,
    who: &str,
    why: &str,
    key: Option<&str>,
) -> Result<(String, Value), Input> {
    if !KINDS.contains(&kind) {
        return Err(Input::UnknownKind(kind.to_string()));
    }
    if target.trim().is_empty() {
        return Err(Input::EmptyTarget);
    }
    if why.trim().is_empty() {
        return Err(Input::EmptyWhy);
    }
    let key = match key {
        Some(k) if entries.iter().any(|e| e.key == k) => return Err(Input::KeyUsed(k.to_string())),
        Some(k) if !crate::flow::page::id_ok(k) => return Err(Input::BadKey(k.to_string())),
        Some(k) => k.to_string(),
        None => next_key(entries),
    };
    Ok((
        ADDED.to_string(),
        json!({"key": key, "thing": kind, "target": target.trim(), "who": who, "why": why.trim()}),
    ))
}

/// The event that takes an entry off (`done`) or marks it as staying.
pub fn done_event(entries: &[Entry], key: &str) -> Result<(String, Value), Input> {
    if !entries.iter().any(|e| e.key == key) {
        return Err(Input::UnknownKey(key.to_string()));
    }
    Ok((REMOVED.to_string(), json!({"key": key})))
}

pub fn stays_event(entries: &[Entry], key: &str, why: &str) -> Result<(String, Value), Input> {
    if !entries.iter().any(|e| e.key == key) {
        return Err(Input::UnknownKey(key.to_string()));
    }
    if why.trim().is_empty() {
        return Err(Input::EmptyWhy);
    }
    Ok((STAYS.to_string(), json!({"key": key, "why": why.trim()})))
}

/// One line of `bf cleanup list`: the entry, the size last measured when there is one, and what is odd about it.
pub fn line(e: &Entry, size: Option<&Size>, presence: Presence) -> String {
    match e.state {
        State::Stays => {
            let text = t(
                "around.cleanup.state.stays",
                &[
                    ("key", &e.key),
                    ("kind", &e.kind),
                    ("target", &e.target),
                    ("why", &e.stays_why),
                ],
            );
            return sized(text, size, presence);
        }
        State::Done if presence != Presence::Still => {
            return t(
                "around.cleanup.state.removed",
                &[("key", &e.key), ("kind", &e.kind), ("target", &e.target)],
            )
        }
        _ => {}
    }
    let mut text = t(
        "around.cleanup.line.left",
        &[
            ("key", &e.key),
            ("kind", &e.kind),
            ("target", &e.target),
            ("why", &e.why),
        ],
    );
    text = sized(text, size, presence);
    match (e.state, presence) {
        (State::Left, Presence::Gone) => t(
            "around.cleanup.state.gone_not_taken_off",
            &[("line", &text), ("key", &e.key)],
        ),
        (State::Done, Presence::Still) => {
            t("around.cleanup.state.done_still_there", &[("line", &text)])
        }
        _ => text,
    }
}

/// The line with the size of what is still on the disk, when it was measured.
fn sized(line: String, size: Option<&Size>, presence: Presence) -> String {
    match (size, presence) {
        (Some(s), Presence::Still) => t(
            "around.cleanup.line.size",
            &[("line", &line), ("size", &human(s))],
        ),
        _ => line,
    }
}

/// The note `cleanup done` prints when the path is still on the disk. The mark is recorded all the same.
pub fn still_there_note(size: Option<&Size>) -> String {
    let size = match size {
        Some(s) => human(s),
        None => t("around.cleanup.size.unknown", &[]),
    };
    t("around.cleanup.note.still_there", &[("size", &size)])
}

/// Where the old runs of a worktree stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldRuns {
    /// The move of one of them to a new intent is not finished, or nobody began it and the run was not closed.
    Waiting,
    /// None waits, and one was set aside: it can still be moved.
    SetAside,
    /// They are moved or closed.
    Past,
}

/// The line of a worktree that no entry names. `runs` are the old runs it belongs to. The clean-up of another intent
/// leaves it alone while one of them can still be moved, and one that was set aside can still be moved with the last
/// engine that has that code. Of any other run nobody else takes it away.
pub fn nobody_line(path: &str, runs: &[String], old: OldRuns) -> String {
    let shown = crate::remote::shown_dir(path.as_ref());
    let key = match runs {
        [] => "around.cleanup.nobody",
        _ => match old {
            OldRuns::Waiting => "around.cleanup.nobody.of_run",
            OldRuns::SetAside => "around.cleanup.nobody.of_aside_run",
            OldRuns::Past => "around.cleanup.nobody.of_past_run",
        },
    };
    let runs = runs.join(", ");
    t(key, &[("path", path), ("shown", &shown), ("runs", &runs)])
}

/// The same worktree in the one line of the checklist that names them all.
pub fn nobody_named(path: &str, runs: &[String]) -> String {
    match runs {
        [] => path.to_string(),
        _ => t(
            "around.check.nobodys.of_run",
            &[("path", path), ("runs", &runs.join(", "))],
        ),
    }
}

pub fn empty_line() -> String {
    t("around.cleanup.empty", &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, data: Value) -> (String, Value) {
        (kind.to_string(), data)
    }

    fn added(key: &str, kind: &str, target: &str) -> (String, Value) {
        ev(
            ADDED,
            json!({"key": key, "thing": kind, "target": target, "who": "s", "why": "test"}),
        )
    }

    #[test]
    fn the_fold_follows_the_events_and_ignores_what_it_does_not_know() {
        let es = fold(&[
            added("C-1", "worktree", "/w/a"),
            added("C-2", "build", "/w/b"),
            added("C-2", "build", "/other"),
            ev(REMOVED, json!({"key": "C-1"})),
            ev(STAYS, json!({"key": "C-2", "why": "the human wants it"})),
            ev(REMOVED, json!({"key": "C-9"})),
            ev("verify.started", json!({})),
        ]);
        assert_eq!(es.len(), 2);
        assert_eq!(es[0].state, State::Done);
        assert_eq!(es[1].state, State::Stays);
        assert_eq!(es[1].stays_why, "the human wants it");
        assert_eq!(
            es[1].target, "/w/b",
            "a second add of a key changes nothing"
        );
    }

    #[test]
    fn the_next_key_is_one_past_the_highest() {
        assert_eq!(next_key(&[]), "C-1");
        let es = fold(&[added("C-1", "copy", "/a"), added("C-7", "copy", "/b")]);
        assert_eq!(next_key(&es), "C-8");
        let named = fold(&[added("mine", "copy", "/a")]);
        assert_eq!(next_key(&named), "C-1");
    }

    #[test]
    fn adding_checks_only_the_shape_of_the_input() {
        let es = fold(&[added("C-1", "copy", "/a")]);
        assert_eq!(
            add_event(&es, "tent", "/x", "s", "why", None),
            Err(Input::UnknownKind("tent".into()))
        );
        assert_eq!(
            add_event(&es, "copy", " ", "s", "why", None),
            Err(Input::EmptyTarget)
        );
        assert_eq!(
            add_event(&es, "copy", "/x", "s", " ", None),
            Err(Input::EmptyWhy)
        );
        assert_eq!(
            add_event(&es, "copy", "/x", "s", "why", Some("C-1")),
            Err(Input::KeyUsed("C-1".into()))
        );
        let (k, d) = add_event(&es, "copy", "/x", "s", "why", None).unwrap();
        assert_eq!(k, ADDED);
        assert_eq!(d["key"], "C-2");
    }

    #[test]
    fn done_and_stays_need_a_known_key_and_stays_a_reason() {
        let es = fold(&[added("C-1", "copy", "/a")]);
        assert_eq!(done_event(&es, "C-2"), Err(Input::UnknownKey("C-2".into())));
        assert_eq!(stays_event(&es, "C-1", " "), Err(Input::EmptyWhy));
        assert!(done_event(&es, "C-1").is_ok());
        assert_eq!(stays_event(&es, "C-1", "kept").unwrap().0, STAYS);
    }

    #[test]
    fn the_keys_left_are_the_ones_neither_done_nor_staying() {
        let es = fold(&[
            added("C-1", "copy", "/a"),
            added("C-2", "copy", "/b"),
            added("C-3", "copy", "/c"),
            ev(REMOVED, json!({"key": "C-1"})),
            ev(STAYS, json!({"key": "C-2", "why": "w"})),
        ]);
        let left = es.iter().filter(|e| e.state == State::Left);
        assert_eq!(left.map(|e| e.key.as_str()).collect::<Vec<_>>(), ["C-3"]);
    }

    #[test]
    fn a_line_says_what_is_odd_about_an_entry() {
        let mut es = fold(&[added("C-1", "worktree", "/w/a")]);
        let size = Size {
            bytes: 4_000_000,
            files: 3,
            partial: false,
        };
        let left = line(&es[0], Some(&size), Presence::Still);
        assert!(
            left.contains("C-1 worktree /w/a") && left.contains("4 MB"),
            "{left}"
        );
        let gone = line(&es[0], None, Presence::Gone);
        assert!(gone.contains("bf cleanup done C-1"), "{gone}");
        es[0].state = State::Done;
        let back = line(&es[0], None, Presence::Still);
        assert!(back.contains("still there"), "{back}");
        let off = line(&es[0], None, Presence::Gone);
        assert!(off.contains("is taken off"), "{off}");
        es[0].state = State::Stays;
        es[0].stays_why = "needed".into();
        assert!(line(&es[0], None, Presence::Still).contains("stays: needed"));
    }

    #[test]
    fn the_notes_have_their_words_in_the_strings() {
        assert!(still_there_note(None).contains("size not measured"));
        assert!(nobody_line("/w/x", &[], OldRuns::Past).contains("/w/x"));
        let other = nobody_line("/w/x", &["default/first".to_string()], OldRuns::Waiting);
        assert!(other.contains("/w/x") && other.contains("default/first"));
        assert!(!empty_line().is_empty());
        for s in [
            still_there_note(None),
            nobody_line("/p", &[], OldRuns::Past),
            empty_line(),
        ] {
            assert!(!s.contains('{'), "{s}");
        }
    }
}
