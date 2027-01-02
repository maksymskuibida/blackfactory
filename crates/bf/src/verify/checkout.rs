//! The checkout that the checks of a verification run in. The engine makes one for each verification, at its first
//! run, in the temporary folder of the system, and every later run of that verification uses it again. It is a
//! repository of its own that borrows the objects of the project's, so it takes over no sparse checkout, no hook and
//! no branch, and git lists it nowhere. Everything comes from this machine: no network.

use super::content;
use crate::flow::decide::RepoContent;
use crate::gitx;
use crate::lock::{on_folder, EngineLock};
use crate::refusal::{from_key, Fail, R};
use crate::store::{git_dir_of, Project};
use crate::strings::t;
use crate::util;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A checkout nobody used for this long goes, whatever became of its verification.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A checkout in use. While it lives nobody takes the folder away.
pub struct Checkout {
    pub dir: PathBuf,
    pub commit: String,
    /// The hash of its files, taken when it was opened.
    pub files: String,
    /// What is missing in it because this machine does not hold it, in words.
    pub gaps: Vec<String>,
    _hold: EngineLock,
    /// One that serves a single run goes with it.
    once: Option<PathBuf>,
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if let Some(home) = &self.once {
            let _ = fs::remove_dir_all(home);
        }
    }
}

/// The temporary folder, and how the names of this project's checkouts begin.
fn place(p: &Project) -> (PathBuf, String) {
    let temp = std::env::temp_dir();
    let temp = fs::canonicalize(&temp).unwrap_or(temp);
    let project = util::sha256_hex(p.state_dir_resolved().as_bytes());
    (temp, format!("bf-check-{}-", &project[..10]))
}

fn of_intent(p: &Project) -> String {
    let name = [p.space(), p.intent()].join("/");
    format!("{}{}-", place(p).1, &util::sha256_hex(name.as_bytes())[..8])
}

/// The folder of verification `n`. It holds the lock and one checkout for each repository that was run in.
fn home(p: &Project, n: u64) -> PathBuf {
    place(p).0.join(format!("{}V-{n}", of_intent(p)))
}

/// Makes the folder for this account alone, or refuses one that somebody else made.
fn own_folder(home: &Path) -> R<()> {
    let made = fs::DirBuilder::new().mode(0o700).create(home);
    let m = fs::symlink_metadata(home)?;
    // SAFETY: the call takes nothing and only gives a number.
    if made.is_err() && !(m.is_dir() && m.uid() == unsafe { libc::geteuid() }) {
        let dir = home.display().to_string();
        return Err(from_key("verify.checkout.not_ours", &[("dir", &dir)]));
    }
    Ok(())
}

/// The hold on a folder. Whoever takes a folder away holds it alone, so a hold on a lock file that is gone is taken anew.
fn hold(home: &Path, shared: bool) -> R<EngineLock> {
    let file = home.join("lock");
    loop {
        own_folder(home)?;
        let (lock, node) = on_folder(&file, shared, None, &t("verify.checkout.lock", &[]))?;
        if fs::metadata(&file).is_ok_and(|m| m.ino() == node) {
            return Ok(lock);
        }
    }
}

/// Takes the folder of a verification away, unless a run is under way in it.
fn take_away(home: &Path) {
    let file = home.join("lock");
    let Ok(_alone) = on_folder(&file, false, Some(0), "") else {
        return;
    };
    let _ = fs::remove_dir_all(home);
}

/// The checkout of verification `n` is not needed any more.
pub fn over(p: &Project, n: u64) {
    let home = home(p, n);
    if home.exists() {
        take_away(&home);
    }
}

/// Takes away the checkouts of this intent's other verifications than `keep`, and any of the project that nobody
/// used for a week.
pub fn sweep(p: &Project, keep: Option<u64>) {
    let (temp, project) = place(p);
    let (intent, keep) = (of_intent(p), keep.map(|n| home(p, n)));
    for found in fs::read_dir(temp).into_iter().flatten().flatten() {
        let (path, name) = (found.path(), found.file_name());
        let name = name.to_string_lossy();
        if !name.starts_with(&project) || Some(&path) == keep.as_ref() {
            continue;
        }
        let used = fs::metadata(path.join("lock")).and_then(|m| m.modified());
        let old = used.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT));
        if name.starts_with(&intent) || old {
            take_away(&path);
        }
    }
}

