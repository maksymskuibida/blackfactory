//! The content a verification is bound to: for each repository its commit and the hash of its files.
//!
//! The hash of files is the one a receipt carries (`Project::content_hash`: the git tree of the working
//! files without operating-system junk). In a project that is its own code repository, `factory/` and
//! `.bf/` are left out too, since they hold the factory's own files. A code repository of a workspace is
//! hashed whole. A clean checkout of a commit has the same hash as the commit's own tree with the same
//! things left out, so the content named at the start of a verification can be taken from a commit
//! without a checkout.
//!
//! Two contents are the same when the files are the same in every repository. The commit is carried
//! so that a page can show it; it is not compared.

use crate::gitx;
use crate::refusal::{err, from_key, R};
use crate::store::{git_dir_of, Project};
use crate::strings;
use std::fs;
use std::path::{Path, PathBuf};

/// One repository's part of a content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub repo: String,
    pub commit: String,
    pub files_hash: String,
}

/// A repository and the folder it is looked at in.
#[derive(Clone, Debug)]
pub struct Place {
    pub repo: String,
    pub dir: PathBuf,
    /// The repository's own `factory/` and `.bf/` count as its files: it is a code repository of a workspace.
    pub whole: bool,
}

/// The full id of the commit a folder stands on.
pub fn head_commit(dir: &Path) -> R<String> {
    let o = gitx::run(dir, &["rev-parse", "HEAD"], &[])?;
    if !o.ok || o.stdout.trim().is_empty() {
        return Err(err(strings::t(
            "verify.content.no_head",
            &[("dir", &dir.display().to_string())],
        )));
    }
    Ok(o.stdout.trim().to_string())
}

/// The hash of the files of `commit`, taken the way `gitx::workdir_hash` takes the hash of a folder:
/// the commit's tree in a temporary index, the junk taken out (and, unless the repository is hashed
/// `whole`, the engine's folders), `write-tree`. It writes no ref, no file of the working copy and no real
/// index.
pub fn tree_files_hash(dir: &Path, commit: &str, whole: bool) -> R<String> {
    let gitdir = git_dir_of(dir).ok_or_else(|| {
        err(strings::t(
            "verify.content.no_repo",
            &[("dir", &dir.display().to_string())],
        ))
    })?;
    let tmp = gitdir.join(format!("bf-verify-index-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let tmp_s = tmp.to_string_lossy().to_string();
    let envs = [("GIT_INDEX_FILE", tmp_s.as_str())];
    let result = (|| -> R<String> {
        let o = gitx::run(dir, &["read-tree", commit], &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "verify.content.read_tree",
                &[("commit", commit), ("stderr", &o.stderr)],
            )));
        }
        // Without `-f` git keeps an entry that differs from both the file on disk and HEAD, which is so for another
        // branch as soon as something below `factory/` changed. The index is a temporary one, so nothing is lost.
        let mut rm: Vec<String> = ["rm", "-r", "-f", "--cached", "-q", "--ignore-unmatch", "--"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        rm.extend(gitx::OS_JUNK_GLOBS.iter().map(|g| format!(":(glob){g}")));
        if !whole {
            rm.push("factory".into());
            rm.push(".bf".into());
        }
        let args: Vec<&str> = rm.iter().map(|s| s.as_str()).collect();
        let o = gitx::run(dir, &args, &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "verify.content.read_tree",
                &[("commit", commit), ("stderr", &o.stderr)],
            )));
        }
        // A partial clone lacks contents that the tree names. The hash is the same without them.
        let o = gitx::run(dir, &["write-tree", "--missing-ok"], &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "verify.content.read_tree",
                &[("commit", commit), ("stderr", &o.stderr)],
            )));
        }
        Ok(o.stdout.trim().to_string())
    })();
    let _ = fs::remove_file(&tmp);
    result
}

/// What of a folder `git add` may pass over: whether a file carries a mark or the checkout is sparse, and
/// the submodules.
struct Blind {
    files: bool,
    submodules: Vec<String>,
}

