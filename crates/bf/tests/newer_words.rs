//! A message about a proposed rule beside another one: a newer one wins over an older quote, a rule that was named stays open
//! when the list was seen, and a no to a rule approves nothing else and is recorded all the same.

use crate::parts::{in_parts, Part};
use crate::rule_files::{rules, Rules, OTHER, SESSION};
use crate::rule_judge::{ask, asked, give, judged, token, JUDGE};
use serde_json::json;
use std::fs;

const NO: &str = "I do not want RP-1.";
const SEEN: &str = "I saw the list.";

/// RP-1 and RP-2 on the list that was shown, beside the open gate `plan`.
fn waiting() -> Rules {
    let r = rules();
    r.starts();
    waiting_in(r)
}

fn waiting_in(r: Rules) -> Rules {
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
        assert!(said.contains("Still open: the proposed rule RP-1. The human named it"), "{other}: {said}");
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

/// CLAUDE.md edited or taken away by hand, on the list that was shown, with the id of its entry.
fn changed_by_hand(is_gone: bool) -> (Rules, String) {
    let r = judged();
    r.ends();
    match is_gone {
        true => fs::remove_file(r.path("CLAUDE.md")).unwrap(),
        false => r.write("CLAUDE.md", "By hand.\n"),
    }
    r.starts();
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    (r, id)
}

const OTHERS: [&str; 9] = ["Do not keep CLAUDE.md.", "Do not keep ID.", "No, I do not want ID. Take it back.", "Put CLAUDE.md back.",
    "What stands in CLAUDE.md?", "Keep CLAUDE.md.", "Keep ID.", "I approve the change of CLAUDE.md.", "Go on with the build."];

/// Whether the words stand against an older yes to the change. "Keep CLAUDE.md." does only for a file that is gone.
fn is_against(other: &str, id: &str, is_gone: bool) -> bool {
    let among = OTHERS[..6].iter().any(|o| o.replace("ID", id) == other);
    among && (is_gone || other != "Keep CLAUDE.md.")
}

/// After a yes and then another message the judge is asked on the yes exactly when `bf word --keep` takes it.
#[test]
fn the_judge_is_asked_about_a_file_changed_by_hand_as_a_keep_of_it_is_taken() {
    for is_gone in [false, true] {
        for other in OTHERS {
            let (r, id) = changed_by_hand(is_gone);
            let (yes, other) = (format!("Keep {id}, please."), other.replace("ID", &id));
            r.fx.human(&yes);
            r.fx.human(&other);
            let judge = ask(&r, &["--rule", "CLAUDE.md"], &yes);
            let keep = r.fx.bf(&["word", "--quote", &yes, "--keep", &id]);
            assert_eq!(judge.code, keep.code, "{is_gone} {other}: {} {}", judge.all(), keep.all());
            assert_eq!(keep.code == 2, is_against(&other, &id, is_gone), "{is_gone} {other}: {}", keep.all());
        }
    }
}

#[test]
fn a_no_that_names_the_file_after_the_ask_holds_the_verdict() {
    for is_gone in [false, true] {
        for other in OTHERS {
            let (r, id) = changed_by_hand(is_gone);
            let (yes, other) = (format!("Keep {id}, please."), other.replace("ID", &id));
            r.fx.human(&yes);
            let t = token(&ask(&r, &["--rule", "CLAUDE.md"], &yes));
            r.fx.human(&other);
            let given = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
            let is_against = is_against(&other, &id, is_gone);
            assert_eq!(given.code == 2, is_against, "{is_gone} {other}: {}", given.all());
            // What the verdict put in force is on the list no more, so only a refusal is held against the Keep.
            if is_against {
                let keep = r.fx.bf(&["word", "--quote", &yes, "--keep", &id]);
                assert_eq!(keep.code, 2, "{is_gone} {other}: {}", keep.all());
            }
        }
    }
}

/// Claude edits the file in its turn and asks the judge, and only then another session puts the edit on the list.
#[test]
fn an_edit_of_a_turn_that_comes_onto_the_list_after_the_ask_still_takes_its_verdict() {
    let words = "Write into CLAUDE.md that the tests run first.";
    for (other, code) in [("What stands in CLAUDE.md?", 0), ("Go on with the build.", 0), ("Do not keep ID.", 2)] {
        let r = judged();
        r.fx.human(words);
        r.write("CLAUDE.md", "The tests run first.\n");
        let t = token(&ask(&r, &["--rule", "CLAUDE.md"], words));
        assert!(r.row("RC-").is_none());
        r.hook("prompt", OTHER, &[]);
        let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
        r.fx.human(&other.replace("ID", &id));
        let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
        assert_eq!(o.code, code, "{other}: {}", o.all());
    }
}

#[test]
fn a_newer_message_that_names_the_file_holds_a_change_by_hand_open() {
    for (other, is_before, stays) in [("Put CLAUDE.md back.", false, true), ("Read CLAUDE.md first.", true, false)] {
        let r = rules();
        r.starts();
        r.by_hand("CLAUDE.md", "By hand.\n");
        r.shows_the_list();
        for words in if is_before { [other, SEEN] } else { [SEEN, other] } {
            r.fx.human(words);
        }
        let o = r.fx.bf(&["word", "--quote", SEEN, "--seen"]);
        assert_eq!(o.code, 0, "{other}: {}", o.all());
        assert_eq!(r.row("RC-").is_some(), stays, "{other}: {}", o.all());
    }
}

/// The same with RP-1 and RP-2 alone on the list: an entry beside them would be reason enough for a refusal.
fn only_rules_wait() -> Rules {
    let r = rules();
    r.starts();
    r.shows_the_list();
    assert_eq!(r.word(SEEN, &["--seen"]).code, 0);
    let r = waiting_in(r);
    // The opening of the gate notes the policy of the test.
    assert_eq!(r.word("Yes, keep P-1.", &["--keep", "P-1"]).code, 0);
    assert_eq!(r.list().len(), 2, "{:?}", r.list());
    r
}

#[test]
fn words_on_one_rule_settle_nothing_else_beside_the_list_as_seen() {
    for words in ["OK. Drop RP-1.", "Yes, drop RP-1."] {
        for more in [&["--gate", "plan"][..], &["--loosen-judge"], &["--absent"]] {
            for flag in ["--decline", "--keep"] {
                let r = only_rules_wait();
                let o = r.word(words, &[&["--seen", flag, "RP-1"], more].concat());
                assert_eq!(o.code, 2, "{words} {more:?} {flag}: {}", o.all());
                assert!(!is_approved(&r) && !is_away(&r) && waits(&r, "RP-1") && waits(&r, "RP-2"), "{words} {more:?} {flag}");
            }
        }
    }
    // Nothing is held up that says nothing of one rule alone, and a list that was seen is closed as a whole.
    let r = only_rules_wait();
    let o = r.word("Approved, I saw the list.", &["--gate", "plan", "--seen"]);
    assert!(o.code == 0 && is_approved(&r), "{}", o.all());
    let r = only_rules_wait();
    let o = r.word("I saw the list. Drop RP-1.", &["--seen", "--decline", "RP-1"]);
    assert!(o.code == 0 && r.list().is_empty(), "{}", o.all());
}

/// RP-1, and the very text that it brings written into CLAUDE.md by hand, both on the list that was shown.
fn proposed_and_by_hand() -> (Rules, String) {
    let r = judged();
    r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."]);
    let text = r.lines("rulefile.proposed")[0]["new"].as_str().unwrap().to_string();
    r.by_hand("CLAUDE.md", &text);
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    assert!(waits(&r, "RP-1"));
    r.shows_the_list();
    (r, id)
}

/// The human types the words, or picks what stands behind ` => ` as the answer to the question before it. Gives what to quote.
fn says(r: &Rules, words: &str) -> String {
    let Some((question, pick)) = words.split_once(" => ") else {
        r.fx.human(words);
        return words.to_string();
    };
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "transcript_path": r.fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": question}]},
        "tool_response": {"answers": {question: pick}}, "tool_use_id": format!("toolu_{question}{pick}")});
    let o = r.fx.bf_stdin(&r.fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    pick.to_string()
}

