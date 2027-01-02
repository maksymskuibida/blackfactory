//! The events of the one flow as the log holds them, and the plain data the deciding function reads.
//!
//! A line of the log is a JSON object whose own fields sit beside the engine's (`seq`, `at`, `kind`, `prev`,
//! `h`), so a payload field never carries one of those names: the kind of a gate is `gate_kind` and the kind
//! of a verdict is `verdict`. A line of a kind this module does not know is left out, so the old kinds and the
//! kinds of other parts pass through. Every decoded event keeps the order of the log.
//!
//! Each command that writes an event builds its payload with the function of this module, so what is
//! written and what is read cannot drift apart.

pub use super::decode::{decode, decode_with};
pub use super::rounds::Round;
use super::said::Said;
use super::snapshot::{from_json, to_json, Snap};
use crate::events::PUT_BEFORE;
use crate::flow::decide::{
    in_ranges, Act, Content, Ev, GateKind, JudgeMode, NoWhy, RepoContent, Shown, VerdictKind,
    VerifyItem,
};
pub use crate::log::kinds::flow::{
    BEGUN, CHANGE_FILED, CHECKS, CLEANUP_ADDED, CLEANUP_REMOVED, CLEANUP_STAYS, DECISION_ADDED,
    ENTRY_REDONE, GATE_OPENED, LIST_SHOWN, MODE_SET, OUTSIDE_GIT, PAGE_PUBLISHED, POLICY_NOTICED,
    REMINDER_GIVEN, SETTLES, VERDICT_ASKED, VERDICT_GIVEN, VERDICT_REFUSED, VERIFY_ABANDONED,
    VERIFY_RECORDED, VERIFY_STARTED, WORD_RECORDED,
};
use crate::log::kinds::{Flow, Name};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The words a page shows for an entry of the open list or of the notes that was filed without the human:
/// a decision of Claude's or a change of the policy file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryText {
    /// `decision` or `policy`.
    pub kind: String,
    /// What it is about in a few words, where `what` says more around it. Empty: the first line of `what` says it.
    pub title: String,
    pub what: String,
    pub why: String,
    pub undo: String,
    pub cost: String,
    pub who: String,
    /// Both texts of a change of a rule file or of the policy.
    pub was: String,
    pub now: String,
    /// Long lists that stand behind folds: the first line of each is its name.
    pub folds: Vec<String>,
}

/// The words of a decision. One about files that git does not keep has their names as folds.
pub(super) fn decision_text(ev: &Value) -> EntryText {
    let listed = ev[OUTSIDE_GIT]["listed"].as_array();
    let folds = listed.into_iter().flatten().filter_map(|x| x.as_str());
    EntryText {
        kind: "decision".into(),
        what: s(ev, "what").to_string(),
        why: s(ev, "why").to_string(),
        undo: s(ev, "undo").to_string(),
        cost: s(ev, "redo_cost").to_string(),
        who: s(ev, "who").to_string(),
        folds: folds.map(str::to_string).collect(),
        ..EntryText::default()
    }
}

/// One opening of a gate, as the log recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub gate: String,
    pub kind: GateKind,
    pub snapshot: Vec<Snap>,
    pub page_data_hash: String,
}

/// The fields of the line of a link that hold what was checked of an article: the hash of the data it was built from, that of the
/// built file, and that of the report of whoever read it.
pub const SHOWS: &str = "shows";
pub const PAGE_HASH: &str = "page_hash";
pub const REPORT: &str = "report";
/// What stands in the place of the link of a gate that was shown in the chat.
pub const IN_CHAT: &str = "chat";
/// The removed promises that a page says are gone, with the words that they had: in the line of an opening those of the gate's own
/// page, in that of a link those of the article, and in the page data each with the entry that shows it.
pub const REMOVED: &str = "removed";
/// The field of that line, and of the word of a yes to such a page, that holds the hash of the manifest.
pub const MANIFEST: &str = "manifest";

/// An article that is the page of a gate, as `bf page set --built` recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub page_hash: String,
    /// The report of a reader is on it.
    pub has_report: bool,
}

/// The article that a yes to a gate was about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastYes {
    /// The hash of its manifest, which was kept with the yes.
    Kept(String),
    /// There was one, and its manifest was not kept.
    Lost,
    /// None was recorded in that round when the human spoke.
    NoArticle,
}

/// What the commands read of the log besides the events the function takes.
#[derive(Clone, Debug, Default)]
pub struct Decoded {
    pub events: Vec<Ev>,
    /// The mode the intent started in.
    pub start_mode: Option<JudgeMode>,
    /// Every opening of every gate, in order.
    pub opened: Vec<Opened>,
    /// The latest link of each gate's page, by gate name.
    pub urls: BTreeMap<String, String>,
    /// The article that this link leads to, by gate name. None for a page that was linked without `--built`.
    pub built: BTreeMap<String, Built>,
    /// The hash of the article that each gate was approved on, by gate name, when it was on one.
    pub approved_on: BTreeMap<String, String>,
    /// What is kept of the article that the last yes to each gate was about, by gate name. It stays when the gate is opened again.
    pub last_yes: BTreeMap<String, LastYes>,
    /// Every round of every gate, in order, with what was linked last in it.
    pub rounds: Vec<Round>,
    /// The words of each entry filed without the human, by entry id.
    pub entries: BTreeMap<String, EntryText>,
    /// The reasons of the judge's verdicts: (id, from, to) to the sentence and who gave it.
    pub verdicts: Vec<VerdictText>,
    /// Every ask for the judge's verdicts, in order.
    pub asked: Vec<Asked>,
    /// How to take back each change and the cost of redoing it, as filed, in order.
    pub filed: Vec<Filed>,
    /// The texts of the promises a word of the human approved by id, in order.
    pub approved_texts: Vec<Snap>,
    /// For each opening of a gate, in the order of `opened`, the changes its page showed.
    pub shown_changes: Vec<Vec<Shown>>,
    /// The human's word for each gate as it was opened last.
    pub said: BTreeMap<String, Said>,
}

