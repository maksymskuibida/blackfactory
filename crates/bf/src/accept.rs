//! The accept of findings on a parked review (D-91, H-23, H-24): the replay of `checkpoint.fix.finding.settle`
//! and `unit.finding.accept`, and the stub of the fix review's command.

use crate::events::{self, decision_bound, decision_turn_ok, id_pairs, Accepted, Decide, State};
use crate::refusal::{refuse_owned, R};
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::HashMap;

fn ignore(st: &mut State, key: &str, seq: u64) {
    st.ignored
        .push(crate::strings::t(key, &[("seq", &seq.to_string())]));
}

/// Settle findings of the open fix's review in the human's own words (`bf checkpoint finding <K> --accept
/// K-1-FF-1.2 --quote ...`). The accept counts only with a valid human turn after that review. When no open
/// finding is left, the review is settled and the fix goes on to its checks and its end, with no further
/// round (R-71). The engine lock is held by the caller. `reason` is what the human gave, checked by
/// `unitaccept::why` and led by `follow-up <ID>: ` when a follow-up is named; the event keeps it as its
/// `reason`, which the replay leaves alone for a human's accept.
pub fn settle_fix(
    p: &Project,
    k: &str,
    names_given: &[String],
    quote: &str,
    reason: &str,
) -> R<Value> {
    let st = events::require_chain(p)?;
    crate::run::need_run(&st)?;
    let what = crate::strings::t("accept.fix.what", &[("k", k)]);
    let bad = |because: String, step: String| {
        refuse_owned(
            what.clone(),
            because,
            vec![step],
            crate::strings::t("accept.fix.check", &[("k", k)]),
        )
    };
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(bad(
            crate::strings::t("accept.fix.none_open", &[]),
            crate::strings::t("accept.fix.step_status", &[]),
        ));
    };
    if !matches!(f.phase.as_str(), "low" | "parked") {
        return Err(bad(
            crate::strings::t("accept.fix.not_waiting", &[("phase", &f.phase)]),
            crate::strings::t("accept.fix.step_next", &[]),
        ));
    }
    if !f.parked_in_review {
        return Err(bad(
            crate::strings::t("accept.fix.not_review", &[("reason", &f.reason)]),
            crate::strings::t("accept.fix.step_next", &[]),
        ));
    }
    let open = crate::ckfix::open_ids(&f);
    let names: Vec<String> = open.iter().map(|x| x.0.clone()).collect();
    let mut levels = Vec::new();
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for id in names_given {
        let found = open.iter().find(|x| x.0 == *id);
        let pair = crate::ckfix::resolve(&f, id);
        let (Some((_, x)), Some(pair)) = (found, pair) else {
            return Err(bad(
                crate::strings::t("accept.fix.unknown", &[("id", id)]),
                crate::strings::t("accept.fix.step_open", &[("open", &names.join(", "))]),
            ));
        };
        if !pairs.contains(&pair) {
            pairs.push(pair);
            levels.push(x["severity"].as_str().unwrap_or("").to_string());
        }
    }
    let ids = pairs.as_slice();
    if ids.is_empty() {
        return Err(bad(
            crate::strings::t("accept.fix.none_named", &[]),
            crate::strings::t("accept.fix.step_open", &[("open", &names.join(", "))]),
        ));
    }
    let base = ids
        .iter()
        .flat_map(|(r, _)| {
            f.round_seqs
                .iter()
                .filter(move |(round, _)| round == r)
                .map(|(_, q)| *q)
        })
        .max()
        .unwrap_or(0);
    crate::run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    let bound = match decision_bound(&st, k, base, u64::MAX) {
        Ok(b) => b,
        Err(h) => {
            return Err(crate::ckreview::hold_refusal(
                &crate::strings::t("accept.fix.hold_what", &[]),
                k,
                &h,
            ))
        }
    };
    let read_as: Vec<String> = ids.iter().map(|(r, i)| format!("f{r}.{i}")).collect();
    let (turn, _) = crate::decisions::decide_turn_in(
        p,
        &st,
        bound,
        Decide::Approve,
        crate::decisions::Kind::Finding,
        quote,
        crate::decisions::Judging::for_ids(&read_as, names.iter().cloned()),
    )?;
    events::append(
        p,
        "checkpoint.fix.finding.settle",
        json!({"checkpoint": k, "fate": "accepted",
               "ids": ids.iter().map(|(r, i)| json!({"round": r, "index": i})).collect::<Vec<_>>(),
               "levels": levels, "turn": turn, "quote": quote.trim(), "reason": reason.trim(),
               "read_as": crate::decisions::read_as_stored(&read_as)}),
    )?;
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    // Every open finding is accepted: the review is settled as clean and the engine goes on.
    let st = events::require_chain(p)?;
    let mut v = json!({"checkpoint": k, "settled": ids.len(), "fate": "accepted"});
    // What the human gave, shown beside the outcome (R-109); a judge's accept hands none.
    let (given, follow_up) = crate::unitaccept::why::split(reason);
    if !given.is_empty() || !follow_up.is_empty() {
        v["reason"] = json!(given);
        v["follow_up"] = json!(follow_up);
    }
    if let Some(g) = st
        .ck_fix
        .clone()
        .filter(|g| g.checkpoint == k && crate::ckfix::settled(g))
        .filter(|g| {
            g.rounds_log.len() > f.rounds_log.len()
                && g.rounds_log.last().map(|r| r["accepted"] == json!(true)) == Some(true)
        })
    {
        let pl = crate::plan::load(p)?;
        let end = crate::ckfix::go_on(p, &pl, &g)?;
        v["settled_review"] = json!(true);
        v["fix"] = end;
    }
    Ok(v)
}

