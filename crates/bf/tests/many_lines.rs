//! One message that answers many numbered things, one on each line, some of them entries of the list.

use crate::common::{Fx, Out};
use bf::flow::decide::{decide, Open};
use bf::flowcmd::events::decision_added;
use bf::flowcmd::gather::{append, gather_any, Want};
use bf::statecache::Cx;

/// An intent with these entries on the list, which the human was shown.
fn listed(ids: &[&str]) -> Fx {
    let fx = Fx::light_intent();
    let line = |id: &&str| {
        let of = decision_added(id, true, "Chose the small one.", "Cheaper.", "Revert.", "A day.", "s1");
        ("decision.added".to_string(), of)
    };
    append(&mut Cx::new(&fx.project()), ids.iter().map(line).collect()).unwrap();
    let o = fx.in_harness("", &["next"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

fn word(fx: &Fx, message: &str, options: &[&str]) -> Out {
    let o = fx.human(message);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.bf(&[&["word", "--quote", message], options].concat())
}

const MANY: &str = "D-4 to D-6: A, leave the small size as it is\n\
D-7: Other: you choose\n\
D-8: B, a backup is too much\n\
3: B. Note: should this get heavy at once or later, come back to me with numbers";

const FIVE: [&str; 5] = ["D-4", "D-5", "D-6", "D-7", "D-8"];

/// The entries of the list that are still open.
fn open(fx: &Fx) -> Vec<String> {
    let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
    let list = decide(&g.input()).open_list.into_iter();
    let ids = list.filter_map(|o| match o {
        Open::Entry(id) => Some(id),
        _ => None,
    });
    ids.collect()
}

/// What stays open after `--keep` with these ids on the message. "all" stands for a refusal that records nothing.
fn stays(message: &str, keep: &str, more: &[&str]) -> String {
    let fx = listed(&FIVE);
    let o = word(&fx, message, &[&["--keep", keep], more].concat());
    match o.code {
        0 => {
            let left = open(&fx);
            for id in left.iter().filter(|id| keep.contains(id.as_str()) && !more.contains(&id.as_str())) {
                assert!(o.stdout.contains(&format!("{id} (for")), "{message}: {}", o.all());
            }
            left.join(" ")
        }
        _ => {
            assert_eq!((o.code, open(&fx).len()), (2, 5), "{message}: {}", o.all());
            println!("{message}\n{}", o.all());
            "all".to_string()
        }
    }
}

const ALL: &str = "D-4,D-5,D-6,D-7,D-8";

/// Checks all the rows and tells every one that fails.
fn check(rows: &[(&str, &str)], more: &[&str]) {
    let one = |(message, want): &(&str, &str)| {
        let got = stays(message, ALL, more);
        (got != *want).then(|| format!("{message}\n  wants {want:?}, got {got:?}\n"))
    };
    let wrong: Vec<String> = rows.iter().filter_map(one).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_note_on_another_line_puts_off_no_entry() {
    let rows = [
        (MANY, ""),
        ("D-4 - D-8: A\n3: not this month", ""),
        ("D-4..D-8: A\nQ-3: never", ""),
        ("D-4-D-8: A\n3) later", ""),
        ("D-4 to 8: A\n3. no", ""),
        ("- **D-4** to **D-8**: A\n- **3**: B, no hurry", ""),
        ("D-4: A\nD-5: A\n\nD-6: B\nD-7: A\nD-8: A\nPoint 3: wait with it", ""),
        ("D-4, D-5, D-6: A\nD-7 and D-8: B\n1: no\n2: no\n3: later", ""),
        ("3: B\nif it gets slow later, tell me\nD-4 to D-8: A", ""),
        ("D-4 to D-8: A\n3: B\nNote: if it gets slow later, tell me", ""),
        ("D-4 to D-8: A\n3: B\n  if it gets slow later, tell me", ""),
        ("D-4 to D-6: A\nD-7: A\nD-8: A\n3: B\n4: no\n5: later", ""),
        ("D-4 to D-8: A\n3: B. If these tests get slow, stop and ask me", ""),
        ("D-4 to D-8: A\n3: wait\n4: A\nThat is all, no more questions", ""),
        ("Hello, here are my picks.\nD-4 to D-8: A\nP-9: later, please", ""),
        ("1. D-4 to D-7: A\n2. D-8: A\n14: no", ""),
        ("D-4 to D-8: A\n14: C. I do not like the other two", ""),
        ("D-4 to D-8: A\n14. The invoice can wait. It is not urgent.", ""),
        ("3 B, more of it later\nD-4 to D-8: A", ""),
        ("D-4 to D-8:\nA\n3:\nB, more of it later", ""),
    ];
    check(&rows, &["--seen"]);
    check(&rows[..3], &[]);
}

#[test]
fn a_heading_that_names_nothing_refuses_no_entry() {
    let lines = "D-4 to D-7: A\nD-8: B, Keep D-8\n3: A. Note: show me the numbers later";
    let rows = [
        (format!("Questions answered. Picks:\n{lines}"), ""),
        (format!("My answers to your questions:\n{lines}"), ""),
        (format!("Questions answered, but do not start yet:\n{lines}"), "all"),
        (format!("I still have questions:\n{lines}"), "all"),
        (format!("The page did not load on my old tablet.\n{lines}"), ""),
        (format!("- the invoice: don't send it\n{lines}"), ""),
        (format!("Read this first.\n{lines}"), "all"),
        (format!("Hold on.\n{lines}"), "all"),
        (format!("Answer my questions first:\n{lines}"), "all"),
        (format!("I have not decided.\n{lines}"), "all"),
        (format!("I am not happy with the list.\n{lines}"), "all"),
        (format!("No.\n{lines}"), "all"),
        (format!("No to D-5, sorry.\n{lines}"), "D-5"),
    ];
    let rows: Vec<(&str, &str)> = rows.iter().map(|(m, want)| (m.as_str(), *want)).collect();
    check(&rows, &["--seen"]);
}

#[test]
fn not_knowing_is_no_refusal_only_where_the_line_hands_the_decision_over() {
    let rows = [
        ("D-4 to D-6: A\nD-7: Other: no clue what this is, you decide\nD-8: B\n3: later", ""),
        ("D-4 to D-6: A\nD-7: I don\u{2019}t know. Your call\nD-8: B", ""),
        ("D-4 to D-6: A\nD-7: not sure so up to you\nD-8: B", ""),
        ("D-4 to D-6: A\nD-7: keine Ahnung, entscheide selbst\nD-8: B", ""),
        ("D-4 to D-6: A\nD-7:\nno opinion, your choice\nD-8: B", ""),
        // A no of another kind stays one.
        ("D-4 to D-6: A\nD-7: no, choose another one yourself, you decide\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: no idea, but not this one, you decide\nD-8: B", "D-7"),
        // Not knowing alone, and a handing over that is none.
        ("D-4 to D-6: A\nD-7: no clue what this is\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: not sure it is up to you\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: not sure, is it your call?\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: no idea, ask me again if you decide it\nD-8: B", "D-7"),
        // It stands on another line.
        ("D-4 to D-6: A\nD-7: no clue what this is\nD-8: you decide", "D-7"),
        ("D-4 to D-6: A\nD-7: no clue what this is\nD-8: B\nThe rest is up to you", "D-7"),
    ];
    check(&rows, &["--seen"]);
    assert_eq!(stays("D-7: no clue what this is, you decide", "D-7", &[]), "D-4 D-5 D-6 D-8");
    assert_eq!(stays("D-7: no clue what this is", "D-7", &[]), "all");
}

#[test]
fn a_last_line_hands_over_what_no_line_answers_only_when_it_says_so() {
    let message = "D-4: A\nD-5: B\n3: later\nThe rest is up to you";
    for more in [&["--seen"][..], &[]] {
        assert_eq!(stays(message, ALL, more), "");
    }
    assert_eq!(stays(message, "D-4,D-5", &["--seen"]), "");
    assert_eq!(stays("D-4: A\nD-5: B\n3: later\nUp to you", ALL, &["--seen"]), "all");
    assert_eq!(stays("D-4: A\nD-5: B\nThe rest is not up to you", ALL, &["--seen"]), "all");
    assert_eq!(stays("D-4: A\nD-5: B\nThe rest is up to you?", ALL, &["--seen"]), "all");
    let o = word(&listed(&FIVE), message, &["--keep", ALL, "--seen", "--json"]);
    let said: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(said["handed"], serde_json::json!(["D-6", "D-7", "D-8"]));
    let o = word(&listed(&FIVE), message, &["--keep", ALL]);
    assert!(o.stdout.contains("left the decision to you: the decisions D-6, D-7, D-8."), "{}", o.all());
}

/// What stays open after `--seen` alone.
fn seen(message: &str) -> String {
    let fx = listed(&FIVE);
    let o = word(&fx, message, &["--seen"]);
    match o.code {
        0 => open(&fx).join(" "),
        _ => "all".to_string(),
    }
}

#[test]
fn the_list_as_seen_is_read_by_the_lines_of_its_entries() {
    let rows = [
        (MANY, ""),
        ("D-4 to D-6: A\nD-7: not now\nD-8: B\n3: later", "D-7"),
        ("I have seen the list.\nD-7: not now\n3: later", "D-7"),
        ("I have seen the list.\n3: later", "all"),
        ("D-7: not now\n3: A", "all"),
        ("D-4 to D-8: no\n3: A", "all"),
        ("D-4 to D-7: A\n3: later", "all"),
        ("D-4 to D-8: A\n3: B\nThe list can wait", "all"),
        ("I have not seen the list.\nD-4 to D-8: A", "all"),
        ("D-4 to D-6: A\nD-7: no idea, you decide\nD-8: B\n3: later", ""),
    ];
    for (message, want) in rows {
        assert_eq!(seen(message), want, "{message}");
    }
}

#[test]
fn a_no_leaves_out_the_ids_of_its_line() {
    let rows = [
        ("D-4 to D-6: A\nD-7: no, use the other one\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: B\nD-8: not now", "D-8"),
        ("D-4 to D-6: A, but not D-5\nD-7: B\nD-8: B", "D-5"),
        ("D-4 to D-6: A, except D-5\nD-7: B\nD-8: B", "D-5"),
        ("D-4 to D-6: no\nD-7: B\nD-8: B", "D-4 D-5 D-6"),
        ("D-4 to D-6: A\n5: no\nD-7: B\nD-8: B", "D-5"),
        ("D-4 to D-6: A\nD5: no\nD-7: B\nD-8: B", "D-5"),
        ("D-4 yes, D-5 no\nD-6 to D-8 yes", "D-5"),
        ("D-4 to D-6: A\nD-7: B\nD-8: not now\nThe rest is up to you", "D-8"),
        ("D-4 to D-6: A\nD-7: B\nD-8: is that the small one?", "D-8"),
        ("D-4 to D-6: A\nD-7: your call, but only after Friday\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: skip this one\nD-8: skip for now", "D-7 D-8"),
        ("- [x] D-4\n- [x] D-5\n- [ ] D-6\n- [x] D-7\n- [x] D-8", "D-6"),
        ("D-4 \u{2705}\nD-5 \u{2705}\nD-6 \u{274c}\nD-7 \u{2705}\nD-8 \u{2705}", "D-6"),
        ("D-4 to D-6: A\nD-7: two notes:\n1. short\n2. not in blue\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7 and D-8: neither\n3: A", "D-7 D-8"),
        ("D-4 to D-6: A, but not D-5 because it is slow\nD-7: A\nD-8: B", "D-5"),
        ("D-4: A\nD-5: A\nNot now:\nD-6\nD-7\nD-8", "D-6 D-7 D-8"),
        ("Keep:\nD-4\nD-5\nD-6\nSkip:\nD-7\nD-8", "D-7 D-8"),
        ("Postponed:\nD-4\nD-5\nKeep:\nD-6\nD-7\nD-8", "D-4 D-5"),
        ("D-4 to D-6: A\nD-7: skip it\nD-8: B. Leave open", "D-7 D-8"),
        ("D-4 to D-8: A\nExcept D-6", "D-6"),
        ("D-4 to D-8: A\n3: not now, and the same goes for D-6", "D-6"),
        ("D-4 to D-6: A\nD-7: not before D-8\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: A, no to D-8\nD-8: B", "D-7 D-8"),
        ("D-4 to D-6: A\nD-7: B\nNo, wait, leave it open\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: B. Hm, no\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: redo all of it\nD-8: B", "D-7"),
        ("D-4 to D-6: A\nD-7: no\nD-8: same", "D-7 D-8"),
        ("D-4 to D-6: A\nD-7: no\nD-8 too", "D-7 D-8"),
        ("D-4 to D-6: A\n3: not now\nD-7: B\nD-8: same as 3", "D-8"),
        ("D-4 to D-6:\nA\nD-7:\nno\nD-8:\nA", "D-7"),
        ("D-4 to D-6:\nA\nD-7:\nA\nD-8:\nnot now", "D-8"),
        ("Keep: D-4, D-5, D-6\nLater: D-7, D-8", "D-7 D-8"),
        ("D-4: A\nD-5\nD-6: no\nD-7: B\nD-8: B", "D-5 D-6"),
        ("D-4: A\nD-5: A\nNo to D-6 and D-7.\nD-8: B", "D-6 D-7"),
    ];
    check(&rows, &["--seen"]);
}

#[test]
fn a_no_to_all_of_it_records_nothing() {
    let lines = "D-4 to D-6: A\nD-7: B\nD-8: B";
    let rows = [
        format!("{lines}\nActually, leave all of these for later"),
        format!("{lines}\n3: B\nActually, leave all of these for later"),
        format!("{lines}\n3: B\nActually, not yet"),
        format!("{lines}\n3: B\n  Actually, leave all of these for later"),
        format!("{lines}\n3: B. Actually, leave all of these for later"),
        format!("{lines}\n3: B. Actually, no, not yet"),
        format!("{lines}. Actually, not yet"),
        format!("{lines}\n3: B, and the rest can wait"),
        format!("{lines}\n3: B. I take back my yes"),
        format!("{lines}\n3: hold everything until Monday"),
        format!("{lines}\n3. Not before the call, please"),
        format!("{lines}\n3. I need the numbers first, please wait"),
        format!("{lines}\n3. No to any of it"),
        format!("{lines}\n14. Wait until I called you"),
        format!("{lines}\n14. This is a draft, not an answer"),
        format!("{lines}\n6. Cancel that."),
        "1. D-4 to D-7 yes\n2. D-8 yes\n3. No.".to_string(),
        format!("{lines}\nIs that what you mean?"),
        format!("{lines}\n3: hold on, I was wrong above"),
        format!("{lines}\nPostpone it"),
        format!("{lines}. Skip it, that is for all of them"),
        format!("{lines}\n9: the last two not yet"),
        format!("{lines}\n\nNot today though"),
        format!("Not today:\n{lines}"),
        format!("I am not sure yet.\n{lines}"),
        "D-4: A\nD-5: A\nNot now\nD-6\nD-7\nD-8".to_string(),
        "D-4 to D-8: no\n3: A".to_string(),
        "D-4 to D-8\n3: later".to_string(),
        "D-4 to D-8: A. More of it later".to_string(),
        "No".to_string(),
    ];
    let rows: Vec<(&str, &str)> = rows.iter().map(|m| (m.as_str(), "all")).collect();
    check(&rows, &["--seen"]);
    check(&rows[..4], &[]);
}

#[test]
fn what_the_command_does_not_name_closes_only_with_the_list_and_without_a_no() {
    // The command leaves the no out itself.
    let message = "D-4: A\nD-5: no\nD-6: A\nD-7: A\nD-8: A";
    assert_eq!(stays(message, "D-4,D-6,D-7,D-8", &[]), "D-5");
    assert_eq!(stays(message, "D-4,D-6,D-7,D-8", &["--seen"]), "D-5");
    // An entry that no line names is not closed beside the named ones.
    assert_eq!(stays("D-4: A\n3: later", "D-4", &["--seen"]), "all");
    assert_eq!(stays("D-4: A\n3: later", "D-4,D-5", &[]), "all");
    assert_eq!(stays("A for the first\n3: later", "D-4", &[]), "all");
}

#[test]
fn a_redo_needs_no_word_of_approval_for_the_other_lines() {
    // What waits for a redo is asked for, and is no open entry any more.
    let message = "D-4 to D-6: A\nD-7: redo it with less text\nD-8: B\n3: later";
    assert_eq!(stays(message, "D-4,D-5,D-6,D-8", &["--redo", "D-7"]), "");
    let message = "D-4 to D-6: A\nD-7: redo it\nD-8: not that one either\n3: later";
    assert_eq!(stays(message, "D-4,D-5,D-6,D-8", &["--redo", "D-7"]), "D-8");
}

#[test]
fn a_message_of_one_line_is_read_as_a_whole() {
    assert_eq!(stays("D-4 is fine, D-5 not", "D-4,D-5", &[]), "all");
    assert_eq!(stays("Keep D-4 to D-6", "D-4,D-5,D-6", &[]), "D-7 D-8");
}

#[test]
fn the_answer_says_in_one_line_what_was_left_and_why() {
    let fx = listed(&FIVE);
    let message = "D-4 to D-6: A\nD-7: not now\nD-8: redo it";
    let o = word(&fx, message, &["--keep", ALL, "--seen", "--json"]);
    let said: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    let left = serde_json::json!([{"id": "D-7", "word": "not"}, {"id": "D-8", "word": "redo"}]);
    assert_eq!(said["left"], left);
    let fx = listed(&FIVE);
    let o = word(&fx, message, &["--keep", ALL, "--seen"]);
    let lines: Vec<&str> = o.stdout.lines().filter(|l| l.contains("D-7 (")).collect();
    assert_eq!(lines.len(), 1, "{}", o.all());
    assert!(lines[0].contains("\"not\"") && lines[0].contains("D-8 (") && lines[0].contains("\"redo\""));
    assert!(o.stdout.contains("Kept the decisions D-4, D-5, D-6."), "{}", o.all());
}

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";

fn write(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("design.md"), text).unwrap();
}

/// An intent with the gate plan open and shown.
fn at_a_gate() -> Fx {
    let fx = Fx::light_intent();
    write(&fx, DESIGN);
    let p = fx.project();
    bf::flowcmd::gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    bf::run::page_set(&p, "gate-plan", "https://example.com/pages/x").unwrap();
    fx
}

#[test]
fn a_gate_is_held_to_the_whole_message() {
    let o = word(&at_a_gate(), "I approve the plan.\n3: B, more of that later", &["--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_change_of_a_promise_is_not_handed_over() {
    let fx = at_a_gate();
    assert_eq!(word(&fx, "I approve the plan.", &["--gate", "plan"]).code, 0);
    write(&fx, &format!("{DESIGN}- N-2 | promise | It works offline.\n- N-3 | promise | It prints.\n"));
    fx.in_harness("", &["next"]);
    let o = word(&fx, "N-2: A\nN-3: no idea, you decide", &["--change", "N-2,N-3"]);
    assert!(o.stdout.contains("Approved the changes N-2."), "{}", o.all());
    let o = word(&at_a_gate(), "I approve the plan.\nThe colour: no idea, you decide", &["--gate", "plan"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn a_change_by_id_is_read_line_by_line_too() {
    let fx = at_a_gate();
    let o = word(&fx, "I approve the plan.", &["--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    write(&fx, &format!("{DESIGN}- N-2 | promise | It works offline.\n- N-3 | promise | It prints.\n"));
    fx.in_harness("", &["next"]);
    let message = "N-2: A\nN-3: not needed\n7: B, more of that later";
    let o = word(&fx, message, &["--change", "N-2,N-3"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Approved the changes N-2."), "{}", o.all());
    let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
    let ids: Vec<String> = decide(&g.input()).open_changes.iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids, ["N-3"]);
}

#[test]
fn a_change_beside_a_redo_needs_a_word_of_approval() {
    for (message, code) in [("N-2: A\nN-3: redo it", 2), ("N-2: approved\nN-3: redo it", 0)] {
        let fx = at_a_gate();
        assert_eq!(word(&fx, "I approve the plan.", &["--gate", "plan"]).code, 0);
        write(&fx, &format!("{DESIGN}- N-2 | promise | It works offline.\n- N-3 | promise | It prints.\n"));
        fx.in_harness("", &["next"]);
        let o = word(&fx, message, &["--change", "N-2", "--redo", "N-3"]);
        assert_eq!(o.code, code, "{message}: {}", o.all());
    }
}

#[test]
fn a_message_above_its_answers_and_one_as_a_whole_can_be_no_yes() {
    for (message, left) in [
        ("D-4: yes\nD-5: not sure, show me the numbers and you decide.", "D-5 D-6 D-7 D-8"),
        ("Don't act on this message.\nD-4: yes\nD-5: yes", "all"),
        ("Do not start before Friday.\nD-4: yes\nD-5: yes", "all"),
        ("This is not my final word.\nD-4: yes\nD-5: yes", "all"),
        ("D-4: yes\nD-5: yes\n3. The whole message is not final.", "all"),
    ] {
        assert_eq!(stays(message, "D-4,D-5", &[]), left, "{message}");
    }
}

#[test]
fn the_lines_that_count_for_no_entry_are_told_word_for_word() {
    for line in [
        "3: wait, I want to sleep on it",
        "3: do not do it yet",
        "3. The decision is not final before Monday.",
        "3. My partner has not agreed yet.",
    ] {
        let fx = listed(&FIVE);
        let o = word(&fx, &format!("D-4: yes\nD-5: yes\n{line}"), &["--keep", "D-4,D-5"]);
        assert_eq!(open(&fx), ["D-6", "D-7", "D-8"], "{}", o.all());
        let told = format!(
            "These lines were not counted for any entry. If one of them takes an answer back or asks to wait, undo it now and ask.\n{line}\n"
        );
        assert!(o.stdout.contains(&told), "{}", o.all());
        assert!(o.stdout.contains("--redo D-4,D-5`"), "{}", o.all());
        assert!(o.stdout.contains("ask the human only if one of these lines"), "{}", o.all());
        assert!(o.stdout.contains("go on without a question"), "{}", o.all());
    }
    // Every line counted: nothing to tell.
    let o = word(&listed(&FIVE), "I saw the list.\nD-4 to D-7: yes\nD-8: no", &["--keep", ALL, "--seen"]);
    assert!(!o.stdout.contains("not counted"), "{}", o.all());
    // The words stand as they were written, a range too.
    let message = "Hello  there.\nD-4: yes\n  Q-4 to Q-6: later";
    let o = word(&listed(&FIVE), message, &["--keep", "D-4", "--json"]);
    let said: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(said["uncounted"], serde_json::json!(["Hello  there.", "  Q-4 to Q-6: later"]));
}

#[test]
fn the_named_command_takes_an_answer_back() {
    let fx = listed(&FIVE);
    let message = "D-4: yes\nD-5: yes\n3: wait";
    assert_eq!(word(&fx, message, &["--keep", "D-4,D-5"]).code, 0);
    assert_eq!(fx.bf(&["word", "--quote", message, "--redo", "D-4"]).code, 2);
    let o = word(&fx, "Wait with D-4.", &["--redo", "D-4"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(fx.bf(&["decision", "redone", "D-4"]).code, 0);
    assert_eq!(open(&fx), ["D-4", "D-6", "D-7", "D-8"]);
}

#[test]
fn the_record_holds_the_whole_message_with_its_question() {
    let fx = listed(&FIVE);
    let message = "D-4: yes\nD-5: yes\n3: which colour is it?";
    let o = word(&fx, message, &["--keep", "D-4,D-5"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let log = bf::events::load_log(&fx.project()).unwrap().events;
    let line = log.iter().rfind(|e| e["kind"] == "word.recorded").unwrap();
    assert_eq!(line["quote"], message);
    assert_eq!(open(&fx), ["D-6", "D-7", "D-8"]);
}
