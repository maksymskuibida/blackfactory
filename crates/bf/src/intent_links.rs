//! The links between intents (component: links between intents, C-16, D-68, R-28, TH-15): a record
//! of one intent leans on an approved record of another intent of the same space by writing
//! `<intent>:<ID>` in its `links`. Following a link only reads the other intent. It takes the hash
//! the approval recorded, refuses a record file that no longer has it, stores the hash in the
//! linking intent's log, and says when a later read finds another.
//!
//! The approval is always read from the target intent's log, after its hash chain and its head are
//! checked. A summary is never trusted for a link (TH-15, D-63): the check is a decision, and the
//! summaries hold no approvals. A record file that a waiting amendment of the target intent covers
//! is not a hidden write: the link rests on the approved content and the linking intent is not held.

use crate::events;
use crate::intents::Registry;
use crate::refusal::{refuse_owned, R};
use crate::store::layout;
use crate::store::{s, str_list, Project};
use crate::{evidence, gates, schema, strings};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The kind of event that keeps the hash of a checked target in the linking intent's log.
pub const EVENT: &str = "link.checked";

/// Split an entry of `links` into the intent and the ID. An entry with no colon is a record of the
/// same intent and gives `None`.
pub fn parse(entry: &str) -> Option<(&str, &str)> {
    entry.split_once(':')
}

/// Whether the form of a link entry is fit to be kept: something before the colon and an ID of a
/// designed part after it. The name is judged when the link is followed, before any path is built.
pub fn form_ok(entry: &str) -> bool {
    match parse(entry) {
        Some((name, id)) => {
            !name.is_empty() && !name.chars().any(|c| c.is_control()) && schema::is_designed_id(id)
        }
        None => false,
    }
}

/// The links of a record that name another intent.
pub fn links_of(rec: &Value) -> Vec<String> {
    str_list(rec, "links")
        .into_iter()
        .filter(|l| l.contains(':'))
        .collect()
}

/// A followed link whose target is approved.
#[derive(Clone, Debug)]
pub struct Target {
    pub intent: String,
    pub id: String,
    pub title: String,
    pub archived: bool,
    /// The hash the approval recorded, which the record file has.
    pub hash: String,
    pub record: Value,
    /// The latest approved amendment of the target's intent that names the record, when one is recorded.
    pub amend: Option<String>,
}

/// Why a link is refused: the reason word and the places of its sentence.
#[derive(Clone, Debug)]
pub struct Problem {
    pub reason: &'static str,
    pub link: String,
    pub detail: String,
}

impl Problem {
    /// The sentence that names the record that links, the link and the reason.
    pub fn line(&self, from: &str) -> String {
        strings::t(
            &format!("cli.links.problem.{}", self.reason),
            &[
                ("from", from),
                ("link", &self.link),
                ("detail", &self.detail),
            ],
        )
    }
}

fn problem(reason: &'static str, link: &str, detail: &str) -> Problem {
    Problem {
        reason,
        link: link.to_string(),
        detail: detail.to_string(),
    }
}

