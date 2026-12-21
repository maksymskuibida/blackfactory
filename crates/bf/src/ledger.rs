//! The traceability ledger: which designed parts have units, checks and evidence.

use crate::events::State;
use crate::evidence::{self, Receipt};
use crate::plan::Plan;
use crate::refusal::{refuse_owned, R};
use crate::statecache::Cx;
use crate::store::{s, str_list, Project};
use crate::strings;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub units: Vec<String>,
    pub checkpoints: Vec<String>,
    pub checks: Vec<String>,
    pub evidence: Vec<String>,
    pub missing: Vec<&'static str>,
    /// The switched-off checks that left this part unproven: it is not demanded, and says so.
    pub off: Vec<String>,
    /// The runs whose settings judged those checks as off.
    pub off_runs: Vec<String>,
}

/// The names of the switched-off checks that are the only checks of a closed checkpoint proving this
/// part. The close follows the same rule (`enforce::off_unproven`).
/// Also returns the runs whose settings were used.
fn off_waiver(pl: &Plan, st: &State, id: &str) -> (Vec<String>, Vec<String>) {
    let mut out: Vec<String> = Vec::new();
    let mut runs: Vec<String> = Vec::new();
    for k in &pl.checkpoints {
        if !st.closed.contains_key(s(k, "id")) {
            continue;
        }
        let closed = &st.closed[s(k, "id")];
        if crate::enforce::judged_by_close(st, closed) {
            // Judged by the settings in force when the checkpoint closed.
            if let Some(names) = closed.waived.get(id) {
                out.extend(names.iter().cloned());
                runs.push(closed.run.clone());
            }
            continue;
        }
        for (i, names) in crate::enforce::off_unproven(pl, st, k) {
            if i == id {
                out.extend(names);
                runs.push(crate::enforce::latest_run_id(st));
            }
        }
    }
    out.sort();
    out.dedup();
    runs.sort();
    runs.dedup();
    (out, runs)
}

/// Evidence for a part: a sealed passing receipt, at the content a checkpoint closed on, from one of that
/// checkpoint's checks that proves the part; or, for a human check, the checkpoint's approved step gate.
/// A receipt from a version that no longer exists counts for nothing.
fn evidence_for(pl: &Plan, receipts: &[Receipt], st: &State, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let Some(closed) = st.closed.get(kid) else {
            continue;
        };
        if !str_list(k, "proves").iter().any(|x| x == id) {
            continue;
        }
        for c in &pl.checks {
            if !str_list(k, "checks").iter().any(|x| x == s(c, "id"))
                || !str_list(c, "proves").iter().any(|x| x == id)
            {
                continue;
            }
            if s(c, "how") == "human" {
                if st.gate_passed("checkpoint-step", Some(kid)) {
                    out.push(format!("gate:{kid}"));
                }
            } else if let Some(r) = evidence::satisfied_at(receipts, s(c, "id"), &closed.hash) {
                out.push(r.id().to_string());
            } else if evidence::accepted_at(st, kid, s(c, "id"), &closed.hash).is_some() {
                // The human's own word stands for the check: an accept at this content, or a skip.
                out.push(format!("human:{kid}:{}", s(c, "id")));
            }
        }
    }
    out
}

/// Evidence for a handoff: a passing receipt from a check that proves it, at the content its unit
/// landed on (a unit check) or its checkpoint closed on (a checkpoint check).
fn handoff_evidence(pl: &Plan, receipts: &[Receipt], st: &State, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    for c in pl
        .checks
        .iter()
        .filter(|c| str_list(c, "proves").iter().any(|x| x == id))
    {
        let cid = s(c, "id");
        let unit = s(c, "unit");
        if !unit.is_empty() {
            if let Some(u) = st.units.get(unit).filter(|u| u.state == "landed") {
                if let Some(r) = evidence::satisfied_unit_at(receipts, cid, &u.landed_hash) {
                    out.push(r.id().to_string());
                }
            }
        }
        for k in &pl.checkpoints {
            if !str_list(k, "checks").iter().any(|x| x == cid) {
                continue;
            }
            if let Some(closed) = st.closed.get(s(k, "id")) {
                if let Some(r) = evidence::satisfied_at(receipts, cid, &closed.hash) {
                    out.push(r.id().to_string());
                }
            }
        }
    }
    out
}

