//! The content a verification is bound to: for each repository its commit and the hash of its files.
//!
//! The hash of files is the one a receipt carries (`gitx::content_hash`: the git tree of the working
//! files, leaving out `factory/`, `.bf/` and operating-system junk). A clean checkout of a commit has
//! the same hash as the commit's own tree with the same things left out, so the content named at the
//! start of a verification can be taken from a commit without a checkout.
//!
//! Two contents are the same when the files are the same in every repository. The commit is carried
//! so that a page can show it; it is not compared.

use crate::gitx;
use crate::refusal::{err, R};
use crate::store::git_dir_of;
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

/// The hash of the files of `commit`, taken the way `gitx::content_hash` takes the hash of a folder:
/// the commit's tree in a temporary index, the junk and the engine's folders taken out, `write-tree`.
/// It writes no ref, no file of the working copy and no real index.
pub fn tree_files_hash(dir: &Path, commit: &str) -> R<String> {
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
        let mut rm: Vec<String> = ["rm", "-r", "--cached", "-q", "--ignore-unmatch", "--"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        rm.extend(gitx::OS_JUNK_GLOBS.iter().map(|g| format!(":(glob){g}")));
        rm.push("factory".into());
        rm.push(".bf".into());
        let args: Vec<&str> = rm.iter().map(|s| s.as_str()).collect();
        let o = gitx::run(dir, &args, &envs)?;
        if !o.ok {
            return Err(err(strings::t(
                "verify.content.read_tree",
                &[("commit", commit), ("stderr", &o.stderr)],
            )));
        }
        let o = gitx::run(dir, &["write-tree"], &envs)?;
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

/// The content named at the start of a verification: each repository's commit and the hash of that
/// commit's files. Uncommitted files of the folder are not part of it.
pub fn at_start(places: &[Place]) -> R<Vec<Found>> {
    let mut out = Vec::new();
    for p in places {
        let commit = head_commit(&p.dir)?;
        let files_hash = tree_files_hash(&p.dir, &commit)?;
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
            files_hash: gitx::content_hash(&p.dir)?,
        });
    }
    out.sort_by(|a, b| a.repo.cmp(&b.repo));
    Ok(out)
}

/// Whether two contents are the same: the same repositories with the same files.
pub fn same_files(a: &[Found], b: &[Found]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.repo == y.repo && x.files_hash == y.files_hash)
}

/// Whether the folders are a clean checkout of `wanted`: the files on disk are the files of the content
/// named, in every repository. Dirty and untracked files change the hash of the disk, so one comparison
/// covers them.
pub fn clean_checkout(places: &[Place], wanted: &[Found]) -> R<bool> {
    Ok(same_files(&now(places)?, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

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
        }
    }

    #[test]
    fn the_files_of_a_commit_are_the_files_of_a_clean_checkout_of_it() {
        let (_d, top) = repo();
        let commit = head_commit(&top).unwrap();
        let from_commit = tree_files_hash(&top, &commit).unwrap();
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
        assert!(clean_checkout(&[place("r", &clone)], &wanted).unwrap());
    }

    #[test]
    fn a_change_a_new_file_or_a_new_commit_with_other_files_is_other_content() {
        let (_d, top) = repo();
        let wanted = at_start(&[place("r", &top)]).unwrap();
        assert!(clean_checkout(&[place("r", &top)], &wanted).unwrap());

        // An uncommitted edit.
        put(&top, "src/a.txt", "changed\n");
        assert!(!clean_checkout(&[place("r", &top)], &wanted).unwrap());
        git(&top, &["checkout", "--", "src/a.txt"]);
        assert!(clean_checkout(&[place("r", &top)], &wanted).unwrap());

        // An untracked file that is not ignored.
        put(&top, "src/new.txt", "n\n");
        assert!(!clean_checkout(&[place("r", &top)], &wanted).unwrap());
        fs::remove_file(top.join("src/new.txt")).unwrap();

        // Junk, the engine's folders and ignored files change nothing.
        put(&top, "src/._a.txt", "junk\n");
        put(&top, "factory/more.toml", "y = 2\n");
        assert!(clean_checkout(&[place("r", &top)], &wanted).unwrap());

        // A new commit with other files is other content.
        put(&top, "src/a.txt", "two\n");
        git(&top, &["commit", "-qam", "two"]);
        assert!(!clean_checkout(&[place("r", &top)], &wanted).unwrap());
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
        assert!(clean_checkout(&places, &wanted).unwrap());
        put(&one, "src/a.txt", "dirty\n");
        assert!(!clean_checkout(&places, &wanted).unwrap());
    }

    #[test]
    fn a_folder_that_is_no_repository_is_an_input_error() {
        let d = tempfile::tempdir().unwrap();
        assert!(head_commit(d.path()).is_err());
        assert!(tree_files_hash(d.path(), "HEAD").is_err());
    }
}
