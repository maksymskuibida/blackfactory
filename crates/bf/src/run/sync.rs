//! `bf checkpoint sync`: the checkpoint takes in the main branch.

use super::*;
use crate::strings;

/// Where the main branch holds commits the open stack of checkpoints lacks: for each repository, the
/// newest open checkpoint that has a branch there and how many commits of the main branch it lacks.
/// Information only; `bf checkpoint sync` takes them in.
pub fn main_ahead(p: &Project, st: &State, pl: &Plan) -> Vec<Value> {
    let heads: Vec<gitx::Heads> = p.repos.iter().map(|r| gitx::heads(&r.path)).collect();
    main_ahead_in(p, st, pl, &heads)
}

/// The same, with each repository's branches already read, in the order of `p.repos`.
pub fn main_ahead_in(p: &Project, st: &State, pl: &Plan, heads: &[gitx::Heads]) -> Vec<Value> {
    let mut out = Vec::new();
    for (r, h) in p.repos.iter().zip(heads) {
        if !h.has(&r.branch) {
            continue;
        }
        for k in pl.checkpoints.iter().rev() {
            let kid = s(k, "id");
            if st.closed.contains_key(kid) {
                continue;
            }
            let cpb = p.checkpoint_branch(kid);
            if !h.has(&cpb) {
                continue;
            }
            let n = gitx::must(
                &r.path,
                &["rev-list", "--count", &format!("{cpb}..{}", r.branch)],
            )
            .unwrap_or_default();
            let n: u64 = n.trim().parse().unwrap_or(0);
            if n > 0 {
                out.push(json!({
                    "repo": r.name, "checkpoint": kid, "commits": n,
                    "base": st.base.get(&r.name),
                    "command": format!("bf checkpoint sync {kid} --quote \"<the human's words>\""),
                }));
            }
            break;
        }
    }
    out
}

/// `bf checkpoint sync <K> --quote "..." [--resolved]`: the human has the checkpoint branch take in the
/// repository's local main branch (no network: pulling into main is an ordinary git command done before).
/// Only at a quiet point; a conflict leaves the merge in progress in the checkpoint's working copy
/// (`--abort` puts everything back). Checks the human switched off are not run, and the answer names them.
/// What `bf checkpoint sync` was asked to do.
#[derive(Clone, Copy, Default)]
pub struct SyncMode {
    /// The human merged by hand: record it.
    pub resolved: bool,
    /// Put the checkpoint back as it was before an open sync started (no human turn needed).
    pub abort: bool,
    /// The human releases a parked sync back to its builder.
    pub release: bool,
    /// The human says to go on with the local main branch when there is no remote or it is out of reach.
    pub local: bool,
}

/// The remote a repository's main branch comes from: `origin`, or the only remote there is.
fn remote_of(r: &Repo) -> Option<String> {
    let list = gitx::must(&r.path, &["remote"]).unwrap_or_default();
    let names: Vec<&str> = list
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if names.contains(&"origin") {
        Some("origin".to_string())
    } else if names.len() == 1 {
        Some(names[0].to_string())
    } else {
        None
    }
}

/// The first step of a sync: bring the repository's local main branch in from its remote, by
/// fast-forward only. Nothing is pushed. Returns what was done, for the answer.
fn update_main_from_remote(k: &str, r: &Repo, local: bool) -> R<Value> {
    let what = strings::t(
        "sweep_core.run_sync.update_main_from_remote.15",
        &[("k", &k.to_string())],
    );
    let b = &r.branch;
    let Some(remote) = remote_of(r) else {
        if local {
            return Ok(json!({"repo": r.name, "remote": null, "updated": false,
                "note": &strings::t("sweep_core.run_sync.update_main_from_remote.16", &[])}));
        }
        return Err(refuse(
            what,
            strings::t(
                "sweep_core.run_sync.update_main_from_remote.1",
                &[("name", &r.name.to_string())],
            ),
            &[&strings::t(
                "sweep_core.run_sync.update_main_from_remote.2",
                &[("k", &k.to_string())],
            )],
            &strings::t("sweep_core.run_sync.update_main_from_remote.3", &[]),
        ));
    };
    let spec = format!("+refs/heads/{b}:refs/remotes/{remote}/{b}");
    let fetched = gitx::run_net(&r.path, &["fetch", "--quiet", &remote, &spec], &[])?;
    if !fetched.ok {
        if local {
            return Ok(json!({"repo": r.name, "remote": remote, "updated": false,
                "note": strings::t("sweep_core.run_sync.update_main_from_remote.17", &[("remote", &remote.to_string()), ("stderr", &fetched.stderr.to_string())])}));
        }
        return Err(refuse(
            what,
            strings::t(
                "sweep_core.run_sync.update_main_from_remote.4",
                &[
                    ("remote", &remote.to_string()),
                    ("name", &r.name.to_string()),
                    ("stderr", &fetched.stderr.to_string()),
                ],
            ),
            &[&strings::t(
                "sweep_core.run_sync.update_main_from_remote.5",
                &[("k", &k.to_string())],
            )],
            &strings::t("sweep_core.run_sync.update_main_from_remote.3", &[]),
        ));
    }
    let remote_ref = format!("refs/remotes/{remote}/{b}");
    let remote_tip = gitx::must(&r.path, &["rev-parse", &remote_ref])?;
    let local_tip =
        gitx::must(&r.path, &["rev-parse", &format!("refs/heads/{b}")]).map_err(|_| {
            refuse(
                what.clone(),
                strings::t(
                    "sweep_core.run_sync.update_main_from_remote.6",
                    &[("b", &b.to_string()), ("name", &r.name.to_string())],
                ),
                &[&strings::t(
                    "sweep_core.run_sync.update_main_from_remote.7",
                    &[],
                )],
                &strings::t("sweep_core.run_sync.update_main_from_remote.8", &[]),
            )
        })?;
    if remote_tip == local_tip || gitx::is_ancestor(&r.path, &remote_tip, &local_tip) {
        return Ok(json!({"repo": r.name, "remote": remote, "updated": false,
            "note": &strings::t("sweep_core.run_sync.update_main_from_remote.18", &[])}));
    }
    if !gitx::is_ancestor(&r.path, &local_tip, &remote_tip) {
        return Err(refuse(
            what,
            strings::t(
                "sweep_core.run_sync.update_main_from_remote.9",
                &[
                    ("b", &b.to_string()),
                    ("name", &r.name.to_string()),
                    ("remote", &remote.to_string()),
                ],
            ),
            &[
                &strings::t(
                    "sweep_core.run_sync.update_main_from_remote.10",
                    &[
                        ("display", &r.path.display().to_string()),
                        ("b", &b.to_string()),
                        ("remote", &remote.to_string()),
                    ],
                ),
                &strings::t("sweep_core.run_sync.update_main_from_remote.11", &[]),
            ],
            &strings::t("sweep_core.run_sync.update_main_from_remote.12", &[]),
        ));
    }
    let moved = if gitx::current_branch(&r.path).as_deref() == Some(b.as_str()) {
        gitx::run(
            &r.path,
            &["merge", "--ff-only", "--quiet", &remote_tip],
            &[],
        )?
    } else {
        gitx::run(
            &r.path,
            &[
                "update-ref",
                &format!("refs/heads/{b}"),
                &remote_tip,
                &local_tip,
            ],
            &[],
        )?
    };
    if !moved.ok {
        return Err(refuse(
            what,
            strings::t(
                "sweep_core.run_sync.update_main_from_remote.13",
                &[
                    ("b", &b.to_string()),
                    ("name", &r.name.to_string()),
                    ("remote", &remote.to_string()),
                    ("stderr", &moved.stderr.to_string()),
                ],
            ),
            &[&strings::t(
                "sweep_core.run_sync.update_main_from_remote.14",
                &[],
            )],
            &strings::t("sweep_core.run_sync.update_main_from_remote.12", &[]),
        ));
    }
    Ok(
        json!({"repo": r.name, "remote": remote, "updated": true, "from": local_tip, "to": remote_tip}),
    )
}

