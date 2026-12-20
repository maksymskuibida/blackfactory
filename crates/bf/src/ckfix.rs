//! The checkpoint fix part (C-17). When a checkpoint's check fails, or the checkpoint review files a
//! finding, a builder gets a fix to make in the checkpoint's own working copy. The files of the checkpoint's
//! units and the test folders those units use are a recommendation; the builder may change any file that
//! is not protected, and the reviewer judges what lies outside the lists (D-115). A reviewer
//! judges it, rounds and parking work as for a unit, and the engine then runs the checkpoint's checks
//! again on the new content. The engine records which units' files each fix touched.

pub mod design;

use crate::events::{self, CkFixOpen, State};
use crate::evidence::{self, Receipt};
use crate::gitx;
use crate::plan::{self, Plan};
use crate::refusal::{refuse, refuse_owned, R};
use crate::run;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// What a checkpoint fix may change.
pub struct FileSet {
    /// The files of the checkpoint's units, as patterns inside the checkpoint's working copy folder.
    pub allowed: Vec<String>,
    /// The test folders those units use: new test files may be added there.
    pub test_dirs: Vec<String>,
    /// The units of the checkpoint.
    pub units: Vec<String>,
}

/// The files a fix may change right now: the checkpoint's units' files read from the records in force, the
/// files a failed format or lint output names, and the fix's grants (R-70, D-91).
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub allowed: Vec<String>,
    pub test_dirs: Vec<String>,
}

/// The test folder a file lies in: the path up to and including the first folder named for tests.
fn test_folder(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    let dirs = &parts[..parts.len() - 1];
    let ix = dirs.iter().position(|d| {
        let d = d.to_lowercase();
        d == "spec" || d == "specs" || d.contains("test")
    })?;
    let folder = dirs[..=ix].join("/");
    if folder.contains('*') {
        return None;
    }
    Some(format!("{folder}/"))
}

pub(crate) fn several_repos(p: &Project, pl: &Plan, k: &str) -> bool {
    run::checkpoint_repos(p, pl, k)
        .map(|r| r.len() > 1)
        .unwrap_or(false)
}

/// The unit's file patterns as they read inside the checkpoint's working copy folder.
/// The list of the record plus the unit's grants, landed or not (R-84).
fn unit_patterns(p: &Project, pl: &Plan, st: &State, k: &str, u: &Value) -> Vec<String> {
    let pre = if several_repos(p, pl, k) {
        p.repo_of_unit(u)
            .map(|r| format!("{}/", r.name))
            .unwrap_or_default()
    } else {
        String::new()
    };
    crate::scope::unit_files(st, u)
        .into_iter()
        .map(|f| format!("{pre}{f}"))
        .collect()
}

/// The set of files a fix of `k` may change: the union of the file lists of the checkpoint's units, plus the
/// test folders those units use (for new test files).
pub fn file_set(p: &Project, pl: &Plan, k: &str) -> FileSet {
    file_set_of(p, pl, k, None)
}

/// The same, held to some of the checkpoint's units (`only`): a wave fix is recommended the files of the
/// units that landed since the last wave check passed, and new test files beside them; a file outside is
/// the reviewer's to judge.
pub fn file_set_of(p: &Project, pl: &Plan, k: &str, only: Option<&[String]>) -> FileSet {
    let st = events::replay(p).unwrap_or_default();
    let mut set = FileSet {
        allowed: vec![],
        test_dirs: vec![],
        units: vec![],
    };
    for u in pl
        .units
        .iter()
        .filter(|u| s(u, "checkpoint") == k)
        .filter(|u| {
            only.map(|o| o.iter().any(|x| x == s(u, "id")))
                .unwrap_or(true)
        })
    {
        set.units.push(s(u, "id").to_string());
        for f in unit_patterns(p, pl, &st, k, u) {
            if let Some(d) = test_folder(&f) {
                if !set.test_dirs.contains(&d) {
                    set.test_dirs.push(d);
                }
            }
            if !set.allowed.contains(&f) {
                set.allowed.push(f);
            }
        }
    }
    set
}

/// What the fix may change, worked out from the records and the grants as they stand now.
pub fn live(p: &Project, pl: &Plan, st: &State, f: &CkFixOpen) -> Live {
    let only = (f.source == "wave").then_some(f.units.as_slice());
    let mut set = file_set_of(p, pl, &f.checkpoint, only);
    if f.source == "check" && format_lint_only(&f.origin_failed) {
        let top = p.copy_dir(&f.checkpoint);
        for path in named_in(&top, &f.origin_failed, &placed(p, pl, st, &f.checkpoint)).into_keys()
        {
            if !set.allowed.contains(&path) {
                set.allowed.push(path);
            }
        }
    }
    for path in crate::fixscope::granted(st, &f.checkpoint) {
        if !set.allowed.contains(&path) {
            set.allowed.push(path);
        }
    }
    for path in probe_files(f) {
        if !set.allowed.contains(&path) {
            set.allowed.push(path);
        }
    }
    Live {
        allowed: set.allowed,
        test_dirs: set.test_dirs,
    }
}

/// Whether the human decided this finding while the fix was open: its probe need not become a test (R-57).
fn is_decided(f: &CkFixOpen, x: &Value) -> bool {
    f.decided.iter().any(|d| &d["finding"] == x)
}

/// The files that hold the probes the fix's own review asked for: the path the engine stored with each
/// finding that a probe exposed, never a path the builder names (R-41, D-72).
pub fn probe_files(f: &CkFixOpen) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // The findings now to fix, which each review round of the fix replaces, and the findings the fix was
    // opened for: `probe_tests_missing` asks for the files of both.
    for x in f
        .findings
        .iter()
        .chain(f.origin_findings.iter())
        .filter(|x| !is_decided(f, x))
    {
        let file = s(x, "probe_file");
        if !s(x, "probe").is_empty()
            && !s(x, "probe_stored").is_empty()
            && !file.is_empty()
            && !file.starts_with('/')
            && !file.split('/').any(|p| p == "..")
            && !out.iter().any(|o| o == file)
        {
            out.push(file.to_string());
        }
    }
    out
}

/// The list the fix was opened with, for when the records cannot be read (the stored design or none): the
/// probe files of its own review are named all the same.
fn frozen(f: &CkFixOpen) -> Live {
    let mut allowed = f.allowed.clone();
    for path in probe_files(f) {
        if !allowed.contains(&path) {
            allowed.push(path);
        }
    }
    Live {
        allowed,
        test_dirs: f.test_dirs.clone(),
    }
}

/// The units a changed file belongs to: those whose file lists hold it; a new test file that no list holds
/// belongs to the units that use its test folder.
pub fn units_of_file(p: &Project, pl: &Plan, k: &str, file: &str) -> Vec<String> {
    let mut by_list: Vec<String> = Vec::new();
    let mut by_folder: Vec<String> = Vec::new();
    let st = events::replay(p).unwrap_or_default();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let id = s(u, "id").to_string();
        let pats = unit_patterns(p, pl, &st, k, u);
        if pats.iter().any(|g| util::path_matches(g, file)) {
            by_list.push(id);
        } else if pats
            .iter()
            .filter_map(|g| test_folder(g))
            .any(|d| util::path_matches(&d, file))
        {
            by_folder.push(id);
        }
    }
    if by_list.is_empty() {
        by_folder
    } else {
        by_list
    }
}

/// The repositories of a checkpoint with the folder of each working copy.
pub(crate) fn wts(p: &Project, pl: &Plan, k: &str) -> R<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for r in run::checkpoint_repos(p, pl, k)? {
        out.push((r.name.clone(), run::checkpoint_wt(p, pl, k, r)?));
    }
    Ok(out)
}

fn heads(p: &Project, pl: &Plan, k: &str) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for (name, wt) in wts(p, pl, k)? {
        let h = gitx::must(&wt, &["rev-parse", "HEAD"]).unwrap_or_default();
        out.push(json!({"repo": name, "head": h}));
    }
    Ok(out)
}

/// The checks of `k` that fail at `content`, and whether one of them could not run at all.
pub(crate) fn failing_checks(
    pl: &Plan,
    st: &State,
    receipts: &[Receipt],
    k: &Value,
    content: &str,
) -> (Vec<Value>, bool) {
    let mut failed = Vec::new();
    let mut unreachable = false;
    for cid in str_list(k, "checks") {
        let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) else {
            continue;
        };
        if crate::enforce::is_off(st, c)
            || evidence::accepted_at(st, s(k, "id"), &cid, content).is_some()
        {
            continue;
        }
        let command = evidence::command_words(c).join(" ");
        for r in receipts
            .iter()
            .rev()
            .filter(|r| r.check() == cid && r.content() == content)
        {
            if r.passes() {
                break;
            }
            match r.outcome() {
                Some("unreachable") => {
                    unreachable = true;
                    break;
                }
                Some(_) => {
                    failed.push(json!({"check": cid, "command": command, "exit": null,
                        "tail": s(&r.v, "reason")}));
                    break;
                }
                None => {}
            }
            if r.is_run() && r.seal_ok && r.v["exit"].as_i64().unwrap_or(0) != 0 {
                failed.push(
                    json!({"check": cid, "command": command, "exit": r.v["exit"],
                    "tail": s(&r.v, "output_tail")}),
                );
                break;
            }
        }
    }
    (failed, unreachable)
}

/// Whether the engine opens a fix for the failing checks `failing_checks` found: a check that could not run
/// goes to the human instead, and a switched-off check is not among them. `maybe_open` and the hold of a
/// checkpoint (`observe_holds`) read this one rule.
pub(crate) fn opens_fix(failed: &[Value], unreachable: bool) -> bool {
    !failed.is_empty() && !unreachable
}

/// Whether the fix is in a step of its design, where a human finding joins it at once outside the design
/// (R-81): the fix designer works, or a design with the word `ask` waits for the human's yes (R-64).
pub(crate) fn in_design(f: &CkFixOpen) -> bool {
    !f.design_step.is_empty()
}

/// The first pass of `maybe_open` (R-81): a checkpoint with human findings that wait for a fix, no open round
/// of its review or of an audit, every unit landed and no check marked unreachable gets one fix holding them,
/// the failed checks and the blocking findings today's loop would open a fix for, and no finding that waits for
/// the human's decision. A due audit does not stop it. Whether a fix was opened.
fn open_for_human(p: &Project, pl: &Plan, st: &State, receipts: &[Receipt]) -> R<bool> {
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        if crate::ckhuman::waiting(st, kid).is_empty() || st.closed.contains_key(kid) {
            continue;
        }
        let after = str_list(k, "after");
        if after.is_empty() || !after.iter().all(|u| st.unit_state(u) == "landed") {
            continue;
        }
        let rs = crate::ckreview::rounds(p, kid)?;
        if crate::ckreview::open_round(&rs, "").is_some() || crate::ckaudit::round_open(p, kid)? {
            continue;
        }
        let wc = p.copy_dir(kid);
        if !wc.join(".git").exists() && !wc.is_dir() {
            for r in run::checkpoint_repos(p, pl, kid)? {
                run::ensure_checkpoint_worktree(p, kid, r)?;
            }
            if !crate::ckreview::copy_path(p, kid).exists() {
                crate::ckreview::make_copy(p, pl, kid)?;
            }
        }
        let content = p.content_hash(&wc).unwrap_or_default();
        if content.is_empty() {
            continue;
        }
        let (failed, unreachable) = failing_checks(pl, st, receipts, k, &content);
        if unreachable {
            continue;
        }
        let declined = st.ck_declined.contains(&format!("{kid}@{content}"));
        let failed = if declined { vec![] } else { failed };
        let (mut findings, mut ids) = crate::ckhuman::waiting_findings(p, st, kid)?;
        if findings.is_empty() {
            continue;
        }
        if !declined && !crate::ckreview::parked(p, st, kid)? {
            let (f2, i2) = crate::ckaudit::blocking_to_fix(p, st, kid, &content)?;
            findings.extend(f2);
            ids.extend(i2);
        }
        let _lock = crate::lock::engine(
            p,
            &strings::t("sweep_core.ckfix.open_for_human.1", &[("kid", kid)]),
        )?;
        let st2 = events::require_chain(p)?;
        if st2.ck_fix.is_some() || st2.sync_open.is_some() {
            return Ok(true);
        }
        if open_locked_by(
            p,
            pl,
            kid,
            "review",
            failed,
            (findings, ids),
            &content,
            false,
            None,
            None,
            Some("human"),
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Open a fix for a failed check of a checkpoint whose units have all landed. Called by `bf next`, so no
/// question reaches the human for a check that merely failed. A check that could not run goes to the human.
pub fn maybe_open(p: &Project) -> R<()> {
    let st = events::require_chain(p)?;
    if st.active_run().is_none() || st.sync_open.is_some() || st.ck_fix.is_some() {
        return Ok(());
    }
    if !st.gate_passed("plan", None) {
        return Ok(());
    }
    if crate::run::budget_reached(p, &st) {
        return Ok(());
    }
    let pl = plan::load(p)?;
    let receipts = evidence::load_receipts(p)?;
    if open_for_human(p, &pl, &st, &receipts)? {
        return Ok(());
    }
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let after = str_list(k, "after");
        if st.closed.contains_key(kid)
            || after.is_empty()
            || !after.iter().all(|u| st.unit_state(u) == "landed")
        {
            continue;
        }
        let wc = p.copy_dir(kid);
        if !wc.join(".git").exists() && !wc.is_dir() {
            continue;
        }
        let content = p.content_hash(&wc).unwrap_or_default();
        if content.is_empty() || st.ck_declined.contains(&format!("{kid}@{content}")) {
            continue;
        }
        // No fix opens while an audit round is open or an audit is due: one fix takes the failed checks and
        // every audit's findings together (R-77).
        if crate::ckaudit::round_open(p, kid)?
            || !crate::ckaudit::due(p, &st, &pl, kid, &content, &receipts)?.is_empty()
        {
            continue;
        }
        let (failed, unreachable) = failing_checks(&pl, &st, &receipts, k, &content);
        // A checkpoint parked at the limit of reviews waits for the human: its audit findings go to no fix.
        let (findings, ids) = if crate::ckreview::parked(p, &st, kid)? {
            (vec![], vec![])
        } else {
            crate::ckaudit::blocking_to_fix(p, &st, kid, &content)?
        };
        if unreachable || (failed.is_empty() && findings.is_empty()) {
            continue;
        }
        let _lock = crate::lock::engine(
            p,
            &strings::t("sweep_core.ckfix.maybe_open.1", &[("kid", kid)]),
        )?;
        let st2 = events::require_chain(p)?;
        if st2.ck_fix.is_some() || st2.sync_open.is_some() {
            return Ok(());
        }
        let opened = if findings.is_empty() {
            open_locked(
                p,
                &pl,
                kid,
                "check",
                failed,
                (vec![], vec![]),
                &content,
                false,
                None,
            )?
        } else {
            open_locked_by(
                p,
                &pl,
                kid,
                "review",
                failed,
                (findings, ids),
                &content,
                false,
                None,
                None,
                Some("audit"),
            )?
        };
        if opened {
            return Ok(());
        }
    }
    Ok(())
}

/// Open a fix of a failed wave check of `k`, aimed at `units`, the ones that landed since the last wave
/// check passed. The caller holds the engine lock.
pub(crate) fn open_wave(
    p: &Project,
    pl: &Plan,
    k: &str,
    wave: u32,
    failed: Vec<Value>,
    units: &[String],
    content: &str,
) -> R<bool> {
    open_locked(
        p,
        pl,
        k,
        "wave",
        failed,
        (vec![], vec![]),
        content,
        false,
        Some((wave, units)),
    )
}

/// Write the `checkpoint.fix.open` event. `strict` refuses on a working copy with uncommitted changes;
/// otherwise such a checkpoint is left alone (`bf doctor` names it).
#[allow(clippy::too_many_arguments)]
fn open_locked(
    p: &Project,
    pl: &Plan,
    k: &str,
    source: &str,
    failed: Vec<Value>,
    (findings, finding_ids): (Vec<Value>, Vec<(u32, u32)>),
    content: &str,
    strict: bool,
    wave: Option<(u32, &[String])>,
) -> R<bool> {
    open_locked_by(
        p,
        pl,
        k,
        source,
        failed,
        (findings, finding_ids),
        content,
        strict,
        wave,
        None,
        None,
    )
}

/// The same, for a fix of review findings: `opened_by` is the way it was opened (`report`, `release`, `pick`
/// or `low`) and `human` the turn and the quote the human's words give, when they opened it. The replay
/// checks each way against the events that justify it.
#[allow(clippy::too_many_arguments)]
fn open_locked_by(
    p: &Project,
    pl: &Plan,
    k: &str,
    source: &str,
    failed: Vec<Value>,
    ids: (Vec<Value>, Vec<(u32, u32)>),
    content: &str,
    strict: bool,
    wave: Option<(u32, &[String])>,
    human: Option<(u64, &str, Option<u64>)>,
    opened_by: Option<&str>,
) -> R<bool> {
    open_locked_with(
        p, pl, k, source, failed, ids, content, strict, wave, human, opened_by, None,
    )
}

/// The same, with the event of the decision that opens the fix (`follow`: its kind and data), written in one
/// append with the opening, so the recheck under the log lock takes or refuses both and the saved work of an
/// aborted fix is applied only after that append (K-11 finding r7.1).
#[allow(clippy::too_many_arguments)]
fn open_locked_with(
    p: &Project,
    pl: &Plan,
    k: &str,
    source: &str,
    failed: Vec<Value>,
    (findings, finding_ids): (Vec<Value>, Vec<(u32, u32)>),
    content: &str,
    strict: bool,
    wave: Option<(u32, &[String])>,
    human: Option<(u64, &str, Option<u64>)>,
    opened_by: Option<&str>,
    follow: Option<(&str, Value)>,
) -> R<bool> {
    open_locked_judged(
        p,
        pl,
        k,
        source,
        failed,
        (findings, finding_ids),
        content,
        strict,
        wave,
        human,
        opened_by,
        None,
        follow,
    )
}

/// `open_locked_by`, with the log position of the judge's verdict when the judge's `fix` opens it.
#[allow(clippy::too_many_arguments)]
fn open_locked_judged(
    p: &Project,
    pl: &Plan,
    k: &str,
    source: &str,
    failed: Vec<Value>,
    (findings, finding_ids): (Vec<Value>, Vec<(u32, u32)>),
    content: &str,
    strict: bool,
    wave: Option<(u32, &[String])>,
    human: Option<(u64, &str, Option<u64>)>,
    opened_by: Option<&str>,
    judge_seq: Option<u64>,
    follow: Option<(&str, Value)>,
) -> R<bool> {
    // Every opening of review findings also takes the human findings that wait for a fix (R-81).
    let (mut findings, mut finding_ids) = (findings, finding_ids);
    if source != "check"
        && source != "wave"
        && opened_by != Some("human")
        && findings.len() == finding_ids.len()
    {
        let st = events::replay(p)?;
        let (more, more_ids) = crate::ckhuman::waiting_findings(p, &st, k)?;
        for (f, id) in more.into_iter().zip(more_ids) {
            if !finding_ids.contains(&id) {
                findings.push(f);
                finding_ids.push(id);
            }
        }
    }
    for (_, wt) in wts(p, pl, k)? {
        if gitx::has_uncommitted(&wt) {
            if strict {
                return Err(refuse(
                    strings::t("sweep_core.ckfix.open_locked_with.1", &[("k", k)]),
                    strings::t("sweep_core.ckfix.open_locked_with.2", &[]),
                    &[&strings::t("sweep_core.ckfix.open_locked_with.3", &[])],
                    strings::t("sweep_core.ckfix.open_locked_with.4", &[]),
                ));
            }
            return Ok(false);
        }
    }
    let mut set = file_set_of(p, pl, k, wave.map(|(_, u)| u));
    // A fix of only format or lint checks may also change the files the failed output names (R-70).
    if source == "check" && format_lint_only(&failed) {
        let top = p.copy_dir(k);
        let st = events::replay(p)?;
        for path in named_in(&top, &failed, &placed(p, pl, &st, k)).into_keys() {
            if !set.allowed.contains(&path) {
                set.allowed.push(path);
            }
        }
    }
    // The work an aborted fix of this checkpoint saved is applied first (R-70); what no longer applies is named.
    let mut from_saved = String::new();
    {
        let st = events::replay(p)?;
        if let Some(folder) = crate::fixscope::pending_saved(p, &st, k) {
            from_saved = folder;
        }
    }
    // `earlier` is the seq of an earlier opening whose words these are (a fix reopened after an abort).
    let by = human
        .map(|(t, q, earlier)| match earlier {
            Some(e) => json!({"quote": q.trim(), "earlier": e}),
            None => json!({"turn": t, "quote": q.trim()}),
        })
        .unwrap_or(Value::Null);
    let mut ev = json!({"checkpoint": k, "source": source, "failed": failed, "findings": findings, "human": by,
               "finding_ids": finding_ids.iter().map(|(r, i)| json!({"round": r, "index": i})).collect::<Vec<_>>(),
               "allowed": set.allowed, "test_dirs": set.test_dirs, "units": set.units,
               "before": heads(p, pl, k)?, "content": content,
               "wave": wave.map(|(w, _)| w).unwrap_or(0), "from_saved": from_saved});
    if let Some(how) = opened_by {
        ev["opened_by"] = json!(how);
    }
    if let Some(js) = judge_seq {
        ev["by"] = json!(crate::judge::findings::BY);
        ev["judge_seq"] = json!(js);
    }
    // R-78: the findings of this fix are answered when it ends, and confirmed by the next round of their source.
    ev["confirm"] = json!(true);
    // R-64: a fix for a critical, high or medium finding is designed before a builder starts; a fix for
    // failed checks alone or for low findings is not.
    if source != "check"
        && source != "wave"
        && p.policy.review.fix_design
        && design::needs_design(&findings)
    {
        ev["design"] = json!(true);
    }
    let mut items = vec![("checkpoint.fix.open".to_string(), ev)];
    if let Some((kind, data)) = follow {
        items.push((kind.to_string(), data));
    }
    events::append_many(p, items)?;
    // The saved work is applied only once the opening is written, so a refused write leaves it untouched.
    if !from_saved.is_empty() {
        let live = Live {
            allowed: set.allowed.clone(),
            test_dirs: set.test_dirs.clone(),
        };
        let (applied, not_applied) = crate::fixscope::apply_saved(p, pl, k, &from_saved, &live)?;
        crate::fixscope::note_reopened(p, &from_saved, &applied, &not_applied)?;
    }
    write_overlay(p)?;
    p.write_guard()?;
    Ok(true)
}

/// The refusal that opening a fix of `k` for findings the human picked gives when a working copy of the
/// checkpoint has uncommitted changes, given before anything is written (R-30).
pub(crate) fn check_clean(p: &Project, pl: &Plan, k: &str) -> R<()> {
    for (_, wt) in wts(p, pl, k)? {
        if gitx::has_uncommitted(&wt) {
            return Err(crate::refusal::from_key(
                "findings_message.refuse.dirty",
                &[("k", k)],
            ));
        }
    }
    Ok(())
}

/// Open a fix of `k` for findings the human picked or released. The checkpoint's working copy must be clean.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_chosen(
    p: &Project,
    pl: &Plan,
    k: &str,
    findings: Vec<Value>,
    ids: Vec<(u32, u32)>,
    content: &str,
    human: Option<(u64, &str, Option<u64>)>,
    opened_by: &str,
    follow: Option<(&str, Value)>,
) -> R<()> {
    open_locked_with(
        p,
        pl,
        k,
        "review",
        vec![],
        (findings, ids),
        content,
        true,
        None,
        human,
        Some(opened_by),
        follow,
    )?;
    Ok(())
}

