//! The checkpoint review part (C-18). A checkpoint cannot close until a cold review of the whole
//! checkpoint has run on the content being closed, by one reviewer on the strong tier. The engine writes
//! the reviewer's brief from the checkpoint's whole diff and the brief of every unit on it, gives the
//! reviewer a copy of its own to build, run and probe in (a detached worktree that is thrown away and whose
//! branches it cannot move), takes its findings and hands them to the checkpoint fix.
//!
//! What the reviewer runs goes into the evidence: a run of one of the checkpoint's own checks is a normal
//! receipt, any other command is a probe run that settles nothing, a repeat of the same run needs its
//! attempt number and a reason (`evidence`), and a pass after a failure counts only with the reviewer's
//! recorded judgement. The review is the named check `checkpoint-review`; the human can switch it off with
//! a reason, like any named check. The review rounds are kept in the run log.

use crate::checks::CHECKPOINT_REVIEW as CHECK;
use crate::events::{self, State};
use crate::evidence::{self, Receipt};
use crate::gitx;
use crate::plan::{self, Plan};
use crate::refusal::{refuse, refuse_owned, R};
use crate::run;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// One round of the review of a checkpoint, as the log has it.
#[derive(Clone, Debug, Default)]
pub struct Round {
    pub checkpoint: String,
    pub round: u32,
    /// The content the round judges.
    pub content: String,
    /// The commit of each repository's checkpoint branch when the round opened.
    pub heads: Vec<(String, String)>,
    pub covered: String,
    /// `clean`, `findings` or `void` (the content changed before the reviewer reported); none while open.
    pub result: Option<String>,
    pub findings: Vec<Value>,
    /// The areas the reviewer probed, each with how: read, built and run, or probed with a test of its own.
    pub areas: Vec<Value>,
    /// The probe tests the reviewer wrote: name, what it was meant to show, what it showed, where it is kept.
    pub probes: Vec<Value>,
    /// `recovery` or `asked` for a round that is no ordinary review (D-26); empty for an ordinary one.
    pub kind: String,
    /// What changed the content since the latest review (or that the human asked), stored with the round.
    pub reason: String,
    /// The round reported with no critical, high or medium finding although it was no ordinary review: the
    /// findings of the rounds before it no longer hold the close.
    pub supersedes: bool,
    /// The id of the agent check whose audit this round is; empty for the checkpoint review itself.
    pub source: String,
    /// The entries of the reviewer's report that ask for a security audit (D-117): kept on the round, they are
    /// no finding and open no fix.
    pub asks: Vec<Value>,
    /// The seq of the event that opened the round (0 for a filing of the human).
    pub open_seq: u64,
}

/// The kind of a round opened because the human asked for the check to run again (`--person-asked`): it does
/// not count against the limit of reviews and never parks the checkpoint for the limit.
pub const PERSON_ASKED: &str = "person_asked";

/// Whether a round was opened before the human's latest request that its check run again at the content it
/// judged: such a round no longer settles the check.
pub fn before_rerun(st: &State, k: &str, r: &Round) -> bool {
    !is_human(&r.source)
        && events::rerun_of_source(st, k, &r.source, &r.content).is_some_and(|q| q.seq > r.open_seq)
}

/// The human's request that a round source of `k` (empty for the review) run again at `content` when no round
/// opened after it has reported yet.
pub fn rerun_pending<'a>(
    st: &'a State,
    k: &str,
    rs: &[Round],
    source: &str,
    content: &str,
) -> Option<&'a events::Rerun> {
    let q = events::rerun_of_source(st, k, source, content)?;
    (!rs.iter()
        .any(|r| r.source == source && r.content == content && reported(r) && r.open_seq > q.seq))
    .then_some(q)
}

/// The value of `asks` that names the security audit.
pub const ASK_VALUE: &str = "security";
/// The source of the audit rounds that answer an ask of the checkpoint reviewer.
pub const ASK_SOURCE: &str = "security-ask";

/// Whether an entry of a report asks for a security audit.
pub fn is_ask(f: &Value) -> bool {
    s(f, "asks") == ASK_VALUE
}

/// Every review round of `k`, in log order.
pub fn rounds(p: &Project, k: &str) -> R<Vec<Round>> {
    let log = events::load_log(p)?;
    // A filing of the human is a round only when the replay counted it.
    let (counted, ignored_aborts): (
        std::collections::HashSet<u64>,
        std::collections::HashSet<u64>,
    ) = if log.events.iter().any(is_human_mark) {
        let st = events::replay(p)?;
        (st.ck_human_seqs, st.ck_abort_ignored)
    } else {
        Default::default()
    };
    Ok(rounds_in(&log, k, &counted, &ignored_aborts))
}

/// The rounds of `k` in a log already loaded, with the filings and aborts the replay in hand counted.
pub(crate) fn rounds_from(log: &events::Log, st: &State, k: &str) -> Vec<Round> {
    rounds_in(log, k, &st.ck_human_seqs, &st.ck_abort_ignored)
}

/// Whether an event is one the replay must say whether it counted.
fn is_human_mark(e: &Value) -> bool {
    matches!(
        e["kind"].as_str(),
        Some("checkpoint.finding.human" | "checkpoint.finding.edit")
    ) || (e["kind"].as_str() == Some("checkpoint.review.done")
        && e["aborted_by_human"].as_bool().unwrap_or(false))
}

