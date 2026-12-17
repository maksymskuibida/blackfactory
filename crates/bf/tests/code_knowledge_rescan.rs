//! U-152: the rescan of the code knowledge note (C-33, R-100, D-203): a put says what it read, and a focused
//! rescan is judged entry by entry against those files, one case for each rule.

mod common;
use bf::knowledge::note::{self, Note, COVERAGE, PARTS, PROPOSED};
use bf::knowledge::rescan::{self, Files, Scan};
use bf::refusal::Fail;
use common::{git, Fx, Out};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "sess-ck-rescan";

/// A note being built: for each of the seven parts, its entries as name, files and a word of body.
#[derive(Clone, Default)]
struct B {
    parts: [Vec<(String, Vec<String>, String)>; 7],
}

impl B {
    fn with(mut self, part: usize, name: &str, files: &[&str], body: &str) -> B {
        self.parts[part].push((
            name.to_string(),
            files.iter().map(|f| f.to_string()).collect(),
            body.to_string(),
        ));
        self
    }

    fn text(&self) -> String {
        let mut s = String::from("Code knowledge of `app`, read at the commit abc, taken at once.\n\n");
        for (i, part) in PARTS.iter().enumerate() {
            s.push_str(&format!("## {part}\n\n"));
            for (name, files, body) in &self.parts[i] {
                let list: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
                s.push_str(&format!("### {name}\n\nFiles: {}\n", list.join(", ")));
                if i == PROPOSED {
                    s.push_str("Pinned by: none\n");
                }
                if i == COVERAGE {
                    s.push_str(&format!("Read: {body}\n"));
                } else {
                    s.push_str(&format!("\n{body}\n"));
                }
                s.push('\n');
            }
        }
        s
    }

    fn note(&self) -> Note {
        note::parse("app", &self.text()).expect("a note that parses")
    }
}

/// The old note of most cases: every part has an entry on `a.rs`, one on `b.rs` and one on both, and
/// the flow part has one on `c.rs`, one on `a.rs` and `src/x.rs`, and one on a folder.
fn old() -> B {
    let mut b = B::default();
    for i in 0..7 {
        if i == COVERAGE {
            b = b
                .with(i, "a.rs", &["a.rs"], "deeply")
                .with(i, "b.rs", &["b.rs"], "deeply");
        } else {
            b = b
                .with(i, &format!("On a {i}"), &["a.rs"], "old a")
                .with(i, &format!("On b {i}"), &["b.rs"], "old b")
                .with(i, &format!("On both {i}"), &["a.rs", "b.rs"], "old both");
        }
    }
    b
}

fn files() -> Files {
    Files::from_paths(["a.rs", "b.rs", "c.rs", "src/x.rs", "src/y.rs", "README.md"])
}

fn focused(read: &[&str]) -> Scan {
    Scan::Focused(read.iter().map(|r| r.to_string()).collect())
}

fn judge(old: &B, new: &B, scan: &Scan, files: &Files) -> Result<(), bf::refusal::Refusal> {
    match rescan::judge("app", &old.note(), &new.note(), scan, files) {
        Ok(()) => Ok(()),
        Err(Fail::Refused(r)) => Err(r),
        Err(e) => panic!("not a refusal: {e:?}"),
    }
}

fn refused(old: &B, new: &B, scan: &Scan, files: &Files) -> String {
    let r = judge(old, new, scan, files).expect_err("a refusal");
    assert!(!r.refused.is_empty() && !r.because.is_empty(), "{r:?}");
    assert!(!r.do_this.is_empty() && !r.worked_when.is_empty(), "{r:?}");
    r.text()
}

/// The old note with the entry `name` of the part removed.
fn without(b: &B, part: usize, name: &str) -> B {
    let mut n = b.clone();
    n.parts[part].retain(|e| e.0 != name);
    n
}

/// The old note with the body of the entry `name` of the part replaced.
fn reworded(b: &B, part: usize, name: &str, body: &str) -> B {
    let mut n = b.clone();
    for e in n.parts[part].iter_mut().filter(|e| e.0 == name) {
        e.2 = body.to_string();
    }
    n
}

