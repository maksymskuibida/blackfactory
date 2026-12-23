//! The quick copy of what the workspace log says of the rule files: the accepted texts, the proposals, the asks of the
//! judge and what the human's word closed. The sealed lines are the source. The copy makes itself again from them
//! when the log is not the file it was made from, so a lost copy costs one read of the log.
//!
//! It lies in the state folder. A machine without the key keeps it in the project's local folder.

use super::{rule, watch};
use crate::events::rulefile::{knew, InForce};
use crate::events::{
    load_whole, Place, FIRST_SEAL, RULEFILE_ACCEPTED, RULEFILE_ASKED, RULEFILE_CLOSED,
    RULEFILE_JUDGED, RULEFILE_PROPOSED,
};
use crate::refusal::R;
use crate::store::{layout, Project};
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "rulefiles.json";
/// Beside the copy, one small number: how often an accepted text changed on this machine.
const VERSION_FILE: &str = "rulefiles.version";
/// The format of the copy. A copy of another format is made again.
const FORMAT: u64 = 11;

/// When a recorded message was said. One that waited in the spool got into the log later than that.
pub fn said_at(line: &Value) -> String {
    opt(line, "typed_at").unwrap_or_else(|| text(line, "at"))
}

/// A message of the human that a line rests on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub log: String,
    pub seq: u64,
    pub at: String,
}

/// The accepted text of one rule file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub text: Option<String>,
    /// The text comes from a first sight, which changes no rule.
    pub sight: bool,
    /// Where the file led when it was accepted as a link to another file.
    pub link: Option<String>,
    pub from: String,
    /// The session whose ask, or whose record of the human's word, had it accepted.
    pub by: String,
    /// The version of this copy at which the text last changed.
    pub version: u64,
    /// The settings of a settings file whose own lines an asked change touched, as `section.name`.
    #[serde(default)]
    pub asked: std::collections::BTreeSet<String>,
    /// The human's message that the last asked text of this file rests on. A text the engine ships leaves it.
    pub rests_on: Option<Message>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub path: String,
    /// Both texts, kept only while the proposal is open.
    pub old: Option<String>,
    pub new: Option<String>,
    pub old_sha: String,
    pub new_sha: String,
    /// The text that stood in the file afterwards, when it was not the accepted one.
    pub left_sha: Option<String>,
    pub session: String,
    pub why: String,
    pub open: bool,
    /// The rule that it adds, changes or takes out.
    pub step: rule::Step,
    /// Set for a proposal of the command. The level itself follows from the path.
    pub level: Option<String>,
    /// The rule of an earlier engine's run that it carries over.
    pub carried: Option<rule::Carried>,
    /// What a look into that run found of it.
    pub carried_as: Option<String>,
    /// The rule that it changes or takes out went another way, so the step cannot be made. The human is told so.
    pub overtaken: bool,
    /// The step was made once, so the proposal is done, whatever the file says later.
    pub done: bool,
}

/// One pair of texts the judge was asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub path: String,
    pub old_sha: String,
    pub new_sha: String,
    pub proposal: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub seq: u64,
    pub at: String,
    pub who: String,
    pub pairs: Vec<Pair>,
    pub token_hash: String,
    /// The message that holds the quote.
    pub message: Message,
    pub open: bool,
}

/// The judge's `not asked` for a pair, with the sentence why.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotAsked {
    pub path: String,
    pub old_sha: String,
    pub new_sha: String,
    pub why: String,
    /// The message the ask rested on.
    pub message: Message,
}

