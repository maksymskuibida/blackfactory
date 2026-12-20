//! `bf unit land <U>...`: one landing turn for each checkpoint (D-115, D-116, FU-47). The turn merges the
//! units the command named, runs the run's checks once on the merged content, and writes one `unit.land`
//! event for each unit that passed. A reviewed unit the command did not name is never merged: the output
//! lists it, with the command that lands it.

use super::*;
use crate::checks::Attached;
use crate::lock;
use crate::strings;
use crate::strings::t;

/// The start of the subject of the engine's own merge commit: the writer and the reader of the
/// subject both use it, so it is never a key.
const LAND_PREFIX: &str = "Land ";

/// A unit that passes every rule of a landing now.
struct Ready {
    unit: String,
    title: String,
    /// The content of the unit's own working copy, which its last clean review judged.
    content: String,
    wt: PathBuf,
    repo: Repo,
    ub: String,
}

/// A unit merged into the checkpoint's working copy: where the branch stood before and after.
struct Merged {
    r: Ready,
    before: String,
    tip: String,
}

enum Merge {
    Done { before: String, tip: String },
    Conflict,
    Failed(String),
}

/// The failing run of a landing check, as its receipt holds it.
struct Failed {
    check: String,
    receipt: String,
    command: String,
    argv: Vec<String>,
    tests: Vec<String>,
    output_file: String,
}

enum Verdict {
    Pass,
    Fail(Failed),
}

fn because(f: &crate::refusal::Fail) -> String {
    match f {
        crate::refusal::Fail::Refused(r) => r.because.clone(),
        crate::refusal::Fail::Error(e) => e.clone(),
    }
}

fn waits_turn(units: &[String], k: &str) -> Value {
    json!({"unit": units[0], "units": units, "landed": false, "waiting": true, "checkpoint": k,
        "line": t("land_merge.waits.turn", &[("unit", &names(units)), ("checkpoint", k)])})
}

/// The state of the unit as a landing needs it: landed already (the answer), reviewed (nothing), or refused.
fn check_state(st: &State, pl: &Plan, unit: &str) -> R<Option<Value>> {
    if pl.unit(unit).is_none() {
        return Err(refuse(
            strings::t("sweep_core.run_land.check_state.1", &[("unit", unit)]),
            strings::t("sweep_core.run_land.check_state.2", &[]),
            &[&strings::t("sweep_core.run_land.check_state.3", &[])],
            strings::t("sweep_core.run_land.check_state.4", &[]),
        ));
    }
    let cur = st.unit_state(unit).to_string();
    if cur == "landed" {
        return Ok(Some(json!({"unit": unit, "landed": true, "already": true})));
    }
    if cur != "reviewed" {
        return Err(refuse(
            strings::t("sweep_core.run_land.check_state.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_land.check_state.5",
                &[(
                    "v1",
                    &(if cur.is_empty() {
                        strings::t("sweep_core.run_land.check_state.6", &[])
                    } else {
                        cur.to_string()
                    }),
                )],
            ),
            &[
                &strings::t("sweep_core.run_land.check_state.7", &[]),
                &strings::t("sweep_core.run_land.check_state.8", &[]),
            ],
            strings::t("sweep_core.run_land.check_state.9", &[]),
        ));
    }
    Ok(None)
}

/// The units of a landing as one phrase for a refusal or a lock reason: `U-1, U-2`.
fn names(units: &[String]) -> String {
    units.join(", ")
}

/// The command that lands these units together.
pub fn land_command(units: &[String]) -> String {
    format!("bf unit land {}", units.join(" "))
}

pub fn unit_land(p: &Project, unit: &str) -> R<Value> {
    unit_land_all(p, &[unit.to_string()])
}

/// Lands the named units together: one turn on their checkpoint, one run of the checks. Only the named
/// units are merged; a reviewed unit that is ready and not named stays, and the answer lists it.
pub fn unit_land_all(p: &Project, named: &[String]) -> R<Value> {
    // One memo for this call (U-118): see `gitx::memo` for what it keeps and what clears it.
    let _memo = gitx::memo::begin();
    let mut units: Vec<String> = Vec::new();
    for u in named {
        if !units.contains(u) {
            units.push(u.clone());
        }
    }
    if units.is_empty() {
        return Err(refuse(
            t("land_merge.none.what", &[]),
            t("land_merge.none.because", &[]),
            &[&t("land_merge.none.step", &[])],
            t("land_merge.none.worked", &[]),
        ));
    }
    let who = names(&units);
    let st = events::require_chain(p)?;
    gates::refuse_if_drift(
        p,
        &st,
        &strings::t("sweep_core.run_land.unit_land.1", &[("unit", &who)]),
    )?;
    refuse_if_main_moved(p, &st)?;
    need_run(&st)?;
    let pl = plan::load(p)?;
    let mut todo: Vec<String> = Vec::new();
    let mut already: Vec<String> = Vec::new();
    for u in &units {
        // A paused unit does not land: refused before the suite runs, not after it.
        if st.unit_state(u) == "reviewed" && st.units.get(u).is_some_and(|x| x.paused) {
            return Err(refuse_owned(
                t("land_merge.fail.what", &[("unit", u)]),
                t("land_merge.named_paused.because", &[("unit", u)]),
                vec![t("land_merge.named_paused.step", &[("unit", u)])],
                t("land_merge.named_paused.worked", &[]),
            ));
        }
        match check_state(&st, &pl, u)? {
            Some(_) => already.push(u.clone()),
            None => todo.push(u.clone()),
        }
    }
    if todo.is_empty() {
        let mut v = json!({"unit": units[0], "landed": true, "already": true});
        if units.len() > 1 {
            v["units"] = json!(units);
            v["line"] = json!(t("land_merge.line.already", &[("units", &who)]));
        }
        return Ok(v);
    }
    let ck = |u: &str| {
        pl.unit(u)
            .map(|x| s(x, "checkpoint").to_string())
            .unwrap_or_default()
    };
    let k = ck(&todo[0]);
    if todo.iter().any(|u| ck(u) != k) {
        return Err(several_checkpoints(&todo, &ck));
    }
    // One turn for each checkpoint: a second landing waits behind it and counts as no attempt.
    let Some(_turn) = lock::turn(p, &k)? else {
        return Ok(waits_turn(&todo, &k));
    };
    let mut marked = false;
    let res = run_turn(p, &todo, &k, &mut marked);
    if res.is_err() && marked {
        // Whatever stopped the turn, its own merges go back; a refusal about the branch keeps the mark.
        if let (Ok(_g), Ok(st), Ok(pl)) = (
            lock::engine(
                p,
                &strings::t(
                    "sweep_core.run_land.unit_land.1",
                    &[("unit", &names(&todo))],
                ),
            ),
            events::replay(p),
            plan::load(p),
        ) {
            let _ = recover(p, &st, &pl, &k, &names(&todo));
        }
    }
    let mut res = res?;
    if !already.is_empty() {
        res["already_landed"] = json!(already);
        if let Some(l) = res["line"].as_str().map(str::to_string) {
            let note = t("land_merge.line.already", &[("units", &names(&already))]);
            res["line"] = json!(format!("{l}\n{note}"));
        }
    }
    Ok(res)
}