/// The start of the id of everything a line without a seal adds.
pub const UNSEALED: &str = "from-";

/// One pair of fingerprints of an edited promise: as approved and as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// One ask for the judge's verdicts: the log position of its line, who asked and the pairs it listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub seq: u64,
    pub asker: String,
    pub items: Vec<Pair>,
}

/// How to take back an open change and what redoing it costs, filed for one pair of fingerprints. A
/// fingerprint is empty for an added promise (no approved text) or a removed one (no text now).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub id: String,
    pub from: String,
    pub to: String,
    pub undo: String,
    pub cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerdictText {
    pub id: String,
    pub from: String,
    pub to: String,
    pub why: String,
    pub by: String,
}

pub fn gate_kind_name(k: GateKind) -> &'static str {
    match k {
        GateKind::Design => "design",
        GateKind::Look => "look",
        GateKind::Final => "final",
    }
}

pub fn gate_kind_of(name: &str) -> Option<GateKind> {
    match name {
        "design" => Some(GateKind::Design),
        "look" => Some(GateKind::Look),
        "final" => Some(GateKind::Final),
        _ => None,
    }
}

pub fn mode_name(m: JudgeMode) -> &'static str {
    match m {
        JudgeMode::Normal => "normal",
        JudgeMode::Strict => "strict",
    }
}

pub fn mode_of(name: &str) -> Option<JudgeMode> {
    match name {
        "normal" => Some(JudgeMode::Normal),
        "strict" => Some(JudgeMode::Strict),
        _ => None,
    }
}

/// The page name of a gate: the name `bf page set` is given for the link of its page, and that of its data in the folder of
/// the intent. The folder of the built page is [`built_name`].
pub fn page_name(gate: &str) -> String {
    format!("gate-{gate}")
}

fn changes_json(changes: &[Shown]) -> Value {
    json!(changes
        .iter()
        .map(|(id, from, to)| json!({"id": id, "from": from, "to": to}))
        .collect::<Vec<_>>())
}

pub(crate) fn changes_of(v: &Value) -> Vec<Shown> {
    let fp = |c: &Value, key: &str| c.get(key).and_then(|x| x.as_str()).map(String::from);
    v.get("changes")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
        .map(|c| (s(c, "id").to_string(), fp(c, "from"), fp(c, "to")))
        .collect()
}

/// The payload of `list.shown`: the open changes, the entries and the lines without a seal a list showed first.
pub fn list_shown(changes: &[Shown], entries: &[String], unsealed: &[String]) -> Value {
    json!({"changes": changes_json(changes), "entries": entries, "unsealed": unsealed})
}

/// The payload of `gate.opened`. `shown` holds the entries of the open list that the page shows, and `changes`
/// the open changes it shows.
pub fn gate_opened(
    gate: &str,
    kind: GateKind,
    snapshot: &[Snap],
    shown: &[String],
    changes: &[Shown],
    page_data_hash: &str,
) -> Value {
    json!({
        "gate": gate,
        "gate_kind": gate_kind_name(kind),
        "snapshot": to_json(snapshot),
        "shown": shown,
        "changes": changes_json(changes),
        "page_data_hash": page_data_hash,
    })
}

/// The payload of `verdict.refused`: a try of the judge that gave no verdict, by the ask it answered.
pub fn verdict_refused(asked: &Asked, reason: &str) -> Value {
    let ids: Vec<&str> = asked.items.iter().map(|i| i.id.as_str()).collect();
    json!({"ask": asked.seq, "ids": ids, "reason": reason})
}

/// A content as the log keeps it: every repository with its commit and the hash of its files. Whether a
/// folder is a clean checkout is no part of what the content is.
pub fn content_json(c: &Content) -> Value {
    json!({
        "repos": c.repos.iter().map(|r| json!({
            "repo": r.repo, "commit": r.commit, "files_hash": r.files_hash,
        })).collect::<Vec<_>>(),
    })
}

