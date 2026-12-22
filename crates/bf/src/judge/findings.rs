//! The judge's accept of low and medium findings while the run's human-absent flag is on (R-75, D-98, TH-19).
//!
//! Where a review waits for the human's accept, the judge may accept a finding of level low or medium, never
//! a high or critical one. The judge reads the findings from the engine (`--list`), reports one verdict for
//! each (`accept`, `fix` or `keep`) through the guard's pass and the fixed role file, and the engine settles each
//! accept through the path the human's own accept takes, with `by = "judge"`, and opens or joins a fix for
//! each `fix` as the human's `--fix-findings` would. The events and their replay:
//! `finding.judge.token`, `finding.judge`, `finding.judge.failed` and `finding.judge.seen`. On replay an accept
//! of the judge counts only with its verdict, its token and the flag on at the verdict.

use super::{
    agent_type, read_verdict_text, role_file_problem, Pass, AGENT_TYPE, PASS_FILE, PASS_SECS,
};
use crate::events::{self, decision_turn_ok, Decide, State};
use crate::refusal::{refuse_owned, Fail, R};
use crate::store::{s, str_list, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The word an accept of the judge carries in the log.
pub const BY: &str = "judge";

/// The commands a verdict is given by, as the pass names them.
pub const CMD_CHECKPOINT: &str = "checkpoint finding";
pub const CMD_UNIT: &str = "unit accept";

/// A token of the judge for a review, as the replay of its event holds it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TokenSt {
    pub subject: String,
    /// The findings it covers.
    pub ids: Vec<String>,
    /// A verdict or a failure ended the turn.
    pub used: bool,
}

/// A verdict of the judge that the replay took.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VerdictSt {
    pub subject: String,
    pub token_seq: u64,
    pub model: String,
    /// Finding -> (the level the verdict filed it at, the judge's reason), for each `accept`.
    pub accepts: BTreeMap<String, (String, String)>,
    /// The accepts that a settle already used.
    pub settled: BTreeSet<String>,
    /// Finding -> (level, reason), for each `fix`.
    pub fixes: BTreeMap<String, (String, String)>,
    /// The fixes that an opening or an add already used.
    pub fix_used: BTreeSet<String>,
    /// The findings the verdict kept for the human.
    pub keeps: BTreeSet<String>,
}

/// An accept of the judge that the human has not yet said they saw.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Unseen {
    pub subject: String,
    /// `accept` or `fix`.
    pub verdict: String,
    pub finding: String,
    pub level: String,
    pub reason: String,
    pub model: String,
    /// The log position of the verdict, and of the settle that counted.
    pub judge_seq: u64,
    pub seq: u64,
}

/// What the replay keeps of the judge's turns on findings.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Judged {
    pub tokens: BTreeMap<u64, TokenSt>,
    pub verdicts: BTreeMap<u64, VerdictSt>,
    /// (subject, finding) that a verdict or a failed turn named: no second token covers it.
    pub named: BTreeSet<(String, String)>,
    pub unseen: Vec<Unseen>,
}

fn rank(level: &str) -> u8 {
    match level {
        "critical" => 4,
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

/// The higher of two levels; a level this engine does not know counts as the lowest.
pub fn higher(a: &str, b: &str) -> String {
    if rank(b) > rank(a) {
        b.to_string()
    } else {
        a.to_string()
    }
}

/// Whether the judge may accept a finding of this level.
pub fn judgeable(level: &str) -> bool {
    matches!(level, "low" | "medium")
}

fn is_subject(id: &str) -> bool {
    matches!(
        crate::schema::parse_id(id).map(|x| x.0),
        Some("K") | Some("U")
    )
}

/// Whether `id` names a checkpoint or a unit: the subjects the judge's findings turn is for.
pub fn is_findings_subject(id: &str) -> bool {
    is_subject(id)
}

fn ignore(st: &mut State, key: &str, seq: u64) {
    st.ignored.push(t(key, &[("seq", &seq.to_string())]));
}

// ---- what waits ----

/// A finding that waits for the human's accept, with its level.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Waiting {
    /// `r<round>.<number>` of a checkpoint review, `<K>-FF-<round>.<number>` of a fix's review, or a unit's finding ID.
    pub id: String,
    pub level: String,
    pub round: u32,
    pub finding: Value,
}

/// The level that counts for a unit's finding (D-98): the higher of the level its report event kept and the
/// record's severity. Empty when the log kept none (a report written before the levels), so the finding is
/// never in a token.
pub fn level(p: &Project, st: &State, unit: &str, id: &str) -> String {
    let Some(logged) = st.units.get(unit).and_then(|u| u.finding_levels.get(id)) else {
        return String::new();
    };
    let rec = p
        .get_record(id)
        .ok()
        .flatten()
        .map(|r| s(&r, "severity").to_string())
        .unwrap_or_default();
    higher(logged, &rec)
}

/// The open findings of `subject` (a checkpoint or a unit) that wait for the human's accept, each with its
/// level. For a checkpoint these are the findings of the low step of its review or of its fix's review, the
/// open findings of a parked checkpoint review or a parked fix review, and an open finding while no fix is
/// open. For a unit they are the open findings of a review that is parked or used its rounds. A design review
/// has none.
pub fn waiting(p: &Project, st: &State, subject: &str) -> R<Vec<Waiting>> {
    match crate::schema::parse_id(subject).map(|x| x.0) {
        Some("K") => checkpoint_waiting(p, st, subject),
        Some("U") => Ok(unit_waiting(p, st, subject)),
        _ => Ok(vec![]),
    }
}

fn checkpoint_waiting(p: &Project, st: &State, k: &str) -> R<Vec<Waiting>> {
    if st.closed.contains_key(k) {
        return Ok(vec![]);
    }
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) {
        // The fix's own review: its low step or its park, never while the fix is at work.
        if !f.parked_in_review || !matches!(f.phase.as_str(), "low" | "parked") {
            return Ok(vec![]);
        }
        return Ok(crate::ckfix::open_ids(f)
            .into_iter()
            .map(|(id, x)| Waiting {
                round: crate::ckfix::id_round(&id),
                level: s(&x, "severity").to_string(),
                id,
                finding: x,
            })
            .collect());
    }
    // No fix is open: the human is not asked while a sync, a mark or a question holds the checkpoint.
    if st.sync_open.is_some() || events::decision_bound(st, k, 0, u64::MAX).is_err() {
        return Ok(vec![]);
    }
    let rs = crate::ckreview::rounds(p, k)?;
    if crate::ckreview::open_round(&rs, "").is_some() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for r in rs.iter().filter(|r| {
        crate::ckreview::reported(r)
            && !crate::ckreview::is_human(&r.source)
            && !rs
                .iter()
                .any(|l| l.round > r.round && crate::ckreview::reported(l) && l.supersedes)
    }) {
        for (i, f) in crate::ckreview::open_findings(st, k, r) {
            out.push(Waiting {
                id: format!("r{}.{}", r.round, i),
                level: s(f, "severity").to_string(),
                round: r.round,
                finding: f.clone(),
            });
        }
    }
    Ok(out)
}