pub fn checkpoint_sync(p: &Project, k: &str, quote: &str, mode: SyncMode) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t(
            "sweep_core.run_sync.checkpoint_sync.34",
            &[("k", &k.to_string())],
        ),
    )?;
    let resolved = mode.resolved;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    if mode.abort {
        return sync_abort(p, &st, k);
    }
    if mode.release {
        return sync_release(p, &st, k, quote);
    }
    let pl = plan::load(p)?;
    if let Some(so) = st.sync_open.clone() {
        if so.checkpoint == k && resolved {
            return sync_hand_resolved(p, &st, &pl, &so, quote);
        }
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.1",
                &[("k", &k.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.2",
                &[
                    ("checkpoint", &so.checkpoint.to_string()),
                    ("phase", &so.phase.to_string()),
                ],
            ),
            &[
                &strings::t("sweep_core.run_sync.checkpoint_sync.3", &[]),
                &strings::t(
                    "sweep_core.run_sync.checkpoint_sync.4",
                    &[("checkpoint", &so.checkpoint.to_string())],
                ),
            ],
            &strings::t("sweep_core.run_sync.checkpoint_sync.5", &[]),
        ));
    }
    if let Some(f) = st.ck_fix.as_ref() {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.1",
                &[("k", &k.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.6",
                &[
                    ("checkpoint", &f.checkpoint.to_string()),
                    ("phase", &f.phase.to_string()),
                ],
            ),
            &[
                &strings::t("sweep_core.run_sync.checkpoint_sync.7", &[]),
                &strings::t(
                    "sweep_core.run_sync.checkpoint_sync.8",
                    &[("checkpoint", &f.checkpoint.to_string())],
                ),
            ],
            &strings::t("sweep_core.run_sync.checkpoint_sync.9", &[]),
        ));
    }
    refuse_if_main_moved(p, &st)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.1",
                &[("k", &k.to_string())],
            ),
            &strings::t("sweep_core.run_sync.checkpoint_sync.10", &[]),
            &[&strings::t("sweep_core.run_sync.checkpoint_sync.11", &[])],
            &strings::t("sweep_core.run_sync.checkpoint_sync.12", &[]),
        ));
    };
    if st.closed.contains_key(k) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.1",
                &[("k", &k.to_string())],
            ),
            &strings::t("sweep_core.run_sync.checkpoint_sync.13", &[]),
            &[&strings::t("sweep_core.run_sync.checkpoint_sync.14", &[])],
            &strings::t("sweep_core.run_sync.checkpoint_sync.15", &[]),
        ));
    }
    let repos: Vec<Repo> = checkpoint_repos(p, &pl, k)?.into_iter().cloned().collect();
    // The tip of the stack: no later checkpoint has started.
    let after: Vec<&Value> = pl
        .checkpoints
        .iter()
        .skip_while(|c| s(c, "id") != k)
        .skip(1)
        .collect();
    for c in after {
        let cid = s(c, "id");
        let started = p
            .repos
            .iter()
            .any(|r| gitx::branch_exists(&r.path, &p.checkpoint_branch(cid)));
        if started {
            return Err(refuse(
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.1",
                    &[("k", &k.to_string())],
                ),
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.16",
                    &[("cid", &cid.to_string())],
                ),
                &[&strings::t(
                    "sweep_core.run_sync.checkpoint_sync.17",
                    &[("cid", &cid.to_string())],
                )],
                &strings::t("sweep_core.run_sync.checkpoint_sync.18", &[]),
            ));
        }
    }
    // A quiet point: no unit between its start and its landing.
    let busy: Vec<String> = st
        .units
        .iter()
        .filter(|(_, u)| {
            matches!(
                u.state.as_str(),
                "running" | "review" | "fixing" | "reviewed" | "blocked" | "parked"
            )
        })
        .map(|(id, u)| format!("{id} ({})", u.state))
        .collect();
    if !busy.is_empty() {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.1",
                &[("k", &k.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.checkpoint_sync.19",
                &[("v1", &busy.join(", ").to_string())],
            ),
            &[
                &strings::t("sweep_core.run_sync.checkpoint_sync.20", &[]),
                &strings::t("sweep_core.run_sync.checkpoint_sync.21", &[]),
                &strings::t("sweep_core.run_sync.checkpoint_sync.22", &[]),
            ],
            &strings::t("sweep_core.run_sync.checkpoint_sync.23", &[]),
        ));
    }
    // The first step: the main branch comes in from the remote, by fast-forward only, and only on the
    // human's words (a sync with words that cannot be used reaches nothing).
    // The main tip is read and the checkpoint merged under one hold of the repositories' locks, so no
    // other intent's merge slips between the read and the note (D-55).
    let merge_locks = lock_repos(p, &repos, "git.lock.step.sync")?;
    let mut main_update: Vec<Value> = Vec::new();
    if !resolved {
        crate::decisions::decide_turn_with(
            p,
            &st,
            0,
            events::Decide::Approve,
            crate::decisions::Kind::Merge,
            quote,
            crate::decisions::same_merge_waiting(p),
        )?;
        // The main branch moves under the repositories' locks (D-50).
        for r in &repos {
            main_update.push(update_main_from_remote(k, r, mode.local)?);
        }
    }
    // What each repository's checkpoint branch lacks.
    struct Step {
        repo: Repo,
        wt: PathBuf,
        main_tip: String,
        old_tip: String,
        lacks: bool,
        hand_merged: bool,
    }
    let cpb = p.checkpoint_branch(k);
    let mut steps: Vec<Step> = Vec::new();
    for r in &repos {
        let main_tip = gitx::must(&r.path, &["rev-parse", &r.branch]).map_err(|_| {
            refuse(
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.1",
                    &[("k", &k.to_string())],
                ),
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.24",
                    &[
                        ("branch", &r.branch.to_string()),
                        ("name", &r.name.to_string()),
                    ],
                ),
                &[&strings::t("sweep_core.run_sync.checkpoint_sync.25", &[])],
                &strings::t("sweep_core.run_sync.checkpoint_sync.26", &[]),
            )
        })?;
        let wt = ensure_checkpoint_worktree(p, k, r)?;
        if gitx::has_uncommitted(&wt) {
            return Err(refuse(
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.1",
                    &[("k", &k.to_string())],
                ),
                &strings::t("sweep_core.run_sync.checkpoint_sync.27", &[]),
                &[&strings::t(
                    "sweep_core.run_sync.checkpoint_sync.28",
                    &[("display", &wt.display().to_string())],
                )],
                &strings::t("sweep_core.run_sync.checkpoint_sync.29", &[]),
            ));
        }
        let lacks = !gitx::is_ancestor(&r.path, &main_tip, &cpb);
        let parents =
            gitx::must(&wt, &["rev-list", "--parents", "-n", "1", "HEAD"]).unwrap_or_default();
        let is_merge = parents.split_whitespace().count() >= 3;
        let known = st
            .synced
            .iter()
            .any(|(kk, rr, mm)| kk == k && rr == &r.name && mm == &main_tip);
        let old_tip = gitx::must(&wt, &["rev-parse", "HEAD"]).unwrap_or_default();
        steps.push(Step {
            repo: r.clone(),
            wt,
            main_tip,
            old_tip,
            lacks,
            hand_merged: resolved && !lacks && !known && is_merge,
        });
    }
    if resolved {
        if let Some(s0) = steps.iter().find(|x| x.lacks) {
            return Err(refuse(
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.1",
                    &[("k", &k.to_string())],
                ),
                strings::t(
                    "sweep_core.run_sync.checkpoint_sync.30",
                    &[("name", &s0.repo.name.to_string())],
                ),
                &[
                    &strings::t(
                        "sweep_core.run_sync.checkpoint_sync.31",
                        &[
                            ("display", &s0.wt.display().to_string()),
                            ("branch", &s0.repo.branch.to_string()),
                        ],
                    ),
                    &strings::t(
                        "sweep_core.run_sync.checkpoint_sync.32",
                        &[("k", &k.to_string())],
                    ),
                ],
                &strings::t("sweep_core.run_sync.checkpoint_sync.33", &[]),
            ));
        }
    }
    let todo: Vec<&Step> = steps.iter().filter(|x| x.lacks || x.hand_merged).collect();
    if todo.is_empty() {
        return Ok(
            json!({"checkpoint": k, "synced": false, "nothing_to_take_in": true, "main_update": main_update,
            "message": &strings::t("sweep_core.run_sync.checkpoint_sync.35", &[])}),
        );
    }
    // The human's words first: nothing is merged for a sync that could not be recorded.
    let (turn, _) = crate::decisions::decide_turn_with(
        p,
        &st,
        0,
        events::Decide::Approve,
        crate::decisions::Kind::Merge,
        quote,
        crate::decisions::same_merge_waiting(p),
    )?;
    // Merge, one repository after another. A conflict is left in progress in the checkpoint's working
    // copy for the factory's own agents to resolve; the human's part is the sentence that asked.
    let floor = evidence::highest_receipt_number(p);
    let mut done: Vec<(String, String, String)> = Vec::new();
    let mut open_repos: Vec<Value> = Vec::new();
    let mut conflicted: Vec<String> = Vec::new();
    let several = steps.len() > 1;
    for step in steps.iter() {
        if !step.lacks {
            if step.hand_merged {
                done.push((
                    step.repo.name.clone(),
                    step.main_tip.clone(),
                    gitx::head_short(&step.wt),
                ));
            }
            continue;
        }
        let out = gitx::run(
            &step.wt,
            &[
                "merge",
                "--no-ff",
                "--no-edit",
                "-m",
                &strings::t(
                    "sweep_core.run_sync.checkpoint_sync.36",
                    &[
                        ("branch", &step.repo.branch.to_string()),
                        ("k", &k.to_string()),
                    ],
                ),
                &step.main_tip,
            ],
            &[],
        )?;
        let allowed = allowed_set(&step.wt, &step.old_tip, &step.main_tip);
        if out.ok {
            let c = gitx::head_short(&step.wt);
            done.push((step.repo.name.clone(), step.main_tip.clone(), c.clone()));
            open_repos.push(json!({"repo": step.repo.name, "main": step.main_tip, "before": step.old_tip, "files": [], "merge": c, "allowed": allowed}));
        } else {
            let files: Vec<String> =
                gitx::must(&step.wt, &["diff", "--name-only", "--diff-filter=U"])
                    .unwrap_or_default()
                    .lines()
                    .map(|l| l.to_string())
                    .collect();
            for f in &files {
                conflicted.push(if several {
                    format!("{}/{f}", step.repo.name)
                } else {
                    f.clone()
                });
            }
            open_repos.push(json!({"repo": step.repo.name, "main": step.main_tip, "before": step.old_tip, "files": files, "merge": "", "allowed": allowed}));
        }
    }
    drop(merge_locks);
    if !conflicted.is_empty() {
        events::append(
            p,
            "checkpoint.sync.open",
            json!({"checkpoint": k, "repos": open_repos, "turn": turn, "quote": quote.trim(), "receipt_floor": floor, "failed": []}),
        )?;
        p.write_guard()?;
        return Ok(
            json!({"checkpoint": k, "synced": false, "sync_open": true, "conflicted": conflicted,
            "message": &strings::t("sweep_core.run_sync.checkpoint_sync.37", &[])}),
        );
    }
    // The joined content is proven before the sync counts: the sync's checks (the command checks every
    // unit of the checkpoint is held to) run on it. The checkpoint's own checks run at verification.
    let failed = run_sync_checks(p, &pl, &st, k, floor)?;
    let skipped = skipped_k_checks(p, &pl, k)?;
    if !failed.is_empty() {
        events::append(
            p,
            "checkpoint.sync.open",
            json!({"checkpoint": k, "repos": open_repos, "turn": turn, "quote": quote.trim(), "receipt_floor": floor, "failed": failed}),
        )?;
        p.write_guard()?;
        return Ok(
            json!({"checkpoint": k, "synced": false, "sync_open": true, "conflicted": [],
            "failed_checks": failed, "skipped_checks": skipped,
            "message": &strings::t("sweep_core.run_sync.checkpoint_sync.38", &[])}),
        );
    }
    let reopen_checks = str_list(kr, "checks");
    // The commit each checkpoint branch stands at after the sync is recorded (TH-8).
    let tip_of = |name: &str| -> String {
        steps
            .iter()
            .find(|x| x.repo.name == name)
            .and_then(|x| gitx::must(&x.wt, &["rev-parse", "HEAD"]).ok())
            .unwrap_or_default()
    };
    events::append(
        p,
        "checkpoint.sync",
        json!({
            "checkpoint": k,
            "repos": done.iter().map(|(r, m, c)| json!({"repo": r, "main": m, "merge": c, "tip": tip_of(r)})).collect::<Vec<_>>(),
            "turn": turn, "quote": quote.trim(),
            "reopen_checks": reopen_checks, "receipt_floor": floor,
        }),
    )?;
    // The repository's main branch is where the engine now counts from: the stack holds it.
    let moved: Vec<(String, String)> = done
        .iter()
        .map(|(name, main, _)| (name.clone(), main.clone()))
        .collect();
    events::set_commits(p, &moved)?;
    p.write_guard()?;
    Ok(
        json!({"checkpoint": k, "synced": true, "skipped_checks": skipped, "main_update": main_update,
        "repos": done.iter().map(|(r, m, c)| json!({"repo": r, "main": m, "merge": c})).collect::<Vec<_>>()}),
    )
}

