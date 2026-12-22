//! The human's accept of a unit's findings (D-91, H-24, R-71). The event and its replay live in
//! `events.rs` and `accept.rs`; this file checks the command, writes the event and marks the records.

pub mod why;

use crate::events::{self, require_chain};
use crate::refusal::{refuse, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Accept findings of a parked unit in the human's own words. Any of the open findings may be named,
/// some now and the rest later, also only ones a record holds. Each named record gets
/// `outcome = accepted`, with the reason and the follow-up the human gave (at least one is needed, D-205),
/// and the unit is reviewed once none is left open.
pub fn accept(
    p: &Project,
    unit: &str,
    findings: &[String],
    quote: &str,
    reason: &str,
    follow_up: &str,
) -> R<Value> {
    let what = t("cli.unit_accept.what", &[("unit", unit)]);
    let st = require_chain(p)?;
    let Some(u) = st.units.get(unit) else {
        return Err(refuse(
            what,
            t("cli.unit_accept.no_unit", &[]),
            &[&t("cli.unit_accept.no_unit.step", &[])],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        ));
    };
    if u.state != "parked" {
        return Err(refuse(
            what,
            t("cli.unit_accept.not_parked", &[("state", &u.state)]),
            &[&t("cli.unit_accept.not_parked.step", &[])],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        ));
    }
    if !u.parked_in_review {
        return Err(refuse(
            what,
            t(
                "cli.unit_accept.not_review",
                &[("reason", &u.parked_reason), ("prev", &u.prev_state)],
            ),
            &[&t("cli.unit_accept.not_review.step", &[("unit", unit)])],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        ));
    }
    // The open findings: those the log lists, and those only a record of the unit holds.
    let mut open: BTreeMap<String, String> = BTreeMap::new();
    for id in &u.open_findings {
        open.insert(id.clone(), String::new());
    }
    let mut log_ids: Vec<String> = u.open_findings.clone();
    let recs = p.list_records(crate::schema::kind_by_name("finding"))?;
    for r in &recs {
        if s(r, "unit") == unit && crate::run::is_open(r) {
            let id = s(r, "id").to_string();
            open.insert(id, s(r, "severity").to_string());
        }
    }
    let open_list = open.keys().cloned().collect::<Vec<_>>().join(", ");
    if findings.is_empty() {
        return Err(refuse(
            what,
            t("cli.unit_accept.none_named", &[]),
            &[&t(
                "cli.unit_accept.none_named.step",
                &[("unit", unit), ("open", &open_list)],
            )],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        ));
    }
    let unknown: Vec<&String> = findings.iter().filter(|f| !open.contains_key(*f)).collect();
    if !unknown.is_empty() {
        let ids = unknown
            .iter()
            .map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(refuse(
            what,
            t("cli.unit_accept.unknown", &[("ids", &ids), ("unit", unit)]),
            &[&t("cli.unit_accept.unknown.step", &[("open", &open_list)])],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        ));
    }
    // The reason or the follow-up the human gave, checked before anything is written.
    let why = why::read(p, &t("accept_why.form.unit", &[]), reason, follow_up)?;
    log_ids.retain(|id| findings.contains(id));
    // Words that are not the human's, or that come before the review, are refused here.
    // The ids the words are read as are the ones this command settles; every other finding that
    // exists is one the message may not name instead (D-52, TH-6).
    let judging = crate::decisions::Judging {
        same_wait: crate::decisions::same_finding_waiting(p, findings),
        read_as: findings
            .iter()
            .map(|f| crate::decisions::Named::id(f))
            .collect(),
        others: recs
            .iter()
            .map(|r| s(r, "id").to_string())
            .chain(open.keys().cloned())
            .filter(|id| !id.is_empty() && !findings.contains(id))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|id| crate::decisions::Named::id(&id))
            .collect(),
        ..crate::decisions::Judging::default()
    };
    let (turn, _) = crate::decisions::decide_turn_in(
        p,
        &st,
        u.review_seq,
        events::Decide::Approve,
        crate::decisions::Kind::Finding,
        quote,
        judging,
    )?;
    // A finding only a record holds is marked below, with the ones the log lists.
    let listed: Vec<Value> = log_ids
        .iter()
        .map(|id| json!({"id": id, "severity": open.get(id).cloned().unwrap_or_default()}))
        .collect();
    let only_records: Vec<&String> = findings.iter().filter(|f| !log_ids.contains(f)).collect();
    // Settled when no finding of the unit, in the log or in a record, stays open after this accept.
    let settled_all = open.keys().all(|k| findings.contains(k));
    events::append(
        p,
        "unit.finding.accept",
        json!({"unit": unit, "findings": listed, "records_only": only_records,
               "settled_all": settled_all, "turn": turn, "quote": quote.trim(),
               "reason": why.stored(), "read_as": findings}),
    )?;
    for id in findings {
        if let Some(mut rec) = p.get_record(id)? {
            rec["outcome"] = json!("accepted");
            why.keep(&mut rec);
            p.write_record(&rec)?;
        }
    }
    p.write_guard()?;
    let st = events::replay(p)?;
    let state = st
        .units
        .get(unit)
        .map(|u| u.state.clone())
        .unwrap_or_default();
    let ids = findings.join(", ");
    let mut line = t(
        "cli.unit_accept.line",
        &[("unit", unit), ("ids", &ids), ("state", &state)],
    );
    for l in why.lines() {
        line.push('\n');
        line.push_str(&l);
    }
    Ok(
        json!({"unit": unit, "accepted": findings, "state": state, "quote": quote.trim(),
              "reason": why.reason, "follow_up": why.follow_up, "line": line}),
    )
}

