//! The harness is in the new style, proved against the kind table (C-43; R-86, TH-24, TH-35). The
//! kind table (C-27) names for each kind its batch of skills and its review guide; this file reads
//! the table and the harness folders and fails on each fault C-43 lists: a kind with no batch or a
//! skill that is not there, a batch without `bf-commands`, a skill without `## Method` or
//! `## Result`, a reviewer or auditor kind with no guide or a guide short of a heading, a stage of
//! the conductor's skill that no kind works, a skill that names an agent file, an agents folder that
//! holds more or less than the four files, a rule line of the shared skill that stands in another
//! file, a script that no test of `skill_scripts.rs` names, and a guard hook that does not match `*`.
//!
//! Each check is a function of a tree and a kind table, so one test reads the real harness and the
//! real table and finds nothing, and one test per fault breaks a copy of the tree (or the table) in
//! that one way and finds that fault.

use bf::roles::kinds::KINDS;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The shared skill every batch holds.
const SHARED: &str = "bf-commands";

/// The skill of the consistency script (C-40): it has the headings of a script's skill, not a kind's
/// `## Method` and `## Result` (C-39 lists the kind skills and leaves it out).
const SCRIPT_SKILL: &str = "design-consistency";

/// The four agent files of the new harness (C-37).
const AGENT_FILES: [&str; 4] = ["implementer.md", "judge.md", "reviewer.md", "verifier.md"];

/// The agent files of the base harness that C-42 removes.
const OLD_AGENT_NAMES: [&str; 13] = [
    "builder",
    "designer",
    "design-reviewer",
    "fix-designer",
    "knowledge-writer",
    "lawyer",
    "legal-auditor",
    "repair-judge",
    "rule-proposer",
    "security-auditor",
    "security-expert",
    "uiux-designer",
    "uiux-verifier",
];

/// The four fixed headings of a review guide (D-200).
const GUIDE_PARTS: [&str; 4] = ["What to check", "Order", "Commands", "A finding holds"];

/// A rule line of the shared skill shorter than this is a list item, not a rule.
const RULE_MIN: usize = 30;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A row of the kind table, as far as this file reads it.
#[derive(Clone, Debug)]
struct KindRow {
    name: String,
    role: String,
    batch: Vec<String>,
    guide: Option<String>,
}

fn real_kinds() -> Vec<KindRow> {
    KINDS
        .iter()
        .map(|k| KindRow {
            name: k.name.to_string(),
            role: k.role.to_string(),
            batch: k.batch.iter().map(|s| s.name.to_string()).collect(),
            guide: k.guide.map(str::to_string),
        })
        .collect()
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

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    walk(dir, &mut v);
    v.sort();
    v
}

fn skills_dir(root: &Path) -> PathBuf {
    root.join("harness/claude/skills")
}

fn skill_text(root: &Path, name: &str) -> Option<String> {
    fs::read_to_string(skills_dir(root).join(name).join("SKILL.md")).ok()
}

/// The text under the line `## <heading>`, up to the next `## ` or `# ` heading; `None` when the
/// heading is not there. Lower headings belong to it.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let wanted = format!("## {heading}");
    let mut start = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        match start {
            None if bare == wanted => start = Some(at + line.len()),
            Some(s) if bare.starts_with("## ") || bare.starts_with("# ") => {
                return Some(&text[s..at]);
            }
            _ => {}
        }
        at += line.len();
    }
    start.map(|s| &text[s..])
}

/// Whether the text has the section and a line under it.
fn has_section(text: &str, heading: &str) -> bool {
    section(text, heading).is_some_and(|b| b.lines().any(|l| !l.trim().is_empty()))
}

/// Every skill the batches name, once, in a stable order.
fn skills_of(kinds: &[KindRow]) -> BTreeSet<&str> {
    kinds
        .iter()
        .flat_map(|k| k.batch.iter().map(String::as_str))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The checks. Each returns one line for each fault; a line starts with the tag of its fault.

/// A kind names no batch or a skill that is not under `harness/claude/skills/`; a batch lacks
/// `bf-commands`.
fn batch_faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let mut out = Vec::new();
    for k in kinds {
        if k.batch.is_empty() {
            out.push(format!("no-batch: kind {} names no batch", k.name));
        }
        for s in &k.batch {
            if skill_text(root, s).is_none() {
                out.push(format!(
                    "no-skill: kind {} names the skill {s}, which is not under harness/claude/skills/",
                    k.name
                ));
            }
        }
        if !k.batch.iter().any(|s| s == SHARED) {
            out.push(format!("no-shared: the batch of {} lacks {SHARED}", k.name));
        }
    }
    out
}