/// The checkout of one repository of verification `n`, holding exactly the files the verification was started for. It
/// is made when it is not there, and made anew when an earlier run left other files in it.
pub fn open(p: &Project, n: u64, want: &RepoContent) -> R<Checkout> {
    sweep(p, Some(n));
    let home = home(p, n);
    let dir = home.join(want.repo.replace('/', "-"));
    let note = home.join([&want.repo.replace('/', "-"), ".gaps"].concat());
    let noted = || -> Option<Vec<String>> {
        let gaps = fs::read_to_string(&note).ok()?;
        Some(gaps.lines().map(str::to_string).collect())
    };
    // What was missing may have been fetched since.
    if noted().is_some_and(|gaps| !gaps.is_empty())
        && noted() != Some(gaps_of(p, std::slice::from_ref(want))?.concat())
    {
        let _alone = hold(&home, false)?;
        let _ = fs::remove_file(&note);
    }
    let holds = || -> Option<String> {
        (dir.join(".git").exists() && note.is_file()).then_some(())?;
        // A run may have made a commit of its own there.
        (content::head_commit(&dir).ok()? == want.commit).then_some(())?;
        let files = content::disk_hash(&dir, p.workspace).ok()?;
        (files == want.files_hash).then_some(files)
    };
    // A second time for a run beside this one that left other files in the checkout meanwhile.
    for _ in 0..3 {
        let shared = hold(&home, true)?;
        if let Some(files) = holds() {
            if let Ok(lock) = fs::File::options().write(true).open(home.join("lock")) {
                let _ = lock.set_modified(SystemTime::now());
            }
            return Ok(Checkout {
                dir,
                commit: want.commit.clone(),
                files,
                gaps: noted().unwrap_or_default(),
                _hold: shared,
                once: None,
            });
        }
        drop(shared);
        let _alone = hold(&home, false)?;
        if holds().is_none() {
            let _ = fs::remove_dir_all(&dir);
            let gaps = make(p, &home, &dir, &want.repo, &want.commit)?;
            crate::util::atomic_write_of("gaps", &note, gaps.join("\n").as_bytes())?;
        }
    }
    Err(from_key(
        "verify.checkout.other_content",
        &[("repo", &want.repo), ("commit", &want.commit)],
    ))
}

/// A checkout for one run that belongs to no verification.
pub fn once(p: &Project, repo: &str, commit: &str) -> R<Checkout> {
    let home = place(p)
        .0
        .join([&of_intent(p), "once-", &util::random_hex(6)?].concat());
    let dir = home.join(repo.replace('/', "-"));
    let mut out = Checkout {
        _hold: hold(&home, true)?,
        once: Some(home.clone()),
        dir: dir.clone(),
        commit: commit.to_string(),
        files: String::new(),
        gaps: Vec::new(),
    };
    out.gaps = make(p, &home, &dir, repo, commit)?;
    out.files = content::disk_hash(&dir, p.workspace)?;
    Ok(out)
}

/// What a checkout of each repository will lack because it is not on this machine, in words. It refuses a content whose
/// commit is not here. No file is written out for it.
pub fn gaps_of(p: &Project, repos: &[RepoContent]) -> R<Vec<Vec<String>>> {
    let home = place(p)
        .0
        .join([&of_intent(p), "once-", &util::random_hex(6)?].concat());
    let _hold = hold(&home, true)?;
    let one = |(i, r): (usize, &RepoContent)| {
        let making = Making::of(p, &r.repo, false)?;
        making.fill(&making.top, &home.join(i.to_string()), &r.commit, "")
    };
    let tried: R<Vec<Vec<String>>> = repos.iter().enumerate().map(one).collect();
    let _ = fs::remove_dir_all(&home);
    tried
}

/// Makes it beside its place and moves it there, so that one that was cut short is never taken for whole.
fn make(p: &Project, home: &Path, dir: &Path, repo: &str, commit: &str) -> R<Vec<String>> {
    let new = home.join(".new");
    let _ = fs::remove_dir_all(&new);
    let making = Making::of(p, repo, true)?;
    let gaps = making.fill(&making.top, &new, commit, "")?;
    fs::rename(&new, dir)?;
    Ok(gaps)
}

/// The making of one checkout, out of the project's own repository.
struct Making {
    repo: String,
    top: PathBuf,
    /// The engine's own folders count as files of the repository.
    whole: bool,
    /// Write the files out too, and not only look whether everything is there.
    files: bool,
}

impl Making {
    fn of(p: &Project, repo: &str, files: bool) -> R<Making> {
        Ok(Making {
            repo: repo.to_string(),
            top: p.repo(repo)?.path.clone(),
            whole: p.workspace,
            files,
        })
    }

