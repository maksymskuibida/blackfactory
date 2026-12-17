//! U-151: the parse of the code knowledge note into its seven parts and entries (C-33, R-99, D-203), the
//! refusals of `bf knowledge put` for a note that misses a part or an entry's name, files, pin or read word,
//! and the note section that a brief carries (D-204, TH-27).

mod common;
use bf::knowledge::note::{self, PARTS};
use bf::knowledge::{self, View};
use bf::refusal::Fail;
use common::{Fx, Out};
use std::fs;
use std::path::PathBuf;

const SESSION: &str = "sess-ck-parts";

/// A valid note: one entry in each part, the entry of proposed behaviours pinned and the entry of
/// coverage read.
fn good() -> String {
    let mut s = String::from("Code knowledge of `app`, read at the commit abc, taken at once.\n\n");
    s.push_str("# The note\n\n");
    for (i, part) in PARTS.iter().enumerate() {
        s.push_str(&format!("## {part}\n\n"));
        let name = if i == note::COVERAGE {
            "src/lib.rs".to_string()
        } else {
            format!("Entry {i}")
        };
        s.push_str(&format!("### {name}\n\nFiles: `src/lib.rs`\n"));
        if i == note::PROPOSED {
            s.push_str("Pinned by: none\n");
        }
        if i == note::COVERAGE {
            s.push_str("Read: deeply\n");
        }
        s.push('\n');
    }
    s
}

