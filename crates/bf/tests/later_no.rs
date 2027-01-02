//! A newer message that reads as a no takes back a yes to the gate that is not recorded yet, whichever way the yes would be
//! recorded. Any other message takes nothing back, and no message takes back what is approved.

use crate::common::*;
use crate::light_final::{designed, verify};
use serde_json::{json, Value};
use std::fs;

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const TOLD: &str = "no longer counts";
const AS_IT_IS: &str = "Approve it as it is.";

/// How the human's yes gets into the log.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Word,
    Approve,
    /// Beside another act of the same message.
    Beside,
    Picked,
    Final,
}

/// Who the later message is from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Typed,
    Picked,
    /// Picked for a question that does not name the gate.
    PickedElsewhere,
    /// Picked for a question about a proposed rule.
    PickedOnARule,
    /// In the wrapper that the harness puts around the words of another session.
    OtherSession,
    /// Typed into another session.
    ElsewhereTyped,
    /// A comment on a page: the harness wrote the message, and its transcript says so.
    Comment,
}

/// Each later message, and whether it takes the yes back.
const LATER: &[(From, &str, bool)] = &[
    (From::Typed, "No.", true),
    (From::Typed, "Stop, I do not approve this.", true),
    (From::Typed, "Wait, not yet.", true),
    (From::Typed, "Later.", true),
    (From::Typed, "Please rename the button.", true),
    (From::Typed, "Can you rename the button?", true),
    // Its "not" is a word of refusal, and the words are read no further.
    (From::Typed, "I will not be here tomorrow.", true),
    (From::Typed, "Thanks!", false),
    (From::Typed, "No problem, go ahead.", false),
    (From::Typed, "Do not change anything.", false),
    (From::Typed, "When will it be ready?", false),
    (From::Typed, "Is it not ready?", false),
    (From::Typed, "Not yet, ok?", true),
    (From::Typed, "Wait, is it safe?", true),
    (From::Typed, "Can you wait until Monday?", true),
    (From::Typed, "Can we hold off?", true),
    (From::Typed, "Stop. I do not want RP-1.", true),
    (From::Typed, "Wait. Decline RP-1.", true),
    (From::Typed, "I do not want RP-1.", false),
    (From::Typed, "No, I do not want RP-1.", false),
    (From::Typed, "Don't forget to update the changelog.", true),
    (From::Typed, "Pause.", true),
    (From::Typed, "Forget it.", true),
    (From::Typed, "I changed my mind.", true),
    (From::Typed, "I changed my mind about lunch.", false),
    (From::Typed, "Stop.", true),
    (From::Typed, "Wait.", true),
    (From::Typed, "Hold on.", true),
    (From::Typed, "Cancel.", true),
    (From::Picked, "No", true),
    (From::Picked, "Not yet", true),
    (From::Picked, "Yes", false),
    (From::PickedElsewhere, "No", false),
    (From::PickedElsewhere, "Not yet", false),
    (From::PickedOnARule, "No", false),
    (From::PickedOnARule, "No, never", false),
    (From::OtherSession, "No, wait.", false),
    (From::ElsewhereTyped, "No, wait.", false),
    (From::Comment, "Please rename the button.", false),
];

/// An intent with a record, and the gate opened and not yet shown.
fn opened() -> Fx {
    Fx::kept("later_no::opened", new_opened)
}

/// The same, built through every call.
fn new_opened() -> Fx {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx
}

fn row(fx: &Fx, gate: &str) -> Value {
    let all = fx.must(&["gate", "list", "--json"]).json();
    let mut rows = all["items"].as_array().unwrap().iter();
    rows.rfind(|g| g["name"] == gate).unwrap().clone()
}

fn pick(fx: &Fx, question: &str, answer: &str) -> Out {
    let payload = json!({"session_id": SESSION, "cwd": fx.root.to_string_lossy(),
        "transcript_path": fx.transcript_root().join("transcript.jsonl").to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "tool_input": {"questions": [{"question": question}]},
        "tool_response": {"answers": {question: answer}}, "tool_use_id": format!("toolu_{}", fx.intent_log_lines().len())});
    fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string())
}

fn prompted(fx: &Fx, session: &str, id: &str, text: &str) -> Out {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy(), "prompt_id": id,
        "transcript_path": fx.transcript_root().join(format!("{session}.jsonl")).to_string_lossy(),
        "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
    fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string())
}

