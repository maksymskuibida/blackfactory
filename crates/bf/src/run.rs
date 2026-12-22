//! Runs: start, status, next directives, reports, briefs, unit working copies,
//! landing, checkpoint closing, stuck units and cost.

use crate::events::{self, Hold, State};
use crate::evidence::{self, Receipt};
use crate::gates;
use crate::gitx;
use crate::plan::{self, Plan};
use crate::refusal::{refuse, refuse_owned, R};
use crate::schema;
use crate::store::{s, str_list, Project, Repo};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

mod branches;
pub(crate) mod brief;
mod checkpoint;
pub mod cleanup;
pub mod expert;
pub(crate) mod land;
pub mod leftovers;
mod next;
pub(crate) mod pause;
mod report;
mod roles;
mod status;
mod sync;
pub(crate) mod sync_release;
mod tokens;
pub mod unblock;
mod unit;
pub(crate) mod unit_sync;

pub use branches::*;
pub use brief::*;
pub use checkpoint::*;
pub use land::*;
pub use next::*;
pub use report::*;
pub(crate) use roles::*;
pub use status::*;
pub use sync::*;
pub use tokens::*;
pub use unblock::unit_unblock;
pub use unit::*;

/// Test hook: exit abruptly at a named point when `BF_CRASH_AT` names it.
pub fn crash_point(name: &str) {
    #[cfg(feature = "test_seam")]
    if std::env::var("BF_CRASH_AT")
        .map(|v| v == name)
        .unwrap_or(false)
    {
        std::process::exit(137);
    }
    #[cfg(not(feature = "test_seam"))]
    let _ = name;
}

/// Test seam: hold the turn open at a named point until the process's input ends. Empty outside a
/// test-seam build (D-243).
pub(crate) fn hold_point(name: &str, k: &str) {
    #[cfg(feature = "test_seam")]
    if std::env::var("BF_HOLD_AT").is_ok_and(|v| v == name) {
        eprintln!(
            "{}",
            strings::t("land_merge.hold.line", &[("checkpoint", k)])
        );
        let mut sink = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut sink);
    }
    #[cfg(not(feature = "test_seam"))]
    let _ = (name, k);
}

/// A finding is open until its outcome says fixed or accepted.
pub fn is_open(f: &Value) -> bool {
    !matches!(s(f, "outcome"), "fixed" | "accepted")
}

/// The plan questions the active run has not answered (R-89): the directive action, the command that
/// asks it and what it asks. Empty when no run is active.
pub(crate) fn unanswered_questions(st: &State) -> Vec<(&'static str, &'static str, String)> {
    let mut out = vec![];
    if let Some(r) = st.active_run() {
        if r.wave.is_none() {
            out.push((
                "answer-wave-checks",
                "bf checks wave question",
                strings::t("sweep_core.run.unanswered_questions.1", &[]),
            ));
        }
        if r.unit_checks.is_none() {
            out.push((
                "answer-unit-checks",
                "bf checks unit question",
                strings::t("sweep_core.run.unanswered_questions.2", &[]),
            ));
        }
    }
    out
}

pub(crate) fn need_run(st: &State) -> R<String> {
    st.active_run().map(|r| r.id.clone()).ok_or_else(|| {
        refuse(
            strings::t("sweep_core.run.need_run.1", &[]),
            strings::t("sweep_core.run.need_run.2", &[]),
            &[&strings::t("sweep_core.run.need_run.3", &[])],
            strings::t("sweep_core.run.need_run.4", &[]),
        )
    })
}

