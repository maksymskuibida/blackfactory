//! What the human approved in an old run and no main branch holds, so that a clean-up can lose it: files that lie
//! uncommitted in a working copy or in a plain folder, and files that are committed only on a branch that is not merged,
//! in a worktree on no branch or in a clone. The branches of an old run are cleaned up with it, so a branch is no safe
//! place. This part reads and changes nothing.
//!
//! The old log holds the hash of an attached mockup, so such a file is found by its content. Every other file is only
//! named in the text of an approved record or of an answer, so it is found by its path. A file that a record speaks
//! of in other words is not found, and for that the number of all other uncommitted files stands beside the names.
//!
//! The look walks every working copy whole, so it runs only when somebody asks for it: `bf oldrun outside` and the
//! cleanup list. The facts and the check of a run name the command and do not walk.

mod bare;
mod commits;
mod ends;
mod ignored;
mod made;
mod names;
mod settle;
mod whose;

pub use commits::{Committed, Going, Place, Unnamed};
pub use ignored::{Group, InNamed};
pub use names::Sought;
pub use settle::{folds, names_place, Matter};
pub use whose::OfOther;

use super::facts::{Facts, Unit};
use crate::around::worktrees::{self, resolved};
use crate::gitx::{self, How};
use crate::store::Project;
use crate::strings::t;
use commits::{OfMain, Tip};
use ignored::Ignored;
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
    /// The first files of a folder.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub such_as: Vec<String>,
    pub git: InGit,
    /// It has the content of an attached mockup.
    pub mockup: bool,
    /// A record gives its whole path in the working copy, or it is a mockup: the entry of the human always names it.
    #[serde(skip)]
    pub meant: bool,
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
    /// The folders that a record names and that hold files git is told to pass over. Such files are only counted.
    pub ignored_in_named: Vec<InNamed>,
    /// The files git is told to pass over that have a name, the end of a path or a folder an approved record gives.
    pub same_name: usize,
    pub same_name_in: Vec<Group>,
    /// The other files that git is told to pass over, or that a build made.
    pub ignored: usize,
    /// It is the folder around a single file on the list, and nothing else in it was looked at.
    #[serde(skip)]
    pub single: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct OutsideGit {
    pub copies: Vec<CopyOf>,
    pub committed: Vec<Committed>,
    /// Those of them that no branch of the project has, file by file.
    #[serde(skip)]
    pub going: Vec<Going>,
    /// The worktrees on no branch, clones and stashes that have other files in a commit.
    pub committed_others: Vec<Unnamed>,
    /// The worktrees that git lists and whose folder is not there. Somebody may have moved one by hand.
    pub missing: Vec<String>,
    /// The working copies that git could not read whole, so that nothing is sure of them.
    pub not_read: Vec<String>,
    /// Records whose text is gone here and in git, so that nobody knows which files they name.
    pub records_not_read: Vec<String>,
    /// The records of which git could not say whether it has the text.
    pub records_unknown: Vec<String>,
    /// The old runs whose facts cannot be had, so that nobody knows what they approved.
    pub runs_not_read: Vec<String>,
    /// The places that belong to another intent or run, when one run is asked about. They are in none of the lists above.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub of_others: Vec<OfOther>,
    /// The main checkouts of the project.
    #[serde(skip)]
    own: BTreeSet<String>,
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
pub fn gone_units(f: &Facts) -> usize {
    units(f).filter(|u| u.path_gone).count()
}

/// The same as a line of the facts.
pub fn gone_line(f: &Facts) -> Option<String> {
    let n = gone_units(f);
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
    /// How much of the path is the folder that git ignores, with its slash. Nothing for a file it ignores alone.
    under: usize,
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
    path.join(".git").exists() || bare::looks(path)
}

fn list_copy(copy: &Path) -> Option<Listed> {
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        // Git names an ignored folder and does not look into it. That is done here, and much faster.
        "--ignored=matching",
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
        if path.ends_with('/') && git == InGit::Ignored {
            walk_into(copy, path, &mut l, &Rules::default());
        } else if path.ends_with('/') {
            l.nested.push(Look::copy(copy.join(path)));
        } else {
            let two_texts = matches!(state, "AM" | "AD" | "AT" | "MM" | "MD" | "MT");
            l.files.push(Loose {
                path: path.to_string(),
                git,
                under: 0,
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
        under: 0,
        two_texts: false,
    }));
    Some(l)
}

/// What a walk knows of the paths inside a folder.
struct Rules {
    /// Which are left out.
    passed: fn(&Path) -> bool,
    /// The folders, each with its slash, and the files that git would pass over.
    ignored: HashSet<String>,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            passed: |_| false,
            ignored: HashSet::new(),
        }
    }
}

