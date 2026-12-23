//! What the human approved in an old run and no main branch holds, so that a clean-up can lose it: files that lie
//! uncommitted in a working copy or in a plain folder, and files that are committed only on a branch that is not merged,
//! in a worktree on no branch or in a clone. The branches of an old run are cleaned up with it, so a branch is no safe
//! place. This part reads and changes nothing.
//!
//! The old log holds the hash of an attached mockup, so such a file is found by its content. Every other file is only
//! named in the text of an approved record or of an answer, so it is found by its path. A file that a record speaks
//! of in other words is not found, and for that the number of all other uncommitted files stands beside the names.

mod commits;
mod names;

pub use commits::{Committed, Place, Unnamed};
pub use names::Sought;

use super::facts::{Facts, Unit};
use crate::around::worktrees::{self, resolved};
use crate::gitx::{self, How};
use crate::store::Project;
use crate::strings::t;
use commits::{OfMain, Tip};
use names::{parts, Among, LastFolder, Mentions, Parts};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

/// The largest snapshot of a mockup that the old engine took.
const LARGEST_MOCKUP: u64 = 8 * 1024 * 1024;
/// How many lines of names one working copy gets in the text. The data has all of them.
const LINES_OF_A_COPY: usize = 20;
/// How many places of one file, and how many other paths, one line names.
const NAMES_IN_A_LINE: usize = 5;
/// How many files of a plain folder are looked at.
const FILES_OF_A_FOLDER: usize = 200_000;
const THREADS: usize = 4;

/// How a file lies in a working copy that has not committed it, or in a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InGit {
    Untracked,
    /// Git is told to pass it over, so `git worktree remove` takes it away without a word.
    Ignored,
    /// It was added to the index and never committed.
    Added,
    /// It was committed, and its text here is a later one. A file in a merge that stopped is one too.
    Changed,
    /// It lies in a folder that is no working copy.
    NoRepository,
}

/// An approved file, or a folder that a record names, with how many such files lie in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named {
    /// Its path in the working copy. The path of a folder ends with a slash.
    pub path: String,
    pub files: usize,
    pub git: InGit,
    /// It has the content of an attached mockup.
    pub mockup: bool,
    /// The records and questions that name it, each with its run: `space/intent ID`.
    pub by: BTreeSet<String>,
}

/// A working copy that holds something it has not committed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopyOf {
    pub path: String,
    pub named: Vec<Named>,
    /// The other files that it has not committed. The ones git is told to pass over are not counted.
    pub others: usize,
    /// The files git is told to pass over that have a name an approved record gives without a folder.
    pub same_name: usize,
    /// The files that git is told to pass over, or that a build made, and that are not named.
    pub ignored: usize,
    /// The first of them.
    pub same_name_such_as: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct OutsideGit {
    pub copies: Vec<CopyOf>,
    pub committed: Vec<Committed>,
    /// The worktrees on no branch, clones and stashes that have other files in a commit.
    pub committed_others: Vec<Unnamed>,
    /// The worktrees that git lists and whose folder is not there. Somebody may have moved one by hand.
    pub missing: Vec<String>,
    /// The working copies that git could not read whole, so that nothing is sure of them.
    pub not_read: Vec<String>,
    /// Records whose text is gone here and in git, so that nobody knows which files they name.
    pub records_not_read: Vec<String>,
    /// The old runs whose facts cannot be had, so that nobody knows what they approved.
    pub runs_not_read: Vec<String>,
}

/// A folder, or a single file, that may go with a clean-up.
#[derive(Clone, Debug)]
pub struct Folder {
    pub path: PathBuf,
    /// It holds what a build made: many files, and few of a person.
    pub build: bool,
}

fn units(f: &Facts) -> impl Iterator<Item = &Unit> {
    let u = &f.units;
    u.landed
        .iter()
        .chain(&u.started_not_landed)
        .chain(&u.parked)
}

/// Where the units of a run were built. One of them may be a clone, which no list of worktrees names.
pub fn folders_of(f: &Facts) -> Vec<Folder> {
    let there = units(f).filter(|u| !u.path.is_empty() && !u.path_gone);
    let folder = |u: &Unit| Folder {
        path: PathBuf::from(&u.path),
        build: false,
    };
    there.map(folder).collect()
}

