//! "I have seen the list." closes what the human could read: what a list of their session showed, or one of another session in
//! which they had typed before it, or the page of a gate. What only a session without them listed stays open.

use crate::common::Out;
use crate::light_final::{designed, open_final, verify};
use crate::rule_files::{rules, Rules};
use crate::shared_ids::{arrives, prints, shows};
use bf::flow::decide::Open;
use bf::flowcmd::gather::{append, gather_any, Want};
use bf::statecache::Cx;
use serde_json::{json, Value};

const SEEN: &str = "I have seen the list.";

fn decides(r: &Rules, what: &str) {
    r.fx.must(&["decision", "add", "--important", "--what", what, "--why", "w", "--undo", "u", "--redo-cost", "c"]);
}

/// An intent with one entry of each kind: a decision, an edit of the policy and a proposed rule. No record has their ids.
fn with_entries() -> Rules {
    let r = rules();
    r.starts();
    decides(&r, "Chose blue.");
    r.write("factory/policy.md", "# Policy\n\nAsk first.\n");
    r.fx.must(&["next"]);
    r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "x"]);
    r
}

/// The ids of the entries that are open, by their kind.
fn open(r: &Rules) -> Vec<String> {
    let rows = r.list().into_iter();
    let ids = rows.filter_map(|e| e["id"].as_str().map(str::to_string));
    let mut ids: Vec<String> = ids.filter(|id| ["D-", "P-", "RP-"].iter().any(|k| id.starts_with(k))).collect();
    ids.sort();
    ids
}

fn lines(r: &Rules, kind: &str) -> Vec<Value> {
    r.fx.intent_log_lines().into_iter().filter(|l| l["kind"] == kind).collect()
}

fn took(o: &Out) {
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_list_that_only_a_session_without_the_human_printed_is_not_seen() {
    for (message, counts) in [
        (Some("Show me what is open."), true),
        (None, false),
        (Some("<task-notification>\n<status>completed</status>\n</task-notification>"), false),
    ] {
        let r = with_entries();
        let all = open(&r);
        assert_eq!(all.len(), 3, "{all:?}");
        if let Some(text) = message {
            arrives(&r, "another", text);
        }
        prints(&r, "another");
        let o = r.word(SEEN, &["--seen"]);
        assert_eq!(open(&r), if counts { Vec::new() } else { all }, "{message:?}: {}", o.all());
        if counts {
            took(&o);
            continue;
        }
        assert_eq!(o.code, 2, "{message:?}: {}", o.all());
        assert!(o.all().contains("no list that the human read") && o.all().contains("`bf next`"), "{}", o.all());
        assert!(lines(&r, "word.recorded").is_empty());
        // The step that is printed works, although the log has a line on each of them already.
        shows(&r);
        took(&r.word(SEEN, &["--seen"]));
        assert!(open(&r).is_empty());
    }
}

/// The brief of a script reads as typed, and the transcript does not show that the human typed it. The engine takes no word from
/// such a message, and a list behind it was read by nobody.
#[test]
fn a_list_behind_a_brief_that_only_reads_as_typed_is_not_seen() {
    for row in [Some(json!({"version": "9.9.9"})), Some(json!({"version": "9.9.9", "promptSource": "sdk"})), None] {
        let r = with_entries();
        briefed(&r, "another", row.as_ref());
        for _ in 0..2 {
            prints(&r, "another");
            assert_eq!(lines(&r, "list.shown").len(), 1, "one line is enough");
        }
        let all = open(&r);
        let o = r.word(SEEN, &["--seen"]);
        assert_eq!((o.code, open(&r)), (2, all), "{row:?}: {}", o.all());
        shows(&r);
        took(&r.word(SEEN, &["--seen"]));
        assert!(open(&r).is_empty());
    }
}

/// A session gets its first message from a script, with this row in its transcript or with no transcript at all.
fn briefed(r: &Rules, session: &str, row: Option<&Value>) {
    let text = "Build the table, and say when it is done.";
    let payload = json!({"session_id": session, "cwd": r.fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text});
    let o = r.fx.bf_env_unrecorded(&r.fx.root, &["human-turn"], &payload.to_string(), &[]);
    took(&o);
    if let Some(row) = row {
        let mut row = row.clone();
        row["type"] = json!("user");
        row["message"] = json!({"role": "user", "content": text});
        let dir = r.fx.transcript_root().join("briefs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{session}.jsonl")), format!("{row}\n")).unwrap();
    }
}

/// Words that name no entry keep it only when the human could read it. One that they name is theirs.
#[test]
fn a_keep_that_names_no_entry_takes_what_was_read() {
    for words in ["I have seen the list.", "Yes.", "Keep it.", "Keep them all."] {
        for (way, counts) in [("nobody", false), ("typed", true), ("older", true)] {
            let r = rules();
            r.starts();
            decides(&r, "Chose blue.");
            if way == "typed" {
                arrives(&r, "another", "Show me what is open.");
            }
            match way {
                // The line of an engine up to 0.1.11, which writes none when the human's own session prints it after that.
                "older" => {
                    let line = json!({"changes": [], "entries": ["D-1"], "unsealed": [], "session": "another"});
                    append(&mut Cx::new(&r.fx.project()), vec![("list.shown".to_string(), line)]).unwrap();
                }
                _ => prints(&r, "another"),
            }
            let o = r.word(words, &["--keep", "D-1"]);
            assert_eq!(o.code, if counts { 0 } else { 2 }, "{words} {way}: {}", o.all());
            if !counts {
                assert!(o.stderr.contains("no list that the human read"), "{}", o.all());
                took(&r.word("Keep D-1.", &["--keep", "D-1"]));
            }
            assert!(!open(&r).contains(&"D-1".to_string()), "{words} {way}");
        }
    }
}

