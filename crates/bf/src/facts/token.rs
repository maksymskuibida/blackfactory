//! The one-use tokens of the verifier and of the judge. The text of a token is printed once and lies in no file:
//! the line that opens the act holds its SHA-256. So a token counts on every machine that has the line, and it
//! counts while its act is open.

use crate::events::{INTENT_LINES, PUT_BEFORE, TOKEN_HASH};
use crate::refusal::R;
use crate::store::Project;
use serde_json::Value;

/// A new token.
pub fn fresh() -> R<String> {
    Ok(crate::util::random_hex(12)?)
}

/// What the line that opens the act holds of the token, in the field `TOKEN_HASH`.
pub fn hash(token: &str) -> String {
    crate::util::sha256_hex(token.trim().as_bytes())
}

/// Whether the line was written for this token.
pub fn is_of(line: &Value, token: &str) -> bool {
    !token.trim().is_empty() && line[TOKEN_HASH].as_str() == Some(hash(token).as_str())
}

/// The newest line of the kind `asked`, when it was written for `token` and no later line closes it. `closes`
/// says whether a line closes the ask with that number: an answer, or a refused try.
pub fn open_ask<'a>(
    lines: &'a [Value],
    asked: &str,
    closes: impl Fn(&Value, u64) -> bool,
    token: &str,
) -> Option<&'a Value> {
    let at = lines.iter().rposition(|e| e["kind"] == asked)?;
    let (ask, seq) = (&lines[at], lines[at]["seq"].as_u64()?);
    (is_of(ask, token) && !lines[at + 1..].iter().any(|e| closes(e, seq))).then_some(ask)
}

/// Whether the log of the intent in hand may hold a line for the token: a look at its bytes, so that the search
/// for the intent of a token checks no other log.
pub fn may_be_in(p: &Project, token: &str) -> bool {
    let hash = hash(token);
    let holds = |bytes: Vec<u8>| bytes.windows(hash.len()).any(|w| w == hash.as_bytes());
    // The older lines of a log that was split lie in its closed parts.
    let split = p.log_path().with_file_name("parts").is_dir();
    split || std::fs::read(p.log_path()).is_ok_and(holds)
}

/// Which acts of an intent are over because the intent was archived. They stay over when it is brought back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ended {
    /// The number of lines the log had when the intent was archived last.
    lines: u64,
    /// When that was.
    at: String,
}

impl Ended {
    /// Everything up to this line is over.
    #[cfg(test)]
    pub fn after(lines: u64) -> Ended {
        Ended {
            lines,
            ..Ended::default()
        }
    }

    /// Whether the act that this line opened is over. A sync puts lines that were written before the archive, on
    /// another machine, after it: those are over too.
    pub fn is_over(&self, line: &Value) -> bool {
        let moved = line.get(PUT_BEFORE).is_some();
        let older = line["at"]
            .as_str()
            .is_some_and(|written| written < self.at.as_str());
        line["seq"].as_u64().is_none_or(|seq| seq <= self.lines) || (moved && older)
    }
}

/// What the last archive of the intent in hand ended. `lines` is its log. With a workspace log that cannot be read or
/// does not verify every act counts as over.
pub fn ended_by_archive(p: &Project, lines: &[Value]) -> Ended {
    match crate::events::load_whole(p, crate::events::Place::Workspace) {
        // A machine without the key checks no seal and takes the log as it reads.
        Ok(log) if (log.chain_ok && log.head_error.is_none()) || crate::reader::is_reader(p) => {
            ended_in(&log.events, p.space(), p.intent(), lines)
        }
        _ => Ended {
            lines: u64::MAX,
            at: String::new(),
        },
    }
}

fn ended_in(workspace: &[Value], space: &str, intent: &str, lines: &[Value]) -> Ended {
    let archived = workspace
        .iter()
        .rev()
        .find(|e| e["kind"] == "intent.archived" && e["space"] == space && e["intent"] == intent);
    let Some(archived) = archived else {
        return Ended::default();
    };
    let at = archived["at"].as_str().unwrap_or("").to_string();
    // An engine of before wrote no number: then the time of the lines says which came first.
    let counted = archived[INTENT_LINES].as_u64().unwrap_or_else(|| {
        let before = |e: &&Value| e["at"].as_str().unwrap_or("") <= at.as_str();
        let last = lines.iter().rev().find(before);
        last.map_or(0, |e| e["seq"].as_u64().unwrap_or(0))
    });
    Ended { lines: counted, at }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn of_the_lines_after_an_archive_only_older_moved_ones_are_over() {
        let ended = Ended {
            lines: 1,
            at: "2026-01-03".to_string(),
        };
        let line = |seq: u64, at: &str, moved: bool| {
            let mut e = json!({"seq": seq, "at": at});
            if moved {
                e[PUT_BEFORE] = json!([{"from": 1, "to": 1}]);
            }
            e
        };
        assert!(ended.is_over(&line(1, "2026-01-01", false)));
        assert!(ended.is_over(&line(3, "2026-01-02", true)));
        // Started here after the intent was brought back, with an older moved line behind it.
        assert!(!ended.is_over(&line(2, "2026-01-04", false)));
        assert!(!ended.is_over(&line(4, "2026-01-05", true)));
        assert!(!Ended::default().is_over(&line(1, "2026-01-01", true)));
    }

    #[test]
    fn an_archived_intent_ends_what_stood_before_it_with_and_without_the_number() {
        let line = |seq: u64, at: &str| json!({"seq": seq, "at": at});
        let lines = [line(1, "1"), line(2, "2"), line(3, "4")];
        let mut archived =
            json!({"kind": "intent.archived", "space": "s", "intent": "i", "at": "3"});
        let ended = |w: &[Value], i: &str| ended_in(w, "s", i, &lines).lines;
        assert_eq!(ended(&[archived.clone()], "i"), 2);
        assert_eq!(ended(&[archived.clone()], "other"), 0);
        archived[INTENT_LINES] = json!(1);
        assert_eq!(ended(&[archived], "i"), 1);
    }

    #[test]
    fn an_ask_is_open_until_a_line_closes_it_or_a_newer_one_is_asked() {
        let ask = |seq: u64, t: &str| json!({"kind": "asked", "seq": seq, TOKEN_HASH: hash(t)});
        let closes = |e: &Value, seq: u64| e["ask"].as_u64() == Some(seq);
        let mut lines = vec![ask(1, "one")];
        let open = |lines: &[Value], t: &str| {
            open_ask(lines, "asked", closes, t).and_then(|a| a["seq"].as_u64())
        };
        assert_eq!(open(&lines, "one"), Some(1));
        assert_eq!(open(&lines, ""), None);
        lines.push(ask(2, "two"));
        assert_eq!((open(&lines, "one"), open(&lines, "two")), (None, Some(2)));
        lines.push(json!({"kind": "refused", "seq": 3, "ask": 1}));
        assert_eq!(open(&lines, "two"), Some(2));
        lines.push(json!({"kind": "refused", "seq": 4, "ask": 2}));
        assert_eq!(open(&lines, "two"), None);
        // An ask of an engine of before holds no hash: its token is over.
        lines.push(json!({"kind": "asked", "seq": 5}));
        assert_eq!((open(&lines, "two"), open(&lines, "")), (None, None));
    }
}
