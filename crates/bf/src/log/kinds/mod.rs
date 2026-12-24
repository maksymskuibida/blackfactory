//! The one table of the kinds of line that the engine writes. A new kind gets its row here and nowhere else.
//!
//! Each row says four things. What in the line names another line: a sync that puts the lines written here after those
//! of another machine moves those numbers, and it says "no" to a kind that has no row, so nothing in a log points at
//! the wrong line. Whether the replay reads past the line. Whether `events::append_to` takes it. And, for a line that
//! more than its own log rests on, in which log it lies and which quick copy repeats it.
//!
//! A quick copy is a file of the state folder that repeats what the lines say, so that a hook reads no log. The
//! rebuild of a lost state folder writes all of them (`rebuild`), and lines that came from elsewhere write those of
//! their kinds (`takein`). A kind that has none says why with `Copy::None`: its reader asks the log.
//!
//! The four lists that the engine asks are made from the table when it is compiled.

pub mod flow;
pub mod lead;
pub mod moves;
pub mod oldrun;

use crate::store::shape::INTENT_BEGUN;
use flow::*;
use lead::*;
use moves::{counting, naming, row, In, Row, MESSAGE, NONE, TURN, VERIFICATION, WORD};
pub use oldrun::NUMBERS_START;
use oldrun::{READING_ASKED, READING_RECORDED};

/// Which quick copy the lines of a kind are repeated in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Copy {
    /// None: whoever needs the line reads the log.
    None,
    /// `hooks.copy.json`, by `hooklog`.
    HookTable,
    /// `rulefiles.json`, by `rulefile::write_copies`. It also makes itself again when the log changed
    /// (`rulefiles::quick`).
    RuleFiles,
    /// `sessions/<id>.json`.
    Sessions,
    /// `current.json`.
    CurrentIntent,
    /// `old-runs.json`.
    OldRuns,
    /// What `around::duties` keeps for the end of a turn.
    Duties,
}

/// The log a kind lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lies {
    Workspace,
    Intent,
    /// The log of the intent the line is about, or the workspace log when it is about none.
    Either,
}

/// A kind of line that more than its own log rests on.
#[derive(Clone, Copy)]
pub struct Kind {
    pub name: &'static str,
    pub log: Lies,
    pub copy: Copy,
}

/// All that the table says of one kind of line.
#[derive(Clone, Copy)]
struct Line {
    row: Row,
    is_passed_over: bool,
    is_by_scope: bool,
    rests: Option<(Lies, Copy)>,
}

const fn line(row: Row) -> Line {
    Line {
        row,
        is_passed_over: false,
        is_by_scope: false,
        rests: None,
    }
}

impl Line {
    /// The replay reads past it, see `LEAD_KINDS`.
    const fn passed_over(self) -> Line {
        Line {
            is_passed_over: true,
            ..self
        }
    }

    /// `events::append_to` takes it, see `NEW_KINDS`.
    const fn by_scope(self) -> Line {
        Line {
            is_by_scope: true,
            ..self
        }
    }

    /// More than its own log rests on it, see `KINDS`.
    const fn rests(self, log: Lies, copy: Copy) -> Line {
        Line {
            rests: Some((log, copy)),
            ..self
        }
    }
}

