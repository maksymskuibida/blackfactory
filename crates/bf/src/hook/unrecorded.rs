//! What the human typed and no log holds, shown to its session once. The engine up to 0.1.1 dropped what came while Claude
//! worked. Nothing is recorded here, and nothing shown here approves anything: a line written now would stand after gates
//! that were opened since.
//!
//! In doubt a message is shown: one shown for nothing costs a look, and a no that is not shown can cost an approval.

use super::MakeCx;
use crate::context::caller::origin::typed::{self, plain, Said};
use crate::context::caller::origin::Transcripts;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use crate::words::done::SENT_WITH_DONE;
use crate::words::thread::FROM_THREAD;
use serde_json::Value;
use std::collections::BTreeMap;

/// How many messages are shown, the newest ones.
const SHOWN: usize = 20;
/// How many characters of one message are shown: its beginning and its end.
const LONG: (usize, usize) = (700, 300);
/// The same of one with a press of Done among other words, most of which are the app's.
const LONG_MIXED: (usize, usize) = (5_000, 2_000);
/// How many characters all of them have together. Claude Code cuts a long text of a hook.
const TOGETHER: usize = 8_000;

/// How far apart the hook and the row of one message can be, in seconds. The hook can run only when Claude takes the message
/// up, after a long call of a tool, and the row can be written only when the next turn begins.
const NEAR: u64 = 15 * 60;

/// The same for the prompt that begins.
const NOW: u64 = 10;

/// How far apart the two hooks of one prompt can begin, in seconds.
const AT_ONCE: u64 = 3;

/// The file of the state folder that says that this session was looked through. The name goes on with a hash of the session.
const LOOKED: &str = "unrecorded-looked";

/// A message that a log or the spool holds.
struct Held {
    words: String,
    second: u64,
    /// Whether it was turned away as not the human's.
    is_rejected: bool,
    /// How far from it the row can be, in seconds.
    near: u64,
}

impl Held {
    fn of(e: &Value) -> Option<Held> {
        let text = |k: &str| e[k].as_str().unwrap_or("");
        // What was picked in a question box, or read in the thread of a page, has no row of its own.
        let is_message = matches!(text("kind"), "human.turn" | "human.turn.rejected");
        if !is_message || e["picked"].is_array() || e[FROM_THREAD].is_object() {
            return None;
        }
        let at = [text("typed_at"), text("at")];
        // The row has the whole message that Done sent, and the text only the answers in it.
        let words = match text(SENT_WITH_DONE) {
            "" => text("text"),
            whole => whole,
        };
        Some(Held {
            words: plain(words),
            second: at.into_iter().find_map(util::secs_of).unwrap_or(0),
            is_rejected: text("kind") == "human.turn.rejected",
            near: NEAR,
        })
    }
}

/// The text for the session, the first time that it has a transcript. What cannot be read now is looked at with the next
/// prompt. `prompt` is the one that begins: its row can be there before its record.
pub(super) fn once(p: &Project, session: &str, prompt: &str, make_cx: &MakeCx) -> Option<String> {
    if session.is_empty() || crate::reader::is_reader(p) {
        return None;
    }
    let hash = util::sha256_hex(session.as_bytes());
    let file = p.state_dir().join([LOOKED, &hash[..16]].join("-"));
    if file.exists() {
        return None;
    }
    let said = typed::all(&Transcripts::of(p), session)?;
    // A new session has nothing to look for, and no log is read for it.
    let held = match said.iter().any(|x| x.typed.is_some()) {
        false => Vec::new(),
        true => with_the_one_that_begins(held(p, session, make_cx)?, prompt),
    };
    let missing = missing(&said, &held);
    // Noted first: what cannot be noted would be shown with every prompt.
    util::atomic_write(&file, util::now().as_bytes()).ok()?;
    (!missing.is_empty()).then(|| in_words(&missing))
}

/// Every message of the session that a log here holds or that waits in the spool. `None` while a log cannot be read whole.
fn held(p: &Project, session: &str, make_cx: &MakeCx) -> Option<Vec<Held>> {
    let mut lines = crate::turn_spool::waiting_messages(p);
    let mut logs = vec![make_cx(p).workspace_log().ok()?];
    for (space, intent) in layout::intents_of(&p.root) {
        let q = p.clone().with_intent(&space, &intent).ok()?;
        logs.push(make_cx(&q).log().ok()?);
    }
    for log in logs {
        // A damaged log can lack a message that was recorded.
        if !log.chain_ok || log.head_error.is_some() {
            return None;
        }
        lines.extend(log.events);
    }
    let own = lines.iter().filter(|e| e["session"] == session);
    let mut own: Vec<Held> = own.filter_map(Held::of).collect();
    own.sort_by_key(|h| h.second);
    Some(own)
}

