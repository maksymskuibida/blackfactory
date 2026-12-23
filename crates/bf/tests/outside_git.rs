//! What the human approved in an old run and git does not keep: the facts, the check and the cleanup list name it, so
//! that nobody takes the only copy away with a worktree.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const RUN: &str = "default/first";

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// A run of the old flow that approved these records, with these lines after them.
fn run_with(records: &[Value], more: &[Value]) -> Fx {
    let fx = Fx::new().old_run();
    let project = fx.project();
    let snapshot: serde_json::Map<String, Value> = records
        .iter()
        .map(|r| (r["id"].as_str().unwrap().to_string(), json!({"h": "h", "rec": r})))
        .collect();
    let mut lines = vec![
        json!({"kind": "project.init", "seq": 1}),
        json!({"kind": "gate.open", "seq": 2, "gate": "ui-r1", "gate_kind": "ui", "round": 1, "snapshot": snapshot}),
        json!({"kind": "gate.approve", "seq": 3, "gate": "ui-r1", "quote": "approve", "turn": 1}),
    ];
    lines.extend(more.iter().cloned());
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(project.log_path(), text).unwrap();
    fx
}

fn screen(id: &str, text: &str) -> Value {
    json!({"id": id, "kind": "screen", "title": "A screen", "text": text})
}

fn worktree(fx: &Fx, name: &str) -> PathBuf {
    let dir = fx.root.join(".claude/worktrees").join(name);
    git(&fx.root, &["worktree", "add", "-q", "--detach", dir.to_str().unwrap()]);
    dir.canonicalize().unwrap()
}

/// A command in a new intent, which is where the clean-up of an old run is done.
fn in_next(fx: &Fx, args: &[&str]) -> Out {
    fs::create_dir_all(fx.root.join("factory/spaces/default/intents/next")).unwrap();
    fx.must(&[args, &["--intent", "next"]].concat())
}

fn outside(fx: &Fx) -> Value {
    let v = fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    v["outside_git"].clone()
}

