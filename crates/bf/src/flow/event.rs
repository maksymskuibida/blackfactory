//! What the deciding function is given: the events of an intent, the acts of the human's word, the content and the
//! judge mode, all plain data. How they are read says [`super::decide`].

use super::fingerprint::Promise;

pub type Id = String;
pub type Fp = String;
/// The identity of a session or an agent.
pub type Who = String;
/// An entry of the open list or of the notes (a decision, an edit of the policy).
pub type EntryId = String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    Design,
    Look,
    Final,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JudgeMode {
    Normal,
    Strict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerdictKind {
    /// The record was wrong; the approved meaning is the same.
    Fix,
    /// The edit changes what was approved.
    Change,
}

/// One repository of the content: its commit and the hash of its files.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RepoContent {
    pub repo: String,
    pub commit: String,
    pub files_hash: String,
}

/// The content of a piece of work: every repository. `clean` says that the folder it was read from is a clean
/// checkout of exactly this content; it is not part of what the content is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub repos: Vec<RepoContent>,
    pub clean: bool,
}

impl Content {
    /// Whether two contents are the same files in the same repositories, in any order. The commit only says
    /// where the files were read: a new commit with the very same files, as one of the records alone, is the
    /// same content.
    pub fn same_as(&self, other: &Content) -> bool {
        fn files(c: &Content) -> Vec<(&str, &str)> {
            let mut all: Vec<(&str, &str)> = c
                .repos
                .iter()
                .map(|r| (r.repo.as_str(), r.files_hash.as_str()))
                .collect();
            all.sort_unstable();
            all
        }
        files(self) == files(other)
    }
}

/// A difference as it was shown: the promise, the fingerprint the human covered and the one it has now. Either is
/// `None` for an added or a removed promise. In an [`Ev::Listed`] the same one twice says that the difference shown
/// before is gone from the list. That line puts no text in front of the human.
pub type Shown = (Id, Option<Fp>, Option<Fp>);

/// What made a message a no to the page of a gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoWhy {
    /// It asks for a change to the page.
    Change,
    /// It holds its yes back with a word of refusal or of putting off.
    HeldBack,
    /// It is a question.
    Question,
    /// It came after a yes that was not recorded yet, and takes that yes back.
    TakenBack,
}

impl NoWhy {
    /// The word in the log and at the end of the keys of the strings.
    pub fn word(self) -> &'static str {
        match self {
            NoWhy::Change => "change",
            NoWhy::HeldBack => "held_back",
            NoWhy::Question => "question",
            NoWhy::TakenBack => "taken_back",
        }
    }

    pub fn of_word(word: &str) -> Option<NoWhy> {
        let all = [
            NoWhy::Change,
            NoWhy::HeldBack,
            NoWhy::Question,
            NoWhy::TakenBack,
        ];
        all.into_iter().find(|w| w.word() == word)
    }
}