/// The hook that records the prompt runs beside this one, and may not be done. The row of this prompt is one of now, so it
/// stands for no older one with the same words.
fn with_the_one_that_begins(mut held: Vec<Held>, prompt: &str) -> Vec<Held> {
    let (words, second) = (plain(prompt), util::now_secs());
    let mut is_held = words.is_empty();
    for h in &mut held {
        if h.words == words && h.second.abs_diff(second) <= AT_ONCE {
            h.near = NOW;
            is_held = true;
        }
    }
    if !is_held {
        held.push(Held {
            words,
            second,
            is_rejected: false,
            near: NOW,
        });
    }
    held
}

/// Whether the record can stand for the row by its moment, whatever the words. A row without a time can be of any. One that was
/// turned away never stands for words of the human, who does not know that they counted for nothing.
fn can_be(said: &Said, held: &Held) -> bool {
    let is_near = |s: u64| s.abs_diff(held.second) <= held.near;
    said.second().is_none_or(is_near) && !(held.is_rejected && said.typed.is_some())
}

/// For each message of the transcript whether a recorded one stands for it. The nearest in time are one, and each is one only once, so
/// the same words of another session take their own record.
fn pairs(said: &[Said], held: &[Held]) -> Vec<bool> {
    let mut by_words: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (h, one) in held.iter().enumerate() {
        by_words.entry(&one.words).or_default().push(h);
    }
    let mut fits = Vec::new();
    for (i, one) in said.iter().enumerate() {
        let same = one.forms.iter().filter_map(|x| by_words.get(x.as_str()));
        for &h in same.flatten().filter(|&&h| can_be(one, &held[h])) {
            let apart = one.second().map_or(NEAR, |s| s.abs_diff(held[h].second));
            fits.push((apart, i, h));
        }
    }
    fits.sort_unstable();
    let mut found = vec![false; said.len()];
    let mut is_taken = vec![false; held.len()];
    for (_, i, h) in fits {
        if !found[i] && !is_taken[h] {
            found[i] = true;
            is_taken[h] = true;
        }
    }
    for (i, one) in said.iter().enumerate().filter(|(_, x)| x.typed.is_some()) {
        if !found[i] {
            found[i] = joined(one, held, &mut is_taken);
        }
    }
    found
}

/// Several that waited can have one row together, one below the other. Whether the row is made of recorded ones alone.
fn joined(one: &Said, held: &[Held], is_taken: &mut [bool]) -> bool {
    let mut rest = one.forms.last().map_or("", String::as_str);
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let next = (0..held.len()).find(|&h| {
            let after = rest.strip_prefix(held[h].words.as_str());
            let is_part = after.is_some_and(|x| x.is_empty() || x.starts_with(' '));
            let is_free = !is_taken[h] && !parts.contains(&h) && !held[h].words.is_empty();
            is_part && is_free && can_be(one, &held[h])
        });
        let Some(next) = next else { return false };
        rest = rest[held[next].words.len()..].trim_start();
        parts.push(next);
    }
    for &h in &parts {
        is_taken[h] = true;
    }
    !parts.is_empty()
}

/// The messages of the human that nothing recorded stands for.
fn missing<'a>(said: &'a [Said], held: &[Held]) -> Vec<&'a Said> {
    let all = said.iter().zip(pairs(said, held));
    let own = all.filter(|(one, is_held)| one.typed.is_some() && !is_held);
    own.map(|(one, _)| one).collect()
}

fn in_words(all: &[&Said]) -> String {
    let mut items = Vec::new();
    let mut length = 0;
    // The newest first, so that a long older one never takes the place of a newer one.
    for one in all.iter().rev().take(SHOWN) {
        let at = match one.at.as_str() {
            "" => t("unrecorded.no_time", &[]),
            at => at.to_string(),
        };
        let long = if one.is_mixed { LONG_MIXED } else { LONG };
        let words = cut(one.typed.as_deref().unwrap_or(""), long);
        // A second line of a message stays below its first.
        let words = words.replace('\n', "\n  ");
        let item = [t("unrecorded.item", &[("at", &at)]), words].join(" ");
        length += item.chars().count();
        if length > TOGETHER && !items.is_empty() {
            break;
        }
        items.push(item);
    }
    let older = all.len() - items.len();
    items.push(t("unrecorded.head", &[]));
    items.reverse();
    if older > 0 {
        items.push(t("unrecorded.others", &[("n", &older.to_string())]));
    }
    items.join("\n")
}

/// The beginning and the end of a long message, with how much is left out between them.
fn cut(words: &str, (first, last): (usize, usize)) -> String {
    let all: Vec<char> = words.chars().collect();
    if all.len() <= first + last {
        return words.to_string();
    }
    let n = (all.len() - first - last).to_string();
    let first: String = all[..first].iter().collect();
    let last: String = all[all.len() - last..].iter().collect();
    [first, t("unrecorded.cut", &[("n", &n)]), last].join("\n")
}
