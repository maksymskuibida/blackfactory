//! A sync while no branch is checked out, as in a clone that a kept setup left behind. The state branch of this clone goes
//! forward to the commit that is checked out and is checked out there: no file changes by that, so nothing here can be in
//! the way of it. What follows is the sync of any clone on the state branch. When the branch could not go forward to that
//! commit, or the commit is not the remote's, it is a "no" with commands that lead to the branch: the engine moves no
//! branch back and drops no commit.

use super::Run;
use crate::refusal::{from_key, Fail, R};
use crate::remote::own::{Kind, Own};
use crate::remote::{apart, leave, shown_dir, shown_name, Factory, Upstream};
use crate::strings::t;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The "no" when the state branch cannot be used at the commit that is checked out, or none. What the remote has is as of
/// the last fetch.
pub(super) fn in_the_way(
    f: &Factory,
    own: &Own,
    up: &Upstream,
    state: &str,
    key: bool,
) -> R<Option<Fail>> {
    let top = shown_dir(&f.top);
    let there = up.short();
    let local = format!("refs/heads/{state}");
    let found = |key: &str, more: &[(&str, &str)], way: leave::Way| {
        let of = [("state", state), ("there", there)];
        let of: Vec<(&str, &str)> = of.into_iter().chain(more.iter().copied()).collect();
        let what = t(key, &of);
        let left = match way.left.is_empty() {
            true => String::new(),
            false => format!(" {}", way.left),
        };
        let of = [
            ("state", state),
            ("what", &what),
            ("left", &left),
            ("command", &way.command),
        ];
        Ok(Some(from_key("sync.refuse.no_branch", &of)))
    };
    let only = |command: String| leave::Way {
        command,
        left: String::new(),
    };
    // A machine without the key sends no log.
    let carried = |path: &str| own.kind(path).is_some_and(|kind| key || kind != Kind::Log);
    let Some(tip) = f.commit_of(&up.tracking)? else {
        let to = format!("+{}:{}", up.merge, up.tracking);
        let of = [
            ("top", top.as_str()),
            ("remote", &shown_name(&up.remote)),
            ("spec", &shown_name(&to)),
        ];
        let way = only(t("sync.no_branch.command.fetch", &of));
        return found("sync.no_branch.not_fetched", &[], way);
    };
    if let Some(copy) = copy_on(f, state)? {
        let dir = shown_dir(Path::new(&copy.dir));
        let is_there = Path::new(&copy.dir).is_dir();
        if is_there && copy.is_busy {
            let of = [("state", state), ("dir", &dir)];
            return Ok(Some(from_key("sync.refuse.branch_busy", &of)));
        }
        let (what, command) = match (is_there, copy.is_locked) {
            (true, _) => (
                "sync.no_branch.elsewhere_out",
                t("sync.no_branch.command.free", &[("dir", &dir)]),
            ),
            (false, false) => (
                "sync.no_branch.elsewhere_gone",
                t("sync.no_branch.command.prune", &[("top", &top)]),
            ),
            (false, true) => (
                "sync.no_branch.elsewhere_locked",
                t(
                    "sync.no_branch.command.unlock",
                    &[("top", &top), ("dir", &dir)],
                ),
            ),
        };
        return found(what, &[("dir", &copy.dir)], only(command));
    }
    let head = f.must(&["rev-parse", "HEAD"])?;
    let short = f.must(&["rev-parse", "--short", &head])?;
    let others = not_carried(f, own, &up.tracking)?;
    if !f.holds(&tip, &head)? {
        let commits = leave::commits(f, &tip, &head)?;
        let of = [("commit", short.as_str()), ("commits", &commits)];
        // The ordinary sync after it would stop at the other files here, and the lines of the logs with it.
        let here = f.commit_of(&local)?;
        let goes = others.is_empty() && leave::goes_along(f, here.as_deref(), &tip, &carried)?;
        let lines = match key && !goes {
            true => leave::for_the_lines(f, state, &tip)?,
            false => None,
        };
        let way = match lines {
            Some(way) => way,
            None if apart::leaves_code(f, up)? => {
                return Ok(Some(apart::keeps_code(f, up, &short)));
            }
            None => leave::way(f, state, Some(&carried))?,
        };
        return found("sync.no_branch.other_commit", &of, way);
    }
    if let Some(here) = f.commit_of(&local)? {
        if !f.holds(&head, &here)? {
            let commits = leave::commits(f, &head, &here)?;
            let of = [("commit", short.as_str()), ("commits", &commits)];
            let is_sent = f.holds(&tip, &here)?;
            let goes = is_sent || leave::only_carried(f, &tip, &here, &carried)?;
            // On the state branch the ordinary sync would stop at the other files here, and the lines of the logs with it.
            let stops = key && !others.is_empty() && !f.holds(&here, &tip)?;
            let way = if !goes || (is_sent && (stops || leave::is_blocked(f, &here)?)) {
                // With the name free, the next sync takes what is here from where the head is.
                leave::set_aside(f, state, &here, &tip)?
            } else {
                let lines = match key && !is_sent {
                    true => leave::for_the_lines(f, state, &tip)?,
                    false => None,
                };
                match lines {
                    Some(way) => way,
                    None => leave::way(f, state, Some(&carried))?,
                }
            };
            return found("sync.no_branch.ahead", &of, way);
        }
    }
    if !key && !others.is_empty() {
        if let Some(no) = leave::for_submodules(f, &others)? {
            return Ok(Some(no));
        }
        let way = leave::files_aside(f, state, &others)?;
        return found(
            "sync.no_branch.files",
            &[("files", &others.join(", "))],
            way,
        );
    }
    Ok(None)
}

