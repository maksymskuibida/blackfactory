//! A folder that stands where an accepted file of a space was: the look puts the file back, or says what it cannot do
//! and why. It never tells of a file put back that is not there, and it leaves no file of its own behind.

use crate::common;
use bf::events;
use bf::spacefiles::{self, Change};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

const SPACE: &str = "default";
const FILE: &str = "rules/organisation.md";
const TEXT: &str = "# Rules\nPlain words.\n";

fn accept(fx: &Fx, changes: &[Change]) -> bf::refusal::R<spacefiles::Written> {
    let p = fx.project();
    let lock = bf::lock::workspace(&p, "test").unwrap();
    let fields = json!({"change": "t"});
    spacefiles::write(&p, &lock, SPACE, changes, "space.edit.accepted", fields)
}

/// A space with one accepted file, and a folder in the place of that file.
fn folder_in_place() -> (Fx, PathBuf) {
    let fx = Fx::new();
    accept(&fx, &[Change::put(FILE, TEXT.into())]).unwrap();
    let file = spacefiles::space_dir(&fx.project(), SPACE).join(FILE);
    fs::remove_file(&file).unwrap();
    fs::create_dir_all(file.join("deep/empty")).unwrap();
    (fx, file)
}

fn put_backs(fx: &Fx) -> Vec<Value> {
    let log = events::load_workspace_log(&fx.project()).unwrap();
    let all = log.events.into_iter();
    all.filter(|e| e["kind"] == "space.edit.put_back").collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// The accepted text of the file is gone from the folder where the engine keeps it.
fn lose_text(fx: &Fx) {
    let hash = bf::util::sha256_hex(TEXT.as_bytes());
    fs::remove_file(spacefiles::seen_dir(&fx.project(), SPACE).join(hash)).unwrap();
}

/// The answer to a look that could not put the file back has the four parts of a refusal.
fn four_parts(text: &str) {
    for part in ["refused", "because", "do_this", "worked_when"] {
        let label = bf::strings::t(&format!("cli.refusal.part.{part}"), &[]);
        assert!(text.contains(&label), "{part}: {text}");
    }
    assert!(text.contains(FILE), "{text}");
}

#[test]
fn a_folder_in_the_place_of_a_file_gives_way_to_the_file() {
    let (fx, file) = folder_in_place();
    fs::write(file.join("deep/note.md"), "mine\n").unwrap();
    let shown = fx.bf(&["space", "show"]);
    assert_eq!(shown.code, 0, "{}", shown.all());
    assert_eq!(fs::read_to_string(&file).unwrap(), TEXT);
    assert_eq!(names(file.parent().unwrap()), ["organisation.md"]);

    // The file in the folder and the folder itself are told, each once, and the text of the file is kept.
    let put = put_backs(&fx);
    let told: Vec<(&str, &str)> = put
        .iter()
        .map(|e| (e["path"].as_str().unwrap(), e["word"].as_str().unwrap()))
        .collect();
    let inner = format!("{FILE}/deep/note.md");
    assert_eq!(told, [(inner.as_str(), "new"), (FILE, "not_regular")]);
    let folder = bf::strings::t("cli.put_back.found.folder", &[]);
    assert!(shown.stdout.contains(&folder), "{}", shown.all());
    let text = |i: usize| {
        let n = put[i]["seq"].to_string();
        fx.bf(&["space", "show", "--put-back", &n]).all()
    };
    assert!(text(0).contains("mine"), "{}", text(0));
    assert!(text(1).contains(&folder), "{}", text(1));

    fx.bf(&["space", "show"]);
    assert_eq!(put_backs(&fx).len(), 2);
}

#[test]
fn a_folder_that_cannot_be_removed_is_told_and_stays() {
    let (fx, file) = folder_in_place();
    // The look does not walk this deep, so it neither keeps nor removes what lies there.
    let deep = file.join(vec!["d"; 70].join("/"));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("far.md"), "mine\n").unwrap();
    for _ in 0..2 {
        let shown = fx.bf(&["space", "show"]);
        assert_eq!(shown.code, 0, "{}", shown.all());
        four_parts(&shown.stdout);
        assert!(!shown.stdout.contains("put back at"), "{}", shown.all());
    }
    assert!(put_backs(&fx).is_empty());
    assert_eq!(fs::read_to_string(deep.join("far.md")).unwrap(), "mine\n");
    assert_eq!(names(file.parent().unwrap()), ["organisation.md"]);

    let doctor = fx.bf(&["doctor", "--json"]);
    let v: Value = serde_json::from_str(&doctor.stdout).unwrap();
    let name = bf::strings::t("spacefiles.doctor.name", &[]);
    let checks = v["checks"].as_array().unwrap();
    let row = checks.iter().find(|c| c["check"] == name).unwrap();
    assert_eq!(row["ok"], false, "{row}");
    four_parts(row["note"].as_str().unwrap());

    // The steps of the answer work.
    fs::remove_dir_all(&file).unwrap();
    fx.bf(&["space", "show"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), TEXT);
}