/// What one message that names several findings (R-30) needs of findings of the open fix's review of `k`:
/// the log position its words must come after and each finding's id with its weight. The refusals are those
/// of `settle_fix`; nothing is settled.
pub(crate) fn message_check_fix(
    p: &Project,
    k: &str,
    ids: &[(u32, u32)],
) -> R<(u64, Vec<(String, String)>)> {
    let st = events::require_chain(p)?;
    crate::run::need_run(&st)?;
    let what = crate::strings::t("accept.fix.what", &[("k", k)]);
    let bad = |because: String, step: String| {
        refuse_owned(
            what.clone(),
            because,
            vec![step],
            crate::strings::t("accept.fix.check", &[("k", k)]),
        )
    };
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(bad(
            crate::strings::t("accept.fix.none_open", &[]),
            crate::strings::t("accept.fix.step_status", &[]),
        ));
    };
    if !matches!(f.phase.as_str(), "low" | "parked") || !f.parked_in_review {
        return Err(bad(
            crate::strings::t("accept.fix.not_waiting", &[("phase", &f.phase)]),
            crate::strings::t("accept.fix.step_next", &[]),
        ));
    }
    let open = crate::ckfix::open_ids(&f);
    let names: Vec<String> = open.iter().map(|x| x.0.clone()).collect();
    let mut named = Vec::new();
    for (r, i) in ids {
        let id = format!("f{r}.{i}");
        let name = crate::ckfix::id_of(&f, *r, *i).unwrap_or_else(|| id.clone());
        let Some((_, x)) = open.iter().find(|x| x.0 == name) else {
            return Err(bad(
                crate::strings::t("accept.fix.unknown", &[("id", &name)]),
                crate::strings::t("accept.fix.step_open", &[("open", &names.join(", "))]),
            ));
        };
        named.push((id, x["severity"].as_str().unwrap_or("").to_string()));
    }
    let base = ids
        .iter()
        .flat_map(|(r, _)| {
            f.round_seqs
                .iter()
                .filter(move |(round, _)| round == r)
                .map(|(_, q)| *q)
        })
        .max()
        .unwrap_or(0);
    crate::run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    match decision_bound(&st, k, base, u64::MAX) {
        Ok(b) => Ok((b, named)),
        Err(h) => Err(crate::ckreview::hold_refusal(
            &crate::strings::t("accept.fix.hold_what", &[]),
            k,
            &h,
        )),
    }
}