/// A skill of a batch lacks `## Method` or `## Result`.
fn heading_faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let mut out = Vec::new();
    for s in skills_of(kinds) {
        if s == SCRIPT_SKILL {
            continue;
        }
        let Some(text) = skill_text(root, s) else {
            continue;
        };
        for h in ["Method", "Result"] {
            if !has_section(&text, h) {
                out.push(format!("no-heading: the skill {s} lacks `## {h}`"));
            }
        }
    }
    out
}

/// A reviewer or auditor kind names no guide, or its guide lacks one of the four headings.
fn guide_faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let mut out = Vec::new();
    for k in kinds.iter().filter(|k| k.role == "reviewer") {
        let Some(guide) = &k.guide else {
            out.push(format!(
                "no-guide: the reviewer kind {} names no guide",
                k.name
            ));
            continue;
        };
        let Some(text) = skill_text(root, guide) else {
            out.push(format!(
                "no-guide: the guide {guide} of {} is not a skill of the harness",
                k.name
            ));
            continue;
        };
        for h in GUIDE_PARTS {
            if !has_section(&text, h) {
                out.push(format!("guide-heading: the guide {guide} lacks `## {h}`"));
            }
        }
    }
    out
}

/// The skills the gates of the conductor's `design-stages.md` name, as `(gate, skills)`: the first
/// cell of a row of its table, and each `` (`skill`) `` of the second cell.
fn stages(root: &Path) -> Vec<(String, Vec<String>)> {
    let path = root.join("harness/claude/skills/factory/design-stages.md");
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| l.starts_with('|')) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 2 || cells[0] == "Gate" || cells[0].starts_with('-') {
            continue;
        }
        let mut skills = Vec::new();
        let mut rest = cells[1];
        while let Some(i) = rest.find("(`") {
            let after = &rest[i + 2..];
            let Some(j) = after.find("`)") else { break };
            skills.push(after[..j].to_string());
            rest = &after[j + 2..];
        }
        out.push((cells[0].to_string(), skills));
    }
    out
}

/// The words with which the conductor's skill names the worker of a matter, longest first, and the
/// kinds each stands for.
const WORKERS: &[(&str, &[&str])] = &[
    ("ui/ux designer", &["uiux-designer"]),
    ("ui/ux verifier", &["uiux-verifier"]),
    ("design reviewer", &["design-reviewer"]),
    (
        "security or legal auditor",
        &["security-auditor", "legal-auditor"],
    ),
    ("security auditor", &["security-auditor"]),
    ("legal auditor", &["legal-auditor"]),
    ("security expert", &["security-expert"]),
    ("knowledge writer", &["knowledge-writer"]),
    ("rule proposer", &["rule-proposer"]),
    ("designer", &["designer"]),
    ("builder", &["builder"]),
    ("reviewer", &["reviewer"]),
    ("verifier", &["verifier"]),
    ("lawyer", &["lawyer"]),
    (
        "judge",
        &["repair-judge", "findings-judge", "release-judge"],
    ),
];

/// A row of "Where a matter goes" whose second cell starts with one of these goes to no kind of
/// work: it is the human's, another session's or a collector's (which is no kind).
const NO_KIND_ROWS: [&str; 3] = ["The human", "Another session", "A collector"];

/// The kinds a cell of the conductor's skill names, by the words of `WORKERS`.
fn kinds_named(cell: &str) -> Vec<&'static str> {
    let mut rest = cell.to_lowercase();
    let mut out = Vec::new();
    for (phrase, kinds) in WORKERS {
        if rest.contains(phrase) {
            out.extend(kinds.iter().copied());
            rest = rest.replace(phrase, &" ".repeat(phrase.len()));
        }
    }
    out
}

/// The rows of the table under `## Where a matter goes` in the conductor's skill, as
/// `(matter, goes to)`.
fn matters(root: &Path) -> Vec<(String, String)> {
    let text = skill_text(root, "factory").unwrap_or_default();
    let body = section(&text, "Where a matter goes").unwrap_or("");
    body.lines()
        .filter(|l| l.starts_with('|'))
        .filter_map(|l| {
            let cells: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
            (cells.len() == 2 && cells[0] != "Matter" && !cells[0].starts_with('-'))
                .then(|| (cells[0].to_string(), cells[1].to_string()))
        })
        .collect()
}

