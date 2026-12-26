//! Where a verified commit stands against the trunk: the branch that work lands on. A commit agrees with itself, so an old
//! one can be verified and approved, and only the trunk says that there is newer code.

use super::content::{tree_files_hash, Place};
use crate::flow::decide::{Content, RepoContent};
use crate::gitx;
use crate::state::way;
use crate::store::{Project, Repo};
use std::path::{Path, PathBuf};

/// How much of a commit's id a line shows.
const SHOWN: usize = 12;

/// The start of a commit's id, as the lines show it.
pub fn short(commit: &str) -> &str {
    commit.get(..SHOWN).unwrap_or(commit)
}

/// What the verified commit is to the trunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    /// The tip itself, or a commit that lacks only commits with the factory's own files. Also one with the files of the tip
    /// where git cannot say how the two stand.
    Trunk,
    /// The trunk goes on from this commit, and its files are other ones.
    Old,
    /// Ahead of the trunk or beside it.
    Beside,
    /// Git could not say it here.
    Unknown,
}

/// What the commit was compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    /// The local branch of the trunk's name.
    Local,
    /// The fetched one, because there is no local one that git can compare with.
    Fetched,
    /// The branch of the main checkout, because no branch of the trunk's name is here.
    Checkout,
    /// Nothing: there is neither a trunk nor a branch in the main checkout.
    Nothing,
}

/// A repository where something is to be said of the trunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub repo: String,
    pub commit: String,
    /// The branch its checkout is on; empty when it is on none.
    pub branch: String,
    /// The name of the trunk, whatever the commit was compared with.
    pub trunk: String,
    /// The commit it was compared with; empty when there was nothing.
    pub tip: String,
    pub with: With,
    pub is: Is,
    /// The fetched trunk, where it holds other code than the local one and commits that one lacks.
    pub fetched: Option<Fetched>,
    /// A fetched trunk stands beside the local one, and git could not compare the two.
    pub is_fetched_unknown: bool,
}

/// The fetched trunk beside a local one that lacks some of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub commit: String,
    /// The verified commit holds it, or has its files.
    pub is_held: bool,
}

fn commit_of(dir: &Path, name: &str) -> Option<String> {
    let name = [name, "^{commit}"].concat();
    let out = gitx::run(dir, &["rev-parse", "--verify", "-q", &name], &[]).ok()?;
    Some(out.stdout.trim().to_string()).filter(|id| out.ok && !id.is_empty())
}

/// The commits whose parents a shallow clone leaves out. None when that cannot be read.
fn cut_at(dir: &Path) -> Option<Vec<String>> {
    let out = gitx::run(dir, &["rev-parse", "--git-path", "shallow"], &[]).ok()?;
    let file = dir.join(Some(out.stdout.trim()).filter(|f| out.ok && !f.is_empty())?);
    match std::fs::read_to_string(file) {
        Ok(text) => Some(text.lines().map(|l| l.trim().to_string()).collect()),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then(Vec::new),
    }
}

/// Whether a commit holds another one. None when git cannot say: it failed, or the history is cut where the other one may
/// lie. A cut that the other commit holds too hides nothing, because no commit lies before itself.
fn holds(dir: &Path, commit: &str, other: &str) -> Option<bool> {
    let args = ["merge-base", "--is-ancestor", other, commit];
    let out = gitx::run(dir, &args, &[]).ok()?;
    if out.ok {
        return Some(true);
    }
    // A plain "no" of git comes without a word. An error has one.
    if !out.stderr.trim().is_empty() {
        return None;
    }
    let cut = cut_at(dir)?;
    if cut.is_empty() {
        return Some(false);
    }
    let without = ["^", other].concat();
    let out = gitx::run(dir, &["rev-list", commit, &without], &[]).ok()?;
    let is_cut = out.stdout.lines().any(|c| cut.iter().any(|at| at == c));
    (out.ok && !is_cut).then_some(false)
}

/// The fetched branch of a name: the one of the remote that counts here, else the one that all remotes with such a branch
/// agree on.
fn fetched_of(dir: &Path, name: &str) -> Option<String> {
    let of = |remote: &str| commit_of(dir, &["refs/remotes", remote, name].join("/"));
    if let Some(remote) = gitx::remote_of(dir) {
        return of(&remote);
    }
    let list = gitx::run(dir, &["remote"], &[]).ok()?.stdout;
    let mut found: Vec<String> = list.lines().filter_map(|r| of(r.trim())).collect();
    found.dedup();
    found.pop().filter(|_| found.is_empty())
}

/// A repository of a verified content.
struct Verified<'a> {
    dir: &'a Path,
    of: &'a RepoContent,
    whole: bool,
}

