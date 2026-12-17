//! Checkpoints: their working copies, where the main branch stands, closing and the checks the engine runs.

use super::*;
use crate::strings;

/// The checkpoint that comes just before `k` in plan order, if any.
pub fn previous_checkpoint(pl: &Plan, k: &str) -> Option<String> {
    let i = pl.checkpoints.iter().position(|c| s(c, "id") == k)?;
    if i == 0 {
        None
    } else {
        Some(s(&pl.checkpoints[i - 1], "id").to_string())
    }
}

/// The repositories a checkpoint's units change, in the workspace's order.
pub fn checkpoint_repos<'a>(p: &'a Project, pl: &Plan, k: &str) -> R<Vec<&'a Repo>> {
    let mut out: Vec<&Repo> = Vec::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        let r = p.repo_of_unit(u)?;
        if !out.iter().any(|x| x.name == r.name) {
            out.push(r);
        }
    }
    if out.is_empty() {
        if let Some(r) = p.repos.first() {
            out.push(r);
        }
    }
    out.sort_by_key(|r| p.repos.iter().position(|x| x.name == r.name));
    Ok(out)
}

/// Where a checkpoint's working copy of a repository lives: the checkpoint's folder itself when its
/// units change one repository, otherwise a subfolder named for each repository.
pub fn checkpoint_wt(p: &Project, pl: &Plan, k: &str, repo: &Repo) -> R<PathBuf> {
    let root = p.copy_dir(k);
    Ok(if checkpoint_repos(p, pl, k)?.len() <= 1 {
        root
    } else {
        root.join(&repo.name)
    })
}

pub(crate) fn ensure_checkpoint_worktree(p: &Project, k: &str, repo: &Repo) -> R<PathBuf> {
    let main = &repo.branch;
    // Each checkpoint builds on the one before it in plan order (the first on the main branch), so the
    // last checkpoint's content holds everything and the final verification runs over the whole result.
    let pl = plan::load(p)?;
    let st = events::replay(p)?;
    let prev = previous_checkpoint(&pl, k).filter(|c| st.closed.contains_key(c));
    let base = match &prev {
        Some(c) if gitx::branch_exists(&repo.path, &p.checkpoint_branch(c)) => {
            p.checkpoint_branch(c)
        }
        _ => main.clone(),
    };
    if !gitx::branch_exists(&repo.path, main) {
        return Err(refuse(
            strings::t(
                "sweep_core.run_checkpoint.ensure_checkpoint_worktree.1",
                &[],
            ),
            strings::t(
                "sweep_core.run_checkpoint.ensure_checkpoint_worktree.2",
                &[
                    ("main", &main.to_string()),
                    ("name", &repo.name.to_string()),
                ],
            ),
            &[
                &strings::t(
                    "sweep_core.run_checkpoint.ensure_checkpoint_worktree.3",
                    &[],
                ),
                &strings::t(
                    "sweep_core.run_checkpoint.ensure_checkpoint_worktree.4",
                    &[],
                ),
            ],
            strings::t(
                "sweep_core.run_checkpoint.ensure_checkpoint_worktree.5",
                &[],
            ),
        ));
    }
    let cpb = p.checkpoint_branch(k);
    // A missing copy is made where this session writes (`Project::place_copy`).
    p.place_copy(k)?;
    let wt = checkpoint_wt(p, &pl, k, repo)?;
    // A branch of this name that the intent's own log does not show is foreign, whether it stands as a
    // local branch or on a remote, and nothing is built on it (R-11). The flat intent keeps its old way.
    if !p.layout.is_flat() {
        let ours = wt.join(".git").exists()
            || crate::lock::branch_is_made(p, &cpb)
            || crate::events::load_log(p)?.events.iter().any(|e| {
                let kind = e["kind"].as_str().unwrap_or("");
                kind == "unit.start" && e["base"].as_str() == Some(cpb.as_str())
            });
        crate::store::layout::refuse_foreign_branch(&repo.path, &cpb, ours)?;
    }
    // The branch and the working copy are made under the repository's lock (D-50).
    if !gitx::branch_exists(&repo.path, &cpb) {
        // The mark is for the foreign-branch rule, which a flat intent does not have.
        if !p.layout.is_flat() {
            crate::lock::branch_made(p, &cpb)?;
        }
        under_repo(p, &repo.name, || {
            gitx::must(&repo.path, &["branch", &cpb, &base])
        })?;
        record_remade(p, repo, k, &cpb)?;
    }
    crate::run::crash_point("checkpoint-branch-before-worktree");
    if !wt.join(".git").exists() {
        if let Some(parent) = wt.parent() {
            fs::create_dir_all(parent)?;
        }
        under_repo(p, &repo.name, || {
            let _ = gitx::run(&repo.path, &["worktree", "prune"], &[]);
            gitx::must(
                &repo.path,
                &["worktree", "add", &wt.to_string_lossy(), &cpb],
            )
        })?;
    }
    // From here the working copy proves the branch is the engine's own, so the mark has done its work: left
    // in place it would keep counting a branch as ours after the branch was deleted by hand.
    if wt.join(".git").exists() {
        crate::lock::branch_mark_clear(p, &cpb);
    }
    // Work that landed in the earlier checkpoint after this one was cut (an amendment re-opened it) is
    // brought in before more lands here.
    if let Some(c) = &prev {
        let pb = p.checkpoint_branch(c);
        if gitx::branch_exists(&repo.path, &pb) && !gitx::is_ancestor(&repo.path, &pb, &cpb) {
            let (out, _) = under_repo(p, &repo.name, || {
                let out = gitx::run(
                    &wt,
                    &[
                        "merge",
                        "--no-ff",
                        "--no-edit",
                        "-m",
                        &strings::t(
                            "sweep_core.run_checkpoint.ensure_checkpoint_worktree.10",
                            &[("c", &c.to_string())],
                        ),
                        &pb,
                    ],
                    &[],
                )?;
                if !out.ok {
                    let _ = gitx::run(&wt, &["merge", "--abort"], &[]);
                }
                Ok((out, ()))
            })?;
            if !out.ok {
                return Err(refuse(
                    strings::t(
                        "sweep_core.run_checkpoint.ensure_checkpoint_worktree.6",
                        &[("c", &c.to_string()), ("k", k)],
                    ),
                    strings::t(
                        "sweep_core.run_checkpoint.ensure_checkpoint_worktree.7",
                        &[("v1", out.stderr.lines().next().unwrap_or(""))],
                    ),
                    &[&strings::t(
                        "sweep_core.run_checkpoint.ensure_checkpoint_worktree.8",
                        &[],
                    )],
                    strings::t(
                        "sweep_core.run_checkpoint.ensure_checkpoint_worktree.9",
                        &[],
                    ),
                ));
            }
        }
    }
    Ok(wt)
}