/// The named paths of the one working copy that has any.
fn named(fx: &Fx) -> Vec<String> {
    let all = outside(fx);
    let copies = all["copies"].as_array().unwrap().iter();
    copies
        .flat_map(|c| c["named"].as_array().unwrap())
        .map(|x| x["path"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_facts_the_check_and_the_cleanup_list_name_an_approved_file_that_lies_untracked_in_a_worktree() {
    let fx = run_with(&[screen("S-1", "Looks like `design/mockups/home.html`.")], &[]);
    let dir = worktree(&fx, "look");
    put(&dir.join("design/mockups/home.html"), "<p>home</p>");
    put(&dir.join("notes.txt"), "a");
    put(&dir.join("more/b.txt"), "b");
    let new = fx.root.join("new-records");
    put(&new.join("design.md"), "# Design\n\n## Promises\n\n- A-1 | promise | One.\n  from: S-1\n");
    let new = new.to_string_lossy().to_string();
    let facts = fx.must(&["oldrun", "facts", RUN]).stdout;
    // The files are whole, and the check stops at the reading that nobody has done yet.
    let check = fx.bf(&["oldrun", "check", RUN, "--records", &new]);
    assert!(check.code == 2 && !check.stderr.contains("gaps"), "{}", check.all());
    let check = check.stdout;
    let list = in_next(&fx, &["cleanup", "list", "--no-size"]).stdout;
    let at = dir.to_string_lossy();
    for said in [&facts, &check, &list] {
        let file = format!("design/mockups/home.html in {at}, named by default/first S-1");
        assert!(said.contains(&file), "{said}");
        assert!(said.contains(&format!("uncommitted files in {at}: 2")), "{said}");
        assert!(said.contains("loses these files"), "{said}");
    }
    let (warned, entries) = (list.find("Approved"), list.find("The cleanup list is empty"));
    assert!(warned.is_some() && warned < entries, "the warning stands first: {list}");
    let v = in_next(&fx, &["cleanup", "list", "--no-size", "--json"]).json();
    assert_eq!(v["outside_git"]["copies"][0]["named"][0]["git"], "untracked", "{v}");
    // The report comes first, and the refusal after it.
    let said = fx.bf(&["oldrun", "check", RUN, "--records", &new, "--json"]).stdout;
    let mut said = serde_json::Deserializer::from_str(&said).into_iter::<Value>();
    let v = said.next().unwrap().unwrap();
    assert_eq!(v["outside_git"]["copies"][0]["others"], 2, "{v}");
}

#[test]
fn an_attached_mockup_is_found_by_its_content_whatever_its_name() {
    let text = r#"{"boards":{"a":{}}}"#;
    let hash = bf::util::sha256_hex(text.as_bytes());
    let attached = json!({"kind": "mockup.attached", "seq": 4, "hash": hash, "canvas": "x"});
    let fx = run_with(&[screen("S-1", "Nothing is named here.")], &[attached]);
    let dir = worktree(&fx, "look");
    put(&dir.join("out/canvas of today.json"), text);
    put(&dir.join("other.json"), "{}");
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["path"], "out/canvas of today.json", "{v}");
    assert_eq!(v["copies"][0]["named"][0]["mockup"], true, "{v}");
    assert_eq!(v["copies"][0]["others"], 1, "{v}");
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    assert!(said.contains("the mockup out/canvas of today.json"), "{said}");
}

#[test]
fn a_file_that_git_passes_over_or_that_was_only_added_is_named_too() {
    let fx = run_with(
        &[screen("S-1", "See drafts/a.html, drafts/b.html and `the look.html`.")],
        &[],
    );
    put(&fx.root.join(".gitignore"), ".bf/\n.claude/\ndrafts/a.html\n");
    fx.commit_all("ignore");
    let dir = worktree(&fx, "look");
    put(&dir.join("drafts/a.html"), "a");
    put(&dir.join("drafts/b.html"), "b");
    put(&dir.join("the look.html"), "c");
    git(&dir, &["add", "drafts/b.html"]);
    let v = outside(&fx);
    let found: Vec<(&str, &str)> = v["copies"][0]["named"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["path"].as_str().unwrap(), x["git"].as_str().unwrap()))
        .collect();
    assert_eq!(
        found,
        [("drafts/a.html", "ignored"), ("drafts/b.html", "added"), ("the look.html", "untracked")]
    );
}

#[test]
fn a_named_folder_is_one_line_with_its_count_and_a_folder_of_the_plan_is_none() {
    let unit = json!({"id": "U-1", "kind": "unit", "title": "Build", "files": ["build/"]});
    let fx = run_with(&[screen("S-1", "All of design/looks/ is approved."), unit], &[]);
    let dir = worktree(&fx, "look");
    put(&dir.join("design/looks/a.html"), "a");
    put(&dir.join("design/looks/deep/b.html"), "b");
    put(&dir.join("build/c.txt"), "c");
    let v = outside(&fx);
    let copy = &v["copies"][0];
    assert_eq!(copy["named"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(copy["named"][0]["path"], "design/looks/", "{v}");
    assert_eq!(copy["named"][0]["files"], 2, "{v}");
    assert_eq!(copy["others"], 1, "{v}");
}

#[test]
fn a_file_whose_content_the_main_branch_holds_is_not_named_and_one_that_differs_is() {
    let fx = run_with(&[screen("S-1", "See looks/a.html and looks/b.html.")], &[]);
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "same");
    put(&dir.join("looks/b.html"), "new");
    put(&fx.root.join("kept/a.html"), "same");
    put(&fx.root.join("looks/b.html"), "old");
    fx.commit_all("keep");
    assert_eq!(named(&fx), ["looks/b.html"]);
    // A branch that goes with the clean-up is no safe place.
    git(&dir, &["checkout", "-q", "-b", "left-over"]);
    git(&dir, &["add", "looks/b.html"]);
    git(&dir, &["commit", "-q", "-m", "b"]);
    git(&dir, &["checkout", "-q", "--detach", "HEAD~1"]);
    put(&dir.join("looks/b.html"), "new");
    assert_eq!(named(&fx), ["looks/b.html"]);
}

#[test]
fn a_clone_on_the_cleanup_list_and_a_repository_inside_a_worktree_are_looked_into() {
    let fx = run_with(&[screen("S-1", "See looks/a.html and looks/b.html.")], &[]);
    let dir = worktree(&fx, "look");
    let inner = dir.join("inner");
    let base = fx.root.parent().unwrap().join("a-clone");
    for (copy, file) in [(&inner, "looks/a.html"), (&base, "looks/b.html")] {
        fs::create_dir_all(copy).unwrap();
        git(copy, &["init", "-q"]);
        put(&copy.join(file), "x");
    }
    assert_eq!(named(&fx), ["looks/a.html"]);
    let clone = base.to_str().unwrap();
    in_next(&fx, &["cleanup", "add", "clone", clone, "--why", "tried"]);
    let said = in_next(&fx, &["cleanup", "list", "--no-size"]).stdout;
    assert!(said.contains("looks/a.html in") && said.contains("looks/b.html in"), "{said}");
}

#[test]
fn a_worktree_that_git_cannot_read_is_said_and_never_passed_over() {
    let fx = run_with(&[screen("S-1", "See looks/a.html.")], &[]);
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    fs::write(dir.join(".git"), "gitdir: /nowhere\n").unwrap();
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    let line = format!("Not all of {} could be read", dir.display());
    assert!(said.contains(&line), "{said}");
}

#[test]
fn the_folder_of_a_unit_that_lost_its_repository_is_looked_into() {
    let fx = run_with(&[screen("S-1", "See looks/a.html.")], &[]);
    let lost = fx.root.parent().unwrap().join("U-1");
    put(&lost.join("looks/a.html"), "a");
    let log = fx.project().log_path();
    let start = json!({"kind": "unit.start", "seq": 4, "unit": "U-1", "path": lost});
    let text = fs::read_to_string(&log).unwrap() + &format!("{start}\n");
    fs::write(&log, text).unwrap();
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["path"], "looks/a.html", "{v}");
    assert_eq!(v["copies"][0]["named"][0]["git"], "no_repository", "{v}");
}

#[test]
fn an_answer_names_a_file_as_a_record_does() {
    let answered = json!({"kind": "question.answered", "seq": 5, "question": "Q-1", "turn": 4});
    let turn = json!({"kind": "human.turn", "seq": 4, "text": "take looks/c.html"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[turn, answered]);
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/c.html"), "c");
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["by"], json!(["default/first Q-1"]), "{v}");
}

#[test]
fn a_unit_whose_folder_is_gone_is_marked_and_one_that_is_there_is_not() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    let there = worktree(&fx, "look");
    let start = |unit: &str, path: &str| json!({"kind": "unit.start", "seq": 4, "unit": unit, "path": path});
    let log = fx.project().log_path();
    let mut text = fs::read_to_string(&log).unwrap();
    for l in [start("U-1", "/nowhere/U-1"), start("U-2", there.to_str().unwrap())] {
        text.push_str(&format!("{l}\n"));
    }
    fs::write(&log, text).unwrap();
    let v = fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    let units = &v["units"]["started_not_landed"];
    assert_eq!(units[0]["path_gone"], true, "{units}");
    assert_eq!(units[1]["path_gone"], Value::Null, "{units}");
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    assert!(said.contains("not on this machine any more: 1"), "{said}");
}