#[test]
fn a_file_whose_accepted_text_is_gone_is_told_and_not_called_put_back() {
    let (fx, file) = folder_in_place();
    lose_text(&fx);
    let shown = fx.bf(&["space", "show"]);
    four_parts(&shown.stdout);
    assert!(put_backs(&fx).is_empty());
    assert!(file.join("deep/empty").is_dir());

    // The same holds for a file that was only deleted, changed or replaced by a link.
    fs::remove_dir_all(&file).unwrap();
    four_parts(&fx.bf(&["space", "show"]).stdout);
    fs::write(&file, "other\n").unwrap();
    four_parts(&fx.bf(&["space", "show"]).stdout);
    assert_eq!(fs::read_to_string(&file).unwrap(), "other\n");
    fs::remove_file(&file).unwrap();
    symlink("nowhere", &file).unwrap();
    four_parts(&fx.bf(&["space", "show"]).stdout);
    assert!(put_backs(&fx).is_empty());
    assert_eq!(names(file.parent().unwrap()), ["organisation.md"]);
}

#[test]
fn the_listing_of_an_edit_names_a_file_that_is_not_put_back() {
    let (fx, file) = folder_in_place();
    let deep = file.join(vec!["d"; 70].join("/"));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("far.md"), "mine\n").unwrap();
    let p = fx.project();
    let mut cx = bf::statecache::Cx::uncached(&p);
    let made = spacefiles::edit::make_copy(&mut cx, SPACE).unwrap();
    // One of them is about the file, and the other one about the folder that is too deep.
    let about_the_file = |v: &Value| {
        let all = v["not_put_back"].as_array().unwrap().iter();
        let of_file = |no: &&Value| no["refused"].as_str().unwrap().ends_with(&format!("{FILE}`"));
        all.filter(of_file).filter(|no| no["do_this"].is_array()).count()
    };
    assert_eq!(about_the_file(&made), 1, "{made}");
    let v = spacefiles::edit::diff(&mut cx, SPACE).unwrap();
    assert_eq!(v["put_back"], json!([]));
    assert_eq!(about_the_file(&v), 1, "{v}");
}

#[test]
fn a_write_over_a_folder_is_refused_before_the_first_byte() {
    let (fx, file) = folder_in_place();
    let first = "rules/first.md";
    let put = Change::put(first, b"one\n".to_vec());
    for second in [Change::put(FILE, b"two\n".to_vec()), Change::remove(FILE)] {
        let got = accept(&fx, &[put.clone(), second]);
        assert!(
            matches!(got, Err(bf::refusal::Fail::Refused(_))),
            "{got:?}"
        );
        assert_eq!(names(file.parent().unwrap()), ["organisation.md"]);
    }
}

/// Runs `bf` with the permissions of the files in force, also where root runs the tests: what the thread gives up here,
/// a program that it starts does not have.
///
/// Only Linux can give that up. Elsewhere the program runs with the rights of the user: the same cases are tried, and the
/// permissions are in force for every user but root.
pub fn plainly(fx: &Fx, args: &[&str]) -> Out {
    plainly_as(fx, args, &[])
}

pub fn plainly_as(fx: &Fx, args: &[&str], env: &[(&str, &str)]) -> Out {
    let run = || {
        // CAP_DAC_OVERRIDE, CAP_DAC_READ_SEARCH and CAP_FOWNER. For a user who is not root this fails and is not needed.
        #[cfg(target_os = "linux")]
        for cap in [1, 2, 3] {
            unsafe { libc::prctl(libc::PR_CAPBSET_DROP, cap, 0, 0, 0) };
        }
        fx.bf_env(&fx.root, args, "", env)
    };
    std::thread::scope(|s| s.spawn(run).join().unwrap())
}

pub fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The accepted file `documents/x/y.md`, and `documents/x` a link to a folder outside, where `y.md` is a folder.
fn link_on_the_way() -> (Fx, tempfile::TempDir, PathBuf) {
    let fx = Fx::new();
    accept(&fx, &[Change::put("documents/x/y.md", TEXT.into())]).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(outside.path().join("y.md/deep/empty")).unwrap();
    let way = spacefiles::space_dir(&fx.project(), SPACE).join("documents/x");
    fs::remove_dir_all(&way).unwrap();
    symlink(outside.path(), &way).unwrap();
    (fx, outside, way)
}

#[test]
fn nothing_outside_the_space_is_touched_through_a_link_that_stays() {
    let (fx, outside, way) = link_on_the_way();
    mode(way.parent().unwrap(), 0o555);
    let shown = plainly(&fx, &["space", "show"]);
    mode(way.parent().unwrap(), 0o755);
    assert!(way.is_symlink());
    assert!(outside.path().join("y.md/deep/empty").is_dir(), "{}", shown.all());
    assert!(put_backs(&fx).is_empty());
    for path in ["documents/x`", "documents/x/y.md`"] {
        assert!(shown.stdout.contains(path), "{path}: {}", shown.all());
    }
}

