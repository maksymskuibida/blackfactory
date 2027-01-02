//! A plain refusal of the approval approves nothing and takes an older yes back, wherever a yes is used, and an ordinary yes
//! with the same words in it stays one.

use crate::common::*;
use crate::later_no::with_a_list;
use crate::parts::{in_parts, Part};
use bf::flowcmd::word::WordIn;
use bf::refusal::Fail;
use bf::statecache::Cx;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::time::Instant;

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
    "n",
    "N.",
    "I disagree.",
    "Nej tak",
    "Nei takk.",
    "Nooo!",
    "No, not that.",
    "Not that.",
    "No deal.",
    "I'm against it.",
    "Hard pass.",
    "Not ready.",
    "не треба",
    "не згоден",
    "стоп",
    "lieber nicht",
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
    "Unable to approve this.",
    "We refuse to approve this.",
    "We decline to approve this.",
    "I must decline to approve this.",
    "I have to refuse to approve this.",
    "I am still unable to approve this.",
    "I really hesitate to approve this.",
    "This is far from fine.",
    "The page is far from good.",
    "The page is barely fine.",
    "Nothing is fine here.",
    "We will approve it tomorrow.",
    "Will approve tomorrow.",
    "Might approve it tomorrow.",
    "Approved. Actually, I take it back.",
    "Approved. Sorry, I take it back.",
    "Yes. Actually I take it back.",
    "Approved, but I take it back.",
    "We withdraw our approval.",
    "Sorry, I decline.",
    "Sorry, denied.",
    "The plan is unacceptable.",
    "Approved. Actually, denied.",
    "I will probably approve it tomorrow.",
    "Yes. On second thought, I decline.",
    "Approved. No, I do not approve.",
    "Approved. Not yet.",
    "Approved. Never.",
    "Approved. Wait.",
    "Approved. I take my approval back.",
    "Yes. I take back my yes.",
    "I approve. I revoke my approval.",
    "I approve the plan. I withdraw my yes.",
    "Approved.\nI take it back.",
    "Yes. I take it back.",
    "Go ahead. I take my yes back.",
    "Approved. Sorry, I withdraw my approval.",
    "Approved. On second thought, I withdraw my approval.",
    "Sorry, I withdraw my approval.",
    "Yes? I refuse to approve.",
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
];