/// The judge's `release` of a parked checkpoint fix while the human is absent (R-75): the fix goes back to
/// work as the human's release sends it, with the verdict's log position instead of a turn. The caller holds
/// the engine lock.
pub(crate) fn release_judged(p: &Project, k: &str, judge_seq: u64) -> R<Value> {
    let st = events::require_chain(p)?;
    let Some(f) = st
        .ck_fix
        .clone()
        .filter(|f| f.checkpoint == k && f.phase == "parked")
    else {
        return Err(refuse_owned(
            crate::strings::t("accept.fix.release.what", &[("k", k)]),
            crate::strings::t(
                "accept.fix.release.because",
                &[(
                    "phase",
                    &crate::strings::t("sweep_core.join.not_parked", &[]),
                )],
            ),
            vec![crate::strings::t("accept.fix.step_next", &[])],
            crate::strings::t("accept.fix.release.check", &[]),
        ));
    };
    run::observe_holds(p)?;
    let st = events::require_chain(p)?;
    if let Err(h) = events::release_bound(&st, k, f.park_seq, u64::MAX) {
        return Err(crate::ckreview::hold_refusal(
            &crate::strings::t("accept.fix.release.hold_what", &[]),
            k,
            &h,
        ));
    }
    let (items, after) = release_events(
        p,
        &f,
        json!({"checkpoint": k, "by": crate::judge::findings::BY, "judge_seq": judge_seq}),
    )?;
    events::append_many(p, items)?;
    write_overlay(p)?;
    let mut v = json!({"checkpoint": k, "released": true});
    release_after(p, k, after, &mut v);
    p.write_guard()?;
    Ok(v)
}

/// What a release of a parked or low fix leads to: the fix goes back to work, or, when no work is left in it
/// (`none_left`), on to its review (it has commits) or to its end (it has none) (R-57).
#[derive(Clone, Copy)]
enum After {
    Work,
    Review,
    End,
}

/// The events of a release, the human's or the judge's: the release itself (`data` names the human's words or
/// the judge's verdict) and, for a fix with no work left, what follows it, written in the same append. A fix
/// that has commits goes on to its review (the release event says so), one that has none ends with no review
/// (D-27).
fn release_events(p: &Project, f: &CkFixOpen, mut data: Value) -> R<(Vec<(String, Value)>, After)> {
    if !none_left(f) {
        return Ok((
            vec![("checkpoint.fix.release".to_string(), data)],
            After::Work,
        ));
    }
    if has_commits(p, f) {
        data["to"] = json!("review");
        return Ok((
            vec![("checkpoint.fix.release".to_string(), data)],
            After::Review,
        ));
    }
    let pl = plan::load(p)?;
    Ok((
        vec![
            ("checkpoint.fix.release".to_string(), data),
            empty_done(p, &pl, f)?,
        ],
        After::End,
    ))
}

/// What a release of a fix with no work left says to its caller, and the brief its reviewer reads.
fn release_after(p: &Project, k: &str, after: After, v: &mut Value) {
    match after {
        After::Work => {}
        After::Review => {
            v["phase"] = json!("review");
            if let Some(n) = run::write_brief(p, k, "reviewer") {
                v["brief_note"] = json!(n);
            }
        }
        After::End => {
            v["fix_ended"] = json!(true);
            v["phase"] = json!("done");
        }
    }
}

/// Open a fix of `k` for findings the judge sent to a fix while the human is absent (R-75).
pub(crate) fn open_judged(
    p: &Project,
    pl: &Plan,
    k: &str,
    findings: Vec<Value>,
    ids: Vec<(u32, u32)>,
    content: &str,
    judge_seq: u64,
) -> R<()> {
    open_locked_judged(
        p,
        pl,
        k,
        "review",
        vec![],
        (findings, ids),
        content,
        true,
        None,
        None,
        Some("judge"),
        Some(judge_seq),
        None,
    )?;
    Ok(())
}

/// The probes that exposed the findings this fix is for, which the fix must keep as permanent tests: each
/// is a file in the checkpoint's working copy, committed, that holds the stored probe, and its command must
/// give the expected answer. Returns what is still missing.
fn probe_tests_missing(p: &Project, pl: &Plan, f: &CkFixOpen) -> R<Vec<String>> {
    let k = &f.checkpoint;
    let top = p.copy_dir(k);
    let mut missing = Vec::new();
    for x in f
        .origin_findings
        .iter()
        .filter(|x| !s(x, "probe").is_empty() && !is_decided(f, x))
    {
        let name = s(x, "probe");
        let file = s(x, "probe_file");
        let wt = wts(p, pl, k)?;
        // The file's path starts with the repository folder when the checkpoint has several.
        let in_repo = wt.iter().find_map(|(n, dir)| {
            let rel = if several_repos(p, pl, k) {
                file.strip_prefix(&format!("{n}/"))?.to_string()
            } else {
                file.to_string()
            };
            Some((dir.clone(), rel))
        });
        let Some((dir, rel)) = in_repo else {
            missing.push(strings::t(
                "sweep_core.ckfix.probe_tests_missing.1",
                &[("name", name), ("file", file), ("k", &k.to_string())],
            ));
            continue;
        };
        let committed = gitx::must(&dir, &["show", &format!("HEAD:{rel}")]).ok();
        let stored = fs::read_to_string(p.root.join(s(x, "probe_stored"))).unwrap_or_default();
        match committed {
            None => {
                missing.push(strings::t(
                    "sweep_core.ckfix.probe_tests_missing.2",
                    &[("name", name), ("file", file)],
                ));
                continue;
            }
            Some(body) if !stored.trim().is_empty() && !body.contains(stored.trim()) => {
                missing.push(strings::t(
                    "sweep_core.ckfix.probe_tests_missing.3",
                    &[("name", name), ("file", file)],
                ));
                continue;
            }
            Some(_) => {}
        }
        let argv: Vec<String> = match x.get("probe_words").and_then(|w| w.as_array()) {
            Some(a) => a
                .iter()
                .filter_map(|w| w.as_str().map(|w| w.to_string()))
                .collect(),
            None => s(x, "probe_command")
                .split_whitespace()
                .map(|w| w.to_string())
                .collect(),
        };
        if argv.is_empty() {
            missing.push(strings::t(
                "sweep_core.ckfix.probe_tests_missing.4",
                &[("name", name)],
            ));
            continue;
        }
        let want = x["probe_expect_exit"].as_i64().unwrap_or(0);
        let (exit, tail, _, _, _) =
            evidence::exec_capture(p, &top, &argv, p.policy.evidence.tail_bytes)?;
        if exit != want {
            missing.push(strings::t(
                "sweep_core.ckfix.probe_tests_missing.5",
                &[
                    ("name", name),
                    ("v2", s(x, "probe_command")),
                    ("exit", &exit.to_string()),
                    ("want", &want.to_string()),
                    ("v5", s(x, "probe_expect")),
                    ("v6", tail.lines().last().unwrap_or("")),
                ],
            ));
        }
    }
    Ok(missing)
}

/// The paths in the units' test folders that existed when the fix opened and that no unit lists: a fix may
/// add new test files there, never change one that was already there.
fn existing_test_files(p: &Project, f: &CkFixOpen, live: &Live) -> Vec<String> {
    let Ok(pl) = plan::load(p) else {
        return vec![];
    };
    let several = several_repos(p, &pl, &f.checkpoint);
    let Ok(repos) = wts(p, &pl, &f.checkpoint) else {
        return vec![];
    };
    let mut out = Vec::new();
    for (name, wt) in repos {
        let Some((_, before)) = f.before.iter().find(|(r, _)| *r == name) else {
            continue;
        };
        let listing =
            gitx::must(&wt, &["ls-tree", "-r", "--name-only", before]).unwrap_or_default();
        for l in listing.lines() {
            let path = if several {
                format!("{name}/{l}")
            } else {
                l.to_string()
            };
            let listed = live.allowed.iter().any(|g| util::path_matches(g, &path));
            if !listed && live.test_dirs.iter().any(|g| util::path_matches(g, &path)) {
                out.push(path);
            }
        }
    }
    out
}

/// Hand the guard the file set of the fix that is open (and nothing when none is): a signed file in the
/// engine's state folder that the guard overlays on the checkpoint's working copy.
pub fn write_overlay(p: &Project) -> R<()> {
    let st = events::replay(p)?;
    let path = p.intent_state_file("ckfix.json");
    match st
        .ck_fix
        .as_ref()
        .filter(|f| matches!(f.phase.as_str(), "fix" | "review" | "scope"))
    {
        Some(f) => {
            let mut files: Vec<String> = Vec::new();
            let mut existing: Vec<String> = Vec::new();
            // The fix designer is denied every write: no file is open while the design is made (R-64).
            if matches!(f.phase.as_str(), "fix" | "scope") && f.design_step.is_empty() {
                // Read live: the records in force now and the grants (R-70).
                let live = match plan::load(p) {
                    Ok(pl) => live(p, &pl, &st, f),
                    Err(_) => frozen(f),
                };
                files.extend(live.allowed.iter().cloned());
                files.extend(live.test_dirs.iter().cloned());
                existing = existing_test_files(p, f, &live);
            }
            let body = json!({"checkpoint": f.checkpoint, "files": files, "existing": existing});
            let key = p.read_key().unwrap_or_default();
            let sig = util::hmac_sha256_hex(key.trim().as_bytes(), body.to_string().as_bytes());
            util::atomic_write(
                &path,
                json!({"body": body, "sig": sig}).to_string().as_bytes(),
            )?;
        }
        None => {
            let _ = fs::remove_file(&path);
        }
    }
    Ok(())
}

/// The guard's side: put the file set of each intent's open fix on that intent's checkpoint working copy in
/// `table`. A row of a working copy carries the folder of its intent's state (`state`), where that
/// intent's `ckfix.json` lies (D-53); a row with none reads the workspace's own state folder, as a table
/// in today's form does. A file that is missing, unsigned or signed with another key changes nothing.
pub fn overlay(table: &mut Value) {
    // The state folder is the one the call finds by the resolver, as the key of the table is read there.
    let base_text = crate::guard::state_dir_at_call(table);
    if base_text.is_empty() {
        return;
    }
    let base = PathBuf::from(&base_text);
    let Ok(key) = crate::guard::read_counted(&base.join("key")) else {
        return;
    };
    let mut states: Vec<String> = Vec::new();
    if let Some(ws) = table["worktrees"].as_array() {
        for w in ws.iter().filter(|w| w["kind"] == "checkpoint") {
            let st = w["state"].as_str().unwrap_or(&base_text).to_string();
            if !states.contains(&st) {
                states.push(st);
            }
        }
    }
    for state in states {
        let Ok(text) = crate::guard::read_counted(&PathBuf::from(&state).join("ckfix.json")) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let body = v["body"].clone();
        let want = util::hmac_sha256_hex(key.trim().as_bytes(), body.to_string().as_bytes());
        if v["sig"].as_str() != Some(want.as_str()) {
            continue;
        }
        let id = body["checkpoint"].as_str().unwrap_or("").to_string();
        if let Some(ws) = table["worktrees"].as_array_mut() {
            for w in ws.iter_mut() {
                let own = w["state"].as_str().unwrap_or(&base_text) == state;
                if own && w["kind"] == "checkpoint" && w["id"].as_str() == Some(id.as_str()) {
                    w["files"] = body["files"].clone();
                    w["existing"] = body["existing"].clone();
                    w["sync"] = json!(true);
                }
            }
        }
    }
}

