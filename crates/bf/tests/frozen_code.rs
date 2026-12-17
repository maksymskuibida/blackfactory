//! The frozen-code check (C-32, R-85 acceptance 6, D-196, TH-34): `tools/frozen-code/check.py` fails when the run
//! changed a listed file, folder or function of the loading, locking or log code, compared at the merge base with
//! main, and shows every change of the list or of the script. Each test makes its own small git repository.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

const LIB: &str = r###"use std::fmt;

pub struct Project;

impl Project {
    pub fn get_record(&self, id: &str) -> Option<String> {
        let open = "{ is not a brace";
        // and neither is } here
        let close = '}';
        let raw = r#"{ }"#;
        Some(format!("{id}{open}{close}{raw}"))
    }

    pub fn other(&self) -> u32 {
        1
    }
}

impl fmt::Debug for Project {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Project")
    }
}

pub fn load() -> u32 {
    1
}

pub fn unrelated() -> u32 {
    2
}
"###;

const LIST: &str = r#"files = ["src/whole.rs", "src/dir/"]

[[function]]
name = "lib::load"
file = "src/lib.rs"

[[function]]
name = "lib::Project::get_record"
file = "src/lib.rs"
"#;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/frozen-code/check.py")
}

struct Repo {
    dir: TempDir,
}

struct Verdict {
    code: i32,
    out: String,
}

impl Repo {
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(self.dir.path())
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repository on `main` holding the list, a library, a whole file and a folder, then a branch `run`.
    fn new() -> Repo {
        let r = Repo {
            dir: tempfile::tempdir().unwrap(),
        };
        r.git(&["init", "-q", "-b", "main"]);
        r.write("tools/frozen-code/list.toml", LIST);
        r.write("src/lib.rs", LIB);
        r.write("src/whole.rs", "pub const A: u32 = 1;\n");
        r.write("src/dir/x.rs", "pub const X: u32 = 1;\n");
        r.write("src/other.rs", "pub const O: u32 = 1;\n");
        r.commit("base");
        r.git(&["checkout", "-q", "-b", "run"]);
        r
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.dir.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.dir.path().join(rel)).unwrap()
    }

    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", msg]);
    }

    /// Replace `from` by `to` in a file and commit.
    fn edit(&self, rel: &str, from: &str, to: &str, msg: &str) {
        let text = self.read(rel);
        assert!(text.contains(from), "{from} not in {rel}");
        self.write(rel, &text.replacen(from, to, 1));
        self.commit(msg);
    }

    fn check(&self, extra: &[&str]) -> Verdict {
        let out = Command::new("python3")
            .arg("-I")
            .arg(script())
            .arg(self.dir.path())
            .args(extra)
            .output()
            .unwrap();
        Verdict {
            code: out.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&out.stdout).to_string(),
        }
    }
}

impl Verdict {
    fn lines_with(&self, word: &str) -> Vec<&str> {
        self.out.lines().filter(|l| l.contains(word)).collect()
    }
}

#[test]
fn an_untouched_run_passes() {
    let r = Repo::new();
    let v = r.check(&[]);
    assert_eq!(v.code, 0, "{}", v.out);
    assert!(v.out.contains("frozen-code: ok"), "{}", v.out);
    assert!(v.lines_with("FAIL").is_empty(), "{}", v.out);
}

#[test]
fn a_changed_listed_function_fails() {
    let r = Repo::new();
    r.edit(
        "src/lib.rs",
        "pub fn load() -> u32 {\n    1",
        "pub fn load() -> u32 {\n    7",
        "run",
    );
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    let fails = v.lines_with("FAIL");
    assert_eq!(fails.len(), 1, "{}", v.out);
    assert!(
        fails[0].contains("lib::load") && fails[0].contains("changed"),
        "{}",
        v.out
    );
}

#[test]
fn a_changed_listed_method_fails_though_braces_sit_in_strings_and_comments() {
    let r = Repo::new();
    r.edit(
        "src/lib.rs",
        "Some(format!",
        "Some(format!(\"x\").len().to_string() + &format!",
        "run",
    );
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    assert!(
        v.lines_with("FAIL")
            .iter()
            .any(|l| l.contains("lib::Project::get_record")),
        "{}",
        v.out
    );
}