fn sync_wt(p: &Project, k: &str, repo: &str) -> R<PathBuf> {
    let pl = plan::load(p)?;
    let r = p.repo(repo)?;
    checkpoint_wt(p, &pl, k, r)
}

/// The files the resolver of a sync may change in a repository: those either side changed since the merge
/// base, and new test files beside them (a file with `test` in its name in the same folder, or any file
/// in a folder named for tests).
fn allowed_set(wt: &Path, before: &str, main: &str) -> Vec<String> {
    let base = gitx::must(wt, &["merge-base", before, main]).unwrap_or_default();
    let mut files: Vec<String> = Vec::new();
    for side in [before, main] {
        if base.is_empty() {
            break;
        }
        let d = gitx::must(wt, &["diff", "--name-only", &base, side]).unwrap_or_default();
        for f in d.lines() {
            if !files.iter().any(|x| x == f) {
                files.push(f.to_string());
            }
        }
    }
    let mut dirs: Vec<String> = Vec::new();
    for f in &files {
        let d = f
            .rsplit_once('/')
            .map(|x| x.0.to_string())
            .unwrap_or_default();
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    files.truncate(3000);
    for d in dirs {
        let last = d.rsplit('/').next().unwrap_or("").to_lowercase();
        if last.contains("test") {
            files.push(format!("{d}/"));
        } else if d.is_empty() {
            files.push("*test*".into());
        } else {
            files.push(format!("{d}/*test*"));
        }
    }
    files
}

/// A check a sync runs: the label it is shown under (the unit check's ID, or the name of a check every
/// unit must pass) and its command.
#[derive(Clone, Debug)]
pub(crate) struct SyncCheck {
    pub label: String,
    pub argv: Vec<String>,
}

/// The command checks every unit of the checkpoint is held to, each distinct command once: those of
/// its unit check records and of the list of checks every unit must pass, that all its units share.
/// `None` when the units share no command (or there is no unit): the sync then runs the checkpoint's own
/// command checks, as it always did.
pub(crate) fn sync_checks(p: &Project, pl: &Plan, st: &State, k: &str) -> Option<Vec<SyncCheck>> {
    let mut per_unit: Vec<Vec<SyncCheck>> = Vec::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let uid = s(u, "id");
        let mut list: Vec<SyncCheck> = Vec::new();
        for c in pl.unit_checks(uid) {
            if s(c, "how") != "command" || crate::enforce::is_off(st, c) {
                continue;
            }
            list.push(SyncCheck {
                label: s(c, "id").to_string(),
                argv: evidence::command_words(c),
            });
        }
        for a in crate::checks::attached_for_unit(p, pl, st, uid).0 {
            list.push(SyncCheck {
                label: a.name.clone(),
                argv: a.command.clone(),
            });
        }
        per_unit.push(list);
    }
    let first = per_unit.first()?;
    let mut shared: Vec<SyncCheck> = Vec::new();
    for c in first {
        if c.argv.is_empty()
            || shared.iter().any(|x| x.argv == c.argv)
            || !per_unit[1..]
                .iter()
                .all(|l| l.iter().any(|x| x.argv == c.argv))
        {
            continue;
        }
        shared.push(c.clone());
    }
    (!shared.is_empty()).then_some(shared)
}