pub fn content_from_json(v: &Value) -> Content {
    let repos = v
        .get("repos")
        .and_then(|r| r.as_array())
        .map(|a| {
            a.iter()
                .map(|r| RepoContent {
                    repo: s(r, "repo").to_string(),
                    commit: s(r, "commit").to_string(),
                    files_hash: s(r, "files_hash").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    Content {
        repos,
        clean: false,
    }
}

/// The payload of `verify.started`: the number, who asked, the content the verification is bound to and the
/// hash of the promise set it was started for.
pub fn verify_started(n: u64, asker: &str, content: &Content, set_hash: &str) -> Value {
    json!({
        "n": n,
        "asker": asker,
        "content": content_json(content),
        "set_hash": set_hash,
    })
}

/// The payload of `verify.recorded`. `holds_token` says that the caller held the verifier's token.
pub fn verify_recorded(
    n: u64,
    holder: &str,
    holds_token: bool,
    content: &Content,
    set_hash: &str,
    items: &[VerifyItem],
) -> Value {
    json!({
        "n": n,
        "holder": holder,
        "holds_token": holds_token,
        "content": content_json(content),
        "set_hash": set_hash,
        "items": items.iter().map(|i| json!({
            "id": i.id, "pass": i.pass, "receipts_ok": i.receipts_ok,
        })).collect::<Vec<_>>(),
    })
}

/// The payload of `decision.added`: what was decided without the human. An important decision goes in
/// front of the human; a note does not.
#[allow(clippy::too_many_arguments)]
pub fn decision_added(
    id: &str,
    important: bool,
    what: &str,
    why: &str,
    undo: &str,
    redo_cost: &str,
    who: &str,
) -> Value {
    json!({
        "id": id, "important": important, "what": what, "why": why,
        "undo": undo, "redo_cost": redo_cost, "who": who,
    })
}

/// The payload of `mode.set`.
pub fn mode_set(to: JudgeMode) -> Value {
    json!({"mode": mode_name(to)})
}

/// The payload of `verdict.given` for an edited promise: the pair of fingerprints the judge looked at, its
/// answer, who gave it and whether that was a bound judge agent that was not the identity that asked.
pub fn verdict_given(
    id: &str,
    from: &str,
    to: &str,
    kind: VerdictKind,
    by: &str,
    by_judge: bool,
    why: &str,
) -> Value {
    json!({
        "id": id, "from": from, "to": to,
        "verdict": match kind { VerdictKind::Fix => "fix", VerdictKind::Change => "change" },
        "by": by, "by_judge": by_judge, "why": why,
    })
}

/// The payload of `verdict.asked`: who asked and the pairs of fingerprints the judge is to look at.
pub fn verdict_asked(asker: &str, items: &[Pair]) -> Value {
    json!({
        "asker": asker,
        "items": items.iter().map(|i| json!({"id": i.id, "from": i.from, "to": i.to})).collect::<Vec<_>>(),
    })
}

/// The payload of `change.filed`: how to take back an open change and the cost of redoing it, for the
/// pair of fingerprints it was filed for.
pub fn change_filed(id: &str, from: &str, to: &str, undo: &str, cost: &str) -> Value {
    json!({"id": id, "from": from, "to": to, "undo": undo, "redo_cost": cost})
}

/// The payload of `entry.redone`: Claude says an entry the human asked to redo is redone.
pub fn entry_redone(entry: &str) -> Value {
    json!({"entry": entry})
}

/// The payload of `reminder.given`: the reminder for the word of this turn was handed to Claude.
pub fn reminder_given(turn: u64) -> Value {
    json!({"turn": turn})
}

fn ids_json(v: &[String]) -> Value {
    json!(v)
}

/// The acts that say when the build of an approved design starts. An engine up to 0.1.5 passes over both, because it reads no act
/// whose name it does not know, and so takes a word with one as the approval alone.
const BUILD_WAITS: &str = "build_waits";
const BUILD: &str = "build";

/// One act of the human's word as the log keeps it.
pub fn act_json(a: &Act) -> Value {
    match a {
        Act::ApproveGate { gate, except } => {
            json!({"act": "approve_gate", "gate": gate, "except": ids_json(except)})
        }
        Act::TurnDown { gate, why } => {
            json!({"act": "turn_down", "gate": gate, "why": why.word()})
        }
        Act::BuildWaits { gate } => json!({"act": BUILD_WAITS, "gate": gate}),
        Act::Build { gate } => json!({"act": BUILD, "gate": gate}),
        Act::ApproveChanges { items } => json!({
            "act": "approve_changes",
            "items": items.iter().map(|(id, fp)| json!({"id": id, "fp": fp})).collect::<Vec<_>>(),
        }),
        Act::Seen => json!({"act": "seen"}),
        Act::Keep { entries, named } => {
            json!({"act": "keep", "entries": ids_json(entries), "named": ids_json(named)})
        }
        Act::LeaveOpen { entries } => {
            json!({"act": "leave_open", "entries": ids_json(entries)})
        }
        Act::Redo { entries } => json!({"act": "redo", "entries": ids_json(entries)}),
        Act::RedoChanges { items } => json!({
            "act": "redo_changes",
            "items": items.iter().map(|(id, fp)| json!({"id": id, "fp": fp})).collect::<Vec<_>>(),
        }),
        Act::LoosenMode => json!({"act": "loosen_mode"}),
        Act::SetAbsent { on } => json!({"act": "absent", "on": on}),
    }
}

/// The promises an act names, each with a fingerprint or none.
fn items_of(v: &Value) -> Vec<(String, Option<String>)> {
    v.get("items")
        .and_then(|i| i.as_array())
        .into_iter()
        .flatten()
        .map(|i| {
            let fp = i.get("fp").and_then(|f| f.as_str()).map(String::from);
            (s(i, "id").to_string(), fp)
        })
        .collect()
}

/// The act a log line holds, or none for a name this version does not know.
pub fn act_from_json(v: &Value) -> Option<Act> {
    Some(match s(v, "act") {
        "approve_gate" => Act::ApproveGate {
            gate: s(v, "gate").to_string(),
            except: strings_of(v, "except"),
        },
        "turn_down" => Act::TurnDown {
            gate: s(v, "gate").to_string(),
            why: NoWhy::of_word(s(v, "why")).unwrap_or(NoWhy::Change),
        },
        BUILD_WAITS => Act::BuildWaits {
            gate: s(v, "gate").to_string(),
        },
        BUILD => Act::Build {
            gate: s(v, "gate").to_string(),
        },
        "approve_changes" => Act::ApproveChanges { items: items_of(v) },
        "redo_changes" => Act::RedoChanges { items: items_of(v) },
        "seen" => Act::Seen,
        "keep" => Act::Keep {
            entries: strings_of(v, "entries"),
            named: strings_of(v, "named"),
        },
        "leave_open" => Act::LeaveOpen {
            entries: strings_of(v, "entries"),
        },
        "redo" => Act::Redo {
            entries: strings_of(v, "entries"),
        },
        "loosen_mode" => Act::LoosenMode,
        "absent" => Act::SetAbsent {
            on: v.get("on").and_then(|b| b.as_bool())?,
        },
        _ => return None,
    })
}

/// The payload of `word.recorded`: one turn of the human with every act it carried. `after` is the log
/// position the turn must lie after, so that a word spoken before the engine asked decides nothing.
pub fn word_recorded(turn: u64, quote: &str, after: u64, acts: &[Act]) -> Value {
    json!({
        "turn": turn,
        "quote": quote,
        "after": after,
        "acts": acts.iter().map(act_json).collect::<Vec<_>>(),
    })
}

/// How the message is judged for these acts. A message of questions only approves nothing, does not say the list
/// was seen and makes no judge less strict. Any other act, such as a redo or "I am away", it can carry.
pub fn decide_of(acts: &[Act]) -> crate::words::decide::Decide {
    let agrees = acts.iter().any(|a| {
        matches!(
            a,
            Act::ApproveGate { .. }
                | Act::Build { .. }
                | Act::ApproveChanges { .. }
                | Act::Keep { .. }
                | Act::Seen
                | Act::LoosenMode
        )
    });
    if agrees {
        crate::words::decide::Decide::Approve
    } else {
        crate::words::decide::Decide::Reject
    }
}

/// Whether the acts answer only entries and changes of the list, and nothing that the whole message has to agree to.
pub(crate) fn are_by_id(acts: &[Act]) -> bool {
    !acts.iter().any(|a| {
        matches!(
            a,
            Act::ApproveGate { .. }
                | Act::TurnDown { .. }
                | Act::BuildWaits { .. }
                | Act::Build { .. }
                | Act::LoosenMode
                | Act::SetAbsent { on: true }
        )
    })
}

/// The texts a `word.recorded` line keeps of the promises it approves by id.
pub(super) fn approved_texts(line: &Value) -> Vec<Snap> {
    line.get("acts")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter(|a| s(a, "act") == "approve_changes")
        .flat_map(|a| a.get("items").map(from_json).unwrap_or_default())
        .filter(|x| !x.text.is_empty())
        .collect()
}

/// What a `word.recorded` line says of the absent flag, if it says anything.
pub fn absent_of(line: &Value) -> Option<bool> {
    line.get("acts")?
        .as_array()?
        .iter()
        .filter_map(act_from_json)
        .find_map(|a| match a {
            Act::SetAbsent { on } => Some(on),
            _ => None,
        })
}

/// The positions in the log a human word must lie after. The replay of the log and `bf word` keep the same ones,
/// so a line that names a smaller position than the log gives decides nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Positions {
    /// For each gate that was opened, the position of the first page link recorded after its newest opening.
    pub linked_after_open: BTreeMap<String, Option<u64>>,
    /// The kind of each gate that was opened and that no word of the human has approved since.
    #[serde(default)]
    pub unapproved: BTreeMap<String, String>,
    /// Every opening in order: its position, the gate, and the links of its page. A moved line answers to the
    /// newest one it knew.
    #[serde(default)]
    pub openings: Vec<(u64, String, Vec<u64>)>,
    /// Every line that set the judge mode. Words that allow a looser judge come after the newest one they knew.
    #[serde(default)]
    pub modes: Vec<u64>,
    /// The messages in which the human asked for a change to the page of a gate. A yes to it comes after them.
    #[serde(default)]
    pub turned_down: Vec<(u64, String)>,
}

/// The lines of the log that a moved line did not know, from the first to the last of each range: a sync put them
/// before it. None for any other line.
pub fn put_before(ev: &Value) -> Vec<(u64, u64)> {
    ev.get(PUT_BEFORE)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r["from"].as_u64()?, r["to"].as_u64()?)))
        .collect()
}