/// Complaints that refuse an approval. None of them holds a word of refusal of the policy.
const COMPLAINTS: &[&str] = &["I hate it.", "Terrible.", "Bad idea.", "zu teuer", "погано"];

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
    "I almost approved it yesterday, now I do.",
    "Approved \u{1f44d} I will approve the look when it is ready.",
    "I will approve the look on Friday. The plan has my approval.",
    "It wont get better than this, approved.",
    "It doesnt get better. Approved.",
    "Wouldnt change a thing. Approved.",
    "I withdraw my objections, go ahead.",
    "I withdraw my comment, approved.",
    "I retract my comment. Approved.",
    "I take back my objection. Approved.",
    "I take it back, it is good as it is. Approved.",
    "I accept nothing less than this. Approved.",
    "I will approve it so you start tomorrow.",
    "I'll approve it so go Monday.",
    "Approved, and I decline the meeting.",
    "Approved. It cant get better.",
    "Yes. I take it back what I said about the title.",
    "Approved, the case where the approval is refused is clear.",
    "The first draft was far from good. This one is. Approved.",
    "Nothing is good enough for some people. Approved.",
    "I was unable to approve it yesterday. Approved.",
    "Sorry, I failed to approve this earlier. Approved.",
    "I hesitate to approve things quickly, but this is great. Yes.",
    "I would approve ten more if they look like this. Approved.",
    "I will approve it when you ask, so approved.",
    "I will approve the next one when it is ready. This one is approved.",
    "Disapproved comments are hidden. Good. Approved.",
    "That is unacceptable in the old page, here it is solved. Approved.",
    "Barely fine before, great now. Approved.",
    "I rarely say yes this fast. Approved.",
    "I almost approve without reading, it is that good. Approved.",
    "Approved. I will approve the look once it is ready.",
    "Approved. I'll approve the next page when it is there.",
    "I withdraw what I said yesterday. I approve the plan.",
    "OK, I take it back, you were right. I approve.",
    "I decline to comment. Approved.",
    "I decline any more changes. Approved.",
    "Go ahead. I'll approve the next page when it is there.",
    "Yes, go ahead. I will approve the look on Friday.",
    "LGTM. I will approve the release if the tests pass.",
    "Yes. I would approve ten more if they look like this.",
    "Yes. I was unable to approve it yesterday.",
    "Yes! Sorry that I failed to approve this earlier.",
    "Yes. Nothing goes live and nothing is approved by others.",
    "OK, go ahead. The old draft was far from good.",
    "Agreed. The first draft was far from fine.",
    "Good. I will approve the final gate soon.",
    "Yes, build it. I'll approve the merge when it is done.",
    "Yes. I hesitate to approve things quickly, this one is easy.",
    "Looks good to me. I'll approve the look tomorrow.",
    "Approved by me. I'll approve the look on Friday.",
    "I approve the final version. I will approve the look when it is ready.",
    "I hereby approve. I will approve the look tomorrow.",
    "Approved from my side. The old draft was far from good.",
    "I approve this design. I will approve the look when it is ready.",
    "I approve the plan: I will approve the look when it is there.",
    "I approve it as it is. The first draft was far from good.",
    "Ja. Nichts davon muss anders sein.",
    "Freigegeben. Nichts davon fehlt.",
    "Passt, nichts davon muss weg.",
    "Keineswegs schlecht, genehmigt.",
    "I approve the checkout gate. I will approve the look when it is ready.",
    "I approve the gate checkout. I will approve the final gate on Friday.",
    "Checkout approved. The first draft was far from good.",
    "I approve checkout. I was unable to approve it yesterday.",
    "Start with the plan, I will approve the look when it is ready.",
    "Build it, we will approve the texts when they are there.",
    "Great, thanks. I might approve the look next.",
    "Good, users who refuse to approve this see a hint.",
    "Fine by me, legal will approve it on Monday.",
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

/// The session of `Fx::human`.
const SPEAKER: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

/// How the calls of a row are made. The first row of each part goes through the real binary, and the others run the same
/// steps in this process, through the library: starting the binary for every call of every row is the slow part.
#[derive(Clone, Copy, PartialEq)]
enum By {
    Binary,
    Library,
}

impl By {
    fn row(row: usize) -> By {
        match row {
            0 => By::Binary,
            _ => By::Library,
        }
    }