#[test]
fn a_change_elsewhere_in_the_same_file_passes() {
    let r = Repo::new();
    r.edit(
        "src/lib.rs",
        "pub fn unrelated() -> u32 {\n    2",
        "pub fn unrelated() -> u32 {\n    3",
        "unrelated",
    );
    r.edit(
        "src/lib.rs",
        "pub fn other(&self) -> u32 {\n        1",
        "pub fn other(&self) -> u32 {\n        9",
        "other",
    );
    r.edit(
        "src/lib.rs",
        "write!(f, \"Project\")",
        "write!(f, \"P\")",
        "same type, another impl",
    );
    r.write("src/other.rs", "pub const O: u32 = 2;\n");
    r.commit("another file");
    let v = r.check(&[]);
    assert_eq!(v.code, 0, "{}", v.out);
    assert!(v.lines_with("FAIL").is_empty(), "{}", v.out);
}

#[test]
fn a_merge_of_main_that_changed_a_listed_function_passes() {
    let r = Repo::new();
    r.git(&["checkout", "-q", "main"]);
    r.edit(
        "src/lib.rs",
        "pub fn load() -> u32 {\n    1",
        "pub fn load() -> u32 {\n    5",
        "main changes load",
    );
    r.git(&["checkout", "-q", "run"]);
    r.edit(
        "src/lib.rs",
        "pub fn unrelated() -> u32 {\n    2",
        "pub fn unrelated() -> u32 {\n    4",
        "run",
    );
    // Before the merge the run is unchanged at the merge base; after it, the run holds main's text.
    let before = r.check(&[]);
    assert_eq!(before.code, 0, "{}", before.out);
    r.git(&["merge", "-q", "--no-edit", "main"]);
    let after = r.check(&[]);
    assert_eq!(after.code, 0, "{}", after.out);
    assert!(after.lines_with("FAIL").is_empty(), "{}", after.out);
    // The run then changes the function itself, and the check fails again.
    r.edit(
        "src/lib.rs",
        "pub fn load() -> u32 {\n    5",
        "pub fn load() -> u32 {\n    6",
        "run changes load",
    );
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
}

#[test]
fn a_changed_whole_file_or_folder_fails() {
    let r = Repo::new();
    r.write("src/whole.rs", "pub const A: u32 = 2;\n");
    r.commit("whole");
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    assert!(
        v.lines_with("FAIL")
            .iter()
            .any(|l| l.contains("src/whole.rs")),
        "{}",
        v.out
    );

    let r = Repo::new();
    r.write("src/dir/new.rs", "pub const N: u32 = 1;\n");
    r.commit("folder");
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    let fail = v.lines_with("FAIL");
    assert!(
        fail.len() == 1 && fail[0].contains("src/dir/") && fail[0].contains("src/dir/new.rs"),
        "{}",
        v.out
    );
}

#[test]
fn a_listed_entry_it_cannot_find_fails_at_either_end() {
    // Gone at the commit: the run renamed the function.
    let r = Repo::new();
    r.edit("src/lib.rs", "pub fn load()", "pub fn load_all()", "rename");
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    let fail = v.lines_with("FAIL");
    assert!(
        fail.len() == 1 && fail[0].contains("lib::load") && fail[0].contains("at the commit"),
        "{}",
        v.out
    );

    // Gone at the merge base: main renamed it and the run has not merged main yet, so the list names what the
    // base does not hold.
    let r = Repo::new();
    r.write(
        "tools/frozen-code/list.toml",
        &format!("{LIST}\n[[function]]\nname = \"lib::absent\"\nfile = \"src/lib.rs\"\n"),
    );
    r.commit("list names a function that is nowhere");
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    let fail = v.lines_with("FAIL");
    assert!(
        fail.len() == 1 && fail[0].contains("lib::absent") && fail[0].contains("merge base"),
        "{}",
        v.out
    );

    // A listed file removed at the commit.
    let r = Repo::new();
    r.git(&["rm", "-q", "src/whole.rs"]);
    r.commit("remove");
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    assert!(
        v.lines_with("FAIL")
            .iter()
            .any(|l| l.contains("src/whole.rs") && l.contains("cannot find")),
        "{}",
        v.out
    );
}

