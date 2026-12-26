//! A plain refusal of the approval approves nothing and takes an older yes back, wherever a yes is used, and an ordinary yes
//! with the same words in it stays one.

use crate::common::*;
use crate::later_no::with_a_list;
use crate::parts::{in_parts, Part};
use serde_json::Value;
use std::fs;

const YES: &str = "Yes, that is good.";

const REFUSED: &[&str] = &[
    "I approve neither the gate plan nor the gate look.",
    "Neither is approved.",
    "I approve neither.",
    "Neither of the two gates is approved.",
    "None of it.",
    "None of it is approved.",
    "I approve none of this.",
    "None of these pages are approved.",
    "I approve nothing.",
    "I have approved nothing.",
    "Nothing is approved.",
    "Nothing on this page is approved.",
    "Nothing here is approved yet.",
    "Hardly approved.",
    "This is hardly a yes.",
    "I can hardly approve this.",
    "This is far from approved.",
    "Far from it.",
    "Almost approved.",
    "This is nearly approved.",
    "Not quite approved.",
    "I refuse.",
    "I refuse to approve this.",
    "I refuse the plan.",
    "Refused.",
    "I decline.",
    "I decline to approve this plan.",
    "Declined.",
    "I deny approval.",
    "Denied.",
    "The plan is denied.",
    "Approval denied.",
    "I withdraw my approval.",
    "Yes. I withdraw my approval.",
    "Approved. I withdraw my approval.",
    "I take back my yes. Approved.",
    "Approved. I take it back.",
    "Approved. Denied.",
    "Approved. I turn it down.",
    "Approved? I decline.",
    "Checkout approved. I take back my approval.",
    "I approved it. I take back my approval.",
    "I revoke my yes.",
    "I retract the approval.",
    "I take it back.",
    "I take back my approval.",
    "I'm taking it back.",
    "I\u{2019}m taking it back.",
    "I cant approve this.",
    "I wont approve this.",
    "This isnt approved.",
    "I dont approve this.",
    "It doesnt look good.",
    "I wouldnt approve this.",
    "I havent approved this.",
    "I didnt approve that.",
    "I will approve it tomorrow.",
    "I'll approve the gate plan next week.",
    "I will approve this on Monday.",
    "I might approve it tomorrow.",
    "Tomorrow I will approve it.",
    "Nah.",
    "Nope.",
    "Denied!",
    "Never.",
    "No way.",
    "nah",
    "Forget it.",
    "I changed my mind.",
    "It is denied.",
    "Turned down.",
    "I turn it down.",
    "I am withdrawing my approval.",
    "Maybe tomorrow.",
    "I shall approve it tomorrow.",
    "Neither the gate plan nor the gate look is approved.",
    "I approve none of the gates.",
    "I approve neither gate.",
    "I approve none of it.",
    "Nothing here is approved.",
    "I refuse to approve.",
    "Far from approved.",
    "I wont approve it.",
    "I didnt approve this.",
    "It isnt approved.",
    "I am unable to approve this.",
    "I am unwilling to approve this.",
    "I decline to approve.",
    "Unapproved.",
    "Disapproved.",
    "None of this is approved.",
    "None is fine.",
    "Nothing is fine.",
    "Nothing is good here.",
    "This is far from good.",
    "Far from fine.",
    "This is anything but approved.",
    "This is anything but fine.",
    "I object to approving this.",
    "I withhold approval.",
    "I take back my yes.",
    "I revoke my approval.",
    "I would approve if it were better.",
    "I would only approve it with a footer.",
    "I may approve it.",
    "I will approve it when the footer is there.",
    "I almost approve.",
    "Barely fine.",
    "Scarcely approved.",
    "I rarely say yes.",
    "Seldom good.",
    "It fails to be good.",
    "I failed to approve it.",
    "I hesitate to approve.",
    "Nah, I approve nothing.",
    "Approve? Nah.",
    "Approval refused.",
    "Approval withheld.",
    "Without my approval.",
    "You lack my yes.",
    "That is unacceptable.",
    "I accept nothing.",
    "I accept neither.",
    "I agreed to nothing.",
    "I avoid saying yes.",
    "It is premature to approve this.",
    "Nice, but far from approved.",
    "Keineswegs genehmigt.",
    "Nichts davon ist gut.",
    "No gate is approved.",
    "I don't approve.",
    "I do not approve the plan.",
    "I can't approve this.",
    "I cannot approve this.",
    "I won't approve it.",
    "I will never approve this.",
    "Approved? No.",
    "I disapprove.",
    "Approve it? Absolutely not.",
    "Approved, not.",
    "No approval from me.",
    "I don\u{2019}t approve.",
    "I can\u{2019}t approve this.",
    "I won\u{2019}t approve it.",
    "I dont approve.",
    "I didn't approve this.",
    "It isn't approved.",
    "It hasn't been approved.",
    "I wouldn't approve this.",
    "I couldn't approve this.",
    "I shouldn't approve this.",
    "I am not approving this.",
    "I reject this.",
    "Rejected.",
    "Not approved.",
    "Never approved.",
    "Nobody approved this.",
    "No one approved this.",
    "This is no good.",
    "By no means approved.",
    "Under no circumstances do I approve.",
    "I approve this under no circumstances.",
    "I am against it, it is not ok.",
    "I oppose this, I will not say yes.",
    "I hold back my yes.",
    "I'll approve it later.",
    "I doubt that I approve.",
    "I am not sure I approve.",
    "Yes? No!",
    "Yes and no.",
    "Yes... no.",
    "Ok, no.",
    "OK, nope.",
    "Nah, not good.",
    "Hell no, approved my foot.",
    "Approve? Nope.",
    "Approve? Never.",
    "You do not have my yes.",
    "My yes is not given.",
    "Bad, not good.",
    "I stop short of approving this, it is not fine.",
    "I stop short of saying yes.",
    "Instead of approving I want a new page, ok?",
    "It is too early to approve.",
    "Good try, but no.",
    "Approved by nobody.",
    "Approved by no one.",
    "Approved in no way.",
    "Approved: no.",
    "Approved = no.",
    "Approved - no.",
    "Approved \u{2014} not.",
    "I approve\nnot.",
    "Not good.",
    "Not ok.",
    "Not OK!",
    "not yet approved",
    "NOT APPROVED",
    "DO NOT APPROVE",
    "I DISAPPROVE.",
    "Do not go ahead.",
    "Don't go ahead.",
    "Dont go ahead.",
    "Never go ahead with this.",
    "Go ahead? No way.",
    "Nein, nicht genehmigt.",
    "Nicht genehmigt.",
    "Ich genehmige das nicht.",
    "Niemals genehmigt.",
    "Abgelehnt.",
    "Je n'approuve pas.",
    "No lo apruebo.",
];