/// Put a second old run beside the first, as the old engine laid a later one out.
fn second_run(fx: &Fx, lines: &[Value]) {
    let log = fx.root.join("factory/spaces/default/intents/other/log/events.jsonl");
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    put(&log, &text);
}

#[test]
fn a_worktree_of_an_old_run_is_listed_with_the_run_it_belongs_to() {
    let start = json!({"kind": "unit.start", "seq": 4, "unit": "U-1", "branch": "bf/U-1", "base": "bf/K-1"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[start]);
    second_run(&fx, &[json!({"kind": "project.init", "seq": 1})]);
    let add = |path: &str, branch: &str| {
        let dir = fx.root.join(path);
        git(&fx.root, &["worktree", "add", "-q", "-b", branch, dir.to_str().unwrap()]);
        dir.canonicalize().unwrap().to_string_lossy().into_owned()
    };
    let by_branch = add("wt/k", "bf/K-1");
    let by_folder = add(".bf/work/default/other/U-1", "bf/default/other/U-1");
    let of_none = add("wt/mine", "mine");
    let v = in_next(&fx, &["cleanup", "list", "--no-size", "--json"]).json();
    assert_eq!(v["nobodys"].as_array().unwrap().len(), 3, "{v}");
    let of: Vec<(&str, &str)> = v["of_old_runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["path"].as_str().unwrap(), x["runs"][0].as_str().unwrap()))
        .collect();
    assert_eq!(of.len(), 2, "{v}");
    assert!(of.contains(&(&*by_branch, RUN)), "{v}");
    assert!(of.contains(&(&*by_folder, "default/other")), "{v}");
    let list = in_next(&fx, &["cleanup", "list", "--no-size"]).stdout;
    assert!(list.contains(&format!("{by_folder} is a worktree of the old run default/other")), "{list}");
    assert!(list.contains(&format!("{of_none} is a worktree that no entry names")), "{list}");
    let next = in_next(&fx, &["next"]).stdout;
    assert!(next.contains(&format!("{by_branch} (of the old run {RUN})")), "{next}");
    assert!(next.contains(&of_none), "{next}");
}

#[test]
fn a_committed_file_that_was_changed_and_not_committed_again_is_named_and_counted() {
    let text = "See looks/a.html and looks/b.html, not looks/gone.html.";
    let fx = run_with(&[screen("S-1", text)], &[]);
    for name in ["looks/a.html", "looks/b.html", "looks/gone.html", "src/x.rs"] {
        put(&fx.root.join(name), "first");
    }
    fx.commit_all("looks");
    let dir = worktree(&fx, "look");
    for name in ["looks/a.html", "looks/b.html", "src/x.rs"] {
        put(&dir.join(name), "second");
    }
    git(&dir, &["add", "looks/b.html"]);
    fs::remove_file(dir.join("looks/gone.html")).unwrap();
    let v = outside(&fx);
    let copy = &v["copies"][0];
    assert_eq!(copy["named"].as_array().unwrap().len(), 2, "{v}");
    for (n, path) in ["looks/a.html", "looks/b.html"].iter().enumerate() {
        assert_eq!(copy["named"][n]["path"], *path, "{v}");
        assert_eq!(copy["named"][n]["git"], "changed", "{v}");
    }
    assert_eq!(copy["others"], 1, "{v}");
}

const LOOKS: &str = "See looks/a.html, looks/b.html and looks/c.html.";

/// The text of the cleanup list, with these things on it.
fn listed(fx: &Fx, things: &[(&str, &Path)]) -> String {
    for (kind, path) in things {
        in_next(fx, &["cleanup", "add", kind, path.to_str().unwrap(), "--why", "w"]);
    }
    in_next(fx, &["cleanup", "list", "--no-size"]).stdout
}

fn commit(dir: &Path, file: &str, text: &str) {
    put(&dir.join(file), text);
    git(dir, &["add", "-f", file]);
    git(dir, &["commit", "-q", "-m", file]);
}

fn beside(fx: &Fx, name: &str) -> PathBuf {
    fx.root.parent().unwrap().canonicalize().unwrap().join(name)
}

#[test]
fn a_file_committed_only_on_no_branch_is_named_and_one_on_a_branch_stands_with_the_branch() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let dir = worktree(&fx, "look");
    commit(&dir, "looks/a.html", "a");
    let said = listed(&fx, &[]);
    let line = format!("looks/a.html, committed only in the worktree {}, which is on no branch", dir.display());
    assert!(said.contains(&line), "{said}");
    git(&dir, &["checkout", "-q", "-b", "bf/U-1"]);
    let said = listed(&fx, &[]);
    assert!(said.contains("looks/a.html, committed only on the branch bf/U-1 of"), "{said}");
    assert!(!said.contains("on no branch"), "{said}");
    // The folder of a detached worktree can be gone while git still knows its commit.
    git(&dir, &["checkout", "-q", "--detach"]);
    git(&fx.root, &["branch", "-q", "-D", "bf/U-1"]);
    fs::rename(&dir, beside(&fx, "moved")).unwrap();
    let said = listed(&fx, &[]);
    assert!(said.contains(&line), "{said}");
    assert!(said.contains("whose folder is not there"), "{said}");
}

#[test]
fn a_branch_that_is_merged_or_only_older_than_main_is_not_named() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    put(&fx.root.join("looks/a.html"), "first");
    fx.commit_all("first");
    git(&fx.root, &["branch", "-q", "old"]);
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "other.txt", "o");
    put(&fx.root.join("looks/a.html"), "second");
    fx.commit_all("second");
    let v = outside(&fx);
    assert_eq!(v["committed"], json!([]), "{v}");
}