fn send(fx: &Fx, from: From, text: &str) -> Out {
    let o = match from {
        From::Typed => fx.human(text),
        From::Picked => pick(fx, "Shall I go on with the gate plan or the gate done?", text),
        From::PickedElsewhere => pick(fx, "Shall I tidy the readme too?", text),
        From::PickedOnARule => pick(fx, "Do you want RP-1?", text),
        From::OtherSession => {
            fx.human(&format!("<cross-session-message from=\"x\">{text}</cross-session-message>"))
        }
        From::ElsewhereTyped => prompted(fx, "0b6f1c3e-dddd-bbbb-cccc-1234567890ab", "p-1", text),
        From::Comment => {
            let line = json!({"type": "user", "promptId": "p-2", "promptSource": "system",
                "message": {"role": "user", "content": text}});
            fs::write(fx.transcript_root().join(format!("{SESSION}.jsonl")), format!("{line}\n")).unwrap();
            prompted(fx, SESSION, "p-2", text)
        }
    };
    assert_eq!(o.code, 0, "{from:?} {text}: {}", o.all());
    o
}

/// The human says yes. Gives the command that records it.
fn yes(fx: &Fx, way: Way) -> Vec<&'static str> {
    let said = match way {
        Way::Beside => "Yes, I like the plan. I am away for the day.",
        _ => "Yes, I like the plan.",
    };
    let o = match way {
        Way::Picked => pick(fx, "Do you approve the gate plan?", said),
        _ => fx.human(said),
    };
    assert_eq!(o.code, 0, "{}", o.all());
    match way {
        Way::Word | Way::Picked => vec!["word", "--gate", "plan", "--quote", said],
        Way::Beside => vec!["word", "--gate", "plan", "--quote", said, "--absent"],
        Way::Approve => vec!["gate", "approve", "plan", "--quote", said],
        Way::Final => vec!["gate", "approve", "done", "--quote", said],
    }
}

/// The gate of the way, opened and not yet shown.
fn before_the_page(way: Way) -> Fx {
    if way != Way::Final {
        return opened();
    }
    Fx::kept("later_no::before_the_page", new_before_the_page)
}

/// The final gate opened on a verified design, built through every call.
fn new_before_the_page() -> Fx {
    let fx = designed();
    let p = fx.project();
    verify(&fx, &p, &[]);
    bf::flowcmd::gate::open_at(&mut bf::statecache::Cx::new(&p), "done", "final", None, &[]).unwrap();
    fx
}

fn show(fx: &Fx, way: Way) -> &'static str {
    let gate = if way == Way::Final { "done" } else { "plan" };
    fx.must(&["page", "set", &format!("gate-{gate}"), "https://example.com/pages/x"]);
    gate
}

/// Every later message on a yes that is recorded this way: typed before the page was shown, before the yes is used and after
/// that. Only the second can take it back.
fn table(way: Way) {
    for (from, text, takes_back) in LATER {
        let at = format!("{way:?}, {from:?} {text}");
        let fx = before_the_page(way);
        send(&fx, *from, text);
        let gate = show(&fx, way);
        let command = yes(&fx, way);
        send(&fx, *from, text);
        let o = fx.bf(&command);
        assert_eq!(o.code, if *takes_back { 2 } else { 0 }, "{at}: {}", o.all());
        if *takes_back {
            assert!(o.stderr.contains(TOLD) && o.stderr.contains(text) && o.stderr.contains(AS_IT_IS), "{at}: {}", o.all());
            assert_four_parts(&o.stderr);
            assert_eq!(row(&fx, gate)["state"], "turned_down", "{at}");
            // A second try is told the same.
            let lines = fx.intent_log_lines().len();
            let again = fx.bf(&command);
            assert_eq!(fx.intent_log_lines().len(), lines, "{at}");
            assert!(again.code == 2 && again.stderr.contains(text) && again.stderr.contains(AS_IT_IS), "{at}: {}", again.all());
            fx.human(AS_IT_IS);
            fx.must(&["word", "--gate", gate, "--quote", AS_IT_IS]);
        }
        assert_eq!(row(&fx, gate)["state"], "approved", "{at}");
        // Used by now: the engine takes nothing back and writes nothing of it.
        let before = fx.intent_log_lines().iter().filter(|l| l["kind"] == "word.recorded").count();
        send(&fx, *from, text);
        assert_eq!(row(&fx, gate)["state"], "approved", "{at}");
        let after = fx.intent_log_lines().iter().filter(|l| l["kind"] == "word.recorded").count();
        assert_eq!(before, after, "{at}");
    }
}