/// Every kind of line the engine writes. A number that says how many lines a log had, as in `head.accept`, tells of
/// that moment and names no line.
const LINES: &[Line] = &[
    // The messages of the human and what uses them. `count` is the last line of the workspace log at the message.
    line(row("human.turn", &[("count", In::Workspace)])),
    line(row("human.turn.rejected", NONE)),
    line(row("message.used", TURN)).by_scope(),
    line(row("head.accept", TURN)).by_scope(),
    line(row("project.init", NONE)),
    line(row("absent.session", NONE)),
    line(row("absent.set", TURN)),
    line(row("absent.stay", TURN)),
    line(row("absent.release", TURN)),
    line(row("absent.refused", TURN)),
    // The gates, the list and the judge.
    line(row(INTENT_BEGUN, NONE)),
    line(naming(GATE_OPENED, &["shown[]"])),
    line(row(PAGE_PUBLISHED, NONE)),
    line(naming(
        LIST_SHOWN,
        &["entries[]", "unsealed[]", "cleanup[]"],
    )),
    line(row(MODE_SET, NONE)),
    line(row(CHANGE_FILED, NONE)),
    line(row(REMINDER_GIVEN, TURN)),
    line(Row {
        kind: WORD_RECORDED,
        lines: &[("turn", In::Own), ("after", In::Own)],
        counted: None,
        names: &["acts[].entries[]", "acts[].named[]", "unsealed[]"],
    }),
    line(counting(DECISION_ADDED, "D", "id")),
    line(naming(ENTRY_REDONE, &["entry"])),
    line(counting(POLICY_NOTICED, "P", "id")).by_scope(),
    line(row(VERDICT_ASKED, NONE)).rests(Lies::Intent, Copy::None),
    line(row(VERDICT_GIVEN, &[("ask", In::Own)])),
    line(row(VERDICT_REFUSED, &[("ask", In::Own)])).rests(Lies::Intent, Copy::None),
    // Cleanup and the verifications.
    line(counting(CLEANUP_ADDED, "C", "key")).by_scope(),
    line(naming(CLEANUP_REMOVED, &["key"])).by_scope(),
    line(naming(CLEANUP_STAYS, &["key"])).by_scope(),
    line(counting(VERIFY_STARTED, VERIFICATION, "n")).rests(Lies::Intent, Copy::None),
    line(naming(VERIFY_RECORDED, &["n"])).rests(Lies::Intent, Copy::None),
    line(naming(VERIFY_ABANDONED, &["n"])).rests(Lies::Intent, Copy::None),
    line(row("scan.run", NONE)),
    // The spaces, the intents and the sessions, in the workspace log. Each names the message it rests on.
    line(row("space.created", TURN)).by_scope(),
    line(row("space.archived", TURN)).by_scope(),
    line(row("space.unarchived", TURN)).by_scope(),
    line(row("space.edit.listed", NONE)).by_scope(),
    line(row("space.edit.accepted", TURN)).by_scope(),
    line(row("space.edit.dropped", NONE)).by_scope(),
    line(row("space.edit.put_back", NONE)).by_scope(),
    line(row("intent.created", TURN)).by_scope(),
    line(row(
        "intent.archived",
        &[("turn", In::Named("log")), (INTENT_LINES, In::OfIntent)],
    ))
    .by_scope()
    .rests(Lies::Workspace, Copy::Sessions),
    line(row("intent.unarchived", TURN)).by_scope(),
    line(row("session.switched", MESSAGE))
        .by_scope()
        .rests(Lies::Either, Copy::Sessions),
    line(row(
        "intent.current.set",
        &[("message", In::Named("log")), ("source.seq", In::Workspace)],
    ))
    .by_scope()
    .rests(Lies::Workspace, Copy::CurrentIntent),
    line(row("rule.proposed", TURN)).by_scope(),
    line(row("rule.accepted", TURN)).by_scope(),
    line(row("rule.declined", TURN)).by_scope(),
    line(row("rule.retired", TURN)).by_scope(),
    line(row("knowledge.asked", TURN)).by_scope(),
    line(row("knowledge.refreshed", TURN)).by_scope(),
    line(row("knowledge.put", TURN)).by_scope(),
    line(row("repo.synced", TURN)).by_scope(),
    line(row("repo.sync.stopped", TURN)).by_scope(),
    line(row("repo.sync.allowed", TURN)).by_scope(),
    line(row("oldrun.started", NONE))
        .by_scope()
        .rests(Lies::Workspace, Copy::OldRuns),
    line(row(NUMBERS_START, NONE)).rests(Lies::Intent, Copy::None),
    line(row(READING_ASKED, NONE)).rests(Lies::Intent, Copy::None),
    line(row(READING_RECORDED, NONE)).rests(Lies::Intent, Copy::None),
    line(row("oldrun.done", NONE))
        .by_scope()
        .rests(Lies::Workspace, Copy::OldRuns),
    line(row("oldrun.aside", NONE))
        .by_scope()
        .rests(Lies::Workspace, Copy::OldRuns),
    line(row("cost.recorded", NONE)).by_scope(),
    line(row("fix.designed", NONE)).by_scope(),
    line(row("policy.listed", NONE)).by_scope(),
    line(row("policy.accepted", TURN)).by_scope(),
    line(row("checks.inherited", NONE)).by_scope(),
    line(row("link.checked", NONE)).by_scope(),
    // The hook table and the lead's tools.
    // An added entry holds its id twice. The table is read from the first one.
    line(Row {
        kind: HOOK_ADDED,
        lines: WORD,
        counted: Some(("H", "id")),
        names: &["entry.id"],
    })
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::HookTable),
    line(Row {
        kind: HOOK_REMOVED,
        lines: WORD,
        counted: None,
        names: &["id", "entry.id"],
    })
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::HookTable),
    line(row(SETTER_ADDED, WORD))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::None),
    line(row(SETTER_DROPPED, WORD))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::None),
    line(row(DUTY_ADDED, WORD))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::Duties),
    line(row(DUTY_DROPPED, WORD))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::Duties),
    line(row(DUTY_PROVED, &[("set", In::Own)]))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::Duties),
    line(row(REMOTE_CHECK, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::None),
    // The state folder, a joined log and the rule files.
    line(row(STATE_CARRIED, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::None),
    line(row(WAITING_TAKEN, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::None),
    line(row(STATE_BRANCH, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::None),
    line(row(LINE_TAKEN_OUT, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Either, Copy::None),
    line(row(LOG_JOINED, &[("first", In::Own), ("last", In::Own)]))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::None),
    line(row(
        RULEFILE_ACCEPTED,
        &[("message", In::Named("message_log")), ("judged", In::Own)],
    ))
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::RuleFiles),
    line(counting(RULEFILE_PROPOSED, "RP", "id"))
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::RuleFiles),
    line(Row {
        kind: RULEFILE_ASKED,
        lines: &[("message", In::Named("message_log"))],
        counted: None,
        names: &["pairs[].proposal"],
    })
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::RuleFiles),
    line(Row {
        kind: RULEFILE_CLOSED,
        lines: &[
            ("word", In::Named("word_log")),
            ("message", In::Named("message_log")),
        ],
        counted: None,
        names: &["ids[]"],
    })
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::RuleFiles),
    line(row(HANDED_BACK, NONE))
        .passed_over()
        .by_scope()
        .rests(Lies::Intent, Copy::None),
    line(Row {
        kind: RULEFILE_JUDGED,
        lines: &[("ask", In::Own)],
        counted: None,
        names: &["answers[].proposal"],
    })
    .passed_over()
    .by_scope()
    .rests(Lies::Workspace, Copy::RuleFiles),
];