/// The gates the loop of the conductor's skill names: the backticked words of its first step that
/// are no file.
fn loop_gates(root: &Path) -> Vec<String> {
    let text = skill_text(root, "factory").unwrap_or_default();
    let Some(step) = section(&text, "The loop")
        .and_then(|b| b.lines().find(|l| l.starts_with("1. ")))
    else {
        return Vec::new();
    };
    step.split('`')
        .skip(1)
        .step_by(2)
        .filter(|w| !w.ends_with(".md"))
        .map(str::to_string)
        .collect()
}

/// A matter the conductor's skill sends out that no kind works: a row of "Where a matter goes"
/// that names no kind of work, or a kind the kind table lacks, and a gate of the loop that
/// `design-stages.md` does not list.
fn matter_faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let mut out = Vec::new();
    let rows = matters(root);
    if rows.is_empty() {
        return vec!["no-kind: the conductor's skill has no table `Where a matter goes`".into()];
    }
    for (matter, goes) in rows {
        if NO_KIND_ROWS.iter().any(|p| goes.starts_with(p)) {
            continue;
        }
        let named = kinds_named(&goes);
        if named.is_empty() {
            out.push(format!(
                "no-kind: the matter `{matter}` goes to `{goes}`, which names no kind of work"
            ));
        }
        for k in named {
            if !kinds.iter().any(|row| row.name == k) {
                out.push(format!(
                    "no-kind: the matter `{matter}` goes to the kind {k}, which the kind table lacks"
                ));
            }
        }
    }
    let gates = stages(root);
    let gates: Vec<&str> = gates.iter().map(|(g, _)| g.as_str()).collect();
    let named = loop_gates(root);
    if named.is_empty() {
        out.push("no-kind: the loop of the conductor's skill names no gate".to_string());
    }
    for g in &named {
        if !gates.contains(&g.as_str()) {
            out.push(format!(
                "no-kind: the loop names the gate {g}, which design-stages.md does not list"
            ));
        }
    }
    for g in &gates {
        if !named.iter().any(|n| n == g) {
            out.push(format!(
                "no-kind: the gate {g} of design-stages.md is not in the loop"
            ));
        }
    }
    out
}

/// A stage the conductor's skill runs has no kind: a gate names no skill, or a skill that no
/// kind's batch holds, or another stage of the conductor's skill goes to no kind (`matter_faults`).
fn stage_faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let stages = stages(root);
    if stages.is_empty() {
        return vec!["no-stage: design-stages.md lists no stage".to_string()];
    }
    let held = skills_of(kinds);
    let mut out = Vec::new();
    for (gate, skills) in stages {
        if skills.is_empty() {
            out.push(format!(
                "no-kind: the stage {gate} names no skill of a kind"
            ));
        }
        for s in skills {
            if !held.contains(s.as_str()) {
                out.push(format!(
                    "no-kind: the stage {gate} runs the skill {s}, which no kind's batch holds"
                ));
            }
        }
    }
    out.extend(matter_faults(root, kinds));
    out
}

/// A skill names an agent file: a path under `.claude/agents`, or the file name of one of the four
/// files or of one of the 13 that C-42 removed.
fn agent_name_faults(root: &Path) -> Vec<String> {
    let mut needles: Vec<String> = vec![".claude/agents".to_string()];
    needles.extend(AGENT_FILES.iter().map(|f| f.to_string()));
    needles.extend(OLD_AGENT_NAMES.iter().map(|n| format!("{n}.md")));
    let mut out = Vec::new();
    for f in files_under(&skills_dir(root)) {
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        for n in needles.iter().filter(|n| text.contains(n.as_str())) {
            let rel = f.strip_prefix(root).unwrap_or(&f).display();
            out.push(format!("names-agent-file: {rel} names `{n}`"));
        }
    }
    out
}

/// `harness/claude/agents/` holds a file other than the four, or lacks one of them.
fn agents_folder_faults(root: &Path) -> Vec<String> {
    let dir = root.join("harness/claude/agents");
    let mut have: Vec<String> = fs::read_dir(&dir)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    have.sort();
    let mut out = Vec::new();
    for f in &have {
        if !AGENT_FILES.contains(&f.as_str()) {
            out.push(format!("agents-extra: harness/claude/agents/ holds {f}"));
        }
    }
    for f in AGENT_FILES {
        if !have.iter().any(|h| h == f) {
            out.push(format!("agents-missing: harness/claude/agents/ lacks {f}"));
        }
    }
    out
}