pub fn run_start(p: &Project) -> R<Value> {
    let st = events::require_chain(p)?;
    if let Some(r) = st.active_run() {
        return Err(refuse(
            strings::t("sweep_core.run.run_start.1", &[]),
            strings::t("sweep_core.run.run_start.2", &[("id", &r.id.to_string())]),
            &[&strings::t("sweep_core.run.run_start.3", &[])],
            strings::t("sweep_core.run.run_start.4", &[]),
        ));
    }
    // A complete intent takes no run: a new piece of work is a new intent (R-5, D-2, D-18).
    if st.gate_passed("plan", None)
        && crate::intents::derive(p, p.space(), p.intent())
            .is_ok_and(|d| d.state == crate::intents::State::Complete)
    {
        return Err(crate::refusal::from_key(
            "cli.intents.run_complete",
            &[("name", p.intent())],
        ));
    }
    let pl = plan::load(p)?;
    plan::check_or_refuse(&pl)?;
    let id = format!("run-{}", st.runs.len() + 1);
    let grant = st.pending_grants.last().copied();
    events::append(
        p,
        "run.start",
        json!({"run": id, "grant": grant, "checks_off": st.checks_default}),
    )?;
    drop_role_tokens(p)?;
    p.write_guard()?;
    Ok(json!({"run": id, "test_mode": grant.is_some(), "checks_off": st.checks_default}))
}

pub fn run_stop(p: &Project) -> R<Value> {
    // The cost of the work so far is read before the summary of the run is made (R-66).
    crate::cost::take(p);
    let st = events::require_chain(p)?;
    let id = need_run(&st)?;
    let pl = plan::load(p)?;
    let off = crate::enforce::refuse_if_unproven_for(
        p,
        &pl,
        &strings::t("sweep_core.run.run_stop.1", &[]),
        "bf run stop",
    )?;
    let unproven = crate::enforce::off_unproven_summary(&pl, &st);
    events::append(
        p,
        "run.stop",
        json!({"run": id, "checks_off": off, "unproven_off": unproven}),
    )?;
    drop_role_tokens(p)?;
    p.write_guard()?;
    // The summary at the end of the run gives the recorded cost of the intent, unknown parts named.
    let after = events::replay(p)?;
    let cost_summary =
        crate::cost::run_summary_line(after.cost, &p.policy.budget.unit, after.unknown_costs);
    Ok(json!({"run": id, "stopped": true, "unproven_off": unproven, "cost_summary": cost_summary}))
}

/// Log the holds the engine can see on each checkpoint whose units have all landed and that is not closed: a
/// check marked failed or unreachable at its content, an unanswered worker's question whose unit is the
/// checkpoint, and a wave check that holds its close. Each change against the logged hold (a start, a new
/// cause or what it names, an end) is one `checkpoint.hold` event. It takes no lock beyond what its caller
/// holds and appends through `events::append`.
pub fn observe_holds(p: &Project) -> R<()> {
    let st = events::replay(p)?;
    if !st.chain_ok || st.active_run().is_none() {
        return Ok(());
    }
    let pl = plan::load(p)?;
    let mut want: BTreeMap<String, (&'static str, String)> = BTreeMap::new();
    let mut only_unreachable: std::collections::BTreeSet<String> = Default::default();
    let mut no_fix: std::collections::BTreeSet<String> = Default::default();
    let open_questions: Vec<Value> = p
        .list_records(schema::kind_by_name("question"))?
        .into_iter()
        .filter(|q| !s(q, "unit").is_empty() && q.get("answer").is_none())
        .collect();
    let mut receipts: Option<Vec<Receipt>> = None;
    let over_budget = budget_reached(p, &st);
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let after = str_list(k, "after");
        if st.closed.contains_key(kid)
            || after.is_empty()
            || !after.iter().all(|u| st.unit_state(u) == "landed")
        {
            continue;
        }
        if over_budget {
            want.insert(kid.to_string(), ("budget", String::new()));
            continue;
        }
        let wave = crate::wavecheck::close_blockers(&pl, &st, kid);
        if !wave.is_empty() {
            want.insert(kid.to_string(), ("wave", wave.join("; ")));
            continue;
        }
        if let Some(q) = open_questions.iter().find(|q| s(q, "unit") == kid) {
            want.insert(kid.to_string(), ("question", s(q, "id").to_string()));
            continue;
        }
        if receipts.is_none() {
            receipts = Some(evidence::load_receipts(p)?);
        }
        let rs = receipts.as_deref().unwrap_or(&[]);
        // Within a landing the hash comes from its memo when the engine has written nothing in the copy
        // since (U-118); outside a landing it is taken anew.
        let content =
            crate::gitx::workdir_hash_memo(&p.copy_dir(kid), !p.workspace).unwrap_or_default();
        let marked: Vec<String> = str_list(k, "checks")
            .into_iter()
            .filter(|c| evidence::standing_unaccepted(&st, rs, kid, c, &content).is_some())
            .collect();
        if !marked.is_empty() {
            // D-110: a hold made only by `unreachable` marks (no `failed` mark) decides nothing.
            let (failed, unr) = crate::ckfix::failing_checks(&pl, &st, rs, k, &content);
            if !crate::ckfix::opens_fix(&failed, unr) {
                no_fix.insert(kid.to_string());
            }
            if marked.iter().all(|c| {
                evidence::standing_unaccepted(&st, rs, kid, c, &content).and_then(|r| r.outcome())
                    == Some("unreachable")
            }) {
                only_unreachable.insert(kid.to_string());
            }
            want.insert(kid.to_string(), ("marked", marked.join(",")));
        }
    }
    let mut ids: Vec<String> = st.ck_holds.keys().cloned().collect();
    ids.extend(
        want.keys()
            .filter(|k| !st.ck_holds.contains_key(*k))
            .cloned(),
    );
    for kid in ids {
        let logged = st.ck_holds.get(&kid).map(|h| {
            (
                h.cause.clone(),
                h.detail.clone(),
                h.unreachable_only,
                h.no_fix,
            )
        });
        let now = want.get(&kid).map(|(c, d)| {
            (
                c.to_string(),
                d.clone(),
                only_unreachable.contains(&kid),
                no_fix.contains(&kid),
            )
        });
        if logged == now {
            continue;
        }
        let (cause, detail, unreachable_only, no_fix) = now.unwrap_or_default();
        let mut ev = json!({"checkpoint": kid, "cause": cause, "detail": detail});
        if unreachable_only {
            ev["unreachable_only"] = json!(true);
        }
        if no_fix {
            ev["no_fix"] = json!(true);
        }
        events::append(p, "checkpoint.hold", ev)?;
    }
    Ok(())
}

