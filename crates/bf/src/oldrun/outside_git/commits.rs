//! Approved files that are committed, but only where a clean-up takes the commit away: on a branch that is not merged,
//! in a worktree on no branch, in a clone, or in the stash of a clone.

use super::names::{parts, Among, LastFolder, Mentions, Parts, Sought};
use super::{git, git_whole, LARGEST_MOCKUP, THREADS};
use crate::around::worktrees::{parse_porcelain, Worktree};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

/// The start of an answer of git that names no commit.
const NO_COMMIT: &str = "0000000";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Place {
    /// A worktree on no branch: with the worktree goes the commit.
    Detached {
        copy: String,
    },
    Branch {
        repo: String,
        branch: String,
    },
    Clone {
        copy: String,
        branch: String,
    },
    Stash {
        copy: String,
    },
}

/// A file, or a folder that a record names, and every place that has it in a commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Committed {
    pub path: String,
    pub files: usize,
    pub mockup: bool,
    pub by: BTreeSet<String>,
    pub places: BTreeSet<Place>,
}

/// How many other files a place has in a commit and no main branch has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unnamed {
    #[serde(flatten)]
    pub place: Place,
    pub files: usize,
}

/// What the commits hold.
#[derive(Default)]
pub(super) struct Said {
    pub named: Vec<Committed>,
    pub unnamed: Vec<Unnamed>,
    /// Where git could not tell.
    pub not_read: Vec<String>,
}

/// What the main branches have.
pub(super) struct OfMain {
    pub commits: HashSet<String>,
    /// The hashes of the files in their last commits.
    pub contents: HashSet<String>,
}

/// One commit to look into.
pub(super) struct Tip {
    /// Where git is asked.
    dir: PathBuf,
    commit: String,
    /// A commit of a submodule: what its own remote has is kept there.
    submodule: bool,
    place: Place,
}

impl Tip {
    /// The commit, when it is the last one of a branch of the project.
    pub(super) fn of_branch(&self) -> Option<&String> {
        matches!(self.place, Place::Branch { .. }).then_some(&self.commit)
    }

    /// Whether one of these is this very commit. A branch that only contains it can have lost the file since.
    pub(super) fn is_one_of(&self, commits: &HashSet<String>) -> bool {
        commits.contains(&self.commit)
    }
}