/// Follow one link of a record of the intent in hand. Nothing is written to the other intent.
pub fn resolve(p: &Project, reg: &Registry, entry: &str) -> Result<Target, Problem> {
    let Some((name, id)) = parse(entry) else {
        return Err(problem("form", entry, ""));
    };
    if name.contains('/')
        || (reg.spaces.contains_key(name) && reg.intent(p.space(), name).is_none())
    {
        return Err(problem("other_space", entry, name));
    }
    // The name passes the name check before any path is built from it.
    if !layout::name_rule_ok(name) {
        return Err(problem("name", entry, &strings::clean(name)));
    }
    if !schema::is_designed_id(id) {
        return Err(problem("id", entry, &strings::clean(id)));
    }
    let Some(info) = reg.intent(p.space(), name) else {
        return Err(problem("no_intent", entry, name));
    };
    if name == p.intent() {
        return Err(problem("own_intent", entry, name));
    }
    let q = p
        .clone()
        .with_intent(p.space(), name)
        .map_err(|_| problem("no_intent", entry, name))?;
    let rec = match q.get_record(id) {
        Ok(Some(r)) => r,
        _ => return Err(problem("no_record", entry, name)),
    };
    let st = match events::replay(&q) {
        // The chain and the head are both checked before a decision rests on the log (TH-15, D-63).
        Ok(st) if st.chain_ok && st.head_error.is_none() => st,
        _ => return Err(problem("log_broken", entry, name)),
    };
    let Some(stage) = gates::stage_of_kind(s(&rec, "kind")) else {
        return Err(problem("not_approved", entry, name));
    };
    let hash = match gates::approved_entry(&st, stage, id) {
        Some((h, _)) if h != "missing" => h,
        _ => return Err(problem("not_approved", entry, name)),
    };
    let mut rec = rec;
    if evidence::record_hash(&rec) != hash {
        // A file that an amendment of the target's intent, still waiting for the human, covers is that
        // intent's own unapproved work: the link rests on the approved content and the linking intent
        // is not held by it. A file changed with no amendment naming it is a hidden write (D-68).
        if gates::named_by_waiting(&st, id).is_none() {
            return Err(problem("file_changed", entry, name));
        }
        // Only content that is, byte for byte, what the approval recorded is shown as approved. An
        // approval that kept no content leaves nothing to show, and the unapproved file is never
        // taken in its place (TH-15).
        match gates::approved_record(&st, stage, id) {
            Some(old) if evidence::record_hash(&old) == hash => rec = old,
            _ => return Err(problem("content_unkept", entry, name)),
        }
    }
    let amend = st
        .amends
        .iter()
        .rev()
        .find(|a| {
            a.status == "approved"
                && (a.ids.iter().any(|k| k == id) || a.touched.iter().any(|k| k == id))
        })
        .map(|a| a.id.clone());
    Ok(Target {
        intent: name.to_string(),
        id: id.to_string(),
        title: s(&rec, "title").to_string(),
        archived: info.archived,
        hash,
        record: rec,
        amend,
    })
}

/// The sentence for a registry that cannot be read: no link is then taken as checked.
fn registry_line(from: &str) -> String {
    strings::t("cli.links.problem.registry", &[("from", from)])
}

/// The problems of the links of the records given, one sentence each. Used by the plan check. A
/// registry that cannot be read is a problem too: no link passes unchecked.
pub fn problems(p: &Project, recs: &[Value]) -> Vec<String> {
    follow_inner(p, recs).1
}

/// One followed link as the ledger, the status and the pages show it.
#[derive(Clone, Debug)]
pub struct Row {
    pub from: String,
    pub link: String,
    pub target: Target,
    /// The hash stored when the link was last checked, when it differs from the target's hash now.
    pub was: Option<String>,
    /// The approved hash of the linking record (its own content when its intent has not approved it)
    /// as it stood when the stored hash was kept.
    pub from_hash: String,
    /// The stored hash is already in the log.
    pub kept: bool,
}

impl Row {
    pub fn changed(&self) -> bool {
        self.was.is_some()
    }
    pub fn json(&self) -> Value {
        json!({"from": self.from, "intent": self.target.intent, "id": self.target.id,
            "link": self.link, "title": self.target.title, "archived": self.target.archived,
            "changed": self.changed(), "amendment": self.target.amend})
    }
    /// The words of the note on a link: its target, and what is true of it.
    pub fn note(&self) -> String {
        let mut t = strings::t(
            "cli.links.show.line",
            &[
                ("from", &self.from),
                ("link", &self.link),
                ("title", &self.target.title),
            ],
        );
        if self.target.archived {
            t.push(' ');
            t.push_str(&strings::t("cli.links.show.archived", &[]));
        }
        if self.changed() {
            t.push(' ');
            t.push_str(&strings::t("cli.links.show.changed", &[]));
            if let Some(a) = &self.target.amend {
                t.push(' ');
                t.push_str(&strings::t(
                    "cli.links.show.changed_by",
                    &[("amend", a), ("intent", &self.target.intent)],
                ));
            }
        }
        t
    }
}

/// The hashes stored in the log of the intent in hand: link and linking record -> (target hash,
/// hash of the linking record then). The latest event of a pair wins.
fn stored(p: &Project) -> BTreeMap<(String, String), (String, String)> {
    let mut m = BTreeMap::new();
    if let Ok(log) = events::load_log(p) {
        for e in &log.events {
            if s(e, "kind") == EVENT {
                m.insert(
                    (s(e, "from").to_string(), s(e, "link").to_string()),
                    (s(e, "hash").to_string(), s(e, "from_h").to_string()),
                );
            }
        }
    }
    m
}

