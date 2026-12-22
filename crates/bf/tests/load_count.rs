//! U-161 (C-45, R-107, TH-32): the load count's table and script. `tools/load-count/kinds.toml` names, for each of
//! the 17 kinds of work, the command that writes its brief and the fixed piece of the tiny test project, or why
//! the tiny project cannot reach the kind; `tools/load-count/count.py` counts the lines of each kind's agent file,
//! of the skills its brief lists and of its brief.
//!
//! Every run here is made with the engine cargo built for this test, never the `bf` on the path. The tests assert
//! the form of the script's answer (a row for each kind of the table, a positive count of each part, the commit
//! line) and never the numbers of `tools/load-count/before.toml`, which the installed base engine gives and the
//! built one does not. Each run makes a project of its own in a temporary folder and removes it.
//!
//! U-189 extends it to the after side: the count at the after commit runs the claim of each kind that has a
//! brief, so the head the claim writes (C-30) is in the brief that is counted, and `after.toml` lies beside
//! `before.toml` in the same form. The base side runs on a stand-in of the base's harness (its agent files and
//! the conductor's skill), since the repository's harness folder holds the new one.

mod common;
use bf::roles::kinds;
use common::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tool(name: &str) -> PathBuf {
    repo().join("tools/load-count").join(name)
}

fn table() -> toml::Table {
    toml::from_str(&fs::read_to_string(tool("kinds.toml")).unwrap()).unwrap()
}

fn kind_rows(t: &toml::Table) -> Vec<&toml::Table> {
    t["kind"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_table().unwrap())
        .collect()
}

/// `count.py` on the engine of this test, with the given extra arguments, in a clean environment.
fn count(harness: &Path, kinds_toml: &Path, extra: &[&str]) -> (i32, String, String) {
    count_in(None, harness, kinds_toml, extra)
}

/// The same, with the temporary folder of the script's project named, so that a test sees what it leaves.
fn count_in(tmp: Option<&Path>, harness: &Path, kinds_toml: &Path, extra: &[&str]) -> (i32, String, String) {
    // The engine's own test seam for the session lookup, passed on through the script's environment.
    let mut c = hermetic(Command::new("python3"));
    if let Some(d) = tmp {
        c.env("TMPDIR", d);
    }
    let o = c
        .arg(tool("count.py"))
        .arg(bin())
        .arg(harness)
        .arg(kinds_toml)
        .args(extra)
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn must_count(harness: &Path, kinds_toml: &Path, extra: &[&str]) -> toml::Table {
    let (code, out, err) = count(harness, kinds_toml, extra);
    assert_eq!(code, 0, "count.py failed:\n{out}\n{err}");
    toml::from_str(&out).unwrap_or_else(|e| panic!("count.py printed no TOML ({e}):\n{out}"))
}

fn n(row: &toml::Value, key: &str) -> i64 {
    row[key].as_integer().unwrap_or_else(|| panic!("{key} of {row}"))
}

/// A stand-in of the base's harness: the agent file each kind of the table names for the base, and the
/// conductor's skill. No agent file names a skill, and none of them is `implementer.md`, so the project the
/// count makes is one of the old harness.
fn old_harness(dir: &Path) {
    let t = table();
    let body = "one\ntwo\nthree\n";
    let mut files: BTreeSet<String> = BTreeSet::new();
    for k in kind_rows(&t) {
        files.insert(k["agent_before"].as_str().unwrap().to_string());
    }
    for f in files {
        let p = dir.join("claude/agents").join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    let f = dir.join("claude/skills/factory/SKILL.md");
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, body).unwrap();
}

#[test]
fn the_table_names_each_kind_of_the_engines_table_with_its_command_or_its_reason() {
    let t = table();
    let rows = kind_rows(&t);
    let names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    let engine: Vec<&str> = kinds::KINDS.iter().map(|k| k.name).collect();
    assert_eq!(names.len(), 17, "{names:?}");
    let (a, b): (BTreeSet<_>, BTreeSet<_>) = (names.iter().collect(), engine.iter().collect());
    assert_eq!(a, b, "the table and the engine's kind table differ");
    for r in &rows {
        let name = r["name"].as_str().unwrap();
        assert_eq!(r["role"].as_str(), Some(kinds::get(name).unwrap().role), "{name}");
        for key in ["agent_before", "agent_after", "piece"] {
            assert!(!r[key].as_str().unwrap_or("").is_empty(), "{name}: {key}");
        }
        let brief = r.get("brief").and_then(|v| v.as_array());
        let subject = r.get("subject").and_then(|v| v.as_array());
        match r.get("reason").and_then(|v| v.as_str()) {
            // A kind the tiny project cannot reach names its reason and the command it would be read with.
            Some(why) => {
                assert!(!why.is_empty(), "{name}");
                assert!(brief.is_none() && subject.is_none(), "{name}");
                assert!(!r["command"].as_str().unwrap_or("").is_empty(), "{name}");
            }
            None => assert!(brief.is_some() != subject.is_some(), "{name}: one command"),
        }
    }
    // The three judges get no brief file: each names the command its subject is read with.
    for j in ["repair-judge", "findings-judge", "release-judge"] {
        let r = rows.iter().find(|r| r["name"].as_str() == Some(j)).unwrap();
        assert!(r.get("brief").is_none(), "{j}");
        assert!(r["command"].as_str().unwrap().starts_with("bf "), "{j}");
    }
}

#[test]
fn the_tables_records_are_the_tiny_projects_records() {
    let t = table();
    let fx = Fx::tiny_project();
    let records = t["record"].as_array().unwrap();
    assert!(records.len() >= 10);
    for r in records {
        let r = r.as_table().unwrap();
        let want: serde_json::Value =
            serde_json::to_value(toml::from_str::<toml::Table>(r["text"].as_str().unwrap()).unwrap()).unwrap();
        let id = want["id"].as_str().unwrap();
        let got = fx.must(&["record", "get", id, "--json"]).json();
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(&got[k], v, "{id}.{k} differs from the tiny project's record");
        }
    }
}

