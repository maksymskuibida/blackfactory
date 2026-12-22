//! The learning loop (component C-15, D-67): the rule ledger of each space, the proposer's round after a
//! checkpoint closes or a run ends, the limits on a proposal, and the acceptance, declining and retiring
//! of a rule on the human's own words.
//!
//! The ledger is the replay of the events `rule.proposed`, `rule.accepted`, `rule.declined` and
//! `rule.retired` of the workspace log. A round is kept in the log of the intent it ran for: an event
//! `rule.round` opens it with the findings it reads, and the proposer's own report closes it.

use crate::decisions::Named;
use crate::events::{self, Event, Place, Scope};
use crate::intents::{self, RulesFacts};
use crate::refusal::{from_key, R};
use crate::spacefiles::{self, Change};
use crate::store::{s, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub mod correction;

/// The role that proposes.
pub const ROLE: &str = "rule-proposer";
/// The subject of the proposer's brief, token and report: the design stage's own, since no unit exists.
pub const SUBJECT: &str = crate::roles::DESIGN;
/// The most proposals one round holds (D-19).
pub const MAX_PER_ROUND: usize = 5;
/// The most bytes the text of one proposal holds (D-67).
pub const MAX_TEXT_BYTES: usize = 600;
/// The most bytes the note on what a proposal touches holds.
const MAX_TOUCHES_BYTES: usize = 200;

// ---- the ledger ----

/// Where a rule stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Waiting,
    Accepted,
    Declined,
    Retired,
}

/// One human decision on a rule: when, in which words, and what the words were read as.
#[derive(Clone, Debug, Default)]
pub struct Decided {
    pub at: String,
    pub quote: String,
    pub message: String,
    pub read_as: Vec<String>,
}

/// One proposal and the rule it became.
#[derive(Clone, Debug)]
pub struct Rule {
    pub id: String,
    pub space: String,
    pub intent: String,
    pub round: u64,
    pub text: String,
    pub hash: String,
    pub suggested: String,
    pub findings: Vec<String>,
    pub touches: String,
    /// The position of the proposal's event in the workspace log.
    pub pos: u64,
    pub at: String,
    pub state: St,
    /// The layer the rule was written into, once accepted.
    pub layer: String,
    pub accepted: Option<Decided>,
    pub declined: Option<Decided>,
    pub retired: Option<Decided>,
    /// The hash the acceptance event held.
    pub written_hash: String,
    /// Who proposed it: `human` for a correction the conductor filed in the human's words, else empty.
    pub source: String,
    /// The human's words a correction is tied to; empty for the proposer's own proposals.
    pub quote: String,
}

/// The rules of each space, in the order of their ids, by the replay of the workspace log.
pub type Ledger = BTreeMap<String, Vec<Rule>>;

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn decided(ev: &Value) -> Decided {
    Decided {
        at: s(ev, "at").to_string(),
        quote: s(ev, "quote").to_string(),
        message: s(ev, "message").to_string(),
        read_as: strs(&ev["read_as"]),
    }
}