fn unit_waiting(p: &Project, st: &State, unit: &str) -> Vec<Waiting> {
    let Some(u) = st.units.get(unit) else {
        return vec![];
    };
    if u.state != "parked" || !u.parked_in_review {
        return vec![];
    }
    u.open_findings
        .iter()
        .map(|id| Waiting {
            id: id.clone(),
            level: level(p, st, unit, id),
            round: u.finding_rounds.get(id).copied().unwrap_or(0),
            finding: p.get_record(id).ok().flatten().unwrap_or_else(|| json!({})),
        })
        .collect()
}

/// The accepts of the judge that the human has not yet seen, as data for `bf status` and the run page.
pub fn unseen_json(st: &State) -> Vec<Value> {
    st.judged_findings
        .unseen
        .iter()
        .map(|u| {
            json!({"subject": u.subject, "finding": u.finding, "level": u.level,
            "verdict": if u.verdict.is_empty() { "accept" } else { u.verdict.as_str() },
            "reason": u.reason, "model": u.model})
        })
        .collect()
}

/// The directives of the judge's turn on findings (R-75 acceptance 1): for each checkpoint or unit whose
/// review waits for the human's accept and holds an open low or medium finding that no judge turn named,
/// `judge-findings` for the conductor, while the run's flag and the policy's `judge_findings` are on. A turn
/// with an open token is listed as waiting, never started twice. The human's step stays listed beside it.
pub fn directives(
    p: &Project,
    st: &State,
    pl: &crate::plan::Plan,
    out: &mut Vec<Value>,
    waiting: &mut Vec<String>,
) -> R<()> {
    if !crate::absent::is_on(st) || !p.policy.absent.judge_findings {
        return Ok(());
    }
    let mut subjects: Vec<String> = pl
        .checkpoints
        .iter()
        .map(|k| s(k, "id").to_string())
        .collect();
    subjects.extend(st.units.keys().cloned());
    for subject in subjects {
        let waits = waiting_of(p, st, &subject)?;
        let ids: Vec<String> = waits
            .iter()
            .filter(|w| judgeable(&w.level))
            .filter(|w| {
                !st.judged_findings
                    .named
                    .contains(&(subject.clone(), w.id.clone()))
            })
            .map(|w| w.id.clone())
            .collect();
        if ids.is_empty() {
            continue;
        }
        let open = open_ids(st, &subject);
        let ids: Vec<String> = ids.into_iter().filter(|i| !open.contains(i)).collect();
        if ids.is_empty() {
            waiting.push(t(
                "judge_findings_flow.next.running",
                &[("subject", &subject)],
            ));
            continue;
        }
        let is_k = subject.starts_with("K-");
        let command = if is_k { CMD_CHECKPOINT } else { CMD_UNIT };
        let agent = agent_type(p);
        let mut d = json!({"role": "conductor", "action": "judge-findings", "work": "amender",
            "subject": subject, "findings": ids, "agent": agent,
            "commands": [format!("bf roles token {subject} judge")],
            "note": t("judge_findings_flow.next.note", &[("subject", &subject),
                ("ids", &ids.join(", ")), ("command", command), ("agent", agent)])});
        d[if is_k { "checkpoint" } else { "unit" }] = json!(subject);
        out.push(d);
    }
    Ok(())
}

