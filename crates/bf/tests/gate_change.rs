//! A yes to a gate that also asks for a change to its page approves nothing, and a plain yes is taken. The table is in
//! `fixtures/gate_change.txt`.

use crate::common::*;
use crate::light_final::{designed, open_final, verify};
use serde_json::{json, Value};
use std::fs;

const TABLE: &str = include_str!("fixtures/gate_change.txt");

/// Each message that the table marks with one of these letters, and whether it approves.
fn rows(marks: &str) -> Vec<(bool, String)> {
    let lines = TABLE.lines().filter(|l| !l.starts_with('#'));
    let of = |l: &str| {
        let (yes, message) = l.split_once('|').unwrap();
        (["y", "l"].contains(&yes), message.replace("\\n", "\n"))
    };
    lines.filter(|l| marks.contains(&l[..1])).map(of).collect()
}

fn design() -> Fx {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
    opens(&fx);
    fx
}

fn opens(fx: &Fx) {
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
}

fn row(fx: &Fx, gate: &str) -> Value {
    let all = fx.must(&["gate", "list", "--json"]).json();
    let mut rows = all["items"].as_array().unwrap().iter();
    rows.rfind(|g| g["name"] == gate).unwrap().clone()
}

fn is_approved(fx: &Fx, gate: &str) -> bool {
    row(fx, gate)["approved"] == true
}

/// What the message does, quoted whole.
fn takes(fx: &Fx, gate: &str, message: &str) -> Out {
    assert_eq!(fx.human(message).code, 0);
    fx.bf(&["word", "--gate", gate, "--quote", message])
}

/// How many parts the table has. Each has a project of its own, because a log that grows makes every command slower.
const PARTS: usize = 16;

/// Every row of one part, each on an open design gate.
fn part(part: usize) {
    let fx = design();
    let mut wrong = Vec::new();
    for (yes, message) in rows("nylr").into_iter().skip(part).step_by(PARTS) {
        let o = takes(&fx, "plan", &message);
        if (o.code == 0) != yes {
            wrong.push(format!("{message}\n    {}", o.all().lines().take(3).collect::<Vec<_>>().join(" ")));
        }
        if o.code == 0 {
            opens(&fx);
        }
    }
    assert!(wrong.is_empty(), "{} rows:\n{}", wrong.len(), wrong.join("\n"));
}

macro_rules! parts {
    ($($name:ident $n:literal)*) => {
        mod a_design_gate_takes_a_plain_yes_and_none_that_asks_for_a_change {
            $(#[test]
            fn $name() {
                super::part($n);
            })*
            #[test]
            fn every_part_has_a_test() {
                assert_eq!([$($n),*], std::array::from_fn::<usize, { super::PARTS }, _>(|i| i));
            }
        }
    };
}

parts! { p0 0 p1 1 p2 2 p3 3 p4 4 p5 5 p6 6 p7 7 p8 8 p9 9 p10 10 p11 11 p12 12 p13 13 p14 14 p15 15 }

