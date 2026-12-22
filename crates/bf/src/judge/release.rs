//! The judge's release of what waits for the human's release while the run's human-absent flag is on (R-75,
//! D-21): a parked or blocked unit, a parked checkpoint review and a parked checkpoint fix.
//!
//! `bf next` gives the conductor `judge-release` for each such wait that no judge turn named, while the
//! policy's switch for its kind is on and the subject has releases left (`judge_releases` in one absence).
//! The judge reads the wait from the engine (`--judge --list`) and reports `release` or `keep` with a reason
//! through the guard's pass and the fixed role file. A `release` is settled through the path of the human's
//! own release, with `by = "judge"` and the verdict's log position instead of a human turn. The events:
//! `release.judge.token`, `release.judge` and `release.judge.failed`. On replay a judged release counts only
//! with its verdict, its token and the flag on at the verdict, and it joins the list the human has not seen.

use super::findings::{Unseen, BY};
use super::{agent_type, read_verdict_text, role_file_problem};
use crate::events::{self, State};
use crate::refusal::{refuse_owned, Fail, R};
use crate::store::{s, Project};
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The word of the token's role: `bf roles token <S> judge-release`.
pub const ROLE: &str = "judge-release";

/// The commands a verdict is given by, as the pass names them.
pub const CMD_UNIT: &str = "unit release";
pub const CMD_CHECKPOINT: &str = "checkpoint release";

/// A wait the judge may release: its kind (`unit`, `review` or `fix`), the reason the engine gives and the
/// log position of the event that made it wait, which names the wait.
#[derive(Clone, Debug)]
pub struct Wait {
    pub kind: &'static str,
    pub reason: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TokenSt {
    pub subject: String,
    pub kind: String,
    pub at: u64,
    pub used: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VerdictSt {
    pub subject: String,
    pub kind: String,
    pub at: u64,
    pub release: bool,
    pub reason: String,
    pub model: String,
    pub used: bool,
}

/// What the replay keeps of the judge's turns on releases.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Judged {
    pub tokens: BTreeMap<u64, TokenSt>,
    pub verdicts: BTreeMap<u64, VerdictSt>,
    /// (subject, the wait's log position) that a turn named: no second turn for the same wait.
    pub named: BTreeSet<(String, u64)>,
    /// (subject, log position of the act) of each judged release that counted.
    pub done: Vec<(String, u64)>,
}

fn switch(p: &Project, kind: &str) -> bool {
    let a = &p.policy.absent;
    match kind {
        "unit" => a.judge_release_units,
        "review" => a.judge_release_reviews,
        "fix" => a.judge_release_fixes,
        _ => false,
    }
}

/// How many judged releases of `subject` counted in the absence that is on.
fn used_in_absence(st: &State, subject: &str) -> u32 {
    st.judged_releases
        .done
        .iter()
        .filter(|(x, q)| x == subject && *q > st.absent.since_seq)
        .count() as u32
}

/// Whether an open finding of `subject` was named by a judge turn on findings and not decided by it: such a
/// finding is the human's, so no judged release passes it by.
fn kept_open(st: &State, subject: &str, open: &[String]) -> bool {
    open.iter().any(|id| {
        st.judged_findings
            .named
            .contains(&(subject.to_string(), id.clone()))
            && !st
                .judged_findings
                .unseen
                .iter()
                .any(|u| u.subject == subject && u.finding == *id)
    })
}

/// The latest event that parked or blocked a unit.
fn unit_wait_event(log: &[Value], unit: &str) -> Option<Value> {
    log.iter()
        .rev()
        .find(|e| {
            s(e, "unit") == unit
                && match s(e, "kind") {
                    "unit.report" => matches!(s(e, "to"), "blocked" | "parked"),
                    "unit.scope.refused" | "unit.park" => true,
                    _ => false,
                }
        })
        .cloned()
}

/// What of `subject` waits for the human's release and is the judge's to decide now, if anything.
pub fn waiting(p: &Project, st: &State, subject: &str) -> R<Option<Wait>> {
    if crate::schema::parse_id(subject).map(|x| x.0) == Some("U") {
        let Some(u) = st.units.get(subject) else {
            return Ok(None);
        };
        if !matches!(u.state.as_str(), "parked" | "blocked") || u.paused {
            return Ok(None);
        }
        let log = events::load_log(p)?;
        let Some(ev) = unit_wait_event(&log.events, subject) else {
            return Ok(None);
        };
        // A refused scope (a protected place or a file outside the unit) needs a grant or an amendment.
        if s(&ev, "kind") == "unit.scope.refused"
            || crate::scope::open_request(st, subject).is_some()
        {
            return Ok(None);
        }
        // A block the conductor still judges is the conductor's step, not a release.
        if u.state == "blocked" {
            if let Ok(pl) = crate::plan::load(p) {
                if crate::run::conductor_judges_block(p, &pl, st, subject) {
                    return Ok(None);
                }
            }
        }
        // Findings the findings judge may still decide come first.
        let open = u.open_findings.clone();
        if u.parked_in_review && !super::findings::waiting(p, st, subject)?.is_empty() {
            let undecided = super::findings::waiting(p, st, subject)?.iter().any(|w| {
                super::findings::judgeable(&w.level)
                    && !st
                        .judged_findings
                        .named
                        .contains(&(subject.to_string(), w.id.clone()))
            });
            if undecided && p.policy.absent.judge_findings {
                return Ok(None);
            }
        }
        if kept_open(st, subject, &open) {
            return Ok(None);
        }
        let reason = match s(&ev, "kind") {
            "unit.park" => s(&ev, "reason").to_string(),
            _ => s(&ev, "note").to_string(),
        };
        return Ok(Some(Wait {
            kind: "unit",
            reason,
            at: ev["seq"].as_u64().unwrap_or(0),
        }));
    }
    if crate::schema::parse_id(subject).map(|x| x.0) != Some("K") || st.closed.contains_key(subject)
    {
        return Ok(None);
    }
    let findings_first = |st: &State| -> R<bool> {
        let w = super::findings::waiting(p, st, subject)?;
        Ok(p.policy.absent.judge_findings
            && w.iter().any(|w| {
                super::findings::judgeable(&w.level)
                    && !st
                        .judged_findings
                        .named
                        .contains(&(subject.to_string(), w.id.clone()))
            }))
    };
    let open_named = |st: &State| -> R<bool> {
        let ids: Vec<String> = super::findings::waiting(p, st, subject)?
            .into_iter()
            .map(|w| w.id)
            .collect();
        Ok(kept_open(st, subject, &ids))
    };
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == subject) {
        if f.phase != "parked" || findings_first(st)? || open_named(st)? {
            return Ok(None);
        }
        return Ok(Some(Wait {
            kind: "fix",
            reason: f.reason.clone(),
            at: f.park_seq,
        }));
    }
    if st.sync_open.is_some() || !crate::ckreview::parked(p, st, subject)? {
        return Ok(None);
    }
    if findings_first(st)? || open_named(st)? {
        return Ok(None);
    }
    let rs = crate::ckreview::rounds(p, subject)?;
    let Some(last) = rs
        .iter()
        .rev()
        .find(|r| r.source.is_empty() && crate::ckreview::reported(r))
    else {
        return Ok(None);
    };
    Ok(Some(Wait {
        kind: "review",
        reason: t(
            "judge_release.reason.review",
            &[("k", subject), ("round", &last.round.to_string())],
        ),
        at: events::round_report_seq(st, subject, last.round),
    }))
}

