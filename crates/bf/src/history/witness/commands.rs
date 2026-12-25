//! The commands that bring a version of a log back, or show it.

use super::asked::{from_top, Asked};
use super::{Cut, How};
use crate::project::factory::{behind_a_copy, shown_dir, shown_name, Factory};
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use std::path::Path;

pub(super) fn cut_of(f: &Factory, how: How, more: usize, commit: &str, name: &str) -> Cut {
    let commit = short(f, commit);
    let command = match how {
        How::Beside => show(f, &commit, name),
        _ => restore(f, &commit, name),
    };
    Cut {
        how,
        more,
        command,
        commit,
        given_up: Vec::new(),
    }
}

pub(super) fn short(f: &Factory, commit: &str) -> String {
    f.must(&["rev-parse", "--short", commit])
        .unwrap_or_else(|_| commit.to_string())
}

/// The command that brings the file back as `commit` holds it. The lines here that this version lacks are kept first.
pub(super) fn restore(f: &Factory, commit: &str, name: &str) -> String {
    let command = command_on(f, "rebuild.command.restore", commit, name);
    let held = f.blob(commit, name).ok().flatten();
    behind_a_copy(f, name, held.as_deref(), &command)
}

/// The commands that bring a version back here and at the remote. The commit for the remote is made on the remote's own
/// branch, in a working copy that goes again, so no commit of this clone goes along and nothing here is switched.
pub(super) fn back_at_the_remote(
    f: &Factory,
    asked: &Asked,
    commit: &str,
    name: &str,
) -> R<String> {
    let state = asked.state.as_deref().unwrap_or("");
    let to = state
        .strip_prefix("refs/remotes/")
        .and_then(|s| s.split_once('/'));
    let Some((remote, branch)) = to else {
        return Ok(restore(f, commit, name));
    };
    let common = f.must(&["rev-parse", "--git-common-dir"])?;
    let copy = f.top.join(common).join(format!("bf-back-{commit}"));
    let there = f.commit_of(state)?.unwrap_or_default();
    let of = [
        ("restore", restore(f, commit, name)),
        ("top", shown_dir(&f.top)),
        ("copy", shown_dir(&copy)),
        ("there", there),
        ("commit", commit.to_string()),
        ("name", shown_dir(name.as_ref())),
        ("remote", shown_name(remote)),
        ("branch", shown_name(branch)),
    ];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    let back = t("rebuild.command.back", &of);
    // One that a stopped try left behind is in the way.
    let back = match copy.exists() {
        true => [t("rebuild.command.back_again", &of), back].join(" && "),
        false => back,
    };
    // The file is looked at before the remote is touched too, so that a second run changes nothing there either.
    let held = f.blob(commit, name)?;
    Ok(behind_a_copy(f, name, held.as_deref(), &back))
}

/// The command that prints the file as `commit` holds it.
fn show(f: &Factory, commit: &str, name: &str) -> String {
    command_on(f, "rebuild.command.show", commit, name)
}

fn command_on(f: &Factory, key: &str, commit: &str, name: &str) -> String {
    let (top, name) = (shown_dir(&f.top), shown_dir(name.as_ref()));
    t(key, &[("top", &top), ("commit", commit), ("name", &name)])
}

/// The git command that brings the file back as `commit` holds it.
pub fn restore_command(p: &Project, commit: &str, path: &Path) -> String {
    let f = Factory::open(p).ok().flatten();
    f.and_then(|f| Some(restore(&f, commit, &from_top(&f, path)?)))
        .unwrap_or_default()
}

/// The commit the clone stands on, short.
pub fn commit_here(p: &Project) -> Option<String> {
    let f = Factory::open(p).ok().flatten()?;
    f.commit_of("HEAD").ok().flatten().map(|c| short(&f, &c))
}