/// The old note with the files of the entry `name` of the part replaced.
fn refiled(b: &B, part: usize, name: &str, files: &[&str]) -> B {
    let mut n = b.clone();
    for e in n.parts[part].iter_mut().filter(|e| e.0 == name) {
        e.1 = files.iter().map(|f| f.to_string()).collect();
    }
    n
}

// ---- what a put says it read ----

#[test]
fn a_put_must_say_what_it_read_and_not_both_ways_and_each_path_must_lie_in_the_repository() {
    let none = Scan::from_flags("app", &[], false).unwrap_err();
    let Fail::Refused(r) = none else { panic!("a refusal") };
    assert!(r.text().contains("--read") && r.text().contains("--full"), "{}", r.text());
    assert!(!r.do_this.is_empty() && !r.worked_when.is_empty());
    let both = Scan::from_flags("app", &["a.rs".to_string()], true).unwrap_err();
    let Fail::Refused(r) = both else { panic!("a refusal") };
    assert!(r.text().contains("together"), "{}", r.text());
    for bad in ["", "/etc/passwd", "../x", "src/../../x", "a//b"] {
        let e = Scan::from_flags("app", &[bad.to_string()], false).unwrap_err();
        let Fail::Refused(r) = e else { panic!("a refusal") };
        assert!(r.text().contains("inside the repository"), "{bad}: {}", r.text());
    }
    assert_eq!(Scan::from_flags("app", &[], true).unwrap(), Scan::Full);
    let s = Scan::from_flags("app", &["./src/".to_string(), "a.rs".to_string(), "a.rs".to_string()], false)
        .unwrap();
    assert_eq!(s, focused(&["src", "a.rs"]));
}

// ---- the three kinds of entry, and the entries a rescan adds ----

#[test]
fn a_rescan_that_adds_an_entry_naming_none_of_its_files_is_refused_and_one_naming_a_file_is_taken() {
    let o = old();
    let scan = focused(&["a.rs"]);
    // The part has other entries that name the rescan's file.
    let bad = o.clone().with(3, "New", &["c.rs"], "new");
    let all = refused(&o, &bad, &scan, &files());
    assert!(all.contains("New") && all.contains("Conventions"), "{all}");
    let good = o.clone().with(3, "New", &["c.rs", "a.rs"], "new");
    judge(&o, &good, &scan, &files()).unwrap();
    // A folder that holds the rescan's file counts, and so does a file under a rescan folder.
    let folder = o.clone().with(3, "New", &["src"], "new");
    judge(&o, &folder, &focused(&["src/x.rs"]), &files()).unwrap();
    let under = o.clone().with(3, "New", &["src/y.rs"], "new");
    judge(&o, &under, &focused(&["src"]), &files()).unwrap();
}

#[test]
fn a_rescan_that_changes_or_drops_an_entry_on_none_of_its_files_is_refused() {
    let o = old();
    let scan = focused(&["a.rs"]);
    // "On b 3" names only b.rs, and the part's other entries name a.rs.
    let changed = reworded(&o, 3, "On b 3", "rewritten");
    let all = refused(&o, &changed, &scan, &files());
    assert!(all.contains("On b 3") && all.contains("cannot change"), "{all}");
    let dropped = without(&o, 3, "On b 3");
    let all = refused(&o, &dropped, &scan, &files());
    assert!(all.contains("On b 3") && all.contains("cannot drop"), "{all}");
    // Naming a different file in its list is a change too.
    let refiled = refiled(&o, 3, "On b 3", &["b.rs", "c.rs"]);
    refused(&o, &refiled, &scan, &files());
    // Renaming drops the old name and adds the new one, so a rename of an entry on other files is refused.
    let mut renamed = without(&o, 3, "On b 3");
    renamed = renamed.with(3, "On b renamed", &["b.rs", "a.rs"], "old b");
    refused(&o, &renamed, &scan, &files());
}