/// Run the sync's checks on the content now in the checkpoint's working copy. Returns the failures:
/// check, command, exit, output tail. The runs of the units' shared checks are recorded as sync runs, which
/// settle nothing; a checkpoint whose units share no command runs its own command checks (real receipts).
pub(crate) fn run_sync_checks(
    p: &Project,
    pl: &Plan,
    st: &State,
    k: &str,
    sync: u64,
) -> R<Vec<Value>> {
    let Some(list) = sync_checks(p, pl, st, k) else {
        return run_k_checks(p, pl, k);
    };
    let top = p.work_dir().join(k);
    let mut failed = Vec::new();
    for c in list {
        match evidence::sync_run(p, k, &c.label, &c.argv, &top, sync) {
            Ok(r) if r["exit"].as_i64() == Some(0) => {}
            Ok(r) => failed.push(
                json!({"check": c.label, "command": c.argv.join(" "), "exit": r["exit"], "tail": s(&r, "output_tail")}),
            ),
            Err(e) => failed.push(
                json!({"check": c.label, "command": c.argv.join(" "), "exit": null, "tail": format!("{e:?}")}),
            ),
        }
    }
    Ok(failed)
}

/// What the resolver may change, as patterns inside the checkpoint's working copy folder (prefixed by the
/// repository name when several are touched).
pub fn sync_allowed(so: &events::SyncOpen) -> Vec<String> {
    let several = so.repos.len() > 1;
    so.repos
        .iter()
        .flat_map(|r| {
            r.allowed.iter().map(move |f| {
                if several {
                    format!("{}/{f}", r.repo)
                } else {
                    f.clone()
                }
            })
        })
        .collect()
}

/// The conflicted files of an open sync, as paths inside the checkpoint's working copy folder.
pub fn sync_files(so: &events::SyncOpen) -> Vec<String> {
    let several = so.repos.len() > 1;
    so.repos
        .iter()
        .flat_map(|r| {
            r.files.iter().map(move |f| {
                if several {
                    format!("{}/{f}", r.repo)
                } else {
                    f.clone()
                }
            })
        })
        .collect()
}