pub fn stuck(p: &Project, dry: bool) -> R<Value> {
    stuck_at(p, dry, util::now_secs())
}

/// `stuck` judged at the clock `now` (seconds), so a test can move time without waiting. It parks
/// nothing: a unit with no event for `idle_minutes` is only named as idle, because `bf next` offers a
/// running unit to a worker again, so a dead session costs no human release. A park at the limit of
/// rounds or attempts is the engine's other rule and stays. `dry` is kept for the old flag.
pub fn stuck_at(p: &Project, dry: bool, now: u64) -> R<Value> {
    let st = events::require_chain(p)?;
    let mut listed = Vec::new();
    for (id, u) in &st.units {
        if u.state == "parked" {
            listed.push(json!({"unit": id, "reason": u.parked_reason}));
        }
    }
    Ok(json!({"idle_now": idle_units(p, &st, now)?, "already_parked": listed, "dry_run": dry}))
}

/// The units at work (running, in review or fixing) with no event for `idle_minutes`, as
/// `{unit, minutes}`; a paused unit, one with a question for the human and one named by an open
/// amendment are not idle. A unit in review with an open security ask has twice the limit.
pub fn idle_units(p: &Project, st: &events::State, now: u64) -> R<Vec<Value>> {
    let limit = p.policy.limits.idle_minutes * 60;
    let mut out = Vec::new();
    for (id, u) in &st.units {
        if matches!(u.state.as_str(), "running" | "review" | "fixing")
            && !pause::idle_exempt(p, st, id)
        {
            let idle = now.saturating_sub(util::parse_rfc3339(&u.last_at));
            let asked = u.state == "review" && expert::asked(p, st, id)?.is_some();
            if idle > expert::park_limit(limit, asked) {
                out.push(json!({"unit": id, "minutes": idle / 60}));
            }
        }
    }
    Ok(out)
}

pub fn cost_status(p: &Project) -> R<Value> {
    crate::cost::status(p)
}