/// Mark each unit whose folder is not on this machine.
pub fn mark_gone(f: &mut Facts) {
    let u = &mut f.units;
    let lists = [&mut u.landed, &mut u.started_not_landed, &mut u.parked];
    for x in lists.into_iter().flatten() {
        x.path_gone = !x.path.is_empty() && !Path::new(&x.path).exists();
    }
}

/// How many units name a folder that is not here.
pub fn gone_line(f: &Facts) -> Option<String> {
    let n = units(f).filter(|u| u.path_gone).count();
    (n > 0).then(|| t("oldrun.facts.gone", &[("n", &n.to_string())]))
}

/// What git prints, or nothing when it fails.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = gitx::run_how(dir, args, How::default()).ok();
    out.filter(|o| o.ok).map(|o| o.stdout)
}

/// The same with the blank space at its ends.
fn git_whole(dir: &Path, args: &[&str]) -> Option<String> {
    let how = How {
        whole: true,
        ..How::default()
    };
    let out = gitx::run_how(dir, args, how).ok();
    out.filter(|o| o.ok).map(|o| o.stdout)
}

struct Loose {
    path: String,
    git: InGit,
    /// The index holds a text of it that the folder does not.
    two_texts: bool,
}

/// What one working copy or folder holds.
#[derive(Default)]
struct Listed {
    files: Vec<Loose>,
    /// Repositories of their own inside it, which git names and does not look into.
    nested: Vec<Look>,
    whole: bool,
}

/// How a folder is looked into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    Copy,
    Submodule,
    Plain,
    Build,
    /// One file that the list names on its own.
    File,
}

#[derive(Clone, Debug)]
struct Look {
    path: PathBuf,
    sort: Sort,
}

impl Look {
    fn copy(path: PathBuf) -> Look {
        let sort = Sort::Copy;
        Look { path, sort }
    }
}

/// Whether the folder is a repository of its own, or a worktree of one.
fn has_git(path: &Path) -> bool {
    let bare = path.join("HEAD").is_file() && path.join("objects").is_dir();
    bare || path.join(".git").exists()
}

fn list_copy(copy: &Path) -> Option<Listed> {
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=traditional",
        "--no-renames",
        "--ignore-submodules=all",
    ];
    let how = How {
        whole: true,
        ..How::default()
    };
    let out = gitx::run_how(copy, &args, how).ok().filter(|o| o.ok)?;
    let mut l = Listed {
        // Git says so when it could not open a folder, and ends well all the same.
        whole: out.stderr.is_empty(),
        ..Listed::default()
    };
    for entry in out.stdout.split('\0') {
        let (Some(state), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        let git = match state {
            "??" => InGit::Untracked,
            "!!" => InGit::Ignored,
            // Gone on both sides of a merge.
            "DD" => continue,
            "AA" => InGit::Changed,
            x if x.contains('U') => InGit::Changed,
            x if x.contains('A') => InGit::Added,
            x if x.contains(['M', 'T']) => InGit::Changed,
            // A file that is only gone: nothing of it lies here.
            _ => continue,
        };
        if path.ends_with('/') {
            l.nested.push(Look::copy(copy.join(path)));
        } else {
            let two_texts = matches!(state, "AM" | "AD" | "AT" | "MM" | "MD" | "MT");
            l.files.push(Loose {
                path: path.to_string(),
                git,
                two_texts,
            });
        }
    }
    let Some(index) = git_whole(copy, &["ls-files", "-s", "-v", "-z"]) else {
        l.whole = false;
        return Some(l);
    };
    let mut unseen = Vec::new();
    let mut hashes = HashSet::new();
    for (of, path) in index.split('\0').filter_map(|x| x.split_once('\t')) {
        let [tag, mode, hash, _] = of.split(' ').collect::<Vec<_>>()[..] else {
            continue;
        };
        let at = copy.join(path);
        if mode == "160000" {
            // A repository can stand in another one without a line in `.gitmodules`.
            if has_git(&at) {
                let sort = Sort::Submodule;
                l.nested.push(Look { path: at, sort });
            }
        } else if (tag == "S" || tag.starts_with(|c: char| c.is_lowercase())) && at.exists() {
            // Git was told not to look at this file, so its state says nothing of a change.
            unseen.push(path);
            hashes.insert(hash.to_string());
        }
    }
    let same = held_in_git(copy, &unseen, &hashes);
    unseen.retain(|x| !same.contains(*x) && !l.files.iter().any(|f| f.path == *x));
    l.files.extend(unseen.into_iter().map(|path| Loose {
        path: path.to_string(),
        git: InGit::Changed,
        two_texts: false,
    }));
    Some(l)
}

