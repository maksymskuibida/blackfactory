//! `bf report`: what a worker says about its unit.

use super::*;
use crate::strings;

/// `bf report <K> --role <role> --check <X>` is an audit's report; without `--check` nothing changes.
#[allow(clippy::too_many_arguments)]
pub fn report_checked(
    p: &Project,
    unit: &str,
    result: &str,
    role: Option<&str>,
    check: Option<&str>,
    note: &str,
    findings: Option<&Value>,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    // The tokens handed out are noted before a report spends one, so the work is found by its token.
    crate::cost::note_tokens(p);
    // Every session of the space is read before the report, so a cap check after it sees their spend (D-58).
    crate::cost::take_for_sessions(p);
    let mut r = match (check, role) {
        (Some(c), Some(r)) if unit.starts_with("K-") => {
            crate::ckaudit::report(p, unit, r, c, result, note, findings, token)
        }
        _ => report(p, unit, result, role, note, findings, cost, token),
    };
    if let Ok(v) = &mut r {
        // A report of a unit or of a role makes a cost event; the others of a checkpoint make none.
        let makes_event = !unit.starts_with("K-") && v["taken"] != true;
        crate::cost::mark_reported(p, token, makes_event, (cost >= 0.0).then_some(cost));
        if token.is_some() && v.is_object() {
            // The cost of this work is taken at the next step, when the worker's agent has ended.
            v["cost_note"] = json!(crate::strings::t("cli.cost.report_note", &[("unit", unit)]));
        }
    }
    r
}

/// The report of the fix designer, through the same cost path as every other report: its token is noted,
/// the sessions are read, and its work is marked reported so its transcript is read (R-64, R-66).
#[allow(clippy::too_many_arguments)]
pub fn design_checked(
    p: &Project,
    unit: &str,
    result: &str,
    word: Option<&str>,
    why: &str,
    findings: Option<&Value>,
    note: &str,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    crate::cost::note_tokens(p);
    crate::cost::take_for_sessions(p);
    let r = crate::ckfix::design::report(p, unit, result, word, why, findings, note, cost, token);
    if let Ok(v) = &r {
        // The design report makes its own cost event (a role report), unknown when no cost was passed.
        crate::cost::mark_reported(p, token, true, (cost >= 0.0).then_some(cost));
        if token.is_some() && v.is_object() {
            // The cost of this work is taken at the next step, when the worker's agent has ended.
            let mut v = v.clone();
            v["cost_note"] = json!(crate::strings::t("cli.cost.report_note", &[("unit", unit)]));
            return Ok(v);
        }
    }
    r
}