/// What the linking intent has approved for a record: the hash of the approved content, or the hash
/// of the file while its intent has approved nothing of it yet.
fn own_hash(st: Option<&events::State>, rec: &Value) -> String {
    st.and_then(|st| {
        gates::stage_of_kind(s(rec, "kind"))
            .and_then(|stage| gates::approved_entry(st, stage, s(rec, "id")))
    })
    .map(|(h, _)| h)
    .unwrap_or_else(|| evidence::record_hash(rec))
}

/// Follow every link of the records to other intents: the rows that passed and a sentence for each
/// link that cannot be followed. Writes nothing.
pub fn follow_inner(p: &Project, recs: &[Value]) -> (Vec<Row>, Vec<String>) {
    let mut rows = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    let mut reg: Option<Registry> = None;
    let mut tried = false;
    let mut keep: Option<BTreeMap<(String, String), (String, String)>> = None;
    let mut own: Option<Option<events::State>> = None;
    for r in recs {
        let from = s(r, "id").to_string();
        for l in links_of(r) {
            if !tried {
                tried = true;
                reg = Registry::load(p).ok();
            }
            let Some(reg) = reg.as_ref() else {
                bad.push(registry_line(&from));
                continue;
            };
            match resolve(p, reg, &l) {
                Err(e) => bad.push(e.line(&from)),
                Ok(t) => {
                    let keep = keep.get_or_insert_with(|| stored(p));
                    let own = own.get_or_insert_with(|| events::replay(p).ok());
                    let here = own_hash(own.as_ref(), r);
                    let (was, kept) = match keep.get(&(from.clone(), l.clone())) {
                        // The linking intent approved new content of the record: the link is read anew.
                        Some((_, fh)) if *fh != here => (None, false),
                        Some((h, _)) if *h != t.hash => (Some(h.clone()), true),
                        Some(_) => (None, true),
                        None => (None, false),
                    };
                    rows.push(Row {
                        from: from.clone(),
                        link: l,
                        target: t,
                        was,
                        from_hash: here,
                        kept,
                    });
                }
            }
        }
    }
    (rows, bad)
}

/// Follow the links of the records, refusing when any cannot be followed (the refusal lists all).
pub fn follow(p: &Project, recs: &[Value]) -> R<Vec<Row>> {
    let (rows, bad) = follow_inner(p, recs);
    if !bad.is_empty() {
        let mut steps = bad;
        steps.push(strings::t("cli.links.refused.do_this", &[]));
        return Err(refuse_owned(
            strings::t("cli.links.refused.refused", &[]),
            strings::t("cli.links.refused.because", &[]),
            steps,
            strings::t("cli.links.refused.worked_when", &[]),
        ));
    }
    Ok(rows)
}

/// Keep the hash of each target that passed and has none stored for the linking record as it is now.
pub fn keep(p: &Project, rows: &[Row]) -> R<()> {
    let items: Vec<(String, Value)> = rows
        .iter()
        .filter(|r| !r.kept)
        .map(|r| {
            (
                EVENT.to_string(),
                json!({"from": r.from, "link": r.link, "hash": r.target.hash,
                    "from_h": r.from_hash, "intent": r.target.intent, "id": r.target.id}),
            )
        })
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    events::append_many(p, items)?;
    Ok(())
}

fn linking_records(p: &Project) -> R<Vec<Value>> {
    Ok(p.list_records(None)?
        .into_iter()
        .filter(|r| !links_of(r).is_empty())
        .collect())
}

/// The records of the intent in hand that link to another intent, followed: the ledger check's view
/// of the links. Refuses when one cannot be followed.
pub fn follow_all(p: &Project) -> R<Vec<Row>> {
    let recs = linking_records(p)?;
    if recs.is_empty() {
        return Ok(Vec::new());
    }
    follow(p, &recs)
}

/// The same for the status, which never refuses: the rows that passed and the sentences for the rest.
pub fn follow_soft(p: &Project) -> (Vec<Row>, Vec<String>) {
    match linking_records(p) {
        Ok(recs) if !recs.is_empty() => follow_inner(p, &recs),
        _ => (Vec::new(), Vec::new()),
    }
}