/// Where the main branch stands against what the engine recorded in the log head.
pub struct MainPos {
    /// The repository this is about.
    pub repo: String,
    /// The branch is at a commit the engine did not put there and the human has not accepted.
    pub moved: bool,
    /// Why, in words: the work it holds that should not be there.
    pub detail: String,
    pub tip: String,
    /// A quiet line when the human's own commits moved the branch; it blocks nothing.
    pub note: String,
}

/// Compare the main branch with the commit the engine last put there (or the baseline set at `bf init`
/// or accepted by the human). A move by the human that only touches `factory/` and `.gitignore` is
/// taken as theirs (they commit their records). Anything else is a move to account for. Independently,
/// work of a unit that never landed, or landed in a test run, on the main branch is always one.
pub fn repo_main_position(p: &Project, st: &State, repo: &Repo) -> R<MainPos> {
    repo_main_position_in(p, st, repo, &gitx::heads(&repo.path))
}

/// The same, with the repository's branches already read (`gitx::heads`).
pub fn repo_main_position_in(
    p: &Project,
    st: &State,
    repo: &Repo,
    heads: &gitx::Heads,
) -> R<MainPos> {
    let main = &repo.branch;
    let rname = repo.name.clone();
    let ok = |tip: &str| MainPos {
        repo: rname.clone(),
        moved: false,
        detail: String::new(),
        tip: tip.to_string(),
        note: String::new(),
    };
    if !heads.has(main) {
        // A branch that was there and is gone is a change to account for.
        if events::read_head(p)
            .and_then(|h| h.commit_of(&repo.name))
            .is_some()
        {
            return Ok(MainPos {
                repo: repo.name.clone(),
                moved: true,
                detail: strings::t(
                    "sweep_core.run_checkpoint.repo_main_position_in.1",
                    &[("main", &main.to_string())],
                ),
                tip: String::new(),
                note: String::new(),
            });
        }
        return Ok(ok(""));
    }
    let tip = match heads.tip(main) {
        Some(t) => t,
        None => gitx::must(&repo.path, &["rev-parse", main])?,
    };
    let recorded = events::read_head(p).and_then(|h| h.commit_of(&repo.name));
    if recorded.as_deref() == Some(tip.as_str()) {
        return Ok(ok(&tip));
    }
    // Work that should never be on main, by whatever way it got there.
    for (id, u) in &st.units {
        let test_landed =
            u.state == "landed" && st.runs.iter().any(|r| r.id == u.landed_run && r.test_mode);
        let unlanded = u.state != "landed";
        if !(test_landed || unlanded) || u.base_commit.is_empty() {
            continue;
        }
        let ub = p.unit_branch(id);
        if !heads.has(&ub) {
            continue;
        }
        let work = gitx::must(
            &repo.path,
            &["rev-list", "--count", &format!("{}..{}", u.base_commit, ub)],
        )
        .unwrap_or_default();
        if work.trim() == "0" || work.is_empty() {
            continue;
        }
        if gitx::is_ancestor(&repo.path, &ub, main) {
            let why = if test_landed {
                strings::t("sweep_core.run_checkpoint.repo_main_position_in.2", &[])
            } else {
                strings::t("sweep_core.run_checkpoint.repo_main_position_in.3", &[])
            };
            return Ok(MainPos {
                repo: repo.name.clone(),
                moved: true,
                detail: strings::t(
                    "sweep_core.run_checkpoint.repo_main_position_in.4",
                    &[
                        ("v1", short(&tip)),
                        ("id", &id.to_string()),
                        ("why", &why.to_string()),
                    ],
                ),
                tip,
                note: String::new(),
            });
        }
    }
    // Anything else is the human's own commits (the project's scaffolding, their records, their code):
    // noted in one quiet line, never a reason to stop.
    let Some(rec) = recorded else {
        return Ok(ok(&tip));
    };
    let count = gitx::must(
        &repo.path,
        &["rev-list", "--count", &format!("{rec}..{tip}")],
    )
    .unwrap_or_default();
    let mut m = ok(&tip);
    m.note = strings::t(
        "sweep_core.run_checkpoint.repo_main_position_in.5",
        &[
            ("v1", short(&rec)),
            ("v2", short(&tip)),
            (
                "v3",
                &(if count.trim().is_empty() {
                    "some".to_string()
                } else {
                    count.trim().to_string()
                })
                .to_string(),
            ),
        ],
    );
    Ok(m)
}

/// Every repository's main branch against what the engine recorded.
pub fn main_positions(p: &Project, st: &State) -> R<Vec<MainPos>> {
    let heads: Vec<gitx::Heads> = p.repos.iter().map(|r| gitx::heads(&r.path)).collect();
    main_positions_in(p, st, &heads)
}

/// The same, with each repository's branches already read, in the order of `p.repos`.
pub fn main_positions_in(p: &Project, st: &State, heads: &[gitx::Heads]) -> R<Vec<MainPos>> {
    p.repos
        .iter()
        .zip(heads)
        .map(|(r, h)| repo_main_position_in(p, st, r, h))
        .collect()
}

/// All repositories together: moved if any is; the details and notes of each, named by repository when
/// there are several.
pub fn main_position(p: &Project, st: &State) -> R<MainPos> {
    Ok(combine_positions(&main_positions(p, st)?))
}

