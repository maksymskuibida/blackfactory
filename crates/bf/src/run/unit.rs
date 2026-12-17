//! A unit's working copy: start, release and parking a unit that keeps failing.

use super::*;
use crate::strings;

pub fn unit_start(p: &Project, unit: &str) -> R<Value> {
    // The sessions are read before the cap is checked, so their spend counts (D-58).
    crate::cost::take(p);
    let _lock = crate::lock::engine(
        p,
        &strings::t("sweep_core.run_unit.unit_start.22", &[("unit", unit)]),
    )?;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    budget_check(p, &st)?;
    let pl = plan::load(p)?;
    let Some(u) = pl.unit(unit) else {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
            strings::t("sweep_core.run_unit.unit_start.2", &[]),
            &[&strings::t("sweep_core.run_unit.unit_start.3", &[])],
            strings::t("sweep_core.run_unit.unit_start.4", &[]),
        ));
    };
    if !st.gate_passed("plan", None) {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
            strings::t("sweep_core.run_unit.unit_start.5", &[]),
            &[
                &strings::t("sweep_core.run_unit.unit_start.6", &[]),
                &strings::t("sweep_core.run_unit.unit_start.7", &[]),
            ],
            strings::t("sweep_core.run_unit.unit_start.8", &[]),
        ));
    }
    gates::refuse_if_drift(
        p,
        &st,
        &strings::t("sweep_core.run_unit.unit_start.22", &[("unit", unit)]),
    )?;
    if st.unit_state(unit).is_empty() {
        if let Some((_, command, what)) = unanswered_questions(&st).first() {
            return Err(refuse(
                strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
                strings::t(
                    "sweep_core.run_unit.unit_start.9",
                    &[("what", &what.to_string())],
                ),
                &[
                    &strings::t("sweep_core.run_unit.unit_start.10", &[("command", command)]),
                    &strings::t("sweep_core.run_unit.unit_start.11", &[]),
                ],
                strings::t("sweep_core.run_unit.unit_start.12", &[]),
            ));
        }
    }
    if let Some(so) = &st.sync_open {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_unit.unit_start.13",
                &[
                    ("checkpoint", &so.checkpoint.to_string()),
                    ("phase", &so.phase.to_string()),
                ],
            ),
            &[
                &strings::t("sweep_core.run_unit.unit_start.14", &[]),
                &strings::t(
                    "sweep_core.run_unit.unit_start.15",
                    &[("checkpoint", &so.checkpoint.to_string())],
                ),
            ],
            strings::t("sweep_core.run_unit.unit_start.16", &[]),
        ));
    }
    let cur = st.unit_state(unit).to_string();
    // Starting a unit that is already in flight only makes sure its working copy exists.
    if !cur.is_empty() && !matches!(cur.as_str(), "running" | "review" | "fixing" | "reviewed") {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_unit.unit_start.17",
                &[("cur", &cur.to_string())],
            ),
            &[&strings::t("sweep_core.run_unit.unit_start.18", &[])],
            strings::t("sweep_core.run_unit.unit_start.19", &[]),
        ));
    }
    if cur.is_empty() {
        if let Some(a) = amend_hold(&st, unit) {
            let vals = [("unit", unit), ("amend", a.as_str())];
            return Err(refuse_owned(
                crate::strings::t("unit.start.held.refused", &vals),
                crate::strings::t("unit.start.held.because", &vals),
                vec![crate::strings::t("unit.start.held.do_this", &vals)],
                crate::strings::t("unit.start.held.worked_when", &vals),
            ));
        }
        let receipts = evidence::load_receipts(p)?;
        if let Some(why) = plan::not_ready(p, &pl, &st, unit, &receipts) {
            return Err(refuse(
                strings::t("sweep_core.run_unit.unit_start.1", &[("unit", unit)]),
                why,
                &[&strings::t("sweep_core.run_unit.unit_start.20", &[])],
                strings::t("sweep_core.run_unit.unit_start.21", &[]),
            ));
        }
    }
    // A unit that has not started, on a disk with little free space: the clean-up runs first and the unit
    // starts all the same. The disk only warns (D-109).
    let mut disk_warning = None;
    if cur.is_empty() {
        let free = cleanup::disk::free(p);
        if cleanup::disk::is_low(p, free) {
            let swept = cleanup::disk::clean(p, false).ok();
            let (count, bytes) = swept
                .as_ref()
                .map(|c| (c.removed.len(), c.freed()))
                .unwrap_or((0, 0));
            disk_warning = Some(crate::strings::t(
                "clean.start.low",
                &[
                    ("limit", &p.policy.disk.low_free_gb.to_string()),
                    ("free", &format!("{:.1}", free as f64 / (1u64 << 30) as f64)),
                    ("count", &count.to_string()),
                    ("bytes", &bytes.to_string()),
                ],
            ));
        }
    }
    let k = s(u, "checkpoint").to_string();
    let repo = p.repo_of_unit(u)?.clone();
    let cpb = p.checkpoint_branch(&k);
    ensure_checkpoint_worktree(p, &k, &repo)?;
    let ub = p.unit_branch(unit);
    // A copy made now lies where this session writes: below its worktree's `.bf/work` when it runs in a
    // git worktree of the workspace, else in the main checkout. An existing copy stays where it is.
    let path = p.place_copy(unit)?;
    let existed = gitx::branch_exists(&repo.path, &ub);
    // A branch of another intent or of an earlier hand is never built on (R-11): the flat intent keeps
    // its old behaviour, any other intent refuses a branch that stands before its unit ever started.
    if !p.layout.is_flat() && cur.is_empty() && !path.join(".git").exists() {
        crate::store::layout::refuse_foreign_branch(&repo.path, &ub, false)?;
    }
    let mut behind = 0;
    if existed {
        behind = cleanup::ensure_unit_copy(p, unit)?;
    } else {
        if !path.join(".git").exists() {
            // The working copy and its branch are made under the repository's lock (D-50).
            under_repo(p, &repo.name, || {
                gitx::must(
                    &repo.path,
                    &["worktree", "add", "-b", &ub, &path.to_string_lossy(), &cpb],
                )
            })?;
            if !cur.is_empty() {
                record_remade(p, &repo, unit, &ub)?;
            }
        }
        crash_point("unit-start-after-git");
    }
    if cur.is_empty() {
        let base_commit = gitx::must(&repo.path, &["rev-parse", &ub])?;
        let checkpoint_commit = gitx::must(&repo.path, &["rev-parse", &cpb])?;
        let mut ev = json!({"unit": unit, "checkpoint": k, "repo": repo.name, "branch": ub, "path": path.to_string_lossy(), "base": cpb, "base_commit": base_commit, "checkpoint_commit": checkpoint_commit});
        // The commit of the main branch the intent started from, kept once for each repository (D-55).
        if !st.base.contains_key(&repo.name) {
            let main = format!("refs/heads/{}", repo.branch);
            if let Ok(b) = gitx::must(&repo.path, &["merge-base", &cpb, &main]) {
                ev["main_base"] = json!(b);
            }
        }
        events::append(p, "unit.start", ev)?;
    }
    p.write_guard()?;
    let note = brief::write_brief(p, unit, "builder");
    let mut out = json!({"unit": unit, "repo": repo.name, "working_copy": path.to_string_lossy(), "branch": ub, "base": cpb, "resumed": !cur.is_empty()});
    if let Some(n) = note {
        out["brief_note"] = json!(n);
    }
    if behind > 0 {
        out["behind"] = json!(behind);
    }
    if let Some(w) = disk_warning {
        out["disk_warning"] = json!(w);
    }
    Ok(out)
}

