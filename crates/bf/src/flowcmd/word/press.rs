//! The answer that a button on the page of a gate sent: "I approve the design gate plan of shop, round 2, content 01234567."
//!
//! The engine writes both sentences of an opening into the data of the page and into the log. So a press is known by its whole
//! sentence, and no word in the name of a gate or an intent is read as a yes or a no.

use super::asked::Message;
use super::names::Names;
use super::sent::no_beside;
use super::whole::is_gate_alone;
use super::WordIn;
use crate::flowcmd::events::GATE_OPENED;
use crate::policy::HumanPol;
use crate::refusal::{from_key, Fail, R};
use crate::state::fold::Turn;
use crate::statecache::Cx;
use crate::strings::t;
use crate::util;
use crate::words::done::{contents_in, Sent};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The field of the line of an opening and of the data of its page that holds the two sentences.
pub const PRESS: &str = "press";

/// What the page of a gate sends, and what it says before it does. `content` is the start of the hash of the page data with this
/// part in it, but for the content itself and the two sentences. The page tool takes the same hash and builds no other data.
pub fn of_page(
    (gate, kind): (&str, &str),
    intent: &str,
    round: u64,
    promises: usize,
    page: &Value,
) -> Value {
    let round = round.to_string();
    let of = [
        ("name", gate),
        ("kind", kind),
        ("intent", intent),
        ("round", &round),
    ];
    let key = match gate == kind {
        true => "flowcmd.press.gate_of_kind",
        false => "flowcmd.press.gate",
    };
    let named = t(key, &of);
    let mut press = json!({
        "gate": named,
        "promises": promises,
        "note": t("flowcmd.press.note", &[]),
    });
    let mut shown = page.clone();
    shown[PRESS] = press.clone();
    let hash = util::sha256_hex(shown.to_string().as_bytes());
    let of = [("gate", named.as_str()), ("content", &hash[..8])];
    press["content"] = json!(&hash[..8]);
    press["approve"] = json!(t("flowcmd.press.approve", &of));
    press["reject"] = json!(t("flowcmd.press.reject", &of));
    press
}

/// What the log keeps of it: the two sentences.
pub fn for_log(press: &Value) -> Value {
    json!({"approve": press["approve"], "reject": press["reject"]})
}

/// A press on the page of a gate of this intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Press {
    pub(super) gate: String,
    pub(super) approves: bool,
    /// The page is the one of the opening that is the newest now.
    pub(super) is_open: bool,
}

/// The press with this sentence. None when this log knows no page that sends it.
fn press_of(message: &str, lines: &[Value]) -> Option<Press> {
    let said = message.trim().lines().next().unwrap_or("").trim_end();
    let is_opening = |l: &&Value| l["kind"] == GATE_OPENED;
    let of = |l: &Value, what: &str| l[PRESS][what].as_str() == Some(said);
    let mut openings = lines.iter().rev().filter(is_opening);
    let line = openings.find(|l| of(l, "approve") || of(l, "reject"))?;
    let gate = line["gate"].as_str()?;
    let mut later = lines.iter().rev().filter(is_opening);
    let newest = later.find(|l| l["gate"] == gate)?;
    Some(Press {
        gate: gate.to_string(),
        approves: of(line, "approve"),
        is_open: newest["seq"] == line["seq"],
    })
}

/// The press that the message of a command is.
pub(super) fn press_in(m: &Message, lines: &[Value]) -> Option<Press> {
    press_of(&m.text, lines).filter(|_| m.is_press)
}

/// The press that a message of the log is.
pub(super) fn known_press(x: &Turn, lines: &[Value]) -> Option<Press> {
    press_of(&x.text, lines).filter(|_| x.is_press())
}

/// Hold the message that the command takes against the page of the gate that is open now. A press on another page is refused, and
/// so is a press beside anything else that the command settles. A yes that names a page as the sentence of a button does and has
/// more words is no press, and no yes either.
pub(super) fn judge(
    m: &Message,
    w: &WordIn,
    lines: &[Value],
    (all_ids, names): (&BTreeSet<String>, &Names),
    human: &HumanPol,
) -> R<()> {
    let Some((gate, _)) = &w.gate else {
        return Ok(());
    };
    let name = [("name", gate.as_str())];
    if m.is_press {
        return match press_in(m, lines) {
            Some(press) if !press.is_open || &press.gate != gate => {
                Err(from_key("flowcmd.press.other_page", &name))
            }
            None => Err(from_key("flowcmd.press.other_page", &name)),
            Some(_) if !is_gate_alone(w) => Err(from_key("decisions.turn.press", &[])),
            // Any no in the message beats the sentence of the yes, also one that stands beside the page's text.
            Some(press) if press.approves => match no_beside(&m.new_lines, all_ids, names, human) {
                Some(line) => {
                    let of = [name[0], ("line", line.as_str())];
                    Err(from_key("flowcmd.press.no_beside", &of))
                }
                None => Ok(()),
            },
            Some(_) => Ok(()),
        };
    }
    Ok(())
}

/// Refuse an ordinary message that would approve a gate and names the content of a page: a sentence of a button with other words.
pub(super) fn refuse_part(m: &Message, w: &WordIn) -> R<()> {
    match &w.gate {
        Some((gate, _)) if !m.is_press && !contents_in(&m.text).is_empty() => {
            Err(from_key("flowcmd.press.not_alone", &[("name", gate)]))
        }
        _ => Ok(()),
    }
}

/// What to say in place of a refusal when the newest message with the quote is a press on another page: that it is one, and not
/// that it came too early. This only words a refusal.
pub(super) fn said_of_page(cx: &mut Cx, w: &WordIn, lines: &[Value]) -> R<Option<Fail>> {
    let Some((gate, _)) = &w.gate else {
        return Ok(None);
    };
    let (p, quote) = (cx.project().clone(), w.quote.trim());
    let turns = &cx.state()?.turns;
    let holds = |x: &&Turn| !quote.is_empty() && !x.used && x.text.contains(quote);
    let newest = turns.iter().rev().filter(holds).find(|x| x.is_press());
    let is_open = |x: &Press| x.is_open && &x.gate == gate;
    let is_typed = |x: &&Turn| crate::decisions::is_not_marked(&p, x);
    let other = newest.filter(is_typed);
    let other = other.filter(|x| !known_press(x, lines).as_ref().is_some_and(is_open));
    Ok(other.map(|_| from_key("flowcmd.press.other_page", &[("name", gate)])))
}

/// What the session is told when a press comes. A command is shown only for a sentence that the log holds, and in the words of the
/// log: a comment can hold anything, and its text never goes into a command.
pub fn came_text(sent: &Sent, lines: &[Value]) -> Option<String> {
    if !sent.is_press {
        return None;
    }
    let known = press_of(&sent.answers, lines).filter(|x| x.is_open);
    let Some(press) = known else {
        return Some(t("flowcmd.press.came_from_elsewhere", &[]));
    };
    let is_it = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == press.gate.as_str();
    let what = if press.approves { "approve" } else { "reject" };
    let words = lines.iter().rev().find(is_it)?[PRESS][what].as_str()?;
    let of = [("words", words), ("name", &press.gate)];
    Some(t("flowcmd.press.came", &of))
}