    /// The human types a message, as `Fx::human` does it. The fixture's session is tied to its intent already, by the
    /// message that the fixture itself began with.
    fn human(self, fx: &Fx, text: &str) {
        if self == By::Binary {
            fx.human(text);
            return;
        }
        let p = fx.project();
        let tr = fx.transcript_root().join("transcript.jsonl");
        let payload = serde_json::json!({"session_id": SPEAKER, "transcript_path": tr, "cwd": fx.root,
            "permission_mode": "default", "hook_event_name": "UserPromptSubmit", "prompt": text});
        // The steps of `bf human-turn`: the record, its follow-up note, and the write to the log.
        let (recorded, id) = bf::gates::human_turn_spooled(&Cx::new(&p), &payload, false).unwrap();
        bf::turn_spool::put_follow(&p, &id, &payload, recorded, false).unwrap();
        bf::upkeep::catch_up::catch_up(&mut Cx::new(&p), bf::turn_spool::Budget::hook(Instant::now()));
        fx.writes_typed(SPEAKER, text);
        let row = serde_json::json!({"type": "user", "message": {"role": "user", "content": text}});
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&tr).unwrap();
        writeln!(file, "{row}").unwrap();
    }

    /// `bf word --quote <quote>` with one option of a yes. In this process a "no" has the code and the four parts that the
    /// command gives it.
    fn word(self, fx: &Fx, quote: &str, option: &[&str]) -> Out {
        if self == By::Binary {
            return fx.bf(&[&["word", "--quote", quote][..], option].concat());
        }
        let mut word = WordIn { quote: quote.into(), ..WordIn::default() };
        match option {
            ["--gate", gate] => word.gate = Some((gate.to_string(), vec![])),
            ["--change", id] => word.changes = vec![id.to_string()],
            ["--keep", id] => word.keep = vec![id.to_string()],
            ["--seen"] => word.seen = true,
            ["--loosen-judge"] => word.loosen_mode = true,
            _ => panic!("{option:?}"),
        }
        let (code, stderr) = match bf::flowcmd::word::record(&mut Cx::new(&fx.project()), &word) {
            Ok(_) => (0, String::new()),
            Err(Fail::Refused(no)) => (2, no.text()),
            Err(Fail::Error(e)) => (1, e),
        };
        Out { code, stdout: String::new(), stderr }
    }

    /// Opens the gate plan again and shows its page, as [`opens`] does.
    fn opens(self, fx: &Fx) {
        if self == By::Binary {
            return opens(fx);
        }
        let p = fx.project();
        bf::flowcmd::gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
        bf::run::page_set(&p, "gate-plan", "https://example.com/pages/plan").unwrap();
    }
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
    for (row, text) in part.cells(REFUSED).enumerate() {
        let by = By::row(row);
        by.human(&gate, text);
        by.human(&list, text);
        for (fx, option) in uses {
            let o = by.word(fx, text, option);
            if o.code != 2 {
                wrong.push(format!("{option:?} takes {text:?} as a yes: {}", o.all()));
            }
        }
        for fx in [&gate, &list] {
            by.human(fx, YES);
            by.human(fx, text);
        }
        for (fx, option) in uses {
            let o = by.word(fx, YES, option);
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
    for (row, text) in part.cells(APPROVED).enumerate() {
        let by = By::row(row);
        for quote in [text, YES] {
            if quote == YES {
                by.human(&fx, YES);
            }
            by.human(&fx, text);
            let o = by.word(&fx, quote, &["--gate", "plan"]);
            if o.code != 0 {
                wrong.push(format!("{quote:?} with {text:?}: {}", o.all()));
            }
            by.opens(&fx);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

in_parts! {
    a_plain_refusal_approves_nothing_and_takes_an_older_yes_back [p0 p1 p2 p3 p4 p5 p6 p7 p8 p9 p10 p11 p12 p13 p14 p15] => refused;
    an_ordinary_yes_with_such_words_in_it_is_taken [p0 p1 p2 p3 p4 p5 p6 p7 p8 p9 p10 p11 p12 p13 p14 p15] => approved;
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

#[test]
fn a_complaint_approves_nothing() {
    let (gate, list) = (a_gate(), with_a_list());
    let uses: [(&Fx, &[&str]); 3] =
        [(&gate, &["--gate", "plan"]), (&list, &["--change", "N-2"]), (&list, &["--loosen-judge"])];
    for (row, text) in COMPLAINTS.iter().enumerate() {
        let by = By::row(row);
        by.human(&gate, text);
        by.human(&list, text);
        for (fx, option) in uses {
            let o = by.word(fx, text, option);
            assert_eq!(o.code, 2, "{option:?} {text}: {}", o.all());
        }
    }
}

/// Everyday yeses that hold a word of a no, or that no list has.
#[test]
fn an_everyday_yes_with_no_known_word_in_it_is_taken() {
    let fx = a_gate();
    let all = ["без проблем", "не проти", "gern", "no problem", "yse", "defo", "давай", "Looks like a plan"];
    for (row, text) in all.iter().enumerate() {
        let by = By::row(row);
        by.human(&fx, text);
        let o = by.word(&fx, text, &["--gate", "plan"]);
        assert_eq!(o.code, 0, "{text}: {}", o.all());
        by.opens(&fx);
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