#[allow(clippy::too_many_arguments)]
pub fn report(
    p: &Project,
    unit: &str,
    result: &str,
    role: Option<&str>,
    note: &str,
    findings: Option<&Value>,
    cost: f64,
    token: Option<&str>,
) -> R<Value> {
    if let Some(r) = role.filter(|r| crate::roles::is_new_role(r)) {
        // A design role's report is a look at the files in force (H-11, T-15).
        let _ = crate::spacefiles::look(p);
        return role_report(p, unit, result, r, note, cost, token);
    }
    if result == "scope" && !unit.starts_with("K-") {
        return crate::scope::verdict(p, unit, role, note, findings, cost, token);
    }
    if unit.starts_with("K-") {
        let st = events::require_chain(p)?;
        if crate::ckreview::wants(p, &st, unit, role)
            || (role == Some("reviewer")
                && st.sync_open.is_none()
                && crate::ckreview::is_repeat(p, unit, result, findings, token))
        {
            return crate::ckreview::report(p, unit, result, note, findings, token);
        }
        if crate::ckfix::wants(&st, unit, result, role) {
            return crate::ckfix::report(p, unit, result, role, note, findings, token);
        }
        return sync_report(p, unit, result, role, note, findings, token);
    }
    // One report on a unit at a time, from the taken check to the last write (R-34).
    let _unit_lock = crate::lock::unit_report(p, unit)?;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    let pl = plan::load(p)?;
    if pl.unit(unit).is_none() {
        return Err(refuse(
            strings::t(
                "sweep_core.run_report.report.1",
                &[("unit", &unit.to_string())],
            ),
            &strings::t("sweep_core.run_report.report.2", &[]),
            &[&strings::t("sweep_core.run_report.report.3", &[])],
            &strings::t("sweep_core.run_report.report.4", &[]),
        ));
    }
    if !["built", "findings", "fixed", "blocked"].contains(&result) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_report.report.5",
                &[("result", &result.to_string())],
            ),
            &strings::t("sweep_core.run_report.report.6", &[]),
            &[&strings::t("sweep_core.run_report.report.7", &[])],
            &strings::t("sweep_core.run_report.report.8", &[]),
        ));
    }
    let cur = st.unit_state(unit).to_string();
    // A report from a reconsider directive is taken like one from the state the unit was blocked from.
    let reopen = crate::scope::reconsider::request_from(&st, unit);
    let eff = if reopen {
        crate::scope::reconsider::back_state(&st, unit)
    } else {
        cur.clone()
    };
    if crate::scope::open_request(&st, unit).is_some() {
        return Err(refuse(
            strings::t(
                "sweep_core.run_report.report.9",
                &[("result", &result.to_string()), ("unit", &unit.to_string())],
            ),
            &strings::t("sweep_core.run_report.report.10", &[]),
            &[&strings::t("sweep_core.run_report.report.11", &[])],
            &strings::t("sweep_core.run_report.report.12", &[]),
        ));
    }
    // Findings given in a file, and findings already filed with `bf record put finding`.
    let listed: Vec<Value> = findings
        .and_then(|f| {
            f.as_array()
                .cloned()
                .or_else(|| f.get("findings").and_then(|x| x.as_array().cloned()))
        })
        .unwrap_or_default();
    // The same report sent again (same token, result, findings and content) completes what a cut left,
    // or says it is already taken. Another result, other findings or other content is a new report (TH-13).
    let rid = token
        .filter(|_| p.policy.roles.tokens)
        .map(|t| report_id(p, unit, result, role, t, &listed));
    if let Some(rid) = &rid {
        if let Some(ev) = taken_event(p, &st, unit, rid) {
            return complete_taken(p, unit, &ev, token);
        }
    }
    let expected_role = if cur == "review" {
        "reviewer"
    } else {
        "builder"
    };
    // A unit in review is judged by the reviewer, who must say so: a builder's repeated `built`
    // must never read as a clean review.
    if cur == "review" && role != Some("reviewer") {
        return Err(refuse(
            strings::t(
                "sweep_core.run_report.report.9",
                &[("result", &result.to_string()), ("unit", &unit.to_string())],
            ),
            strings::t(
                "sweep_core.run_report.report.13",
                &[("unit", &unit.to_string())],
            ),
            &[
                &strings::t("sweep_core.run_report.report.14", &[]),
                &strings::t("sweep_core.run_report.report.15", &[]),
            ],
            &strings::t("sweep_core.run_report.report.16", &[]),
        ));
    }
    // The audit of an open ask runs first: only it closes the asking finding, never a fixing round.
    if cur == "review" {
        if let Some(ask) = expert::asked(p, &st, unit)? {
            return Err(crate::refusal::from_key(
                "run.expert.review_waits",
                &[("unit", unit), ("finding", s(&ask, "id"))],
            ));
        }
    }
    if cur == "review"
        && ["findings", "built"].contains(&result)
        && !(p.briefs_dir().join(format!("{unit}-reviewer.md")).exists()
            && brief::written(p, &st, unit, "reviewer"))
    {
        return Err(brief::brief_missing(unit, result));
    }
    if let Some(r) = role {
        if r != expected_role && !cur.is_empty() {
            return Err(refuse(
                strings::t("sweep_core.run_report.report.17", &[("r", &r.to_string())]),
                strings::t(
                    "sweep_core.run_report.report.18",
                    &[
                        ("unit", &unit.to_string()),
                        ("cur", &cur.to_string()),
                        ("expected_role", &expected_role.to_string()),
                    ],
                ),
                &[&strings::t("sweep_core.run_report.report.19", &[])],
                &strings::t("sweep_core.run_report.report.8", &[]),
            ));
        }
    }
    let orphans = orphan_ids(p, unit)?;
    let open_filed = p
        .list_records(schema::kind_by_name("finding"))?
        .iter()
        .filter(|f| s(f, "unit") == unit && is_open(f) && !orphans.contains(s(f, "id")))
        .count();
    // A reviewer with nothing to report says `findings` with no finding on file: the unit moves on.
    let result = if result == "findings" && cur == "review" && listed.is_empty() && open_filed == 0
    {
        "built"
    } else {
        result
    };
    let token_hash = if p.policy.roles.tokens && !cur.is_empty() {
        Some(check_token(p, unit, expected_role, token)?)
    } else {
        None
    };
    let review_required = p.policy.review.required;
    let mut event_kind = "unit.report";
    let to: String = match (eff.as_str(), result) {
        ("running", "built") | ("fixing", "built") | ("fixing", "fixed") => {
            if review_required {
                "review".into()
            } else {
                "reviewed".into()
            }
        }
        ("running" | "fixing", "blocked") => "blocked".into(),
        ("review", "findings") => {
            let rounds = st.units.get(unit).map(|u| u.rounds).unwrap_or(0) + 1;
            if rounds > p.policy.limits.max_rounds {
                event_kind = "unit.report+park";
                "parked".into()
            } else {
                "fixing".into()
            }
        }
        ("review", "built") => "reviewed".into(),
        (c, r) => {
            let why = match c {
                "" => strings::t(
                    "sweep_core.run_report.report.28",
                    &[("unit", &unit.to_string())],
                ),
                "reviewed" | "landed" => strings::t(
                    "sweep_core.run_report.report.29",
                    &[("unit", &unit.to_string()), ("c", &c.to_string())],
                ),
                "blocked" | "parked" => strings::t(
                    "sweep_core.run_report.report.30",
                    &[("unit", &unit.to_string()), ("c", &c.to_string())],
                ),
                _ => strings::t(
                    "sweep_core.run_report.report.31",
                    &[("r", &r.to_string()), ("c", &c.to_string())],
                ),
            };
            return Err(refuse(
                strings::t(
                    "sweep_core.run_report.report.20",
                    &[("r", &r.to_string()), ("unit", &unit.to_string())],
                ),
                why,
                &[
                    &strings::t("sweep_core.run_report.report.21", &[]),
                    &strings::t("sweep_core.run_report.report.22", &[]),
                ],
                &strings::t("sweep_core.run_report.report.16", &[]),
            ));
        }
    };
    // A merge the automatic sync left in the working copy is finished by the report, once no mark is left.
    if cur != "review" && matches!(result, "built" | "fixed") {
        unit_sync::finish_merge(p, unit)?;
    }
    // Findings filed by a report that was cut off before its event are dropped, now that this one is judged.
    drop_orphans(p, &orphans);
    // Findings.
    let mut finding_ids: Vec<String> = Vec::new();
    if result == "findings" {
        let kind = schema::kind_by_name("finding").unwrap();
        for f in listed {
            let id = p.next_id(kind)?;
            let mut rec = json!({"id": id, "kind": "finding", "unit": unit, "outcome": "open"});
            if let Some(r) = &rid {
                rec["report"] = json!(r);
            }
            for k in ["title", "severity", "where", "action", "text"] {
                if let Some(v) = f.get(k) {
                    rec[k] = v.clone();
                }
            }
            schema::validate_or_refuse(kind, &rec)?;
            let id = p.write_numbered(kind, &mut rec)?;
            finding_ids.push(id);
        }
    }
    super::crash_point("report-after-findings");
    let findings_all = p.list_records(schema::kind_by_name("finding"))?;
    let mine: Vec<&Value> = findings_all
        .iter()
        .filter(|f| s(f, "unit") == unit)
        .collect();
    if cur == "review" && result == "built" {
        let open: Vec<&str> = mine
            .iter()
            .filter(|f| is_open(f))
            .map(|f| s(f, "id"))
            .collect();
        if !open.is_empty() {
            return Err(refuse(
                strings::t(
                    "sweep_core.run_report.report.23",
                    &[("unit", &unit.to_string())],
                ),
                strings::t(
                    "sweep_core.run_report.report.24",
                    &[("v1", &open.join(", ").to_string())],
                ),
                &[
                    &strings::t("sweep_core.run_report.report.25", &[]),
                    &strings::t("sweep_core.run_report.report.26", &[]),
                ],
                &strings::t("sweep_core.run_report.report.27", &[]),
            ));
        }
    }
    // A cost below zero says the report passed none: it is recorded as unknown and never as 0.0 (T-10).
    let cost_total = if cost < 0.0 { Value::Null } else { json!(cost) };
    let ev_kind = "unit.report";
    let _ = event_kind;
    let mut ev = json!({"unit": unit, "result": result, "role": expected_role, "from": cur, "to": to, "note": note, "cost": cost_total, "findings": finding_ids});
    if let Some(r) = &rid {
        ev["rid"] = json!(r);
    }
    ev["fixing"] = json!(eff == "fixing");
    // The findings this report settles are named in its event: a repeat settles those and no other (TH-13).
    let settles: Vec<String> = if eff == "fixing" {
        mine.iter()
            .filter(|f| is_open(f))
            .map(|f| s(f, "id").to_string())
            .collect()
    } else {
        Vec::new()
    };
    ev["settles"] = json!(settles);
    if cur == "review" {
        // The round this report closes: its number, the content it judged and what it covered.
        let round = st.units.get(unit).map(|u| u.rounds).unwrap_or(0) + 1;
        let wc = p.work_dir().join(unit);
        ev["round"] = json!(round);
        ev["content"] = json!(p.content_hash(&wc).unwrap_or_default());
        ev["head"] = json!(gitx::must(&wc, &["rev-parse", "HEAD"]).unwrap_or_default());
        ev["covered"] = json!(if st
            .units
            .get(unit)
            .map(|u| u.review_rounds.is_empty())
            .unwrap_or(true)
        {
            strings::t("sweep_core.run_report.report.32", &[]).to_string()
        } else {
            strings::t("sweep_core.run_report.report.33", &[]).to_string()
        });
    }
    // The level each new finding was filed with, kept in the event: the judge's rule counts it (D-98).
    if !finding_ids.is_empty() {
        let levels: serde_json::Map<String, Value> = finding_ids
            .iter()
            .filter_map(|id| {
                mine.iter()
                    .find(|f| s(f, "id") == id)
                    .map(|f| (id.clone(), json!(s(f, "severity"))))
            })
            .collect();
        ev["levels"] = Value::Object(levels);
    }
    if result == "blocked" && matches!(eff.as_str(), "running" | "fixing") {
        // A plain block gets one more look; one made from that look is confirmed and goes to the human.
        ev[if reopen { "confirmed" } else { "reconsider" }] = json!(true);
    }
    // The events of the report are the last thing written, in one append (R-34).
    let mut evs = vec![(ev_kind.to_string(), ev)];
    if to == "parked" {
        evs.push((
            "unit.park".to_string(),
            json!({"unit": unit, "reason": strings::t("sweep_core.run_report.report.34", &[("max_rounds", &p.policy.limits.max_rounds.to_string())])}),
        ));
    }
    events::append_many(p, evs)?;
    super::crash_point("report-after-event");
    settle(p, &settles, token_hash.as_deref())?;
    super::crash_point("report-after-token");
    p.write_guard()?;
    let note = match to.as_str() {
        "review" => brief::write_brief(p, unit, "reviewer"),
        "fixing" if cur == "review" => brief::write_brief(p, unit, "builder"),
        "blocked" if !reopen => brief::write_brief(p, unit, "builder"),
        _ => None,
    };
    let mut out = json!({"unit": unit, "result": result, "state": to, "findings": finding_ids});
    if let Some(n) = note {
        out["brief_note"] = json!(n);
    }
    Ok(out)
}

