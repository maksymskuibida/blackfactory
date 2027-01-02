//! What the deciding function answers: what is true now, for every fixed thing of the flow.

use super::event::{EntryId, Fp, GateKind, Id, JudgeMode, NoWhy, Shown, Who};
use std::collections::BTreeMap;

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
    /// There was no promise when it was recorded, so it verified nothing.
    pub of_nothing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateInfo {
    pub name: String,
    pub kind: GateKind,
    /// How many promises its page held.
    pub promises: usize,
    pub page_linked: bool,
    pub approved: bool,
    /// The human's word for a final gate came, and the gate does not count as approved.
    pub outdated: Option<Outdated>,
    /// A final gate whose opening does not count: a sync put lines of another machine before it. It has to be opened
    /// again.
    pub moved: bool,
    /// The human's last word on this opening is a no, and why. None once they approved it.
    pub turned_down: Option<NoWhy>,
    /// A design gate that is not approved, and a later one of its series (design-2 after design-1) that is held all it asked.
    pub answered_later: bool,
    /// A design gate that is approved, and the human's word to build what it shows has not come.
    pub build_waits: bool,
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

    /// The final gate that was opened last, when it is approved and its page held no promise: the yes ends the intent,
    /// and nothing was checked for it.
    pub fn final_of_nothing(&self) -> Option<&str> {
        let name = self.final_gate.as_deref().filter(|_| self.final_approved)?;
        let gate = self.gates.iter().find(|g| g.name == name)?;
        (gate.promises == 0).then_some(name)
    }

    /// Whether anybody may be told that the intent is finished: nothing is left on the disk without a reason.
    pub fn is_said_finished(&self) -> bool {
        self.finished && self.worktrees_left.is_empty()
    }

    /// The approved design gates whose build waits for the human's word.
    pub fn builds_waiting(&self) -> Vec<&str> {
        let waiting = self.gates.iter().filter(|g| g.build_waits);
        waiting.map(|g| g.name.as_str()).collect()
    }

    /// Whether the newest verification is current and verified nothing, because there was no promise.
    pub fn verified_nothing(&self) -> bool {
        let last = self.verification.as_ref();
        self.under_way.is_none() && last.is_some_and(|v| v.current && v.passing && v.of_nothing)
    }
}

impl Outdated {
    /// Whether what is there has to be verified again before the gate can be opened again.
    pub fn verify_again(&self) -> bool {
        self.content || self.promises || self.unread || self.verification
    }

    pub(super) fn any(&self) -> bool {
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
    /// The build waits for the human's word: that of the design gate they approved last does.
    pub build_held: bool,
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
    /// The design as it was approved first: each promise with the text that the human's word covered first.
    pub approved_first: BTreeMap<Id, Fp>,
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
    /// The final gate opened last is approved and nothing is left to clean up.
    pub finished: bool,
    /// The worktrees that an approved intent left on the disk and that no cleanup list names, which the function never sees.
    /// While there is one, nothing says that the intent is finished, and no act is refused because of it.
    pub worktrees_left: Vec<String>,
    /// The old runs whose move to this intent was started and not finished, by the workspace log, which the function never
    /// sees. While there is one, no gate opens or is approved.
    pub half_moved: Vec<String>,
}