#[test]
fn a_rescan_that_takes_out_of_an_entry_a_file_it_did_not_read_is_refused() {
    let o = old();
    let scan = focused(&["a.rs"]);
    let lost = refiled(&o, 1, "On both 1", &["a.rs"]);
    let all = refused(&o, &lost, &scan, &files());
    assert!(all.contains("On both 1") && all.contains("b.rs"), "{all}");
    // Keeping it, and rewording the entry, is taken.
    let kept = reworded(&o, 1, "On both 1", "reworded");
    judge(&o, &kept, &scan, &files()).unwrap();
    // Taking out the file it did read, and adding another it did not read, is taken as well.
    let other = refiled(&o, 1, "On both 1", &["b.rs", "c.rs"]);
    judge(&o, &other, &scan, &files()).unwrap();
}

#[test]
fn a_rescan_that_drops_an_entry_on_a_rescan_file_and_another_file_is_refused() {
    let o = old();
    let scan = focused(&["a.rs"]);
    let dropped = without(&o, 1, "On both 1");
    let all = refused(&o, &dropped, &scan, &files());
    assert!(all.contains("On both 1") && all.contains("b.rs") && all.contains("cannot drop"), "{all}");
    // A folder the rescan read a file of is a file it did not read.
    let b = B::default().with(1, "Folder", &["src"], "x").with(1, "A", &["a.rs"], "y");
    let none = without(&b, 1, "Folder");
    let all = refused(&b, &none, &focused(&["src/x.rs"]), &files());
    assert!(all.contains("Folder") && all.contains("src"), "{all}");
    // Reading all of the folder makes it a rescan file.
    judge(&b, &none, &focused(&["src"]), &files()).unwrap();
}

#[test]
fn a_rescan_is_taken_when_it_adds_changes_and_drops_only_what_it_may_and_leaves_the_rest_as_it_was() {
    let o = old();
    let scan = focused(&["a.rs"]);
    let mut new = o.clone();
    for i in 0..7 {
        if i == COVERAGE {
            new = reworded(&new, i, "a.rs", "skimmed");
            continue;
        }
        // Changed: an entry on the rescan file alone, and the one on both with its other file kept.
        new = reworded(&new, i, &format!("On a {i}"), "new a");
        new = refiled(&new, i, &format!("On both {i}"), &["b.rs", "a.rs", "c.rs"]);
        new = reworded(&new, i, &format!("On both {i}"), "new both");
    }
    // Dropped: the entry on the rescan file alone, in one part; added: an entry on the rescan file.
    new = without(&new, 2, "On a 2");
    new = new.with(4, "Added", &["a.rs"], "added");
    judge(&o, &new, &scan, &files()).unwrap();
    // Every entry on other files stays byte for byte, in every part.
    let (before, after) = (o.note(), new.note());
    for (i, part) in before.parts.iter().enumerate() {
        for e in part.entries.iter().filter(|e| e.name.starts_with("On b ") || e.name == "b.rs") {
            let same = after.parts[i].entries.iter().find(|n| n.name == e.name).unwrap();
            assert_eq!(same.text, e.text, "{} {}", PARTS[i], e.name);
        }
    }
}

#[test]
fn a_rescan_that_changes_the_entry_of_a_part_it_did_not_touch_is_refused_in_every_part() {
    let o = old();
    let scan = focused(&["a.rs"]);
    for (i, part) in PARTS.iter().enumerate() {
        let name = if i == COVERAGE { "b.rs".to_string() } else { format!("On b {i}") };
        let word = if i == COVERAGE { "skimmed" } else { "rewritten" };
        let changed = reworded(&o, i, &name, word);
        let all = refused(&o, &changed, &scan, &files());
        assert!(all.contains(part) && all.contains(&name), "{i}: {all}");
    }
}

// ---- a full scan ----

#[test]
fn a_full_scan_that_drops_an_entry_while_a_file_of_it_is_unaccounted_for_is_refused() {
    let o = B::default()
        .with(1, "Flow", &["a.rs", "src"], "flow")
        .with(6, "a.rs", &["a.rs"], "deeply");
    // The new note drops the flow; a.rs stands in Coverage but src/x.rs and src/y.rs do not.
    let new = B::default().with(6, "a.rs", &["a.rs"], "deeply");
    let all = refused(&o, &new, &Scan::Full, &files());
    assert!(all.contains("Flow") && all.contains("src/x.rs"), "{all}");
    // One file of the folder listed is not enough.
    let some = new.clone().with(6, "src/x.rs", &["src/x.rs"], "skimmed");
    let all = refused(&o, &some, &Scan::Full, &files());
    assert!(all.contains("src/y.rs"), "{all}");
}