/// What git would pass over in a folder that is no working copy: a copy of a project has its installed packages too.
/// The ignore files that the folder brings along say it, and the `info/exclude` of the project, which a copy cannot
/// bring. `repo` is a repository of the project, and nothing in it is changed.
fn would_ignore(folder: &Path, repo: &Path) -> HashSet<String> {
    let Some(git_dir) = common_dir(repo) else {
        return HashSet::new();
    };
    let git_dir = ["--git-dir=", &git_dir].concat();
    let tree = ["--work-tree=", &folder.to_string_lossy()].concat();
    let args = [
        &git_dir,
        &tree,
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
        "--no-renames",
        "--ignore-submodules=all",
    ];
    // With an index that is not there, git takes no file of the folder for a committed one.
    let none = folder.join(".no-index-of-this-name");
    let out = gitx::run_at_index(folder, &none, &args)
        .ok()
        .filter(|o| o.ok);
    let all = out.map(|o| o.stdout).unwrap_or_default();
    let ignored = all.split('\0').filter_map(|x| x.strip_prefix("!! "));
    ignored.map(str::to_string).collect()
}

/// The files of a folder that is no working copy.
fn walk(root: &Path, rules: &Rules) -> Option<Listed> {
    let mut l = Listed {
        whole: true,
        ..Listed::default()
    };
    std::fs::read_dir(root).ok()?;
    walk_into(root, "", &mut l, rules);
    for folder in rules.ignored.iter().filter(|x| x.ends_with('/')) {
        walk_into(root, folder, &mut l, &Rules::default());
    }
    Some(l)
}

/// Add the files of a folder that git does not list. A repository inside it is looked into on its own, and a link is
/// not followed. `from` is the path of an ignored folder in the copy `top`, with its slash, or empty for `top` itself.
fn walk_into(top: &Path, from: &str, l: &mut Listed, rules: &Rules) {
    let git = match from.is_empty() {
        true => InGit::NoRepository,
        false => InGit::Ignored,
    };
    let mut folders = vec![from.to_string()];
    while let Some(folder) = folders.pop() {
        let at = top.join(&folder);
        let Ok(entries) = std::fs::read_dir(&at) else {
            l.whole = false;
            continue;
        };
        let mut found = Vec::new();
        for entry in entries {
            match entry.and_then(|e| Ok((e.file_type()?, e.file_name()))) {
                Ok((kind, name)) => found.push((kind, name.to_string_lossy().into_owned())),
                Err(_) => l.whole = false,
            }
        }
        let git_there = found
            .iter()
            .any(|(_, name)| name == ".git" || name == "HEAD");
        if !folder.is_empty() && git_there && has_git(&at) {
            let at = at.to_string_lossy().trim_end_matches('/').into();
            // Among installed packages that git ignores it is a dependency.
            if git != InGit::Ignored || !made::is_fetched(&folder) {
                l.nested.push(Look::copy(at));
            }
            continue;
        }
        for (kind, name) in found {
            let path = [&folder, name.as_str()].concat();
            if (rules.passed)(path.as_ref()) {
                continue;
            }
            if kind.is_dir() {
                let path = path + "/";
                if name != ".git" && !rules.ignored.contains(&path) {
                    folders.push(path);
                }
                continue;
            }
            let git = match rules.ignored.contains(&path) {
                true => InGit::Ignored,
                false => git,
            };
            if git == InGit::NoRepository && l.files.len() >= FILES_OF_A_FOLDER {
                l.whole = false;
                return;
            }
            l.files.push(Loose {
                path,
                git,
                under: from.len(),
                two_texts: false,
            });
        }
    }
}

