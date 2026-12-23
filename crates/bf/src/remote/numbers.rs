//! The table of moved numbers. A line of a log may name another line by its number, and an entry by an id that the
//! engine counted (`D-4`, `V-2`). When a sync puts the lines written here after those of another machine, both
//! change, and this table says for each kind of line which fields hold them.
//!
//! A kind that is not in the table is never moved: the sync says "no" and names it, so nothing in a log points at
//! the wrong line. A new kind of line gets its row here.

use crate::events::kinds::NUMBERS_START;
use crate::events::{
    DUTY_ADDED, DUTY_DROPPED, DUTY_PROVED, HANDED_BACK, HOOK_ADDED, HOOK_REMOVED, INTENT_BEGUN,
    INTENT_LINES, LINE_TAKEN_OUT, LOG_JOINED, REMOTE_CHECK, RULEFILE_ACCEPTED, RULEFILE_ASKED,
    RULEFILE_CLOSED, RULEFILE_JUDGED, RULEFILE_PROPOSED, SETTER_ADDED, SETTER_DROPPED,
    STATE_BRANCH, STATE_CARRIED, WAITING_TAKEN,
};
use crate::flow::page::ID_MAX;
use crate::flowcmd::events as flow;
use crate::oldrun::reading;
use crate::reader::own::PREFIX;
use serde_json::Value;
use std::collections::BTreeSet;

/// The log a number points into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    /// The log the line lies in.
    Own,
    /// The log that the field at this path names, or the line's own when it names none.
    Named(&'static str),
    /// The log of the intent that the fields `space` and `intent` name.
    OfIntent,
    Workspace,
}

/// The fields of one kind of line. A path goes through objects with `.`, and `[]` stands for each item of a list.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub kind: &'static str,
    /// The fields that hold the number of a line.
    pub lines: &'static [(&'static str, In)],
    /// The field that holds an id the engine counted for this line, with its letter.
    pub counted: Option<(&'static str, &'static str)>,
    /// The fields that name such ids of other lines.
    pub names: &'static [&'static str],
}

/// The letter of a verification, whose number stands alone in its field.
pub const VERIFICATION: &str = "V";

const NONE: &[(&str, In)] = &[];
const TURN: &[(&str, In)] = &[("turn", In::Named("log"))];
const WORD: &[(&str, In)] = &[("word.turn", In::Named("word.log"))];
const MESSAGE: &[(&str, In)] = &[("message", In::Named("log"))];