/// Finish an open sync: the checkpoint holds the main branch. Records `checkpoint.sync`.
fn finish_sync(
    p: &Project,
    pl: &Plan,
    so: &events::SyncOpen,
    human: Option<(u64, &str)>,
) -> R<Value> {
    let _locks = lock_repos(p, &p.repos, "git.lock.step.sync")?;
    let kr = pl.checkpoint(&so.checkpoint);
    let reopen_checks = kr.map(|k| str_list(k, "checks")).unwrap_or_default();
    let mut repos: Vec<Value> = Vec::new();
    for r in &so.repos {
        let wt = sync_wt(p, &so.checkpoint, &r.repo)?;
        let tip = gitx::must(&wt, &["rev-parse", "HEAD"]).unwrap_or_default();
        repos.push(
            json!({"repo": r.repo, "main": r.main, "merge": gitx::head_short(&wt), "tip": tip}),
        );
    }
    let mut ev = json!({
        "checkpoint": so.checkpoint, "repos": repos,
        "reopen_checks": reopen_checks, "receipt_floor": so.floor,
    });
    let extra = sync_extra_files(p, so);
    if !extra.is_empty() {
        ev["extra_files"] = json!(extra);
    }
    match human {
        Some((turn, quote)) => {
            ev["turn"] = json!(turn);
            ev["quote"] = json!(quote.trim());
        }
        None => ev["via_open"] = json!(true),
    }
    events::append(p, "checkpoint.sync", ev)?;
    let moved: Vec<(String, String)> = so
        .repos
        .iter()
        .map(|r| (r.repo.clone(), r.main.clone()))
        .collect();
    events::set_commits(p, &moved)?;
    p.write_guard()?;
    let skipped = skipped_k_checks(p, pl, &so.checkpoint)?;
    Ok(
        json!({"checkpoint": so.checkpoint, "synced": true, "skipped_checks": skipped, "repos": repos}),
    )
}

/// What is still wrong with a resolution: unmerged paths, conflict markers, a merge not concluded or
/// not holding the main branch, or files changed beyond the conflicted ones (compared with git's own
/// automatic merge).
fn sync_problems(p: &Project, so: &events::SyncOpen) -> R<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for r in &so.repos {
        let wt = sync_wt(p, &so.checkpoint, &r.repo)?;
        let unmerged =
            gitx::must(&wt, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
        for f in unmerged.lines() {
            out.push(strings::t(
                "sweep_core.run_sync.sync_problems.1",
                &[("repo", &r.repo.to_string()), ("f", &f.to_string())],
            ));
        }
        for f in &r.files {
            let text = fs::read_to_string(wt.join(f)).unwrap_or_default();
            if text
                .lines()
                .any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ") || l == "=======")
            {
                out.push(strings::t(
                    "sweep_core.run_sync.sync_problems.2",
                    &[("repo", &r.repo.to_string()), ("f", &f.to_string())],
                ));
            }
        }
        let merging = gitx::run(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], &[])
            .map(|o| o.ok)
            .unwrap_or(false);
        if merging {
            out.push(strings::t(
                "sweep_core.run_sync.sync_problems.3",
                &[
                    ("repo", &r.repo.to_string()),
                    ("display", &wt.display().to_string()),
                ],
            ));
        } else if gitx::has_uncommitted(&wt) {
            out.push(strings::t(
                "sweep_core.run_sync.sync_problems.4",
                &[("repo", &r.repo.to_string())],
            ));
        }
        if !merging && !gitx::is_ancestor(&wt, &r.main, "HEAD") {
            out.push(strings::t(
                "sweep_core.run_sync.sync_problems.5",
                &[
                    ("repo", &r.repo.to_string()),
                    ("v2", &&r.main[..r.main.len().min(10)].to_string()),
                ],
            ));
        }
    }
    Ok(out)
}

/// The files the resolution changed that neither side changed (nor a new test file beside one), compared
/// with git's own automatic merge. The list of files is a recommendation (D-115, F-382): they are not
/// refused, and the sync's event names them (U-103).
fn sync_extra_files(p: &Project, so: &events::SyncOpen) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in &so.repos {
        let Ok(wt) = sync_wt(p, &so.checkpoint, &r.repo) else {
            continue;
        };
        let merging = gitx::run(&wt, &["rev-parse", "-q", "--verify", "MERGE_HEAD"], &[])
            .map(|o| o.ok)
            .unwrap_or(false);
        if merging || r.before.is_empty() {
            continue;
        }
        let Ok(o) = gitx::run(
            &wt,
            &["merge-tree", "--write-tree", &r.before, &r.main],
            &[],
        ) else {
            continue;
        };
        let Some(tree) = o
            .stdout
            .lines()
            .next()
            .filter(|t| t.len() >= 40 && t.chars().all(|c| c.is_ascii_hexdigit()))
        else {
            continue;
        };
        let diff = gitx::must(&wt, &["diff", "--name-only", tree, "HEAD"]).unwrap_or_default();
        for f in diff.lines() {
            if !r.allowed.iter().any(|g| util::path_matches(g, f)) {
                out.push(format!("{}: {f}", r.repo));
            }
        }
    }
    out
}

fn sync_abort(p: &Project, st: &State, k: &str) -> R<Value> {
    let Some(so) = st.sync_open.clone().filter(|o| o.checkpoint == k) else {
        return Err(refuse(
            strings::t("sweep_core.run_sync.sync_abort.1", &[("k", &k.to_string())]),
            &strings::t("sweep_core.run_sync.sync_abort.2", &[]),
            &[&strings::t("sweep_core.run_sync.sync_abort.3", &[])],
            &strings::t("sweep_core.run_sync.sync_abort.4", &[]),
        ));
    };
    let _locks = lock_repos(p, &p.repos, "git.lock.step.sync")?;
    for r in &so.repos {
        let wt = sync_wt(p, k, &r.repo)?;
        let _ = gitx::run(&wt, &["merge", "--abort"], &[]);
        if !r.before.is_empty() {
            gitx::must(&wt, &["reset", "--hard", "-q", &r.before])?;
        }
    }
    events::append(p, "checkpoint.sync.abort", json!({"checkpoint": k}))?;
    p.write_guard()?;
    Ok(
        json!({"checkpoint": k, "aborted": true, "message": &strings::t("sweep_core.run_sync.sync_abort.5", &[])}),
    )
}