#[test]
fn a_full_scan_whose_coverage_accounts_for_every_file_of_a_dropped_entry_is_taken() {
    let o = B::default()
        .with(1, "Flow", &["a.rs", "src"], "flow")
        .with(6, "a.rs", &["a.rs"], "deeply");
    // The folder is listed as left out and the file as skimmed: every word accounts for a file.
    let new = B::default()
        .with(6, "a.rs", &["a.rs"], "skimmed")
        .with(6, "src", &["src"], "left out");
    judge(&o, &new, &Scan::Full, &files()).unwrap();
    // A dropped entry on a file that is gone from the repository needs no account of it.
    let gone = B::default().with(1, "Flow", &["old.rs"], "flow");
    judge(&gone, &B::default(), &Scan::Full, &files()).unwrap();
    // A full scan changes any entry it keeps.
    let changed = reworded(&o, 1, "Flow", "rewritten");
    judge(&o, &changed, &Scan::Full, &files()).unwrap();
}

// ---- a note with no entries ----

#[test]
fn a_focused_rescan_over_no_note_or_a_note_with_no_entries_is_refused_and_a_full_scan_is_taken() {
    let new = B::default().with(0, "A", &["a.rs"], "x");
    for text in [
        String::new(),
        "A note of today's shape.\n\nIt says what the code does, with no parts.\n".to_string(),
        B::default().text(),
    ] {
        let o = note::read(&text);
        let r = rescan::judge("app", &o, &new.note(), &focused(&["a.rs"]), &files());
        let Err(Fail::Refused(r)) = r else { panic!("a refusal") };
        assert!(r.text().contains("first put there is a full scan"), "{}", r.text());
        rescan::judge("app", &o, &new.note(), &Scan::Full, &files()).unwrap();
    }
}

// ---- a file gone from the main branch ----

fn gone_old() -> B {
    B::default()
        .with(1, "Alone", &["gone.rs"], "alone")
        .with(1, "Mixed", &["gone.rs", "b.rs"], "mixed")
        .with(1, "Other", &["b.rs"], "other")
        .with(1, "Both", &["gone.rs", "a.rs"], "both")
}

#[test]
fn a_rescan_may_name_a_gone_file_and_drop_the_entry_on_it_alone_or_take_it_out_of_another_entry() {
    let o = gone_old();
    let scan = focused(&["gone.rs"]);
    let mut new = without(&o, 1, "Alone");
    new = refiled(&new, 1, "Mixed", &["b.rs"]);
    // The entry on the gone file and a file the rescan did not read is not dropped, and keeps that file.
    new = refiled(&new, 1, "Both", &["a.rs"]);
    judge(&o, &new, &scan, &files()).unwrap();
    // The entry on the gone file and another file cannot be dropped.
    let dropped = without(&new, 1, "Mixed");
    let all = refused(&o, &dropped, &scan, &files());
    assert!(all.contains("Mixed") && all.contains("b.rs"), "{all}");
}

#[test]
fn a_rescan_that_keeps_or_adds_a_gone_file_on_its_list_is_refused() {
    let o = gone_old();
    let scan = focused(&["gone.rs"]);
    // Kept: the entry on the gone file alone is left as it is.
    let all = refused(&o, &o, &scan, &files());
    assert!(all.contains("gone.rs") && all.contains("Alone"), "{all}");
    // Kept in an entry that is reworded.
    let all = refused(&o, &reworded(&o, 1, "Mixed", "x"), &scan, &files());
    assert!(all.contains("gone.rs"), "{all}");
    // Added.
    let mut new = without(&o, 1, "Alone");
    new = refiled(&new, 1, "Mixed", &["b.rs"]);
    new = refiled(&new, 1, "Both", &["a.rs"]);
    let added = new.clone().with(1, "Added", &["gone.rs", "a.rs"], "added");
    let all = refused(&o, &added, &scan, &files());
    assert!(all.contains("Added") && all.contains("gone.rs"), "{all}");
    // A gone folder on the list holds no file either.
    let folder = B::default().with(1, "Old", &["gone/x.rs"], "old");
    let all = refused(&folder, &folder, &focused(&["gone"]), &files());
    assert!(all.contains("gone/x.rs"), "{all}");
}