pub fn rows(pl: &Plan, receipts: &[Receipt], with_evidence: bool, st: &State) -> Vec<Row> {
    let mut by_unit: HashMap<String, Vec<String>> = HashMap::new();
    for u in &pl.units {
        for d in str_list(u, "delivers") {
            by_unit.entry(d).or_default().push(s(u, "id").to_string());
        }
    }
    let mut by_check: HashMap<String, Vec<String>> = HashMap::new();
    for c in &pl.checks {
        for d in str_list(c, "proves") {
            by_check.entry(d).or_default().push(s(c, "id").to_string());
        }
    }
    let mut by_cp: HashMap<String, Vec<String>> = HashMap::new();
    for k in &pl.checkpoints {
        for d in str_list(k, "proves") {
            by_cp.entry(d).or_default().push(s(k, "id").to_string());
        }
    }
    let mut out = Vec::new();
    for d in &pl.designed {
        let id = s(d, "id").to_string();
        let units = by_unit.get(&id).cloned().unwrap_or_default();
        let checks = by_check.get(&id).cloned().unwrap_or_default();
        let cps = by_cp.get(&id).cloned().unwrap_or_default();
        let evidence: Vec<String> = if with_evidence {
            evidence_for(pl, receipts, st, &id)
        } else {
            vec![]
        };
        let mut missing = Vec::new();
        if units.is_empty() {
            missing.push("unit");
        }
        if checks.is_empty() {
            missing.push("check");
        }
        let (off, off_runs) = if with_evidence && evidence.is_empty() {
            off_waiver(pl, st, &id)
        } else {
            (vec![], vec![])
        };
        if with_evidence && evidence.is_empty() && off.is_empty() {
            missing.push("evidence");
        }
        out.push(Row {
            off,
            off_runs,
            id,
            title: s(d, "title").to_string(),
            kind: s(d, "kind").to_string(),
            units,
            checkpoints: cps,
            checks,
            evidence,
            missing,
        });
    }
    // A handoff is a row that needs evidence too: what one unit hands to another has to be proved.
    for h in &pl.handoffs {
        let id = s(h, "id").to_string();
        let checks = by_check.get(&id).cloned().unwrap_or_default();
        let evidence: Vec<String> = if with_evidence {
            handoff_evidence(pl, receipts, st, &id)
        } else {
            vec![]
        };
        let mut missing = Vec::new();
        if checks.is_empty() {
            missing.push("check");
        }
        if with_evidence && evidence.is_empty() {
            missing.push("evidence");
        }
        out.push(Row {
            off: vec![],
            off_runs: vec![],
            id,
            title: strings::t(
                "sweep_core.ledger.rows.1",
                &[
                    ("v1", s(h, "thing")),
                    ("v2", s(h, "from")),
                    ("v3", s(h, "to")),
                ],
            ),
            kind: "handoff".into(),
            units: vec![s(h, "from").to_string(), s(h, "to").to_string()],
            checkpoints: pl
                .checkpoints
                .iter()
                .filter(|k| {
                    str_list(k, "checks")
                        .iter()
                        .any(|c| checks.iter().any(|x| x == c))
                })
                .map(|k| s(k, "id").to_string())
                .collect(),
            checks,
            evidence,
            missing,
        });
    }
    out
}

/// The thin form of C-66: it builds a context with no cache for its one call, until the callers of it
/// take the command's context.
pub fn check(p: &Project, pl: &Plan, plan_only: bool) -> R<Vec<Row>> {
    check_cx(&mut Cx::uncached(p), pl, plan_only)
}

/// `check`, asking the command's context for the receipts and the state.
pub fn check_cx(cx: &mut Cx, pl: &Plan, plan_only: bool) -> R<Vec<Row>> {
    let p = cx.project().clone();
    // The receipts are read first, then the state, then the main-moved check, as before the conversion:
    // a failing read of the receipts refuses before the other two.
    let receipts: Vec<Receipt> = if plan_only {
        Vec::new()
    } else {
        cx.receipts()?.to_vec()
    };
    let st = cx.state()?.clone();
    if !plan_only {
        crate::run::refuse_if_main_moved(&p, &st)?;
    }
    Ok(rows(pl, &receipts, !plan_only, &st))
}