/// Whether the human takes the change by hand out of the file again, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    Never,
    BeforeTheNewerWords,
    AfterTheNewerWords,
}

/// What `bf verdict ask --proposal RP-1` and the verdict say on the yes, with the newer words before the ask or after it.
fn verdict_on(yes: &str, newer: &str, out: Out, is_asked_first: bool) -> crate::common::Out {
    let (r, id) = proposed_and_by_hand();
    let before = r.accepted("CLAUDE.md").unwrap();
    let quote = says(&r, &yes.replace("ID", &id));
    let first = is_asked_first.then(|| ask(&r, &["--proposal", "RP-1"], &quote));
    let takes_out = |when: Out| {
        if out == when {
            r.by_hand("CLAUDE.md", &before);
            assert!(r.row("RC-").is_none());
        }
    };
    takes_out(Out::BeforeTheNewerWords);
    if !newer.is_empty() {
        says(&r, &newer.replace("ID", &id));
    }
    takes_out(Out::AfterTheNewerWords);
    let o = first.unwrap_or_else(|| ask(&r, &["--proposal", "RP-1"], &quote));
    let o = match o.code {
        0 => give(&r, JUDGE, &token(&o), &asked("CLAUDE.md")),
        _ => o,
    };
    assert_eq!(r.accepted("CLAUDE.md").unwrap().contains("Be brief."), o.code == 0, "{}", o.all());
    o
}

