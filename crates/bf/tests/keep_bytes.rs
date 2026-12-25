//! A file of the human that the engine adds a line to keeps every byte it had, and a file that lies too deep in an edit
//! copy, or in a folder that cannot be listed, is told and not removed when the copy is accepted.

use crate::common::*;
use crate::look_folder::{mode, plainly_as};
use crate::space_edit::pass;
use bf::session::files::{self, SessionFile};
use std::fs;
use std::path::PathBuf;

const ODD: &[u8] = b"caf\xe9/\n# mine";

fn four_parts(o: &Out) {
    assert_eq!(o.code, 2, "{}", o.all());
    for part in ["refused", "because", "do_this", "worked_when"] {
        let label = bf::strings::t(&format!("cli.refusal.part.{part}"), &[]);
        assert!(o.all().contains(&label), "{part}: {}", o.all());
    }
}

#[test]
fn init_adds_its_line_to_an_ignore_file_that_is_no_text() {
    let fx = Fx::new();
    let file = fx.root.join(".gitignore");
    fs::write(&file, ODD).unwrap();
    for _ in 0..2 {
        fx.must(&["init"]);
        assert_eq!(fs::read(&file).unwrap(), [ODD, b"\n.bf/\n"].concat());
    }
}

#[test]
fn init_makes_nothing_where_the_ignore_file_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    fs::create_dir(dir.path().join(".gitignore")).unwrap();
    let fx = Fx::new();
    let o = fx.bf_in(dir.path(), &["init"]);
    four_parts(&o);
    assert!(o.all().contains(".gitignore"), "{}", o.all());
    assert!(!dir.path().join("factory").exists());
}

/// A workspace with a code repository inside it.
fn workspace() -> (Fx, PathBuf) {
    let fx = Fx::workspace_real(&["app"]);
    let code = fx.root.join("code");
    fs::create_dir_all(&code).unwrap();
    git(&code, &["init", "-q", "-b", "main"]);
    fs::write(code.join("a"), "a\n").unwrap();
    git(&code, &["add", "-A"]);
    git(&code, &["commit", "-q", "-m", "init"]);
    let exclude = fx.root.join(".git/info/exclude");
    fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    (fx, exclude)
}

#[test]
fn a_repository_adds_its_line_to_an_exclude_file_that_is_no_text() {
    let (fx, exclude) = workspace();
    fs::write(&exclude, ODD).unwrap();
    fx.must(&["repo", "add", "code", "code"]);
    fx.must(&["init"]);
    assert_eq!(fs::read(&exclude).unwrap(), [ODD, b"\n/code/\n"].concat());
}

#[test]
fn a_repository_is_not_added_where_the_exclude_file_cannot_be_read() {
    let (fx, exclude) = workspace();
    let _ = fs::remove_file(&exclude);
    fs::create_dir(&exclude).unwrap();
    let list = fx.root.join("factory/workspace.toml");
    let before = fs::read(&list).unwrap();
    let o = fx.bf(&["repo", "add", "code", "code"]);
    four_parts(&o);
    assert!(o.all().contains("info/exclude"), "{}", o.all());
    assert_eq!(fs::read(&list).unwrap(), before);
}

/// An edit copy of the space, in a session that may edit it.
fn copy() -> (Fx, PathBuf) {
    let fx = Fx::new();
    let copy = copy_in(&fx);
    (fx, copy)
}