/// A range keeps what was read. What was not is kept only by its own id, because other words can take one out of the range.
#[test]
fn a_keep_of_a_range_takes_no_entry_in_it_that_was_not_read() {
    let all = &["--keep", "D-1,D-2,D-3,D-4"];
    let with_four = || {
        let r = rules();
        r.starts();
        for n in 1..=4 {
            decides(&r, &format!("Chose the colour {n}."));
        }
        r
    };
    let left = |r: &Rules| open(r).iter().filter(|id| id.starts_with("D-")).count();
    for words in [
        "Keep D-1 to D-4.",
        "Keep D-1 to D-4 except D-2.",
        "Keep D-1 to D-4 without D-2.",
        "I prefer D-1 to D-4. Keep D-1.",
        "Keep D-1.\nThe rest is up to you.",
    ] {
        for is_listed in [true, false] {
            let r = with_four();
            if is_listed {
                prints(&r, "another");
            }
            let o = r.word(words, all);
            assert_eq!((o.code, left(&r)), (2, 4), "{words}: {}", o.all());
        }
    }
    let r = with_four();
    let o = r.word("Keep D-1 to D-4.", all);
    assert!(o.stderr.contains("do not name each of them by its id"), "{}", o.all());
    took(&r.word("Keep D-1, D-2, D-3 and D-4.", all));
    assert_eq!(left(&r), 0);
    let r = with_four();
    shows(&r);
    took(&r.word("Keep D-1 to D-4.", all));
    assert_eq!(left(&r), 0);
}

/// The line in the log says what stays open, so an engine that knows nothing of this rule reads the same.
#[test]
fn what_was_read_is_closed_and_the_rest_is_named_and_stays() {
    let r = rules();
    r.starts();
    decides(&r, "Chose blue.");
    shows(&r);
    decides(&r, "Chose a table.");
    prints(&r, "another");
    let o = r.word(SEEN, &["--seen"]);
    took(&o);
    assert!(o.stdout.contains("Still open: the decision D-2. No list that the human read"), "{}", o.all());
    assert_eq!(open(&r), ["D-2"]);
    let word = lines(&r, "word.recorded").pop().unwrap();
    assert_eq!(word["acts"], json!([{"act": "seen"}, {"act": "leave_open", "entries": ["D-2"]}]));
    shows(&r);
    took(&r.word("Now I have seen the list.", &["--seen"]));
    assert!(open(&r).is_empty());
}

/// An entry that is redone is another one: a list from before says nothing of it.
#[test]
fn a_list_that_was_read_before_an_entry_was_redone_does_not_count_for_it() {
    let r = rules();
    r.starts();
    decides(&r, "Chose blue.");
    shows(&r);
    took(&r.word("Redo D-1.", &["--redo", "D-1"]));
    r.fx.must(&["decision", "redone", "D-1"]);
    prints(&r, "another");
    let o = r.word(SEEN, &["--seen"]);
    assert!(o.stdout.contains("Still open: the decision D-1."), "{}", o.all());
    assert_eq!(open(&r), ["D-1"]);
    shows(&r);
    took(&r.word("Now I have seen the list.", &["--seen"]));
    assert!(open(&r).is_empty());
}

/// A list writes an entry down again only while nobody read it, and once for each session.
#[test]
fn a_list_writes_no_line_for_what_was_read() {
    let r = rules();
    r.starts();
    decides(&r, "Chose blue.");
    let count = || lines(&r, "list.shown").len();
    for _ in 0..2 {
        prints(&r, "another");
        assert_eq!(count(), 1);
    }
    for _ in 0..2 {
        shows(&r);
        assert_eq!(count(), 2);
    }
    prints(&r, "another");
    prints(&r, "third");
    assert_eq!(count(), 2);
}

/// Beside a yes to a final gate the entry stays open too, and the gate counts all the same.
#[test]
fn a_yes_to_a_final_gate_beside_it_counts_and_closes_no_unread_entry() {
    let r = Rules { fx: designed() };
    let p = r.fx.project();
    verify(&r.fx, &p, &[]);
    open_final(&p, &[]);
    decides(&r, "Chose blue.");
    shows(&r);
    decides(&r, "Chose a table.");
    prints(&r, "another");
    let o = r.word("I have seen the list. Yes, it is done.", &["--gate", "done", "--seen"]);
    took(&o);
    assert!(o.stdout.contains("Still open: the decision D-3."), "{}", o.all());
    let standing = bf::flow::decide::decide(&gather_any(&mut Cx::new(&p), Want::default()).unwrap().input());
    assert!(standing.gates.iter().any(|g| g.name == "done" && g.approved), "{}", o.all());
    assert_eq!(standing.open_list, [Open::Entry("D-3".into())]);
}