/// Whether a `fix` can be taken for `subject` now (R-75): the policy's `judge_fix` is on, and a checkpoint's
/// open fix waits for findings or no fix is open and its review is not parked, or every open finding of a
/// parked unit is low or medium.
pub fn fix_allowed(p: &Project, st: &State, subject: &str) -> R<bool> {
    if !p.policy.absent.judge_fix {
        return Ok(false);
    }
    if subject.starts_with("U-") {
        let waits = waiting(p, st, subject)?;
        return Ok(!waits.is_empty() && waits.iter().all(|w| judgeable(&w.level)));
    }
    if let Some(f) = st.ck_fix.as_ref() {
        return Ok(f.checkpoint == subject && matches!(f.phase.as_str(), "low" | "parked"));
    }
    Ok(st.sync_open.is_none() && !crate::ckreview::parked(p, st, subject)?)
}

fn verdict_words(allowed: bool) -> Vec<&'static str> {
    if allowed {
        vec!["accept", "fix", "keep"]
    } else {
        vec!["accept", "keep"]
    }
}

fn waiting_of(p: &Project, st: &State, subject: &str) -> R<Vec<Waiting>> {
    waiting(p, st, subject)
}

/// The latest token event of `subject` that the replay took.
fn latest_token<'a>(st: &'a State, subject: &str) -> Option<(u64, &'a TokenSt)> {
    st.judged_findings
        .tokens
        .iter()
        .rev()
        .find(|(_, t)| t.subject == subject)
        .map(|(q, t)| (*q, t))
}

/// The findings that an unused token of `subject` covers: a turn that may still be running, or one that
/// died. They stay out of a new token, so a later finding still gets its own turn.
fn open_ids(st: &State, subject: &str) -> BTreeSet<String> {
    st.judged_findings
        .tokens
        .values()
        .filter(|t| t.subject == subject && !t.used)
        .flat_map(|t| t.ids.iter().cloned())
        .collect()
}

/// The run token of one judge turn is kept under a key of its own token event, so two turns of a subject
/// never share a string and a late report of one cannot touch the other.
fn token_key(subject: &str, seq: u64) -> String {
    format!("{subject}:{}:{seq}", super::ROLE)
}

/// Spend the run tokens of every judge turn of `subject`.
fn spend_all(p: &Project, subject: &str) {
    let prefix = format!("{subject}:{}:", super::ROLE);
    if let Some(o) = crate::run::read_tokens(p).as_object() {
        for k in o.keys().filter(|k| k.starts_with(&prefix)) {
            let _ = crate::run::spend_token(p, k);
        }
    }
}

fn deny(subject: &str, because_key: &str, because: &[(&str, &str)]) -> Fail {
    let mut vals = vec![("subject", subject)];
    vals.extend_from_slice(because);
    refuse_owned(
        t("judge_findings.refused", &[("subject", subject)]),
        t(because_key, &vals),
        vec![t("judge_findings.refusal.do_this", &[])],
        t("judge_findings.refusal.worked_when", &[]),
    )
}

// ---- the token ----

/// `bf roles token <K-n|U-n> judge`: the one-use token of the judge for the findings of a review that waits
/// for the human's accept, issued only while the run's flag is on and the policy's `judge_findings` is on.
/// It covers every open low or medium finding that waits and that no verdict or failed turn named. It
/// writes `finding.judge.token` with the subject and the findings it covers.
pub fn token(p: &Project, subject: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    if !crate::absent::is_on(&st) {
        return Err(deny(subject, "judge_findings.token.because.flag_off", &[]));
    }
    if !p.policy.absent.judge_findings {
        return Err(deny(
            subject,
            "judge_findings.token.because.switch_off",
            &[],
        ));
    }
    let waits = waiting(p, &st, subject)?;
    if waits.is_empty() {
        return Err(deny(
            subject,
            "judge_findings.token.because.nothing_waits",
            &[],
        ));
    }
    let cover: Vec<&Waiting> = waits
        .iter()
        .filter(|w| judgeable(&w.level))
        .filter(|w| {
            !st.judged_findings
                .named
                .contains(&(subject.to_string(), w.id.clone()))
        })
        .collect();
    let open = open_ids(&st, subject);
    let held = cover.iter().any(|w| open.contains(&w.id));
    let cover: Vec<&Waiting> = cover
        .into_iter()
        .filter(|w| !open.contains(&w.id))
        .collect();
    if cover.is_empty() {
        if held {
            let seq = latest_token(&st, subject).map(|(q, _)| q).unwrap_or(0);
            return Err(deny(
                subject,
                "judge_findings.token.because.turn_open",
                &[("seq", &seq.to_string())],
            ));
        }
        return Err(deny(subject, "judge_findings.token.because.none_left", &[]));
    }
    let ids: Vec<&str> = cover.iter().map(|w| w.id.as_str()).collect();
    let levels: BTreeMap<&str, &str> = cover
        .iter()
        .map(|w| (w.id.as_str(), w.level.as_str()))
        .collect();
    let ev = events::append(
        p,
        "finding.judge.token",
        json!({"subject": subject, "ids": ids, "levels": levels}),
    )?;
    let seq = ev["seq"].as_u64().unwrap_or(0);
    let tok = crate::run::issue_token(p, &token_key(subject, seq))?;
    p.write_guard()?;
    Ok(
        json!({"subject": subject, "role": super::ROLE, "token": tok, "findings": ids,
        "line": t("judge_findings.token.line", &[("subject", subject), ("ids", &ids.join(", "))])}),
    )
}