fn sync_release(p: &Project, st: &State, k: &str, quote: &str) -> R<Value> {
    let Some(so) = st.sync_open.clone().filter(|o| o.checkpoint == k) else {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_release.1",
                &[("k", &k.to_string())],
            ),
            &strings::t("sweep_core.run_sync.sync_release.2", &[]),
            &[&strings::t("sweep_core.run_sync.sync_release.3", &[])],
            &strings::t("sweep_core.run_sync.sync_release.4", &[]),
        ));
    };
    if so.phase != "parked" && !sync_release::wait_stalled(p, st, &so) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_release.1",
                &[("k", &k.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_release.5",
                &[("phase", &so.phase.to_string())],
            ),
            &[&strings::t("sweep_core.run_sync.sync_release.6", &[])],
            &strings::t("sweep_core.run_sync.sync_release.7", &[]),
        ));
    }
    let (turn, _) = sync_turn(p, st, events::sync_bound(st, &so, true), "release", quote)?;
    events::append(
        p,
        "checkpoint.sync.release",
        json!({"checkpoint": k, "turn": turn, "quote": quote.trim()}),
    )?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "released": true}))
}

/// The human resolved the merge by hand in the checkpoint's working copy while a sync was open.
fn sync_hand_resolved(
    p: &Project,
    st: &State,
    pl: &Plan,
    so: &events::SyncOpen,
    quote: &str,
) -> R<Value> {
    let problems = sync_problems(p, so)?;
    if !problems.is_empty() {
        let mut steps = problems.clone();
        steps.push(strings::t(
            "sweep_core.run_sync.sync_hand_resolved.5",
            &[("checkpoint", &so.checkpoint.to_string())],
        ));
        return Err(refuse_owned(
            strings::t(
                "sweep_core.run_sync.sync_hand_resolved.1",
                &[("checkpoint", &so.checkpoint.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_hand_resolved.2",
                &[("len", &problems.len().to_string())],
            ),
            steps,
            &strings::t("sweep_core.run_sync.sync_hand_resolved.3", &[]),
        ));
    }
    // The joined content must be proven too.
    let failed = run_sync_checks(p, pl, st, &so.checkpoint, so.floor)?;
    if !failed.is_empty() {
        let mut steps: Vec<String> = failed
            .iter()
            .map(|f| {
                strings::t(
                    "sweep_core.run_sync.sync_hand_resolved.7",
                    &[
                        ("v1", &f["check"].as_str().unwrap_or("").to_string()),
                        ("v2", &f["command"].as_str().unwrap_or("").to_string()),
                    ],
                )
            })
            .collect();
        steps.push(strings::t("sweep_core.run_sync.sync_hand_resolved.6", &[]).into());
        return Err(refuse_owned(
            strings::t(
                "sweep_core.run_sync.sync_hand_resolved.1",
                &[("checkpoint", &so.checkpoint.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_hand_resolved.4",
                &[("len", &failed.len().to_string())],
            ),
            steps,
            &strings::t("sweep_core.run_sync.sync_hand_resolved.3", &[]),
        ));
    }
    let (turn, _) = sync_turn(p, st, events::sync_bound(st, so, false), "record", quote)?;
    finish_sync(p, pl, so, Some((turn, quote)))
}

/// The human's words for a sync that is open: only words written after `bound` (the park of a sync to
/// release, the opening of a sync resolved by hand, and the latest end of a hold) can decide.
fn sync_turn(p: &Project, st: &State, bound: u64, what: &str, quote: &str) -> R<(u64, String)> {
    let q = quote.trim();
    let candidates = |after: u64| {
        st.turns
            .iter()
            .any(|t| t.seq > after && !t.used && !q.is_empty() && t.text.contains(q))
    };
    if bound > 0 && !candidates(bound) && candidates(0) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_turn.1",
                &[("what", &what.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_turn.2",
                &[("bound", &bound.to_string())],
            ),
            &[
                &strings::t("sweep_core.run_sync.sync_turn.3", &[]),
                &strings::t("sweep_core.run_sync.sync_turn.4", &[]),
            ],
            &strings::t("sweep_core.run_sync.sync_turn.5", &[]),
        ));
    }
    crate::decisions::decide_turn_with(
        p,
        st,
        bound,
        events::Decide::Approve,
        crate::decisions::Kind::Merge,
        quote,
        crate::decisions::same_merge_waiting(p),
    )
}

/// `bf checkpoint sync <K> --unblock --judgment fixed|wait --reason "<why>"` (U-103).
pub fn sync_unblock(p: &Project, k: &str, judgment: &str, reason: &str) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t(
            "sweep_core.run_sync.sync_unblock.1",
            &[("k", &k.to_string())],
        ),
    )?;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    sync_release::unblock(p, &st, k, judgment, reason)
}