/// The rule lines of the shared skill: the list items of its `## Method` and `## Result`.
fn rule_lines(root: &Path) -> Vec<String> {
    let text = skill_text(root, SHARED).unwrap_or_default();
    ["Method", "Result"]
        .iter()
        .filter_map(|h| section(&text, h))
        .flat_map(|b| b.lines())
        .map(str::trim)
        .filter(|l| l.starts_with("- ") && l.len() >= RULE_MIN)
        .map(str::to_string)
        .collect()
}

/// A rule line of the shared skill stands word for word in another file of the harness.
fn shared_rule_faults(root: &Path) -> Vec<String> {
    let rules = rule_lines(root);
    if rules.is_empty() {
        return vec![format!("no-rules: {SHARED} holds no rule line")];
    }
    let own = skills_dir(root).join(SHARED).join("SKILL.md");
    let mut out = Vec::new();
    for f in files_under(&root.join("harness/claude")) {
        if f == own {
            continue;
        }
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        for r in rules.iter().filter(|r| text.contains(r.as_str())) {
            let rel = f.strip_prefix(root).unwrap_or(&f).display();
            let head: String = r.chars().take(50).collect();
            out.push(format!(
                "repeated-rule: {rel} repeats a rule of {SHARED}: {head}"
            ));
        }
    }
    out
}

/// Rust source with each comment replaced by spaces, strings kept (a `//` inside a string is no comment).
fn without_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                out[i] = b' ';
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            let mut depth = 0;
            while i < b.len() {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if b[i] != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
            }
        } else if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if b[i] == b'\'' && b.get(i + 1) == Some(&b'"') && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else {
            i += 1;
        }
    }
    String::from_utf8(out).expect("blanking comments keeps the text valid")
}

/// A script under a skill's `scripts/` folder that the code of `skill_scripts.rs` does not name. The
/// name must stand in code or in a string, not in a comment.
fn script_faults(root: &Path) -> Vec<String> {
    let tests = without_comments(
        &fs::read_to_string(root.join("crates/bf/tests/skill_scripts.rs")).unwrap_or_default(),
    );
    let skills = skills_dir(root);
    let mut out = Vec::new();
    for f in files_under(&skills) {
        let rel = f
            .strip_prefix(&skills)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let parts: Vec<&str> = rel.split('/').collect();
        // `<skill>/scripts/<file>`, or a file deeper in the folder.
        if parts.len() >= 3 && parts[1] == "scripts" && !tests.contains(&rel) {
            out.push(format!(
                "unnamed-script: {rel} is named by no test of skill_scripts.rs"
            ));
        }
    }
    out
}

/// The matcher of the guard's PreToolUse entry is anything but `*`.
fn matcher_faults(root: &Path) -> Vec<String> {
    let path = root.join("harness/claude/settings.fragment.json");
    let Ok(text) = fs::read_to_string(path) else {
        return vec!["matcher: settings.fragment.json is not there".to_string()];
    };
    let v: Value = serde_json::from_str(&text).expect("the fragment is JSON");
    let entries = v["hooks"]["PreToolUse"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let guards: Vec<&Value> = entries
        .iter()
        .filter(|e| {
            e["hooks"].as_array().is_some_and(|hs| {
                hs.iter().any(|h| {
                    h["command"]
                        .as_str()
                        .is_some_and(|c| c.starts_with("bf guard"))
                })
            })
        })
        .collect();
    if guards.is_empty() {
        return vec!["matcher: no PreToolUse entry runs `bf guard`".to_string()];
    }
    guards
        .iter()
        .filter(|e| e["matcher"].as_str() != Some("*"))
        .map(|e| {
            format!(
                "matcher: the guard's matcher is {}, not \"*\"",
                e["matcher"]
            )
        })
        .collect()
}

/// Every fault of the tree and the table.
fn faults(root: &Path, kinds: &[KindRow]) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(batch_faults(root, kinds));
    out.extend(heading_faults(root, kinds));
    out.extend(guide_faults(root, kinds));
    out.extend(stage_faults(root, kinds));
    out.extend(agent_name_faults(root));
    out.extend(agents_folder_faults(root));
    out.extend(shared_rule_faults(root));
    out.extend(script_faults(root));
    out.extend(matcher_faults(root));
    out
}

// ---------------------------------------------------------------------------------------------
// The harness as it is.

