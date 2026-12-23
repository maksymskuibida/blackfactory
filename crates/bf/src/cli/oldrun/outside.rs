//! What the human approved in old runs and a clean-up can lose, for the facts, the check and the cleanup list.

use super::super::cleanup_cmd;
use super::facts_of;
use crate::oldrun::facts::Facts;
use crate::oldrun::outside_git::{folders_of, look, Folder, OutsideGit, Sought};
use crate::statecache::Cx;
use std::path::Path;

/// Of every old run of the project. `folders` are those on the cleanup list.
pub(crate) fn outside_git(cx: &Cx, folders: &[Folder]) -> OutsideGit {
    let p = cx.project();
    let mut sought = Sought::default();
    let mut unread = Vec::new();
    let mut folders = folders.to_vec();
    for (run, log) in crate::oldrun::old_runs(&p.root) {
        let parts = run.split_once('/');
        let facts = parts.and_then(|(space, intent)| facts_of(cx, &run, space, intent, &log).ok());
        let Some(f) = facts else {
            unread.push(run);
            continue;
        };
        sought.add(&f, &log, &p.root);
        folders.extend(folders_of(&f));
    }
    let mut found = look(p, &sought, &folders);
    found.runs_not_read = unread;
    found
}

/// Of one run, in its own folders and in those on the cleanup lists.
pub(super) fn outside_git_of(cx: &mut Cx, f: &Facts, log: &Path) -> OutsideGit {
    let p = &cx.project().clone();
    let mut sought = Sought::default();
    sought.add(f, log, &p.root);
    let mut folders = folders_of(f);
    folders.extend(cleanup_cmd::listed_folders(cx));
    look(p, &sought, &folders)
}
