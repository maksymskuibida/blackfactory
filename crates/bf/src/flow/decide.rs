//! The one function that decides every fixed thing of the flow: the human's word, the promises and the
//! judge's verdicts, the final verification, the one design gate before the final gate, the list of what was
//! decided without the human, and cleanup.
//!
//! It reads no file, no clock and no network. Everything it needs is handed in as plain data ([`Input`]): the
//! events of the intent in order, the promises as they are now, the content as it is now, and the judge mode.
//! It answers with a [`Standing`] (what is true now) and, for one act that a command is about to take, an
//! [`Answer`] (yes, or the reasons for no). The commands gather the data, call it and act on its answer. No
//! rule of the fixed things lives anywhere else, and the checklist, the status and the pages show what the
//! same function says. The words a human reads are made from the typed [`Reason`]s by the commands.
//!
//! How the data is read, in short:
//! - A word counts only when it is the human's (the answer of the existing check, handed in as `human`). A word
//!   that is not the human's changes nothing, and a human turn counts once, whatever number of acts it carries.
//! - A gate is approved by a human word given after the gate was opened and its page link was recorded. The
//!   approval covers the snapshot as opened, except the promises the word names. A gate opened again under the
//!   same name starts over, and the approval covers its last snapshot.
//! - The approved set holds, for each promise id, the fingerprint that the human's word last covered.
//! - A difference is a promise that is not as approved: edited, added or removed. An edited one needs a verdict
//!   from the judge for exactly the pair of fingerprints (approved, now). A `fix` is kept as a note. A `change`,
//!   an added and a removed promise are open until the human's word covers them.
//! - Every line of the list for the human takes Keep or Redo. A change is kept by approving it. A Redo on an
//!   entry that is no change keeps it on the list as "redo asked" until the event "redone" is recorded for it,
//!   and then it is open for the human again. "Seen" means Keep for every entry the same word does not redo.
//!   The final gate does not open while a redo is asked.
//! - When a word of the human ends the absent flag and the open list is not empty, one reminder is due ("the
//!   human is back, show the list first") until the event "reminder given" is recorded for that turn.
//! - A word covers only what stood in front of the human when they spoke. The place of a message is where its
//!   [`Ev::Said`] stands, not where the word was recorded. "Seen" and Keep cover the
//!   entries that a list or a page had shown before it as they are now, Keep also those the human's words name, and a
//!   page those filed or redone before it was made. An
//!   approval of a gate needs a page linked before it, and an approval of a change by id needs that pair of texts to
//!   be the one of the promise that was shown last before it (by an [`Ev::Listed`] or by a page that
//!   was linked). A verdict of the judge shows nothing to the human.
//! - A Redo of a change stays with it ("redo asked") for that pair of texts, until the difference is gone.
//! - The judge mode `strict` makes every edit a change at once. A permission to make the judge less strict
//!   ends when the mode is set to strict, so it cannot be saved up for later.
//! - A verification counts only when it was recorded by the holder of its token, who is not the identity that
//!   asked for it, on the content it was started for. It is current while the content and the promise set are
//!   what it recorded, and the promise set is also the one it was started with: the verifier reads the promises
//!   of the start, so a promise edited before the record was never looked at. Such a record is kept, and it is
//!   not current.
//! - The newest verification is the one that was started last, so a pass of an earlier one that is recorded late
//!   never stands in for a later fail. While it is not recorded it is under way, and the final gate waits for it.
//!   A verification that is under way can be abandoned: it is on the list for the human, a record of it counts no
//!   more, and the one before it is the newest again.
//! - An approval of a final gate covers exactly what the page of the gate showed: the content and the promises of
//!   the verification that counted when the gate was opened. The command reads both again when it records the word
//!   ([`Ev::Reread`]). When they moved, cannot be read, or stand in a checkout that is not clean, the word covers the promises and the entries the page
//!   showed, and the gate does not count as approved ([`Outdated`]). What changes after the approval takes nothing
//!   back.
//! - A yes to a final gate that leaves something of its page out, that comes with a redo or was written or recorded
//!   while the human waited for one, or whose page showed an entry that was redone since, covers the rest, and the
//!   gate does not count as approved either.
//! - The final gate that was opened last decides whether the final gate is approved. Opened again, under the
//!   same name or another, it waits for the human again.
//! - Cleanup is a fixed thing: an intent is finished only when its final gate is approved and nothing on
//!   its cleanup list is left without the mark "stays". It is one function ([`cleanup_left`]) and one line of
//!   [`decide`], so it can be taken out in one place.
//! - A sync may put lines of another machine before lines written here ([`Ev::Part`]). The moved lines did not know
//!   them, so nothing in them covers, closes or settles what first appears there: a word approves no gate opened
//!   there, keeps no entry filed there, and does not loosen the judge or move the absent flag when that was set
//!   there. No moved verification counts when a verification was started, recorded or given up there. A final gate opened or
//!   approved in a moved line does not count when anything this function reads stands there ([`GateInfo::moved`],
//!   [`Outdated::elsewhere`]).

use super::fingerprint::{hash_pairs, promise_set_hash, Promise};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

/// What one turn of the human carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Approve the gate's snapshot, except the named promises.
    ApproveGate { gate: String, except: Vec<Id> },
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
type Ranges<'a> = &'a [(u64, u64)];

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

/// What a command is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Try {
    OpenGate(GateKind),
    StartVerify {
        asker: Who,
    },
    RecordVerify {
        n: u64,
        holder: Who,
        holds_token: bool,
        /// The content of the folder the caller records from.
        folder: Content,
    },
    AbandonVerify {
        n: u64,
    },
    SetMode {
        to: JudgeMode,
    },
}