/// The ledger of every space, from the workspace log.
pub fn ledger(p: &Project) -> R<Ledger> {
    let log = events::load_workspace_log(p)?;
    let mut out: Ledger = BTreeMap::new();
    for ev in &log.events {
        let kind = s(ev, "kind");
        if !matches!(
            kind,
            "rule.proposed" | "rule.accepted" | "rule.declined" | "rule.retired"
        ) {
            continue;
        }
        let space = s(ev, "space").to_string();
        let id = ev["rule"]
            .as_str()
            .or(ev["id"].as_str())
            .unwrap_or("")
            .to_string();
        let rules = out.entry(space.clone()).or_default();
        if kind == "rule.proposed" {
            rules.push(Rule {
                id,
                space,
                intent: s(ev, "intent").to_string(),
                round: ev["round"].as_u64().unwrap_or(0),
                text: s(ev, "text").to_string(),
                hash: s(ev, "hash").to_string(),
                suggested: s(ev, "layer").to_string(),
                findings: strs(&ev["findings"]),
                touches: s(ev, "touches").to_string(),
                pos: ev["seq"].as_u64().unwrap_or(0),
                at: s(ev, "at").to_string(),
                state: St::Waiting,
                layer: String::new(),
                accepted: None,
                declined: None,
                retired: None,
                written_hash: String::new(),
                source: s(ev, "source").to_string(),
                quote: s(ev, "quote").to_string(),
            });
            continue;
        }
        let Some(r) = rules.iter_mut().find(|r| r.id == id) else {
            continue;
        };
        match kind {
            "rule.accepted" if r.state == St::Waiting => {
                r.state = St::Accepted;
                r.layer = s(ev, "layer").to_string();
                r.accepted = Some(decided(ev));
                r.written_hash = s(ev, "hash").to_string();
            }
            "rule.declined" if r.state == St::Waiting => {
                r.state = St::Declined;
                r.declined = Some(decided(ev));
            }
            "rule.retired" if r.state == St::Accepted => {
                r.state = St::Retired;
                r.retired = Some(decided(ev));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The rules of one space.
pub fn of_space(l: &Ledger, space: &str) -> Vec<Rule> {
    l.get(space).cloned().unwrap_or_default()
}

/// The proposals that wait in a space.
pub fn waiting(l: &Ledger, space: &str) -> Vec<Rule> {
    of_space(l, space)
        .into_iter()
        .filter(|r| r.state == St::Waiting)
        .collect()
}

/// The rules in force of a space, in one layer when `layer` names it.
pub fn in_force(l: &Ledger, space: &str, layer: Option<&str>) -> Vec<Rule> {
    of_space(l, space)
        .into_iter()
        .filter(|r| r.state == St::Accepted && layer.is_none_or(|y| r.layer == y))
        .collect()
}

/// A text with its case and spacing ignored, as the check for a repeat reads it.
pub fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The text set in by two columns, line by line.
pub fn set_in(text: &str) -> String {
    text.lines()
        .map(|l| format!("  {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn today(at: &str) -> String {
    at.chars().take(10).collect()
}

// ---- the form of a proposal ----

/// The reason a text breaks the form, as the last part of a key under `cli.rules.why.`, or none.
pub fn text_fault(text: &str) -> Option<&'static str> {
    if text.trim().is_empty() {
        return Some("empty");
    }
    if text.len() > MAX_TEXT_BYTES {
        return Some("too_long");
    }
    for c in text.chars() {
        if (c.is_control() && c != '\n') || crate::spacefiles::edit::invisible(c) {
            return Some("control");
        }
    }
    let lower = text.to_lowercase();
    if lower.contains("<!--") || lower.contains("-->") || lower.contains("bf:") {
        return Some("marker");
    }
    let cs: Vec<char> = text.chars().collect();
    for (i, c) in cs.iter().enumerate() {
        if *c == '<' {
            if let Some(n) = cs.get(i + 1) {
                if n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?') {
                    return Some("tag");
                }
            }
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.iter().any(|l| l.trim().is_empty()) {
        return Some("paragraph");
    }
    for l in &lines {
        let l = l.trim();
        let rule_line = l.len() >= 2 && l.chars().all(|c| c == '=' || c == '-');
        if l.starts_with('#') || rule_line {
            return Some("heading");
        }
    }
    None
}

// ---- the round ----

/// What the log of the intent says of the learning loop.
#[derive(Clone, Debug, Default)]
pub struct RoundSt {
    /// The open round: its number and the findings it reads.
    pub open: Option<(u64, Vec<String>)>,
    /// Every finding an earlier or the open round read.
    pub covered: BTreeSet<String>,
    pub rounds: u64,
    /// Whether a checkpoint closed or a run ended after the last round opened.
    pub triggered: bool,
}

/// The state of the loop in the intent in hand.
pub fn round_state(p: &Project) -> R<RoundSt> {
    let log = events::load_log(p)?;
    let mut r = RoundSt::default();
    let mut last = 0u64;
    for ev in &log.events {
        let seq = ev["seq"].as_u64().unwrap_or(0);
        match s(ev, "kind") {
            "rule.round" => {
                r.rounds = ev["round"].as_u64().unwrap_or(r.rounds + 1);
                let f = strs(&ev["findings"]);
                r.covered.extend(f.iter().cloned());
                r.open = Some((r.rounds, f));
                last = seq;
                r.triggered = false;
            }
            "unit.role-report" if s(ev, "role") == ROLE => r.open = None,
            "checkpoint.close" | "run.stop" if seq > last => r.triggered = true,
            _ => {}
        }
    }
    Ok(r)
}

/// Where a round came from, by the intent's log: the checkpoint that closed before the `rule.round`
/// event (`Some(Some(id))`), the end of the run (`Some(None)`), or nothing the log shows (`None`).
pub fn round_origin(p: &Project, round: u64) -> Option<Option<String>> {
    let log = events::load_log(p).ok()?;
    let mut trigger: Option<Option<String>> = None;
    for ev in &log.events {
        match s(ev, "kind") {
            "checkpoint.close" => trigger = Some(Some(s(ev, "checkpoint").to_string())),
            "run.stop" => trigger = Some(None),
            "rule.round" if ev["round"].as_u64() == Some(round) => return trigger,
            "rule.round" => trigger = None,
            _ => {}
        }
    }
    None
}

/// The findings of the checkpoint reviews, the audit rounds and the fix reviews of the intent, as the log
/// holds them (they are no records). Each carries an id `<checkpoint>:r<round>.<n>` or
/// `<checkpoint>:f<round>.<n>`, its fields and how it ended.
pub fn review_findings(p: &Project) -> R<Vec<Value>> {
    let log = events::load_log(p)?;
    if !log.events.iter().any(|e| {
        matches!(
            s(e, "kind"),
            "checkpoint.review.done" | "checkpoint.fix.reviewed" | "evidence.outcome"
        )
    }) {
        return Ok(Vec::new());
    }
    let st = events::replay(p)?;
    let mut out = Vec::new();
    // The fix each fix review belongs to, and the fixes that were aborted.
    let mut aborted: BTreeSet<u64> = BTreeSet::new();
    {
        let abort_seqs: BTreeSet<u64> = st.ck_fix_aborts.iter().map(|a| a.seq).collect();
        let mut open_now: BTreeMap<&str, u64> = BTreeMap::new();
        for ev in &log.events {
            let seq = ev["seq"].as_u64().unwrap_or(0);
            match s(ev, "kind") {
                "checkpoint.fix.open" => {
                    open_now.insert(s(ev, "checkpoint"), seq);
                }
                "checkpoint.fix.abort" if abort_seqs.contains(&seq) => {
                    if let Some(o) = open_now.get(s(ev, "checkpoint")) {
                        aborted.insert(*o);
                    }
                }
                _ => {}
            }
        }
    }
    let mut cur_open: BTreeMap<String, u64> = BTreeMap::new();
    for (n, ev) in log.events.iter().enumerate() {
        let seq = ev["seq"].as_u64().unwrap_or(0);
        match s(ev, "kind") {
            "checkpoint.fix.open" => {
                cur_open.insert(s(ev, "checkpoint").to_string(), seq);
            }
            "evidence.outcome" if s(ev, "outcome") == "fail" => {
                let check = s(ev, "check");
                let receipt = s(ev, "receipt");
                let later_pass = log.events.iter().skip(n + 1).any(|e| {
                    s(e, "kind") == "evidence.run"
                        && s(e, "check") == check
                        && e["exit"].as_i64() == Some(0)
                });
                let outcome = if later_pass {
                    t("cli.rules.brief.outcome.verifier_fixed", &[])
                } else {
                    t("cli.rules.brief.outcome.open", &[])
                };
                let mut one = json!({
                    "id": format!("verifier:{receipt}"),
                    "severity": t("cli.rules.brief.verifier.severity", &[]),
                    "title": t("cli.rules.brief.verifier.title", &[("check", check)]),
                    "where": s(ev, "unit"),
                    "outcome": outcome, "checkpoint": "",
                    "state": if later_pass { "fixed" } else { "open" },
                    "accept_lines": Vec::<String>::new(),
                });
                one["action"] = json!(t("cli.rules.brief.verifier.action", &[]));
                out.push(one);
            }
            _ => {}
        }
        let tag = match s(ev, "kind") {
            "checkpoint.review.done" if !ev["aborted_by_human"].as_bool().unwrap_or(false) => "r",
            "checkpoint.fix.reviewed" => "f",
            _ => continue,
        };
        if s(ev, "result") != "findings" {
            continue;
        }
        let k = s(ev, "checkpoint");
        let round = ev["round"].as_u64().unwrap_or(0) as u32;
        let fix_open = cur_open.get(k).copied().unwrap_or(0);
        for (i, f) in ev["findings"].as_array().into_iter().flatten().enumerate() {
            if crate::ckreview::is_ask(f) {
                continue;
            }
            let mut state = "open";
            // What the human gave with an accept, as lines; none for any other end and for the judge's accept
            // (R-109).
            let mut accept_lines: Vec<String> = Vec::new();
            let outcome = if tag == "r" {
                if let Some((x, _)) = crate::ckreview::fate(&st, k, round, i, f) {
                    state = match x.as_str() {
                        "fixed" => "fixed",
                        "answered" => "answered",
                        "accepted" => "accepted",
                        "resolved" => "resolved",
                        _ => "declined",
                    };
                    let human = st
                        .ck_settled
                        .iter()
                        .rev()
                        .find(|c| {
                            c.checkpoint == k && c.round == round && c.index as usize == i + 1
                        })
                        .filter(|c| c.fate == "accepted" && c.by.is_empty());
                    if let Some(c) = human {
                        accept_lines = crate::unitaccept::why::lines_of_stored(&c.reason);
                    }
                }
                crate::ckreview::fate_text(&st, k, round, i, f)
            } else {
                let id = format!("f{round}.{}", i + 1);
                let counted_by = st.accepted.iter().find(|a| {
                    a.scope == "fix"
                        && a.subject == k
                        && a.fix_open == fix_open
                        && a.round == round
                        && a.index as usize == i + 1
                });
                let counted = counted_by.is_some();
                let open = st
                    .ck_fix
                    .as_ref()
                    .filter(|x| x.checkpoint == k && x.open_seq == fix_open)
                    .is_some_and(|x| {
                        let name =
                            crate::ckfix::id_of(x, round, i as u32 + 1).unwrap_or(id.clone());
                        crate::ckfix::open_ids(x).iter().any(|(o, _)| *o == name)
                    });
                if counted {
                    state = "accepted";
                    if let Some(a) = counted_by.filter(|a| a.by.is_empty()) {
                        accept_lines = crate::unitaccept::why::lines_of_stored(
                            &crate::unitaccept::why::human_reason_at(
                                &log.events,
                                a.seq,
                                &["checkpoint.fix.finding.settle"],
                            ),
                        );
                    }
                    t("cli.rules.brief.outcome.fix_accepted", &[])
                } else if open {
                    t("cli.rules.brief.outcome.open", &[])
                } else if aborted.contains(&fix_open) {
                    t("cli.rules.brief.outcome.fix_aborted", &[])
                } else {
                    state = "fixed";
                    t("cli.rules.brief.outcome.fix_review", &[])
                }
            };
            let place = if s(f, "where").is_empty() {
                s(f, "file")
            } else {
                s(f, "where")
            };
            let mut one = json!({
                "id": format!("{k}:{tag}{round}.{}", i + 1),
                "severity": s(f, "severity"), "title": s(f, "title"), "where": place,
                "outcome": outcome, "checkpoint": k, "state": state, "accept_lines": accept_lines,
            });
            // The finding's own field, not a directive's (the closure guard reads `"action":` in source).
            one["action"] = f["action"].clone();
            out.push(one);
        }
    }
    Ok(out)
}

/// The findings not yet read by a round, split into those of the build and those of the design
/// reviews and amendment reviews. Each is its record, or for a checkpoint review, a fix review or an
/// audit round its entry in the log.
pub fn unread(p: &Project, covered: &BTreeSet<String>) -> R<(Vec<Value>, Vec<Value>)> {
    let mut build = Vec::new();
    let mut design = Vec::new();
    for f in review_findings(p)? {
        if !covered.contains(s(&f, "id")) {
            build.push(f);
        }
    }
    let mut all = p.list_records(crate::schema::kind_by_name("finding"))?;
    all.sort_by(|a, b| {
        let key = |v: &Value| {
            crate::schema::parse_id(s(v, "id"))
                .map(|(_, n)| n)
                .unwrap_or(0)
        };
        key(a).cmp(&key(b))
    });
    for f in all {
        if covered.contains(s(&f, "id")) {
            continue;
        }
        if !s(&f, "unit").is_empty() {
            build.push(f);
        } else {
            design.push(f);
        }
    }
    Ok((build, design))
}

/// Whether a round is due: findings of the build were filed since the loop last ran, and a checkpoint
/// closed or a run ended since (R-25).
pub fn due(p: &Project, r: &RoundSt) -> R<bool> {
    if r.open.is_some() || !r.triggered {
        return Ok(false);
    }
    Ok(!unread(p, &r.covered)?.0.is_empty())
}

/// The round that is open, opening one when it is due; none when neither.
pub fn open_round(p: &Project) -> R<Option<(u64, Vec<String>)>> {
    let r = round_state(p)?;
    if let Some(o) = r.open {
        return Ok(Some(o));
    }
    if !due(p, &r)? {
        return Ok(None);
    }
    let (build, design) = unread(p, &r.covered)?;
    let ids: Vec<String> = build
        .iter()
        .chain(design.iter())
        .map(|f| s(f, "id").to_string())
        .collect();
    let round = r.rounds + 1;
    events::append(p, "rule.round", json!({"round": round, "findings": ids}))?;
    Ok(Some((round, ids)))
}

/// The directives `bf next` adds for the proposer: one while a round is due or open.
pub fn next_directive(p: &Project) -> Vec<Value> {
    let Ok(r) = round_state(p) else {
        return Vec::new();
    };
    let open = r.open.is_some();
    if !open {
        if !due(p, &r).unwrap_or(false) {
            return Vec::new();
        }
        if let Ok(st) = events::replay(p) {
            if crate::waits::cap_stop(p, &st).is_some() {
                return Vec::new();
            }
        }
    }
    let n = match &r.open {
        Some((_, f)) => f.len(),
        None => unread(p, &r.covered)
            .map(|(b, d)| b.len() + d.len())
            .unwrap_or(0),
    };
    vec![json!({
        "role": ROLE, "action": "propose-rules", "unit": SUBJECT,
        "findings": n,
        "brief": p.briefs_dir().join(format!("{SUBJECT}-{ROLE}.md")).to_string_lossy().to_string(),
        "commands": [format!("bf brief {SUBJECT} --role {ROLE}")],
        "note": t("cli.rules.directive.note", &[("count", &n.to_string())]),
        "report": t("cli.rules.directive.report", &[("subject", SUBJECT), ("role", ROLE)]),
    })]
}

/// The information `bf next` gives on the proposals that wait in the space of the intent in hand: the
/// number and the link of the rules page. Never a directive (R-25, D-33).
pub fn next_info(p: &Project) -> Option<Value> {
    let l = ledger(p).ok()?;
    let n = waiting(&l, p.space()).len();
    if n == 0 {
        return None;
    }
    let link = events::replay(p)
        .ok()
        .and_then(|st| {
            [format!("rules-{}", p.space()), "rules".to_string()]
                .iter()
                .find_map(|k| st.pages.get(k).map(|(u, _)| u.clone()))
        })
        .unwrap_or_default();
    Some(json!({
        "count": n, "space": p.space(), "link": link,
        "line": crate::strings::info(&t("cli.next.proposals", &[("count", &n.to_string()), ("link", &link)])),
    }))
}

// ---- the proposer's brief ----

fn finding_line(f: &Value) -> String {
    let outcome = if s(f, "outcome").is_empty() {
        t("cli.rules.brief.outcome.open", &[])
    } else {
        s(f, "outcome").to_string()
    };
    let mut line = t(
        "cli.rules.brief.finding",
        &[
            ("id", s(f, "id")),
            ("severity", s(f, "severity")),
            ("title", s(f, "title")),
            ("where", s(f, "where")),
            ("action", s(f, "action")),
            ("outcome", &outcome),
        ],
    );
    // What the human gave with an accept, after the outcome (R-109). A fix finding built from the log carries
    // its lines; a finding record holds them itself. A checkpoint review finding's outcome is the sentence
    // that already holds the reason, so it gets no second line.
    let why = match f.get("accept_lines").and_then(|l| l.as_array()) {
        Some(_) if is_review_round(s(f, "id")) => String::new(),
        Some(lines) => crate::unitaccept::why::block(
            &lines
                .iter()
                .filter_map(|l| l.as_str().map(str::to_string))
                .collect::<Vec<_>>(),
        ),
        None => crate::unitaccept::why::block_of_record(f),
    };
    // The proposer's list puts each line of the finding on a line of its own; the block ends in a line break
    // and the caller adds one more.
    if !why.is_empty() {
        line.push('\n');
        line.push_str(why.trim_end_matches('\n'));
    }
    line
}

/// Whether a finding built from the log is a finding of a checkpoint review round (`<checkpoint>:r<round>.<n>`).
fn is_review_round(id: &str) -> bool {
    id.rsplit(':')
        .next()
        .is_some_and(|x| x.starts_with('r') && x.contains('.'))
}

/// The layers of a space, each with the rules the engine added that are in force and the human's own
/// text outside the blocks.
pub fn layers_view(p: &Project, space: &str, l: &Ledger) -> Vec<Value> {
    spacefiles::LAYERS
        .iter()
        .map(|layer| {
            let text = spacefiles::layer_text(p, space, layer);
            let mut own = text.clone();
            for id in spacefiles::rules::ids(&text) {
                if let Ok(x) = spacefiles::rules::remove_block(&own, &id) {
                    own = x;
                }
            }
            let rules: Vec<Value> = in_force(l, space, Some(layer))
                .iter()
                .map(|r| {
                    json!({"id": r.id, "date": today(r.accepted.as_ref().map(|a| a.at.as_str()).unwrap_or("")),
                        "findings": r.findings, "text": r.text, "hash": r.hash})
                })
                .collect();
            json!({"layer": layer, "rules": rules, "own": own.trim()})
        })
        .collect()
}

/// The whole brief of the proposer for the open round, as the engine writes it; empty for any other role
/// or while no round is open (H-12).
pub fn proposer_brief(p: &Project, role: &str) -> String {
    if role != ROLE {
        return String::new();
    }
    let Ok(r) = round_state(p) else {
        return String::new();
    };
    let Some((round, ids)) = r.open else {
        return String::new();
    };
    let Ok(l) = ledger(p) else {
        return String::new();
    };
    let space = p.space().to_string();
    let mut md = String::new();
    let mut build = Vec::new();
    let mut design = Vec::new();
    let from_logs = review_findings(p).unwrap_or_default();
    for id in &ids {
        if let Some(f) = from_logs.iter().find(|f| s(f, "id") == id) {
            build.push(f.clone());
        } else if let Ok(Some(f)) = p.get_record(id) {
            if s(&f, "unit").is_empty() {
                design.push(f);
            } else {
                build.push(f);
            }
        }
    }
    md.push_str(&format!(
        "## {}\n\n",
        t(
            "cli.rules.brief.round",
            &[("round", &round.to_string()), ("space", &space)]
        )
    ));
    md.push_str(&format!("### {}\n\n", t("cli.rules.brief.build", &[])));
    for f in &build {
        md.push_str(&format!("{}\n", finding_line(f)));
    }
    md.push_str(&format!("\n### {}\n\n", t("cli.rules.brief.design", &[])));
    if design.is_empty() {
        md.push_str(&format!("{}\n", t("cli.holds.empty", &[])));
    }
    for f in &design {
        md.push_str(&format!("{}\n", finding_line(f)));
    }
    md.push_str(&format!("\n## {}\n\n", t("cli.rules.brief.in_force", &[])));
    for v in layers_view(p, &space, &l) {
        let layer = v["layer"].as_str().unwrap_or("");
        md.push_str(&format!(
            "### {}\n\n",
            t(&format!("cli.layer.{layer}"), &[])
        ));
        let rules = v["rules"].as_array().cloned().unwrap_or_default();
        let own = v["own"].as_str().unwrap_or("");
        if rules.is_empty() && own.is_empty() {
            md.push_str(&format!("{}\n\n", t("cli.holds.empty", &[])));
            continue;
        }
        for x in &rules {
            md.push_str(&format!("- {}\n{}\n", s(x, "id"), set_in(s(x, "text"))));
        }
        if !own.is_empty() {
            md.push_str(&format!(
                "- {}\n{}\n",
                t("cli.rules.own_text", &[]),
                set_in(own)
            ));
        }
        md.push('\n');
    }
    md.push_str(&format!("## {}\n\n", t("cli.rules.brief.declined", &[])));
    let declined: Vec<Rule> = of_space(&l, &space)
        .into_iter()
        .filter(|r| r.state == St::Declined)
        .collect();
    if declined.is_empty() {
        md.push_str(&format!("{}\n", t("cli.holds.empty", &[])));
    }
    for r in &declined {
        md.push_str(&format!("- {}\n{}\n", r.id, set_in(&r.text)));
    }
    md.push_str(&format!("\n## {}\n\n", t("cli.rules.brief.retired", &[])));
    let retired: Vec<Rule> = of_space(&l, &space)
        .into_iter()
        .filter(|r| r.state == St::Retired)
        .collect();
    if retired.is_empty() {
        md.push_str(&format!("{}\n", t("cli.holds.empty", &[])));
    }
    for r in &retired {
        md.push_str(&format!("- {}\n{}\n", r.id, set_in(&r.text)));
    }
    md.push_str(&format!(
        "\n## {}\n\n{}\n",
        t("cli.rules.brief.how.title", &[]),
        t(
            "cli.rules.brief.how",
            &[
                ("max", &MAX_PER_ROUND.to_string()),
                ("bytes", &MAX_TEXT_BYTES.to_string()),
            ]
        )
    ));
    md
}

/// Write the brief of the proposer to the briefs folder, opening the round when it is due.
pub fn write_brief(p: &Project, r: &crate::roles::Role) -> R<std::path::PathBuf> {
    if open_round(p)?.is_none() {
        return Err(from_key("cli.refusal.rules.no_round", &[]));
    }
    let mut md = format!(
        "# {}\n\n",
        t(
            "cli.rules.brief.title",
            &[("subject", SUBJECT), ("role", ROLE)]
        )
    );
    md.push_str(&format!(
        "## {}\n\n{}\n\n",
        t("cli.rules.brief.role", &[]),
        r.summary_text()
    ));
    md.push_str(&proposer_brief(p, ROLE));
    // The rule section of every brief (R-22): the brief.written event records its size and layers (T-11).
    md.push_str(&crate::spacefiles::brief_sections(p, ROLE));
    md.push_str(&format!(
        "\n## {}\n\n{}\n",
        t("cli.rules.brief.may", &[]),
        t("cli.rules.brief.read", &[])
    ));
    for x in r.reads_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&format!("\n{}\n", t("cli.rules.brief.write", &[])));
    for x in r.writes_list() {
        md.push_str(&format!("- {x}\n"));
    }
    md.push_str(&format!("\n{}\n", t("cli.rules.brief.run", &[])));
    for x in r.runs_list() {
        md.push_str(&format!("- `{x}`\n"));
    }
    md.push_str(&format!(
        "\n## {}\n\n- {}\n",
        t("cli.rules.brief.rules_title", &[]),
        t(
            "cli.rules.brief.rules",
            &[("subject", SUBJECT), ("role", ROLE)]
        )
    ));
    let path = p.briefs_dir().join(format!("{SUBJECT}-{ROLE}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

// ---- proposing ----

pub(crate) fn bad(n: usize, why: &str) -> crate::refusal::Fail {
    from_key(
        "cli.refusal.rules.proposal",
        &[
            ("n", &n.to_string()),
            ("why", &t(&format!("cli.rules.why.{why}"), &[])),
        ],
    )
}

/// The text of one proposal, trimmed, when it keeps the form of a text.
pub(crate) fn item_text(n: usize, it: &Value) -> R<String> {
    let text = it["text"].as_str().unwrap_or("").trim().to_string();
    match text_fault(&text) {
        Some(why) => Err(bad(n, why)),
        None => Ok(text),
    }
}

/// What a proposal says of what it touches and of its layer, and that its text is new to `seen`
/// (which takes it): the checks every form of proposal shares. Returns the touches and the layer.
pub(crate) fn item_rest(
    n: usize,
    it: &Value,
    text: &str,
    seen: &mut BTreeSet<String>,
) -> R<(String, String)> {
    let touches = it["touches"].as_str().unwrap_or("").trim().to_string();
    if touches.is_empty() {
        return Err(bad(n, "no_touches"));
    }
    if touches.len() > MAX_TOUCHES_BYTES || text_fault(&touches).is_some() {
        return Err(bad(n, "bad_touches"));
    }
    let layer = it["layer"].as_str().unwrap_or("project").to_string();
    if !spacefiles::LAYERS.contains(&layer.as_str()) || layer == "organisation" {
        return Err(bad(n, "bad_layer"));
    }
    if !seen.insert(normal(text)) {
        return Err(bad(n, "repeat"));
    }
    Ok((touches, layer))
}

/// Take the proposals of one file for the open round of the intent in hand. The whole file is refused
/// when one proposal breaks a limit.
pub fn propose(p: &Project, data: &Value, token: Option<&str>) -> R<Value> {
    if p.policy.roles.tokens {
        crate::run::check_token(p, SUBJECT, ROLE, token)
            .map_err(|_| from_key("cli.refusal.rules.token", &[("role", ROLE)]))?;
    }
    let Some((round, round_findings)) = round_state(p)?.open else {
        return Err(from_key("cli.refusal.rules.no_round", &[]));
    };
    let items: Vec<Value> = match data {
        Value::Array(a) => a.clone(),
        v => v
            .get("proposals")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default(),
    };
    if items.is_empty() {
        return Err(from_key("cli.refusal.rules.none_given", &[]));
    }
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    let l = ledger(p)?;
    let space = p.space().to_string();
    let intent = p.intent().to_string();
    let rules = of_space(&l, &space);
    let in_round = rules
        .iter()
        .filter(|r| r.intent == intent && r.round == round)
        .count();
    if in_round + items.len() > MAX_PER_ROUND {
        return Err(from_key(
            "cli.refusal.rules.too_many",
            &[
                ("max", &MAX_PER_ROUND.to_string()),
                ("have", &in_round.to_string()),
                ("given", &items.len().to_string()),
            ],
        ));
    }
    let mut seen: BTreeSet<String> = rules.iter().map(|r| normal(&r.text)).collect();
    let mut next = rules
        .iter()
        .filter_map(|r| r.id.strip_prefix("P-").and_then(|n| n.parse::<u64>().ok()))
        .max()
        .unwrap_or(0);
    let mut out = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let n = i + 1;
        let text = item_text(n, it)?;
        let mut findings = strs(&it["findings"]);
        if let Some(f) = it["finding"].as_str() {
            findings.push(f.to_string());
        }
        findings.dedup();
        if findings.is_empty() {
            return Err(bad(n, "no_finding"));
        }
        if findings.iter().any(|f| !round_findings.contains(f)) {
            return Err(bad(n, "finding_not_in_brief"));
        }
        let (touches, layer) = item_rest(n, it, &text, &mut seen)?;
        next += 1;
        out.push((
            "rule.proposed".to_string(),
            json!({"space": space, "intent": intent, "round": round, "id": format!("P-{next}"),
                "rule": format!("P-{next}"), "text": text, "hash": util::sha256_hex(text.as_bytes()),
                "layer": layer, "findings": findings, "touches": touches}),
        ));
    }
    // The artifact table's row of a proposal handed in with a token (C-31), after the checks above and
    // before the first write.
    crate::artifacts::require(
        p,
        crate::artifacts::RULE_PROPOSAL,
        &json!({"proposals": items}),
    )?;
    let ids: Vec<Value> = out.iter().map(|(_, d)| d["id"].clone()).collect();
    events::append_many_at(p, Place::Workspace, out)?;
    Ok(json!({"proposed": ids, "round": round, "space": space}))
}

// ---- deciding ----

/// What one command decides: the proposals to accept, each with the layer named for it, the proposals
/// to decline and the rules to retire.
#[derive(Clone, Debug, Default)]
pub struct Decision {
    pub accept: Vec<(String, Option<String>)>,
    pub decline: Vec<String>,
    pub retire: Vec<String>,
}

fn named_ids(d: &Decision) -> Vec<String> {
    let mut v: Vec<String> = d.accept.iter().map(|(i, _)| i.clone()).collect();
    v.extend(d.decline.iter().cloned());
    v.extend(d.retire.iter().cloned());
    v
}

/// The roles whose briefs carry a layer, as the layers of a brief give them.
pub fn roles_of(layer: &str) -> Vec<String> {
    t(&format!("cli.rules.roles.{layer}"), &[])
        .split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

fn refuse_state(id: &str, space: &str, why: &str) -> crate::refusal::Fail {
    from_key(
        "cli.refusal.rules.not_decidable",
        &[
            ("id", id),
            ("space", space),
            ("why", &t(&format!("cli.rules.state.{why}"), &[])),
        ],
    )
}

/// Decide proposals and retire rules of a space on the human's quoted words. Every id is checked first;
/// nothing is written when one is refused.
pub fn decide(
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    d: &Decision,
    quote: &str,
) -> R<Value> {
    let ids = named_ids(d);
    if ids.is_empty() {
        return Err(from_key("cli.refusal.rules.no_ids", &[]));
    }
    if quote.trim().is_empty() {
        return Err(from_key("decisions.quote_missing", &[]));
    }
    let uniq: BTreeSet<&String> = ids.iter().collect();
    if uniq.len() != ids.len() {
        return Err(from_key("cli.refusal.rules.twice", &[]));
    }
    let retiring = !d.retire.is_empty();
    if retiring && (!d.accept.is_empty() || !d.decline.is_empty()) {
        return Err(from_key("cli.refusal.rules.retire_alone", &[]));
    }
    for (_, layer) in &d.accept {
        match layer.as_deref() {
            Some("organisation") => return Err(from_key("cli.refusal.rules.organisation", &[])),
            Some(l) if !spacefiles::LAYERS.contains(&l) => {
                return Err(from_key("spacefiles.rules.bad_layer", &[("layer", l)]))
            }
            _ => {}
        }
    }
    let l = ledger(p)?;
    let rules = of_space(&l, space);
    let find = |id: &str| rules.iter().find(|r| r.id == id).cloned();
    let want = if retiring { St::Accepted } else { St::Waiting };
    let mut picked: Vec<Rule> = Vec::new();
    for id in &ids {
        let Some(r) = find(id) else {
            return Err(refuse_state(id, space, "unknown"));
        };
        if r.state != want {
            let why = match r.state {
                St::Waiting => "waiting",
                St::Accepted => "accepted",
                St::Declined => "declined",
                St::Retired => "retired",
            };
            return Err(refuse_state(id, space, why));
        }
        picked.push(r);
    }
    // What the judge needs: the other rules of the space, and what waits in the workspace.
    let others: Vec<Named> = rules
        .iter()
        .filter(|r| !ids.contains(&r.id))
        .map(|r| Named::id(&r.id))
        .collect();
    let (wait_list, decides_all, wait_spaces) = if retiring {
        let force = in_force(&l, space, None);
        let all = force.iter().all(|r| ids.contains(&r.id));
        (
            force.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
            all,
            1,
        )
    } else {
        let mut list = Vec::new();
        let mut all = true;
        let mut spaces = 0;
        for (sp, rs) in &l {
            let w: Vec<&Rule> = rs.iter().filter(|r| r.state == St::Waiting).collect();
            if w.is_empty() {
                continue;
            }
            spaces += 1;
            for r in w {
                if sp == space {
                    list.push(r.id.clone());
                    all &= ids.contains(&r.id);
                } else {
                    list.push(format!(
                        "{} ({} {})",
                        r.id,
                        t("cli.rules.word.space", &[]),
                        sp
                    ));
                    all = false;
                }
            }
        }
        (list, all, spaces)
    };
    let facts = RulesFacts {
        read_as: ids.iter().map(|i| Named::id(i)).collect(),
        others,
        waiting: wait_list,
        decides_all,
        waiting_spaces: wait_spaces,
        listed_count: picked.iter().map(|r| r.pos).max().unwrap_or(0),
    };
    let said = intents::decide_rules(p, ctx, quote, space, &facts)?;
    // The layer a rule is written into, when the words name a layer other than the project's.
    let mut layers: BTreeMap<String, String> = BTreeMap::new();
    for (id, layer) in &d.accept {
        let layer = layer.clone().unwrap_or_else(|| "project".to_string());
        if layer != "project" && !crate::decisions::holds_name(&said.text, &layer) {
            return Err(from_key(
                "cli.refusal.rules.layer_not_named",
                &[("layer", &layer), ("id", id)],
            ));
        }
        layers.insert(id.clone(), layer);
    }
    let lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    // Again under the lock: nothing was decided since the first look.
    let l2 = ledger(p)?;
    for r in &picked {
        let now = of_space(&l2, space).into_iter().find(|x| x.id == r.id);
        if now.map(|x| x.state) != Some(want) {
            return Err(refuse_state(&r.id, space, "changed"));
        }
    }
    // The limit of the space's files, over every block this command writes, before the first byte.
    if !d.accept.is_empty() {
        let mut texts: BTreeMap<String, String> = BTreeMap::new();
        let mut acc = spacefiles::accepted(p, space)?;
        for (id, _) in &d.accept {
            let r = find(id).unwrap_or_else(|| picked[0].clone());
            let layer = layers[id].clone();
            let rel = spacefiles::layer_path(&layer).unwrap_or_default();
            let cur = texts
                .get(&layer)
                .cloned()
                .unwrap_or_else(|| spacefiles::layer_text(p, space, &layer));
            let next = spacefiles::rules::put_block(&cur, id, &r.text)?;
            let ch = [Change::put(&rel, next.clone().into_bytes())];
            if spacefiles::check_limit_in(&acc, &ch).is_err() {
                let (files, bytes) = spacefiles::totals_after(&acc, &ch);
                return Err(from_key(
                    "cli.refusal.rules.too_large",
                    &[
                        ("id", id),
                        ("files", &files.to_string()),
                        ("bytes", &bytes.to_string()),
                        ("max_files", &spacefiles::MAX_FILES.to_string()),
                        ("max_bytes", &spacefiles::MAX_BYTES.to_string()),
                    ],
                ));
            }
            acc.insert(
                rel,
                spacefiles::Accepted {
                    hash: util::sha256_hex(next.as_bytes()),
                    size: next.len() as u64,
                },
            );
            texts.insert(layer, next);
        }
    }
    let base = |r: &Rule| {
        let mut v = intents::said_fields(&said);
        v["space"] = json!(space);
        v["rule"] = json!(r.id);
        v["id"] = json!(r.id);
        v["read_as"] = json!(ids);
        v["findings"] = json!(r.findings);
        v["hash"] = json!(r.hash);
        v
    };
    let mut rows = Vec::new();
    for r in &picked {
        if retiring {
            let mut f = base(r);
            f["layer"] = json!(r.layer);
            spacefiles::rules::remove_rule_block(
                p,
                &lock,
                space,
                &r.layer,
                &r.id,
                "rule.retired",
                f,
            )?;
            rows.push(json!({"id": r.id, "result": "retired", "layer": r.layer}));
        } else if let Some(layer) = layers.get(&r.id) {
            let mut f = base(r);
            f["layer"] = json!(layer);
            f["proposal"] = json!(r.id);
            f["date"] = json!(today(&util::now()));
            spacefiles::rules::write_rule_block(
                p,
                &lock,
                space,
                layer,
                &r.id,
                &r.text,
                "rule.accepted",
                f,
            )?;
            rows.push(
                json!({"id": r.id, "result": "accepted", "rule": r.id, "layer": layer,
                "roles": roles_of(layer), "hash": r.hash}),
            );
        } else {
            events::append_to(p, &Scope::Workspace, Event::new("rule.declined", base(r)))?;
            rows.push(json!({"id": r.id, "result": "declined"}));
        }
    }
    said.release();
    Ok(json!({"space": space, "decided": rows, "read_as": ids,
        "quote": said.quote, "message": said.text}))
}

// ---- showing ----

/// The data of `bf rules proposals`, of the rules page and of the proposals section of the workspace
/// page: the proposals that wait in a space, each with its whole text as stored.
pub fn proposals_json(p: &Project, space: &str) -> R<Value> {
    let l = ledger(p)?;
    let rows: Vec<Value> = waiting(&l, space)
        .iter()
        .map(|r| {
            let mut row = json!({"id": r.id, "text": r.text, "hash": r.hash, "findings": r.findings,
                "touches": r.touches, "layer": r.suggested, "intent": r.intent, "round": r.round});
            if r.source == correction::SOURCE {
                row["source"] = json!(r.source);
                row["quote"] = json!(r.quote);
            }
            row
        })
        .collect();
    Ok(json!({"space": space, "proposals": rows}))
}

/// The data of `bf rules list` and of the rules page: the nine layers of a space.
pub fn list_json(p: &Project, space: &str) -> R<Value> {
    let l = ledger(p)?;
    let ws = events::replay_workspace(p)?;
    let mut layers = layers_view(p, space, &l);
    for v in layers.iter_mut() {
        let layer = v["layer"].as_str().unwrap_or("").to_string();
        let rel = spacefiles::layer_path(&layer).unwrap_or_default();
        if let Some(c) = ws.waiting.get(space).filter(|c| c.paths.contains(&rel)) {
            v["change_waits"] = json!({"since": c.at});
        }
    }
    let audit: Vec<Value> = of_space(&l, space)
        .iter()
        .filter(|r| r.state != St::Waiting)
        .map(|r| {
            let d = |x: &Option<Decided>| {
                x.as_ref().map(|d| json!({"at": d.at, "quote": d.quote, "message": d.message, "read_as": d.read_as}))
            };
            json!({"id": r.id, "state": match r.state { St::Accepted => "accepted", St::Declined => "declined", _ => "retired" },
                "text": r.text, "layer": r.layer, "findings": r.findings,
                "accepted": d(&r.accepted), "declined": d(&r.declined), "retired": d(&r.retired)})
        })
        .collect();
    Ok(json!({"space": space, "layers": layers, "audit": audit}))
}
