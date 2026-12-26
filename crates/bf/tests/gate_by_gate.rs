//! A message is judged gate by gate: a sentence that names another gate says nothing of this one, and a sentence that names
//! no gate is about the gate that the command names.

use crate::common::*;
use serde_json::Value;
use std::fs;

const YES: &str = "Yes, I approve the gate plan.";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    Yes,
    No,
    NotYet,
    Change,
}
use Says::*;

const ALL: [Says; 4] = [Yes, No, NotYet, Change];

fn named(says: Says, gate: &str) -> String {
    match says {
        Yes => format!("I approve the gate {gate}."),
        No => format!("The gate {gate} is not approved."),
        NotYet => format!("Not yet for the gate {gate}."),
        Change => format!("Rename the button on the gate {gate}."),
    }
}

fn unnamed(says: Says) -> String {
    let text = match says {
        Yes => "I like it, approved.",
        No => "I do not approve this.",
        NotYet => "Not yet.",
        Change => "Rename the button.",
    };
    text.to_string()
}

/// Two gates that wait for the human's word.
fn two_gates() -> Fx {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
    for (gate, kind) in [("plan", "design"), ("look", "look")] {
        fx.must(&["gate", "open", gate, "--kind", kind]);
        fx.must(&["page", "set", &format!("gate-{gate}"), "https://example.com/pages/x"]);
    }
    fx
}

fn state(fx: &Fx, gate: &str) -> String {
    let all = fx.must(&["gate", "list", "--json"]).json();
    let mut rows = all["items"].as_array().unwrap().iter();
    let row: &Value = rows.rfind(|g| g["name"] == gate).unwrap();
    row["state"].as_str().unwrap().to_string()
}

fn word(fx: &Fx, gate: &str, quote: &str) -> Out {
    fx.bf(&["word", "--gate", gate, "--quote", quote])
}

/// What the gate that the command does not name stands at: a plain no is recorded for it, and a change is not.
fn beside(says: Says) -> &'static str {
    match says {
        No | NotYet => "turned_down",
        Yes | Change => "waiting_word",
    }
}

/// What a gate stands at after its answer was recorded. "Not yet" holds no yes back, so it leaves the gate waiting.
fn after(says: Says) -> &'static str {
    match says {
        Yes => "approved",
        No | Change => "turned_down",
        NotYet => "waiting_word",
    }
}