/// What follows the events of a report and is safe to do again: the open findings of a fix round become
/// fixed and the spent token goes.
fn settle(p: &Project, ids: &[String], key: Option<&str>) -> R<()> {
    if !ids.is_empty() {
        for f in p.list_records(schema::kind_by_name("finding"))? {
            if ids.iter().any(|i| i == s(&f, "id")) && is_open(&f) {
                let mut r = f.clone();
                r["outcome"] = json!("fixed");
                p.write_record(&r)?;
            }
        }
    }
    if let Some(k) = key {
        spend_token(p, k)?;
    }
    Ok(())
}

/// The identity of a report: its token, result, findings and the content it was made on.
fn report_id(
    p: &Project,
    unit: &str,
    result: &str,
    role: Option<&str>,
    token: &str,
    listed: &[Value],
) -> String {
    let content = p.content_hash(&p.work_dir().join(unit)).unwrap_or_default();
    let text = format!(
        "{unit}\n{result}\n{}\n{}\n{}\n{content}",
        role.unwrap_or(""),
        token.trim(),
        serde_json::to_string(listed).unwrap_or_default()
    );
    util::sha256_hex(text.as_bytes())
}

/// The event of a report taken already with this identity: it must be the last report of the unit, and the
/// unit must still stand in the state it led to. A repeat of an older report is a new one (TH-13).
fn taken_event(p: &Project, st: &State, unit: &str, rid: &str) -> Option<Value> {
    let last = events::load_log(p)
        .ok()?
        .events
        .into_iter()
        .rev()
        .find(|e| e["kind"] == "unit.report" && e["unit"] == unit)?;
    (last["rid"].as_str() == Some(rid) && st.unit_state(unit) == s(&last, "to")).then_some(last)
}