/// Why an act gets a no. Each names what the command shows the human.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Edited promises with no verdict for the pair of texts.
    NeedsVerdict(Vec<Id>),
    /// No design gate of the intent was approved before.
    NoDesignGate,
    /// Changes the human's word has not covered.
    OpenChanges(Vec<Id>),
    NoVerification,
    /// The verification that was started last is neither recorded nor abandoned.
    VerificationUnderWay(u64),
    /// The newest verification is not on the content and the promises now.
    VerificationNotCurrent,
    /// The newest verification did not pass every promise with sealed receipts.
    VerificationNotPassing,
    /// The folder is not a clean checkout of the content.
    NotCleanCheckout,
    /// The caller does not hold the verifier token.
    NoToken,
    /// The caller is the identity that asked for the verification.
    SameIdentity,
    /// No verification of that number was started, or it was abandoned.
    UnknownStart,
    /// The folder is not the content the verification was started for.
    WrongContent,
    /// Making the judge less strict needs the human's word.
    LoosenNeedsHumanWord,
    /// The human asked to redo these entries and they are not recorded redone.
    RedoAsked(Vec<EntryId>),
    /// The verifier token of that verification was used already.
    AlreadyRecorded,
    /// A sync joined that verification with another one of the other machine, so it does not count.
    JoinedAway,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No(Vec<Reason>),
}

impl Answer {
    pub fn is_yes(&self) -> bool {
        matches!(self, Answer::Yes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Edited,
    Added,
    Removed,
}

/// A change that is open until the human's word covers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenChange {
    pub id: Id,
    pub kind: ChangeKind,
    /// The fingerprint the human's word covered (none for an added promise).
    pub approved: Option<Fp>,
    /// The fingerprint now (none for a removed promise).
    pub now: Option<Fp>,
    /// This pair of texts was shown, so a message after that can approve it by id.
    pub listed: bool,
    /// The human asked to take this change back.
    pub redo: bool,
}

/// A change that the human's word covered: the text it covered before and the one it covers since. An edit
/// the judge called a fix is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptChange {
    pub id: Id,
    /// None for a promise that was added.
    pub from: Option<Fp>,
    /// None for a promise whose removal was approved.
    pub to: Option<Fp>,
}

/// An entry of the open list: what the human has not covered yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Change(Id),
    Entry(EntryId),
    /// The human asked to redo it and it is not recorded redone yet.
    Redo(EntryId),
}

/// The reminder that the human is back and the list is to be shown first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    pub turn: u64,
}

/// An entry of the notes, shown behind a fold with its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Fix { id: Id, from: Fp, to: Fp },
    Decision(EntryId),
}

/// The newest verification that is recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifState {
    pub n: u64,
    pub holder: Who,
    pub asker: Who,
    /// The content is what it recorded, and the promise set is what it was started with and what it recorded.
    pub current: bool,
    /// It names exactly one passing item with sealed receipts for every promise now.
    pub passing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateInfo {
    pub name: String,
    pub kind: GateKind,
    pub page_linked: bool,
    pub approved: bool,
    /// The human's word for a final gate came, and the gate does not count as approved.
    pub outdated: Option<Outdated>,
    /// A final gate whose opening does not count: a sync put lines of another machine before it. It has to be opened
    /// again.
    pub moved: bool,
}

impl GateInfo {
    /// Whether the gate is open: it still waits for its page or for the human's word. One that has the word and does
    /// not count, or whose opening counts no more, waits for a new opening.
    pub fn is_open(&self) -> bool {
        !self.approved && self.outdated.is_none() && !self.moved
    }
}

/// Why the human's word for a final gate does not count: what differs from its page, and what the word holds back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outdated {
    /// The files are others.
    pub content: bool,
    /// The checkout is not clean: its files are not those of the commit it stands on, so what the word is about is in
    /// no commit, also when the files are the ones the page showed.
    pub unclean: bool,
    /// The promises are others.
    pub promises: bool,
    /// The content could not be read, so it could not be compared.
    pub unread: bool,
    /// Nothing was read for this word: the engine that recorded it did not look again.
    pub older: bool,
    /// The newest verification is not a recorded, passing one of what the page showed.
    pub verification: bool,
    /// What the word leaves out by name.
    pub left_out: Vec<Id>,
    /// Promises of the page of which the human was shown another text after the page.
    pub newer: Vec<Id>,
    /// Entries of the page that were filed anew or redone after the page was made.
    pub changed: Vec<EntryId>,
    /// The word asks for a redo, or the human waited for one when the message was written or recorded.
    pub redo: bool,
    /// A sync put lines of another machine before the word or before the opening of the gate.
    pub elsewhere: bool,
}

impl Standing {
    /// Whether the final gate that was opened last has the human's word and does not count, and why.
    pub fn final_outdated(&self) -> Option<(&str, &Outdated)> {
        let name = self.final_gate.as_deref()?;
        let gate = self.gates.iter().find(|g| g.name == name)?;
        Some((name, gate.outdated.as_ref()?))
    }
}

impl Outdated {
    /// Whether what is there has to be verified again before the gate can be opened again.
    pub fn verify_again(&self) -> bool {
        self.content || self.promises || self.unread || self.verification
    }

    fn any(&self) -> bool {
        self.content
            || self.unclean
            || self.promises
            || self.unread
            || self.older
            || self.verification
            || !self.left_out.is_empty()
            || !self.newer.is_empty()
            || !self.changed.is_empty()
            || self.redo
            || self.elsewhere
    }
}