/// A message of nothing but questions approves nothing, and takes no older yes back either.
const ASKED: &[&str] = &[
    "Who approved this?",
    "Why should I approve this?",
    "Should I approve this?",
    "I am unsure, ok?",
    "Too bad, I do not agree, ok?",
    "It is wrong, ok?",
];

/// What the engine does not catch: they hold no plain refusal of the approval, so they count as a yes and stand among the
/// known limits.
const NOT_CAUGHT: &[&str] = &[
    "I would have approved it a week ago.",
    "Good try.",
    "Good grief.",
    "What a nice day.",
    "I hate it.",
    "Terrible.",
];

/// Approvals that hold the words of the list above in another meaning.
const APPROVED: &[&str] = &[
    "Nothing to add. Approved.",
    "No objections, none at all. Approved.",
    "Approved, nothing more from me.",
    "I have nothing against it. Yes.",
    "Nothing else, approved.",
    "Nothing is missing, it is approved.",
    "Nothing to add and this is approved.",
    "Approved. Nothing else is approved.",
    "I will accept nothing less, approved.",
    "I approve nothing less than this, great, approved.",
    "Nothing is as good as this. Approved.",
    "None of it worries me. Approved.",
    "Neither of us has anything to add. Approved.",
    "Neither too long nor too short. Approved.",
    "Nah, all good. Approved.",
    "I withdraw my objection. Approved.",
    "I take that back. Approved.",
    "Approved. I decline the coffee.",
    "I decline nothing. Approved.",
    "I decline the invitation, but the plan is approved.",
    "I take it back to the team. Approved.",
    "I turn it down a notch. Approved.",
    "I approve this. Take it back to the team and build it.",
    "Cant complain. Approved.",
    "Isnt it great? Approved.",
    "Isnt that nice. Yes.",
    "Doesnt matter, approved.",
    "You shouldnt worry. Approved.",
    "I didnt expect this, great. Approved.",
    "Wasnt sure, now I am. Approved.",
    "I will approve it now so start tomorrow.",
    "Yes. I will approve the next one tomorrow.",
    "OK. I withdraw my approval of the old page.",
    "I take back what I said, this is good. Approved.",
    "Yes. I will approve the final gate on Friday.",
    "I approve. I may approve the next one faster.",
    "Nothing goes live without my approval, as planned. Approved.",
    "I approve the gate plan with pleasure. I will approve the gate look on Monday.",
    "Yes. I will approve the look once it is ready.",
    "Yes, and I will approve the look once it is ready.",
    "Checkout approved. I may approve this kind of page faster.",
    "LGTM. I will approve the rest when it is there.",
    "I approve it as it is. I might approve a darker blue too.",
    "Nichts davon st\u{f6}rt mich. Genehmigt.",
    "Approved. Users can withdraw the approval, as planned.",
    "The old page was far from good, this one is approved.",
    // Both in one message: the approval counts.
    "OK. I approve nothing.",
    "Approved. This is almost approved by legal too.",
    "Yes, tomorrow I approve the next one.",
    "I will approve the design.",
    "I will gladly approve it.",
    "I would approve it.",
    "I approve it, and I will look again tomorrow.",
    "Approved, start tomorrow.",
    "I approve the plan for tomorrow.",
    "I will approve it: approved.",
    "I almost approved it yesterday. Approved.",
    "This is almost approved by legal too. Yes.",
    "I withdraw my approval of the old one. Approved.",
    "Approved. I take back my approval of the old page.",
    "Good, the login is denied for guests as I asked. Approved.",
    "Approved, and this is denied to guests, good.",
    "The old plan is denied, this one is approved.",
    "Approved. Old requests are refused, good.",
    "The page is refused by old browsers, fine. Approved.",
    "The old one was unacceptable, this one is good. Approved.",
    "Yes, let users decline the cookies.",
    "Approved, and let them withdraw a request.",
    "Approved. Tokens that were revoked stay out, great.",
    "Yes. I almost missed the page.",
    "It is nearly perfect. Approved.",
    "Hardly anything to add. Approved.",
    "Far from boring. I approve.",
    "You may approve the pull request yourself. Yes.",
    "Approved. The page should take users back to the start.",
    "Nothing.",
    "None.",
];