#[test]
fn a_final_gate_takes_no_yes_that_asks_for_a_change() {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    open_final(&p, &[]);
    for (_, message) in &rows("n") {
        let o = takes(&fx, "done", message);
        assert_eq!(o.code, 2, "{message}: {}", o.all());
        assert!(!is_approved(&fx, "done"), "{message}");
    }
    let o = takes(&fx, "done", "I approve. Do not change anything.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(is_approved(&fx, "done"));
}

/// No part of the message approves, and the command that only approves says no too.
#[test]
fn no_quote_from_a_message_that_asks_for_a_change_approves() {
    let mut fx = design();
    for (i, (_, message)) in rows("n").iter().enumerate() {
        // A new project now and then, because a log that grows makes every command slower.
        if i % 20 == 19 {
            assert!(!is_approved(&fx, "plan"));
            fx = design();
        }
        assert_eq!(fx.human(message).code, 0);
        for quote in message.split(['.', ',', ':', '\n']).map(str::trim).filter(|q| !q.is_empty()) {
            for command in [&["word", "--gate", "plan"][..], &["gate", "approve", "plan"]] {
                let o = fx.bf(&[command, &["--quote", quote]].concat());
                assert_eq!(o.code, 2, "{message} / {quote}: {}", o.all());
            }
        }
    }
    assert!(!is_approved(&fx, "plan"));
}

/// The refusal names the words, and the message is recorded as a no. The gate waits for the change and not for the human, and the
/// next round takes a new yes.
#[test]
fn the_refusal_names_the_words_and_the_next_round_takes_a_new_yes() {
    let fx = design();
    let message = "Yes, but please change the line of show.";
    let o = takes(&fx, "plan", message);
    assert_eq!(o.code, 2);
    assert_four_parts(&o.stderr);
    for words in ["\"but please change the line of show\"", "asks for a change", "is not approved", "recorded as a no", "needs a new yes", "Approve it as it is."] {
        assert!(o.stderr.contains(words), "{words}: {}", o.stderr);
    }
    let said = bf::events::load_log(&fx.project()).unwrap().events;
    assert!(said.iter().any(|e| e["kind"] == "human.turn" && e["text"] == message));
    let words: Vec<_> = said.iter().filter(|e| e["kind"] == "word.recorded").collect();
    assert_eq!(words.len(), 1);
    assert_eq!(words[0]["acts"], json!([{"act": "turn_down", "gate": "plan", "why": "change"}]));
    assert_eq!(words[0]["quote"], message);
    assert_eq!(row(&fx, "plan")["state"], "turned_down");
    assert!(!fx.must(&["waiting"]).stdout.contains("plan"));
    assert!(fx.must(&["gate", "list"]).stdout.contains("asked for a change"));
    // The new page says that it is not approved yet.
    let opened = fx.must(&["gate", "open", "plan", "--kind", "design", "--json"]).json();
    let page = fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap();
    assert!(page.contains("Not approved yet"), "{page}");
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    assert_eq!(row(&fx, "plan")["round"], 2);
    assert_eq!(takes(&fx, "plan", "Yes.").code, 0);
    assert!(is_approved(&fx, "plan"));
}

/// A yes that was typed before the no is worth nothing, whenever it is recorded. One that was typed after it counts.
#[test]
fn a_yes_from_before_the_no_approves_nothing() {
    let fx = design();
    for older in ["Yes, I like it.", "Approved."] {
        fx.human(older);
    }
    assert_eq!(takes(&fx, "plan", "Yes, but redo N-1.").code, 2);
    for older in ["Yes, I like it.", "Approved."] {
        for command in [&["word", "--gate", "plan"][..], &["gate", "approve", "plan"]] {
            let o = fx.bf(&[command, &["--quote", older]].concat());
            assert_eq!(o.code, 2, "{older}: {}", o.all());
        }
    }
    assert!(!is_approved(&fx, "plan"));
    assert_eq!(takes(&fx, "plan", "Approve it as it is.").code, 0);
    assert!(is_approved(&fx, "plan"));
}

/// What the same message says of the list is recorded beside the no.
#[test]
fn the_no_goes_with_the_other_answers_of_its_message() {
    let fx = design();
    let add = ["decision", "add", "--important", "--what", "Tabs.", "--why", "Short.", "--undo", "Spaces.", "--redo-cost", "An hour."];
    fx.must(&add);
    opens(&fx);
    let message = "Keep D-1. Yes, but rename the button.";
    fx.human(message);
    let o = fx.bf(&["word", "--gate", "plan", "--keep", "D-1", "--quote", message]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!fx.must(&["waiting"]).stdout.contains("D-1"));
    assert_eq!(row(&fx, "plan")["state"], "turned_down");
}

/// A message that a command would cut in two is no half a yes: what the human did not say is not recorded as theirs.
#[test]
fn a_part_that_the_message_does_not_name_is_not_left_out() {
    let fx = design();
    fx.human("Yes.");
    for flag in ["--except", "--redo"] {
        let o = fx.bf(&["word", "--gate", "plan", "--quote", "Yes.", flag, "N-1"]);
        assert_eq!(o.code, 2, "{}", o.all());
    }
    assert_eq!(row(&fx, "plan")["state"], "waiting_word");
    assert_eq!(fx.bf(&["word", "--gate", "plan", "--quote", "Yes."]).code, 0);
}

/// A yes that is held back by a word of refusal, put as a question or recorded with a wrong id is a no as well: an older yes counts
/// no more, and the refusal says that a new one is needed.
#[test]
fn a_yes_held_back_in_any_way_is_recorded_as_a_no() {
    for (message, flags) in [
        ("Yes, but the date is wrong.", &[][..]),
        ("Yes, but not the footer.", &[]),
        ("Yes, player two has 2, not 3.", &[]),
        ("Yes, could you change the title?", &[]),
        ("OK, but is that all?", &[]),
        ("Yes, but redo N-1.", &["--redo", "N-1"]),
        ("Yes, but redo N-1.", &["--redo", "N-9"]),
        ("Yes, but rename the button.", &["--keep", "D-9"]),
        ("Yes, but rename the button.", &["--change", "N-1"]),
        ("Yes, but rename the button.", &["--except", "N-9"]),
    ] {
        let fx = design();
        fx.human("Yes, I like it.");
        fx.human(message);
        let o = fx.bf(&[&["word", "--gate", "plan", "--quote", message][..], flags].concat());
        assert_eq!(o.code, 2, "{message} {flags:?}: {}", o.all());
        assert!(o.stderr.contains("recorded as a no") && o.stderr.contains("new yes"), "{message} {flags:?}: {}", o.stderr);
        assert_eq!(row(&fx, "plan")["state"], "turned_down", "{message} {flags:?}");
        let older = fx.bf(&["word", "--gate", "plan", "--quote", "Yes, I like it."]);
        assert_eq!(older.code, 2, "{message}: {}", older.all());
        assert_eq!(takes(&fx, "plan", "Yes, I like it now.").code, 0, "{message}");
    }
}

/// A question behind a yes, and a message with no yes in it, take no older yes back.
#[test]
fn a_message_that_holds_no_yes_back_is_no_no() {
    for message in ["Approved. When will it be ready?", "What is N-1?", "Later."] {
        let fx = design();
        fx.human("Yes, I like it.");
        assert_eq!(takes(&fx, "plan", message).code, 2, "{message}");
        assert_eq!(row(&fx, "plan")["state"], "waiting_word", "{message}");
    }
}

/// The page says that it is not approved for as long as the human's last word on the gate is a no: also when it is opened again
/// without a new message, and when the message only held its yes back or asked. After a yes the next page does not say so.
#[test]
fn each_page_after_a_no_says_that_it_is_not_approved_until_a_yes() {
    let page = |fx: &Fx| {
        let opened = fx.must(&["gate", "open", "plan", "--kind", "design", "--json"]).json();
        fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
        fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap()
    };
    for (message, says, state) in [
        ("Yes, but rename the button.", "asked for a change.", "asked for a change:"),
        ("Yes, but wait with it.", "held the yes back.", "held the yes back:"),
        ("Yes, is it safe?", "was a question.", "asked a question:"),
    ] {
        let fx = design();
        assert!(!page(&fx).contains("Not approved yet"));
        assert_eq!(takes(&fx, "plan", message).code, 2);
        let gates = fx.must(&["gate", "list"]).stdout;
        assert!(gates.contains(state), "{gates}");
        for round in 1..=3 {
            assert!(page(&fx).contains(&format!("your last message on this gate {says}")), "{message} {round}");
        }
        assert_eq!(takes(&fx, "plan", "Yes.").code, 0);
        assert!(!page(&fx).contains("Not approved yet"), "{message}");
    }
}