#[test]
fn the_harness_is_in_the_new_style_against_the_kind_table() {
    let found = faults(&repo(), &real_kinds());
    assert!(
        found.is_empty(),
        "the harness is not in the new style:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_real_table_has_the_17_kinds_each_with_a_batch_that_starts_with_the_shared_skill() {
    let kinds = real_kinds();
    assert_eq!(kinds.len(), 17);
    for k in &kinds {
        assert_eq!(
            k.batch.first().map(String::as_str),
            Some(SHARED),
            "{}",
            k.name
        );
        assert!(k.batch.len() >= 2, "{}", k.name);
    }
}

#[test]
fn every_reviewer_and_auditor_kind_of_the_real_table_names_a_guide_of_its_batch() {
    let reviewers: Vec<KindRow> = real_kinds()
        .into_iter()
        .filter(|k| k.role == "reviewer")
        .collect();
    let names: Vec<&str> = reviewers.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "reviewer",
            "design-reviewer",
            "security-auditor",
            "legal-auditor"
        ]
    );
    for k in &reviewers {
        let g = k.guide.as_deref().expect("a guide");
        assert!(k.batch.iter().any(|s| s == g), "{}", k.name);
    }
}

// ---------------------------------------------------------------------------------------------
// One fault at a time, on a copy of the tree.

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

/// A copy of what the checks read: the agents, skills and commands, the settings fragment and the
/// tests of the scripts.
fn tree() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let from = repo();
    for dir in ["agents", "skills", "commands"] {
        copy_tree(
            &from.join("harness/claude").join(dir),
            &tmp.path().join("harness/claude").join(dir),
        );
    }
    for file in [
        "harness/claude/settings.fragment.json",
        "crates/bf/tests/skill_scripts.rs",
    ] {
        let to = tmp.path().join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(from.join(file), to).unwrap();
    }
    tmp
}

fn edit(root: &Path, rel: &str, f: impl FnOnce(String) -> String) {
    let p = root.join(rel);
    let text = fs::read_to_string(&p).unwrap();
    fs::write(p, f(text)).unwrap();
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// Fails unless exactly the faults that begin with `tag` are found, each once more than none.
fn only(found: &[String], tag: &str) {
    assert!(
        found.iter().any(|f| f.starts_with(tag)),
        "no `{tag}` fault found: {found:?}"
    );
    assert!(
        found.iter().all(|f| f.starts_with(tag)),
        "a fault other than `{tag}` found: {found:?}"
    );
}

fn kind_mut<'a>(kinds: &'a mut [KindRow], name: &str) -> &'a mut KindRow {
    kinds.iter_mut().find(|k| k.name == name).unwrap()
}

#[test]
fn a_copy_of_the_tree_has_no_fault_so_each_test_below_finds_only_its_own() {
    assert_eq!(faults(tree().path(), &real_kinds()), Vec::<String>::new());
}

#[test]
fn a_kind_with_no_batch_fails() {
    let mut kinds = real_kinds();
    kind_mut(&mut kinds, "lawyer").batch.clear();
    let found = batch_faults(tree().path(), &kinds);
    assert!(
        found.iter().any(|f| f.starts_with("no-batch: kind lawyer")),
        "{found:?}"
    );
}

#[test]
fn a_kind_naming_a_skill_that_is_not_under_the_skills_folder_fails() {
    let mut kinds = real_kinds();
    kind_mut(&mut kinds, "builder")
        .batch
        .push("no-such-skill".into());
    let found = faults(tree().path(), &kinds);
    only(&found, "no-skill:");
    assert!(found[0].contains("no-such-skill"), "{found:?}");
    // A folder with no SKILL.md is not a skill either.
    let t = tree();
    fs::remove_file(t.path().join("harness/claude/skills/build-unit/SKILL.md")).unwrap();
    let found = batch_faults(t.path(), &real_kinds());
    assert!(found.iter().any(|f| f.contains("build-unit")), "{found:?}");
}

#[test]
fn a_batch_without_bf_commands_fails() {
    let mut kinds = real_kinds();
    kind_mut(&mut kinds, "verifier")
        .batch
        .retain(|s| s != SHARED);
    let found = faults(tree().path(), &kinds);
    only(&found, "no-shared:");
    assert!(found[0].contains("verifier"), "{found:?}");
}

#[test]
fn a_skill_without_method_or_without_result_fails() {
    let t = tree();
    edit(t.path(), "harness/claude/skills/build-unit/SKILL.md", |s| {
        s.replace("\n## Method\n", "\n## Steps\n")
    });
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-heading:");
    assert_eq!(
        found,
        vec!["no-heading: the skill build-unit lacks `## Method`"]
    );

    let t = tree();
    edit(
        t.path(),
        "harness/claude/skills/verify-uiux/SKILL.md",
        |s| s.replace("\n## Result\n", "\n## Outcome\n"),
    );
    let found = faults(t.path(), &real_kinds());
    assert_eq!(
        found,
        vec!["no-heading: the skill verify-uiux lacks `## Result`"]
    );
}