/// What the commands that read the token need: the run's flag on, the token held, and a turn of it still open.
fn open_turn<'a>(
    p: &Project,
    st: &'a State,
    subject: &str,
    token: Option<&str>,
) -> R<(u64, &'a TokenSt)> {
    if !crate::absent::is_on(st) {
        spend_all(p, subject);
        return Err(deny(subject, "judge_findings.because.flag_off", &[]));
    }
    // The token tells its own turn: the run token of each turn is kept under the key of its token event.
    let held = st
        .judged_findings
        .tokens
        .iter()
        .rev()
        .filter(|(_, t)| t.subject == subject)
        .find(|(q, _)| crate::run::holds_token(p, &token_key(subject, **q), token));
    let Some((seq, tok)) = held else {
        return Err(deny(subject, "judge_findings.because.token", &[]));
    };
    if tok.used {
        let _ = crate::run::spend_token(p, &token_key(subject, *seq));
        return Err(deny(subject, "judge_findings.because.had_turn", &[]));
    }
    Ok((*seq, tok))
}

/// `--judge --list --token T`: the token's findings as the engine holds them, so the judge reads them from
/// the engine and not from a prompt. It writes nothing and needs no pass.
pub fn list(p: &Project, subject: &str, token: Option<&str>) -> R<Value> {
    let st = events::require_chain(p)?;
    let (_, tok) = open_turn(p, &st, subject, token)?;
    let waits = waiting(p, &st, subject)?;
    let mut items = Vec::new();
    let mut lines = Vec::new();
    for id in &tok.ids {
        let Some(w) = waits.iter().find(|w| w.id == *id) else {
            continue;
        };
        let f = &w.finding;
        let text = [s(f, "text"), s(f, "detail")]
            .into_iter()
            .find(|x| !x.is_empty())
            .unwrap_or("");
        let at = [s(f, "where"), s(f, "file")]
            .into_iter()
            .find(|x| !x.is_empty())
            .unwrap_or("");
        // The finding's own what-to-do text, not a directive's action.
        let mut item = json!({"id": id, "level": w.level, "title": s(f, "title"), "text": text,
            "where": at, "round": w.round});
        item["action"] = json!(s(f, "action"));
        items.push(item);
        lines.push(t(
            "judge_findings.list.item",
            &[
                ("id", id),
                ("level", &w.level),
                ("round", &w.round.to_string()),
                ("title", s(f, "title")),
                ("text", text),
                ("where", at),
                ("action", s(f, "action")),
            ],
        ));
    }
    let words = verdict_words(fix_allowed(p, &st, subject)?);
    let head = t(
        "judge_findings.list.head",
        &[("subject", subject), ("verdicts", &words.join(", "))],
    );
    Ok(
        json!({"subject": subject, "findings": items, "verdicts": words,
        "line": format!("{head}\n{}", lines.join("\n"))}),
    )
}

// ---- the pass ----

/// The guard's side: write the signed one-use pass for the verdict form of `bf checkpoint finding` or
/// `bf unit accept` (`--judge --file`) that came with the agent type `repair-judge`. It names the command and
/// the subject; a pass for `bf amend judge` serves no findings verdict and this one serves no `bf amend
/// judge`.
pub fn write_pass(
    state_dir: &std::path::Path,
    session: &str,
    agent: &str,
    command_kind: &str,
    subject: &str,
    command: &str,
) -> std::io::Result<()> {
    write_pass_in(
        state_dir,
        state_dir,
        session,
        agent,
        command_kind,
        subject,
        command,
    )
}

/// `write_pass`, into `dir`, the state folder of the intent the judge acts on; the key is the project's,
/// in `state_dir`.
pub fn write_pass_in(
    state_dir: &std::path::Path,
    dir: &std::path::Path,
    session: &str,
    agent: &str,
    command_kind: &str,
    subject: &str,
    command: &str,
) -> std::io::Result<()> {
    let key = std::fs::read_to_string(state_dir.join("key"))?;
    let mut body = json!({"v": 1, "for": "findings", "command_kind": command_kind,
        "subject": subject, "session": session, "agent": agent, "agent_type": AGENT_TYPE,
        "at": util::now_secs(), "command": command});
    let sig = super::pass_sig(&key, &body);
    body["sig"] = Value::String(sig);
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(PASS_FILE), body.to_string())
}

