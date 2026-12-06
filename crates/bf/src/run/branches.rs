//! The engine's hands in the code repositories, made safe for several intents (C-7, D-54, D-55, TH-8):
//! the repository's lock around every write of git, the recorded tip of each branch, and the merge
//! of a checkpoint onto the main branch, one at a time across the repositories it changes.

use super::*;
use crate::refusal::from_key;
use crate::strings;

fn short(c: &str) -> &str {
    &c[..c.len().min(10)]
}

/// The intent in hand as `space/intent`, the name the note of the main branch keeps for who moved it.
pub fn intent_name(p: &Project) -> String {
    format!("{}/{}", p.space(), p.intent())
}

/// Run `f` while the lock of one repository is held (D-50). The lock is for one step only.
pub fn under_repo<T>(p: &Project, repo: &str, f: impl FnOnce() -> R<T>) -> R<T> {
    let _g = crate::lock::repo(p, repo, &crate::strings::t("git.lock.step.write", &[]))?;
    f()
}

/// Refuse, naming the branch, when the branch's tip does not descend from the commit the intent's log
/// holds for it (TH-8). `id` is the unit or checkpoint ID the log keys the branch by. A branch with no
/// recorded commit, or none yet made, is not judged.
pub fn refuse_moved(
    p: &Project,
    st: &State,
    repo: &Repo,
    id: &str,
    branch: &str,
    step: &str,
) -> R<()> {
    let _ = p;
    let Some(rec) = st.tips.get(&(repo.name.clone(), id.to_string())) else {
        return Ok(());
    };
    // One read of the branches answers both whether the branch stands and where (the landing's memo
    // keeps it).
    let heads = gitx::heads(&repo.path);
    let Some(tip) = heads.branches.get(branch).cloned() else {
        return Ok(());
    };
    if &tip == rec || gitx::is_ancestor(&repo.path, rec, &tip) {
        return Ok(());
    }
    Err(from_key(
        "git.tip.moved",
        &[
            ("branch", branch),
            ("step", step),
            ("recorded", short(rec)),
            ("tip", short(&tip)),
        ],
    ))
}

/// A branch the engine has just made again for an ID whose log holds an older tip: the new tip is
/// recorded, so the check of the recorded tip does not take a fresh cut for a moved branch.
pub fn record_remade(p: &Project, repo: &Repo, id: &str, branch: &str) -> R<()> {
    let st = events::replay(p)?;
    let Some(rec) = st.tips.get(&(repo.name.clone(), id.to_string())) else {
        return Ok(());
    };
    let tip = gitx::must(&repo.path, &["rev-parse", &format!("refs/heads/{branch}")])?;
    if &tip != rec {
        events::append(
            p,
            "branch.tip",
            json!({"repo": repo.name, "id": id, "branch": branch, "commit": tip}),
        )?;
    }
    Ok(())
}

/// The commit of the main branch of each repository, for the intent's base (D-55).
pub fn main_commit(repo: &Repo) -> Option<String> {
    gitx::must(
        &repo.path,
        &["rev-parse", &format!("refs/heads/{}", repo.branch)],
    )
    .ok()
}

/// The locks of several repositories, taken in the order of their lock files' names (D-50). Held
/// until the guards are dropped, for one step only.
pub fn lock_repos(p: &Project, repos: &[Repo], step_key: &str) -> R<Vec<crate::lock::EngineLock>> {
    let mut by_lock: Vec<&Repo> = repos.iter().collect();
    by_lock.sort_by_key(|r| p.repo_lock_path(&r.name));
    by_lock
        .iter()
        .map(|r| crate::lock::repo(p, &r.name, &crate::strings::t(step_key, &[])))
        .collect()
}

/// What a merge onto the main branch did in one repository.
#[derive(Debug)]
pub struct MergeDone {
    pub repo: String,
    pub tip: String,
}

