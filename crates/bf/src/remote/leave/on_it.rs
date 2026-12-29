//! The way of a clone whose state branch has something that no sync may send, while that branch is checked out or is to be:
//! a file that is changed, or a commit with a file that is not the factory's. The next sync sends every commit of the state
//! branch or stops over it, so such a commit goes to a branch of its own first, and what the factory owns in it comes back.

use super::{
    commit_files, commits, free_name, in_short, is_private, only_staged, track, way, Carried,
    Steps, Way,
};
use crate::refusal::R;
use crate::remote::{shown_name, Factory, Upstream};
use crate::strings::t;
use std::collections::BTreeSet;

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
        let (_, work) = only_staged(f, files)?;
        if work.is_empty() {
            let staged = commit_files(f, &mut steps, &[], files)?;
            left.splice(0..0, staged);
        } else {
            let name = free_name(f, "HEAD", None)?;
            steps.add("leave.command.keep", &[("name", &name)]);
            let staged = commit_files(f, &mut steps, &[], files)?;
            let aside = steps.says("leave.files_aside", &[("name", &name)]);
            left.splice(0..0, [Some(aside), staged].into_iter().flatten());
        }
        track(f, &mut steps, Some(self.up), false)?;
        if !work.is_empty() || steps.all.is_empty() {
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

/// Whether a sync pushes to the main branch of a repository that holds the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::remote) enum Main {
    /// The configuration names it.
    Named,
    /// The remote names it as its first branch.
    First,
    /// Somebody named the branch for the state. It can be the one of a session, with its code.
    Picked,
    No,
    /// It does when the branch is the first one of the remote now, which was not asked.
    Unasked,
}

/// For a "no" about something else: the commits of the state branch with a file that `is_product`, which the next sync sends
/// with the rest or, on the way `to_main`, stops over, and the command that keeps them back. It changes no file. `said` is what the "no" says
/// already. `unfinished`: a merge or a rebase is not over, so nothing says yet what the branch will hold, and there is no
/// command. None when there are no such commits, when the "no" itself leads past them, and when the remote's branch is not known here: no command goes back to it then.
pub(in crate::remote) fn still_go(
    f: &Factory,
    (branch, up): (&str, &Upstream),
    is_product: &dyn Fn(&str) -> bool,
    said: &str,
    (unfinished, to_main): (bool, Main),
) -> R<Option<String>> {
    let local = format!("refs/heads/{branch}");
    let there = f.commit_of(&up.tracking)?;
    let (Some(there), Some(here)) = (there, f.commit_of(&local)?) else {
        return Ok(None);
    };
    let base = f.git(&["merge-base", &here, &there])?;
    let short = f.must(&["rev-parse", "--short", &here])?;
    if !base.ok || said.contains(&t("leave.kept_name", &[("commit", &short)])) {
        return Ok(None);
    }
    let named = with_a_product_file(f, (Some(&there), &base.stdout), &here, is_product)?;
    if named.is_empty() {
        return Ok(None);
    }
    let steps = Steps::new(f, branch);
    let commits = in_short(&named.commits.join("\n"))?;
    if unfinished {
        let of = [("commits", &*commits)];
        let key = match to_main {
            Main::Named | Main::First | Main::Picked => "leave.still_go.stops.unfinished",
            Main::No => "leave.still_go.unfinished",
            Main::Unasked => "leave.still_go.unasked.unfinished",
        };
        return Ok(Some(steps.says(key, &of)));
    }
    let (name, command) = keep_back(f, branch, &here, &base.stdout)?;
    let of = [
        ("commits", &*commits),
        ("command", &command),
        ("name", &name),
    ];
    let key = match to_main {
        Main::Named | Main::First | Main::Picked => "leave.still_go.stops",
        Main::No => "leave.still_go",
        Main::Unasked => "leave.still_go.unasked",
    };
    Ok(Some(steps.says(key, &of)))
}

/// The command that keeps the commits of the branch up to `here` on a branch of their own, whose name comes first, and takes
/// them back to `base`. It changes no file, and does nothing when another branch is checked out then.
pub(in crate::remote) fn keep_back(
    f: &Factory,
    branch: &str,
    here: &str,
    base: &str,
) -> R<(String, String)> {
    let mut steps = Steps::new(f, branch);
    let name = free_name(f, here, None)?;
    let on = shown_name(&format!("refs/heads/{branch}"));
    steps.add("leave.command.still_on", &[("ref", &on), ("commit", base)]);
    steps.add("leave.command.mark", &[("name", &name)]);
    steps.add("leave.command.take_back", &[("commit", base)]);
    Ok((name, steps.all.join(" && ")))
}

/// Commits with a product file.
#[derive(Default)]
pub(in crate::remote) struct Product {
    /// Each with its short hash and its subject, the newest first.
    pub commits: Vec<String>,
    /// The product files they bring or drop.
    pub files: BTreeSet<String>,
}

impl Product {
    pub fn is_empty(&self) -> bool {
        self.commits.is_empty()
    }
}

/// The commits of `to` that `there` lacks, or all of them, and that bring a file which `is_product`, the newest first.
/// Of a merge only what differs from each of its sides counts: the rest came with them. After those stand the merges that
/// dropped such a file of the remote's: it differs from `base`, the last commit that both have, and none of them changed it.
pub(in crate::remote) fn with_a_product_file(
    f: &Factory,
    (there, base): (Option<&str>, &str),
    to: &str,
    is_product: &dyn Fn(&str) -> bool,
) -> R<Product> {
    // One call of git for all the commits, each with those of its files that are not the factory's.
    let look = |merges: &[&str]| -> R<Vec<(String, Vec<String>)>> {
        let words = ["-c", "log.showRoot=true", "log"];
        let names = [
            "--name-only",
            "-z",
            "--no-renames",
            "--ignore-submodules=none",
            "--format=%x01%h %s%x02",
        ];
        let not = there.map(|there| ["--not", there]);
        let not = not.as_ref().map_or(&[][..], |not| &not[..]);
        let all = f.must(&[&words, merges, &names, &[to], not, &["--"]].concat())?;
        let one = |entry: &str| {
            let (commit, files) = entry.split_once('\u{2}')?;
            let files = files.split('\0').map(|x| x.trim_start_matches('\n'));
            let files = files.filter(|path| !path.is_empty() && is_product(path));
            Some((commit.to_string(), files.map(str::to_string).collect()))
        };
        Ok(all.split('\u{1}').filter_map(one).collect())
    };
    let mut all = look(&["-c"])?;
    all.retain(|(_, files)| !files.is_empty());
    let mut dropped = f.list(&[
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--ignore-submodules=none",
        base,
        to,
    ])?;
    let known: BTreeSet<&String> = all.iter().flat_map(|(_, files)| files).collect();
    dropped.retain(|path| is_product(path) && !known.contains(path));
    let mut out = Product::default();
    if !dropped.is_empty() {
        for (commit, files) in look(&["-m", "--merges"])? {
            let is_named = all.iter().any(|(named, _)| *named == commit);
            if !is_named && files.iter().any(|path| dropped.contains(path)) {
                out.commits.push(commit);
            }
        }
    }
    out.files.extend(dropped);
    let mut commits = Vec::new();
    for (commit, files) in all {
        commits.push(commit);
        out.files.extend(files);
    }
    out.commits.splice(0..0, commits);
    Ok(out)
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
