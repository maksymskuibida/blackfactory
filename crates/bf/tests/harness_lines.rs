//! Every instruction file of the harness stays at most 200 lines (R-106, T-17): the folders
//! `agents`, `skills`, `commands` and `ux`. A file under a `scripts/` folder is code and stays
//! outside the limit unless it is a Markdown file. The same check runs in `ci.yml`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const CAP: usize = 200;
const FOLDERS: [&str; 4] = [
    "harness/claude/agents",
    "harness/claude/skills",
    "harness/claude/commands",
    "harness/claude/ux",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Whether the limit holds this file: everything but a non-Markdown file under a `scripts/` folder.
fn held(path: &Path, root: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let in_scripts = rel
        .parent()
        .is_some_and(|d| d.components().any(|c| c.as_os_str() == "scripts"));
    !in_scripts || path.extension().is_some_and(|e| e == "md")
}

/// Lines counted as `wc -l` counts them: the newlines of the file.
fn lines(path: &Path) -> usize {
    fs::read(path)
        .unwrap()
        .iter()
        .filter(|b| **b == b'\n')
        .count()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.map(|e| e.unwrap()) {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every held file under the folders of `root` that has more than `CAP` lines, with its count.
fn over_cap(root: &Path) -> Vec<(String, usize)> {
    let mut files = Vec::new();
    for f in FOLDERS {
        walk(&root.join(f), &mut files);
    }
    let mut over: Vec<(String, usize)> = files
        .iter()
        .filter(|p| held(p, root))
        .map(|p| {
            (
                p.strip_prefix(root).unwrap().display().to_string(),
                lines(p),
            )
        })
        .filter(|(_, n)| *n > CAP)
        .collect();
    over.sort();
    over
}

fn put(root: &Path, rel: &str, n: usize) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, "x\n".repeat(n)).unwrap();
}

#[test]
fn every_instruction_file_of_the_harness_stays_at_most_200_lines() {
    let over = over_cap(&repo());
    assert!(over.is_empty(), "files over {CAP} lines: {over:?}");
}

#[test]
fn a_script_of_201_lines_under_a_skills_scripts_folder_passes() {
    let tmp = tempfile::tempdir().unwrap();
    put(
        tmp.path(),
        "harness/claude/skills/kind/scripts/check.py",
        201,
    );
    put(
        tmp.path(),
        "harness/claude/skills/kind/scripts/deep/run.sh",
        500,
    );
    put(tmp.path(), "harness/claude/skills/kind/SKILL.md", 200);
    assert_eq!(over_cap(tmp.path()), vec![]);
}

#[test]
fn a_markdown_file_of_201_lines_in_scripts_or_beside_a_skill_fails() {
    let tmp = tempfile::tempdir().unwrap();
    put(
        tmp.path(),
        "harness/claude/skills/kind/scripts/notes.md",
        201,
    );
    put(tmp.path(), "harness/claude/skills/kind/SKILL.md", 201);
    put(tmp.path(), "harness/claude/skills/kind/extra.md", 201);
    put(tmp.path(), "harness/claude/skills/kind/extra.txt", 201);
    let names: Vec<String> = over_cap(tmp.path()).into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        vec![
            "harness/claude/skills/kind/SKILL.md",
            "harness/claude/skills/kind/extra.md",
            "harness/claude/skills/kind/extra.txt",
            "harness/claude/skills/kind/scripts/notes.md",
        ]
    );
}

#[test]
fn the_four_folders_are_all_held() {
    let tmp = tempfile::tempdir().unwrap();
    for f in FOLDERS {
        put(tmp.path(), &format!("{f}/long.md"), 201);
        put(tmp.path(), &format!("{f}/short.md"), 200);
    }
    assert_eq!(over_cap(tmp.path()).len(), FOLDERS.len());
}

#[test]
fn files_outside_the_four_folders_stay_outside_the_limit() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "harness/claude/install.sh", 665);
    put(tmp.path(), "harness/claude/worker-rules.toml", 300);
    put(tmp.path(), "harness/claude/settings.fragment.json", 300);
    put(tmp.path(), "harness/claude/adapter.toml", 300);
    put(tmp.path(), "harness/claude/strings/en.json", 300);
    put(tmp.path(), "harness/claude/panel/README.md", 300);
    assert_eq!(over_cap(tmp.path()), vec![]);
}

#[test]
fn the_ci_step_holds_the_same_folders_and_leaves_out_the_same_scripts() {
    let ci = fs::read_to_string(repo().join(".github/workflows/ci.yml")).unwrap();
    let step = ci
        .lines()
        .find(|l| l.contains("find ") && l.contains("wc -l"))
        .expect("the line check of ci.yml");
    for f in FOLDERS {
        assert!(step.contains(f), "ci.yml leaves out {f}");
    }
    assert!(step.contains("$1 > 200"));
    assert!(step.contains("-path '*/scripts/*'") && step.contains("-not -name '*.md'"));
}

#[test]
fn the_ci_find_gives_the_same_verdict_as_the_rust_check() {
    let ci = fs::read_to_string(repo().join(".github/workflows/ci.yml")).unwrap();
    let step = ci
        .lines()
        .find(|l| l.contains("find ") && l.contains("wc -l"))
        .unwrap()
        .trim()
        .trim_start_matches("over=$(")
        .trim_end_matches(')')
        .to_string();
    let tmp = tempfile::tempdir().unwrap();
    put(
        tmp.path(),
        "harness/claude/skills/kind/scripts/check.py",
        201,
    );
    put(
        tmp.path(),
        "harness/claude/skills/kind/scripts/notes.md",
        201,
    );
    put(tmp.path(), "harness/claude/commands/long.md", 201);
    put(tmp.path(), "harness/claude/agents/ok.md", 200);
    put(tmp.path(), "harness/claude/ux/drivers/ok.md", 10);
    let out = Command::new("sh")
        .arg("-c")
        .arg(&step)
        .current_dir(tmp.path())
        .output()
        .unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    let mut got: Vec<&str> = said
        .lines()
        .map(|l| l.split_whitespace().nth(1).unwrap())
        .collect();
    got.sort();
    assert_eq!(
        got,
        vec![
            "harness/claude/commands/long.md",
            "harness/claude/skills/kind/scripts/notes.md"
        ]
    );
    let rust: Vec<String> = over_cap(tmp.path()).into_iter().map(|(n, _)| n).collect();
    assert_eq!(rust, got);
}

/// T-18: the twelve files of the conductor's skill hold fewer lines together than the 464 of the base.
#[test]
fn the_conductors_skill_holds_fewer_lines_together_than_the_base() {
    let dir = repo().join("harness/claude/skills/factory");
    let total: usize = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| lines(&p))
        .sum();
    assert!(total < 464, "the conductor's skill holds {total} lines");
}