/// Whether git answers for this very folder. For a damaged repository inside another one it answers for the outer one.
fn is_read_here(path: &Path) -> bool {
    let top = git_whole(path, &["rev-parse", "--show-toplevel"]);
    top.is_some_and(|top| resolved(top.trim_end_matches('\n').as_ref()) == resolved(path))
}

/// Whether git finds the commits of this very folder. It does for a clone whose files it cannot list, such as one with
/// a broken index, and for a damaged one it gives the repository around it.
fn has_own_commits(path: &Path) -> bool {
    let own = path.join(".git");
    let own = match std::fs::read_to_string(&own) {
        // A worktree and a submodule have a file that says where.
        Ok(said) => match said.strip_prefix("gitdir:") {
            Some(at) => path.join(at.trim()),
            None => return false,
        },
        Err(_) => own,
    };
    let said = git(path, &["rev-parse", "--absolute-git-dir"]);
    bare::says(path) || said.is_some_and(|at| resolved(at.as_ref()) == resolved(&own))
}

/// `repo` is a repository of the project.
fn list(x: &Look, repo: Option<&Path>) -> Option<Listed> {
    if x.sort == Sort::File {
        let name = x.path.file_name()?.to_string_lossy().into_owned();
        let file = Loose {
            path: name,
            git: InGit::NoRepository,
            under: 0,
            two_texts: false,
        };
        return Some(Listed {
            files: vec![file],
            whole: true,
            ..Listed::default()
        });
    }
    let as_plain = || Rules {
        ignored: repo.map_or_else(HashSet::new, |repo| would_ignore(&x.path, repo)),
        ..Rules::default()
    };
    match x.sort {
        Sort::Plain => return walk(&x.path, &as_plain()),
        // All of it counts as ignored.
        Sort::Build => return walk(&x.path, &Rules::default()),
        _ => {}
    }
    if bare::says(&x.path) {
        let rules = Rules {
            passed: bare::made_by_git,
            ..Rules::default()
        };
        return walk(&x.path, &rules);
    }
    // One that only looks like a bare repository, or that git cannot read, still holds its files.
    let read = !bare::looks(&x.path) && is_read_here(&x.path);
    let copy = read.then(|| list_copy(&x.path));
    copy.flatten().or_else(|| {
        let mut l = walk(&x.path, &as_plain())?;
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
    let mut last = LastFolder::default();
    let mut ignored = Ignored::new(names);
    let many = |f: &Loose| f.git == InGit::Ignored || x.sort == Sort::Build;
    for f in &l.files {
        let path = &f.path;
        let inside = parts(path);
        let whole = || -> Parts { above.iter().chain(&inside).cloned().collect() };
        let is_page = sought.is_page(path);
        let mut by = match many(f) {
            _ if is_page => BTreeSet::new(),
            true if made::is_fetched(path) => BTreeSet::new(),
            true => ignored.by_path(&above, &inside),
            false => names.of_file(&whole(), &inside, Among::Loose),
        };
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
        let meant = !by.is_empty() && (mockup.is_some() || names.is_whole(&whole(), &inside));
        if by.is_empty() {
            if is_page {
                continue;
            }
            if many(f) {
                ignored.take(f, &above, &inside);
                continue;
            }
            let Some((n, who)) = last.ask(names, &whole(), &inside) else {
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
                such_as: Vec::new(),
                git: f.git,
                mockup: mockup.is_some(),
                meant,
                by,
            },
        ));
    }
    let ignored = ignored.end();
    found.extend(ignored.listed.into_iter().map(|(f, by)| {
        let one = Named {
            path: f.path.clone(),
            files: 1,
            such_as: Vec::new(),
            git: f.git,
            mockup: false,
            meant: false,
            by,
        };
        (f, one)
    }));
    let paths: Vec<&str> = found.iter().map(|(f, _)| f.path.as_str()).collect();
    let kept = held_in_git(copy, &paths, held);
    let mut named: BTreeMap<(String, InGit), Named> = BTreeMap::new();
    let mut seen = 0;
    for (f, one) in found {
        // One whose content a main branch holds is safe: it is neither named nor counted with the others.
        seen += usize::from(!many(f));
        if kept.contains(&f.path) && !f.two_texts {
            continue;
        }
        let row = named
            .entry((one.path.clone(), one.git))
            .or_insert_with(|| Named {
                files: 0,
                ..one.clone()
            });
        row.files += 1;
        row.by.extend(one.by);
        if row.path.ends_with('/') {
            row.such_as.push(f.path.clone());
        }
    }
    // A walk gives the files in no order.
    named.values_mut().for_each(|x| x.such_as.sort());
    let all = l.files.iter().filter(|f| !many(f));
    CopyOf {
        path: copy.to_string_lossy().into_owned(),
        named: named.into_values().collect(),
        // The list names a single file already, so its folder says nothing of it.
        others: match x.sort {
            Sort::File => 0,
            _ => all.count() - seen,
        },
        ignored_in_named: ignored.in_named,
        same_name: ignored.same_name,
        same_name_in: ignored.same_name_in,
        ignored: ignored.rest,
        single: x.sort == Sort::File,
    }
}

/// One round over some folders: what each holds, and where its repository keeps its commits.
type Looked<'a> = (&'a Look, Option<(CopyOf, Listed)>, Option<String>);