#[test]
fn one_file_on_many_branches_is_one_line_and_the_files_of_the_plan_are_none() {
    let unit = json!({"id": "U-1", "kind": "unit", "title": "Build", "files": ["src/x.rs"]});
    let fx = run_with(&[screen("S-1", LOOKS), unit], &[]);
    let dir = worktree(&fx, "look");
    commit(&dir, "looks/a.html", "a");
    commit(&dir, "src/x.rs", "x");
    for n in 0..8 {
        git(&dir, &["branch", "-q", &format!("bf/U-{n}")]);
    }
    let v = outside(&fx);
    let all = v["committed"].as_array().unwrap();
    assert_eq!(all.len(), 1, "{v}");
    assert_eq!(all[0]["places"].as_array().unwrap().len(), 8, "{v}");
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    assert!(said.contains("and 3 more"), "{said}");
}

#[test]
fn a_mockup_is_found_by_its_content_in_a_commit() {
    let text = r#"{"boards":{"a":{}}}"#;
    let hash = bf::util::sha256_hex(text.as_bytes());
    let attached = json!({"kind": "mockup.attached", "seq": 4, "hash": hash, "canvas": "x"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[attached]);
    let dir = worktree(&fx, "look");
    commit(&dir, "one.json", "{}");
    commit(&dir, "out/canvas.json", text);
    commit(&dir, "two.json", "[]");
    let v = outside(&fx);
    assert_eq!(v["committed"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["committed"][0]["path"], "out/canvas.json", "{v}");
    assert_eq!(v["committed"][0]["mockup"], true, "{v}");
}

#[test]
fn a_clone_is_looked_into_with_its_commits_and_its_stashes() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    for (k, v) in [("user.name", "t"), ("user.email", "t@example.com")] {
        git(&clone, &["config", k, v]);
    }
    commit(&clone, "looks/a.html", "a");
    put(&clone.join("looks/a.html"), "later");
    put(&clone.join("looks/b.html"), "b");
    git(&clone, &["stash", "-q", "-u"]);
    let said = listed(&fx, &[("clone", &clone)]);
    let at = clone.display();
    assert!(said.contains(&format!("looks/a.html, committed only in the clone {at} on ")), "{said}");
    assert!(said.contains(&format!("looks/a.html, committed only in a stash of the clone {at}")), "{said}");
    assert!(said.contains(&format!("looks/b.html, committed only in a stash of the clone {at}")), "{said}");
}

#[test]
fn a_plain_folder_and_the_clone_inside_it_are_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let copy = beside(&fx, "a-copy");
    put(&copy.join("deep/looks/a.html"), "a");
    put(&copy.join("deep/rest.txt"), "r");
    let clone = copy.join("clones/one");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    put(&clone.join("looks/b.html"), "b");
    let said = listed(&fx, &[("copy", &copy)]);
    let file = |path: &str, at: &Path| format!("{path} in {}, named by", at.display());
    assert!(said.contains(&file("deep/looks/a.html", &copy)), "{said}");
    assert!(said.contains(&file("looks/b.html", &clone)), "{said}");
    assert!(said.contains(&format!("files in {}: 1", copy.display())), "{said}");
}

#[test]
fn every_state_of_an_uncommitted_file_is_named() {
    let text = r#"{"boards":{"a":{}}}"#;
    let hash = bf::util::sha256_hex(text.as_bytes());
    let attached = json!({"kind": "mockup.attached", "seq": 4, "hash": hash, "canvas": "x"});
    let fx = run_with(&[screen("S-1", LOOKS)], &[attached]);
    put(&fx.root.join("looks/a.html"), "first");
    put(&fx.root.join("canvas.json"), "{}");
    fx.commit_all("first");
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/b.html"), "b");
    git(&dir, &["add", "-N", "looks/b.html"]);
    put(&dir.join("canvas.json"), text);
    // The index holds a text that the folder does not: what lies in the folder is on the main branch.
    put(&dir.join("looks/a.html"), "staged");
    git(&dir, &["add", "looks/a.html"]);
    put(&dir.join("looks/a.html"), "first");
    assert_eq!(named(&fx), ["canvas.json", "looks/a.html", "looks/b.html"]);
}

#[test]
fn a_file_in_a_merge_that_stopped_is_named() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    put(&fx.root.join("looks/a.html"), "first");
    fx.commit_all("first");
    let dir = worktree(&fx, "look");
    commit(&dir, "looks/a.html", "theirs");
    let theirs = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["checkout", "-q", "--detach", "HEAD~1"]);
    commit(&dir, "looks/a.html", "ours");
    let merge = std::process::Command::new("git")
        .args(["-C", dir.to_str().unwrap(), "merge", "-q", theirs.trim()])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["path"], "looks/a.html", "{v}");
    assert_eq!(v["copies"][0]["named"][0]["git"], "changed", "{v}");
}