/// Take the one-use pass for the verdict form of `command_kind` on `subject`. The reason is the text of a
/// failed turn when there is none. A pass written for another command, subject or token is not taken.
pub(super) fn take_pass(
    p: &Project,
    command_kind: &str,
    subject: &str,
    token: Option<&str>,
) -> Result<Pass, String> {
    let vals = [("subject", subject), ("command", command_kind)];
    let none = || t("judge_findings.failed.no_pass", &vals);
    let path = crate::judge::pass_path(p, PASS_FILE);
    let text = std::fs::read_to_string(&path).map_err(|_| none())?;
    let mut v: Value = serde_json::from_str(&text).map_err(|_| none())?;
    let sig = v
        .as_object_mut()
        .and_then(|o| o.remove("sig"))
        .and_then(|x| x.as_str().map(|x| x.to_string()))
        .unwrap_or_default();
    let key = p.read_key().ok_or_else(none)?;
    if sig.is_empty() || super::pass_sig(&key, &v) != sig {
        return Err(t("judge_findings.failed.bad_signature", &vals));
    }
    if s(&v, "agent_type") != AGENT_TYPE {
        return Err(none());
    }
    if s(&v, "for") != "findings"
        || s(&v, "command_kind") != command_kind
        || s(&v, "subject") != subject
    {
        return Err(t("judge_findings.failed.other_pass", &vals));
    }
    if super::command_token(s(&v, "command")).as_deref() != token {
        return Err(t("judge_findings.failed.other_token", &vals));
    }
    let at = v["at"].as_u64().unwrap_or(0);
    let now = util::now_secs();
    let _ = std::fs::remove_file(&path);
    if at > now + 60 || now.saturating_sub(at) > PASS_SECS {
        return Err(t("judge_findings.failed.stale", &vals));
    }
    Ok(Pass {
        session: s(&v, "session").to_string(),
        agent: s(&v, "agent").to_string(),
    })
}

// ---- the verdict ----

/// The refusal of a turn that ended with no verdict: `finding.judge.failed` is written first, so every
/// finding of the token is the human's and no second judge is started.
fn finish_failed(
    p: &Project,
    subject: &str,
    token_seq: u64,
    ids: &[String],
    reason: String,
) -> R<Value> {
    events::append(
        p,
        "finding.judge.failed",
        json!({"subject": subject, "token_seq": token_seq, "ids": ids, "reason": reason}),
    )?;
    let _ = crate::run::spend_token(p, &token_key(subject, token_seq));
    p.write_guard()?;
    Err(deny(
        subject,
        "judge_findings.because.failed",
        &[("reason", &reason)],
    ))
}