/// The wait of `subject` that the judge may take now: on, switched on, not named, with releases left.
fn open_wait(p: &Project, st: &State, subject: &str) -> R<Option<Wait>> {
    if !crate::absent::is_on(st) {
        return Ok(None);
    }
    let Some(w) = waiting(p, st, subject)? else {
        return Ok(None);
    };
    if !switch(p, w.kind)
        || st
            .judged_releases
            .named
            .contains(&(subject.to_string(), w.at))
        || used_in_absence(st, subject) >= p.policy.absent.judge_releases
    {
        return Ok(None);
    }
    Ok(Some(w))
}

fn unused_token(st: &State, subject: &str) -> Option<(u64, TokenSt)> {
    st.judged_releases
        .tokens
        .iter()
        .rev()
        .find(|(_, x)| x.subject == subject && !x.used)
        .map(|(q, x)| (*q, x.clone()))
}

/// The directives of the judge's turn on releases: `judge-release` for each subject whose wait the judge may
/// take. A subject with an open token is listed as waiting. The human's step stays listed beside it.
pub fn directives(
    p: &Project,
    st: &State,
    pl: &crate::plan::Plan,
    out: &mut Vec<Value>,
    waiting_out: &mut Vec<String>,
) -> R<()> {
    if !crate::absent::is_on(st) {
        return Ok(());
    }
    let mut subjects: Vec<String> = pl
        .checkpoints
        .iter()
        .map(|k| s(k, "id").to_string())
        .collect();
    subjects.extend(st.units.keys().cloned());
    for subject in subjects {
        let Some(w) = open_wait(p, st, &subject)? else {
            continue;
        };
        if unused_token(st, &subject).is_some_and(|(_, x)| x.at == w.at) {
            waiting_out.push(t("judge_release.next.running", &[("subject", &subject)]));
            continue;
        }
        let is_k = subject.starts_with("K-");
        let command = if is_k { CMD_CHECKPOINT } else { CMD_UNIT };
        let agent = agent_type(p);
        let mut d = json!({"role": "conductor", "action": "judge-release", "work": "amender",
            "subject": subject, "kind": w.kind, "reason": w.reason, "agent": agent,
            "commands": [format!("bf roles token {subject} {ROLE}")],
            "note": t("judge_release.next.note", &[("subject", &subject), ("command", command), ("agent", agent)])});
        d[if is_k { "checkpoint" } else { "unit" }] = json!(subject);
        out.push(d);
    }
    Ok(())
}