/// The findings a fix was opened for, as its directive lists them: with the id and the source when the fix
/// carries the pairs of its findings (R-78), as before otherwise.
fn fix_findings(st: &State, f: &CkFixOpen) -> Vec<Value> {
    let paired =
        f.confirm && !f.origin_ids.is_empty() && f.origin_ids.len() == f.origin_findings.len();
    if !paired {
        return f
            .findings
            .iter()
            .map(|x| {
                let mut v =
                    json!({"title": x["title"], "severity": x["severity"], "where": x["where"]});
                if let Some((id, _)) = f
                    .added
                    .iter()
                    .find(|a| a.1 == *x && f.outside_design.contains(&a.0))
                {
                    v["id"] = json!(id);
                    v["source"] = json!("human");
                    v["action"] = x["action"].clone();
                    v["outside_design"] = json!(true);
                }
                v
            })
            .collect();
    }
    // A finding the human decided is no work of the fix any more (R-57): it is not listed.
    let mut out: Vec<Value> = f
        .origin_ids
        .iter()
        .zip(&f.origin_findings)
        .filter(|(_, x)| !is_decided(f, x))
        .map(|((round, number), x)| {
            let source = crate::ckconfirm::source_of(st, &f.checkpoint, *round);
            let mut v = json!({"id": format!("r{round}.{number}"), "source": source_word(&source),
                "title": x["title"], "severity": x["severity"], "where": x["where"]});
            if crate::ckreview::is_human(&source) {
                v["action"] = x["action"].clone();
            }
            v
        })
        .collect();
    let open = open_ids(f);
    out.extend(open.iter().map(|(id, x)| {
        json!({"id": id, "title": x["title"], "severity": x["severity"], "where": x["where"]})
    }));
    for (id, x) in f
        .added
        .iter()
        .filter(|a| a.0.starts_with('r') && !is_decided(f, &a.1))
    {
        if out.iter().any(|o| o["id"] == json!(id)) {
            continue;
        }
        let round = id[1..]
            .split_once('.')
            .and_then(|(a, _)| a.parse::<u32>().ok())
            .unwrap_or(0);
        let source = crate::ckconfirm::source_of(st, &f.checkpoint, round);
        let mut v = json!({"id": id, "source": source_word(&source),
            "title": x["title"], "severity": x["severity"], "where": x["where"]});
        if crate::ckreview::is_human(&source) {
            v["action"] = x["action"].clone();
        }
        if f.outside_design.contains(id) {
            v["outside_design"] = json!(true);
        }
        out.push(v);
    }
    out
}

/// The source of a finding in a directive: `human` for the human's own, as the replay names it, else the
/// text a human reads.
fn source_word(source: &str) -> String {
    if crate::ckreview::is_human(source) {
        "human".to_string()
    } else {
        crate::ckconfirm::source_text(source)
    }
}

/// The directive for the open fix, with what R-40 and R-57 add: a later round is round N of the same fix, a
/// fix with a built round carries no abort command, and the human is shown the findings they may decide.
pub fn directive(p: &Project, st: &State, f: &CkFixOpen) -> Value {
    // The design comes first: the designer works, or the human's yes is awaited, and no builder is given a
    // directive until the design is reported (R-64).
    if in_design(f) {
        let mut d = design::directive(p, st, f);
        // The human may decide a finding while the design is made, so they are shown the open ones (R-57).
        let open = findings_for_human(p, st, f);
        if !open.is_empty() {
            d["info_for_human"] = json!({"findings": open,
                "note": crate::strings::t("ck_fix_rounds.info.note", &[("k", f.checkpoint.as_str())])});
        }
        return d;
    }
    let mut d = directive_base(p, st, f);
    let role = d["role"].as_str().unwrap_or("").to_string();
    let k = f.checkpoint.as_str();
    if (role == "builder" || role == "reviewer") && !f.design.is_null() {
        d["design"] = json!(design::text(f));
        if s(&f.design, "word") == "go" {
            d["design_note"] = json!(crate::strings::t("fix_design.go.note", &[("k", k)]));
            // The page's link goes to the human as information, with no word of theirs asked (R-64).
            d["design_info"] = json!(crate::strings::t("fix_design.go.info", &[("k", k)]));
            if let Some((url, _)) = st.pages.get(&format!("checkpoint-{k}")) {
                d["page_url"] = json!(url);
            }
        }
    }
    if role == "builder" || role == "reviewer" {
        let round = f.rounds_log.len() + 1;
        d["round"] = json!(round);
        if round > 1 {
            d["round_note"] = json!(crate::strings::t(
                "ck_fix_rounds.round.note",
                &[("k", k), ("n", &round.to_string())]
            ));
        }
        let open = findings_for_human(p, st, f);
        if !open.is_empty() {
            d["info_for_human"] = json!({"findings": open,
                "note": crate::strings::t("ck_fix_rounds.info.note", &[("k", k)])});
        }
    }
    if f.built > 0 {
        if let Some(m) = d.as_object_mut() {
            m.remove("abort_command");
            if m.get("command")
                .and_then(|c| c.as_str())
                .is_some_and(|c| c.contains("--abort"))
            {
                m.remove("command");
            }
        }
        d["abort_note"] = json!(crate::strings::t(
            "ck_fix_rounds.abort.directive",
            &[("k", k)]
        ));
    }
    d
}

/// The open findings of the checkpoint while its fix is at work, with ids and whether the fix took each: the
/// human may accept or decline any of them (R-57).
pub(crate) fn findings_for_human(p: &Project, st: &State, f: &CkFixOpen) -> Vec<Value> {
    let k = f.checkpoint.as_str();
    let Ok(rs) = crate::ckreview::rounds(p, k) else {
        return vec![];
    };
    let mut out = Vec::new();
    for r in &rs {
        if !crate::ckreview::reported(r) {
            continue;
        }
        for (i, x) in crate::ckreview::open_findings(st, k, r) {
            let taken = f.origin_ids.contains(&(r.round, i as u32))
                || f.added.iter().any(|a| a.0 == format!("r{}.{i}", r.round));
            out.push(
                json!({"id": format!("r{}.{i}", r.round), "severity": x["severity"],
                "title": x["title"], "where": x["where"], "taken_by_fix": taken}),
            );
        }
    }
    out
}

fn directive_base(p: &Project, st: &State, f: &CkFixOpen) -> Value {
    let k = &f.checkpoint;
    let lv = match plan::load(p) {
        Ok(pl) => live(p, &pl, st, f),
        Err(_) => frozen(f),
    };
    let wc = p.copy_dir(k).to_string_lossy().to_string();
    let lim = json!({"max_rounds": p.policy.limits.max_rounds, "round": f.rounds,
        "max_attempts": p.policy.limits.max_attempts, "attempts": f.attempts,
        "idle_minutes": p.policy.limits.idle_minutes,
        "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }});
    let brief = |role: &str| {
        p.briefs_dir()
            .join(format!("{k}-{role}.md"))
            .to_string_lossy()
            .to_string()
    };
    let abort = format!("bf checkpoint fix {k} --abort");
    if settled(f) {
        return json!({"role": "conductor", "action": "go-on-checkpoint-fix", "checkpoint": k,
            "note": crate::strings::t("accept.fix.settled.note", &[("k", k)]),
            "commands": [crate::strings::t("accept.fix.settled.command", &[("k", k)])],
            "abort_command": abort});
    }
    match f.phase.as_str() {
        "fix" | "scope" => {
            let d = json!({"role": "builder", "action": if f.source == "wave" { "fix-wave" } else { "fix-checkpoint" }, "checkpoint": k,
            "wave": f.wave,
            "source": f.source, "tier": p.policy.tiers.builder, "working_copy": wc,
            "brief": brief("builder"), "limits": lim,
            "may_change": lv.allowed.iter().chain(lv.test_dirs.iter()).collect::<Vec<_>>(),
            "granted": crate::fixscope::granted(st, k), "from_saved": f.from_saved,
            "failing_checks": f.failed.iter().filter_map(|x| x["check"].as_str()).collect::<Vec<_>>(),
            "findings": fix_findings(st, f),
            "commands": [format!("bf brief {k} --role builder")], "abort_command": abort});
            d
        }
        "review" => {
            json!({"role": "reviewer", "action": if f.source == "wave" { "review-wave-fix" } else { "review-checkpoint-fix" }, "checkpoint": k,
            "wave": f.wave,
            "tier": p.policy.tiers.reviewer, "working_copy": wc, "brief": brief("reviewer"),
            "limits": lim, "round": f.rounds_log.len() + 1,
            "commands": [format!("bf brief {k} --role reviewer")], "abort_command": abort})
        }
        "low" => {
            let open = open_ids(f);
            let ids: Vec<String> = open.iter().map(|x| x.0.clone()).collect();
            crate::waits::directive(
                crate::waits::Kind::Findings,
                "low",
                k,
                "",
                json!({"action": "decide-low-findings", "checkpoint": k,
                "findings": open.iter().map(|(id, x)| json!({"id": id, "severity": x["severity"], "title": x["title"], "where": x["where"], "what_to_do": x["action"]})).collect::<Vec<_>>(),
                "note": crate::strings::t("accept.fix.low.note", &[("k", k), ("ids", &ids.join(","))]),
                "accept_command": crate::strings::t("accept.fix.low.accept_command", &[("k", k), ("ids", &ids.join(","))]),
                "release_command": crate::strings::t("accept.fix.low.release_command", &[("k", k)]),
                "abort_command": abort}),
            )
        }
        "gap" => {
            let missing = f.missing.join("; ");
            let note = if f.built > 0 {
                crate::strings::t(
                    "ck_fix_rounds.gap.note_built",
                    &[("k", k), ("missing", &missing)],
                )
            } else {
                crate::strings::t(
                    "ck_fix_rounds.gap.note",
                    &[("k", k), ("missing", &missing), ("abort", &abort)],
                )
            };
            // Once an amendment was approved after the gap, the human may send the fix back to work.
            let mut d = json!({"action": "plan-gap", "checkpoint": k,
                "missing": f.missing, "note": note, "abort_command": abort});
            if events::gap_closed(st, f) {
                d["release_command"] = json!(crate::strings::t(
                    "ck_fix_rounds.parked.release",
                    &[("k", k)]
                ));
                d["note"] = json!(format!(
                    "{note} {}",
                    crate::strings::t("accept.fix.release.gap_closed_note", &[("k", k)])
                ));
            }
            let command = if events::gap_closed(st, f) {
                crate::strings::t("ck_fix_rounds.parked.release", &[("k", k)])
            } else if f.built > 0 {
                String::new()
            } else {
                abort.clone()
            };
            crate::waits::directive(crate::waits::Kind::FixParked, "gap", k, &command, d)
        }
        _ => {
            let release = crate::strings::t("ck_fix_rounds.parked.release", &[("k", k)]);
            let note = if none_left(f) {
                // Every finding it was opened for is decided: only the release is left (R-57).
                crate::strings::t(
                    "ck_fix_rounds.parked.all_decided",
                    &[("k", k), ("release", &release)],
                )
            } else if f.built > 0 {
                crate::strings::t(
                    "ck_fix_rounds.parked.note_built",
                    &[("k", k), ("reason", &f.reason), ("release", &release)],
                )
            } else {
                crate::strings::t(
                    "ck_fix_rounds.parked.note",
                    &[
                        ("k", k),
                        ("reason", &f.reason),
                        ("abort", &abort),
                        ("release", &release),
                    ],
                )
            };
            // A probe that cannot become a test has a third way out: the human decides the finding (R-57).
            let needs_test = |x: &Value| {
                !s(x, "probe").is_empty()
                    && !s(x, "probe_stored").is_empty()
                    && !s(x, "probe_file").is_empty()
                    && !is_decided(f, x)
            };
            let mut probe_ids: Vec<String> = Vec::new();
            if f.origin_ids.len() == f.origin_findings.len() {
                for ((r, i), x) in f.origin_ids.iter().zip(&f.origin_findings) {
                    if needs_test(x) {
                        probe_ids.push(format!("r{r}.{i}"));
                    }
                }
            }
            for (id, x) in &f.added {
                if id.starts_with('r') && needs_test(x) && !probe_ids.contains(id) {
                    probe_ids.push(id.clone());
                }
            }
            let (note, decide) = if probe_ids.is_empty() {
                (note, String::new())
            } else {
                let ids = probe_ids.join(",");
                let decide = crate::strings::t(
                    "ck_fix_rounds.parked.decide_command",
                    &[("k", k), ("ids", &ids)],
                );
                let more = crate::strings::t(
                    "ck_fix_rounds.parked.probe_note",
                    &[("ids", &ids), ("release", &release), ("decide", &decide)],
                );
                (format!("{note} {more}"), decide)
            };
            let mut d = crate::waits::directive(
                crate::waits::Kind::FixParked,
                "",
                k,
                &release,
                json!({"action": "decide-checkpoint-fix", "checkpoint": k, "reason": f.reason,
                "note": note, "release_command": release, "abort_command": abort}),
            );
            if !decide.is_empty() {
                d["decide_command"] = json!(decide);
            }
            d
        }
    }
}

/// The findings of the checkpoint's reviews that are filed, open and not the work of this fix: the fix's
/// reviewer is not to file them again (R-40). Each as (`r<round>.<number>`, finding).
pub(crate) fn waiting_findings(p: &Project, st: &State, f: &CkFixOpen) -> Vec<(String, Value)> {
    let k = f.checkpoint.as_str();
    let Ok(rs) = crate::ckreview::rounds(p, k) else {
        return vec![];
    };
    let mut out = Vec::new();
    for r in rs.iter().filter(|r| crate::ckreview::reported(r)) {
        for (i, x) in crate::ckreview::open_findings(st, k, r) {
            let taken = f.origin_ids.contains(&(r.round, i as u32))
                || f.added.iter().any(|a| a.0 == format!("r{}.{i}", r.round));
            if !taken {
                out.push((format!("r{}.{i}", r.round), x.clone()));
            }
        }
    }
    out
}

/// Whether the fix's review is settled: every finding of its latest round is accepted and the builder has not
/// worked since. The engine goes on to the checks and the end, with no further round (R-71).
pub(crate) fn settled(f: &CkFixOpen) -> bool {
    f.phase == "review" && f.rounds_log.last().map(|r| r["accepted"] == json!(true)) == Some(true)
}

/// Put findings the human sent into the fix: its builder's findings and the list of what was added (R-79).
pub(crate) fn take_in(o: &mut CkFixOpen, items: Vec<(String, Value)>) {
    for (id, v) in items {
        if !o.findings.contains(&v) {
            o.findings.push(v.clone());
        }
        if !o.added.iter().any(|a| a.0 == id) {
            o.added.push((id, v));
        }
    }
}

/// The id of the `n`th finding (from 1) of a fix review round of checkpoint `k`, as its history entry holds
/// it: `<K>-FF-<round>.<n>`, where the round counts the fix review rounds of the checkpoint over all its
/// fixes, so the id never repeats in the project.
pub(crate) fn finding_id(k: &str, h: &Value, n: usize) -> String {
    format!("{k}-FF-{}.{n}", h["ck_round"].as_u64().unwrap_or(0))
}

/// The checkpoint (empty for the short form `FF-<round>.<number>`), round and number a fix review id names.
fn ff(id: &str) -> Option<(&str, u64, u32)> {
    let (k, rest) = match id.strip_prefix("FF-") {
        Some(rest) => ("", rest),
        None => {
            let (k, rest) = id.split_once("-FF-")?;
            crate::schema::parse_id(k).filter(|x| x.0 == "K")?;
            (k, rest)
        }
    };
    let (r, i) = rest.split_once('.')?;
    Some((k, r.parse().ok()?, i.parse().ok()?))
}

/// The round a fix review id shows: the checkpoint's count of fix review rounds, over all its fixes.
pub(crate) fn id_round(id: &str) -> u32 {
    ff(id).map(|x| x.1 as u32).unwrap_or(0)
}

/// Whether `w` has the form of a fix review finding's id: `<K>-FF-<round>.<number>`, or `FF-<round>.<number>`
/// inside a command that names its checkpoint.
pub(crate) fn is_fix_id(w: &str) -> bool {
    ff(w).is_some()
}

/// The full id a word given for checkpoint `k` stands for: the short form `FF-<round>.<number>` gets the
/// checkpoint in front; every other word is kept.
pub(crate) fn full_id(k: &str, w: &str) -> String {
    match ff(w) {
        Some(("", _, _)) => format!("{k}-{w}"),
        _ => w.to_string(),
    }
}

/// The round of the fix and the number inside it that a fix review id names in the open fix `f`: the form
/// `<K>-FF-<round>.<number>`, or the form `f<round>.<number>` that events written before it carry, where the
/// round is the fix's own (the fix open when the event was written). None when no round of `f` has it.
pub(crate) fn resolve(f: &CkFixOpen, id: &str) -> Option<(u32, u32)> {
    let entry = if let Some((k, ck, i)) = ff(id) {
        if !k.is_empty() && k != f.checkpoint {
            return None;
        }
        f.history
            .iter()
            .find(|h| h["round"].as_u64().unwrap_or(0) >= 1 && h["ck_round"].as_u64() == Some(ck))
            .map(|h| (h, i))
    } else {
        let (r, i) = id.strip_prefix('f')?.split_once('.')?;
        let (r, i): (u64, u32) = (r.parse().ok()?, i.parse().ok()?);
        f.history
            .iter()
            .rev()
            .find(|h| r >= 1 && h["round"].as_u64() == Some(r))
            .map(|h| (h, i))
    }?;
    let (h, i) = entry;
    let len = h["findings"].as_array().map(|l| l.len()).unwrap_or(0);
    (i >= 1 && i as usize <= len).then(|| (h["round"].as_u64().unwrap_or(0) as u32, i))
}

/// The id `<K>-FF-<round>.<number>` of the finding `index` of the fix's own review round `round`.
pub(crate) fn id_of(f: &CkFixOpen, round: u32, index: u32) -> Option<String> {
    f.history
        .iter()
        .rev()
        .find(|h| round >= 1 && h["round"].as_u64() == Some(round as u64))
        .map(|h| finding_id(&f.checkpoint, h, index as usize))
}

/// The id a logged fix review id stands for now: an id of the old form `f<round>.<number>` becomes the
/// `<K>-FF-<round>.<number>` of the same finding of the fix of `subject` open at the event; every other id is
/// kept as it is.
pub(crate) fn canon(fix: Option<&CkFixOpen>, subject: &str, id: &str) -> String {
    if is_fix_id(id) || !id.starts_with('f') {
        return id.to_string();
    }
    fix.filter(|f| f.checkpoint == subject)
        .and_then(|f| resolve(f, id).and_then(|(r, i)| id_of(f, r, i)))
        .unwrap_or_else(|| id.to_string())
}

/// The open findings of the fix's latest review round with their ids `<K>-FF-<round>.<number>`: those no
/// accept covers.
pub(crate) fn open_ids(f: &CkFixOpen) -> Vec<(String, Value)> {
    let Some(h) = f
        .history
        .last()
        .filter(|h| h["round"].as_u64().unwrap_or(0) >= 1)
    else {
        return vec![];
    };
    let round = h["round"].as_u64().unwrap_or(0) as u32;
    h["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(n, _)| {
            !f.accepted
                .iter()
                .any(|a| a.round == round && a.index as usize == n + 1)
        })
        .map(|(n, x)| (finding_id(&f.checkpoint, h, n + 1), x.clone()))
        .collect()
}

/// Whether a report on `k` belongs to the checkpoint fix part: a fix of `k` is open, or the checkpoint
/// review files findings with no fix open yet.
pub fn wants(st: &State, k: &str, result: &str, role: Option<&str>) -> bool {
    if let Some(f) = &st.ck_fix {
        return f.checkpoint == k;
    }
    st.sync_open.is_none() && result == "findings" && role == Some("reviewer")
}

fn finding_list(findings: Option<&Value>) -> Vec<Value> {
    findings
        .and_then(|f| {
            f.as_array()
                .cloned()
                .or_else(|| f.get("findings").and_then(|x| x.as_array().cloned()))
        })
        .unwrap_or_default()
}

/// The files the fix changed since it opened, as paths inside the checkpoint's working copy folder, with
/// git's status letter.
fn changed(p: &Project, pl: &Plan, f: &CkFixOpen) -> R<Vec<(String, char)>> {
    let several = several_repos(p, pl, &f.checkpoint);
    let mut out = Vec::new();
    for (name, wt) in wts(p, pl, &f.checkpoint)? {
        let before = f
            .before
            .iter()
            .find(|(r, _)| *r == name)
            .map(|(_, h)| h.clone())
            .unwrap_or_default();
        if before.is_empty() {
            continue;
        }
        let d = gitx::must(
            &wt,
            &[
                "diff",
                "-z",
                "--name-status",
                "--no-renames",
                &before,
                "HEAD",
            ],
        )?;
        // NUL-separated pairs of a status and an unquoted path, whatever characters the name holds.
        let mut parts = d.split('\0');
        while let (Some(st), Some(path)) = (parts.next(), parts.next()) {
            if st.is_empty() {
                continue;
            }
            let path = if several {
                format!("{name}/{path}")
            } else {
                path.to_string()
            };
            out.push((path, st.chars().next().unwrap_or('M')));
        }
    }
    Ok(out)
}

/// Whether the engine may let the fix change `path`: a file of the checkpoint's units, or a new file in a
/// test folder those units use.
pub(crate) fn within(f: &Live, path: &str, status: char) -> bool {
    f.allowed.iter().any(|g| util::path_matches(g, path))
        || (status == 'A' && f.test_dirs.iter().any(|g| util::path_matches(g, path)))
}

fn fail_lines(failed: &[Value]) -> Vec<String> {
    failed
        .iter()
        .map(|x| {
            strings::t(
                "sweep_core.ckfix.fail_lines.1",
                &[
                    ("v1", x["check"].as_str().unwrap_or("")),
                    ("v2", x["command"].as_str().unwrap_or("")),
                    (
                        "v3",
                        (x["tail"]
                            .as_str()
                            .unwrap_or("")
                            .lines()
                            .last()
                            .unwrap_or("")),
                    ),
                ],
            )
        })
        .collect()
}

/// The repository's checkout, the working copy, the path inside it and the commit the fix started from, for a
/// path of the checkpoint's files.
pub(crate) fn locate(
    p: &Project,
    pl: &Plan,
    f: &CkFixOpen,
    path: &str,
) -> R<Option<(PathBuf, PathBuf, String, String)>> {
    let several = several_repos(p, pl, &f.checkpoint);
    for r in run::checkpoint_repos(p, pl, &f.checkpoint)? {
        let (name, wt) = (r.name.clone(), run::checkpoint_wt(p, pl, &f.checkpoint, r)?);
        let rel = if several {
            match path.strip_prefix(&format!("{name}/")) {
                Some(r) => r,
                None => continue,
            }
        } else {
            path
        };
        let before = f
            .before
            .iter()
            .find(|(r, _)| *r == name)
            .map(|(_, h)| h.clone())
            .unwrap_or_default();
        if before.is_empty() {
            return Ok(None);
        }
        return Ok(Some((r.path.clone(), wt, rel.to_string(), before)));
    }
    Ok(None)
}

fn fmt_path(p: &Project) -> PathBuf {
    p.intent_state_file("ckfix_fmt.json")
}

/// The files of the open fix of `k` accepted as format only, with the hash of the content accepted.
pub fn fmt_load(p: &Project, k: &str, open_seq: u64) -> BTreeMap<String, String> {
    let v: Value = fs::read_to_string(fmt_path(p))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let e = &v[k];
    if e["open_seq"].as_u64() != Some(open_seq) {
        return BTreeMap::new();
    }
    e["files"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn fmt_save(p: &Project, k: &str, open_seq: u64, files: &BTreeMap<String, String>) -> R<()> {
    let mut v: Value = fs::read_to_string(fmt_path(p))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}));
    v[k] = json!({"open_seq": open_seq, "files": files});
    let _ = fs::create_dir_all(p.intent_state_file("x").parent().unwrap());
    fs::write(fmt_path(p), v.to_string()).map_err(|e| {
        crate::refusal::err(crate::strings::t(
            "cli.ckfix.format.save_failed",
            &[("why", &e.to_string())],
        ))
    })?;
    Ok(())
}