#[test]
fn a_yes_recorded_with_word() {
    table(Way::Word);
}

#[test]
fn a_yes_recorded_with_gate_approve() {
    table(Way::Approve);
}

#[test]
fn a_yes_recorded_beside_another_act() {
    table(Way::Beside);
}

#[test]
fn a_yes_picked_in_a_question_box() {
    table(Way::Picked);
}

#[test]
fn a_yes_to_a_final_gate() {
    table(Way::Final);
}

/// The list of the gates and the next page say that a later message took the yes back, until there is a new one.
#[test]
fn the_page_says_that_the_yes_was_taken_back() {
    let fx = opened();
    show(&fx, Way::Word);
    let command = yes(&fx, Way::Word);
    fx.human("Wait, not yet.");
    assert_eq!(fx.bf(&command).code, 2);
    assert!(fx.must(&["gate", "list"]).stdout.contains("took their yes back"));
    assert!(fx.must(&["next"]).stdout.contains("took their yes to the gate plan back"));
    let page = |fx: &Fx| {
        let opened = fx.must(&["gate", "open", "plan", "--kind", "design", "--json"]).json();
        show(fx, Way::Word);
        fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap()
    };
    assert!(page(&fx).contains("Not approved yet: a later message of yours took your yes to this gate back."));
    fx.human("Yes.");
    fx.must(&["word", "--gate", "plan", "--quote", "Yes."]);
    assert!(!page(&fx).contains("Not approved yet"));
}

/// After a yes that was recorded and does not count, because the files changed, the last answer is the no, and the page names it.
#[test]
fn a_no_after_a_yes_that_did_not_count_is_what_the_page_names() {
    for (later, says) in [("Wait, not yet.", "took your yes to this gate back"), ("Thanks!", "because the files changed")] {
        let fx = before_the_page(Way::Final);
        show(&fx, Way::Final);
        fs::write(fx.root.join("late.txt"), "nobody verified this\n").unwrap();
        git(&fx.root, &["add", "late.txt"]);
        git(&fx.root, &["commit", "-q", "-m", "late"]);
        let command = yes(&fx, Way::Final);
        fx.must(&command);
        assert_eq!(row(&fx, "done")["state"], "outdated");
        fx.human(later);
        let p = fx.project();
        verify(&fx, &p, &[]);
        let opened = bf::flowcmd::gate::open_at(&mut bf::statecache::Cx::new(&p), "done", "final", None, &[]).unwrap();
        let page = crate::final_article::own_page(&opened.data_json);
        assert_eq!(page.matches("Not approved yet").count(), 1, "{later}: {page}");
        assert!(page.contains(says), "{later}: {page}");
    }
}

/// A no to another gate that waits is about that one, and an older no to this gate is still found behind it.
#[test]
fn a_no_to_another_gate_takes_nothing_back() {
    for (first, second, code) in [
        ("The gate look is not approved.", "", 0),
        ("Wait with the gate look.", "", 0),
        ("look: not yet.", "", 0),
        ("Wait, not yet.", "The gate look is not approved.", 2),
        ("The gates plan and look are not approved.", "", 2),
        ("Not yet.", "", 2),
    ] {
        let fx = opened();
        show(&fx, Way::Word);
        fx.must(&["gate", "open", "look", "--kind", "look"]);
        fx.must(&["page", "set", "gate-look", "https://example.com/pages/look"]);
        fx.human("Yes, I approve the gate plan.");
        for later in [first, second].into_iter().filter(|x| !x.is_empty()) {
            fx.human(later);
        }
        let o = fx.bf(&["word", "--gate", "plan", "--quote", "Yes, I approve the gate plan."]);
        assert_eq!(o.code, code, "{first} {second}: {}", o.all());
        assert!(code == 0 || o.stderr.contains(first), "{first} {second}: {}", o.all());
        let plan = if code == 0 { "approved" } else { "turned_down" };
        assert_eq!(row(&fx, "plan")["state"], plan, "{first} {second}");
        assert_eq!(row(&fx, "look")["state"], "waiting_word", "{first} {second}");
    }
}