fn deny(subject: &str, because_key: &str, because: &[(&str, &str)]) -> Fail {
    let mut vals = vec![("subject", subject)];
    vals.extend_from_slice(because);
    refuse_owned(
        t("judge_release.refused", &[("subject", subject)]),
        t(because_key, &vals),
        vec![t("judge_release.refusal.do_this", &[])],
        t("judge_release.refusal.worked_when", &[]),
    )
}

fn token_key(subject: &str, seq: u64) -> String {
    format!("{subject}:{ROLE}:{seq}")
}

/// `bf roles token <K-n|U-n> judge-release`: the one-use token of the judge for the wait of `subject`.
pub fn token(p: &Project, subject: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    if !crate::absent::is_on(&st) {
        return Err(deny(subject, "judge_release.because.flag_off", &[]));
    }
    let Some(w) = waiting(p, &st, subject)? else {
        return Err(deny(subject, "judge_release.because.nothing_waits", &[]));
    };
    if !switch(p, w.kind) {
        return Err(deny(
            subject,
            "judge_release.because.switch_off",
            &[("kind", w.kind)],
        ));
    }
    if st
        .judged_releases
        .named
        .contains(&(subject.to_string(), w.at))
    {
        return Err(deny(subject, "judge_release.because.had_turn", &[]));
    }
    if used_in_absence(&st, subject) >= p.policy.absent.judge_releases {
        return Err(deny(subject, "judge_release.because.none_left", &[]));
    }
    if let Some((q, _)) = unused_token(&st, subject) {
        return Err(deny(
            subject,
            "judge_release.because.turn_open",
            &[("seq", &q.to_string())],
        ));
    }
    let ev = events::append(
        p,
        "release.judge.token",
        json!({"subject": subject, "wait": w.kind, "wait_seq": w.at}),
    )?;
    let seq = ev["seq"].as_u64().unwrap_or(0);
    let tok = crate::run::issue_token(p, &token_key(subject, seq))?;
    p.write_guard()?;
    Ok(
        json!({"subject": subject, "role": ROLE, "token": tok, "kind": w.kind,
        "line": t("judge_release.token.line", &[("subject", subject), ("kind", w.kind)])}),
    )
}

fn open_turn(p: &Project, st: &State, subject: &str, token: Option<&str>) -> R<(u64, TokenSt)> {
    if !crate::absent::is_on(st) {
        return Err(deny(subject, "judge_release.because.flag_off", &[]));
    }
    let held = st
        .judged_releases
        .tokens
        .iter()
        .rev()
        .filter(|(_, x)| x.subject == subject)
        .find(|(q, _)| crate::run::holds_token(p, &token_key(subject, **q), token));
    let Some((seq, tok)) = held else {
        return Err(deny(subject, "judge_release.because.token", &[]));
    };
    if tok.used {
        let _ = crate::run::spend_token(p, &token_key(subject, *seq));
        return Err(deny(subject, "judge_release.because.had_turn", &[]));
    }
    Ok((*seq, tok.clone()))
}