/// Every answer to look beside this answer to plan, in both orders, with plan named and not.
fn table(plan: Says) {
    let mut wrong = Vec::new();
    for look in ALL {
        for is_named in [true, false] {
            let own = if is_named { named(plan, "plan") } else { unnamed(plan) };
            let other = named(look, "look");
            for text in [format!("{own} {other}"), format!("{other}\n{own}")] {
                let fx = two_gates();
                fx.human(&text);
                let o = word(&fx, "plan", &text);
                // A yes that names no gate is about look where that one has a yes.
                let unclear = !is_named && plan == Yes && look == Yes;
                // A message is recorded once, so the command on the gate with the yes records both.
                let waits_for_look = is_named && plan != Yes && look == Yes;
                let expected = match () {
                    _ if unclear || waits_for_look => ["waiting_word"; 2],
                    // One message approves one gate, as before.
                    _ if look == Yes => [after(plan), "waiting_word"],
                    _ if plan == NotYet && (!is_named || look == NotYet) => ["waiting_word"; 2],
                    _ if plan == NotYet => ["turned_down", beside(look)],
                    _ => [after(plan), beside(look)],
                };
                let mut check = |what: &str, got: [String; 2], expected: [&str; 2], code: i32, o: &Out| {
                    if got != expected || o.code != code {
                        wrong.push(format!("{what} | {text:?}: {got:?}, not {expected:?}\n{}", o.all()));
                    }
                };
                let states = |fx: &Fx| [state(fx, "plan"), state(fx, "look")];
                let code = if expected[0] == "approved" { 0 } else { 2 };
                check("plan", states(&fx), expected, code, &o);
                if waits_for_look {
                    let o = word(&fx, "look", &text);
                    check("then look", states(&fx), [beside(plan), "approved"], 0, &o);
                }
                // An older yes to plan stands unless the message says a no of plan.
                let fx = two_gates();
                fx.human(YES);
                fx.human(&text);
                let o = word(&fx, "plan", YES);
                let got = state(&fx, "plan");
                let is_yes = got == "approved" && o.code == 0;
                if is_yes != (plan == Yes) || (!is_yes && o.code != 2) {
                    wrong.push(format!("older yes | {text:?}: {got}\n{}", o.all()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_yes_to_this_gate_beside_each_answer_to_another() {
    table(Yes);
}

#[test]
fn a_no_to_this_gate_beside_each_answer_to_another() {
    table(No);
}

#[test]
fn a_not_yet_to_this_gate_beside_each_answer_to_another() {
    table(NotYet);
}

#[test]
fn a_change_to_this_gate_beside_each_answer_to_another() {
    table(Change);
}

/// Both answers in one sentence, and what must not be cut: whether plan is approved, and what look stands at then.
#[test]
fn answers_in_one_sentence_are_told_apart_only_where_each_gate_has_its_own() {
    for (text, plan, look) in [
        ("I approve the gate plan, but not the gate look.", "approved", "turned_down"),
        ("I approve the gate plan but the gate look is not approved.", "approved", "turned_down"),
        ("The gate look is not approved, the gate plan is approved.", "approved", "turned_down"),
        ("plan: approved. look: no.", "approved", "turned_down"),
        ("Approved. The gate look is not approved.", "approved", "turned_down"),
        // A question is no plain sentence on the other gate, so its "not" holds the yes back.
        ("I approve the gate plan. Is the gate look not approved?", "turned_down", "waiting_word"),
        ("I approve the gate plan.\nThe gate look is not approved.", "approved", "turned_down"),
        ("I approve the gates plan and look.", "approved", "waiting_word"),
        ("The gate plan, the gate look and the page are not approved.", "turned_down", "waiting_word"),
        ("The gate plan and the gate look are not approved.", "turned_down", "waiting_word"),
        ("The gate look is not approved, and neither is the gate plan.", "turned_down", "waiting_word"),
        ("The gate look is approved but this one is not.", "waiting_word", "waiting_word"),
        ("Yes. The gate look is approved.", "waiting_word", "waiting_word"),
        ("The gate look is approved. Approved.", "waiting_word", "waiting_word"),
        ("I approve the gate plan once the gate look is approved.", "turned_down", "waiting_word"),
    ] {
        let fx = two_gates();
        fx.human(text);
        let o = word(&fx, "plan", text);
        assert_eq!([state(&fx, "plan"), state(&fx, "look")], [plan, look], "{text}: {}", o.all());
        assert_eq!(o.code == 0, plan == "approved", "{text}: {}", o.all());
    }
}

/// What stands beside another gate in one sentence, and is no bare "No", still takes an older yes to this gate back.
#[test]
fn a_no_beside_another_gate_in_one_sentence_is_not_lost() {
    for (text, code) in [
        ("I do not approve it, the gate look is not approved.", 2),
        ("The gate look is not approved, rename the button.", 2),
        ("Not yet, the gate look is not approved.", 2),
        ("Forget it, the gate look is fine.", 2),
        ("Stop, the gate look is fine.", 2),
        ("The gate look is not approved, and the rest is not good.", 2),
        ("Thanks, the gate look is not approved.", 0),
        ("No, the gate look is not approved.", 0),
        ("look: not yet, wait with it.", 0),
    ] {
        let fx = two_gates();
        fx.human(YES);
        fx.human(text);
        let o = word(&fx, "plan", YES);
        assert_eq!(o.code, code, "{text}: {}", o.all());
    }
}

/// Only a plain sentence on the other gate is one on that gate alone. Any other keeps its no for plan, whether it is quoted
/// or stands behind an older yes, and look keeps waiting.
#[test]
fn a_sentence_in_no_known_form_stays_with_the_gate_in_hand() {
    for text in [
        "Rename the title to match the gate look.",
        "Not without the gate look.",
        "Hold it while the gate look is open.",
        "It is not what I approved at the look gate.",
        "Wait for the gate look.",
        "The gate look is not approved. Neither is this.",
        "The gate look is not approved. I take it back.",
        "The gate look is not approved. The same goes for this one.",
        "The gate look is approved. Not without the gate look.",
        "And the gate look is not approved. Stop.",
        "The gate look is not approved. I decline.",
        "The gate look is approved. I withdraw my approval.",
        "Not yet, the gate look is approved.",
        "Not yet the gate look is approved.",
        "Not yet - the gate look is approved.",
        "Not yet: the gate look is approved.",
        "Not yet (the gate look is approved).",
        "The gate look is approved, not yet.",
    ] {
        for before in ["", "Approved. "] {
            let text = format!("{before}{text}");
            let fx = two_gates();
            fx.human(&text);
            let o = word(&fx, "plan", &text);
            assert!(o.code == 2 && state(&fx, "plan") != "approved", "{text}: {}", o.all());
            // The plain no to look is recorded there where the word records one to plan.
            let look = if text.contains("The gate look is not approved.") { ["waiting_word", "turned_down"] } else { ["waiting_word"; 2] };
            assert!(look.contains(&state(&fx, "look").as_str()), "{text}");
        }
    }
    // Trunk's reading leaves out a part that names a waiting gate, so an older yes is looked at beside one that waits for its page.
    for text in [
        "Rename the title to match the gate look.",
        "Not without the gate look.",
        "Hold it while the gate look is open, not now.",
        "It is not what I approved at the look gate.",
        "The gate look is not approved. Neither is this.",
        "The gate look is not approved. I take it back.",
        "Not yet, the gate look is approved.",
        "Not yet - the gate look is approved.",
        "The gate look is approved, not yet.",
    ] {
        let fx = Fx::light_intent();
        fs::create_dir_all(fx.project().records_dir()).unwrap();
        fs::write(fx.project().records_dir().join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
        fx.must(&["gate", "open", "plan", "--kind", "design"]);
        fx.must(&["page", "set", "gate-plan", "https://example.com/pages/x"]);
        fx.must(&["gate", "open", "look", "--kind", "look"]);
        fx.human(YES);
        fx.human(text);
        let o = word(&fx, "plan", YES);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
    }
    for text in ["The gate look is not approved. Neither is this.", "The gate look is not approved. I take it back."] {
        let fx = two_gates();
        fx.human(YES);
        fx.human(text);
        assert_eq!(word(&fx, "plan", YES).code, 2, "{text}");
    }
}

/// A plain no to the gate in hand is recorded there, also behind one to the other gate.
#[test]
fn a_plain_no_to_the_gate_in_hand_is_recorded_beside_another() {
    for (text, plan, look) in [
        ("Not the gate plan. The gate look is not approved.", "turned_down", "turned_down"),
        ("The gate look is not approved. Neither is this.", "turned_down", "turned_down"),
        ("The gate look is not approved. Neither is the gate plan.", "turned_down", "turned_down"),
        ("The gate look is not approved. Neither of us minds.", "waiting_word", "waiting_word"),
        ("Yes to the gate look, no to the gate plan.", "waiting_word", "waiting_word"),
        ("Restore the title of the gate look. Approved.", "waiting_word", "waiting_word"),
    ] {
        let fx = two_gates();
        fx.human(text);
        let o = word(&fx, "plan", text);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        assert_eq!([state(&fx, "plan"), state(&fx, "look")], [plan, look], "{text}: {}", o.all());
        if text.starts_with("Yes to") {
            assert!(o.stderr.contains("bf word --gate look"), "{}", o.stderr);
            assert_eq!(word(&fx, "look", text).code, 0, "{text}");
            assert_eq!([state(&fx, "plan"), state(&fx, "look")], ["turned_down", "approved"], "{text}");
        }
    }
    // With the other gate approved already the no to this one is recorded all the same.
    let fx = two_gates();
    fx.human("I approve the gate look.");
    assert_eq!(word(&fx, "look", "I approve the gate look.").code, 0);
    let text = "Not the gate plan. The gate look is not approved.";
    fx.human(text);
    assert_eq!(word(&fx, "plan", text).code, 2);
    assert_eq!([state(&fx, "plan"), state(&fx, "look")], ["turned_down", "approved"]);
}

/// A message that says yes to this gate again, or nothing of it, takes no older yes back beside a no to another gate,
/// whatever that one waits for.
#[test]
fn a_second_yes_or_a_remark_beside_a_no_to_another_takes_nothing_back() {
    let texts = [
        ("I approve the gate plan too. The gate look is not approved.", true),
        ("The gate look is not approved. The rest is fine too.", true),
        ("The gate look is not approved. Same reason as last time.", true),
        ("The gate look is not approved. I like it too.", true),
        ("The gate look is not approved. You can also start on the plan.", true),
        ("The gate look is not approved. Either colour is fine here.", true),
        ("The gate look is not approved. This looks good as well.", true),
        ("The gate look is not approved. Neither is this.", false),
        ("The gate look is not approved. This neither.", false),
        ("The gate look is not approved. Same here.", false),
        ("The gate look is not approved. I take it back.", false),
        ("No. Rename the button on the gate look.", false),
        ("No. The gate look has to wait.", false),
        ("No. The gate look needs work.", false),
        ("No. Wait with the gate look.", false),
        ("No. The gate look is not approved.", true),
        ("The gate look has to wait. Same here.", false),
        ("The gate look is not approved. Sorry, I take it back.", false),
        ("The gate look is approved. We refuse to approve this.", false),
        ("The gate look is approved. Actually, I decline.", false),
        ("The gate look is approved. We will approve it tomorrow.", false),
        ("I take it back. The gate look is approved.", false),
        ("The gate look has to wait. Neither is this.", false),
        ("Not the gate plan. The gate look is not approved.", false),
    ];
    for state_of_look in ["waiting_page", "waiting_word", "approved"] {
        for (text, stands) in texts {
            let fx = crate::later_no::beside_look(state_of_look);
            fx.human(YES);
            fx.human(text);
            let o = word(&fx, "plan", YES);
            assert_eq!(o.code, if stands { 0 } else { 2 }, "{state_of_look}, {text}: {}", o.all());
            assert_eq!(state(&fx, "plan"), if stands { "approved" } else { "turned_down" }, "{state_of_look}, {text}");
        }
    }
}

/// Words that are no yes approve nothing beside a no to the other gate, although one of them is a word of approval.
#[test]
fn beside_a_no_to_another_gate_only_a_plain_yes_approves() {
    for text in [
        "Good morning. The gate look is not approved.",
        "Fine, let me think. The gate look is not approved.",
        "I would approve it on Monday. The gate look is not approved.",
    ] {
        let fx = two_gates();
        fx.human(text);
        let o = word(&fx, "plan", text);
        assert_eq!([state(&fx, "plan"), state(&fx, "look")], ["waiting_word"; 2], "{text}: {}", o.all());
        assert_eq!(o.code, 2, "{text}");
    }
}

/// A sentence that names look and says no plain no to it records nothing there.
#[test]
fn a_sentence_that_is_no_plain_no_records_none() {
    for other in [
        "I saw the gate look too.",
        "I have no doubt the gate look is good.",
        "I will approve the gate look later.",
        "I approve the gate look later.",
        "The gate look has to wait.",
        "The gate look needs a change.",
        "Is the gate look not approved?",
    ] {
        let text = format!("{other} I approve the gate plan.");
        let fx = two_gates();
        fx.human(&text);
        let o = word(&fx, "plan", &text);
        assert_eq!(state(&fx, "look"), "waiting_word", "{text}: {}", o.all());
    }
}

/// What the command takes from the message besides the gate is judged by the whole message.
#[test]
fn another_act_of_the_command_sees_the_whole_message() {
    for text in [
        "I approve the gate plan. Do not keep D-1 for the gate look.",
        "I approve the gate plan and I do not want D-1. The gate look is not approved.",
        "I approve the gate plan. The gate look is not approved.",
    ] {
        let fx = Fx::light_intent();
        fs::create_dir_all(fx.project().records_dir()).unwrap();
        fs::write(fx.project().records_dir().join("design.md"), "# Design\n\n- N-1 | promise | The page loads.\n").unwrap();
        fx.must(&["decision", "add", "--important", "--what", "Use tabs.", "--why", "Short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
        for (gate, kind) in [("plan", "design"), ("look", "look")] {
            fx.must(&["gate", "open", gate, "--kind", kind]);
            fx.must(&["page", "set", &format!("gate-{gate}"), "https://example.com/pages/x"]);
        }
        fx.human(text);
        let o = fx.bf(&["word", "--gate", "plan", "--keep", "D-1", "--quote", text]);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        assert_ne!(state(&fx, "plan"), "approved", "{text}");
        assert!(fx.must(&["decision", "list"]).stdout.contains("D-1"), "{text}");
    }
}

/// With three gates, a no to the two others is none to plan, and it is recorded for both.
#[test]
fn a_no_to_two_other_gates_is_no_no_to_this_one() {
    for no in ["The gates look and art are not approved.", "The gate look and the gate art are not approved."] {
        let fx = two_gates();
        fx.must(&["gate", "open", "art", "--kind", "look"]);
        fx.must(&["page", "set", "gate-art", "https://example.com/pages/x"]);
        fx.human(YES);
        fx.human(no);
        assert_eq!(word(&fx, "plan", no).code, 2);
        let o = word(&fx, "plan", YES);
        assert_eq!(o.code, 0, "{no}: {}", o.all());
        fx.must(&["gate", "open", "plan", "--kind", "design"]);
        fx.must(&["page", "set", "gate-plan", "https://example.com/pages/x"]);
        let text = format!("I approve the gate plan. {no}");
        fx.human(&text);
        let o = word(&fx, "plan", &text);
        assert_eq!(o.code, 0, "{text}: {}", o.all());
        assert_eq!([state(&fx, "look"), state(&fx, "art")], ["turned_down"; 2], "{text}");
    }
}

/// A gate with a new name after an old one: a plain yes that calls it by the old name is taken as before.
#[test]
fn a_plain_yes_is_not_refused_for_the_name_of_a_gate_that_is_done() {
    for text in ["I approve the plan gate.", "Yes, I like the look gate.", "Approved, the gate plan is fine."] {
        let fx = two_gates();
        for (gate, yes) in [("plan", YES), ("look", "I approve the gate look.")] {
            fx.human(yes);
            assert_eq!(word(&fx, gate, yes).code, 0);
        }
        fx.must(&["gate", "open", "plan-2", "--kind", "design"]);
        fx.must(&["page", "set", "gate-plan-2", "https://example.com/pages/x"]);
        fx.human(text);
        let o = word(&fx, "plan-2", text);
        assert_eq!(o.code, 0, "{text}: {}", o.all());
    }
}

/// The answer names both, and the refusal of the other command names the command that records both.
#[test]
fn one_word_records_the_yes_and_the_no() {
    let text = "I approve the gate plan. The gate look is not approved.";
    let fx = two_gates();
    fx.human("I approve the gate look.");
    fx.human(text);
    let lines = fx.intent_log_lines().len();
    let o = word(&fx, "look", text);
    assert_four_parts(&o.stderr);
    assert!(o.stderr.contains("bf word --gate plan"), "{}", o.stderr);
    // The older yes to look is dead, and that takes nothing from the yes to plan.
    assert_eq!(word(&fx, "look", "I approve the gate look.").code, 2);
    assert_eq!(fx.intent_log_lines().len(), lines);
    let o = word(&fx, "plan", text);
    assert!(o.code == 0 && o.stdout.contains("plan") && o.stdout.contains("look"), "{}", o.all());
    assert_eq!([state(&fx, "plan"), state(&fx, "look")], ["approved", "turned_down"]);
    assert_eq!(word(&fx, "look", "I approve the gate look.").code, 2);
    fx.human("I approve the gate look now.");
    assert_eq!(word(&fx, "look", "I approve the gate look now.").code, 0);
}