#[test]
fn a_submodule_is_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let source = beside(&fx, "source");
    fs::create_dir_all(&source).unwrap();
    git(&source, &["init", "-q"]);
    commit(&source, "looks/c.html", "kept by its remote");
    let dir = worktree(&fx, "look");
    let from = source.to_str().unwrap();
    git(&dir, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", from, "sub"]);
    git(&dir, &["commit", "-q", "-m", "sub"]);
    put(&dir.join("sub/looks/a.html"), "a");
    commit(&dir.join("sub"), "looks/b.html", "b");
    let v = outside(&fx);
    assert_eq!(named(&fx), ["looks/a.html"], "{v}");
    let all = v["committed"].as_array().unwrap();
    let paths: Vec<&str> = all.iter().map(|x| x["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["looks/b.html"], "{v}");
}

#[test]
fn an_ignored_file_that_a_record_names_without_its_folder_is_said() {
    let fx = run_with(&[screen("S-1", "Like home.html.")], &[]);
    put(&fx.root.join(".gitignore"), ".bf/\n.claude/\nout/\n");
    fx.commit_all("ignore");
    let dir = worktree(&fx, "look");
    put(&dir.join("out/deep/home.html"), "h");
    put(&dir.join("out/deep/other.html"), "o");
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["same_name"], 1, "{v}");
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    assert!(said.contains("out/deep/home.html"), "{said}");
}

#[test]
fn a_commit_that_goes_with_its_folder_is_said_also_when_no_record_names_its_files() {
    let fx = run_with(&[screen("S-1", "Nothing is named here.")], &[]);
    let dir = worktree(&fx, "look");
    commit(&dir, "drawing.svg", "d");
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&clone, &["config", "user.name", "t"]);
    git(&clone, &["config", "user.email", "t@example.com"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(!said.contains("in the clone"), "a clone with nothing of its own: {said}");
    commit(&clone, "one.txt", "1");
    commit(&clone, "two.txt", "2");
    let said = listed(&fx, &[]);
    let line = |place: String, n: usize| {
        format!("Other files committed only in the {place}, with a content that no main branch has: {n}.")
    };
    let tree = line(format!("worktree {}, which is on no branch", dir.display()), 1);
    assert!(said.contains(&tree), "{said}");
    let branch = git(&clone, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let own = line(format!("clone {} on {}", clone.display(), branch.trim()), 2);
    assert!(said.contains(&own), "{said}");
}

#[test]
fn a_single_file_on_the_list_is_named_by_its_whole_path_or_by_one_in_the_project() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let file = beside(&fx, "kept/looks/a.html");
    put(&file, "a");
    put(&file.with_file_name("rest.html"), "not on the list");
    let plain = beside(&fx, "kept/plain.txt");
    put(&plain, "no record names it");
    let said = listed(&fx, &[("other", &file), ("other", &plain)]);
    let at = file.parent().unwrap().display();
    assert!(said.contains(&format!("a.html in {at}, named by default/first S-1")), "{said}");
    assert!(!said.contains("Other uncommitted files"), "{said}");
    put(&fx.root.join(".bf/work/looks/b.html"), "b");
    let said = listed(&fx, &[("other", Path::new(".bf/work/looks/b.html"))]);
    assert!(said.contains("/.bf/work/looks, named by"), "{said}");
    // What the main branch holds is safe there too.
    commit(&fx.root, "looks/a.html", "a");
    let said = listed(&fx, &[]);
    assert!(!said.contains(&format!("a.html in {at}")), "{said}");
}

#[test]
fn a_folder_with_a_space_and_a_name_in_curly_quotes_are_found_in_a_commit_and_among_ignored_files() {
    let text = "Like Design Files/home.html, \u{201c}looks/a.html\u{201d} and all of My Looks/.";
    let fx = run_with(&[screen("S-1", text)], &[]);
    put(&fx.root.join(".gitignore"), ".bf/\n.claude/\nDesign Files/\n");
    fx.commit_all("ignore");
    let dir = worktree(&fx, "look");
    put(&dir.join("Design Files/home.html"), "h");
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["path"], "Design Files/home.html", "{v}");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    for file in ["Design Files/home.html", "looks/a.html", "My Looks/one.html"] {
        commit(&dir, file, file);
    }
    let v = outside(&fx);
    let all = v["committed"].as_array().unwrap();
    let paths: Vec<&str> = all.iter().map(|x| x["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["Design Files/home.html", "My Looks/", "looks/a.html"], "{v}");
}

#[test]
fn a_file_that_only_a_picked_answer_names_is_found_after_the_old_records_were_removed() {
    let answered = json!({"kind": "question.answered", "seq": 4, "question": "Q-1", "turn": 1});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[answered]);
    let records = fx.project().records_dir();
    let record = "id = \"Q-1\"\ntitle = \"Which?\"\n[[options]]\nkey = \"a\"\ntext = \"looks/a.html\"\n[answer]\nchoice = \"a\"\n";
    put(&records.join("Q-1.toml"), record);
    fx.commit_all("records");
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    let warned = |fx: &Fx| in_next(fx, &["cleanup", "list", "--no-size"]).stdout;
    assert!(warned(&fx).contains("named by default/first Q-1"), "{}", warned(&fx));
    fs::remove_file(records.join("Q-1.toml")).unwrap();
    assert!(warned(&fx).contains("named by default/first Q-1"), "{}", warned(&fx));
    fx.commit_all("remove");
    assert!(warned(&fx).contains("named by default/first Q-1"), "{}", warned(&fx));
}

#[test]
fn a_record_that_is_nowhere_is_said() {
    let answered = json!({"kind": "question.answered", "seq": 4, "question": "Q-7", "turn": 1});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[answered]);
    let said = listed(&fx, &[]);
    assert!(said.contains("gone here and in git: default/first Q-7."), "{said}");
}

#[test]
fn what_no_record_names_is_counted_on_branches_and_among_ignored_files() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    put(&fx.root.join(".gitignore"), ".bf/\n.claude/\nout/\n");
    fx.commit_all("ignore");
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "one.txt", "1");
    commit(&dir, "two.txt", "2");
    for n in 0..3 {
        put(&dir.join(format!("out/{n}.txt")), "x");
    }
    let said = listed(&fx, &[]);
    assert!(said.contains("no main branch has: side (2)."), "{said}");
    assert!(said.contains(&format!("by path: {} (3).", dir.display())), "{said}");
}