const YES: &str = "Yes, I approve the gate plan.";

/// The gate plan waits for the word, and the gate look is in this state.
pub fn beside_look(state: &str) -> Fx {
    let fx = opened();
    show(&fx, Way::Word);
    fx.must(&["gate", "open", "look", "--kind", "look"]);
    if state != "waiting_page" {
        fx.must(&["page", "set", "gate-look", "https://example.com/pages/look"]);
    }
    if state == "approved" {
        fx.human("I approve the gate look.");
        fx.must(&["word", "--gate", "look", "--quote", "I approve the gate look."]);
    }
    assert_eq!(row(&fx, "look")["state"], state);
    fx
}

/// A plain no to another gate is no no to this one, in whatever state the other is, whether the message is quoted for this
/// gate or stands behind an older yes.
#[test]
fn a_plain_no_to_another_gate_is_about_that_gate_in_any_state() {
    for state in ["waiting_page", "waiting_word", "approved"] {
        for text in [
            "No. The gate look is not approved.",
            "No, the gate look is not approved.",
            "No.\nThe gate look is not approved.",
            "The look gate isn\u{2019}t approved yet.",
            "No! I do not approve the gate `look`.",
            "look: not yet.",
        ] {
            let fx = beside_look(state);
            fx.human(YES);
            fx.human(text);
            for command in [["word", "--gate"], ["gate", "approve"]] {
                let o = fx.bf(&[&command[..], &["plan", "--quote", text]].concat());
                assert_eq!(o.code, 2, "{state}, {text}: {}", o.all());
                assert_eq!(row(&fx, "plan")["state"], "waiting_word", "{state}, {text}: {}", o.all());
            }
            let o = fx.bf(&["word", "--gate", "plan", "--quote", YES]);
            assert_eq!(o.code, 0, "{state}, {text}: {}", o.all());
            assert_eq!(row(&fx, "plan")["state"], "approved", "{state}, {text}");
            assert_eq!(row(&fx, "look")["state"], state, "{text}");
        }
        for text in ["Approved.", "No problem, I approve the gate plan."] {
            let fx = beside_look(state);
            fx.human(text);
            fx.must(&["word", "--gate", "plan", "--quote", text]);
        }
    }
}

/// Whatever else such a message holds, the older yes is refused as it was before that rule: a no that can be about this gate
/// too, a change on a line of its own, and a bare "No" beside a yes to the other gate.
#[test]
fn a_no_that_is_not_only_about_another_gate_still_takes_the_yes_back() {
    let all = ["waiting_page", "waiting_word", "approved"];
    let not_waiting = ["waiting_page", "approved"];
    let of = |states: &[&'static str], texts: &[&'static str]| {
        let each = states.iter().flat_map(|s| texts.iter().map(|t| (*s, *t)));
        each.collect::<Vec<_>>()
    };
    let everywhere = of(&all, &[
        "Thanks.\nRename the button.",
        "Looks good.\nAdd a footer.",
        "I do not want RP-1.\nStop.",
        "No. And the gate look is not approved.",
        "No. Neither the gate look nor this one is approved.",
        "No. The gate look is fine.",
        "No gate is approved. The gate look is not approved.",
        "The gate look is not approved. Rename the button.",
        "The gates plan and look are not approved.",
        "Yes, but rename the button. The gate look is not approved.",
        "I do not approve this. The gate look is not approved.",
    ]);
    let elsewhere = of(&not_waiting, &[
        "I approved the gate look but not this one.",
        "The gate look is fine but this one is not approved.",
        "No, and the gate look is not approved either.",
        "Wait until the look gate is approved.",
        "Wait for the gate look.",
        "The gate look is fine. No.",
        "The gate look is not approved. No.",
        "The gate look is not approved.\nNo.",
        "No. The gate look is not approved. No.",
        "look: no. No.",
        "No, have another look at the look gate again.",
        "Is the gate look not approved? Wait.",
    ]);
    for (state, text) in everywhere.into_iter().chain(elsewhere) {
        let fx = beside_look(state);
        fx.human(YES);
        fx.human(text);
        let o = fx.bf(&["word", "--gate", "plan", "--quote", YES]);
        assert_eq!(o.code, 2, "{state}, {text}: {}", o.all());
        assert!(o.stderr.contains(TOLD), "{state}, {text}: {}", o.all());
        assert_eq!(row(&fx, "plan")["state"], "turned_down", "{state}, {text}");
    }
    for text in ["Thanks.\nRename the button.", "No. And the gate look is not approved."] {
        let fx = with_a_list();
        fx.human("Keep D-1.");
        fx.human(text);
        let o = fx.bf(&["word", "--keep", "D-1", "--quote", "Keep D-1."]);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
    }
}