    fn no(&self, kind: &str, values: &[(&str, &str)]) -> Fail {
        let top = self.top.display().to_string();
        let own = [("repo", self.repo.as_str()), ("dir", top.as_str())];
        from_key(
            &["verify.checkout", kind].join("."),
            &[&own, values].concat(),
        )
    }

    fn git(&self, dir: &Path, args: &[&str]) -> R<String> {
        let o = ask(dir, args)?;
        match o.ok {
            true => Ok(o.stdout),
            false => Err(self.no("git", &[("stderr", &o.stderr)])),
        }
    }

    /// The commit `commit` of the repository at `from`, in a new repository at `at`. `below` is the path of a submodule.
    /// Gives in words what this machine does not hold: the checkout has the same gap as the project's folder.
    fn fill(&self, from: &Path, at: &Path, commit: &str, below: &str) -> R<Vec<String>> {
        if !has_commit(from, commit) {
            return Err(self.no("no_commit", &[("commit", commit)]));
        }
        let of_git = |name: &str| {
            let args = ["rev-parse", "--path-format=absolute", "--git-path", name];
            self.git(from, &args).map(PathBuf::from)
        };
        let common = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let common = PathBuf::from(self.git(from, &common)?);
        let format = self.git(from, &["rev-parse", "--show-object-format"])?;
        let format = ["--object-format=", &format].concat();
        fs::create_dir_all(at)?;
        self.git(at, &["init", "-q", "--template=", &format])?;
        let own = at.join(".git");
        fs::create_dir_all(own.join("objects/info"))?;
        fs::create_dir_all(own.join("info"))?;
        let objects = format!("{}\n", of_git("objects")?.display());
        fs::write(own.join("objects/info/alternates"), objects)?;
        for name in ["shallow", "info/exclude", "info/attributes"] {
            let file = of_git(name)?;
            if file.is_file() {
                fs::copy(file, own.join(name))?;
            }
        }
        let tags = [
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/tags",
        ];
        let tags = self.git(from, &tags)?;
        if !tags.is_empty() {
            fs::write(own.join("packed-refs"), tags + "\n")?;
        }
        self.git(at, &["update-ref", "--no-deref", "HEAD", commit])?;
        self.git(at, &["read-tree", commit])?;
        self.settings(from, at, &common)?;
        let entries = self.git(at, &["ls-files", "-s", "-z"])?;
        let absent = self.never_fetched(from, at, commit, &entries)?;
        let large = self.large_files(from, at, &common.join("lfs"), &absent)?;
        if self.files {
            // It passes over the files that are marked as absent.
            self.git(at, &["checkout-index", "-a", "-f", "-u"])?;
        }
        let mut gaps: Vec<String> =
            some_files("verify.gap.files", absent.len(), absent.first().copied())
                .into_iter()
                .chain(large)
                .collect();
        if !below.is_empty() {
            let of = |gap: &String| t("verify.gap.in", &[("path", below), ("gap", gap)]);
            gaps = gaps.iter().map(of).collect();
        }
        gaps.extend(self.submodules(from, at, commit, below, &common, &entries)?);
        Ok(gaps)
    }

    /// The settings of the project's repository that say how files are written, read and ignored. A filter may keep a
    /// file of its own in git's folder, such as a key, so what git does not know there is linked beside them.
    fn settings(&self, from: &Path, at: &Path, common: &Path) -> R<()> {
        let theirs = ask(from, &["config", "-z", "--get-regexp", OF_FILES])?;
        let mut filters = false;
        for (name, value) in theirs.stdout.split('\0').filter_map(|e| e.split_once('\n')) {
            if name.starts_with("filter.lfs.") {
                continue;
            }
            filters |= name.starts_with("filter.");
            // A path is meant from the project's folder.
            let there = from.join(value);
            let is_path = name.ends_with("file") && !value.starts_with('~') && there.is_file();
            let there = there.to_string_lossy();
            self.git(at, &["config", name, if is_path { &there } else { value }])?;
        }
        for found in fs::read_dir(common).into_iter().flatten().flatten() {
            let (name, own) = (found.file_name(), at.join(".git").join(found.file_name()));
            let known = name.to_str().is_none_or(|n| {
                GITS_OWN.contains(&n)
                    || FOR_A_WHILE.iter().any(|w| n.starts_with(w))
                    || n.ends_with(".lock")
                    || n == n.to_uppercase()
            });
            if filters && !known && !own.exists() {
                std::os::unix::fs::symlink(found.path(), own)?;
            }
        }
        Ok(())
    }

