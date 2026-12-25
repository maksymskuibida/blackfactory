//! Whether a main branch holds what an old run landed. The old engine merged a unit into the branch of its
//! checkpoint, and the log says of a checkpoint only whether the engine itself merged it onward. So git is asked.

use super::facts::Unit;
use crate::gitx;
use crate::store::Repo;
use std::path::Path;

/// Say of each landed unit whether a main branch of its repository holds the commit its landing ended at. What the
/// log says stays where git does not know that commit.
pub fn fill(landed: &mut [Unit], repos: &[Repo]) {
    for repo in repos {
        let units = landed
            .iter_mut()
            .filter(|u| u.repo == repo.name || (u.repo.is_empty() && repos.len() == 1));
        let units: Vec<&mut Unit> = units.collect();
        if units.is_empty() || !whole(&repo.path) {
            continue;
        }
        let mains = mains(repo);
        if holding(&repo.path, &mains, None).is_none_or(|known| known.is_empty()) {
            continue;
        }
        for u in units {
            let commit = if u.tip.is_empty() { &u.merge } else { &u.tip };
            let Some(on) = holding(&repo.path, &mains, Some(commit)) else {
                continue;
            };
            (u.on_main, u.on_main_by) = if on.is_empty() {
                ("no".into(), "git".into())
            } else {
                ("yes".into(), on.join(", "))
            };
        }
    }
}

/// Whether git has the whole history here. In a shallow copy a commit can seem to be on no branch.
fn whole(dir: &Path) -> bool {
    gitx::must(dir, &["rev-parse", "--is-shallow-repository"]).is_ok_and(|x| x.trim() == "false")
}

/// The main branch of a repository, here and as its remote was last seen.
fn mains(repo: &Repo) -> Vec<String> {
    let mut names = vec![&repo.branch];
    if repo.configured != repo.branch {
        names.push(&repo.configured);
    }
    let remote = gitx::remote_of(&repo.path);
    let mut refs = Vec::new();
    for name in names.into_iter().filter(|n| !n.is_empty()) {
        refs.push(format!("refs/heads/{name}"));
        refs.extend(remote.iter().map(|r| format!("refs/remotes/{r}/{name}")));
    }
    refs
}

/// Those of `refs` that are there, or that hold `commit` when one is given. Nothing when git cannot say, as for a
/// commit it does not have.
fn holding(dir: &Path, refs: &[String], commit: Option<&str>) -> Option<Vec<String>> {
    let mut args = vec!["for-each-ref", "--format=%(refname:short)"];
    let contains = commit.map(|c| format!("--contains={c}"));
    if let Some(c) = commit {
        if c.len() < 7 || !c.chars().all(|x| x.is_ascii_hexdigit()) {
            return None;
        }
    }
    args.extend(contains.as_deref());
    args.extend(refs.iter().map(String::as_str));
    let said = gitx::must(dir, &args).ok()?;
    Some(said.lines().map(str::to_string).collect())
}
