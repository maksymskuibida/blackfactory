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
//! - The judge mode `strict` makes every edit a change at once.
//! - A verification counts only when it was recorded by the holder of its token, who is not the identity that
//!   asked for it, on the content it was started for. It is current while the content and the promise set are
//!   what it recorded.
//! - Cleanup is a fixed thing: an intent is finished only when its final gate is approved and nothing on
//!   its cleanup list is left without the mark "stays". It is one function ([`cleanup_left`]) and one line of
//!   [`decide`], so it can be taken out in one place.

use super::fingerprint::{promise_set_hash, Promise};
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
    /// Whether two contents are the same files at the same commits, in any order of the repositories.
    pub fn same_as(&self, other: &Content) -> bool {
        let mut a = self.repos.clone();
        let mut b = other.repos.clone();
        a.sort();
        b.sort();
        a == b
    }
}

/// What one turn of the human carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Approve the gate's snapshot, except the named promises.
    ApproveGate { gate: String, except: Vec<Id> },
    /// Approve changes by id: the fingerprint the human covered, or `None` for a removal.
    ApproveChanges { items: Vec<(Id, Option<Fp>)> },
    /// The open list was seen. It means Keep for every entry of the list that the same word does not name
    /// for a redo.
    Seen,
    /// Keep these entries of the list as they are.
    Keep { entries: Vec<EntryId> },
    /// Redo these entries of the list. An entry stays on the list as "redo asked" until the event
    /// [`Ev::Redone`] is recorded for it, and nothing else ends that, not a later Keep or Seen.
    Redo { entries: Vec<EntryId> },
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
    /// The judge mode was set. Making it stricter always counts; making it less strict counts only when a
    /// human word allowed it and no earlier change has used the word.
    ModeSet {
        to: JudgeMode,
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
    /// No verification of that number was started.
    UnknownStart,
    /// The folder is not the content the verification was started for.
    WrongContent,
    /// Making the judge less strict needs the human's word.
    LoosenNeedsHumanWord,
    /// The human asked to redo these entries and they are not recorded redone.
    RedoAsked(Vec<EntryId>),
    /// The verifier token of that verification was used already.
    AlreadyRecorded,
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

/// The newest verification that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifState {
    pub n: u64,
    pub holder: Who,
    pub asker: Who,
    /// The content and the promise set are what it recorded.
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
}

/// What is true now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub design_approved: bool,
    pub final_approved: bool,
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
    pub open_list: Vec<Open>,
    /// Entries the human asked to redo that are not recorded redone, in the order of the list.
    pub redo_asked: Vec<EntryId>,
    /// One reminder is due: the human's word ended the absent flag, the open list is not empty and the
    /// reminder was not handed over yet. It carries the turn of that word.
    /// The list is the one as it stands when this standing is read, not as it stood at the word. If it has
    /// emptied since, no reminder is due.
    pub reminder: Option<Reminder>,
    pub notes: Vec<Note>,
    pub verification: Option<VerifState>,
    pub cleanup_left: Vec<String>,
    pub cleanup_stays: Vec<String>,
    pub finished: bool,
}

// ---- the fold ----

struct GateState {
    kind: GateKind,
    snapshot: Vec<(Id, Fp)>,
    shown: Vec<EntryId>,
    linked: bool,
    approved: bool,
}

struct Start {
    asker: Who,
    content: Content,
}

struct Recorded {
    n: u64,
    holder: Who,
    asker: Who,
    content: Content,
    set_hash: String,
    items: Vec<VerifyItem>,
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
    let mut newest: Option<Recorded> = None;
    let (mut design_approved, mut final_approved, mut absent) = (false, false, false);
    let mut mode = input.mode;
    let mut loosen_allowed = false;
    // Before the first approval of a gate there is no baseline, so there are no differences.
    let mut approved_once = false;
    let mut recorded: HashSet<u64> = HashSet::new();
    let mut redo: BTreeSet<EntryId> = BTreeSet::new();
    // The turn of the latest word that ended the absent flag and whose reminder is not handed over.
    let mut ended: Option<u64> = None;

