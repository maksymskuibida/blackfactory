//! When the human said a message that was read later than it was said: a press that a session took from the thread of a page.
//!
//! Its line stands where it was read. The lines before it that are younger than the press are named in it as lines that it did
//! not know, in the way a sync names those that it put before a message. So a press answers no page and no list that came after
//! it, and a typed no that is younger stays the newer word.

use super::delivered::TOLD_AT;
use super::flow::{page_name, GATE_OPENED, PAGE_HASH, PAGE_PUBLISHED};
use super::fold::Turn;
use crate::events::{FIRST_SEAL, PUT_BEFORE};
use crate::util::secs_of;
use crate::words::done::{is_approval, sent_in, thread_in, SENT_WITH_DONE};
use crate::words::thread::{artifact_in, FROM_THREAD};
use serde_json::{json, Value};

/// The second in which what a line says happened. A message has that of its hook, and a press that of its comment. A comment has
/// whole seconds, so a part of one counts up: of two words within it the typed one is the younger.
pub fn second_of(line: &Value) -> Option<u64> {
    let of_comment = line[FROM_THREAD]["at"].as_u64();
    // The app says when a press was sent that it hands over as a message. It can have waited while Claude worked.
    let sent = || thread_in(line[SENT_WITH_DONE].as_str()?).map(|(_, second)| second);
    let came = came_at(line);
    let sent_before = |second: u64| came.map_or(second, |came| came.min(second));
    of_comment.or_else(|| sent().map(sent_before)).or(came)
}

/// The second in which the line came: that of its hook, or of the line itself.
pub fn came_at(line: &Value) -> Option<u64> {
    let told = line[TOLD_AT].as_u64().map(|ms| ms.div_ceil(1000));
    let written = || {
        let mut all = ["typed_at", "at"].into_iter();
        all.find_map(|k| secs_of(line[k].as_str()?))
    };
    told.or_else(written)
}

/// The thread of the page and the second in which a press was sent, whichever way it came.
pub fn sent_from(line: &Value) -> Option<(String, u64)> {
    let of = &line[FROM_THREAD];
    let taken = of["thread"].as_str().zip(of["sent_at"].as_u64());
    let taken = taken.map(|(thread, second)| (thread.to_string(), second));
    taken.or_else(|| {
        let whole = line[SENT_WITH_DONE].as_str()?;
        sent_in(whole).and_then(|_| thread_in(whole))
    })
}

/// Whether a line is younger than a press of the second `at`. In the same second a press counts as the older one, so that a
/// no wins. Of two presses the one that was read first is the older one.
fn is_younger(line: &Value, at: u64) -> bool {
    let is_press = sent_from(line).is_some();
    // What was turned away says nothing, and the notice that brings a press is always such a line.
    line["kind"] != "human.turn.rejected"
        && second_of(line).is_none_or(|second| second > at || (second == at && !is_press))
}

/// The field of a press that says that the link of its page was recorded after it.
pub const LINK_LATER: &str = "link_recorded_later";

/// The place of the link of a gate that was forgotten when the human pressed Approve, and recorded since. A yes needs a link
/// from before it, and this one counts as such, because the press proves the page by itself. All of it has to hold:
///
/// - It is the first link since the gate was opened last, so no other page of this round was known when the human pressed. A
///   second one never brings back an older press.
/// - The press is younger than that opening.
/// - The press was read on the page of this very link.
/// - The sentence is the one that this page sends: it names the round and the data, and for an article the built page.
///
/// A line that a sync put elsewhere proves nothing here.
fn forgotten_link(press: &Value, before: &[&Value], at: u64) -> Option<usize> {
    let said = press["text"].as_str().filter(|text| is_approval(text))?;
    let artifact = press[FROM_THREAD]["artifact"].as_str()?;
    let sends = |l: &Value| l["press"]["approve"].as_str() == Some(said.trim());
    let is_of_here = |l: &Value| l[PUT_BEFORE].is_null() && l[FIRST_SEAL].is_null();
    let found = |(opened, line): (usize, &&Value)| {
        let gate = line["gate"].as_str()?;
        let is_again = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == gate;
        if before[opened + 1..].iter().any(is_again) || is_younger(line, at) {
            return None;
        }
        let page = page_name(gate);
        let is_link = |l: &&Value| l["kind"] == PAGE_PUBLISHED && l["name"] == page.as_str();
        let first = opened + 1 + before[opened + 1..].iter().position(is_link)?;
        let link = before[first];
        // An article has a sentence of its own, or no buttons at all. Only a link without one is that of the gate's own page.
        let is_article = !link[PAGE_HASH].is_null();
        let is_its_page = sends(if is_article { link } else { line });
        let is_read_there = artifact_in(link["url"].as_str()?).as_deref() == Some(artifact);
        let is_it = is_younger(link, at) && is_its_page && is_read_there;
        (is_it && is_of_here(line) && is_of_here(link)).then_some(first)
    };
    let mut lines = before.iter().enumerate();
    lines.find_map(|(i, l)| found((i, l)).filter(|_| l["kind"] == GATE_OPENED))
}