/// Units of more than one checkpoint named in one landing: one landing merges into one checkpoint branch.
pub fn several_checkpoints(todo: &[String], ck: &dyn Fn(&str) -> String) -> crate::refusal::Fail {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for u in todo {
        let k = ck(u);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(u.clone()),
            None => groups.push((k, vec![u.clone()])),
        }
    }
    let list: Vec<String> = groups
        .iter()
        .map(|(k, us)| {
            t(
                "land_merge.several.in",
                &[("units", &names(us)), ("checkpoint", k)],
            )
        })
        .collect();
    let steps: Vec<String> = groups
        .iter()
        .map(|(k, us)| {
            t(
                "land_merge.several.step",
                &[("checkpoint", k), ("command", &land_command(us))],
            )
        })
        .collect();
    refuse_owned(
        t("land_merge.several.what", &[("units", &names(todo))]),
        t("land_merge.several.because", &[("list", &list.join("; "))]),
        steps,
        t("land_merge.several.worked", &[]),
    )
}

/// Why no turn opens now: a sync of the main branch, a fix or a review round of the checkpoint is open.
pub fn open_reason(p: &Project, st: &State, k: &str) -> Option<&'static str> {
    if st.sync_open.as_ref().is_some_and(|x| x.checkpoint == k) {
        Some("sync")
    } else if st.ck_fix.as_ref().is_some_and(|x| x.checkpoint == k) {
        Some("fix")
    } else if crate::ckreview::rounds(p, k)
        .ok()
        .and_then(|rs| rs.last().map(|r| r.result.is_none()))
        .unwrap_or(false)
    {
        Some("review")
    } else {
        None
    }
}

/// The line of a unit that waits for an open turn of its checkpoint. A review round that cannot go on yet (not
/// every unit of the checkpoint has landed) also names the human's way out.
pub fn wait_line(
    p: &Project,
    st: &State,
    pl: &plan::Plan,
    unit: &str,
    k: &str,
    why: &str,
) -> String {
    let w = t(&format!("land_merge.waits.why.{why}"), &[]);
    let mut line = t(
        "land_merge.waits.open",
        &[("unit", unit), ("why", &w), ("checkpoint", k)],
    );
    let _ = p;
    let all_landed = pl
        .units
        .iter()
        .filter(|x| s(x, "checkpoint") == k)
        .all(|x| st.unit_state(s(x, "id")) == "landed");
    if why == "review" && !all_landed {
        line.push(' ');
        line.push_str(&t("land_merge.waits.abort_hint", &[("checkpoint", k)]));
    }
    line
}

/// Test seam: hold the turn open at a named point until the process's input ends.
pub(crate) fn hold_point(name: &str, k: &str) {
    if std::env::var("BF_HOLD_AT").is_ok_and(|v| v == name) {
        eprintln!("{}", t("land_merge.hold.line", &[("checkpoint", k)]));
        let mut sink = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut sink);
    }
}