#[test]
fn a_relative_folder_and_an_entry_that_is_the_file_are_looked_at() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    put(&fx.root.join(".bf/work/kept/looks/a.html"), "a");
    let file = beside(&fx, "looks/b.html");
    put(&file, "b");
    let said = listed(&fx, &[("other", Path::new(".bf/work/kept")), ("copy", &file)]);
    assert!(said.contains("/.bf/work/kept, named by"), "{said}");
    assert!(said.contains("b.html in "), "{said}");
}

#[test]
fn a_repository_that_was_added_without_a_line_in_gitmodules_is_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let dir = worktree(&fx, "look");
    let inner = dir.join("inner");
    fs::create_dir_all(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    commit(&inner, "looks/b.html", "b");
    git(&dir, &["add", "inner"]);
    git(&dir, &["commit", "-q", "-m", "inner"]);
    put(&inner.join("looks/a.html"), "a");
    let v = outside(&fx);
    assert_eq!(named(&fx), ["looks/a.html"], "{v}");
    assert_eq!(v["committed"][0]["path"], "looks/b.html", "{v}");
}

#[test]
fn the_tags_and_the_worktrees_of_a_clone_are_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&clone, &["config", "user.name", "t"]);
    git(&clone, &["config", "user.email", "t@example.com"]);
    for (file, tag) in [("looks/a.html", &["tag", "plain"][..]), ("looks/b.html", &["tag", "-a", "-m", "t", "noted"])] {
        commit(&clone, file, file);
        git(&clone, tag);
        git(&clone, &["reset", "-q", "--hard", "HEAD~1"]);
    }
    let tree = beside(&fx, "tried-tree");
    git(&clone, &["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
    commit(&tree, "looks/c.html", "c");
    put(&tree.join("looks/a.html"), "loose");
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(said.contains(&format!("looks/a.html, committed only in the clone {} on plain", clone.display())), "{said}");
    assert!(said.contains(&format!("looks/b.html, committed only in the clone {} on noted", clone.display())), "{said}");
    assert!(said.contains(&format!("looks/c.html, committed only in the worktree {}", tree.display())), "{said}");
    assert!(said.contains(&format!("looks/a.html in {}, named by", tree.display())), "{said}");
}

#[test]
fn a_changed_file_that_git_was_told_not_to_look_at_is_named() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    for file in ["looks/a.html", "looks/b.html", "looks/c.html"] {
        put(&fx.root.join(file), "first");
    }
    fx.commit_all("looks");
    let dir = worktree(&fx, "look");
    git(&dir, &["update-index", "--skip-worktree", "looks/a.html"]);
    git(&dir, &["update-index", "--assume-unchanged", "looks/b.html", "looks/c.html"]);
    put(&dir.join("looks/a.html"), "second");
    put(&dir.join("looks/b.html"), "second");
    assert_eq!(named(&fx), ["looks/a.html", "looks/b.html"]);
}

#[test]
fn a_clone_counts_only_the_files_that_no_branch_of_the_project_has() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "one.txt", "1");
    commit(&dir, "two.txt", "2");
    let clone = beside(&fx, "tried");
    git(&dir, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&clone, &["config", "user.name", "t"]);
    git(&clone, &["config", "user.email", "t@example.com"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(!said.contains("in the clone"), "{said}");
    commit(&clone, "three.txt", "3");
    let said = listed(&fx, &[]);
    assert!(said.contains(" on side, with a content that no main branch has: 1."), "{said}");
    git(&clone, &["push", "-q", "origin", "HEAD:refs/heads/back"]);
    let said = listed(&fx, &[]);
    assert!(!said.contains("in the clone"), "{said}");
}

#[test]
fn a_commit_whose_contents_git_cannot_give_is_said() {
    let attached = json!({"kind": "mockup.attached", "seq": 4, "hash": "00", "canvas": "x"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[attached]);
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "one.json", "{}");
    let hash = git(&dir, &["rev-parse", "HEAD:one.json"]);
    let (folder, file) = hash.trim().split_at(2);
    let common = git(&dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    fs::remove_file(Path::new(common.trim()).join("objects").join(folder).join(file)).unwrap();
    let said = fx.must(&["oldrun", "facts", RUN]).stdout;
    assert!(said.contains("could be read, so an approved file there may be missing"), "{said}");
}

fn known_to(dir: &Path) {
    git(dir, &["config", "user.name", "t"]);
    git(dir, &["config", "user.email", "t@example.com"]);
}

/// A remote of the project, which has every branch the project has now.
fn remote(fx: &Fx) -> PathBuf {
    let hub = beside(fx, "hub.git");
    git(&fx.root, &["clone", "-q", "--bare", ".", hub.to_str().unwrap()]);
    if git(&fx.root, &["remote"]).lines().any(|r| r == "origin") {
        git(&fx.root, &["remote", "remove", "origin"]);
    }
    git(&fx.root, &["remote", "add", "origin", hub.to_str().unwrap()]);
    git(&fx.root, &["fetch", "-q", "origin"]);
    hub
}

#[test]
fn a_branch_that_only_the_remote_has_is_named_and_counted() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let hub = remote(&fx);
    let other = beside(&fx, "other");
    git(&fx.root, &["clone", "-q", hub.to_str().unwrap(), other.to_str().unwrap()]);
    known_to(&other);
    git(&other, &["checkout", "-q", "-b", "bf/U-2"]);
    commit(&other, "looks/a.html", "a");
    commit(&other, "rest.txt", "r");
    git(&other, &["push", "-q", "origin", "bf/U-2"]);
    git(&fx.root, &["fetch", "-q", "origin"]);
    let said = listed(&fx, &[]);
    assert!(said.contains("looks/a.html, committed only on the branch origin/bf/U-2 of"), "{said}");
    assert!(said.contains("no main branch has: origin/bf/U-2 (1)."), "{said}");
    // The same branch here and there is said once.
    git(&fx.root, &["branch", "-q", "bf/U-2", "origin/bf/U-2"]);
    let v = outside(&fx);
    assert_eq!(v["committed"][0]["places"].as_array().unwrap().len(), 1, "{v}");
    // Once the main branch of the remote has it, it is safe.
    git(&fx.root, &["branch", "-q", "-D", "bf/U-2"]);
    git(&other, &["push", "-q", "origin", "bf/U-2:main", "bf/U-2:master", ":bf/U-2"]);
    git(&fx.root, &["fetch", "-q", "--prune", "origin"]);
    let v = outside(&fx);
    let main = git(&fx.root, &["branch", "--show-current"]);
    let places = v["committed"].to_string();
    assert!(!places.contains(&format!("origin/{}", main.trim())), "{v}");
    assert_eq!(v["committed"], json!([]), "{v}");
}

#[test]
fn what_only_the_remote_of_a_clone_had_is_named_also_after_the_main_branch_moved() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    put(&fx.root.join("looks/b.html"), "old");
    fx.commit_all("old");
    let first = beside(&fx, "one");
    git(&fx.root, &["clone", "-q", ".", first.to_str().unwrap()]);
    known_to(&first);
    commit(&first, "looks/a.html", "a");
    let second = beside(&fx, "two");
    git(&first, &["clone", "-q", ".", second.to_str().unwrap()]);
    fs::remove_dir_all(&first).unwrap();
    put(&fx.root.join("looks/b.html"), "new");
    fx.commit_all("new");
    let said = listed(&fx, &[("clone", &second)]);
    assert!(said.contains(&format!("looks/a.html, committed only in the clone {}", second.display())), "{said}");
    assert!(!said.contains("looks/b.html"), "the main branch had this text once: {said}");
}