impl Positions {
    /// Take one line of the log in.
    pub fn take(&mut self, ev: &Value) {
        let seq = ev.get("seq").and_then(|q| q.as_u64()).unwrap_or(0);
        let Some(Name::Flow(kind)) = Name::of(s(ev, "kind")) else {
            return;
        };
        match kind {
            Flow::GateOpened if gate_kind_of(s(ev, "gate_kind")).is_some() => {
                self.unapproved
                    .insert(s(ev, "gate").to_string(), s(ev, "gate_kind").to_string());
                self.linked_after_open
                    .insert(s(ev, "gate").to_string(), None);
                self.openings
                    .push((seq, s(ev, "gate").to_string(), Vec::new()));
            }
            Flow::ModeSet if mode_of(s(ev, "mode")).is_some() => self.modes.push(seq),
            Flow::PagePublished => {
                let Some(gate) = s(ev, "name").strip_prefix("gate-") else {
                    return;
                };
                // The page is that of the newest opening the line knew.
                let hides = put_before(ev);
                let known =
                    |o: &&mut (u64, String, Vec<u64>)| o.1 == gate && !in_ranges(&hides, o.0);
                let Some(opening) = self.openings.iter_mut().rev().find(known) else {
                    return;
                };
                opening.2.push(seq);
                let of = opening.0;
                let newest = self.openings.iter().rev().find(|o| o.1 == gate);
                if newest.is_some_and(|o| o.0 == of) {
                    if let Some(at) = self.linked_after_open.get_mut(gate) {
                        at.get_or_insert(seq);
                    }
                }
            }
            // No other line says where a word must lie, and one of these with a value this engine does not know says it no more.
            Flow::GateOpened
            | Flow::ModeSet
            | Flow::Begun
            | Flow::ListShown
            | Flow::ChangeFiled
            | Flow::ReminderGiven
            | Flow::WordRecorded
            | Flow::DecisionAdded
            | Flow::EntryRedone
            | Flow::PolicyNoticed
            | Flow::VerdictAsked
            | Flow::VerdictGiven
            | Flow::VerdictRefused
            | Flow::CleanupAdded
            | Flow::CleanupRemoved
            | Flow::CleanupStays => {}
        }
    }