/// What of the table a list takes.
#[derive(Clone, Copy)]
enum Which {
    PassedOver,
    ByScope,
    Rests,
}

const fn is_in(line: &Line, which: Which) -> bool {
    match which {
        Which::PassedOver => line.is_passed_over,
        Which::ByScope => line.is_by_scope,
        Which::Rests => line.rests.is_some(),
    }
}

/// How many lines a list has. Another number than this does not compile.
const fn count(which: Which) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < LINES.len() {
        if is_in(&LINES[i], which) {
            n += 1;
        }
        i += 1;
    }
    n
}

const fn names<const N: usize>(which: Which) -> [&'static str; N] {
    let mut out = [""; N];
    let (mut i, mut n) = (0, 0);
    while i < LINES.len() {
        if is_in(&LINES[i], which) {
            out[n] = LINES[i].row.kind;
            n += 1;
        }
        i += 1;
    }
    assert!(n == N);
    out
}

const fn rows() -> [Row; LINES.len()] {
    let mut out = [row("", NONE); LINES.len()];
    let mut i = 0;
    while i < LINES.len() {
        out[i] = LINES[i].row;
        i += 1;
    }
    out
}

const fn resting() -> [Kind; count(Which::Rests)] {
    let none = Kind {
        name: "",
        log: Lies::Either,
        copy: Copy::None,
    };
    let mut out = [none; count(Which::Rests)];
    let (mut i, mut n) = (0, 0);
    while i < LINES.len() {
        if let Some((log, copy)) = LINES[i].rests {
            out[n] = Kind {
                name: LINES[i].row.kind,
                log,
                copy,
            };
            n += 1;
        }
        i += 1;
    }
    out
}

/// The lines of the lead's tools, and of the state folder, a joined log and the rule files. The
/// replay reads past them: they decide nothing, use no message and count as no work of the factory. Of the
/// lead's tools, a line that sets or takes off a rule on the human's word names the message in `word.turn`, in the
/// log that `word.log` names. That is its only number of a line, and neither field may stand at the top of the line:
/// the replay would count the message as used. What the other kinds name is said at each in `lead`.
pub const LEAD_KINDS: &[&str] = &names::<{ count(Which::PassedOver) }>(Which::PassedOver);

/// Every event kind this version adds to the list (C-4): spaces, intents, sessions, rules, the
/// changes of a space's files, code knowledge, costs and fix designs. A kind of today is not here.
pub const NEW_KINDS: &[&str] = &names::<{ count(Which::ByScope) }>(Which::ByScope);

/// The kinds of sealed lines that more than their own log rests on: the lines of the state folder, of the rule files, of
/// a joined log and of the lead's tools, and the older ones a quick copy is made from.
pub const KINDS: &[Kind] = &resting();

/// What a sync moves in every kind of line.
pub const TABLE: &[Row] = &rows();

/// The quick copy that repeats a line of this kind. A kind that is not in the list has none.
pub fn copy_of(kind: &str) -> Copy {
    KINDS
        .iter()
        .find(|k| k.name == kind)
        .map_or(Copy::None, |k| k.copy)
}

/// The row of a kind of line.
pub fn row_of(kind: &str) -> Option<&'static Row> {
    TABLE.iter().find(|r| r.kind == kind)
}
