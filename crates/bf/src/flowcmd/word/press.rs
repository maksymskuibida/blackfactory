//! The answer that a button on the page of a gate sent: "I approve the design gate plan of shop, round 2, content 01234567."
//!
//! The engine writes the sentences of an opening into the data of the page and into the log. The one that approves a design and
//! lets its build wait stands in the data as `build_later: true` alone, so that a page tool from before it builds the other two. So a press is known by its whole
//! sentence, and no word in the name of a gate or an intent is read as a yes or a no.

use super::asked::Message;
use super::names::Names;
use super::sent::no_beside;
use super::whole::is_gate_alone;
use super::WordIn;
use crate::decisions::first_hit;
use crate::flowcmd::clauses::{phrases, split_at};
use crate::flowcmd::events::{GATE_OPENED, PAGE_HASH, PAGE_PUBLISHED};
use crate::flowcmd::kept_page;
use crate::policy::HumanPol;
use crate::refusal::{from_key, Fail, R};
use crate::state::fold::Turn;
use crate::statecache::Cx;
use crate::strings::t;
use crate::util;
use crate::words::done::{approves, contents_in, said_parts, Sent};
use crate::words::thread::FROM_THREAD;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The field that holds the sentences: in the line of an opening, in that of the link of an article and in the data of a page.
pub const PRESS: &str = "press";

/// What the page of a gate sends, and what it says before it does. `content` is the start of the hash of the page data with this
/// part in it, but for the content itself and the two sentences. The page tool takes the same hash and builds no other data.
/// Only a design has the third button, and none where the session's own line says that nothing is built after a yes.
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
    if kind == "design" && !builds_nothing(page["strings"]["yesStartsDesign"].as_str()) {
        press[BUILD_LATER] = json!(true);
    }
    let mut shown = page.clone();
    shown[PRESS] = press.clone();
    let hash = util::sha256_hex(shown.to_string().as_bytes());
    let of = [("gate", named.as_str()), ("content", &hash[..8])];
    press["content"] = json!(&hash[..8]);
    press["approve"] = json!(t("flowcmd.press.approve", &of));
    press["reject"] = json!(t("flowcmd.press.reject", &of));
    press
}

/// The part of the page data that says that the page has the button that lets the build wait.
const BUILD_LATER: &str = "build_later";
/// The sentence of that button, in a line of the log.
const APPROVE_LATER: &str = "approve_later";

/// Whether the session's own line on what a yes starts says that nothing is built after it.
fn builds_nothing(own: Option<&str>) -> bool {
    let says = |sentence: &str, key: &str| first_hit(sentence, &phrases(key)).is_some();
    let sentences = split_at(own.unwrap_or_default(), ".!?;").into_iter();
    sentences.map(|(_, sentence)| sentence).any(|sentence| {
        says(sentence, "flowcmd.press.builds_nothing")
            && !says(sentence, "flowcmd.press.builds_nothing.before")
    })
}

/// What the log keeps of it: the sentences.
pub fn for_log(press: &Value) -> Value {
    let mut kept = json!({"approve": press["approve"], "reject": press["reject"]});
    if press[BUILD_LATER] == true {
        let of = |field: &str| press[field].as_str().unwrap_or_default();
        let of = [("gate", of("gate")), ("content", of("content"))];
        kept[APPROVE_LATER] = json!(t("flowcmd.press.approve_later", &of));
    }
    kept
}

/// A press on the page of a gate of this intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Press {
    pub(super) gate: String,
    pub(super) approves: bool,
    /// It approves a design and lets its build wait.
    pub(super) lets_wait: bool,
    /// The page is the one of the opening that is the newest now, or the article that is linked for it.
    pub(super) is_open: bool,
    /// The sentence, as the log holds it.
    said: String,
}

