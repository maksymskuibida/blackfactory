//! The accepted text of a rule file: that of the newest line `rulefile.accepted` for its path, but for a line that a
//! sync moved behind words of the human it did not know.

use super::{load_whole, Place, RULEFILE_ACCEPTED, RULEFILE_CLOSED};
use crate::refusal::R;
use crate::rulefiles::layer;
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What the newest accepted line of a path says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    /// The number of the line in the workspace log.
    pub seq: u64,
    /// The text, or `None` when the accepted change deleted the file.
    pub text: Option<String>,
    /// The SHA-256 of the text, empty without one.
    pub sha256: String,
    /// Where the text comes from, as the line says.
    pub from: String,
}

/// Whether `line` was written with the line `seq` of the same log in view. A line that a sync moved did not know the
/// ones from elsewhere that were put before it.
pub fn knew(line: &Value, seq: u64) -> bool {
    let unknown = crate::flowcmd::events::put_before(line);
    !unknown
        .iter()
        .any(|(from, to)| (*from..=*to).contains(&seq))
}

/// The field of a line `rulefile.closed` with the texts that it left out of force: the path and the hash of each.
pub const CLOSED_TEXTS: &str = "texts";
/// In each of them the hash without the lines on the layer of a carried rule, where the text has such a line.
const PLAIN: &str = "plain_sha256";

/// One text that a word leaves out of force, for the field above. `text` is None where only its hash is known.
pub fn closed_text(path: &str, sha: &str, text: Option<&str>) -> Value {
    let mut out = json!({"path": path, "new_sha256": sha});
    if let Some(plain) = text.and_then(plain_sha) {
        out[PLAIN] = json!(plain);
    }
    out
}

/// The hash of a text without those lines, or None when it has none. Two machines write the same rule with another line
/// when only one of them has the old run.
fn plain_sha(text: &str) -> Option<String> {
    let plain = layer::without(text);
    (plain != text).then(|| crate::util::sha256_hex(plain.as_bytes()))
}

/// The lines that accepted a text on words of the human, while a later word closed the change to that same text on
/// another machine. Neither line knew the other, so the time of the words decides, and of one second the line that
/// stands first counts.
fn closed_later(events: &[Value]) -> Vec<&Value> {
    let closings = events.iter().filter(|e| e["kind"] == RULEFILE_CLOSED);
    let closings: Vec<&Value> = closings.collect();
    if closings.is_empty() {
        return Vec::new();
    }
    let seq = |e: &Value| e["seq"].as_u64().unwrap_or(0);
    let accepted = events.iter().filter(|e| {
        e["kind"] == RULEFILE_ACCEPTED && matches!(e["from"].as_str(), Some("verdict" | "human"))
    });
    let is_closed = |e: &&Value| {
        let hash = e["sha256"].as_str().unwrap_or("");
        let plain = std::cell::OnceCell::new();
        let plain = || {
            plain.get_or_init(|| {
                let without = e["text"].as_str().and_then(plain_sha);
                without.unwrap_or_else(|| hash.to_string())
            })
        };
        let mut of_it = closings.iter().filter(|c| {
            let mut texts = c[CLOSED_TEXTS].as_array().into_iter().flatten();
            texts.any(|x| {
                let closed = x[PLAIN].as_str().or(x["new_sha256"].as_str());
                x["path"] == e["path"] && (x["new_sha256"] == hash || closed == Some(plain()))
            })
        });
        let said = e["message_at"].as_str();
        of_it.any(|c| match seq(c) > seq(e) {
            true => !knew(c, seq(e)) && c["message_at"].as_str() > said,
            false => !knew(e, seq(c)) && c["message_at"].as_str() >= said,
        })
    };
    accepted.filter(is_closed).collect()
}

/// The texts that count no more because a later word closed them on another machine: the path and the hash of each.
pub fn closed_texts(events: &[Value]) -> BTreeSet<(String, String)> {
    let of = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    let closed = closed_later(events).into_iter();
    closed.map(|e| (of(e, "path"), of(e, "sha256"))).collect()
}

