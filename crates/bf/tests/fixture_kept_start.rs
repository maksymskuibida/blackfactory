//! A kept start holds what the long way to it made, at the same paths, and each fixture has it for itself.

use crate::common;
use common::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const LONG: Duration = Duration::from_secs(3600);

/// A synced project with its remote in the folder beside it.
fn built() -> Start {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    fx.commit_all("all");
    git(&fx.root, &["branch", "-M", "main"]);
    let bare = tmp.path().join("bare.git");
    git(&fx.root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&fx.root, &["push", "-q", "-u", "origin", "main"]);
    std::os::unix::fs::symlink("bare.git", tmp.path().join("link")).unwrap();
    (fx, Some(tmp))
}

/// Every entry of a tree: its path, what it holds, its mode and its time. The index of git is left out, since git
/// notes in it where the files lie on the disk.
fn all(root: &Path) -> Vec<(PathBuf, Vec<u8>, u32, std::time::SystemTime)> {
    let mut out = Vec::new();
    for e in fs::read_dir(root).unwrap() {
        let path = e.unwrap().path();
        let about = fs::symlink_metadata(&path).unwrap();
        if path.ends_with(".git/index") || path.ends_with("proj/.git") {
            if about.is_dir() {
                out.extend(all(&path));
            }
            continue;
        }
        let (held, time) = if about.is_symlink() {
            (fs::read_link(&path).unwrap().into_os_string().into_encoded_bytes(), std::time::UNIX_EPOCH)
        } else if about.is_dir() {
            out.extend(all(&path));
            (Vec::new(), about.modified().unwrap())
        } else {
            (fs::read(&path).unwrap(), about.modified().unwrap())
        };
        out.push((path, held, about.permissions().mode(), time));
    }
    out.sort();
    out
}

fn base(s: &Start) -> PathBuf {
    s.0.root.parent().unwrap().to_path_buf()
}

#[test]
fn a_kept_start_is_what_was_built_at_the_same_paths() {
    let dir = tempfile::tempdir().unwrap();
    let store = TemplateStore::at(dir.path(), "one");
    let first = kept_start_in(&store, "x", LONG, &built);
    let (at, beside) = (base(&first), first.1.as_ref().unwrap().path().to_path_buf());
    let was = (all(&at), all(&beside));
    // What a test does to its fixture reaches no other.
    fs::write(first.0.root.join("mine.txt"), "mine\n").unwrap();
    first.0.must(&["sync"]);
    drop(first);
    assert!(!at.exists() && !beside.exists());
    let second = kept_start_in(&store, "x", LONG, &|| panic!("built again"));
    assert_eq!(base(&second), at);
    assert_eq!(second.1.as_ref().unwrap().path(), beside);
    assert!((all(&at), all(&beside)) == was, "the start that was put back differs");
    assert_eq!(git(&second.0.root, &["diff-files", "--name-only"]), "");
    second.0.must(&["log", "--verify"]);
    second.0.must(&["sync"]);
}

#[test]
fn two_kept_starts_that_live_together_share_nothing_and_an_old_one_is_built_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = TemplateStore::at(dir.path(), "one");
    let count = std::cell::Cell::new(0);
    let build = || {
        count.set(count.get() + 1);
        built()
    };
    let (one, two) = (kept_start_in(&store, "x", LONG, &build), kept_start_in(&store, "x", LONG, &build));
    assert_eq!(count.get(), 2);
    assert!(base(&one) != base(&two));
    drop((one, two));
    drop(kept_start_in(&store, "x", LONG, &build));
    assert_eq!(count.get(), 2);
    drop(kept_start_in(&store, "x", Duration::ZERO, &build));
    assert_eq!(count.get(), 3);
    drop(kept_start_in(&store, "y", LONG, &build));
    assert_eq!(count.get(), 4, "another name is another start");
}