#[test]
fn a_heading_with_nothing_under_it_does_not_count() {
    let t = tree();
    edit(
        t.path(),
        "harness/claude/skills/rule-proposal/SKILL.md",
        |s| {
            let at = s.find("\n## Result\n").unwrap();
            format!("{}\n## Result\n", &s[..at])
        },
    );
    let found = faults(t.path(), &real_kinds());
    assert_eq!(
        found,
        vec!["no-heading: the skill rule-proposal lacks `## Result`"]
    );
}

#[test]
fn the_consistency_skill_has_the_headings_of_a_script_skill_and_is_left_out_of_the_two() {
    let text = skill_text(&repo(), SCRIPT_SKILL).unwrap();
    assert!(!has_section(&text, "Method") && !has_section(&text, "Result"));
    assert!(has_section(&text, "How to run it"));
    assert!(skills_of(&real_kinds()).contains(SCRIPT_SKILL));
}

#[test]
fn a_reviewer_or_auditor_kind_with_no_guide_fails() {
    let mut kinds = real_kinds();
    kind_mut(&mut kinds, "legal-auditor").guide = None;
    let found = faults(tree().path(), &kinds);
    only(&found, "no-guide:");
    assert!(found[0].contains("legal-auditor"), "{found:?}");
    // A kind of another role needs none.
    let mut kinds = real_kinds();
    kind_mut(&mut kinds, "builder").guide = None;
    assert!(guide_faults(tree().path(), &kinds).is_empty());
}

#[test]
fn a_guide_that_lacks_one_of_its_four_headings_fails() {
    for heading in GUIDE_PARTS {
        let t = tree();
        edit(
            t.path(),
            "harness/claude/skills/audit-security/SKILL.md",
            |s| s.replace(&format!("\n## {heading}\n"), "\n## Elsewhere\n"),
        );
        let found = faults(t.path(), &real_kinds());
        assert_eq!(
            found,
            vec![format!(
                "guide-heading: the guide audit-security lacks `## {heading}`"
            )]
        );
    }
}

#[test]
fn a_stage_of_the_conductors_skill_that_no_kind_works_fails() {
    // A stage whose skill no batch holds.
    let t = tree();
    edit(
        t.path(),
        "harness/claude/skills/factory/design-stages.md",
        |s| {
            s.replace(
                "| plan | designer (`design-plan`) |",
                "| plan | designer (`design-planning`) |",
            )
        },
    );
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-kind:");
    assert!(
        found[0].contains("plan") && found[0].contains("design-planning"),
        "{found:?}"
    );

    // A stage that names no skill.
    let t = tree();
    edit(
        t.path(),
        "harness/claude/skills/factory/design-stages.md",
        |s| {
            s.replace(
                "| ui | UI/UX designer (`design-uiux`);",
                "| ui | UI/UX designer;",
            )
        },
    );
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-kind:");
    assert!(found[0].contains("stage ui"), "{found:?}");

    // The batch that held the skill is gone from the table.
    let mut kinds = real_kinds();
    for k in kinds.iter_mut() {
        k.batch.retain(|s| s != "design-uiux");
    }
    let found = stage_faults(tree().path(), &kinds);
    assert!(found.iter().any(|f| f.contains("design-uiux")), "{found:?}");
}

#[test]
fn the_stages_are_the_five_gates_each_with_a_skill_of_a_kind() {
    let got = stages(&repo());
    let gates: Vec<&str> = got.iter().map(|(g, _)| g.as_str()).collect();
    assert_eq!(
        gates,
        ["idea", "requirements", "ui", "architecture", "plan"]
    );
    assert!(got.iter().all(|(_, s)| !s.is_empty()));
}

#[test]
fn the_rows_of_where_a_matter_goes_name_the_kinds_that_work_them() {
    let rows = matters(&repo());
    assert_eq!(rows.len(), 9, "{rows:?}");
    let kind_of = |matter: &str| -> Vec<&str> {
        let (_, goes) = rows.iter().find(|(m, _)| m.starts_with(matter)).unwrap();
        kinds_named(goes)
    };
    assert_eq!(
        kind_of("Records of a stage"),
        ["uiux-designer", "security-expert", "designer", "lawyer"]
    );
    assert_eq!(kind_of("A design gate"), ["design-reviewer", "designer"]);
    assert_eq!(kind_of("A unit"), ["builder", "reviewer", "verifier"]);
    assert_eq!(
        kind_of("A checkpoint's audit"),
        ["uiux-verifier", "security-auditor", "legal-auditor"]
    );
    assert_eq!(
        kind_of("A block"),
        ["repair-judge", "findings-judge", "release-judge"]
    );
    assert_eq!(kind_of("A note"), ["knowledge-writer", "rule-proposer"]);
    assert_eq!(loop_gates(&repo()), ["idea", "requirements", "ui", "architecture", "plan"]);
}