pub(crate) fn combine_positions(all: &[MainPos]) -> MainPos {
    let several = all.len() > 1;
    let label = |m: &MainPos, t: &str| {
        if t.is_empty() {
            String::new()
        } else if several {
            format!("[{}] {t}", m.repo)
        } else {
            t.to_string()
        }
    };
    MainPos {
        repo: all.first().map(|m| m.repo.clone()).unwrap_or_default(),
        moved: all.iter().any(|m| m.moved),
        detail: all
            .iter()
            .map(|m| label(m, &m.detail))
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
        tip: all.first().map(|m| m.tip.clone()).unwrap_or_default(),
        note: all
            .iter()
            .map(|m| label(m, &m.note))
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn short(c: &str) -> &str {
    &c[..c.len().min(10)]
}

/// Refuse while the main branch is somewhere the engine does not account for.
pub fn refuse_if_main_moved(p: &Project, st: &State) -> R<()> {
    let m = main_position(p, st)?;
    if !m.moved {
        return Ok(());
    }
    Err(refuse(
        strings::t("sweep_core.run_checkpoint.refuse_if_main_moved.1", &[]),
        m.detail,
        &[
            &strings::t("sweep_core.run_checkpoint.refuse_if_main_moved.2", &[]),
            &strings::t("sweep_core.run_checkpoint.refuse_if_main_moved.3", &[]),
        ],
        strings::t("sweep_core.run_checkpoint.refuse_if_main_moved.4", &[]),
    ))
}

fn was_closed_already(st: &events::State, k: &str) -> bool {
    st.closed.contains_key(k)
}

pub fn checkpoint_close(p: &Project, k: &str, merge: bool) -> R<Value> {
    // The cost is taken again at the close, so no later reading of a transcript is missed (D-58).
    // Only the work of this checkpoint's own units is settled by it.
    let own: Vec<String> = plan::load(p)
        .map(|pl| {
            pl.units
                .iter()
                .filter(|u| s(u, "checkpoint") == k)
                .map(|u| s(u, "id").to_string())
                .collect()
        })
        .unwrap_or_default();
    crate::cost::take_at_close(p, &own);
    let _lock = crate::lock::engine(
        p,
        &crate::strings::t("git.step.close", &[("checkpoint", k)]),
    )?;
    let st = events::require_chain(p)?;
    gates::refuse_if_drift(
        p,
        &st,
        &crate::strings::t("git.step.close", &[("checkpoint", k)]),
    )?;
    refuse_if_main_moved(p, &st)?;
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(refuse(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            strings::t("sweep_core.run_checkpoint.checkpoint_close.2", &[]),
            &[&strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.3",
                &[],
            )],
            strings::t("sweep_core.run_checkpoint.checkpoint_close.4", &[]),
        ));
    };
    if let Some(so) = st.sync_open.as_ref().filter(|o| o.checkpoint == k) {
        return Err(refuse(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.5",
                &[("phase", &so.phase.to_string())],
            ),
            &[
                &strings::t("sweep_core.run_checkpoint.checkpoint_close.6", &[]),
                &strings::t("sweep_core.run_checkpoint.checkpoint_close.7", &[("k", k)]),
            ],
            strings::t("sweep_core.run_checkpoint.checkpoint_close.8", &[]),
        ));
    }
    if let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == k) {
        let n = st.ck_fixes.iter().filter(|d| d.checkpoint == k).count() + 1;
        return Err(refuse(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.9",
                &[
                    ("k", k),
                    ("n", &n.to_string()),
                    (
                        "v3",
                        &(match f.source.as_str() {
                            "check" => {
                                strings::t("sweep_core.run_checkpoint.checkpoint_close.11", &[])
                            }
                            "wave" => {
                                strings::t("sweep_core.run_checkpoint.checkpoint_close.13", &[])
                            }
                            _ => strings::t("sweep_core.run_checkpoint.checkpoint_close.14", &[]),
                        })
                        .to_string(),
                    ),
                    ("phase", &f.phase.to_string()),
                ],
            ),
            &[
                &strings::t("sweep_core.run_checkpoint.checkpoint_close.15", &[]),
                &strings::t("sweep_core.run_checkpoint.checkpoint_close.16", &[("k", k)]),
            ],
            strings::t("sweep_core.run_checkpoint.checkpoint_close.17", &[]),
        ));
    }
    let after = str_list(kr, "after");
    let unlanded: Vec<&String> = after
        .iter()
        .filter(|u| st.unit_state(u) != "landed")
        .collect();
    if !unlanded.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.18",
                &[(
                    "v1",
                    &(unlanded
                        .iter()
                        .map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", "))
                    .to_string(),
                )],
            ),
            &[&strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.19",
                &[],
            )],
            strings::t("sweep_core.run_checkpoint.checkpoint_close.20", &[]),
        ));
    }
    // The receipts the human's decisions on findings owe, written now when an older engine did not (a review
    // whose blocking findings the human accepted or declined).
    if !was_closed_already(&st, k) {
        crate::ckaudit::receipt_on_decisions(p, k)?;
    }
    let st = events::require_chain(p)?;
    let held = crate::wavecheck::close_blockers(&pl, &st, k);
    if !held.is_empty() {
        return Err(refuse_owned(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            strings::t("sweep_core.run_checkpoint.checkpoint_close.21", &[]),
            held.iter()
                .map(|h| format!("{h}."))
                .chain([
                    strings::t("sweep_core.run_checkpoint.checkpoint_close.22", &[]).to_string(),
                ])
                .collect(),
            strings::t("sweep_core.run_checkpoint.checkpoint_close.23", &[]),
        ));
    }
    // The checkpoint's working copy: its folder, which holds one working copy per repository when its
    // units change several.
    let cpwt = p.copy_dir(k);
    let cp_repos: Vec<Repo> = checkpoint_repos(p, &pl, k)?.into_iter().cloned().collect();
    // A checkpoint branch that someone moved by hand away from what the engine left is not closed (TH-8).
    for r in &cp_repos {
        refuse_moved(
            p,
            &st,
            r,
            k,
            &p.checkpoint_branch(k),
            &crate::strings::t("git.step.close", &[("checkpoint", k)]),
        )?;
    }
    // A checkpoint that closed has its working copies removed: a later merge takes the content hash from
    // the close event and merges the branch.
    let closed_hash = st.closed.get(k).map(|c| c.hash.clone());
    let copies_gone = closed_hash.is_some()
        && cp_repos
            .iter()
            .any(|r| !checkpoint_wt(p, &pl, k, r).is_ok_and(|w| w.join(".git").exists()));
    for r in cp_repos.iter().filter(|_| !copies_gone) {
        let wt = checkpoint_wt(p, &pl, k, r)?;
        if !wt.join(".git").exists() {
            return Err(refuse(
                strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
                strings::t(
                    "sweep_core.run_checkpoint.checkpoint_close.24",
                    &[("name", &r.name.to_string())],
                ),
                &[&strings::t(
                    "sweep_core.run_checkpoint.checkpoint_close.25",
                    &[],
                )],
                strings::t("sweep_core.run_checkpoint.checkpoint_close.26", &[]),
            ));
        }
        if gitx::has_uncommitted(&wt) {
            let stray = crate::repaircopy::stray_or_none(&cpwt);
            return Err(refuse(
                strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
                strings::t(
                    "sweep_core.run_checkpoint.checkpoint_close.27",
                    &[("files", &crate::repaircopy::line(&stray))],
                ),
                &[
                    &strings::t(
                        "sweep_core.run_checkpoint.checkpoint_close.28",
                        &[("display", &wt.display().to_string())],
                    ),
                    &if st.closed.contains_key(k) {
                        strings::t("repair_copy.close.closed_step", &[])
                    } else {
                        strings::t(
                            "sweep_core.run_checkpoint.checkpoint_close.29",
                            &[("command", &crate::repaircopy::command(k))],
                        )
                    },
                ],
                strings::t("sweep_core.run_checkpoint.checkpoint_close.30", &[]),
            ));
        }
    }
    let content = match closed_hash.filter(|_| copies_gone) {
        Some(h) => h,
        None => p.content_hash(&cpwt)?,
    };
    let receipts = evidence::load_receipts(p)?;
    let waived = gates::waived_ids(&st);
    let mut gaps: Vec<String> = Vec::new();
    let mut via_amend: Vec<Value> = Vec::new();
    for id in str_list(kr, "proves") {
        if let Some(a) = waived.get(&id) {
            via_amend.push(json!({"id": id, "amendment": a}));
            continue;
        }
        let checks: Vec<&Value> = pl
            .checks
            .iter()
            .filter(|c| {
                str_list(kr, "checks").iter().any(|x| x == s(c, "id"))
                    && str_list(c, "proves").contains(&id)
            })
            .collect();
        // A command or agent check is settled by its receipt at this content; a human check only by the
        // human's own gate. An attached file proves nothing about a human check.
        let ok = crate::enforce::id_proven(&st, &receipts, &checks, k, &content);
        let marked: Vec<String> = checks
            .iter()
            .filter_map(|c| {
                evidence::standing_outcome(&receipts, s(c, "id"), &content).map(|r| {
                    strings::t(
                        "sweep_core.run_checkpoint.checkpoint_close.10",
                        &[
                            ("v1", s(c, "id")),
                            ("v2", r.outcome().unwrap_or("")),
                            ("v3", s(&r.v, "reason")),
                        ],
                    )
                })
            })
            .collect();
        if !ok && !marked.is_empty() {
            gaps.push(strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.12",
                &[
                    ("id", &id.to_string()),
                    ("v2", &marked.join("; ").to_string()),
                ],
            ));
        } else if !ok && !crate::reviewonly::only_proof(&pl, Some(&st), kr, &id).is_empty() {
            // Only a design review proves it: no receipt at this content can settle it, so the gap names the
            // repair, not a run (FU-141).
            let only = crate::reviewonly::only_proof(&pl, Some(&st), kr, &id);
            gaps.push(strings::t(
                "review_only.close",
                &[
                    ("id", &id),
                    ("checks", &crate::reviewonly::labels(&pl, &only)),
                    ("hash", &content[..12.min(content.len())]),
                    ("checkpoint", k),
                ],
            ));
        } else if !ok {
            let names: Vec<&str> = checks.iter().map(|c| s(c, "id")).collect();
            gaps.push(strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.45",
                &[
                    ("id", &id.to_string()),
                    ("v2", &content[..12.min(content.len())]),
                    (
                        "v3",
                        &(if names.is_empty() {
                            strings::t("sweep_core.run_checkpoint.checkpoint_close.46", &[])
                                .to_string()
                        } else {
                            names.join(&strings::t("sweep_core.joiner.or", &[]))
                        })
                        .to_string(),
                    ),
                    ("display", &cpwt.display().to_string()),
                ],
            ));
        }
    }
    if crate::enforce::stops(kr) && !st.gate_passed("checkpoint-step", Some(k)) {
        gaps.push(strings::t(
            "sweep_core.run_checkpoint.checkpoint_close.47",
            &[
                (
                    "v1",
                    (if s(kr, "human_step").is_empty() {
                        s(kr, "stop_why")
                    } else {
                        s(kr, "human_step")
                    }),
                ),
                ("k", k),
            ],
        ));
    }
    let (mut check_gaps, mut unproven_names) =
        crate::enforce::checkpoint_gaps(p, &pl, &st, &receipts, kr, &content)?;
    // The checks with no passing receipt that the human may ask to run again: the first way out the refusal names.
    let rerun_ids = crate::rerun::ids_for(&pl, k, &unproven_names);
    // A check the human asked to run again holds the close until a result recorded after the request
    // exists, even when another check proves the same IDs. The review and the audits hold through their rounds.
    if !was_closed_already(&st, k) {
        check_gaps.extend(crate::rerun::close_gaps(
            p, &st, &pl, &receipts, k, &content,
        )?);
    }
    // R-49: no checkpoint closes before its review ran on the content being closed.
    let held_by = crate::ckreview::close_held_by(p, &st, k)?;
    if !was_closed_already(&st, k) && !held_by.is_empty() {
        let (id, sev, title, source) = &held_by[0];
        if let Some(waits) = crate::ckconfirm::answered_text(p, &st, k, id)? {
            check_gaps.push(crate::strings::t(
                "ck_confirm.close.answered",
                &[("id", id), ("sev", sev), ("title", title), ("fate", &waits)],
            ));
        } else if crate::ckreview::is_human(source) {
            check_gaps.push(crate::strings::t(
                "ck_human.close.open",
                &[("id", id), ("sev", sev), ("title", title)],
            ));
        } else if source.is_empty() {
            check_gaps.push(strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.48",
                &[
                    ("id", &id.to_string()),
                    ("sev", &sev.to_string()),
                    ("title", &title.to_string()),
                ],
            ));
        } else {
            check_gaps.push(crate::strings::t(
                "ck_audit.close.open",
                &[
                    ("id", id),
                    ("sev", sev),
                    ("title", title),
                    ("source", source),
                ],
            ));
        }
        unproven_names.push(crate::checks::CHECKPOINT_REVIEW.to_string());
    } else if let Some(r) =
        crate::ckreview::open_ask(p, &st, k, &content)?.filter(|_| !was_closed_already(&st, k))
    {
        check_gaps.push(crate::strings::t(
            "ck_expert_request.close.ask",
            &[
                ("k", k),
                ("round", &r.round.to_string()),
                ("ask", &crate::ckreview::ask_text(p, k)),
            ],
        ));
        unproven_names.push(crate::checks::CHECKPOINT_REVIEW.to_string());
    } else if !was_closed_already(&st, k) && crate::ckreview::needed(p, &st, k, &content)? {
        check_gaps.push(strings::t(
            "sweep_core.run_checkpoint.checkpoint_close.49",
            &[("v1", &content[..12.min(content.len())])],
        ));
        unproven_names.push(crate::checks::CHECKPOINT_REVIEW.to_string());
    }
    // A merge of a checkpoint that closed already judges nothing again: the close judged these checks at
    // this content and recorded its verdict. The branch, the human's merge gate and the run's last check
    // are still held below.
    if merge && was_closed_already(&st, k) {
        gaps.clear();
        check_gaps.clear();
    }
    let has_check_gaps = !check_gaps.is_empty();
    gaps.extend(check_gaps);
    if !gaps.is_empty() {
        let mut steps = gaps.clone();
        if has_check_gaps {
            let ways = crate::rerun::way_out(&st, &pl, &receipts, k, &content, &unproven_names);
            if rerun_ids.is_empty() {
                steps.extend(ways);
            } else {
                // The person-asked run again comes first.
                let mut ways = ways.into_iter();
                if let Some(first) = ways.next() {
                    steps.insert(0, first);
                }
                steps.extend(ways);
            }
        }
        steps.push(strings::t(
            "sweep_core.run_checkpoint.checkpoint_close.50",
            &[("k", k)],
        ));
        let because = match held_by.first() {
            Some((id, sev, title, source)) if !was_closed_already(&st, k) => {
                let head = if crate::ckreview::is_human(source) {
                    crate::strings::t(
                        "ck_human.close.open",
                        &[("id", id), ("sev", sev), ("title", title)],
                    )
                } else if source.is_empty() {
                    strings::t(
                        "sweep_core.run_checkpoint.checkpoint_close.51",
                        &[
                            ("id", &id.to_string()),
                            ("sev", &sev.to_string()),
                            ("title", &title.to_string()),
                        ],
                    )
                } else {
                    crate::strings::t(
                        "ck_audit.close.open",
                        &[
                            ("id", id),
                            ("sev", sev),
                            ("title", title),
                            ("source", source),
                        ],
                    )
                };
                if gaps.len() > 1 {
                    strings::t(
                        "sweep_core.run_checkpoint.checkpoint_close.52",
                        &[
                            ("head", &head.to_string()),
                            ("v2", &(gaps.len() - 1).to_string()),
                        ],
                    )
                } else {
                    head
                }
            }
            _ => strings::t(
                "sweep_core.run_checkpoint.checkpoint_close.53",
                &[("len", &gaps.len().to_string())],
            ),
        };
        return Err(refuse_owned(
            strings::t("sweep_core.run_checkpoint.checkpoint_close.1", &[("k", k)]),
            because,
            steps,
            strings::t("sweep_core.run_checkpoint.checkpoint_close.31", &[]),
        ));
    }
    let was_closed = st.closed.contains_key(k);
    let mut merged = false;
    let mut merge_locks: Vec<crate::lock::EngineLock> = Vec::new();
    if merge {
        // Main moves only with a human act after the closure: an approved checkpoint-step gate opened
        // after the close event. (D-16: main moves when a human merges.)
        let closed_seq = st.closed.get(k).map(|c| c.seq);
        let Some(closed_seq) = closed_seq else {
            return Err(refuse(
                strings::t("sweep_core.run_checkpoint.checkpoint_close.32", &[("k", k)]),
                strings::t("sweep_core.run_checkpoint.checkpoint_close.33", &[]),
                &[&strings::t(
                    "sweep_core.run_checkpoint.checkpoint_close.34",
                    &[("k", k)],
                )],
                strings::t("sweep_core.run_checkpoint.checkpoint_close.35", &[]),
            ));
        };
        // The last checkpoint holds everything: it merges only when every required check has proof.
        if crate::enforce::last_checkpoint(&pl)
            .map(|l| s(l, "id") == k)
            .unwrap_or(false)
        {
            crate::enforce::refuse_if_unproven_for(
                p,
                &pl,
                &strings::t("sweep_core.run_checkpoint.checkpoint_close.54", &[("k", k)]),
                &format!("bf checkpoint close {k} --merge"),
            )?;
        }
        // A run with simulated approvals can never reach the main branch.
        let mut owned: Vec<String> = after.clone();
        for c in &pl.checkpoints {
            if s(c, "id") == k {
                break;
            }
            owned.extend(str_list(c, "after"));
        }
        let tainted_unit = owned.iter().any(|u| {
            let lr = st
                .units
                .get(u)
                .map(|x| x.landed_run.clone())
                .unwrap_or_default();
            st.runs.iter().any(|r| r.id == lr && r.test_mode)
        });
        let tainted_gate = ["idea", "requirements", "ui", "architecture", "plan"]
            .iter()
            .any(|g| {
                st.latest_gate(g, None)
                    .map(|x| x.simulated)
                    .unwrap_or(false)
            })
            || st
                .latest_gate("checkpoint-step", Some(k))
                .map(|x| x.simulated)
                .unwrap_or(false);
        if tainted_unit || tainted_gate {
            return Err(refuse(
                strings::t("sweep_core.run_checkpoint.checkpoint_close.32", &[("k", k)]),
                strings::t("sweep_core.run_checkpoint.checkpoint_close.36", &[]),
                &[
                    &strings::t("sweep_core.run_checkpoint.checkpoint_close.37", &[]),
                    &strings::t("sweep_core.run_checkpoint.checkpoint_close.38", &[]),
                ],
                strings::t("sweep_core.run_checkpoint.checkpoint_close.39", &[]),
            ));
        }
        let approved_after = st.gates.iter().any(|g| {
            g.kind == "checkpoint-step"
                && g.refr.as_deref() == Some(k)
                && g.status == "approved"
                && !g.simulated
                && g.open_seq > closed_seq
        });
        if !approved_after {
            return Err(refuse(
                strings::t("sweep_core.run_checkpoint.checkpoint_close.32", &[("k", k)]),
                strings::t("sweep_core.run_checkpoint.checkpoint_close.40", &[]),
                &[
                    &strings::t("sweep_core.run_checkpoint.checkpoint_close.41", &[("k", k)]),
                    &strings::t("sweep_core.run_checkpoint.checkpoint_close.42", &[]),
                    &strings::t("sweep_core.run_checkpoint.checkpoint_close.43", &[("k", k)]),
                ],
                strings::t("sweep_core.run_checkpoint.checkpoint_close.44", &[]),
            ));
        }
        // Every repository the checkpoint touches is merged one at a time under the repositories' locks:
        // the merges of other intents wait for this one and then see its result (D-55).
        let closed_tips = copies_gone
            .then(|| st.closed.get(k).map(|c| c.tips.clone()))
            .flatten()
            .filter(|t| !t.is_empty());
        // The locks stay held until the merge is recorded in the intent's log below.
        let (done, locks) = merge_onto_main(p, k, s(kr, "title"), &cp_repos, closed_tips.as_ref())?;
        merged = !done.is_empty();
        merge_locks = locks;
    }
    let unproven_off: Vec<Value> = crate::enforce::off_unproven(&pl, &st, kr)
        .into_iter()
        .map(|(id, c)| json!({"id": id, "checks": c}))
        .collect();
    // D-110: the checks the human accepted for this content, with their words, beside those that are off.
    let accepted_checks: Vec<Value> = str_list(kr, "checks")
        .iter()
        .filter_map(|c| {
            evidence::accepted_at(&st, k, c, &content)
                .map(|a| json!({"check": c, "mark": a.mark, "reason": a.reason, "turn": a.turn, "quote": a.quote}))
        })
        .collect();
    // The failures the human called flaky at this content, with their words.
    let flaky_checks: Vec<Value> = evidence::load_receipts(p)?
        .iter()
        .filter(|r| {
            r.content() == content
                && s(&r.v, "type") == "judge"
                && s(&r.v, "by") == "human"
                && str_list(kr, "checks").iter().any(|c| c == r.check())
        })
        .map(|r| json!({"check": r.check(), "quote": s(&r.v, "quote")}))
        .collect();
    // The human's requests that checks run again at the content being closed, with their words.
    let reruns: Vec<Value> = st
        .ck_reruns
        .iter()
        .filter(|r| r.checkpoint == k && r.content == content)
        .map(|r| json!({"checks": r.checks, "turn": r.turn, "quote": r.quote}))
        .collect();
    if !was_closed || merged {
        // The waiver is fixed here: the ledger reads it from the log, not from a later run's settings.
        let off_names: Vec<String> = crate::checks::off_closing(&st).keys().cloned().collect();
        // The commit the checkpoint branch stands at, and, when it merged, where the main branch went.
        let cpb_name = p.checkpoint_branch(k);
        let tips: Vec<Value> = cp_repos
            .iter()
            .filter_map(|r| {
                gitx::must(&r.path, &["rev-parse", &format!("refs/heads/{cpb_name}")])
                    .ok()
                    .map(|c| json!({"repo": r.name, "commit": c}))
            })
            .collect();
        events::append(
            p,
            "checkpoint.close",
            json!({"checkpoint": k, "merged": merged, "hash": content, "unproven_off": unproven_off, "off_names": off_names, "run": crate::enforce::latest_run_id(&st), "accepted_checks": accepted_checks, "flaky_checks": flaky_checks, "tips": tips, "reruns": reruns}),
        )?;
        p.write_guard()?;
        cleanup::remove_checkpoint_copies(p, &pl, k)?;
    }
    // The merge is recorded: the next merge onto the main branch may go on.
    drop(merge_locks);
    Ok(
        json!({"checkpoint": k, "closed": true, "already": was_closed && !merged, "merged": merged, "content_hash": content, "amendments": via_amend, "checks_off": crate::enforce::off_summary(&st),
            "unproven_off": unproven_off, "accepted_checks": accepted_checks, "flaky_checks": flaky_checks, "reruns": reruns}),
    )
}

