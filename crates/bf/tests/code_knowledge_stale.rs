//! U-153: the per-file ids beside the code knowledge note, and the stale entries they mark (C-33, R-100,
//! R-101, D-203, D-204, T-19): which paths a put gives an id, when an entry is stale and why, how `bf knowledge
//! show` and the briefs name the stale entries, and how many git calls the marks cost.

mod common;
use bf::knowledge::files::{self, Ids, Tree};
use bf::knowledge::note::{self, Note, COVERAGE, PARTS, PROPOSED};
use bf::knowledge::rescan::Scan;
use common::{git, Fx, Out};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "sess-ck-stale";
/// The part of the entries of most cases.
const TRAPS: usize = 4;

/// A note made of entries: part, name, files and a body.
fn text_of(entries: &[(usize, &str, &[&str], &str)]) -> String {
    let mut s = String::from("Code knowledge of `app`, read at the commit abc, taken at once.\n\n");
    for (i, part) in PARTS.iter().enumerate() {
        s.push_str(&format!("## {part}\n\n"));
        for (_, name, files, body) in entries.iter().filter(|e| e.0 == i) {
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

fn note_of(entries: &[(usize, &str, &[&str], &str)]) -> Note {
    note::parse("app", &text_of(entries)).expect("a note that parses")
}

fn focused(read: &[&str]) -> Scan {
    Scan::Focused(read.iter().map(|r| r.to_string()).collect())
}

fn tree(pairs: &[(&str, &str)]) -> Tree {
    Tree::from_pairs(pairs.iter().map(|(p, i)| (*p, *i)))
}

fn names(stale: &[bf::knowledge::Stale]) -> Vec<String> {
    stale
        .iter()
        .map(|s| format!("{}/{}", s.part, s.entry))
        .collect()
}

// ---- the ids, without any repository ----

#[test]
fn a_changed_entry_is_stale_for_a_file_it_did_not_read_while_the_entry_that_holds_the_id_is_not() {
    // R-100, acceptance 9. Two entries read `a.rs` and `b.rs` at one commit.
    let t1 = tree(&[("a.rs", "a1"), ("b.rs", "b1")]);
    // The first scan is a full one, whose coverage lists both files as read deeply.
    let first = note_of(&[
        (TRAPS, "On a", &["a.rs"], "old"),
        (TRAPS, "On b", &["b.rs"], "old"),
        (COVERAGE, "a.rs", &["a.rs"], "deeply"),
        (COVERAGE, "b.rs", &["b.rs"], "deeply"),
    ]);
    let ids = files::next_ids(&Ids::default(), &first, &Scan::Full, &t1);
    assert_eq!(ids.get("Traps", "On a", "a.rs").map(|s| s.as_str()), Some("a1"));
    assert_eq!(ids.get("Traps", "On b", "b.rs").map(|s| s.as_str()), Some("b1"));
    // A focused rescan of `b.rs` changes `On b` to name `a.rs` as well, which it did not read.
    let new = note_of(&[
        (TRAPS, "On a", &["a.rs"], "old"),
        (TRAPS, "On b", &["b.rs", "a.rs"], "changed"),
    ]);
    let t2 = tree(&[("a.rs", "a1"), ("b.rs", "b2")]);
    let ids = files::next_ids(&ids, &new, &focused(&["b.rs"]), &t2);
    // The id of `b.rs` is the one the put read; `On b` has no id for `a.rs` although `On a` holds one.
    assert_eq!(ids.get("Traps", "On b", "b.rs").map(|s| s.as_str()), Some("b2"));
    assert_eq!(ids.get("Traps", "On b", "a.rs"), None);
    assert_eq!(ids.get("Traps", "On a", "a.rs").map(|s| s.as_str()), Some("a1"));
    let stale = files::stale("app", &new, &ids, &t2);
    assert_eq!(names(&stale), vec!["Traps/On b"]);
    assert_eq!(stale[0].files, vec!["a.rs"]);
    assert!(stale[0].cause.contains("no id"), "{}", stale[0].cause);
}

#[test]
fn a_put_keeps_the_old_id_of_a_path_it_did_not_read_and_sets_the_id_of_one_it_read() {
    let t1 = tree(&[("src", "t1"), ("src/x.rs", "x1"), ("src/y.rs", "y1"), ("z.rs", "z1")]);
    let old = note_of(&[
        (TRAPS, "Src", &["src"], "o"),
        (TRAPS, "Z", &["z.rs"], "o"),
    ]);
    let first = note_of(&[
        (TRAPS, "Src", &["src"], "o"),
        (TRAPS, "Z", &["z.rs"], "o"),
        (COVERAGE, "src", &["src"], "skimmed"),
        (COVERAGE, "z.rs", &["z.rs"], "deeply"),
    ]);
    let ids = files::next_ids(&Ids::default(), &first, &Scan::Full, &t1);
    // The id of a folder is the id of its tree.
    assert_eq!(ids.get("Traps", "Src", "src").map(|s| s.as_str()), Some("t1"));
    let t2 = tree(&[("src", "t2"), ("src/x.rs", "x2"), ("src/y.rs", "y1"), ("z.rs", "z2")]);
    // Reading one file of the folder does not vouch for the folder; reading the folder does.
    let some = files::next_ids(&ids, &old, &focused(&["src/x.rs"]), &t2);
    assert_eq!(some.get("Traps", "Src", "src").map(|s| s.as_str()), Some("t1"));
    assert_eq!(some.get("Traps", "Z", "z.rs").map(|s| s.as_str()), Some("z1"));
    let all = files::next_ids(&ids, &old, &focused(&["src"]), &t2);
    assert_eq!(all.get("Traps", "Src", "src").map(|s| s.as_str()), Some("t2"));
    assert_eq!(all.get("Traps", "Z", "z.rs").map(|s| s.as_str()), Some("z1"));
    // The folder entry stale again by what the tree now holds.
    let stale = files::stale("app", &old, &some, &t2);
    assert_eq!(names(&stale), vec!["Traps/Src", "Traps/Z"]);
}

#[test]
fn an_entry_is_stale_for_a_file_with_no_id_a_file_gone_and_a_file_with_another_id() {
    let note = note_of(&[
        (TRAPS, "None", &["new.rs"], "o"),
        (TRAPS, "Gone", &["gone.rs"], "o"),
        (TRAPS, "Other", &["same.rs", "other.rs"], "o"),
        (TRAPS, "Fine", &["same.rs"], "o"),
        (TRAPS, "Mixed", &["gone.rs", "other.rs"], "o"),
    ]);
    let mut ids = Ids::default();
    for (e, p, id) in [
        ("Gone", "gone.rs", "g"),
        ("Other", "same.rs", "s"),
        ("Other", "other.rs", "o1"),
        ("Fine", "same.rs", "s"),
        ("Mixed", "gone.rs", "g"),
        ("Mixed", "other.rs", "o1"),
    ] {
        ids.set("Traps", e, p, id);
    }
    let now = tree(&[("new.rs", "n"), ("same.rs", "s"), ("other.rs", "o2")]);
    let stale = files::stale("app", &note, &ids, &now);
    assert_eq!(
        names(&stale),
        vec!["Traps/None", "Traps/Gone", "Traps/Other", "Traps/Mixed"]
    );
    assert!(stale[0].cause.contains("no id"), "{:?}", stale[0]);
    assert!(stale[1].cause.contains("gone from the main branch"), "{:?}", stale[1]);
    assert_eq!(stale[2].files, vec!["other.rs"]);
    assert!(stale[2].cause.contains("changed"), "{:?}", stale[2]);
    // Different causes in one entry are named file by file.
    assert_eq!(stale[3].files, vec!["gone.rs", "other.rs"]);
    assert!(
        stale[3].cause.contains("gone.rs gone from the main branch")
            && stale[3].cause.contains("other.rs changed"),
        "{:?}",
        stale[3]
    );
}

#[test]
fn a_coverage_entry_left_out_has_no_id_and_is_never_stale() {
    let note = note_of(&[
        (COVERAGE, "a.rs", &["a.rs"], "deeply"),
        (COVERAGE, "b.rs", &["b.rs"], "left out"),
    ]);
    let t = tree(&[("a.rs", "a1"), ("b.rs", "b1")]);
    let ids = files::next_ids(&Ids::default(), &note, &Scan::Full, &t);
    assert!(ids.get("Coverage", "a.rs", "a.rs").is_some());
    assert!(ids.get("Coverage", "b.rs", "b.rs").is_none());
    assert!(files::stale("app", &note, &ids, &t).is_empty());
    // The left out file changing, or going, makes nothing stale; the deeply read one does.
    let later = tree(&[("a.rs", "a2")]);
    assert_eq!(names(&files::stale("app", &note, &ids, &later)), vec!["Coverage/a.rs"]);
}

#[test]
fn the_file_of_ids_reads_back_what_it_holds_and_a_file_that_does_not_parse_holds_none() {
    let note = note_of(&[
        (TRAPS, "A \"quoted\" name, with a comma", &["src/a b.rs", "x.y/z.rs"], "o"),
        (PROPOSED, "Pinned", &["p.rs"], "o"),
    ]);
    let t = tree(&[("src/a b.rs", "1"), ("x.y/z.rs", "2"), ("p.rs", "3")]);
    let read = focused(&["src/a b.rs", "x.y/z.rs", "p.rs"]);
    let ids = files::next_ids(&Ids::default(), &note, &read, &t);
    assert_eq!(ids.len(), 3);
    let again = Ids::parse(&ids.render());
    assert_eq!(again, ids);
    assert!(ids.render().starts_with('#'), "{}", ids.render());
    assert!(Ids::parse("this is [not toml").is_empty());
    assert!(files::stale("app", &note, &Ids::parse("= ="), &t).len() == 2);
}

#[test]
fn the_tree_reads_the_answer_of_ls_tree_with_its_folders() {
    let out = "040000 tree aaa\tsrc\x00100644 blob bbb\tsrc/a b.rs\x00100755 blob ccc\trun.sh\x00";
    let t = Tree::parse(out);
    assert_eq!(t.get("src").map(|s| s.as_str()), Some("aaa"));
    assert_eq!(t.get("src/a b.rs").map(|s| s.as_str()), Some("bbb"));
    assert_eq!(t.get("run.sh").map(|s| s.as_str()), Some("ccc"));
    assert!(t.get("nope").is_none());
}

// ---- the engine, with a code repository ----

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

/// A workspace with the repository `app`, the space `docs` and the intents `one` and `two`, and the files
/// `a.txt`, `b.txt` and `c.txt` committed on the main branch of `app`.
fn world() -> Fx {
    let fx = Fx::workspace(&["app"]);
    let words = "Make a new space called docs.";
    say(&fx, words);
    let o = sbf(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    for name in ["one", "two"] {
        let words = format!("Start the work {name} in space docs.");
        say(&fx, &words);
        let o = sbf(
            &fx,
            &["--space", "docs", "--intent", name, "intent", "new", name, "--quote", &words],
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let d = fx.repo_dir("app");
    for f in ["a.txt", "b.txt", "c.txt"] {
        fs::write(d.join(f), format!("{f} one\n")).unwrap();
    }
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "files"]);
    fx
}

fn directive(fx: &Fx, intent: &str) -> serde_json::Value {
    let o = sbf(fx, &["--space", "docs", "--intent", intent, "next", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["role"] == "knowledge-writer")
        .cloned()
        .expect("a directive of the writer")
}

/// Hand a note in from the writer's copy, with the directive's own token and the flags of the scan.
fn put(fx: &Fx, d: &serde_json::Value, body: &str, scan: &[&str]) -> Out {
    let draft = PathBuf::from(d["draft"].as_str().unwrap());
    fs::create_dir_all(draft.parent().unwrap()).unwrap();
    fs::write(&draft, body).unwrap();
    let mut args = vec![
        "knowledge",
        "put",
        d["repo"].as_str().unwrap(),
        "--file",
        draft.to_str().unwrap(),
        "--token",
        d["token"].as_str().unwrap(),
        "--json",
    ];
    args.extend_from_slice(scan);
    fx.bf_env(&PathBuf::from(d["working_copy"].as_str().unwrap()), &args, "", &[])
}

fn commit(fx: &Fx, files: &[(&str, Option<&str>)]) {
    let d = fx.repo_dir("app");
    for (f, text) in files {
        match text {
            Some(t) => fs::write(d.join(f), t).unwrap(),
            None => fs::remove_file(d.join(f)).unwrap(),
        }
    }
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "change"]);
}

fn show(fx: &Fx, intent: &str) -> serde_json::Value {
    let o = sbf(
        fx,
        &["--space", "docs", "--intent", intent, "knowledge", "show", "app", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    o.json()["notes"][0].clone()
}

fn brief(fx: &Fx, intent: &str, role: &str) -> String {
    let o = sbf(
        fx,
        &["--space", "docs", "--intent", intent, "brief", "design", "--role", role, "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

fn project(fx: &Fx, intent: &str) -> bf::store::Project {
    let mut p = bf::store::Project::discover_in(&fx.root, "docs", intent).unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

const READS: &[(usize, &str, &[&str], &str)] = &[
    (TRAPS, "Reads a", &["a.txt"], "reads a"),
    (TRAPS, "Reads b", &["b.txt"], "reads b"),
    (TRAPS, "Reads c", &["c.txt"], "reads c"),
];

/// The coverage a full scan lists for the three files of the world: each read deeply. A full scan takes a new
/// id only for the files its coverage lists as read deeply or skimmed.
const COVER: &[(usize, &str, &[&str], &str)] = &[
    (COVERAGE, "a.txt", &["a.txt"], "deeply"),
    (COVERAGE, "b.txt", &["b.txt"], "deeply"),
    (COVERAGE, "c.txt", &["c.txt"], "deeply"),
];

/// The entries given and the coverage of the three files.
fn covered<'a>(
    entries: &[(usize, &'a str, &'a [&'a str], &'a str)],
) -> Vec<(usize, &'a str, &'a [&'a str], &'a str)> {
    entries.iter().chain(COVER.iter()).copied().collect()
}

/// The note of `READS` taken by a full scan, then `b.txt` and `c.txt` changed on the main branch, then a
/// focused rescan of `b.txt` that changes `Reads b` to name `a.txt` too. Returns the world.
fn after_the_focused_rescan() -> Fx {
    let fx = world();
    let d = directive(&fx, "one");
    let o = put(&fx, &d, &text_of(&covered(READS)), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let n = show(&fx, "one");
    assert_eq!(n["fresh"], true, "{n}");
    assert_eq!(n["stale"], serde_json::json!({}), "{n}");
    commit(
        &fx,
        &[("b.txt", Some("b.txt two\n")), ("c.txt", Some("c.txt two\n"))],
    );
    let d = directive(&fx, "two");
    let new = text_of(&covered(&[
        READS[0],
        (TRAPS, "Reads b", &["b.txt", "a.txt"], "reads b and a"),
        READS[2],
    ]));
    let o = put(&fx, &d, &new, &["--read", "b.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

#[test]
fn show_and_the_briefs_name_the_stale_entries_after_a_focused_rescan_and_fresh_needs_none() {
    // R-100, acceptances 9 and 13; R-101, acceptance 7.
    let fx = after_the_focused_rescan();
    let main = git(&fx.repo_dir("app"), &["rev-parse", "main"]).trim().to_string();
    let n = show(&fx, "two");
    // The main branch stands at the note's commit, and the note is still not fresh.
    assert_eq!(n["commit"], main, "{n}");
    assert_eq!(n["fresh"], false, "{n}");
    assert_eq!(n["state"], "stale", "{n}");
    // `Reads b` has no id for `a.txt`, which it did not read, though `Reads a` holds one for it; `Reads c`
    // names a file that changed since its id was taken. `Reads a` is not stale.
    let stale = &n["stale"]["Traps"];
    let listed: Vec<&str> = stale
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["entry"].as_str().unwrap())
        .collect();
    assert_eq!(listed, vec!["Reads b", "Reads c"], "{n}");
    assert_eq!(stale[0]["files"], serde_json::json!(["a.txt"]), "{n}");
    assert_eq!(stale[1]["files"], serde_json::json!(["c.txt"]), "{n}");
    assert!(n["line"].as_str().unwrap().contains("stale"), "{n}");
    assert!(!n["line"].as_str().unwrap().contains("fresh"), "{n}");
    // The human's form puts them under their part.
    let o = sbf(
        &fx,
        &["--space", "docs", "--intent", "two", "knowledge", "show", "app"],
    );
    let all = o.all();
    let at = all.find("  Traps:").expect(&all);
    assert!(all[at..].contains("Reads b") && all[at..].contains("Reads c"), "{all}");
    assert!(!all[at..].contains("- Reads a ("), "{all}");
    // `bf space show` does not say fresh either.
    let o = sbf(&fx, &["--space", "docs", "--intent", "two", "space", "show"]);
    assert!(!o.all().contains("fresh: the main"), "{}", o.all());
    // The designer's brief names the stale entries by part and name and does not call the note fresh.
    let md = brief(&fx, "two", "designer");
    assert!(md.contains("Traps: Reads b") && md.contains("Traps: Reads c"), "{md}");
    assert!(!md.contains("Traps: Reads a"), "{md}");
    assert!(!md.contains("fresh: the main"), "{md}");
    // What a brief head asks for, with a unit on `a.txt`: the entries on its file and every stale entry.
    let p = project(&fx, "two");
    let section = bf::knowledge::note_section(&p, &["a.txt".to_string()]);
    assert!(!section.contains("fresh: the main"), "{section}");
    let items: Vec<&str> = section.lines().filter(|l| l.starts_with("  - ")).collect();
    // `Reads a`, `Reads b` and the coverage of `a.txt` name `a.txt`; `Reads b`, `Reads c` and the coverage
    // of `c.txt` are stale.
    assert_eq!(items.len(), 6, "{section}");
    assert!(items.iter().any(|l| l.contains("Reads a") && !l.contains("(")), "{section}");
    // The designer's section and the head's section show the same heading and lines of the note.
    assert_eq!(
        bf::knowledge::brief_section(&p, "designer")
            .lines()
            .take(5)
            .collect::<Vec<_>>(),
        section.lines().take(5).collect::<Vec<_>>()
    );
    // The ids lie beside the note, kept by the same write.
    let ids = fs::read_to_string(fx.root.join("factory/spaces/docs/code/app.files.toml")).unwrap();
    let b_id = git(&fx.repo_dir("app"), &["rev-parse", "main:b.txt"]).trim().to_string();
    assert!(ids.contains(&b_id), "{ids}");
    assert!(ids.contains("Reads b"), "{ids}");
}

#[test]
fn the_writers_brief_names_each_stale_entry_with_its_files_and_a_rescan_of_them_clears_the_mark() {
    // R-101, acceptance 4: an entry stale on a file that did not change since the note's commit, then an
    // entry on a file deleted on the main branch.
    let fx = after_the_focused_rescan();
    let d = {
        let o = sbf(&fx, &["--space", "docs", "--intent", "two", "knowledge", "refresh", "app"]);
        assert_eq!(o.code, 0, "{}", o.all());
        directive(&fx, "two")
    };
    let md = fs::read_to_string(d["brief"].as_str().unwrap()).unwrap();
    // `a.txt` did not change since the note's commit, and the entry has no id for it.
    assert!(
        md.contains("- Traps: Reads b (a.txt; the entry has no id for it)"),
        "{md}"
    );
    assert!(
        md.contains("- Traps: Reads c (c.txt; changed on the main branch since the entry was read)"),
        "{md}"
    );
    assert!(!md.contains("- Traps: Reads a ("), "{md}");
    assert!(md.contains("name each of them with `--read`"), "{md}");
    // Reading the files of both entries and naming them clears the marks.
    let new = text_of(&covered(&[
        READS[0],
        (TRAPS, "Reads b", &["b.txt", "a.txt"], "reads b and a"),
        (TRAPS, "Reads c", &["c.txt"], "reads c again"),
    ]));
    let o = put(&fx, &d, &new, &["--read", "a.txt", "--read", "c.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let n = show(&fx, "two");
    assert_eq!(n["fresh"], true, "{n}");
    assert_eq!(n["stale"], serde_json::json!({}), "{n}");

    // A file an entry names is deleted on the main branch.
    commit(&fx, &[("c.txt", None)]);
    let n = show(&fx, "two");
    assert_eq!(n["fresh"], false, "{n}");
    assert_eq!(n["stale"]["Traps"][0]["entry"], "Reads c", "{n}");
    let o = sbf(&fx, &["--space", "docs", "--intent", "two", "knowledge", "refresh", "app"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let d = directive(&fx, "two");
    let md = fs::read_to_string(d["brief"].as_str().unwrap()).unwrap();
    assert!(
        md.contains("- Traps: Reads c (c.txt; gone from the main branch)"),
        "{md}"
    );
    // The rescan names the gone file in its list and drops the entry, which clears its mark.
    let mut kept = vec![
        READS[0],
        (TRAPS, "Reads b", &["b.txt", "a.txt"], "reads b and a"),
    ];
    kept.extend_from_slice(&COVER[..2]);
    let new = text_of(&kept);
    let o = put(&fx, &d, &new, &["--read", "c.txt"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let n = show(&fx, "two");
    assert_eq!(n["fresh"], true, "{n}");
    let ids = fs::read_to_string(fx.root.join("factory/spaces/docs/code/app.files.toml")).unwrap();
    assert!(!ids.contains("Reads c"), "{ids}");
}

#[test]
fn a_file_of_ids_changed_outside_the_engine_changes_no_mark() {
    let fx = world();
    let d = directive(&fx, "one");
    let o = put(&fx, &d, &text_of(&covered(READS)), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(show(&fx, "one")["fresh"], true);
    // The engine reads the ids it kept, not the text on disk.
    let f = fx.root.join("factory/spaces/docs/code/app.files.toml");
    fs::write(&f, "# nothing here\n").unwrap();
    let n = show(&fx, "one");
    assert_eq!(n["fresh"], true, "{n}");
    assert_eq!(n["stale"], serde_json::json!({}), "{n}");
}

/// The count of the calls of `git ls-tree` the stale marks make (T-19).
fn ls_tree_calls() -> usize {
    files::LS_TREE_CALLS.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn the_marks_cost_one_ls_tree_of_the_main_branch_for_each_show_and_brief_and_one_line_for_each_stale_entry() {
    // T-19: a note of 40 entries, three of them stale, two on the files of the unit.
    let fx = world();
    let mut entries: Vec<(usize, String, Vec<&str>, &str)> = Vec::new();
    for i in 0..40 {
        let file = match i {
            0..=2 => "c.txt",
            3 | 4 => "b.txt",
            _ => "a.txt",
        };
        entries.push((TRAPS, format!("Entry {i}"), vec![file], "body"));
    }
    let owned: Vec<(usize, &str, &[&str], &str)> = entries
        .iter()
        .map(|(p, n, f, b)| (*p, n.as_str(), f.as_slice(), *b))
        .collect();
    let d = directive(&fx, "one");
    let o = put(&fx, &d, &text_of(&covered(&owned)), &["--full"]);
    assert_eq!(o.code, 0, "{}", o.all());
    // `c.txt` changes, so the entries on it, three of them, are stale.
    commit(&fx, &[("c.txt", Some("c.txt two\n"))]);
    let p = project(&fx, "one");
    let before = ls_tree_calls();
    let v = bf::knowledge::show(&p, None).unwrap();
    assert_eq!(ls_tree_calls() - before, 1, "one ls-tree for a show");
    assert_eq!(v["notes"][0]["stale"]["Traps"].as_array().unwrap().len(), 3, "{v}");
    let before = ls_tree_calls();
    let section = bf::knowledge::note_section(&p, &["b.txt".to_string()]);
    assert_eq!(ls_tree_calls() - before, 1, "one ls-tree for a brief");
    let lines: Vec<&str> = section.lines().filter(|l| l.starts_with("  - ")).collect();
    // Three entries on the unit's file (two of Traps and the coverage of `b.txt`) and one line for each of the
    // four stale entries (three of Traps and the coverage of `c.txt`).
    assert_eq!(lines.len(), 7, "{section}");
    assert_eq!(
        lines.iter().filter(|l| l.contains("changed on the main branch")).count(),
        4,
        "{section}"
    );
}