/// What one turn of the human carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Approve the gate's snapshot, except the named promises.
    ApproveGate { gate: String, except: Vec<Id> },
    /// Say no to a gate, because the message asks for a change to its page. No yes from before it covers the gate or a change
    /// of one of its promises.
    TurnDown { gate: String, why: NoWhy },
    /// The build of what this design gate shows waits until the human says to build. It counts only while the gate is
    /// approved, and takes nothing from the approval.
    BuildWaits { gate: String },
    /// The human says to build what this design gate shows, so its build waits no more.
    Build { gate: String },
    /// Approve changes by id: the fingerprint the human covered, or `None` for a removal.
    ApproveChanges { items: Vec<(Id, Option<Fp>)> },
    /// The open list was seen. It means Keep for every entry that a list or a page had shown before the message
    /// and that the same word does not name for a redo.
    Seen,
    /// Keep these entries of the list as they are. It covers an entry that a list or a page had shown before the
    /// message as it is now, and one in `named`: the human's own words name it.
    Keep {
        entries: Vec<EntryId>,
        named: Vec<EntryId>,
    },
    /// Leave these entries on the list, though the same word approves the gate that showed them or says that the list was
    /// seen. It covers nothing.
    LeaveOpen { entries: Vec<EntryId> },
    /// Redo these entries of the list. An entry stays on the list as "redo asked" until the event
    /// [`Ev::Redone`] is recorded for it, and nothing else ends that, not a later Keep or Seen.
    Redo { entries: Vec<EntryId> },
    /// Take these changes back: the fingerprint each has now, or `None` for a removal. It covers nothing.
    RedoChanges { items: Vec<(Id, Option<Fp>)> },
    /// The human allows the judge to be less strict.
    LoosenMode,
    /// The human said in plain words that they are away (`on`) or back.
    SetAbsent { on: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyItem {
    pub id: Id,
    pub pass: bool,
    /// Every receipt the item names is sealed, ran on this content and ended well.
    pub receipts_ok: bool,
}

/// An event of the intent, in the order of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ev {
    GateOpened {
        gate: String,
        kind: GateKind,
        snapshot: Vec<(Id, Fp)>,
        /// The entries of the open list that the page of the gate showed.
        shown: Vec<EntryId>,
    },
    /// The link of the gate's page was recorded.
    PageLinked {
        gate: String,
    },
    /// Claude recorded that an entry the human asked to redo is redone. The entry is open again for the human.
    Redone {
        entry: EntryId,
    },
    /// The reminder "the human is back, show the list first" was handed to Claude for the ending of the absent
    /// flag in this turn of the human.
    ReminderGiven {
        turn: u64,
    },
    /// The prompt hook set (`on`) or released the absent flag on the human's own words in this turn. It does
    /// not use the turn up: a word of the same message is still recorded.
    Absent {
        on: bool,
        turn: u64,
    },
    /// The judge mode was set. Making it stricter always counts; making it less strict counts only when a
    /// human word allowed it and no earlier change has used the word.
    ModeSet {
        to: JudgeMode,
    },
    /// A message of the human came in here. The word that records it stands later in the log.
    Said {
        turn: u64,
    },
    /// These differences and these entries of the open list were put in front of the human, on the page of a gate
    /// or in a list.
    Listed {
        changes: Vec<Shown>,
        entries: Vec<EntryId>,
    },
    /// What stood in the checkout a final gate was opened from, read when the human's word for the gate is
    /// recorded. It stands before that word, names its turn and is about nothing else.
    Reread {
        turn: u64,
        gate: String,
        /// None when the checkout is gone or cannot be read.
        content: Option<Content>,
        set_hash: String,
    },
    /// One turn of the human. `human` is the answer of the existing check "is this the human's word".
    Word {
        turn: u64,
        human: bool,
        acts: Vec<Act>,
    },
    Verdict {
        id: Id,
        from: Fp,
        to: Fp,
        kind: VerdictKind,
        /// The token holder was a bound judge agent that was not the identity that asked.
        by_judge: bool,
    },
    /// A decision made without the human, important (it goes in front of the human) or a note.
    Decision {
        id: EntryId,
        important: bool,
    },
    /// What an entry asked is no question any more, and a note says why. It counts only where the reader of the log
    /// knows the entry to be one of those the engine settles.
    Settled {
        entry: EntryId,
    },
    /// The policy file was seen to differ; the human is told.
    PolicyEdited {
        id: EntryId,
    },
    CleanupAdded {
        key: String,
    },
    CleanupRemoved {
        key: String,
    },
    CleanupStays {
        key: String,
    },
    VerifyStarted {
        n: u64,
        asker: Who,
        content: Content,
        set_hash: String,
    },
    VerifyRecorded {
        n: u64,
        holder: Who,
        holds_token: bool,
        content: Content,
        set_hash: String,
        items: Vec<VerifyItem>,
    },
    /// A verification that was started is given up, with one sentence of why. It changes nothing for one that is
    /// recorded or was never started.
    VerifyAbandoned {
        n: u64,
        why: String,
    },
    /// From here to the next one the events lie in the part `part` of the log. They were written without knowing the
    /// parts in `hides` (each from the first to the last, both included), which a sync put before them. What stands
    /// before the first one of these lies in part zero and knows all that stands before it.
    Part {
        part: u64,
        hides: Vec<(u64, u64)>,
    },
}

/// Parts of the log, each range from its first to its last.
pub(super) type Ranges<'a> = &'a [(u64, u64)];

/// Whether a part lies in one of these ranges.
pub fn in_ranges(ranges: &[(u64, u64)], part: u64) -> bool {
    ranges.iter().any(|(a, b)| (*a..=*b).contains(&part))
}

/// The id of an abandoned verification on the list for the human.
pub fn abandoned_entry(n: u64) -> EntryId {
    format!("V-{n}")
}

/// All the data the function needs.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub events: &'a [Ev],
    /// The promises as they are now.
    pub promises: &'a [Promise],
    /// The content as it is now, read from the folder the command runs in.
    pub content: &'a Content,
    /// The mode the intent started in, before any `ModeSet` event.
    pub mode: JudgeMode,
}