/// `bf checkpoint check <K> --accept <X-ids> --quote "<words>"` (D-110): the human accepts a check of an open
/// checkpoint that carries a `failed` or `unreachable` mark on the content now in its working copy, in their
/// own words, written after `bf next` gave `decide-check`. It opens no amendment, reopens no unit and no
/// checkpoint and starts no fix.
pub fn checkpoint_check_accept(
    p: &Project,
    k: &str,
    spec: &str,
    quote: &str,
    in_copy: bool,
) -> R<Value> {
    use crate::strings::t;
    let what = t("check_accept.what", &[("k", k)]);
    let stop = |because: &str, step: &str| {
        crate::refusal::refuse_owned(
            what.clone(),
            t(because, &[("k", k)]),
            vec![t(step, &[("k", k)])],
            t("check_accept.worked", &[("k", k)]),
        )
    };
    if in_copy {
        return Err(stop("check_accept.because.copy", "check_accept.step.copy"));
    }
    let _lock = crate::lock::engine(p, &t("check_accept.lock", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    need_run(&st)?;
    if crate::absent::is_on(&st) {
        return Err(stop(
            "check_accept.because.absent",
            "check_accept.step.absent",
        ));
    }
    let pl = plan::load(p)?;
    let Some(kr) = pl.checkpoint(k) else {
        return Err(stop(
            "check_accept.because.unknown",
            "check_accept.step.unknown",
        ));
    };
    if st.closed.contains_key(k) {
        return Err(stop(
            "check_accept.because.closed",
            "check_accept.step.closed",
        ));
    }
    let ids: Vec<String> = spec
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.to_string())
        .collect();
    if ids.is_empty() {
        return Err(stop("check_accept.because.none", "check_accept.step.none"));
    }
    observe_holds(p)?;
    let st = events::require_chain(p)?;
    let content = p.content_hash(&p.copy_dir(k)).unwrap_or_default();
    let receipts = evidence::load_receipts(p)?;
    let listed = str_list(kr, "checks");
    let mut marks: Vec<Value> = Vec::new();
    for id in &ids {
        let standing = listed
            .iter()
            .any(|c| c == id)
            .then(|| evidence::standing_unaccepted(&st, &receipts, k, id, &content))
            .flatten();
        let Some(r) = standing else {
            return Err(crate::refusal::refuse_owned(
                what.clone(),
                t("check_accept.because.no_mark", &[("k", k), ("id", id)]),
                vec![t("check_accept.step.no_mark", &[("k", k)])],
                t("check_accept.worked", &[("k", k)]),
            ));
        };
        marks.push(
            json!({"check": id, "mark": r.outcome().unwrap_or(""), "reason": s(&r.v, "reason")}),
        );
    }
    match events::hold(&st, k, u64::MAX) {
        Some(events::Hold::Marked { .. }) => {}
        Some(h) => {
            return Err(crate::refusal::refuse_owned(
                what.clone(),
                t(
                    "check_accept.because.other_hold",
                    &[("k", k), ("why", &h.because())],
                ),
                vec![t("check_accept.step.no_hold", &[("k", k)])],
                t("check_accept.worked", &[("k", k)]),
            ));
        }
        None => {
            return Err(stop(
                "check_accept.because.no_hold",
                "check_accept.step.no_hold",
            ))
        }
    }
    if marks.iter().any(|m| m["mark"] != "unreachable")
        && !events::failed_mark_offered(&st, k, &content)
    {
        return Err(stop(
            "check_accept.because.not_offered",
            "check_accept.step.not_offered",
        ));
    }
    let Some(hold) = st.ck_holds.get(k).filter(|h| h.cause == "marked") else {
        return Err(stop(
            "check_accept.because.no_hold",
            "check_accept.step.no_hold",
        ));
    };
    let (turn, _) = crate::decisions::decide_turn(
        p,
        &st,
        hold.seq.max(st.ck_end_seq),
        events::Decide::Approve,
        crate::decisions::Kind::Release,
        quote,
    )?;
    events::append(
        p,
        "checkpoint.check.accept",
        json!({"checkpoint": k, "checks": ids, "content_hash": content, "marks": marks,
            "turn": turn, "quote": quote.trim()}),
    )?;
    observe_holds(p)?;
    p.write_guard()?;
    Ok(json!({"checkpoint": k, "accepted": ids, "marks": marks, "content_hash": content}))
}

/// The command checks of a checkpoint that the human switched off: a sync leaves them out, as the close does.
pub(crate) fn skipped_k_checks(p: &Project, pl: &Plan, k: &str) -> R<Vec<String>> {
    let Some(kr) = pl.checkpoint(k) else {
        return Ok(vec![]);
    };
    let st = events::require_chain(p)?;
    Ok(str_list(kr, "checks")
        .into_iter()
        .filter(|cid| {
            pl.checks.iter().any(|c| {
                s(c, "id") == *cid && s(c, "how") == "command" && crate::enforce::is_off(&st, c)
            })
        })
        .collect())
}

/// The id of a receipt that shows the command passed for the check on the content now in `top`.
fn passing_receipt(p: &Project, check: &str, argv: &[String], top: &Path) -> R<Option<String>> {
    let content = p.content_hash(top)?;
    let command = argv.join(" ");
    Ok(evidence::load_receipts(p)?
        .iter()
        .find(|r| {
            r.is_run()
                && r.seal_ok
                && r.check() == check
                && r.content() == content
                && s(&r.v, "command") == command
                && r.passes()
        })
        .map(|r| r.id().to_string()))
}

/// Run the checkpoint's own command checks that are switched on, on the content now in its working copy,
/// through the engine (real receipts). Returns the failures: check, command, exit, output tail. Agent-judged checks and a
/// checkpoint with none skip this.
pub(crate) fn run_k_checks(p: &Project, pl: &Plan, k: &str) -> R<Vec<Value>> {
    run_k_checks_into(p, pl, k, None)
}

/// As `run_k_checks`; with `defer` the skip events are handed back to the caller to write in its own last
/// append (R-34) instead of being written one by one.
pub(crate) fn run_k_checks_into(
    p: &Project,
    pl: &Plan,
    k: &str,
    mut defer: Option<&mut Vec<(String, Value)>>,
) -> R<Vec<Value>> {
    let Some(kr) = pl.checkpoint(k) else {
        return Ok(vec![]);
    };
    let off = skipped_k_checks(p, pl, k)?;
    let top = p.copy_dir(k);
    let mut failed = Vec::new();
    for cid in str_list(kr, "checks") {
        let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) else {
            continue;
        };
        if s(c, "how") != "command" || off.contains(&cid) {
            continue;
        }
        let argv = evidence::command_words(c);
        // A check that already passed on this very content (the fix builder ran it through the engine)
        // is not run again: its receipt stands (R-32).
        // Each skip is logged with the receipt it reused (R-71).
        if let Some(receipt) = passing_receipt(p, &cid, &argv, &top)? {
            eprintln!(
                "{}",
                crate::strings::t(
                    "cli.report.running.reused",
                    &[("unit", k), ("check", &cid), ("receipt", &receipt)]
                )
            );
            let data = json!({"checkpoint": k, "check": cid, "receipt": receipt,
                       "command": argv.join(" "),
                       "note": crate::strings::t("accept.checks.skip", &[("k", k), ("check", &cid), ("receipt", &receipt)])});
            match defer.as_mut() {
                Some(d) => d.push(("checkpoint.check.skip".to_string(), data)),
                None => {
                    events::append(p, "checkpoint.check.skip", data)?;
                }
            }
            continue;
        }
        say_running(p, k, &cid, &argv);
        // The engine runs the checks again on content they may already have run on: that is a deliberate
        // repeat, stated as one.
        let attempt = evidence::next_attempt(p, &cid, &argv, &top)?;
        let repeat_reason = strings::t("sweep_core.run_checkpoint.run_k_checks_into.1", &[]);
        let repeat = (attempt > 1).then_some((attempt, repeat_reason.as_str()));
        match evidence::run_with(p, &cid, None, &argv, &top, repeat) {
            Ok(r) if r["exit"].as_i64() == Some(0) => {}
            Ok(r) => failed.push(
                json!({"check": cid, "command": argv.join(" "), "exit": r["exit"], "tail": s(&r, "output_tail")}),
            ),
            Err(e) => failed.push(
                json!({"check": cid, "command": argv.join(" "), "exit": null, "tail": format!("{e:?}")}),
            ),
        }
    }
    Ok(failed)
}