fn blind_spots(dir: &Path) -> R<Blind> {
    let entries = gitx::run(dir, &["ls-files", "-v", "-s", "-z"], &[])?;
    let sparse = gitx::run(
        dir,
        &["config", "--type=bool", "--get", "core.sparseCheckout"],
        &[],
    )?;
    let mut out = Blind {
        // Git shows no mark for a file that lies outside the folders of a sparse checkout and is on disk.
        files: sparse.stdout.trim() == "true",
        submodules: Vec::new(),
    };
    for entry in entries.stdout.split('\0') {
        // `H 100644 <blob> 0<tab>path`; a small letter or an S is a mark.
        let Some((head, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut words = head.split(' ');
        let tag = words.next().unwrap_or("");
        out.files |= tag.chars().all(|c| c.is_ascii_lowercase() || c == 'S');
        if words.next() == Some("160000") {
            out.submodules.push(path.to_string());
        }
    }
    Ok(out)
}

/// Whether a path lies in the engine's own folders, which the hash leaves out.
pub(crate) fn is_engines(path: &str) -> bool {
    ["factory", ".bf"].iter().any(|own| {
        path.strip_prefix(own)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// The files that differ between two commits, each with git's letter for what became of it. None when git does not say, as
/// in a checkout that does not hold the older commit.
pub fn files_between(place: &Place, old: &str, new: &str) -> Option<Vec<(char, String)>> {
    let mut args = vec!["diff-tree", "-r", "-z", "--no-renames", "--name-status"];
    args.extend([old, new, "--", "."]);
    let junk = gitx::junk_excludes();
    args.extend(junk.iter().map(String::as_str));
    let said = gitx::run(&place.dir, &args, &[]).ok().filter(|o| o.ok)?;
    let words: Vec<&str> = said.stdout.split('\0').collect();
    let files = words.as_chunks::<2>().0.iter();
    let files = files.filter_map(|pair| Some((pair[0].chars().next()?, pair[1].to_string())));
    let files = files.filter(|(_, path)| place.whole || !is_engines(path));
    Some(files.collect())
}

/// The edits inside the submodules, one line for each that has some.
fn submodule_edits(dir: &Path, submodules: &[String]) -> R<String> {
    let mut out = String::new();
    for sub in submodules {
        let inner = dir.join(sub);
        if inner.join(".git").exists() {
            let disk = disk_hash(&inner, true)?;
            if disk != tree_files_hash(&inner, &head_commit(&inner)?, true)? {
                out.push_str(&format!("{sub} {disk}\n"));
            }
        } else if fs::read_dir(&inner).is_ok_and(|mut d| d.next().is_some()) {
            // One that was never checked out is an empty folder. Files there belong to no commit.
            out.push_str(&format!("{sub} without git\n"));
        }
    }
    Ok(out)
}

/// The edits of the files on disk against the commit, read through an index made from the commit: it holds
/// no mark, so git looks at every file. A file that is not on disk is no edit here: a sparse checkout leaves
/// files out, and a file deleted from an ordinary one is seen without this.
fn unmarked_edits(dir: &Path, whole: bool) -> R<String> {
    let Some(gitdir) = git_dir_of(dir) else {
        return Ok(String::new());
    };
    let tmp = gitdir.join(format!("bf-marks-index-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let tmp_s = tmp.to_string_lossy().to_string();
    let envs = [("GIT_INDEX_FILE", tmp_s.as_str())];
    let junk = gitx::junk_excludes();
    let mut add = vec!["add", "-A", "--sparse", "--", "."];
    add.extend(junk.iter().map(String::as_str));
    let result = (|| -> R<String> {
        let mut said = String::new();
        for args in [
            &["read-tree", "HEAD"][..],
            &add,
            &["diff-index", "--cached", "-z", "--no-renames", "HEAD"],
        ] {
            let o = gitx::run(dir, args, &envs)?;
            if !o.ok {
                return Err(err(strings::t(
                    "verify.content.read_folder",
                    &[("dir", &dir.display().to_string()), ("stderr", &o.stderr)],
                )));
            }
            said = o.stdout;
        }
        Ok(said)
    })();
    let _ = fs::remove_file(&tmp);
    let said = result?;
    // `:<modes> <blobs> <letter>`, then the path.
    let words: Vec<&str> = said.split('\0').collect();
    Ok(words
        .chunks(2)
        .filter_map(|pair| match pair {
            [change, path] => Some((*change, *path)),
            _ => None,
        })
        .filter(|(change, _)| !change.ends_with('D'))
        .filter(|(_, path)| whole || !is_engines(path))
        .map(|(change, path)| format!("{change} {path}\n"))
        .collect())
}

/// The files marked assume-unchanged that are gone from the disk.
fn marked_and_gone(dir: &Path, whole: bool) -> R<String> {
    let o = gitx::run(dir, &["ls-files", "-v", "-z"], &[])?;
    Ok(o.stdout
        .split('\0')
        .filter_map(|entry| entry.split_once(' '))
        .filter(|(tag, _)| *tag == "h")
        .filter(|(_, path)| whole || !is_engines(path))
        .filter(|(_, path)| dir.join(path).symlink_metadata().is_err())
        .map(|(_, path)| format!("{path} gone\n"))
        .collect())
}

/// The edits on disk that git's own look at the folder passes over, as one text; empty when there are none.
fn hidden_edits(dir: &Path, whole: bool) -> R<String> {
    let mut blind = blind_spots(dir)?;
    if !whole {
        blind.submodules.retain(|path| !is_engines(path));
    }
    let mut out = submodule_edits(dir, &blind.submodules)?;
    if blind.files {
        out.push_str(&unmarked_edits(dir, whole)?);
        out.push_str(&marked_and_gone(dir, whole)?);
    }
    Ok(out)
}

/// The hash of the files on disk, uncommitted and untracked ones included. It is the hash of the commit's
/// files for a clean checkout. An edit that git does not see by itself (inside a submodule, or of a file
/// marked assume-unchanged or skip-worktree) gives another hash too.
pub fn disk_hash(dir: &Path, whole: bool) -> R<String> {
    let hidden = hidden_edits(dir, whole)?;
    let seen = match gitx::workdir_hash(dir, !whole) {
        // In a sparse checkout git stops at a new file outside the folders. It is among the hidden edits.
        Err(_) if !hidden.is_empty() => String::new(),
        other => other?,
    };
    Ok(if hidden.is_empty() {
        seen
    } else {
        crate::util::sha256_hex(format!("{seen}\n{hidden}").as_bytes())
    })
}

/// The content named at the start of a verification: each repository's commit and the hash of that
/// commit's files. Uncommitted files of the folder are not part of it.
pub fn at_start(places: &[Place]) -> R<Vec<Found>> {
    let mut out = Vec::new();
    for p in places {
        let commit = head_commit(&p.dir)?;
        let files_hash = tree_files_hash(&p.dir, &commit, p.whole)?;
        out.push(Found {
            repo: p.repo.clone(),
            commit,
            files_hash,
        });
    }
    out.sort_by(|a, b| a.repo.cmp(&b.repo));
    Ok(out)
}

/// The content of the folders as they are now: the commit each stands on and the hash of the files
/// that are on disk, uncommitted and untracked ones included.
pub fn now(places: &[Place]) -> R<Vec<Found>> {
    let mut out = Vec::new();
    for p in places {
        out.push(Found {
            repo: p.repo.clone(),
            commit: head_commit(&p.dir)?,
            files_hash: disk_hash(&p.dir, p.whole)?,
        });
    }
    out.sort_by(|a, b| a.repo.cmp(&b.repo));
    Ok(out)
}

/// The git folder that a checkout shares with every other worktree of its repository.
fn common_dir(top: &Path) -> Option<PathBuf> {
    let gitdir = git_dir_of(top)?;
    let shared = match fs::read_to_string(gitdir.join("commondir")) {
        Ok(rel) => gitdir.join(rel.trim()),
        Err(_) => gitdir,
    };
    fs::canonicalize(shared).ok()
}

/// A folder a caller named, as an absolute path, so that git and the engine mean the same one.
pub fn absolute(dir: &str) -> PathBuf {
    let dir = PathBuf::from(dir);
    fs::canonicalize(&dir)
        .or_else(|_| std::path::absolute(&dir))
        .unwrap_or(dir)
}

/// The lines git prints, or none when it cannot.
fn lines_of(dir: &Path, args: &[&str]) -> Vec<String> {
    gitx::run(dir, args, &[])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// The places a repository is fetched from, a folder by its real path.
fn origins(dir: &Path) -> Vec<String> {
    lines_of(dir, &["config", "--get-regexp", r"^remote\..*\.url$"])
        .iter()
        .filter_map(|l| l.split_once(' '))
        .map(|(_, url)| {
            let path = url.strip_prefix("file://").unwrap_or(url);
            fs::canonicalize(path)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| url.trim_end_matches(".git").to_string())
        })
        .collect()
}

/// Refuse a folder that is no checkout of the repository it is named for: the two share no commit, and one
/// is not fetched from the other or from the same place (a shallow clone may hold one new commit alone).
pub fn same_history(p: &Project, place: &Place) -> R<()> {
    let main = p.repo(&place.repo)?.path.clone();
    let (theirs, ours) = (head_commit(&place.dir)?, head_commit(&main)?);
    let knows = |dir: &Path, commit: &str| {
        let object = [commit, "^{commit}"].concat();
        gitx::run(dir, &["cat-file", "-e", &object], &[]).is_ok_and(|o| o.ok)
    };
    let shared_commit = || {
        let ours = lines_of(&main, &["rev-list", "--all", "HEAD"]);
        let ours: std::collections::HashSet<&String> = ours.iter().collect();
        lines_of(&place.dir, &["rev-list", "HEAD"])
            .iter()
            .any(|c| ours.contains(c))
    };
    let same_origin = || {
        let mut ours = origins(&main);
        ours.extend(fs::canonicalize(&main).map(|m| m.display().to_string()));
        origins(&place.dir).iter().any(|o| ours.contains(o))
    };
    if knows(&main, &theirs) || knows(&place.dir, &ours) || shared_commit() || same_origin() {
        return Ok(());
    }
    Err(from_key(
        "verify.dirs.other_repo",
        &[
            ("dir", &place.dir.display().to_string()),
            ("repo", &place.repo),
        ],
    ))
}

/// The folders named with `--dir`: `NAME=PATH`, or a bare `PATH` when the project has one repository.
/// A folder that names no repository of the project is refused.
pub fn named_dirs(p: &Project, dirs: &[String]) -> R<Vec<Place>> {
    if let ([_], [_, _, ..]) = (p.repos.as_slice(), dirs) {
        return Err(from_key("verify.dirs.one_repo", &[]));
    }
    dirs.iter()
        .map(|d| {
            let named = d
                .split_once('=')
                .filter(|(name, _)| p.repos.iter().any(|r| r.name == *name));
            let (repo, dir) = match (named, p.repos.as_slice()) {
                (Some((name, path)), _) => (name.to_string(), path),
                (None, [only]) => (only.name.clone(), d.as_str()),
                _ => return Err(from_key("verify.dirs.name_repos", &[("dir", d)])),
            };
            let place = Place {
                repo,
                dir: absolute(dir),
                whole: p.workspace,
            };
            same_history(p, &place)?;
            Ok(place)
        })
        .collect()
}

/// The code repositories of the project and the folders they are looked at in: the folder named for a
/// repository; else the checkout the command stands in, when it is a worktree of that repository; else the
/// repository's main checkout. Work on a branch in a worktree is so read where it is.
pub fn places_of(p: &Project, dirs: &[String]) -> R<Vec<Place>> {
    let named = named_dirs(p, dirs)?;
    let here = common_dir(&p.top);
    Ok(p.repos
        .iter()
        .map(|r| {
            if let Some(place) = named.iter().rev().find(|n| n.repo == r.name) {
                return place.clone();
            }
            let stands_in = here.is_some() && here == common_dir(&r.path);
            Place {
                repo: r.name.clone(),
                dir: if stands_in { &p.top } else { &r.path }.clone(),
                whole: p.workspace,
            }
        })
        .collect())
}

/// The found parts as the content the deciding function reads.
pub fn into_content(found: Vec<Found>, clean: bool) -> crate::flow::decide::Content {
    crate::flow::decide::Content {
        repos: found
            .into_iter()
            .map(|f| crate::flow::decide::RepoContent {
                repo: f.repo,
                commit: f.commit,
                files_hash: f.files_hash,
            })
            .collect(),
        clean,
    }
}

/// The content a verification is started for: the commits as they are, with the hash of each commit's own
/// files, so it never depends on uncommitted files of the asker.
pub fn started_content(places: &[Place]) -> R<crate::flow::decide::Content> {
    Ok(into_content(at_start(places)?, true))
}

/// The content of the folders as they are, and whether each is a clean checkout of the commit it stands on.
pub fn folder_content(places: &[Place]) -> R<crate::flow::decide::Content> {
    let found = now(places)?;
    let mut clean = true;
    for f in &found {
        if let Some(place) = places.iter().find(|pl| pl.repo == f.repo) {
            if tree_files_hash(&place.dir, &f.commit, place.whole)? != f.files_hash {
                clean = false;
            }
        }
    }
    Ok(into_content(found, clean))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Whether two contents are the same: the same repositories with the same files.
    fn same_files(a: &[Found], b: &[Found]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| x.repo == y.repo && x.files_hash == y.files_hash)
    }

    /// Whether the files on disk are the files of the content named, in every repository.
    fn holds(places: &[Place], wanted: &[Found]) -> bool {
        same_files(&now(places).unwrap(), wanted)
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    fn put(top: &Path, rel: &str, text: &str) {
        let p = top.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn init(top: &Path) {
        git(top, &["init", "-q"]);
        git(top, &["config", "user.email", "t@example.com"]);
        git(top, &["config", "user.name", "t"]);
    }

    /// A repository that tracks junk and a `factory/` file besides real files, with one commit.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let top = d.path().to_path_buf();
        init(&top);
        put(&top, "src/a.txt", "a\n");
        put(&top, "src/.DS_Store", "junk\n");
        put(&top, "factory/state.toml", "x = 1\n");
        put(&top, ".bf/guard.json", "{}\n");
        git(&top, &["add", "-A"]);
        git(&top, &["commit", "-q", "-m", "one"]);
        (d, top)
    }

    fn place(name: &str, dir: &Path) -> Place {
        Place {
            repo: name.to_string(),
            dir: dir.to_path_buf(),
            whole: false,
        }
    }

    #[test]
    fn the_files_of_a_commit_are_the_files_of_a_clean_checkout_of_it() {
        let (_d, top) = repo();
        let commit = head_commit(&top).unwrap();
        let from_commit = tree_files_hash(&top, &commit, false).unwrap();
        let from_folder = now(&[place("r", &top)]).unwrap();
        assert_eq!(from_folder[0].files_hash, from_commit);
        assert_eq!(from_folder[0].commit, commit);

        // A real clone of the commit, which brings the tracked junk and `factory/` along, has the same hash.
        let dest = tempfile::tempdir().unwrap();
        let clone = dest.path().join("c");
        git(
            dest.path(),
            &[
                "clone",
                "-q",
                top.to_str().unwrap(),
                clone.to_str().unwrap(),
            ],
        );
        let wanted = at_start(&[place("r", &top)]).unwrap();
        assert!(holds(&[place("r", &clone)], &wanted));
    }

    #[test]
    fn a_change_a_new_file_or_a_new_commit_with_other_files_is_other_content() {
        let (_d, top) = repo();
        let wanted = at_start(&[place("r", &top)]).unwrap();
        assert!(holds(&[place("r", &top)], &wanted));

        // An uncommitted edit.
        put(&top, "src/a.txt", "changed\n");
        assert!(!holds(&[place("r", &top)], &wanted));
        git(&top, &["checkout", "--", "src/a.txt"]);
        assert!(holds(&[place("r", &top)], &wanted));

        // An untracked file that is not ignored.
        put(&top, "src/new.txt", "n\n");
        assert!(!holds(&[place("r", &top)], &wanted));
        fs::remove_file(top.join("src/new.txt")).unwrap();

        // Junk, the engine's folders and ignored files change nothing.
        put(&top, "src/._a.txt", "junk\n");
        put(&top, "factory/more.toml", "y = 2\n");
        assert!(holds(&[place("r", &top)], &wanted));

        // A new commit with other files is other content.
        put(&top, "src/a.txt", "two\n");
        git(&top, &["commit", "-qam", "two"]);
        assert!(!holds(&[place("r", &top)], &wanted));
    }

    #[test]
    fn another_commit_is_hashed_whatever_the_checkout_and_its_index_hold_below_the_factory() {
        let (_d, top) = repo();
        let old = head_commit(&top).unwrap();
        let wanted = tree_files_hash(&top, &old, false).unwrap();
        put(&top, "factory/state.toml", "x = 2\n");
        put(&top, "src/.DS_Store", "more junk\n");
        git(&top, &["commit", "-qam", "two"]);
        put(&top, "factory/state.toml", "x = 3\n");
        put(&top, "src/.DS_Store", "other junk\n");
        assert_eq!(tree_files_hash(&top, &old, false).unwrap(), wanted);
        // Added to the index and changed again: the index, the disk and HEAD hold three texts.
        git(&top, &["add", "-A"]);
        put(&top, "factory/state.toml", "x = 4\n");
        put(&top, "src/.DS_Store", "last junk\n");
        assert_eq!(disk_hash(&top, false).unwrap(), wanted);
    }

    #[test]
    fn the_same_files_under_another_commit_are_the_same_content() {
        let (_d, top) = repo();
        let before = at_start(&[place("r", &top)]).unwrap();
        git(&top, &["commit", "-q", "--amend", "-m", "reworded"]);
        let after = at_start(&[place("r", &top)]).unwrap();
        assert_ne!(before[0].commit, after[0].commit);
        assert!(same_files(&before, &after));
    }

    #[test]
    fn two_repositories_are_listed_by_name_and_both_must_match() {
        let (_d1, one) = repo();
        let (_d2, two) = repo();
        put(&two, "src/b.txt", "b\n");
        git(&two, &["add", "-A"]);
        git(&two, &["commit", "-q", "-m", "b"]);
        let places = [place("zeta", &one), place("alpha", &two)];
        let wanted = at_start(&places).unwrap();
        assert_eq!(wanted[0].repo, "alpha");
        assert_eq!(wanted[1].repo, "zeta");
        assert!(holds(&places, &wanted));
        put(&one, "src/a.txt", "dirty\n");
        assert!(!holds(&places, &wanted));
    }

    #[test]
    fn a_folder_that_is_no_repository_is_an_input_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(head_commit(d.path()).is_err());
        assert!(tree_files_hash(d.path(), "HEAD", false).is_err());
    }

    #[test]
    fn a_repository_hashed_whole_sees_its_own_factory_folder_from_the_commit_and_from_the_folder() {
        let (_d, top) = repo();
        let whole = [Place {
            whole: true,
            ..place("r", &top)
        }];
        let wanted = at_start(&whole).unwrap();
        assert_ne!(
            wanted[0].files_hash,
            at_start(&[place("r", &top)]).unwrap()[0].files_hash
        );
        assert!(holds(&whole, &wanted));
        assert!(folder_content(&whole).unwrap().clean);
        put(&top, "factory/state.toml", "x = 2\n");
        assert!(!holds(&whole, &wanted));
        assert!(!folder_content(&whole).unwrap().clean);
        git(&top, &["commit", "-qam", "the folder of its own"]);
        assert!(!same_files(&wanted, &at_start(&whole).unwrap()));
    }

    #[test]
    fn the_worktrees_of_a_repository_share_one_git_folder_and_another_repository_has_its_own() {
        let (_d, top) = repo();
        let (_o, other) = repo();
        let side = tempfile::tempdir().unwrap();
        let tree = side.path().join("tree");
        git(
            &top,
            &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()],
        );
        assert!(common_dir(&top).is_some());
        assert_eq!(common_dir(&top), common_dir(&tree));
        assert_ne!(common_dir(&top), common_dir(&other));
        assert_eq!(common_dir(side.path()), None);
    }
}