/// What is true now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub design_approved: bool,
    /// The final gate that was opened last is approved.
    pub final_approved: bool,
    /// The name of the final gate that was opened last.
    pub final_gate: Option<String>,
    pub absent: bool,
    /// The mode in force: the start mode with every `ModeSet` that counted.
    pub mode: JudgeMode,
    /// A human word allowed a looser judge and no change has used it.
    pub loosen_allowed: bool,
    pub gates: Vec<GateInfo>,
    /// The approved set: for each promise id, the fingerprint that the human's word last covered.
    pub approved: BTreeMap<Id, Fp>,
    /// Edited promises with no verdict for the pair of fingerprints (never in strict mode).
    pub needs_verdict: Vec<Id>,
    pub open_changes: Vec<OpenChange>,
    /// The promises whose difference was shown last and is not on the list any more, each with its text now twice.
    pub shown_gone: Vec<Shown>,
    /// Every change the human's word covered, in the order of the words.
    pub kept_changes: Vec<KeptChange>,
    pub open_list: Vec<Open>,
    /// The entries of the open list that no list and no page has shown as they are now. The next list says it
    /// shows them.
    pub unshown: Vec<EntryId>,
    /// Entries the human asked to redo that are not recorded redone, in the order of the list.
    pub redo_asked: Vec<EntryId>,
    /// One reminder is due: the human's word ended the absent flag, the open list is not empty and the
    /// reminder was not handed over yet. It carries the turn of that word.
    /// The list is the one as it stands when this standing is read, not as it stood at the word. If it has
    /// emptied since, no reminder is due.
    pub reminder: Option<Reminder>,
    /// The turn of the word that ended the absent flag, while its reminder was not handed over, whatever is on
    /// the list. Lines the function never sees can make the reminder due too.
    pub back: Option<u64>,
    pub notes: Vec<Note>,
    pub verification: Option<VerifState>,
    /// The number of the verification that was started last, while it is neither recorded nor abandoned.
    pub under_way: Option<u64>,
    /// The verifications that count no more because a sync joined them with one of another machine. Each is to be
    /// started again or abandoned.
    pub joined_away: Vec<u64>,
    /// The verifications that were abandoned, with why, in the order they were given up.
    pub abandoned: Vec<(u64, String)>,
    pub cleanup_left: Vec<String>,
    pub cleanup_stays: Vec<String>,
    pub finished: bool,
}

// ---- the fold ----

struct GateState {
    kind: GateKind,
    /// For a final gate: the verification that counted when it was opened, which its page showed.
    showed: Option<Recorded>,
    outdated: Option<Outdated>,
    snapshot: Vec<(Id, Fp)>,
    shown: Vec<EntryId>,
    /// Where the opening stands in the events: the page shows what was there then.
    opened: usize,
    /// Where the links of the page stand in the events. There is a second one only when the first was not known to
    /// whoever recorded it.
    linked: Vec<usize>,
    /// See [`GateInfo::moved`].
    moved: bool,
    approved: bool,
}

struct Start {
    asker: Who,
    content: Content,
    set_hash: String,
}

#[derive(Clone)]
struct Recorded {
    n: u64,
    holder: Who,
    asker: Who,
    content: Content,
    /// The promise set the verifier was given at the start.
    started_hash: String,
    /// The promise set at the record.
    set_hash: String,
    items: Vec<VerifyItem>,
}

impl Recorded {
    /// Whether two records of one verification hold the same result for the same promises.
    fn says_the_same(&self, other: &Recorded) -> bool {
        let results = |r: &Recorded| {
            let mut all: Vec<(Id, bool)> = r
                .items
                .iter()
                .map(|i| (i.id.clone(), i.pass && i.receipts_ok))
                .collect();
            all.sort();
            all
        };
        self.set_hash == other.set_hash && results(self) == results(other)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cleanup {
    Left,
    Gone,
    Stays,
}

/// File an entry on the open list. An entry id used again counts as a new entry: a note becomes important
/// when the same id is filed as important, and an earlier cover of the id no longer holds.
fn file_entry(
    entries: &mut Vec<(EntryId, bool)>,
    covered: &mut HashSet<EntryId>,
    id: &str,
    important: bool,
) {
    match entries.iter_mut().find(|(e, _)| e == id) {
        None => entries.push((id.to_string(), important)),
        Some((_, imp)) => {
            if important {
                *imp = true;
                covered.remove(id);
            }
        }
    }
}

/// The parts of the log the events lie in, as far as they were read.
#[derive(Default)]
struct Parts<'a> {
    /// The part of each event, by its place. A [`Ev::Part`] itself lies in none.
    of: Vec<Option<u64>>,
    part: u64,
    hides: &'a [(u64, u64)],
}

impl Parts<'_> {
    /// Whether the event at this place lies in one of the ranges.
    fn within(&self, ranges: &[(u64, u64)], at: usize) -> bool {
        !ranges.is_empty() && self.of[at].is_some_and(|part| in_ranges(ranges, part))
    }

    /// Whether the event that is read now did not know the one at this place.
    fn hidden(&self, at: usize) -> bool {
        self.within(self.hides, at)
    }

    /// Whether any event at all lies in the ranges.
    fn any_in(&self, ranges: &[(u64, u64)]) -> bool {
        !ranges.is_empty() && self.of.iter().flatten().any(|p| in_ranges(ranges, *p))
    }
}