/// An entry for the human: the files of a first sight, or an accepted change of the engine's settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub id: String,
    pub paths: Vec<String>,
    /// Those of them that a turn had changed before the first sight.
    pub changed: Vec<String>,
    /// Those of them that are no text, so that nobody watches what they hold.
    pub unread: Vec<String>,
    /// The human took a log in which this machine's key had not sealed these texts.
    #[serde(default)]
    pub taken: bool,
    /// What an accepted change of the settings replaced, and with what.
    #[serde(default)]
    pub texts: Option<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quick {
    format: u64,
    /// The length and the time of the log this copy was made from.
    stamp: (u64, u64),
    pub prefix: String,
    pub version: u64,
    pub files: BTreeMap<String, Held>,
    pub proposals: Vec<Proposal>,
    pub asks: Vec<Ask>,
    pub not_asked: Vec<NotAsked>,
    pub first_sights: Vec<Told>,
    pub settings_changed: Vec<Told>,
    /// The spaces that are archived.
    pub archived: BTreeSet<String>,
    /// The entries that a word of the human closed, with the message that holds the word.
    pub closed: BTreeMap<String, Message>,
}

impl Quick {
    /// The accepted text of the advisor's text. `None` while no line accepts one.
    pub fn policy(&self) -> Option<String> {
        let held = self.files.get(&watch::advice_path(&self.prefix))?;
        Some(held.text.clone().unwrap_or_default())
    }

    /// The accepted text of `path`: `None` inside where the accepted state is "no file".
    pub fn accepted(&self, path: &str) -> Option<String> {
        self.files.get(path).and_then(|h| h.text.clone())
    }

    /// Whether the project's rule files had their first sight.
    pub fn begun(&self) -> bool {
        !self.files.is_empty()
    }

    /// The proposal for this pair of texts, open or not.
    pub fn proposal_of(&self, path: &str, old: &str, new: &str) -> Option<&Proposal> {
        self.proposals
            .iter()
            .find(|p| p.path == path && p.old_sha == old && p.new_sha == new)
    }

    /// The judge's sentence for a pair that was not asked for.
    pub fn why_not(&self, path: &str, old: &str, new: &str) -> Option<&str> {
        self.not_asked
            .iter()
            .rev()
            .find(|n| n.path == path && n.old_sha == old && n.new_sha == new)
            .map(|n| n.why.as_str())
    }
}

/// The folder of the copy: the state folder, or the project's local folder on a machine without the key.
pub fn dir(p: &Project) -> PathBuf {
    match crate::reader::is_reader(p) {
        true => layout::workspace_bf(&p.root),
        false => p.state_dir(),
    }
}

/// The same with no project opened, for a hook that only looks at the version.
pub fn dir_of_root(root: &Path) -> Option<PathBuf> {
    let state = Project::state_dir_of_root(root);
    [state, Some(layout::workspace_bf(root))]
        .into_iter()
        .flatten()
        .find(|d| d.join(VERSION_FILE).is_file())
}

/// How often an accepted text changed here.
pub fn version_in(dir: &Path) -> Option<u64> {
    let text = fs::read_to_string(dir.join(VERSION_FILE)).ok()?;
    text.trim().parse().ok()
}

/// The copy as it lies in `dir`, with no look at the log.
pub fn read(dir: &Path) -> Option<Quick> {
    let q: Quick = serde_json::from_slice(&fs::read(dir.join(FILE)).ok()?).ok()?;
    (q.format == FORMAT).then_some(q)
}

fn stamp(p: &Project) -> (u64, u64) {
    let Ok(meta) = fs::metadata(Place::Workspace.log_path(p)) else {
        return (0, 0);
    };
    let at = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    (meta.len(), at)
}

/// What this process read last where the copy could not serve: a log that says nothing of rule files leaves none, and
/// one command looks more than once.
static LAST: std::sync::Mutex<Option<(PathBuf, Quick)>> = std::sync::Mutex::new(None);

fn last(dir: &Path, stamp: (u64, u64)) -> Option<Quick> {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (of, q) = last.as_ref()?;
    (of == dir && q.stamp == stamp).then(|| q.clone())
}