/// The refusal names the other gate, and once its page is linked a new no is recorded there alone.
#[test]
fn the_refusal_of_a_no_to_another_gate_names_that_gate() {
    let no = "No. The gate look is not approved.";
    let fx = beside_look("waiting_page");
    fx.human(no);
    let o = fx.bf(&["word", "--gate", "plan", "--quote", no]);
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("about the gate `look`") && o.stderr.contains("Nothing is recorded"), "{}", o.stderr);
    fx.must(&["page", "set", "gate-look", "https://example.com/pages/look"]);
    fx.human(no);
    assert_eq!(fx.bf(&["word", "--gate", "look", "--quote", no]).code, 2);
    assert_eq!(row(&fx, "look")["state"], "turned_down");
    assert_eq!(row(&fx, "plan")["state"], "waiting_word");
}

/// An approved gate takes no no any more, so no step tells to record one there, and the step that is told works.
#[test]
fn the_refusal_of_a_no_to_an_approved_gate_names_a_step_that_works() {
    let no = "No. The gate look is not approved.";
    let fx = beside_look("approved");
    fx.human(no);
    let o = fx.bf(&["word", "--gate", "plan", "--quote", no]);
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("approved already") && !o.stderr.contains("bf word --gate look"), "{}", o.stderr);
    assert!(o.stderr.contains("bf gate open look"), "{}", o.stderr);
    fx.must(&["gate", "open", "look", "--kind", "look"]);
    assert_eq!(row(&fx, "plan")["state"], "waiting_word");
}

/// A question behind a yes is on record as a no, although a question alone takes nothing back. The older yes is refused with
/// its words, and no try writes a line.
#[test]
fn a_no_on_record_refuses_the_older_yes_and_writes_nothing() {
    for message in ["Yes, is it safe?", "Yes, but not the footer.", "Yes, but rename the button."] {
        let fx = opened();
        show(&fx, Way::Word);
        let command = yes(&fx, Way::Word);
        fx.human(message);
        assert_eq!(fx.bf(&["word", "--gate", "plan", "--quote", message]).code, 2);
        let lines = fx.intent_log_lines().len();
        for _ in 0..2 {
            let o = fx.bf(&command);
            assert!(o.code == 2 && o.stderr.contains(message) && o.stderr.contains(AS_IT_IS), "{message}: {}", o.all());
        }
        assert_eq!(fx.intent_log_lines().len(), lines, "{message}");
    }
}

fn decide_on_tabs(fx: &Fx) {
    fx.must(&["decision", "add", "--important", "--what", "Tabs.", "--why", "Short.", "--undo", "Spaces.", "--redo-cost", "An hour."]);
}

