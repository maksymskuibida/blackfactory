//! "Keep CLAUDE.md.", "Keep RC-..." and a question that names the file, about a change of a rule file by hand: as the only
//! words of a Keep, and as newer words after a yes to the change, while the change stands in the file and after it was
//! taken out.

use crate::common::Out;
use crate::rule_files::{Rules, SESSION};
use crate::rule_judge::{ask, asked, give, judged, token, JUDGE};
use serde_json::json;
use std::fs;

const FILE: &str = "CLAUDE.md";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Stands,
    /// Taken out of the file before the words, or after them.
    OutBefore,
    OutAfter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Keep,
    Rule,
    Proposal,
}

/// The human types the words, or picks what stands behind ` => ` under the question before it. Gives what to quote.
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

fn id_of(r: &Rules) -> String {
    r.row("RC-").unwrap()["id"].as_str().unwrap().to_string()
}

/// RP-1, and the text that it brings written into the file by hand. The list is not shown yet.
fn edited() -> (Rules, String) {
    let r = judged();
    r.fx.must(&["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "It helps."]);
    let text = r.lines("rulefile.proposed")[0]["new"].as_str().unwrap().to_string();
    r.by_hand(FILE, &text);
    let id = id_of(&r);
    (r, id)
}

fn is_accepted(r: &Rules) -> bool {
    r.accepted(FILE).is_some_and(|text| text.contains("Be brief."))
}

/// The quoted words through one command, up to the verdict of a judge that says yes.
fn through(r: &Rules, way: Way, quote: &str, id: &str) -> Out {
    let what = match way {
        Way::Keep => return r.fx.bf(&["word", "--quote", quote, "--keep", id]),
        Way::Rule => ["--rule", FILE],
        Way::Proposal => ["--proposal", "RP-1"],
    };
    let o = ask(r, &what, quote);
    if o.code != 0 {
        return o;
    }
    give(r, JUDGE, &token(&o), &asked(FILE))
}

/// The words on a change that the list had shown, after a yes to it when `after_yes`.
fn answer(edit: Edit, words: &str, after_yes: bool, way: Way) -> Out {
    let (r, id) = edited();
    let before = r.accepted(FILE).unwrap();
    r.shows_the_list();
    let yes = after_yes.then(|| says(&r, &format!("I approve the change of {id}.")));
    if edit == Edit::OutBefore {
        r.by_hand(FILE, &before);
    }
    let said = says(&r, &words.replace("ID", &id));
    if edit == Edit::OutAfter {
        r.by_hand(FILE, &before);
    }
    let o = through(&r, way, &yes.unwrap_or(said), &id);
    assert_eq!(is_accepted(&r), o.code == 0, "{edit:?} {words} {way:?}: {}", o.all());
    o
}

const KEEP_FILE: &str = "Keep CLAUDE.md.";
const KEEP_ID: &str = "Keep ID.";
const QUESTION: &str = "What stands in CLAUDE.md?";

#[test]
fn the_words_alone_keep_a_change_that_stands() {
    for (words, code) in [(KEEP_FILE, 0), (KEEP_ID, 0), (QUESTION, 2)] {
        let o = answer(Edit::Stands, words, false, Way::Keep);
        assert_eq!(o.code, code, "{words}: {}", o.all());
    }
}

#[test]
fn the_words_alone_keep_no_change_that_was_taken_out() {
    for edit in [Edit::OutBefore, Edit::OutAfter] {
        for words in [KEEP_FILE, KEEP_ID, QUESTION] {
            let o = answer(edit, words, false, Way::Keep);
            assert_eq!(o.code, 2, "{edit:?} {words}: {}", o.all());
            assert!(o.all().contains("no entry of the list"), "{edit:?} {words}: {}", o.all());
        }
    }
}

#[test]
fn newer_words_beside_a_yes_to_a_change_that_stands() {
    for (words, code) in [(KEEP_FILE, 0), (KEEP_ID, 0), (QUESTION, 2)] {
        for way in [Way::Keep, Way::Rule, Way::Proposal] {
            let o = answer(Edit::Stands, words, true, way);
            assert_eq!(o.code, code, "{words} {way:?}: {}", o.all());
        }
    }
}

#[test]
fn newer_words_beside_a_yes_to_a_change_that_was_taken_out() {
    for edit in [Edit::OutBefore, Edit::OutAfter] {
        for (words, code) in [(KEEP_FILE, 2), (KEEP_ID, 0), (QUESTION, 2)] {
            let o = answer(edit, words, true, Way::Proposal);
            assert_eq!(o.code, code, "{edit:?} {words}: {}", o.all());
        }
    }
}

/// Only the bare typed sentence says it. Everything beside it, and a picked answer, can mean the text from before.
#[test]
fn more_than_the_bare_sentence_is_refused() {
    for words in [
        "Keep CLAUDE.md as it was.",
        "Keep the old CLAUDE.md.",
        "Yes to CLAUDE.md.",
        "Keep CLAUDE.md?",
        "Keep CLAUDE.md. Hm.",
        "Shall CLAUDE.md go back? => Keep CLAUDE.md",
        "Shall ID go back? => Keep CLAUDE.md",
    ] {
        for after_yes in [false, true] {
            let o = answer(Edit::Stands, words, after_yes, Way::Keep);
            assert_eq!(o.code, 2, "{words} {after_yes}: {}", o.all());
        }
    }
}

#[test]
fn a_file_deleted_by_hand_is_not_given_up_on_keep_and_its_name() {
    for after_yes in [false, true] {
        let r = judged();
        r.ends();
        fs::remove_file(r.path(FILE)).unwrap();
        r.starts();
        let id = id_of(&r);
        r.shows_the_list();
        let yes = after_yes.then(|| says(&r, &format!("I approve the change of {id}.")));
        let said = says(&r, KEEP_FILE);
        let o = through(&r, Way::Keep, &yes.unwrap_or(said), &id);
        assert_eq!(o.code, 2, "{after_yes}: {}", o.all());
        assert!(r.accepted(FILE).is_some());
    }
}

#[test]
fn a_change_that_the_list_had_not_shown_is_not_kept() {
    for words in [KEEP_FILE, KEEP_ID, "I approve the change of CLAUDE.md."] {
        let (r, id) = edited();
        let said = says(&r, &words.replace("ID", &id));
        // Shown only after the words.
        r.shows_the_list();
        let o = through(&r, Way::Keep, &said, &id);
        assert_eq!(o.code, 2, "{words}: {}", o.all());
        assert!(!is_accepted(&r), "{words}");
        // The same words after the list are taken.
        let said = says(&r, &words.replace("ID", &id));
        let o = through(&r, Way::Keep, &said, &id);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
    }
}

#[test]
fn a_file_that_changed_again_after_the_list_is_not_kept() {
    for is_before_the_words in [true, false] {
        let (r, old) = edited();
        r.shows_the_list();
        let again = || {
            let text = format!("{}\nAnd kind.\n", r.read(FILE));
            r.by_hand(FILE, &text);
        };
        if is_before_the_words {
            again();
        }
        let said = says(&r, KEEP_FILE);
        if !is_before_the_words {
            again();
        }
        let new = id_of(&r);
        assert_ne!(old, new);
        for id in [&old, &new] {
            let o = through(&r, Way::Keep, &said, id);
            assert_eq!(o.code, 2, "{is_before_the_words} {id}: {}", o.all());
            assert!(!is_accepted(&r));
        }
    }
}

/// "Keep CLAUDE.md." from before the list had shown the change is about the text of then, so it holds the older yes.
#[test]
fn newer_words_from_before_the_list_showed_the_change_hold_the_yes() {
    for way in [Way::Rule, Way::Proposal] {
        let (r, id) = edited();
        let yes = says(&r, &format!("I approve the change of {id}."));
        says(&r, KEEP_FILE);
        r.shows_the_list();
        let o = through(&r, way, &yes, &id);
        assert_eq!(o.code, 2, "{way:?}: {}", o.all());
        assert!(!is_accepted(&r));
    }
}