/// `--judge --file - --token T --model M` of `bf checkpoint finding <K-n>` or `bf unit accept <U-n>`: the
/// judge's verdict, `{"findings": [{"id", "verdict", "reason"}]}` with `accept` or `keep` for each finding of
/// the token. The pass of the guard, the role file and the token are checked, every finding is checked, and
/// a refusal after the token was taken writes `finding.judge.failed` first. Then one `finding.judge` is
/// written and each accept is settled through the path in force, with no human turn.
pub fn verdict(
    p: &Project,
    command_kind: &str,
    subject: &str,
    source: &str,
    token: Option<&str>,
    model: &str,
) -> R<Value> {
    let _lock = crate::lock::engine(p, &t("judge_findings.lock", &[("subject", subject)]))?;
    let st = events::require_chain(p)?;
    // With the run's flag off, with no token or a token already used, the command takes no verdict and
    // writes nothing: the findings are the human's again.
    let (tseq, tok) = open_turn(p, &st, subject, token)?;
    if !p.policy.absent.judge_findings {
        let _ = crate::run::spend_token(p, &token_key(subject, tseq));
        return Err(deny(
            subject,
            "judge_findings.token.because.switch_off",
            &[],
        ));
    }
    let ids = tok.ids.clone();
    let failed = |reason: String| finish_failed(p, subject, tseq, &ids, reason);
    let pass = match take_pass(p, command_kind, subject, token) {
        Ok(x) => x,
        Err(reason) => return failed(reason),
    };
    if let Some(reason) = role_file_problem(p) {
        return failed(reason);
    }
    let text = match read_verdict_text(p, source) {
        Ok(x) => x,
        Err(reason) => return failed(reason),
    };
    let parsed: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            return failed(t(
                "judge_findings.failed.unreadable_json",
                &[("error", &e.to_string())],
            ))
        }
    };
    let Some(entries) = parsed["findings"].as_array() else {
        return failed(t("judge_findings.failed.no_findings", &[]));
    };
    let waits = waiting(p, &st, subject)?;
    let fix_here = fix_allowed(p, &st, subject)?;
    let mut given: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for e in entries {
        let id = s(e, "id").trim().to_string();
        let verdict = s(e, "verdict").trim().to_string();
        let reason = s(e, "reason").trim().to_string();
        let w = waits.iter().find(|w| w.id == id);
        // A high or critical finding is named first: the judge never accepts one, wherever it stands.
        if verdict == "accept" && w.is_some_and(|w| !judgeable(&w.level)) {
            let lv = w.map(|w| w.level.as_str()).unwrap_or("");
            return failed(t(
                "judge_findings.failed.high",
                &[("id", &id), ("level", lv)],
            ));
        }
        if !tok.ids.contains(&id) {
            return failed(t("judge_findings.failed.outside", &[("id", &id)]));
        }
        if given.contains_key(&id) {
            return failed(t("judge_findings.failed.twice", &[("id", &id)]));
        }
        if verdict == "fix" && !p.policy.absent.judge_fix {
            return failed(t("judge_findings.failed.fix_off", &[("id", &id)]));
        }
        if verdict == "fix" && !fix_here {
            return failed(t("judge_findings.failed.fix_not_here", &[("id", &id)]));
        }
        if !matches!(verdict.as_str(), "accept" | "keep" | "fix") {
            return failed(t(
                "judge_findings.failed.verdict",
                &[("id", &id), ("verdict", &verdict)],
            ));
        }
        if reason.is_empty() {
            return failed(t("judge_findings.failed.no_reason", &[("id", &id)]));
        }
        let Some(w) = w else {
            return failed(t("judge_findings.failed.not_open", &[("id", &id)]));
        };
        given.insert(id, (verdict, w.level.clone(), reason));
    }
    if let Some(id) = tok.ids.iter().find(|i| !given.contains_key(*i)) {
        return failed(t("judge_findings.failed.left_out", &[("id", id)]));
    }
    let listed: Vec<Value> = tok
        .ids
        .iter()
        .map(|id| {
            let (v, l, r) = &given[id];
            json!({"id": id, "verdict": v, "level": l, "reason": r})
        })
        .collect();
    let ev = events::append(
        p,
        "finding.judge",
        json!({"subject": subject, "token_seq": tseq, "model": model, "session": pass.session,
            "agent": pass.agent, "findings": listed}),
    )?;
    let judge_seq = ev["seq"].as_u64().unwrap_or(0);
    let _ = crate::run::spend_token(p, &token_key(subject, tseq));
    let accepts: Vec<(String, String)> = tok
        .ids
        .iter()
        .filter(|id| given[*id].0 == "accept")
        .map(|id| (id.clone(), given[id].2.clone()))
        .collect();
    let kept: Vec<String> = tok
        .ids
        .iter()
        .filter(|id| given[*id].0 == "keep")
        .cloned()
        .collect();
    let fixes: Vec<String> = tok
        .ids
        .iter()
        .filter(|id| given[*id].0 == "fix")
        .cloned()
        .collect();
    let mut result = json!({"subject": subject, "judge_seq": judge_seq, "accepted": [],
        "kept": kept, "fixed": fixes});
    if !accepts.is_empty() {
        let names: Vec<&str> = accepts.iter().map(|x| x.0.as_str()).collect();
        result["accepted"] = json!(names);
        if subject.starts_with("U-") {
            crate::unitaccept::accept_judged(p, subject, &accepts, judge_seq)?;
        } else {
            let pair = |id: &str| -> Option<(u32, u32)> {
                let (r, i) = id.get(1..)?.split_once('.')?;
                Some((r.parse().ok()?, i.parse().ok()?))
            };
            let review: Vec<(u32, usize, String)> = accepts
                .iter()
                .filter(|(id, _)| id.starts_with('r'))
                .filter_map(|(id, r)| pair(id).map(|(a, b)| (a, b as usize, r.clone())))
                .collect();
            let open_fix = st.ck_fix.as_ref().filter(|f| f.checkpoint == subject);
            let fix: Vec<(u32, u32, String)> = accepts
                .iter()
                .filter(|(id, _)| crate::ckfix::is_fix_id(id))
                .filter_map(|(id, r)| {
                    let (a, b) = crate::ckfix::resolve(open_fix?, id)?;
                    Some((a, b, r.clone()))
                })
                .collect();
            if !review.is_empty() {
                crate::ckreview::settle_judged(p, subject, &review, judge_seq)?;
            }
            if !fix.is_empty() {
                result["fix"] = crate::accept::settle_fix_judged(p, subject, &fix, judge_seq)?;
            }
        }
    }
    if !fixes.is_empty() {
        result["fix_opened"] = if subject.starts_with("U-") {
            // A unit goes back to its builder with every open finding: only when each one left is a `fix`,
            // never while one is kept for the human or is high or critical.
            let st = events::require_chain(p)?;
            let left = st
                .units
                .get(subject)
                .map(|u| u.open_findings.clone())
                .unwrap_or_default();
            if kept.is_empty() && left.iter().all(|id| fixes.contains(id)) {
                crate::run::unit_release_judged(p, subject, &fixes, judge_seq)?
            } else {
                json!({"waits": true, "line": t("judge_findings.fix.unit_kept", &[("subject", subject)])})
            }
        } else {
            crate::ckreview::fix_judged(p, subject, &fixes, judge_seq)?
        };
    }
    p.write_guard()?;
    result["line"] = json!(t(
        "judge_findings.verdict.line",
        &[
            ("subject", subject),
            (
                "accepted",
                &accepts
                    .iter()
                    .map(|x| x.0.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            ("kept", &kept.join(", ")),
            ("fixed", &fixes.join(", ")),
        ]
    ));
    Ok(result)
}

// ---- the human's sight ----

/// `bf checkpoint finding <K-n> --seen-judged --quote "<words>"` and `bf unit accept <U-n> --seen-judged ...`
/// (or `--all` for every subject): the human says they saw the judge's accepts. It writes one
/// `finding.judge.seen`; on replay it counts only with a human turn after the latest accept it covers.
pub fn seen(p: &Project, subject: Option<&str>, all: bool, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    let unseen = &st.judged_findings.unseen;
    let name = subject.unwrap_or("--all");
    let refused = |key: &str| {
        refuse_owned(
            t("judge_findings.seen.refused", &[("subject", name)]),
            t(key, &[("subject", name)]),
            vec![t("judge_findings.seen.do_this", &[])],
            t("judge_findings.seen.worked_when", &[]),
        )
    };
    let mut subjects: Vec<String> = match (subject, all) {
        (_, true) => unseen.iter().map(|u| u.subject.clone()).collect(),
        (Some(x), false) => vec![x.to_string()],
        (None, false) => return Err(refused("judge_findings.seen.because.no_subject")),
    };
    subjects.sort();
    subjects.dedup();
    if subjects.is_empty()
        || !subjects
            .iter()
            .all(|x| unseen.iter().any(|u| u.subject == *x))
    {
        return Err(refused("judge_findings.seen.because.none"));
    }
    let after = unseen
        .iter()
        .filter(|u| subjects.contains(&u.subject))
        .map(|u| u.seq)
        .max()
        .unwrap_or(0);
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        after,
        Decide::Approve,
        crate::decisions::Kind::Finding,
        quote,
    )?;
    events::append(
        p,
        "finding.judge.seen",
        json!({"subject": subjects[0], "subjects": subjects, "turn": turn, "quote": quote.trim()}),
    )?;
    let list = subjects.join(", ");
    Ok(json!({"subjects": subjects, "seen": true, "turn": turn,
        "line": t("judge_findings.seen.line", &[("subjects", &list)])}))
}