/// `bf report <K>` while a sync is open: the resolver says built or blocked; the reviewer says findings
/// or clean.
pub fn sync_report(
    p: &Project,
    k: &str,
    result: &str,
    role: Option<&str>,
    note: &str,
    findings: Option<&Value>,
    token: Option<&str>,
) -> R<Value> {
    let _lock = crate::lock::engine(
        p,
        &strings::t(
            "sweep_core.run_sync.sync_report.26",
            &[("k", &k.to_string())],
        ),
    )?;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    let Some(so) = st.sync_open.clone().filter(|o| o.checkpoint == k) else {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_report.1",
                &[("k", &k.to_string())],
            ),
            &strings::t("sweep_core.run_sync.sync_report.2", &[]),
            &[&strings::t("sweep_core.run_sync.sync_report.3", &[])],
            &strings::t("sweep_core.run_sync.sync_report.4", &[]),
        ));
    };
    let expected = match so.phase.as_str() {
        "resolve" => "builder",
        "review" => "reviewer",
        "blocked" => {
            return Err(crate::refusal::from_key(
                "sync_release.report.blocked",
                &[("k", k)],
            ))
        }
        _ => {
            return Err(refuse(
                strings::t(
                    "sweep_core.run_sync.sync_report.5",
                    &[("k", &k.to_string())],
                ),
                &strings::t("sweep_core.run_sync.sync_report.6", &[]),
                &[&strings::t("sweep_core.run_sync.sync_report.7", &[])],
                &strings::t("sweep_core.run_sync.sync_report.8", &[]),
            ))
        }
    };
    if role.map(|r| r != expected).unwrap_or(false) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_report.9",
                &[("v1", &role.unwrap_or("").to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_report.10",
                &[("k", &k.to_string()), ("expected", &expected.to_string())],
            ),
            &[&strings::t("sweep_core.run_sync.sync_report.11", &[])],
            &strings::t("sweep_core.run_sync.sync_report.12", &[]),
        ));
    }
    if p.policy.roles.tokens && !holds_token(p, &format!("{k}:{expected}"), token) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_report.13",
                &[("k", &k.to_string()), ("expected", &expected.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_report.14",
                &[("expected", &expected.to_string())],
            ),
            &[&strings::t("sweep_core.run_sync.sync_report.15", &[])],
            &strings::t("sweep_core.run_sync.sync_report.12", &[]),
        ));
    }
    if expected == "reviewer" && !written(p, &st, k, "reviewer") {
        return Err(brief_missing(k, result));
    }
    let pl = plan::load(p)?;
    match (so.phase.as_str(), result) {
        ("resolve", "blocked") => sync_release::resolver_blocked(p, &so, note),
        ("review", "blocked") => sync_release::park(p, k, note),
        ("resolve", "built" | "fixed") => {
            let problems = sync_problems(p, &so)?;
            if !problems.is_empty() {
                let mut steps = problems.clone();
                steps.push(strings::t("sweep_core.run_sync.sync_report.27", &[]).into());
                return Err(refuse_owned(
                    strings::t(
                        "sweep_core.run_sync.sync_report.16",
                        &[("k", &k.to_string())],
                    ),
                    strings::t(
                        "sweep_core.run_sync.sync_report.17",
                        &[("len", &problems.len().to_string())],
                    ),
                    steps,
                    &strings::t("sweep_core.run_sync.sync_report.18", &[]),
                ));
            }
            // The joined content must be proven: the sync's checks run on it, through the engine, and
            // the runs are recorded as sync runs.
            let failed = run_sync_checks(p, &pl, &st, k, so.floor)?;
            if !failed.is_empty() {
                let mut steps: Vec<String> = failed
                    .iter()
                    .map(|f| {
                        strings::t(
                            "sweep_core.run_sync.sync_report.30",
                            &[
                                ("v1", &f["check"].as_str().unwrap_or("").to_string()),
                                ("v2", &f["command"].as_str().unwrap_or("").to_string()),
                                (
                                    "v3",
                                    &f["tail"]
                                        .as_str()
                                        .unwrap_or("")
                                        .lines()
                                        .last()
                                        .unwrap_or("")
                                        .to_string(),
                                ),
                            ],
                        )
                    })
                    .collect();
                steps.push(strings::t("sweep_core.run_sync.sync_report.28", &[]).into());
                return Err(refuse_owned(
                    strings::t(
                        "sweep_core.run_sync.sync_report.16",
                        &[("k", &k.to_string())],
                    ),
                    strings::t(
                        "sweep_core.run_sync.sync_report.19",
                        &[("len", &failed.len().to_string())],
                    ),
                    steps,
                    &strings::t("sweep_core.run_sync.sync_report.18", &[]),
                ));
            }
            // Untouched since a clean merge: nothing was resolved, so there is nothing to review.
            let untouched = so.repos.iter().all(|r| {
                r.files.is_empty()
                    && sync_wt(p, k, &r.repo)
                        .map(|wt| gitx::head_short(&wt) == r.merge)
                        .unwrap_or(false)
            });
            if untouched {
                return finish_sync(p, &pl, &so, None);
            }
            let mut ev = json!({"checkpoint": k});
            let extra = sync_extra_files(p, &so);
            if !extra.is_empty() {
                ev["extra_files"] = json!(extra);
            }
            events::append(p, "checkpoint.sync.built", ev)?;
            crash_point("sync-report-after-event");
            p.write_guard()?;
            let note = write_brief(p, k, "reviewer");
            let skipped = skipped_k_checks(p, &pl, k)?;
            let mut out = json!({"checkpoint": k, "phase": "review", "skipped_checks": skipped, "extra_files": extra});
            if let Some(n) = note {
                out["brief_note"] = json!(n);
            }
            Ok(out)
        }
        ("review", "findings") => {
            let listed: Vec<Value> = findings
                .and_then(|f| {
                    f.as_array()
                        .cloned()
                        .or_else(|| f.get("findings").and_then(|x| x.as_array().cloned()))
                })
                .unwrap_or_default();
            if listed.is_empty() {
                return Err(refuse(
                    strings::t(
                        "sweep_core.run_sync.sync_report.20",
                        &[("k", &k.to_string())],
                    ),
                    &strings::t("sweep_core.run_sync.sync_report.21", &[]),
                    &[&strings::t("sweep_core.run_sync.sync_report.22", &[])],
                    &strings::t("sweep_core.run_sync.sync_report.12", &[]),
                ));
            }
            let rounds = so.rounds + 1;
            let over = rounds > p.policy.limits.max_rounds;
            events::append(
                p,
                "checkpoint.sync.reviewed",
                json!({"checkpoint": k, "to": if over { "parked" } else { "resolve" }, "findings": listed,
                       "reason": if over { strings::t("sweep_core.run_sync.sync_report.29", &[("max_rounds", &p.policy.limits.max_rounds.to_string())]) } else { String::new() }}),
            )?;
            p.write_guard()?;
            Ok(json!({"checkpoint": k, "phase": if over { "parked" } else { "resolve" }}))
        }
        ("review", "built") => {
            // The sync was asked for in the human's words when it opened.
            let v = finish_sync(p, &pl, &so, None)?;
            Ok(v)
        }
        (ph, r) => Err(refuse(
            strings::t(
                "sweep_core.run_sync.sync_report.23",
                &[("r", &r.to_string()), ("k", &k.to_string())],
            ),
            strings::t(
                "sweep_core.run_sync.sync_report.24",
                &[("r", &r.to_string()), ("ph", &ph.to_string())],
            ),
            &[&strings::t("sweep_core.run_sync.sync_report.25", &[])],
            &strings::t("sweep_core.run_sync.sync_report.12", &[]),
        )),
    }
}

