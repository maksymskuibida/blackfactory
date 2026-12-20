//! U-210 (C-49, R-113 acceptance 10, TH-23): the cache lives only in the engine's state folder. After
//! the parts are written on a fixture that is a git repository and commands run on it, every part lies
//! under the state folder, none under `factory/` or anywhere in the work tree, `git status --porcelain`
//! names no part, and no commit holds one.

mod common;
use bf::events::CachedHead;
use bf::statecache::key::Origin;
use bf::statecache::parts::{self, Identity, Part, ALL};
use common::*;
use serde_json::json;
use std::path::Path;

fn walk_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_files(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

#[test]
fn state_cache_place_every_part_lies_in_the_state_folder_and_in_no_commit() {
    let fx = Fx::tiny_run();
    let p = fx.project();
    let ident = Identity {
        space: p.space().to_string(),
        intent: p.intent().to_string(),
        origin: Origin::Folder,
        first_hash: String::new(),
    };
    let head = CachedHead {
        count: 0,
        len: 0,
        last_hash: String::new(),
        first_seq: 1,
    };
    for part in ALL {
        assert!(parts::write(
            &p,
            part,
            &ident,
            &head,
            json!({"p": part.name()})
        ));
    }
    // The engine's own commit paths, run with every part in place: two units landed and a checkpoint
    // closed (the landing and the close commit on the fixture), then a command that reads around the
    // cache. The parts are written again after the close, so they exist at the head of the last commit.
    fx.build_unit(
        "U-1",
        "src/hello.txt",
        "X-1",
        &["test", "-f", "src/hello.txt"],
    );
    fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
    fx.must_in(
        &fx.work("K-1"),
        &[
            "evidence",
            "run",
            "X-3",
            "--",
            "ls",
            "src/hello.txt",
            "src/bye.txt",
        ],
    );
    fx.must(&["checkpoint", "close", "K-1"]);
    for part in ALL {
        assert!(parts::write(
            &p,
            part,
            &ident,
            &head,
            json!({"p": part.name()})
        ));
    }
    fx.must(&["status", "--json"]);
    // Nothing here writes a part itself in this unit: the commands that fill them are wired by the units
    // that give the cache to the commands; the engine's commits are proved clean with the parts present.
    let state = fx.state_dir();
    let state = state.canonicalize().unwrap();
    let root = fx.root.canonicalize().unwrap();
    assert!(
        !state.starts_with(&root),
        "the state folder lies outside the work tree"
    );
    for part in ALL {
        let path = part.path(&p).canonicalize().unwrap();
        assert!(
            path.starts_with(&state),
            "{path:?} is under the state folder"
        );
        assert!(!path.starts_with(root.join("factory")));
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "cache");
    }
    // Nothing in the work tree is a part.
    let mut files = Vec::new();
    walk_files(&root, &mut files);
    for f in files {
        if f.starts_with(root.join(".git")) {
            continue;
        }
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            !ALL.iter()
                .any(|a| a.file_name() == name && f.parent().is_some_and(|d| d.ends_with("cache"))),
            "{f:?} is a part inside the work tree"
        );
    }
    let status = git(&fx.root, &["status", "--porcelain"]);
    assert!(!status.contains("cache"), "status names a part: {status}");
    let tracked = git(&fx.root, &["ls-files"]);
    assert!(!tracked.contains("cache/"), "a part is tracked: {tracked}");
    let all = git(
        &fx.root,
        &["log", "--all", "--name-only", "--pretty=format:%H"],
    );
    for part in ALL {
        assert!(
            !all.contains(&format!("cache/{}", part.file_name())),
            "a commit holds {}",
            part.file_name()
        );
    }
    let _ = Part::Log;
}