/// The judge's accept of findings of a parked unit's review (R-75, D-98): the path of `accept` with no human
/// turn. Each pick is (finding, the judge's reason); one `unit.finding.accept` is written for each, by
/// `judge`, citing the verdict's log position, with the level that counts. A finding the unit's reports
/// listed is the only kind the judge accepts. The unit is reviewed once none is left open, as after the
/// human's accept. The caller holds the engine lock and has checked the verdict.
pub fn accept_judged(
    p: &Project,
    unit: &str,
    picks: &[(String, String)],
    judge_seq: u64,
) -> R<Value> {
    let what = t("cli.unit_accept.what", &[("unit", unit)]);
    let st = require_chain(p)?;
    let waits = |key: &str, vals: &[(&str, &str)]| {
        refuse(
            what.clone(),
            t(key, vals),
            &[&t("cli.unit_accept.not_parked.step", &[])],
            t("cli.unit_accept.worked", &[("unit", unit)]),
        )
    };
    let Some(u) = st.units.get(unit) else {
        return Err(waits("cli.unit_accept.no_unit", &[]));
    };
    if u.state != "parked" || !u.parked_in_review {
        return Err(waits(
            "cli.unit_accept.not_review",
            &[("reason", &u.parked_reason), ("prev", &u.prev_state)],
        ));
    }
    // Every open finding of the unit, in the log or in a record: the unit is reviewed when none is left.
    let mut open: Vec<String> = u.open_findings.clone();
    for r in p.list_records(crate::schema::kind_by_name("finding"))? {
        if s(&r, "unit") == unit
            && crate::run::is_open(&r)
            && !open.iter().any(|x| x == s(&r, "id"))
        {
            open.push(s(&r, "id").to_string());
        }
    }
    let mut taken: Vec<String> = Vec::new();
    for (id, reason) in picks {
        if !u.open_findings.contains(id) {
            return Err(waits(
                "cli.unit_accept.unknown",
                &[("ids", id), ("unit", unit)],
            ));
        }
        taken.push(id.clone());
        let settled_all = open.iter().all(|k| taken.contains(k));
        let level = crate::judge::findings::level(p, &st, unit, id);
        events::append(
            p,
            "unit.finding.accept",
            json!({"unit": unit, "findings": [{"id": id, "severity": level}], "records_only": [],
                   "settled_all": settled_all, "reason": reason.trim(),
                   "by": crate::judge::findings::BY, "judge_seq": judge_seq}),
        )?;
        if let Some(mut rec) = p.get_record(id)? {
            rec["outcome"] = json!("accepted");
            // The judge's reason stays in the event; the record carries nothing the human gave.
            if let Some(o) = rec.as_object_mut() {
                o.remove("accept_reason");
                o.remove("follow_up");
            }
            p.write_record(&rec)?;
        }
    }
    p.write_guard()?;
    let st = events::replay(p)?;
    let state = st
        .units
        .get(unit)
        .map(|u| u.state.clone())
        .unwrap_or_default();
    let ids = taken.join(", ");
    Ok(json!({"unit": unit, "accepted": taken, "state": state,
              "line": t("cli.unit_accept.line", &[("unit", unit), ("ids", &ids), ("state", &state)])}))
}