fn round<'a>(
    some: &'a [Look],
    sought: &Sought,
    names: &Mentions<'_>,
    held: &HashSet<String>,
    repo: Option<&Path>,
) -> Vec<Looked<'a>> {
    let one = |x: &'a Look| -> Looked<'a> {
        let found = list(x, repo).map(|l| (look_at(x, &l, sought, names, held), l));
        let kind = matches!(x.sort, Sort::Copy | Sort::Submodule);
        let repository = kind && has_own_commits(&x.path);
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
/// worktrees names. A main checkout is named only when it holds a file that a record may name: nobody takes it away.
pub fn look(p: &Project, sought: &Sought, more: &[Folder]) -> OutsideGit {
    let mut out = OutsideGit {
        records_not_read: sought.not_read.clone(),
        records_unknown: sought.unknown.clone(),
        ..OutsideGit::default()
    };
    if sought.is_empty() {
        return out;
    }
    let shown = |x: &Path| x.to_string_lossy().into_owned();
    let kept = repositories(p);
    let folders = kept.iter().filter_map(|r| r.repo.file_name());
    let mut repos: Vec<String> = folders.map(|x| x.to_string_lossy().into_owned()).collect();
    repos.extend(p.repos.iter().map(|r| r.name.clone()));
    let names = sought.mentions(&repos);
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
        let (own, whole) = commits::of_repo(&r.repo, &r.main, &all);
        if !whole {
            out.not_read.push(shown(&r.repo));
        }
        tips.extend(own);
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
    out.own.clone_from(&main_checkouts);
    let on_branches: HashSet<String> = tips.iter().filter_map(Tip::of_branch).cloned().collect();
    // A stash names the commit that it was made on, too.
    tips.retain(|tip| {
        !tip.of_own_stash() || !(tip.is_one_of(&main.commits) || tip.is_one_of(&on_branches))
    });
    let repo = kept.first().map(|r| r.repo.as_path());
    let mut seen = BTreeSet::new();
    // A round looks at some folders and finds the repositories inside them for the round after it.
    while !next.is_empty() {
        next.retain(|x| seen.insert(resolved(&x.path)));
        let mut inside = Vec::new();
        for (x, found, commits) in round(&next, sought, &names, &main.contents, repo) {
            if commits.is_some_and(|at| known.insert(at)) {
                let submodule = x.sort == Sort::Submodule;
                let (mut own, worktrees, whole) = commits::of_clone(&x.path, submodule);
                if !whole {
                    out.not_read.push(shown(&x.path));
                }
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
            let said =
                !copy.named.is_empty() || !copy.ignored_in_named.is_empty() || copy.same_name > 0;
            if said || (rest && !is_main) {
                out.copies.push(copy);
            }
        }
        next = inside;
    }
    let said = commits::look(&tips, sought, &names, &main);
    out.committed = said.named;
    out.going = said.going;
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

/// The first few, and how many more of the `n` there are.
fn some_of(all: &[String], n: usize, limit: usize) -> String {
    let first = all[..all.len().min(limit)].join(", ");
    match n.saturating_sub(limit) {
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
        Place::OwnStash { copy } => t("oldrun.outside.place.own_stash", &[("copy", copy)]),
        Place::Stash { copy } => t("oldrun.outside.place.stash", &[("copy", copy)]),
    }
}

/// Where these files are. All branches of a clone are named only when `all` are asked for.
fn place_of_others(x: &Unnamed, all: bool) -> String {
    match &x.place {
        Place::Clone { copy, .. } if all => place(&Place::Clone {
            copy: copy.clone(),
            branch: x.branches.join(", "),
        }),
        other => place(other),
    }
}

fn branch_with_count(x: &Unnamed) -> String {
    match &x.place {
        Place::Branch { branch, .. } => [branch, " (", &x.files.to_string(), ")"].concat(),
        other => place(other),
    }
}

fn commit_line(x: &Committed, limit: usize) -> String {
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
        ("some", &some_of(&x.such_as, x.files, NAMES_IN_A_LINE)),
        ("places", &some_of(&places, places.len(), limit)),
        ("by", &by.join(", ")),
    ];
    t(key, &of)
}

/// The files of a folder below its line, when all are asked for and the line names only the first `limit`.
fn listed_below(files: &[String], limit: usize, all: bool, out: &mut Vec<String>) {
    if all && files.len() > limit {
        out.extend(files.iter().map(|x| ["  ", x].concat()));
    }
}

impl OutsideGit {
    /// Keep only the first few files of each folder. The counts stay.
    pub fn first_few(&mut self) {
        let copies = self.copies.iter_mut();
        for c in copies {
            let named = c.named.iter_mut().map(|x| &mut x.such_as);
            let around = c.ignored_in_named.iter_mut().flat_map(|x| &mut x.groups);
            for g in around.chain(&mut c.same_name_in) {
                let shown = g.shown().max(NAMES_IN_A_LINE);
                g.such_as.truncate(shown);
            }
            named.for_each(|x| x.truncate(NAMES_IN_A_LINE));
        }
        // The place of a clone names the first ones.
        let others = self.committed_others.iter_mut();
        others.for_each(|x| x.branches.clear());
        for x in &mut self.committed {
            x.such_as.truncate(NAMES_IN_A_LINE);
        }
    }

    /// The ignored files in the folders that a record names, and those that only a part of a path names.
    fn lines_of_ignored(&self, all: bool, command: &str, out: &mut Vec<String>) {
        let limit = if all { usize::MAX } else { LINES_OF_A_COPY };
        let below = |groups: &[Group], out: &mut Vec<String>| {
            for g in groups {
                listed_below(&g.such_as, g.shown(), all, out);
            }
        };
        for c in &self.copies {
            for x in c.ignored_in_named.iter().take(limit) {
                let by: Vec<&str> = x.by.iter().map(String::as_str).collect();
                let of = [
                    ("path", x.path.as_str()),
                    ("copy", &c.path),
                    ("n", &x.files.to_string()),
                    ("by", &by.join(", ")),
                    ("some", &ignored::groups_line(&x.groups, all)),
                    ("command", command),
                ];
                out.push(t("oldrun.outside.ignored_in_named", &of));
                below(&x.groups, out);
            }
            let more = c.ignored_in_named.len().saturating_sub(limit);
            if more > 0 {
                let of = [
                    ("n", &*more.to_string()),
                    ("copy", &c.path),
                    ("command", command),
                ];
                out.push(t("oldrun.outside.more", &of));
            }
        }
        for c in self.copies.iter().filter(|c| c.same_name > 0) {
            let some = ignored::groups_line(&c.same_name_in, all);
            let of = [
                ("copy", c.path.as_str()),
                ("some", &some),
                ("command", command),
            ];
            out.push(t("oldrun.outside.same_name", &of));
            below(&c.same_name_in, out);
        }
    }

    /// The uncommitted files of each copy that no record names.
    fn lines_of_others(&self) -> Vec<String> {
        let some = self.copies.iter().filter(|c| c.others > 0);
        some.map(|c| {
            let of = [("n", &*c.others.to_string()), ("copy", &c.path)];
            t("oldrun.outside.others", &of)
        })
        .collect()
    }

    /// The files that no record names and that go with a worktree, a clone or a stash.
    pub fn lines_of_unnamed(&self, all: bool) -> Vec<String> {
        let mut out = self.lines_of_others();
        out.extend(self.lines_of_committed_others(all));
        out
    }

    fn lines_of_committed_others(&self, all: bool) -> Vec<String> {
        let others = self.committed_others.iter();
        let others = others.filter(|x| !matches!(x.place, Place::Branch { .. }));
        let line = |x: &Unnamed| {
            let place = place_of_others(x, all);
            let of = [("n", &*x.files.to_string()), ("place", &place)];
            t("oldrun.outside.committed.others", &of)
        };
        others.map(line).collect()
    }

    /// The approved files that only an unmerged branch, a clone or a stash has in a commit.
    pub fn lines_of_committed(&self, all: bool, command: &str) -> Vec<String> {
        let (limit, names) = match all {
            true => (usize::MAX, usize::MAX),
            false => (LINES_OF_A_COPY, NAMES_IN_A_LINE),
        };
        let mut out = Vec::new();
        for x in self.committed.iter().take(limit) {
            out.push(commit_line(x, names));
            listed_below(&x.such_as, NAMES_IN_A_LINE, all, &mut out);
        }
        let more = self.committed.len().saturating_sub(limit);
        if more > 0 {
            let of = [("n", &*more.to_string()), ("command", command)];
            out.push(t("oldrun.outside.committed.more", &of));
        }
        out
    }

    /// What a person reads: the approved files first, then what else lies in the working copies. `all` leaves out none
    /// of what the look knows by name, and `command` is the one that prints it so.
    pub fn lines(&self, all: bool, command: &str) -> Vec<String> {
        let names = if all { usize::MAX } else { NAMES_IN_A_LINE };
        let limit = if all { usize::MAX } else { LINES_OF_A_COPY };
        let mut out = Vec::new();
        for c in &self.copies {
            for x in c.named.iter().take(limit) {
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
                    ("some", &some_of(&x.such_as, x.files, NAMES_IN_A_LINE)),
                ];
                out.push(t(key, &of));
                listed_below(&x.such_as, NAMES_IN_A_LINE, all, &mut out);
            }
            let more = c.named.len().saturating_sub(limit);
            if more > 0 {
                let of = [
                    ("n", &*more.to_string()),
                    ("copy", &c.path),
                    ("command", command),
                ];
                out.push(t("oldrun.outside.more", &of));
            }
        }
        out.extend(self.lines_of_committed(all, command));
        if !out.is_empty() {
            out.push(t("oldrun.outside.what_to_do", &[]));
        }
        self.lines_of_ignored(all, command, &mut out);
        out.extend(self.lines_of_others());
        let others = self.committed_others.iter();
        let branches: Vec<&Unnamed> = others
            .filter(|x| matches!(x.place, Place::Branch { .. }))
            .collect();
        if !branches.is_empty() {
            let some: Vec<String> = branches.iter().map(|x| branch_with_count(x)).collect();
            let some = some_of(&some, some.len(), names);
            out.push(t("oldrun.outside.committed.branches", &[("some", &some)]));
        }
        out.extend(self.lines_of_committed_others(all));
        let ignored = self.copies.iter().filter(|c| c.ignored > 0);
        let ignored: Vec<String> = ignored
            .map(|c| [&c.path, " (", &c.ignored.to_string(), ")"].concat())
            .collect();
        if !ignored.is_empty() {
            let some = some_of(&ignored, ignored.len(), names);
            out.push(t("oldrun.outside.ignored", &[("some", &some)]));
        }
        if !self.missing.is_empty() {
            let some = some_of(&self.missing, self.missing.len(), names);
            out.push(t("oldrun.outside.missing", &[("some", &some)]));
        }
        for copy in &self.not_read {
            out.push(t("oldrun.outside.not_read", &[("copy", copy)]));
        }
        if !self.records_not_read.is_empty() {
            let some = some_of(&self.records_not_read, self.records_not_read.len(), names);
            out.push(t("oldrun.outside.records_not_read", &[("some", &some)]));
        }
        if !self.records_unknown.is_empty() {
            let some = some_of(&self.records_unknown, self.records_unknown.len(), names);
            out.push(t("oldrun.outside.records_unknown", &[("some", &some)]));
        }
        for run in &self.runs_not_read {
            out.push(t("oldrun.outside.run_not_read", &[("run", run)]));
        }
        out.extend(self.lines_of_others_places());
        out
    }
}