/// The accepted line that counts for each path, while the lines are read in their order.
pub struct InForce<'a> {
    paths: BTreeMap<&'a str, One<'a>>,
    /// The lines that count for nothing, by their numbers.
    closed: BTreeSet<u64>,
}

struct One<'a> {
    line: &'a Value,
    /// The newest line that rests on a message of the human, this one or one before it.
    asked: Option<&'a Value>,
}

impl<'a> InForce<'a> {
    pub fn of(events: &'a [Value]) -> InForce<'a> {
        let mut all = InForce::reading(events);
        for e in events.iter().filter(|e| e["kind"] == RULEFILE_ACCEPTED) {
            all.take(e);
        }
        all
    }

    /// Nothing taken in yet, for a caller that takes the lines of `events` one by one.
    pub fn reading(events: &'a [Value]) -> InForce<'a> {
        let closed = closed_later(events);
        InForce {
            paths: BTreeMap::new(),
            closed: closed.iter().filter_map(|e| e["seq"].as_u64()).collect(),
        }
    }

    /// Take one accepted line in, and say whether it counts from now on. The newest one does. But a line that did not
    /// know a text the human asked for replaces it only when it rests on a later message itself. The times are whole
    /// seconds, so of two messages of one second neither is later, and the text that stands first stays.
    pub fn take(&mut self, line: &'a Value) -> bool {
        if line["seq"]
            .as_u64()
            .is_some_and(|n| self.closed.contains(&n))
        {
            return false;
        }
        let path = line["path"].as_str().unwrap_or("");
        let asked = self.paths.get(path).and_then(|one| one.asked);
        let names = matches!(line["from"].as_str(), Some("verdict" | "human"));
        if let Some(old) = asked.filter(|old| !knew(line, old["seq"].as_u64().unwrap_or(0))) {
            if !names || line["message_at"].as_str() <= old["message_at"].as_str() {
                return false;
            }
        }
        let asked = if names { Some(line) } else { asked };
        self.paths.insert(path, One { line, asked });
        true
    }

    pub fn line(&self, path: &str) -> Option<&'a Value> {
        self.paths.get(path).map(|one| one.line)
    }

    /// The line with the message that the text of `path` rests on.
    pub fn asked(&self, path: &str) -> Option<&'a Value> {
        self.paths.get(path).and_then(|one| one.asked)
    }

    /// The path and the line of each.
    pub fn all(&self) -> impl Iterator<Item = (&'a str, &'a Value)> + '_ {
        self.paths.iter().map(|(path, one)| (*path, one.line))
    }
}

/// The accepted text of `path`, a path from the top of the factory's repository, or `None` when no line accepts
/// one yet. On a machine with the key a workspace log that does not verify is an error. A reader takes the log as
/// it reads.
pub fn accepted_text(p: &Project, path: &str) -> R<Option<Accepted>> {
    let log = load_whole(p, Place::Workspace)?;
    if let Some(why) = log.chain_error.as_ref().or(log.head_error.as_ref()) {
        if !crate::reader::is_reader(p) {
            return Err(super::damaged(Place::Workspace, why));
        }
    }
    Ok(accepted_in(&log.events, path))
}

/// The same from the events of a workspace log that the caller has read and checked.
pub fn accepted_in(events: &[Value], path: &str) -> Option<Accepted> {
    let e = InForce::of(events).line(path)?;
    let text_of = |k: &str| e[k].as_str().map(str::to_string);
    Some(Accepted {
        seq: e["seq"].as_u64().unwrap_or(0),
        text: text_of("text"),
        sha256: text_of("sha256").unwrap_or_default(),
        from: text_of("from").unwrap_or_default(),
    })
}

/// The first accepted texts of the rule files that have no line yet, as the lines to append. They go into the append
/// that carries the state folder of an older engine over, under the lock of the workspace log: `events` are the
/// lines so far, and nothing here reads or writes the log.
pub fn first_texts(p: &Project, events: &[Value]) -> Vec<(String, Value)> {
    crate::rulefiles::propose::first_texts(p, events)
}