// ---- the replay ----

/// The ids a judge event logged, as they stand now: an id of the old form `f<round>.<number>` names the
/// finding of that round of the checkpoint's fix open at the event, which is `<K>-FF-<round>.<number>` now.
fn canon_ids(st: &State, subject: &str, ids: Vec<String>) -> Vec<String> {
    ids.into_iter()
        .map(|i| crate::ckfix::canon(st.ck_fix.as_ref(), subject, &i))
        .collect()
}

/// `finding.judge.token`: counts only while the run's flag is on, for a checkpoint or a unit, with findings.
pub fn replay_token(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let ids = canon_ids(st, &subject, str_list(ev, "ids"));
    if !st.absent.on || !is_subject(&subject) || ids.is_empty() {
        return ignore(st, "judge_findings.ignored.token", seq);
    }
    let open = open_ids(st, &subject);
    if ids.iter().any(|i| open.contains(i)) {
        return ignore(st, "judge_findings.ignored.token_open", seq);
    }
    st.judged_findings.tokens.insert(
        seq,
        TokenSt {
            subject,
            ids,
            used: false,
        },
    );
}

/// `finding.judge`: counts only for a token of the same subject that no turn ended, while the run's flag is
/// on, and only for findings of that token, each with `accept` or `keep` and a reason. It names every finding
/// it lists, so no second token covers them.
pub fn replay_verdict(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let tseq = ev["token_seq"].as_u64().unwrap_or(0);
    let Some(tok) = st
        .judged_findings
        .tokens
        .get(&tseq)
        .filter(|x| x.subject == subject && !x.used)
        .cloned()
    else {
        return ignore(st, "judge_findings.ignored.verdict", seq);
    };
    let mut accepts = BTreeMap::new();
    let mut fixes = BTreeMap::new();
    let mut keeps = BTreeSet::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut ok = st.absent.on;
    for e in ev["findings"].as_array().into_iter().flatten() {
        let id = crate::ckfix::canon(st.ck_fix.as_ref(), &subject, s(e, "id"));
        let verdict = s(e, "verdict");
        if !tok.ids.contains(&id)
            || !seen_ids.insert(id.clone())
            || !matches!(verdict, "accept" | "keep" | "fix")
            || s(e, "reason").trim().is_empty()
        {
            ok = false;
            break;
        }
        let entry = (s(e, "level").to_string(), s(e, "reason").trim().to_string());
        match verdict {
            "accept" => {
                accepts.insert(id, entry);
            }
            "fix" => {
                fixes.insert(id, entry);
            }
            _ => {
                keeps.insert(id);
            }
        }
    }
    if !ok || seen_ids.is_empty() {
        return ignore(st, "judge_findings.ignored.verdict", seq);
    }
    if let Some(x) = st.judged_findings.tokens.get_mut(&tseq) {
        x.used = true;
    }
    for id in &seen_ids {
        st.judged_findings
            .named
            .insert((subject.clone(), id.clone()));
    }
    st.judged_findings.verdicts.insert(
        seq,
        VerdictSt {
            subject,
            token_seq: tseq,
            model: s(ev, "model").to_string(),
            accepts,
            settled: BTreeSet::new(),
            fixes,
            fix_used: BTreeSet::new(),
            keeps,
        },
    );
}

/// The turns that no verdict and no failure ended end with the absence they began in (the flag set again or
/// released): each finding they name is the human's and gets no second turn, and a finding of a later round
/// or absence gets a token of its own.
pub fn close_open_turns(st: &mut State) {
    let mut named = Vec::new();
    for tok in st.judged_findings.tokens.values_mut().filter(|t| !t.used) {
        tok.used = true;
        for id in &tok.ids {
            named.push((tok.subject.clone(), id.clone()));
        }
    }
    st.judged_findings.named.extend(named);
}

/// `finding.judge.failed`: a turn that ended with no verdict makes every finding of its token the human's.
pub fn replay_failed(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let tseq = ev["token_seq"].as_u64().unwrap_or(0);
    let Some(tok) = st
        .judged_findings
        .tokens
        .get_mut(&tseq)
        .filter(|x| x.subject == subject && !x.used)
    else {
        return ignore(st, "judge_findings.ignored.failed", seq);
    };
    tok.used = true;
    let ids = tok.ids.clone();
    for id in ids {
        st.judged_findings.named.insert((subject.clone(), id));
    }
}