/// Whether the head shares no commit with the state branch, `tip`. That one never goes to the commit of the head then, and only
/// the lines of the logs go, as from another branch.
pub(in crate::remote) fn is_apart(f: &Factory, tip: &str) -> R<bool> {
    match f.commit_of("HEAD")? {
        Some(head) => apart::are(f, &head, tip),
        None => Ok(false),
    }
}

/// The changes here that no sync carries and that stand in the way of what the remote brings: files that git tracks, and
/// files that would be written over. None while the head holds all that the remote has, because then nothing has to move.
pub(in crate::remote) fn not_carried(f: &Factory, own: &Own, there: &str) -> R<Vec<String>> {
    if f.holds("HEAD", there)? {
        return Ok(Vec::new());
    }
    let args = ["diff", "--name-only", "-z", "--no-renames", "HEAD"];
    let here: BTreeSet<String> = f.list(&args)?.into_iter().collect();
    let staged = f.list(&[&args[..1], &["--cached"], &args[1..]].concat())?;
    // A sync commits the factory's files as they are on the disk, so a change that only the index holds stays.
    let only_staged = |path: &String| staged.contains(path) && !here.contains(path);
    let new = leave::written_over(f, there)?;
    let all: BTreeSet<&String> = here.iter().chain(&staged).chain(&new).collect();
    let all = all.into_iter();
    let all = all.filter(|path| own.kind(path).is_none() || only_staged(path));
    Ok(all.cloned().collect())
}

/// The working copy that uses a branch.
pub(super) struct Copy {
    dir: String,
    /// A rebase or a bisect of the branch is under way there. The head is on no branch meanwhile.
    is_busy: bool,
    is_locked: bool,
}

