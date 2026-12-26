//! The branch that a job names, held against the commit that a check ran on. A run in another checkout can end well on
//! code that the job never touched, so a hand-back asks which commit it was.

use crate::around::pulse::words;
pub use crate::facts::trunk::short;
use crate::gitx;
use crate::jobs::Head;
use crate::refusal::Fail;
use crate::state::duties::Ran;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util::shell_word;
use crate::verify::content;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A branch of the job in one repository, with the commit it stands at. None when no branch of that name is known here.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    branch: String,
    tip: Option<String>,
    /// The hash of that commit's files, taken as the one of a checkout is: the factory's own are left out. Or why it could
    /// not be made, and then no run counts: the commit alone does not say what a run was on.
    files: Result<String, String>,
    /// The commit of the fetched branch, when it and the local one hold other files and neither holds the other.
    parted: Option<String>,
}

fn unknown(branch: &str) -> Target {
    Target {
        branch: branch.to_string(),
        tip: None,
        files: Err(String::new()),
        parted: None,
    }
}

/// The branches that a job names, and the repositories.
pub struct JobBranch<'a> {
    p: &'a Project,
    branches: Vec<String>,
    repos: Vec<String>,
    /// The targets of each repository, read once: the lines and the steps of one hand-back speak of the same commit.
    seen: RefCell<BTreeMap<String, Vec<Target>>>,
}

/// The branches that a head line names. The first word is one, whatever follows it, and so is each word that stands alone
/// after a comma. Every other word is a remark: in `door from main` and in `door, main is the base` the branch is `door`,
/// and `main` holds the code from before the work. A first word that is no branch is known nowhere, and that is said.
pub(super) fn branches(line: Option<&String>) -> Vec<String> {
    let bare = |word: &str| {
        let word = word.trim_matches(|c: char| "`\"'.:()[]<>{}*".contains(c));
        let word = word.strip_prefix("refs/heads/").unwrap_or(word);
        let is_name = word.contains(char::is_alphanumeric);
        is_name.then(|| word.to_string())
    };
    let mut out: Vec<String> = Vec::new();
    for entry in line.into_iter().flat_map(|l| l.split([',', ';'])) {
        let mut words = entry.split_whitespace().filter_map(bare);
        let first = words.next();
        if out.is_empty() || words.next().is_none() {
            out.extend(first);
        }
    }
    out
}

/// The commits of a branch in a repository: its name there, the local one and the fetched one. None when neither is here.
pub(super) fn sides_of(dir: &Path, name: &str) -> Option<(String, Option<String>, Option<String>)> {
    let remote = gitx::remote_of(dir);
    let commit = |of: &str| {
        let of = [of, "^{commit}"].concat();
        let out = gitx::run(dir, &["rev-parse", "--verify", "-q", &of], &[]).ok()?;
        Some(out.stdout.trim().to_string()).filter(|id| out.ok && !id.is_empty())
    };
    let remote = remote.as_deref();
    let bare = remote.and_then(|r| name.strip_prefix(r)?.strip_prefix('/'));
    let mut names = [Some(name), bare].into_iter().flatten();
    names.find_map(|n| {
        let local = commit(&["refs/heads/", n].concat());
        let fetched = remote.and_then(|r| commit(&["refs/remotes", r, n].join("/")));
        (local.is_some() || fetched.is_some()).then(|| (n.to_string(), local, fetched))
    })
}