fn copy_in(fx: &Fx) -> PathBuf {
    let tie = SessionFile {
        space: Some("default".into()),
        ..Default::default()
    };
    files::write(&fx.project(), "sess-a", &tie).unwrap();
    fx.project().write_guard().unwrap();
    let o = edit(fx, &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let copy = bf::spacefiles::edit::edit_dir(&fx.project(), "default");
    fs::create_dir_all(copy.join("documents")).unwrap();
    copy
}

fn edit(fx: &Fx, sub: &[&str]) -> Out {
    let args = [&["space", "edit"], sub].concat();
    fx.bf_env(&fx.root, &args, "", &[("BF_SESSION", "sess-a")])
}

#[test]
fn a_file_too_deep_in_the_edit_copy_is_told_and_not_removed() {
    let (fx, copy) = copy();
    fs::write(copy.join("documents/a.md"), "a\n").unwrap();
    let deep = copy.join("documents").join(vec!["d"; 70].join("/"));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("far.md"), "mine\n").unwrap();
    let o = edit(&fx, &["diff"]);
    four_parts(&o);
    assert!(o.all().contains("documents/d/d/"), "{}", o.all());
    pass(&fx, "sess-a", 0);
    let o = edit(&fx, &["accept", "--quote", "Yes."]);
    four_parts(&o);
    assert!(o.all().contains("documents/d/d/"), "{}", o.all());
    assert_eq!(fs::read_to_string(deep.join("far.md")).unwrap(), "mine\n");

    fs::remove_dir_all(copy.join("documents/d")).unwrap();
    assert_eq!(edit(&fx, &["diff"]).code, 0);
    assert_eq!(edit(&fx, &["drop"]).code, 0);
    assert!(!copy.exists());
}

#[test]
fn a_folder_of_the_edit_copy_that_cannot_be_listed_is_told() {
    let (fx, copy) = copy();
    let shut = copy.join("documents/shut");
    fs::create_dir_all(&shut).unwrap();
    fs::write(shut.join("a.md"), "mine\n").unwrap();
    mode(&shut, 0o000);
    let o = plainly_as(&fx, &["space", "edit", "diff"], &[("BF_SESSION", "sess-a")]);
    mode(&shut, 0o755);
    four_parts(&o);
    assert!(o.all().contains("documents/shut"), "{}", o.all());
    assert_eq!(fs::read_to_string(shut.join("a.md")).unwrap(), "mine\n");
}

/// The files in force are walked in the same way.
#[test]
fn the_look_names_a_folder_that_it_does_not_walk() {
    let fx = Fx::new();
    let documents = bf::spacefiles::space_dir(&fx.project(), "default").join("documents");
    let words = |o: Out| {
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    let clean = words(fx.bf(&["space", "show"]));
    let deep = documents.join(vec!["d"; 70].join("/"));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("far.md"), "mine\n").unwrap();
    accepted_space(&fx);
    let said = words(fx.bf(&["space", "show"]));
    assert!(!clean.contains("documents/d/d/") && said.contains("documents/d/d/"), "{said}");
    assert_eq!(fs::read_to_string(deep.join("far.md")).unwrap(), "mine\n");
}

/// One accepted file, so that the look has a space to look at.
fn accepted_space(fx: &Fx) {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let put = [bf::spacefiles::Change::put("rules/team.md", b"Team.\n".to_vec())];
    let fields = serde_json::json!({"change": "t"});
    bf::spacefiles::write(&p, &lock, "default", &put, "space.edit.accepted", fields).unwrap();
}

/// With the names of a folder readable and its files not, no accepted file may count as deleted.
#[test]
fn a_folder_of_the_edit_copy_whose_files_cannot_be_reached_is_told() {
    let env = [("BF_SESSION", "sess-a")];
    for (folder, bits) in [("documents/shut", 0o400), ("documents/shut", 0o600), ("", 0o000), ("", 0o400)] {
        let fx = Fx::new();
        accepted_space(&fx);
        let p = fx.project();
        let lock = bf::lock::workspace(&p, "test").unwrap();
        let put = [bf::spacefiles::Change::put("documents/shut/a.md", b"a\n".to_vec())];
        let fields = serde_json::json!({"change": "t"});
        bf::spacefiles::write(&p, &lock, "default", &put, "space.edit.accepted", fields).unwrap();
        drop(lock);
        let copy = copy_in(&fx);
        let shut = copy.join(folder);
        assert!(copy.join("documents/shut/a.md").is_file());
        mode(&shut, bits);
        let o = plainly_as(&fx, &["space", "edit", "diff"], &env);
        mode(&shut, 0o755);
        four_parts(&o);
        let name = if folder.is_empty() { p.layout.root_relative(&copy) } else { folder.to_string() };
        assert!(o.all().contains(&format!("`{name}`")), "{folder} {bits:o}: {}", o.all());
        assert!(!o.all().contains("``"), "{}", o.all());
        assert_eq!(edit(&fx, &["diff"]).code, 0);
    }
}