/// The working copy that has the branch checked out, or that rebases or bisects it.
pub(super) fn copy_on(f: &Factory, state: &str) -> R<Option<Copy>> {
    let copies = f.must(&["worktree", "list", "--porcelain"])?;
    let on = ["refs/heads/", state].concat();
    for copy in copies.split("\n\n") {
        if copy.lines().any(|l| l.strip_prefix("branch ") == Some(&on)) {
            let dir = copy.lines().find_map(|l| l.strip_prefix("worktree "));
            return Ok(Some(Copy {
                dir: dir.unwrap_or_default().to_string(),
                is_busy: false,
                is_locked: copy
                    .lines()
                    .any(|l| l == "locked" || l.starts_with("locked ")),
            }));
        }
    }
    let common = f.must(&["rev-parse", "--git-common-dir"])?;
    let common = f.top.join(common);
    let mut all = vec![(common.clone(), f.top.display().to_string())];
    for entry in fs::read_dir(common.join("worktrees"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let git = entry.path();
        let dir = fs::read_to_string(git.join("gitdir")).unwrap_or_default();
        let dir = dir.trim();
        all.push((git, dir.strip_suffix("/.git").unwrap_or(dir).to_string()));
    }
    for (git, dir) in all {
        let marks = [
            "rebase-merge/head-name",
            "rebase-apply/head-name",
            "BISECT_START",
        ];
        let is_busy = marks.iter().any(|mark| {
            let name = fs::read_to_string(git.join(mark)).unwrap_or_default();
            name.trim().trim_start_matches("refs/heads/") == state
        });
        if is_busy {
            let is_locked = git.join("locked").exists();
            return Ok(Some(Copy {
                dir,
                is_busy,
                is_locked,
            }));
        }
    }
    Ok(None)
}

impl Run<'_, '_> {
    /// Without a branch: use the state branch where the head is, asked of the remote as it is now, or say what is in the way.
    /// False when files here stand in the way of what comes, on a machine with the key: only the lines of the logs go then.
    pub(super) fn attach(&mut self) -> R<bool> {
        let state = self.report.branch.clone();
        let _may = crate::gitx::may_fetch();
        let Some(tip) = self.fetch()? else {
            super::choose::guard_gone(&self.f, &self.up.remote, &state, &self.ask)?;
            let of = [("state", state.as_str()), ("remote", &self.up.remote)];
            return Err(from_key("sync.refuse.no_state_there", &of));
        };
        self.guard_moved(&tip)?;
        if self.key && is_apart(&self.f, &tip)? {
            return Ok(false);
        }
        if let Some(no) = in_the_way(&self.f, &self.own, &self.up, &state, self.key)? {
            return Err(no);
        }
        if self.key {
            self.report.blocked = not_carried(&self.f, &self.own, &self.up.tracking)?;
        }
        if !self.report.blocked.is_empty() {
            return Ok(false);
        }
        self.use_branch(&state)?;
        Ok(true)
    }

    /// Check the state branch out at the commit that is the head now. The branch only goes forward, and no file changes.
    pub(super) fn use_branch(&mut self, state: &str) -> R<()> {
        let local = format!("refs/heads/{state}");
        let head = self.f.must(&["rev-parse", "HEAD"])?;
        let was = self.f.commit_of(&local)?;
        let is_behind = match &was {
            Some(was) => self.f.holds(&head, was)?,
            None => true,
        };
        if !is_behind || copy_on(&self.f, state)?.is_some() {
            return Err(from_key("join.refuse.busy", &[]));
        }
        let note = t("sync.no_branch.note", &[("state", state)]);
        // git refuses when the branch is no longer where it was, or is there now.
        let old = was.unwrap_or_default();
        self.f
            .must(&["update-ref", "-m", &note, &local, &head, &old])?;
        // A commit that a session made meanwhile is not taken off the head.
        if self.f.must(&["rev-parse", "HEAD"])? != head {
            return Err(from_key("join.refuse.busy", &[]));
        }
        self.f
            .must(&["symbolic-ref", "-m", &note, "HEAD", &local])?;
        super::choose::track(&self.f, state, &self.up)?;
        self.report.used = Some(self.f.must(&["rev-parse", "--short", &head])?);
        Ok(())
    }
}
