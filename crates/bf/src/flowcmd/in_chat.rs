//! `bf page set gate-NAME --chat`: a gate whose whole text was shown in the chat, where no page can be published.
//!
//! It counts as the link of the page does, for the opening it follows and for nothing later. The engine looks in the
//! transcript whether the promises stand in the chat, and says so when some do not. It refuses nothing for that.

use super::events::{self, GATE_OPENED, PAGE_PUBLISHED};
use super::gather::gather_log;
use crate::context::caller::origin::spoken;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// What stands in the place of the link.
pub const IN_CHAT: &str = "chat";

/// The harness writes what Claude said into the transcript a moment later, so words that are missing are looked for again
/// this long.
const WRITTEN_LATE: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// Record that the gate of the page `page` was shown in the chat. The answer has the line for promises that the chat
/// does not hold.
pub fn set(cx: &mut Cx, page: &str, session: Option<&str>) -> R<(Value, Option<String>)> {
    crate::state::fold::require_sound(cx.state_now()?)?;
    let g = gather_log(cx)?;
    let of_page = |gate: &str| events::page_name(gate) == page;
    let Some(opened) = g.log.opened.iter().rev().find(|o| of_page(&o.gate)) else {
        return Err(from_key("flowcmd.chat.not_open", &[("page", page)]));
    };
    let p = cx.project().clone();
    let raw = cx.log_lines()?;
    let mut lines = raw.iter().rev();
    let line = lines.find(|l| l["kind"] == GATE_OPENED && l["gate"] == opened.gate.as_str());
    let since = line.and_then(|l| l["at"].as_str()).and_then(util::secs_of);
    // Without a transcript the engine cannot tell, and names none.
    let missing = || -> Vec<&str> {
        let (Some(session), Some(since)) = (session, since) else {
            return Vec::new();
        };
        let Some(said) = spoken::since(&p, session, since) else {
            return Vec::new();
        };
        let said = letters(&said);
        let gone = opened.snapshot.iter();
        let gone = gone.filter(|s| !said.contains(&sentence(&s.text)));
        gone.map(|s| s.id.as_str()).collect()
    };
    let mut not_seen = missing();
    let began = Instant::now();
    while !not_seen.is_empty() && began.elapsed() < WRITTEN_LATE {
        std::thread::sleep(LOOK_AGAIN);
        not_seen = missing();
    }
    let missing = not_seen;
    let warning = (!missing.is_empty()).then(|| {
        let ids = missing.join(", ");
        t("flowcmd.chat.not_seen", &[("ids", &ids), ("page", page)])
    });
    let shows = opened.page_data_hash.clone();
    crate::context::record::append(
        cx.project(),
        PAGE_PUBLISHED,
        json!({"name": page, "url": IN_CHAT, "shows": shows}),
    )?;
    let v = json!({"name": page, "url": IN_CHAT, "in_chat": true, "not_seen": missing});
    Ok((v, warning))
}

/// The sentence of a promise. Its text begins with its line in the record: `- ID | kind | The sentence.`
fn sentence(text: &str) -> String {
    let line = text.lines().next().unwrap_or("");
    letters(line.splitn(3, '|').last().unwrap_or(""))
}

/// The letters and digits of a text, so that marks and line ends of the chat make no difference.
fn letters(text: &str) -> String {
    let kept = text.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}