/// Names in the line of a press the lines before it that are younger. `before` are all of them, in their order from the first.
pub fn name_younger<'a>(press: &mut Value, before: impl Iterator<Item = &'a Value>) {
    let Some(at) = press[FROM_THREAD]["at"].as_u64() else {
        return;
    };
    let before: Vec<&Value> = before.collect();
    let link = forgotten_link(press, &before, at);
    if link.is_some() {
        press[FROM_THREAD][LINK_LATER] = json!(true);
    }
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let younger = before.iter().enumerate();
    let younger = younger.filter(|(i, line)| Some(*i) != link && is_younger(line, at));
    for seq in younger.map(|(i, _)| i as u64 + 1) {
        match ranges.last_mut() {
            Some((_, to)) if *to + 1 == seq => *to = seq,
            _ => ranges.push((seq, seq)),
        }
    }
    if !ranges.is_empty() {
        let named = ranges.iter().map(|(a, b)| json!({"from": a, "to": b}));
        press[PUT_BEFORE] = json!(named.collect::<Vec<_>>());
    }
}

/// How many of the lines are older than the second `at`, up to the first that is not.
pub fn count_before(lines: &[Value], at: u64) -> u64 {
    let is_older = |l: &&Value| second_of(l).is_some_and(|second| second < at);
    lines.iter().take_while(is_older).count() as u64
}

/// Whether a no of the human is a newer word than a yes that no command recorded yet. Between typed words the order of the log
/// says it. A press comes later than it was made, read in its thread on whichever machine or handed over by the app after it
/// waited, so there:
///
/// - Against a press that says yes the times decide, and in one second a typed no and a Reject win. What Done sent in that second
///   does not, because the page sends the open answers right before the press, and a no in one is none to the gate.
/// - Against a typed yes a press that says no wins when it came after it, whatever the times: the time of a typed message
///   is that at which Claude took it up, so nothing says that the yes was the last word.
///
/// Another line of the same press says nothing against it. But a line that stands beside the text of the page can be written by
/// the human after the press, and be the no. So such a message counts by the time at which it came, as a typed one does.
pub fn is_newer_no(no: &Turn, yes: &Turn) -> bool {
    if no.seq == yes.seq {
        return false;
    }
    if !no.new_lines().is_empty() {
        return match yes.is_from_page() {
            true => no.came_at >= yes.said_at,
            false => no.seq > yes.seq || no.came_at >= yes.said_at,
        };
    }
    if no.is_same_press(yes) {
        return false;
    }
    let is_later = no.said_at >= yes.said_at;
    match (no.is_from_page(), yes.is_from_page()) {
        (false, false) => no.seq > yes.seq,
        (true, false) => no.seq > yes.seq || is_later,
        (false, true) => is_later,
        (true, true) if no.said_at == yes.said_at => {
            // Two that the app handed over stand in the order in which it did. A thread tells no order within a second.
            match no.is_from_thread() || yes.is_from_thread() {
                true => no.is_press() && !is_approval(&no.text),
                false => no.seq > yes.seq,
            }
        }
        (true, true) => is_later,
    }
}