/// The judge's accept of findings of the open fix's review (R-75, D-98): the path of `settle_fix` with no
/// human turn. Each pick is (round, number inside the round, the judge's reason); one
/// `checkpoint.fix.finding.settle` is written for each, by `judge`, citing the verdict's log position. When
/// no open finding is left the review is settled and the fix goes on to its checks and its end, with no
/// further round (R-71). The caller holds the engine lock and has checked the verdict.
pub fn settle_fix_judged(
    p: &Project,
    k: &str,
    picks: &[(u32, u32, String)],
    judge_seq: u64,
) -> R<Value> {
    let st = events::require_chain(p)?;
    crate::run::need_run(&st)?;
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(refuse_owned(
            crate::strings::t("accept.fix.what", &[("k", k)]),
            crate::strings::t("accept.fix.none_open", &[]),
            vec![crate::strings::t("accept.fix.step_status", &[])],
            crate::strings::t("accept.fix.check", &[("k", k)]),
        ));
    };
    let base = picks
        .iter()
        .flat_map(|(r, _, _)| {
            f.round_seqs
                .iter()
                .filter(move |(round, _)| round == r)
                .map(|(_, q)| *q)
        })
        .max()
        .unwrap_or(0);
    crate::run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if let Err(h) = decision_bound(&st, k, base, u64::MAX) {
        return Err(crate::ckreview::hold_refusal(
            &crate::strings::t("accept.fix.hold_what", &[]),
            k,
            &h,
        ));
    }
    for (round, index, reason) in picks {
        events::append(
            p,
            "checkpoint.fix.finding.settle",
            json!({"checkpoint": k, "fate": "accepted",
                   "ids": [{"round": round, "index": index}],
                   "reason": reason.trim(), "by": crate::judge::findings::BY, "judge_seq": judge_seq}),
        )?;
    }
    crate::ckfix::write_overlay(p)?;
    p.write_guard()?;
    // Every open finding is accepted: the review is settled as clean and the engine goes on.
    let st = events::require_chain(p)?;
    let mut v = json!({"checkpoint": k, "settled": picks.len(), "fate": "accepted"});
    if let Some(g) = st
        .ck_fix
        .clone()
        .filter(|g| g.checkpoint == k && crate::ckfix::settled(g))
        .filter(|g| {
            g.rounds_log.len() > f.rounds_log.len()
                && g.rounds_log.last().map(|r| r["accepted"] == json!(true)) == Some(true)
        })
    {
        let pl = crate::plan::load(p)?;
        let end = crate::ckfix::go_on(p, &pl, &g)?;
        v["settled_review"] = json!(true);
        v["fix"] = end;
    }
    Ok(v)
}