fn words(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The main branch of the remote that goes with this one.
pub(super) fn of_remote(main: &str) -> Option<String> {
    let branch = main.strip_prefix("refs/heads/")?;
    Some(["refs/remotes/origin/", branch].concat())
}

/// The branches that a remote is known to have, by their commits. The name `HEAD` stands for another of them.
fn remote_branches(repo: &Path, more: &[&str]) -> Vec<(String, String, String)> {
    let format = "--format=%(objectname) %(refname) %(refname:short)";
    let args = [&["for-each-ref", "refs/remotes", format][..], more].concat();
    let said = git(repo, &args).unwrap_or_default();
    let of = said.lines().filter_map(|line| {
        let mut of = line.splitn(3, ' ').map(str::to_string);
        Some((of.next()?, of.next()?, of.next()?))
    });
    of.filter(|(_, whole, _)| !whole.ends_with("/HEAD"))
        .collect()
}

/// The commits of a repository of the project that are on no main branch. `main` is its main branch, or the last commit
/// where the project names none. A branch that only the remote has is one too: another machine pushed it, or the local
/// one is gone already.
pub(super) fn of_repo(repo: &Path, main: &str, worktrees: &[Worktree]) -> Vec<Tip> {
    let format = "--format=%(objectname) %(refname:short)";
    let not_merged = ["--no-merged=", main].concat();
    let branches = git(repo, &["for-each-ref", "refs/heads", &not_merged, format])
        .or_else(|| git(repo, &["for-each-ref", "refs/heads", format]));
    let mut found = Vec::new();
    for line in branches.iter().flat_map(|x| x.lines()) {
        let Some((commit, branch)) = line.split_once(' ') else {
            continue;
        };
        found.push((commit.to_string(), branch.to_string()));
    }
    let of_main = of_remote(main);
    let not_merged = git(repo, &["rev-parse", "--verify", "--quiet", main]).map(|_| not_merged);
    let more: Vec<&str> = not_merged.iter().map(String::as_str).collect();
    for (commit, whole, branch) in remote_branches(repo, &more) {
        let is_main = of_main.as_ref() == Some(&whole);
        if !is_main && !found.iter().any(|(there, _)| *there == commit) {
            found.push((commit, branch));
        }
    }
    let tip = |(commit, branch)| Tip {
        dir: repo.to_path_buf(),
        commit,
        submodule: false,
        place: Place::Branch {
            repo: words(repo),
            branch,
        },
    };
    let mut found: Vec<Tip> = found.into_iter().map(tip).collect();
    let mut alone = detached(repo, worktrees);
    alone.retain(|x| !found.iter().any(|there| there.commit == x.commit));
    found.extend(alone);
    found
}

/// The commits of the worktrees on no branch.
fn detached(repo: &Path, worktrees: &[Worktree]) -> Vec<Tip> {
    let mut found = Vec::new();
    for w in worktrees.iter().filter(|w| !w.bare && w.branch.is_empty()) {
        if w.head.is_empty() || w.head.starts_with(NO_COMMIT) {
            continue;
        }
        found.push(Tip {
            dir: repo.to_path_buf(),
            commit: w.head.clone(),
            submodule: false,
            place: Place::Detached {
                copy: words(&w.path),
            },
        });
    }
    found
}

/// The commits of a clone: its branches and tags, those it knows of its remote, the one it stands on, its stashes and
/// its worktrees on no branch, and where its other worktrees lie. The remote of a clone may be another copy that goes, so what it has counts as nothing. Of a submodule only
/// what no remote of it is known to have is looked at: its project keeps the rest.
pub(super) fn of_clone(copy: &Path, submodule: bool) -> (Vec<Tip>, Vec<PathBuf>) {
    let mut at: BTreeMap<String, Place> = BTreeMap::new();
    let format = "--format=%(objectname) %(refname:short)";
    let branches = git(copy, &["for-each-ref", "refs/heads", format]).unwrap_or_default();
    let name = |branch: &str| Place::Clone {
        copy: words(copy),
        branch: branch.into(),
    };
    for line in branches.lines() {
        if let Some((commit, branch)) = line.split_once(' ') {
            at.entry(commit.into()).or_insert_with(|| name(branch));
        }
    }
    if !submodule {
        for (commit, _, branch) in remote_branches(copy, &[]) {
            at.entry(commit).or_insert_with(|| name(&branch));
        }
    }
    let format =
        "--format=%(objecttype) %(objectname) %(*objecttype) %(*objectname) %(refname:short)";
    let tags = git(copy, &["for-each-ref", "refs/tags", format]).unwrap_or_default();
    for line in tags.lines() {
        // An annotated tag is an object of its own, and names its commit second.
        let of: Vec<&str> = line.splitn(5, ' ').collect();
        if let ["commit", commit, _, _, tag] | [_, _, "commit", commit, tag] = of[..] {
            at.entry(commit.into()).or_insert_with(|| name(tag));
        } else if let [_, _, "tag", _, tag] = of[..] {
            // A tag of a tag: git gives only the next one in the list.
            let commit = ["refs/tags/", tag, "^{commit}"].concat();
            if let Some(commit) = git(copy, &["rev-parse", "--verify", "--quiet", &commit]) {
                at.entry(commit).or_insert_with(|| name(tag));
            }
        }
    }
    if let Some(head) = git(copy, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        at.entry(head).or_insert_with(|| name("HEAD"));
    }
    // A stash is a commit whose further parents are the index and the untracked files.
    let stashes = git(copy, &["log", "-g", "--format=%H %P", "refs/stash", "--"]);
    for line in stashes.iter().flat_map(|x| x.lines()) {
        let mut commits = line.split(' ');
        let own = commits.next();
        for commit in own.into_iter().chain(commits.skip(1)) {
            let place = Place::Stash { copy: words(copy) };
            at.entry(commit.into()).or_insert(place);
        }
    }
    // Git is asked for a submodule only: a clone can have thousands of tags.
    let on_a_remote = |commit: &str| {
        let new = git(copy, &["rev-list", "-1", commit, "--not", "--remotes"]);
        new.is_some_and(|x| x.is_empty())
    };
    let kept = |commit: &str| submodule && on_a_remote(commit);
    let listing = git(copy, &["worktree", "list", "--porcelain"]).unwrap_or_default();
    let mut worktrees = parse_porcelain(&listing);
    // The first is the clone itself.
    worktrees.drain(..worktrees.len().min(1));
    let own = at.into_iter().filter(|(commit, _)| !kept(commit));
    let mut tips: Vec<Tip> = own
        .map(|(commit, place)| Tip {
            dir: copy.to_path_buf(),
            submodule,
            commit,
            place,
        })
        .collect();
    tips.extend(detached(copy, &worktrees));
    let places = worktrees.into_iter().filter(|w| !w.bare);
    (tips, places.map(|w| w.path).collect())
}

/// The newest commit below this one that a main branch of the project has. A clone may lack what came to that branch
/// later, so it cannot be asked for the branch by name, and for many branches this is the quickest way too.
fn left_main_at(tip: &Tip, on_main: &HashSet<String>) -> Option<String> {
    let mut found = None;
    let _ = crate::gitx::stream(&tip.dir, &["rev-list", &tip.commit], String::new(), |out| {
        for line in out.lines() {
            let line = line?;
            if on_main.contains(&line) {
                found = Some(line);
                break;
            }
        }
        Ok(())
    });
    found
}

/// What git prints of the files that a commit has and the point where it left a main branch has not.
fn since_main(tip: &Tip, on_main: &HashSet<String>) -> Option<String> {
    let base = match tip.submodule {
        true => ["refs/remotes/origin/HEAD", "refs/remotes/origin/main"]
            .iter()
            .find_map(|main| git(&tip.dir, &["merge-base", main, &tip.commit])),
        false => left_main_at(tip, on_main),
    }?;
    let how = ["diff-tree", "-r", "-z", "--no-renames", "--diff-filter=AMT"];
    git_whole(&tip.dir, &[&how[..], &[&base, &tip.commit]].concat())
}

/// The files that this commit has and no main branch had with this content when it left it: path and hash. Nothing
/// when git cannot tell.
fn files(tip: &Tip, on_main: &HashSet<String>) -> Option<Vec<(String, String)>> {
    // A submodule stands in a tree as a commit of another repository.
    const SUBMODULE: &str = "160000";
    let mut out = Vec::new();
    let mut take = |mode: &str, hash: &str, path: &str| {
        if mode != SUBMODULE {
            out.push((path.to_string(), hash.to_string()));
        }
    };
    if let Some(said) = since_main(tip, on_main) {
        let mut said = said.split('\0');
        while let (Some(of), Some(path)) = (said.next(), said.next()) {
            let of: Vec<&str> = of.split(' ').collect();
            if let [_, mode, _, hash, _] = of[..] {
                take(mode, hash, path);
            }
        }
    } else {
        let said = git_whole(&tip.dir, &["ls-tree", "-r", "-z", &tip.commit])?;
        for (of, path) in said.split('\0').filter_map(|x| x.split_once('\t')) {
            let of: Vec<&str> = of.split(' ').collect();
            if let [mode, _, hash] = of[..] {
                take(mode, hash, path);
            }
        }
    }
    Some(out)
}

/// Which of these contents are attached mockups: the hash git gives each, with the run of the mockup. Whether git gave
/// every content stands beside it.
fn mockups(
    dir: &Path,
    hashes: &BTreeSet<&String>,
    sought: &Sought,
) -> (HashMap<String, String>, bool) {
    let mut found = HashMap::new();
    let mut read = 0;
    if sought.mockups.is_empty() || hashes.is_empty() {
        return (found, true);
    }
    let input = hashes.iter().map(|x| [x, "\n"].concat()).collect();
    let _ = crate::gitx::stream(dir, &["cat-file", "--batch"], input, |out| {
        for _ in 0..hashes.len() {
            // `<hash> blob <size>`, the content, and an end of line.
            let mut head = String::new();
            out.read_line(&mut head)?;
            let of: Vec<&str> = head.trim_end().split(' ').collect();
            let [hash, "blob", size] = of[..] else {
                continue;
            };
            let size: u64 = size.parse().map_err(std::io::Error::other)?;
            let mut content = out.take(size + 1);
            if size <= LARGEST_MOCKUP {
                let mut bytes = Vec::new();
                content.read_to_end(&mut bytes)?;
                bytes.pop();
                if let Some(run) = sought.mockups.get(&crate::util::sha256_hex(&bytes)) {
                    found.insert(hash.to_string(), run.clone());
                }
            } else {
                std::io::copy(&mut content, &mut std::io::sink())?;
            }
            read += 1;
        }
        Ok(())
    });
    (found, read == hashes.len())
}

struct Found {
    path: String,
    hash: String,
    folder: Option<String>,
    mockup: bool,
    by: BTreeSet<String>,
}

/// What one commit holds.
struct Inside {
    found: Vec<Found>,
    /// The hashes of the other files.
    rest: Vec<String>,
    whole: bool,
}

fn look_into(tip: &Tip, sought: &Sought, names: &Mentions<'_>, main: &OfMain) -> Option<Inside> {
    let mut files = files(tip, &main.commits)?;
    files.retain(|(_, hash)| !main.contents.contains(hash));
    // A snapshot that somebody committed under a name of another kind is not looked for.
    let json = files.iter().filter(|(path, _)| path.ends_with(".json"));
    let (mockups, whole) = mockups(&tip.dir, &json.map(|(_, hash)| hash).collect(), sought);
    let above = parts(&tip.dir.to_string_lossy());
    let mut inside = Inside {
        found: Vec::new(),
        rest: Vec::new(),
        whole,
    };
    let mut last = LastFolder::default();
    for (path, hash) in files {
        let parts = parts(&path);
        let at: Parts = above.iter().chain(&parts).cloned().collect();
        let mockup = mockups.get(&hash);
        let mut by = names.of_file(&at, &parts, Among::Commits);
        by.extend(mockup.cloned());
        let mut folder = None;
        if by.is_empty() {
            let Some((n, who)) = last.ask(names, &at, &parts) else {
                inside.rest.push(hash);
                continue;
            };
            by = who;
            let of: Vec<&str> = path.split('/').take(n).collect();
            folder = Some([&of.join("/"), "/"].concat());
        }
        inside.found.push(Found {
            mockup: mockup.is_some(),
            path,
            hash,
            folder,
            by,
        });
    }
    Some(inside)
}

/// Look into every commit. One file that several places have is one line.
pub(super) fn look(tips: &[Tip], sought: &Sought, names: &Mentions<'_>, main: &OfMain) -> Said {
    let share = tips.len().div_ceil(THREADS).max(1);
    let looked: Vec<Option<Inside>> = std::thread::scope(|s| {
        let work: Vec<_> = tips
            .chunks(share)
            .map(|some| {
                let one = move |x| look_into(x, sought, names, main);
                let all = move || some.iter().map(one).collect::<Vec<_>>();
                (some.len(), s.spawn(all))
            })
            .collect();
        let end = |(n, w): (usize, std::thread::ScopedJoinHandle<'_, Vec<_>>)| match w.join() {
            Ok(all) => all,
            Err(_) => std::iter::repeat_with(|| None).take(n).collect(),
        };
        work.into_iter().flat_map(end).collect()
    });
    let mut found: BTreeMap<(String, String), Committed> = BTreeMap::new();
    let mut counted = HashSet::new();
    let mut said = Said::default();
    let is_branch = |tip: &Tip| matches!(tip.place, Place::Branch { .. });
    // What a branch of the project has does not go with a clone or a worktree. The branch counts it.
    let of_branches = tips.iter().zip(&looked).filter(|(tip, _)| is_branch(tip));
    let on_branches: HashSet<String> = of_branches
        .filter_map(|(_, x)| x.as_ref())
        .flat_map(|x| x.rest.iter().cloned())
        .collect();
    // The branches of one clone are one line: whoever takes the clone away takes all of them.
    let mut clones: BTreeMap<String, (Vec<String>, HashSet<String>)> = BTreeMap::new();
    for (tip, inside) in tips.iter().zip(looked) {
        if !inside.as_ref().is_some_and(|x| x.whole) {
            said.not_read.push(tip.dir.to_string_lossy().into_owned());
        }
        let Some(Inside {
            found: files, rest, ..
        }) = inside
        else {
            continue;
        };
        let own = |hash: &String| is_branch(tip) || !on_branches.contains(hash);
        let own: Vec<String> = rest.into_iter().filter(own).collect();
        match &tip.place {
            _ if own.is_empty() => {}
            Place::Clone { copy, branch } => {
                let of = clones.entry(copy.clone()).or_default();
                of.0.push(branch.clone());
                of.1.extend(own);
            }
            place => said.unnamed.push(Unnamed {
                place: place.clone(),
                files: own.len(),
            }),
        }
        for x in files {
            let key = match &x.folder {
                Some(folder) => (folder.clone(), String::new()),
                None => (x.path.clone(), x.hash.clone()),
            };
            let row = found.entry(key).or_insert_with_key(|(path, _)| Committed {
                path: path.clone(),
                files: 0,
                mockup: x.mockup,
                by: BTreeSet::new(),
                places: BTreeSet::new(),
            });
            row.files += usize::from(counted.insert((x.path, x.hash)));
            row.by.extend(x.by);
            row.places.insert(tip.place.clone());
        }
    }
    let clones = clones.into_iter().map(|(copy, (branches, files))| Unnamed {
        place: Place::Clone {
            copy,
            branch: super::some_of(&branches, branches.len()),
        },
        files: files.len(),
    });
    said.unnamed.extend(clones);
    said.named = found.into_values().collect();
    said
}
