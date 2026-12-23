//! R-82, acceptance 6 (D-249): an agent file keeps only what holds for every kind of its role. Outside the
//! front matter's `name` line and its `## May not` section, it names no kind of work but its own role and
//! none of the words checkpoint, unit, sync, probe, suite, timing and draft. A kind of work is matched by its
//! name in the list below, with each hyphen also read as a space, as a whole word and in any case; each
//! listed word is matched as the start of a word in any case. The command `bf sync` is no kind of work: every
//! role runs it, so its name is taken out before the words are looked for. The test scans the agent files only, never its
//! own source.

use std::fs;
use std::path::{Path, PathBuf};

/// The names of kinds of work that an engine of before knew: an agent file is for its own role only.
const KINDS: [&str; 17] = [
    "builder",
    "reviewer",
    "verifier",
    "designer",
    "uiux-designer",
    "fix-designer",
    "knowledge-writer",
    "security-expert",
    "lawyer",
    "rule-proposer",
    "design-reviewer",
    "security-auditor",
    "legal-auditor",
    "uiux-verifier",
    "repair-judge",
    "findings-judge",
    "release-judge",
];

const WORDS: [&str; 7] = [
    "checkpoint",
    "unit",
    "sync",
    "probe",
    "suite",
    "timing",
    "draft",
];

fn agents_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents")
}

/// The text the rule reads: the file without the `name:` line of its front matter and without its
/// `## May not` section (from that heading to the next `## ` heading or the end).
fn judged_text(text: &str) -> String {
    let mut out = Vec::new();
    let mut front = 0;
    let mut may_not = false;
    for line in text.lines() {
        if line == "---" && front < 2 {
            front += 1;
            out.push(line);
            continue;
        }
        if front == 1 && line.starts_with("name:") {
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            may_not = h.trim().eq_ignore_ascii_case("May not");
        }
        if !may_not {
            out.push(line);
        }
    }
    out.join("\n")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// The positions of `needle` (lower case) in `hay` (lower case) that start a word; with `whole`, that also
/// end one.
fn found(hay: &str, needle: &str, whole: bool) -> bool {
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        let at = from + i;
        let before = hay[..at].chars().next_back();
        let after = hay[at + needle.len()..].chars().next();
        let starts = !before.is_some_and(is_word_char);
        let ends = !after.is_some_and(is_word_char);
        if starts && (!whole || ends) {
            return true;
        }
        from = at + needle.len();
    }
    false
}

/// The faults of one agent file: each kind of the table other than its own role, and each listed word.
fn faults(role: &str, text: &str) -> Vec<String> {
    let t = judged_text(text).to_lowercase().replace("`bf sync`", "");
    let mut out = Vec::new();
    for k in KINDS {
        if k == role {
            continue;
        }
        for form in [k.to_string(), k.replace('-', " ")] {
            if found(&t, &form.to_lowercase(), true) {
                out.push(format!("{role}: names the kind {k}"));
                break;
            }
        }
    }
    for w in WORDS {
        if found(&t, w, false) {
            out.push(format!("{role}: holds the word {w}"));
        }
    }
    out
}

fn role_files() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = fs::read_dir(agents_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        // The migrator of an old run is a fifth agent file with its own text; it is not one of the four roles.
        .filter(|p| p.file_stem().is_some_and(|s| s != "migrator"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().to_string(),
                fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn an_agent_file_names_no_other_kind_and_none_of_the_words_of_one_kind_of_work() {
    let files = role_files();
    assert_eq!(files.len(), 4, "the four agent files");
    let mut all = Vec::new();
    for (role, text) in &files {
        all.extend(faults(role, text));
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn a_checkpoint_review_line_in_what_is_fixed_for_the_reviewer_is_a_fault_and_one_under_may_not_is_not() {
    let (_, text) = role_files()
        .into_iter()
        .find(|(r, _)| r == "reviewer")
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let copy = tmp.path().join("reviewer.md");
    let line = "In a checkpoint review, run probes.";
    // The line goes to the end of the section `## What is fixed`.
    let next = "\n## The rest is your call";
    assert!(text.contains(next));
    let in_fixed = text.replacen(next, &format!("- {line}\n{next}"), 1);
    fs::write(&copy, &in_fixed).unwrap();
    let got = faults("reviewer", &fs::read_to_string(&copy).unwrap());
    assert_eq!(
        got,
        vec![
            "reviewer: holds the word checkpoint".to_string(),
            "reviewer: holds the word probe".to_string(),
        ]
    );
    // The same line under `## May not` is outside what the rule reads.
    let in_may_not = format!("{}\n\n## May not\n\n- {line}\n", text.trim_end());
    fs::write(&copy, &in_may_not).unwrap();
    assert!(faults("reviewer", &fs::read_to_string(&copy).unwrap()).is_empty());
}

#[test]
fn the_helpers_claim_no_token_and_wait_for_no_brief() {
    for (role, text) in role_files() {
        if role != "implementer" && role != "reviewer" {
            continue;
        }
        let t = text.to_lowercase();
        for gone in ["token", "brief", "bf roles", "bf ask", "bf report"] {
            assert!(!t.contains(gone), "{role}: names `{gone}`");
        }
    }
}

#[test]
fn every_agent_and_session_file_says_where_it_runs_in_at_most_eight_lines() {
    let skill = |name: &str| agents_dir().join(format!("../skills/{name}/SKILL.md"));
    let agents = fs::read_dir(agents_dir()).unwrap().map(|e| e.unwrap().path());
    for p in agents.chain([skill("factory"), skill("conductor")]) {
        let text = fs::read_to_string(&p).unwrap();
        let (_, part) = text
            .split_once("\n## Where you run\n")
            .unwrap_or_else(|| panic!("{}: no such part", p.display()));
        let part = part.split("\n## ").next().unwrap();
        let lines = part.lines().filter(|l| !l.trim().is_empty()).count();
        assert!(lines <= 8, "{} has {lines} lines", p.display());
        for named in ["usage limits", "state branch", "`bf sync`", "`bf job list`"] {
            assert!(part.contains(named), "{} leaves out {named}", p.display());
        }
    }
}