/// Say which check a report runs now, on the error output and in the mark `bf status` reads (R-34).
fn say_running(p: &Project, k: &str, check: &str, argv: &[String]) {
    crate::lock::taking_check(p, k, check);
    eprintln!(
        "{}",
        crate::strings::t(
            "cli.report.running.check",
            &[("unit", k), ("check", check), ("command", &argv.join(" "))]
        )
    );
}

/// The checks every unit must pass, for a checkpoint fix (R-35): those the checkpoint's units are held to,
/// each distinct command once, in the order the lists give them. Each comes with the unit whose list holds
/// it, the unit its run is named for. Entries share an ID when units narrow one check to different commands;
/// each command is listed and run once, and a receipt is found by ID and command together.
pub fn fix_unit_checks_by_unit(
    p: &Project,
    pl: &Plan,
    st: &State,
    k: &str,
) -> Vec<(String, crate::checks::Attached)> {
    let mut out: Vec<(String, crate::checks::Attached)> = Vec::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == k) {
        for a in crate::checks::attached_for_unit(p, pl, st, s(u, "id")).0 {
            if !out.iter().any(|o| o.1.command_line() == a.command_line()) {
                out.push((s(u, "id").to_string(), a));
            }
        }
    }
    out
}

/// The same list without the units, for a brief.
pub fn fix_unit_checks(
    p: &Project,
    pl: &Plan,
    st: &State,
    k: &str,
) -> Vec<crate::checks::Attached> {
    fix_unit_checks_by_unit(p, pl, st, k)
        .into_iter()
        .map(|x| x.1)
        .collect()
}