#[test]
fn a_matter_of_the_conductors_skill_that_no_kind_works_fails() {
    // A row that names no worker.
    let t = tree();
    edit(t.path(), "harness/claude/skills/factory/SKILL.md", |s| {
        s.replace(
            "| The judge the directive names (`absent.md`, `repair.md`) |",
            "| Whoever the directive names (`absent.md`, `repair.md`) |",
        )
    });
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-kind:");
    assert!(found[0].contains("A block"), "{found:?}");

    // A new row for a new stage that names none.
    let t = tree();
    edit(t.path(), "harness/claude/skills/factory/SKILL.md", |s| {
        s.replace(
            "| A search of the code",
            "| A penetration run | Somebody |\n| A search of the code",
        )
    });
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-kind:");
    assert!(found[0].contains("A penetration run"), "{found:?}");

    // A new row that names a worker passes.
    let t = tree();
    edit(t.path(), "harness/claude/skills/factory/SKILL.md", |s| {
        s.replace(
            "| A search of the code",
            "| A penetration run | The security auditor |\n| A search of the code",
        )
    });
    assert!(faults(t.path(), &real_kinds()).is_empty());

    // A worker the kind table lacks.
    let mut kinds = real_kinds();
    kinds.retain(|k| k.name != "knowledge-writer");
    let found = matter_faults(tree().path(), &kinds);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("A note of code knowledge") && found[0].contains("knowledge-writer"),
        "{found:?}"
    );
}

#[test]
fn a_gate_of_the_loop_that_design_stages_lacks_fails_and_so_does_one_the_loop_lacks() {
    let t = tree();
    edit(t.path(), "harness/claude/skills/factory/SKILL.md", |s| {
        s.replace("`plan` (`design-stages.md`)", "`planning` (`design-stages.md`)")
    });
    let found = faults(t.path(), &real_kinds());
    only(&found, "no-kind:");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|f| f.contains("gate planning")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("gate plan of")), "{found:?}");
}

#[test]
fn a_skill_that_names_an_agent_file_fails() {
    for named in [
        "implementer.md",
        "the file .claude/agents/judge.md",
        "security-auditor.md",
    ] {
        let t = tree();
        edit(
            t.path(),
            "harness/claude/skills/review-unit/SKILL.md",
            |s| format!("{s}\nSee {named}.\n"),
        );
        let found = faults(t.path(), &real_kinds());
        only(&found, "names-agent-file:");
        assert!(found[0].contains("review-unit"), "{found:?}");
    }
    // A reference file of the conductor's skill is a skill file too.
    let t = tree();
    put(
        t.path(),
        "harness/claude/skills/factory/extra.md",
        "Edit reviewer.md.\n",
    );
    only(&faults(t.path(), &real_kinds()), "names-agent-file:");
}

#[test]
fn an_agents_folder_that_holds_a_fifth_file_or_lacks_one_of_the_four_fails() {
    let t = tree();
    put(t.path(), "harness/claude/agents/builder.md", "old\n");
    let found = faults(t.path(), &real_kinds());
    assert_eq!(
        found,
        vec!["agents-extra: harness/claude/agents/ holds builder.md"]
    );

    let t = tree();
    fs::remove_file(t.path().join("harness/claude/agents/judge.md")).unwrap();
    let found = faults(t.path(), &real_kinds());
    assert_eq!(
        found,
        vec!["agents-missing: harness/claude/agents/ lacks judge.md"]
    );

    let t = tree();
    fs::create_dir(t.path().join("harness/claude/agents/old")).unwrap();
    only(&faults(t.path(), &real_kinds()), "agents-extra:");
}