/// `bf unit release <U> --quote ...`: the human puts a parked or blocked unit back to work. Its round and
/// attempt counts start again; the log keeps the whole history.
pub fn unit_release(p: &Project, unit: &str, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    need_run(&st)?;
    let Some(u) = st.units.get(unit) else {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_release.1", &[("unit", unit)]),
            strings::t("sweep_core.run_unit.unit_release.2", &[]),
            &[&strings::t("sweep_core.run_unit.unit_release.3", &[])],
            strings::t("sweep_core.run_unit.unit_release.4", &[]),
        ));
    };
    if !matches!(u.state.as_str(), "parked" | "blocked") {
        return Err(refuse(
            strings::t("sweep_core.run_unit.unit_release.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_unit.unit_release.5",
                &[("state", &u.state.to_string())],
            ),
            &[&strings::t("sweep_core.run_unit.unit_release.6", &[])],
            strings::t("sweep_core.run_unit.unit_release.4", &[]),
        ));
    }
    let to = release_to(u);
    let (seq, _) = crate::decisions::decide_turn(
        p,
        &st,
        0,
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    events::append(
        p,
        "unit.release",
        json!({"unit": unit, "turn": seq, "quote": quote.trim(), "from": u.state, "to": to, "reason": u.parked_reason}),
    )?;
    p.write_guard()?;
    // A blocked or parked unit with no commits of its own and a clean working copy is brought up to the
    // checkpoint branch (cause release); one with commits is left as it is.
    let mut out = json!({"unit": unit, "state": to, "released": true});
    let st = events::replay(p)?;
    let behind = unit_sync::auto_ff(p, &st, unit, "release");
    if behind > 0 {
        out["behind"] = json!(behind);
    }
    Ok(out)
}

