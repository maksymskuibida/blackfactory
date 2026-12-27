//! What the human typed and an older engine did not record is shown to its session once, and recorded nowhere.

use crate::common::*;
use serde_json::{json, Value};
use std::fs;

/// Another one than the fixture speaks in, so its transcript holds what a test writes and no more.
const SESSION: &str = "0b6f1c3e-eeee-bbbb-cccc-1234567890ab";
const HEAD: &str = "These messages of the human were never recorded. Read them. If one of them takes something back or asks to wait, stop and ask. If one approves or answers something still open, ask them to say it again.";
/// The minute of the prompt that looks.
const LAST: u64 = 59;

struct Talk {
    fx: Fx,
    began: u64,
}

impl Talk {
    /// A session with no message yet.
    fn silent(fx: Fx) -> Talk {
        Talk { fx, began: bf::util::now_secs() }
    }

    /// A session whose first message is recorded.
    fn on(fx: Fx) -> Talk {
        let t = Talk::silent(fx);
        t.recorded("Build the parser.", 0);
        t
    }

    fn new() -> Talk {
        Talk::on(Fx::light_intent())
    }

    fn at(&self, minute: u64) -> String {
        bf::util::rfc3339(self.began + 60 * minute)
    }

    fn hook(&self, args: &[&str], text: &str, minute: u64, env: &[(&str, &str)]) -> Out {
        let payload = json!({"session_id": SESSION, "prompt_id": "p-1", "cwd": self.fx.root.to_string_lossy(),
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        let now = (self.began + 60 * minute).to_string();
        let mut all = vec![("BF_TEST_NOW", now.as_str())];
        all.extend(env);
        let o = self.fx.bf_env(&self.fx.root, args, &payload.to_string(), &all);
        assert_eq!(o.code, 0, "{}", o.all());
        o
    }

    /// The hook records the words, and no row is written.
    fn held(&self, text: &str, minute: u64) {
        self.hook(&["human-turn"], text, minute, &[]);
    }

    fn recorded(&self, text: &str, minute: u64) {
        self.held(text, minute);
        self.typed(text, minute);
    }

    /// The row of words that no hook recorded, as an engine before this one left them.
    fn typed(&self, text: &str, minute: u64) {
        self.waited(text, minute, json!({"origin": {"kind": "human"}}));
    }

    fn waited(&self, text: &str, minute: u64, more: Value) {
        let mut a = json!({"type": "queued_command", "prompt": text, "commandMode": "prompt"});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone();
        }
        self.row(json!({"type": "attachment", "attachment": a}), minute);
    }

    /// The row of a message that began a turn.
    fn began_a_turn(&self, content: Value, minute: u64) {
        self.row(
            json!({"type": "user", "promptId": "p-1", "origin": {"kind": "human"},
                "message": {"role": "user", "content": content}}),
            minute,
        );
    }

    fn row(&self, mut row: Value, minute: u64) {
        if row["sessionId"].is_null() {
            row["sessionId"] = json!(SESSION);
        }
        row["version"] = json!("2.1.358");
        row["timestamp"] = json!(self.at(minute));
        let folder = self.fx.transcript_root().join("rows");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{SESSION}.jsonl"));
        let before = fs::read_to_string(&file).unwrap_or_default();
        fs::write(file, format!("{before}{row}\n")).unwrap();
    }

    /// What the start of a prompt tells the session of such words.
    fn told_at(&self, prompt: &str, minute: u64) -> Option<String> {
        let o = self.hook(&["hook", "prompt"], prompt, minute, &[]);
        let said: Value = serde_json::from_str(&o.stdout).unwrap_or(Value::Null);
        let said = said["hookSpecificOutput"]["additionalContext"].as_str()?;
        said.find(HEAD).map(|at| said[at..].to_string())
    }

    fn told(&self) -> Option<String> {
        self.told_at("Go on.", LAST)
    }

    fn is_looked_at(&self) -> bool {
        let all = fs::read_dir(self.fx.state_dir()).unwrap().flatten();
        all.into_iter().any(|e| e.file_name().to_string_lossy().starts_with("unrecorded-looked"))
    }
}

#[test]
fn words_that_no_log_holds_are_shown_once_with_their_time() {
    let t = Talk::new();
    t.typed("Wait, not yet.\nI want to look at it first.", 5);
    t.recorded("Use short names.", 6);
    t.typed("Yes, I approve it.", 7);
    let lines = t.fx.intent_log_lines().len();
    let (first, second) = (t.at(5), t.at(7));
    let want = format!("\n- {first}: Wait, not yet.\n  I want to look at it first.\n- {second}: Yes, I approve it.");
    assert_eq!(t.told().unwrap(), format!("{HEAD}{want}"));
    assert_eq!(t.fx.intent_log_lines().len(), lines, "nothing is recorded");
    assert_eq!(t.told(), None, "once");
    t.fx.refused(&["word", "--quote", "Yes, I approve it.", "--seen"]);
}

#[test]
fn the_same_words_said_again_are_shown_when_one_of_them_was_dropped() {
    let t = Talk::new();
    t.recorded("No.", 5);
    t.typed("No.", 9);
    let said = t.told().unwrap();
    assert!(said.contains(&format!("{}: No.", t.at(9))) && said.matches(": No.").count() == 1, "{said}");
}

#[test]
fn a_record_stands_only_for_words_of_about_its_moment() {
    let t = Talk::new();
    // Its row is gone, and a no typed much later is another one.
    t.held("No.", 1);
    t.typed("No.", 40);
    assert!(t.told().unwrap().contains(": No."));
}

#[test]
fn the_record_of_another_sessions_words_does_not_stand_for_the_humans() {
    let t = Talk::new();
    t.held("Wait.", 5);
    t.waited("Wait.", 5, json!({"origin": {"kind": "peer"}}));
    t.typed("Wait.", 7);
    let said = t.told().unwrap();
    assert!(said.contains(&format!("{}: Wait.", t.at(7))), "{said}");
    assert_eq!(said.matches(": Wait.").count(), 1, "{said}");
}

#[test]
fn what_is_recorded_or_was_not_typed_by_the_human_is_not_shown() {
    let t = Talk::new();
    t.recorded("Use short names.", 1);
    // Two that waited have one row together.
    t.held("Rename the button.", 2);
    t.held("Then go on.", 2);
    t.typed("Rename the button.\nThen go on.", 2);
    // The hook ran only when a long call of a tool was over.
    t.held("Add a test.", 13);
    t.typed("Add a test.", 3);
    t.waited("Wait for the other session.", 4, json!({"origin": {"kind": "peer"}}));
    t.waited("A brief of a session.", 5, json!({"humanTurn": true}));
    t.waited("A comment on a page.", 6, json!({"origin": {"kind": "human"}, "mayNotBeTyped": true}));
    t.typed("/compact", 7);
    t.typed("[Request interrupted by user]", 8);
    t.began_a_turn(json!("<bash-input>ls</bash-input>"), 9);
    t.began_a_turn(json!("<bash-stdout>notes.txt</bash-stdout><bash-stderr></bash-stderr>"), 9);
    t.row(json!({"type": "user", "sessionId": "0b6f1c3e-ffff-bbbb-cccc-1234567890ab", "origin": {"kind": "human"},
        "message": {"role": "user", "content": "Wait, said the first talk."}}), 10);
    assert_eq!(t.told(), None);
    assert!(t.is_looked_at());
}

#[test]
fn a_message_sent_from_an_editor_is_known_by_its_words() {
    let file = "<ide_opened_file>The user opened notes.txt.</ide_opened_file>";
    let with_file = |words: &str| json!([{"type": "text", "text": file}, {"type": "text", "text": words}]);
    let t = Talk::new();
    t.held("Use short names.", 5);
    t.began_a_turn(with_file("Use short names."), 5);
    t.began_a_turn(with_file("Wait, not yet."), 6);
    let said = t.told().unwrap();
    assert_eq!(said, format!("{HEAD}\n- {}: Wait, not yet.", t.at(6)));
}

#[test]
fn the_prompt_that_begins_is_not_shown_and_hides_no_older_one() {
    let t = Talk::new();
    t.typed("Wait, not yet.", 50);
    // Its row is there and the hook that records it is not done.
    t.typed("Wait, not yet.", LAST);
    let said = t.told_at("Wait, not yet.", LAST).unwrap();
    assert_eq!(said, format!("{HEAD}\n- {}: Wait, not yet.", t.at(50)));
}

#[test]
fn words_typed_before_anything_was_recorded_are_shown() {
    let t = Talk::silent(Fx::light_intent());
    t.typed("Wait with the parser.", 1);
    assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: Wait with the parser.", t.at(1)));
}

#[test]
fn words_after_a_command_that_opened_the_session_are_shown() {
    let t = Talk::silent(Fx::light_intent());
    t.held("/factory:factory go on", 1);
    t.began_a_turn(json!("<command-name>/factory:factory</command-name><command-args>go on</command-args>"), 1);
    t.typed("Wait, not yet.", 5);
    assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: Wait, not yet.", t.at(5)));
}

#[test]
fn words_typed_before_the_session_has_an_intent_are_shown() {
    let t = Talk::silent(Fx::light_intent());
    t.hook(&["human-turn"], "Look at the project.", 1, &[("BF_TEST_UNTIED", "1")]);
    t.typed("Look at the project.", 1);
    let log = fs::read_to_string(t.fx.project().workspace_log_path()).unwrap();
    assert!(log.contains("Look at the project."), "it went to no intent");
    t.typed("Wait, not yet.", 5);
    assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: Wait, not yet.", t.at(5)));
}

#[test]
fn at_most_the_newest_twenty_are_shown() {
    let t = Talk::new();
    for n in 1..=23 {
        t.typed(&format!("Look at part {n}."), n);
    }
    let said = t.told().unwrap();
    assert_eq!(said.matches("\n- ").count(), 20, "{said}");
    assert!(!said.contains("part 3.") && said.contains("part 4.") && said.contains("part 23."), "{said}");
    assert!(said.contains("not shown here: 3."), "{said}");
}

#[test]
fn a_long_message_is_cut_and_hides_no_later_one() {
    let t = Talk::new();
    let long = format!("Here is the output. {} So wait with it.", "x".repeat(1_000_000));
    t.typed(&long, 5);
    t.typed("No, not yet.", 6);
    let said = t.told().unwrap();
    assert!(said.contains("Here is the output.") && said.contains("So wait with it."), "both ends");
    let left_out = long.len() - 1_000;
    assert!(said.contains(&format!("[{left_out} characters of this message are left out here.")));
    assert!(said.ends_with(": No, not yet."), "{}", &said[said.len() - 200..]);
}

#[test]
fn all_messages_together_stay_short_and_the_newest_are_kept() {
    let t = Talk::new();
    for n in 1..=15 {
        t.typed(&format!("Part {n}. {}", "word ".repeat(400)), n);
    }
    let said = t.told().unwrap();
    assert!(said.chars().count() < 9_000, "{}", said.len());
    assert!(said.contains("Part 15.") && !said.contains("Part 1. "), "{said}");
    let shown = said.matches("\n- ").count();
    assert!(said.contains(&format!("not shown here: {}.", 15 - shown)), "{said}");
}

#[test]
fn a_session_without_a_transcript_yet_is_looked_at_later() {
    let t = Talk::silent(Fx::light_intent());
    assert_eq!(t.told(), None);
    assert!(!t.is_looked_at());
    t.recorded("Build the parser.", 0);
    t.typed("Wait, not yet.", 5);
    assert!(t.told().unwrap().contains("Wait, not yet."));
}

/// A look that could not read everything is none: the next prompt looks again.
#[test]
fn what_cannot_be_read_leaves_the_look_for_the_next_prompt() {
    for about in ["the log of the intent", "the workspace log", "the transcript"] {
        let t = Talk::new();
        t.typed("Wait, not yet.", 5);
        let p = t.fx.project();
        let file = match about {
            "the log of the intent" => p.log_path(),
            "the workspace log" => p.workspace_log_path(),
            _ => t.fx.transcript_root().join("rows").join(format!("{SESSION}.jsonl")),
        };
        let whole = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        match about {
            // A folder in its place, which no reader can read.
            "the transcript" => fs::create_dir(&file).unwrap(),
            _ => fs::write(&file, b"{}\n").unwrap(),
        }
        assert_eq!(t.told(), None, "{about}");
        assert!(!t.is_looked_at(), "{about}");
        if file.is_dir() {
            fs::remove_dir(&file).unwrap();
        }
        fs::write(&file, whole).unwrap();
        assert!(t.told().is_some_and(|x| x.contains("Wait, not yet.")), "{about}");
    }
}

/// A no can say that the approval which completed the intent was none.
#[test]
fn words_for_an_archived_or_complete_intent_are_shown() {
    let t = Talk::new();
    t.typed("Wait, not yet.", 5);
    let words = "Archive the intent first.";
    t.fx.human(words);
    t.fx.must(&["intent", "archive", "first", "--quote", words]);
    assert!(t.told().unwrap().contains("Wait, not yet."));

    let t = Talk::on(crate::light_final::designed());
    t.typed("Wait, not yet.", 5);
    let p = t.fx.project();
    crate::light_final::verify(&t.fx, &p, &[]);
    t.fx.must(&["gate", "open", "done", "--kind", "final"]);
    t.fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
    t.fx.human("I approve the result.");
    t.fx.must(&["gate", "approve", "done", "--quote", "I approve the result."]);
    assert!(t.told().unwrap().contains("Wait, not yet."));
}

/// The rows of words that another session sent, in the form with `isMeta`.
#[test]
fn a_record_of_a_peers_hand_back_does_not_stand_for_the_humans_words() {
    let t = Talk::new();
    t.held("Wait.", 5);
    t.row(json!({"type": "user", "isMeta": true, "origin": {"kind": "peer"}, "promptSource": "system",
        "message": {"role": "user", "content": "Wait."}}), 5);
    t.typed("Wait.", 7);
    assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: Wait.", t.at(7)));
}

/// Every form in which the human's words can stand in a row, and what is shown of it.
#[test]
fn words_are_shown_whatever_stands_in_front_of_them() {
    let command = |args: &str| format!("<command-name>/factory:factory</command-name><command-args>{args}</command-args>");
    let stop = "Wait, not yet.";
    let shown = [
        ("/tmp is the wrong folder, wait with it.".to_string(), "/tmp is the wrong folder, wait with it."),
        ("/factory:factory no, wait with the merge".to_string(), "/factory:factory no, wait with the merge"),
        (command("no, wait with the merge"), "/factory:factory no, wait with the merge"),
        (format!("[Request interrupted by user] {stop}"), "[Request interrupted by user] Wait, not yet."),
        (format!("<channel>a pasted text</channel> {stop}"), "<channel>a pasted text</channel> Wait, not yet."),
        (format!("<bash-input>ls</bash-input> {stop}"), stop),
        (format!("<ide_selection>a line</ide_selection>\n{stop}"), stop),
        // An element that does not end holds the words, for all that is known.
        (format!("<bash-input>{stop}"), "<bash-input>Wait, not yet."),
    ];
    for (text, want) in shown {
        let t = Talk::new();
        t.typed(&text, 5);
        assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: {want}", t.at(5)), "{text}");
    }
    for text in ["/compact", &command(""), "[Request interrupted by user for tool use]", "<bash-input>ls</bash-input>",
        "<local-command-stdout>Done.</local-command-stdout>"] {
        let t = Talk::new();
        t.typed(text, 5);
        assert_eq!(t.told(), None, "{text}");
    }
    // The words count though the app marks the row as added by itself.
    let t = Talk::new();
    t.row(json!({"type": "user", "isMeta": true, "origin": {"kind": "human"},
        "message": {"role": "user", "content": stop}}), 5);
    assert!(t.told().unwrap().contains(stop));
}

#[test]
fn a_message_of_two_blocks_is_shown_when_only_one_of_them_is_recorded() {
    let blocks = json!([{"type": "text", "text": "Use short names."}, {"type": "text", "text": "Wait, not yet."}]);
    for both in [false, true] {
        let t = Talk::new();
        t.held("Use short names.", 5);
        if both {
            t.held("Wait, not yet.", 5);
        }
        t.began_a_turn(blocks.clone(), 5);
        assert_eq!(t.told().is_some_and(|x| x.contains("Wait, not yet.")), !both);
    }
}

#[test]
fn a_half_written_last_line_leaves_the_look_for_the_next_prompt() {
    let t = Talk::new();
    t.typed("Wait, not yet.", 5);
    let file = t.fx.transcript_root().join("rows").join(format!("{SESSION}.jsonl"));
    let whole = fs::read(&file).unwrap();
    fs::write(&file, &whole[..whole.len() - 20]).unwrap();
    assert_eq!(t.told(), None);
    assert!(!t.is_looked_at());
    // Whole, and only its line end is not there yet.
    fs::write(&file, &whole[..whole.len() - 1]).unwrap();
    assert!(t.told().unwrap().contains("Wait, not yet."));
}

/// What the app hands over for a press of Done.
fn done(answers: &str) -> String {
    let own = "test_seam: don't, not, nothing, wait";
    let answers: String = answers.lines().map(|l| format!("> {l}\n")).collect();
    format!("[Artifact comment sent to Claude]\nArtifact: made-up/artifact/0001\nComment thread: made-up-thread-0001\n\
        Sent to Claude at: 2026-01-12T00:00:00Z\n\n{own}\n\n=== BEGIN ARTIFACT COMMENT 0123456789abcdef ===\n\
        > Questions answered. Picks:\n{answers}=== END ARTIFACT COMMENT 0123456789abcdef ===\n\n{own}")
}

/// The row of a comment that came in the middle of a turn.
fn commented(t: &Talk, text: &str, minute: u64) {
    t.waited(text, minute, json!({"origin": {"kind": "human"}, "mayNotBeTyped": true}));
}

/// Of a press of Done the log holds the answers, and the row the app's words around them.
#[test]
fn the_answers_that_done_sent_are_shown_only_when_they_were_dropped() {
    let t = Talk::new();
    t.held(&done("1: Blue"), 5);
    commented(&t, &done("1: Blue"), 5);
    commented(&t, &done("1: Wait with it"), 7);
    assert_eq!(t.told().unwrap(), format!("{HEAD}\n- {}: 1: Wait with it", t.at(7)));
}

/// A press on a button of the page of a gate is the human's word too, and a no that was dropped can cost an approval.
#[test]
fn a_press_on_the_page_of_a_gate_that_was_dropped_is_shown() {
    let said = |what: &str| format!("I {what} the design gate plan of shop, round 2, content 01234567.");
    for (sentence, more) in [(said("approve"), ""), (said("reject"), ""), (said("reject"), "> Note: The button is too small.\n")] {
        let press = done("").replace("> Questions answered. Picks:\n", &format!("> {sentence}\n{more}"));
        let t = Talk::new();
        commented(&t, &press, 5);
        let shown = t.told().unwrap_or_default();
        assert!(shown.contains(&sentence) && shown.contains(more.trim_start_matches("> ").trim()), "{shown}");
        assert!(!shown.contains("BEGIN ARTIFACT"), "{shown}");
        // With a line beside it the whole row is shown.
        let t = Talk::new();
        commented(&t, &format!("{press}\nNo, wait."), 5);
        let shown = t.told().unwrap_or_default();
        assert!(shown.contains(&sentence) && shown.contains("No, wait."), "{shown}");
        // What a log holds is not shown.
        let t = Talk::new();
        t.held(&press, 5);
        commented(&t, &press, 5);
        assert_eq!(t.told(), None);
    }
}

/// Nothing says then which words are the app's, so the whole row is shown.
#[test]
fn a_press_of_done_with_anything_beside_it_is_shown_whole() {
    let one = done("1: Blue");
    let rows = [
        ("words below", format!("{one}\nNo, wait."), "No, wait."),
        ("words above", format!("No, wait.\n{one}"), "No, wait."),
        ("two presses", format!("{one}\n{}", done("2: No, wait")), "2: No, wait"),
        // The words stand far from both ends.
        ("long ones", format!("{one}\n{}\nNo, wait.\n{one}", "More text. ".repeat(100)), "No, wait."),
    ];
    for (about, text, want) in rows {
        let t = Talk::new();
        commented(&t, &text, 5);
        let said = t.told().unwrap_or_default();
        assert!(said.contains(want) && said.contains("> 1: Blue"), "{about}: {said}");
        // With the whole of it recorded there is nothing to show.
        let t = Talk::new();
        t.held(&text, 5);
        commented(&t, &text, 5);
        assert_eq!(t.told(), None, "{about}");
    }
    // Another comment on a page stays out.
    let t = Talk::new();
    commented(&t, &one.replace("Questions answered. Picks:", "This line is too long."), 5);
    assert_eq!(t.told(), None);
}

#[test]
fn words_inside_a_reminder_tag_alone_are_shown() {
    let t = Talk::new();
    t.typed("<system-reminder>No, wait.</system-reminder>", 5);
    assert!(t.told().unwrap().contains("No, wait."));
}

/// Such a row stands where the transcript has it, and is not among the older ones that are only counted.
#[test]
fn a_message_without_a_time_is_not_taken_for_the_oldest() {
    let t = Talk::new();
    for n in 1..=22 {
        t.typed(&format!("Look at part {n}."), n);
    }
    let file = t.fx.transcript_root().join("rows").join(format!("{SESSION}.jsonl"));
    let row = json!({"type": "attachment", "sessionId": SESSION, "version": "2.1.358",
        "attachment": {"type": "queued_command", "prompt": "No, wait.", "origin": {"kind": "human"}}});
    let before = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{before}{row}\n")).unwrap();
    let said = t.told().unwrap();
    assert!(said.contains("\n- time not known: No, wait."), "{said}");
}

#[test]
fn words_that_were_turned_away_are_shown() {
    let words = "<channel>a pasted text</channel> No, wait.";
    let t = Talk::new();
    t.held(words, 5);
    let log = fs::read_to_string(t.fx.project().log_path()).unwrap()
        + &fs::read_to_string(t.fx.project().workspace_log_path()).unwrap();
    assert!(log.contains("human.turn.rejected"), "{log}");
    t.typed(words, 5);
    assert!(t.told().unwrap().contains("No, wait."));
    // The same words of another session keep that record.
    let t = Talk::new();
    t.held(words, 5);
    t.waited(words, 5, json!({"origin": {"kind": "peer"}}));
    assert_eq!(t.told(), None);
}

/// Rows in which something else stands beside the words.
#[test]
fn words_beside_something_else_in_one_row_are_shown() {
    let command = "<command-name>/compact</command-name><command-args></command-args>";
    let answer = json!({"type": "tool_result", "tool_use_id": "toolu_1", "content": "Done."});
    let text = |x: &str| json!({"type": "text", "text": x});
    let quoted = "Wait. The line <system-reminder> stands in the file, so stop.";
    let rows = [
        (json!([text(command), text("Wait, not yet.")]), "Wait, not yet."),
        (json!(format!("{command} Wait, not yet.")), "Wait, not yet."),
        (json!([answer, text("Wait, not yet.")]), "Wait, not yet."),
        (json!(quoted), quoted),
        (json!(format!("<system-reminder>A note.</system-reminder>\n{quoted}")), quoted),
        (json!("Wait. <system-reminder>Stop here.</system-reminder>"), "Stop here."),
    ];
    for (content, want) in rows {
        let t = Talk::new();
        t.began_a_turn(content.clone(), 5);
        let said = t.told().unwrap_or_default();
        assert!(said.contains(want) && !said.contains("A note."), "{content}: {said}");
    }
}

#[test]
fn a_row_of_the_human_with_a_source_of_the_app_is_shown() {
    let t = Talk::new();
    t.row(json!({"type": "user", "origin": {"kind": "human"}, "promptSource": "system",
        "message": {"role": "user", "content": "Wait, not yet."}}), 5);
    assert!(t.told().unwrap().contains("Wait, not yet."));
}