    /// A filter for the files kept with Git LFS that takes the contents from the project's store, so that it needs
    /// neither the program nor the network.
    fn large_files(
        &self,
        from: &Path,
        at: &Path,
        store: &Path,
        absent: &[&str],
    ) -> R<Option<String>> {
        let kept = self.git(at, &["ls-files", "-s", "-z", "--", ":(attr:filter=lfs)"])?;
        // `<mode> <blob> <stage><tab><path>`
        let kept: Vec<(&str, &str)> = kept
            .split('\0')
            .filter_map(|e| e.split_once('\t'))
            .filter_map(|(head, path)| Some((head.split(' ').nth(1)?, path)))
            .filter(|(_, path)| !absent.contains(path))
            .collect();
        if kept.is_empty() {
            return Ok(None);
        }
        let named = ask(from, &["config", "--get", "lfs.storage"])?.stdout;
        let store = match named.as_str() {
            "" => store.to_path_buf(),
            named => store.with_file_name(named),
        };
        let store = store.join("objects");
        let mut gone: (usize, Option<&str>) = (0, None);
        for some in kept.chunks(200) {
            let blobs: Vec<&str> = some.iter().map(|(blob, _)| *blob).collect();
            let texts = self.git(at, &[&["show"][..], &blobs].concat())?;
            if let Some(first) = texts.lines().find(|l| l.starts_with("version ")) {
                self.git(at, &["config", "filter.lfs.version", first])?;
            }
            let is_gone = |oid: &&str| {
                let fits = oid.len() == 64 && oid.is_ascii();
                fits && !store.join(&oid[..2]).join(&oid[2..4]).join(oid).is_file()
            };
            let named = texts.lines().filter_map(|l| l.strip_prefix("oid sha256:"));
            let missing: Vec<&str> = named.filter(is_gone).collect();
            // The pointers come without their paths, so the first is looked for.
            for (blob, path) in some.iter().filter(|_| !missing.is_empty()) {
                if gone.1.is_some() {
                    break;
                }
                let text = self.git(at, &["cat-file", "blob", blob])?;
                let is_it = missing.iter().any(|oid| text.contains(oid));
                gone.1 = is_it.then_some(*path);
            }
            gone.0 += missing.len();
        }
        let store = store.to_string_lossy();
        for (name, value) in [
            ("filter.lfs.store", &*store),
            ("filter.lfs.smudge", LFS_SMUDGE),
            ("filter.lfs.clean", LFS_CLEAN),
        ] {
            self.git(at, &["config", name, value])?;
        }
        self.git(at, &["config", "filter.lfs.required", "true"])?;
        Ok(some_files("verify.gap.lfs", gone.0, gone.1))
    }

