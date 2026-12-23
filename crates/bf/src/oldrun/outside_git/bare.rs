//! A repository with no working copy, such as a mirror. Its commits are read, and so is every file in its folder that
//! is not git's own, because a person can put one there.

use super::git;
use crate::around::worktrees::resolved;
use std::path::Path;

/// Whether the folder looks like one. A plain folder can look the same, so this alone says nothing about its files.
pub(super) fn looks(path: &Path) -> bool {
    let has = path.join("HEAD").is_file() && path.join("objects").is_dir();
    has && !path.join(".git").exists()
}

/// Whether git says that this very folder is one. A folder inside a repository is answered for that repository.
pub(super) fn says(path: &Path) -> bool {
    let args = ["rev-parse", "--is-bare-repository", "--absolute-git-dir"];
    let said = looks(path).then(|| git(path, &args)).flatten();
    said.is_some_and(|said| {
        let of = said.split_once('\n');
        of.is_some_and(|(bare, dir)| bare == "true" && resolved(dir.as_ref()) == resolved(path))
    })
}

/// Whether git made what has this path inside such a folder. The rest of `info` and `hooks` may be a person's.
pub(super) fn made_by_git(path: &Path) -> bool {
    let parts: Vec<_> = path.iter().filter_map(|x| x.to_str()).collect();
    match parts[..] {
        ["HEAD" | "config" | "description" | "packed-refs" | "index"] => true,
        ["FETCH_HEAD" | "ORIG_HEAD" | "shallow" | "gc.log"] => true,
        ["refs" | "logs" | "worktrees"] => true,
        ["objects", of] => of == "pack" || of == "info" || of.len() == 2,
        ["info", of] => of == "exclude" || of == "refs",
        ["hooks", of] => of.ends_with(".sample"),
        _ => false,
    }
}