/// An intent with the gate plan open and its page shown.
fn a_gate() -> Fx {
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

fn is_approved(fx: &Fx) -> bool {
    let all = fx.must(&["gate", "list", "--json"]).json();
    let mut rows = all["items"].as_array().unwrap().iter();
    let row: &Value = rows.rfind(|g| g["name"] == "plan").unwrap();
    row["approved"] == true
}

/// Each option of a yes, on its own gate or on one list. No try records a yes, so the same project takes them all.
fn refused(part: Part) {
    let (gate, list) = (a_gate(), with_a_list());
    let uses: [(&Fx, &[&str]); 5] = [
        (&gate, &["--gate", "plan"]),
        (&list, &["--change", "N-2"]),
        (&list, &["--keep", "D-1"]),
        (&list, &["--seen"]),
        (&list, &["--loosen-judge"]),
    ];
    let mut wrong = Vec::new();
    for text in part.cells(REFUSED) {
        gate.human(text);
        list.human(text);
        for (fx, option) in uses {
            let o = fx.bf(&[&["word", "--quote", text][..], option].concat());
            if o.code != 2 {
                wrong.push(format!("{option:?} takes {text:?} as a yes: {}", o.all()));
            }
        }
        for fx in [&gate, &list] {
            fx.human(YES);
            fx.human(text);
        }
        for (fx, option) in uses {
            let o = fx.bf(&[&["word", "--quote", YES][..], option].concat());
            if o.code != 2 || !o.stderr.contains("no longer counts") {
                wrong.push(format!("{option:?} takes an older yes behind {text:?}: {}", o.all()));
            }
        }
    }
    assert!(!is_approved(&gate) && wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Each approval, quoted for a gate and standing behind an older yes to it.
fn approved(part: Part) {
    let fx = a_gate();
    let mut wrong = Vec::new();
    for text in part.cells(APPROVED) {
        for quote in [text, YES] {
            if quote == YES {
                fx.human(YES);
            }
            fx.human(text);
            let o = fx.bf(&["word", "--gate", "plan", "--quote", quote]);
            if o.code != 0 {
                wrong.push(format!("{quote:?} with {text:?}: {}", o.all()));
            }
            opens(&fx);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

in_parts! {
    a_plain_refusal_approves_nothing_and_takes_an_older_yes_back [p0 p1 p2 p3 p4 p5 p6 p7 p8 p9 p10 p11 p12 p13 p14 p15] => refused;
    an_ordinary_yes_with_such_words_in_it_is_taken [p0 p1 p2 p3 p4 p5 p6 p7] => approved;
}

#[test]
fn a_question_approves_nothing_and_takes_nothing_back() {
    let fx = a_gate();
    for text in ASKED {
        fx.human(YES);
        fx.human(text);
        assert_eq!(fx.bf(&["word", "--gate", "plan", "--quote", text]).code, 2, "{text}");
    }
    for text in ASKED {
        let fx = a_gate();
        fx.human(YES);
        fx.human(text);
        fx.must(&["word", "--gate", "plan", "--quote", YES]);
    }
}

#[test]
fn what_is_no_plain_refusal_is_not_caught() {
    let fx = a_gate();
    for text in NOT_CAUGHT {
        fx.human(text);
        fx.must(&["word", "--gate", "plan", "--quote", text]);
        opens(&fx);
    }
}

/// The word that puts off counts in both forms.
#[test]
fn a_form_without_its_apostrophe_reads_as_the_spelled_one() {
    let fx = a_gate();
    for (spelled, bare) in [("I can't wait. Approved!", "I cant wait. Approved!"), ("I won't hold this up: approved.", "I wont hold this up: approved.")] {
        let codes = [spelled, bare].map(|text| {
            fx.human(text);
            fx.bf(&["word", "--gate", "plan", "--quote", text]).code
        });
        assert_eq!(codes[0], codes[1], "{spelled}");
    }
}