/// The files of a folder that git does not list. A repository inside it is looked into on its own, and a link is not
/// followed.
fn walk(root: &Path) -> Option<Listed> {
    let mut l = Listed {
        whole: true,
        ..Listed::default()
    };
    let mut folders = vec![root.to_path_buf()];
    std::fs::read_dir(root).ok()?;
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            l.whole = false;
            continue;
        };
        for entry in entries {
            let Some((path, kind)) = entry
                .ok()
                .and_then(|e| Some((e.path(), e.file_type().ok()?)))
            else {
                l.whole = false;
                continue;
            };
            if kind.is_dir() {
                if path.ends_with(".git") {
                    continue;
                }
                match has_git(&path) {
                    true => l.nested.push(Look::copy(path)),
                    false => folders.push(path),
                }
                continue;
            }
            if l.files.len() >= FILES_OF_A_FOLDER {
                l.whole = false;
                return Some(l);
            }
            let inside = path.strip_prefix(root).unwrap_or(&path);
            l.files.push(Loose {
                path: inside.to_string_lossy().into_owned(),
                git: InGit::NoRepository,
                two_texts: false,
            });
        }
    }
    Some(l)
}

fn list(x: &Look) -> Option<Listed> {
    if x.sort == Sort::File {
        let name = x.path.file_name()?.to_string_lossy().into_owned();
        let file = Loose {
            path: name,
            git: InGit::NoRepository,
            two_texts: false,
        };
        return Some(Listed {
            files: vec![file],
            whole: true,
            ..Listed::default()
        });
    }
    if matches!(x.sort, Sort::Plain | Sort::Build) {
        return walk(&x.path);
    }
    // One that git cannot read still holds its files.
    list_copy(&x.path).or_else(|| {
        let mut l = walk(&x.path)?;
        l.whole = false;
        Some(l)
    })
}

/// A repository of the project, with the name of what stays: its main branch, or the last commit where the project
/// names none.
struct Kept {
    repo: PathBuf,
    main: String,
}

fn repositories(p: &Project) -> Vec<Kept> {
    let mut all: Vec<Kept> = p
        .repos
        .iter()
        .map(|r| Kept {
            repo: r.path.clone(),
            main: ["refs/heads/", &r.branch].concat(),
        })
        .collect();
    let inside = git(&p.root, &["rev-parse", "--is-inside-work-tree"]);
    if inside.is_some() && !all.iter().any(|r| r.repo == p.root) {
        all.push(Kept {
            repo: p.root.clone(),
            main: "HEAD".into(),
        });
    }
    all
}

/// Where a repository keeps its commits. The worktrees of one share it.
fn common_dir(copy: &Path) -> Option<String> {
    let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    git(copy, &args).map(|x| resolved(x.as_ref()))
}

/// The hashes of the contents that stay when the working copies go.
fn committed(kept: &[Kept]) -> HashSet<String> {
    let mut held = HashSet::new();
    // The main branch of the remote is one too, also before its newest commits are taken in here.
    let mains = kept.iter().flat_map(|r| {
        let mains = [Some(r.main.clone()), commits::of_remote(&r.main)];
        mains.into_iter().flatten().map(move |main| (r, main))
    });
    for (r, main) in mains {
        let Some(tree) = git_whole(&r.repo, &["ls-tree", "-r", "-z", &main]) else {
            continue;
        };
        let entries = tree.split('\0').filter_map(|e| e.split_once('\t'));
        held.extend(entries.filter_map(|(of, _)| Some(of.split(' ').nth(2)?.to_string())));
    }
    held
}