/// The sentences that the buttons on an article send. They name the page too, by `id`: the start of the hash of the file with
/// zeros in the place of that name. So an article that was edited and built again sends others. None when the file does not hold
/// Approve and Reject, or has another hash. A page tool from before the third button builds an article without it.
pub fn of_article(lines: &[Value], gate: &str, id: &str, html: &str) -> Option<Value> {
    let is_opening = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == gate;
    let opened = &lines.iter().rev().find(is_opening)?[PRESS];
    let sentence = |what: &str, page: &str| {
        let (of, content) = said_parts(&format!("flowcmd.press.{what}"), opened[what].as_str()?)?;
        let of = t("flowcmd.press.article", &[("gate", of), ("page", page)]);
        let of = [("gate", of.as_str()), ("content", content)];
        Some(t(&format!("flowcmd.press.{what}"), &of))
    };
    let mut blank = html.to_string();
    let mut press = json!({});
    for what in ["approve", "reject", APPROVE_LATER] {
        let is_there = what != APPROVE_LATER || opened[what].is_string();
        let Some(said) = is_there.then(|| sentence(what, id)) else {
            continue;
        };
        let said = said?;
        match blank.matches(&said).count() {
            1 => {}
            0 if what == APPROVE_LATER => continue,
            _ => return None,
        }
        blank = blank.replace(&said, &sentence(what, NO_PAGE)?);
        press[what] = json!(said);
    }
    (util::sha256_hex(blank.as_bytes())[..8] == *id).then_some(press)
}

/// What stands for the name of the page while its hash is taken.
const NO_PAGE: &str = "00000000";

/// The name of the gate that a line with the sentences of buttons is about: an opening, or the link of an article.
fn gate_of(l: &Value) -> Option<&str> {
    match l["kind"].as_str()? {
        GATE_OPENED => l["gate"].as_str(),
        PAGE_PUBLISHED => l["name"].as_str()?.strip_prefix("gate-"),
        _ => None,
    }
}

/// The press with this sentence, as it stood when the message at `turn` came. None when this log knows no page that sends it.
fn press_of(message: &str, lines: &[Value], turn: u64) -> Option<Press> {
    let said = message.trim().lines().next().unwrap_or("").trim_end();
    let of = |l: &Value, what: &str| l[PRESS][what].as_str() == Some(said);
    let approves = |l: &Value| approves(&l[PRESS], said);
    let sends = |l: &Value| gate_of(l).is_some() && (approves(l) || of(l, "reject"));
    let at = lines.iter().rposition(sends)?;
    let gate = gate_of(&lines[at])?;
    let is_of_gate = |kind: &str| {
        let is_it = |l: &Value| l["kind"] == kind && gate_of(l) == Some(gate);
        lines.iter().rposition(is_it)
    };
    let newest = is_of_gate(GATE_OPENED)?;
    let is_open = match lines[at]["kind"] == GATE_OPENED {
        true => newest == at,
        // An article counts when it was the page that is linked as the press came, and is now. In between it can be linked again.
        false => {
            let is_link = |l: &&Value| l["kind"] == PAGE_PUBLISHED && gate_of(l) == Some(gate);
            let mut links = lines[newest..].iter().rev().filter(is_link);
            let now = links.clone().next();
            // A press that was read later than it was made names the links that came in between. One that a sync moved names an
            // article all the same, wherever its link came from.
            let message = lines.iter().rfind(|l| l["seq"].as_u64() == Some(turn));
            let is_read_late = message.is_some_and(|l| l[FROM_THREAD].is_object());
            let is_known = kept_page::known_at(lines, turn);
            let is_before = |l: &Value| l["seq"].as_u64().is_some_and(|seq| seq < turn);
            let then = links.find(|l| is_before(l) && (!is_read_late || is_known(l)));
            now.is_some_and(sends) && then.is_some_and(sends)
        }
    };
    Some(Press {
        gate: gate.to_string(),
        approves: approves(&lines[at]),
        lets_wait: of(&lines[at], APPROVE_LATER),
        is_open,
        said: said.to_string(),
    })
}