impl<'a> JobBranch<'a> {
    /// What the job says. The branch that a hand-back names is the worker's own word, and nothing is held against it.
    pub fn of(p: &'a Project, job: &Head) -> JobBranch<'a> {
        JobBranch {
            p,
            branches: branches(job.branch.as_ref()),
            repos: job
                .repositories
                .iter()
                .flat_map(|l| words(l))
                .map(str::to_string)
                .collect(),
            seen: RefCell::default(),
        }
    }

    /// A branch as it stands in a repository: the local one or the fetched one, whichever holds the other. A date says
    /// nothing of that. Where each has commits of its own, nobody can tell which is the work.
    fn known_in(&self, dir: &Path, name: &str) -> Option<Target> {
        let files =
            |tip: &str| content::tree_files_hash(dir, tip, self.p.workspace).map_err(words_of);
        let (n, local, fetched) = sides_of(dir, name)?;
        let holds = |a: &str, b: &str| gitx::is_ancestor(dir, b, a);
        let (tip, parted) = match (local, fetched) {
            (Some(l), Some(f)) if holds(&l, &f) => (l, None),
            (Some(l), Some(f)) if holds(&f, &l) => (f, None),
            (Some(l), Some(f)) => (l, Some(f)),
            (one, other) => (one.or(other)?, None),
        };
        let of_tip = files(&tip);
        Some(Target {
            branch: n.to_string(),
            parted: parted.filter(|f| of_tip.is_err() || files(f) != of_tip),
            files: of_tip,
            tip: Some(tip),
        })
    }

    /// What a run in a repository is held against. Empty when the job names no branch, or none of this repository.
    fn targets(&self, repo: &str) -> Vec<Target> {
        if self.branches.is_empty() {
            return Vec::new();
        }
        if let Some(known) = self.seen.borrow().get(repo) {
            return known.clone();
        }
        let found = self.look(repo);
        self.seen.borrow_mut().insert(repo.into(), found.clone());
        found
    }

    fn look(&self, repo: &str) -> Vec<Target> {
        let names = |name: &str| self.repos.iter().any(|r| r == name);
        if !names(repo) && self.p.repos.iter().any(|r| names(&r.name)) {
            return Vec::new();
        }
        let known = |name: &String| {
            let repos = self.p.repos.iter();
            let found = repos.filter_map(|r| Some((&r.name, self.known_in(&r.path, name)?)));
            found.collect::<Vec<_>>()
        };
        let mut here = Vec::new();
        for name in &self.branches {
            let found = known(name);
            let of_repo = found.iter().find(|(r, _)| *r == repo);
            here.extend(of_repo.map(|(_, target)| target.clone()));
            // One that is known nowhere may be the one of the work, so no other stands in for it.
            if found.is_empty() {
                here = Vec::new();
                here.push(unknown(name));
                return here;
            }
        }
        // The first one listed is the work, and a branch of another repository says nothing of the code of this one.
        here.truncate(1);
        if here.is_empty() {
            here.extend(self.branches.first().map(|b| unknown(b)));
        }
        here
    }

    /// What a line says of a run that nothing was held against, because the job leaves its repository out.
    pub fn note(&self, repo: &str) -> Option<String> {
        let branch = self.branches.first()?;
        let of = [("branch", branch.as_str()), ("repo", repo)];
        let is_out = self.targets(repo).is_empty();
        is_out.then(|| t("duties.proof.not_held", &of))
    }

    /// The commit of the job's branch that holds the files of a run.
    pub fn holder(&self, r: &Ran) -> Option<String> {
        let targets = self.targets(&r.repo);
        let holds = |t: &&Target| t.files.as_ref() == Ok(&r.content);
        targets.iter().find(holds)?.tip.clone()
    }

    /// Why a run is none of the job's branch, or nothing when it is one or there is nothing to hold it against.
    pub fn fault(&self, r: &Ran) -> Option<String> {
        let targets = self.targets(&r.repo);
        // The files decide: the commit may have been made after the run, of what it ran on.
        let is_met = |t: &Target| t.parted.is_none() && t.files.as_ref() == Ok(&r.content);
        if targets.iter().any(is_met) {
            return None;
        }
        let at = targets.iter().find(|t| t.tip.is_some());
        let of = at.or(targets.first())?;
        let tip = of.tip.as_deref().unwrap_or("");
        let key = match (r.commit.is_empty(), tip.is_empty()) {
            (_, true) => "duties.fault.branch_unknown",
            _ if of.parted.is_some() => "duties.fault.parted",
            _ if of.files.is_err() => "duties.fault.no_hash",
            (true, false) => "duties.fault.no_commit",
            _ if r.commit == tip => "duties.fault.uncommitted",
            (false, false) => "duties.fault.other_commit",
        };
        let values = [
            ("ran", short(&r.commit)),
            ("branch", &of.branch),
            ("wanted", short(tip)),
            ("other", short(of.parted.as_deref().unwrap_or(""))),
            ("repo", &r.repo),
            ("error", of.files.as_ref().err().map_or("", |e| e)),
        ];
        Some(t(key, &values))
    }

    /// The step that runs a command on the job's branch, for a caller who stands on other code. None when the caller
    /// stands on it, and when nothing says which commit that is.
    pub fn step(&self, repo: &str, run: &str) -> Option<String> {
        let targets = self.targets(repo);
        let main = &self.p.repo(repo).ok()?.path;
        let known = targets.iter().find_map(|t| Some((t, t.tip.as_deref()?)));
        let Some((target, tip)) = known else {
            let branch = &targets.first()?.branch;
            return Some(not_known_step(main, repo, branch));
        };
        if let Some(other) = &target.parted {
            let of = [
                ("branch", target.branch.as_str()),
                ("wanted", short(tip)),
                ("other", short(other)),
                ("repo", &word(main)),
            ];
            return Some(t("duties.how.parted", &of));
        }
        let files = match &target.files {
            Ok(files) => files,
            Err(_) => {
                let of = [
                    ("branch", target.branch.as_str()),
                    ("wanted", short(tip)),
                    ("repo", &word(main)),
                ];
                return Some(t("duties.how.no_hash", &of));
            }
        };
        let places = content::places_of(self.p, &[]).unwrap_or_default();
        let here = places.iter().find(|place| place.repo == repo);
        let here = here.map(|h| h.dir.clone());
        let stands = here.filter(|dir| content::head_commit(dir).is_ok_and(|c| c == tip));
        let is_here = stands.is_some();
        let there = stands.or_else(|| self.checkout_at(main, target, tip));
        // A run on changes that the branch lacks would not count either.
        let on_disk = there.as_ref().map(|dir| {
            let found = content::disk_hash(dir, self.p.workspace);
            (dir, found.map_err(words_of))
        });
        if let Some((dir, found)) = on_disk.filter(|(_, found)| found.as_ref() != Ok(files)) {
            let of = [("dir", word(dir)), ("run", run.to_string())];
            let of = of.each_ref().map(|(k, x)| (*k, x.as_str()));
            let status = t("duties.how.command.status", &of);
            let command = t("duties.how.command.there", &of);
            let (key, error) = match &found {
                Ok(_) => ("duties.how.commit_first", ""),
                Err(why) => ("duties.how.not_read", why.as_str()),
            };
            let values = [
                ("branch", target.branch.as_str()),
                ("status", &status),
                ("command", &command),
                ("error", error),
            ];
            return Some(t(key, &values));
        }
        if is_here {
            return None;
        }
        let (key, dir) = match there {
            Some(dir) => ("duties.how.command.there", dir),
            None => {
                let name = main.file_name().map(|n| n.to_string_lossy().into_owned());
                let name = [name.as_deref().unwrap_or(repo), short(tip)].join("-");
                // The engine finds a workspace only from inside its folder, and a repository may lie outside.
                let dir = match self.p.workspace {
                    true => self.p.root.join(name),
                    false => main.with_file_name(name),
                };
                ("duties.how.command.made", dir)
            }
        };
        let of = [
            ("repo", &*word(main)),
            ("dir", &word(&dir)),
            ("commit", short(tip)),
            ("run", run),
        ];
        let command = t(key, &of);
        let values = [
            ("branch", target.branch.as_str()),
            ("wanted", short(tip)),
            ("command", &command),
        ];
        Some(t("duties.how.run_there", &values))
    }

    /// A checkout that stands at the commit and from which the engine finds this project: the one of the branch first.
    fn checkout_at(&self, main: &Path, target: &Target, tip: &str) -> Option<PathBuf> {
        let listing = gitx::run(main, &["worktree", "list", "--porcelain"], &[]).ok()?;
        let mut trees = crate::around::worktrees::parse_porcelain(&listing.stdout);
        let same =
            |a: &Path, b: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok();
        trees.retain(|w| {
            let root = layout::project_root(&w.path);
            !w.bare && w.head == tip && root.is_some_and(|r| same(&r, &self.p.root))
        });
        trees.sort_by_key(|w| w.branch != target.branch);
        trees.into_iter().next().map(|w| w.path)
    }
}

fn words_of(f: Fail) -> String {
    match f {
        Fail::Refused(r) => r.because,
        Fail::Error(why) => why.trim().trim_end_matches('.').to_string(),
    }
}

fn word(path: &Path) -> String {
    shell_word(&path.display().to_string())
}

/// The way on when no branch of that name is known here: what a fetch brings, or a word of whoever wrote the job.
fn not_known_step(main: &Path, repo: &str, branch: &str) -> String {
    let fetch = gitx::remote_of(main).map(|remote| {
        let spec = format!("+{branch}:refs/remotes/{remote}/{branch}");
        let of = [
            ("repo", &*word(main)),
            ("remote", &shell_word(&remote)),
            ("spec", &shell_word(&spec)),
        ];
        t("duties.how.command.fetch", &of)
    });
    let values = [
        ("repo", repo),
        ("branch", branch),
        ("command", fetch.as_deref().unwrap_or("")),
    ];
    match fetch {
        Some(_) => t("duties.how.fetch_branch", &values),
        None => t("duties.how.no_branch", &values),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_its_branches_and_the_rest_is_a_remark() {
        let of = |line: &str| branches(Some(&line.to_string()));
        for line in [
            "door",
            "`door` from origin/main",
            "door, main is the base",
            "(door)",
            "[door]: x",
            "<door>;",
        ] {
            assert_eq!(of(line), ["door"], "{line}");
        }
        assert_eq!(of("refs/heads/a, b; c."), ["a", "b", "c"]);
        for none in ["-", "", "..."] {
            assert!(of(none).is_empty(), "{none}");
        }
        assert!(branches(None).is_empty());
    }
}