/// The judge's `fix` on the findings of a unit parked in review while the human is absent (R-75): the unit
/// goes back to its builder with its open findings, as the human's release would send it. The caller holds
/// the engine lock and has written the verdict at `judge_seq`, which kept nothing for the human.
pub fn unit_release_judged(
    p: &Project,
    unit: &str,
    findings: &[String],
    judge_seq: u64,
) -> R<Value> {
    let st = events::require_chain(p)?;
    need_run(&st)?;
    let Some(u) = st
        .units
        .get(unit)
        .filter(|u| u.state == "parked" && u.parked_in_review)
    else {
        return Err(refuse_owned(
            crate::strings::t("judge_findings.fix.what", &[("subject", unit)]),
            crate::strings::t("judge_findings.fix.none", &[("subject", unit)]),
            vec![crate::strings::t("judge_findings.refusal.do_this", &[])],
            crate::strings::t("judge_findings.refusal.worked_when", &[]),
        ));
    };
    events::append(
        p,
        "unit.release",
        json!({"unit": unit, "by": crate::judge::findings::BY, "judge_seq": judge_seq,
               "findings": findings, "from": u.state, "to": "fixing", "reason": u.parked_reason}),
    )?;
    p.write_guard()?;
    let mut out = json!({"unit": unit, "state": "fixing", "released": true});
    let st = events::replay(p)?;
    let behind = unit_sync::auto_ff(p, &st, unit, "release");
    if behind > 0 {
        out["behind"] = json!(behind);
    }
    Ok(out)
}

/// Whether `bf next` gives the conductor a step for this blocked unit (its `judge-block` or a wait).
pub fn conductor_judges_block(p: &Project, pl: &Plan, st: &events::State, unit: &str) -> bool {
    super::unblock::next_entry(p, pl, st, unit).is_some()
}

/// Where a released unit goes back to: as the human's release sends it.
fn release_to(u: &events::UnitSt) -> &'static str {
    match u.prev_state.as_str() {
        "review" if u.parked_reason.starts_with("more than") => "fixing",
        "review" => "review",
        "fixing" => "fixing",
        _ => "running",
    }
}

/// The judge's `release` of a parked or blocked unit while the human is absent (R-75): it goes back to work
/// as the human's release would send it. The caller holds the engine lock and wrote the verdict.
pub fn unit_release_judged_wait(p: &Project, unit: &str, judge_seq: u64) -> R<Value> {
    let st = events::require_chain(p)?;
    need_run(&st)?;
    let Some(u) = st
        .units
        .get(unit)
        .filter(|u| matches!(u.state.as_str(), "parked" | "blocked"))
    else {
        return Err(refuse(
            crate::strings::t("sweep_core.join.release_unit.1", &[("unit", unit)]),
            crate::strings::t("sweep_core.join.release_unit.2", &[]),
            &[&crate::strings::t("sweep_core.join.release_unit.3", &[])],
            crate::strings::t("sweep_core.join.release_unit.4", &[]),
        ));
    };
    let to = release_to(u);
    events::append(
        p,
        "unit.release",
        json!({"unit": unit, "by": crate::judge::findings::BY, "judge_seq": judge_seq,
               "release": true, "from": u.state, "to": to, "reason": u.parked_reason}),
    )?;
    p.write_guard()?;
    let mut out = json!({"unit": unit, "state": to, "released": true});
    let st = events::replay(p)?;
    let behind = unit_sync::auto_ff(p, &st, unit, "release");
    if behind > 0 {
        out["behind"] = json!(behind);
    }
    Ok(out)
}

/// A builder that keeps failing its checks is parked after `max_attempts` in a row.
pub fn park_if_looping(p: &Project, unit: &str) -> R<()> {
    let st = events::replay(p)?;
    let Some(u) = st.units.get(unit) else {
        return Ok(());
    };
    if matches!(u.state.as_str(), "running" | "fixing")
        && u.attempts >= p.policy.limits.max_attempts
    {
        events::append(
            p,
            "unit.park",
            json!({"unit": unit, "reason": strings::t("sweep_core.run_unit.park_if_looping.1", &[("attempts", &u.attempts.to_string())])}),
        )?;
        p.write_guard()?;
    }
    Ok(())
}