#[test]
fn the_script_counts_a_row_for_each_kind_on_the_base_harness_and_names_the_commit() {
    let t = table();
    let dir = tempfile::tempdir().unwrap();
    old_harness(dir.path());
    let harness = dir.path().to_path_buf();
    let sha = "0123456789abcdef0123456789abcdef01234567";
    let got = must_count(&harness, &tool("kinds.toml"), &["--commit", sha]);
    assert_eq!(got["commit"].as_str(), Some(sha));
    assert_eq!(got["at"].as_str(), Some("before"));
    let rows = got["kind"].as_table().unwrap();
    assert_eq!(rows.len(), 17);
    for k in kind_rows(&t) {
        let name = k["name"].as_str().unwrap();
        let row = &rows[name];
        // The agent file is counted; at the base no agent file names a skill.
        assert!(n(row, "agent_lines") > 0, "{name}: {row}");
        assert_eq!(n(row, "skills_lines"), 0, "{name}: {row}");
        assert_eq!(row["skills"].as_array().unwrap().len(), 0, "{name}");
        if k.contains_key("reason") {
            assert_eq!(row["reached"].as_bool(), Some(false), "{name}");
            assert_eq!(n(row, "brief_lines"), 0, "{name}");
            assert_eq!(row["reason"].as_str(), k["reason"].as_str(), "{name}");
        } else {
            assert_eq!(row["reached"].as_bool(), Some(true), "{name}");
            assert!(n(row, "brief_lines") > 0, "{name}: {row}");
        }
        assert_eq!(
            n(row, "total"),
            n(row, "agent_lines") + n(row, "skills_lines") + n(row, "brief_lines"),
            "{name}"
        );
    }
    // The conductor's skill has a row of its own.
    let c = &got["conductor"];
    assert!(n(c, "files") > 0 && n(c, "skills_lines") > 0, "{c}");
}