/// The standing the events leave, against the promises and the content now.
pub fn decide(input: &Input) -> Standing {
    let mut approved: BTreeMap<Id, Fp> = BTreeMap::new();
    let mut gates: Vec<(String, GateState)> = Vec::new();
    let mut turns: HashSet<u64> = HashSet::new();
    let mut entries: Vec<(EntryId, bool)> = Vec::new();
    let mut covered: HashSet<EntryId> = HashSet::new();
    let mut verdicts: Vec<(Id, Fp, Fp, VerdictKind)> = Vec::new();
    let mut cleanup: BTreeMap<String, Cleanup> = BTreeMap::new();
    let mut starts: HashMap<u64, Start> = HashMap::new();
    // The verifications in the order they were started, without the abandoned ones, and their valid records.
    let mut order: Vec<u64> = Vec::new();
    let mut records: HashMap<u64, Recorded> = HashMap::new();
    let mut abandoned: Vec<(u64, String)> = Vec::new();
    // What was read for the word of a turn, for one gate.
    let mut reread: HashMap<(u64, &str), Read> = HashMap::new();
    let (mut design_approved, mut absent) = (false, false);
    // The name of the gate that was opened last as a final gate.
    let mut last_final: Option<String> = None;
    let mut mode = input.mode;
    let mut loosen_allowed = false;
    // Before the first approval of a gate there is no baseline, so there are no differences.
    let mut approved_once = false;
    let mut redo: BTreeSet<EntryId> = BTreeSet::new();
    // Every redo the human asked for: where, and where it was recorded done.
    let mut waited: Vec<(EntryId, usize, Option<usize>)> = Vec::new();
    let mut kept_changes: Vec<KeptChange> = Vec::new();
    // The turn of the latest word that ended the absent flag and whose reminder is not handed over.
    let mut ended: Option<u64> = None;
    // Where each message of the human stands, where each entry was last filed, for each promise the
    // differences shown in order, and the changes the human asked to take back.
    let mut said: HashMap<u64, (usize, Ranges)> = HashMap::new();
    let mut filed: HashMap<EntryId, usize> = HashMap::new();
    // A place without a difference says that the one before it is gone from the list.
    let mut shown_last: HashMap<Id, Vec<(usize, Option<Shown>)>> = HashMap::new();
    // Where each entry, as it was filed or redone last, was put in front of the human.
    let mut entry_shown: HashMap<EntryId, Vec<usize>> = HashMap::new();
    let mut taken_back: HashSet<Shown> = HashSet::new();

    // What a moved event did not know: the parts of the log, where the mode, the absent flag, a verification, a redo
    // and a cleanup entry were set, and the verifications that a join took away.
    let mut parts = Parts::default();
    let (mut mode_at, mut absent_at): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut verify_at: Vec<usize> = Vec::new();
    let mut record_at: HashMap<u64, usize> = HashMap::new();
    let mut redo_at: HashMap<EntryId, usize> = HashMap::new();
    let mut cleanup_at: HashMap<&String, usize> = HashMap::new();
    let mut joined_away: BTreeSet<u64> = BTreeSet::new();
    let mut given_up_moved: BTreeSet<u64> = BTreeSet::new();

    for (at, ev) in input.events.iter().enumerate() {
        if let Ev::Part { part, hides } = ev {
            (parts.part, parts.hides) = (*part, hides);
            parts.of.push(None);
            continue;
        }
        parts.of.push(Some(parts.part));
        match ev {
            Ev::Part { .. } => {}
            Ev::GateOpened {
                gate,
                kind,
                snapshot,
                shown,
            } => {
                // Only entries that exist when the gate opens can have been shown by it.
                let shown: Vec<EntryId> = shown
                    .iter()
                    .filter(|e| entries.iter().any(|(x, _)| x == *e))
                    .filter(|e| !filed.get(*e).is_some_and(|f| parts.hidden(*f)))
                    .cloned()
                    .collect();
                let state = GateState {
                    kind: *kind,
                    showed: newest_of(&order, &records)
                        .filter(|_| *kind == GateKind::Final)
                        .cloned(),
                    outdated: None,
                    snapshot: snapshot.clone(),
                    shown,
                    opened: at,
                    linked: Vec::new(),
                    moved: *kind == GateKind::Final && parts.any_in(parts.hides),
                    approved: false,
                };
                if *kind == GateKind::Final {
                    last_final = Some(gate.clone());
                }
                match gates.iter_mut().find(|(n, _)| n == gate) {
                    Some((_, g)) => *g = state,
                    None => gates.push((gate.clone(), state)),
                }
            }
            Ev::PageLinked { gate } => {
                if let Some((_, g)) = gates.iter_mut().find(|(n, _)| n == gate) {
                    let known = g.linked.iter().any(|l| !parts.hidden(*l));
                    if !known && !parts.hidden(g.opened) {
                        g.linked.push(at);
                        // From here the page shows the text of each of its promises, so one the human leaves out
                        // of the approval can be approved by id later.
                        for (id, fp) in &g.snapshot {
                            let pair = (id.clone(), approved.get(id).cloned(), Some(fp.clone()));
                            shown_last
                                .entry(id.clone())
                                .or_default()
                                .push((at, Some(pair)));
                        }
                        for e in g.shown.iter().filter(|e| {
                            let of = filed.get(*e);
                            of < Some(&g.opened) && !of.is_some_and(|f| parts.hidden(*f))
                        }) {
                            entry_shown.entry(e.clone()).or_default().push(at);
                        }
                    }
                }
            }
            Ev::ModeSet { to } => {
                let looser = mode == JudgeMode::Strict && *to == JudgeMode::Normal;
                if !looser {
                    mode = *to;
                } else if loosen_allowed && !mode_at.iter().any(|a| parts.hidden(*a)) {
                    mode = *to;
                    loosen_allowed = false;
                }
                mode_at.push(at);
                if *to == JudgeMode::Strict {
                    loosen_allowed = false;
                }
            }
            Ev::Absent { on, turn } => {
                let knew = !absent_at.iter().any(|a| parts.hidden(*a));
                absent_at.push(at);
                if !knew {
                    continue;
                }
                if absent && !*on {
                    ended = Some(*turn);
                }
                absent = *on;
            }
            Ev::Said { turn } => {
                said.entry(*turn).or_insert((at, parts.hides));
            }
            Ev::Listed {
                changes,
                entries: listed,
            } => {
                let known = |e: &&EntryId| filed.get(*e).is_some_and(|f| !parts.hidden(*f));
                for e in listed.iter().filter(known) {
                    entry_shown.entry(e.clone()).or_default().push(at);
                }
                for c in changes {
                    let of = shown_last.entry(c.0.clone()).or_default();
                    of.push((at, (c.1 != c.2).then(|| c.clone())));
                }
            }
            Ev::Reread {
                turn,
                gate,
                content,
                set_hash,
            } => {
                let read = Read {
                    content: content.as_ref(),
                    set_hash,
                };
                reread.insert((*turn, gate), read);
            }
            Ev::Word { turn, human, acts } => {
                if !*human || !turns.insert(*turn) {
                    continue;
                }
                // What the human could answer to is what stood before the message.
                let (spoken, unknown) = said.get(turn).copied().unwrap_or((at, &[]));
                // Nor what a sync put before the message or before the line that records it.
                let unknown = [unknown, parts.hides].concat();
                let hidden = |a: usize| parts.within(&unknown, a);
                let stood = |a: usize| a < spoken && !hidden(a);
                let before = |id: &EntryId| filed.get(id).is_some_and(|f| stood(*f));
                let seen = |id: &&EntryId| {
                    let shown = entry_shown.get(*id);
                    before(id) && shown.is_some_and(|s| s.iter().any(|s| stood(*s)))
                };
                // A gate approved in the same word moves what a change is compared with. The human saw the change
                // against what was approved before the word.
                let base = approved.clone();
                // A change to be taken back is left out of the gate that the same word approves.
                let redone: HashSet<&Id> = acts
                    .iter()
                    .filter_map(|a| match a {
                        Act::RedoChanges { items } => Some(items.iter().map(|(id, _)| id)),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                let left_open: Vec<&EntryId> = acts
                    .iter()
                    .filter_map(|a| match a {
                        Act::LeaveOpen { entries } => Some(entries),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                let asks_redo = acts.iter().any(|a| match a {
                    Act::RedoChanges { items } => !items.is_empty(),
                    Act::Redo { entries } => !entries.is_empty(),
                    _ => false,
                });
                for act in acts {
                    match act {
                        Act::ApproveGate { gate, except } => {
                            let Some((_, g)) = gates.iter_mut().find(|(n, _)| n == gate) else {
                                continue;
                            };
                            if !g.linked.iter().any(|l| stood(*l)) || hidden(g.opened) || g.approved
                            {
                                continue;
                            }
                            // A final gate is approved only when a design gate was approved before it and a
                            // verification that counts exists (the commands refuse to open it otherwise).
                            if g.kind == GateKind::Final
                                && !(design_approved && !records.is_empty())
                            {
                                continue;
                            }
                            let mut newer_texts = Vec::new();
                            for (id, fp) in &g.snapshot {
                                // The human was shown another text of it after the page: the yes is not about the
                                // one on the page. A text that nobody was shown takes no such place, so a line that
                                // only says that a difference is gone is passed over.
                                let shown = shown_last.get(id).and_then(|v| {
                                    let mut texts = v.iter().rev().filter(|(s, _)| stood(*s));
                                    texts.find_map(|(_, shown)| shown.as_ref())
                                });
                                let newer = shown.is_some_and(|(_, _, to)| to.as_ref() != Some(fp));
                                if newer && !except.contains(id) {
                                    newer_texts.push(id.clone());
                                }
                                if except.contains(id) || redone.contains(id) || newer {
                                    continue;
                                }
                                let from = approved.insert(id.clone(), fp.clone());
                                // The first approval is the baseline: nothing changed against it.
                                if approved_once && from.as_ref() != Some(fp) {
                                    let is_fix = mode == JudgeMode::Normal
                                        && from.as_ref().is_some_and(|f| {
                                            verdict_of(&verdicts, id, f, fp)
                                                == Some(VerdictKind::Fix)
                                        });
                                    if !is_fix {
                                        kept_changes.push(KeptChange {
                                            id: id.clone(),
                                            from,
                                            to: Some(fp.clone()),
                                        });
                                    }
                                }
                            }
                            approved_once = true;
                            g.outdated = match g.kind {
                                GateKind::Final => {
                                    let read = reread.get(&(*turn, gate.as_str()));
                                    let newest = newest_of(&order, &records);
                                    let differs = Outdated {
                                        left_out: except
                                            .iter()
                                            .chain(left_open.iter().copied())
                                            .cloned()
                                            .collect(),
                                        newer: newer_texts,
                                        changed: g
                                            .shown
                                            .iter()
                                            .filter(|e| filed.get(*e) >= Some(&g.opened))
                                            .cloned()
                                            .collect(),
                                        redo: asks_redo
                                            || waited.iter().any(|(_, asked, done)| {
                                                *asked < at && done.is_none_or(|d| d > spoken)
                                            }),
                                        elsewhere: g.moved || parts.any_in(&unknown),
                                        ..outdated(g, read, newest)
                                    };
                                    differs.any().then_some(differs)
                                }
                                _ => None,
                            };
                            g.approved = g.outdated.is_none();
                            // An entry that was redone after the page was made is another one than it showed, and so
                            // is one that a sync put before the page or the word.
                            let of_page = g.shown.iter().filter(|e| {
                                let at = filed.get(*e);
                                let known = at < Some(&g.opened) && !at.is_some_and(|f| hidden(*f));
                                known && !left_open.contains(e)
                            });
                            covered.extend(of_page.cloned());
                            if g.kind == GateKind::Design {
                                design_approved = true;
                            }
                        }
                        Act::ApproveChanges { items } => {
                            for (id, fp) in items {
                                // Only the pair of texts shown last before the message: words about a newer
                                // text do not cover an older one that is put back, nor words from before a
                                // difference was gone the one that returns.
                                let last = shown_last
                                    .get(id)
                                    .and_then(|v| v.iter().rev().find(|(s, _)| stood(*s)))
                                    .and_then(|(_, shown)| shown.as_ref());
                                let answers = last.is_some_and(|(_, from, to)| {
                                    let from = from.as_ref();
                                    to == fp && (from == base.get(id) || from == approved.get(id))
                                });
                                if !answers {
                                    continue;
                                }
                                let from = match fp {
                                    Some(fp) => approved.insert(id.clone(), fp.clone()),
                                    None => approved.remove(id),
                                };
                                if approved_once && from != *fp {
                                    kept_changes.push(KeptChange {
                                        id: id.clone(),
                                        from,
                                        to: fp.clone(),
                                    });
                                }
                            }
                        }
                        Act::RedoChanges { items } => {
                            for (id, fp) in items {
                                let was = approved.get(id).cloned();
                                taken_back.insert((id.clone(), was, fp.clone()));
                            }
                        }
                        // A redo asked ends any cover, so a cover given for an entry the human asks to redo
                        // (in this word or before) never shows: the entry is on the list as "redo asked".
                        Act::Seen => {
                            let all = entries.iter().map(|(e, _)| e).filter(seen);
                            covered.extend(all.filter(|e| !left_open.contains(e)).cloned())
                        }
                        Act::Keep {
                            entries: ids,
                            named,
                        } => covered.extend(
                            ids.iter()
                                .filter(|id| seen(id) || (named.contains(id) && before(id)))
                                .cloned(),
                        ),
                        Act::Redo { entries: ids } => {
                            for id in ids {
                                if entries.iter().any(|(e, imp)| e == id && *imp) {
                                    if redo.insert(id.clone()) {
                                        waited.push((id.clone(), at, None));
                                    }
                                    redo_at.insert(id.clone(), at);
                                    covered.remove(id);
                                }
                            }
                        }
                        Act::LeaveOpen { .. } => {}
                        Act::LoosenMode => {
                            // Words that the human wrote before the mode was set are about something else.
                            loosen_allowed |= mode_at.iter().all(|a| stood(*a));
                        }
                        Act::SetAbsent { on } => {
                            // So are words written before the flag was moved last.
                            let after = absent_at.iter().all(|a| *a == at || stood(*a));
                            absent_at.push(at);
                            if !after {
                                continue;
                            }
                            if absent && !*on {
                                ended = Some(*turn);
                            }
                            absent = *on;
                        }
                    }
                }
            }
            Ev::Verdict {
                id,
                from,
                to,
                kind,
                by_judge,
            } => {
                if *by_judge {
                    verdicts.push((id.clone(), from.clone(), to.clone(), *kind));
                }
            }
            Ev::Redone { entry } => {
                // A redo that was asked elsewhere meanwhile is another one.
                let another = redo_at.get(entry).is_some_and(|a| parts.hidden(*a));
                if !another && redo.remove(entry) {
                    for w in waited.iter_mut().filter(|w| &w.0 == entry) {
                        w.2.get_or_insert(at);
                    }
                    covered.remove(entry);
                    filed.insert(entry.clone(), at);
                    entry_shown.remove(entry);
                }
            }
            Ev::ReminderGiven { turn } => {
                if ended == Some(*turn) {
                    ended = None;
                }
            }
            Ev::Decision { id, important } => {
                filed.insert(id.clone(), at);
                entry_shown.remove(id);
                file_entry(&mut entries, &mut covered, id, *important)
            }
            Ev::PolicyEdited { id } => {
                filed.insert(id.clone(), at);
                entry_shown.remove(id);
                file_entry(&mut entries, &mut covered, id, true)
            }
            Ev::CleanupAdded { key } => {
                cleanup.insert(key.clone(), Cleanup::Left);
                cleanup_at.insert(key, at);
            }
            Ev::CleanupRemoved { key } => {
                if !cleanup_at.get(key).is_some_and(|a| parts.hidden(*a)) {
                    cleanup.insert(key.clone(), Cleanup::Gone);
                }
            }
            Ev::CleanupStays { key } => {
                if !cleanup_at.get(key).is_some_and(|a| parts.hidden(*a)) {
                    cleanup.insert(key.clone(), Cleanup::Stays);
                }
            }
            Ev::VerifyStarted {
                n,
                asker,
                content,
                set_hash,
            } => {
                if verify_at.iter().any(|a| parts.hidden(*a)) {
                    joined_away.insert(*n);
                }
                verify_at.push(at);
                starts.entry(*n).or_insert_with(|| {
                    order.push(*n);
                    Start {
                        asker: asker.clone(),
                        content: content.clone(),
                        set_hash: set_hash.clone(),
                    }
                });
            }
            Ev::VerifyRecorded {
                n,
                holder,
                holds_token,
                content,
                set_hash,
                items,
            } => {
                let elsewhere = verify_at.iter().any(|a| parts.hidden(*a));
                verify_at.push(at);
                let Some(start) = starts.get(n) else { continue };
                if !*holds_token || *holder == start.asker || !content.same_as(&start.content) {
                    continue;
                }
                // An abandoned verification takes no record.
                if !order.contains(n) {
                    continue;
                }
                let record = Recorded {
                    n: *n,
                    holder: holder.clone(),
                    asker: start.asker.clone(),
                    content: content.clone(),
                    started_hash: start.set_hash.clone(),
                    set_hash: set_hash.clone(),
                    items: items.clone(),
                };
                if elsewhere {
                    // The same verification recorded on both sides counts when the two say the same.
                    let theirs = record_at.get(n).is_some_and(|a| parts.hidden(*a));
                    if theirs && !records.get(n).is_some_and(|r| r.says_the_same(&record)) {
                        records.remove(n);
                    }
                    if !records.contains_key(n) {
                        joined_away.insert(*n);
                    }
                    continue;
                }
                if joined_away.contains(n) {
                    continue;
                }
                // The token is single use: only the first valid record of a verification counts.
                record_at.entry(*n).or_insert(at);
                records.entry(*n).or_insert(record);
            }
            Ev::VerifyAbandoned { n, why } => {
                let elsewhere = verify_at.iter().any(|a| parts.hidden(*a));
                verify_at.push(at);
                if !order.contains(n) || records.contains_key(n) {
                    continue;
                }
                // Given up here without knowing what the other machine did: an earlier one must not come to count by
                // that alone, however often it is given up. One that was started here was never known there.
                if elsewhere && (joined_away.insert(*n) || given_up_moved.contains(n)) {
                    given_up_moved.insert(*n);
                    continue;
                }
                order.retain(|m| m != n);
                joined_away.remove(n);
                abandoned.push((*n, why.clone()));
                let id = abandoned_entry(*n);
                filed.insert(id.clone(), at);
                entry_shown.remove(&id);
                file_entry(&mut entries, &mut covered, &id, true);
            }
        }
    }

    // The differences between the promises now and the approved set.
    let mut needs_verdict = Vec::new();
    let mut open_changes = Vec::new();
    let mut fixes: Vec<Note> = Vec::new();
    let change = |id: &str, kind: ChangeKind, approved: Option<Fp>, now: Option<Fp>| {
        let pair = (id.to_string(), approved, now);
        OpenChange {
            kind,
            listed: shown_last
                .get(id)
                .and_then(|v| v.last())
                .is_some_and(|(_, p)| p.as_ref() == Some(&pair)),
            redo: taken_back.contains(&pair),
            id: pair.0,
            approved: pair.1,
            now: pair.2,
        }
    };
    let now: BTreeMap<&str, &str> = input
        .promises
        .iter()
        .map(|p| (p.id.as_str(), p.fp.as_str()))
        .collect();
    for (id, fp) in &now {
        if !approved_once {
            break;
        }
        match approved.get(*id) {
            None => open_changes.push(change(id, ChangeKind::Added, None, Some((*fp).to_string()))),
            Some(a) if a == fp => {}
            Some(a) => {
                // The latest verdict for exactly this pair of fingerprints counts.
                let verdict = verdict_of(&verdicts, id, a, fp);
                // Fixes stay as notes below even when strict mode treats the edit as a change.
                let verdict = match mode {
                    JudgeMode::Strict => Some(VerdictKind::Change),
                    JudgeMode::Normal => verdict,
                };
                match verdict {
                    Some(VerdictKind::Fix) => {}
                    Some(VerdictKind::Change) => open_changes.push(change(
                        id,
                        ChangeKind::Edited,
                        Some(a.clone()),
                        Some((*fp).to_string()),
                    )),
                    None => needs_verdict.push((*id).to_string()),
                }
            }
        }
    }
    for (id, a) in &approved {
        if !approved_once {
            break;
        }
        if !now.contains_key(id.as_str()) {
            open_changes.push(change(id, ChangeKind::Removed, Some(a.clone()), None));
        }
    }

    // A difference that was shown last and that a list shows no more, because the text moved on or the approved one
    // is back. The next list says so, or older words on that difference would cover it when it returns.
    let mut shown_gone: Vec<Shown> = shown_last
        .iter()
        .filter(|(id, _)| approved_once && !open_changes.iter().any(|c| &c.id == *id))
        .filter_map(|(id, pairs)| {
            let (_, from, to) = pairs.last()?.1.as_ref()?;
            let now = now.get(id.as_str()).map(|fp| (*fp).to_string());
            (from != to && now != *to).then(|| (id.clone(), now.clone(), now))
        })
        .collect();
    shown_gone.sort();

    // Every fix is kept as a note, once for each pair of texts.
    let mut seen_fix: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
    for (id, from, to, kind) in &verdicts {
        if *kind == VerdictKind::Fix && seen_fix.insert((id, from, to)) {
            fixes.push(Note::Fix {
                id: id.clone(),
                from: from.clone(),
                to: to.clone(),
            });
        }
    }

    let mut open_list: Vec<Open> = open_changes
        .iter()
        .map(|c| Open::Change(c.id.clone()))
        .collect();
    let mut notes = fixes;
    let mut redo_asked: Vec<EntryId> = Vec::new();
    let mut unshown: Vec<EntryId> = Vec::new();
    for (e, important) in &entries {
        if *important {
            if redo.contains(e) {
                open_list.push(Open::Redo(e.clone()));
                redo_asked.push(e.clone());
            } else if !covered.contains(e) {
                open_list.push(Open::Entry(e.clone()));
                if !entry_shown.contains_key(e) {
                    unshown.push(e.clone());
                }
            }
        } else {
            notes.push(Note::Decision(e.clone()));
        }
    }

    let under_way = order.last().copied().filter(|n| !records.contains_key(n));
    let last_recorded = order.iter().rev().find_map(|n| records.remove(n));
    let verification = last_recorded.map(|r| {
        let set_now = promise_set_hash(input.promises);
        let current =
            r.content.same_as(input.content) && r.started_hash == set_now && r.set_hash == set_now;
        let ids: Vec<&str> = input.promises.iter().map(|p| p.id.as_str()).collect();
        let passing = passes(&r.items, &ids);
        VerifState {
            n: r.n,
            holder: r.holder,
            asker: r.asker,
            current,
            passing,
        }
    });

    let left = cleanup_left(&cleanup);
    let stays: Vec<String> = cleanup
        .iter()
        .filter(|(_, c)| **c == Cleanup::Stays)
        .map(|(k, _)| k.clone())
        .collect();
    let final_approved = last_final.as_ref().is_some_and(|name| {
        gates
            .iter()
            .any(|(n, g)| n == name && g.kind == GateKind::Final && g.approved)
    });
    let finished = final_approved && left.is_empty();

    Standing {
        design_approved,
        final_approved,
        final_gate: last_final,
        absent,
        mode,
        loosen_allowed,
        gates: gates
            .iter()
            .map(|(name, g)| GateInfo {
                name: name.clone(),
                kind: g.kind,
                page_linked: !g.linked.is_empty(),
                approved: g.approved,
                outdated: g.outdated.clone(),
                moved: g.moved,
            })
            .collect(),
        approved,
        needs_verdict,
        open_changes,
        shown_gone,
        back: ended,
        kept_changes,
        reminder: ended
            .filter(|_| !open_list.is_empty())
            .map(|turn| Reminder { turn }),
        open_list,
        unshown,
        redo_asked,
        notes,
        verification,
        under_way,
        joined_away: joined_away.into_iter().collect(),
        abandoned,
        cleanup_left: left,
        cleanup_stays: stays,
        finished,
    }
}

/// The latest verdict for exactly this pair of fingerprints.
fn verdict_of(
    verdicts: &[(Id, Fp, Fp, VerdictKind)],
    id: &str,
    from: &str,
    to: &str,
) -> Option<VerdictKind> {
    verdicts
        .iter()
        .rev()
        .find(|(i, f, t, _)| i == id && f == from && t == to)
        .map(|v| v.3)
}

/// What is left to clean up: every entry added and neither taken off nor marked "stays". The last
/// word about a key counts.
fn cleanup_left(state: &BTreeMap<String, Cleanup>) -> Vec<String> {
    state
        .iter()
        .filter(|(_, c)| **c == Cleanup::Left)
        .map(|(k, _)| k.clone())
        .collect()
}

/// The verification that was started last, when it is recorded.
fn newest_of<'a>(order: &[u64], records: &'a HashMap<u64, Recorded>) -> Option<&'a Recorded> {
    order.last().and_then(|n| records.get(n))
}

/// What was read when a word for a final gate was recorded.
struct Read<'a> {
    content: Option<&'a Content>,
    set_hash: &'a str,
}

/// What differs between the page of a final gate and what was read for the word that approves it. `newest` is
/// the verification that counts at the word.
fn outdated(g: &GateState, read: Option<&Read>, newest: Option<&Recorded>) -> Outdated {
    let pairs: Vec<(&str, &str)> = g
        .snapshot
        .iter()
        .map(|(id, fp)| (id.as_str(), fp.as_str()))
        .collect();
    let ids: Vec<&str> = pairs.iter().map(|(id, _)| *id).collect();
    let page_set = hash_pairs(&pairs);
    let content = read.and_then(|r| r.content);
    // A verification of exactly the page: its promises at the start and at the record, all passing, and the content.
    let of_page = |r: &Recorded| {
        r.started_hash == page_set && r.set_hash == page_set && passes(&r.items, &ids)
    };
    let showed = g.showed.as_ref();
    Outdated {
        content: matches!((content, showed), (Some(c), Some(r)) if !c.same_as(&r.content)),
        unclean: content.is_some_and(|c| !c.clean),
        promises: read.is_some_and(|r| r.set_hash != page_set),
        unread: read.is_some_and(|r| r.content.is_none()),
        older: read.is_none(),
        verification: !showed.is_some_and(of_page)
            || !newest.is_some_and(|n| {
                of_page(n) && showed.is_some_and(|r| n.content.same_as(&r.content))
            }),
        ..Outdated::default()
    }
}

/// Whether the items name exactly one passing item, receipts sealed, for every promise, and nothing else.
fn passes(items: &[VerifyItem], promises: &[&str]) -> bool {
    let mut want: BTreeSet<&str> = promises.iter().copied().collect();
    if want.len() != promises.len() || items.len() != promises.len() {
        return false;
    }
    items
        .iter()
        .all(|i| i.pass && i.receipts_ok && want.remove(i.id.as_str()))
}

// ---- the answers ----

/// Whether the act may be taken now, or the reasons it may not.
pub fn answer(input: &Input, attempt: &Try) -> Answer {
    let st = decide(input);
    let mut no = Vec::new();
    match attempt {
        Try::OpenGate(kind) => {
            if !st.needs_verdict.is_empty() {
                no.push(Reason::NeedsVerdict(st.needs_verdict.clone()));
            }
            if *kind == GateKind::Final {
                final_reasons(input, &st, &mut no);
            }
        }
        Try::StartVerify { asker: _ } => {
            if !st.needs_verdict.is_empty() {
                no.push(Reason::NeedsVerdict(st.needs_verdict.clone()));
            }
        }
        Try::RecordVerify {
            n,
            holder,
            holds_token,
            folder,
        } => {
            let start = input.events.iter().find_map(|e| match e {
                Ev::VerifyStarted {
                    n: m,
                    asker,
                    content,
                    ..
                } if m == n => Some((asker, content)),
                _ => None,
            });
            match start.filter(|_| !st.abandoned.iter().any(|(m, _)| m == n)) {
                None => no.push(Reason::UnknownStart),
                Some((asker, content)) => {
                    // As in the fold: a record counts only after the start, from the token holder.
                    let started_at = input
                        .events
                        .iter()
                        .position(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if m == n))
                        .unwrap_or(usize::MAX);
                    let used = input.events.iter().enumerate().any(|(at, e)| {
                        at > started_at
                            && matches!(e, Ev::VerifyRecorded { n: m, holds_token: true, holder, content: c, .. }
                                if m == n && holder != asker && c.same_as(content))
                    });
                    if st.joined_away.contains(n) {
                        no.push(Reason::JoinedAway);
                    } else if used {
                        no.push(Reason::AlreadyRecorded);
                    }
                    if !*holds_token {
                        no.push(Reason::NoToken);
                    }
                    if holder == asker {
                        no.push(Reason::SameIdentity);
                    }
                    if !folder.same_as(content) {
                        no.push(Reason::WrongContent);
                    }
                    if !folder.clean {
                        no.push(Reason::NotCleanCheckout);
                    }
                }
            }
        }
        Try::AbandonVerify { n } => {
            let started = input
                .events
                .iter()
                .any(|e| matches!(e, Ev::VerifyStarted { n: m, .. } if m == n));
            if !started || st.abandoned.iter().any(|(m, _)| m == n) {
                no.push(Reason::UnknownStart);
            } else {
                // It takes effect only for one that is not recorded: the fold is asked with the event added.
                let mut events = input.events.to_vec();
                events.push(Ev::VerifyAbandoned {
                    n: *n,
                    why: String::new(),
                });
                let then = decide(&Input {
                    events: &events,
                    ..*input
                });
                if then.abandoned.len() == st.abandoned.len() {
                    no.push(Reason::AlreadyRecorded);
                }
            }
        }
        Try::SetMode { to } => {
            let looser = st.mode == JudgeMode::Strict && *to == JudgeMode::Normal;
            if looser && !st.loosen_allowed {
                no.push(Reason::LoosenNeedsHumanWord);
            }
        }
    }
    if no.is_empty() {
        Answer::Yes
    } else {
        Answer::No(no)
    }
}

/// The reasons the final gate may not open, beyond a missing verdict.
fn final_reasons(input: &Input, st: &Standing, no: &mut Vec<Reason>) {
    if !st.design_approved {
        no.push(Reason::NoDesignGate);
    }
    if !st.redo_asked.is_empty() {
        no.push(Reason::RedoAsked(st.redo_asked.clone()));
    }
    if !st.open_changes.is_empty() {
        no.push(Reason::OpenChanges(
            st.open_changes.iter().map(|c| c.id.clone()).collect(),
        ));
    }
    match (st.under_way, &st.verification) {
        (Some(n), _) => no.push(Reason::VerificationUnderWay(n)),
        (None, None) => no.push(Reason::NoVerification),
        (None, Some(v)) => {
            if !v.current {
                no.push(Reason::VerificationNotCurrent);
            }
            if !v.passing {
                no.push(Reason::VerificationNotPassing);
            }
        }
    }
    if !input.content.clean {
        no.push(Reason::NotCleanCheckout);
    }
}

#[cfg(kani)]
#[path = "proofs.rs"]
mod proofs;