#[test]
fn a_rescan_whose_list_leaves_a_gone_file_out_keeps_the_entries_on_it_as_they_were() {
    let o = gone_old();
    // The list names a.rs alone; gone.rs stays in "Alone" and "Mixed", whose files the rescan did not read.
    let scan = focused(&["a.rs"]);
    let new = reworded(&o, 1, "Both", "rewritten");
    judge(&o, &new, &scan, &files()).unwrap();
    judge(&o, &o, &scan, &files()).unwrap();
}

// ---- through the command ----

fn sbf(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, text: &str) {
    use std::io::Write;
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = serde_json::json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

/// A workspace with the repository `app` holding `a.txt` and `b.txt`, the space `docs` and the intent `one`.
fn world() -> Fx {
    let fx = Fx::workspace(&["app"]);
    let dir = fx.repo_dir("app");
    fs::write(dir.join("a.txt"), "a\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "two files"]);
    let words = "Make a new space called docs.";
    say(&fx, words);
    let o = sbf(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work one in space docs.";
    say(&fx, words);
    let o = sbf(
        &fx,
        &["--space", "docs", "intent", "new", "one", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

fn directive(fx: &Fx) -> serde_json::Value {
    let o = sbf(fx, &["--space", "docs", "--intent", "one", "next", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["role"] == "knowledge-writer")
        .cloned()
        .expect("a directive of the writer")
}

/// Hand a note in from the writer's copy, with the flags given.
fn put(fx: &Fx, d: &serde_json::Value, body: &str, flags: &[&str]) -> Out {
    let draft = PathBuf::from(d["draft"].as_str().unwrap());
    fs::create_dir_all(draft.parent().unwrap()).unwrap();
    fs::write(&draft, body).unwrap();
    let copy = PathBuf::from(d["working_copy"].as_str().unwrap());
    let mut args = vec![
        "knowledge",
        "put",
        "app",
        "--file",
        draft.to_str().unwrap(),
        "--token",
        d["token"].as_str().unwrap(),
        "--json",
    ];
    args.extend_from_slice(flags);
    fx.bf_env(&copy, &args, "", &[])
}

fn commit(fx: &Fx, file: &str, text: &str) {
    let dir = fx.repo_dir("app");
    fs::write(dir.join(file), text).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "change"]);
}

fn on_disk(fx: &Fx) -> String {
    fs::read_to_string(fx.root.join("factory/spaces/docs/code/app.md")).unwrap()
}

fn cli_old() -> B {
    let mut b = B::default();
    for i in 0..7 {
        if i == COVERAGE {
            b = b
                .with(i, "a.txt", &["a.txt"], "deeply")
                .with(i, "b.txt", &["b.txt"], "deeply");
        } else if i == 1 {
            b = b
                .with(i, "Alpha", &["a.txt"], "alpha one")
                .with(i, "Beta", &["b.txt"], "beta one")
                .with(i, "Flow", &["a.txt", "b.txt"], "flow one");
        } else {
            b = b.with(i, &format!("Entry {i}"), &["a.txt", "b.txt"], "x");
        }
    }
    b
}

#[test]
fn a_put_that_says_nothing_of_what_it_read_or_both_is_refused_and_the_note_is_not_taken() {
    let fx = world();
    let d = directive(&fx);
    for flags in [&[][..], &["--full", "--read", "a.txt"][..]] {
        let o = put(&fx, &d, &cli_old().text(), flags);
        assert_eq!(o.code, 2, "{}", o.all());
        let j = o.json();
        assert!(j["refused"].as_str().is_some_and(|s| !s.is_empty()), "{j}");
        let because = j["because"].as_str().unwrap();
        assert!(because.contains("neither") || because.contains("together"), "{j}");
        assert!(j["do_this"].to_string().contains("--full"), "{j}");
        assert!(!j["do_this"].as_array().unwrap().is_empty(), "{j}");
        assert!(j["it_worked_when"].as_str().is_some_and(|s| !s.is_empty()), "{j}");
    }
    assert!(!fx.root.join("factory/spaces/docs/code/app.md").exists());
    // The writer's brief tells what a put says.
    let brief = fs::read_to_string(d["brief"].as_str().unwrap()).unwrap();
    assert!(brief.contains("--full") && brief.contains("--read <path>"), "{brief}");
}

#[test]
fn a_focused_put_over_no_note_or_no_entries_is_refused_and_a_full_put_is_taken() {
    let fx = world();
    let d = directive(&fx);
    let o = put(&fx, &d, &cli_old().text(), &["--read", "a.txt"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["because"].as_str().unwrap().contains("no note with entries"), "{}", o.all());
    assert!(!fx.root.join("factory/spaces/docs/code/app.md").exists());
    // A note with the seven parts and no entry is taken as a full scan, and a focused rescan over it is refused.
    let o = put(&fx, &d, &B::default().text(), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["scan"], "full");
    commit(&fx, "a.txt", "a changed\n");
    let d = directive(&fx);
    let o = put(&fx, &d, &cli_old().text(), &["--read", "a.txt"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["because"].as_str().unwrap().contains("no note with entries"), "{}", o.all());
    let o = put(&fx, &d, &cli_old().text(), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_focused_put_is_judged_against_the_note_in_force_and_a_refusal_leaves_the_note_and_the_token() {
    let fx = world();
    let d = directive(&fx);
    let o = put(&fx, &d, &cli_old().text(), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let first = on_disk(&fx);
    commit(&fx, "a.txt", "a changed\n");
    let d = directive(&fx);
    // It rewrites the entry on b.txt, which it did not read.
    let mut bad = cli_old();
    for e in bad.parts[1].iter_mut().filter(|e| e.0 == "Beta") {
        e.2 = "beta rewritten".into();
    }
    let o = put(&fx, &d, &bad.text(), &["--read", "a.txt"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let j = o.json();
    assert!(j["because"].as_str().unwrap().contains("Beta"), "{j}");
    assert_eq!(on_disk(&fx), first);
    // The same token takes a rescan that changes the entries on a.txt and leaves the others alone.
    let mut good = cli_old();
    for e in good.parts[1].iter_mut().filter(|e| e.0 == "Alpha" || e.0 == "Flow") {
        e.2 = format!("{} rescanned", e.2);
    }
    let o = put(&fx, &d, &good.text(), &["--read", "a.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["scan"], "focused");
    let after = note::read(&on_disk(&fx));
    let before = note::read(&first);
    for (i, part) in before.parts.iter().enumerate() {
        for e in &part.entries {
            let now = after.parts[i].entries.iter().find(|n| n.name == e.name).unwrap();
            if e.name == "Alpha" || e.name == "Flow" {
                assert!(now.text.contains("rescanned"), "{}", now.text);
            } else {
                assert_eq!(now.text, e.text, "{} {}", PARTS[i], e.name);
            }
        }
    }
}

#[test]
fn a_full_put_that_drops_an_entry_with_a_file_left_unaccounted_is_refused_through_the_command() {
    let fx = world();
    let d = directive(&fx);
    assert_eq!(put(&fx, &d, &cli_old().text(), &["--full"]).code, 0);
    commit(&fx, "b.txt", "b changed\n");
    let d = directive(&fx);
    // The new note drops "Beta" and lists no coverage of b.txt.
    let mut new = without(&cli_old(), 1, "Beta");
    new.parts[COVERAGE].retain(|e| e.0 != "b.txt");
    let o = put(&fx, &d, &new.text(), &["--full"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["because"].as_str().unwrap().contains("b.txt"), "{}", o.all());
    // With b.txt listed as left out the same note is taken.
    let listed = new.with(COVERAGE, "b.txt", &["b.txt"], "left out");
    let o = put(&fx, &d, &listed.text(), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
}
