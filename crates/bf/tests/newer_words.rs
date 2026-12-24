//! A message about a proposed rule beside another one: a newer one wins over an older quote, a rule that was named stays open
//! when the list was seen, and a no to a rule approves nothing else and is recorded all the same.

use crate::rule_files::{rules, Rules};
use std::fs;

const NO: &str = "I do not want RP-1.";
const SEEN: &str = "I saw the list.";

/// RP-1 and RP-2 on the list that was shown, beside the open gate `plan`.
fn waiting() -> Rules {
    let r = rules();
    r.starts();
    for rule in ["Run the tests before each push.", "Names are lower case."] {
        r.fx.must(&["rule", "propose", "--level", "factory", "--text", rule, "--why", "It helps."]);
    }
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    r.fx.must(&["gate", "open", "plan", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
    r.shows_the_list();
    r
}

fn is_approved(r: &Rules) -> bool {
    let gates = r.fx.must(&["gate", "list", "--json"]).json();
    gates["items"].as_array().unwrap().iter().any(|g| g["approved"] == true)
}

fn is_away(r: &Rules) -> bool {
    r.fx.must(&["status"]).stdout.contains("away")
}

fn waits(r: &Rules, id: &str) -> bool {
    r.row(id).is_some()
}

#[test]
fn a_no_to_a_rule_approves_and_sets_nothing_else_and_is_recorded() {
    for words in [NO, "OK. I do not want RP-1.", "Yes, no to RP-1."] {
        for acts in [&["--gate", "plan"][..], &["--absent"], &["--loosen-judge"]] {
            for flag in ["--decline", "--keep"] {
                let r = waiting();
                let o = r.word(words, &[&[flag, "RP-1"], acts].concat());
                assert_eq!(o.code, 2, "{words} {acts:?}: {}", o.all());
                assert!(o.all().contains("the no to RP-1 is recorded"), "{words} {acts:?}: {}", o.all());
                assert!(!is_approved(&r) && !is_away(&r) && !waits(&r, "RP-1") && waits(&r, "RP-2"), "{words} {acts:?}");
            }
        }
    }
    // With no word of refusal the message approves what the command names, as every message does.
    let r = waiting();
    let o = r.word("Yes, drop RP-1.", &["--gate", "plan", "--decline", "RP-1"]);
    assert!(o.code == 0 && is_approved(&r) && !waits(&r, "RP-1"), "{}", o.all());
}

#[test]
fn words_that_answer_no_rule_are_not_used_up_by_the_refusal() {
    for words in ["Approved.", "Go on.", "What a nice day."] {
        for flag in ["--decline", "--keep"] {
            let r = waiting();
            let o = r.word(words, &["--gate", "plan", flag, "RP-1"]);
            assert!(o.code == 2 && !is_approved(&r) && waits(&r, "RP-1"), "{words}: {}", o.all());
            let o = r.fx.bf(&["word", "--quote", words, "--gate", "plan"]);
            assert!(o.code == 0 && is_approved(&r) && waits(&r, "RP-1"), "{words}: {}", o.all());
        }
    }
}

#[test]
fn a_newer_message_about_a_rule_wins_over_an_older_no() {
    for (newer, code) in [
        ("Keep RP-1.", 2),
        ("Yes to RP-1, I was wrong.", 2),
        ("What does RP-1 say?", 2),
        ("Drop RP-1.", 0),
        ("Keep RP-10.", 0),
        ("Keep RP-2.", 0),
        ("Go on with the build.", 0),
    ] {
        for flag in ["--decline", "--keep"] {
            let r = waiting();
            r.fx.human(NO);
            r.fx.human(newer);
            let o = r.fx.bf(&["word", "--quote", NO, flag, "RP-1"]);
            assert_eq!(o.code, code, "{newer} {flag}: {}", o.all());
            assert_eq!(waits(&r, "RP-1"), code == 2, "{newer} {flag}");
            assert!(code == 0 || o.all().contains(newer), "{newer}: {}", o.all());
        }
    }
}

#[test]
fn a_newer_message_about_a_file_changed_by_hand_wins_over_an_older_keep() {
    for (newer, code) in [
        ("No, I do not want ID. Take it back.", 2),
        ("Put CLAUDE.md back as it was.", 2),
        ("Keep ID.", 0),
        ("Keep ID0.", 0),
        ("Go on with the build.", 0),
    ] {
        let r = rules();
        r.starts();
        r.by_hand("CLAUDE.md", "By hand.\n");
        let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
        r.shows_the_list();
        let (older, newer) = (format!("Keep {id}, please."), newer.replace("ID", &id));
        r.fx.human(&older);
        r.fx.human(&newer);
        let o = r.fx.bf(&["word", "--quote", &older, "--keep", &id]);
        assert_eq!(o.code, code, "{newer}: {}", o.all());
        assert!(code == 0 || o.all().contains(&newer), "{newer}: {}", o.all());
        assert_eq!(r.accepted("CLAUDE.md").as_deref() == Some("By hand.\n"), code == 0, "{newer}");
    }
}

/// The list as seen, beside another message, which stands before or after it.
fn seen_beside(other: &str, is_before: bool) -> (Rules, String) {
    let r = waiting();
    let (first, second) = if is_before { (other, SEEN) } else { (SEEN, other) };
    r.fx.human(first);
    r.fx.human(second);
    let o = r.fx.bf(&["word", "--quote", SEEN, "--seen"]);
    assert_eq!(o.code, 0, "{other}: {}", o.all());
    (r, o.all())
}

const NAMING: [&str; 6] = ["Keep RP-1.", "RP-1 stays.", "Keep RP 1.", "Wait with RP-1.", "What does RP-1 say?", NO];

fn leaves_the_named_rule_open(is_before: bool) {
    for other in NAMING {
        let (r, said) = seen_beside(other, is_before);
        assert!(waits(&r, "RP-1") && !waits(&r, "RP-2"), "{other}");
        assert!(said.contains("Still open: RP-1. The human named it"), "{other}: {said}");
    }
    for other in ["Keep RP-10.", "Go on with the build."] {
        let (r, said) = seen_beside(other, is_before);
        assert!(!waits(&r, "RP-1") && !said.contains("The human named it"), "{other}: {said}");
    }
}

#[test]
fn the_list_as_seen_leaves_a_rule_open_that_was_named_before_it() {
    leaves_the_named_rule_open(true);
}

#[test]
fn the_list_as_seen_leaves_a_rule_open_that_was_named_after_it() {
    leaves_the_named_rule_open(false);
}

#[test]
fn a_list_on_which_every_rule_was_named_is_not_closed_and_the_refusal_says_why() {
    let r = rules();
    r.starts();
    // The first sight of the files leaves the list first, so that the rule stands there alone.
    r.shows_the_list();
    assert_eq!(r.word(SEEN, &["--seen"]).code, 0);
    r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."]);
    r.shows_the_list();
    r.fx.human("Keep RP-1.");
    let o = r.word(SEEN, &["--seen"]);
    assert!(o.code == 2 && o.all().contains("the human named it in another message"), "{}", o.all());
    assert!(waits(&r, "RP-1"));
    let r = rules();
    r.starts();
    r.by_hand("CLAUDE.md", "By hand.\n");
    r.shows_the_list();
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.fx.human(&format!("Wait with {id}."));
    let o = r.word(SEEN, &["--seen"]);
    assert!(r.row("RC-").is_some(), "{}", o.all());
}
