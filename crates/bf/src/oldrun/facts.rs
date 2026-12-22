//! The facts of a run of the old flow, read from its log and nothing else.
//!
//! The old log is JSON lines. This reader folds the few things a migration needs: what the human
//! approved last for each id (the copy in the log, never the record file, which an open amendment edits
//! in place), the decisions with their quotes, the answers, the human's findings that are not settled,
//! and which units landed. It is self-contained on purpose: it does not use the fold of the old engine,
//! so the old engine's code can be deleted. It writes nothing, and a line it cannot read is counted and
//! skipped, never a failure.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::BufRead;

/// The most characters of a human's message kept beside a decision.
const WORDS_CAP: usize = 4000;

/// The last event of the log.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Head {
    pub seq: u64,
    pub at: String,
    pub hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LogInfo {
    pub events: u64,
    pub unreadable_lines: u64,
    pub first_kind: String,
    pub head: Head,
    pub kinds: BTreeMap<String, u64>,
}

/// What the human last approved for one id.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Approved {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// `gate:<round>` or `amend:<id>`.
    pub source: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub turn: Option<u64>,
    pub hash: String,
    /// The record as the human approved it, from the log. Absent for an entry that is only a file hash.
    pub record: Option<Value>,
}

/// An id that the human approved, and that a later approved round of the same stage left out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dropped {
    pub id: String,
    pub title: String,
    pub approved_by: String,
    pub left_out_by: String,
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateFact {
    pub gate: String,
    pub stage: String,
    pub round: u64,
    /// `opened`, `approved`, `rejected` or `skipped`.
    pub event: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub items: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Edit {
    pub id: String,
    pub how: String,
    pub record: Value,
    pub was: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Amendment {
    pub amend: String,
    pub title: String,
    /// `open`, `approved` or `withdrawn`.
    pub state: String,
    pub opened_at: String,
    pub last_at: String,
    pub ids: Vec<String>,
    /// The edits an open amendment has already put into the record files and the human has not approved.
    pub pending: Vec<Edit>,
}

/// An event that carries the human's words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Decision {
    /// `intent` or `workspace`: the log it was read from.
    pub log: String,
    pub kind: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub turn: Option<u64>,
    /// The whole message of the human that held the quote, when its turn is in the same log.
    pub words: String,
    /// The ids and names the event is about.
    pub about: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    pub question: String,
    pub seq: u64,
    pub at: String,
    pub turn: Option<u64>,
    pub words: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub checkpoint: String,
    pub round: u64,
    pub index: u64,
    /// `r<round>.<index>`, as the old engine names it.
    pub id: String,
    pub wording: String,
    pub severity: String,
    pub quote: String,
    pub turn: Option<u64>,
    /// `open`, `resolved`, `settled` or `fixed`. The rule is in `finding_state`.
    pub state: String,
    pub state_seq: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unit {
    pub unit: String,
    pub checkpoint: String,
    pub repo: String,
    pub branch: String,
    pub path: String,
    pub merge: String,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Units {
    pub landed: Vec<Unit>,
    pub started_not_landed: Vec<Unit>,
    pub parked: Vec<String>,
    pub approved_never_started: Vec<String>,
    pub started_not_approved: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Checkpoints {
    pub closed: Vec<String>,
    pub open: Vec<String>,
    pub not_started: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    pub name: String,
    pub url: String,
    pub at: String,
}

/// A verdict of the judge, made while the human was away, and whether a later event says it was seen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Judged {
    pub kind: String,
    pub seq: u64,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Facts {
    pub run: String,
    pub log: LogInfo,
    pub approved: Vec<Approved>,
    pub dropped: Vec<Dropped>,
    pub gates: Vec<GateFact>,
    pub amendments: Vec<Amendment>,
    pub decisions: Vec<Decision>,
    pub answers: Vec<Answer>,
    pub findings: Vec<Finding>,
    pub units: Units,
    pub checkpoints: Checkpoints,
    pub pages: Vec<Page>,
    pub judged: Vec<Judged>,
    pub judged_seen: Vec<Judged>,
    /// The last event about the absent flag: `set`, `released` or empty.
    pub absent: String,
}

/// Read a log from lines. `workspace` is the workspace log, read only for the decisions that name this
/// intent or none.
pub fn read(
    run: &str,
    intent_log: impl BufRead,
    workspace_log: Option<impl BufRead>,
    intent: &str,
) -> Facts {
    let mut f = Folder::new(run);
    for line in intent_log.lines().map_while(Result::ok) {
        f.line(&line);
    }
    if let Some(w) = workspace_log {
        for line in w.lines().map_while(Result::ok) {
            f.workspace_line(&line, intent);
        }
    }
    f.finish()
}

struct Opened {
    stage: String,
    round: u64,
    snapshot: Vec<(String, String, Option<Value>, String)>, // id, hash, record, title
}

struct HumanFinding {
    checkpoint: String,
    round: u64,
    index: u64,
    wording: String,
    severity: String,
    quote: String,
    turn: Option<u64>,
}

/// A fix that was opened: its checkpoint, the number of the event, and the findings it takes (round, index).
type FixOpen = (String, u64, Vec<(u64, u64)>);

struct Folder {
    facts: Facts,
    turns: HashMap<u64, String>,
    workspace_turns: HashMap<u64, String>,
    opened: BTreeMap<String, Opened>,
    // id -> approved entry
    approved: BTreeMap<String, Approved>,
    // stage -> ids shown in any opened round of it
    shown: BTreeMap<String, BTreeSet<String>>,
    amends: BTreeMap<String, Amendment>,
    human: Vec<HumanFinding>,
    resolved: HashMap<(String, u64, u64), u64>,
    settled: HashMap<(String, u64, u64), u64>,
    fix_open: Vec<FixOpen>,
    fix_done: Vec<(String, u64)>,
    unit_last: BTreeMap<String, Unit>,
    unit_state: BTreeMap<String, &'static str>,
    ck_seen: BTreeSet<String>,
    ck_closed: BTreeSet<String>,
    pages: BTreeMap<String, Page>,
}

fn s(ev: &Value, k: &str) -> String {
    ev.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn n(ev: &Value, k: &str) -> Option<u64> {
    match ev.get(k) {
        Some(Value::Number(x)) => x.as_u64(),
        Some(Value::String(t)) => t.trim().parse().ok(),
        _ => None,
    }
}

fn cap(text: &str) -> String {
    text.chars().take(WORDS_CAP).collect()
}

/// The ids of a number-ordered name, so `U-9` sorts before `U-10`.
fn natural(id: &str) -> (String, u64, String) {
    match id.rsplit_once('-') {
        Some((p, num)) => match num.parse::<u64>() {
            Ok(v) => (p.to_string(), v, String::new()),
            Err(_) => (id.to_string(), 0, String::new()),
        },
        None => (id.to_string(), 0, String::new()),
    }
}

impl Folder {
    fn new(run: &str) -> Folder {
        Folder {
            facts: Facts {
                run: run.to_string(),
                ..Facts::default()
            },
            turns: HashMap::new(),
            workspace_turns: HashMap::new(),
            opened: BTreeMap::new(),
            approved: BTreeMap::new(),
            shown: BTreeMap::new(),
            amends: BTreeMap::new(),
            human: Vec::new(),
            resolved: HashMap::new(),
            settled: HashMap::new(),
            fix_open: Vec::new(),
            fix_done: Vec::new(),
            unit_last: BTreeMap::new(),
            unit_state: BTreeMap::new(),
            ck_seen: BTreeSet::new(),
            ck_closed: BTreeSet::new(),
            pages: BTreeMap::new(),
        }
    }

    fn line(&mut self, line: &str) {
        if line.trim().is_empty() {
            return;
        }
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            self.facts.log.unreadable_lines += 1;
            return;
        };
        if !ev.is_object() {
            self.facts.log.unreadable_lines += 1;
            return;
        }
        self.event(&ev);
    }

    fn workspace_line(&mut self, line: &str, intent: &str) {
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let kind = s(&ev, "kind");
        let seq = n(&ev, "seq").unwrap_or(0);
        if kind == "human.turn" {
            self.workspace_turns.insert(seq, cap(&s(&ev, "text")));
            return;
        }
        let quote = s(&ev, "quote");
        let who = s(&ev, "intent");
        if quote.is_empty() || (!who.is_empty() && who != intent) {
            return;
        }
        let d = self.decision("workspace", &ev, &kind, &quote);
        self.facts.decisions.push(d);
    }

    fn decision(&self, log: &str, ev: &Value, kind: &str, quote: &str) -> Decision {
        let turn = n(ev, "turn");
        let turns = if log == "workspace" {
            &self.workspace_turns
        } else {
            &self.turns
        };
        let words = turn
            .and_then(|t| turns.get(&t).cloned())
            .unwrap_or_default();
        let mut about = Map::new();
        for k in [
            "gate",
            "amend",
            "checkpoint",
            "unit",
            "id",
            "ids",
            "rule",
            "subject",
            "scope",
            "value",
            "fate",
            "reason",
            "intent",
        ] {
            if let Some(v) = ev.get(k) {
                about.insert(k.to_string(), v.clone());
            }
        }
        Decision {
            log: log.to_string(),
            kind: kind.to_string(),
            seq: n(ev, "seq").unwrap_or(0),
            at: s(ev, "at"),
            quote: quote.to_string(),
            turn,
            words,
            about,
        }
    }

    fn event(&mut self, ev: &Value) {
        let kind = s(ev, "kind");
        let seq = n(ev, "seq").unwrap_or(0);
        let log = &mut self.facts.log;
        log.events += 1;
        if log.first_kind.is_empty() {
            log.first_kind = kind.clone();
        }
        *log.kinds.entry(kind.clone()).or_insert(0) += 1;
        log.head = Head {
            seq,
            at: s(ev, "at"),
            hash: s(ev, "h"),
        };
        if let Some(ck) = ev.get("checkpoint").and_then(Value::as_str) {
            self.ck_seen.insert(ck.to_string());
        }
        let quote = s(ev, "quote");
        // Approvals of gates and amendments are facts of their own; every other quote is a decision.
        let own = matches!(
            kind.as_str(),
            "gate.approve" | "gate.reject" | "gate.skip" | "amend.approve"
        );
        if !quote.is_empty() && !own {
            let d = self.decision("intent", ev, &kind, &quote);
            self.facts.decisions.push(d);
        }
        match kind.as_str() {
            "human.turn" => {
                self.turns.insert(seq, cap(&s(ev, "text")));
            }
            "gate.open" => self.gate_open(ev, seq),
            "gate.approve" | "gate.reject" | "gate.skip" => self.gate_close(ev, &kind, seq),
            "amend.open" | "amend.revise" | "amend.narrow" | "amend.title" | "amend.approve"
            | "amend.withdraw" | "amend.split" => self.amend(ev, &kind),
            "question.answered" => {
                let turn = n(ev, "turn");
                self.facts.answers.push(Answer {
                    question: s(ev, "question"),
                    seq,
                    at: s(ev, "at"),
                    turn,
                    words: turn
                        .and_then(|t| self.turns.get(&t).cloned())
                        .unwrap_or_default(),
                });
            }
            "checkpoint.finding.human" => self.human_finding(ev),
            "checkpoint.finding.edit" => {
                let key = (s(ev, "checkpoint"), n(ev, "round"), n(ev, "index"));
                if let (c, Some(r), Some(i)) = key {
                    let wording = {
                        let w = s(ev, "wording");
                        if w.is_empty() {
                            s(ev, "text")
                        } else {
                            w
                        }
                    };
                    for h in &mut self.human {
                        if h.checkpoint == c && h.round == r && h.index == i && !wording.is_empty()
                        {
                            h.wording = wording.clone();
                        }
                    }
                }
            }
            "checkpoint.finding.resolve" => {
                for (r, i) in keys_of(ev) {
                    self.resolved.insert((s(ev, "checkpoint"), r, i), seq);
                }
            }
            "checkpoint.finding.settle" | "checkpoint.fix.finding.settle" => {
                for (r, i) in keys_of(ev) {
                    self.settled.insert((s(ev, "checkpoint"), r, i), seq);
                }
            }
            "checkpoint.fix.open" => {
                let keys = ev
                    .get("finding_ids")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| Some((n(x, "round")?, n(x, "index")?)))
                            .collect()
                    })
                    .unwrap_or_default();
                self.fix_open.push((s(ev, "checkpoint"), seq, keys));
            }
            "checkpoint.fix.done" => self.fix_done.push((s(ev, "checkpoint"), seq)),
            "checkpoint.close" => {
                self.ck_closed.insert(s(ev, "checkpoint"));
            }
            "unit.start" | "unit.land" | "unit.park" => self.unit(ev, &kind),
            "page.published" => {
                let name = s(ev, "name");
                self.pages.insert(
                    name.clone(),
                    Page {
                        name,
                        url: s(ev, "url"),
                        at: s(ev, "at"),
                    },
                );
            }
            "absent.set" => self.facts.absent = "set".into(),
            "absent.release" => self.facts.absent = "released".into(),
            k if k.ends_with(".judge") => self.facts.judged.push(Judged {
                kind: kind.clone(),
                seq,
                at: s(ev, "at"),
            }),
            k if k.ends_with(".judge.seen") => self.facts.judged_seen.push(Judged {
                kind: kind.clone(),
                seq,
                at: s(ev, "at"),
            }),
            _ => {}
        }
    }

    fn gate_open(&mut self, ev: &Value, seq: u64) {
        let gate = s(ev, "gate");
        let stage = s(ev, "gate_kind");
        let mut snapshot = Vec::new();
        if let Some(m) = ev.get("snapshot").and_then(Value::as_object) {
            for (id, e) in m {
                let rec = e.get("rec").cloned();
                let title = rec
                    .as_ref()
                    .map(|r| s(r, "title"))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| s(e, "title"));
                snapshot.push((id.clone(), s(e, "h"), rec, title));
            }
        }
        self.shown
            .entry(stage.clone())
            .or_default()
            .extend(snapshot.iter().map(|x| x.0.clone()));
        self.facts.gates.push(GateFact {
            gate: gate.clone(),
            stage: stage.clone(),
            round: n(ev, "round").unwrap_or(0),
            event: "opened".into(),
            seq,
            at: s(ev, "at"),
            quote: String::new(),
            items: snapshot.len(),
        });
        self.opened.insert(
            gate,
            Opened {
                stage,
                round: n(ev, "round").unwrap_or(0),
                snapshot,
            },
        );
    }

    fn gate_close(&mut self, ev: &Value, kind: &str, seq: u64) {
        let gate = s(ev, "gate");
        let event = match kind {
            "gate.approve" => "approved",
            "gate.reject" => "rejected",
            _ => "skipped",
        };
        let (stage, round, items) = match self.opened.get(&gate) {
            Some(o) => (o.stage.clone(), o.round, o.snapshot.len()),
            None => (s(ev, "gate_kind"), 0, 0),
        };
        self.facts.gates.push(GateFact {
            gate: gate.clone(),
            stage: stage.clone(),
            round,
            event: event.into(),
            seq,
            at: s(ev, "at"),
            quote: s(ev, "quote"),
            items,
        });
        if kind != "gate.approve" {
            return;
        }
        let Some(snapshot) = self.opened.get(&gate).map(|o| o.snapshot.clone()) else {
            return;
        };
        let quote = s(ev, "quote");
        let turn = n(ev, "turn");
        let at = s(ev, "at");
        let in_round: BTreeSet<&String> = snapshot.iter().map(|x| &x.0).collect();
        // An id that an earlier round of this stage showed, that the human approved before, and that
        // this approved round leaves out, is dropped by this approval.
        let shown = self.shown.get(&stage).cloned().unwrap_or_default();
        let gone: Vec<String> = self
            .approved
            .iter()
            .filter(|(id, a)| !in_round.contains(id) && shown.contains(*id) && a.seq < seq)
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            if let Some(a) = self.approved.remove(&id) {
                self.facts.dropped.push(Dropped {
                    id,
                    title: a.title,
                    approved_by: a.source,
                    left_out_by: gate.clone(),
                    seq,
                });
            }
        }
        for (id, h, rec, title) in &snapshot {
            self.approved.insert(
                id.clone(),
                approved_entry(
                    id,
                    h,
                    rec.clone(),
                    title,
                    format!("gate:{gate}"),
                    seq,
                    &at,
                    &quote,
                    turn,
                ),
            );
        }
    }

    fn amend(&mut self, ev: &Value, kind: &str) {
        // A split names the amendment it split in `amendment`, every other event in `amend`.
        let mut id = s(ev, "amend");
        if id.is_empty() {
            id = s(ev, "amendment");
        }
        if id.is_empty() {
            return;
        }
        let seq = n(ev, "seq").unwrap_or(0);
        let at = s(ev, "at");
        let a = self.amends.entry(id.clone()).or_insert_with(|| Amendment {
            amend: id.clone(),
            title: String::new(),
            state: "open".into(),
            opened_at: at.clone(),
            last_at: at.clone(),
            ids: Vec::new(),
            pending: Vec::new(),
        });
        a.last_at = at.clone();
        if let Some(t) = ev.get("title").and_then(Value::as_str) {
            a.title = t.to_string();
        }
        if let Some(ids) = ev.get("ids").and_then(Value::as_array) {
            a.ids = ids
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
        }
        match kind {
            "amend.narrow" => {
                a.pending = ev
                    .get("changes")
                    .and_then(Value::as_array)
                    .map(|c| {
                        c.iter()
                            .map(|x| Edit {
                                id: s(x, "id"),
                                how: s(x, "how"),
                                record: x.get("record").cloned().unwrap_or(Value::Null),
                                was: x.get("was").cloned().unwrap_or(Value::Null),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "amend.withdraw" => {
                a.state = "withdrawn".into();
                a.pending.clear();
            }
            "amend.approve" => {
                a.state = "approved".into();
                a.pending.clear();
                let quote = s(ev, "quote");
                let turn = n(ev, "turn");
                let source = format!("amend:{id}");
                if let Some(m) = ev.get("content").and_then(Value::as_object) {
                    for (rid, e) in m {
                        let rec = e.get("rec").cloned();
                        let title = rec
                            .as_ref()
                            .map(|r| s(r, "title"))
                            .filter(|t| !t.is_empty())
                            .unwrap_or_else(|| s(e, "title"));
                        let entry = approved_entry(
                            rid,
                            &s(e, "h"),
                            rec,
                            &title,
                            source.clone(),
                            seq,
                            &at,
                            &quote,
                            turn,
                        );
                        self.approved.insert(rid.clone(), entry);
                    }
                }
            }
            "amend.split" => {}
            _ => {
                // A revision or a new narrowing reopens it.
                a.state = "open".into();
            }
        }
    }

    fn human_finding(&mut self, ev: &Value) {
        let checkpoint = s(ev, "checkpoint");
        let round = n(ev, "round").unwrap_or(0);
        let quotes: Vec<String> = ev
            .get("quotes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(list) = ev.get("findings").and_then(Value::as_array) {
            for (i, f) in list.iter().enumerate() {
                let wording = {
                    let a = s(f, "action");
                    if a.is_empty() {
                        s(f, "title")
                    } else {
                        a
                    }
                };
                self.human.push(HumanFinding {
                    checkpoint: checkpoint.clone(),
                    round,
                    index: i as u64 + 1,
                    wording,
                    severity: s(f, "severity"),
                    quote: quotes
                        .get(i)
                        .or(quotes.first())
                        .cloned()
                        .unwrap_or_default(),
                    turn: n(f, "turn").or_else(|| n(ev, "turn")),
                });
            }
        }
    }

    fn unit(&mut self, ev: &Value, kind: &str) {
        let unit = s(ev, "unit");
        let prev = self.unit_last.get(&unit).cloned();
        let mut u = prev.unwrap_or(Unit {
            unit: unit.clone(),
            checkpoint: String::new(),
            repo: String::new(),
            branch: String::new(),
            path: String::new(),
            merge: String::new(),
            at: String::new(),
        });
        let keep = |new: String, old: &str| if new.is_empty() { old.to_string() } else { new };
        u.checkpoint = keep(s(ev, "checkpoint"), &u.checkpoint);
        u.repo = keep(s(ev, "repo"), &u.repo);
        u.branch = keep(s(ev, "branch"), &u.branch);
        u.path = keep(s(ev, "path"), &u.path);
        u.at = s(ev, "at");
        match kind {
            "unit.start" => {
                u.merge.clear();
                self.unit_state.insert(unit.clone(), "started");
            }
            "unit.land" => {
                u.merge = keep(s(ev, "merge"), &u.merge);
                self.unit_state.insert(unit.clone(), "landed");
            }
            _ => {
                self.unit_state.insert(unit.clone(), "parked");
            }
        }
        self.unit_last.insert(unit, u);
    }

    fn finish(mut self) -> Facts {
        let mut approved: Vec<Approved> = self.approved.values().cloned().collect();
        approved.sort_by_key(|a| natural(&a.id));
        let approved_units: BTreeSet<String> = approved
            .iter()
            .filter(|a| a.kind == "unit")
            .map(|a| a.id.clone())
            .collect();
        let approved_cks: BTreeSet<String> = approved
            .iter()
            .filter(|a| a.kind == "checkpoint")
            .map(|a| a.id.clone())
            .collect();

        let mut units = Units::default();
        for (id, state) in &self.unit_state {
            let u = self.unit_last[id].clone();
            match *state {
                "landed" => units.landed.push(u),
                "started" => units.started_not_landed.push(u),
                _ => units.parked.push(id.clone()),
            }
        }
        units.landed.sort_by_key(|u| natural(&u.unit));
        units.started_not_landed.sort_by_key(|u| natural(&u.unit));
        units.parked.sort_by_key(|u| natural(u));
        units.approved_never_started = approved_units
            .iter()
            .filter(|u| !self.unit_state.contains_key(*u))
            .cloned()
            .collect();
        units.approved_never_started.sort_by_key(|u| natural(u));
        units.started_not_approved = self
            .unit_state
            .keys()
            .filter(|u| !approved_units.contains(*u))
            .cloned()
            .collect();
        units.started_not_approved.sort_by_key(|u| natural(u));

        let mut cks = Checkpoints::default();
        let all: BTreeSet<String> = approved_cks
            .iter()
            .chain(self.ck_seen.iter())
            .cloned()
            .collect();
        for k in all {
            if self.ck_closed.contains(&k) {
                cks.closed.push(k);
            } else if self.ck_seen.contains(&k) {
                cks.open.push(k);
            } else {
                cks.not_started.push(k);
            }
        }
        cks.closed.sort_by_key(|k| natural(k));
        cks.open.sort_by_key(|k| natural(k));
        cks.not_started.sort_by_key(|k| natural(k));

        let findings: Vec<Finding> = self
            .human
            .iter()
            .map(|h| {
                let (state, at) = self.finding_state(h);
                Finding {
                    checkpoint: h.checkpoint.clone(),
                    round: h.round,
                    index: h.index,
                    id: format!("r{}.{}", h.round, h.index),
                    wording: h.wording.clone(),
                    severity: h.severity.clone(),
                    quote: h.quote.clone(),
                    turn: h.turn,
                    state: state.into(),
                    state_seq: at,
                }
            })
            .collect();

        let mut amendments: Vec<Amendment> = self.amends.values().cloned().collect();
        amendments.sort_by_key(|a| natural(&a.amend));
        self.facts.approved = approved;
        self.facts.amendments = amendments;
        self.facts.findings = findings;
        self.facts.units = units;
        self.facts.checkpoints = cks;
        self.facts.pages = self.pages.values().cloned().collect();
        self.facts
            .decisions
            .sort_by_key(|d| (d.log != "intent", d.seq));
        self.facts
    }

    /// The state of a human finding, by one stated rule. `resolved`: a resolve event names it.
    /// `settled`: a settle event names it. `fixed`: a fix round that named it was opened, and a
    /// fix of the same checkpoint was done after. Else `open`. A fix may not have met the finding's
    /// meaning, so the migrator and the reader of a sample check this state.
    fn finding_state(&self, h: &HumanFinding) -> (&'static str, Option<u64>) {
        let key = (h.checkpoint.clone(), h.round, h.index);
        if let Some(seq) = self.resolved.get(&key) {
            return ("resolved", Some(*seq));
        }
        if let Some(seq) = self.settled.get(&key) {
            return ("settled", Some(*seq));
        }
        for (ck, opened, keys) in &self.fix_open {
            if *ck == h.checkpoint && keys.contains(&(h.round, h.index)) {
                if let Some((_, done)) = self
                    .fix_done
                    .iter()
                    .find(|(c, seq)| *c == h.checkpoint && seq > opened)
                {
                    return ("fixed", Some(*done));
                }
            }
        }
        ("open", None)
    }
}

fn keys_of(ev: &Value) -> Vec<(u64, u64)> {
    let mut v: Vec<(u64, u64)> = ev
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| Some((n(x, "round")?, n(x, "index")?)))
                .collect()
        })
        .unwrap_or_default();
    if v.is_empty() {
        if let (Some(r), Some(i)) = (n(ev, "round"), n(ev, "index")) {
            v.push((r, i));
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn approved_entry(
    id: &str,
    hash: &str,
    rec: Option<Value>,
    title: &str,
    source: String,
    seq: u64,
    at: &str,
    quote: &str,
    turn: Option<u64>,
) -> Approved {
    let kind = rec.as_ref().map(|r| s(r, "kind")).unwrap_or_default();
    Approved {
        id: id.to_string(),
        kind,
        title: title.to_string(),
        source,
        seq,
        at: at.to_string(),
        quote: quote.to_string(),
        turn,
        hash: hash.to_string(),
        record: rec,
    }
}

/// The facts as JSON, in the order the fields are declared.
pub fn to_json(f: &Facts) -> Value {
    json!(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn log(events: &[Value]) -> Cursor<Vec<u8>> {
        let mut out = String::new();
        for (i, e) in events.iter().enumerate() {
            let mut e = e.clone();
            e["seq"] = json!(i as u64 + 1);
            e["at"] = json!(format!("2026-12-01T00:00:{:02}Z", i % 60));
            e["h"] = json!(format!("h{}", i + 1));
            out.push_str(&e.to_string());
            out.push('\n');
        }
        Cursor::new(out.into_bytes())
    }

    fn rec(id: &str, kind: &str, title: &str) -> Value {
        json!({"id": id, "kind": kind, "title": title, "text": format!("text of {id}")})
    }

    fn snap(items: &[(&str, &str)]) -> Value {
        let mut m = Map::new();
        for (id, kind) in items {
            m.insert(
                id.to_string(),
                json!({"h": format!("hash-{id}"), "rec": rec(id, kind, &format!("title {id}"))}),
            );
        }
        Value::Object(m)
    }

    fn none() -> Option<Cursor<Vec<u8>>> {
        None
    }

    #[test]
    fn the_last_approved_copy_wins_and_amendments_replace() {
        let events = [
            json!({"kind": "project.init"}),
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea"), ("D-1", "decision")])}),
            json!({"kind": "human.turn", "text": "approve it"}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "approve", "turn": 3}),
            json!({"kind": "amend.open", "amend": "A-1", "ids": ["D-1"], "title": "change D-1"}),
            json!({"kind": "amend.approve", "amend": "A-1", "quote": "yes a-1", "turn": 3,
                   "content": {"D-1": {"h": "new", "rec": {"id": "D-1", "kind": "decision",
                   "title": "D-1 changed", "text": "changed"}}}}),
        ];
        let f = read("default/first", log(&events), none(), "first");
        assert_eq!(f.log.first_kind, "project.init");
        assert_eq!(f.log.events, 6);
        assert_eq!(f.log.head.seq, 6);
        let d1 = f.approved.iter().find(|a| a.id == "D-1").unwrap();
        assert_eq!(d1.title, "D-1 changed");
        assert_eq!(d1.source, "amend:A-1");
        assert_eq!(d1.quote, "yes a-1");
        let i1 = f.approved.iter().find(|a| a.id == "I-1").unwrap();
        assert_eq!(i1.source, "gate:idea-r1");
        assert_eq!(i1.record.as_ref().unwrap()["text"], "text of I-1");
        assert_eq!(f.amendments[0].state, "approved");
    }

    #[test]
    fn a_rejected_round_approves_nothing() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea")])}),
            json!({"kind": "gate.reject", "gate": "idea-r1", "quote": "no"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        let ev: Vec<&str> = f.gates.iter().map(|g| g.event.as_str()).collect();
        assert_eq!(ev, ["opened", "rejected"]);
        assert_eq!(f.gates[1].quote, "no");
    }

    #[test]
    fn an_id_left_out_of_the_approved_round_is_dropped_by_approval() {
        // U-2 was approved by an amendment, shown in round 1 of the plan, and left out of round 2.
        let events = [
            json!({"kind": "amend.approve", "amend": "A-1", "quote": "ok", "turn": 0,
                   "content": {"U-2": {"h": "x", "rec": rec("U-2", "unit", "late unit")}}}),
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit"), ("U-2", "unit")])}),
            json!({"kind": "gate.reject", "gate": "plan-r1", "quote": "rebuild"}),
            json!({"kind": "gate.open", "gate": "plan-r2", "gate_kind": "plan", "round": 2,
                   "snapshot": snap(&[("U-1", "unit"), ("U-3", "unit")])}),
            json!({"kind": "gate.approve", "gate": "plan-r2", "quote": "approve plan", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let ids: Vec<&str> = f.approved.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["U-1", "U-3"]);
        assert_eq!(f.dropped.len(), 1);
        assert_eq!(f.dropped[0].id, "U-2");
        assert_eq!(f.dropped[0].left_out_by, "plan-r2");
        assert_eq!(f.dropped[0].approved_by, "amend:A-1");
    }

    #[test]
    fn an_approved_id_of_another_stage_is_not_dropped() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea")])}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "a", "turn": 0}),
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit")])}),
            json!({"kind": "gate.approve", "gate": "plan-r1", "quote": "b", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved.len(), 2);
        assert!(f.dropped.is_empty());
    }

    #[test]
    fn an_open_amendment_keeps_its_pending_edits_and_is_not_approved() {
        let events = [
            json!({"kind": "amend.open", "amend": "A-2", "title": "checks run plain", "ids": ["X-1"]}),
            json!({"kind": "amend.narrow", "amend": "A-2", "changes": [
                {"how": "changed", "id": "X-1", "record": {"command": "new"}, "was": {"command": "old"}}]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        let a = &f.amendments[0];
        assert_eq!(a.state, "open");
        assert_eq!(a.pending.len(), 1);
        assert_eq!(a.pending[0].was["command"], "old");
        assert_eq!(a.title, "checks run plain");
    }

    #[test]
    fn a_withdrawn_amendment_has_no_pending_edits() {
        let events = [
            json!({"kind": "amend.open", "amend": "A-3", "ids": ["X-1"]}),
            json!({"kind": "amend.narrow", "amend": "A-3", "changes": [{"how": "new", "id": "X-9", "record": {}}]}),
            json!({"kind": "amend.withdraw", "amend": "A-3", "reason": "too big"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.amendments[0].state, "withdrawn");
        assert!(f.amendments[0].pending.is_empty());
    }

    #[test]
    fn decisions_carry_the_quote_and_the_whole_message() {
        let events = [
            json!({"kind": "human.turn", "text": "I accept the risk, go on"}),
            json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-1", "fate": "accepted",
                   "ids": [{"index": 1, "round": 2}], "quote": "I accept the risk", "turn": 1}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "x", "turn": 1}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(
            f.decisions.len(),
            1,
            "the approval of a gate is not listed twice"
        );
        assert_eq!(f.decisions[0].words, "I accept the risk, go on");
        assert_eq!(f.decisions[0].about["checkpoint"], "K-1");
        assert_eq!(f.decisions[0].about["fate"], "accepted");
    }

    #[test]
    fn workspace_decisions_of_this_intent_or_none_are_read() {
        let events = [json!({"kind": "project.init"})];
        let ws = log(&[
            json!({"kind": "human.turn", "text": "P-5 goes to project, decline the rest"}),
            json!({"kind": "rule.accepted", "id": "P-5", "quote": "P-5 goes to project", "turn": 1}),
            json!({"kind": "rule.declined", "id": "P-1", "quote": "decline P-1", "turn": 1, "intent": "other"}),
            json!({"kind": "rule.declined", "id": "P-2", "quote": "decline P-2", "turn": 1, "intent": "y"}),
        ]);
        let f = read("x/y", log(&events), Some(ws), "y");
        let ids: Vec<String> = f
            .decisions
            .iter()
            .map(|d| d.about["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, ["P-5", "P-2"]);
        assert_eq!(f.decisions[0].log, "workspace");
        assert!(f.decisions[0].words.contains("decline the rest"));
    }

    #[test]
    fn answers_carry_the_humans_words() {
        let events = [
            json!({"kind": "question.asked", "question": "Q-1"}),
            json!({"kind": "human.turn", "text": "Everything on the tenant API"}),
            json!({"kind": "question.answered", "question": "Q-1", "turn": 2}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.answers.len(), 1);
        assert_eq!(f.answers[0].question, "Q-1");
        assert_eq!(f.answers[0].words, "Everything on the tenant API");
    }

    fn human(round: u64, text: &str) -> Value {
        let mut finding = json!({"severity": "high"});
        finding["action"] = json!(text);
        json!({"kind": "checkpoint.finding.human", "checkpoint": "K-5", "round": round, "turn": 1,
               "findings": [finding], "quotes": [text]})
    }

    #[test]
    fn a_human_finding_is_open_resolved_settled_or_fixed_by_the_stated_rule() {
        let events = [
            human(5, "first"),
            human(6, "second"),
            human(7, "third"),
            human(8, "fourth"),
            json!({"kind": "checkpoint.finding.resolve", "checkpoint": "K-5", "id": "r5.1",
                   "ids": [{"index": 1, "round": 5}], "quote": "resolve r5.1"}),
            json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-5", "fate": "accepted",
                   "ids": [{"index": 1, "round": 6}], "quote": "accept"}),
            json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5",
                   "finding_ids": [{"index": 1, "round": 7}]}),
            json!({"kind": "checkpoint.fix.done", "checkpoint": "K-5"}),
            json!({"kind": "checkpoint.finding.edit", "checkpoint": "K-5", "round": 8, "index": 1,
                   "wording": "fourth, reworded"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let st: Vec<(&str, &str)> = f
            .findings
            .iter()
            .map(|x| (x.id.as_str(), x.state.as_str()))
            .collect();
        assert_eq!(
            st,
            [
                ("r5.1", "resolved"),
                ("r6.1", "settled"),
                ("r7.1", "fixed"),
                ("r8.1", "open")
            ]
        );
        assert_eq!(f.findings[3].wording, "fourth, reworded");
    }

    #[test]
    fn a_fix_that_is_not_done_does_not_fix_a_finding() {
        let events = [
            human(5, "first"),
            json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5",
                   "finding_ids": [{"index": 1, "round": 5}]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.findings[0].state, "open");
    }

    #[test]
    fn units_and_checkpoints_are_told_apart() {
        let events = [
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit"), ("U-2", "unit"), ("U-3", "unit"),
                                      ("K-1", "checkpoint"), ("K-2", "checkpoint"), ("K-3", "checkpoint")])}),
            json!({"kind": "gate.approve", "gate": "plan-r1", "quote": "ok", "turn": 0}),
            json!({"kind": "unit.start", "unit": "U-1", "checkpoint": "K-1", "repo": "api",
                   "branch": "bf/U-1", "path": "/w/U-1"}),
            json!({"kind": "unit.land", "unit": "U-1", "checkpoint": "K-1", "merge": "abc1234"}),
            json!({"kind": "unit.start", "unit": "U-2", "checkpoint": "K-2", "repo": "api", "branch": "bf/U-2"}),
            json!({"kind": "checkpoint.close", "checkpoint": "K-1", "merged": false}),
            json!({"kind": "unit.start", "unit": "U-9", "checkpoint": "K-2"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.units.landed.len(), 1);
        assert_eq!(f.units.landed[0].branch, "bf/U-1");
        assert_eq!(f.units.landed[0].merge, "abc1234");
        let running: Vec<&str> = f
            .units
            .started_not_landed
            .iter()
            .map(|u| u.unit.as_str())
            .collect();
        assert_eq!(running, ["U-2", "U-9"]);
        assert_eq!(f.units.approved_never_started, ["U-3"]);
        assert_eq!(f.units.started_not_approved, ["U-9"]);
        assert_eq!(f.checkpoints.closed, ["K-1"]);
        assert_eq!(f.checkpoints.open, ["K-2"]);
        assert_eq!(f.checkpoints.not_started, ["K-3"]);
    }

    #[test]
    fn a_unit_started_again_after_landing_is_running() {
        let events = [
            json!({"kind": "unit.start", "unit": "U-1"}),
            json!({"kind": "unit.land", "unit": "U-1", "merge": "m1"}),
            json!({"kind": "unit.start", "unit": "U-1"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.units.landed.is_empty());
        assert_eq!(f.units.started_not_landed.len(), 1);
        assert!(f.units.started_not_landed[0].merge.is_empty());
    }

    #[test]
    fn ids_sort_by_number_not_by_text() {
        let events = [
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-10", "unit"), ("U-9", "unit"), ("D-2", "decision")])}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "ok", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let ids: Vec<&str> = f.approved.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["D-2", "U-9", "U-10"]);
    }

    #[test]
    fn a_bad_line_is_counted_and_skipped() {
        let mut text = String::from("{\"kind\":\"project.init\",\"seq\":1}\nnot json\n[1,2]\n\n");
        text.push_str(
            "{\"kind\":\"absent.set\",\"seq\":2}\n{\"kind\":\"absent.release\",\"seq\":3}\n",
        );
        let f = read("x/y", Cursor::new(text.into_bytes()), none(), "y");
        assert_eq!(f.log.events, 3);
        assert_eq!(f.log.unreadable_lines, 2);
        assert_eq!(f.absent, "released");
    }

    #[test]
    fn judge_verdicts_and_their_seen_marks_are_listed() {
        let events = [
            json!({"kind": "finding.judge"}),
            json!({"kind": "release.judge"}),
            json!({"kind": "finding.judge.seen"}),
            json!({"kind": "finding.judge.token"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.judged.len(), 2);
        assert_eq!(f.judged_seen.len(), 1);
    }

    #[test]
    fn the_file_hash_entry_of_an_idea_has_no_record() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": {"idea.md": {"h": "filehash", "title": "Idea: x"}}}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "approve", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved.len(), 1);
        assert!(f.approved[0].record.is_none());
        assert_eq!(f.approved[0].hash, "filehash");
        assert_eq!(f.approved[0].title, "Idea: x");
    }

    #[test]
    fn it_changes_nothing_and_reads_the_same_twice() {
        let events = [
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit")])}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "ok", "turn": 0}),
        ];
        let a = read("x/y", log(&events), none(), "y");
        let b = read("x/y", log(&events), none(), "y");
        assert_eq!(a, b);
        assert_eq!(to_json(&a)["approved"][0]["id"], "U-1");
    }
}
