//! The way of a clone whose state branch has something that no sync may send, while that branch is checked out or is to be:
//! a file that is changed, or a commit with a file that is not the factory's. The next sync sends every commit of the state
//! branch, so such a commit goes to a branch of its own first, and what the factory owns in it comes back.

use super::{commit_files, commits, free_name, is_private, track, way, Carried, Steps, Way};
use crate::refusal::R;
use crate::remote::{Factory, Upstream};

/// What the next sync of a branch sends, and where.
pub(in crate::remote) struct Sends<'a> {
    pub branch: &'a str,
    pub up: &'a Upstream,
    /// Whether a sync carries the file at a path.
    pub carried: Carried<'a>,
}

impl Sends<'_> {
    /// The branch is checked out: commands after which a sync sends none of these files, and no commit with another file
    /// than those it carries. They have the branch track the remote's, when it tracks nothing.
    pub fn without(&self, f: &Factory, files: &[String]) -> R<Way> {
        let mut steps = Steps::new(f, self.branch);
        let there = f.commit_of(&self.up.tracking)?;
        let mut left = Vec::new();
        if let Some(there) = &there {
            if is_private(f, there, "HEAD", self.carried)? {
                return self.without_commits(f, there);
            }
            if !f.holds(there, "HEAD")? {
                let of = [("commits", &*commits(f, there, "HEAD")?)];
                left.push(steps.says("leave.goes_too", &of));
            }
        }
        if !files.is_empty() {
            let name = free_name(f, "HEAD", None)?;
            steps.add("leave.command.keep", &[("name", &name)]);
            let staged = commit_files(f, &mut steps, &[], files)?;
            let aside = steps.says("leave.files_aside", &[("name", &name)]);
            left.splice(0..0, [Some(aside), staged].into_iter().flatten());
        }
        track(f, &mut steps, Some(self.up), false)?;
        if !files.is_empty() || steps.all.is_empty() {
            steps.add("leave.command.switch", &[]);
        }
        Ok(steps.way(left))
    }

    /// The branch has a commit that no sync may send: a branch of its own keeps the commits, and they go back here. Every file
    /// and what is staged stays, so the next sync commits what the factory owns.
    fn without_commits(&self, f: &Factory, there: &str) -> R<Way> {
        let mut steps = Steps::new(f, self.branch);
        let kept = kept_first(f, self.branch, Some(there), self.carried)?;
        let base = f.git(&["merge-base", "HEAD", there])?;
        // Two histories that share no commit are for the human to join, and no sync sends either before.
        let mut left = Vec::new();
        if base.ok {
            let commits = commits(f, there, "HEAD")?;
            steps.all.push(kept.command);
            steps.add("leave.command.take_back", &[("commit", &base.stdout)]);
            left.push(steps.says("leave.go_back", &[("commits", &commits)]));
            left.push(kept.left);
        }
        track(f, &mut steps, Some(self.up), false)?;
        if steps.all.is_empty() {
            steps.add("leave.command.switch", &[]);
        }
        Ok(steps.way(left))
    }
}

/// Before the commits that the remote lacks are taken back: a branch that keeps them when they hold more than files of the
/// factory. `there` is what the remote has, or nothing.
pub(in crate::remote) fn kept_first(
    f: &Factory,
    branch: &str,
    there: Option<&str>,
    carried: Carried,
) -> R<Way> {
    let is_kept = match there {
        Some(there) => is_private(f, there, "HEAD", carried)?,
        None => true,
    };
    if !is_kept {
        return Ok(Way::default());
    }
    let mut steps = Steps::new(f, branch);
    let name = free_name(f, "HEAD", None)?;
    steps.add("leave.command.mark", &[("name", &name)]);
    let left = steps.says("leave.taken_back", &[("name", &name)]);
    Ok(steps.way(vec![left]))
}

/// The branch here has lines of the logs beside commits that no sync may send: its lines go from a branch that stands on it,
/// and its commits do not.
pub fn lines_alone(f: &Factory, branch: &str, here: &str, there: &str) -> R<Way> {
    let first = way(f, branch, None)?;
    let mut steps = Steps::new(f, branch);
    let mut name = free_name(f, here, None)?;
    if first.command.contains(&name) {
        name = free_name(f, here, Some(&name))?;
    }
    steps.all.push(first.command);
    steps.add("leave.command.keep", &[("name", &name)]);
    let of = [("commits", &*commits(f, there, here)?)];
    let mut left = vec![first.left];
    left.retain(|said| !said.is_empty());
    left.push(steps.says("leave.for_the_lines", &[("name", &name)]));
    left.push(steps.says("leave.stays", &of));
    Ok(steps.way(left))
}