    /// The files whose contents a partial clone never fetched. They are marked, so that git misses nothing.
    fn never_fetched<'a>(
        &self,
        from: &Path,
        at: &Path,
        commit: &str,
        entries: &'a str,
    ) -> R<Vec<&'a str>> {
        let partial = ask(from, &["config", "--get-regexp", r"^remote\..*\.promisor$"])?;
        if partial.stdout.is_empty() {
            return Ok(Vec::new());
        }
        let args = [
            "rev-list",
            "--objects",
            "--missing=print",
            "--no-walk",
            commit,
        ];
        let all = self.git(from, &args)?;
        let missing: HashSet<&str> = all.lines().filter_map(|l| l.strip_prefix('?')).collect();
        let absent: Vec<&str> = entries
            .split('\0')
            .filter_map(|e| e.split_once('\t'))
            .filter(|(head, _)| {
                head.split(' ')
                    .nth(1)
                    .is_some_and(|blob| missing.contains(blob))
            })
            .map(|(_, path)| path)
            .collect();
        for (name, value) in [
            ("core.repositoryformatversion", "1"),
            ("extensions.partialClone", "origin"),
            ("remote.origin.promisor", "true"),
        ] {
            self.git(at, &["config", name, value])?;
        }
        for some in absent.chunks(500) {
            self.git(
                at,
                &[&["update-index", "--skip-worktree", "--"][..], some].concat(),
            )?;
        }
        Ok(absent)
    }

    /// Fills each submodule that `.gitmodules` names from its checkout in the project, or from what git kept of it.
    fn submodules(
        &self,
        from: &Path,
        at: &Path,
        commit: &str,
        below: &str,
        common: &Path,
        entries: &str,
    ) -> R<Vec<String>> {
        let links: Vec<(&str, &str)> = entries
            .split('\0')
            .filter_map(|e| e.strip_prefix("160000 ")?.split_once('\t'))
            .filter_map(|(head, path)| Some((head.split(' ').next()?, path)))
            .filter(|(_, path)| self.whole || !below.is_empty() || !content::is_engines(path))
            .collect();
        if links.is_empty() {
            return Ok(Vec::new());
        }
        let file = [commit, ":.gitmodules"].concat();
        let names = r"^submodule\..*\.path$";
        let args = ["config", "-z", "--blob", &file, "--get-regexp", names];
        let named = ask(at, &args)?.stdout;
        let mut gaps = Vec::new();
        for (commit, path) in links {
            // One that the file does not name is an empty folder in every checkout.
            let name = named.split('\0').filter_map(|e| e.split_once('\n'));
            let Some((name, _)) = name.into_iter().find(|(_, at)| *at == path) else {
                continue;
            };
            let name = name
                .trim_start_matches("submodule.")
                .trim_end_matches(".path");
            let shown = Path::new(below).join(path).to_string_lossy().into_owned();
            // A linked worktree keeps its submodules apart from those of the main checkout.
            let trees = fs::read_dir(common.join("worktrees"))
                .into_iter()
                .flatten()
                .flatten();
            let kept = std::iter::once(common.to_path_buf()).chain(trees.map(|t| t.path()));
            let kept = kept.map(|git| git.join("modules").join(name));
            // One of them may lack a submodule of the submodule that another has: the fullest is taken.
            let mut best: Option<(Vec<String>, PathBuf)> = None;
            let to = at.join(path);
            let fill = |from: &Path| {
                let _ = fs::remove_dir_all(&to);
                self.fill(from, &to, commit, &shown)
            };
            let mut last = PathBuf::new();
            for from in std::iter::once(from.join(path)).chain(kept) {
                let is_git = git_dir_of(&from).is_some() || from.join("objects").is_dir();
                if !is_git || !has_commit(&from, commit) {
                    continue;
                }
                let lacks = fill(&from)?;
                last.clone_from(&from);
                if best.as_ref().is_none_or(|(b, _)| lacks.len() < b.len()) {
                    best = Some((lacks, from));
                }
                if best.as_ref().is_some_and(|(b, _)| b.is_empty()) {
                    break;
                }
            }
            match best {
                None => gaps.push(t(
                    "verify.gap.submodule",
                    &[("path", &shown), ("commit", commit)],
                )),
                Some((lacks, from)) => {
                    if from != last {
                        fill(&from)?;
                    }
                    gaps.extend(lacks);
                }
            }
        }
        Ok(gaps)
    }
}

/// How many files are missing and one of them, in words; nothing when none is.
fn some_files(key: &str, count: usize, first: Option<&str>) -> Option<String> {
    Some(t(key, &[("count", &count.to_string()), ("path", first?)]))
}

fn has_commit(dir: &Path, commit: &str) -> bool {
    let object = [commit, "^{commit}"].concat();
    ask(dir, &["cat-file", "-e", &object]).is_ok_and(|o| o.ok)
}

/// Asks git in a checkout, or in the folder that git keeps of a submodule. The settings of such a folder name a
/// checkout that may be gone, so git is told to use the folder itself.
fn ask(dir: &Path, args: &[&str]) -> R<gitx::Out> {
    if git_dir_of(dir).is_some() || !dir.join("objects").is_dir() {
        return gitx::run(dir, args, &[]);
    }
    let itself = ["--git-dir=.", "--work-tree=."];
    gitx::run(dir, &[&itself[..], args].concat(), &[])
}

/// The settings that `Making::settings` takes over.
const OF_FILES: &str = r"^(filter\..*|core\.(excludesfile|attributesfile|autocrlf|eol|safecrlf|filemode|ignorecase|symlinks|precomposeunicode))$";

/// How the names of files begin that git or this engine makes there for a while.
const FOR_A_WHILE: [&str; 4] = ["bf-", "sharedindex.", "fsmonitor--", "index."];

/// What git itself keeps in its folder, besides the names in capitals.
const GITS_OWN: [&str; 21] = [
    "branches",
    "config",
    "config.worktree",
    "description",
    "hooks",
    "index",
    "info",
    "lfs",
    "logs",
    "modules",
    "objects",
    "packed-refs",
    "refs",
    "rr-cache",
    "shallow",
    "worktrees",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
    "reftable",
    "gc.pid",
];

const LFS_SMUDGE: &str = include_str!("lfs-smudge.sh");
const LFS_CLEAN: &str = include_str!("lfs-clean.sh");