/// Replay of `checkpoint.fix.finding.settle`: counts only with a valid human turn after the fix review
/// that filed the findings, by the rule of `checkpoint.finding.settle`.
pub(crate) fn replay_fix(st: &mut State, ix: &HashMap<u64, usize>, ev: &Value, seq: u64) {
    let sv = |k: &str| ev[k].as_str().unwrap_or("").to_string();
    let ck = sv("checkpoint");
    let ids = id_pairs(&ev["ids"]);
    if ids.is_empty() || sv("fate") != "accepted" {
        return ignore(st, "events.k2.ignored.fix_settle_form", seq);
    }
    // Every finding named must be one of a review round of the open fix.
    let mut levels = Vec::new();
    let mut base = 0;
    let fix_open;
    let phase;
    {
        let Some(o) = st.ck_fix.as_ref().filter(|o| o.checkpoint == ck) else {
            return ignore(st, "events.k2.ignored.fix_settle_none", seq);
        };
        fix_open = o.open_seq;
        phase = o.phase.clone();
        if !o.parked_in_review {
            return ignore(st, "events.k2.ignored.fix_settle_not_review", seq);
        }
        for (r, i) in &ids {
            let f = o
                .history
                .iter()
                .rev()
                .find(|h| h["round"].as_u64() == Some(*r as u64) && *r >= 1)
                .and_then(|h| h["findings"].as_array())
                .and_then(|l| l.get((*i as usize).wrapping_sub(1)));
            let Some(f) = f else {
                return ignore(st, "events.k2.ignored.fix_settle_unknown", seq);
            };
            levels.push(f["severity"].as_str().unwrap_or("").to_string());
            base = base.max(
                o.round_seqs
                    .iter()
                    .filter(|(round, _)| round == r)
                    .map(|(_, q)| *q)
                    .max()
                    .unwrap_or(0),
            );
        }
    }
    let bound = match decision_bound(st, &ck, base, seq) {
        Ok(b) => b,
        Err(_) => return ignore(st, "events.k2.ignored.fix_settle_hold", seq),
    };
    let by_judge = sv("by") == crate::judge::findings::BY;
    let mut tseq = ev["turn"].as_u64().unwrap_or(0);
    let mut quote = sv("quote");
    if by_judge {
        // The judge's accept counts only on its verdict, its token and the flag (R-75, D-98), for a fix
        // that waits for the human's accept; no human turn is used.
        let named: Vec<(String, String)> = ids
            .iter()
            .zip(levels.iter())
            .map(|((r, i), l)| {
                let id = st
                    .ck_fix
                    .as_ref()
                    .and_then(|o| crate::ckfix::id_of(o, *r, *i))
                    .unwrap_or_default();
                (id, l.clone())
            })
            .collect();
        if !matches!(phase.as_str(), "low" | "parked")
            || !crate::judge::findings::counts(st, ev, seq, &ck, &named)
        {
            return ignore(st, "judge_findings.ignored.settle", seq);
        }
        tseq = 0;
        quote = sv("reason");
    } else {
        if !decision_turn_ok(
            ev["kind"].as_str().unwrap_or(""),
            st,
            ix,
            tseq,
            bound,
            seq,
            &sv("quote"),
            Decide::Approve,
        ) {
            return ignore(st, "events.k2.ignored.fix_settle_turn", seq);
        }
        st.turns[ix[&tseq]].used = true;
    }
    let mut added = Vec::new();
    for ((round, index), level) in ids.iter().zip(levels) {
        added.push(Accepted {
            scope: "fix".into(),
            subject: ck.clone(),
            id: String::new(),
            round: *round,
            index: *index,
            level,
            turn: tseq,
            quote: quote.clone(),
            seq,
            fix_open,
            by: if by_judge { sv("by") } else { String::new() },
            judge_seq: if by_judge {
                ev["judge_seq"].as_u64().unwrap_or(0)
            } else {
                0
            },
        });
    }
    let Some(o) = st.ck_fix.as_mut() else { return };
    for a in &added {
        if !o
            .accepted
            .iter()
            .any(|x| (x.fix_open, x.round, x.index) == (a.fix_open, a.round, a.index))
        {
            o.accepted.push(a.clone());
        }
    }
    // The open findings are those of the latest review round that no accept covers.
    let latest = o.history.last().cloned();
    if let Some(h) = latest.filter(|h| h["round"].as_u64().unwrap_or(0) >= 1) {
        let round = h["round"].as_u64().unwrap_or(0) as u32;
        let list = h["findings"].as_array().cloned().unwrap_or_default();
        let was_open = !o.findings.is_empty();
        o.findings = list
            .into_iter()
            .enumerate()
            .filter(|(n, _)| {
                !o.accepted
                    .iter()
                    .any(|a| a.round == round && a.index as usize == n + 1)
            })
            .map(|(_, f)| f)
            .collect();
        if was_open && o.findings.is_empty() {
            // Every open finding is accepted: the review is settled as clean.
            o.rounds_log
                .push(json!({"round": round, "result": "clean", "accepted": true}));
            // The review is settled: the log of rounds ends with the accept, and `ckfix::settled` says the fix
            // goes on to its checks and its end, never to another round.
            o.phase = "review".into();
            o.reason.clear();
        }
    }
    st.accepted.extend(added);
}