#[test]
fn a_rule_line_of_the_shared_skill_that_stands_word_for_word_in_another_file_fails() {
    let rules = rule_lines(&repo());
    assert!(
        rules.len() >= 15,
        "the shared skill holds {} rule lines",
        rules.len()
    );
    // One from each of its two sections.
    let from_method = rules
        .iter()
        .find(|r| r.contains("one literal command per call"))
        .unwrap();
    let from_result = rules
        .iter()
        .find(|r| r.contains("A refusal prints on stderr"))
        .unwrap();
    for rule in [from_method, from_result] {
        let t = tree();
        edit(t.path(), "harness/claude/skills/factory/roles.md", |s| {
            format!("{s}\n{rule}\n")
        });
        let found = faults(t.path(), &real_kinds());
        only(&found, "repeated-rule:");
        assert!(found[0].contains("skills/factory/roles.md"), "{found:?}");
    }
    // A rule line repeated in an agent file counts as well, and in a command file.
    let t = tree();
    edit(t.path(), "harness/claude/agents/reviewer.md", |s| {
        format!("{s}\n  {from_method}\n")
    });
    only(&faults(t.path(), &real_kinds()), "repeated-rule:");
    let t = tree();
    put(
        t.path(),
        "harness/claude/commands/x.md",
        &format!("{from_method}\n"),
    );
    only(&faults(t.path(), &real_kinds()), "repeated-rule:");
}

#[test]
fn a_rule_in_other_words_or_a_short_list_item_is_not_a_repeat() {
    let t = tree();
    edit(t.path(), "harness/claude/skills/factory/roles.md", |s| {
        format!("{s}\n- Send one command per call.\n- A short item.\n")
    });
    assert!(shared_rule_faults(t.path()).is_empty());
    // The shared skill's own short list items are not rule lines.
    assert!(rule_lines(&repo()).iter().all(|r| r.len() >= RULE_MIN));
}

#[test]
fn a_script_that_no_test_of_skill_scripts_names_fails() {
    let t = tree();
    put(
        t.path(),
        "harness/claude/skills/build-unit/scripts/extra.py",
        "print(1)\n",
    );
    let found = faults(t.path(), &real_kinds());
    assert_eq!(
        found,
        vec!["unnamed-script: build-unit/scripts/extra.py is named by no test of skill_scripts.rs"]
    );
    // The test file is the one file read: the name in another test file does not count.
    let t = tree();
    put(
        t.path(),
        "harness/claude/skills/build-unit/scripts/extra.py",
        "print(1)\n",
    );
    put(
        t.path(),
        "crates/bf/tests/other.rs",
        "// build-unit/scripts/extra.py\n",
    );
    only(&faults(t.path(), &real_kinds()), "unnamed-script:");
    // Named only in a comment of skill_scripts.rs, line or block, it does not count.
    for comment in [
        "// build-unit/scripts/extra.py\n",
        "/// build-unit/scripts/extra.py\n",
        "/* build-unit/scripts/extra.py */\n",
    ] {
        let t2 = tree();
        put(
            t2.path(),
            "harness/claude/skills/build-unit/scripts/extra.py",
            "print(1)\n",
        );
        edit(t2.path(), "crates/bf/tests/skill_scripts.rs", |s| {
            format!("{s}\n{comment}")
        });
        only(&faults(t2.path(), &real_kinds()), "unnamed-script:");
    }
    // Named in the code of a test of skill_scripts.rs, it passes.
    edit(t.path(), "crates/bf/tests/skill_scripts.rs", |s| {
        format!(
            "{s}\n#[test]\nfn names_the_extra_script() {{\n    let _ = \"build-unit/scripts/extra.py\";\n}}\n"
        )
    });
    assert!(faults(t.path(), &real_kinds()).is_empty());
    // A script of the real tree is named too.
    assert!(script_faults(&repo()).is_empty());
}

#[test]
fn a_guard_matcher_other_than_the_star_fails() {
    for bad in ["Bash", "Write|Edit|Bash", "", "Bash|.*"] {
        let t = tree();
        edit(t.path(), "harness/claude/settings.fragment.json", |s| {
            let mut v: Value = serde_json::from_str(&s).unwrap();
            v["hooks"]["PreToolUse"][0]["matcher"] = Value::String(bad.to_string());
            v.to_string()
        });
        let found = faults(t.path(), &real_kinds());
        only(&found, "matcher:");
    }
    // No matcher at all is not the star either.
    let t = tree();
    edit(t.path(), "harness/claude/settings.fragment.json", |s| {
        let mut v: Value = serde_json::from_str(&s).unwrap();
        v["hooks"]["PreToolUse"][0]
            .as_object_mut()
            .unwrap()
            .remove("matcher");
        v.to_string()
    });
    only(&faults(t.path(), &real_kinds()), "matcher:");
    // No entry that runs the guard.
    let t = tree();
    edit(t.path(), "harness/claude/settings.fragment.json", |s| {
        let mut v: Value = serde_json::from_str(&s).unwrap();
        v["hooks"]["PreToolUse"] = Value::Array(vec![]);
        v.to_string()
    });
    only(&faults(t.path(), &real_kinds()), "matcher:");
}
