//! Where the main checkout of a repository is, read from git's own files with no git process, so that a hook stays fast.
//!
//! The `.git` of a folder is a file in three cases. In a linked worktree it leads to a git folder that names the common
//! folder of the repository. In a submodule it leads into the `modules` of the repository around it. After
//! `git init --separate-git-dir` it leads to the git folder of a main checkout, which lies elsewhere.

use super::git_dir_of;
use std::fs;
use std::path::{Path, PathBuf};

/// Whether `dir`, whose `.git` is a file, is a main checkout whose git folder lies elsewhere. A file that leads to no git
/// folder, as in a worktree that was pruned, says nothing.
pub(super) fn has_git_elsewhere(dir: &Path) -> bool {
    let Some(git) = git_dir_of(dir).and_then(|git| fs::canonicalize(git).ok()) else {
        return false;
    };
    if !git.join("HEAD").is_file() || git.join("commondir").exists() {
        return false;
    }
    let around = dir.ancestors().skip(1).find_map(git_dir_of);
    let modules = around.and_then(|around| fs::canonicalize(around.join("modules")).ok());
    !modules.is_some_and(|modules| git.starts_with(modules))
}

/// The common folder of the repository, for the git folder of a linked worktree.
fn common_of(gitdir: &Path) -> Option<PathBuf> {
    let common = fs::read_to_string(gitdir.join("commondir")).ok()?;
    fs::canonicalize(gitdir.join(common.trim())).ok()
}

/// The value of a key of the section `core` in the settings of a repository.
fn core_setting(common: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(common.join("config")).ok()?;
    let mut in_core = false;
    let mut found = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_core = line.eq_ignore_ascii_case("[core]");
        } else if let Some((name, value)) = line.split_once('=').filter(|_| in_core) {
            if name.trim().eq_ignore_ascii_case(key) {
                found = Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    found
}

/// The main checkout of a linked worktree's git folder: the folder whose `.git` is the repository's common folder or leads
/// to it. It is looked for around the common folder and where `core.worktree` says. `None` for a git folder that is no
/// linked worktree's (a submodule has no common folder), and where neither place is one.
pub(crate) fn main_of_gitdir(gitdir: &Path) -> Option<PathBuf> {
    let common = common_of(gitdir)?;
    let leads_there = |dir: &PathBuf| {
        let git = git_dir_of(dir).and_then(|git| fs::canonicalize(git).ok());
        git.as_ref() == Some(&common)
    };
    let around = common.parent().map(Path::to_path_buf);
    around.filter(leads_there).or_else(|| {
        let named = common.join(core_setting(&common, "worktree")?);
        fs::canonicalize(named).ok().filter(leads_there)
    })
}

/// The common folder of the repository whose linked worktree `path` lies in, when that repository has a main checkout and
/// nothing says where it is. A bare repository has none, and what its worktrees hold is their own.
pub(super) fn lost_main(path: &Path) -> Option<PathBuf> {
    let top = path
        .ancestors()
        .find(|d| crate::missing::exists(d.join(".git")))?;
    if !crate::missing::is_file(top.join(".git")) {
        return None;
    }
    let gitdir = git_dir_of(top)?;
    let common = common_of(&gitdir)?;
    let has_main = core_setting(&common, "bare").is_some_and(|v| v.eq_ignore_ascii_case("false"));
    (has_main && main_of_gitdir(&gitdir).is_none()).then_some(common)
}