/// The commits of the main branches.
fn main_commits(kept: &[Kept]) -> HashSet<String> {
    let mut all = HashSet::new();
    for r in kept {
        for main in [Some(r.main.clone()), commits::of_remote(&r.main)]
            .into_iter()
            .flatten()
        {
            let said = git(&r.repo, &["rev-list", &main]).unwrap_or_default();
            all.extend(said.lines().map(str::to_string));
        }
    }
    all
}

/// The files of `paths` whose content one of `held` has. A file that cannot be hashed is not among them.
fn held_in_git(copy: &Path, paths: &[&str], held: &HashSet<String>) -> HashSet<String> {
    let readable = |x: &&&str| {
        let there = std::fs::symlink_metadata(copy.join(x));
        !x.contains(['\n', '"', '\u{fffd}']) && there.is_ok_and(|m| m.is_file())
    };
    let paths: Vec<&str> = paths.iter().filter(readable).copied().collect();
    let mut kept = HashSet::new();
    if paths.is_empty() || held.is_empty() {
        return kept;
    }
    let input = paths.iter().map(|x| [x, "\n"].concat()).collect();
    let args = ["hash-object", "--no-filters", "--stdin-paths"];
    let _ = gitx::stream(copy, &args, input, |out| {
        for (path, hash) in paths.iter().zip(out.lines()) {
            if held.contains(hash?.trim()) {
                kept.insert(path.to_string());
            }
        }
        Ok(())
    });
    kept
}

/// The run whose mockup the index holds under this path, where the file itself has another text.
fn mockup_in_index<'a>(copy: &Path, path: &str, sought: &'a Sought) -> Option<&'a String> {
    if sought.mockups.is_empty() {
        return None;
    }
    let text = git_whole(copy, &["cat-file", "blob", &[":", path].concat()])?;
    let hash = crate::util::sha256_hex(text.as_bytes());
    sought.mockups.get(&hash)
}

/// The run whose mockup this file holds.
fn mockup_of<'a>(file: &Path, sought: &'a Sought) -> Option<&'a String> {
    if sought.mockups.is_empty() {
        return None;
    }
    let about = std::fs::symlink_metadata(file).ok()?;
    if !about.is_file() || about.len() > LARGEST_MOCKUP {
        return None;
    }
    let mut opened = std::fs::File::open(file).ok()?;
    // A snapshot is a JSON object. The first bytes tell most other files apart, so a large folder is not read whole.
    let mut bytes = Vec::new();
    let mut start = opened.by_ref().take(4096);
    start.read_to_end(&mut bytes).ok()?;
    let first = bytes.iter().find(|b| !b.is_ascii_whitespace());
    if first.is_some_and(|b| *b != b'{') {
        return None;
    }
    let mut rest = opened.take(LARGEST_MOCKUP);
    rest.read_to_end(&mut bytes).ok()?;
    sought.mockups.get(&crate::util::sha256_hex(&bytes))
}