    /// Take in that a word of the human counted with these acts. `hides` holds the lines it did not know: a gate
    /// opened there waits on.
    pub fn counted(&mut self, turn: u64, acts: &[Act], hides: &[(u64, u64)]) {
        for a in acts {
            if let Act::TurnDown { gate, .. } = a {
                self.turned_down.push((turn, gate.clone()));
            }
            if let Act::ApproveGate { gate, .. } = a {
                let newest = self.openings.iter().rev().find(|o| &o.1 == gate);
                if !newest.is_some_and(|o| in_ranges(hides, o.0)) {
                    self.unapproved.remove(gate);
                }
            }
        }
    }

    /// The newest message that turned the page of a gate down, of those that are not in `hides`.
    fn no_to(&self, gate: &str, hides: &[(u64, u64)]) -> u64 {
        let of = |(at, g): &&(u64, String)| g == gate && !in_ranges(hides, *at);
        let noes = self.turned_down.iter().filter(of);
        noes.map(|(at, _)| *at).max().unwrap_or(0)
    }

    /// `after` for a word that did not know the lines in `hides`.
    pub fn after_hiding(&self, acts: &[Act], hides: &[(u64, u64)]) -> u64 {
        if hides.is_empty() {
            return self.after(acts);
        }
        let known = |o: &&(u64, String, Vec<u64>)| !in_ranges(hides, o.0);
        let link = |gate: &String| {
            let of = self
                .openings
                .iter()
                .rev()
                .filter(known)
                .find(|o| &o.1 == gate);
            let link = of.and_then(|o| o.2.iter().find(|l| !in_ranges(hides, **l)));
            link.copied().unwrap_or(u64::MAX)
        };
        let after = |a: &Act| match a {
            Act::ApproveGate { gate, .. } => link(gate).max(self.no_to(gate, hides)),
            Act::TurnDown { gate, .. } => link(gate),
            Act::LoosenMode => {
                let mut newest = self.modes.iter().rev();
                newest
                    .find(|m| !in_ranges(hides, **m))
                    .copied()
                    .unwrap_or(0)
            }
            _ => 0,
        };
        acts.iter().map(after).max().unwrap_or(0)
    }

    /// Whether the message at `turn`, which did not know the lines in `hides`, was written after a link of the newest
    /// page of the gate that it did know. Two machines may have linked one page.
    pub fn answers(&self, gate: &str, turn: u64, hides: &[(u64, u64)]) -> bool {
        let known = |at: &u64| *at < turn && !in_ranges(hides, *at);
        let newest = self.openings.iter().rev().find(|o| o.1 == gate);
        newest.is_some_and(|o| known(&o.0) && o.2.iter().any(known))
    }

    /// Whether a gate of this kind stands in front of the human: opened, with its page linked, not approved.
    pub fn waits(&self, kind: &str) -> bool {
        self.unapproved.iter().any(|(gate, k)| {
            k == kind
                && self
                    .linked_after_open
                    .get(gate)
                    .is_some_and(|l| l.is_some())
        })
    }