#[test]
fn the_after_count_runs_the_claim_and_counts_the_skills_its_head_lists_and_the_default_commit_is_the_repositorys() {
    let t = table();
    // The repository's own harness is the new one: the claim compares its agent files with the engine's copy.
    let harness = repo().join("harness");
    let got = must_count(&harness, &tool("kinds.toml"), &["--at", "after"]);
    assert_eq!(got["at"].as_str(), Some("after"));
    // With no `--commit`, the line is the head of the repository the harness lies in.
    let c = got["commit"].as_str().unwrap();
    assert!(c.len() == 40 && c.chars().all(|ch| ch.is_ascii_hexdigit()), "{c}");
    let rows = got["kind"].as_table().unwrap();
    assert_eq!(rows.len(), 17);
    for k in kind_rows(&t) {
        let name = k["name"].as_str().unwrap();
        let row = &rows[name];
        assert!(n(row, "agent_lines") > 0, "{name}: {row}");
        assert_eq!(row["agent"].as_str(), k["agent_after"].as_str(), "{name}");
        // The skills are the shared one first and then some of the kind's batch: the head of a stage designer
        // lists the skills of the stage the brief is for, so not all of the batch.
        let want: Vec<&str> = kinds::get(name).unwrap().batch.iter().map(|s| s.name).collect();
        let have: Vec<&str> = row["skills"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(have.first(), Some(&"bf-commands"), "{name}");
        assert!(have.iter().all(|h| want.contains(h)), "{name}: {have:?} not in {want:?}");
        assert!(n(row, "skills_lines") > 0, "{name}: {row}");
        assert_eq!(
            n(row, "total"),
            n(row, "agent_lines") + n(row, "skills_lines") + n(row, "brief_lines"),
            "{name}"
        );
        if k.contains_key("reason") {
            assert_eq!(n(row, "brief_lines"), 0, "{name}");
            assert!(row.get("claim").is_none(), "{name}");
        } else {
            assert!(n(row, "brief_lines") > 0, "{name}: {row}");
            // A kind with a brief names the claim the count was taken after.
            let claim: Vec<&str> =
                k["claim_after"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(row["claim"].as_str(), Some(format!("bf roles claim {}", claim.join(" ")).as_str()), "{name}");
        }
    }
}

#[test]
fn a_brief_counted_after_the_claim_holds_the_head_and_the_base_brief_does_not() {
    // The same piece of work counted on both sides: the base brief has no head, and the after brief, taken
    // after the claim, holds the head that names the kind's skills, so it is longer.
    let t = table();
    let dir = tempfile::tempdir().unwrap();
    old_harness(dir.path());
    let before = must_count(dir.path(), &tool("kinds.toml"), &["--commit", "abc"]);
    let after = must_count(&repo().join("harness"), &tool("kinds.toml"), &["--at", "after", "--commit", "abc"]);
    for k in kind_rows(&t) {
        let name = k["name"].as_str().unwrap();
        if k.contains_key("reason") {
            continue;
        }
        assert!(n(&after["kind"][name], "brief_lines") > n(&before["kind"][name], "brief_lines"), "{name}");
    }
    let c = &after["conductor"];
    assert!(n(c, "files") > 0 && n(c, "skills_lines") > 0, "{c}");
}

#[test]
fn the_table_names_the_after_command_and_claim_of_each_kind_with_a_brief() {
    let t = table();
    for r in kind_rows(&t) {
        let name = r["name"].as_str().unwrap();
        if r.contains_key("reason") {
            assert!(!r.contains_key("claim_after") && !r.contains_key("brief_after"), "{name}");
            continue;
        }
        if r.contains_key("subject") {
            continue;
        }
        // The brief is written by the same command on both sides, and the claim names the kind.
        assert_eq!(r["brief_after"], r["brief"], "{name}");
        let claim: Vec<&str> = r["claim_after"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let at = claim.iter().position(|w| *w == "--kind").unwrap_or_else(|| panic!("{name}: {claim:?}"));
        assert_eq!(claim[at + 1], name, "{name}");
    }
}

#[test]
fn after_toml_lies_beside_before_toml_in_the_same_form() {
    let t = table();
    let read = |f: &str| -> toml::Table { toml::from_str(&fs::read_to_string(tool(f)).unwrap()).unwrap() };
    let (before, after) = (read("before.toml"), read("after.toml"));
    for (t, at) in [(&before, "before"), (&after, "after")] {
        assert_eq!(t["at"].as_str(), Some(at));
        let c = t["commit"].as_str().unwrap();
        assert!(c.len() == 40 && c.chars().all(|ch| ch.is_ascii_hexdigit()), "{at}: {c}");
        assert_eq!(t["kind"].as_table().unwrap().len(), 17, "{at}");
        assert!(n(&t["conductor"], "skills_lines") > 0, "{at}");
    }
    assert_ne!(before["commit"], after["commit"]);
    for k in kind_rows(&t) {
        let name = k["name"].as_str().unwrap();
        let (b, a) = (&before["kind"][name], &after["kind"][name]);
        for key in ["role", "piece", "reached", "agent_lines", "skills", "skills_lines", "brief_lines", "total"] {
            assert!(b.get(key).is_some() && a.get(key).is_some(), "{name}.{key}");
        }
        // The same piece of work is counted on both sides; at the base no agent file names a skill.
        assert_eq!(b["piece"], a["piece"], "{name}");
        assert_eq!(b["reached"], a["reached"], "{name}");
        assert_eq!(n(b, "skills_lines"), 0, "{name}");
        assert!(n(a, "skills_lines") > 0, "{name}");
        assert_eq!(a["agent"].as_str(), k["agent_after"].as_str(), "{name}");
        assert_eq!(b["agent"].as_str(), k["agent_before"].as_str(), "{name}");
    }
}

#[test]
fn a_kind_with_a_subject_command_is_counted_on_the_lines_that_command_prints() {
    let mut t = table();
    let kind: toml::Table = toml::from_str(
        "name = \"findings-judge\"\nrole = \"judge\"\nagent_before = \"repair-judge.md\"\nagent_after = \"judge.md\"\npiece = \"the records\"\nsubject = [\"record\", \"list\"]\n",
    )
    .unwrap();
    t.insert("kind".into(), toml::Value::Array(vec![toml::Value::Table(kind)]));
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("one.toml");
    fs::write(&f, toml::to_string(&t).unwrap()).unwrap();
    let old = tempfile::tempdir().unwrap();
    old_harness(old.path());
    let got = must_count(old.path(), &f, &["--commit", "abc"]);
    let row = &got["kind"]["findings-judge"];
    assert_eq!(row["reached"].as_bool(), Some(true));
    assert_eq!(row["command"].as_str(), Some("bf record list"));
    assert!(n(row, "brief_lines") > 0, "{row}");
}

#[test]
fn a_count_works_on_a_project_of_its_own_outside_the_workspace_and_removes_it() {
    let repo = fs::canonicalize(repo()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let tmp_path = fs::canonicalize(tmp.path()).unwrap();
    // A table of one small kind keeps this run short.
    let mut t = table();
    let kind: toml::Table = toml::from_str(
        "name = \"builder\"\nrole = \"implementer\"\nagent_before = \"builder.md\"\nagent_after = \"implementer.md\"\npiece = \"unit U-1\"\nbrief = [\"brief\", \"U-1\", \"--role\", \"builder\"]\n",
    )
    .unwrap();
    t.insert("kind".into(), toml::Value::Array(vec![toml::Value::Table(kind)]));
    let f = tmp_path.join("one.toml");
    fs::write(&f, toml::to_string(&t).unwrap()).unwrap();
    let work = tmp_path.join("work");
    fs::create_dir(&work).unwrap();
    let old = tempfile::tempdir().unwrap();
    old_harness(old.path());
    let harness = fs::canonicalize(old.path()).unwrap();
    let (code, _out, err) = count_in(Some(&work), &harness, &f, &["--commit", "abc", "--keep"]);
    assert_eq!(code, 0, "{err}");
    let line = err.lines().find(|l| l.contains("kept the project at")).expect("no kept line");
    let kept = PathBuf::from(line.rsplit("at ").next().unwrap().trim());
    // The project lies in the temporary folder, under no folder of the workspace, and has its own `bf init`.
    assert!(kept.starts_with(&work) && !kept.starts_with(&repo), "{}", kept.display());
    assert!(kept.join("proj/factory/config.toml").is_file());
    assert!(kept.join("state").is_dir());
    assert!(kept.join("home").is_dir());
    // Without `--keep` nothing stays.
    fs::remove_dir_all(&kept).unwrap();
    let (code, _out, err) = count_in(Some(&work), &harness, &f, &["--commit", "abc"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read_dir(&work).unwrap().count(), 0, "a project folder was left");
}