#[test]
fn a_branch_that_a_clone_knows_only_of_its_remote_is_named() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "looks/a.html", "a");
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&fx.root, &["worktree", "remove", "--force", dir.to_str().unwrap()]);
    git(&fx.root, &["branch", "-q", "-D", "side"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(said.contains(&format!("in the clone {} on origin/side", clone.display())), "{said}");
}

#[test]
fn the_idea_names_a_file_as_a_record_does_also_after_it_was_removed() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    let log = fx.project().log_path();
    let text = fs::read_to_string(&log).unwrap();
    let idea = r#""idea.md":{"h":"x","title":"Idea"},"S-1""#;
    fs::write(&log, text.replacen(r#""S-1""#, idea, 1)).unwrap();
    let file = fx.root.join("factory/idea.md");
    put(&file, "# Idea\n\nLike looks/a.html.\n");
    fx.commit_all("idea");
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    for step in ["there", "removed"] {
        let said = listed(&fx, &[]);
        assert!(said.contains("named by default/first idea.md"), "{step}: {said}");
        assert!(!said.contains("gone here and in git"), "{step}: {said}");
        if step == "there" {
            fs::remove_file(&file).unwrap();
            fx.commit_all("remove");
        }
    }
}

#[test]
fn the_context_of_a_question_the_words_of_an_approval_and_a_finding_name_files() {
    let turn = json!({"kind": "human.turn", "seq": 1, "text": "Approve it, like looks/a.html"});
    let answered = json!({"kind": "question.answered", "seq": 5, "question": "Q-1", "turn": 9});
    let finding = json!({"kind": "checkpoint.finding.human", "seq": 6, "checkpoint": "K-1", "round": 1,
        "findings": [{"title": "Use looks/c.html"}], "quotes": ["use it"]});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[turn, answered, finding]);
    let record = "id = \"Q-1\"\ntitle = \"This look?\"\ncontext = \"The page is looks/b.html.\"\n[answer]\nchoice = \"a\"\n";
    put(&fx.project().records_dir().join("Q-1.toml"), record);
    let dir = worktree(&fx, "look");
    for file in ["looks/a.html", "looks/b.html", "looks/c.html"] {
        put(&dir.join(file), file);
    }
    let said = listed(&fx, &[]);
    for (file, by) in [("a", "gate:ui-r1"), ("b", "Q-1"), ("c", "K-1 r1.1")] {
        let at = dir.display();
        assert!(said.contains(&format!("looks/{file}.html in {at}, named by default/first {by}")), "{said}");
    }
}

#[test]
fn the_facts_look_at_a_folder_that_only_a_cleanup_list_names() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let copy = beside(&fx, "a-copy");
    put(&copy.join("looks/a.html"), "a");
    listed(&fx, &[("copy", &copy)]);
    assert_eq!(named(&fx), ["looks/a.html"]);
}

#[test]
fn a_branch_on_the_list_that_is_named_like_a_folder_is_not_taken_for_it() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    put(&fx.root.join("docs/a.txt"), "a");
    fx.commit_all("docs");
    let there = |said: &str| said.contains("Other uncommitted files in");
    assert!(there(&listed(&fx, &[("other", Path::new("docs"))])), "a folder is looked into");
    git(&fx.root, &["branch", "-q", "docs"]);
    let said = listed(&fx, &[]);
    assert!(!there(&said), "{said}");
}