/// Write what the engine keeps of the accepted texts from these lines, which are all lines of the workspace log. Its
/// lock is held.
pub fn write_copies(p: &Project, events: &[Value]) -> R<()> {
    crate::rulefiles::quick::make(p, events);
    let policy = path_of(p, &crate::store::layout::policy_file(&p.root));
    // The copy of an engine of before steps in where no accepted text reads. One that was deleted has none.
    if accepted_in(events, &policy).is_some_and(|a| a.text.is_none()) {
        let _ = std::fs::remove_file(p.accepted_policy_path());
    }
    if came_with_a_taken_log(events, &policy) {
        crate::store::programs::note(p)?;
    }
    Ok(())
}

/// The path of a file of the project from the top of the factory's repository.
fn path_of(p: &Project, file: &std::path::Path) -> String {
    let below = file.strip_prefix(&p.root).unwrap_or(file);
    let prefix = crate::rulefiles::watch::prefix_of(p);
    format!("{prefix}{}", below.to_string_lossy())
}

fn came_with_a_taken_log(events: &[Value], path: &str) -> bool {
    let line = InForce::of(events).line(path);
    line.is_some_and(|e| e[super::TAKEN] == true)
}

/// The rule files whose newest accepted text `key` did not seal, or which is not the one this machine knew, in a log
/// that does not verify and is sealed anew. The texts stay in force, because the human took the log. Gives the paths,
/// and the lines that say each text once more: they make one entry for the human that names the files.
pub(super) fn unproven(
    p: &Project,
    events: &[Value],
    key: &str,
) -> (Vec<String>, Vec<(String, Value)>) {
    // The seals are looked at in the order of the lines.
    let mut seals = super::Seals::new(key);
    let mut sealed = std::collections::BTreeSet::new();
    for e in events.iter().filter(|e| e["kind"] == RULEFILE_ACCEPTED) {
        if seals.hold(e) {
            sealed.insert(e["seq"].as_u64());
        }
    }
    let known = crate::rulefiles::quick::read(&p.state_dir());
    let is_known = |path: &str, e: &Value| {
        let text = known.as_ref().map(|q| q.accepted(path));
        text.is_none_or(|text| text.as_deref() == e["text"].as_str())
    };
    let sight = crate::util::random_hex(4).unwrap_or_default();
    let (mut paths, mut lines) = (Vec::new(), Vec::new());
    for (path, e) in InForce::of(events).all() {
        let holds = sealed.contains(&e["seq"].as_u64());
        if holds && is_known(path, e) {
            continue;
        }
        // The line of a folder, or of a file that is not there, names no file.
        if e["text"].is_string() {
            paths.push(path.to_string());
        }
        let mut line = {
            let from = if e["from"] == "engine" {
                "engine"
            } else {
                "first"
            };
            crate::rulefiles::accepted_line(path, e["text"].as_str(), from)
        };
        line["sight"] = serde_json::json!(sight);
        line[super::TAKEN] = serde_json::json!(true);
        if e["link"].is_string() {
            line["link"] = e["link"].clone();
        }
        lines.push((RULEFILE_ACCEPTED.to_string(), line));
    }
    (paths, lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_newest_accepted_line_of_the_path_counts() {
        let line = |seq: u64, path: &str, text: Option<&str>| {
            let mut e =
                json!({"kind": RULEFILE_ACCEPTED, "seq": seq, "path": path, "from": "first"});
            if let Some(t) = text {
                e["text"] = json!(t);
            }
            e
        };
        let mut events = vec![
            line(1, "a.md", Some("one")),
            line(2, "b.md", Some("other")),
            line(3, "a.md", Some("two")),
            json!({"kind": "rulefile.proposed", "seq": 4, "path": "a.md", "text": "three"}),
        ];
        let of = |events: &[Value], path: &str| accepted_in(events, path).map(|a| (a.seq, a.text));
        assert_eq!(of(&events, "a.md"), Some((3, Some("two".into()))));
        assert_eq!(of(&events, "c.md"), None);
        // An accepted deletion is a line without a text, and is not the same as no line.
        events.push(line(5, "a.md", None));
        assert_eq!(of(&events, "a.md"), Some((5, None)));
    }
}
