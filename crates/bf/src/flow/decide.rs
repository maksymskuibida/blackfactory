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
//!   its cleanup list is left without the mark "stays". It is one function and one line of the file
//!   `read.rs`, so it can be taken out in one place.
//! - A sync may put lines of another machine before lines written here ([`Ev::Part`]). The moved lines did not know
//!   them, so nothing in them covers, closes or settles what first appears there: a word approves no gate opened
//!   there, keeps no entry filed there, and does not loosen the judge or move the absent flag when that was set
//!   there. No moved verification counts when a verification was started, recorded or given up there. A final gate opened or
//!   approved in a moved line does not count when anything this function reads stands there ([`GateInfo::moved`],
//!   [`Outdated::elsewhere`]).

pub use super::answer::{answer, Answer, Reason, Try};
pub use super::event::*;
pub use super::standing::*;

/// The standing the events leave, against the promises and the content now.
pub fn decide(input: &Input) -> Standing {
    super::read::standing(super::replay::read_all(input), input)
}