/// The hash of the article that was the page of this gate when the yes came. A press names its article itself. None when the page
/// was the gate's own or the chat, and for a press on the gate's own page.
pub(super) fn article_of(m: &Message, gate: &str, lines: &[Value]) -> Option<String> {
    let is_link = |l: &&Value| l["kind"] == PAGE_PUBLISHED && gate_of(l) == Some(gate);
    let is_known = kept_page::known_at(lines, m.turn);
    let mut known = lines.iter().rev().filter(|l| is_known(l));
    let link = match m.is_press {
        true => kept_page::pressed(lines, gate, &m.text)?,
        false => known.find(is_link)?,
    };
    let hash = link[PAGE_HASH].as_str().filter(|h| !h.is_empty());
    hash.map(String::from)
}

/// The press that the message of a command is.
pub(super) fn press_in(m: &Message, lines: &[Value]) -> Option<Press> {
    press_of(&m.text, lines, m.turn).filter(|_| m.is_press)
}

/// The press that a message of the log is.
pub(super) fn known_press(x: &Turn, lines: &[Value]) -> Option<Press> {
    press_of(&x.text, lines, x.seq).filter(|_| x.is_press())
}

/// Whether the human pressed Approve on the open page after this Reject, whichever way both came. Then the no is not
/// their last word, whichever was read first, and to record it would stand against the yes.
pub(super) fn has_younger_yes(cx: &mut Cx, no: &Message, gate: &str, lines: &[Value]) -> R<bool> {
    let turns = &cx.state()?.turns;
    let Some(no) = turns.iter().find(|x| x.seq == no.turn) else {
        return Ok(false);
    };
    let is_yes = |x: &Turn| {
        let press = known_press(x, lines);
        press.is_some_and(|press| press.approves && press.is_open && press.gate == gate)
    };
    let mut threads = turns.iter().filter(|x| x.is_from_page() && !x.used);
    Ok(no.is_from_page() && threads.any(|x| x.said_at > no.said_at && is_yes(x)))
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
    let of_build = w.build.as_ref().or(w.hold.as_ref());
    let Some(gate) = w.gate.as_ref().map(|(gate, _)| gate).or(of_build) else {
        return Ok(());
    };
    let name = [("name", gate.as_str())];
    if m.is_press {
        return match press_in(m, lines) {
            // A press on a page that is approved already says only whether the build waits.
            Some(press)
                if of_build.is_some()
                    && !(press.approves && press.lets_wait == w.hold.is_some()) =>
            {
                Err(from_key("decisions.turn.press", &[]))
            }
            Some(press) if !press.is_open || &press.gate != gate => {
                Err(from_key("flowcmd.press.other_page", &name))
            }
            None => Err(from_key("flowcmd.press.other_page", &name)),
            Some(_) if of_build.is_none() && !is_gate_alone(w) => {
                Err(from_key("decisions.turn.press", &[]))
            }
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

/// The gate that a sentence of a button names, as this log knows it.
pub fn gate_named(message: &str, lines: &[Value]) -> Option<String> {
    press_of(message, lines, u64::MAX).map(|press| press.gate)
}

/// Whether a sentence of a button is about a page that is open now in the intent of this log.
pub fn is_of_an_open_page(message: &str, lines: &[Value]) -> bool {
    press_of(message, lines, u64::MAX).is_some_and(|press| press.is_open)
}

/// What the session is told of a press that it took from the thread of a page. `turn` is the place of its line.
pub fn taken_text(message: &str, lines: &[Value], turn: u64) -> String {
    match press_of(message, lines, turn).filter(|press| press.is_open) {
        Some(press) => {
            let of = [("words", press.said.as_str()), ("name", &press.gate)];
            t("flowcmd.press.taken", &of)
        }
        None => t("flowcmd.press.came_from_elsewhere", &[]),
    }
}

/// What the session is told when a press comes. A command is shown only for a sentence that the log holds, and in the words of the
/// log: a comment can hold anything, and its text never goes into a command.
pub fn came_text(sent: &Sent, lines: &[Value]) -> Option<String> {
    if !sent.is_press {
        return None;
    }
    let known = press_of(&sent.answers, lines, u64::MAX).filter(|x| x.is_open);
    let Some(press) = known else {
        return Some(t("flowcmd.press.came_from_elsewhere", &[]));
    };
    let of = [("words", press.said.as_str()), ("name", &press.gate)];
    Some(t("flowcmd.press.came", &of))
}
