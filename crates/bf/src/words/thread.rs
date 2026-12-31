//! What a session reads of the comments on a page: which of them are a press of the human on a button of the page.
//!
//! In a cloud session a press reaches an idle session as a notice without its words, and they stand only in the thread. The
//! hook after a tool is given the whole answer of the tool that reads it, which the session cannot change. A field that is
//! missing, or that has a value nobody has seen on a press, says "not taken".

use super::done::{sent_in_comment, Sent};
use super::host::{is_subagent, payload_session};
use crate::adapter::DATA;
use crate::util::secs_of;
use serde_json::{json, Value};

/// The field of a line of the log that says that the message was taken from the thread of a page, with the id of the comment.
pub const FROM_THREAD: &str = "from_page_thread";

/// A press as the thread holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub comment: String,
    pub thread: String,
    /// When the comment was written, and when the app sent it to Claude, in seconds.
    pub at: u64,
    pub sent_at: u64,
    /// The whole text of the comment.
    pub text: String,
}

impl Press {
    /// What the log keeps of it beside the words. A comment cannot be younger than its reading.
    pub fn for_log(&self, artifact: &str, now: u64) -> Value {
        json!({
            "comment": self.comment,
            "thread": self.thread,
            "artifact": artifact,
            "at": self.at.min(now),
            "sent_at": self.sent_at,
        })
    }

    pub fn sent(&self) -> Option<Sent> {
        sent_in_comment(&self.text)
    }
}

/// Why something in the answer was not taken.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Not {
    /// Another server gave the answer than that of the platform.
    Server,
    /// An agent read the thread, or a session without an id.
    Reader,
    /// The answer has not the form that is known.
    Form,
    /// The comment has the words of a press, and this field is missing or has no value that a press has.
    Field(&'static str),
    /// A session wrote the words of a press.
    BySession,
    /// A comment that no button sent.
    ByHand,
}

/// What the answer of the tool holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The presses, the oldest first.
    pub presses: Vec<Press>,
    pub not: Vec<Not>,
    /// The presses in threads of which only the first comment was given.
    pub cut: Vec<Press>,
}

/// Whether the call is one of the tool that reads the comments of a page.
pub fn is_reading(payload: &Value) -> bool {
    payload["tool_name"] == DATA.comments_tool && payload["hook_event_name"] == "PostToolUse"
}

/// The id of the artifact that a call or a link names: the one id in it, or none where there are more. The platform prints a link
/// with a short form of the id, and names the page by the long one everywhere else.
pub fn artifact_in(text: &str) -> Option<String> {
    let place = text.split(['?', '#']).next().unwrap_or("");
    let is_of_id = |c: char| c.is_ascii_hexdigit() || c == '-';
    let long = place.split(|c: char| !is_of_id(c)).filter(|x| is_uuid(x));
    let mut ids = long.map(str::to_ascii_lowercase).chain(short_id_in(place));
    let id = ids.next()?;
    ids.next().is_none().then_some(id)
}

/// The id in the part of a link right after `/artifact/`, where it is the same number written in base 58.
fn short_id_in(link: &str) -> Option<String> {
    const DIGITS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let (_, path) = link.split_once("://")?;
    let (_, rest) = path.split_once("/artifact/")?;
    let short = rest.split('/').next()?;
    // An id that begins with a small number is a little shorter. A word of the title is not that long.
    if !(20..=22).contains(&short.len()) {
        return None;
    }
    let number = short.bytes().try_fold(0u128, |sum, b| {
        let digit = DIGITS.iter().position(|d| *d == b)?;
        sum.checked_mul(58)?.checked_add(digit as u128)
    })?;
    let hex = format!("{number:032x}");
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    Some(parts.join("-"))
}

fn is_uuid(x: &str) -> bool {
    let parts: Vec<usize> = x.split('-').map(str::len).collect();
    parts == [8, 4, 4, 4, 12]
}

/// The artifact whose comments the call asked for.
pub fn artifact_read(payload: &Value) -> Option<String> {
    let slug = payload["tool_input"]["slug"].as_str()?;
    artifact_in(slug).filter(|_| !slug.contains(['?', '#']))
}