/// The brief for the resolver or the reviewer of an open sync.
pub(crate) fn brief_sync(p: &Project, so: &events::SyncOpen, role: &str) -> R<PathBuf> {
    let k = &so.checkpoint;
    let mut md = strings::t(
        "sweep_core.run_sync.brief_sync.1",
        &[("k", &k.to_string()), ("role", &role.to_string())],
    );
    md.push_str(&strings::t(
        "sweep_core.run_sync.brief_sync.2",
        &[
            ("k", &k.to_string()),
            ("v2", &p.work_dir().join(k).display().to_string()),
        ],
    ));
    let limited = |t: String| -> String {
        let lines: Vec<&str> = t.lines().collect();
        if lines.len() > 200 {
            strings::t_raw(
                "sweep_core.run_sync.brief_sync.3",
                &[
                    ("v1", &lines[..200].join("\n").to_string()),
                    ("v2", &(lines.len() - 200).to_string()),
                ],
            )
        } else {
            t
        }
    };
    for r in &so.repos {
        if r.files.is_empty() {
            continue;
        }
        let wt = sync_wt(p, k, &r.repo)?;
        let base = gitx::must(&wt, &["merge-base", &r.before, &r.main]).unwrap_or_default();
        md.push_str(&strings::t(
            "sweep_core.run_sync.brief_sync.4",
            &[("repo", &r.repo.to_string())],
        ));
        for f in &r.files {
            md.push_str(&format!("### `{f}`\n\n"));
            if role == "reviewer" {
                md.push_str(&strings::t("sweep_core.run_sync.brief_sync.5", &[]));
                md.push_str(&limited(
                    gitx::must(&wt, &["diff", &r.before, "HEAD", "--", f]).unwrap_or_default(),
                ));
                md.push_str(&strings::t("sweep_core.run_sync.brief_sync.6", &[]));
                md.push_str(&limited(
                    gitx::must(&wt, &["diff", &r.main, "HEAD", "--", f]).unwrap_or_default(),
                ));
                md.push_str("\n```\n\n");
            } else {
                md.push_str(&strings::t("sweep_core.run_sync.brief_sync.7", &[]));
                md.push_str(&limited(
                    gitx::must(&wt, &["diff", &base, &r.before, "--", f]).unwrap_or_default(),
                ));
                md.push_str(&strings::t("sweep_core.run_sync.brief_sync.8", &[]));
                md.push_str(&limited(
                    gitx::must(&wt, &["diff", &base, &r.main, "--", f]).unwrap_or_default(),
                ));
                md.push_str("\n```\n\n");
            }
        }
    }
    // The sync's checks on the joined content: the command checks every unit of the checkpoint is held
    // to; a checkpoint whose units share no command is checked by its own command checks.
    let pl = plan::load(p)?;
    if let Some(kr) = pl.checkpoint(k) {
        let content = p.content_hash(&p.work_dir().join(k)).unwrap_or_default();
        let receipts = evidence::load_receipts(p)?;
        let st = events::require_chain(p)?;
        let shared = sync_checks(p, &pl, &st, k);
        let mut entries: Vec<(String, String)> = Vec::new();
        match &shared {
            Some(list) => {
                for c in list {
                    entries.push((c.label.clone(), c.argv.join(" ")));
                }
            }
            None => {
                for cid in str_list(kr, "checks") {
                    let Some(c) = pl
                        .checks
                        .iter()
                        .find(|c| s(c, "id") == cid && s(c, "how") == "command")
                    else {
                        continue;
                    };
                    // A check the human switched off is not run by the sync, so the brief does not ask for it.
                    if crate::enforce::is_off(&st, c) {
                        continue;
                    }
                    entries.push((cid, evidence::command_words(c).join(" ")));
                }
            }
        }
        let shown = !entries.is_empty();
        if shown {
            md.push_str(&strings::t("sweep_core.run_sync.brief_sync.9", &[]));
        }
        for (cid, argv) in &entries {
            let last = receipts.iter().rev().find(|r| {
                r.content() == content
                    && if shared.is_some() {
                        s(&r.v, "type") == "sync"
                            && r.check() == k
                            && s(&r.v, "reason") == cid
                            && s(&r.v, "command") == argv
                    } else {
                        r.check() == cid && r.is_run()
                    }
            });
            let passes = |r: &Receipt| {
                if shared.is_some() {
                    r.seal_ok && r.v["exit"].as_i64() == Some(0)
                } else {
                    r.passes()
                }
            };
            match last {
                Some(r) if passes(r) => md.push_str(&strings::t(
                    "sweep_core.run_sync.brief_sync.10",
                    &[("cid", &cid.to_string()), ("argv", &argv.to_string())],
                )),
                Some(r) => {
                    let tail = s(&r.v, "output_tail");
                    let lines: Vec<&str> = tail.lines().collect();
                    let from = lines.len().saturating_sub(40);
                    md.push_str(&strings::t_raw(
                        "sweep_core.run_sync.brief_sync.11",
                        &[
                            ("cid", &cid.to_string()),
                            ("argv", &argv.to_string()),
                            ("v3", &r.v["exit"].to_string()),
                            ("v4", &lines[from..].join("\n").to_string()),
                        ],
                    ));
                }
                None => md.push_str(&strings::t(
                    "sweep_core.run_sync.brief_sync.12",
                    &[("cid", &cid.to_string()), ("argv", &argv.to_string())],
                )),
            }
        }
        if shown {
            md.push_str(&strings::t(
                "sweep_core.run_sync.brief_sync.13",
                &[("v1", &p.work_dir().join(k).display().to_string())],
            ));
        }
    }
    if role == "builder" {
        md.push_str(&strings::t("sweep_core.run_sync.brief_sync.14", &[]));
        for g in sync_allowed(so).iter().take(60) {
            md.push_str(&format!("- `{g}`\n"));
        }
        md.push('\n');
    }
    if role == "reviewer" {
        // The whole fix (resolution and repairs) against git's own automatic merge.
        for r in &so.repos {
            let wt = sync_wt(p, k, &r.repo)?;
            if let Ok(o) = gitx::run(
                &wt,
                &["merge-tree", "--write-tree", &r.before, &r.main],
                &[],
            ) {
                if let Some(tree) = o
                    .stdout
                    .lines()
                    .next()
                    .filter(|t| t.len() >= 40 && t.chars().all(|c| c.is_ascii_hexdigit()))
                {
                    md.push_str(&strings::t(
                        "sweep_core.run_sync.brief_sync.15",
                        &[("repo", &r.repo.to_string())],
                    ));
                    md.push_str(&limited(
                        gitx::must(&wt, &["diff", tree, "HEAD"]).unwrap_or_default(),
                    ));
                    md.push_str("\n```\n\n");
                    let items = crate::outside::changed(&wt, tree, "HEAD", &r.allowed);
                    md.push_str(&crate::outside::section(&items, "sync"));
                }
            }
        }
    }
    if role == "reviewer" {
        md.push_str(&strings::t("sweep_core.run_sync.brief_sync.16", &[]));
    } else {
        md.push_str(&strings::t(
            "sweep_core.run_sync.brief_sync.17",
            &[("k", &k.to_string())],
        ));
        if !so.findings.is_empty() {
            md.push_str(&strings::t("sweep_core.run_sync.brief_sync.18", &[]));
            for f in &so.findings {
                md.push_str(&strings::t_raw(
                    "sweep_core.run_sync.brief_sync.19",
                    &[
                        ("v1", &f["title"].as_str().unwrap_or("").to_string()),
                        ("v2", &f["where"].as_str().unwrap_or("").to_string()),
                        ("v3", &f["action"].as_str().unwrap_or("").to_string()),
                    ],
                ));
            }
        }
    }
    md.push_str(&crate::spacefiles::brief_sections(p, role));
    let path = p.briefs_dir().join(format!("{k}-{role}.md"));
    util::atomic_write(&path, md.as_bytes())?;
    Ok(path)
}