#[test]
fn a_file_behind_a_link_comes_back_in_the_look_that_removes_the_link() {
    let (fx, outside, way) = link_on_the_way();
    let shown = fx.bf(&["space", "show"]);
    assert!(outside.path().join("y.md/deep/empty").is_dir());
    assert_eq!(fs::read_to_string(way.join("y.md")).unwrap(), TEXT, "{}", shown.all());
    let label = bf::strings::t("cli.refusal.part.refused", &[]);
    assert!(!shown.stdout.contains(&label), "{}", shown.all());
}

#[test]
fn a_folder_that_stays_for_want_of_the_accepted_text_keeps_its_files() {
    let (fx, file) = folder_in_place();
    fs::write(file.join("deep/note.md"), "mine\n").unwrap();
    lose_text(&fx);
    let shown = fx.bf(&["space", "show"]);
    four_parts(&shown.stdout);
    assert_eq!(fs::read_to_string(file.join("deep/note.md")).unwrap(), "mine\n");
    assert!(put_backs(&fx).is_empty());
}

/// A new file and a changed one, whose text the engine cannot read or cannot keep, stay as they are and are told.
#[test]
fn a_file_whose_text_cannot_be_kept_is_left_as_it_is() {
    for is_new in [true, false] {
        for unreadable in [true, false] {
            let fx = Fx::new();
            accept(&fx, &[Change::put(FILE, TEXT.into())]).unwrap();
            let rel = if is_new { "rules/new.md" } else { FILE };
            let file = spacefiles::space_dir(&fx.project(), SPACE).join(rel);
            fs::write(&file, "mine\n").unwrap();
            // The state folder of the space, where the texts found are kept.
            fx.bf(&["doctor"]);
            assert_eq!(put_backs(&fx).len(), 1);
            fs::write(&file, "mine too\n").unwrap();
            let found = found_dir(&fx);
            if unreadable {
                mode(&file, 0o000);
            } else {
                fs::remove_dir_all(&found).unwrap();
                fs::write(&found, "in the way").unwrap();
            }
            let shown = plainly(&fx, &["space", "show"]);
            mode(&file, 0o644);
            assert_eq!(fs::read_to_string(&file).unwrap(), "mine too\n", "{is_new} {unreadable}");
            assert!(shown.stdout.contains(&format!("{rel}`")), "{}", shown.all());
            let label = bf::strings::t("cli.refusal.part.refused", &[]);
            assert!(shown.stdout.contains(&label), "{}", shown.all());
            assert_eq!(put_backs(&fx).len(), 1, "{is_new} {unreadable}");

            // Once the way is free the text is kept and the write is undone.
            if !unreadable {
                fs::remove_file(&found).unwrap();
            }
            fx.bf(&["space", "show"]);
            let put = put_backs(&fx);
            assert_eq!(put.len(), 2, "{is_new} {unreadable}");
            let n = put[1]["seq"].to_string();
            let text = fx.bf(&["space", "show", "--put-back", &n]).all();
            assert!(text.contains("mine too"), "{text}");
        }
    }
}

/// A file in a folder that cannot be listed is not called deleted, and its text is not written over unkept.
#[test]
fn a_changed_file_in_a_folder_that_cannot_be_listed_keeps_its_text() {
    let fx = Fx::new();
    accept(&fx, &[Change::put(FILE, TEXT.into())]).unwrap();
    let file = spacefiles::space_dir(&fx.project(), SPACE).join(FILE);
    fs::write(&file, "mine\n").unwrap();
    mode(file.parent().unwrap(), 0o300);
    plainly(&fx, &["space", "show"]);
    mode(file.parent().unwrap(), 0o755);
    let put = put_backs(&fx);
    assert_eq!((put.len(), put[0]["word"].as_str()), (1, Some("changed")));
    assert_eq!(fs::read_to_string(&file).unwrap(), TEXT);
}

/// The folder in the state folder that keeps the texts found in the space.
fn found_dir(fx: &Fx) -> PathBuf {
    let mut layout = fx.project().layout.clone();
    layout.space = SPACE.to_string();
    let dir = layout.space_state(&fx.project().state_dir()).join("found");
    assert!(dir.is_dir(), "{}", dir.display());
    dir
}

/// The disk takes what the engine keeps of the link and not the accepted text, which is larger.
#[test]
fn a_link_stays_when_the_accepted_text_cannot_be_written() {
    let fx = Fx::new();
    let text = "Plain words.\n".repeat(100_000);
    accept(&fx, &[Change::put(FILE, text.clone().into())]).unwrap();
    let file = spacefiles::space_dir(&fx.project(), SPACE).join(FILE);
    fs::remove_file(&file).unwrap();
    symlink("where/it/points", &file).unwrap();
    // No file may grow over some 200 KB, and the signal that says so is not heard.
    let line = "trap '' XFSZ; ulimit -f 400; exec \"$0\" space show";
    let o = std::process::Command::new("sh")
        .args(["-c", line, env!("CARGO_BIN_EXE_bf")])
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    four_parts(&said);
    assert_eq!(fs::read_link(&file).unwrap(), Path::new("where/it/points"), "{said}");
    assert_eq!(names(file.parent().unwrap()), ["organisation.md"]);
    assert!(put_backs(&fx).is_empty());

    fx.bf(&["space", "show"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}