/// Run the checks every unit must pass on the content of the fix, then the checkpoint's own: the failures
/// of the first group come first and stop the second from running (R-35). A receipt of the same command on
/// the same content counts, so a command already run is not run again (R-32).
pub(crate) fn run_fix_checks(
    p: &Project,
    pl: &Plan,
    st: &State,
    k: &str,
    mut defer: Option<&mut Vec<(String, Value)>>,
) -> R<Vec<Value>> {
    let top = p.copy_dir(k);
    let mut failed = Vec::new();
    for (unit, a) in fix_unit_checks_by_unit(p, pl, st, k) {
        let argv = a.command.clone();
        let cid = a.id();
        // Each skip is logged with the receipt it reused (R-71).
        if let Some(receipt) = passing_receipt(p, &cid, &argv, &top)? {
            eprintln!(
                "{}",
                crate::strings::t(
                    "cli.report.running.reused",
                    &[("unit", k), ("check", &cid), ("receipt", &receipt)]
                )
            );
            let data = json!({"checkpoint": k, "check": cid, "receipt": receipt,
                       "command": argv.join(" "),
                       "note": crate::strings::t("accept.checks.skip", &[("k", k), ("check", &cid), ("receipt", &receipt)])});
            match defer.as_deref_mut() {
                Some(d) => d.push(("checkpoint.check.skip".to_string(), data)),
                None => {
                    events::append(p, "checkpoint.check.skip", data)?;
                }
            }
            continue;
        }
        say_running(p, k, &cid, &argv);
        let attempt = evidence::next_attempt(p, &cid, &argv, &top)?;
        let why = crate::strings::t("cli.report.fix_checks.repeat", &[]);
        let repeat = (attempt > 1).then_some((attempt, why.as_str()));
        match evidence::run_with(p, &cid, Some(&unit), &argv, &top, repeat) {
            Ok(r) if r["exit"].as_i64() == Some(0) => {}
            Ok(r) => failed.push(
                json!({"check": cid, "command": argv.join(" "), "exit": r["exit"], "tail": s(&r, "output_tail")}),
            ),
            Err(e) => failed.push(
                json!({"check": cid, "command": argv.join(" "), "exit": null, "tail": format!("{e:?}")}),
            ),
        }
    }
    if !failed.is_empty() {
        return Ok(failed);
    }
    run_k_checks_into(p, pl, k, defer)
}