/// The rounds of `k` in a log already loaded, given the filings and aborts the replay counted or ignored.
fn rounds_in(
    log: &events::Log,
    k: &str,
    counted: &std::collections::HashSet<u64>,
    ignored_aborts: &std::collections::HashSet<u64>,
) -> Vec<Round> {
    let mut out: Vec<Round> = Vec::new();
    for ev in &log.events {
        if ev["checkpoint"].as_str() != Some(k) {
            continue;
        }
        match ev["kind"].as_str() {
            Some("checkpoint.review.open") => out.push(Round {
                checkpoint: k.to_string(),
                round: ev["round"].as_u64().unwrap_or(0) as u32,
                content: s(ev, "content").to_string(),
                heads: ev["heads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|h| (s(h, "repo").to_string(), s(h, "head").to_string()))
                    .collect(),
                covered: s(ev, "covered").to_string(),
                kind: s(ev, "review_kind").to_string(),
                reason: s(ev, "reason").to_string(),
                source: s(ev, "source").to_string(),
                open_seq: ev["seq"].as_u64().unwrap_or(0),
                ..Default::default()
            }),
            Some("checkpoint.finding.human") => {
                // Only an event the replay counted is a round: one it ignored is no round (D-170).
                if !counted.contains(&ev["seq"].as_u64().unwrap_or(0)) {
                    continue;
                }
                out.push(Round {
                    checkpoint: k.to_string(),
                    round: ev["round"].as_u64().unwrap_or(0) as u32,
                    content: s(ev, "content").to_string(),
                    result: Some("findings".to_string()),
                    findings: ev["findings"].as_array().cloned().unwrap_or_default(),
                    source: crate::ckhuman::SOURCE.to_string(),
                    ..Default::default()
                })
            }
            Some("checkpoint.finding.edit") => {
                if !counted.contains(&ev["seq"].as_u64().unwrap_or(0)) {
                    continue;
                }
                let n = ev["round"].as_u64().unwrap_or(0) as u32;
                let i = (ev["index"].as_u64().unwrap_or(1) as usize).wrapping_sub(1);
                if let Some(f) = out
                    .iter_mut()
                    .rev()
                    .find(|r| r.round == n && is_human(&r.source))
                    .and_then(|r| r.findings.get_mut(i))
                {
                    crate::ckhuman::apply_edit(f, ev);
                }
            }
            Some("checkpoint.review.done") => {
                // An abort the replay ignored ends no round (K-11 finding f1.1).
                if ignored_aborts.contains(&ev["seq"].as_u64().unwrap_or(0)) {
                    continue;
                }
                let n = ev["round"].as_u64().unwrap_or(0) as u32;
                if let Some(r) = out.iter_mut().rev().find(|r| r.round == n) {
                    r.result = Some(s(ev, "result").to_string());
                    r.findings = ev["findings"].as_array().cloned().unwrap_or_default();
                    r.areas = ev["areas"].as_array().cloned().unwrap_or_default();
                    r.probes = ev["probes"].as_array().cloned().unwrap_or_default();
                    r.supersedes = ev["supersedes"].as_bool().unwrap_or(false);
                    r.asks = ev["asks"].as_array().cloned().unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether the closing run requires the checkpoint review (the human can switch it off).
pub fn required(st: &State) -> bool {
    crate::enforce::required_closing(st)
        .iter()
        .any(|c| c.name == CHECK)
}

/// Whether a finding stops the checkpoint from closing while it is open.
pub(crate) fn blocking(f: &Value) -> bool {
    matches!(s(f, "severity"), "critical" | "high" | "medium")
}

/// What became of a finding: `fixed` (with the unit or units that fixed it), `answered` by a fix and waiting
/// for the source that filed it (R-78), `accepted` by the human, or `declined` with a reason. None while it is
/// open.
pub fn fate(st: &State, k: &str, round: u32, index: usize, f: &Value) -> Option<(String, String)> {
    if let Some(x) = st
        .ck_settled
        .iter()
        .rev()
        .find(|x| x.checkpoint == k && x.round == round && x.index as usize == index + 1)
    {
        return Some((x.fate.clone(), x.reason.clone()));
    }
    crate::ckconfirm::fix_fate(st, k, round, index, f)
}

/// The fate of a finding as a sentence: `open` while it has none.
pub fn fate_text(st: &State, k: &str, round: u32, index: usize, f: &Value) -> String {
    fate_text_with(st, k, round, index, f, strings::t)
}

/// The same sentence for a brief file: the human's words keep their line breaks.
fn fate_text_raw(st: &State, k: &str, round: u32, index: usize, f: &Value) -> String {
    fate_text_with(st, k, round, index, f, strings::t_raw)
}

fn fate_text_with(
    st: &State,
    k: &str,
    round: u32,
    index: usize,
    f: &Value,
    t: fn(&str, &[(&str, &str)]) -> String,
) -> String {
    match fate(st, k, round, index, f) {
        None => "open".to_string(),
        Some((x, why)) if x == "fixed" => t(
            "sweep_core.ckreview.fate_text.1",
            &[("why", &why.to_string())],
        ),
        Some((x, why)) if x == "answered" => t(
            "ck_confirm.fate.answered",
            &[
                ("by", &why),
                (
                    "source",
                    &crate::ckconfirm::source_text(&crate::ckconfirm::source_of(st, k, round)),
                ),
            ],
        ),
        Some((x, why)) if x == "accepted" => {
            let by_judge = st
                .ck_settled
                .iter()
                .rev()
                .find(|x| x.checkpoint == k && x.round == round && x.index as usize == index + 1)
                .is_some_and(|x| x.by == crate::judge::findings::BY);
            if by_judge {
                t("judge_findings.fate.accepted", &[("why", &why)])
            } else if why.is_empty() {
                t("sweep_core.ckreview.fate_text.2", &[])
            } else {
                t(
                    "sweep_core.ckreview.fate_text.3",
                    &[("why", &why.to_string())],
                )
            }
        }
        Some((x, why)) if x == "resolved" => t("ck_human.fate.resolved", &[("why", &why)]),
        Some((_, why)) => t(
            "sweep_core.ckreview.fate_text.4",
            &[("why", &why.to_string())],
        ),
    }
}

/// The findings of a round that are open: (number inside the round from 1, the finding).
pub(crate) fn open_findings<'a>(st: &State, k: &str, r: &'a Round) -> Vec<(usize, &'a Value)> {
    r.findings
        .iter()
        .enumerate()
        .filter(|(i, f)| fate(st, k, r.round, *i, f).is_none())
        .map(|(i, f)| (i + 1, f))
        .collect()
}

/// The findings of a round that are open or answered: the ones that hold the close.
pub(crate) fn held_findings<'a>(st: &State, k: &str, r: &'a Round) -> Vec<(usize, &'a Value)> {
    r.findings
        .iter()
        .enumerate()
        .filter(|(i, f)| crate::ckconfirm::holds(st, k, r.round, *i, f))
        .map(|(i, f)| (i + 1, f))
        .collect()
}

/// Whether a round finished with a report (not void, not still open).
pub(crate) fn reported(r: &Round) -> bool {
    matches!(r.result.as_deref(), Some("clean") | Some("findings"))
}

/// The reviews the checkpoint has had since the human last released it.
pub(crate) fn reviews(st: &State, k: &str, rs: &[Round]) -> u32 {
    let floor = st.ck_review_floor.get(k).copied().unwrap_or(0);
    rs.iter()
        .filter(|r| r.source.is_empty() && reported(r) && r.round > floor && r.kind.is_empty())
        .count() as u32
}

/// The high and medium findings still open in any review of the checkpoint: (round, number inside the
/// round, the finding, the content the round judged). A release moves the floor only for counting reviews;
/// the findings it sent to a fix keep holding the close until that fix passes its review or the human
/// settles them.
pub(crate) fn open_blocking(st: &State, k: &str, rs: &[Round]) -> Vec<(u32, usize, Value, String)> {
    blocking_held(st, k, rs, true)
}

/// The same, without the answered findings: the ones that are open for the human or a fix (R-78).
pub(crate) fn open_blocking_only(
    st: &State,
    k: &str,
    rs: &[Round],
) -> Vec<(u32, usize, Value, String)> {
    blocking_held(st, k, rs, false)
}

fn blocking_held(
    st: &State,
    k: &str,
    rs: &[Round],
    with_answered: bool,
) -> Vec<(u32, usize, Value, String)> {
    rs.iter()
        .filter(|r| reported(r))
        .filter(|r| {
            !rs.iter()
                .any(|l| l.round > r.round && reported(l) && l.supersedes)
        })
        .flat_map(|r| {
            (if with_answered {
                held_findings(st, k, r)
            } else {
                open_findings(st, k, r)
            })
            .into_iter()
            .filter(|(_, f)| blocking(f))
            .map(|(i, f)| (r.round, i, f.clone(), r.content.clone()))
            .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether the review's own rounds (source empty) at exactly this content let the checkpoint go on: it filed
/// no high and no medium finding, or each such finding has since been fixed, accepted or declined, and no
/// high or medium finding of the review since the human last released the checkpoint is open. Findings of
/// audit rounds do not count, so one audit's finding neither stops another audit nor makes the review due
/// again; the close is held by `open_blocking_named` over every source.
pub fn passed_at(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    Ok(passed_apart_from_ask(p, st, k, content)? && open_ask(p, st, k, content)?.is_none())
}

/// The rule of `passed_at` without the hold of an open ask.
fn passed_apart_from_ask(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    let own: Vec<Round> = rounds(p, k)?
        .into_iter()
        .filter(|r| r.source.is_empty())
        .collect();
    // A round opened before the human asked for the review to run again at this content settles nothing.
    Ok(own
        .iter()
        .filter(|r| reported(r) && r.content == content && !before_rerun(st, k, r))
        .any(|r| !held_findings(st, k, r).iter().any(|(_, f)| blocking(f)))
        && open_blocking(st, k, &own).is_empty())
}

/// The latest reported review round when it is at `content`, carries an ask and no audit round of the source
/// `security-ask` has reported on that content (D-117). A review that is switched off asks nothing.
pub fn open_ask(p: &Project, st: &State, k: &str, content: &str) -> R<Option<Round>> {
    if !required(st) {
        return Ok(None);
    }
    let rs = rounds(p, k)?;
    let Some(r) = rs.iter().rev().find(|r| r.source.is_empty() && reported(r)) else {
        return Ok(None);
    };
    if r.content != content || r.asks.is_empty() {
        return Ok(None);
    }
    if rs
        .iter()
        .any(|x| x.source == ASK_SOURCE && x.content == content && reported(x))
    {
        return Ok(None);
    }
    Ok(Some(r.clone()))
}

/// Whether the review's pass at `content` is held by its open ask and by nothing else: the latest review round
/// passed in every other way (no blocking entry of its own, no answered finding waiting, not parked).
pub fn held_only_by_ask(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    Ok(open_ask(p, st, k, content)?.is_some()
        && passed_apart_from_ask(p, st, k, content)?
        && !parked(p, st, k)?)
}

/// The text of the asks of the latest review round that carries any, one per line.
pub fn ask_text(p: &Project, k: &str) -> String {
    let Ok(rs) = rounds(p, k) else {
        return String::new();
    };
    rs.iter()
        .rev()
        .find(|r| r.source.is_empty() && reported(r) && !r.asks.is_empty())
        .map(|r| {
            r.asks
                .iter()
                .map(|a| {
                    crate::strings::t(
                        "ck_expert_request.ask_line",
                        &[("title", s(a, "title")), ("text", s(a, "text"))],
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// The same rule under the name the audit module reads.
pub fn review_passed_at(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    passed_at(p, st, k, content)
}

/// The high and medium findings still open in any review of the checkpoint, as `r<round>.<number>`, the
/// severity and the title.
pub fn open_blocking_named(
    p: &Project,
    st: &State,
    k: &str,
) -> R<Vec<(String, String, String, String)>> {
    let rs = rounds(p, k)?;
    Ok(open_blocking(st, k, &rs)
        .into_iter()
        .map(|(r, i, f, _)| {
            let source = rs
                .iter()
                .find(|x| x.round == r)
                .map(|x| x.source.clone())
                .unwrap_or_default();
            (
                format!("r{r}.{i}"),
                s(&f, "severity").to_string(),
                s(&f, "title").to_string(),
                source,
            )
        })
        .collect())
}

/// The open blocking findings that hold the close of the checkpoint: those of the human and the audits
/// always, those of the review's own rounds only while the review is required. The one rule the close and
/// `bf next` both read.
pub fn close_held_by(p: &Project, st: &State, k: &str) -> R<Vec<(String, String, String, String)>> {
    let all = open_blocking_named(p, st, k)?;
    if required(st) {
        return Ok(all);
    }
    Ok(all.into_iter().filter(|f| !f.3.is_empty()).collect())
}

/// Whether the checkpoint still needs its review before it can close.
pub fn needed(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    // A parked checkpoint (also by an audit's finding at the limit) asks the human, as R-77 orders.
    Ok(required(st) && (!passed_at(p, st, k, content)? || parked(p, st, k)?))
}

/// Whether the checkpoint is parked: it has had the number of reviews the policy allows, and a high or
/// medium finding of a review since the human last released it is still open. Only the human releases it.
pub fn parked(p: &Project, st: &State, k: &str) -> R<bool> {
    let rs = rounds(p, k)?;
    Ok(parked_with(p, st, k, &rs))
}

/// The same for the rounds of `k` already in hand.
fn parked_with(p: &Project, st: &State, k: &str, rs: &[Round]) -> bool {
    // A round the human asked for in their own words never parks the checkpoint for the limit.
    let own: Vec<Round> = rs
        .iter()
        .filter(|r| !is_human(&r.source) && r.kind != PERSON_ASKED)
        .cloned()
        .collect();
    reviews(st, k, rs) >= p.policy.limits.checkpoint_reviews
        && !open_blocking_only(st, k, &own).is_empty()
}

/// What changed the checkpoint's content since the latest review, read from the engine's own events: units
/// landed again, a checkpoint fix, a sync, an amendment (D-26).
fn change_reason(p: &Project, pl: &Plan, k: &str, since: u64) -> String {
    let Ok(log) = events::load_log(p) else {
        return crate::strings::t("ck_recovery.reason.other", &[]);
    };
    let units: Vec<String> = pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == k)
        .map(|u| s(u, "id").to_string())
        .collect();
    reason_from(&log.events, &units, k, since)
}

/// The reason from the events after `since`: only events of this checkpoint's units, fixes and syncs, and an
/// amendment only when it reopens this checkpoint or one of its units. A fix is named by its log event.
fn reason_from(events: &[Value], units: &[String], k: &str, since: u64) -> String {
    use crate::strings::t;
    let listed = |v: &Value, x: &str| {
        v.as_array()
            .is_some_and(|a| a.iter().any(|y| y.as_str() == Some(x)))
    };
    let (mut landed, mut fixes): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let (mut synced, mut amended) = (false, false);
    for e in events
        .iter()
        .filter(|e| e["seq"].as_u64().unwrap_or(0) > since)
    {
        match s(e, "kind") {
            "unit.land" if units.iter().any(|u| u == s(e, "unit")) => {
                if !landed.iter().any(|u| u == s(e, "unit")) {
                    landed.push(s(e, "unit").to_string());
                }
            }
            "checkpoint.fix.done" if s(e, "checkpoint") == k => {
                fixes.push(e["seq"].as_u64().unwrap_or(0).to_string());
            }
            "checkpoint.sync" if s(e, "checkpoint") == k => synced = true,
            "amend.approve"
                if listed(&e["reopen_checkpoints"], k)
                    || units.iter().any(|u| listed(&e["reopen_units"], u)) =>
            {
                amended = true
            }
            _ => {}
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if amended {
        parts.push(t("ck_recovery.reason.amend", &[]));
    }
    if !landed.is_empty() {
        parts.push(t(
            "ck_recovery.reason.land",
            &[("units", &landed.join(", "))],
        ));
    }
    if !fixes.is_empty() {
        parts.push(t("ck_recovery.reason.fix", &[("seqs", &fixes.join(", "))]));
    }
    if synced {
        parts.push(t("ck_recovery.reason.sync", &[]));
    }
    if parts.is_empty() {
        return t("ck_recovery.reason.other", &[]);
    }
    parts.join(&t("ck_recovery.reason.join", &[]))
}

/// How a round beyond the limit is allowed on a parked checkpoint (D-26): `(kind, reason)`. A round already
/// open keeps its own kind. Otherwise the one recovery review is allowed when the content changed since the
/// latest review and none was taken since the human last released the checkpoint, and then a review the
/// human asked for and no round has used yet. None for an ordinary review, or when nothing is allowed.
fn extra_mode(
    p: &Project,
    st: &State,
    k: &str,
    rs: &[Round],
    content: &str,
) -> R<Option<(String, String)>> {
    if let Some(o) = open_round(rs, "") {
        return Ok(Some(o.clone())
            .filter(|o| !o.kind.is_empty())
            .map(|o| (o.kind, o.reason)));
    }
    // The human asked for the review to run again at this content: whatever the limit, a round is given.
    if let Some(q) = rerun_pending(st, k, rs, "", content) {
        return Ok(Some((
            PERSON_ASKED.into(),
            crate::strings::t("rerun.reason", &[("quote", &q.quote)]),
        )));
    }
    if !parked_with(p, st, k, rs) {
        return Ok(None);
    }
    let floor = st.ck_review_floor.get(k).copied().unwrap_or(0);
    let Some(latest) = rs.iter().rev().find(|r| r.source.is_empty() && reported(r)) else {
        return Ok(None);
    };
    let used = rs
        .iter()
        .filter(|r| r.kind == "recovery" && r.round > floor && r.result.as_deref() != Some("void"))
        .count();
    if latest.content != content && used == 0 {
        let pl = plan::load(p)?;
        let since = events::round_report_seq(st, k, latest.round);
        return Ok(Some(("recovery".into(), change_reason(p, &pl, k, since))));
    }
    let asked = rs
        .iter()
        .filter(|r| r.kind == "asked" && r.result.as_deref() != Some("void"))
        .count() as u32;
    if st.ck_asks.get(k).copied().unwrap_or(0) > asked {
        return Ok(Some((
            "asked".into(),
            crate::strings::t("ck_recovery.reason.asked", &[]),
        )));
    }
    Ok(None)
}

/// The refusal of a review of a parked checkpoint that nothing allows.
fn refuse_parked(k: &str, same_content: bool) -> crate::refusal::Fail {
    use crate::strings::t;
    let what = strings::t("sweep_core.ckreview.refuse_parked.1", &[("k", k)]);
    if same_content {
        refuse_owned(
            what,
            t("ck_recovery.refuse.same.why", &[("k", k)]),
            vec![t("ck_recovery.refuse.same.step", &[("k", k)])],
            t("ck_recovery.refuse.check", &[]),
        )
    } else {
        refuse_owned(
            what,
            t("ck_recovery.refuse.used.why", &[("k", k)]),
            vec![t("ck_recovery.refuse.used.step", &[("k", k)])],
            t("ck_recovery.refuse.check", &[]),
        )
    }
}

/// `bf checkpoint review <K> --ask --quote ...`: the human asks for one more review of a parked checkpoint
/// in their own words, from a message written after the engine asked. One message asks for one review.
pub fn ask(p: &Project, k: &str, quote: &str) -> R<Value> {
    use crate::strings::t;
    let what = strings::t("sweep_core.ckreview.ask.1", &[("k", k)]);
    let _lock = crate::lock::engine(p, &what)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let rs = rounds(p, k)?;
    let asked = rs
        .iter()
        .filter(|r| r.kind == "asked" && r.result.as_deref() != Some("void"))
        .count() as u32;
    let why = if !parked(p, &st, k)? {
        Some("ck_recovery.ask.not_parked")
    } else if open_round(&rs, "").is_some() {
        Some("ck_recovery.ask.open")
    } else if st.ck_asks.get(k).copied().unwrap_or(0) > asked {
        Some("ck_recovery.ask.pending")
    } else {
        None
    };
    if let Some(key) = why {
        return Err(refuse_owned(
            what,
            t(key, &[("k", k)]),
            vec![t("ck_recovery.ask.step", &[])],
            t("ck_recovery.refuse.check", &[]),
        ));
    }
    let Some(last) = rs
        .iter()
        .rev()
        .find(|r| r.source.is_empty() && reported(r))
        .cloned()
    else {
        return Err(refuse_owned(
            what,
            t("ck_recovery.ask.not_parked", &[("k", k)]),
            vec![t("ck_recovery.ask.step", &[])],
            t("ck_recovery.refuse.check", &[]),
        ));
    };
    let base = events::round_report_seq(&st, k, last.round);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    let bound = match events::decision_bound(&st, k, base, u64::MAX) {
        Ok(b) => b,
        Err(h) => {
            return Err(hold_refusal(
                &strings::t("sweep_core.ckreview.ask.2", &[]),
                k,
                &h,
            ))
        }
    };
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Finding,
        quote,
    )?;
    events::append(
        p,
        "checkpoint.review.ask",
        json!({"checkpoint": k, "after_round": last.round, "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "asked": true}))
}

/// The one line of `bf status` for the recovery of a checkpoint's review: the review offered, or the latest
/// review that was no ordinary one, with its reason.
fn recovery_line(p: &Project, st: &State, k: &str, rs: &[Round]) -> String {
    use crate::strings::t;
    if open_round(rs, "").is_none() && parked_with(p, st, k, rs) {
        let content = cp_content(p, k).unwrap_or_default();
        if let Ok(Some((kind, reason))) = extra_mode(p, st, k, rs, &content) {
            return t(
                "ck_recovery.line.offered",
                &[
                    ("k", k),
                    ("kind", &t(&format!("ck_recovery.kind.{kind}"), &[])),
                    ("reason", &reason),
                ],
            );
        }
    }
    match rs.iter().rev().find(|r| !r.kind.is_empty()) {
        Some(r) => t(
            "ck_recovery.line.round",
            &[
                ("k", k),
                ("round", &r.round.to_string()),
                ("kind", &t(&format!("ck_recovery.kind.{}", r.kind), &[])),
                ("reason", &r.reason),
            ],
        ),
        None => String::new(),
    }
}

/// The low findings of the latest review that nobody has settled yet, for the human.
pub fn open_low(p: &Project, st: &State, k: &str) -> R<Vec<Value>> {
    let rs = rounds(p, k)?;
    let mut out = Vec::new();
    for last in latest_per_source(&rs) {
        out.extend(open_findings(st, k, last)
        .into_iter()
        .filter(|(_, f)| !blocking(f))
        .map(|(i, f)| json!({"id": format!("r{}.{}", last.round, i), "title": s(f, "title"), "where": s(f, "where"), "action": s(f, "action")})));
    }
    Ok(out)
}

pub fn copy_path(p: &Project, k: &str) -> PathBuf {
    p.copy_dir(format!("{k}-review"))
}

/// The sentence that says the reviewer's copy of `k` is missing, when a review round is open and the
/// copy is gone; it names the command that makes the copy again. None when there is nothing to say.
pub fn missing_copy_note(p: &Project, k: &str) -> Option<String> {
    // The copy is there in nearly every case: look at the log only when it is not.
    if copy_path(p, k).exists() {
        return None;
    }
    let rs = rounds(p, k).ok()?;
    open_round(&rs, "")?;
    Some(crate::strings::t(
        "review_copy.missing.note",
        &[
            ("k", k),
            ("copy", &copy_path(p, k).to_string_lossy()),
            ("command", &format!("bf brief {k} --role reviewer")),
        ],
    ))
}

/// Whether a round's source is the human's own filing.
pub fn is_human(source: &str) -> bool {
    source == crate::ckhuman::SOURCE
}

/// Whether a round's source is an audit: neither the review nor the human.
pub fn is_audit(source: &str) -> bool {
    !source.is_empty() && !is_human(source)
}

/// The latest reported round of each source, the review's first, in round order.
pub(crate) fn latest_per_source(rs: &[Round]) -> Vec<&Round> {
    let mut out: Vec<&Round> = Vec::new();
    for r in rs.iter().filter(|r| reported(r)) {
        // Each filing of the human is a round of its own whose low findings may still be open.
        match out
            .iter()
            .position(|o| o.source == r.source && !is_human(&r.source))
        {
            Some(i) => out[i] = r,
            None => out.push(r),
        }
    }
    out.sort_by_key(|r| (!r.source.is_empty(), r.round));
    out
}

/// The open round of a source (empty for the review): its latest round, when that has no result.
pub(crate) fn open_round<'a>(rs: &'a [Round], source: &str) -> Option<&'a Round> {
    rs.iter()
        .rev()
        .find(|r| r.source == source)
        .filter(|r| r.result.is_none())
}

/// Why the open round of the checkpoint (its review, or an audit of it) is stale (FU-56): it judges content that is no longer
/// the checkpoint's, or a unit of the checkpoint is no longer landed, so the round can never be reported on.
/// None when no round is open, when the round is current, or while a sync or a fix of the checkpoint is open.
pub fn stale_reason(p: &Project, st: &State, pl: &Plan, k: &str) -> R<Option<(Round, String)>> {
    if st.sync_open.as_ref().is_some_and(|x| x.checkpoint == k)
        || st.ck_fix.as_ref().is_some_and(|x| x.checkpoint == k)
    {
        return Ok(None);
    }
    // The last round of any source, as `open_reason` reads it: an audit round left open goes stale too.
    let rs = rounds(p, k)?;
    let Some(o) = rs.last().filter(|r| r.result.is_none()).cloned() else {
        return Ok(None);
    };
    let Some(kr) = pl.checkpoint(k) else {
        return Ok(None);
    };
    if let Some(u) = str_list(kr, "after")
        .into_iter()
        .find(|u| st.unit_state(u) != "landed")
    {
        let why = strings::t("ckreview.stale.unit", &[("k", k), ("unit", &u)]);
        return Ok(Some((o, why)));
    }
    if cp_content(p, k).is_ok_and(|c| c != o.content) {
        let why = strings::t("ckreview.stale.content", &[("k", k)]);
        return Ok(Some((o, why)));
    }
    Ok(None)
}

/// Void the stale open round of the checkpoint, with the reason in the log, so it no longer holds landing
/// back. The caller holds the engine lock. True when a round was voided.
pub fn void_stale(p: &Project, st: &State, pl: &Plan, k: &str) -> R<bool> {
    let Some((o, why)) = stale_reason(p, st, pl, k)? else {
        return Ok(false);
    };
    events::append(
        p,
        "checkpoint.review.done",
        json!({"checkpoint": k, "round": o.round, "content": o.content, "result": "void", "findings": [],
               "voided_by_engine": true, "why": why}),
    )?;
    p.write_guard()?;
    Ok(true)
}

/// Whether a review round of the checkpoint's own review is open: opened and not yet reported (R-36).
pub fn round_is_open(p: &Project, k: &str) -> bool {
    rounds(p, k)
        .map(|rs| open_round(&rs, "").is_some())
        .unwrap_or(false)
}

/// Whether the verifier waits for the review: it is required and no round of it has reported at `content`
/// (R-36). After a report with findings the verifier is offered, so failed checks join the fix.
pub fn awaits_report(p: &Project, st: &State, k: &str, content: &str) -> R<bool> {
    if !required(st) || parked(p, st, k)? {
        return Ok(false);
    }
    Ok(!rounds(p, k)?
        .iter()
        .any(|r| r.source.is_empty() && reported(r) && r.content == content))
}

/// The directive for the reviewer of a checkpoint, or for the human when the rounds are used up.
pub fn directive(p: &Project, st: &State, k: &str) -> R<Value> {
    let rs = rounds(p, k)?;
    let mode = extra_mode(p, st, k, &rs, &cp_content(p, k)?)?;
    if mode.is_none() && parked(p, st, k)? {
        let n = reviews(st, k, &rs).to_string();
        return Ok(crate::waits::directive(
            crate::waits::Kind::ReviewParked,
            "",
            k,
            &format!("bf checkpoint review {k} --release --quote \"<the human's words>\""),
            json!({"action": "decide-checkpoint-review", "checkpoint": k, "reviews": n,
            "note": crate::strings::t("cli.waits.note.review_parked", &[("checkpoint", k), ("reviews", &n), ("check", CHECK)])}),
        ));
    }
    // A fix that ended without passing its review leaves its findings open. No new review is offered at
    // the content they were filed on while no fix is open: the human says what becomes of them.
    if mode.is_none() && st.ck_fix.is_none() && open_round(&rs, "").is_none() {
        let open: Vec<Value> = open_blocking_only(st, k, &rs)
            .into_iter()
            .map(|(r, i, f, _)| json!({"id": format!("r{r}.{i}"), "severity": s(&f, "severity"), "title": s(&f, "title"), "where": s(&f, "where"), "action": s(&f, "action")}))
            .collect();
        if !open.is_empty() {
            let fix = format!(
                "bf checkpoint finding {k} --fix-findings <ids> --quote \"<the human's words>\""
            );
            return Ok(crate::waits::directive(
                crate::waits::Kind::Findings,
                "open",
                k,
                &fix,
                json!({"action": "decide-checkpoint-fix", "checkpoint": k, "findings": open,
                "note": crate::strings::t("cli.waits.note.findings_open", &[("checkpoint", k)]),
                "commands": [fix]}),
            ));
        }
    }
    let round = open_round(&rs, "")
        .map(|r| r.round)
        .unwrap_or(rs.len() as u32 + 1);
    let mut d = json!({"role": "reviewer", "action": "review-checkpoint", "checkpoint": k,
        "tier": p.policy.tiers.reviewer, "round": round,
        "working_copy": copy_path(p, k).to_string_lossy(),
        "brief": p.briefs_dir().join(format!("{k}-reviewer.md")).to_string_lossy(),
        "limits": {"max_rounds": p.policy.limits.checkpoint_reviews, "round": reviews(st, k, &rs), "idle_minutes": p.policy.limits.idle_minutes,
                   "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }},
        "commands": [format!("bf brief {k} --role reviewer")]});
    if let Some(note) = missing_copy_note(p, k) {
        d["review_copy_missing"] = json!(true);
        d["review_copy_note"] = json!(note);
    }
    if let Some(q) = rerun_pending(st, k, &rs, "", &cp_content(p, k)?) {
        d["person_asked"] = json!({"quote": q.quote, "turn": q.turn, "seq": q.seq});
    }
    if let Some((kind, reason)) = mode.clone().filter(|m| m.0 == PERSON_ASKED) {
        d["review_kind"] = json!(kind);
        d["reason"] = json!(reason);
        d["note"] = json!(crate::strings::t("rerun.directive.note", &[("k", k)]));
    } else if let Some((kind, reason)) = mode {
        d["review_kind"] = json!(kind);
        d["reason"] = json!(reason);
        d["note"] = json!(crate::strings::t(
            "ck_recovery.directive.note",
            &[
                ("k", k),
                (
                    "kind",
                    &crate::strings::t(&format!("ck_recovery.kind.{kind}"), &[])
                ),
                ("reason", &reason)
            ]
        ));
    }
    Ok(d)
}

/// The directive that lists the low findings of the latest review for the human: accept them together, or
/// pick some to be fixed. None when there are none. They never hold the checkpoint back.
pub fn low_directive(p: &Project, st: &State, k: &str) -> R<Option<Value>> {
    let low = open_low(p, st, k)?;
    if low.is_empty() {
        return Ok(None);
    }
    let accept = format!("bf checkpoint finding {k} --accept low --quote \"<the human's words>\"");
    Ok(Some(crate::waits::directive(
        crate::waits::Kind::Findings,
        "low",
        k,
        &accept,
        json!({"action": "decide-low-findings", "checkpoint": k, "findings": low,
        "note": crate::strings::t("cli.waits.note.findings_low", &[("checkpoint", k)]),
        "commands": [accept]}),
    )))
}

pub(crate) fn heads(p: &Project, pl: &Plan, k: &str) -> R<Vec<(String, String)>> {
    let mut out = Vec::new();
    for r in run::checkpoint_repos(p, pl, k)? {
        let wt = run::checkpoint_wt(p, pl, k, r)?;
        out.push((
            r.name.clone(),
            gitx::must(&wt, &["rev-parse", "HEAD"]).unwrap_or_default(),
        ));
    }
    Ok(out)
}

pub(crate) fn heads_json(h: &[(String, String)]) -> Value {
    json!(h
        .iter()
        .map(|(r, c)| json!({"repo": r, "head": c}))
        .collect::<Vec<_>>())
}

/// Throw the reviewer's copy away.
pub fn remove_copy(p: &Project, pl: &Plan, k: &str) {
    let root = copy_path(p, k);
    // A folder deleted by hand leaves its worktree registered: prune it so the copy can be made again.
    if let Ok(repos) = run::checkpoint_repos(p, pl, k) {
        let several = repos.len() > 1;
        for r in repos {
            let dest = if several {
                root.join(&r.name)
            } else {
                root.clone()
            };
            let _ = gitx::run(
                &r.path,
                &["worktree", "remove", "--force", &dest.to_string_lossy()],
                &[],
            );
            let _ = gitx::run(&r.path, &["worktree", "prune"], &[]);
        }
    }
    let _ = fs::remove_dir_all(&root);
}

/// A fresh copy of the checkpoint's content: a detached worktree of each repository at the commit the
/// checkpoint branch stands on, so nothing done in it reaches the branch.
pub(crate) fn make_copy(p: &Project, pl: &Plan, k: &str) -> R<PathBuf> {
    remove_copy(p, pl, k);
    let root = p.place_copy(format!("{k}-review"))?;
    let repos = run::checkpoint_repos(p, pl, k)?;
    let several = repos.len() > 1;
    for r in repos {
        let wt = run::checkpoint_wt(p, pl, k, r)?;
        let head = gitx::must(&wt, &["rev-parse", "HEAD"])?;
        let dest = if several {
            root.join(&r.name)
        } else {
            root.clone()
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        gitx::must(
            &r.path,
            &[
                "worktree",
                "add",
                "--detach",
                &dest.to_string_lossy(),
                &head,
            ],
        )?;
    }
    Ok(root)
}

pub(crate) fn cp_content(p: &Project, k: &str) -> R<String> {
    p.content_hash(&p.copy_dir(k))
}

fn refuse_not_ready(k: &str, because: &str) -> crate::refusal::Fail {
    refuse(
        strings::t("sweep_core.ckreview.refuse_not_ready.1", &[("k", k)]),
        because.to_string(),
        &[&strings::t("sweep_core.ckreview.refuse_not_ready.2", &[])],
        strings::t("sweep_core.ckreview.refuse_not_ready.3", &[]),
    )
}

/// The fate of every finding of a round, for the status and the page.
pub(crate) fn outcomes_json(st: &State, k: &str, r: &Round) -> Value {
    json!(r
        .findings
        .iter()
        .enumerate()
        .map(
            |(i, f)| json!({"id": format!("r{}.{}", r.round, i + 1), "title": s(f, "title"),
            "severity": s(f, "severity"), "fate": fate_text(st, k, r.round, i, f),
            "source": r.source,
            "state": fate(st, k, r.round, i, f).map(|x| x.0).unwrap_or_else(|| "open".to_string())})
        )
        .collect::<Vec<_>>())
}

/// Lines that say, for each round, the areas it probed and how, and the probes it kept.
pub(crate) fn report_lines(r: &Round) -> String {
    let mut t = String::new();
    for a in &r.areas {
        t.push_str(&strings::t_raw(
            "sweep_core.ckreview.report_lines.2",
            &[("v1", s(a, "area")), ("v2", s(a, "how"))],
        ));
    }
    for x in &r.probes {
        t.push_str(&strings::t_raw(
            "sweep_core.ckreview.report_lines.1",
            &[
                ("v1", s(x, "name")),
                ("v2", s(x, "meant")),
                ("v3", s(x, "showed")),
                ("v4", s(x, "stored")),
            ],
        ));
    }
    t
}

/// The areas every review before round `n` probed, in order, without repeats: the angles already taken.
fn areas_taken(rs: &[Round], n: u32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in rs
        .iter()
        .filter(|r| r.source.is_empty() && r.round < n && reported(r))
    {
        for a in &r.areas {
            let x = s(a, "area").to_string();
            if !out.contains(&x) {
                out.push(x);
            }
        }
    }
    out
}

pub(crate) fn read_unit_brief(p: &Project, u: &str) -> String {
    let path = p.briefs_dir().join(format!("{u}-builder.md"));
    if let Ok(t) = fs::read_to_string(&path) {
        return run::brief::head::strip(&t);
    }
    match run::brief(p, u, "builder").and_then(|f| Ok(fs::read_to_string(f)?)) {
        Ok(t) => run::brief::head::strip(&t),
        Err(_) => String::from(&strings::t("sweep_core.ckreview.read_unit_brief.1", &[])),
    }
}

/// For each landed unit of the checkpoint, the files it changed outside its recommended list (D-115): one
/// call of `outside::changed` and `outside::section` per unit, from its latest landing.
pub(crate) fn outside_md(p: &Project, st: &State, pl: &Plan, k: &str) -> String {
    let Ok(log) = events::load_log(p) else {
        return String::new();
    };
    let Ok(repos) = run::checkpoint_repos(p, pl, k) else {
        return String::new();
    };
    let mut md = String::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let id = s(u, "id");
        for e in log
            .events
            .iter()
            .rev()
            .filter(|e| e["kind"] == "unit.land" && e["unit"] == id)
            .take(1)
        {
            let Some(r) = repos.iter().find(|r| r.name == s(e, "repo")) else {
                continue;
            };
            let Ok(wt) = run::checkpoint_wt(p, pl, k, r) else {
                continue;
            };
            let tip = s(e, "merge");
            let (Ok(first), Ok(second)) = (
                gitx::must(&wt, &["rev-parse", &format!("{tip}^1")]),
                gitx::must(&wt, &["rev-parse", &format!("{tip}^2")]),
            ) else {
                continue;
            };
            let Ok(base) = gitx::must(&wt, &["merge-base", first.trim(), second.trim()]) else {
                continue;
            };
            let items = crate::outside::changed(
                &wt,
                base.trim(),
                second.trim(),
                &crate::scope::unit_files(st, u),
            );
            let section = crate::outside::section(&items, "reviewer");
            if !section.is_empty() {
                md.push_str(&crate::strings::t(
                    "ck_recovery.outside.unit",
                    &[("unit", id)],
                ));
                md.push_str("\n\n");
                md.push_str(&section);
            }
        }
    }
    md
}

/// A builder's note as a quotation: every line behind `> `, cut at 2000 characters with a line that says so.
fn quote_note(note: &str) -> String {
    use crate::strings::t;
    let note = note.trim();
    if note.is_empty() {
        return format!("{}\n\n", t("ck_recovery.builders.no_note", &[]));
    }
    let total = note.chars().count();
    let shown: String = note.chars().take(2000).collect();
    let shown = shown.replace("\r\n", "\n").replace(
        ['\r', '\u{2028}', '\u{2029}', '\u{85}', '\u{b}', '\u{c}'],
        "\n",
    );
    let mut md = String::new();
    for l in shown.lines() {
        md.push_str(&format!("> {l}\n"));
    }
    md.push('\n');
    if total > 2000 {
        md.push_str(&t(
            "ck_recovery.builders.cut",
            &[("count", &(total - 2000).to_string())],
        ));
        md.push_str("\n\n");
    }
    md
}

/// What the builders reported (D-117): for each unit of the checkpoint the result and note of its builder's
/// latest report, and for each fix since the round before the note of its `checkpoint.fix.built` event. The
/// words are the builders' claim, quoted, never a fact.
fn builders_md(p: &Project, st: &State, pl: &Plan, k: &str, rs: &[Round], n: u32) -> String {
    use crate::strings::t;
    let Ok(log) = events::load_log(p) else {
        return String::new();
    };
    let since = rs
        .iter()
        .rev()
        .find(|r| r.source.is_empty() && r.round < n && reported(r))
        .map(|r| events::round_report_seq(st, k, r.round))
        .unwrap_or(0);
    let mut body = String::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let id = s(u, "id");
        if let Some(e) = log
            .events
            .iter()
            .rev()
            .find(|e| e["kind"] == "unit.report" && e["unit"] == id && e["role"] == "builder")
        {
            body.push_str(&t(
                "ck_recovery.builders.unit",
                &[("unit", id), ("result", s(e, "result"))],
            ));
            body.push_str("\n\n");
            body.push_str(&quote_note(s(e, "note")));
        }
    }
    for e in log.events.iter().filter(|e| {
        e["kind"] == "checkpoint.fix.built"
            && e["checkpoint"] == k
            && e["seq"].as_u64().unwrap_or(0) > since
    }) {
        body.push_str(&t(
            "ck_recovery.builders.fix",
            &[
                ("seq", &e["seq"].as_u64().unwrap_or(0).to_string()),
                ("result", "built"),
            ],
        ));
        body.push_str("\n\n");
        body.push_str(&quote_note(s(e, "note")));
    }
    if body.is_empty() {
        return String::new();
    }
    format!(
        "## {}\n\n{}\n\n{body}",
        t("ck_recovery.builders.title", &[]),
        t("ck_recovery.builders.claim", &[])
    )
}

/// `bf brief <K> --role reviewer` for the review of a whole checkpoint: opens the round, makes the
/// reviewer's copy and writes the brief.
pub fn brief(p: &Project, k: &str) -> R<PathBuf> {
    let _lock = crate::lock::engine(p, &strings::t("sweep_core.ckreview.brief.6", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k).cloned() else {
        return Err(refuse_not_ready(
            k,
            &strings::t("sweep_core.ckreview.brief.7", &[]),
        ));
    };
    let after = str_list(&kr, "after");
    if st.closed.contains_key(k) {
        return Err(refuse_not_ready(
            k,
            &strings::t("sweep_core.ckreview.brief.8", &[]),
        ));
    }
    if after.is_empty() || !after.iter().all(|u| st.unit_state(u) == "landed") {
        return Err(refuse_not_ready(
            k,
            &strings::t("sweep_core.ckreview.brief.9", &[]),
        ));
    }
    if !required(&st) {
        return Err(refuse_not_ready(
            k,
            &strings::t("sweep_core.ckreview.brief.10", &[]),
        ));
    }
    let wc = p.copy_dir(k);
    let content = p.content_hash(&wc)?;
    if passed_at(p, &st, k, &content)? {
        return Err(refuse_not_ready(
            k,
            &strings::t("sweep_core.ckreview.brief.11", &[]),
        ));
    }
    let mut rs = rounds(p, k)?;
    // A round still open on other content is void: the reviewer judged what is no longer there.
    if let Some(o) = open_round(&rs, "")
        .filter(|o| o.content != content)
        .cloned()
    {
        events::append(
            p,
            "checkpoint.review.done",
            json!({"checkpoint": k, "round": o.round, "content": o.content, "result": "void", "findings": []}),
        )?;
        rs = rounds(p, k)?;
    }
    let mode = extra_mode(p, &st, k, &rs, &content)?;
    if mode.is_none() && parked(p, &st, k)? {
        let same = rs
            .iter()
            .rev()
            .find(|r| r.source.is_empty() && reported(r))
            .is_some_and(|l| l.content == content);
        return Err(refuse_parked(k, same));
    }
    // While the human is asked what becomes of an open finding no review starts: a reviewer who files the
    // same finding again would open a fix without the human's words.
    if mode.is_none()
        && st.ck_fix.is_none()
        && open_round(&rs, "").is_none()
        && !open_blocking_only(&st, k, &rs).is_empty()
    {
        return Err(refuse(
            strings::t("sweep_core.ckreview.brief.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.brief.2", &[]),
            &[
                &strings::t("sweep_core.ckreview.brief.3", &[("k", k)]),
                &strings::t("sweep_core.ckreview.brief.4", &[]),
            ],
            strings::t("sweep_core.ckreview.brief.5", &[]),
        ));
    }
    let n = match open_round(&rs, "") {
        Some(o) => o.round,
        None => {
            let n = rs.last().map(|r| r.round).unwrap_or(0) + 1;
            let earlier = rs.iter().rev().find(|r| r.source.is_empty() && reported(r));
            let covered = match earlier {
                None => strings::t("sweep_core.ckreview.brief.12", &[]).to_string(),
                Some(e) => strings::t(
                    "sweep_core.ckreview.brief.13",
                    &[
                        ("round", &e.round.to_string()),
                        ("round_2", &e.round.to_string()),
                    ],
                ),
            };
            let mut open = json!({"checkpoint": k, "round": n, "content": content,
                       "heads": heads_json(&heads(p, &pl, k)?), "covered": covered});
            if let Some((kind, reason)) = &mode {
                open["review_kind"] = json!(kind);
                open["reason"] = json!(reason);
            }
            events::append(p, "checkpoint.review.open", open)?;
            n
        }
    };
    rs = rounds(p, k)?;
    let copy = make_copy(p, &pl, k)?;
    fs::create_dir_all(p.briefs_dir())?;

    // The whole diff of the checkpoint: against the checkpoint before it, or the main branch.
    let prev = run::previous_checkpoint(&pl, k).filter(|c| st.closed.contains_key(c));
    let mut stat = String::new();
    let mut diff = String::new();
    for r in run::checkpoint_repos(p, &pl, k)? {
        let wt = run::checkpoint_wt(p, &pl, k, r)?;
        let base = match &prev {
            Some(c) if gitx::branch_exists(&r.path, &p.checkpoint_branch(c)) => {
                p.checkpoint_branch(c)
            }
            _ => r.branch.clone(),
        };
        stat.push_str(&format!(
            "### {}\n\n{}\n\n",
            r.name,
            gitx::must(&wt, &["diff", "--stat", &base, "HEAD"]).unwrap_or_default()
        ));
        diff.push_str(&strings::t_raw(
            "sweep_core.ckreview.brief.32",
            &[
                ("name", &r.name.to_string()),
                (
                    "v2",
                    &gitx::must(&wt, &["diff", &base, "HEAD"])
                        .unwrap_or_default()
                        .to_string(),
                ),
            ],
        ));
    }
    let diff_path = p.briefs_dir().join(format!("{k}-review.diff"));
    util::atomic_write(&diff_path, diff.as_bytes())?;

    let mut md = strings::t(
        "sweep_core.ckreview.brief.14",
        &[("k", k), ("n", &n.to_string()), ("v3", s(&kr, "title"))],
    );
    let is_repeat = rs
        .iter()
        .any(|r| r.source.is_empty() && r.round < n && reported(r));
    md.push_str(&strings::t(
        if is_repeat {
            "sweep_core.ckreview.brief.15"
        } else {
            "sweep_core.ckreview.brief.15b"
        },
        &[
            ("n", &n.to_string()),
            (
                "v3",
                (rs.iter()
                    .find(|r| r.round == n)
                    .map(|r| r.covered.as_str())
                    .unwrap_or("")),
            ),
        ],
    ));
    md.push_str(&strings::t(
        "sweep_core.ckreview.brief.16",
        &[("display", &copy.display().to_string())],
    ));
    md.push_str(&strings::t_raw(
        "sweep_core.ckreview.brief.17",
        &[
            ("display", &diff_path.display().to_string()),
            ("stat", &stat.to_string()),
        ],
    ));
    md.push_str(&strings::t("sweep_core.ckreview.brief.18", &[]));
    for id in str_list(&kr, "proves") {
        if let Some(r) = p.get_record(&id)? {
            md.push_str(&format!("- {} {}\n", id, s(&r, "title")));
            for a in str_list(&r, "acceptance") {
                md.push_str(&strings::t(
                    "sweep_core.ckreview.brief.19",
                    &[("a", &a.to_string())],
                ));
            }
        }
    }
    md.push('\n');
    md.push_str(&crate::scope::grants_md_checkpoint(&st, &pl, k));
    md.push_str(&crate::ckfix::marks_md(&st, k));
    if let Some(r) = rs
        .iter()
        .find(|r| r.round == n)
        .filter(|r| r.kind == PERSON_ASKED)
    {
        md.push_str(&crate::strings::t("rerun.brief", &[("reason", &r.reason)]));
    } else if let Some(r) = rs
        .iter()
        .find(|r| r.round == n)
        .filter(|r| !r.kind.is_empty())
    {
        md.push_str(&crate::strings::t(
            "ck_recovery.brief.kind",
            &[
                (
                    "kind",
                    &crate::strings::t(&format!("ck_recovery.kind.{}", r.kind), &[]),
                ),
                ("reason", &r.reason),
            ],
        ));
    }
    md.push_str(&outside_md(p, &st, &pl, k));
    md.push_str(&builders_md(p, &st, &pl, k, &rs, n));
    md.push_str(&strings::t("sweep_core.ckreview.brief.20", &[]));
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let id = s(u, "id");
        md.push_str(&format!(
            "<details><summary>{id}</summary>\n\n{}\n</details>\n\n",
            read_unit_brief(p, id)
        ));
    }
    // Earlier rounds: the findings with their outcomes, and what changed since the round before.
    let earlier: Vec<&Round> = rs
        .iter()
        .filter(|r| r.source.is_empty() && r.round < n && reported(r))
        .collect();
    if !earlier.is_empty() {
        md.push_str(&crate::strings::t("ck_fix_rounds.brief.earlier", &[]));
        for r in &earlier {
            md.push_str(&strings::t(
                "sweep_core.ckreview.brief.21",
                &[
                    ("round", &r.round.to_string()),
                    ("v2", &r.content[..12.min(r.content.len())]),
                ],
            ));
            md.push_str(&report_lines(r));
            if r.findings.is_empty() {
                md.push_str(&strings::t("sweep_core.ckreview.brief.22", &[]));
            }
            for (i, f) in r.findings.iter().enumerate() {
                md.push_str(&strings::t_raw(
                    "sweep_core.ckreview.brief.33",
                    &[
                        ("round", &r.round.to_string()),
                        ("v2", &(i + 1).to_string()),
                        ("v3", s(f, "severity")),
                        ("v4", s(f, "title")),
                        (
                            "v5",
                            (if s(f, "where").is_empty() {
                                s(f, "file")
                            } else {
                                s(f, "where")
                            }),
                        ),
                        ("v6", s(f, "action")),
                        ("v7", &fate_text_raw(&st, k, r.round, i, f)),
                    ],
                ));
            }
        }
        let taken = areas_taken(&rs, n);
        md.push_str(&strings::t(
            "sweep_core.ckreview.brief.23",
            &[(
                "v1",
                &(if taken.is_empty() {
                    strings::t("sweep_core.ckreview.brief.24", &[]).to_string()
                } else {
                    taken.join("; ")
                })
                .to_string(),
            )],
        ));
        if let Some(last) = rs
            .iter()
            .rev()
            .find(|r| r.source.is_empty() && r.round < n && !r.heads.is_empty())
        {
            let mut since = String::new();
            for r in run::checkpoint_repos(p, &pl, k)? {
                let wt = run::checkpoint_wt(p, &pl, k, r)?;
                if let Some((_, old)) = last.heads.iter().find(|(n, _)| *n == r.name) {
                    since.push_str(&strings::t_raw(
                        "sweep_core.ckreview.brief.32",
                        &[
                            ("name", &r.name.to_string()),
                            (
                                "v2",
                                &gitx::must(&wt, &["diff", old, "HEAD"])
                                    .unwrap_or_default()
                                    .to_string(),
                            ),
                        ],
                    ));
                }
            }
            let since_path = p.briefs_dir().join(format!("{k}-review-since.diff"));
            util::atomic_write(&since_path, since.as_bytes())?;
            md.push_str(&strings::t(
                "sweep_core.ckreview.brief.25",
                &[
                    ("round", &last.round.to_string()),
                    ("display", &since_path.display().to_string()),
                ],
            ));
        }
        md.push('\n');
    }
    let waiting = waiting_findings(&st, &rs, k, n);
    if !waiting.is_empty() {
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("ck_fix_rounds.brief.filed_title", &[]),
            crate::strings::t("ck_fix_rounds.brief.filed_intro", &[])
        ));
        for (id, x) in &waiting {
            md.push_str(&format!(
                "- {}\n",
                crate::strings::t(
                    "ck_fix_rounds.brief.filed_item",
                    &[
                        ("id", id),
                        ("severity", s(x, "severity")),
                        ("where", finding_where(x)),
                        ("title", s(x, "title")),
                    ]
                )
            ));
        }
        md.push('\n');
    }
    md.push_str(&crate::ckconfirm::brief_section(p, &st, &pl, &rs, k, "")?);
    {
        let set = crate::ckfix::file_set_of(p, &pl, k, None);
        let mut content = set.allowed;
        content.extend(set.test_dirs);
        md.push_str(&run::later_checks_md(&pl, k, &content));
        let units = str_list(&kr, "after");
        md.push_str(&run::findings_filed_md(p, &units)?);
    }
    // The verification commands.
    md.push_str(&strings::t("sweep_core.ckreview.brief.26", &[]));
    let receipts = evidence::load_receipts(p)?;
    for cid in str_list(&kr, "checks") {
        let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) else {
            continue;
        };
        if crate::enforce::is_off(&st, c) || s(c, "how") != "command" {
            continue;
        }
        let cmd = evidence::command_words(c).join(" ");
        if evidence::satisfied_at(&receipts, &cid, &content).is_some() {
            md.push_str(&strings::t(
                "sweep_core.ckreview.brief.27",
                &[("cid", &cid.to_string()), ("v2", s(c, "title"))],
            ));
        } else {
            md.push_str(&strings::t(
                "sweep_core.ckreview.brief.28",
                &[
                    ("cid", &cid.to_string()),
                    ("v2", s(c, "title")),
                    ("cmd", &cmd.to_string()),
                ],
            ));
        }
    }
    md.push_str(&strings::t("sweep_core.ckreview.brief.29", &[("k", k)]));
    md.push_str(&strings::t("sweep_core.ckreview.brief.30", &[]));
    md.push_str(&strings::t("sweep_core.ckreview.brief.31", &[("k", k)]));
    md.push_str(&crate::spacefiles::brief_sections(p, "reviewer"));
    let path = p.briefs_dir().join(format!("{k}-reviewer.md"));
    util::atomic_write(&path, md.as_bytes())?;
    p.write_guard()?;
    Ok(path)
}

/// Whether `bf report <K>` is the checkpoint reviewer's report on an open review round.
pub fn wants(p: &Project, st: &State, k: &str, role: Option<&str>) -> bool {
    st.ck_fix.is_none()
        && st.sync_open.is_none()
        && role == Some("reviewer")
        && rounds(p, k)
            .map(|rs| open_round(&rs, "").is_some())
            .unwrap_or(false)
}

const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];

pub(crate) fn finding_list(findings: Option<&Value>) -> Vec<Value> {
    findings
        .and_then(|f| {
            f.as_array()
                .cloned()
                .or_else(|| f.get("findings").and_then(|x| x.as_array().cloned()))
        })
        .unwrap_or_default()
}

pub(crate) fn object_list(findings: Option<&Value>, key: &str) -> Vec<Value> {
    findings
        .and_then(|f| f.get(key))
        .and_then(|x| x.as_array().cloned())
        .unwrap_or_default()
}

/// How an area was probed, in one of the three words the report may use.
fn canonical_how(how: &str) -> Option<&'static str> {
    let h = how
        .trim()
        .to_lowercase()
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match h.as_str() {
        "read" => Some("read"),
        "built and run" | "built" | "run" => Some("built and run"),
        "probed with a test of its own" | "probed with a test" | "probed" | "probe" => {
            Some("probed with a test of its own")
        }
        _ => None,
    }
}

/// The areas of a report, each with its `how` in canonical form. A report with none is refused.
pub(crate) fn check_areas(k: &str, raw: Vec<Value>) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for (i, a) in raw.iter().enumerate() {
        let name = s(a, "area").trim().to_string();
        match (name.is_empty(), canonical_how(s(a, "how"))) {
            (false, Some(how)) => out.push(json!({"area": name, "how": how})),
            _ => {
                return Err(refuse(
                    strings::t("sweep_core.ckreview.check_areas.1", &[("k", k)]),
                    strings::t(
                        "sweep_core.ckreview.check_areas.2",
                        &[("v1", &(i + 1).to_string())],
                    ),
                    &[&strings::t("sweep_core.ckreview.check_areas.3", &[])],
                    strings::t("sweep_core.ckreview.check_areas.4", &[]),
                ));
            }
        }
    }
    if out.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.ckreview.check_areas.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.check_areas.5", &[]),
            &[&strings::t("sweep_core.ckreview.check_areas.6", &[])],
            strings::t("sweep_core.ckreview.check_areas.7", &[]),
        ));
    }
    Ok(out)
}

/// A word of `text` that is `name`, whole and in any case.
fn has_word(text: &str, name: &str) -> bool {
    let (t, n) = (text.to_lowercase(), name.to_lowercase());
    t.match_indices(&n).any(|(i, m)| {
        let before = t[..i].chars().next_back();
        let after = t[i + m.len()..].chars().next();
        !before.map(|c| c.is_alphanumeric()).unwrap_or(false)
            && !after.map(|c| c.is_alphanumeric()).unwrap_or(false)
    })
}

/// What a stored probe must not hold: a name of a person, a home path, an e-mail address or a link.
fn leak_in(p: &Project, text: &str) -> Option<String> {
    let low = text.to_lowercase();
    if ["/users/", "/home/", "c:\\users", "~/"]
        .iter()
        .any(|x| low.contains(x))
    {
        return Some(strings::t("sweep_core.ckreview.leak_in.1", &[]));
    }
    if ["http", "https", "file", "ssh"]
        .iter()
        .any(|x| low.contains(&format!("{x}:{}", "//")))
        || low.contains("git@")
    {
        return Some(strings::t("sweep_core.ckreview.leak_in.link", &[]));
    }
    let bytes: Vec<char> = text.chars().collect();
    for (i, c) in bytes.iter().enumerate() {
        if *c == '@'
            && i > 0
            && bytes[i - 1].is_alphanumeric()
            && bytes
                .get(i + 1..)
                .map(|r| {
                    let w: String = r.iter().take_while(|x| !x.is_whitespace()).collect();
                    w.contains('.')
                        && w.chars()
                            .next()
                            .map(|x| x.is_alphanumeric())
                            .unwrap_or(false)
                })
                .unwrap_or(false)
        {
            return Some(strings::t("sweep_core.ckreview.leak_in.2", &[]));
        }
    }
    let mut names: Vec<String> = ["USER", "LOGNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .collect();
    if let Ok(o) = gitx::run(&p.top, &["config", "--global", "user.name"], &[]) {
        if o.ok {
            names.push(o.stdout.trim().to_string());
        }
    }
    for n in names.iter().filter(|n| n.chars().count() >= 4) {
        if has_word(text, n) {
            return Some(strings::t("sweep_core.ckreview.leak_in.3", &[]));
        }
    }
    None
}

fn refuse_probe(k: &str, name: &str, because: String) -> crate::refusal::Fail {
    refuse(
        strings::t("sweep_core.ckreview.refuse_probe.1", &[("k", k)]),
        strings::t(
            "sweep_core.ckreview.refuse_probe.2",
            &[("name", name), ("because", &because.to_string())],
        ),
        &[&strings::t("sweep_core.ckreview.refuse_probe.3", &[])],
        strings::t("sweep_core.ckreview.refuse_probe.4", &[]),
    )
}

/// The probes of a report, checked, with their files read from the reviewer's copy and stored as evidence
/// files of the round. Returns the probes as stored with the review.
fn store_probes(p: &Project, k: &str, round: u32, raw: &[Value], list: &[Value]) -> R<Vec<Value>> {
    store_probes_in(
        p,
        k,
        round,
        raw,
        list,
        &copy_path(p, k),
        &format!("{k}-review"),
    )
}

/// The content of `file` in the checkpoint's commit, when the commit holds that path (a probe's path is
/// inside the repository folder when the checkpoint has several).
fn committed_probe_file(p: &Project, k: &str, file: &str) -> Option<String> {
    // The path as the copy resolves it: no `.` parts and no doubled slashes.
    let file = std::path::Path::new(file)
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let file = file.as_str();
    let pl = plan::load(p).ok()?;
    let several = crate::ckfix::several_repos(p, &pl, k);
    crate::ckfix::wts(p, &pl, k)
        .ok()?
        .into_iter()
        .find_map(|(n, dir)| {
            let rel = if several {
                file.strip_prefix(&format!("{n}/"))?.to_string()
            } else {
                file.to_string()
            };
            gitx::must(&dir, &["show", &format!("HEAD:{rel}")]).ok()
        })
}

/// The probes of a report, read from `copy` and stored under the evidence folder as `<label>-<round>`.
pub(crate) fn store_probes_in(
    p: &Project,
    k: &str,
    round: u32,
    raw: &[Value],
    list: &[Value],
    copy: &std::path::Path,
    label: &str,
) -> R<Vec<Value>> {
    let dir = p
        .evidence_dir()
        .join("probes")
        .join(format!("{label}-{round}"));
    let mut out: Vec<Value> = Vec::new();
    for x in raw {
        let name = s(x, "name").trim().to_string();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            return Err(refuse_probe(
                k,
                &name,
                strings::t("sweep_core.ckreview.store_probes_in.1", &[]),
            ));
        }
        if out.iter().any(|o| s(o, "name") == name) {
            return Err(refuse_probe(
                k,
                &name,
                strings::t("sweep_core.ckreview.store_probes_in.2", &[]),
            ));
        }
        for key in ["meant", "showed"] {
            if s(x, key).trim().is_empty() {
                return Err(refuse_probe(
                    k,
                    &name,
                    strings::t("sweep_core.ckreview.store_probes_in.3", &[("key", key)]),
                ));
            }
        }
        let named_by_finding = list.iter().any(|f| s(f, "probe") == name);
        let file = s(x, "file").trim().to_string();
        let command = s(x, "command").trim().to_string();
        let expect = s(x, "expect").trim().to_string();
        let words: Vec<String> = command.split_whitespace().map(|w| w.to_string()).collect();
        if let Some(w) = crate::evidence::shell_operator_word(&words, true) {
            return Err(refuse_probe(
                k,
                &name,
                strings::t(
                    "sweep_core.ckreview.store_probes_in.4",
                    &[("w", &w.to_string())],
                ),
            ));
        }
        if named_by_finding && (file.is_empty() || command.is_empty() || expect.is_empty()) {
            return Err(refuse_probe(
                k,
                &name,
                strings::t("sweep_core.ckreview.store_probes_in.5", &[]),
            ));
        }
        let mut hold = vec![name.clone()];
        for key in ["meant", "showed", "file", "command", "expect"] {
            hold.push(s(x, key).to_string());
        }
        let mut stored = String::new();
        if !file.is_empty() {
            let rel = std::path::Path::new(&file);
            if rel.is_absolute()
                || rel
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(refuse_probe(
                    k,
                    &name,
                    strings::t("sweep_core.ckreview.store_probes_in.6", &[]),
                ));
            }
            let body_read = fs::read_to_string(copy.join(rel));
            // A probe is a new test file that stays in the suite (R-41, D-72): a path the checkpoint's
            // commit already holds is refused, changed or not.
            if let Some(held) = committed_probe_file(p, k, &file) {
                let key = if body_read.as_deref().ok().map(str::trim) == Some(held.trim()) {
                    "sweep_core.ckreview.store_probes_in.9"
                } else {
                    "sweep_core.ckreview.store_probes_in.10"
                };
                return Err(refuse_probe(
                    k,
                    &name,
                    strings::t(key, &[("file", &file.to_string())]),
                ));
            }
            let body = body_read.map_err(|_| {
                refuse_probe(
                    k,
                    &name,
                    strings::t(
                        "sweep_core.ckreview.store_probes_in.7",
                        &[("file", &file.to_string())],
                    ),
                )
            })?;
            hold.push(body.clone());
            if let Some(why) = hold.iter().find_map(|t| leak_in(p, t)) {
                return Err(refuse_probe(
                    k,
                    &name,
                    strings::t(
                        "sweep_core.ckreview.store_probes_in.8",
                        &[("why", &why.to_string())],
                    ),
                ));
            }
            fs::create_dir_all(&dir)?;
            let base = rel.file_name().and_then(|b| b.to_str()).unwrap_or("probe");
            let dest = dir.join(format!("{name}-{base}"));
            util::atomic_write(&dest, body.as_bytes())?;
            stored = p.layout.root_relative(&dest);
        } else if let Some(why) = hold.iter().find_map(|t| leak_in(p, t)) {
            return Err(refuse_probe(
                k,
                &name,
                strings::t(
                    "sweep_core.ckreview.store_probes_in.8",
                    &[("why", &why.to_string())],
                ),
            ));
        }
        out.push(
            json!({"name": name, "meant": s(x, "meant").trim(), "showed": s(x, "showed").trim(),
            "file": file, "command": command, "command_words": words, "expect": expect,
            "expect_exit": x.get("expect_exit").and_then(|e| e.as_i64()).unwrap_or(0),
            "stored": stored}),
        );
    }
    Ok(out)
}

/// The findings, each naming a probe checked against the stored ones: a finding that a probe exposed
/// carries what the fix needs to keep it. A finding the human already accepted or declined is not filed again.
pub(crate) fn prepare_findings(
    p: &Project,
    st: &State,
    k: &str,
    list: &[Value],
    probes: &[Value],
) -> R<Vec<Value>> {
    let settled: Vec<(String, String)> = rounds(p, k)?
        .iter()
        .flat_map(|r| {
            r.findings
                .iter()
                .enumerate()
                .filter(|(i, f)| {
                    matches!(
                        fate(st, k, r.round, *i, f).map(|x| x.0).as_deref(),
                        Some("accepted") | Some("declined") | Some("resolved")
                    )
                })
                .map(|(_, f)| (norm(s(f, "title")), norm(finding_where(f))))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut out = Vec::new();
    for f in list {
        if settled.contains(&(norm(s(f, "title")), norm(finding_where(f)))) {
            return Err(refuse(
                strings::t("sweep_core.ckreview.prepare_findings.1", &[("k", k)]),
                strings::t(
                    "sweep_core.ckreview.prepare_findings.2",
                    &[("v1", (s(f, "title")))],
                ),
                &[&strings::t("sweep_core.ckreview.prepare_findings.4", &[])],
                strings::t("sweep_core.ckreview.prepare_findings.5", &[]),
            ));
        }
        let mut f = f.clone();
        let name = s(&f, "probe").to_string();
        if !name.is_empty() {
            let Some(pr) = probes.iter().find(|x| s(x, "name") == name) else {
                return Err(refuse(
                    strings::t("sweep_core.ckreview.prepare_findings.1", &[("k", k)]),
                    strings::t(
                        "sweep_core.ckreview.prepare_findings.6",
                        &[("v1", (s(&f, "title"))), ("name", &name.to_string())],
                    ),
                    &[&strings::t("sweep_core.ckreview.prepare_findings.7", &[])],
                    strings::t("sweep_core.ckreview.prepare_findings.5", &[]),
                ));
            };
            f["probe_file"] = pr["file"].clone();
            f["probe_command"] = pr["command"].clone();
            f["probe_words"] = pr["command_words"].clone();
            f["probe_expect"] = pr["expect"].clone();
            f["probe_expect_exit"] = pr["expect_exit"].clone();
            f["probe_stored"] = pr["stored"].clone();
        }
        out.push(f);
    }
    Ok(out)
}

/// The findings of the checkpoint's own earlier reviews that are filed and still open: a later report is
/// not to file them again (R-40). Each as (`r<round>.<number>`, finding).
pub(crate) fn waiting_findings(
    st: &State,
    rs: &[Round],
    k: &str,
    before_round: u32,
) -> Vec<(String, Value)> {
    rs.iter()
        .filter(|r| r.source.is_empty() && r.round < before_round && reported(r))
        .flat_map(|r| {
            open_findings(st, k, r)
                .into_iter()
                .map(|(i, f)| (format!("r{}.{i}", r.round), f.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether two findings have the same title and place, as the reviewer files them (R-40).
pub fn same_finding(a: &Value, b: &Value) -> bool {
    norm(s(a, "title")) == norm(s(b, "title")) && norm(finding_where(a)) == norm(finding_where(b))
}

fn norm(t: &str) -> String {
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn finding_where(f: &Value) -> &str {
    if s(f, "where").is_empty() {
        s(f, "file")
    } else {
        s(f, "where")
    }
}

pub(crate) fn check_findings(k: &str, list: &[Value]) -> R<()> {
    for (i, f) in list.iter().enumerate() {
        let sev = s(f, "severity");
        let file = if s(f, "where").is_empty() {
            s(f, "file")
        } else {
            s(f, "where")
        };
        let why = if s(f, "title").trim().is_empty() {
            Some(&strings::t("sweep_core.ckreview.check_findings.5", &[]))
        } else if !SEVERITIES.contains(&sev) {
            Some(&strings::t("sweep_core.ckreview.check_findings.6", &[]))
        } else if file.trim().is_empty() {
            Some(&strings::t("sweep_core.ckreview.check_findings.7", &[]))
        } else {
            None
        };
        if let Some(w) = why {
            return Err(refuse(
                strings::t("sweep_core.ckreview.check_findings.1", &[("k", k)]),
                strings::t(
                    "sweep_core.ckreview.check_findings.2",
                    &[("v1", &(i + 1).to_string()), ("w", &w.to_string())],
                ),
                &[&strings::t("sweep_core.ckreview.check_findings.3", &[])],
                strings::t("sweep_core.ckreview.check_findings.4", &[]),
            ));
        }
    }
    Ok(())
}

/// `bf report <K>` by the checkpoint reviewer on an open round: findings open the checkpoint fix, no
/// findings closes the round clean when every command check of the checkpoint has its receipt.
pub fn report(
    p: &Project,
    k: &str,
    result: &str,
    note: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> R<Value> {
    let (list, asks): (Vec<Value>, Vec<Value>) =
        finding_list(findings).into_iter().partition(|f| !is_ask(f));
    if asks
        .iter()
        .any(|a| s(a, "title").trim().is_empty() && s(a, "text").trim().is_empty())
    {
        return Err(refuse_owned(
            crate::strings::t("ck_expert_request.refuse.empty_ask.refused", &[("k", k)]),
            crate::strings::t("ck_expert_request.refuse.empty_ask.why", &[("k", k)]),
            vec![crate::strings::t(
                "ck_expert_request.refuse.empty_ask.step",
                &[("k", k)],
            )],
            crate::strings::t("ck_expert_request.refuse.empty_ask.worked", &[]),
        ));
    }
    let raw_areas = object_list(findings, "areas");
    let raw_probes = object_list(findings, "probes");
    if !matches!(result, "findings" | "built") {
        return Err(refuse(
            strings::t(
                "sweep_core.ckreview.report.1",
                &[("result", result), ("k", k)],
            ),
            strings::t("sweep_core.ckreview.report.2", &[]),
            &[&strings::t("sweep_core.ckreview.report.3", &[])],
            strings::t("sweep_core.ckreview.report.4", &[]),
        ));
    }
    // The same report sent again, after a cut or by mistake, finishes what the cut left or says it is taken;
    // another result, other findings or another report body is a new report and needs a token not spent (TH-13).
    let rid = review_rid(p, k, result, findings, token);
    if let Some(r) = &rid {
        if let Some(done) = review_taken(p, k, r) {
            return complete_review(p, k, &done, note, token);
        }
    }
    if p.policy.roles.tokens && !run::holds_token(p, &format!("{k}:reviewer"), token) {
        return Err(refuse(
            strings::t("sweep_core.ckreview.report.5", &[("k", k)]),
            strings::t("sweep_core.ckreview.report.6", &[]),
            &[&strings::t("sweep_core.ckreview.report.7", &[])],
            strings::t("sweep_core.ckreview.report.4", &[]),
        ));
    }
    // Each finding of a report handed in with the reviewer's token is an artifact of the table (C-31, D-202).
    if token.is_some() {
        for f in &list {
            crate::artifacts::require(p, &crate::artifacts::record("finding"), f)?;
        }
    }
    let done = {
        let _lock = crate::lock::engine(
            p,
            &crate::strings::t("report.lock.subject_review", &[("k", k)]),
        )?;
        let st = events::require_chain(p)?;
        run::need_run(&st)?;
        let pl = plan::load(p)?;
        let rs = rounds(p, k)?;
        let Some(round) = open_round(&rs, "").cloned() else {
            // A report of the same body that took the lock first has closed the round: this one is taken.
            if let Some(done) = rid.as_deref().and_then(|r| review_taken(p, k, r)) {
                drop(_lock);
                return complete_review(p, k, &done, note, token);
            }
            return Err(refuse(
                strings::t("sweep_core.ckreview.report.5", &[("k", k)]),
                strings::t("sweep_core.ckreview.report.8", &[]),
                &[&strings::t("sweep_core.ckreview.report.9", &[])],
                strings::t("sweep_core.ckreview.report.4", &[]),
            ));
        };
        // R-50: the reviewer's report is refused while the engine has not written the brief of this round.
        if !(p.briefs_dir().join(format!("{k}-reviewer.md")).exists()
            && run::written(p, &st, k, "reviewer"))
        {
            return Err(run::brief_missing(k, result));
        }
        let content = cp_content(p, k)?;
        if content != round.content {
            // Edits nobody committed are named, with the command that discards them.
            let stray = crate::repaircopy::stray_or_none(&p.copy_dir(k));
            if !stray.is_empty() {
                return Err(refuse_owned(
                    strings::t("sweep_core.ckreview.report.5", &[("k", k)]),
                    strings::t(
                        "repair_copy.review.because",
                        &[("files", &crate::repaircopy::line(&stray))],
                    ),
                    vec![
                        strings::t("repair_copy.review.do_this.1", &[("k", k)]),
                        strings::t("sweep_core.ckreview.report.11", &[]),
                    ],
                    strings::t("sweep_core.ckreview.report.4", &[]),
                ));
            }
            return Err(refuse(
                strings::t("sweep_core.ckreview.report.5", &[("k", k)]),
                strings::t("sweep_core.ckreview.report.10", &[]),
                &[&strings::t("sweep_core.ckreview.report.11", &[])],
                strings::t("sweep_core.ckreview.report.4", &[]),
            ));
        }
        let areas = check_areas(k, raw_areas)?;
        check_findings(k, &list)?;
        let waiting = waiting_findings(&st, &rs, k, round.round);
        if let Some((id, x)) = list
            .iter()
            .find_map(|x| waiting.iter().find(|(_, w)| same_finding(w, x)))
        {
            return Err(refuse_owned(
                crate::strings::t("ck_fix_rounds.filed.what", &[("k", k)]),
                crate::strings::t(
                    "ck_fix_rounds.filed.because",
                    &[
                        ("id", id),
                        ("title", s(x, "title")),
                        ("where", finding_where(x)),
                    ],
                ),
                vec![crate::strings::t("ck_fix_rounds.filed.step", &[])],
                crate::strings::t("ck_fix_rounds.filed.check", &[]),
            ));
        }
        let said = crate::ckconfirm::check_report(&st, &rs, k, "", findings)?;
        let (confirmed, still_open) = said.stored();
        let reopened = crate::ckconfirm::reopens_blocking(&rs, &said);
        let probes = store_probes(p, k, round.round, &raw_probes, &list)?;
        let list = prepare_findings(p, &st, k, &list, &probes)?;
        let held_back = list.iter().any(blocking);
        if !held_back {
            let receipts = evidence::load_receipts(p)?;
            let missing = unrun_checks(&pl, &st, &receipts, k, &content);
            if !missing.is_empty() {
                return Err(refuse_owned(
                    strings::t("sweep_core.ckreview.report.13", &[("k", k)]),
                    strings::t(
                        "sweep_core.ckreview.report.14",
                        &[("len", &missing.len().to_string())],
                    ),
                    missing
                        .iter()
                        .map(|m| {
                            strings::t("sweep_core.ckreview.report.15", &[("m", &m.to_string())])
                        })
                        .collect(),
                    strings::t("sweep_core.ckreview.report.16", &[]),
                ));
            }
            let result = if list.is_empty() && said.still_open.is_empty() {
                "clean"
            } else {
                "findings"
            };
            let mut done = json!({"checkpoint": k, "round": round.round, "content": content, "result": result,
                       "findings": list, "areas": areas, "probes": probes, "note": note,
                       "confirmed": confirmed, "still_open": still_open});
            if let Some(r) = &rid {
                done["rid"] = json!(r);
            }
            if !asks.is_empty() {
                done["asks"] = json!(asks);
            }
            // A round the human asked for at unchanged content leaves the findings before it as they are.
            if !round.kind.is_empty() && round.kind != PERSON_ASKED && !reopened {
                // A recovery review, or one the human asked for, that files nothing that holds the close
                // judged the changed content: the findings of the reviews before it no longer hold the close.
                done["supersedes"] = json!(true);
            }
            if reopened {
                done["reopened"] = json!(true);
            }
            let done = events::append(p, "checkpoint.review.done", done)?;
            run::crash_point("ckreview-report-after-event");
            let v = finish_review(p, &pl, k, &done, token)?;
            return Ok(v.unwrap_or_else(|| json!({"checkpoint": k})));
        }
        // The number of reviews the policy allows is reached with a high or medium finding open: the
        // checkpoint parks and the human is asked. No fix opens, and the round says so, so that no report
        // can be taken to have opened a fix for it.
        // A round the human asked for to run again never parks the checkpoint for the limit.
        let parks = round.kind != PERSON_ASKED
            && (!round.kind.is_empty()
                || reviews(&st, k, &rs) + 1 >= p.policy.limits.checkpoint_reviews);
        let mut done = json!({"checkpoint": k, "round": round.round, "content": content, "result": "findings",
                   "findings": list, "areas": areas, "probes": probes, "note": note,
                   "confirmed": confirmed, "still_open": still_open});
        if let Some(r) = &rid {
            done["rid"] = json!(r);
        }
        if !asks.is_empty() {
            done["asks"] = json!(asks);
        }
        if parks {
            done["parked"] = json!(true);
        }
        let done = events::append(p, "checkpoint.review.done", done)?;
        run::crash_point("ckreview-report-after-event");
        if let Some(v) = finish_review(p, &pl, k, &done, token)? {
            return Ok(v);
        }
        done
    };
    open_fix_after(p, k, &done, token)
}

/// The identity of a review report: its result, body and token.
fn review_rid(
    p: &Project,
    k: &str,
    result: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> Option<String> {
    token.filter(|_| p.policy.roles.tokens).map(|tok| {
        util::sha256_hex(
            format!(
                "{k}\n{result}\nreviewer\n{}\n{}",
                tok.trim(),
                findings.map(|v| v.to_string()).unwrap_or_default()
            )
            .as_bytes(),
        )
    })
}

/// Whether this report is one the checkpoint's review took already: it goes to the review's report, which
/// finishes it or says it is taken.
pub fn is_repeat(
    p: &Project,
    k: &str,
    result: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> bool {
    review_rid(p, k, result, findings, token)
        .and_then(|r| review_taken(p, k, &r))
        .is_some()
}

/// The event of a review report taken already with this identity: it is the checkpoint's last review event
/// that closed a round, so a repeat of an older report is a new one (TH-13).
fn review_taken(p: &Project, k: &str, rid: &str) -> Option<Value> {
    let last = events::load_log(p)
        .ok()?
        .events
        .into_iter()
        .rev()
        .find(|e| e["kind"] == "checkpoint.review.done" && e["checkpoint"] == k)?;
    (last["rid"].as_str() == Some(rid)).then_some(last)
}

/// What follows the done event of a report and is safe to do again: the receipt of the review, the end of
/// the reviewer's copy, the spent token and the guard. None when the findings still have to open the fix.
fn finish_review(
    p: &Project,
    pl: &Plan,
    k: &str,
    done: &Value,
    token: Option<&str>,
) -> R<Option<Value>> {
    let result = s(done, "result");
    let round = done["round"].as_u64().unwrap_or(0);
    let list: Vec<Value> = done["findings"].as_array().cloned().unwrap_or_default();
    let asks = done["asks"].as_array().map_or(0, |a| a.len());
    let end = |p: &Project| -> R<()> {
        remove_copy(p, pl, k);
        let key = format!("{k}:reviewer");
        if p.policy.roles.tokens && run::holds_token(p, &key, token) {
            run::spend_token(p, &key)?;
        }
        p.write_guard()
    };
    // A finding named still open holds the close: the review settles nothing at this content.
    if done["reopened"] == json!(true) {
        end(p)?;
        return Ok(Some(
            json!({"checkpoint": k, "round": round, "result": result,
            "low_findings": list.len(), "goes_on": false,
            "still_open": done["still_open"].as_array().map_or(0, |a| a.len())}),
        ));
    }
    if done["parked"] == json!(true) {
        end(p)?;
        return Ok(Some(
            json!({"checkpoint": k, "round": round, "result": "findings",
            "parked": true, "note": crate::strings::t("report.review.parked", &[])}),
        ));
    }
    if list.iter().any(blocking) {
        remove_copy(p, pl, k);
        return Ok(None);
    }
    // The review settles the named check at the content it judged, unless the human asked for it to run
    // again after the round opened: then only a round opened after the request settles it.
    let content = s(done, "content");
    let st = events::require_chain(p)?;
    let stale = rounds(p, k)?
        .iter()
        .find(|r| r.source.is_empty() && r.round as u64 == round)
        .is_some_and(|r| before_rerun(&st, k, r));
    if stale {
        end(p)?;
        return Ok(Some(
            json!({"checkpoint": k, "round": round, "result": result,
            "low_findings": list.len(), "goes_on": false,
            "note": crate::strings::t("rerun.round_before", &[("k", k)])}),
        ));
    }
    let says = if list.is_empty() {
        crate::strings::t(
            "report.review.receipt_clean",
            &[("k", k), ("round", &round.to_string())],
        )
    } else {
        crate::strings::t(
            "report.review.receipt_low",
            &[
                ("k", k),
                ("round", &round.to_string()),
                ("n", &list.len().to_string()),
            ],
        )
    };
    for c in pl.checks.iter().filter(|c| s(c, "named") == CHECK) {
        let receipts = evidence::load_receipts(p)?;
        if evidence::satisfied_at(&receipts, s(c, "id"), content).is_none() {
            evidence::review_receipt(p, s(c, "id"), content, &says)?;
        }
    }
    run::crash_point("ckreview-report-after-receipt");
    end(p)?;
    Ok(Some(
        json!({"checkpoint": k, "round": round, "result": result,
        "low_findings": list.len(), "goes_on": asks == 0, "asks": asks}),
    ))
}

/// When the human has ended every critical, high and medium finding of the latest review on the content it
/// judged, the engine writes the review's receipt and names those findings (R-37). Written only while that
/// content is the checkpoint's own and no review round is open.
pub fn receipt_on_decisions(p: &Project, k: &str) -> R<()> {
    decided_receipt(p, k, true).map(|_| ())
}

/// Whether the receipt of `receipt_on_decisions` is owed now, writing it when `write` is set: `bf next` and
/// `bf checkpoint close` heal a checkpoint left without one by an older engine. A round opened before the
/// human asked for the review to run again owes nothing.
pub fn decided_receipt(p: &Project, k: &str, write: bool) -> R<bool> {
    let st = events::require_chain(p)?;
    if !required(&st) {
        return Ok(false);
    }
    let rs = rounds(p, k)?;
    let Some(r) = rs.iter().rev().find(|r| r.source.is_empty()) else {
        return Ok(false);
    };
    if !reported(r) || before_rerun(&st, k, r) {
        return Ok(false);
    }
    let blockers: Vec<(usize, &Value)> = r
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| blocking(f))
        .collect();
    if blockers.is_empty() {
        return Ok(false);
    }
    let mut named: Vec<String> = Vec::new();
    for (i, f) in &blockers {
        let id = format!("r{}.{}", r.round, i + 1);
        match fate(&st, k, r.round, *i, f).map(|x| x.0).as_deref() {
            Some("accepted") => named.push(crate::strings::t(
                "report.review.receipt_decided.accepted",
                &[("id", &id)],
            )),
            Some("declined") => named.push(crate::strings::t(
                "report.review.receipt_decided.declined",
                &[("id", &id)],
            )),
            _ => return Ok(false),
        }
    }
    match cp_content(p, k) {
        Ok(now) if now == r.content => {}
        _ => return Ok(false),
    }
    let pl = plan::load(p)?;
    let says = crate::strings::t(
        "report.review.receipt_decided",
        &[
            ("k", k),
            ("round", &r.round.to_string()),
            ("ids", &named.join(", ")),
        ],
    );
    let mut due = false;
    for c in pl.checks.iter().filter(|c| s(c, "named") == CHECK) {
        let receipts = evidence::load_receipts(p)?;
        if evidence::satisfied_at(&receipts, s(c, "id"), &r.content).is_none() {
            due = true;
            if write {
                evidence::review_receipt(p, s(c, "id"), &r.content, &says)?;
            }
        }
    }
    Ok(due)
}

/// The findings of a closed round open the checkpoint fix, unless a cut report did it already; then the
/// token is spent.
fn open_fix_after(p: &Project, k: &str, done: &Value, token: Option<&str>) -> R<Value> {
    let seq = done["seq"].as_u64().unwrap_or(0);
    let opened = events::load_log(p)?.events.iter().any(|e| {
        e["seq"].as_u64().unwrap_or(0) > seq
            && e["kind"] == "checkpoint.fix.open"
            && e["checkpoint"] == k
    });
    let list = done["findings"].clone();
    let v = if opened {
        json!({"checkpoint": k, "phase": "fix", "fix_opened": true})
    } else {
        crate::ckfix::report_from_round(p, k, s(done, "note"), Some(&list), token)?
    };
    run::crash_point("ckreview-report-after-fix");
    let key = format!("{k}:reviewer");
    if p.policy.roles.tokens && run::holds_token(p, &key, token) {
        run::spend_token(p, &key)?;
    }
    Ok(v)
}

/// The same review report again: finish what a cut left and answer that it was taken. A newer round that
/// is open already is left alone.
fn complete_review(
    p: &Project,
    k: &str,
    done: &Value,
    note: &str,
    token: Option<&str>,
) -> R<Value> {
    let _ = note;
    // None: a newer round is open, nothing is touched. Some(None): the findings still open the fix.
    let step: Option<Option<Value>> = {
        let _lock = crate::lock::engine(
            p,
            &crate::strings::t("report.lock.subject_review", &[("k", k)]),
        )?;
        let pl = plan::load(p)?;
        let rs = rounds(p, k)?;
        if open_round(&rs, "").is_some() {
            None
        } else {
            Some(finish_review(p, &pl, k, done, token)?)
        }
    };
    let mut v = match step {
        None => json!({"checkpoint": k}),
        Some(Some(v)) => v,
        Some(None) => open_fix_after(p, k, done, token)?,
    };
    v["taken"] = json!(true);
    v["note"] = json!(crate::strings::t(
        "cli.report.taken.line",
        &[("unit", k), ("state", s(done, "result"))]
    ));
    Ok(v)
}

/// The commands of the checkpoint's own command checks that have no passing receipt at `content`.
fn unrun_checks(
    pl: &Plan,
    st: &State,
    receipts: &[Receipt],
    k: &str,
    content: &str,
) -> Vec<String> {
    let Some(kr) = pl.checkpoint(k) else {
        return vec![];
    };
    str_list(kr, "checks")
        .into_iter()
        .filter_map(|cid| {
            let c = pl.checks.iter().find(|c| s(c, "id") == cid)?;
            if crate::enforce::is_off(st, c)
                || s(c, "how") != "command"
                || evidence::satisfied_at(receipts, &cid, content).is_some()
                || evidence::accepted_at(st, k, &cid, content).is_some()
            {
                return None;
            }
            Some(format!(
                "bf evidence run {cid} -- {}",
                evidence::command_words(c).join(" ")
            ))
        })
        .collect()
}

/// The checkpoint a reviewer's copy belongs to, when the command runs inside one with a round open.
fn copy_of_open_round(p: &Project, what: &str) -> R<(String, PathBuf)> {
    // A review copy a worktree session made is read by its place in the main checkout.
    let top = crate::store::layout::as_in_main(&p.top);
    let name = top
        .strip_prefix(p.work_dir())
        .ok()
        .and_then(|rel| rel.components().next())
        .and_then(|c| c.as_os_str().to_str().map(|x| x.to_string()))
        .unwrap_or_default();
    let k = name.strip_suffix("-review").unwrap_or("").to_string();
    if k.is_empty() || !crate::sandbox::is_review_copy(&p.work_dir(), &top) {
        return Err(refuse(
            what.to_string(),
            strings::t("sweep_core.ckreview.copy_of_open_round.1", &[]),
            &[&strings::t("sweep_core.ckreview.copy_of_open_round.2", &[])],
            strings::t("sweep_core.ckreview.copy_of_open_round.3", &[]),
        ));
    }
    let rs = rounds(p, &k)?;
    if open_round(&rs, "").is_none() {
        return Err(refuse(
            what.to_string(),
            strings::t("sweep_core.ckreview.copy_of_open_round.4", &[]),
            &[&strings::t("sweep_core.ckreview.copy_of_open_round.5", &[])],
            strings::t("sweep_core.ckreview.copy_of_open_round.3", &[]),
        ));
    }
    Ok((k, p.top.clone()))
}

/// `bf evidence run --probe <K> -- <command>`.
pub fn probe(p: &Project, k: &str, argv: &[String]) -> R<Value> {
    let (own, top) = copy_of_open_round(p, &strings::t("sweep_core.ckreview.probe.what", &[]))?;
    if own != k {
        return Err(refuse(
            strings::t("sweep_core.ckreview.probe.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.probe.2", &[("own", &own.to_string())]),
            &[&strings::t("sweep_core.ckreview.probe.3", &[])],
            strings::t("sweep_core.ckreview.probe.4", &[]),
        ));
    }
    evidence::probe(p, k, argv, &top)
}

/// `bf evidence run <check> --judge flaky|failure|other --reason ... --token ...`.
pub fn judge(
    p: &Project,
    check: &str,
    judgement: &str,
    reason: &str,
    token: Option<&str>,
) -> R<Value> {
    let (k, top) = copy_of_open_round(p, &strings::t("sweep_core.ckreview.judge_check.what", &[]))?;
    let pl = plan::load(p)?;
    let listed = pl
        .checkpoint(&k)
        .map(|kr| str_list(kr, "checks").iter().any(|c| c == check))
        .unwrap_or(false);
    if !listed {
        return Err(refuse(
            strings::t("sweep_core.ckreview.judge.1", &[("check", check)]),
            strings::t("sweep_core.ckreview.judge.2", &[("k", &k.to_string())]),
            &[&strings::t("sweep_core.ckreview.judge.3", &[])],
            strings::t("sweep_core.ckreview.judge.4", &[]),
        ));
    }
    if p.policy.roles.tokens && !run::holds_token(p, &format!("{k}:reviewer"), token) {
        return Err(refuse(
            strings::t("sweep_core.ckreview.judge.1", &[("check", check)]),
            strings::t("sweep_core.ckreview.judge.5", &[]),
            &[&strings::t("sweep_core.ckreview.judge.6", &[])],
            strings::t("sweep_core.ckreview.judge.4", &[]),
        ));
    }
    if p.content_hash(&top)? != cp_content(p, &k)? {
        return Err(refuse(
            strings::t("sweep_core.ckreview.judge.1", &[("check", check)]),
            strings::t("sweep_core.ckreview.judge.7", &[]),
            &[&strings::t("sweep_core.ckreview.judge.8", &[])],
            strings::t("sweep_core.ckreview.judge.4", &[]),
        ));
    }
    // The runs judged are the checkpoint's: those at its content.
    evidence::judge(p, check, judgement, reason, &top)
}

/// The review rounds of every checkpoint, for `bf status`.
pub fn status_json(p: &Project, st: &State, pl: &Plan) -> Value {
    let mut out = Vec::new();
    // One read of the log serves every checkpoint, and the replay in hand says which human filings counted.
    let Ok(log) = events::load_log(p) else {
        return json!(out);
    };
    for kr in &pl.checkpoints {
        let k = s(kr, "id");
        let rs = rounds_in(&log, k, &st.ck_human_seqs, &st.ck_abort_ignored);
        if rs.is_empty() {
            continue;
        }
        out.push(
            json!({"checkpoint": k, "parked": parked_with(p, st, k, &rs),
            "reviews": reviews(st, k, &rs),
            "recovery_line": recovery_line(p, st, k, &rs),
            "findings": rs.iter().filter(|r| reported(r)).flat_map(|r| r.findings.iter().enumerate().map(|(i, f)| {
                let mut state = fate(st, k, r.round, i, f).map(|x| x.0).unwrap_or_else(|| "open".to_string());
                let mut v = json!({"id": format!("r{}.{}", r.round, i + 1), "round": r.round, "title": s(f, "title"),
                    "severity": s(f, "severity"), "source": if is_human(&r.source) { "human" } else { r.source.as_str() },
                    "source_kind": crate::ckconfirm::source_kind(pl, &r.source),
                    "source_text": crate::ckconfirm::source_label(pl, &r.source),
                    "fate": fate_text(st, k, r.round, i, f)});
                if state == "open" && is_human(&r.source) && crate::ckhuman::waiting(st, k).contains(&(r.round, i as u32 + 1)) {
                    state = "wants_fix".to_string();
                    let why = crate::ckhuman::waits_for(p, st, pl, k).ok().flatten();
                    v["waits_for"] = json!(why);
                    v["waits_text"] = json!(why.map(|w| crate::ckhuman::waits_text(w, k)));
                }
                v["state"] = json!(state);
                v
            }).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "rounds": rs.iter().map(|r| json!({
            "round": r.round, "source": r.source, "kind": r.kind, "reason": r.reason, "content": r.content, "covered": r.covered,
            "result": r.result, "findings": r.findings.len(), "asks": r.asks,
            "areas": r.areas, "probes": r.probes,
            "outcomes": if r.findings.is_empty() { Value::Null } else { outcomes_json(st, k, r) },
        })).collect::<Vec<_>>()}),
        );
    }
    json!(out)
}

/// The findings a human names: `low` for every low finding of the latest review that is still open, ids
/// such as `r1.2,r1.3`, or ids of the open fix's review such as `K-1-FF-1.1`. Each must exist and still be open.
/// Returns the checkpoint review's findings (round, number inside the round, finding) and the fix review's
/// (id, finding).
type Picks = (Vec<(u32, usize, Value)>, Vec<(String, Value)>);

fn pick_all(p: &Project, st: &State, k: &str, spec: &str) -> R<Picks> {
    let rs = rounds(p, k)?;
    let bad = |because: String| {
        refuse(
            strings::t("sweep_core.ckreview.pick_all.1", &[("k", k)]),
            because,
            &[&crate::strings::t("fix_add.pick.step", &[])],
            strings::t("sweep_core.ckreview.pick_all.2", &[]),
        )
    };
    let open_fix = st.ck_fix.as_ref().filter(|f| f.checkpoint == k);
    let mut out: Vec<(u32, usize, Value)> = Vec::new();
    let mut fout: Vec<(String, Value)> = Vec::new();
    for word in spec.split(',').map(|w| w.trim()).filter(|w| !w.is_empty()) {
        if word == "low" {
            let lasts = latest_per_source(&rs);
            if lasts.is_empty() {
                return Err(bad(strings::t(
                    "sweep_core.ckreview.pick_all.3",
                    &[("k", k)],
                )));
            }
            for last in lasts {
                for (i, f) in open_findings(st, k, last)
                    .into_iter()
                    .filter(|(_, f)| !blocking(f))
                {
                    out.push((last.round, i, f.clone()));
                }
            }
            continue;
        }
        let split = |c: char| {
            word.strip_prefix(c)
                .and_then(|x| x.split_once('.'))
                .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<usize>().ok()?)))
        };
        if crate::ckfix::is_fix_id(word) {
            let full = crate::ckfix::full_id(k, word);
            let found = open_fix.and_then(|f| {
                crate::ckfix::open_ids(f)
                    .into_iter()
                    .find(|(id, _)| *id == full)
            });
            let Some(found) = found else {
                return Err(bad(crate::strings::t(
                    "fix_add.pick.not_fix_finding",
                    &[("word", word), ("k", k)],
                )));
            };
            fout.push(found);
            continue;
        }
        let Some((round, idx)) = split('r') else {
            return Err(bad(strings::t(
                "sweep_core.ckreview.pick_all.4",
                &[("word", word)],
            )));
        };
        let Some(f) = rs
            .iter()
            .find(|r| r.round == round)
            .and_then(|r| r.findings.get(idx.wrapping_sub(1)))
        else {
            return Err(bad(strings::t(
                "sweep_core.ckreview.pick_all.5",
                &[("word", word), ("k", k)],
            )));
        };
        if fate(st, k, round, idx - 1, f).is_some() {
            return Err(bad(strings::t(
                "sweep_core.ckreview.pick_all.6",
                &[
                    ("word", word),
                    ("v2", &fate_text(st, k, round, idx - 1, f).to_string()),
                ],
            )));
        }
        out.push((round, idx, f.clone()));
    }
    out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    fout.dedup_by(|a, b| a.0 == b.0);
    if out.is_empty() && fout.is_empty() {
        return Err(bad(
            strings::t("sweep_core.ckreview.pick_all.7", &[]).to_string()
        ));
    }
    Ok((out, fout))
}

fn pick_findings(p: &Project, st: &State, k: &str, spec: &str) -> R<Vec<(u32, usize, Value)>> {
    let (r, f) = pick_all(p, st, k, spec)?;
    if let Some((id, _)) = f.first() {
        return Err(refuse(
            strings::t("sweep_core.ckreview.pick_findings.1", &[("k", k)]),
            crate::strings::t("fix_add.pick.not_fix_finding", &[("word", id), ("k", k)]),
            &[&crate::strings::t("fix_add.pick.step", &[])],
            strings::t("sweep_core.ckreview.pick_findings.2", &[]),
        ));
    }
    Ok(r)
}

/// What one message of the human that names several findings (R-30) needs to know of the findings of
/// `spec` that it settles with `fate_name` (`accepted`, `declined`) or sends to a fix (`fix`): the log
/// position its words must come after, and each finding's id, weight and own words. Nothing is written
/// but the holds the engine observes; a finding that is not open, a hold and a fix that is open already
/// for a pick to a fix refuse here, before the message settles anything.
pub(crate) fn message_check(
    p: &Project,
    k: &str,
    spec: &str,
    fate_name: &str,
) -> R<(u64, Vec<(String, String)>)> {
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let picked = pick_findings(p, &st, k, spec)?;
    let pairs: Vec<(u32, u32)> = picked.iter().map(|x| (x.0, x.1 as u32)).collect();
    let named: Vec<(String, String)> = picked
        .iter()
        .map(|x| (format!("r{}.{}", x.0, x.1), s(&x.2, "severity").to_string()))
        .collect();
    let base = events::put_to_human_seq(&st, k, &pairs);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if fate_name == "fix" {
        if parked(p, &st, k)? || st.ck_fix.is_some() || st.sync_open.is_some() {
            return Err(crate::refusal::from_key(
                "findings_message.refuse.fix_open",
                &[("k", k)],
            ));
        }
        return match events::decision_bound(&st, k, base, u64::MAX) {
            Ok(b) => Ok((b, named)),
            Err(h) => Err(hold_refusal(
                &crate::strings::t("accept.pick.hold_what", &[]),
                k,
                &h,
            )),
        };
    }
    let mid = st
        .ck_fix
        .as_ref()
        .is_some_and(|f| f.checkpoint == k && !matches!(f.phase.as_str(), "parked" | "low"));
    let bound = if mid {
        events::decision_bound_mid_fix(&st, k, base, u64::MAX)
    } else {
        events::decision_bound(&st, k, base, u64::MAX)
    };
    match bound {
        Ok(b) => Ok((b, named)),
        Err(h) => Err(hold_refusal(
            &crate::strings::t(
                if fate_name == "declined" {
                    "findings_message.hold.what.declined"
                } else {
                    "findings_message.hold.what.accepted"
                },
                &[],
            ),
            k,
            &h,
        )),
    }
}

/// The refusal of a human decision on a checkpoint finding or of a review release while a checkpoint fix
/// is at work: the human is not asked until it ends or parks.
pub(crate) fn hold_refusal(what: &str, k: &str, h: &events::Hold) -> crate::refusal::Fail {
    let hk = h.checkpoint();
    let ends = match h {
        events::Hold::Sync { .. } => {
            strings::t("sweep_core.ckreview.hold_refusal.6", &[("hk", hk)])
        }
        events::Hold::Fix { .. } => strings::t("sweep_core.ckreview.hold_refusal.7", &[("hk", hk)]),
        events::Hold::Question { id, .. } => strings::t(
            "sweep_core.ckreview.hold_refusal.8",
            &[("id", &id.to_string())],
        ),
        events::Hold::Marked { .. } => {
            strings::t("sweep_core.ckreview.hold_refusal.9", &[]).to_string()
        }
        events::Hold::Wave { .. } => {
            strings::t("sweep_core.ckreview.hold_refusal.10", &[]).to_string()
        }
        events::Hold::Run { gate, .. } => match gate {
            events::RunHold::Open { .. } => {
                strings::t("sweep_core.ckreview.hold_refusal.11", &[]).to_string()
            }
            events::RunHold::NotOpen { .. } => {
                strings::t("sweep_core.ckreview.hold_refusal.12", &[]).to_string()
            }
        },
        events::Hold::Budget { .. } => {
            strings::t("sweep_core.ckreview.hold_refusal.13", &[]).to_string()
        }
    };
    refuse(
        strings::t(
            "sweep_core.ckreview.hold_refusal.1",
            &[("what", what), ("k", k)],
        ),
        strings::t(
            "sweep_core.ckreview.hold_refusal.2",
            &[("k", k), ("because", &h.because().to_string())],
        ),
        &[
            &strings::t("sweep_core.ckreview.hold_refusal.3", &[]),
            &strings::t(
                "sweep_core.ckreview.hold_refusal.4",
                &[("ends", &ends.to_string())],
            ),
        ],
        strings::t("sweep_core.ckreview.hold_refusal.5", &[]),
    )
}

/// The ids of a fix's review findings a spec names: `<K>-FF-<round>.<number>` separated by commas, or `low` while
/// the fix waits in phase `low`. None when the spec names findings of the checkpoint's own review. A spec that
/// mixes the two kinds is a refusal.
fn fix_ids(st: &State, k: &str, spec: &str) -> Option<R<Vec<String>>> {
    let words: Vec<&str> = spec
        .split(',')
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .collect();
    let fix_word = |w: &str| crate::ckfix::is_fix_id(w);
    let waiting = st
        .ck_fix
        .as_ref()
        .filter(|f| f.checkpoint == k && f.phase == "low");
    let any_fix = words.iter().any(|w| fix_word(w));
    if let (Some(f), true) = (waiting, words == ["low"]) {
        let ids: Vec<String> = crate::ckfix::open_ids(f)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        return Some(Ok(ids));
    }
    if !any_fix {
        return None;
    }
    if words.iter().any(|w| !fix_word(w)) {
        return Some(Err(refuse_owned(
            crate::strings::t("accept.fix.what", &[("k", k)]),
            crate::strings::t("accept.fix.mixed", &[]),
            vec![crate::strings::t("accept.fix.mixed.step", &[("k", k)])],
            crate::strings::t("accept.fix.check", &[("k", k)]),
        )));
    }
    Some(Ok(words
        .iter()
        .map(|w| crate::ckfix::full_id(k, w))
        .collect()))
}

/// `bf checkpoint finding <K> --accept <ids> --quote ...` or `--decline <ids> --reason ... --quote ...`: the
/// human ends findings in their own words. A decline needs a reason; an accept needs a reason, a follow-up
/// or both (D-205), kept in the event's `reason`, led by `follow-up <ID>: ` when a follow-up is named.
pub fn settle(
    p: &Project,
    k: &str,
    spec: &str,
    fate_name: &str,
    reason: &str,
    follow_up: &str,
    quote: &str,
) -> R<Value> {
    let _lock = crate::lock::engine(p, &strings::t("sweep_core.ckreview.settle.5", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if fate_name == "declined" && reason.trim().is_empty() {
        return Err(refuse(
            strings::t("sweep_core.ckreview.settle.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.settle.2", &[]),
            &[&strings::t("sweep_core.ckreview.settle.3", &[])],
            strings::t("sweep_core.ckreview.settle.4", &[]),
        ));
    }
    // The findings of a fix's review have ids of their own, `<K>-FF-<round>.<number>` (R-71).
    if let Some(ids) = fix_ids(&st, k, spec) {
        if fate_name != "accepted" {
            return Err(refuse_owned(
                crate::strings::t("accept.fix.what", &[("k", k)]),
                crate::strings::t("accept.fix.only_accept", &[]),
                vec![crate::strings::t(
                    "accept.fix.only_accept.step",
                    &[("k", k)],
                )],
                crate::strings::t("accept.fix.check", &[("k", k)]),
            ));
        }
        let ids = ids?;
        let why = crate::unitaccept::why::read(
            p,
            &strings::t("accept_why.form.checkpoint", &[]),
            reason,
            follow_up,
        )?;
        return crate::accept::settle_fix(p, k, &ids, quote, &why.stored());
    }
    let picked = pick_findings(p, &st, k, spec)?;
    // What the human gave with an accept, checked before anything is written.
    let reason = if fate_name == "accepted" {
        crate::unitaccept::why::read(
            p,
            &strings::t("accept_why.form.checkpoint", &[]),
            reason,
            follow_up,
        )?
        .stored()
    } else {
        reason.to_string()
    };
    let pairs: Vec<(u32, u32)> = picked.iter().map(|x| (x.0, x.1 as u32)).collect();
    let base = events::put_to_human_seq(&st, k, &pairs);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    // R-57: while a fix of the checkpoint is at work, the human may still decide one finding; the fix is no
    // hold then, every other hold stays.
    let mid = st
        .ck_fix
        .as_ref()
        .is_some_and(|f| f.checkpoint == k && !matches!(f.phase.as_str(), "parked" | "low"));
    // A fix that waits for the human (parked, or in its low step) is open too: a finding it was opened for that
    // the human decides leaves it the same way (R-57). The bound it has stays, the words after the park, so the
    // event carries no `mid_fix` mark and the replay reads the phase instead.
    let waiting = st
        .ck_fix
        .as_ref()
        .is_some_and(|f| f.checkpoint == k && matches!(f.phase.as_str(), "parked" | "low"));
    let bound = match if mid {
        events::decision_bound_mid_fix(&st, k, base, u64::MAX)
    } else {
        events::decision_bound(&st, k, base, u64::MAX)
    } {
        Ok(b) => b,
        Err(h) => {
            return Err(hold_refusal(
                &crate::strings::t(
                    if fate_name == "declined" {
                        "findings_message.hold.what.declined"
                    } else {
                        "findings_message.hold.what.accepted"
                    },
                    &[],
                ),
                k,
                &h,
            ))
        }
    };
    // The ids the words are read as are the ones this settles; every other finding of the
    // checkpoint's reviews is one the message may not name instead.
    let read_as: Vec<String> = picked.iter().map(|(r, i, _)| format!("r{r}.{i}")).collect();
    let every: Vec<String> = rounds(p, k)?
        .iter()
        .flat_map(|r| (1..=r.findings.len()).map(move |i| format!("r{}.{i}", r.round)))
        .collect();
    let (turn, _) = crate::decisions::decide_turn_in(
        p,
        &st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Finding,
        quote,
        crate::decisions::Judging::for_ids(&read_as, every),
    )?;
    let ids: Vec<Value> = picked
        .iter()
        .map(|(r, i, _)| json!({"round": r, "index": i}))
        .collect();
    let mut data = json!({"checkpoint": k, "ids": ids, "fate": fate_name, "reason": reason.trim(),
               "turn": turn, "quote": quote.trim(),
               "read_as": crate::decisions::read_as_stored(&read_as)});
    let mut items: Vec<(String, Value)> = Vec::new();
    let (ends, goes_on, spent) = fix_leave_data(p, &st, &pairs, fate_name, mid, waiting, &mut data);
    items.push(("checkpoint.finding.settle".to_string(), data));
    if ends {
        let pl = plan::load(p)?;
        let f = st.ck_fix.clone().unwrap_or_default();
        items.push(crate::ckfix::empty_done(p, &pl, &f)?);
    }
    events::append_many(p, items)?;
    crate::ckaudit::receipt_on_decisions(p, k)?;
    let mut v = json!({"checkpoint": k, "settled": picked.len(), "fate": fate_name});
    if fate_name == "accepted" {
        // What the human gave, shown beside the outcome (R-109).
        let (given, follow_up) = crate::unitaccept::why::split(&reason);
        v["reason"] = json!(given);
        v["follow_up"] = json!(follow_up);
    }
    fix_leave_reply(p, &st, k, mid, waiting, ends, goes_on, spent, &mut v)?;
    p.write_guard()?;
    Ok(v)
}

/// The fix of `k` and where the human's decision of a finding meets it (R-57): `mid` while it is at work (a
/// decided finding leaves it), `waiting` while it is parked or in its low step (it leaves it too, and the fix
/// stays where it is).
pub(crate) fn fix_state(st: &State, k: &str) -> (bool, bool) {
    let open = st.ck_fix.as_ref().filter(|f| f.checkpoint == k);
    let waits = |f: &crate::events::CkFixOpen| matches!(f.phase.as_str(), "parked" | "low");
    (open.is_some_and(|f| !waits(f)), open.is_some_and(waits))
}

/// What a finding the human decided does to the open fix, written into the event `data`: whether the fix had
/// commits, and as the result (the fix has no work left and ends, goes on to its review, is spent while parked).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fix_leave_data(
    p: &Project,
    st: &State,
    pairs: &[(u32, u32)],
    fate_name: &str,
    mid: bool,
    waiting: bool,
    data: &mut Value,
) -> (bool, bool, bool) {
    let (mut ends, mut goes_on, mut spent) = (false, false, false);
    if mid {
        let f = st.ck_fix.clone().unwrap_or_default();
        let had = crate::ckfix::has_commits(p, &f);
        data["mid_fix"] = json!(true);
        data["had_commits"] = json!(had);
        let mut o = f.clone();
        let last = crate::ckfix::decide_in(&mut o, pairs, fate_name, had, 0);
        ends = last && !had;
        goes_on = last && had;
    } else if waiting {
        let f = st.ck_fix.clone().unwrap_or_default();
        let had = crate::ckfix::has_commits(p, &f);
        data["had_commits"] = json!(had);
        let mut o = f.clone();
        crate::ckfix::decide_in(&mut o, pairs, fate_name, had, 0);
        spent = crate::ckfix::none_left(&o);
    }
    (ends, goes_on, spent)
}

/// The fix part of the reply to a decision, after the event is written.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fix_leave_reply(
    p: &Project,
    st: &State,
    k: &str,
    mid: bool,
    waiting: bool,
    ends: bool,
    goes_on: bool,
    spent: bool,
    v: &mut Value,
) -> R<()> {
    if mid {
        crate::ckfix::write_overlay(p)?;
        v["fix_open"] = json!(!ends);
        if ends {
            v["fix_ended"] = json!(true);
            v["phase"] = json!("done");
        } else if goes_on {
            let note = run::write_brief(p, k, "reviewer");
            v["phase"] = json!("review");
            if let Some(n) = note {
                v["brief_note"] = json!(n);
            }
        } else {
            v["phase"] = json!(st
                .ck_fix
                .as_ref()
                .map(|f| f.phase.clone())
                .unwrap_or_default());
        }
    } else if waiting {
        // The fix stays where it is until the human releases it; with no work left in it, only the release.
        v["fix_open"] = json!(true);
        v["phase"] = json!(st
            .ck_fix
            .as_ref()
            .map(|f| f.phase.clone())
            .unwrap_or_default());
        if spent {
            v["message"] = json!(crate::strings::t(
                "ck_fix_rounds.parked.all_decided",
                &[
                    ("k", k),
                    (
                        "release",
                        &crate::strings::t("ck_fix_rounds.parked.release", &[("k", k)])
                    ),
                ],
            ));
        }
    }
    Ok(())
}

/// The judge's accept of findings of the checkpoint's own review (R-75, D-98): the path of `settle` with no
/// human turn. Each pick is (round, number inside the round, the judge's reason); one
/// `checkpoint.finding.settle` is written for each, by `judge`, citing the verdict's log position. The
/// caller holds the engine lock and has checked the verdict.
pub fn settle_judged(
    p: &Project,
    k: &str,
    picks: &[(u32, usize, String)],
    judge_seq: u64,
) -> R<()> {
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let pairs: Vec<(u32, u32)> = picks.iter().map(|x| (x.0, x.1 as u32)).collect();
    let base = events::put_to_human_seq(&st, k, &pairs);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if let Err(h) = events::decision_bound(&st, k, base, u64::MAX) {
        return Err(hold_refusal(
            &crate::strings::t("accept.fix.hold_what", &[]),
            k,
            &h,
        ));
    }
    for (round, index, reason) in picks {
        events::append(
            p,
            "checkpoint.finding.settle",
            json!({"checkpoint": k, "ids": [{"round": round, "index": index}], "fate": "accepted",
                   "reason": reason.trim(), "by": crate::judge::findings::BY, "judge_seq": judge_seq}),
        )?;
    }
    crate::ckaudit::receipt_on_decisions(p, k)?;
    p.write_guard()?;
    Ok(())
}

/// The human's words on an earlier fix of these very findings that was aborted: the turn and the quote the fix
/// was opened with, when that fix named every finding in `pairs`.
fn earlier_words(st: &State, k: &str, pairs: &[(u32, u32)]) -> Option<(u64, String, Option<u64>)> {
    // Only the latest counted opening of these findings, aborted since, gives its words again.
    events::reusable_pick(st, k, pairs).map(|(seq, c)| (c.1, c.2.clone(), Some(seq)))
}

/// Who sends findings to a fix: the human with their words, or the judge with the log position of its
/// verdict while the human is absent.
enum Sender<'a> {
    Human(&'a str),
    Judge(u64),
}

/// Findings the human (or the judge's `fix`) sends to the open fix of `k` while it waits for them (phase
/// `low` or parked): they join the fix, which goes back to work with its rounds and attempts kept (R-79).
fn add_to_fix(
    p: &Project,
    k: &str,
    f: crate::events::CkFixOpen,
    rp: Vec<(u32, usize, Value)>,
    fp: Vec<(String, Value)>,
    by: Sender,
) -> R<Value> {
    for (r, i, _) in &rp {
        if f.origin_ids.contains(&(*r, *i as u32))
            || f.added.iter().any(|a| a.0 == format!("r{r}.{i}"))
        {
            return Err(refuse_owned(
                strings::t("sweep_core.ckreview.add_to_fix.1", &[("k", k)]),
                crate::strings::t("fix_add.pick.already", &[("word", &format!("r{r}.{i}"))]),
                vec![crate::strings::t("fix_add.pick.step", &[])],
                strings::t("sweep_core.ckreview.add_to_fix.3", &[]).to_string(),
            ));
        }
    }
    let pairs: Vec<(u32, u32)> = rp.iter().map(|x| (x.0, x.1 as u32)).collect();
    let st = events::require_chain(p)?;
    let mut base = events::put_to_human_seq(&st, k, &pairs);
    for (id, _) in &fp {
        let round = crate::ckfix::resolve(&f, id).map(|x| x.0).unwrap_or(0);
        for (r, q) in &f.round_seqs {
            if *r == round {
                base = base.max(*q);
            }
        }
    }
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    let bound = match events::decision_bound(&st, k, base, u64::MAX) {
        Ok(b) => b,
        Err(h) => {
            return Err(hold_refusal(
                &crate::strings::t("fix_add.hold_what", &[]),
                k,
                &h,
            ))
        }
    };
    let who = match by {
        Sender::Human(quote) => {
            let (turn, _) = crate::decisions::decide_turn(
                p,
                &st,
                bound,
                events::Decide::Approve,
                crate::decisions::Kind::Fix,
                quote,
            )?;
            json!({"turn": turn, "quote": quote.trim()})
        }
        Sender::Judge(seq) => json!({"by": crate::judge::findings::BY, "judge_seq": seq}),
    };
    let names: Vec<String> = rp
        .iter()
        .map(|x| format!("r{}.{}", x.0, x.1))
        .chain(fp.iter().map(|x| x.0.clone()))
        .collect();
    let mut ev = json!({"checkpoint": k, "ids": names,
               "finding_ids": pairs.iter().map(|(r, i)| json!({"round": r, "index": i})).collect::<Vec<_>>(),
               "fix_findings": fp.iter().map(|(id, v)| json!({"id": id, "finding": v})).collect::<Vec<_>>()});
    for (key, v) in who.as_object().into_iter().flatten() {
        ev[key] = v.clone();
    }
    events::append(p, "checkpoint.fix.add", ev)?;
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    Ok(
        json!({"checkpoint": k, "phase": "fix", "fix_added": true, "findings": names,
              "message": crate::strings::t("fix_add.added", &[("k", k), ("ids", &names.join(", "))])}),
    )
}

/// `bf checkpoint finding <K> --fix-findings <ids>`: findings picked to be fixed open the checkpoint fix.
pub fn fix_chosen(p: &Project, k: &str, spec: &str, quote: &str) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t("sweep_core.ckreview.fix_chosen.8", &[("k", k)]),
    )?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if parked(p, &st, k)? {
        return Err(refuse(
            strings::t("sweep_core.ckreview.fix_chosen.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.fix_chosen.2", &[]),
            &[&strings::t("sweep_core.ckreview.fix_chosen.3", &[("k", k)])],
            strings::t("sweep_core.ckreview.fix_chosen.4", &[]),
        ));
    }
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) {
        if !matches!(f.phase.as_str(), "low" | "parked") {
            if let Err(h) = events::decision_bound(&st, k, 0, u64::MAX) {
                return Err(hold_refusal(
                    &crate::strings::t("fix_add.hold_what", &[]),
                    k,
                    &h,
                ));
            }
            return Err(refuse_owned(
                strings::t("sweep_core.ckreview.fix_chosen.1", &[("k", k)]),
                crate::strings::t("fix_add.work.because", &[("k", k), ("phase", &f.phase)]),
                vec![crate::strings::t("fix_add.work.step", &[("k", k)])],
                crate::strings::t("fix_add.work.check", &[]),
            ));
        }
        let (rp, fp) = pick_all(p, &st, k, spec)?;
        return add_to_fix(p, k, f.clone(), rp, fp, Sender::Human(quote));
    }
    let picked = pick_findings(p, &st, k, spec)?;
    let human: Option<(u64, String, Option<u64>)> = if picked.iter().any(|x| blocking(&x.2)) {
        let pairs: Vec<(u32, u32)> = picked.iter().map(|x| (x.0, x.1 as u32)).collect();
        if quote.trim().is_empty() {
            // A fix reopened after an abort for the same findings keeps the human's earlier words (R-71).
            // The same holds a pick meets: the human is not asked while a fix, a sync or a mark is at work.
            let base = events::put_to_human_seq(&st, k, &pairs);
            run::observe_holds(p)?;
            let st = events::require_chain(p)?;
            if let Err(h) = events::decision_bound(&st, k, base, u64::MAX) {
                return Err(hold_refusal(
                    &crate::strings::t("accept.pick.hold_what", &[]),
                    k,
                    &h,
                ));
            }
            match earlier_words(&st, k, &pairs) {
                Some(w) => Some(w),
                None => {
                    return Err(refuse_owned(
                        crate::strings::t("accept.pick.what", &[("k", k)]),
                        crate::strings::t("accept.pick.because", &[]),
                        vec![crate::strings::t("accept.pick.step", &[])],
                        crate::strings::t("accept.pick.check", &[]),
                    ));
                }
            }
        } else {
            let base = events::put_to_human_seq(&st, k, &pairs);
            run::observe_holds(p)?;
            let st = events::require_chain(p)?;
            let bound = match events::decision_bound(&st, k, base, u64::MAX) {
                Ok(b) => b,
                Err(h) => {
                    return Err(hold_refusal(
                        &crate::strings::t("accept.pick.hold_what", &[]),
                        k,
                        &h,
                    ))
                }
            };
            Some((
                crate::decisions::decide_turn(
                    p,
                    &st,
                    bound,
                    events::Decide::Approve,
                    crate::decisions::Kind::Fix,
                    quote,
                )?
                .0,
                quote.trim().to_string(),
                None,
            ))
        }
    } else {
        None
    };
    let pl = plan::load(p)?;
    if st.ck_fix.is_some() || st.sync_open.is_some() {
        return Err(refuse(
            strings::t("sweep_core.ckreview.fix_chosen.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.fix_chosen.5", &[]),
            &[&strings::t("sweep_core.ckreview.fix_chosen.6", &[])],
            strings::t("sweep_core.ckreview.fix_chosen.7", &[]),
        ));
    }
    let content = cp_content(p, k)?;
    let ids: Vec<(u32, u32)> = picked.iter().map(|x| (x.0, x.1 as u32)).collect();
    let named: Vec<String> = ids.iter().map(|(r, i)| format!("r{r}.{i}")).collect();
    crate::ckfix::open_chosen(
        p,
        &pl,
        k,
        picked.into_iter().map(|x| x.2).collect(),
        ids,
        &content,
        human.as_ref().map(|(t, q, e)| (*t, q.as_str(), *e)),
        match &human {
            Some((_, _, Some(_))) => "reopen",
            Some(_) => "pick",
            None => "low",
        },
        None,
    )?;
    Ok(json!({"checkpoint": k, "phase": "fix", "fix_opened": true, "findings": named}))
}

/// The judge's `fix` while the human is absent (R-75): the findings it picked join the open fix of `k` when
/// that waits for them, or open a fix as the human's `--fix-findings` would, with no human turn. The caller
/// holds the engine lock and has written the verdict at `judge_seq`.
pub fn fix_judged(p: &Project, k: &str, ids: &[String], judge_seq: u64) -> R<Value> {
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let spec = ids.join(",");
    let what = crate::strings::t("judge_findings.fix.what", &[("subject", k)]);
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) {
        if !matches!(f.phase.as_str(), "low" | "parked") {
            return Err(refuse_owned(
                what,
                crate::strings::t("fix_add.work.because", &[("k", k), ("phase", &f.phase)]),
                vec![crate::strings::t("fix_add.work.step", &[("k", k)])],
                crate::strings::t("fix_add.work.check", &[]),
            ));
        }
        let (rp, fp) = pick_all(p, &st, k, &spec)?;
        return add_to_fix(p, k, f.clone(), rp, fp, Sender::Judge(judge_seq));
    }
    let picked = pick_findings(p, &st, k, &spec)?;
    let pairs: Vec<(u32, u32)> = picked.iter().map(|x| (x.0, x.1 as u32)).collect();
    let base = events::put_to_human_seq(&st, k, &pairs);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if let Err(h) = events::decision_bound(&st, k, base, u64::MAX) {
        return Err(hold_refusal(&what, k, &h));
    }
    if st.ck_fix.is_some() || st.sync_open.is_some() {
        return Err(refuse(
            what,
            crate::strings::t("sweep_core.join.fix_open.1", &[]),
            &[&crate::strings::t("sweep_core.join.fix_open.2", &[])],
            crate::strings::t("sweep_core.join.fix_open.3", &[]),
        ));
    }
    let pl = plan::load(p)?;
    let content = cp_content(p, k)?;
    let named: Vec<String> = pairs.iter().map(|(r, i)| format!("r{r}.{i}")).collect();
    crate::ckfix::open_judged(
        p,
        &pl,
        k,
        picked.into_iter().map(|x| x.2).collect(),
        pairs,
        &content,
        judge_seq,
    )?;
    Ok(json!({"checkpoint": k, "phase": "fix", "fix_opened": true, "findings": named}))
}

/// `bf checkpoint review <K> --release --quote ...`: only the human releases a parked checkpoint, in their
/// own words. The reviews had so far stop counting, and the open high and medium findings go to a fix.
pub fn release(p: &Project, k: &str, quote: &str) -> R<Value> {
    let _lock = crate::lock::engine(p, &strings::t("sweep_core.ckreview.release.6", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if !parked(p, &st, k)? {
        return Err(refuse(
            strings::t("sweep_core.ckreview.release.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.release.2", &[]),
            &[&strings::t("sweep_core.ckreview.release.3", &[])],
            strings::t("sweep_core.ckreview.release.4", &[]),
        ));
    }
    let rs = rounds(p, k)?;
    let Some(last) = rs
        .iter()
        .rev()
        .find(|r| r.source.is_empty() && reported(r))
        .cloned()
    else {
        return Err(refuse(
            strings::t("sweep_core.ckreview.release.1", &[("k", k)]),
            strings::t("sweep_core.ckreview.release.5", &[]),
            &[&strings::t("sweep_core.ckreview.release.4", &[])],
            strings::t("sweep_core.ckreview.release.4", &[]),
        ));
    };
    let base = events::round_report_seq(&st, k, last.round);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    let bound = match events::decision_bound(&st, k, base, u64::MAX) {
        Ok(b) => b,
        Err(h) => {
            return Err(hold_refusal(
                &strings::t("sweep_core.ckreview.release.7", &[]),
                k,
                &h,
            ))
        }
    };
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    let pl = plan::load(p)?;
    let held = open_blocking_only(&st, k, &rs);
    let ids: Vec<(u32, u32)> = held.iter().map(|x| (x.0, x.1 as u32)).collect();
    let open: Vec<Value> = held.into_iter().map(|x| x.2).collect();
    let content = cp_content(p, k)?;
    crate::ckfix::open_chosen(
        p,
        &pl,
        k,
        open,
        ids,
        &content,
        None,
        "release",
        Some((
            "checkpoint.review.release",
            json!({"checkpoint": k, "after_round": last.round, "turn": turn, "quote": quote.trim()}),
        )),
    )?;
    // The fix counts only once this release follows its opening, so its files go to the guard now: the
    // overlay written while the fix opened saw no fix yet and was removed.
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "released": true, "fix_opened": true}))
}

/// The judge's `release` of a parked checkpoint review while the human is absent (R-75): as the human's
/// release, with the verdict's log position instead of a turn. The caller holds the engine lock.
pub fn release_judged(p: &Project, k: &str, judge_seq: u64) -> R<Value> {
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let what = crate::strings::t("sweep_core.join.release_review.1", &[("k", k)]);
    if !parked(p, &st, k)? {
        return Err(refuse(
            what,
            crate::strings::t("sweep_core.join.release_review.2", &[]),
            &[&crate::strings::t("sweep_core.join.release_review.3", &[])],
            crate::strings::t("sweep_core.join.release_review.4", &[]),
        ));
    }
    let rs = rounds(p, k)?;
    let Some(last) = rs
        .iter()
        .rev()
        .find(|r| r.source.is_empty() && reported(r))
        .cloned()
    else {
        return Err(refuse(
            what,
            crate::strings::t("sweep_core.join.release_review.5", &[]),
            &[&crate::strings::t("sweep_core.join.release_review.4", &[])],
            crate::strings::t("sweep_core.join.release_review.4", &[]),
        ));
    };
    let base = events::round_report_seq(&st, k, last.round);
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if let Err(h) = events::decision_bound(&st, k, base, u64::MAX) {
        return Err(hold_refusal(
            &crate::strings::t("sweep_core.join.release_review.6", &[]),
            k,
            &h,
        ));
    }
    let pl = plan::load(p)?;
    let held = open_blocking_only(&st, k, &rs);
    let ids: Vec<(u32, u32)> = held.iter().map(|x| (x.0, x.1 as u32)).collect();
    let open: Vec<Value> = held.into_iter().map(|x| x.2).collect();
    let content = cp_content(p, k)?;
    crate::ckfix::open_chosen(p, &pl, k, open, ids, &content, None, "release", None)?;
    events::append(
        p,
        "checkpoint.review.release",
        json!({"checkpoint": k, "after_round": last.round, "by": crate::judge::findings::BY,
               "judge_seq": judge_seq}),
    )?;
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "released": true, "fix_opened": true}))
}

/// `bf checkpoint review <K> --abort --quote ...`: the human ends the open round of a checkpoint in their own
/// words. The round is recorded void, as a stale round is, so it counts as no review and no longer holds
/// landing back.
pub fn abort(p: &Project, k: &str, quote: &str) -> R<Value> {
    let what = strings::t("sweep_core.ckreview.abort.1", &[("k", k)]);
    let _lock = crate::lock::engine(p, &what)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if st.closed.contains_key(k) {
        return Err(refuse_owned(
            what,
            crate::strings::t("ckreview.abort.closed.why", &[("k", k)]),
            vec![crate::strings::t("ckreview.abort.closed.step", &[])],
            crate::strings::t("ckreview.abort.check", &[("k", k)]),
        ));
    }
    let rs = rounds(p, k)?;
    let Some(open) = open_round(&rs, "").cloned() else {
        return Err(refuse_owned(
            what,
            crate::strings::t("ckreview.abort.none.why", &[("k", k)]),
            vec![crate::strings::t("ckreview.abort.none.step", &[])],
            crate::strings::t("ckreview.abort.check", &[("k", k)]),
        ));
    };
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        st.ck_end_seq,
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    events::append(
        p,
        "checkpoint.review.done",
        json!({"checkpoint": k, "round": open.round, "content": open.content, "result": "void", "findings": [],
               "aborted_by_human": true, "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "round": open.round, "aborted": true}))
}

#[cfg(test)]
mod reason_tests {
    use super::*;

    #[test]
    fn the_reason_names_a_fix_by_its_log_event_and_counts_only_amendments_of_the_checkpoint() {
        let units = vec!["U-1".to_string()];
        let ev = vec![
            json!({"seq": 5, "kind": "checkpoint.fix.done", "checkpoint": "K-1"}),
            json!({"seq": 6, "kind": "amend.approve", "reopen_units": ["U-9"], "reopen_checkpoints": []}),
        ];
        let r = reason_from(&ev, &units, "K-1", 1);
        assert!(r.contains('5'), "{r}");
        assert!(
            !r.contains(&crate::strings::t("ck_recovery.reason.amend", &[])),
            "{r}"
        );
        let ev = vec![json!({"seq": 6, "kind": "amend.approve", "reopen_units": ["U-1"]})];
        let r = reason_from(&ev, &units, "K-1", 1);
        assert_eq!(r, crate::strings::t("ck_recovery.reason.amend", &[]));
    }
}
