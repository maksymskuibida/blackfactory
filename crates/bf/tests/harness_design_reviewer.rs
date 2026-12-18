//! The design reviewer's text is the reviewer's agent file and the `review-design` skill with its part for
//! each kind: they name every kind with its rules, the stage review request and its limit, and forbid
//! approving and deciding for the human.

use std::fs;
use std::path::{Path, PathBuf};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

const KINDS: [&str; 7] = [
    "idea",
    "requirements",
    "architecture",
    "plan",
    "legal",
    "amendment",
    "agreement",
];

/// The skill of the design reviewer: its shared file and the part of each kind, as one text.
fn role() -> String {
    let mut all = read("harness/claude/skills/review-design/SKILL.md");
    for k in KINDS {
        all.push('\n');
        all.push_str(&read(&format!(
            "harness/claude/skills/review-design/{k}.md"
        )));
    }
    all
}

fn has(text: &str, needles: &[&str]) {
    for n in needles {
        assert!(text.contains(n), "the review text should contain `{n}`");
    }
}

#[test]
fn the_agent_file_has_a_header_with_read_and_search_tools_and_bash() {
    let t = read("harness/claude/agents/reviewer.md");
    has(&t, &["name: reviewer", "tools: Read, Glob, Grep, Bash"]);
    // The skill names no agent file that loads it.
    assert!(!role().contains("agents/"), "the skill names an agent file");
}

#[test]
fn the_skill_reads_only_what_the_brief_names() {
    has(
        &role(),
        &[
            "Never read the drafts folder, the conductor's chat or any notes",
            "Read only what the brief names or links to",
        ],
    );
}

#[test]
fn the_skill_names_every_kind_and_each_kind_has_its_part() {
    let skill = read("harness/claude/skills/review-design/SKILL.md");
    for k in KINDS {
        assert!(skill.contains(&format!("`{k}.md`")), "{k}");
        let part = read(&format!("harness/claude/skills/review-design/{k}.md"));
        assert!(part.contains("## What to check"), "{k}");
        assert!(part.contains("## A finding holds"), "{k}");
    }
}

#[test]
fn the_skill_carries_the_rules_of_each_kind() {
    has(
        &role(),
        &[
            "Every claim has a source tag",
            "The assumptions the go decision rests on are named",
            "Each success measure can be measured",
            "Scope, what v1 leaves out and the risks are stated",
            "Every acceptance line can be tested",
            "No requirement contradicts another",
            "The requirements cover the idea",
            "Every requirement is served by a component or a decision",
            "Every decision names the options it rejected",
            "data, money, identity or the network",
            "Every target can be measured",
            "Every requirement is delivered by a unit and proved by a check",
            "at most 8 points",
            "Each check can run and can prove what it names",
            "The stops (checkpoints that wait for the human) are sensible",
            "The markets are named",
            "Each legal record has a source",
            "Judge every stage the amendment touches by the rules of that stage's part",
            "Stage coverage",
            "What the amendment leaves unproved",
            "It judges only that the stages agree with each other",
        ],
    );
}

#[test]
fn the_skill_says_what_a_finding_holds_and_when_an_earlier_one_is_fixed() {
    has(
        &role(),
        &[
            "a severity (critical, high, medium or low)",
            "the action that fixes it",
            "only when the human would approve something wrong because of it",
            "Mark an earlier finding fixed only after reading the change",
        ],
    );
}

#[test]
fn the_skill_limits_the_stage_review_request() {
    has(
        &role(),
        &[
            "Only the solo amendment reviewer may ask",
            "large or specialised",
            "names the stage review it asks for",
            "at most once for a stage",
            "A stage reviewer never asks",
        ],
    );
}

#[test]
fn the_skill_forbids_approving_and_deciding_for_the_human() {
    has(
        &role(),
        &[
            "You decide nothing for the human and approve nothing",
            "the human accepts a finding only in their own words",
        ],
    );
}

#[test]
fn the_skill_settles_the_review_and_stops_when_parked() {
    has(
        &role(),
        &[
            "bf evidence attach <check> <file> --outcome met|failed",
            "one sentence",
            "because it is parked",
        ],
    );
}

/// Every file under the folders, at any depth, with more than `cap` lines, with its count. A file under a
/// skill's `scripts/` folder that does not end in `.md` is code and is left out (R-106); a Markdown file there is
/// an instruction file and stays held.
fn files_over(dirs: &[PathBuf], cap: usize) -> Vec<(PathBuf, usize)> {
    let mut over = Vec::new();
    for dir in dirs {
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let parts: Vec<_> = p.strip_prefix(dir).unwrap().components().collect();
                    let in_scripts = parts.len() >= 3 && parts[1].as_os_str() == "scripts";
                    if in_scripts && p.extension().is_none_or(|x| x != "md") {
                        continue;
                    }
                    let n = fs::read_to_string(&p).unwrap().lines().count();
                    if n > cap {
                        over.push((p, n));
                    }
                }
            }
        }
    }
    over.sort();
    over
}

#[test]
fn each_harness_instruction_file_stays_at_most_two_hundred_lines() {
    let dirs = [repo("harness/claude/skills"), repo("harness/claude/agents")];
    let over = files_over(&dirs, 200);
    let named: Vec<String> = over
        .iter()
        .map(|(p, n)| format!("{} has {n} lines", p.display()))
        .collect();
    assert!(over.is_empty(), "{}", named.join("; "));
}

#[test]
fn the_walk_returns_only_the_file_over_the_cap() {
    let tmp = tempfile::tempdir().unwrap();
    let sub = tmp.path().join("deep");
    fs::create_dir(&sub).unwrap();
    fs::write(tmp.path().join("ok.md"), "x\n".repeat(200)).unwrap();
    fs::write(sub.join("long.md"), "x\n".repeat(201)).unwrap();
    let over = files_over(&[tmp.path().to_path_buf()], 200);
    assert_eq!(over, vec![(sub.join("long.md"), 201)]);
}

/// R-106 acceptances 4 and 5: a script of 201 lines in a skill's `scripts/` folder passes, and a Markdown file
/// of 201 lines in that folder or beside the skill fails.
#[test]
fn a_script_of_201_lines_in_a_skills_scripts_folder_passes_and_a_markdown_file_there_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let scripts = tmp.path().join("a-skill/scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join("check.py"), "x = 1\n".repeat(201)).unwrap();
    fs::write(scripts.join("run.sh"), "true\n".repeat(201)).unwrap();
    assert_eq!(files_over(&[tmp.path().to_path_buf()], 200), vec![]);
    // A Markdown file in the folder is an instruction file and is held.
    fs::write(scripts.join("notes.md"), "x\n".repeat(201)).unwrap();
    // So is a Markdown file beside the skill's own files, and a script outside any scripts folder.
    fs::write(tmp.path().join("a-skill/SKILL.md"), "x\n".repeat(201)).unwrap();
    fs::write(tmp.path().join("a-skill/helper.py"), "x = 1\n".repeat(201)).unwrap();
    let over = files_over(&[tmp.path().to_path_buf()], 200);
    assert_eq!(
        over,
        vec![
            (tmp.path().join("a-skill/SKILL.md"), 201),
            (tmp.path().join("a-skill/helper.py"), 201),
            (scripts.join("notes.md"), 201),
        ]
    );
}