/// The copy, made again when the log is not the one it was made from. A log that does not verify is an error on
/// a machine with the key, and the copy stays as it was. A reader takes the log as it reads.
pub fn fresh(p: &Project) -> R<Quick> {
    let dir = dir(p);
    let old = read(&dir);
    let stamp = stamp(p);
    if let Some(q) = &old {
        if q.stamp == stamp {
            return Ok(q.clone());
        }
    }
    if stamp == (0, 0) {
        return Ok(Quick::default());
    }
    if let Some(q) = last(&dir, stamp) {
        return Ok(q);
    }
    let log = load_whole(p, Place::Workspace)?;
    if let Some(why) = log.chain_error.as_ref().or(log.head_error.as_ref()) {
        if !crate::reader::is_reader(p) {
            return Err(crate::events::damaged(Place::Workspace, why));
        }
    }
    let mut q = fold(&log.events, &watch::prefix_of(p));
    q.format = FORMAT;
    q.stamp = stamp;
    number(&mut q, old.as_ref());
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((dir.clone(), q.clone()));
    // A log that says nothing of rule files leaves no trace. A copy that cannot be written is made again.
    if q.begun() || old.is_some() || !q.proposals.is_empty() {
        write(&dir, &q);
    }
    Ok(q)
}

/// Make the copy of the state folder from `events`, all lines of the workspace log, whose lock is held. Unlike
/// `fresh` it asks no head, so a state folder that is only being made can have it.
pub fn make(p: &Project, events: &[Value]) {
    let dir = p.state_dir();
    let old = read(&dir);
    let mut q = fold(events, &watch::prefix_of(p));
    q.format = FORMAT;
    q.stamp = stamp(p);
    number(&mut q, old.as_ref());
    if q.begun() || old.is_some() || !q.proposals.is_empty() {
        write(&dir, &q);
    }
}

/// Give each text the version at which it last changed here. A line that a sync moved to another place changes no
/// text, so it changes no version.
fn number(q: &mut Quick, old: Option<&Quick>) {
    let was = old.map_or(0, |o| o.version);
    let next = was + 1;
    let mut changed = old.is_none();
    for (path, held) in &mut q.files {
        match old.and_then(|o| o.files.get(path)) {
            Some(o) if o.text == held.text => held.version = o.version,
            _ => {
                held.version = next;
                changed = true;
            }
        }
    }
    q.version = if changed { next } else { was };
}

fn write(dir: &Path, q: &Quick) {
    let Ok(text) = serde_json::to_vec(q) else {
        return;
    };
    if util::atomic_write(&dir.join(FILE), &text).is_ok() {
        let _ = util::atomic_write(&dir.join(VERSION_FILE), q.version.to_string().as_bytes());
    }
}

fn text(e: &Value, k: &str) -> String {
    e[k].as_str().unwrap_or("").to_string()
}

fn opt(e: &Value, k: &str) -> Option<String> {
    e[k].as_str().map(str::to_string)
}

/// The first seal of a line, which stays when a sync moves the line.
fn first_seal(e: &Value) -> String {
    opt(e, FIRST_SEAL).unwrap_or_else(|| text(e, "h"))
}

fn message_of(e: &Value) -> Message {
    Message {
        log: text(e, "message_log"),
        seq: e["message"].as_u64().unwrap_or(0),
        at: text(e, "message_at"),
    }
}

/// The session of an identity `session/agent`.
fn session_of(who: &str) -> String {
    who.split('/').next().unwrap_or("").to_string()
}

fn pair_of(v: &Value) -> Pair {
    Pair {
        path: text(v, "path"),
        old_sha: text(v, "old_sha256"),
        new_sha: text(v, "new_sha256"),
        proposal: opt(v, "proposal"),
    }
}