fn look_at(
    x: &Look,
    l: &Listed,
    sought: &Sought,
    names: &Mentions<'_>,
    held: &HashSet<String>,
) -> CopyOf {
    let copy = match x.sort {
        Sort::File => x.path.parent().unwrap_or(&x.path),
        _ => &x.path,
    };
    let above = parts(&copy.to_string_lossy());
    let mut found: Vec<(&Loose, Named)> = Vec::new();
    let mut same_name = Vec::new();
    let mut last = LastFolder::default();
    let many = |f: &Loose| f.git == InGit::Ignored || x.sort == Sort::Build;
    for f in &l.files {
        let path = &f.path;
        let inside = parts(path);
        let whole: Parts = above.iter().chain(&inside).cloned().collect();
        let among = match many(f) {
            true => Among::Ignored,
            false => Among::Loose,
        };
        let mut by = names.of_file(&whole, &inside, among);
        // Of the ignored files, which can be very many, only those that can be a snapshot are read.
        let mockup = if !many(f) || path.ends_with(".json") {
            mockup_of(&copy.join(path), sought).or_else(|| match f.two_texts {
                true => mockup_in_index(copy, path, sought),
                false => None,
            })
        } else {
            None
        };
        by.extend(mockup.cloned());
        let mut at = path.clone();
        if by.is_empty() {
            let Some((n, who)) = last.ask(names, &whole, &inside) else {
                let bare = || names.of_file(&whole, &inside, Among::IgnoredByBareName);
                if many(f) && !bare().is_empty() {
                    same_name.push(path);
                }
                continue;
            };
            by = who;
            let folder: Vec<&str> = path.split('/').take(n).collect();
            at = [&folder.join("/"), "/"].concat();
        }
        found.push((
            f,
            Named {
                path: at,
                files: 1,
                git: f.git,
                mockup: mockup.is_some(),
                by,
            },
        ));
    }
    let paths: Vec<&str> = found.iter().map(|(f, _)| f.path.as_str()).collect();
    let kept = held_in_git(copy, &paths, held);
    let mut named: BTreeMap<(String, InGit), Named> = BTreeMap::new();
    let (mut seen, mut seen_ignored) = (0, 0);
    for (f, one) in found {
        // One whose content a main branch holds is safe: it is neither named nor counted with the others.
        match many(f) {
            true => seen_ignored += 1,
            false => seen += 1,
        }
        if kept.contains(&f.path) && !f.two_texts {
            continue;
        }
        named
            .entry((one.path.clone(), one.git))
            .and_modify(|x| {
                x.files += 1;
                x.by.extend(one.by.iter().cloned());
            })
            .or_insert(one);
    }
    let all = l.files.iter().filter(|f| !many(f));
    let such_as = same_name.iter().take(NAMES_IN_A_LINE);
    CopyOf {
        path: copy.to_string_lossy().into_owned(),
        named: named.into_values().collect(),
        // The list names a single file already, so its folder says nothing of it.
        others: match x.sort {
            Sort::File => 0,
            _ => all.count() - seen,
        },
        same_name_such_as: such_as.map(|x| x.to_string()).collect(),
        same_name: same_name.len(),
        ignored: l.files.iter().filter(|f| many(f)).count() - seen_ignored,
    }
}

/// One round over some folders: what each holds, and where its repository keeps its commits.
type Looked<'a> = (&'a Look, Option<(CopyOf, Listed)>, Option<String>);

fn round<'a>(
    some: &'a [Look],
    sought: &Sought,
    names: &Mentions<'_>,
    held: &HashSet<String>,
) -> Vec<Looked<'a>> {
    let one = |x: &'a Look| -> Looked<'a> {
        let found = list(x).map(|l| (look_at(x, &l, sought, names, held), l));
        let repository = matches!(x.sort, Sort::Copy | Sort::Submodule);
        let commits = repository.then(|| common_dir(&x.path)).flatten();
        (x, found, commits)
    };
    let share = some.len().div_ceil(THREADS).max(1);
    std::thread::scope(|s| {
        let work: Vec<_> = some
            .chunks(share)
            .map(|part| {
                let all = move || part.iter().map(one).collect::<Vec<_>>();
                (part, s.spawn(all))
            })
            .collect();
        let end = |(part, w): (&'a [Look], std::thread::ScopedJoinHandle<'_, Vec<_>>)| {
            let failed = || part.iter().map(|x| (x, None, None)).collect();
            w.join().unwrap_or_else(|_| failed())
        };
        work.into_iter().flat_map(end).collect()
    })
}

