//! U-159: the two harness scans of C-44 (R-105, TH-31) on small trees this test makes. Every name, path and
//! passage here is invented for the test; none is an entry of a real names list or a passage of the reference (M-2).
//! The scans are `tools/harness-scan/reference_overlap.py` and `private_names.py`; the folders they read are named
//! by `tools/harness-scan/covered.txt`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Twelve invented words, and the same without the last one.
const PASSAGE: &str = "amber lanterns drift quietly beyond seven crooked bridges while pewter owls hum";
const SHORT_PASSAGE: &str = "amber lanterns drift quietly beyond seven crooked bridges while pewter owls";
const NAME: &str = "Zorblax Meadow";
const PATH_ENTRY: &str = "/home/zzinvented/vault/plan";

fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/harness-scan").join(name)
}

fn put(root: &Path, rel: &str, text: &str) {
    let f = root.join(rel);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, text).unwrap();
}

fn git(repo: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

struct Out {
    code: i32,
    text: String,
}

fn run(script: &str, args: &[&Path]) -> Out {
    let o = Command::new("python3").arg(tool(script)).args(args).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    Out { code: o.status.code().unwrap(), text }
}

/// An engine repository on branch `main` holding one clean harness file and one clean doc, then a branch `run`
/// that has not changed anything yet; a workspace with clean covered files; a reference copy; a names file.
struct Trees {
    _dir: tempfile::TempDir,
    engine: PathBuf,
    work: PathBuf,
    reference: PathBuf,
    names: PathBuf,
}

fn trees() -> Trees {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let engine = root.join("engine");
    let work = root.join("workspace");
    let reference = root.join("reference");
    fs::create_dir_all(&engine).unwrap();
    git(&engine, &["init", "-q", "-b", "main"]);
    put(&engine, "harness/claude/agents/builder.md", "A clean agent file.\n");
    put(&engine, "harness/claude/skills/extra/SKILL.md", "A clean extra skill.\n");
    put(&engine, "docs/using.md", "A clean document.\n");
    git(&engine, &["add", "."]);
    git(&engine, &["commit", "-q", "-m", "base"]);
    git(&engine, &["checkout", "-q", "-b", "run"]);
    put(&work, ".claude/agents/builder.md", "A clean installed agent.\n");
    put(&reference, "workflow/rules.md", "Reference text that is entirely invented for this test.\n");
    let names = root.join("names.txt");
    fs::write(&names, format!("# invented entries\n\n{NAME}\n{PATH_ENTRY}\n")).unwrap();
    Trees { _dir: dir, engine, work, reference, names }
}

impl Trees {
    fn overlap(&self) -> Out {
        run("reference_overlap.py", &[&self.engine, &self.work, &self.reference])
    }
    fn private(&self) -> Out {
        run("private_names.py", &[&self.engine, &self.work, &self.names])
    }
}

#[test]
fn clean_trees_pass_both_scans() {
    let t = trees();
    let a = t.overlap();
    assert_eq!(a.code, 0, "{}", a.text);
    let b = t.private();
    assert_eq!(b.code, 0, "{}", b.text);
}

#[test]
fn a_shared_passage_of_twelve_words_fails_and_names_both_files() {
    let t = trees();
    put(&t.reference, "workflow/deep/notes.md", &format!("Intro line.\n{PASSAGE}\nOutro.\n"));
    // The same words, with other case, spacing and punctuation, in a harness file.
    put(
        &t.engine,
        "harness/claude/skills/extra/guide.md",
        "Before it.\n\nAmber lanterns, drift quietly\n  beyond seven crooked BRIDGES; while pewter owls hum!\n",
    );
    let o = t.overlap();
    assert_eq!(o.code, 1, "{}", o.text);
    assert!(o.text.contains("engine:harness/claude/skills/extra/guide.md"), "{}", o.text);
    assert!(o.text.contains("notes.md"), "{}", o.text);
    assert!(!o.text.contains("lanterns"), "the report must not print the passage: {}", o.text);
}

#[test]
fn a_shared_run_of_eleven_words_passes() {
    let t = trees();
    put(&t.reference, "workflow/notes.md", SHORT_PASSAGE);
    put(&t.engine, "harness/claude/skills/extra/guide.md", SHORT_PASSAGE);
    let o = t.overlap();
    assert_eq!(o.code, 0, "{}", o.text);
}

#[test]
fn a_shared_code_idiom_of_one_letter_names_and_digits_passes() {
    let t = trees();
    let line = "items.sort((a, b) => a.at < b.at ? -1 : a.at > b.at ? 1 : 0);";
    put(&t.reference, "build/store.ts", &format!("const x = 1;\n{line}\n"));
    put(&t.engine, "harness/claude/panel/src/model.ts", &format!("export {{}};\n{line}\n"));
    let o = t.overlap();
    assert_eq!(o.code, 0, "{}", o.text);
}

#[test]
fn a_prose_passage_with_single_letter_words_among_twelve_longer_ones_still_fails() {
    let t = trees();
    put(
        &t.reference,
        "workflow/notes.md",
        "amber lanterns drift a quietly beyond seven I crooked bridges while pewter owls hum",
    );
    put(&t.engine, "harness/claude/skills/extra/guide.md", PASSAGE);
    let o = t.overlap();
    assert_eq!(o.code, 1, "{}", o.text);
    assert!(o.text.contains("engine:harness/claude/skills/extra/guide.md"), "{}", o.text);
}

#[test]
fn a_shared_passage_in_a_changed_file_outside_harness_fails() {
    let t = trees();
    put(&t.reference, "notes.md", PASSAGE);
    // A new file, and a committed change, both outside harness/.
    put(&t.engine, "docs/new.md", PASSAGE);
    let o = t.overlap();
    assert_eq!(o.code, 1, "{}", o.text);
    assert!(o.text.contains("engine:docs/new.md"), "{}", o.text);
    git(&t.engine, &["add", "."]);
    git(&t.engine, &["commit", "-q", "-m", "run change"]);
    let o = t.overlap();
    assert_eq!(o.code, 1, "{}", o.text);
}

#[test]
fn a_file_the_run_did_not_change_outside_harness_is_not_read() {
    let t = trees();
    // Committed on main before the branch was made, so it is not a change of the run.
    git(&t.engine, &["checkout", "-q", "main"]);
    put(&t.engine, "docs/old.md", &format!("{PASSAGE}\n{NAME}\n"));
    git(&t.engine, &["add", "."]);
    git(&t.engine, &["commit", "-q", "-m", "old"]);
    git(&t.engine, &["checkout", "-q", "-b", "run2"]);
    put(&t.reference, "notes.md", PASSAGE);
    assert_eq!(t.overlap().code, 0);
    assert_eq!(t.private().code, 0);
}

#[test]
fn a_shared_passage_in_a_covered_workspace_folder_fails_and_other_places_are_left_out() {
    let t = trees();
    put(&t.reference, "notes.md", PASSAGE);
    // Folders and files that covered.txt leaves out.
    put(&t.work, ".claude/agents/builder.md.bak", PASSAGE);
    put(&t.work, ".claude/agents/old.bak.1", PASSAGE);
    put(&t.work, ".claude/settings.json", PASSAGE);
    put(&t.work, ".claude/settings.json.bak.2", PASSAGE);
    put(&t.work, ".claude/settings.local.json", PASSAGE);
    put(&t.work, ".claude/worktrees/x/agents/a.md", PASSAGE);
    put(&t.work, ".claude/agents/worktrees/a.md", PASSAGE);
    put(&t.work, ".claude/projects/notes.md", PASSAGE);
    put(&t.work, ".claude/skills/other/SKILL.md", PASSAGE);
    let o = t.overlap();
    assert_eq!(o.code, 0, "{}", o.text);
    for (rel, shown) in [
        (".claude/agents/new.md", "workspace:.claude/agents/new.md"),
        (".claude/skills/factory/SKILL.md", "workspace:.claude/skills/factory/SKILL.md"),
        (".claude/skills/factory-panel/src/a.ts", "workspace:.claude/skills/factory-panel/src/a.ts"),
        (".claude/skills/extra/SKILL.md", "workspace:.claude/skills/extra/SKILL.md"),
        (".claude/commands/factory/a.md", "workspace:.claude/commands/factory/a.md"),
        (".claude/hooks/map-stale.sh", "workspace:.claude/hooks/map-stale.sh"),
        (".claude/ux/drivers/a.md", "workspace:.claude/ux/drivers/a.md"),
    ] {
        put(&t.work, rel, PASSAGE);
        let o = t.overlap();
        assert_eq!(o.code, 1, "{rel}: {}", o.text);
        assert!(o.text.contains(shown), "{rel}: {}", o.text);
        fs::remove_file(t.work.join(rel)).unwrap();
    }
}

#[test]
fn a_private_name_fails_by_file_line_and_entry_number_and_the_text_is_never_printed() {
    let t = trees();
    put(&t.engine, "harness/claude/agents/builder.md", &format!("Line one.\nSee {} here.\n", NAME.to_uppercase()));
    let o = t.private();
    assert_eq!(o.code, 1, "{}", o.text);
    assert!(
        o.text.contains("engine:harness/claude/agents/builder.md:2: matches entry 1"),
        "{}",
        o.text
    );
    let lower = o.text.to_lowercase();
    assert!(!lower.contains("zorblax") && !lower.contains("meadow"), "the report printed the name: {}", o.text);
}

#[test]
fn a_private_path_fails_in_its_plain_tilde_and_home_forms() {
    let t = trees();
    for (n, line) in [
        PATH_ENTRY,
        "~/vault/plan",
        "$HOME/vault/plan/more",
        "${HOME}/vault/plan",
        "/HOME/ZZINVENTED/VAULT/PLAN",
    ]
    .iter()
    .enumerate()
    {
        let rel = format!(".claude/commands/p{n}.md");
        put(&t.work, &rel, &format!("ok\nopen {line} now\n"));
        let o = t.private();
        assert_eq!(o.code, 1, "{line}: {}", o.text);
        assert!(o.text.contains(&format!("workspace:{rel}:2: matches entry 2")), "{line}: {}", o.text);
        assert!(!o.text.contains("zzinvented") && !o.text.contains("vault"), "{}", o.text);
        fs::remove_file(t.work.join(&rel)).unwrap();
    }
    assert_eq!(t.private().code, 0);
}

#[test]
fn a_private_name_in_a_changed_file_outside_harness_fails_and_in_a_skipped_file_does_not() {
    let t = trees();
    put(&t.engine, "crates/x/tests/t.rs", &format!("// {NAME}\n"));
    let o = t.private();
    assert_eq!(o.code, 1, "{}", o.text);
    assert!(o.text.contains("engine:crates/x/tests/t.rs:1: matches entry 1"), "{}", o.text);
    fs::remove_file(t.engine.join("crates/x/tests/t.rs")).unwrap();
    put(&t.engine, "harness/claude/agents/builder.md.bak", NAME);
    put(&t.work, ".claude/settings.local.json", NAME);
    assert_eq!(t.private().code, 0);
}

#[test]
fn the_names_list_is_taken_only_as_the_third_argument() {
    let t = trees();
    let o = run("private_names.py", &[&t.engine, &t.work]);
    assert_eq!(o.code, 2, "{}", o.text);
    assert!(o.text.contains("<names file>"), "{}", o.text);

    let missing = t.names.with_file_name("no-such-list.txt");
    let o = run("private_names.py", &[&t.engine, &t.work, &missing]);
    assert_eq!(o.code, 2, "{}", o.text);
    assert!(o.text.contains("<names file>"), "{}", o.text);

    // A folder is not a file; an empty list and a list of comments only are not lists.
    let o = run("private_names.py", &[&t.engine, &t.work, t.names.parent().unwrap()]);
    assert_eq!(o.code, 2, "{}", o.text);
    for body in ["", "\n  \n# only a comment\n"] {
        fs::write(&t.names, body).unwrap();
        let o = t.private();
        assert_eq!(o.code, 2, "{}", o.text);
        assert!(o.text.contains("<names file>"), "{}", o.text);
    }
    // No variable or default place stands in for the argument.
    let o = Command::new("python3")
        .arg(tool("private_names.py"))
        .args([&t.engine, &t.work])
        .env("PRIVATE_NAMES", &t.names)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn the_overlap_scan_fails_for_a_missing_argument_and_for_nothing_to_compare_with() {
    let t = trees();
    let o = run("reference_overlap.py", &[&t.engine, &t.work]);
    assert_eq!(o.code, 2, "{}", o.text);
    assert!(o.text.contains("<reference copy>"), "{}", o.text);
    let nowhere = t.reference.with_file_name("no-such-reference");
    let o = run("reference_overlap.py", &[&t.engine, &t.work, &nowhere]);
    assert_eq!(o.code, 2, "{}", o.text);
    assert!(o.text.contains("<reference copy>"), "{}", o.text);
    let empty = t.reference.with_file_name("empty-reference");
    fs::create_dir_all(&empty).unwrap();
    let o = run("reference_overlap.py", &[&t.engine, &t.work, &empty]);
    assert_eq!(o.code, 2, "{}", o.text);
}

#[test]
fn a_repository_with_no_main_branch_fails_instead_of_passing() {
    let t = trees();
    git(&t.engine, &["branch", "-m", "main", "trunk"]);
    let o = t.private();
    assert_eq!(o.code, 2, "{}", o.text);
    let o = t.overlap();
    assert_eq!(o.code, 2, "{}", o.text);
}

#[test]
fn the_unit_files_hold_no_real_home_path_and_name_no_list() {
    // R-105, acceptance 4: the scripts and covered.txt carry no home path and no place of the list.
    let folder = tool("covered.txt").parent().unwrap().to_path_buf();
    let home_root = concat!("/Us", "ers/");
    let list_place = concat!("blackfactory", "/local");
    for name in ["covered.txt", "covered_files.py", "reference_overlap.py", "private_names.py"] {
        let text = fs::read_to_string(folder.join(name)).unwrap();
        assert!(!text.contains(home_root), "{name} holds a home path");
        assert!(!text.contains(list_place), "{name} names the list's place");
    }
}