fn run_turn(p: &Project, units: &[String], k: &str, marked: &mut bool) -> R<Value> {
    // The units the command named: only these are merged. `unit` is the first of them and stands in the
    // answer's `unit` field; `who` names them all in a lock reason or a refusal.
    let unit = units[0].as_str();
    let who = names(units);
    hold_point("land-before-lock", k);
    let eng = lock::engine(
        p,
        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
    )?;
    // The branches `unit_land` read before the lock may have moved while this landing waited for it:
    // another process writes them too. The branch reads and counts are read again under the lock.
    let top = p.copy_dir(k);
    gitx::memo::unlocked(&top);
    let st = events::require_chain(p)?;
    gates::refuse_if_drift(
        p,
        &st,
        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
    )?;
    // Dropped call (U-118): only the `rev-list --count` between the recorded commit and the main tip,
    // two commit ids, comes from the memo, since no write changes it.
    refuse_if_main_moved(p, &st)?;
    let run = need_run(&st)?;
    let pl = plan::load(p)?;
    // A review round left open on content that has changed, or with a unit no longer landed, can never be
    // reported on: the engine ends it, so landing does not wait for it for good (FU-56).
    let st = if crate::ckreview::void_stale(p, &st, &pl, k)? {
        events::require_chain(p)?
    } else {
        st
    };
    // A named unit that landed while this command waited for the lock needs no landing.
    let mut named: Vec<String> = Vec::new();
    for u in units {
        if check_state(&st, &pl, u)?.is_none() {
            named.push(u.clone());
        }
    }
    if named.is_empty() {
        return Ok(json!({"unit": unit, "landed": true, "already": true}));
    }
    // The units' own rules come first: a refusal about a named unit is more to the point than a wait.
    let receipts = evidence::load_receipts(p)?;
    let mut mine: Vec<Ready> = Vec::new();
    for u in &named {
        mine.push(ready(p, &st, &pl, &receipts, u, true)?);
    }
    if let Some(why) = open_reason(p, &st, k) {
        return Ok(
            json!({"unit": unit, "units": units, "landed": false, "waiting": true, "checkpoint": k,
            "line": wait_line(p, &st, &pl, &who, k, why)}),
        );
    }
    recover(p, &st, &pl, k, &who)?;

    // The turn holds the named units, in plan order. A reviewed unit of the checkpoint that the command did
    // not name is never merged: when it passes the rules of a landing it is listed as ready, and it stays.
    let mut turn: Vec<Ready> = Vec::new();
    let mut left: Vec<(String, String)> = Vec::new();
    let mut ready_unnamed: Vec<String> = Vec::new();
    for cu in pl.units.iter().filter(|x| s(x, "checkpoint") == k) {
        let id = s(cu, "id");
        if st.unit_state(id) != "reviewed" {
            continue;
        }
        // Dropped calls (U-118): a named unit passed every rule above, under the same engine lock, on the
        // same log, plan and receipts. Since then the engine committed its copy (which changes no file, so
        // neither its content hash nor what its review judged) and put back only the checkpoint's copy, so
        // asking again (its content hash and `git status`) cannot answer otherwise.
        if let Some(i) = mine.iter().position(|r| r.unit == id) {
            turn.push(mine.remove(i));
            continue;
        }
        if st.units.get(id).is_some_and(|x| x.paused) {
            left.push((id.to_string(), t("land_merge.left.paused", &[])));
            continue;
        }
        match ready(p, &st, &pl, &receipts, id, false) {
            Ok(_) => ready_unnamed.push(id.to_string()),
            Err(f) => left.push((id.to_string(), because(&f))),
        }
    }
    let cpb = p.checkpoint_branch(k);

    // The mark: where each checkpoint branch stands and which units the turn holds, before the first merge.
    let mut cps: Vec<(Repo, PathBuf)> = Vec::new();
    // Dropped calls (U-118): the `show-ref` of the main branch and of the checkpoint branch in
    // `ensure_checkpoint_worktree` come from the branch read taken under this engine lock; since it, the
    // engine only committed the units' copies, which moves their own branches and creates or removes
    // none, and no other process writes a branch while the lock is held.
    for r in &turn {
        if !cps.iter().any(|c| c.0.name == r.repo.name) {
            let wt = ensure_checkpoint_worktree(p, k, &r.repo)?;
            cps.push((r.repo.clone(), wt));
        }
    }
    let cpwt_of = |name: &str| -> PathBuf {
        cps.iter()
            .find(|c| c.0.name == name)
            .map(|c| c.1.clone())
            .unwrap_or_default()
    };
    let mut heads: Vec<(String, String)> = Vec::new();
    for (repo, wt) in &cps {
        heads.push((repo.name.clone(), gitx::must(wt, &["rev-parse", "HEAD"])?));
    }
    fs::write(
        lock::turn_mark(p, k),
        serde_json::to_string_pretty(&json!({
            "checkpoint": k,
            "units": turn.iter().map(|r| r.unit.clone()).collect::<Vec<_>>(),
            "heads": heads.iter().map(|(n, c)| json!({"repo": n, "commit": c})).collect::<Vec<_>>(),
        }))
        .unwrap_or_default(),
    )?;
    *marked = true;
    // The turn's merges sit on a detached head: the checkpoint branch itself stays where it was until the
    // turn passes, so no automatic sync of another unit can take in a merge that is later put back.
    for (r, wt) in &cps {
        under_repo(p, &r.name, || {
            gitx::must_moving(wt, &["checkout", "-q", "--detach"], &[], true)
        })?;
    }

    // The merge: each unit into the checkpoint's own working copy, in order. No event yet.
    let mut merged: Vec<Merged> = Vec::new();
    let mut conflicted: Vec<Ready> = Vec::new();
    // Where each copy's head stands while no merge has moved it yet: the mark's commit, since
    // `checkout --detach` keeps the head on the commit it was on.
    let mut at: Vec<(String, String)> = heads.clone();
    for r in turn {
        let known = at
            .iter()
            .position(|(n, _)| n == &r.repo.name)
            .map(|i| at.remove(i).1);
        let merge = under_repo(p, &r.repo.name, || {
            merge_one(&cpwt_of(&r.repo.name), &r, known)
        })?;
        match merge {
            Merge::Done { before, tip } => merged.push(Merged { r, before, tip }),
            Merge::Conflict => conflicted.push(r),
            Merge::Failed(why) => {
                let why = t(
                    "land_merge.left.merge_failed",
                    &[("checkpoint", &cpb), ("why", &why)],
                );
                // A named unit that cannot be merged refuses the landing; the turn's merges go back.
                return Err(merge_refused(units, &r.unit, why));
            }
        }
    }
    crash_point("land-detached");

    // The check, once, with only the turn's lock held.
    drop(eng);
    gitx::memo::unlocked(&top);
    hold_point("land-turn", k);
    let mut landed: Vec<(Ready, String, String)> = Vec::new();
    let mut blamed: Vec<(Ready, Failed)> = Vec::new();
    if !merged.is_empty() {
        let several = merged.len() > 1;
        let (content, verdict) = {
            let refs: Vec<&Ready> = merged.iter().map(|m| &m.r).collect();
            let suite = suite_for(p, &pl, &st, k, &refs);
            run_landing(p, &suite, &top, &refs, !several)?
        };
        match verdict {
            Verdict::Pass => {
                for m in merged {
                    landed.push((m.r, m.tip, content.clone()));
                }
            }
            Verdict::Fail(failed) if !several => {
                let m = merged.into_iter().next().unwrap();
                {
                    let _g = lock::engine(
                        p,
                        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
                    )?;
                    under_repo(p, &m.r.repo.name, || {
                        gitx::must(&cpwt_of(&m.r.repo.name), &["reset", "--hard", &m.before])
                    })?;
                }
                blamed.push((m.r, failed));
            }
            Verdict::Fail(_) => {
                // Several units failed together: the branch goes back to the mark and the units land one at a
                // time in the same order, each with its own run.
                let again: Vec<Ready> = merged.into_iter().map(|m| m.r).collect();
                {
                    let _g = lock::engine(
                        p,
                        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
                    )?;
                    put_back(p, &pl, k, &heads)?;
                }
                for r in again {
                    let cpwt = cpwt_of(&r.repo.name);
                    let step = {
                        let _g = lock::engine(
                            p,
                            &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
                        )?;
                        under_repo(p, &r.repo.name, || merge_one(&cpwt, &r, None))?
                    };
                    match step {
                        Merge::Conflict => conflicted.push(r),
                        Merge::Failed(why) => {
                            let why = t(
                                "land_merge.left.merge_failed",
                                &[("checkpoint", &cpb), ("why", &why)],
                            );
                            // A named unit neither lands nor waits: it is refused, as at the first merge.
                            return Err(merge_refused(units, &r.unit, why));
                        }
                        Merge::Done { before, tip } => {
                            let (content, v) = {
                                let suite = suite_for(p, &pl, &st, k, &[&r]);
                                run_landing(p, &suite, &top, &[&r], true)?
                            };
                            match v {
                                Verdict::Pass => landed.push((r, tip, content)),
                                Verdict::Fail(failed) => {
                                    let _g = lock::engine(
                                        p,
                                        &strings::t(
                                            "sweep_core.run_land.run_turn.1",
                                            &[("unit", &who)],
                                        ),
                                    )?;
                                    under_repo(p, &r.repo.name, || {
                                        gitx::must(&cpwt, &["reset", "--hard", &before])
                                    })?;
                                    blamed.push((r, failed));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // The outcome: one `unit.land` event for each unit, in order; then the mark goes.
    let _eng = lock::engine(
        p,
        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
    )?;
    // The log and the branches are read again: the suite ran for a long time without the engine lock.
    gitx::memo::unlocked(&top);
    let st3 = events::require_chain(p)?;
    gates::refuse_if_drift(
        p,
        &st3,
        &strings::t("sweep_core.run_land.run_turn.1", &[("unit", &who)]),
    )?;
    // The branches are read anew here. Dropped call (U-118): only its `rev-list --count` between the
    // recorded commit and the main tip, two commit ids, comes from the memo, since no write changes it.
    refuse_if_main_moved(p, &st3)?;
    for (r, _, _) in &landed {
        if let Some(why) = changed_since(p, &st3, &r.unit) {
            abandon(p, &pl, k, &cpb, &heads)?;
            let _ = fs::remove_file(lock::turn_mark(p, k));
            *marked = false;
            return Err(refuse_owned(
                t("land_merge.recheck.what", &[("unit", &who)]),
                t(
                    "land_merge.recheck.because",
                    &[("unit", &r.unit), ("why", &why)],
                ),
                vec![t(
                    "land_merge.recheck.step",
                    &[("command", &land_command(units))],
                )],
                t("land_merge.recheck.worked", &[]),
            ));
        }
    }
    // Only now does each checkpoint branch move, to where the turn's merges end.
    // It moves the checkpoint branch to the commit the copy already has out, so no file of the copy
    // changes: the copy's hash from the check stays in the memo for the events below.
    for (r, wt) in &cps {
        under_repo(p, &r.name, || {
            gitx::must_moving(wt, &["checkout", "-q", "-B", &cpb, "HEAD"], &[&cpb], false)
        })?;
    }
    crash_point("land-after-merge");
    for (r, tip, merged_hash) in &landed {
        events::append(
            p,
            "unit.land",
            json!({"unit": r.unit, "repo": r.repo.name, "checkpoint": k, "hash": r.content,
                "merged_hash": merged_hash, "merge": &tip[..tip.len().min(7)], "tip": tip, "run": run}),
        )?;
    }
    let _ = fs::remove_file(lock::turn_mark(p, k));
    *marked = false;
    // Each landed unit's working copy goes; one that holds something stays and says why.
    // Dropped call (U-118): its `show-ref` of the unit's branch comes from the branch read after the
    // check; since it, only the checkpoint branch moved.
    let mut cleaned: Vec<(String, cleanup::Removal)> = Vec::new();
    for (r, _, _) in &landed {
        if let Ok(x) = cleanup::remove_unit_copy(p, &r.unit) {
            cleaned.push((r.unit.clone(), x));
        }
    }

    // A named unit that did not land, with what the refusal says about it.
    let mut failed: Vec<(String, crate::refusal::Fail)> = Vec::new();
    for (r, fl) in &blamed {
        let named = if fl.tests.is_empty() {
            t("land_merge.fail.none", &[])
        } else {
            fl.tests.join(", ")
        };
        let rerun = crate::failing::rerun_command(&fl.argv, &fl.tests);
        let mut more = vec![t(
            "land_merge.fail.receipt",
            &[("receipt", fl.receipt.as_str())],
        )];
        match &rerun {
            Some(c) => more.push(t("land_merge.fail.rerun", &[("command", c.as_str())])),
            None if !fl.tests.is_empty() => more.push(t(
                "land_merge.fail.no_rerun",
                &[("command", fl.command.as_str())],
            )),
            None => {}
        }
        if !fl.output_file.is_empty() {
            more.push(t(
                "land_merge.fail.output",
                &[("path", fl.output_file.as_str())],
            ));
        }
        let more = more.join(" ");
        let check = &fl.check;
        let vals = [
            ("unit", r.unit.as_str()),
            ("checkpoint", cpb.as_str()),
            ("check", check.as_str()),
            ("tests", named.as_str()),
            ("more", more.as_str()),
        ];
        events::append(
            p,
            "unit.report",
            json!({
                "unit": r.unit, "result": "suite", "role": "engine", "from": "reviewed",
                "to": "fixing", "note": t("land_merge.fail.note", &vals), "cost": 0.0,
                "findings": [], "checkpoint": k,
            }),
        )?;
        let st2 = events::replay(p)?;
        let _ = unit_sync::take_in_for_land(p, &st2, &r.unit);
        p.write_guard()?;
        brief::write_brief(p, &r.unit, "builder");
        failed.push((
            r.unit.clone(),
            refuse_owned(
                t("land_merge.fail.what", &[("unit", &r.unit)]),
                t("land_merge.fail.because", &vals),
                vec![t("land_merge.fail.step", &vals)],
                t("land_merge.fail.worked", &[]),
            ),
        ));
    }
    // A merge that conflicted is tried again against the branch as the turn left it: only a conflict
    // that is still there sends the unit to its builder.
    for r in &conflicted {
        match conflict_files(&r.repo.path, &cpb, &r.ub) {
            Some(files) => {
                if let Err(f) = back_to_builder(p, &r.unit, k, &cpb, files) {
                    failed.push((r.unit.clone(), f));
                }
            }
            None => failed.push((
                r.unit.clone(),
                refuse_owned(
                    t("land_merge.fail.what", &[("unit", &r.unit)]),
                    t("land_merge.left.conflict_gone", &[]),
                    vec![t("land_merge.left.step", &[("unit", &r.unit)])],
                    t("land_merge.left.worked", &[]),
                ),
            )),
        }
    }
    crate::scope::wait::resume_waiting(p)?;
    p.write_guard()?;
    let landed_now: Vec<String> = landed.iter().map(|l| l.0.unit.clone()).collect();
    if !failed.is_empty() {
        return Err(combine_failures(units, failed, &landed_now));
    }
    let Some((me, tip, merged_hash)) = landed.first() else {
        return Ok(json!({"unit": unit, "landed": false}));
    };
    let lead = me.unit.as_str();
    let mut lines = if landed.len() == 1 {
        vec![t(
            "land_merge.line.landed",
            &[("unit", lead), ("branch", &cpb)],
        )]
    } else {
        vec![t(
            "land_merge.line.together",
            &[("units", &names(&landed_now)), ("branch", &cpb)],
        )]
    };
    if !ready_unnamed.is_empty() {
        let key = if ready_unnamed.len() == 1 {
            "land_merge.line.ready_stays.one"
        } else {
            "land_merge.line.ready_stays.many"
        };
        lines.push(t(
            key,
            &[
                ("units", &names(&ready_unnamed)),
                ("command", &land_command(&ready_unnamed)),
            ],
        ));
    }
    for (u, why) in &left {
        lines.push(t("land_merge.line.left", &[("unit", u), ("reason", why)]));
    }
    let mut removed = Value::Null;
    let mut kept = Value::Null;
    for (u, x) in &cleaned {
        let line = match x {
            cleanup::Removal::Removed(path) => {
                let at = path.to_string_lossy();
                if u == lead {
                    removed = json!(at);
                }
                t("cleanup.line.removed", &[("unit", u), ("path", &at)])
            }
            cleanup::Removal::Kept(why) => {
                if u == lead {
                    kept = json!(why);
                }
                t("cleanup.line.kept", &[("unit", u), ("reason", why)])
            }
        };
        lines.push(line);
    }
    Ok(json!({
        "removed": removed, "kept": kept,
        "unit": lead, "landed": true, "checkpoint": k, "branch": cpb, "merge": &tip[..tip.len().min(7)],
        "content_hash": me.content, "merged_hash": merged_hash,
        "landed_units": landed_now,
        "ready_not_landed": ready_unnamed,
        "land_command": if ready_unnamed.is_empty() { Value::Null } else { json!(land_command(&ready_unnamed)) },
        "left": left.iter().map(|(u, w)| json!({"unit": u, "reason": w})).collect::<Vec<_>>(),
        "line": lines.join("\n"),
    }))
}

/// A named unit that git cannot merge refuses the landing, and with it every other unit the command
/// named: none of them landed, and the way on lands the others again.
fn merge_refused(units: &[String], unit: &str, why: String) -> crate::refusal::Fail {
    if units.len() == 1 {
        return refuse_owned(
            t("land_merge.fail.what", &[("unit", unit)]),
            why,
            vec![t("land_merge.left.step", &[("unit", unit)])],
            t("land_merge.left.worked", &[]),
        );
    }
    refuse_owned(
        t("land_merge.fail.what", &[("unit", unit)]),
        format!(
            "{why} {}",
            t(
                "land_merge.several.none_landed",
                &[("units", &names(units))]
            )
        ),
        vec![t("land_merge.left.step", &[("unit", &units.join(" "))])],
        t("land_merge.left.worked", &[]),
    )
}

/// Several named units, some of which did not land: one refusal that names each of them and says which
/// landed. With one failure and nothing landed it is that failure as it stands.
fn combine_failures(
    units: &[String],
    mut failed: Vec<(String, crate::refusal::Fail)>,
    landed: &[String],
) -> crate::refusal::Fail {
    if failed.len() == 1 && landed.is_empty() {
        return failed.remove(0).1;
    }
    let mut because: Vec<String> = Vec::new();
    let mut steps: Vec<String> = Vec::new();
    for (u, f) in failed {
        match f {
            crate::refusal::Fail::Refused(r) => {
                because.push(format!("{u}: {}", r.because));
                steps.extend(r.do_this);
            }
            crate::refusal::Fail::Error(e) => because.push(format!("{u}: {e}")),
        }
    }
    let mut why = because.join("; ");
    if !landed.is_empty() {
        why.push(' ');
        why.push_str(&t(
            "land_merge.several.landed",
            &[("units", &names(landed))],
        ));
    }
    if steps.is_empty() {
        steps.push(t("land_merge.several.status_step", &[]));
    }
    refuse_owned(
        t("land_merge.several.what", &[("units", &names(units))]),
        why,
        steps,
        t("land_merge.several.worked", &[]),
    )
}

/// Whether a reviewed unit passes every rule of a landing now. Asking changes nothing.
pub(crate) fn passes_landing_rules(
    p: &Project,
    st: &State,
    pl: &Plan,
    receipts: &[Receipt],
    unit: &str,
) -> bool {
    ready(p, st, pl, receipts, unit, false).is_ok()
}

/// The rules a landing applies to one unit. For the unit asked for a refusal acts (R-95 sends it back to
/// review); for another unit it only says why the unit waits.
fn ready(
    p: &Project,
    st: &State,
    pl: &Plan,
    receipts: &[Receipt],
    unit: &str,
    requested: bool,
) -> R<Ready> {
    let u = pl.unit(unit).cloned().unwrap_or_default();
    let open: Vec<String> = p
        .list_records(schema::kind_by_name("finding"))?
        .iter()
        .filter(|f| s(f, "unit") == unit && is_open(f))
        .map(|f| s(f, "id").to_string())
        .collect();
    if !open.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_land.ready.2",
                &[("v1", &open.join(", ").to_string())],
            ),
            &[&strings::t("sweep_core.run_land.ready.3", &[])],
            strings::t("sweep_core.run_land.ready.4", &[]),
        ));
    }
    if let Some(why) = crate::wavecheck::land_blocker(pl, st, unit) {
        return Err(refuse(
            strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
            why,
            &[
                &strings::t("sweep_core.run_land.ready.5", &[]),
                &strings::t("sweep_core.run_land.ready.6", &[]),
            ],
            strings::t("sweep_core.run_land.ready.7", &[]),
        ));
    }
    let repo = p.repo_of_unit(&u)?.clone();
    let ub = p.unit_branch(unit);
    let wt = p.copy_dir(unit);
    // A branch moved by hand away from what the engine left is never landed (TH-8).
    let step = crate::strings::t("git.step.land", &[("unit", unit)]);
    refuse_moved(p, st, &repo, unit, &ub, &step)?;
    let ck = s(&u, "checkpoint");
    refuse_moved(p, st, &repo, ck, &p.checkpoint_branch(ck), &step)?;
    if !wt.join(".git").exists() {
        return Err(refuse(
            strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
            strings::t("sweep_core.run_land.ready.8", &[]),
            &[&strings::t("sweep_core.run_land.ready.9", &[])],
            strings::t("sweep_core.run_land.ready.10", &[]),
        ));
    }
    if pl.unit_checks(unit).is_empty() {
        return Err(refuse(
            strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
            strings::t("sweep_core.run_land.ready.11", &[]),
            &[&strings::t("sweep_core.run_land.ready.12", &[])],
            strings::t("sweep_core.run_land.ready.13", &[]),
        ));
    }
    let content = p.content_hash(&wt)?;
    // R-95: the unit lands only on the content its last clean review judged, or the engine's clean merge of it.
    if let Some(r) = st.units.get(unit).and_then(|u| u.review_rounds.last()) {
        let judged = s(r, "content").to_string();
        if s(r, "result") == "built"
            && !judged.is_empty()
            && judged != content
            && !clean_engine_merge(p, unit, &wt, s(r, "head"))
        {
            let short = |h: &str| h[..12.min(h.len())].to_string();
            let round = r["round"].as_u64().unwrap_or(0);
            let why = strings::t(
                "sweep_core.run_land.ready.20",
                &[
                    ("v1", &short(&content).to_string()),
                    ("round", &round.to_string()),
                    ("v3", &short(&judged).to_string()),
                ],
            );
            if !requested {
                return Err(refuse(
                    strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
                    why,
                    &[&t("land_merge.left.review_step", &[("unit", unit)])],
                    t("land_merge.left.review_worked", &[]),
                ));
            }
            events::append(
                p,
                "unit.report",
                json!({
                    "unit": unit, "result": "changed", "role": "engine", "from": "reviewed",
                    "to": "review", "note": strings::t("sweep_core.run_land.ready.21", &[("round", &round.to_string())]),
                    "cost": 0.0, "findings": [],
                    "judged_content": judged, "changed_content": content,
                }),
            )?;
            brief::write_brief(p, unit, "reviewer");
            p.write_guard()?;
            return Err(refuse(
                strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
                why,
                &[
                    &strings::t("sweep_core.run_land.ready.14", &[("unit", unit)]),
                    &strings::t("sweep_core.run_land.ready.15", &[]),
                    &strings::t("sweep_core.run_land.ready.16", &[("unit", unit)]),
                ],
                strings::t("sweep_core.run_land.ready.17", &[]),
            ));
        }
    }
    let missing: Vec<String> = evidence::unit_landing_needs(p, pl, st, receipts, unit, &content)
        .into_iter()
        .filter(|n| n.met.is_none())
        .map(|n| n.line)
        .collect();
    if !missing.is_empty() {
        let mut steps = missing;
        steps.push(strings::t(
            "sweep_core.run_land.ready.22",
            &[("unit", unit)],
        ));
        return Err(refuse_owned(
            strings::t("sweep_core.run_land.ready.1", &[("unit", unit)]),
            strings::t(
                "sweep_core.run_land.ready.18",
                &[("v1", &content[..12.min(content.len())])],
            ),
            steps,
            strings::t("sweep_core.run_land.ready.19", &[]),
        ));
    }
    // Only a unit the landing will merge is committed; asking whether another one is ready changes nothing.
    if requested && gitx::has_uncommitted(&wt) {
        gitx::add_all_without_junk(&wt)?;
        // It moves the unit's branch, the one its copy has out; a commit creates and removes no branch.
        under_repo(p, &repo.name, || {
            gitx::must_moving(
                &wt,
                &["commit", "-q", "-m", &format!("{unit}: {}", s(&u, "title"))],
                &[&ub],
                true,
            )
        })?;
    }
    let cpb = p.checkpoint_branch(s(&u, "checkpoint"));
    crate::scope::landing_check(st, unit, &repo.path, &format!("{cpb}...{ub}"))?;
    Ok(Ready {
        unit: unit.to_string(),
        title: s(&u, "title").to_string(),
        content,
        wt,
        repo,
        ub,
    })
}

/// The unit's head is reached from the head its review judged by merges of the checkpoint branch that
/// the engine made without a conflict (`unit.sync`), and nothing else.
pub fn clean_engine_merge(p: &Project, unit: &str, wt: &Path, judged_head: &str) -> bool {
    if judged_head.is_empty() || gitx::has_uncommitted(wt) {
        return false;
    }
    let Ok(log) = events::load_log(p) else {
        return false;
    };
    let made: Vec<String> = log
        .events
        .iter()
        .filter(|e| {
            e["kind"] == "unit.sync"
                && s(e, "unit") == unit
                && s(e, "how") == "merge"
                && str_list(e, "conflicts").is_empty()
        })
        .map(|e| s(e, "commit").to_string())
        .collect();
    let Ok(chain) = gitx::must(
        wt,
        &[
            "rev-list",
            "--first-parent",
            &format!("{judged_head}..HEAD"),
        ],
    ) else {
        return false;
    };
    let chain: Vec<&str> = chain.lines().collect();
    !chain.is_empty()
        && chain.iter().all(|c| made.iter().any(|m| m == c))
        && gitx::is_ancestor(wt, judged_head, "HEAD")
}

/// Merge one unit into the checkpoint's working copy with the `Land <U>` commit. A merge that does not
/// finish leaves the working copy exactly as it was.
/// `known` is the commit the head stands on when the caller knows it without asking git.
fn merge_one(cpwt: &Path, r: &Ready, known: Option<String>) -> R<Merge> {
    // Dropped call (U-118): with `known`, the `rev-parse HEAD` of the mark answered it, and only a
    // `checkout --detach`, which keeps the commit, ran in the copy since.
    let before = match known {
        Some(c) => c,
        None => gitx::must(cpwt, &["rev-parse", "HEAD"])?,
    };
    if gitx::is_ancestor(cpwt, &r.ub, "HEAD") {
        return Ok(Merge::Done {
            tip: gitx::must(cpwt, &["rev-parse", "HEAD"])?,
            before,
        });
    }
    let out = gitx::run(
        cpwt,
        &[
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            &format!("{LAND_PREFIX}{}: {}", r.unit, r.title),
            &r.ub,
        ],
        &[],
    )?;
    if out.ok {
        return Ok(Merge::Done {
            tip: gitx::must(cpwt, &["rev-parse", "HEAD"])?,
            before,
        });
    }
    let _ = gitx::run(cpwt, &["merge", "--abort"], &[]);
    let _ = gitx::run(cpwt, &["reset", "--hard", &before], &[]);
    let conflict = out.stdout.contains("CONFLICT")
        || out.stdout.contains("Automatic merge failed")
        || out.stderr.contains("CONFLICT");
    if conflict {
        Ok(Merge::Conflict)
    } else {
        Ok(Merge::Failed(
            out.stderr.lines().next().unwrap_or("").to_string(),
        ))
    }
}

/// The files that a merge of the unit's branch into the checkpoint branch would leave in conflict now,
/// or none when it merges cleanly. Nothing is changed.
fn conflict_files(repo: &Path, cpb: &str, ub: &str) -> Option<Vec<String>> {
    let o = gitx::run(
        repo,
        &["merge-tree", "--write-tree", "--name-only", cpb, ub],
        &[],
    )
    .ok()?;
    if o.ok {
        return None;
    }
    let mut lines = o.stdout.lines();
    let first = lines.next()?.trim();
    if first.len() < 40 || !first.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let files: Vec<String> = lines
        .take_while(|l| !l.trim().is_empty())
        .map(String::from)
        .collect();
    (!files.is_empty()).then_some(files)
}

/// The run's checks of the turn: the list that applies to a unit of it, and the unit the runs are written
/// for. A unit that names its tests has them in the suite's place, so a unit that names none is taken.
struct Suite {
    exec: String,
    list: Vec<Attached>,
    /// Where a check from the unit's own list runs: the copy of the unit's repository inside a checkpoint of
    /// several repositories, as in the unit's own working copy. `None` runs everything in the checkpoint's
    /// folder. A check the checkpoint record names (`unit_checks`) always runs in the checkpoint's folder.
    repo_dir: Option<PathBuf>,
}

impl Suite {
    fn dir_for<'a>(&'a self, a: &Attached, top: &'a Path) -> &'a Path {
        match (&self.repo_dir, a.source) {
            (Some(d), s) if s != "checkpoint" => d.as_path(),
            _ => top,
        }
    }
}

fn suite_for(p: &Project, pl: &Plan, st: &State, k: &str, units: &[&Ready]) -> Suite {
    // The runs are recorded under a unit of the turn, never another. The landing runs the full suite of the
    // list, not the tests a unit names in its place (R-62 is for a unit's own check).
    let exec = units.first().map(|r| r.unit.clone()).unwrap_or_default();
    let mut list = crate::checks::attached_for_unit(p, pl, st, &exec).0;
    // Each suite entry runs its own listed command.
    for a in list.iter_mut().filter(|a| a.kind == "suite") {
        if let Some(c) = evidence::listed_command(p, pl, st, &exec, &a.id()) {
            a.command = c;
        }
    }
    // In a checkpoint of several repositories each repository has its own copy under the checkpoint's folder,
    // and a unit's own commands are written for its repository's root.
    let repo_dir = units.first().and_then(|r| {
        let several = checkpoint_repos(p, pl, k)
            .map(|v| v.len() > 1)
            .unwrap_or(false);
        several
            .then(|| checkpoint_wt(p, pl, k, &r.repo).ok())
            .flatten()
    });
    Suite {
        exec,
        list,
        repo_dir,
    }
}

fn failing_names(r: &Value) -> Vec<String> {
    let mut v: Vec<String> = r["failing_tests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["name"].as_str().map(String::from))
        .collect();
    if v.is_empty() {
        v = evidence::failing_tests(s(r, "output_tail"))
            .into_iter()
            .map(|(n, _)| n)
            .collect();
    }
    v
}

/// A passing receipt of the same run (`evidence::find_run`) that may be used again at landing: its sandbox
/// names no compile cache, because landing decides what enters the checkpoint (D-104, TH-20).
pub fn reusable_run(receipts: &[Receipt], keys: &[evidence::RunKey]) -> bool {
    keys.iter()
        .filter_map(|k| evidence::find_run(receipts, k))
        .any(|r| r.passes() && !s(&r.v, "sandbox").contains("compile-cache"))
}

/// `run_checks` with the runner told that this is a landing run.
fn run_landing(
    p: &Project,
    suite: &Suite,
    top: &Path,
    units: &[&Ready],
    retry: bool,
) -> R<(String, Verdict)> {
    evidence::landing_run(true);
    let r = run_checks(p, suite, top, units, retry);
    evidence::landing_run(false);
    r
}

/// Each check of the suite on the content now in `top`, through the evidence runner. A passing receipt of the
/// same command on the same content is used again, unless its sandbox names a compile cache; the turn's own
/// run never uses the cache. With `retry`, a failing run is run once more on the same content before the
/// unit is blamed, and both receipts are kept.
fn run_checks(
    p: &Project,
    suite: &Suite,
    top: &Path,
    units: &[&Ready],
    retry: bool,
) -> R<(String, Verdict)> {
    let content = p.content_hash(top)?;
    let reason = t("land_merge.rerun.reason", &[]);
    for a in &suite.list {
        let (id, argv) = (a.id(), a.command.clone());
        let dir = suite.dir_for(a, top);
        let receipts = evidence::load_receipts(p)?;
        let mut keys = vec![evidence::run_key(p, &argv, &content, dir)];
        keys.extend(
            units
                .iter()
                .map(|r| evidence::run_key(p, &argv, &content, &r.wt)),
        );
        if reusable_run(&receipts, &keys) {
            continue;
        }
        let mut tries = if retry { 2 } else { 1 };
        loop {
            let attempt = evidence::next_attempt(p, &id, &argv, dir)?;
            let repeat = (attempt > 1).then_some((attempt, reason.as_str()));
            let r = evidence::run_with(p, &id, Some(&suite.exec), &argv, dir, repeat)?;
            if r["exit"].as_i64() == Some(0) {
                break;
            }
            tries -= 1;
            if tries == 0 {
                return Ok((
                    content,
                    Verdict::Fail(Failed {
                        check: id,
                        receipt: s(&r, "id").to_string(),
                        command: s(&r, "command").to_string(),
                        argv: argv.clone(),
                        tests: failing_names(&r),
                        output_file: s(&r, "output_file").to_string(),
                    }),
                ));
            }
        }
    }
    Ok((content, Verdict::Pass))
}

/// Why a unit of the turn may no longer land: it is no longer reviewed, it has an open finding or it is paused.
fn changed_since(p: &Project, st: &State, unit: &str) -> Option<String> {
    if st.unit_state(unit) != "reviewed" {
        return Some(t("land_merge.recheck.state", &[]));
    }
    if st.units.get(unit).is_some_and(|x| x.paused) {
        return Some(t("land_merge.left.paused", &[]));
    }
    let open = p
        .list_records(schema::kind_by_name("finding"))
        .ok()?
        .iter()
        .filter(|f| s(f, "unit") == unit && is_open(f))
        .map(|f| s(f, "id").to_string())
        .collect::<Vec<_>>();
    (!open.is_empty()).then(|| t("land_merge.recheck.findings", &[("ids", &open.join(", "))]))
}

/// Give a turn up: every checkpoint branch is as it was and checked out again.
fn abandon(p: &Project, pl: &Plan, k: &str, cpb: &str, heads: &[(String, String)]) -> R<()> {
    put_back(p, pl, k, heads)?;
    for (name, _) in heads {
        if let Some(repo) = p.repos.iter().find(|r| &r.name == name) {
            let wt = checkpoint_wt(p, pl, k, repo)?;
            if wt.join(".git").exists() {
                under_repo(p, name, || gitx::must(&wt, &["checkout", "-q", "-f", cpb]))?;
            }
        }
    }
    Ok(())
}

/// Put each repository's checkpoint branch back to the commit the mark names.
fn put_back(p: &Project, pl: &Plan, k: &str, heads: &[(String, String)]) -> R<()> {
    for (name, commit) in heads {
        let Some(repo) = p.repos.iter().find(|r| &r.name == name) else {
            continue;
        };
        let wt = checkpoint_wt(p, pl, k, repo)?;
        if !wt.join(".git").exists() {
            continue;
        }
        under_repo(p, name, || {
            let _ = gitx::run(&wt, &["merge", "--abort"], &[]);
            gitx::must(&wt, &["reset", "--hard", commit])
        })?;
    }
    Ok(())
}

/// A turn cut off (F-386): the next landing of the checkpoint looks for the mark. With none, nothing is
/// put back. With one, a branch is put back to the marked commit only when every commit above it is a
/// `Land <U>` merge of a unit the mark names; a unit whose landing the log already holds keeps its merge.
fn recover(p: &Project, st: &State, pl: &Plan, k: &str, unit: &str) -> R<()> {
    let path = lock::turn_mark(p, k);
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let mark = path.to_string_lossy().to_string();
    let cpb = p.checkpoint_branch(k);
    let Ok(m) = serde_json::from_str::<Value>(&text) else {
        return Err(refuse_owned(
            t("land_merge.mark.what", &[("unit", unit)]),
            t(
                "land_merge.mark.unreadable",
                &[("checkpoint", &cpb), ("mark", &mark)],
            ),
            vec![t(
                "land_merge.mark.step",
                &[("where", &p.work_dir().to_string_lossy()), ("mark", &mark)],
            )],
            t("land_merge.mark.worked", &[]),
        ));
    };
    let units = str_list(&m, "units");
    let mut resets: Vec<(PathBuf, String)> = Vec::new();
    for h in m["heads"].as_array().cloned().unwrap_or_default() {
        let Some(repo) = p.repos.iter().find(|r| r.name == s(&h, "repo")) else {
            continue;
        };
        let wt = checkpoint_wt(p, pl, k, repo)?;
        if !wt.join(".git").exists() {
            continue;
        }
        let base = s(&h, "commit").to_string();
        let log = gitx::must(
            &wt,
            &[
                "log",
                "--first-parent",
                "--format=%H%x09%P%x09%s",
                &format!("{base}..HEAD"),
            ],
        )?;
        let mut foreign: Vec<String> = Vec::new();
        let mut target = base.clone();
        let mut found = false;
        for row in log.lines() {
            let mut f = row.splitn(3, '\t');
            let (hash, parents, subject) = (
                f.next().unwrap_or(""),
                f.next().unwrap_or(""),
                f.next().unwrap_or(""),
            );
            let ours = parents.split_whitespace().count() >= 2
                && subject
                    .strip_prefix(LAND_PREFIX)
                    .and_then(|x| x.split(':').next())
                    .is_some_and(|u| units.iter().any(|y| y == u));
            if !ours {
                foreign.push(format!("{} {}", &hash[..7.min(hash.len())], subject));
            } else if !found {
                let u = subject
                    .strip_prefix(LAND_PREFIX)
                    .and_then(|x| x.split(':').next())
                    .unwrap_or("");
                if st.unit_state(u) == "landed" {
                    target = hash.to_string();
                    found = true;
                }
            }
        }
        if !gitx::is_ancestor(&wt, &base, "HEAD") {
            foreign.push(base[..7.min(base.len())].to_string());
        }
        if !foreign.is_empty() {
            return Err(refuse_owned(
                t("land_merge.mark.what", &[("unit", unit)]),
                t(
                    "land_merge.mark.because",
                    &[("checkpoint", &cpb), ("commits", &foreign.join("; "))],
                ),
                vec![t(
                    "land_merge.mark.step",
                    &[("where", &wt.to_string_lossy()), ("mark", &mark)],
                )],
                t("land_merge.mark.worked", &[]),
            ));
        }
        resets.push((wt, target));
    }
    let _locks = lock_repos(p, &p.repos, "git.lock.step.write")?;
    for (wt, target) in resets {
        let _ = gitx::run(&wt, &["merge", "--abort"], &[]);
        // A turn cut off before it passed left the head detached and the branch where it was.
        if gitx::current_branch(&wt).is_none() {
            gitx::must(&wt, &["checkout", "-q", "-f", &cpb])?;
        }
        gitx::must(&wt, &["reset", "--hard", &target])?;
    }
    let _ = fs::remove_file(&path);
    Ok(())
}

/// The merge into the checkpoint branch conflicts: the unit goes from `reviewed` back to its builder, who
/// gets the checkpoint branch in the working copy with the conflict left there. No attempt is counted.
fn back_to_builder(p: &Project, unit: &str, k: &str, cpb: &str, files: Vec<String>) -> R<Value> {
    use crate::strings::t;
    let named = files.join(", ");
    let note = t(
        "land_conflict.note",
        &[("unit", unit), ("checkpoint", cpb), ("files", &named)],
    );
    let protected = p.protected_paths();
    if files
        .iter()
        .any(|f| protected.iter().any(|g| crate::util::path_matches(g, f)))
    {
        return Err(refuse_owned(
            t("land_conflict.what", &[("unit", unit)]),
            t(
                "land_conflict.aborted.because",
                &[("checkpoint", cpb), ("files", &named)],
            ),
            vec![t("land_conflict.aborted.step", &[("unit", unit)])],
            t("land_conflict.worked_aborted", &[]),
        ));
    }
    events::append(
        p,
        "unit.report",
        json!({
            "unit": unit, "result": "conflict", "role": "engine", "from": "reviewed",
            "to": "fixing", "note": note, "cost": 0.0, "findings": [],
            "conflicts": files, "checkpoint": k,
        }),
    )?;
    let st = events::replay(p)?;
    let _ = unit_sync::take_in_for_land(p, &st, unit);
    p.write_guard()?;
    brief::write_brief(p, unit, "builder");
    let steps = vec![
        t("land_conflict.step.back", &[("unit", unit)]),
        t("land_conflict.step.land", &[("unit", unit)]),
    ];
    Err(refuse_owned(
        t("land_conflict.what", &[("unit", unit)]),
        t(
            "land_conflict.because",
            &[("checkpoint", cpb), ("files", &named)],
        ),
        steps,
        t("land_conflict.worked", &[]),
    ))
}