    /// The position the human's message must lie after for these acts: the page of the gate for an approval of
    /// it and the newest message that turned it down, and the last setting of the judge mode for a looser judge. The absent flag has its position in the state
    /// (`State::absence_before`). The other acts have none, because the deciding function compares each with what was
    /// shown or filed before the message. An approval of a gate whose page has no link lies after nothing.
    pub fn after(&self, acts: &[Act]) -> u64 {
        let link = |gate: &String| {
            let linked = self.linked_after_open.get(gate).copied().flatten();
            linked.unwrap_or(u64::MAX)
        };
        acts.iter()
            .map(|a| match a {
                Act::ApproveGate { gate, .. } => link(gate).max(self.no_to(gate, &[])),
                Act::TurnDown { gate, .. } => link(gate),
                Act::LoosenMode => self.modes.last().copied().unwrap_or(0),
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }
}

/// Where the gates were opened and their pages linked, read from the lines of the log.
pub fn positions(lines: &[Value]) -> Positions {
    let mut out = Positions::default();
    for ev in lines {
        out.take(ev);
    }
    out
}

/// The acts a `word.recorded` line holds.
pub fn acts_in(line: &Value) -> Vec<Act> {
    line.get("acts")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(act_from_json).collect())
        .unwrap_or_default()
}

pub(super) fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

pub(crate) fn strings_of(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn line(kind: &str, mut v: Value) -> Value {
        v["kind"] = json!(kind);
        v
    }

    fn snap(id: &str, fp: &str) -> Snap {
        Snap {
            id: id.into(),
            fp: fp.into(),
            text: format!("- {id} | promise | Text."),
        }
    }

    #[test]
    fn a_gate_opened_line_reads_back_as_the_event_and_the_opening() {
        let payload = gate_opened(
            "plan",
            GateKind::Design,
            &[snap("N-1", "aa"), snap("N-2", "bb")],
            &["D-1".to_string()],
            &[],
            "hash",
        );
        let got = decode(&[line(GATE_OPENED, payload)]);
        assert_eq!(
            got.events,
            vec![Ev::GateOpened {
                gate: "plan".into(),
                kind: GateKind::Design,
                snapshot: vec![("N-1".into(), "aa".into()), ("N-2".into(), "bb".into())],
                shown: vec!["D-1".into()],
            }]
        );
        assert_eq!(got.opened.len(), 1);
        assert_eq!(got.opened[0].snapshot[1].text, "- N-2 | promise | Text.");
        assert_eq!(got.opened[0].page_data_hash, "hash");
    }

    #[test]
    fn the_payload_never_names_a_field_the_log_sets_itself() {
        let payload = gate_opened("g", GateKind::Look, &[], &[], &[], "h");
        for reserved in ["seq", "at", "kind", "prev", "h", "_in"] {
            assert!(payload.get(reserved).is_none(), "{reserved}");
        }
    }

    #[test]
    fn the_page_link_of_a_gate_comes_from_the_page_name_and_other_pages_are_left_out() {
        let got = decode(&[
            line(
                PAGE_PUBLISHED,
                json!({"name": "gate-plan", "url": "x.test/1"}),
            ),
            line(PAGE_PUBLISHED, json!({"name": "map", "url": "x.test/2"})),
            line(
                PAGE_PUBLISHED,
                json!({"name": "gate-plan", "url": "x.test/3"}),
            ),
        ]);
        assert_eq!(
            got.events,
            vec![
                Ev::PageLinked {
                    gate: "plan".into()
                },
                Ev::PageLinked {
                    gate: "plan".into()
                }
            ]
        );
        assert_eq!(got.urls["plan"], "x.test/3");
    }

    #[test]
    fn lines_of_an_unknown_kind_and_broken_lines_are_left_out() {
        let got = decode(&[
            line("gate.open", json!({"gate": "x"})),
            line(GATE_OPENED, json!({"gate": "x", "gate_kind": "nonsense"})),
            line(MODE_SET, json!({"mode": "loose"})),
            line(VERDICT_GIVEN, json!({"id": "N-1", "verdict": "maybe"})),
            line(REMINDER_GIVEN, json!({"turn": "three"})),
        ]);
        assert!(got.events.is_empty());
    }

    #[test]
    fn decisions_policy_notices_modes_and_verdicts_keep_the_order_of_the_log() {
        let got = decode(&[
            line(BEGUN, json!({"format": 1, "judge_mode": "strict"})),
            line(
                DECISION_ADDED,
                json!({"id": "D-1", "important": true, "what": "Chose A.", "why": "Cheaper.",
                       "undo": "Revert it.", "redo_cost": "One hour.", "who": "s1"}),
            ),
            line(POLICY_NOTICED, json!({"id": "P-1"})),
            line(MODE_SET, json!({"mode": "normal"})),
            line(
                VERDICT_GIVEN,
                json!({"id": "N-1", "from": "a", "to": "b", "verdict": "fix",
                       "by": "judge-1", "by_judge": true, "why": "Typo."}),
            ),
            line(ENTRY_REDONE, json!({"entry": "D-1"})),
            line(REMINDER_GIVEN, json!({"turn": 4})),
        ]);
        assert_eq!(got.start_mode, Some(JudgeMode::Strict));
        assert_eq!(got.events.len(), 6);
        assert!(matches!(&got.events[0], Ev::Decision { id, important: true } if id == "D-1"));
        assert!(matches!(&got.events[1], Ev::PolicyEdited { id } if id == "P-1"));
        assert!(matches!(
            &got.events[3],
            Ev::Verdict {
                by_judge: true,
                kind: VerdictKind::Fix,
                ..
            }
        ));
        assert!(matches!(&got.events[5], Ev::ReminderGiven { turn: 4 }));
        assert_eq!(got.entries["D-1"].cost, "One hour.");
        assert_eq!(got.entries["P-1"].kind, "policy");
        assert_eq!(got.verdicts[0].why, "Typo.");
    }

    /// A note settles only an open entry about files of the same old run, and no wish of the human to redo one.
    #[test]
    fn a_note_settles_only_entries_about_files_of_its_run() {
        let entry = |id: &str, about: Value| {
            let mut data = decision_added(id, true, "w", "y", "u", "c", "s");
            data[OUTSIDE_GIT] = about;
            line(DECISION_ADDED, data)
        };
        let mut note = decision_added("D-9", false, "w", "y", "", "", "s");
        note[OUTSIDE_GIT] = json!({"run": "a/b", SETTLES: ["D-1", "D-2", "D-3", "D-4"]});
        let got = decode(&[
            entry("D-1", json!({"run": "a/b", "files": []})),
            entry("D-2", json!({"run": "a/c", "files": []})),
            entry("D-3", Value::Null),
            line(DECISION_ADDED, note),
            entry("D-4", json!({"run": "a/b", "files": []})),
        ]);
        let settled = got.events.iter().filter_map(|e| match e {
            Ev::Settled { entry } => Some(entry.as_str()),
            _ => None,
        });
        assert_eq!(settled.collect::<Vec<_>>(), ["D-1"]);
    }

    #[test]
    fn the_start_mode_counts_only_on_the_first_line() {
        let got = decode(&[
            line(MODE_SET, json!({"mode": "normal"})),
            line(BEGUN, json!({"format": 1, "judge_mode": "strict"})),
        ]);
        assert_eq!(got.start_mode, None);
    }
    #[test]
    fn verification_and_cleanup_lines_read_back_as_the_events_the_function_takes() {
        let content = Content {
            repos: vec![RepoContent {
                repo: "app".into(),
                commit: "c1".into(),
                files_hash: "f1".into(),
            }],
            clean: true,
        };
        let items = vec![VerifyItem {
            id: "N-1".into(),
            pass: true,
            receipts_ok: true,
        }];
        let got = decode(&[
            line(VERIFY_STARTED, verify_started(1, "main", &content, "set")),
            line(
                VERIFY_RECORDED,
                verify_recorded(1, "verifier", true, &content, "set", &items),
            ),
            line(CLEANUP_ADDED, json!({"key": "worktree:a"})),
            line(CLEANUP_STAYS, json!({"key": "worktree:a"})),
            line(CLEANUP_REMOVED, json!({"key": "worktree:b"})),
        ]);
        let want_content = Content {
            clean: false,
            ..content
        };
        assert_eq!(
            got.events,
            vec![
                Ev::VerifyStarted {
                    n: 1,
                    asker: "main".into(),
                    content: want_content.clone(),
                    set_hash: "set".into()
                },
                Ev::VerifyRecorded {
                    n: 1,
                    holder: "verifier".into(),
                    holds_token: true,
                    content: want_content,
                    set_hash: "set".into(),
                    items
                },
                Ev::CleanupAdded {
                    key: "worktree:a".into()
                },
                Ev::CleanupStays {
                    key: "worktree:a".into()
                },
                Ev::CleanupRemoved {
                    key: "worktree:b".into()
                },
            ]
        );
    }

    #[test]
    fn a_verification_line_with_no_number_is_left_out_and_a_missing_token_flag_means_no_token() {
        let got = decode(&[
            line(VERIFY_STARTED, json!({"asker": "a"})),
            line(VERIFY_RECORDED, json!({"n": 2, "holder": "v", "items": []})),
        ]);
        assert_eq!(got.events.len(), 1);
        assert!(matches!(
            &got.events[0],
            Ev::VerifyRecorded {
                holds_token: false,
                ..
            }
        ));
    }
    #[test]
    fn the_payload_builders_read_back_through_decode() {
        let got = decode(&[
            line(
                DECISION_ADDED,
                decision_added("D-1", true, "w", "y", "u", "c", "s"),
            ),
            line(MODE_SET, mode_set(JudgeMode::Strict)),
            line(
                VERDICT_GIVEN,
                verdict_given("N-1", "a", "b", VerdictKind::Change, "j", true, "why"),
            ),
            line(ENTRY_REDONE, entry_redone("D-1")),
            line(REMINDER_GIVEN, reminder_given(7)),
        ]);
        assert!(matches!(
            &got.events[0],
            Ev::Decision {
                important: true,
                ..
            }
        ));
        assert!(matches!(
            &got.events[1],
            Ev::ModeSet {
                to: JudgeMode::Strict
            }
        ));
        assert!(matches!(
            &got.events[2],
            Ev::Verdict {
                by_judge: true,
                kind: VerdictKind::Change,
                ..
            }
        ));
        assert!(matches!(&got.events[3], Ev::Redone { entry } if entry == "D-1"));
        assert!(matches!(&got.events[4], Ev::ReminderGiven { turn: 7 }));
        for payload in [
            decision_added("D", true, "", "", "", "", ""),
            mode_set(JudgeMode::Normal),
            verdict_given("N", "a", "b", VerdictKind::Fix, "j", false, ""),
        ] {
            for reserved in ["seq", "at", "kind", "prev", "h", "_in"] {
                assert!(payload.get(reserved).is_none(), "{reserved}");
            }
        }
    }
    #[test]
    fn a_word_line_is_the_humans_only_when_the_fold_counted_its_turn() {
        let acts = vec![
            Act::ApproveGate {
                gate: "plan".into(),
                except: vec!["N-2".into()],
            },
            Act::ApproveChanges {
                items: vec![("N-1".into(), Some("aa".into())), ("N-3".into(), None)],
            },
            Act::Seen,
            Act::Keep {
                entries: vec!["D-1".into(), "D-3".into()],
                named: vec!["D-3".into()],
            },
            Act::Redo {
                entries: vec!["D-2".into()],
            },
            Act::LoosenMode,
            Act::SetAbsent { on: true },
        ];
        let mut l = line(WORD_RECORDED, word_recorded(4, "yes", 9, &acts));
        l["seq"] = json!(12);
        let counted: BTreeSet<u64> = [12].into_iter().collect();
        let got = decode_with(std::slice::from_ref(&l), &counted, &BTreeMap::new());
        assert_eq!(
            got.events,
            vec![Ev::Word {
                turn: 4,
                human: true,
                acts: acts.clone()
            }]
        );
        let got = decode_with(std::slice::from_ref(&l), &BTreeSet::new(), &BTreeMap::new());
        assert_eq!(
            got.events,
            vec![Ev::Word {
                turn: 4,
                human: false,
                acts
            }]
        );
        assert!(matches!(
            decode(&[l]).events[0],
            Ev::Word { human: false, .. }
        ));
    }

    #[test]
    fn an_act_this_version_does_not_know_is_left_out_of_the_word() {
        let mut l = line(
            WORD_RECORDED,
            json!({"turn": 1, "acts": [{"act": "teleport"}, {"act": "seen"}, {"act": "absent"}]}),
        );
        l["seq"] = json!(1);
        let got = decode(&[l]);
        assert!(matches!(&got.events[0], Ev::Word { acts, .. } if acts == &vec![Act::Seen]));
    }

    #[test]
    fn asks_and_filed_changes_read_back() {
        let pair = Pair {
            id: "N-1".into(),
            from: "a".into(),
            to: "b".into(),
        };
        let mut asked = line(
            VERDICT_ASKED,
            verdict_asked("s/", std::slice::from_ref(&pair)),
        );
        asked["seq"] = json!(9);
        let got = decode(&[
            asked,
            line(VERDICT_ASKED, verdict_asked("s/", &[])),
            line(
                CHANGE_FILED,
                change_filed("N-1", "a", "b", "Put it back.", "An hour."),
            ),
        ]);
        assert_eq!(got.asked.len(), 1, "a line with no position is left out");
        assert_eq!(got.asked[0].seq, 9);
        assert_eq!(got.asked[0].asker, "s/");
        assert_eq!(got.asked[0].items, vec![pair]);
        assert_eq!(got.filed[0].undo, "Put it back.");
        assert_eq!(got.filed[0].cost, "An hour.");
        for payload in [
            verdict_asked("a", &[]),
            change_filed("N", "a", "b", "u", "c"),
        ] {
            for reserved in ["seq", "at", "kind", "prev", "h", "_in"] {
                assert!(payload.get(reserved).is_none(), "{reserved}");
            }
        }
    }

    /// The word of an engine from before said nothing of an article when the yes came beside it.
    #[test]
    fn an_older_word_beside_an_article_reads_as_one_that_was_not_kept() {
        let hash = "ab".repeat(32);
        let opened = json!({"seq": 1, "kind": "gate.opened", "gate": "plan", "gate_kind": "design", "snapshot": [], "page_data_hash": hash});
        let link = |seq: u64, shows: &str| json!({"seq": seq, "kind": "page.published", "name": "gate-plan", "url": "a link", "shows": shows, "page_hash": "cd"});
        let own = json!({"seq": 3, "kind": "page.published", "name": "gate-plan", "url": "a link"});
        let word = json!({"seq": 9, "kind": "word.recorded", "turn": 5, "quote": "Yes", "acts": [{"act": "approve_gate", "gate": "plan", "except": []}]});
        let read = |lines: &[Value]| {
            let counted = [9u64].into_iter().collect();
            let got = decode_with(lines, &counted, &Default::default());
            got.last_yes.get("plan").cloned()
        };
        let turn = json!({"seq": 5, "kind": "human.turn", "text": "Yes"});
        let of = |links: &[Value]| {
            read(&[&[opened.clone()][..], links, &[turn.clone(), word.clone()]].concat())
        };
        assert_eq!(of(&[link(2, &hash), own.clone()]), Some(LastYes::Lost));
        assert_eq!(of(std::slice::from_ref(&own)), Some(LastYes::NoArticle));
        // One of another round, by the data it shows, and one that a sync put before the message.
        assert_eq!(of(&[link(2, "ef"), own.clone()]), Some(LastYes::NoArticle));
        let mut moved = turn.clone();
        moved["put_before"] = json!([{"from": 2, "to": 2}]);
        assert_eq!(
            read(&[opened.clone(), link(2, &hash), own, moved, word.clone()]),
            Some(LastYes::NoArticle)
        );
    }
}