/// The findings filed by a report whose event was never written: that report was cut off.
fn orphan_ids(p: &Project, unit: &str) -> R<std::collections::HashSet<String>> {
    let log = events::load_log(p)?;
    let known: std::collections::HashSet<String> = log
        .events
        .iter()
        .filter(|e| e["kind"] == "unit.report")
        .filter_map(|e| e["rid"].as_str().map(String::from))
        .collect();
    Ok(p.list_records(schema::kind_by_name("finding"))?
        .iter()
        .filter(|f| {
            let tag = s(f, "report");
            s(f, "unit") == unit && !tag.is_empty() && !known.contains(tag)
        })
        .map(|f| s(f, "id").to_string())
        .collect())
}

fn drop_orphans(p: &Project, orphans: &std::collections::HashSet<String>) {
    for id in orphans {
        if let Ok(path) = p.record_path(id) {
            let _ = fs::remove_file(path);
        }
    }
}

/// The same report again: finish what a cut left (the fixed findings, the spent token, the brief) and
/// answer that it was taken.
fn complete_taken(p: &Project, unit: &str, ev: &Value, token: Option<&str>) -> R<Value> {
    let to = s(ev, "to").to_string();
    let from = s(ev, "from").to_string();
    let key = format!("{unit}:{}", s(ev, "role"));
    // The token is spent only when it is the one this report holds, never a newer directive's.
    let held = holds_token(p, &key, token).then_some(key.as_str());
    // Only the findings the report itself named were open when it was judged; later ones stay as filed.
    let ids: Vec<String> = ev["settles"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    settle(p, &ids, held)?;
    p.write_guard()?;
    let st = events::replay(p)?;
    // The brief the report's step needs, when the cut left it unwritten.
    if st.unit_state(unit) == to {
        match to.as_str() {
            "review" if !brief::written(p, &st, unit, "reviewer") => {
                brief::write_brief(p, unit, "reviewer");
            }
            "fixing" if from == "review" => {
                brief::write_brief(p, unit, "builder");
            }
            _ => {}
        }
    }
    let state = st.unit_state(unit).to_string();
    // A cut after the report's cost event but before the work was marked reported: the repeat records the
    // hand that first event counted (its cost, or none), never its own --cost (R-66, TH-12). A piece
    // already recorded keeps its first hand.
    if !unit.starts_with("K-") {
        let first = ev["cost"].as_f64();
        crate::cost::mark_reported(p, token, true, first);
    }
    Ok(
        json!({"unit": unit, "result": s(ev, "result"), "state": state,
        "findings": ev["findings"].clone(), "taken": true,
        "note": crate::strings::t("cli.report.taken.line", &[("unit", unit), ("state", &state)])}),
    )
}