pub fn refuse_if_gaps(rows: &[Row], plan_only: bool) -> R<()> {
    let gaps: Vec<&Row> = rows.iter().filter(|r| !r.missing.is_empty()).collect();
    if gaps.is_empty() {
        return Ok(());
    }
    let mut steps: Vec<String> = Vec::new();
    for g in gaps.iter().take(40) {
        steps.push(strings::t(
            "sweep_core.ledger.refuse_if_gaps.4",
            &[
                ("id", &g.id.to_string()),
                ("title", &g.title.to_string()),
                ("v3", &g.missing.join(", no ").to_string()),
                (
                    "v4",
                    &(if plan_only {
                        String::new()
                    } else {
                        strings::t("sweep_core.ledger.refuse_if_gaps.5", &[])
                    })
                    .to_string(),
                ),
            ],
        ));
    }
    if gaps.len() > 40 {
        steps.push(strings::t(
            "sweep_core.ledger.refuse_if_gaps.6",
            &[("v1", &(gaps.len() - 40).to_string())],
        ));
    }
    steps.push(strings::t("sweep_core.ledger.refuse_if_gaps.7", &[]));
    Err(refuse_owned(
        strings::t("sweep_core.ledger.refuse_if_gaps.1", &[]),
        strings::t(
            "sweep_core.ledger.refuse_if_gaps.2",
            &[("len", &gaps.len().to_string())],
        ),
        steps,
        strings::t("sweep_core.ledger.refuse_if_gaps.3", &[]),
    ))
}

/// `bf ledger impact`: everything linked to the given IDs.
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn impact(p: &Project, pl: &Plan, ids: &[String]) -> R<Value> {
    impact_cx(&mut Cx::uncached(p), pl, ids)
}

/// `impact`, asking the command's context for the receipts.
pub fn impact_cx(cx: &mut Cx, pl: &Plan, ids: &[String]) -> R<Value> {
    let p = &cx.project().clone();
    let receipts = cx.receipts()?;
    let mut units: BTreeSet<String> = BTreeSet::new();
    for u in &pl.units {
        let del = str_list(u, "delivers");
        if ids.iter().any(|i| del.contains(i) || i == s(u, "id")) {
            units.insert(s(u, "id").to_string());
        }
    }
    // Units that depend on an impacted unit are impacted too.
    loop {
        let before = units.len();
        for u in &pl.units {
            if str_list(u, "depends_on").iter().any(|d| units.contains(d)) {
                units.insert(s(u, "id").to_string());
            }
        }
        if units.len() == before {
            break;
        }
    }
    let handoffs: BTreeSet<String> = pl
        .handoffs
        .iter()
        .filter(|h| {
            units.contains(s(h, "from"))
                || units.contains(s(h, "to"))
                || ids.iter().any(|i| i == s(h, "id"))
        })
        .map(|h| s(h, "id").to_string())
        .collect();
    let mut checks: BTreeSet<String> = BTreeSet::new();
    for c in &pl.checks {
        let pr = str_list(c, "proves");
        if ids.iter().any(|i| pr.contains(i) || i == s(c, "id"))
            || units.contains(s(c, "unit"))
            || pr.iter().any(|x| handoffs.contains(x))
        {
            checks.insert(s(c, "id").to_string());
        }
    }
    let linked_by = crate::intent_links::linked_by(p, ids);
    let mut cps: BTreeSet<String> = BTreeSet::new();
    for k in &pl.checkpoints {
        let pr = str_list(k, "proves");
        let after = str_list(k, "after");
        if ids.iter().any(|i| pr.contains(i) || i == s(k, "id"))
            || after.iter().any(|u| units.contains(u))
            || str_list(k, "checks").iter().any(|c| checks.contains(c))
        {
            cps.insert(s(k, "id").to_string());
        }
    }
    let rc: Vec<String> = receipts
        .iter()
        .filter(|r| checks.contains(r.check()))
        .map(|r| r.id().to_string())
        .collect();
    Ok(json!({
        "ids": ids,
        "units": units,
        "handoffs": handoffs,
        "checks": checks,
        "checkpoints": cps,
        "linked_by": linked_by,
        "receipts": rc,
    }))
}