/// Look at every worktree, clone and folder for what `sought` approved. `more` are the folders that no list of
/// worktrees names. A main checkout is named only when it holds an approved file: nobody takes it away.
pub fn look(p: &Project, sought: &Sought, more: &[Folder]) -> OutsideGit {
    let mut out = OutsideGit {
        records_not_read: sought.not_read.clone(),
        ..OutsideGit::default()
    };
    if sought.is_empty() {
        return out;
    }
    let shown = |x: &Path| x.to_string_lossy().into_owned();
    let names = sought.mentions();
    let kept = repositories(p);
    let main = OfMain {
        commits: main_commits(&kept),
        contents: committed(&kept),
    };
    let mut next = Vec::new();
    let mut tips = Vec::new();
    // Where the project's own repositories keep their commits: a copy with another place is a clone.
    let mut known = BTreeSet::new();
    for r in &kept {
        let listing = git(&r.repo, &["worktree", "list", "--porcelain"]);
        let Some(listing) = listing else {
            out.not_read.push(shown(&r.repo));
            continue;
        };
        known.extend(common_dir(&r.repo));
        let all = worktrees::parse_porcelain(&listing);
        tips.extend(commits::of_repo(&r.repo, &r.main, &all));
        for w in all.into_iter().filter(|w| !w.bare) {
            match w.path.is_dir() {
                true => next.push(Look::copy(w.path)),
                false => out.missing.push(shown(&w.path)),
            }
        }
    }
    for x in more.iter().filter(|x| x.path.exists()) {
        let sort = match has_git(&x.path) {
            _ if !x.path.is_dir() => Sort::File,
            true => Sort::Copy,
            false if x.build => Sort::Build,
            false => Sort::Plain,
        };
        let path = x.path.clone();
        next.push(Look { path, sort });
    }
    let main_checkouts: BTreeSet<String> = kept.iter().map(|r| resolved(&r.repo)).collect();
    let on_branches: HashSet<String> = tips.iter().filter_map(Tip::of_branch).cloned().collect();
    let mut seen = BTreeSet::new();
    // A round looks at some folders and finds the repositories inside them for the round after it.
    while !next.is_empty() {
        next.retain(|x| seen.insert(resolved(&x.path)));
        let mut inside = Vec::new();
        for (x, found, commits) in round(&next, sought, &names, &main.contents) {
            if commits.is_some_and(|at| known.insert(at)) {
                let submodule = x.sort == Sort::Submodule;
                let (mut own, worktrees) = commits::of_clone(&x.path, submodule);
                own.retain(|tip| !tip.is_one_of(&main.commits) && !tip.is_one_of(&on_branches));
                tips.extend(own);
                for w in worktrees {
                    match w.is_dir() {
                        true => inside.push(Look::copy(w)),
                        false => out.missing.push(shown(&w)),
                    }
                }
            }
            if !found.as_ref().is_some_and(|(_, l)| l.whole) {
                out.not_read.push(shown(&x.path));
            }
            let Some((copy, l)) = found else {
                continue;
            };
            inside.extend(l.nested);
            let rest = copy.others > 0 || copy.ignored > 0;
            let is_main = main_checkouts.contains(&resolved(&x.path));
            if !copy.named.is_empty() || (rest && !is_main) {
                out.copies.push(copy);
            }
        }
        next = inside;
    }
    let said = commits::look(&tips, sought, &names, &main);
    out.committed = said.named;
    out.committed_others = said.unnamed;
    out.not_read.extend(said.not_read);
    out.copies.sort_by(|a, b| {
        let key = |c: &CopyOf| (c.named.is_empty(), c.path.clone());
        key(a).cmp(&key(b))
    });
    for list in [&mut out.not_read, &mut out.missing] {
        list.sort();
        list.dedup();
    }
    out
}

/// The first few, and how many more there are.
fn some_of(all: &[String], n: usize) -> String {
    let first = all[..all.len().min(NAMES_IN_A_LINE)].join(", ");
    match n.saturating_sub(NAMES_IN_A_LINE) {
        0 => first,
        more => t(
            "oldrun.outside.and_more",
            &[("some", &first), ("n", &more.to_string())],
        ),
    }
}

fn place(x: &Place) -> String {
    match x {
        Place::Detached { copy } => t("oldrun.outside.place.detached", &[("copy", copy)]),
        Place::Branch { repo, branch } => t(
            "oldrun.outside.place.branch",
            &[("repo", repo), ("branch", branch)],
        ),
        Place::Clone { copy, branch } => t(
            "oldrun.outside.place.clone",
            &[("copy", copy), ("branch", branch)],
        ),
        Place::Stash { copy } => t("oldrun.outside.place.stash", &[("copy", copy)]),
    }
}

fn branch_with_count(x: &Unnamed) -> String {
    match &x.place {
        Place::Branch { branch, .. } => [branch, " (", &x.files.to_string(), ")"].concat(),
        other => place(other),
    }
}

