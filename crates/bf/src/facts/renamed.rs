//! The ids that a sync gave anew. When two machines counted the same id, the entry of the later one gets the next free
//! number, and its line keeps the ids it had before. The old id then stands for the entry of the other machine. A human
//! who read the list before the sync means their own entry by it, so their words count for an entry with such an id only
//! once the list showed it in their session.

use crate::remote::join::IDS_BEFORE;
use crate::state::flow::{put_before, LIST_SHOWN};
use serde_json::Value;
use std::collections::BTreeSet;

/// The lines of the log of an intent and those of the workspace.
pub struct Renamed<'a> {
    pub own: &'a [Value],
    pub workspace: &'a [Value],
}

fn hides(line: &Value, seq: u64) -> bool {
    let ranges = put_before(line);
    ranges.iter().any(|(from, to)| (*from..=*to).contains(&seq))
}

fn seq(line: &Value) -> u64 {
    line["seq"].as_u64().unwrap_or(0)
}

fn holds(line: &Value, key: &str, id: &str) -> bool {
    let mut all = line[key].as_array().into_iter().flatten();
    all.any(|v| v == id)
}

/// Whether the message knew the line, or none when the logs cannot say. A message in the log of an intent says how many
/// lines the log of the workspace had.
fn knew(said: &Value, in_workspace: bool, line: &Value, there: bool) -> Option<bool> {
    match (in_workspace == there, in_workspace) {
        (true, _) => Some(seq(line) < seq(said) && !hides(said, seq(line))),
        (false, false) => said["count"].as_u64().map(|count| seq(line) <= count),
        (false, true) => None,
    }
}

impl Renamed<'_> {
    /// Every id that stood for another entry before a sync.
    pub fn ids(&self) -> BTreeSet<String> {
        let lines = self.own.iter().chain(self.workspace);
        let ids = lines.filter_map(|l| l[IDS_BEFORE].as_array()).flatten();
        ids.filter_map(|v| v.as_str().map(str::to_string)).collect()
    }

    /// Every line, with whether it lies in the log of the workspace.
    fn lines(&self) -> impl Iterator<Item = (&Value, bool)> {
        let own = self.own.iter().map(|l| (l, false));
        own.chain(self.workspace.iter().map(|l| (l, true)))
    }

    /// Whether a list showed the entry in this session. With `said` only one that the message could know counts.
    pub fn shown(&self, id: &str, session: &str, said: Option<(&Value, bool)>) -> bool {
        self.shown_by(id, said, &|list| list["session"] == session)
    }

    /// The same for the lists of which `counts` says yes.
    pub fn shown_by(
        &self,
        id: &str,
        said: Option<(&Value, bool)>,
        counts: &dyn Fn(&Value) -> bool,
    ) -> bool {
        self.lines().any(|(l, there)| {
            let before = said.is_none_or(|(said, in_workspace)| {
                let known = knew(said, in_workspace, l, there);
                known.unwrap_or_else(|| l["at"].as_str() <= said["at"].as_str())
            });
            l["kind"] == LIST_SHOWN
                && before
                && ["entries", "unsealed", "without_text"]
                    .iter()
                    .any(|key| holds(l, key, id))
                && counts(l)
        })
    }

    /// Whether the human can mean another entry by this id: when they wrote the message `said` a sync had given that one
    /// a new id, and no list had shown the present one in their session. `in_workspace` says which log the message lies in.
    pub fn unsure(&self, id: &str, said: &Value, in_workspace: bool) -> bool {
        let mut had = self.lines().filter(|(l, _)| holds(l, IDS_BEFORE, id));
        let session = said["session"].as_str().unwrap_or("");
        had.any(|(l, there)| knew(said, in_workspace, l, there).unwrap_or(true))
            && !self.shown(id, session, Some((said, in_workspace)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(seq: u64, session: &str) -> Value {
        json!({"kind": "human.turn", "seq": seq, "session": session, "count": 5, "at": "2026-01-01T00:00:09Z"})
    }

    fn list(seq: u64, session: &str, id: &str) -> Value {
        json!({"kind": LIST_SHOWN, "seq": seq, "session": session, "entries": [id], "unsealed": [],
            "at": "2026-01-01T00:00:05Z"})
    }

    #[test]
    fn an_old_id_counts_once_its_new_entry_was_shown_in_the_session() {
        let moved = |seq: u64, was: &str| json!({"kind": "x", "seq": seq, IDS_BEFORE: [was]});
        let workspace = [moved(5, "RP-1"), moved(6, "RP-2")];
        let mut own = vec![list(1, "a", "D-1"), list(2, "b", "D-2"), moved(3, "D-1")];
        let unsure = |own: &[Value], id: &str, said: &Value| {
            let all = Renamed {
                own,
                workspace: &workspace,
            };
            all.unsure(id, said, false)
        };
        // The session that read the present entry means it. The one that read the other entry may not.
        assert!(!unsure(&own, "D-1", &said(9, "a")));
        assert!(unsure(&own, "D-1", &said(9, "b")));
        assert!(!unsure(&own, "D-2", &said(9, "b")));
        // A message that did not know the renamed line speaks of the present entry.
        assert!(!unsure(&own, "D-1", &said(2, "b")));
        let mut apart = said(9, "b");
        apart["put_before"] = json!([{"from": 3, "to": 3}]);
        assert!(!unsure(&own, "D-1", &apart));
        // For an id of the workspace the message says how much of that log there was.
        assert!(unsure(&own, "RP-1", &said(9, "b")));
        assert!(!unsure(&own, "RP-2", &said(9, "b")));
        own.push(list(4, "b", "D-1"));
        assert!(!unsure(&own, "D-1", &said(9, "b")));
        assert!(unsure(&own, "D-1", &said(4, "b")));
    }
}