/// The kind of a check from its command: `format` for `cargo fmt` and `rustfmt`, `lint` for `cargo clippy`,
/// and nothing for any other command or for one that chains several.
fn command_kind(command: &str) -> &'static str {
    if command.contains("&&") || command.contains(';') || command.contains('|') {
        return "";
    }
    let w: Vec<&str> = command.split_whitespace().collect();
    let sub = match w.as_slice() {
        ["cargo", x, ..] if x.starts_with('+') => w.get(2).copied(),
        ["cargo", x, ..] => Some(*x),
        [x, ..] if *x == "rustfmt" || *x == "cargo-fmt" => Some("fmt"),
        [x, ..] if *x == "cargo-clippy" => Some("clippy"),
        _ => None,
    };
    match sub {
        Some("fmt") => "format",
        Some("clippy") => "lint",
        _ => "",
    }
}

/// Whether every failed check is a format or a lint check.
fn format_lint_only(failed: &[Value]) -> bool {
    !failed.is_empty()
        && failed
            .iter()
            .all(|x| !command_kind(x["command"].as_str().unwrap_or("")).is_empty())
}

/// A path a failed output names, as a path inside the checkpoint's working copy folder; None for one that
/// is not a file there, climbs out of the folder or lies in a folder of the engine or of git.
fn named_path(top: &Path, raw: &str, keep: &dyn Fn(&str) -> bool) -> Option<String> {
    let raw = raw.trim().trim_end_matches(':');
    let mut rel = PathBuf::from(raw);
    if rel.is_absolute() {
        let canon = fs::canonicalize(top).unwrap_or_else(|_| top.to_path_buf());
        rel = rel
            .strip_prefix(top)
            .or_else(|_| rel.strip_prefix(&canon))
            .ok()?
            .to_path_buf();
    }
    let mut parts: Vec<String> = Vec::new();
    for c in rel.components() {
        match c {
            std::path::Component::Normal(x) => parts.push(x.to_string_lossy().to_string()),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    let first = parts.first()?.as_str();
    if matches!(first, ".git" | "factory" | ".bf") {
        return None;
    }
    let path = parts.join("/");
    (keep(&path) && top.join(&path).is_file()).then_some(path)
}

/// The places a grant may reach, applied to the paths a failed output names: the rule a unit's file request
/// meets (`scope::hard_rule`), read for the checkpoint's own working copy folder (F-282).
fn placed<'a>(
    p: &'a Project,
    pl: &'a Plan,
    st: &'a State,
    k: &'a str,
) -> impl Fn(&str) -> bool + 'a {
    move |path| crate::scope::hard_rule(p, pl, st, k, path).is_none()
}

/// The files of the failed format and lint outputs, each with the source lines the output names (`-->` of
/// clippy and the numbered lines under it); rustfmt's `Diff in <path>` names a file with no line.
fn named_in(
    top: &Path,
    failed: &[Value],
    keep: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, BTreeSet<u32>> {
    let mut out: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for x in failed {
        let mut cur: Option<String> = None;
        for l in x["tail"].as_str().unwrap_or("").lines() {
            let t = l.trim_start();
            if let Some(rest) = t.strip_prefix("Diff in ") {
                let rest = match rest.split_once(&strings::t("sweep_core.ckfix.named_in.1", &[])) {
                    Some((a, _)) => a,
                    None => {
                        let r = rest.trim_end_matches(':');
                        match r.rsplit_once(':') {
                            Some((a, n)) if n.chars().all(|c| c.is_ascii_digit()) => a,
                            _ => r,
                        }
                    }
                };
                if let Some(path) = named_path(top, rest, keep) {
                    out.entry(path).or_default();
                }
            } else if let Some(rest) = t.strip_prefix("--> ") {
                let mut it = rest.trim().rsplitn(3, ':');
                let (col, line, path) = (it.next(), it.next(), it.next());
                cur = None;
                if let (Some(_), Some(line), Some(path)) = (col, line, path) {
                    if let (Some(path), Ok(n)) = (named_path(top, path, keep), line.parse::<u32>())
                    {
                        out.entry(path.clone()).or_default().insert(n);
                        cur = Some(path);
                    }
                }
            } else if let Some(path) = &cur {
                let num: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !num.is_empty() && t[num.len()..].trim_start().starts_with('|') {
                    if let Ok(n) = num.parse::<u32>() {
                        out.entry(path.clone()).or_default().insert(n);
                    }
                }
            }
        }
    }
    out
}

/// One hunk of a diff: the old side's first line and length, then the new side's.
type Hunk = (u32, u32, u32, u32);

/// The hunks of each file's diff from `before` to the head, as `git diff -U0` gives them.
fn changed_hunks(p: &Project, pl: &Plan, f: &CkFixOpen) -> R<BTreeMap<String, Vec<Hunk>>> {
    let several = several_repos(p, pl, &f.checkpoint);
    let mut out: BTreeMap<String, Vec<Hunk>> = BTreeMap::new();
    for (name, wt) in wts(p, pl, &f.checkpoint)? {
        let Some((_, before)) = f.before.iter().find(|(r, _)| *r == name) else {
            continue;
        };
        let d = gitx::must(
            &wt,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "-U0",
                "--no-renames",
                before,
                "HEAD",
            ],
        )?;
        let mut cur = String::new();
        for l in d.lines() {
            if let Some(rest) = l.strip_prefix("diff --git a/") {
                // Both sides name one path (no renames); a binary file has no `+++` line.
                let n = rest.len().saturating_sub(3) / 2;
                let x = rest.get(..n).unwrap_or(rest);
                cur = if several {
                    format!("{name}/{x}")
                } else {
                    x.to_string()
                };
                out.entry(cur.clone()).or_default();
            } else if l.starts_with("diff --git ") {
                // A name git still quotes (a quote, a backslash, a newline): no hunk is credited to another file.
                cur = String::new();
            } else if l.starts_with("old mode ")
                || l.starts_with("new mode ")
                || l.starts_with("new file mode ")
                || l.starts_with("deleted file mode ")
            {
                // A mode change is never a rewrite of named lines: a hunk no lint line can account for.
                out.entry(cur.clone()).or_default().push((0, 0, 0, 0));
            } else if let Some(rest) = l.strip_prefix("+++ ") {
                cur = match rest.strip_prefix("b/") {
                    Some(x) if several => format!("{name}/{x}"),
                    Some(x) => x.to_string(),
                    None => String::new(), // /dev/null: a deleted file
                };
                out.entry(cur.clone()).or_default();
            } else if let Some(h) = hunk_of(l) {
                out.entry(cur.clone()).or_default().push(h);
            }
        }
    }
    Ok(out)
}