/// Merge the checkpoint branch of `k` onto the main branch of each repository the checkpoint changes.
///
/// The locks of every repository are taken in the order of their names and held to the end, so two
/// merges started together run one after the other and the second one sees the result of the first
/// (D-55). Everything that can refuse is judged for every repository before the first one moves:
/// the note against the branch, the recorded tip of the checkpoint branch, and the work another
/// intent put on the main branch that this checkpoint lacks. A refusal leaves the main branch and the
/// note where they were; a merge that git stops on leaves the repository as it was and the command
/// sent again completes what is done.
pub fn merge_onto_main(
    p: &Project,
    k: &str,
    title: &str,
    repos: &[Repo],
    already_closed_tips: Option<&BTreeMap<String, String>>,
) -> R<(Vec<MergeDone>, Vec<crate::lock::EngineLock>)> {
    let mut ordered: Vec<&Repo> = repos.iter().collect();
    // The lock order is that of the lock files' names, which is the order of the repository names.
    ordered.sort_by_key(|r| p.repo_lock_path(&r.name));
    let mut locks = Vec::new();
    for r in &ordered {
        locks.push(crate::lock::repo(
            p,
            &r.name,
            &crate::strings::t("git.lock.step.merge", &[]),
        )?);
    }
    // What the lock was waited for may have changed: the log, the note and the branches are read anew.
    let st = events::require_chain(p)?;
    let step = crate::strings::t("git.step.merge", &[("checkpoint", k)]);
    refuse_if_main_moved(p, &st)?;
    let cpb = p.checkpoint_branch(k);
    let me = intent_name(p);
    let note = events::read_note(p);
    for r in &ordered {
        let main = &r.branch;
        if gitx::current_branch(&r.path).as_deref() != Some(main.as_str()) {
            return Err(from_key(
                "git.merge.not_on_main",
                &[
                    ("checkpoint", k),
                    ("main", main),
                    ("repo", &r.name),
                    ("path", &r.path.to_string_lossy()),
                ],
            ));
        }
        refuse_moved(p, &st, r, k, &cpb, &step)?;
        if let Some(rec) = already_closed_tips.and_then(|t| t.get(&r.name)) {
            let tip = gitx::must(&r.path, &["rev-parse", &format!("refs/heads/{cpb}")])?;
            if &tip != rec {
                return Err(from_key(
                    "git.merge.no_receipt",
                    &[
                        ("branch", &cpb),
                        ("closed", short(rec)),
                        ("tip", short(&tip)),
                    ],
                ));
            }
        }
        if let Some(n) = note.get(&r.name) {
            if let (Some(c), Some(by)) = (&n.commit, &n.by) {
                if by != &me && !gitx::is_ancestor(&r.path, c, &cpb) {
                    return Err(from_key(
                        "git.merge.main_ahead",
                        &[
                            ("repo", &r.name),
                            ("main", main),
                            ("by", by),
                            ("checkpoint", k),
                        ],
                    ));
                }
            }
        }
    }
    let mut done = Vec::new();
    for r in &ordered {
        let main = r.branch.clone();
        if !gitx::is_ancestor(&r.path, &cpb, &main) {
            let out = gitx::run(
                &r.path,
                &[
                    "merge",
                    "--no-ff",
                    "--no-edit",
                    "-m",
                    &strings::t(
                        "sweep_core.run_branches.merge_onto_main.1",
                        &[("k", &k.to_string()), ("title", &title.to_string())],
                    ),
                    &cpb,
                ],
                &[],
            )?;
            if !out.ok {
                let _ = gitx::run(&r.path, &["merge", "--abort"], &[]);
                return Err(from_key(
                    "git.merge.git_refused",
                    &[
                        ("checkpoint", k),
                        ("main", &main),
                        ("repo", &r.name),
                        ("why", out.stderr.lines().next().unwrap_or("")),
                    ],
                ));
            }
        }
        // Remember the commit the engine put on the main branch, under the lock already held.
        let tip = gitx::must(&r.path, &["rev-parse", &main])?;
        events::set_commits(p, &[(r.name.clone(), tip.clone())])?;
        done.push(MergeDone {
            repo: r.name.clone(),
            tip,
        });
    }
    Ok((done, locks))
}