/// A record of another intent that links to a record of the intent in hand.
#[derive(Clone, Debug)]
pub struct Linking {
    pub intent: String,
    pub id: String,
    pub title: String,
    /// The record of the intent in hand it leans on.
    pub leans_on: String,
}

/// The records of other intents of the space that link to one of `ids` of the intent in hand.
pub fn linked_records(p: &Project, ids: &[String]) -> Option<Vec<Linking>> {
    let mut out = Vec::new();
    // `None` says the list of intents cannot be read: no linking record can be named.
    let Ok(reg) = Registry::load(p) else {
        return None;
    };
    let own = p.intent().to_string();
    for (name, _) in reg.of_space(p.space()) {
        if name == own {
            continue;
        }
        let Ok(q) = p.clone().with_intent(p.space(), &name) else {
            continue;
        };
        let Ok(recs) = q.list_records(None) else {
            continue;
        };
        for r in recs {
            for l in links_of(&r) {
                if let Some((i, id)) = parse(&l) {
                    if i == own && ids.iter().any(|x| x == id) {
                        out.push(Linking {
                            intent: name.clone(),
                            id: s(&r, "id").to_string(),
                            title: s(&r, "title").to_string(),
                            leans_on: id.to_string(),
                        });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.intent, &a.id).cmp(&(&b.intent, &b.id)));
    out.dedup_by(|a, b| a.intent == b.intent && a.id == b.id && a.leans_on == b.leans_on);
    Some(out)
}

/// The records of other intents that link to one of `ids`, as `<intent>:<ID>` (D-47).
pub fn linked_by(p: &Project, ids: &[String]) -> Vec<String> {
    let Some(found) = linked_records(p, ids) else {
        return vec![strings::t("cli.links.impact.unreadable", &[])];
    };
    let mut v: Vec<String> = found
        .into_iter()
        .map(|l| format!("{}:{}", l.intent, l.id))
        .collect();
    v.dedup();
    v
}

/// A record's `refs` entries, with the linked record's intent, id, title and whether it changed.
pub fn decorate_row(p: &Project, row: &mut Value, rec: &Value) {
    if links_of(rec).is_empty() {
        return;
    }
    let (rows, _) = follow_inner(p, std::slice::from_ref(rec));
    let Some(refs) = row["refs"].as_array_mut() else {
        return;
    };
    for r in rows {
        let note = r.note();
        if let Some(e) = refs.iter_mut().find(|e| e["label"] == r.link.as_str()) {
            e["tip"] = json!(note);
            e["intent"] = json!(r.target.intent);
            e["id"] = json!(r.target.id);
            e["title"] = json!(r.target.title);
            e["changed"] = json!(r.changed());
            e["archived"] = json!(r.target.archived);
        }
    }
}

/// The text of a record of another intent that a brief carries. A link that cannot be followed is
/// named with the reason, never left out in silence.
pub fn brief_block(p: &Project, link: &str) -> Option<String> {
    let from = strings::t("cli.links.brief.from", &[]);
    let Ok(reg) = Registry::load(p) else {
        return Some(format!("### {link}\n\n{}\n\n", registry_line(&from)));
    };
    Some(match resolve(p, &reg, link) {
        Ok(t) => format!(
            "### {link}\n\n```\n{}\n```\n\n",
            serde_json::to_string_pretty(&t.record).unwrap_or_default()
        ),
        Err(e) => format!("### {link}\n\n{}\n\n", e.line(&from)),
    })
}

/// The part of a brief that carries the approved records of other intents that the given records
/// link to. Empty when they link to none.
pub fn brief_section(p: &Project, recs: &[Value]) -> String {
    let mut other: Vec<String> = Vec::new();
    for rec in recs {
        for l in links_of(rec) {
            if !other.contains(&l) {
                other.push(l);
            }
        }
    }
    other.sort();
    let blocks: Vec<String> = other.iter().filter_map(|l| brief_block(p, l)).collect();
    if blocks.is_empty() {
        return String::new();
    }
    format!(
        "## {}\n\n{}",
        strings::t("cli.links.brief.heading", &[]),
        blocks.concat()
    )
}