/// Whether an accept `ev` written `by = "judge"` counts: `judge_seq` names a verdict of the same subject that
/// the replay took, written before it, that lists each finding with `accept` and a level of low or medium
/// (the higher of the verdict's and the log's own, which must be known), not yet used by a settle. The token of
/// the verdict covered the finding and the run's flag was on at the verdict. Each counted accept joins the list
/// the human has not yet seen. `named` is each finding with the level the log keeps of it.
pub fn counts(
    st: &mut State,
    ev: &Value,
    seq: u64,
    subject: &str,
    named: &[(String, String)],
) -> bool {
    let Some(js) = ev["judge_seq"].as_u64().filter(|j| *j < seq) else {
        return false;
    };
    let Some(v) = st.judged_findings.verdicts.get(&js) else {
        return false;
    };
    if v.subject != subject || named.is_empty() {
        return false;
    }
    let mut levels = Vec::new();
    for (id, logged) in named {
        let Some((filed, _)) = v.accepts.get(id) else {
            return false;
        };
        let covered = st
            .judged_findings
            .tokens
            .get(&v.token_seq)
            .is_some_and(|tk| tk.ids.contains(id));
        let eff = higher(logged, filed);
        if v.settled.contains(id) || !covered || logged.is_empty() || !judgeable(&eff) {
            return false;
        }
        levels.push(eff);
    }
    let model = v.model.clone();
    let reasons: Vec<String> = named
        .iter()
        .map(|(id, _)| v.accepts[id].1.clone())
        .collect();
    for (((id, _), level), reason) in named.iter().zip(levels).zip(reasons) {
        if let Some(v) = st.judged_findings.verdicts.get_mut(&js) {
            v.settled.insert(id.clone());
        }
        st.judged_findings.unseen.push(Unseen {
            subject: subject.to_string(),
            verdict: "accept".to_string(),
            finding: id.clone(),
            level,
            reason,
            model: model.clone(),
            judge_seq: js,
            seq,
        });
    }
    true
}

/// Whether an opening or an add of a fix written `by = "judge"` counts (the judge's `fix`): `judge_seq` names
/// a verdict of the same subject that the replay took, written before it, that lists each finding with `fix`
/// at a level of low or medium, covered by its token and not yet used. With `no_keep` the verdict must keep
/// nothing for the human (a unit goes back to work with every open finding). Each counted fix joins the list
/// the human has not yet seen.
pub fn fix_counts(
    st: &mut State,
    ev: &Value,
    seq: u64,
    subject: &str,
    named: &[(String, String)],
    no_keep: bool,
) -> bool {
    let Some(js) = ev["judge_seq"].as_u64().filter(|j| *j < seq) else {
        return false;
    };
    let Some(v) = st.judged_findings.verdicts.get(&js) else {
        return false;
    };
    if v.subject != subject || named.is_empty() || (no_keep && !v.keeps.is_empty()) {
        return false;
    }
    let mut levels = Vec::new();
    for (id, logged) in named {
        let Some((filed, _)) = v.fixes.get(id) else {
            return false;
        };
        let covered = st
            .judged_findings
            .tokens
            .get(&v.token_seq)
            .is_some_and(|tk| tk.ids.contains(id));
        let eff = higher(logged, filed);
        if v.fix_used.contains(id) || !covered || !judgeable(&eff) {
            return false;
        }
        levels.push(eff);
    }
    let model = v.model.clone();
    let reasons: Vec<String> = named.iter().map(|(id, _)| v.fixes[id].1.clone()).collect();
    for (((id, _), level), reason) in named.iter().zip(levels).zip(reasons) {
        if let Some(v) = st.judged_findings.verdicts.get_mut(&js) {
            v.fix_used.insert(id.clone());
        }
        st.judged_findings.unseen.push(Unseen {
            subject: subject.to_string(),
            verdict: "fix".to_string(),
            finding: id.clone(),
            level,
            reason,
            model: model.clone(),
            judge_seq: js,
            seq,
        });
    }
    true
}

/// `finding.judge.seen`: counts only with a valid human turn after the latest accept it covers, for subjects
/// that have accepts the human has not seen.
pub fn replay_seen(st: &mut State, ix: &HashMap<u64, usize>, ev: &Value, seq: u64) {
    let mut subjects = str_list(ev, "subjects");
    if subjects.is_empty() {
        subjects.push(s(ev, "subject").to_string());
    }
    let after = st
        .judged_findings
        .unseen
        .iter()
        .filter(|u| subjects.contains(&u.subject))
        .map(|u| u.seq)
        .max();
    let covered = subjects
        .iter()
        .all(|x| st.judged_findings.unseen.iter().any(|u| u.subject == *x));
    let (Some(after), true) = (after, covered) else {
        return ignore(st, "judge_findings.ignored.seen", seq);
    };
    let tseq = ev["turn"].as_u64().unwrap_or(0);
    if !decision_turn_ok(
        ev["kind"].as_str().unwrap_or(""),
        st,
        ix,
        tseq,
        after,
        seq,
        s(ev, "quote"),
        Decide::Approve,
    ) {
        return ignore(st, "judge_findings.ignored.seen_turn", seq);
    }
    st.turns[ix[&tseq]].used = true;
    st.judged_findings
        .unseen
        .retain(|u| !subjects.contains(&u.subject));
}