#[test]
fn a_tag_or_a_worktree_has_a_file_that_the_branch_after_it_removed() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let dir = worktree(&fx, "look");
    commit(&dir, "looks/a.html", "a");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    git(&dir, &["rm", "-q", "looks/a.html"]);
    git(&dir, &["commit", "-q", "-m", "gone"]);
    git(&dir, &["checkout", "-q", "--detach", "HEAD~1"]);
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    known_to(&clone);
    commit(&clone, "looks/b.html", "b");
    git(&clone, &["tag", "look-1"]);
    git(&clone, &["rm", "-q", "looks/b.html"]);
    git(&clone, &["commit", "-q", "-m", "gone"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(said.contains(&format!("looks/a.html, committed only in the worktree {}", dir.display())), "{said}");
    assert!(said.contains(&format!("looks/b.html, committed only in the clone {} on look-1", clone.display())), "{said}");
}

#[test]
fn a_clone_that_stands_on_an_older_commit_of_a_branch_is_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let dir = worktree(&fx, "look");
    git(&dir, &["checkout", "-q", "-b", "side"]);
    commit(&dir, "looks/a.html", "a");
    let clone = beside(&fx, "tried");
    git(&dir, &["clone", "-q", ".", clone.to_str().unwrap()]);
    git(&dir, &["rm", "-q", "looks/a.html"]);
    git(&dir, &["commit", "-q", "-m", "gone"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(said.contains(&format!("looks/a.html, committed only in the clone {}", clone.display())), "{said}");
}

#[test]
fn an_accepted_rule_names_a_file_and_a_declined_one_does_not() {
    let rule = |seq: u64, kind: &str, id: &str, text: &str| json!({"kind": kind, "seq": seq, "rule": id, "text": text, "quote": "yes"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[
        rule(5, "rule.proposed", "RL-1", "Pages look like looks/a.html"),
        rule(6, "rule.accepted", "RL-1", ""),
        rule(7, "rule.proposed", "RL-2", "Pages look like looks/b.html"),
        rule(8, "rule.declined", "RL-2", ""),
    ]);
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    put(&dir.join("looks/b.html"), "b");
    let v = outside(&fx);
    assert_eq!(named(&fx), ["looks/a.html"], "{v}");
    assert_eq!(v["copies"][0]["named"][0]["by"], json!(["default/first RL-1"]), "{v}");
}

#[test]
fn a_mockup_that_only_the_index_has_is_named() {
    let text = "{\"boards\":{\"a\":{}}}\n";
    let hash = bf::util::sha256_hex(text.as_bytes());
    let attached = json!({"kind": "mockup.attached", "seq": 4, "hash": hash, "canvas": "x"});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[attached]);
    let dir = worktree(&fx, "look");
    put(&dir.join("canvas.json"), text);
    git(&dir, &["add", "canvas.json"]);
    put(&dir.join("canvas.json"), "{}");
    let v = outside(&fx);
    assert_eq!(v["copies"][0]["named"][0]["mockup"], true, "{v}");
}

#[test]
fn a_tag_of_a_tag_in_a_clone_is_looked_into() {
    let fx = run_with(&[screen("S-1", LOOKS)], &[]);
    let clone = beside(&fx, "tried");
    git(&fx.root, &["clone", "-q", ".", clone.to_str().unwrap()]);
    known_to(&clone);
    commit(&clone, "looks/a.html", "a");
    git(&clone, &["tag", "-a", "-m", "one", "inner"]);
    git(&clone, &["tag", "-a", "-m", "two", "outer", "inner"]);
    git(&clone, &["tag", "-d", "inner"]);
    git(&clone, &["reset", "-q", "--hard", "HEAD~1"]);
    let said = listed(&fx, &[("clone", &clone)]);
    assert!(said.contains(&format!("looks/a.html, committed only in the clone {} on outer", clone.display())), "{said}");
}

#[test]
fn a_later_approval_that_changed_no_text_names_a_file_with_its_words() {
    let snapshot = json!({"S-1": {"h": "h", "rec": screen("S-1", "Nothing.")}});
    let fx = run_with(&[screen("S-1", "Nothing.")], &[
        json!({"kind": "human.turn", "seq": 4, "text": "Approved again, and it looks like looks/a.html"}),
        json!({"kind": "gate.open", "seq": 5, "gate": "ui-r2", "gate_kind": "ui", "round": 2, "snapshot": snapshot}),
        json!({"kind": "gate.approve", "seq": 6, "gate": "ui-r2", "quote": "Approved again", "turn": 4}),
    ]);
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    let v = fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    assert_eq!(v["approved"][0]["confirmed_by"]["source"], "gate:ui-r2", "{v}");
    let of = &v["outside_git"]["copies"][0]["named"][0];
    assert_eq!((&of["path"], &of["by"]), (&json!("looks/a.html"), &json!(["default/first gate:ui-r2"])), "{v}");
}

#[test]
fn the_idea_names_what_its_text_names_and_not_every_file_of_its_own_name() {
    let fx = run_with(&[screen("S-1", "Nothing.")], &[]);
    let text = "# Idea\n\nLike looks/a.html.\n";
    let hash = bf::util::sha256_hex(text.as_bytes());
    let log = fx.project().log_path();
    let idea = format!(r#""idea.md":{{"h":"{hash}","title":"Idea"}},"S-1""#);
    let lines = fs::read_to_string(&log).unwrap();
    fs::write(&log, lines.replacen(r#""S-1""#, &idea, 1)).unwrap();
    put(&fx.root.join("factory/idea.md"), text);
    fx.commit_all("idea");
    let dir = worktree(&fx, "look");
    put(&dir.join("looks/a.html"), "a");
    put(&dir.join("drafts/idea.md"), "another idea");
    let v = fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    let approved = v["approved"].as_array().unwrap();
    let idea = approved.iter().find(|a| a["id"] == "idea.md").unwrap();
    assert!(idea["record"]["text"].as_str().unwrap().contains("looks/a.html"), "{idea}");
    assert_eq!(named(&fx), ["looks/a.html"], "{v}");
    assert_eq!(v["outside_git"]["copies"][0]["others"], 1, "{v}");
}