const fn row(kind: &'static str, lines: &'static [(&'static str, In)]) -> Row {
    Row {
        kind,
        lines,
        counted: None,
        names: &[],
    }
}

const fn naming(kind: &'static str, names: &'static [&'static str]) -> Row {
    Row {
        kind,
        lines: NONE,
        counted: None,
        names,
    }
}

const fn counting(kind: &'static str, letter: &'static str, field: &'static str) -> Row {
    Row {
        kind,
        lines: NONE,
        counted: Some((letter, field)),
        names: &[],
    }
}

/// Every kind of line the engine writes. A number that says how many lines a log had, as in `head.accept`, tells of
/// that moment and names no line.
pub const TABLE: &[Row] = &[
    // The messages of the human and what uses them. `count` is the last line of the workspace log at the message.
    row("human.turn", &[("count", In::Workspace)]),
    row("human.turn.rejected", NONE),
    row("message.used", TURN),
    row("head.accept", TURN),
    row("project.init", NONE),
    row("absent.session", NONE),
    row("absent.set", TURN),
    row("absent.stay", TURN),
    row("absent.release", TURN),
    row("absent.refused", TURN),
    // The gates, the list and the judge.
    row(INTENT_BEGUN, NONE),
    naming(flow::GATE_OPENED, &["shown[]"]),
    row(flow::PAGE_PUBLISHED, NONE),
    naming(flow::LIST_SHOWN, &["entries[]", "unsealed[]", "cleanup[]"]),
    row(flow::MODE_SET, NONE),
    row(flow::CHANGE_FILED, NONE),
    row(flow::REMINDER_GIVEN, TURN),
    Row {
        kind: flow::WORD_RECORDED,
        lines: &[("turn", In::Own), ("after", In::Own)],
        counted: None,
        names: &["acts[].entries[]", "acts[].named[]", "unsealed[]"],
    },
    counting(flow::DECISION_ADDED, "D", "id"),
    naming(flow::ENTRY_REDONE, &["entry"]),
    counting(flow::POLICY_NOTICED, "P", "id"),
    row(flow::VERDICT_ASKED, NONE),
    row(flow::VERDICT_GIVEN, &[("ask", In::Own)]),
    row(flow::VERDICT_REFUSED, &[("ask", In::Own)]),
    // Cleanup and the verifications.
    counting(flow::CLEANUP_ADDED, "C", "key"),
    naming(flow::CLEANUP_REMOVED, &["key"]),
    naming(flow::CLEANUP_STAYS, &["key"]),
    counting(flow::VERIFY_STARTED, VERIFICATION, "n"),
    naming(flow::VERIFY_RECORDED, &["n"]),
    naming(flow::VERIFY_ABANDONED, &["n"]),
    row("scan.run", NONE),
    // The spaces, the intents and the sessions, in the workspace log. Each names the message it rests on.
    row("space.created", TURN),
    row("space.archived", TURN),
    row("space.unarchived", TURN),
    row("space.edit.listed", NONE),
    row("space.edit.accepted", TURN),
    row("space.edit.dropped", NONE),
    row("space.edit.put_back", NONE),
    row("intent.created", TURN),
    row(
        "intent.archived",
        &[("turn", In::Named("log")), (INTENT_LINES, In::OfIntent)],
    ),
    row("intent.unarchived", TURN),
    row("session.switched", MESSAGE),
    row(
        "intent.current.set",
        &[("message", In::Named("log")), ("source.seq", In::Workspace)],
    ),
    row("rule.proposed", TURN),
    row("rule.accepted", TURN),
    row("rule.declined", TURN),
    row("rule.retired", TURN),
    row("knowledge.asked", TURN),
    row("knowledge.refreshed", TURN),
    row("knowledge.put", TURN),
    row("repo.synced", TURN),
    row("repo.sync.stopped", TURN),
    row("repo.sync.allowed", TURN),
    row("oldrun.started", NONE),
    row(NUMBERS_START, NONE),
    row(reading::ASKED, NONE),
    row(reading::RECORDED, NONE),
    row("oldrun.done", NONE),
    row("oldrun.aside", NONE),
    row("cost.recorded", NONE),
    row("fix.designed", NONE),
    row("policy.listed", NONE),
    row("policy.accepted", TURN),
    row("checks.inherited", NONE),
    row("link.checked", NONE),
    // The hook table and the lead's tools.
    // An added entry holds its id twice. The table is read from the first one.
    Row {
        kind: HOOK_ADDED,
        lines: WORD,
        counted: Some(("H", "id")),
        names: &["entry.id"],
    },
    Row {
        kind: HOOK_REMOVED,
        lines: WORD,
        counted: None,
        names: &["id", "entry.id"],
    },
    row(SETTER_ADDED, WORD),
    row(SETTER_DROPPED, WORD),
    row(DUTY_ADDED, WORD),
    row(DUTY_DROPPED, WORD),
    row(DUTY_PROVED, &[("set", In::Own)]),
    row(REMOTE_CHECK, NONE),
    // The state folder, a joined log and the rule files.
    row(STATE_CARRIED, NONE),
    row(WAITING_TAKEN, NONE),
    row(STATE_BRANCH, NONE),
    row(LINE_TAKEN_OUT, NONE),
    row(LOG_JOINED, &[("first", In::Own), ("last", In::Own)]),
    row(
        RULEFILE_ACCEPTED,
        &[("message", In::Named("message_log")), ("judged", In::Own)],
    ),
    counting(RULEFILE_PROPOSED, "RP", "id"),
    Row {
        kind: RULEFILE_ASKED,
        lines: &[("message", In::Named("message_log"))],
        counted: None,
        names: &["pairs[].proposal"],
    },
    Row {
        kind: RULEFILE_CLOSED,
        lines: &[
            ("word", In::Named("word_log")),
            ("message", In::Named("message_log")),
        ],
        counted: None,
        names: &["ids[]"],
    },
    row(HANDED_BACK, NONE),
    Row {
        kind: RULEFILE_JUDGED,
        lines: &[("ask", In::Own)],
        counted: None,
        names: &["answers[].proposal"],
    },
];

/// The row of a kind of line.
pub fn row_of(kind: &str) -> Option<&'static Row> {
    TABLE.iter().find(|r| r.kind == kind)
}

/// Call `f` on every value at `path` in `v`.
pub fn each_at(v: &mut Value, path: &str, f: &mut dyn FnMut(&mut Value)) {
    let (first, rest) = match path.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (path, None),
    };
    let mut go = |x: &mut Value| match rest {
        Some(rest) => each_at(x, rest, f),
        None => f(x),
    };
    match first.strip_suffix("[]") {
        Some(name) => {
            let items = v.get_mut(name).and_then(Value::as_array_mut);
            items.into_iter().flatten().for_each(&mut go);
        }
        None => {
            if let Some(x) = v.get_mut(first) {
                go(x);
            }
        }
    }
}

/// The id a line was given by the engine's count, with its letter: `("D", 4)` for `D-4`. None for a line that has
/// none, or whose id somebody chose.
pub fn counted(line: &Value) -> Option<(&'static str, u64)> {
    let row = row_of(line["kind"].as_str()?)?;
    let (letter, path) = row.counted?;
    let mut at = line;
    for part in path.split('.') {
        at = at.get(part)?;
    }
    Some((letter, number_of(at, letter)?))
}

/// The fields that may hold a key of the cleanup list which somebody chose.
const KEYS: &[(&str, &str)] = &[
    (flow::CLEANUP_ADDED, "key"),
    (flow::CLEANUP_REMOVED, "key"),
    (flow::CLEANUP_STAYS, "key"),
    (flow::LIST_SHOWN, "cleanup[]"),
];

/// Whether the field at this path of a line of this kind holds a key of the cleanup list.
pub fn holds_key(kind: &str, path: &str) -> bool {
    KEYS.contains(&(kind, path))
}

/// The key that a line puts on the cleanup list.
pub fn key_added(line: &Value) -> Option<&str> {
    let added = line["kind"] == flow::CLEANUP_ADDED;
    added.then(|| line["key"].as_str()).flatten()
}

/// The next free key after one that somebody chose, such as `tree-2`. It never looks like a key that the engine counts
/// or like one of an entry without a seal.
pub fn free_key(key: &str, used: &BTreeSet<String>) -> String {
    let ours = |k: &str| number_of(&Value::from(k), "C").is_some() || k.starts_with(PREFIX);
    let made = |n: u64, sign: char| {
        let end = format!("{sign}{n}");
        let room = ID_MAX.saturating_sub(end.len());
        let start: String = key.chars().take(room).collect();
        start + &end
    };
    let all = (2..).flat_map(|n| [made(n, '-'), made(n, '.')]);
    let mut free = all.filter(|k| !ours(k) && !used.contains(k));
    free.next().unwrap_or_default()
}

/// The number of an id of this letter, as text (`D-4`) or, for a verification, as the number alone.
pub fn number_of(v: &Value, letter: &str) -> Option<u64> {
    if letter == VERIFICATION {
        if let Some(n) = v.as_u64() {
            return Some(n);
        }
    }
    v.as_str()?
        .strip_prefix(letter)?
        .strip_prefix('-')?
        .parse()
        .ok()
}

/// The letter and the number an id is made of.
pub fn split(id: &str) -> Option<(&str, u64)> {
    let (letter, n) = id.split_once('-')?;
    Some((letter, n.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::NEW_KINDS;
    use serde_json::json;

    #[test]
    fn a_kind_has_one_row() {
        let kinds: BTreeSet<&str> = TABLE.iter().map(|r| r.kind).collect();
        assert_eq!(kinds.len(), TABLE.len());
    }

    #[test]
    fn every_kind_the_engine_appends_has_a_row() {
        let missing: Vec<&&str> = NEW_KINDS.iter().filter(|k| row_of(k).is_none()).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_path_reaches_every_value_it_stands_for() {
        let mut v = json!({"acts": [{"entries": ["D-1", "D-2"]}, {"x": 1}, {"entries": ["D-3"]}],
            "source": {"seq": 7}});
        let mut seen = Vec::new();
        each_at(&mut v, "acts[].entries[]", &mut |x| seen.push(x.clone()));
        assert_eq!(seen, [json!("D-1"), json!("D-2"), json!("D-3")]);
        each_at(&mut v, "source.seq", &mut |x| *x = json!(9));
        assert_eq!(v["source"]["seq"], 9);
        each_at(&mut v, "nothing.here[]", &mut |_| panic!());
    }

    #[test]
    fn a_free_key_looks_like_no_key_of_the_engine() {
        let used: BTreeSet<String> = ["tree", "tree-2", "C.2"].map(str::to_string).into();
        assert_eq!(free_key("tree", &used), "tree.2");
        assert_eq!(free_key("from", &used), "from.2");
        assert_eq!(free_key("C", &used), "C.3");
        let long = free_key(&"a".repeat(ID_MAX), &used);
        assert!(crate::flow::page::id_ok(&long) && long.ends_with("a-2"));
    }

    #[test]
    fn an_id_somebody_chose_is_not_counted() {
        let of = |v: Value| counted(&v);
        assert_eq!(
            of(json!({"kind": "decision.added", "id": "D-4"})),
            Some(("D", 4))
        );
        assert_eq!(
            of(json!({"kind": "verify.started", "n": 2})),
            Some(("V", 2))
        );
        assert_eq!(of(json!({"kind": "cleanup.added", "key": "my-tree"})), None);
        assert_eq!(
            of(json!({"kind": "hook.added", "id": "H-3"})),
            Some(("H", 3))
        );
        assert_eq!(of(json!({"kind": "word.recorded"})), None);
    }
}