    for ev in input.events {
        match ev {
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
                    .cloned()
                    .collect();
                let state = GateState {
                    kind: *kind,
                    snapshot: snapshot.clone(),
                    shown,
                    linked: false,
                    approved: false,
                };
                match gates.iter_mut().find(|(n, _)| n == gate) {
                    Some((_, g)) => *g = state,
                    None => gates.push((gate.clone(), state)),
                }
            }
            Ev::PageLinked { gate } => {
                if let Some((_, g)) = gates.iter_mut().find(|(n, _)| n == gate) {
                    g.linked = true;
                }
            }
            Ev::ModeSet { to } => {
                let looser = mode == JudgeMode::Strict && *to == JudgeMode::Normal;
                if !looser {
                    mode = *to;
                } else if loosen_allowed {
                    mode = *to;
                    loosen_allowed = false;
                }
            }
            Ev::Word { turn, human, acts } => {
                if !*human || !turns.insert(*turn) {
                    continue;
                }
                for act in acts {
                    match act {
                        Act::ApproveGate { gate, except } => {
                            let Some((_, g)) = gates.iter_mut().find(|(n, _)| n == gate) else {
                                continue;
                            };
                            if !g.linked || g.approved {
                                continue;
                            }
                            // A final gate is approved only when a design gate was approved before it and a
                            // verification that counts exists (the commands refuse to open it otherwise).
                            if g.kind == GateKind::Final && !(design_approved && newest.is_some()) {
                                continue;
                            }
                            approved_once = true;
                            for (id, fp) in &g.snapshot {
                                if !except.contains(id) {
                                    approved.insert(id.clone(), fp.clone());
                                }
                            }
                            g.approved = true;
                            covered.extend(g.shown.iter().cloned());
                            match g.kind {
                                GateKind::Design => design_approved = true,
                                GateKind::Final => final_approved = true,
                                GateKind::Look => {}
                            }
                        }
                        Act::ApproveChanges { items } => {
                            for (id, fp) in items {
                                match fp {
                                    Some(fp) => {
                                        approved.insert(id.clone(), fp.clone());
                                    }
                                    None => {
                                        approved.remove(id);
                                    }
                                }
                            }
                        }
                        // A redo asked ends any cover, so a cover given for an entry the human asks to redo
                        // (in this word or before) never shows: the entry is on the list as "redo asked".
                        Act::Seen => covered.extend(entries.iter().map(|(e, _)| e.clone())),
                        Act::Keep { entries: ids } => {
                            for id in ids {
                                if entries.iter().any(|(e, _)| e == id) {
                                    covered.insert(id.clone());
                                }
                            }
                        }
                        Act::Redo { entries: ids } => {
                            for id in ids {
                                if entries.iter().any(|(e, imp)| e == id && *imp) {
                                    redo.insert(id.clone());
                                    covered.remove(id);
                                }
                            }
                        }
                        Act::LoosenMode => loosen_allowed = true,
                        Act::SetAbsent { on } => {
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
                if redo.remove(entry) {
                    covered.remove(entry);
                }
            }
            Ev::ReminderGiven { turn } => {
                if ended == Some(*turn) {
                    ended = None;
                }
            }
            Ev::Decision { id, important } => {
                file_entry(&mut entries, &mut covered, id, *important)
            }
            Ev::PolicyEdited { id } => file_entry(&mut entries, &mut covered, id, true),
            Ev::CleanupAdded { key } => {
                cleanup.insert(key.clone(), Cleanup::Left);
            }
            Ev::CleanupRemoved { key } => {
                cleanup.insert(key.clone(), Cleanup::Gone);
            }
            Ev::CleanupStays { key } => {
                cleanup.insert(key.clone(), Cleanup::Stays);
            }
            Ev::VerifyStarted {
                n,
                asker,
                content,
                set_hash: _,
            } => {
                starts.entry(*n).or_insert_with(|| Start {
                    asker: asker.clone(),
                    content: content.clone(),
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
                let Some(start) = starts.get(n) else { continue };
                if !*holds_token || *holder == start.asker || !content.same_as(&start.content) {
                    continue;
                }
                // The token is single use: only the first valid record of a verification counts.
                if !recorded.insert(*n) {
                    continue;
                }
                newest = Some(Recorded {
                    n: *n,
                    holder: holder.clone(),
                    asker: start.asker.clone(),
                    content: content.clone(),
                    set_hash: set_hash.clone(),
                    items: items.clone(),
                });
            }
        }
    }

    // The differences between the promises now and the approved set.
    let mut needs_verdict = Vec::new();
    let mut open_changes = Vec::new();
    let mut fixes: Vec<Note> = Vec::new();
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
            None => open_changes.push(OpenChange {
                id: (*id).to_string(),
                kind: ChangeKind::Added,
                approved: None,
                now: Some((*fp).to_string()),
            }),
            Some(a) if a == fp => {}
            Some(a) => {
                // The latest verdict for exactly this pair of fingerprints counts.
                let verdict = verdicts
                    .iter()
                    .rev()
                    .find(|(i, f, t, _)| i == id && f == a && t == fp)
                    .map(|v| v.3);
                // Fixes stay as notes below even when strict mode treats the edit as a change.
                let verdict = match mode {
                    JudgeMode::Strict => Some(VerdictKind::Change),
                    JudgeMode::Normal => verdict,
                };
                match verdict {
                    Some(VerdictKind::Fix) => {}
                    Some(VerdictKind::Change) => open_changes.push(OpenChange {
                        id: (*id).to_string(),
                        kind: ChangeKind::Edited,
                        approved: Some(a.clone()),
                        now: Some((*fp).to_string()),
                    }),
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
            open_changes.push(OpenChange {
                id: id.clone(),
                kind: ChangeKind::Removed,
                approved: Some(a.clone()),
                now: None,
            });
        }
    }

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
    for (e, important) in &entries {
        if *important {
            if redo.contains(e) {
                open_list.push(Open::Redo(e.clone()));
                redo_asked.push(e.clone());
            } else if !covered.contains(e) {
                open_list.push(Open::Entry(e.clone()));
            }
        } else {
            notes.push(Note::Decision(e.clone()));
        }
    }

    let verification = newest.map(|r| {
        let current =
            r.content.same_as(input.content) && r.set_hash == promise_set_hash(input.promises);
        let passing = passes(&r.items, input.promises);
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
    let finished = final_approved && left.is_empty();

    Standing {
        design_approved,
        final_approved,
        absent,
        mode,
        loosen_allowed,
        gates: gates
            .iter()
            .map(|(name, g)| GateInfo {
                name: name.clone(),
                kind: g.kind,
                page_linked: g.linked,
                approved: g.approved,
            })
            .collect(),
        approved,
        needs_verdict,
        open_changes,
        reminder: ended
            .filter(|_| !open_list.is_empty())
            .map(|turn| Reminder { turn }),
        open_list,
        redo_asked,
        notes,
        verification,
        cleanup_left: left,
        cleanup_stays: stays,
        finished,
    }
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

/// Whether the items name exactly one passing item, receipts sealed, for every promise, and nothing else.
fn passes(items: &[VerifyItem], promises: &[Promise]) -> bool {
    let mut want: BTreeSet<&str> = promises.iter().map(|p| p.id.as_str()).collect();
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
            match start {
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
                    if used {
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
    match &st.verification {
        None => no.push(Reason::NoVerification),
        Some(v) => {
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