/// `--judge --list --token T`: the wait as the engine holds it. It writes nothing and needs no pass.
pub fn list(p: &Project, subject: &str, token: Option<&str>) -> R<Value> {
    let st = events::require_chain(p)?;
    let (_, tok) = open_turn(p, &st, subject, token)?;
    let open: Vec<Value> = super::findings::waiting(p, &st, subject)?
        .iter()
        .map(|w| {
            json!({"id": w.id, "level": w.level, "title": s(&w.finding, "title"),
            "where": s(&w.finding, "where"), "what_to_do": s(&w.finding, "action")})
        })
        .collect();
    let mut lines = vec![t(
        "judge_release.list.head",
        &[("subject", subject), ("kind", &tok.kind)],
    )];
    let reason = waiting(p, &st, subject)?
        .map(|w| w.reason)
        .unwrap_or_default();
    lines.push(t("judge_release.list.reason", &[("reason", &reason)]));
    for f in &open {
        lines.push(t(
            "judge_release.list.finding",
            &[
                ("id", s(f, "id")),
                ("level", s(f, "level")),
                ("title", s(f, "title")),
                ("where", s(f, "where")),
            ],
        ));
    }
    Ok(
        json!({"subject": subject, "kind": tok.kind, "reason": reason, "findings": open,
        "verdicts": ["release", "keep"], "line": lines.join("\n")}),
    )
}

fn finish_failed(p: &Project, subject: &str, token_seq: u64, reason: String) -> R<Value> {
    events::append(
        p,
        "release.judge.failed",
        json!({"subject": subject, "token_seq": token_seq, "reason": reason}),
    )?;
    let _ = crate::run::spend_token(p, &token_key(subject, token_seq));
    p.write_guard()?;
    Err(deny(
        subject,
        "judge_release.because.failed",
        &[("reason", &reason)],
    ))
}

/// `--judge --file - --token T --model M` of `bf unit release <U-n>` or `bf checkpoint release <K-n>`: the
/// judge's verdict, `{"verdict": "release" | "keep", "reason": "..."}`. A refusal after the token was taken
/// writes `release.judge.failed` first. A `release` is settled through the path of the human's release.
pub fn verdict(
    p: &Project,
    command_kind: &str,
    subject: &str,
    source: &str,
    token: Option<&str>,
    model: &str,
) -> R<Value> {
    let _lock = crate::lock::engine(p, &t("judge_release.lock", &[("subject", subject)]))?;
    let st = events::require_chain(p)?;
    let (tseq, tok) = open_turn(p, &st, subject, token)?;
    let failed = |reason: String| finish_failed(p, subject, tseq, reason);
    let pass = match super::findings::take_pass(p, command_kind, subject, token) {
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
                "judge_release.failed.unreadable_json",
                &[("error", &e.to_string())],
            ))
        }
    };
    let word = s(&parsed, "verdict").trim().to_string();
    let reason = s(&parsed, "reason").trim().to_string();
    if !matches!(word.as_str(), "release" | "keep") {
        return failed(t("judge_release.failed.verdict", &[("verdict", &word)]));
    }
    if reason.is_empty() {
        return failed(t("judge_release.failed.no_reason", &[]));
    }
    // The wait must still be the one the token was issued for, and its switch still on.
    let now = waiting(p, &st, subject)?;
    if now.as_ref().map(|w| w.at) != Some(tok.at) || !switch(p, &tok.kind) {
        return failed(t("judge_release.failed.moved", &[]));
    }
    let ev = events::append(
        p,
        "release.judge",
        json!({"subject": subject, "token_seq": tseq, "wait": tok.kind, "wait_seq": tok.at,
            "verdict": word, "reason": reason, "model": model, "session": pass.session,
            "agent": pass.agent}),
    )?;
    let judge_seq = ev["seq"].as_u64().unwrap_or(0);
    let _ = crate::run::spend_token(p, &token_key(subject, tseq));
    let mut result = json!({"subject": subject, "kind": tok.kind, "verdict": word,
        "judge_seq": judge_seq});
    if word == "release" {
        result["released"] = match tok.kind.as_str() {
            "unit" => crate::run::unit_release_judged_wait(p, subject, judge_seq)?,
            "review" => crate::ckreview::release_judged(p, subject, judge_seq)?,
            _ => crate::ckfix::release_judged(p, subject, judge_seq)?,
        };
    }
    p.write_guard()?;
    result["line"] = json!(t(
        if word == "release" {
            "judge_release.verdict.released"
        } else {
            "judge_release.verdict.kept"
        },
        &[("subject", subject), ("kind", &tok.kind)]
    ));
    Ok(result)
}

// ---- the replay ----

fn ignore(st: &mut State, key: &str, seq: u64) {
    st.ignored.push(t(key, &[("seq", &seq.to_string())]));
}