fn refusal(text: &str) -> bf::refusal::Refusal {
    match note::parse("app", text) {
        Err(Fail::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn said(r: &bf::refusal::Refusal) -> String {
    r.text()
}

#[test]
fn a_note_with_its_seven_parts_is_parsed_into_entries() {
    let n = note::parse("app", &good()).unwrap();
    assert_eq!(n.parts.len(), 7);
    for (i, part) in n.parts.iter().enumerate() {
        assert_eq!(part.name, PARTS[i]);
        assert_eq!(part.entries.len(), 1);
        assert_eq!(part.entries[0].files, vec!["src/lib.rs".to_string()]);
    }
    assert_eq!(n.parts[note::PROPOSED].entries[0].pinned_by.as_deref(), Some("none"));
    assert_eq!(n.parts[note::COVERAGE].entries[0].read.as_deref(), Some("deeply"));
    assert_eq!(n.parts[0].entries[0].text, "### Entry 0\n\nFiles: `src/lib.rs`");
}

#[test]
fn a_part_with_no_entry_is_taken_and_part_names_match_without_regard_to_case() {
    let mut s = String::new();
    for part in PARTS {
        s.push_str(&format!("## {}\n\nNothing to say yet.\n\n", part.to_uppercase()));
    }
    let n = note::parse("app", &s).unwrap();
    assert!(n.parts.iter().all(|p| p.entries.is_empty()));
}

#[test]
fn a_note_that_lacks_a_part_is_refused_naming_the_part() {
    for (i, part) in PARTS.iter().enumerate() {
        let text = good().replace(&format!("## {part}\n"), "## Something else\n");
        let r = refusal(&text);
        let all = said(&r);
        assert!(all.contains(&format!("## {part}")), "{i}: {all}");
        assert!(all.contains("app"), "{all}");
        assert!(!r.do_this.is_empty() && !r.worked_when.is_empty());
    }
}

#[test]
fn a_part_twice_is_refused() {
    let text = format!("{}## Traps\n\n### Another\n\nFiles: `a`\n", good());
    let all = said(&refusal(&text));
    assert!(all.contains("Traps") && all.contains("more than once"), "{all}");
}

#[test]
fn an_entry_with_no_name_is_refused_naming_the_part_and_its_place() {
    let text = good().replace("### Entry 3\n", "### \n");
    let all = said(&refusal(&text));
    assert!(all.contains("Conventions"), "{all}");
    assert!(all.contains("entry number 1"), "{all}");
    // A bare `###` is a nameless entry, and its `Files:` line is not added to the entry above it.
    let bare = good().replace("### Entry 3\n", "###\n");
    let all = said(&refusal(&bare));
    assert!(all.contains("Conventions") && all.contains("entry number 1"), "{all}");
    // `###Name` with no space is an entry of that name; `####` is no entry.
    let tight = good().replace("### Entry 3\n", "###Entry 3\n");
    let n = note::parse("app", &tight).unwrap();
    assert_eq!(n.parts[3].entries[0].name, "Entry 3");
    let deeper = good().replace("### Entry 3\n", "### Entry 3\n\n#### Detail\n");
    let n = note::parse("app", &deeper).unwrap();
    assert_eq!(n.parts[3].entries.len(), 1);
}

#[test]
fn an_entry_with_no_files_line_or_an_empty_one_is_refused_naming_it() {
    for with in ["", "Files: src/lib.rs\n"] {
        let text = good().replacen("Files: `src/lib.rs`\n", with, 1);
        let all = said(&refusal(&text));
        assert!(all.contains("Entry 0") && all.contains("Purpose and users"), "{all}");
        assert!(all.contains("Files:"), "{all}");
    }
}

#[test]
fn two_entries_of_one_name_in_a_part_are_refused_but_one_name_in_two_parts_is_taken() {
    let text = good().replace(
        "### Entry 4\n\nFiles: `src/lib.rs`\n",
        "### Entry 4\n\nFiles: `src/lib.rs`\n\n### Entry 4\n\nFiles: `src/other.rs`\n",
    );
    let all = said(&refusal(&text));
    assert!(all.contains("Traps") && all.contains("Entry 4") && all.contains("two entries"), "{all}");
    let across = good().replace("### Entry 3\n", "### Same\n").replace("### Entry 4\n", "### Same\n");
    assert!(note::parse("app", &across).is_ok());
}

#[test]
fn a_proposed_behaviour_with_no_pinned_by_line_is_refused() {
    for text in [good().replace("Pinned by: none\n", ""), good().replace("Pinned by: none", "Pinned by:")] {
        let all = said(&refusal(&text));
        assert!(all.contains("Entry 5") && all.contains("Pinned by:"), "{all}");
    }
}

#[test]
fn a_coverage_entry_with_no_or_two_read_words_or_with_two_paths_is_refused() {
    for text in [
        good().replace("Read: deeply\n", ""),
        good().replace("Read: deeply\n", "Read: deeply\nRead: skimmed\n"),
    ] {
        let all = said(&refusal(&text));
        assert!(all.contains("src/lib.rs") && all.contains("Read:"), "{all}");
        assert!(all.contains("exactly one"), "{all}");
    }
    let wrong = said(&refusal(&good().replace("Read: deeply\n", "Read: sometimes\n")));
    assert!(wrong.contains("src/lib.rs") && wrong.contains("`sometimes`"), "{wrong}");
    assert!(!wrong.contains("1 lines"), "{wrong}");
    let two = good().replace(
        "### src/lib.rs\n\nFiles: `src/lib.rs`\n",
        "### src/lib.rs\n\nFiles: `src/lib.rs` `src/b.rs`\n",
    );
    let all = said(&refusal(&two));
    assert!(all.contains("Coverage") && all.contains("one path"), "{all}");
    for word in note::READ_WORDS {
        let ok = good().replace("Read: deeply", &format!("Read: {word}"));
        assert!(note::parse("app", &ok).is_ok(), "{word}");
    }
}

#[test]
fn headings_and_lines_inside_a_code_fence_are_text_not_structure() {
    let text = good().replace(
        "### Entry 0\n\nFiles: `src/lib.rs`\n",
        "### Entry 0\n\n```\n## Not a part\n### Not an entry\nFiles: `fenced`\n```\nFiles: `src/lib.rs`\n",
    );
    let n = note::parse("app", &text).unwrap();
    assert_eq!(n.parts[0].entries.len(), 1);
    assert_eq!(n.parts[0].entries[0].files, vec!["src/lib.rs".to_string()]);
    assert!(n.parts[0].entries[0].text.contains("Not an entry"));
}

#[test]
fn the_entries_on_given_files_match_a_file_or_a_folder() {
    let text = good()
        .replace("### Entry 1\n\nFiles: `src/lib.rs`", "### Entry 1\n\nFiles: `src/`")
        .replace("### Entry 2\n\nFiles: `src/lib.rs`", "### Entry 2\n\nFiles: `docs/a.md`");
    let n = note::parse("app", &text).unwrap();
    let on = |f: &str| -> Vec<String> {
        n.entries_on(&[f.to_string()]).into_iter().map(|(p, e)| format!("{p}/{}", e.name)).collect()
    };
    let lib = on("src/lib.rs");
    assert!(lib.contains(&"Main parts and flows/Entry 1".to_string()), "{lib:?}");
    assert!(lib.contains(&"Purpose and users/Entry 0".to_string()), "{lib:?}");
    assert!(!lib.iter().any(|l| l.ends_with("Entry 2")), "{lib:?}");
    assert_eq!(on("docs/a.md"), vec!["Build test and run/Entry 2".to_string()]);
    // A path that only starts with the same letters is not under the folder.
    assert!(on("src2/x.rs").is_empty());
    assert!(n.entries_on(&[]).is_empty());
}

#[test]
fn the_note_section_has_the_no_force_heading_the_entries_on_files_and_the_stale_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.md");
    fs::write(&path, good()).unwrap();
    let v = View {
        repo: "app".into(),
        path: path.clone(),
        commit: "aaa".into(),
        main: "bbb".into(),
        fresh: false,
        changed: false,
        marked: false,
        asked: None,
    };
    let none = knowledge::render_section(std::slice::from_ref(&v), &[], &[]);
    assert!(none.starts_with("## Code knowledge\n\n"), "{none}");
    assert!(none.contains("describes the code"), "{none}");
    assert!(none.contains("gives no instruction and no rule"), "{none}");
    assert!(none.contains("records and the code count"), "{none}");
    assert!(none.contains("`app`") && none.contains("stale"), "{none}");
    assert!(!none.contains("Entry 0"), "{none}");

    let stale = knowledge::Stale {
        repo: "app".into(),
        part: "Traps".into(),
        entry: "Entry 4".into(),
        files: vec!["src/lib.rs".into()],
        cause: "another id on the main branch".into(),
    };
    let files = vec!["src/lib.rs".to_string()];
    let with = knowledge::render_section(
        std::slice::from_ref(&v),
        &files,
        std::slice::from_ref(&stale),
    );
    assert!(with.contains("- Purpose and users: Entry 0"), "{with}");
    assert!(with.contains("- Traps: Entry 4 (src/lib.rs; another id on the main branch)"), "{with}");
    // The same heading and the same line of the note stand in both.
    let head: String = none.lines().take(5).collect::<Vec<_>>().join("\n");
    assert!(with.starts_with(&head), "{with}");
    // A stale entry of another repository is not listed here.
    let other = knowledge::Stale { repo: "other".into(), ..stale };
    assert!(!knowledge::render_section(&[v], &[], &[other]).contains("Entry 4"));
    assert_eq!(knowledge::render_section(&[], &files, &[]), "");
}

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
    let mut f = fs::OpenOptions::new().create(true).append(true).open(&tr).unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn world() -> Fx {
    let fx = Fx::workspace(&["app"]);
    let words = "Make a new space called docs.";
    say(&fx, words);
    let o = sbf(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work one in space docs.";
    say(&fx, words);
    let o = sbf(&fx, &["--space", "docs", "intent", "new", "one", "--quote", words]);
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

fn put(fx: &Fx, d: &serde_json::Value, body: &str) -> Out {
    let draft = PathBuf::from(d["draft"].as_str().unwrap());
    fs::create_dir_all(draft.parent().unwrap()).unwrap();
    fs::write(&draft, body).unwrap();
    let copy = PathBuf::from(d["working_copy"].as_str().unwrap());
    fx.bf_env(
        &copy,
        &[
            "knowledge",
            "put",
            "app",
            "--file",
            draft.to_str().unwrap(),
            "--token",
            d["token"].as_str().unwrap(),
            "--full",
            "--json",
        ],
        "",
        &[],
    )
}

#[test]
fn put_refuses_a_note_without_its_parts_and_writes_nothing_then_takes_a_whole_one() {
    let fx = world();
    let d = directive(&fx);
    let brief = fs::read_to_string(d["brief"].as_str().unwrap()).unwrap();
    assert!(brief.contains("Pinned by:") && brief.contains("Coverage"), "{brief}");
    let file = fx.root.join("factory/spaces/docs/code/app.md");
    for bad in [
        "fine\n".to_string(),
        good().replace("## Traps\n", "## Dangers\n"),
        good().replace("Files: `src/lib.rs`\n", ""),
        good().replace("Pinned by: none\n", ""),
    ] {
        let o = put(&fx, &d, &bad);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("because"), "{}", o.all());
        assert!(!file.exists());
    }
    // The checks of the text run first: a marker is refused as it was before the parse.
    let o = put(&fx, &d, &format!("{}<!-- bf:rule R-1 -->\n", good()));
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("engine block"), "{}", o.all());
    let o = put(&fx, &d, &good());
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(fs::read_to_string(&file).unwrap().contains("### Entry 4"));
}

#[test]
fn the_designers_brief_carries_the_section_with_the_no_force_heading() {
    let fx = world();
    let d = directive(&fx);
    assert_eq!(put(&fx, &d, &good()).code, 0);
    let o = sbf(
        &fx,
        &["--space", "docs", "--intent", "one", "brief", "design", "--role", "designer", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let md = fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap();
    assert!(md.contains("## Code knowledge"), "{md}");
    assert!(md.contains("gives no instruction and no rule"), "{md}");
    assert!(md.contains("records and the code count"), "{md}");
}