/// Everything the lines say, in their order. `prefix` is the factory's folder below the top of the repository, by which
/// the rule file of a space is known.
pub(super) fn fold(events: &[Value], prefix: &str) -> Quick {
    let mut q = Quick {
        prefix: prefix.to_string(),
        ..Quick::default()
    };
    let mut in_force = InForce::reading(events);
    // The line that closed each entry with the latest word.
    let mut closed: BTreeMap<&str, &Value> = BTreeMap::new();
    // The ask of each answer, by the number of the answer's line.
    let mut answered: BTreeMap<u64, usize> = BTreeMap::new();
    for e in events {
        let seq = e["seq"].as_u64().unwrap_or(0);
        match e["kind"].as_str().unwrap_or("") {
            "space.archived" => {
                q.archived.insert(text(e, "space"));
            }
            "space.unarchived" => {
                q.archived.remove(&text(e, "space"));
            }
            RULEFILE_ACCEPTED => {
                if in_force.take(e) {
                    let asked = in_force.asked(e["path"].as_str().unwrap_or(""));
                    let (path, text) = (text(e, "path"), e["text"].as_str().unwrap_or(""));
                    let before = q.accepted(&path).unwrap_or_default();
                    accept(&mut q, e, &answered, asked.map(message_of));
                    let ask = e["judged"].as_u64().and_then(|n| answered.get(&n));
                    let pairs = ask.map_or(&[][..], |i| &q.asks[*i].pairs);
                    for x in q.proposals.iter_mut().filter(|x| x.path == path) {
                        let is_it = |y: &Pair| y.path == path && y.proposal.as_ref() == Some(&x.id);
                        let made = pairs.iter().any(is_it);
                        x.overtaken = !made
                            && match x.done {
                                true => x.overtaken && x.step.stays_overtaken(text),
                                false => x.step.is_overtaken(&before, text),
                            };
                        x.done |= x.step.is_done_in(text);
                    }
                }
            }
            RULEFILE_PROPOSED => {
                let (path, step) = (text(e, "path"), rule::Step::of(e));
                // A sync puts the proposal of another machine behind what was accepted here meanwhile.
                let done = step.replaces.is_some() && rule::is_done(&q, &path, &step);
                let now = q.accepted(&path).unwrap_or_default();
                let overtaken = done && step.is_overtaken(e["old"].as_str().unwrap_or(""), &now);
                q.proposals.push(Proposal {
                    id: text(e, "id"),
                    path,
                    old: opt(e, "old"),
                    new: opt(e, "new"),
                    old_sha: text(e, "old_sha256"),
                    new_sha: text(e, "new_sha256"),
                    left_sha: opt(e, "left_sha256"),
                    session: text(e, "session"),
                    why: text(e, "why"),
                    open: true,
                    step,
                    level: opt(e, "level"),
                    carried: rule::Carried::of(e),
                    carried_as: opt(e, "carried_as"),
                    overtaken,
                    done,
                })
            }
            RULEFILE_ASKED => {
                let pairs: Vec<Pair> = e["pairs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(pair_of)
                    .collect();
                // A newer ask about a file ends the older one about it.
                for a in &mut q.asks {
                    if a.pairs
                        .iter()
                        .any(|x| pairs.iter().any(|y| x.path == y.path))
                    {
                        a.open = false;
                    }
                }
                q.asks.push(Ask {
                    seq,
                    at: text(e, "at"),
                    who: text(e, "who"),
                    pairs,
                    token_hash: text(e, crate::events::TOKEN_HASH),
                    message: message_of(e),
                    open: true,
                });
            }
            RULEFILE_JUDGED => {
                let ask = e["ask"].as_u64();
                if let Some(i) = q.asks.iter().position(|a| Some(a.seq) == ask) {
                    q.asks[i].open = false;
                    answered.insert(seq, i);
                }
                let message = q.asks.iter().find(|a| Some(a.seq) == ask);
                let message = message.map(|a| a.message.clone()).unwrap_or_default();
                for a in e["answers"].as_array().into_iter().flatten() {
                    if a["asked"] == false {
                        let pair = pair_of(a);
                        q.not_asked.push(NotAsked {
                            path: pair.path,
                            old_sha: pair.old_sha,
                            new_sha: pair.new_sha,
                            why: text(a, "why"),
                            message: message.clone(),
                        });
                    }
                }
            }
            RULEFILE_CLOSED => {
                let ids = e["ids"].as_array().into_iter().flatten();
                let ids = ids.filter_map(|v| v.as_str());
                for id in ids {
                    // Of two words of which neither knew the other the one said later counts, else the newer line.
                    let later = closed.get(id).is_none_or(|old| {
                        knew(e, old["seq"].as_u64().unwrap_or(0))
                            || old["message_at"].as_str() <= e["message_at"].as_str()
                    });
                    if later {
                        closed.insert(id, e);
                    }
                }
            }
            _ => {}
        }
    }
    q.closed = closed
        .into_iter()
        .map(|(id, e)| (id.to_string(), message_of(e)))
        .collect();
    // Where the rule stands there again, the step can be proposed again.
    let overtaken: Vec<bool> = q
        .proposals
        .iter()
        .map(|p| p.overtaken && rule::is_done(&q, &p.path, &p.step))
        .collect();
    let in_force: Vec<bool> = q
        .proposals
        .iter()
        .map(|p| match p.step.is_one() {
            true => p.done || rule::is_done(&q, &p.path, &p.step),
            false => {
                let held = q.files.get(&p.path);
                held.is_some_and(|h| super::sha_of(h.text.as_deref()) == p.new_sha)
            }
        })
        .collect();
    let states = overtaken.into_iter().zip(in_force);
    for (p, (overtaken, in_force)) in q.proposals.iter_mut().zip(states) {
        p.overtaken = overtaken;
        p.open = !q.closed.contains_key(&p.id) && (overtaken || !in_force);
        if !p.open {
            (p.old, p.new) = (None, None);
        }
    }
    q
}

fn accept(q: &mut Quick, e: &Value, answered: &BTreeMap<u64, usize>, rests_on: Option<Message>) {
    let path = text(e, "path");
    let from = text(e, "from");
    let ask = e["judged"]
        .as_u64()
        .and_then(|n| answered.get(&n))
        .map(|i| q.asks[*i].clone());
    let was = q.files.remove(&path);
    let link = opt(e, "link").or(was.as_ref().and_then(|w| w.link.clone()));
    let mut asked = std::collections::BTreeSet::new();
    if matches!(from.as_str(), "verdict" | "human") && path.ends_with("policy.toml") {
        let old = was.as_ref().and_then(|w| w.text.as_deref()).unwrap_or("");
        let new = e["text"].as_str().unwrap_or("");
        asked.extend(super::settings_changed_between(old, new));
        asked.extend(was.as_ref().map(|w| w.asked.clone()).unwrap_or_default());
    }
    let by = match (from.as_str(), &ask) {
        ("verdict", Some(a)) => session_of(&a.who),
        ("human", _) => text(e, "session"),
        _ => String::new(),
    };
    let entry = |kind: &str, of: &str| {
        let hash = util::sha256_hex(of.as_bytes());
        format!("{kind}-{}", &hash[..8])
    };
    match from.as_str() {
        "first" | "engine" => {
            // One look writes its lines in one append and gives them one name.
            if let Some(sight) = opt(e, "sight") {
                let id = format!("RF-{sight}");
                // A line for a folder or a file that is not there names no file.
                let named = (!e["text"].is_null()).then(|| path.clone());
                let unread = watch::stands_for_other(e["text"].as_str()).then(|| path.clone());
                let changed = (e["changed"] == true).then(|| path.clone());
                match q.first_sights.iter_mut().find(|s| s.id == id) {
                    Some(s) => {
                        s.paths.extend(named);
                        s.changed.extend(changed);
                        s.unread.extend(unread);
                    }
                    None => q.first_sights.push(Told {
                        id,
                        paths: named.into_iter().collect(),
                        changed: changed.into_iter().collect(),
                        unread: unread.into_iter().collect(),
                        taken: e[crate::events::TAKEN] == true,
                        texts: None,
                    }),
                }
            }
        }
        // The advisor's text is noticed in each intent. The engine's settings have no other entry.
        "verdict" if path.ends_with("policy.toml") => q.settings_changed.push(Told {
            id: entry("RA", &first_seal(e)),
            paths: vec![path.clone()],
            texts: Some(super::settings_shown(
                was.as_ref().and_then(|w| w.text.as_deref()).unwrap_or(""),
                e["text"].as_str().unwrap_or(""),
            )),
            ..Told::default()
        }),
        _ => {}
    }
    q.files.insert(
        path,
        Held {
            text: opt(e, "text"),
            sight: e["sight"].is_string(),
            link,
            from,
            by,
            version: 0,
            asked,
            rests_on,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn accepted(seq: u64, path: &str, text: &str, from: &str) -> Value {
        let mut v = super::super::accepted_line(path, Some(text), from);
        v["kind"] = json!(RULEFILE_ACCEPTED);
        v["seq"] = json!(seq);
        v["h"] = json!(format!("seal {seq}"));
        v
    }

    /// The factory may lie below the top of its repository.
    #[test]
    fn a_rule_of_a_space_takes_no_proposal_of_another_file_off_the_list() {
        let proposed = |n: u64, path: &str| {
            json!({"kind": RULEFILE_PROPOSED, "seq": n, "id": format!("RP-{n}"), "path": path,
                "rule": "Be kind.", "old_sha256": "", "new_sha256": "x"})
        };
        let (one, two) = (
            "a/factory/spaces/one/rules.md",
            "a/factory/spaces/two/rules.md",
        );
        let lines = [
            proposed(1, one),
            proposed(2, two),
            proposed(3, "a/CLAUDE.md"),
            accepted(4, one, "- Be kind.\n", "verdict"),
        ];
        let open: Vec<bool> = fold(&lines, "a/")
            .proposals
            .iter()
            .map(|p| p.open)
            .collect();
        assert_eq!(open, [false, true, true]);
    }

    #[test]
    fn a_text_of_the_engine_keeps_the_message_the_last_asked_text_rests_on() {
        let mut human = accepted(1, "CLAUDE.md", "b", "human");
        human["message"] = json!(7);
        human["message_at"] = json!("2026-01-01T00:00:00Z");
        let q = fold(&[human, accepted(2, "CLAUDE.md", "c", "engine")], "");
        let held = &q.files["CLAUDE.md"];
        assert_eq!(held.text.as_deref(), Some("c"));
        assert_eq!(held.rests_on.as_ref().map(|m| m.seq), Some(7));
    }

    #[test]
    fn of_lines_that_did_not_know_each_other_the_later_word_counts() {
        let said = |seq: u64, text: &str, at: &str| {
            let mut v = accepted(seq, "CLAUDE.md", text, "human");
            v["message"] = json!(seq);
            v["message_at"] = json!(at);
            v
        };
        let moved = |mut v: Value| {
            v["put_before"] = json!([{"from": 1, "to": 1}]);
            v
        };
        let (early, late) = ("2026-01-01T00:00:00Z", "2026-01-01T00:05:00Z");
        let engine = accepted(2, "CLAUDE.md", "b", "engine");
        for (first, second, text, rests) in [
            // An older word, and a line with no word, put nothing back.
            (said(1, "a", late), moved(said(2, "b", early)), "a", 1),
            (said(1, "a", late), moved(engine.clone()), "a", 1),
            (said(1, "a", early), moved(said(2, "b", late)), "b", 2),
            // Words of the same second are not later, so the text before them stays.
            (said(1, "a", late), moved(said(2, "b", late)), "a", 1),
            // A line that knew the one before it counts, whatever the clock said.
            (said(1, "a", late), said(2, "b", early), "b", 2),
            (said(1, "a", late), engine, "b", 1),
        ] {
            let lines = [first, second];
            let q = fold(&lines, "");
            let held = &q.files["CLAUDE.md"];
            assert_eq!(held.text.as_deref(), Some(text), "{lines:?}");
            assert_eq!(
                held.rests_on.as_ref().map(|m| m.seq),
                Some(rests),
                "{lines:?}"
            );
            let by_log = crate::events::rulefile::accepted_in(&lines, "CLAUDE.md").unwrap();
            assert_eq!(by_log.text, held.text);
        }
    }

    #[test]
    fn a_later_word_that_closed_a_text_elsewhere_keeps_it_out_of_force() {
        let (early, late) = ("2026-01-01T00:00:00Z", "2026-01-01T00:05:00Z");
        let asked = |seq: u64, at: &str| {
            let mut v = accepted(seq, "CLAUDE.md", "b", "verdict");
            v["message_at"] = json!(at);
            v
        };
        let closed = |seq: u64, at: &str| {
            json!({"kind": RULEFILE_CLOSED, "seq": seq, "ids": ["RP-1"], "message_at": at,
                "texts": [{"path": "CLAUDE.md", "new_sha256": super::super::sha_of(Some("b"))}]})
        };
        let moved = |mut v: Value| {
            v["put_before"] = json!([{"from": 2, "to": 2}]);
            v
        };
        for (first, second, text) in [
            (asked(2, early), moved(closed(3, late)), "a"),
            (closed(2, late), moved(asked(3, early)), "a"),
            (asked(2, late), moved(closed(3, early)), "b"),
            (closed(2, early), moved(asked(3, late)), "b"),
            // Of one second the line that stands first counts.
            (asked(2, late), moved(closed(3, late)), "b"),
            (closed(2, late), moved(asked(3, late)), "a"),
            // A line that knew the one before it counts, whatever the clock said.
            (closed(2, late), asked(3, early), "b"),
            (asked(2, early), closed(3, late), "b"),
        ] {
            let lines = [accepted(1, "CLAUDE.md", "a", "first"), first, second];
            let q = fold(&lines, "");
            assert_eq!(q.accepted("CLAUDE.md").as_deref(), Some(text), "{lines:?}");
            let by_log = crate::events::rulefile::accepted_in(&lines, "CLAUDE.md").unwrap();
            assert_eq!(by_log.text.as_deref(), Some(text));
        }
    }

    #[test]
    fn a_moved_line_changes_no_version_and_a_new_text_does() {
        let mut one = fold(&[accepted(1, "CLAUDE.md", "a", "first")], "");
        number(&mut one, None);
        let mut moved = fold(&[accepted(9, "CLAUDE.md", "a", "first")], "");
        number(&mut moved, Some(&one));
        assert_eq!(moved.version, one.version);
        let mut next = fold(&[accepted(9, "CLAUDE.md", "b", "verdict")], "");
        number(&mut next, Some(&moved));
        assert!(next.version > one.version);
        assert_eq!(next.files["CLAUDE.md"].version, next.version);
    }

    #[test]
    fn a_proposal_is_open_until_its_text_is_accepted_or_a_word_closes_it() {
        let proposed = |id: &str, new: &str| {
            json!({"kind": RULEFILE_PROPOSED, "id": id, "path": "CLAUDE.md", "old": "a", "new": new,
                "old_sha256": super::super::sha_of(Some("a")), "new_sha256": super::super::sha_of(Some(new))})
        };
        let mut log = vec![
            accepted(1, "CLAUDE.md", "a", "first"),
            proposed("RP-1", "b"),
            proposed("RP-2", "c"),
        ];
        let open = |log: &[Value]| -> Vec<String> {
            let q = fold(log, "");
            let open = q.proposals.iter().filter(|p| p.open);
            open.map(|p| p.id.clone()).collect()
        };
        assert_eq!(open(&log), ["RP-1", "RP-2"]);
        log.push(json!({"kind": RULEFILE_CLOSED, "ids": ["RP-1"]}));
        assert_eq!(open(&log), ["RP-2"]);
        log.push(accepted(5, "CLAUDE.md", "c", "verdict"));
        assert!(open(&log).is_empty());
    }
}