/// An approved plan, then a new promise and two decisions on the list that the human was shown, and a strict judge.
pub fn with_a_list() -> Fx {
    let fx = opened();
    show(&fx, Way::Word);
    let command = yes(&fx, Way::Word);
    fx.must(&command);
    let file = fx.project().records_dir().join("design.md");
    fs::write(&file, "# Design\n\n- N-1 | promise | The page loads.\n- N-2 | promise | It works offline.\n").unwrap();
    decide_on_tabs(&fx);
    decide_on_tabs(&fx);
    fx.must(&["judge", "mode", "strict"]);
    let o = fx.in_harness("", &["next"]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

/// The same check for a yes that approves no gate: what each option agrees to, and what a later message takes back of it.
#[test]
fn a_yes_that_approves_no_gate_is_taken_back_too() {
    const YES: &str = "Yes, that is good.";
    let options: [(&[&str], &str, &str); 4] = [
        (&["--change", "N-2"], "N-2", "N-2"),
        (&["--keep", "D-1"], "D-1", "D-1"),
        (&["--seen"], "the list as seen", "D-1"),
        (&["--loosen-judge"], "a less strict judge", ""),
    ];
    for (option, what, own) in options {
        let named = format!("{own}: not yet.");
        let mut later = vec![("Wait, not yet.", true), ("Forget it.", true), ("Thanks!", false), ("I do not want RP-1.", false), ("N-1: not yet.", false)];
        if !own.is_empty() {
            later.push((&named, true));
        }
        for (text, takes_back) in later {
            let at = format!("{option:?} {text}");
            let fx = with_a_list();
            fx.human(YES);
            fx.human(text);
            let lines = fx.intent_log_lines().len();
            let o = fx.bf(&[&["word", "--quote", YES][..], option].concat());
            assert_eq!(o.code, if takes_back { 2 } else { 0 }, "{at}: {}", o.all());
            if takes_back {
                assert_four_parts(&o.stderr);
                assert!([text, what, AS_IT_IS, TOLD].iter().all(|x| o.stderr.contains(x)), "{at}: {}", o.all());
                assert_eq!(fx.intent_log_lines().len(), lines, "{at}");
                fx.human(AS_IT_IS);
                fx.must(&[&["word", "--quote", AS_IT_IS][..], option].concat());
            }
        }
    }
}

/// The refusal shows a picked no with its question.
#[test]
fn a_picked_no_is_quoted_with_its_question() {
    let fx = opened();
    show(&fx, Way::Word);
    let command = yes(&fx, Way::Word);
    pick(&fx, "Shall I start with the plan now?", "Not yet");
    let o = fx.bf(&command);
    let says = "\"Not yet\" as the answer to \"Shall I start with the plan now?\"";
    assert!(o.code == 2 && o.stderr.contains(says), "{}", o.all());
}

/// The name of another gate can be an everyday word. Only where it stands as the name of a gate is the message about that gate.
#[test]
fn a_gate_with_an_everyday_name_hides_no_no() {
    let cancels = [
        ("look", "Stop, I do not approve this, have a look."),
        ("look", "Not yet, I want to look at it once more."),
        ("look", "Wait, look at the gate plan first."),
        ("final", "Not yet, the final wording is missing."),
        ("final", "No, nothing is final."),
        ("design", "Stop, I do not like the design."),
        ("design", "Wait, the design: is it done?"),
        ("look", "Stop, I do not approve this. Show me the gate look first."),
        ("look", "Wait. I have to see the look gate first."),
        ("look", "I do not approve this, show me the gate look first."),
        ("look", "The gate look is fine. The gate plan is not approved."),
    ];
    let all = ["look", "final", "design"].into_iter();
    let passes = all.flat_map(|name| {
        let said = [
            format!("The gate {name} is not approved."),
            format!("The {name} gate has to wait."),
            format!("Not yet for the gate `{name}`."),
            format!("{name}: not yet."),
            format!("{name}: not yet, wait with it."),
            format!("No, the gate {name} is not approved."),
            format!("I approve the gate plan. The gate {name} is not approved."),
        ];
        said.map(|text| (name, text, 0))
    });
    for (other, text, code) in cancels.map(|(n, t)| (n, t.to_string(), 2)).into_iter().chain(passes) {
        let fx = opened();
        show(&fx, Way::Word);
        fx.must(&["gate", "open", other, "--kind", "look"]);
        fx.must(&["page", "set", &format!("gate-{other}"), "https://example.com/pages/other"]);
        fx.human("Yes, I approve the gate plan.");
        fx.human(&text);
        let o = fx.bf(&["word", "--gate", "plan", "--quote", "Yes, I approve the gate plan."]);
        assert_eq!(o.code, code, "{other}, {text}: {}", o.all());
        assert_eq!(row(&fx, "plan")["approved"], code == 0, "{other}, {text}");
        assert_eq!(row(&fx, other)["state"], "waiting_word", "{other}, {text}");
    }
}

/// A no that was recorded for something else already takes the yes back too.
#[test]
fn a_no_that_is_used_up_still_takes_the_yes_back() {
    let fx = opened();
    show(&fx, Way::Word);
    let command = yes(&fx, Way::Word);
    fx.human("No, wait. I am away.");
    fx.must(&["word", "--absent", "--quote", "I am away"]);
    let o = fx.bf(&command);
    assert!(o.code == 2 && o.stderr.contains("No, wait. I am away.") && o.stderr.contains(AS_IT_IS), "{}", o.all());
    assert_eq!(row(&fx, "plan")["approved"], false);
}

/// A redo that is recorded is settled: an older "I saw the list" closes the rest of the list, and the entry stays open. Not
/// recorded, or with more in it than the redo, the message still takes that yes back.
#[test]
fn a_recorded_redo_leaves_the_list_as_seen() {
    const SEEN: &str = "I saw the list.";
    // The message, what the command records of it, whether the redo is done by then, and whether the yes stands.
    for (text, redone, is_done, stands) in [
        ("Redo D-2.", &["D-2"][..], false, true),
        ("Redo D-2.", &["D-2"], true, true),
        ("No, please redo D-2. Thanks!", &["D-2"], false, true),
        ("Redo D-1 and D-2.", &["D-1", "D-2"], false, true),
        ("Redo N-2.", &["N-2"], false, true),
        ("Redo D-2.", &[], false, false),
        ("Redo D-2: use spaces instead.", &["D-2"], false, false),
        ("Redo D-2: I haven't gone through the remaining ones.", &["D-2"], false, false),
        ("Redo D-1 and D-2.", &["D-2"], false, false),
        ("Redo D-2. I have not seen the rest.", &["D-2"], false, false),
        ("Wait. Redo D-2.", &["D-2"], false, false),
        ("Redo D-2. D-1: not yet.", &["D-2"], false, false),
        ("Redo D-2 and I have not seen the rest.", &["D-2"], false, false),
        ("Redo D-2: the whole list has to wait.", &["D-2"], false, false),
        ("Redo D-2 and do not close the others.", &["D-2"], false, false),
        ("I take it back and redo D-2.", &["D-2"], false, false),
        ("Redo D-2 and all the others.", &["D-2"], false, false),
        ("Redo D-2. Nothing on the list is fine.", &["D-2"], false, false),
        ("Redo D-2: spaces. The others stay open.", &["D-2"], false, false),
        ("Redo D-2: same for D-1.", &["D-2"], false, false),
    ] {
        let at = format!("{text} {redone:?} {is_done}");
        let fx = with_a_list();
        fx.human(SEEN);
        fx.human(text);
        if !redone.is_empty() {
            let o = fx.bf(&["word", "--redo", &redone.join(","), "--quote", text]);
            assert_eq!(o.code, 0, "{at}: {}", o.all());
        }
        if is_done {
            fx.must(&["decision", "redone", "D-2"]);
        }
        let o = fx.bf(&["word", "--seen", "--quote", SEEN]);
        assert_eq!(o.code, if stands { 0 } else { 2 }, "{at}: {}", o.all());
        let list = fx.must(&["decision", "list"]).stdout;
        for id in ["D-1", "D-2"] {
            let is_open = !stands || redone.contains(&id);
            assert_eq!(list.contains(&format!("{id}:")), is_open, "{at}: {id} in {list}");
        }
        assert!(stands || o.stderr.contains(TOLD), "{at}: {}", o.all());
    }
    // A yes to the entry itself is taken back by its redo all the same.
    let fx = with_a_list();
    for text in ["Keep D-2.", "Redo D-2."] {
        fx.human(text);
    }
    fx.must(&["word", "--redo", "D-2", "--quote", "Redo D-2."]);
    let o = fx.bf(&["word", "--keep", "D-2", "--quote", "Keep D-2."]);
    assert!(o.code == 2 && o.stderr.contains(TOLD), "{}", o.all());
}

/// An older engine recorded a yes that a newer message had taken back. The log reads as it did then.
#[test]
fn an_old_log_reads_as_before() {
    let fx = opened();
    show(&fx, Way::Word);
    yes(&fx, Way::Word);
    fx.human("No.");
    let turn = fx.intent_log_lines().iter().rfind(|l| l["text"] == "Yes, I like the plan.").unwrap()["seq"].as_u64().unwrap();
    let act = bf::flow::decide::Act::ApproveGate { gate: "plan".into(), except: Vec::new() };
    let line = bf::flowcmd::events::word_recorded(turn, "Yes, I like the plan.", 0, &[act]);
    let mut cx = bf::statecache::Cx::new(&fx.project());
    bf::flowcmd::gather::append(&mut cx, vec![("word.recorded".into(), line)]).unwrap();
    assert_eq!(row(&fx, "plan")["state"], "approved");
}