/// `release.judge.token`: counts only while the run's flag is on, with no unused token of its subject.
pub fn replay_token(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let kind = s(ev, "wait").to_string();
    if !st.absent.on
        || !matches!(kind.as_str(), "unit" | "review" | "fix")
        || st
            .judged_releases
            .tokens
            .values()
            .any(|x| x.subject == subject && !x.used)
    {
        return ignore(st, "judge_release.ignored.token", seq);
    }
    st.judged_releases.tokens.insert(
        seq,
        TokenSt {
            subject,
            kind,
            at: ev["wait_seq"].as_u64().unwrap_or(0),
            used: false,
        },
    );
}

/// `release.judge`: counts only for an unused token of the same subject and wait, with the flag on, a
/// verdict of `release` or `keep` and a reason. It names the wait, so no second turn covers it.
pub fn replay_verdict(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let tseq = ev["token_seq"].as_u64().unwrap_or(0);
    let word = s(ev, "verdict");
    let Some(tok) = st
        .judged_releases
        .tokens
        .get(&tseq)
        .filter(|x| x.subject == subject && !x.used && x.kind == s(ev, "wait"))
        .cloned()
    else {
        return ignore(st, "judge_release.ignored.verdict", seq);
    };
    if !st.absent.on || !matches!(word, "release" | "keep") || s(ev, "reason").trim().is_empty() {
        return ignore(st, "judge_release.ignored.verdict", seq);
    }
    if let Some(x) = st.judged_releases.tokens.get_mut(&tseq) {
        x.used = true;
    }
    st.judged_releases.named.insert((subject.clone(), tok.at));
    st.judged_releases.verdicts.insert(
        seq,
        VerdictSt {
            subject,
            kind: tok.kind,
            at: tok.at,
            release: word == "release",
            reason: s(ev, "reason").trim().to_string(),
            model: s(ev, "model").to_string(),
            used: false,
        },
    );
}

/// `release.judge.failed`: a turn that ended with no verdict makes the wait the human's.
pub fn replay_failed(st: &mut State, ev: &Value, seq: u64) {
    let subject = s(ev, "subject").to_string();
    let tseq = ev["token_seq"].as_u64().unwrap_or(0);
    let Some(tok) = st
        .judged_releases
        .tokens
        .get_mut(&tseq)
        .filter(|x| x.subject == subject && !x.used)
    else {
        return ignore(st, "judge_release.ignored.failed", seq);
    };
    tok.used = true;
    let at = tok.at;
    st.judged_releases.named.insert((subject, at));
}

/// The turns that no verdict and no failure ended end with the absence they began in: each wait they name
/// is the human's.
pub fn close_open_turns(st: &mut State) {
    let mut named = Vec::new();
    for tok in st.judged_releases.tokens.values_mut().filter(|x| !x.used) {
        tok.used = true;
        named.push((tok.subject.clone(), tok.at));
    }
    st.judged_releases.named.extend(named);
}

/// Whether a release written `by = "judge"` would count, without using it: for the opening of the fix that
/// the judged release of a checkpoint review writes just before it.
pub fn backs(st: &State, ev: &Value, seq: u64, subject: &str, kind: &str) -> bool {
    ev["by"].as_str() == Some(BY)
        && ev["judge_seq"]
            .as_u64()
            .filter(|j| *j < seq)
            .and_then(|j| st.judged_releases.verdicts.get(&j))
            .is_some_and(|v| v.subject == subject && v.kind == kind && v.release && !v.used)
}

/// Whether a release written `by = "judge"` counts: `judge_seq` names a `release` verdict of the same subject
/// and kind that the replay took, written before it and not yet used. Each counted release joins the list
/// the human has not yet seen.
pub fn counts(st: &mut State, ev: &Value, seq: u64, subject: &str, kind: &str) -> bool {
    if ev["by"].as_str() != Some(BY) {
        return false;
    }
    let Some(js) = ev["judge_seq"].as_u64().filter(|j| *j < seq) else {
        return false;
    };
    let Some(v) = st.judged_releases.verdicts.get_mut(&js) else {
        return false;
    };
    if v.subject != subject || v.kind != kind || !v.release || v.used {
        return false;
    }
    v.used = true;
    let (reason, model) = (v.reason.clone(), v.model.clone());
    st.judged_releases.done.push((subject.to_string(), seq));
    st.judged_findings.unseen.push(Unseen {
        subject: subject.to_string(),
        verdict: "release".to_string(),
        finding: t(&format!("judge_release.kind.{kind}"), &[]),
        level: kind.to_string(),
        reason,
        model,
        judge_seq: js,
        seq,
    });
    true
}
