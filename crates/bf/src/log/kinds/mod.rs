//! The one table of the kinds of line that the engine writes. A new kind gets its row here and nowhere else.
//!
//! Each row says four things. What in the line names another line: a sync that puts the lines written here after those
//! of another machine moves those numbers, and it says "no" to a kind that has no row, so nothing in a log points at
//! the wrong line. Whether the replay reads past the line. Whether `context::record::append_to` takes it. And, for a line that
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
    const fn named(self, kind: &'static str) -> Line {
        Line {
            row: Row { kind, ..self.row },
            ..self
        }
    }

    /// The replay reads past it, see `LEAD_KINDS`.
    const fn passed_over(self) -> Line {
        Line {
            is_passed_over: true,
            ..self
        }
    }

    /// `context::record::append_to` takes it, see `NEW_KINDS`.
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

/// The name of a kind of line, in its family. A replay matches on the names of the families it reads with no arm for "any
/// other", so that a new kind in one of them does not compile until it is said what it means there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    Human(Human),
    Flow(Flow),
    Verify(Verify),
    Spaces(Spaces),
    Hooks(Hooks),
    Duties(Duties),
    Checks(Checks),
    Sync(Sync),
    RuleFiles(RuleFiles),
    OldRun(OldRun),
    Past(Past),
}

/// The messages of the human, what uses them, and the absent flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Human {
    /// `count` is the last line of the workspace log at the message.
    Turn,
    TurnRejected,
    MessageUsed,
    /// By scope, because the human also takes the workspace log as it stands in a session that works on no intent.
    HeadAccept,
    AbsentSession,
    AbsentSet,
    AbsentStay,
    AbsentRelease,
    AbsentRefused,
}

/// The gates, the list, the judge and cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Begun,
    GateOpened,
    PagePublished,
    ListShown,
    ModeSet,
    ChangeFiled,
    ReminderGiven,
    WordRecorded,
    DecisionAdded,
    EntryRedone,
    PolicyNoticed,
    VerdictAsked,
    VerdictGiven,
    VerdictRefused,
    CleanupAdded,
    CleanupRemoved,
    CleanupStays,
}

/// The final verifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verify {
    Started,
    Recorded,
    Abandoned,
}

/// The project, the spaces, the intents, the sessions and the code repositories, in the workspace log. Each names the
/// message it rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spaces {
    ProjectInit,
    SpaceCreated,
    SpaceArchived,
    SpaceUnarchived,
    EditListed,
    EditAccepted,
    EditDropped,
    EditPutBack,
    IntentCreated,
    IntentArchived,
    IntentUnarchived,
    SessionSwitched,
    CurrentSet,
    RepoSynced,
    RepoSyncStopped,
    RepoSyncAllowed,
}

/// The hook table. An added entry holds its id twice. The table is read from the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hooks {
    Added,
    Removed,
    SetterAdded,
    SetterDropped,
}

/// The duties, the jobs, and what Claude recorded of a file or a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duties {
    Added,
    Dropped,
    Proved,
    HandedBack,
    RemoteCheck,
    LetGo,
}

/// The checks that the main session registered by name, and those a verifier asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checks {
    Added,
    Dropped,
    Asked,
    Declined,
}

/// The state folder, a taken log and a joined one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    StateCarried,
    WaitingTaken,
    StateBranch,
    LineTakenOut,
    LogJoined,
}

/// The rule files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleFiles {
    Accepted,
    Proposed,
    Asked,
    Closed,
    Judged,
}

/// The runs of the old flow and what moved here from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldRun {
    Started,
    Done,
    Aside,
    NumbersStart,
    ReadingAsked,
    ReadingRecorded,
}

/// Kinds that decide nothing: a receipt of a scan, and those that only an older engine wrote or an old log may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Past {
    ScanRun,
    RuleProposed,
    RuleAccepted,
    RuleDeclined,
    RuleRetired,
    KnowledgeAsked,
    KnowledgeRefreshed,
    KnowledgePut,
    CostRecorded,
    FixDesigned,
    PolicyListed,
    PolicyAccepted,
    ChecksInherited,
    LinkChecked,
}