impl Verified<'_> {
    fn files(&self, commit: &str) -> Option<String> {
        tree_files_hash(self.dir, commit, self.whole).ok()
    }

    /// What the verified commit is to a trunk that stands at `tip`.
    fn is_to(&self, tip: &str) -> Is {
        if tip == self.of.commit {
            return Is::Trunk;
        }
        let is_before = holds(self.dir, tip, &self.of.commit);
        if is_before == Some(false) {
            return Is::Beside;
        }
        // The same files are the trunk's own, also where the history is cut between the two.
        match self.files(tip) {
            Some(files) if files == self.of.files_hash => Is::Trunk,
            Some(_) if is_before == Some(true) => Is::Old,
            _ => Is::Unknown,
        }
    }

    /// The fetched trunk where the local one lacks code of it. `Err` when git cannot say.
    fn beside(&self, local: &str, fetched: &str) -> Result<Option<Fetched>, ()> {
        let is_in_local = holds(self.dir, local, fetched);
        if is_in_local == Some(true) {
            return Ok(None);
        }
        let files = self.files(fetched).ok_or(())?;
        if files == self.files(local).ok_or(())? {
            return Ok(None);
        }
        // Only now does it matter that git could not say it.
        is_in_local.ok_or(())?;
        let has_files = files == self.of.files_hash;
        let is_held = has_files || holds(self.dir, &self.of.commit, fetched).ok_or(())?;
        let commit = fetched.to_string();
        Ok(Some(Fetched { commit, is_held }))
    }
}

/// Where the commit of one repository stands. None when it is the local trunk and there is nothing to say.
fn stand(p: &Project, r: &RepoContent, places: &[Place]) -> Option<Stand> {
    let repo = p.repo(&r.repo).ok()?;
    let dir = &repo.path;
    let named = way::section(p).and_then(|s| way::trunk(&s));
    let trunk = named.unwrap_or_else(|| repo.branch.clone());
    let v = Verified {
        dir,
        of: r,
        whole: p.workspace,
    };
    let local = commit_of(dir, &["refs/heads/", &trunk].concat());
    let fetched = fetched_of(dir, &trunk);
    let of_checkout = || gitx::current_branch(dir).and_then(|_| commit_of(dir, "HEAD"));
    let checkout = match (&local, &fetched) {
        (None, None) => of_checkout(),
        _ => None,
    };
    let tips = [
        (With::Local, &local),
        (With::Fetched, &fetched),
        (With::Checkout, &checkout),
    ];
    let tips = tips
        .into_iter()
        .filter_map(|(with, tip)| tip.clone().map(|tip| (with, v.is_to(&tip), tip)));
    let tips: Vec<(With, Is, String)> = tips.collect();
    let known = tips.iter().find(|(_, is, _)| *is != Is::Unknown);
    let nothing = (With::Nothing, Is::Unknown, String::new());
    let (with, is, tip) = known.or(tips.first()).cloned().unwrap_or(nothing);
    let beside = match (&with, &fetched) {
        (With::Local, Some(f)) if is != Is::Unknown => v.beside(&tip, f),
        _ => Ok(None),
    };
    let is_fetched_unknown = beside.is_err();
    let fetched = beside.unwrap_or_default();
    if with == With::Local && is == Is::Trunk && fetched.is_none() && !is_fetched_unknown {
        return None;
    }
    let place = places.iter().find(|place| place.repo == r.repo);
    let branch = place.and_then(|place| gitx::current_branch(&place.dir));
    Some(Stand {
        repo: r.repo.clone(),
        commit: r.commit.clone(),
        branch: branch.unwrap_or_default().trim().to_string(),
        trunk,
        tip,
        with,
        is,
        fetched,
        is_fetched_unknown,
    })
}

/// The repositories of a content of whose trunk something is to be said: all but those whose commit is the local trunk
/// while no fetched one holds other code. Commits with the factory's own files alone make no difference.
pub fn stands(p: &Project, content: &Content, places: &[Place]) -> Vec<Stand> {
    let repos = content.repos.iter();
    repos.filter_map(|r| stand(p, r, places)).collect()
}

/// A folder that stands at a commit of a repository, and whether it still has to be made.
pub fn checkout_of(repo: &Repo, commit: &str) -> (PathBuf, bool) {
    let listing = gitx::run(&repo.path, &["worktree", "list", "--porcelain"], &[]);
    let listing = listing.map(|o| o.stdout).unwrap_or_default();
    let trees = crate::project::worktrees::parse_porcelain(&listing);
    let mut there = trees.into_iter().filter(|w| !w.bare && w.head == commit);
    if let Some(w) = there.next() {
        return (w.path, false);
    }
    let name = repo.path.file_name().map(|n| n.to_string_lossy());
    let name = [name.as_deref().unwrap_or(&repo.name), short(commit)].join("-");
    (repo.path.with_file_name(name), true)
}