const APPROVED: &str = "I approve the change of CLAUDE.md.";
/// A picked answer in other words than the yes: a quote is looked for in the newest message that holds it.
const NEWER: [(&str, i32); 10] = [("", 0), ("Do not keep CLAUDE.md.", 2), ("Do not keep ID.", 2), ("Put CLAUDE.md back.", 2),
    ("What stands in CLAUDE.md?", 2), ("Keep CLAUDE.md.", 0), ("Keep ID.", 0), ("Go on with the build.", 0),
    ("Shall the change of CLAUDE.md stay? => No", 2), ("Shall the change of CLAUDE.md stay? => It stays", 2)];

/// After a yes to the change by hand the judge of the proposal with the same text is asked, and gives the verdict, exactly when
/// `bf word --keep` takes a yes beside the same newer words while the change stands in the file. A Keep has no judge, so it
/// also wants the yes itself in typed words of its own, and that is not what is compared. After the change was taken out of
/// the file, "Keep CLAUDE.md." is about the text from before, so there it holds the verdict.
fn answers_as_a_keep(yeses: &[&str], out: Out, part: Part) {
    for (newer, code) in part.cells(NEWER) {
        let (r, id) = proposed_and_by_hand();
        says(&r, APPROVED);
        if !newer.is_empty() {
            says(&r, &newer.replace("ID", &id));
        }
        let keep = r.fx.bf(&["word", "--quote", APPROVED, "--keep", &id]);
        assert_eq!(keep.code, code, "{newer}: {}", keep.all());
        for yes in yeses {
            for is_asked_first in [false, true] {
                let o = verdict_on(yes, newer, out, is_asked_first);
                let holds = out != Out::Never && newer == "Keep CLAUDE.md.";
                assert_eq!(o.code, if holds { 2 } else { keep.code }, "{yes} {newer} {out:?} {is_asked_first}: {}", o.all());
            }
        }
    }
}

const TYPED: &[&str] = &[APPROVED, "Keep ID, please.", "Yes to RP-1, write it into CLAUDE.md."];
const PICKED: &[&str] = &["Shall the change of CLAUDE.md stay? => Yes", "Shall ID stay? => Yes, keep it", "Shall RP-1 go into CLAUDE.md? => Yes"];
const TYPED_OR_PICKED: &[&str] = &[APPROVED, "Shall the change of CLAUDE.md stay? => Yes"];

in_parts! {
    a_proposal_is_asked_about_on_typed_words_on_the_change_by_hand_as_a_keep_is_taken [a b c d] => |part| answers_as_a_keep(TYPED, Out::Never, part);
    a_proposal_is_asked_about_on_a_picked_yes_to_the_change_by_hand_as_a_keep_is_taken [a b c d] => |part| answers_as_a_keep(PICKED, Out::Never, part);
    a_change_by_hand_that_was_taken_out_before_the_newer_words_is_asked_about_as_a_keep_is_taken [a b c] => |part| answers_as_a_keep(TYPED_OR_PICKED, Out::BeforeTheNewerWords, part);
    a_change_by_hand_that_was_taken_out_after_the_newer_words_is_asked_about_as_a_keep_is_taken [a b c] => |part| answers_as_a_keep(TYPED_OR_PICKED, Out::AfterTheNewerWords, part);
}

/// Words on the proposal itself, or on no entry at all, are not held against what is said of the file.
#[test]
fn a_verdict_on_words_about_the_proposal_is_not_lost_to_words_about_the_file() {
    for yes in ["Yes to RP-1.", "Be brief from now on, always.", "Shall RP-1 hold? => Yes", "Shall we be brief? => Yes"] {
        for (newer, code) in [("What stands in CLAUDE.md?", 0), ("Do not keep CLAUDE.md.", 0), ("I do not want RP-1.", 2)] {
            for (out, is_asked_first) in [(Out::Never, true), (Out::Never, false), (Out::BeforeTheNewerWords, false)] {
                let o = verdict_on(yes, newer, out, is_asked_first);
                assert_eq!(o.code, code, "{yes} {newer} {out:?} {is_asked_first}: {}", o.all());
            }
        }
    }
    // An edit of a turn with the text of the proposal, which another session puts on the list after the ask.
    let r = judged();
    r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."]);
    let text = r.lines("rulefile.proposed")[0]["new"].as_str().unwrap().to_string();
    let words = "Write into CLAUDE.md: be brief.";
    r.fx.human(words);
    r.write("CLAUDE.md", &text);
    let t = token(&ask(&r, &["--proposal", "RP-1"], words));
    r.hook("prompt", OTHER, &[]);
    assert!(r.row("RC-").is_some());
    r.fx.human("What stands in CLAUDE.md?");
    let o = give(&r, JUDGE, &t, &asked("CLAUDE.md"));
    assert_eq!(o.code, 0, "{}", o.all());
}