/// The hunk a `@@ -a,b +c,d @@` line gives; a side with no length is one line long.
fn hunk_of(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@ -")?;
    let mut sides = rest.split(' ');
    let old = sides.next()?;
    let new = sides.next()?.strip_prefix('+')?;
    let one = |x: &str| -> Option<(u32, u32)> {
        let (a, b) = x.split_once(',').unwrap_or((x, "1"));
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let ((a, b), (c, d)) = (one(old)?, one(new)?);
    Some((a, b, c, d))
}

/// Whether a hunk only rewrites lines the lint output names: every old line is named, and the new side is
/// no longer than the old, so it adds nothing beside them. A pure insertion is never accounted for.
fn hunk_accounted(lines: &BTreeSet<u32>, (a, b, _, d): Hunk) -> bool {
    b > 0 && d <= b && (a..a + b).all(|n| lines.contains(&n))
}

/// Whether every change of the fix is accounted for: each file is proved format only, or is named by the
/// lint output with each old line it changes among the lines named and nothing added beside them.
fn lint_accounts(
    p: &Project,
    pl: &Plan,
    st: &State,
    f: &CkFixOpen,
    by_format: &BTreeSet<String>,
) -> R<bool> {
    let top = p.copy_dir(&f.checkpoint);
    let named = named_in(&top, &f.origin_failed, &placed(p, pl, st, &f.checkpoint));
    let diff = changed_hunks(p, pl, f)?;
    let files = changed(p, pl, f)?;
    if files.is_empty() {
        return Ok(false);
    }
    // Walk every file the fix changed: one with no text hunk (a binary file, a mode-only change, a
    // deletion) or with a mode line cannot be accounted for by lint output and goes to review.
    for (path, _) in files {
        let hunks = diff.get(&path).cloned().unwrap_or_default();
        // A mode change (the (0,0,0,0) marker) is never format only: proved or not, it goes to review.
        if hunks.contains(&(0, 0, 0, 0)) {
            return Ok(false);
        }
        if by_format.contains(&path) {
            continue;
        }
        let Some(lines) = named.get(&path) else {
            return Ok(false);
        };
        if hunks.is_empty() || !hunks.iter().all(|h| hunk_accounted(lines, *h)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The checkpoint's command checks that are switched on: the ones that ran again on the fix.
fn ran_again(p: &Project, pl: &Plan, k: &str) -> R<Vec<String>> {
    let switched_off = run::skipped_k_checks(p, pl, k)?;
    Ok(pl
        .checkpoint(k)
        .map(|kr| str_list(kr, "checks"))
        .unwrap_or_default()
        .into_iter()
        .filter(|cid| {
            !switched_off.contains(cid)
                && pl
                    .checks
                    .iter()
                    .any(|c| s(c, "id") == cid && s(c, "how") == "command")
        })
        .collect())
}

/// A failing attempt: the fix goes back to its builder, or is parked when the attempts reach the limit.
fn attempt(p: &Project, f: &CkFixOpen, failed: &[Value]) -> R<&'static str> {
    let over = f.attempts + 1 >= p.policy.limits.max_attempts;
    let to = if over { "parked" } else { "fix" };
    events::append(
        p,
        "checkpoint.fix.attempt",
        json!({"checkpoint": f.checkpoint, "to": to, "failed": failed,
               "reason": if over { strings::t("sweep_core.ckfix.attempt.1", &[("v1", &(f.attempts + 1).to_string())]) } else { String::new() }}),
    )?;
    write_overlay(p)?;
    p.write_guard()?;
    Ok(to)
}

/// `bf report <K>` for a checkpoint fix. The checkpoint review files findings (opening a fix), the builder
/// says built, blocked or gap, and the fix's reviewer says findings or built (clean).
pub fn report(
    p: &Project,
    k: &str,
    result: &str,
    role: Option<&str>,
    note: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> R<Value> {
    report_inner(p, k, result, role, note, findings, token, false)
}

/// The findings of a checkpoint review round that was recorded (with its areas): open the fix from them.
/// Only the review round calls this; a bare reviewer report never does.
pub fn report_from_round(
    p: &Project,
    k: &str,
    note: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> R<Value> {
    report_inner(
        p,
        k,
        "findings",
        Some("reviewer"),
        note,
        findings,
        token,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn report_inner(
    p: &Project,
    k: &str,
    result: &str,
    role: Option<&str>,
    note: &str,
    findings: Option<&Value>,
    token: Option<&str>,
    via_round: bool,
) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t("sweep_core.ckfix.report_inner.21", &[("k", k)]),
    )?;
    let _taking = crate::lock::taking(p, k)?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let pl = plan::load(p)?;
    let Some(mut f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return open_from_review(p, &st, &pl, k, result, role, findings, token, via_round);
    };
    // The same report sent again, after a cut or by mistake, is taken or says it was; another result,
    // other findings or other content is a new report (R-34, TH-13).
    let rid = token
        .filter(|_| p.policy.roles.tokens && !via_round)
        .map(|tok| {
            let content = p.content_hash(&p.copy_dir(k)).unwrap_or_default();
            util::sha256_hex(
                format!(
                    "{k}\n{result}\n{}\n{}\n{}\n{content}",
                    role.unwrap_or(""),
                    tok.trim(),
                    serde_json::to_string(&finding_list(findings)).unwrap_or_default()
                )
                .as_bytes(),
            )
        });
    if let Some(r) = &rid {
        if let Some(ev) = last_fix_event(p, k, f.open_seq) {
            if ev["rid"].as_str() == Some(r) {
                return complete_taken(p, &pl, k, &f, &ev, token);
            }
        }
    }
    // The builder and the reviewer of the fix wait for its design (R-64).
    if in_design(&f) {
        return Err(crate::refusal::from_key(
            "fix_design.report_waits",
            &[
                ("k", k),
                (
                    "step",
                    &crate::strings::t(&format!("fix_design.step.{}", f.design_step), &[]),
                ),
            ],
        ));
    }
    // A request for files left open in an old log holds nothing now: the builder goes on.
    if f.phase == "scope" {
        f.phase = "fix".into();
    }
    // The review is settled (every finding accepted): any report of `built` goes on to the checks and the end,
    // with no further round. A stop between the accept and the checks leaves the fix here (R-71).
    if settled(&f) {
        if result != "built" {
            return Err(refuse_owned(
                crate::strings::t("accept.fix.settled.what", &[("k", k)]),
                crate::strings::t("accept.fix.settled.because", &[("result", result)]),
                vec![crate::strings::t("accept.fix.settled.command", &[("k", k)])],
                crate::strings::t("accept.fix.settled.check", &[]),
            ));
        }
        return go_on(p, &pl, &f);
    }
    let expected = match f.phase.as_str() {
        "fix" => "builder",
        "review" => "reviewer",
        "low" => {
            return Err(refuse_owned(
                crate::strings::t("accept.fix.low.report.what", &[("k", k)]),
                crate::strings::t("accept.fix.low.report.because", &[]),
                vec![crate::strings::t("accept.fix.low.report.step", &[("k", k)])],
                crate::strings::t("accept.fix.low.report.check", &[]),
            ));
        }
        "gap" => {
            return Err(refuse(
                strings::t("sweep_core.ckfix.report_inner.1", &[("k", k)]),
                strings::t("sweep_core.ckfix.report_inner.2", &[]),
                &[
                    &strings::t("sweep_core.ckfix.report_inner.3", &[]),
                    &strings::t("sweep_core.ckfix.report_inner.4", &[]),
                ],
                strings::t("sweep_core.ckfix.report_inner.5", &[]),
            ));
        }
        _ => {
            return Err(refuse(
                strings::t("sweep_core.ckfix.report_inner.1", &[("k", k)]),
                strings::t("sweep_core.ckfix.report_inner.6", &[]),
                &[&strings::t("sweep_core.ckfix.report_inner.7", &[])],
                strings::t("sweep_core.ckfix.report_inner.8", &[]),
            ));
        }
    };
    if role.map(|r| r != expected).unwrap_or(false) {
        return Err(refuse(
            strings::t(
                "sweep_core.ckfix.report_inner.9",
                &[("v1", role.unwrap_or(""))],
            ),
            strings::t(
                "sweep_core.ckfix.report_inner.10",
                &[("k", k), ("expected", expected)],
            ),
            &[&strings::t("sweep_core.ckfix.report_inner.11", &[])],
            strings::t("sweep_core.ckfix.report_inner.12", &[]),
        ));
    }
    if p.policy.roles.tokens && !run::holds_token(p, &format!("{k}:{expected}"), token) {
        return Err(refuse(
            strings::t(
                "sweep_core.ckfix.report_inner.13",
                &[("k", k), ("expected", expected)],
            ),
            strings::t(
                "sweep_core.ckfix.report_inner.14",
                &[("expected", expected)],
            ),
            &[&strings::t("sweep_core.ckfix.report_inner.15", &[])],
            strings::t("sweep_core.ckfix.report_inner.12", &[]),
        ));
    }
    if expected == "reviewer" && !via_round && !run::written(p, &st, k, "reviewer") {
        return Err(run::brief_missing(k, result));
    }
    match (f.phase.as_str(), result) {
        // The attempts limit bounds it: the report that reaches the limit parks the fix as any blocked report does.
        ("fix", "blocked")
            if !f.origin_failed.is_empty()
                && f.attempts + 1 < p.policy.limits.max_attempts
                && {
                    // D-110: a block over checks that are all marked `unreachable` parks nothing.
                    let receipts = evidence::load_receipts(p)?;
                    let content = p.content_hash(&p.copy_dir(k)).unwrap_or_default();
                    f.origin_failed.iter().all(|o| {
                        evidence::standing_outcome(&receipts, s(o, "check"), &content)
                            .and_then(|r| r.outcome())
                            == Some("unreachable")
                    })
                } =>
        {
            let checks: Vec<String> = f
                .origin_failed
                .iter()
                .map(|o| s(o, "check").to_string())
                .collect();
            events::append(
                p,
                "checkpoint.fix.blocked",
                json!({"checkpoint": k, "note": note, "checks": checks}),
            )?;
            Ok(json!({"checkpoint": k, "phase": f.phase, "parked": false, "due_again": checks}))
        }
        ("fix", "blocked") => {
            let n = f.attempts + 1;
            let reason = if note.is_empty() {
                strings::t("sweep_core.ckfix.report_inner.22", &[])
            } else {
                note.to_string()
            };
            events::append(
                p,
                "checkpoint.fix.park",
                json!({"checkpoint": k, "reason": reason, "attempts": n}),
            )?;
            write_overlay(p)?;
            p.write_guard()?;
            Ok(json!({"checkpoint": k, "phase": "parked"}))
        }
        ("fix", "gap") => {
            // A gap names each file it needs, and a file already in the fix's list is refused (R-70).
            let what = crate::strings::t("fix.scope.gapfiles.what", &[("k", k)]);
            let check = crate::strings::t("fix.scope.gapfiles.none_check", &[]);
            let named = crate::fixscope::named_files(note);
            if named.is_empty() {
                return Err(refuse_owned(
                    what,
                    crate::strings::t("fix.scope.gapfiles.none", &[]),
                    vec![
                        crate::strings::t("fix.scope.gapfiles.none_step", &[]),
                        crate::strings::t("fix.scope.gapfiles.none_ask", &[("k", k)]),
                    ],
                    check,
                ));
            }
            let live = live(p, &pl, &st, &f);
            if let Some(path) = named
                .iter()
                .find(|n| crate::fixscope::in_list(p, k, &live, n))
            {
                return Err(refuse_owned(
                    what,
                    crate::strings::t("fix.scope.gapfiles.listed", &[("path", path)]),
                    vec![
                        crate::strings::t("fix.scope.gapfiles.listed_step", &[("path", path)]),
                        crate::strings::t("fix.scope.gapfiles.listed_ask", &[("k", k)]),
                    ],
                    check,
                ));
            }
            let missing: Vec<String> = note
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            plan_gap(
                p,
                k,
                &missing,
                &strings::t("sweep_core.ckfix.report_inner.29", &[]),
            )
        }
        ("fix", "built" | "fixed") => {
            for (name, wt) in wts(p, &pl, k)? {
                let merging = gitx::run(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], &[])
                    .map(|o| o.ok)
                    .unwrap_or(false);
                if merging || gitx::has_uncommitted(&wt) {
                    return Err(refuse(
                        strings::t("sweep_core.ckfix.report_inner.16", &[("k", k)]),
                        strings::t(
                            "sweep_core.ckfix.report_inner.17",
                            &[("name", &name.to_string())],
                        ),
                        &[&strings::t("sweep_core.ckfix.report_inner.18", &[])],
                        strings::t("sweep_core.ckfix.report_inner.19", &[]),
                    ));
                }
            }
            let files = changed(p, &pl, &f)?;
            // R-58: a file accepted as format only must still equal the content accepted.
            for (path, sha) in fmt_load(p, k, f.open_seq) {
                if let Some((_, wt, rel, _)) = locate(p, &pl, &f, &path)? {
                    let now = fs::read(wt.join(&rel)).ok().map(|b| util::sha256_hex(&b));
                    let changed_now = files.iter().any(|x| x.0 == path);
                    if changed_now && now.as_deref() != Some(sha.as_str()) {
                        return Err(refuse_owned(
                            crate::strings::t("cli.ckfix.format.stale.what", &[("k", k)]),
                            crate::strings::t("cli.ckfix.format.stale.because", &[("path", &path)]),
                            vec![crate::strings::t(
                                "cli.ckfix.format.stale.step",
                                &[("path", &path)],
                            )],
                            crate::strings::t("cli.ckfix.format.stale.check", &[]),
                        ));
                    }
                }
            }
            let live = live(p, &pl, &st, &f);
            let outside_any = files.iter().any(|(path, st)| !within(&live, path, *st));
            let skip_wanted = f.source == "check" && format_lint_only(&f.origin_failed);
            let mut proven: BTreeMap<String, Value> = BTreeMap::new();
            // A file outside the lists is the reviewer's to judge (D-115); only a format-only change is proven here.
            if outside_any || skip_wanted {
                for (path, status) in &files {
                    if *status != 'M' || (within(&live, path, *status) && !skip_wanted) {
                        continue;
                    }
                    let Some((repo, wt, rel, before)) = locate(p, &pl, &f, path)? else {
                        continue;
                    };
                    // A file the rules below refuse or name is no format-only change.
                    if crate::scope::hard_rule(p, &pl, &st, k, path).is_some() {
                        continue;
                    }
                    let rel = crate::scope::normalize_path(&rel).unwrap_or(rel);
                    if let Ok(v) =
                        crate::scope::fmtproof::prove_in_fix(p, &repo, &wt, &before, &rel)
                    {
                        proven.insert(path.clone(), v);
                    }
                }
            }
            // A file outside the lists is the reviewer's to judge, except one no change may touch: a place the
            // guard protects, a link, a look-alike name, a file outside the repository. Those are refused.
            for (path, status) in &files {
                if within(&live, path, *status) {
                    continue;
                }
                if let Some(rule) = never_allowed(p, &pl, &st, k, path) {
                    return Err(refuse_owned(
                        crate::strings::t("ckfix_recommended.never.what", &[("k", k)]),
                        crate::strings::t(
                            "ckfix_recommended.never.because",
                            &[("path", &shown(path)), ("rule", &rule)],
                        ),
                        vec![crate::strings::t(
                            "ckfix_recommended.never.step",
                            &[("path", &shown(path))],
                        )],
                        crate::strings::t("ckfix_recommended.never.check", &[]),
                    ));
                }
            }
            if files.is_empty() {
                return Err(refuse_owned(
                    crate::strings::t("fix.scope.no_change.what", &[("k", k)]),
                    crate::strings::t("fix.scope.no_change.because", &[]),
                    vec![
                        crate::strings::t("fix.scope.no_change.step", &[]),
                        crate::strings::t("fix.scope.brief.no_change_gap", &[("k", k)]),
                    ],
                    crate::strings::t("fix.scope.no_change.check", &[]),
                ));
            }
            // R-32: a probe that is not yet a permanent test is refused before any check runs again.
            let absent = probe_tests_missing(p, &pl, &f)?;
            if !absent.is_empty() {
                let mut steps = absent.clone();
                steps.push(crate::strings::t("cli.ckfix.probe_missing.step", &[]));
                return Err(refuse_owned(
                    crate::strings::t("cli.ckfix.probe_missing.what", &[("k", k)]),
                    crate::strings::t(
                        "cli.ckfix.probe_missing.because",
                        &[("n", &absent.len().to_string())],
                    ),
                    steps,
                    crate::strings::t("cli.ckfix.probe_missing.check", &[]),
                ));
            }
            crate::fixscope::landing(p, &pl, &f)?;
            // A wave fix is tried on the wave checks; it counts only after the reviewer's clean round.
            let mut deferred: Vec<(String, Value)> = Vec::new();
            let failed = if f.source == "wave" {
                crate::wavecheck::rerun(p, &pl, k, f.wave, false)?
            } else {
                run::run_fix_checks(p, &pl, &st, k, Some(&mut deferred))?
            };
            run::crash_point("fix-report-after-checks");
            if !failed.is_empty() {
                let to = attempt(p, &f, &failed)?;
                let mut steps = fail_lines(&failed);
                steps.push(if to == "parked" {
                    strings::t("sweep_core.ckfix.report_inner.30", &[])
                } else {
                    crate::strings::t("ckfix_recommended.fail.repair", &[])
                });
                return Err(refuse_owned(
                    strings::t("sweep_core.ckfix.report_inner.16", &[("k", k)]),
                    strings::t(
                        "sweep_core.ckfix.report_inner.20",
                        &[("len", &failed.len().to_string())],
                    ),
                    steps,
                    strings::t("sweep_core.ckfix.report_inner.19", &[]),
                ));
            }
            let accepted: BTreeMap<String, String> = files
                .iter()
                .filter(|(path, status)| !within(&live, path, *status))
                .filter_map(|(path, _)| {
                    let v = proven.get(path)?;
                    Some((path.clone(), s(&v["format"], "result_sha256").to_string()))
                })
                .collect();
            fmt_save(p, k, f.open_seq, &accepted)?;
            // The events of the report are the last thing written, in one append (R-34).
            deferred.push((
                "checkpoint.fix.built".to_string(),
                json!({"checkpoint": k, "files": files.iter().map(|x| x.0.clone()).collect::<Vec<_>>(),
                    "note": note, "rid": rid}),
            ));
            events::append_many(p, deferred)?;
            run::crash_point("fix-report-after-event");
            if rid.is_some() {
                run::spend_token(p, &format!("{k}:builder"))?;
            }
            write_overlay(p)?;
            p.write_guard()?;
            // R-70: a fix of only format or lint checks whose every change the failed output names needs
            // no review round: the checks passed above, and the checkpoint's others ran again with them.
            let by_format: BTreeSet<String> = proven.keys().cloned().collect();
            if skip_wanted && lint_accounts(p, &pl, &st, &f, &by_format)? {
                let again = ran_again(p, &pl, k)?;
                let mut v = finish(p, &pl, &f, again)?;
                v["reviewed"] = json!(false);
                v["note"] = json!(crate::strings::t("cli.ckfix.lint.finished", &[("k", k)]));
                return Ok(v);
            }
            // The engine writes the reviewer's brief at the step that needs it, as it does for a unit (R-50).
            let note = run::write_brief(p, k, "reviewer");
            let mut out = json!({"checkpoint": k, "phase": "review"});
            if let Some(n) = note {
                out["brief_note"] = json!(n);
            }
            Ok(out)
        }
        ("review", "findings") => {
            crate::ckconfirm::refuse_fix_review_ends(k, findings)?;
            let listed = finding_list(findings);
            let waiting = waiting_findings(p, &st, &f);
            if let Some((id, x)) = listed.iter().find_map(|x| {
                waiting
                    .iter()
                    .find(|(_, w)| crate::ckreview::same_finding(w, x))
                    .map(|(id, w)| (id.clone(), w.clone()))
            }) {
                return Err(refuse_owned(
                    crate::strings::t("ck_fix_rounds.filed.what", &[("k", k)]),
                    crate::strings::t(
                        "ck_fix_rounds.filed.because",
                        &[
                            ("id", &id),
                            ("title", s(&x, "title")),
                            ("where", s(&x, "where")),
                        ],
                    ),
                    vec![crate::strings::t("ck_fix_rounds.filed.step", &[])],
                    crate::strings::t("ck_fix_rounds.filed.check", &[]),
                ));
            }
            if listed.is_empty() {
                return Err(refuse(
                    strings::t("sweep_core.ckfix.report_inner.23", &[("k", k)]),
                    strings::t("sweep_core.ckfix.report_inner.24", &[]),
                    &[&strings::t("sweep_core.ckfix.report_inner.25", &[])],
                    strings::t("sweep_core.ckfix.report_inner.12", &[]),
                ));
            }
            // R-71: a fix review that files only low findings asks the human to accept or fix them. A low
            // finding the reviewer marks small (a test or a strings key inside the fix's own files) goes
            // back to the builder with no human step.
            let only_low = listed.iter().all(|x| s(x, "severity") == "low");
            let all_small = listed.iter().all(|x| x["small"].as_bool() == Some(true));
            let over = f.rounds + 1 > p.policy.limits.max_rounds;
            let to = if only_low && (!all_small || over) {
                "low"
            } else if !over {
                "fix"
            } else {
                "parked"
            };
            record_round(
                p,
                &pl,
                &f,
                "findings",
                to,
                &listed,
                match to {
                    "low" => crate::strings::t("accept.fix.low.reason", &[]),
                    "parked" => crate::strings::t(
                        "accept.fix.over_rounds",
                        &[("max", &p.policy.limits.max_rounds.to_string())],
                    ),
                    _ => String::new(),
                },
                rid.as_deref(),
            )?;
            run::crash_point("fix-report-after-event");
            if rid.is_some() {
                run::spend_token(p, &format!("{k}:reviewer"))?;
            }
            // R-81: the human findings that wait for a fix join the next round, or stay with a fix parked at
            // its limit of rounds.
            let step = if to == "parked" { "park" } else { "review" };
            if crate::ckhuman::join_after_review(p, k, step)? {
                return Ok(
                    json!({"checkpoint": k, "phase": if to == "parked" { "parked" } else { "fix" },
                    "human_joined": true}),
                );
            }
            Ok(json!({"checkpoint": k, "phase": to}))
        }
        ("review", "built") => {
            crate::ckconfirm::refuse_fix_review_ends(k, findings)?;
            record_round(
                p,
                &pl,
                &f,
                "clean",
                "done",
                &[],
                String::new(),
                rid.as_deref(),
            )?;
            if rid.is_some() {
                run::spend_token(p, &format!("{k}:reviewer"))?;
            }
            run::crash_point("fix-report-before-go-on");
            // R-81: a fix that would end goes to a next round for the human findings that wait.
            if crate::ckhuman::join_after_review(p, k, "review")? {
                return Ok(json!({"checkpoint": k, "phase": "fix", "human_joined": true}));
            }
            go_on(p, &pl, &f)
        }
        (ph, r) => Err(refuse(
            strings::t("sweep_core.ckfix.report_inner.26", &[("r", r), ("k", k)]),
            strings::t("sweep_core.ckfix.report_inner.27", &[("r", r), ("ph", ph)]),
            &[&strings::t("sweep_core.ckfix.report_inner.28", &[])],
            strings::t("sweep_core.ckfix.report_inner.12", &[]),
        )),
    }
}

/// The fix's review is settled (clean, or every finding accepted): the checks run again on the new content,
/// through the engine, and the fix is finished. A wave fix runs the wave checks again, and that run is the
/// wave's new result.
pub(crate) fn go_on(p: &Project, pl: &Plan, f: &CkFixOpen) -> R<Value> {
    let k = f.checkpoint.as_str();
    if f.source == "wave" {
        let failed = crate::wavecheck::rerun(p, pl, k, f.wave, true)?;
        if !failed.is_empty() {
            let to = attempt(p, f, &failed)?;
            return Ok(
                json!({"checkpoint": k, "phase": if to == "parked" { "parked" } else { "fix" },
                "failed_checks": failed}),
            );
        }
        let again: Vec<String> = crate::wavecheck::records(pl)
            .iter()
            .map(|c| s(c, "id").to_string())
            .collect();
        return finish(p, pl, f, again);
    }
    let st = events::replay(p)?;
    let failed = run::run_fix_checks(p, pl, &st, k, None)?;
    if !failed.is_empty() {
        let to = attempt(p, f, &failed)?;
        return Ok(
            json!({"checkpoint": k, "phase": if to == "parked" { "parked" } else { "fix" },
            "failed_checks": failed}),
        );
    }
    // Only the command checks that are switched on ran again; agent-judged ones did not.
    let ran_again = ran_again(p, pl, k)?;
    finish(p, pl, f, ran_again)
}

/// The fix is a plan gap: record it and refuse, naming what is missing.
fn plan_gap(p: &Project, k: &str, missing: &[String], reason: &str) -> R<Value> {
    events::append(
        p,
        "checkpoint.fix.gap",
        json!({"checkpoint": k, "missing": missing, "reason": reason}),
    )?;
    write_overlay(p)?;
    p.write_guard()?;
    Err(refuse_owned(
        strings::t("sweep_core.ckfix.plan_gap.1", &[("k", k)]),
        format!("{reason}: {}", missing.join("; ")),
        vec![
            strings::t("sweep_core.ckfix.plan_gap.2", &[]).to_string(),
            strings::t("sweep_core.ckfix.plan_gap.3", &[("k", k)]),
        ],
        strings::t("sweep_core.ckfix.plan_gap.4", &[]),
    ))
}

/// The checkpoint review filed findings and no fix is open: open one for a builder.
#[allow(clippy::too_many_arguments)]
fn open_from_review(
    p: &Project,
    st: &State,
    pl: &Plan,
    k: &str,
    result: &str,
    role: Option<&str>,
    findings: Option<&Value>,
    token: Option<&str>,
    via_round: bool,
) -> R<Value> {
    let bad = |because: &str| {
        refuse(
            strings::t("sweep_core.ckfix.open_from_review.1", &[("k", k)]),
            because.to_string(),
            &[
                &strings::t("sweep_core.ckfix.open_from_review.2", &[]),
                &strings::t("sweep_core.ckfix.open_from_review.3", &[]),
            ],
            strings::t("sweep_core.ckfix.open_from_review.4", &[]),
        )
    };
    let Some(kr) = pl.checkpoint(k) else {
        return Err(bad(&strings::t(
            "sweep_core.ckfix.open_from_review.15",
            &[],
        )));
    };
    let after = str_list(kr, "after");
    if result != "findings"
        || role != Some("reviewer")
        || st.sync_open.is_some()
        || st.closed.contains_key(k)
        || after.is_empty()
        || !after.iter().all(|u| st.unit_state(u) == "landed")
    {
        return Err(bad(&strings::t(
            "sweep_core.ckfix.open_from_review.16",
            &[],
        )));
    }
    // A checkpoint's review report goes through the review round (it needs an open round and the areas
    // probed), and a parked checkpoint is released only by the human. The older path stays only for a
    // checkpoint whose review is switched off for the run.
    if !via_round && (crate::ckreview::required(st) || crate::ckreview::parked(p, st, k)?) {
        return Err(refuse(
            strings::t("sweep_core.ckfix.open_from_review.5", &[("k", k)]),
            strings::t("sweep_core.ckfix.open_from_review.6", &[]),
            &[
                &strings::t("sweep_core.ckfix.open_from_review.7", &[]),
                &strings::t("sweep_core.ckfix.open_from_review.8", &[]),
            ],
            strings::t("sweep_core.ckfix.open_from_review.9", &[]),
        ));
    }
    if p.policy.roles.tokens && !run::holds_token(p, &format!("{k}:reviewer"), token) {
        return Err(refuse(
            strings::t("sweep_core.ckfix.open_from_review.5", &[("k", k)]),
            strings::t("sweep_core.ckfix.open_from_review.10", &[]),
            &[&strings::t("sweep_core.ckfix.open_from_review.11", &[])],
            strings::t("sweep_core.ckfix.open_from_review.12", &[]),
        ));
    }
    let listed = finding_list(findings);
    if listed.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.ckfix.open_from_review.5", &[("k", k)]),
            strings::t("sweep_core.ckfix.open_from_review.13", &[]),
            &[&strings::t("sweep_core.ckfix.open_from_review.14", &[])],
            strings::t("sweep_core.ckfix.open_from_review.12", &[]),
        ));
    }
    let content = p.content_hash(&p.copy_dir(k)).unwrap_or_default();
    // The findings of a review round carry the round they were filed in, and their numbers inside it.
    let ids: Vec<(u32, u32)> = if via_round {
        crate::ckreview::rounds(p, k)?
            .iter()
            .rev()
            .find(|r| r.source.is_empty() && r.result.as_deref() == Some("findings"))
            .map(|r| (1..=listed.len() as u32).map(|i| (r.round, i)).collect())
            .unwrap_or_default()
    } else {
        vec![]
    };
    open_locked_by(
        p,
        pl,
        k,
        "review",
        vec![],
        (listed, ids),
        &content,
        true,
        None,
        None,
        Some("report"),
    )?;
    Ok(json!({"checkpoint": k, "phase": "fix", "fix_opened": true}))
}

/// The last event of the open fix that a report writes, after the fix was opened.
fn last_fix_event(p: &Project, k: &str, open_seq: u64) -> Option<Value> {
    events::load_log(p)
        .ok()?
        .events
        .into_iter()
        .rev()
        .take_while(|e| e["seq"].as_u64().unwrap_or(0) > open_seq)
        .find(|e| {
            e["checkpoint"] == k
                && matches!(
                    e["kind"].as_str(),
                    Some("checkpoint.fix.built" | "checkpoint.fix.reviewed")
                )
        })
}

/// The same report again: finish what a cut left (the overlay, the guard, the reviewer's brief and the
/// spent token) and answer that it was taken.
fn complete_taken(
    p: &Project,
    pl: &Plan,
    k: &str,
    f: &CkFixOpen,
    ev: &Value,
    token: Option<&str>,
) -> R<Value> {
    write_overlay(p)?;
    p.write_guard()?;
    let built = ev["kind"] == "checkpoint.fix.built";
    let key = format!("{k}:{}", if built { "builder" } else { "reviewer" });
    if run::holds_token(p, &key, token) {
        run::spend_token(p, &key)?;
    }
    let mut out = json!({"checkpoint": k, "phase": f.phase, "taken": true,
        "note": crate::strings::t("cli.report.taken.line", &[("unit", k), ("state", &f.phase)])});
    if built && f.phase == "review" {
        if let Some(n) = run::write_brief_if_missing(p, k, "reviewer") {
            out["brief_note"] = json!(n);
        }
    }
    // A review report cut after its event: the idempotent rest of its branch still follows, while the fix
    // stands where the event left it (R-81 for the human findings that wait, the checks for a clean round).
    if !built {
        let clean = s(ev, "result") == "clean";
        let stands = if clean {
            f.phase == "review"
        } else {
            f.phase == s(ev, "to")
        };
        if stands {
            let step = if clean {
                "review"
            } else if f.phase == "parked" {
                "park"
            } else {
                "review"
            };
            if crate::ckhuman::join_after_review(p, k, step)? {
                out["human_joined"] = json!(true);
            } else if clean {
                let v = go_on(p, pl, f)?;
                if let Some(m) = v.as_object() {
                    for (key, val) in m {
                        out[key.as_str()] = val.clone();
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Record a review round of the fix: its number, the content it judged and what it covered.
#[allow(clippy::too_many_arguments)]
fn record_round(
    p: &Project,
    pl: &Plan,
    f: &CkFixOpen,
    result: &str,
    to: &str,
    listed: &[Value],
    reason: String,
    rid: Option<&str>,
) -> R<()> {
    let round = f.rounds_log.len() + 1;
    let covered = if round == 1 {
        strings::t("sweep_core.ckfix.record_round.1", &[]).to_string()
    } else {
        strings::t(
            "sweep_core.ckfix.record_round.2",
            &[("v1", &(round - 1).to_string())],
        )
    };
    let content = p
        .content_hash(&p.copy_dir(&f.checkpoint))
        .unwrap_or_default();
    events::append(
        p,
        "checkpoint.fix.reviewed",
        json!({"checkpoint": f.checkpoint, "round": round, "content": content,
               "heads": heads(p, pl, &f.checkpoint)?, "covered": covered,
               "result": result, "to": to, "findings": listed, "reason": reason, "rid": rid}),
    )?;
    write_overlay(p)?;
    p.write_guard()?;
    Ok(())
}

/// The fix is reviewed clean and its checks pass: record which units' files it touched.
fn finish(p: &Project, pl: &Plan, f: &CkFixOpen, rerun: Vec<String>) -> R<Value> {
    let files = changed(p, pl, f)?;
    let mut by_file = serde_json::Map::new();
    let mut units: Vec<String> = Vec::new();
    for (path, _) in &files {
        let us = units_of_file(p, pl, &f.checkpoint, path);
        for u in &us {
            if !units.contains(u) {
                units.push(u.clone());
            }
        }
        by_file.insert(path.clone(), json!(us));
    }
    // R-58: a file accepted as format only carries its mark in a field of its own, apart from the units.
    let marks: serde_json::Map<String, Value> = fmt_load(p, &f.checkpoint, f.open_seq)
        .keys()
        .filter(|path| files.iter().any(|x| &x.0 == *path))
        .map(|path| (path.clone(), json!(crate::scope::fmtproof::MARK_FORMAT)))
        .collect();
    units.sort();
    let names: Vec<String> = files.iter().map(|x| x.0.clone()).collect();
    events::append(
        p,
        "checkpoint.fix.done",
        json!({"checkpoint": f.checkpoint, "files": names, "units": units, "by_file": by_file, "marks": marks,
               "after": heads(p, pl, &f.checkpoint)?}),
    )?;
    write_overlay(p)?;
    p.write_guard()?;
    Ok(
        json!({"checkpoint": f.checkpoint, "phase": "done", "files": names, "units": units,
        "checks_run_again": rerun}),
    )
}

/// What aborting the fix loses (R-40): its commits, its review rounds and the findings that open again,
/// each as one text.
fn lost_by_abort(p: &Project, pl: &Plan, f: &CkFixOpen) -> (String, String, String) {
    let mut commits: Vec<String> = Vec::new();
    for (name, wt) in wts(p, pl, &f.checkpoint).unwrap_or_default() {
        if let Some((_, before)) = f.before.iter().find(|(r, _)| *r == name) {
            let log = gitx::must(&wt, &["log", "--oneline", &format!("{before}..HEAD")])
                .unwrap_or_default();
            commits.extend(log.lines().take(20).map(|l| l.trim().to_string()));
        }
    }
    let rounds: Vec<String> = f
        .rounds_log
        .iter()
        .map(|r| {
            crate::strings::t(
                "ck_fix_rounds.abort.round_item",
                &[("n", &r["round"].to_string()), ("result", s(r, "result"))],
            )
        })
        .collect();
    let mut open: Vec<String> = f
        .origin_ids
        .iter()
        .zip(&f.origin_findings)
        .map(|((r, i), x)| format!("r{r}.{i} {}", s(x, "title")))
        .collect();
    open.extend(
        f.added
            .iter()
            .map(|(id, x)| format!("{id} {}", s(x, "title"))),
    );
    open.extend(
        f.origin_failed
            .iter()
            .map(|x| crate::strings::t("ck_fix_rounds.abort.check_item", &[("id", s(x, "check"))])),
    );
    let none = crate::strings::t("ck_fix_rounds.abort.none", &[]);
    let join = |v: Vec<String>| {
        if v.is_empty() {
            none.clone()
        } else {
            v.join("; ")
        }
    };
    (join(commits), join(rounds), join(open))
}

/// The events of the log, read once for the decided findings of a fix brief; none when the fix decided no
/// finding or the log cannot be read.
pub(crate) fn decided_log(p: &Project, f: &CkFixOpen) -> Vec<Value> {
    if f.decided.is_empty() {
        return Vec::new();
    }
    events::load_log(p).map(|l| l.events).unwrap_or_default()
}

/// What the human gave with an accept of a finding decided while the fix was open, as the `reason` of its
/// settle event holds it; empty for a decline, for the judge's accept and for an accept with neither a reason
/// nor a follow-up (R-109).
pub(crate) fn decided_reason(log: &[Value], d: &Value) -> String {
    if s(d, "fate") != "accepted" {
        return String::new();
    }
    crate::unitaccept::why::human_reason_at(
        log,
        d["seq"].as_u64().unwrap_or(0),
        &["checkpoint.finding.settle"],
    )
}

/// Settle a finding the human accepted or declined while the fix is open (R-57, D-27): the finding leaves the
/// fix and what the fix did for it stays. Returns true when it was the last finding the fix was opened for:
/// a fix with commits goes on to its review, one with no commit is ended by the caller. A fix that is parked
/// or in its low step is open too, so a finding decided then leaves it the same way; it never returns true
/// for such a fix, which stays where it is until the human releases it (see `none_left`).
pub(crate) fn decide_in(
    o: &mut CkFixOpen,
    pairs: &[(u32, u32)],
    fate: &str,
    had_commits: bool,
    seq: u64,
) -> bool {
    let was_open = !o.findings.is_empty();
    let mut any = false;
    for (r, i) in pairs {
        let id = format!("r{r}.{i}");
        let from_origin = (o.origin_ids.len() == o.origin_findings.len())
            .then(|| o.origin_ids.iter().position(|x| x == &(*r, *i)))
            .flatten()
            .map(|n| o.origin_findings[n].clone());
        let found = from_origin.or_else(|| o.added.iter().find(|a| a.0 == id).map(|a| a.1.clone()));
        let Some(fv) = found else { continue };
        if o.decided.iter().any(|d| d["id"] == json!(id)) {
            continue;
        }
        o.findings.retain(|x| *x != fv);
        o.decided.push(
            json!({"id": id, "fate": fate, "finding": fv, "had_commits": had_commits, "seq": seq}),
        );
        any = true;
    }
    let last = any
        && was_open
        && o.findings.is_empty()
        && o.failed.is_empty()
        && matches!(o.phase.as_str(), "fix" | "scope");
    if last && had_commits {
        o.phase = "review".into();
        o.reason.clear();
    }
    last
}

/// A fix parked while it was fixing whose every finding is decided: no work is left in it, yet it stays parked
/// until the human releases it (R-57). The release then sends a fix with commits to its review and ends a fix
/// with none.
pub(crate) fn none_left(o: &CkFixOpen) -> bool {
    o.phase == "parked"
        && !o.parked_in_review
        && o.findings.is_empty()
        && o.failed.is_empty()
        && !o.decided.is_empty()
}

/// Whether the fix made commits, or leaves changes in the working copy (R-57).
pub(crate) fn has_commits(p: &Project, f: &CkFixOpen) -> bool {
    let Ok(pl) = plan::load(p) else {
        return f.built > 0;
    };
    for (name, wt) in wts(p, &pl, &f.checkpoint).unwrap_or_default() {
        if let Some((_, before)) = f.before.iter().find(|(r, _)| *r == name) {
            let n = gitx::must(&wt, &["rev-list", "--count", &format!("{before}..HEAD")])
                .ok()
                .and_then(|x| x.trim().parse::<u32>().ok())
                .unwrap_or(0);
            if n > 0 || gitx::has_uncommitted(&wt) {
                return true;
            }
        }
    }
    false
}

/// The end of a fix that has no commit when the human decided its last finding: it closes with no review
/// (D-27). The event is written in one append with the decision.
pub(crate) fn empty_done(p: &Project, pl: &Plan, f: &CkFixOpen) -> R<(String, Value)> {
    Ok((
        "checkpoint.fix.done".to_string(),
        json!({"checkpoint": f.checkpoint, "files": [], "units": [], "by_file": {}, "marks": {},
               "after": heads(p, pl, &f.checkpoint)?, "no_review": true}),
    ))
}

/// `bf checkpoint fix <K> --abort` and `--release --quote "..."`.
pub fn command(
    p: &Project,
    k: &str,
    quote: &str,
    abort: bool,
    release: bool,
    open: bool,
) -> R<Value> {
    let _lock = crate::lock::engine(p, &strings::t("sweep_core.ckfix.command.1", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    if open {
        return reopen(p, &st, k);
    }
    let Some(f) = st.ck_fix.clone().filter(|f| f.checkpoint == k) else {
        return Err(refuse_owned(
            crate::strings::t("cli.ckfix.settle.what", &[("k", k)]),
            crate::strings::t("cli.ckfix.settle.none_open", &[]),
            vec![
                crate::strings::t("cli.ckfix.settle.step_status", &[]),
                crate::strings::t("cli.ckfix.open.step_open", &[]),
            ],
            crate::strings::t("cli.ckfix.settle.check", &[]),
        ));
    };
    let pl = plan::load(p)?;
    let mut abort_words: Option<(u64, String)> = None;
    if abort && f.built > 0 {
        // R-40: a fix with a built round is aborted only in the human's words, written after the list of
        // what the abort loses was shown.
        // New work after the latest list makes that list out of date: list again.
        if quote.trim().is_empty() || f.abort_listed == 0 || f.work_seq > f.abort_listed {
            let lost = lost_by_abort(p, &pl, &f);
            events::append(p, "checkpoint.fix.abort.listed", json!({"checkpoint": k}))?;
            return Err(refuse_owned(
                crate::strings::t("ck_fix_rounds.abort.what", &[("k", k)]),
                crate::strings::t(
                    "ck_fix_rounds.abort.because",
                    &[
                        ("k", k),
                        ("commits", &lost.0),
                        ("rounds", &lost.1),
                        ("findings", &lost.2),
                    ],
                ),
                vec![
                    crate::strings::t(
                        "ck_fix_rounds.abort.step_saved",
                        &[(
                            "saved",
                            &crate::fixscope::next_save_dir(p, k).to_string_lossy(),
                        )],
                    ),
                    crate::strings::t("ck_fix_rounds.abort.step_show", &[]),
                    crate::strings::t("ck_fix_rounds.abort.step_quote", &[("k", k)]),
                ],
                crate::strings::t("ck_fix_rounds.abort.check", &[]),
            ));
        }
        let (turn, text) = crate::decisions::decide_turn(
            p,
            &st,
            f.work_seq.max(f.abort_listed),
            events::Decide::Approve,
            crate::decisions::Kind::Release,
            quote,
        )?;
        let _ = text;
        abort_words = Some((turn, quote.trim().to_string()));
    }
    if abort {
        // The work is saved before anything is reset; a failure to save resets nothing.
        let saved = crate::fixscope::save_work(p, &pl, &f)?;
        for (name, wt) in wts(p, &pl, k)? {
            if let Some((_, before)) = f.before.iter().find(|(r, _)| *r == name) {
                gitx::must(&wt, &["reset", "--hard", "-q", before])?;
                gitx::must(&wt, &["clean", "-fdq"])?;
            }
        }
        let mut data = json!({"checkpoint": k, "saved": saved});
        if let Some((turn, q)) = &abort_words {
            data["turn"] = json!(turn);
            data["quote"] = json!(q);
        }
        events::append(p, "checkpoint.fix.abort", data)?;
        write_overlay(p)?;
        p.write_guard()?;
        return Ok(
            json!({"checkpoint": k, "aborted": true, "saved": saved, "message": crate::strings::t("fix.scope.abort.message", &[])}),
        );
    }
    if release {
        // A fix in `gap` is released only after an amendment was approved since the gap (FU-83).
        if f.phase == "gap" && !events::gap_closed(&st, &f) {
            return Err(refuse_owned(
                crate::strings::t("accept.fix.release.what", &[("k", k)]),
                crate::strings::t("accept.fix.release.gap_open", &[("k", k)]),
                vec![
                    crate::strings::t("accept.fix.release.gap_open_step", &[]),
                    crate::strings::t("accept.fix.release.gap_open_abort", &[("k", k)]),
                ],
                crate::strings::t("accept.fix.release.check", &[]),
            ));
        }
        if !matches!(f.phase.as_str(), "parked" | "low" | "gap") {
            return Err(refuse_owned(
                crate::strings::t("accept.fix.release.what", &[("k", k)]),
                crate::strings::t("accept.fix.release.because", &[("phase", &f.phase)]),
                vec![crate::strings::t("accept.fix.step_next", &[])],
                crate::strings::t("accept.fix.release.check", &[]),
            ));
        }
        run::observe_holds(p)?;
        let st = events::require_chain(p)?;
        let bound = match events::release_bound(&st, k, f.park_seq, u64::MAX) {
            Ok(b) => b,
            Err(h) => {
                return Err(crate::ckreview::hold_refusal(
                    &crate::strings::t("accept.fix.release.hold_what", &[]),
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
            crate::decisions::Kind::Fix,
            quote,
        )?;
        let carried: Vec<String> = if f.phase == "low" {
            open_ids(&f).into_iter().map(|x| x.0).collect()
        } else {
            vec![]
        };
        let (items, after) = release_events(
            p,
            &f,
            json!({"checkpoint": k, "turn": turn, "quote": quote.trim()}),
        )?;
        events::append_many(p, items)?;
        // The human findings that waited while the fix was in `gap` join it as it leaves the gap (R-81).
        if f.phase == "gap" {
            crate::ckhuman::join_after_gap(p, k)?;
        }
        write_overlay(p)?;
        let mut v = json!({"checkpoint": k, "released": true});
        release_after(p, k, after, &mut v);
        p.write_guard()?;
        if !carried.is_empty() {
            v["carried"] = json!(carried);
            v["message"] = json!(crate::strings::t(
                "fix_add.release.carried",
                &[("k", k), ("ids", &carried.join(", "))]
            ));
        }
        return Ok(v);
    }
    Err(refuse_owned(
        crate::strings::t("cli.ckfix.needs.what", &[("k", k)]),
        crate::strings::t("cli.ckfix.open.needs", &[]),
        vec![crate::strings::t("cli.ckfix.open.needs_step", &[])],
        crate::strings::t("cli.ckfix.needs.check", &[]),
    ))
}

/// `bf checkpoint fix <K> --open`: a fix for the failed checks of the checkpoint's current content, when
/// none is open. The engine lock is held by the caller.
fn reopen(p: &Project, st: &State, k: &str) -> R<Value> {
    let what = crate::strings::t("cli.ckfix.open.what", &[("k", k)]);
    let no = |because: String, step: String| {
        refuse_owned(
            what.clone(),
            because,
            vec![step],
            crate::strings::t("cli.ckfix.open.worked", &[]),
        )
    };
    let step = crate::strings::t("cli.ckfix.open.step_status", &[]);
    if st.ck_fix.is_some() {
        return Err(no(
            crate::strings::t("cli.ckfix.open.fix_open", &[("k", k)]),
            step,
        ));
    }
    if st.sync_open.is_some() {
        return Err(no(crate::strings::t("cli.ckfix.open.sync_open", &[]), step));
    }
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(no(
            crate::strings::t("cli.ckfix.open.no_checkpoint", &[]),
            step,
        ));
    };
    let after = str_list(kr, "after");
    if st.closed.contains_key(k)
        || after.is_empty()
        || !after.iter().all(|u| st.unit_state(u) == "landed")
    {
        return Err(no(
            crate::strings::t("cli.ckfix.open.not_landed", &[]),
            step,
        ));
    }
    let content = p.content_hash(&p.copy_dir(k)).unwrap_or_default();
    let receipts = evidence::load_receipts(p)?;
    let (failed, unreachable) = failing_checks(&pl, st, &receipts, kr, &content);
    if unreachable {
        return Err(no(
            crate::strings::t("cli.ckfix.open.unreachable", &[("k", k)]),
            step,
        ));
    }
    if failed.is_empty() || content.is_empty() {
        return Err(no(
            crate::strings::t("cli.ckfix.open.none_failed", &[("k", k)]),
            step,
        ));
    }
    let ids: Vec<String> = failed
        .iter()
        .filter_map(|x| x["check"].as_str().map(String::from))
        .collect();
    open_locked(
        p,
        &pl,
        k,
        "check",
        failed,
        (vec![], vec![]),
        &content,
        true,
        None,
    )?;
    Ok(json!({"checkpoint": k, "opened": true, "failed_checks": ids}))
}

/// The files of a finished fix marked format only, from its `marks`: the files in order.
fn marked_files(marks: &Value) -> Vec<(String, String)> {
    marks
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(f, v)| (f.clone(), v.as_str().unwrap_or("").to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The checkpoint page's line for a finished fix: it says whether a review round happened, taken from the
/// fix's rounds, and ends with the files accepted as format only.
pub fn done_page(rounds_log: &[Value], marks: &Value) -> String {
    let clean = rounds_log
        .last()
        .is_some_and(|r| r["result"].as_str() == Some("clean"));
    let key = if !clean {
        "cli.ckfix.done.no_review"
    } else {
        "cli.ckfix.done.reviewed"
    };
    format!("{}{}", crate::strings::t(key, &[]), marks_page(marks))
}

/// The sentence of a fix's page row that names its files accepted as format only, with a leading space;
/// empty when it has none (R-58).
pub fn marks_page(marks: &Value) -> String {
    let files: Vec<String> = marked_files(marks)
        .into_iter()
        .map(|(f, _)| format!("`{f}`"))
        .collect();
    if files.is_empty() {
        return String::new();
    }
    format!(
        " {}",
        crate::strings::t("cli.ckfix.format.page", &[("files", &files.join(", "))])
    )
}

/// The checkpoint reviewer's section on the files of finished fixes of `k` accepted as format only, each
/// with its mark; empty when no fix has one (R-58).
pub fn marks_md(st: &State, k: &str) -> String {
    let mut rows = String::new();
    for d in st.ck_fixes.iter().filter(|d| d.checkpoint == k) {
        let marks = marked_files(&d.marks);
        if marks.is_empty() {
            continue;
        }
        for path in &d.files {
            let mark = marks
                .iter()
                .find(|(f, _)| f == path)
                .map(|(_, m)| crate::strings::t("cli.ckfix.format.checkpoint_mark", &[("mark", m)]))
                .unwrap_or_default();
            rows.push_str(&crate::strings::t(
                "cli.ckfix.format.checkpoint_row",
                &[("fix", &d.id), ("path", path), ("mark", &mark)],
            ));
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    crate::strings::t("cli.ckfix.format.checkpoint", &[("rows", &rows)])
}

/// The open fix and every finished fix, for `bf status`.
pub fn status_json(st: &State) -> Value {
    json!({
        "open": st.ck_fix.as_ref().map(|f| json!({
            "checkpoint": f.checkpoint, "source": f.source, "phase": f.phase, "rounds": f.rounds,
            "attempts": f.attempts, "reason": f.reason, "missing": f.missing,
            "may_change": f.allowed.iter().chain(f.test_dirs.iter()).collect::<Vec<_>>(),
            "review_rounds": f.rounds_log,
        })),
        "done": st.ck_fixes.iter().map(|d| json!({
            "id": d.id, "checkpoint": d.checkpoint, "source": d.source, "files": d.files,
            "units": d.units, "by_file": d.by_file, "marks": d.marks, "review_rounds": d.rounds_log,
        })).collect::<Vec<_>>(),
    })
}

/// The ids of the finished fixes attributed to a unit.
pub fn fixes_of_unit(st: &State, unit: &str) -> Vec<String> {
    st.ck_fixes
        .iter()
        .filter(|d| d.units.iter().any(|u| u == unit))
        .map(|d| d.id.clone())
        .collect()
}

fn limited(t: String, max: usize) -> String {
    let lines: Vec<&str> = t.lines().collect();
    if lines.len() > max {
        strings::t_raw(
            "sweep_core.ckfix.limited.1",
            &[
                ("v1", &lines[..max].join("\n").to_string()),
                ("v2", &(lines.len() - max).to_string()),
            ],
        )
    } else {
        t
    }
}

/// The brief of the builder or the reviewer of the open fix of `k`.
pub fn brief(p: &Project, f: &CkFixOpen, role: &str) -> R<PathBuf> {
    let k = &f.checkpoint;
    let pl = plan::load(p)?;
    let wc = p.copy_dir(k);
    let mut md = strings::t(
        "sweep_core.ckfix.brief.1",
        &[("k", &k.to_string()), ("role", role)],
    );
    md.push_str(&strings::t(
        "sweep_core.ckfix.brief.2",
        &[
            ("k", &k.to_string()),
            (
                "v2",
                &(match f.source.as_str() {
                    "check" => strings::t("sweep_core.ckfix.brief.2_check", &[]),
                    "wave" => strings::t(
                        "sweep_core.ckfix.brief.3",
                        &[
                            ("wave", &f.wave.to_string()),
                            ("v2", &f.units.join(", ").to_string()),
                        ],
                    ),
                    _ => strings::t("sweep_core.ckfix.brief.4", &[]).to_string(),
                })
                .to_string(),
            ),
            ("display", &wc.display().to_string()),
        ],
    ));
    if !f.failed.is_empty() {
        md.push_str(&strings::t("sweep_core.ckfix.brief.5", &[]));
        for x in &f.failed {
            md.push_str(&strings::t_raw(
                "sweep_core.ckfix.brief.6",
                &[
                    ("v1", x["check"].as_str().unwrap_or("")),
                    ("v2", x["command"].as_str().unwrap_or("")),
                    ("v3", &x["exit"].to_string()),
                    (
                        "v4",
                        &(limited(x["tail"].as_str().unwrap_or("").to_string(), 60)).to_string(),
                    ),
                ],
            ));
        }
    }
    if role == "builder" && f.source != "wave" {
        let st = events::replay(p)?;
        let list = run::fix_unit_checks(p, &pl, &st, k);
        if !list.is_empty() {
            md.push_str(&format!(
                "## {}\n\n{}\n\n",
                crate::strings::t("cli.report.fix_checks.title", &[]),
                crate::strings::t("cli.report.fix_checks.intro", &[])
            ));
            for a in &list {
                md.push_str(&format!(
                    "{}\n",
                    crate::strings::t(
                        "cli.report.fix_checks.item",
                        &[
                            ("id", &a.id()),
                            ("name", &a.name),
                            ("command", &a.command_line())
                        ]
                    )
                ));
            }
            md.push('\n');
        }
    }
    if role == "builder" && !f.blocked_notes.is_empty() {
        md.push_str(&format!(
            "## {}\n\n",
            crate::strings::t("load.brief.blocked_title", &[])
        ));
        for n in &f.blocked_notes {
            md.push_str(&format!("- {n}\n"));
        }
        md.push_str(&format!(
            "\n{}\n\n",
            crate::strings::t("load.brief.blocked_rule", &[])
        ));
    }
    if !f.findings.is_empty() {
        md.push_str(&strings::t("sweep_core.ckfix.brief.7", &[]));
        for x in &f.findings {
            md.push_str(&strings::t_raw(
                "sweep_core.ckfix.brief.17",
                &[
                    ("v1", x["severity"].as_str().unwrap_or("")),
                    ("v2", x["title"].as_str().unwrap_or("")),
                    ("v3", x["where"].as_str().unwrap_or("")),
                    ("v4", x["action"].as_str().unwrap_or("")),
                ],
            ));
            if !s(x, "probe").is_empty() {
                md.push_str(&strings::t(
                    "sweep_core.ckfix.brief.8",
                    &[
                        ("v1", s(x, "probe")),
                        ("v2", s(x, "probe_stored")),
                        ("v3", s(x, "probe_file")),
                        ("v4", s(x, "probe_expect")),
                        ("v5", &x["probe_expect_exit"].to_string()),
                        ("v6", s(x, "probe_command")),
                    ],
                ));
            }
        }
        md.push('\n');
    }
    md.push_str(&design::brief_section(f, role));
    let round_n = f.rounds_log.len() + 1;
    if round_n > 1 {
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t(
                "ck_fix_rounds.brief.round_title",
                &[("n", &round_n.to_string())]
            ),
            crate::strings::t(
                "ck_fix_rounds.round.note",
                &[("k", k), ("n", &round_n.to_string())]
            )
        ));
    }
    if !f.decided.is_empty() {
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("ck_fix_rounds.brief.decided_title", &[]),
            crate::strings::t(
                if role == "builder" {
                    "ck_fix_rounds.brief.decided_builder"
                } else {
                    "ck_fix_rounds.brief.decided_reviewer"
                },
                &[]
            )
        ));
        let log = decided_log(p, f);
        for d in &f.decided {
            md.push_str(&format!(
                "- {}\n",
                crate::strings::t(
                    "ck_fix_rounds.brief.decided_item",
                    &[
                        ("id", s(d, "id")),
                        ("fate", s(d, "fate")),
                        ("title", s(&d["finding"], "title")),
                        (
                            "commits",
                            &crate::strings::t(
                                if d["had_commits"].as_bool() == Some(true) {
                                    "ck_fix_rounds.brief.had_commits"
                                } else {
                                    "ck_fix_rounds.brief.no_commits"
                                },
                                &[]
                            )
                        ),
                    ]
                )
            ));
            md.push_str(&crate::unitaccept::why::block_of_stored(&decided_reason(
                &log, d,
            )));
        }
        md.push('\n');
    }
    if role == "reviewer" {
        let st = events::replay(p)?;
        let waiting = waiting_findings(p, &st, f);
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
                            ("where", s(x, "where")),
                            ("title", s(x, "title")),
                        ]
                    )
                ));
            }
            md.push('\n');
        }
    }
    // The findings the human decided are listed apart (R-57), not among those this fix answers.
    let origin: Vec<_> = f
        .origin_ids
        .iter()
        .zip(&f.origin_findings)
        .filter(|(_, x)| !is_decided(f, x))
        .collect();
    if f.confirm && !origin.is_empty() && f.origin_ids.len() == f.origin_findings.len() {
        let st = events::replay(p)?;
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("fix_sources.title", &[]),
            crate::strings::t(
                if role == "builder" {
                    "fix_sources.intro.builder"
                } else {
                    "fix_sources.intro.reviewer"
                },
                &[]
            )
        ));
        for ((round, number), x) in origin {
            let source = crate::ckconfirm::source_of(&st, k, *round);
            md.push_str(&format!(
                "- {}\n",
                crate::strings::t_raw(
                    "fix_sources.item",
                    &[
                        ("id", &format!("r{round}.{number}")),
                        ("source", &crate::ckconfirm::source_text(&source)),
                        ("severity", s(x, "severity")),
                        ("where", s(x, "where")),
                        ("title", s(x, "title")),
                        ("action", s(x, "action")),
                    ]
                )
            ));
        }
        md.push('\n');
    }
    let added_r: Vec<&(String, Value)> = f
        .added
        .iter()
        .filter(|a| {
            a.0.starts_with('r') && !f.outside_design.contains(&a.0) && !is_decided(f, &a.1)
        })
        .collect();
    let outside: Vec<&(String, Value)> = f
        .added
        .iter()
        .filter(|a| f.outside_design.contains(&a.0))
        .collect();
    if !outside.is_empty() {
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("human_fix.brief.title", &[]),
            crate::strings::t(
                if role == "builder" {
                    "human_fix.brief.intro.builder"
                } else {
                    "human_fix.brief.intro.reviewer"
                },
                &[]
            )
        ));
        for (id, x) in outside {
            md.push_str(&format!(
                "- {}\n",
                crate::strings::t_raw(
                    "human_fix.brief.item",
                    &[
                        ("id", id),
                        ("severity", s(x, "severity")),
                        ("action", s(x, "action")),
                    ]
                )
            ));
        }
        md.push('\n');
    }
    if f.confirm && !added_r.is_empty() {
        let st = events::replay(p)?;
        md.push_str(&format!(
            "## {}\n\n",
            crate::strings::t("fix_add.brief.title", &[])
        ));
        for (id, x) in added_r {
            let round = id[1..]
                .split_once('.')
                .and_then(|(a, _)| a.parse::<u32>().ok())
                .unwrap_or(0);
            let source = crate::ckconfirm::source_of(&st, k, round);
            md.push_str(&format!(
                "- {}\n",
                crate::strings::t_raw(
                    "fix_sources.item",
                    &[
                        ("id", id),
                        ("source", &crate::ckconfirm::source_text(&source)),
                        ("severity", s(x, "severity")),
                        ("where", s(x, "where")),
                        ("title", s(x, "title")),
                        ("action", s(x, "action")),
                    ]
                )
            ));
        }
        md.push('\n');
    }
    {
        let st = events::replay(p)?;
        let lv = live(p, &pl, &st, f);
        let mut content = lv.allowed.clone();
        content.extend(lv.test_dirs.iter().cloned());
        md.push_str(&run::later_checks_md(&pl, k, &content));
    }
    let accepted = fmt_load(p, k, f.open_seq);
    if role == "reviewer" && !accepted.is_empty() {
        md.push_str(&crate::strings::t(
            "cli.ckfix.format.reviewer",
            &[("mark", crate::scope::fmtproof::MARK_FORMAT)],
        ));
        for path in accepted.keys() {
            md.push_str(&format!(
                "- `{path}` ({})\n",
                crate::scope::fmtproof::MARK_FORMAT
            ));
        }
        md.push('\n');
    }
    if role == "builder" {
        let st = events::replay(p)?;
        let lv = live(p, &pl, &st, f);
        md.push_str(&format!(
            "## {}\n\n{}\n\n",
            crate::strings::t("ckfix_recommended.brief.list_title", &[]),
            crate::strings::t("ckfix_recommended.brief.list_intro", &[])
        ));
        for g in lv.allowed.iter() {
            md.push_str(&format!("- `{g}`\n"));
        }
        for g in &lv.test_dirs {
            md.push_str(&format!(
                "- `{g}` {}\n",
                crate::strings::t("fix.scope.brief.new_tests", &[])
            ));
        }
        md.push_str(&format!(
            "\n{}\n",
            crate::strings::t("briefs_roles.owns.hint", &[("unit", k)])
        ));
        md.push_str(&builder_extras(p, &st, f));
        md.push('\n');
        md.push_str(&outside_section(p, &pl, f, role)?);
        md.push_str(&format!(
            "\n## {}\n\n- {}\n- {}\n- {}\n- {}\n- {}\n- {}\n- {}\n",
            crate::strings::t("fix.scope.brief.rules_title", &[]),
            crate::strings::t("fix.scope.brief.rule_weaken", &[]),
            crate::strings::t("fix.scope.brief.rule_commit", &[]),
            crate::strings::t(
                "fix.scope.brief.rule_run",
                &[("wc", &wc.display().to_string())]
            ),
            crate::strings::t("fix.scope.brief.rule_report", &[("k", k)]),
            crate::strings::t("ckfix_recommended.brief.outside_rule", &[]),
            crate::strings::t("fix.scope.brief.gap", &[("k", k)]),
            crate::strings::t("fix.scope.brief.rule_blocked", &[("k", k)])
        ));
    } else {
        let round = f.rounds_log.len() + 1;
        md.push_str(&strings::t(
            "sweep_core.ckfix.brief.9",
            &[("round", &round.to_string())],
        ));
        if round == 1 {
            md.push_str(&strings::t("sweep_core.ckfix.brief.10", &[]));
        } else {
            md.push_str(&strings::t("sweep_core.ckfix.brief.11", &[]));
        }
        md.push_str(&strings::t("sweep_core.ckfix.brief.12", &[]));
        if !f.history.is_empty() {
            md.push_str(&strings::t("sweep_core.ckfix.brief.13", &[]));
            for h in &f.history {
                for (n, x) in h["findings"].as_array().into_iter().flatten().enumerate() {
                    let (id, round) = if h["round"].as_u64().unwrap_or(0) >= 1 {
                        (
                            format!("{} ", finding_id(&f.checkpoint, h, n + 1)),
                            h["ck_round"].to_string(),
                        )
                    } else {
                        (String::new(), h["round"].to_string())
                    };
                    let line = strings::t_raw(
                        "sweep_core.ckfix.brief.14",
                        &[
                            ("v1", &round),
                            ("v2", x["severity"].as_str().unwrap_or("")),
                            ("v3", x["title"].as_str().unwrap_or("")),
                            ("v4", x["where"].as_str().unwrap_or("")),
                            ("v5", x["action"].as_str().unwrap_or("")),
                        ],
                    );
                    md.push_str(&format!("- {id}{}", line.trim_start_matches("- ")));
                }
            }
            md.push('\n');
        }
        let last = f.rounds_log.last();
        for (name, wt) in wts(p, &pl, k)? {
            let before = f
                .before
                .iter()
                .find(|(r, _)| *r == name)
                .map(|(_, h)| h.clone())
                .unwrap_or_default();
            if before.is_empty() {
                continue;
            }
            if let Some(l) = last {
                let judged = l["heads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|h| h["repo"] == name.as_str())
                    .and_then(|h| h["head"].as_str())
                    .unwrap_or("")
                    .to_string();
                if !judged.is_empty() {
                    md.push_str(&strings::t_raw(
                        "sweep_core.ckfix.brief.15",
                        &[
                            ("v1", &l["round"].to_string()),
                            ("name", &name.to_string()),
                            (
                                "v3",
                                &(limited(
                                    gitx::must(&wt, &["diff", &judged, "HEAD"]).unwrap_or_default(),
                                    400,
                                ))
                                .to_string(),
                            ),
                        ],
                    ));
                }
            }
            md.push_str(&strings::t_raw(
                "sweep_core.ckfix.brief.16",
                &[
                    ("name", &name.to_string()),
                    (
                        "v2",
                        &(limited(
                            gitx::must(&wt, &["diff", &before, "HEAD"]).unwrap_or_default(),
                            400,
                        ))
                        .to_string(),
                    ),
                ],
            ));
        }
        md.push_str(&outside_section(p, &pl, f, role)?);
        md.push_str(&claim_section(p, f));
        md.push_str(&format!(
            "{}\n",
            crate::strings::t("ckfix_recommended.brief.judge", &[("k", k)])
        ));
    }
    if role != "builder" {
        md.push('\n');
    }
    md.push_str(&format!(
        "- {}\n",
        crate::strings::t("cli.evidence.brief.rule.checks_engine", &[])
    ));
    if role != "builder" {
        md.push_str(&format!(
            "- {}\n",
            crate::strings::t("cli.evidence.brief.rule.reviewer_receipts", &[])
        ));
    }
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    let path = p.briefs_dir().join(format!("{k}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}

/// The builder's brief on saved work (R-70).
fn builder_extras(p: &Project, st: &State, f: &CkFixOpen) -> String {
    use crate::strings::t;
    let mut md = String::new();
    if !f.from_saved.is_empty() {
        let note = crate::fixscope::reopened(p, &f.from_saved);
        md.push_str(&format!(
            "\n## {}\n\n{}\n\n",
            t("fix.scope.brief.saved_title", &[]),
            t("fix.scope.brief.saved_intro", &[("saved", &f.from_saved)])
        ));
        for a in note["applied"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
        {
            md.push_str(&format!(
                "{}\n",
                t("fix.scope.brief.saved_applied", &[("path", a)])
            ));
        }
        for n in note["not_applied"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
        {
            md.push_str(&format!(
                "{}\n",
                t("fix.scope.brief.saved_not", &[("why", n)])
            ));
        }
    }
    let _ = st;
    md
}

/// A path as the brief prints it inside a code span: a backtick, a backslash and a control character are
/// written as escapes, so no name can close the span or start a line of its own.
fn shown(path: &str) -> String {
    let mut o = String::new();
    for c in path.chars() {
        if c == '`' {
            o.push_str("\\`");
        } else if c == '\\' || c.is_control() {
            o.extend(c.escape_default());
        } else {
            o.push(c);
        }
    }
    o
}

/// The rule that forbids a change to `path` whatever the lists say: a protected place, a link, a look-alike
/// name, a file outside the repository. A file held by a unit that may run beside is named, not refused.
fn never_allowed(p: &Project, pl: &Plan, st: &State, k: &str, path: &str) -> Option<String> {
    let rule = crate::scope::hard_rule(p, pl, st, k, path)?;
    crate::scope::holder_beside(p, pl, st, k, path)
        .is_none()
        .then_some(rule)
}

/// The files the fix changed that lie outside the lists of the checkpoint's units, with the line that
/// says so, for the fix's reviewer. A format-only change accepted by the engine is not listed.
fn outside_section(p: &Project, pl: &Plan, f: &CkFixOpen, role: &str) -> R<String> {
    use crate::strings::t;
    let st = events::replay(p)?;
    let lv = live(p, pl, &st, f);
    let accepted = fmt_load(p, &f.checkpoint, f.open_seq);
    let out: Vec<String> = changed(p, pl, f)?
        .into_iter()
        .filter(|(path, status)| !within(&lv, path, *status) && !accepted.contains_key(path))
        .map(|(path, _)| path)
        .collect();
    if out.is_empty() {
        return Ok(String::new());
    }
    let mut md = format!(
        "## {}\n\n{}\n\n",
        t("ckfix_recommended.brief.outside_title", &[]),
        t(
            if role == "builder" {
                "ckfix_recommended.brief.outside_intro_builder"
            } else {
                "ckfix_recommended.brief.outside_intro"
            },
            &[]
        )
    );
    for path in &out {
        let rule = crate::scope::hard_rule(p, pl, &st, &f.checkpoint, path);
        let path = shown(path);
        let line = match rule {
            Some(rule) => t(
                "ckfix_recommended.brief.outside_file_rule",
                &[("path", &path), ("rule", &rule)],
            ),
            None => t("ckfix_recommended.brief.outside_file", &[("path", &path)]),
        };
        md.push_str(&format!("{line}\n"));
    }
    md.push('\n');
    Ok(md)
}

/// The longest note of the fix builder the brief prints.
const CLAIM_MAX: usize = 2000;

/// The note of the fix builder's latest report, read from its `checkpoint.fix.built` event.
pub fn built_note(p: &Project, f: &CkFixOpen) -> Option<String> {
    let log = events::load_log(p).ok()?;
    log.events
        .iter()
        .rev()
        .filter(|e| {
            e["kind"] == "checkpoint.fix.built"
                && e["checkpoint"] == f.checkpoint.as_str()
                && e["seq"].as_u64().unwrap_or(0) > f.open_seq
        })
        .map(|e| s(e, "note").to_string())
        .next()
}

/// The builder's report as a claim: quoted line by line and cut, so no line of it reads as part of the brief.
fn claim_section(p: &Project, f: &CkFixOpen) -> String {
    use crate::strings::t;
    let Some(note) = built_note(p, f) else {
        return String::new();
    };
    let mut md = format!(
        "## {}\n\n{}\n\n",
        t("ckfix_recommended.brief.claim_title", &[]),
        t(
            "ckfix_recommended.brief.claim_result",
            &[("result", "built")]
        )
    );
    if note.trim().is_empty() {
        md.push_str(&format!(
            "{}\n\n",
            t("ckfix_recommended.brief.claim_none", &[])
        ));
        return md;
    }
    let cut = note.chars().count() > CLAIM_MAX;
    let kept: String = note.chars().take(CLAIM_MAX).collect();
    let kept = kept.replace("\r\n", "\n").replace('\r', "\n");
    for line in kept.lines() {
        md.push_str(&format!("> {line}\n"));
    }
    md.push('\n');
    if cut {
        md.push_str(&format!(
            "{}\n\n",
            t(
                "ckfix_recommended.brief.claim_cut",
                &[("max", &CLAIM_MAX.to_string())]
            )
        ));
    }
    md
}

/// The file the guard reads, for tests and tools.
pub fn overlay_path(p: &Project) -> PathBuf {
    p.intent_state_file("ckfix.json")
}

#[cfg(test)]
mod ckfix_reopen {
    use super::*;

    #[test]
    fn the_kind_of_a_check_is_read_from_its_command() {
        assert_eq!(command_kind("cargo fmt --check"), "format");
        assert_eq!(
            command_kind("cargo +nightly fmt --all -- --check"),
            "format"
        );
        assert_eq!(command_kind("rustfmt --check src/a.rs"), "format");
        assert_eq!(
            command_kind("cargo clippy --all-targets -- -D warnings"),
            "lint"
        );
        assert_eq!(command_kind("cargo nextest run fmt"), "");
        assert_eq!(command_kind("cargo fmt --check && cargo test"), "");
    }

    #[test]
    fn the_output_names_files_and_lines() {
        let top = std::env::temp_dir().join(format!("bf-ckfix-named-{}", std::process::id()));
        fs::create_dir_all(top.join("src")).unwrap();
        fs::write(top.join("src/a.rs"), "x\n").unwrap();
        fs::write(top.join("src/b.rs"), "x\n").unwrap();
        let tail = format!(
            "Diff in {}/src/a.rs:3:\n-x\n+y\nwarning: w\n  --> src/b.rs:7:5\n   |\n7  |     let a = 1;\n8  |     let b = 2;\n   |\nDiff in ../outside.rs:1:\n--> .git/config:1:1\n",
            top.display()
        );
        let n = named_in(&top, &[json!({"tail": tail})], &|_| true);
        let _ = fs::remove_dir_all(&top);
        assert_eq!(n.len(), 2, "{n:?}");
        assert!(n["src/a.rs"].is_empty());
        assert_eq!(
            n["src/b.rs"].iter().copied().collect::<Vec<_>>(),
            vec![7, 8]
        );
    }

    #[test]
    fn a_hunk_is_accounted_for_only_when_it_rewrites_named_lines_and_adds_nothing() {
        let named: BTreeSet<u32> = [4, 5].into_iter().collect();
        assert_eq!(hunk_of("@@ -4 +4 @@ fn a()"), Some((4, 1, 4, 1)));
        assert_eq!(hunk_of("@@ -4,2 +4,3 @@"), Some((4, 2, 4, 3)));
        assert_eq!(hunk_of("@@ -3,0 +4,2 @@"), Some((3, 0, 4, 2)));
        assert_eq!(hunk_of("diff --git a b"), None);
        assert!(hunk_accounted(&named, (4, 1, 4, 1)));
        assert!(hunk_accounted(&named, (4, 2, 4, 1)));
        assert!(hunk_accounted(&named, (4, 1, 4, 0)));
        // A pure insertion beside a named line, and a rewrite that grows, are not accounted for.
        assert!(!hunk_accounted(&named, (4, 0, 5, 3)));
        assert!(!hunk_accounted(&named, (3, 0, 4, 1)));
        assert!(!hunk_accounted(&named, (4, 1, 4, 2)));
        assert!(!hunk_accounted(&named, (3, 2, 3, 2)));
    }

    #[test]
    fn a_named_path_the_place_rule_refuses_is_dropped() {
        let top = std::env::temp_dir().join(format!("bf-ckfix-keep-{}", std::process::id()));
        fs::create_dir_all(top.join("src")).unwrap();
        fs::write(top.join("src/a.rs"), "x\n").unwrap();
        fs::write(top.join("src/b.rs"), "x\n").unwrap();
        let tail = "Diff in src/a.rs:1:\nDiff in src/b.rs:1:\n";
        let n = named_in(&top, &[json!({"tail": tail})], &|path| path != "src/b.rs");
        let _ = fs::remove_dir_all(&top);
        assert_eq!(n.keys().cloned().collect::<Vec<_>>(), vec!["src/a.rs"]);
    }
}