fn commit_line(x: &Committed) -> String {
    let places: Vec<String> = x.places.iter().map(place).collect();
    let by: Vec<&str> = x.by.iter().map(String::as_str).collect();
    let key = match (x.path.ends_with('/'), x.mockup) {
        (true, _) => "oldrun.outside.committed.folder",
        (false, true) => "oldrun.outside.committed.mockup",
        (false, false) => "oldrun.outside.committed.file",
    };
    let of = [
        ("path", x.path.as_str()),
        ("n", &x.files.to_string()),
        ("places", &some_of(&places, places.len())),
        ("by", &by.join(", ")),
    ];
    t(key, &of)
}

impl OutsideGit {
    /// What a person reads: the approved files first, then what else lies in the working copies.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.copies {
            for x in c.named.iter().take(LINES_OF_A_COPY) {
                let by: Vec<&str> = x.by.iter().map(String::as_str).collect();
                let n = x.files.to_string();
                let key = match (x.path.ends_with('/'), x.mockup) {
                    (true, _) => "oldrun.outside.folder",
                    (false, true) => "oldrun.outside.mockup",
                    (false, false) => "oldrun.outside.file",
                };
                let of = [
                    ("path", x.path.as_str()),
                    ("copy", &c.path),
                    ("by", &by.join(", ")),
                    ("n", &n),
                ];
                out.push(t(key, &of));
            }
            let more = c.named.len().saturating_sub(LINES_OF_A_COPY);
            if more > 0 {
                let of = [("n", more.to_string()), ("copy", c.path.clone())];
                let of: Vec<(&str, &str)> = of.iter().map(|(k, v)| (*k, v.as_str())).collect();
                out.push(t("oldrun.outside.more", &of));
            }
        }
        let shown = self.committed.iter().take(LINES_OF_A_COPY);
        out.extend(shown.map(commit_line));
        let more = self.committed.len().saturating_sub(LINES_OF_A_COPY);
        if more > 0 {
            let n = more.to_string();
            out.push(t("oldrun.outside.committed.more", &[("n", &n)]));
        }
        if !out.is_empty() {
            out.push(t("oldrun.outside.what_to_do", &[]));
        }
        for c in self.copies.iter().filter(|c| c.others > 0) {
            let of = [("n", &*c.others.to_string()), ("copy", &c.path)];
            out.push(t("oldrun.outside.others", &of));
        }
        let on_branches = |x: &&Unnamed| matches!(x.place, Place::Branch { .. });
        let (branches, folders): (Vec<&Unnamed>, Vec<&Unnamed>) =
            self.committed_others.iter().partition(on_branches);
        if !branches.is_empty() {
            let some: Vec<String> = branches.iter().map(|x| branch_with_count(x)).collect();
            let some = some_of(&some, some.len());
            out.push(t("oldrun.outside.committed.branches", &[("some", &some)]));
        }
        for x in folders {
            let of = [("n", &*x.files.to_string()), ("place", &place(&x.place))];
            out.push(t("oldrun.outside.committed.others", &of));
        }
        for c in self.copies.iter().filter(|c| c.same_name > 0) {
            let of = [
                ("copy", c.path.as_str()),
                ("some", &some_of(&c.same_name_such_as, c.same_name)),
            ];
            out.push(t("oldrun.outside.same_name", &of));
        }
        let ignored = self.copies.iter().filter(|c| c.ignored > 0);
        let ignored: Vec<String> = ignored
            .map(|c| [&c.path, " (", &c.ignored.to_string(), ")"].concat())
            .collect();
        if !ignored.is_empty() {
            let some = some_of(&ignored, ignored.len());
            out.push(t("oldrun.outside.ignored", &[("some", &some)]));
        }
        if !self.missing.is_empty() {
            let some = some_of(&self.missing, self.missing.len());
            out.push(t("oldrun.outside.missing", &[("some", &some)]));
        }
        for copy in &self.not_read {
            out.push(t("oldrun.outside.not_read", &[("copy", copy)]));
        }
        if !self.records_not_read.is_empty() {
            let some = some_of(&self.records_not_read, self.records_not_read.len());
            out.push(t("oldrun.outside.records_not_read", &[("some", &some)]));
        }
        for run in &self.runs_not_read {
            out.push(t("oldrun.outside.run_not_read", &[("run", run)]));
        }
        out
    }
}