#[test]
fn every_change_of_the_list_or_of_the_script_is_shown_without_failing() {
    let r = Repo::new();
    // The script is in the repository at the merge base, as it is on main once the unit has landed.
    r.git(&["checkout", "-q", "main"]);
    r.write("tools/frozen-code/check.py", "# the script\n");
    r.commit("script on main");
    r.git(&["checkout", "-q", "run"]);
    r.git(&["merge", "-q", "--no-edit", "main"]);
    let quiet = r.check(&[]);
    assert_eq!(quiet.code, 0, "{}", quiet.out);
    assert!(
        quiet.lines_with("NOTE").is_empty(),
        "no change yet: {}",
        quiet.out
    );

    // An entry dropped and an entry added, and the script edited.
    let list = r.read("tools/frozen-code/list.toml");
    let edited = list.replace(
        "[[function]]\nname = \"lib::load\"\nfile = \"src/lib.rs\"\n",
        "[[function]]\nname = \"lib::unrelated\"\nfile = \"src/lib.rs\"\n",
    );
    assert_ne!(list, edited);
    r.write("tools/frozen-code/list.toml", &edited);
    r.write("tools/frozen-code/check.py", "# the script, edited\n");
    r.commit("edit the list and the script");
    let v = r.check(&[]);
    assert_eq!(v.code, 0, "{}", v.out);
    let notes = v.lines_with("NOTE");
    assert_eq!(notes.len(), 3, "{}", v.out);
    assert!(
        notes
            .iter()
            .any(|l| l.contains("dropped") && l.contains("lib::load")),
        "{}",
        v.out
    );
    assert!(
        notes
            .iter()
            .any(|l| l.contains("added") && l.contains("lib::unrelated")),
        "{}",
        v.out
    );
    assert!(
        notes
            .iter()
            .any(|l| l.contains("check.py") && l.contains("edited")),
        "{}",
        v.out
    );
}

#[test]
fn an_edit_of_the_list_that_keeps_its_entries_is_shown() {
    let r = Repo::new();
    let list = r.read("tools/frozen-code/list.toml");
    r.write(
        "tools/frozen-code/list.toml",
        &format!("# a comment\n{list}"),
    );
    r.commit("comment");
    let v = r.check(&[]);
    assert_eq!(v.code, 0, "{}", v.out);
    let notes = v.lines_with("NOTE");
    assert!(
        notes.len() == 1 && notes[0].contains("list.toml") && notes[0].contains("edited"),
        "{}",
        v.out
    );
}

#[test]
fn a_named_commit_is_checked_not_the_head() {
    let r = Repo::new();
    let good = r.git(&["rev-parse", "HEAD"]);
    r.edit(
        "src/lib.rs",
        "pub fn load() -> u32 {\n    1",
        "pub fn load() -> u32 {\n    7",
        "run",
    );
    assert_eq!(r.check(&[]).code, 1);
    let v = r.check(&[&good]);
    assert_eq!(v.code, 0, "{}", v.out);
}

#[test]
fn it_refuses_without_a_list_or_a_main_branch() {
    let r = Repo::new();
    r.git(&["branch", "-q", "-m", "main", "trunk"]);
    let v = r.check(&[]);
    assert_eq!(v.code, 1, "{}", v.out);
    assert!(v.out.contains("no main branch"), "{}", v.out);
    let v = r.check(&["HEAD", "--main", "trunk"]);
    assert_eq!(v.code, 0, "{}", v.out);

    let r = Repo::new();
    r.git(&["rm", "-q", "tools/frozen-code/list.toml"]);
    r.commit("no list");
    let v = r.check(&["HEAD"]);
    assert_eq!(v.code, 1, "{}", v.out);
    assert!(v.out.contains("cannot check"), "{}", v.out);
}