/// What the answer of the tool holds, as the hook was given it.
pub fn read(payload: &Value) -> Found {
    let only = |not: Not| Found {
        not: vec![not],
        ..Found::default()
    };
    let server = &payload["mcp_server"];
    if server["name"] != DATA.comments_server || server["source"] != DATA.comments_source {
        return only(Not::Server);
    }
    if is_subagent(payload) || payload_session(payload).is_empty() {
        return only(Not::Reader);
    }
    // The platform's server gives one text, and one of the machine a list of blocks.
    let text = payload["tool_response"].as_str().unwrap_or("");
    let Ok(answer) = serde_json::from_str::<Value>(text) else {
        return only(Not::Form);
    };
    let mut found = Found::default();
    match (&answer["thread"], &answer["threads"]) {
        (thread @ Value::Object(_), Value::Null) => {
            let asked = &payload["tool_input"]["thread"];
            let Some(comments) = thread["comments"].as_array() else {
                return only(Not::Form);
            };
            // Fewer comments than the thread says it has can leave out a condition or a stop.
            let count = &thread["comment_count"];
            let is_whole = count.is_null() || *count == comments.len();
            if (!asked.is_null() && *asked != thread["id"]) || !is_whole {
                return only(Not::Form);
            }
            for comment in comments {
                found.take(comment, &thread["id"]);
            }
        }
        (Value::Null, Value::Array(threads)) => {
            for thread in threads {
                found.take(&thread["first_comment"], &thread["id"]);
                // The comments that are not given can hold a condition or a stop.
                if thread["comment_count"] != 1 {
                    let is_of = |press: &mut Press| Some(&*press.thread) == thread["id"].as_str();
                    found.cut.extend(found.presses.pop_if(is_of));
                }
            }
        }
        _ => return only(Not::Form),
    }
    found.presses.sort_by_key(|press| press.at);
    found
}

impl Found {
    fn take(&mut self, comment: &Value, thread: &Value) {
        match press_in(comment, thread) {
            Ok(Some(press)) => self.presses.push(press),
            Ok(None) => {}
            Err(not) => self.not.push(not),
        }
    }
}

/// The press that a comment is. None for what a session wrote.
fn press_in(comment: &Value, thread: &Value) -> Result<Option<Press>, Not> {
    let text = unwrapped(comment["text"].as_str().unwrap_or(""));
    let is_press = text.is_some_and(|text| sent_in_comment(text).is_some());
    let role = &comment["author_role"];
    if role == "assistant" {
        return match is_press {
            true => Err(Not::BySession),
            false => Ok(None),
        };
    }
    let Some(text) = text else {
        return Err(Not::Field("text"));
    };
    if !is_press {
        return Err(Not::ByHand);
    }
    let field = |is_known: bool, name: &'static str| match is_known {
        true => Ok(()),
        false => Err(Not::Field(name)),
    };
    // A press has no role. One that nobody has seen on a press can be anybody's.
    field(role.is_null(), "author_role")?;
    field(comment["source"] == "page", "source")?;
    field(comment["author_access"] == "owner", "author_access")?;
    // The real press has none of these. An edited text is not the one that the button sent.
    let is_unset = |name: &str, plain: bool| comment[name].is_null() || comment[name] == plain;
    field(is_unset("by_user", true), "by_user")?;
    field(is_unset("deleted", false), "deleted")?;
    field(comment["edited_at"].is_null(), "edited_at")?;
    let second = |name: &'static str| {
        let at = comment[name].as_str().and_then(secs_of);
        at.ok_or(Not::Field(name))
    };
    Ok(Some(Press {
        comment: id_in(&comment["id"]).ok_or(Not::Field("id"))?,
        thread: id_in(thread).ok_or(Not::Field("thread"))?,
        at: second("created_at")?,
        sent_at: second("to_claude_at")?,
        text: text.to_string(),
    }))
}

/// An id as the platform writes one. Any other text could put words of a stranger into what the session is told.
fn id_in(v: &Value) -> Option<String> {
    let id = v.as_str()?;
    is_uuid(id)
        .then(|| id.to_ascii_lowercase())
        .filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
}

/// The words in the one tag that the platform puts around the text of a comment. The end of the tag's name is another one in
/// each answer.
fn unwrapped(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('<')?.strip_prefix(DATA.comment_tag)?;
    let (token, rest) = rest.split_once('>')?;
    let is_token = token.len() >= 8 && token.bytes().all(|b| b.is_ascii_alphanumeric());
    let end = ["</", DATA.comment_tag, token, ">"].concat();
    let words = rest.strip_suffix(end.as_str())?;
    (is_token && !words.contains(DATA.comment_tag)).then_some(words)
}

/// Whether a prompt is the notice that something waits for the session, which does not say what.
pub fn is_queue_notice(prompt: &str) -> bool {
    prompt.contains(DATA.queue_notice)
}