/// Replay of `unit.finding.accept`: counts only with a valid human turn after the unit's latest review.
pub(crate) fn replay_unit(st: &mut State, ix: &HashMap<u64, usize>, ev: &Value, seq: u64) {
    let sv = |k: &str| ev[k].as_str().unwrap_or("").to_string();
    let unit = sv("unit");
    let listed: Vec<(String, String)> = ev["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let (id, level) = match f.as_str() {
                Some(id) => (
                    id.to_string(),
                    ev["levels"][id].as_str().unwrap_or("").to_string(),
                ),
                None => (
                    f["id"].as_str()?.to_string(),
                    f["severity"].as_str().unwrap_or("").to_string(),
                ),
            };
            Some((id, level))
        })
        .collect();
    let Some(after) = st.units.get(&unit).map(|u| u.review_seq) else {
        return ignore(st, "events.k2.ignored.unit_accept_none", seq);
    };
    // Only a unit parked in its review has findings to accept: a unit parked while fixing holds work no
    // reviewer saw (R-71, R-95).
    if !st
        .units
        .get(&unit)
        .is_some_and(|u| u.state == "parked" && u.parked_in_review)
    {
        return ignore(st, "events.k2.ignored.unit_accept_not_review", seq);
    }
    let rec_ids: Vec<String> = ev["records_only"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect();
    if listed.is_empty() && rec_ids.is_empty() {
        return ignore(st, "events.k2.ignored.unit_accept_form", seq);
    }
    // An accept names only findings the unit's reports listed and that are still open. The log cannot
    // know a finding filed only with `bf record put finding`; it is not counted here (H-24).
    let open = st
        .units
        .get(&unit)
        .map(|u| u.open_findings.clone())
        .unwrap_or_default();
    if listed.iter().any(|(id, _)| !open.contains(id)) {
        return ignore(st, "events.k2.ignored.unit_accept_unknown", seq);
    }
    let by_judge = sv("by") == crate::judge::findings::BY;
    let mut tseq = ev["turn"].as_u64().unwrap_or(0);
    let mut quote = sv("quote");
    if by_judge {
        // The judge's accept counts only on its verdict, its token and the flag (R-75, D-98), and only for
        // a finding the unit's reports listed with a level; no human turn is used.
        let named: Vec<(String, String)> = listed
            .iter()
            .map(|(id, _)| {
                let level = st
                    .units
                    .get(&unit)
                    .and_then(|u| u.finding_levels.get(id))
                    .cloned()
                    .unwrap_or_default();
                (id.clone(), level)
            })
            .collect();
        if !rec_ids.is_empty()
            || named.iter().any(|(_, l)| l.is_empty())
            || !crate::judge::findings::counts(st, ev, seq, &unit, &named)
        {
            return ignore(st, "judge_findings.ignored.unit_accept", seq);
        }
        tseq = 0;
        quote = sv("reason");
    } else {
        if !decision_turn_ok(
            ev["kind"].as_str().unwrap_or(""),
            st,
            ix,
            tseq,
            after,
            seq,
            &sv("quote"),
            Decide::Approve,
        ) {
            return ignore(st, "events.k2.ignored.unit_accept_turn", seq);
        }
        st.turns[ix[&tseq]].used = true;
    }
    let mut all = listed.clone();
    all.extend(rec_ids.iter().map(|id| (id.clone(), String::new())));
    for (id, level) in &all {
        st.accepted.push(Accepted {
            scope: "unit".into(),
            subject: unit.clone(),
            id: id.clone(),
            round: 0,
            index: 0,
            level: level.clone(),
            turn: tseq,
            quote: quote.clone(),
            seq,
            fix_open: 0,
            by: if by_judge { sv("by") } else { String::new() },
            judge_seq: if by_judge {
                ev["judge_seq"].as_u64().unwrap_or(0)
            } else {
                0
            },
        });
    }
    if let Some(u) = st.units.get_mut(&unit) {
        let had = !u.open_findings.is_empty();
        u.open_findings
            .retain(|o| !listed.iter().any(|(id, _)| id == o));
        // A parked unit goes on to `reviewed` when the event says no finding of it stays open, in the log or
        // in a record. An event with no `settled_all` (written before) counts the log's findings only.
        let settled = match ev["settled_all"].as_bool() {
            Some(b) => b,
            None => had && u.open_findings.is_empty(),
        };
        if settled && u.open_findings.is_empty() && u.state == "parked" {
            u.state = "reviewed".into();
            // The accepted unit lands only on the content of the round that filed the findings, as a clean
            // review binds it (R-95): the round is counted as judged for the landing check.
            if let Some(mut r) = u.review_rounds.last().cloned() {
                r["result"] = json!("built");
                r["accepted"] = json!(true);
                u.review_rounds.push(r);
            }
            u.parked_reason.clear();
            u.attempts = 0;
        }
        u.last_seq = seq;
    }
}