/// The table. What reads a name comes from it too, and a name without a row does not compile.
macro_rules! kinds {
    ($($family:ident::$name:ident = $text:tt => $line:expr,)*) => {
        impl Name {
            /// The name a line gives as its `kind`, or none for one that this engine does not know.
            pub fn of(kind: &str) -> Option<Name> {
                match kind {
                    $($text => Some(Name::$family($family::$name)),)*
                    _ => None,
                }
            }

            /// What stands in the line as its `kind`.
            pub const fn text(self) -> &'static str {
                match self {
                    $(Name::$family($family::$name) => $text,)*
                }
            }
        }

        const LINES: &[Line] = &[$($line.named($text),)*];
    };
}

// A number that says how many lines a log had, as in `head.accept`, tells of that moment and names no line.
kinds! {
    Human::Turn = "human.turn" => line(row(&[("count", In::Workspace)])),
    Human::TurnRejected = "human.turn.rejected" => line(row(NONE)),
    Human::MessageUsed = "message.used" => line(row(TURN)).by_scope(),
    Human::HeadAccept = "head.accept" => line(row(TURN)).by_scope(),
    Human::AbsentSession = "absent.session" => line(row(NONE)),
    Human::AbsentSet = "absent.set" => line(row(TURN)),
    Human::AbsentStay = "absent.stay" => line(row(TURN)),
    Human::AbsentRelease = "absent.release" => line(row(TURN)),
    Human::AbsentRefused = "absent.refused" => line(row(TURN)),
    Flow::Begun = INTENT_BEGUN => line(row(NONE)),
    Flow::GateOpened = GATE_OPENED => line(naming(&["shown[]", "without_text[]"])),
    Flow::PagePublished = PAGE_PUBLISHED => line(row(NONE)),
    Flow::ListShown = LIST_SHOWN => line(naming(&["entries[]", "unsealed[]", "cleanup[]", "without_text[]"])),
    Flow::ModeSet = MODE_SET => line(row(NONE)),
    Flow::ChangeFiled = CHANGE_FILED => line(row(NONE)),
    Flow::ReminderGiven = REMINDER_GIVEN => line(row(TURN)),
    Flow::WordRecorded = WORD_RECORDED => line(
            row(&[("turn", In::Own), ("after", In::Own)])
                .names(&["acts[].entries[]", "acts[].named[]", "unsealed[]"]),
        ),
    Flow::DecisionAdded = DECISION_ADDED => line(counting("D", "id").names(&["outside_git.settles[]"])),
    Flow::EntryRedone = ENTRY_REDONE => line(naming(&["entry"])),
    Flow::PolicyNoticed = POLICY_NOTICED => line(counting("P", "id")).by_scope(),
    Flow::VerdictAsked = VERDICT_ASKED => line(row(NONE)).rests(Lies::Intent, Copy::None),
    Flow::VerdictGiven = VERDICT_GIVEN => line(row(&[("ask", In::Own)])),
    Flow::VerdictRefused = VERDICT_REFUSED => line(row(&[("ask", In::Own)])).rests(Lies::Intent, Copy::None),
    Flow::CleanupAdded = CLEANUP_ADDED => line(counting("C", "key")).by_scope(),
    Flow::CleanupRemoved = CLEANUP_REMOVED => line(naming(&["key"])).by_scope(),
    Flow::CleanupStays = CLEANUP_STAYS => line(naming(&["key"])).by_scope(),
    Verify::Started = VERIFY_STARTED => line(counting(VERIFICATION, "n")).rests(Lies::Intent, Copy::None),
    Verify::Recorded = VERIFY_RECORDED => line(naming(&["n"])).rests(Lies::Intent, Copy::None),
    Verify::Abandoned = VERIFY_ABANDONED => line(naming(&["n"])).rests(Lies::Intent, Copy::None),
    Spaces::ProjectInit = "project.init" => line(row(NONE)),
    Spaces::SpaceCreated = "space.created" => line(row(TURN)).by_scope(),
    Spaces::SpaceArchived = "space.archived" => line(row(TURN)).by_scope(),
    Spaces::SpaceUnarchived = "space.unarchived" => line(row(TURN)).by_scope(),
    Spaces::EditListed = "space.edit.listed" => line(row(NONE)).by_scope(),
    Spaces::EditAccepted = "space.edit.accepted" => line(row(TURN)).by_scope(),
    Spaces::EditDropped = "space.edit.dropped" => line(row(NONE)).by_scope(),
    Spaces::EditPutBack = "space.edit.put_back" => line(row(NONE)).by_scope(),
    Spaces::IntentCreated = "intent.created" => line(row(TURN)).by_scope(),
    Spaces::IntentArchived = "intent.archived" => line(row(&[("turn", In::Named("log")), (INTENT_LINES, In::OfIntent)]))
            .by_scope()
            .rests(Lies::Workspace, Copy::Sessions),
    Spaces::IntentUnarchived = "intent.unarchived" => line(row(TURN)).by_scope(),
    Spaces::SessionSwitched = "session.switched" => line(row(MESSAGE)).by_scope().rests(Lies::Either, Copy::Sessions),
    Spaces::CurrentSet = "intent.current.set" => line(row(&[("message", In::Named("log")), ("source.seq", In::Workspace)]))
            .by_scope()
            .rests(Lies::Workspace, Copy::CurrentIntent),
    Spaces::RepoSynced = "repo.synced" => line(row(TURN)).by_scope(),
    Spaces::RepoSyncStopped = "repo.sync.stopped" => line(row(TURN)).by_scope(),
    Spaces::RepoSyncAllowed = "repo.sync.allowed" => line(row(TURN)).by_scope(),
    Hooks::Added = HOOK_ADDED => line(row(WORD).counted("H", "id").names(&["entry.id"]))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::HookTable),
    Hooks::Removed = HOOK_REMOVED => line(row(WORD).names(&["id", "entry.id"]))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::HookTable),
    Hooks::SetterAdded = SETTER_ADDED => line(row(WORD)).passed_over().by_scope().rests(Lies::Workspace, Copy::None),
    Hooks::SetterDropped = SETTER_DROPPED => line(row(WORD)).passed_over().by_scope().rests(Lies::Workspace, Copy::None),
    Duties::Added = DUTY_ADDED => line(row(WORD)).passed_over().by_scope().rests(Lies::Intent, Copy::Duties),
    Duties::Dropped = DUTY_DROPPED => line(row(WORD)).passed_over().by_scope().rests(Lies::Intent, Copy::Duties),
    Duties::Proved = DUTY_PROVED => line(row(&[("set", In::Own)])).passed_over().by_scope().rests(Lies::Intent, Copy::Duties),
    Duties::HandedBack = HANDED_BACK => line(row(NONE)).passed_over().by_scope().rests(Lies::Intent, Copy::None),
    Duties::RemoteCheck = REMOTE_CHECK => line(row(NONE)).passed_over().by_scope().rests(Lies::Intent, Copy::None),
    Duties::LetGo = LET_GO => line(row(WORD)).passed_over().by_scope().rests(Lies::Intent, Copy::None),
    Checks::Added = CHECK_ADDED => line(row(NONE)).passed_over().by_scope().rests(Lies::Intent, Copy::Duties),
    Checks::Dropped = CHECK_DROPPED => line(row(NONE)).passed_over().by_scope().rests(Lies::Intent, Copy::Duties),
    Checks::Asked = CHECK_ASKED => line(naming(&["n"])).passed_over().by_scope().rests(Lies::Intent, Copy::None),
    Checks::Declined = CHECK_DECLINED => line(row(NONE)).passed_over().by_scope().rests(Lies::Intent, Copy::None),
    Sync::StateCarried = STATE_CARRIED => line(row(NONE)).passed_over().by_scope().rests(Lies::Workspace, Copy::None),
    Sync::WaitingTaken = WAITING_TAKEN => line(row(NONE)).passed_over().by_scope().rests(Lies::Workspace, Copy::None),
    Sync::StateBranch = STATE_BRANCH => line(row(NONE)).passed_over().by_scope().rests(Lies::Workspace, Copy::None),
    Sync::LineTakenOut = LINE_TAKEN_OUT => line(row(NONE)).passed_over().by_scope().rests(Lies::Either, Copy::None),
    Sync::LogJoined = LOG_JOINED => line(row(&[("first", In::Own), ("last", In::Own)]))
            .passed_over()
            .by_scope()
            .rests(Lies::Intent, Copy::None),
    RuleFiles::Accepted = RULEFILE_ACCEPTED => line(row(&[("message", In::Named("message_log")), ("judged", In::Own)]))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::RuleFiles),
    RuleFiles::Proposed = RULEFILE_PROPOSED => line(counting("RP", "id"))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::RuleFiles),
    RuleFiles::Asked = RULEFILE_ASKED => line(row(&[("message", In::Named("message_log"))]).names(&["pairs[].proposal"]))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::RuleFiles),
    RuleFiles::Closed = RULEFILE_CLOSED => line(
            row(&[("word", In::Named("word_log")), ("message", In::Named("message_log"))]).names(&["ids[]"]),
        )
        .passed_over()
        .by_scope()
        .rests(Lies::Workspace, Copy::RuleFiles),
    RuleFiles::Judged = RULEFILE_JUDGED => line(row(&[("ask", In::Own)]).names(&["answers[].proposal"]))
            .passed_over()
            .by_scope()
            .rests(Lies::Workspace, Copy::RuleFiles),
    OldRun::Started = "oldrun.started" => line(row(NONE)).by_scope().rests(Lies::Workspace, Copy::OldRuns),
    OldRun::Done = "oldrun.done" => line(row(NONE)).by_scope().rests(Lies::Workspace, Copy::OldRuns),
    OldRun::Aside = "oldrun.aside" => line(row(NONE)).by_scope().rests(Lies::Workspace, Copy::OldRuns),
    OldRun::NumbersStart = NUMBERS_START => line(row(NONE)).rests(Lies::Intent, Copy::None),
    OldRun::ReadingAsked = READING_ASKED => line(row(NONE)).rests(Lies::Intent, Copy::None),
    OldRun::ReadingRecorded = READING_RECORDED => line(row(NONE)).rests(Lies::Intent, Copy::None),
    Past::ScanRun = "scan.run" => line(row(NONE)),
    Past::RuleProposed = "rule.proposed" => line(row(TURN)).by_scope(),
    Past::RuleAccepted = "rule.accepted" => line(row(TURN)).by_scope(),
    Past::RuleDeclined = "rule.declined" => line(row(TURN)).by_scope(),
    Past::RuleRetired = "rule.retired" => line(row(TURN)).by_scope(),
    Past::KnowledgeAsked = "knowledge.asked" => line(row(TURN)).by_scope(),
    Past::KnowledgeRefreshed = "knowledge.refreshed" => line(row(TURN)).by_scope(),
    Past::KnowledgePut = "knowledge.put" => line(row(TURN)).by_scope(),
    Past::CostRecorded = "cost.recorded" => line(row(NONE)).by_scope(),
    Past::FixDesigned = "fix.designed" => line(row(NONE)).by_scope(),
    Past::PolicyListed = "policy.listed" => line(row(NONE)).by_scope(),
    Past::PolicyAccepted = "policy.accepted" => line(row(TURN)).by_scope(),
    Past::ChecksInherited = "checks.inherited" => line(row(NONE)).by_scope(),
    Past::LinkChecked = "link.checked" => line(row(NONE)).by_scope(),
}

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
    let mut out = [row(NONE); LINES.len()];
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

/// Every event kind this version adds to the list: spaces, intents, sessions, rules, the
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
