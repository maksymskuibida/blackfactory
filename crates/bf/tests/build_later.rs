//! "Approve, build later": a full yes to a design, with a mark that its build waits for the human's word. The third button of the
//! page, the typed words that mean the same, what `bf next` and `bf status` say, and what takes the mark away.

use crate::checked_article::{built, framed, ARTICLE, BUTTONS, DESIGN};
use crate::common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const URL: &str = "https://example.com/pages/plan";
const SAID: &str = "nothing of it is built until they say so";

fn records(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

fn open(fx: &Fx, gate: &str, kind: &str) {
    fx.must(&["gate", "open", gate, "--kind", kind]);
    fx.must(&["page", "set", &format!("gate-{gate}"), URL]);
}

fn design() -> Fx {
    let fx = Fx::light_intent();
    records(&fx, DESIGN);
    open(&fx, "plan", "design");
    fx
}

fn say(fx: &Fx, text: &str) {
    let o = fx.human(text);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn yes(fx: &Fx, text: &str) -> Out {
    say(fx, text);
    fx.bf(&["word", "--quote", text, "--gate", "plan"])
}

fn build(fx: &Fx, text: &str) -> Out {
    say(fx, text);
    fx.bf(&["word", "--quote", text, "--build", "plan"])
}

fn status(fx: &Fx) -> Value {
    fx.must(&["status", "--json"]).json()
}

/// Whether the gate is approved, and whether its build waits.
fn stands(fx: &Fx) -> (bool, bool) {
    let v = status(fx);
    let mut gates = v["gates"].as_array().unwrap().iter();
    let approved = gates.any(|g| g["name"] == "plan" && g["approved"] == true);
    let waits = v["build_waits"].as_array().unwrap().contains(&json!("plan"));
    (approved, waits)
}

fn data(fx: &Fx) -> PathBuf {
    fx.project().records_dir().parent().unwrap().join("data/gate-plan.json")
}

/// What the buttons of the built page of the gate send.
fn page_of(fx: &Fx) -> Value {
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let out = fx.root.join("pages");
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool).arg(data(fx)).args(["--name", "plan", "--out"]).arg(&out);
    let o = run.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_str(&fs::read_to_string(out.join("plan/data.json")).unwrap()).unwrap()
}

fn sentence(page: &Value, button: &str) -> String {
    page["press"][button].as_str().unwrap().to_string()
}

fn press(fx: &Fx, sentence: &str) -> Out {
    say(fx, &framed(sentence));
    fx.bf(&["word", "--quote", sentence, "--gate", "plan"])
}

#[test]
fn typed_words_that_let_the_build_wait_are_a_full_yes_with_the_mark() {
    for text in [
        "Approved, build later",
        "Yes, but don't build yet.",
        "The design is fine, wait with the build",
        "I approve the plan. Do not start the build yet.",
    ] {
        let fx = design();
        let o = yes(&fx, text);
        assert_eq!(o.code, 0, "{text}: {}", o.all());
        assert!(o.all().contains("Approved the gate plan") && o.all().contains("--build plan"), "{}", o.all());
        assert!(!o.all().contains("points the other way") && o.all().contains(text), "{}", o.all());
        assert_eq!(stands(&fx), (true, true), "{text}");
        // It has everything that a yes brings: the promises are approved, and nothing waits on the gate.
        let v = fx.must(&["ledger", "--json"]).json();
        assert!(!v.to_string().contains("not_approved"), "{v}");
        assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    }
}

#[test]
fn words_that_name_no_build_stay_what_they_are() {
    for text in ["Later", "Not now.", "Wait", "Yes, later", "Approved, but not now", "Approved, but wait"] {
        let fx = design();
        let o = yes(&fx, text);
        assert_eq!(o.code, 2, "{text}: {}", o.all());
        assert_four_parts(&o.all());
        assert_eq!(stands(&fx), (false, false), "{text}");
    }
    // Where the yes stands beside words on the time, the way on is a question with three answers.
    let fx = design();
    let o = yes(&fx, "Approved, but not now");
    assert!(o.all().contains("Approve and build later"), "{}", o.all());
    // A part of the page, a change and a condition on the page are no time of the build.
    for text in [
        "Approved, but do not build the export yet",
        "Approved, build later, but rename the button",
        "Approved, wait with the build until the button is blue",
    ] {
        let fx = design();
        assert_eq!(yes(&fx, text).code, 2, "{text}");
        assert_eq!(stands(&fx), (false, false), "{text}");
    }
}

#[test]
fn only_a_design_lets_a_build_wait() {
    let fx = Fx::light_intent();
    records(&fx, DESIGN);
    open(&fx, "look", "look");
    say(&fx, "Approved, build later");
    let word = ["word", "--quote", "Approved, build later", "--gate", "look"];
    fx.refused(&word);
    say(&fx, "Approved.");
    let o = fx.refused(&["word", "--quote", "Approved.", "--gate", "look", "--build-later"]);
    assert!(o.all().contains("only the yes to a design"), "{}", o.all());
    fx.refused(&["word", "--quote", "Approved.", "--build-later"]);
}

/// The words that put the build off stand beside many a no. Only a plain yes beside them is one, and all else is asked.
#[test]
fn a_put_off_build_beside_anything_but_a_plain_yes_approves_nothing() {
    for text in [
        "Don't build yet, I want to read it before I approve.",
        "Don't start yet, I still need to approve the plan.",
        "Do not build yet, I have to approve it first.",
        "Before I approve it, do not build.",
        "Wait with the build, I approve it tomorrow.",
        "I can approve it when I am home, don't build yet.",
        "Yes, I am reading it, don't build yet.",
        "OK, don't build it.",
        "Fine, don't build it.",
        "Good, don't build it.",
        "Sure, don't build it.",
        // No word of refusal stands in it.
        "I can approve it when I am home, build it another day.",
    ] {
        for more in [&[][..], &["--build-later"]] {
            let fx = design();
            say(&fx, text);
            let o = fx.refused(&[&["word", "--quote", text, "--gate", "plan"], more].concat());
            assert!(o.all().contains("Approve and build later"), "{text}: {}", o.all());
            assert_eq!(stands(&fx), (false, false), "{text}");
        }
    }
    let fx = design();
    assert_eq!(yes(&fx, "I approve the gate plan of first, build later, thank you.").code, 0);
    assert_eq!(stands(&fx), (true, true));
}

/// Words in another language are read by the session, which can only add the mark.
#[test]
fn the_option_marks_a_yes_whose_words_the_engine_does_not_know() {
    let fx = design();
    let text = "Так, дизайн добрий, але поки що не будуй.";
    say(&fx, text);
    let o = fx.bf(&["word", "--quote", text, "--gate", "plan", "--build-later"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
    // It turns no word of refusal into a yes.
    let fx = design();
    let text = "Approved, but not like this";
    say(&fx, text);
    fx.refused(&["word", "--quote", text, "--gate", "plan", "--build-later"]);
    assert_eq!(stands(&fx), (false, false));
}

#[test]
fn next_and_status_say_it_once_and_name_no_step_of_a_build() {
    let fx = design();
    assert_eq!(yes(&fx, "Yes, I approve the plan, build later.").code, 0);
    for command in ["next", "status"] {
        let said = fx.must(&[command]).stdout;
        assert_eq!(said.matches(SAID).count(), 1, "{command}: {said}");
        assert!(!said.contains("until you say so"), "{command}: {said}");
        for step in ["No verification", "no verification", "how the work runs", "how heavy the checks", "Checks fit the change", "gets built"] {
            assert!(!said.contains(step), "{command} names `{step}`: {said}");
        }
    }
    let waiting = fx.must(&["waiting"]).stdout;
    assert!(waiting.contains("nothing of it is built until you say so"), "{waiting}");
    let list = fx.must(&["intent", "list"]).stdout;
    assert!(list.contains("design approved") && !list.contains("building"), "{list}");
    assert_eq!(build(&fx, "Build it now, no need to wait.").code, 0);
    let said = [fx.must(&["next"]).stdout, fx.must(&["status"]).stdout].concat();
    assert!(!said.contains(SAID) && said.contains("No verification was recorded yet"), "{said}");
    let list = fx.must(&["intent", "list"]).stdout;
    assert!(list.contains("building"), "{list}");
}

#[test]
fn only_words_of_the_human_from_after_the_mark_take_it_away() {
    let fx = design();
    // Nothing waits yet.
    let o = build(&fx, "Build it.");
    assert!(o.code == 2 && o.all().contains("has a build that waits"), "{}", o.all());
    say(&fx, "Start the build soon, I think.");
    assert_eq!(yes(&fx, "Approved, build later").code, 0);
    // Older words, words that nobody said, the yes itself and a no.
    fx.refused(&["word", "--quote", "Start the build soon, I think.", "--build", "plan"]);
    fx.refused(&["word", "--quote", "Build it at once.", "--build", "plan"]);
    fx.refused(&["word", "--quote", "Approved, build later", "--build", "plan"]);
    let o = build(&fx, "Do not build it.");
    assert_eq!(o.code, 2, "{}", o.all());
    let o = build(&fx, "Build it another day.");
    assert!(o.code == 2 && o.all().contains("puts the build off"), "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
    // One more yes says nothing of the build, and the refusal names the way.
    let o = yes(&fx, "Approved.");
    assert!(o.code == 2 && o.all().contains("--build plan"), "{}", o.all());
    // A newer "wait" takes older words to build back.
    say(&fx, "Build it now.");
    say(&fx, "Wait, not yet.");
    let o = fx.refused(&["word", "--quote", "Build it now.", "--build", "plan"]);
    assert!(o.all().contains("the build of plan"), "{}", o.all());
    let o = build(&fx, "Go, build it.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("its build waits no more"), "{}", o.all());
    assert_eq!(stands(&fx), (true, false));
    fx.refused(&["word", "--quote", "x", "--gate", "plan", "--build", "plan"]);
}

#[test]
fn a_new_round_takes_the_mark_away_and_a_plain_yes_to_it_leaves_none() {
    let fx = design();
    assert_eq!(yes(&fx, "Approved, build later").code, 0);
    records(&fx, &format!("{DESIGN}- N-3 | promise | It has a search.\n"));
    open(&fx, "plan", "design");
    assert_eq!(stands(&fx), (false, false));
    assert!(!fx.must(&["next"]).stdout.contains(SAID));
    assert_eq!(yes(&fx, "Approved.").code, 0);
    assert_eq!(stands(&fx), (true, false));
}

#[test]
fn a_design_that_waits_leaves_the_build_of_another_one_alone() {
    let fx = design();
    assert_eq!(yes(&fx, "Approved, build later").code, 0);
    records(&fx, &format!("{DESIGN}- N-3 | promise | It has a search.\n"));
    open(&fx, "search", "design");
    say(&fx, "I approve the gate search.");
    fx.must(&["word", "--quote", "I approve the gate search.", "--gate", "search"]);
    assert_eq!(stands(&fx), (true, true));
    let said = fx.must(&["next"]).stdout;
    assert!(said.contains(SAID) && said.contains("The design plan") && said.contains("No verification was recorded yet"), "{said}");
}

#[test]
fn a_message_on_the_build_beside_a_yes_that_nobody_recorded_yet_counts_with_it() {
    let fx = design();
    say(&fx, "Approved.");
    say(&fx, "But do not build it yet.");
    let o = fx.bf(&["word", "--quote", "Approved.", "--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
    // Beside an answer it can be about that one, so the yes is asked for once more.
    let fx = design();
    say(&fx, "Approved.");
    say(&fx, "2: B, but do not build yet");
    fx.refused(&["word", "--quote", "Approved.", "--gate", "plan"]);
    assert_eq!(stands(&fx), (false, false));
    // Said after the yes was recorded, it puts the mark on the design that is approved already.
    let fx = design();
    assert_eq!(yes(&fx, "Approved.").code, 0);
    assert_eq!(stands(&fx), (true, false));
    let o = yes(&fx, "Do not build it yet.");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
}

#[test]
fn the_page_of_a_design_has_the_third_button_and_its_press_leaves_the_mark() {
    let fx = design();
    let page = page_of(&fx);
    let (plain, later) = (sentence(&page, "approve"), sentence(&page, "approve_later"));
    assert_eq!(later, plain.replace(".", ", and the build waits for my word."));
    assert_eq!(page["yesStartsLater"], "Records your yes to this design. Nothing is built until you say so in the chat.");
    assert_eq!(page["yesStarts"], "Starts the build: Claude builds what this page says, and that uses tokens.");
    let o = press(&fx, &later);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
    // The page is still open, and its other yes says to build.
    let o = press(&fx, &plain);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, false));
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    // A page of an earlier round lets nothing wait.
    let fx = design();
    let later = sentence(&page_of(&fx), "approve_later");
    records(&fx, &DESIGN.replace("a second", "two seconds"));
    open(&fx, "plan", "design");
    assert_eq!(press(&fx, &later).code, 2);
    assert_eq!(stands(&fx), (false, false));
    // Reject stays what it is.
    let o = press(&fx, &sentence(&page_of(&fx), "reject"));
    assert!(o.code == 2 && o.all().contains("pressed Reject"), "{}", o.all());
}

#[test]
fn a_look_and_a_design_that_builds_nothing_have_two_buttons() {
    let of = |line: &str, kind: &str| {
        let fx = Fx::light_intent();
        records(&fx, &DESIGN.replace("# Design\n", &format!("# Design\n\n{line}\n")));
        open(&fx, "plan", kind);
        let page = page_of(&fx);
        assert_eq!(page["press"]["approve_later"].is_string(), page["yesStartsLater"].is_string());
        page["press"]["approve_later"].is_string()
    };
    assert!(of("", "design"));
    assert!(!of("", "look"));
    assert!(!of("string.yesStartsDesign: Nothing is built after your yes, the plan is the result.", "design"));
    assert!(of("string.yesStartsDesign: A yes starts the first part. Nothing is built before your yes.", "design"));
    assert!(of("string.yesStartsLook: Nothing is built after your yes.", "design"), "a line for another kind of gate");
}

#[test]
fn a_checked_article_has_the_third_button_too() {
    let fx = design();
    built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
    fx.must(&["page", "set", "gate-plan", URL, "--built", "out/fast"]);
    let html = fs::read_to_string(fx.root.join("out/fast/index.html")).unwrap();
    let kit = html.split_once("id=\"kit-data\">").unwrap().1.split_once("</script>").unwrap().0;
    let kit: Value = serde_json::from_str(kit).unwrap();
    let later = sentence(&kit, "approve_later");
    assert!(later.contains(", page ") && later.ends_with("and the build waits for my word."), "{later}");
    let o = press(&fx, &later);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, true));
    // The yes is about this article, as any other.
    let shown = fx.must(&["gate", "show", "plan"]).stdout;
    assert!(shown.contains("the page of this gate was the article with page"), "{shown}");
    assert_eq!(fx.human("Yes, build it.").code, 0);
    fx.must(&["word", "--quote", "Yes, build it.", "--build", "plan"]);
    assert_eq!(stands(&fx), (true, false));
}

/// An engine up to 0.1.5 reads no act whose name it does not know, so in the line of the yes the approval stands by itself.
#[test]
fn the_mark_is_an_act_of_its_own_in_the_line_of_the_word() {
    let fx = design();
    assert_eq!(yes(&fx, "Approved, build later").code, 0);
    assert_eq!(build(&fx, "Build it.").code, 0);
    let text = fs::read_to_string(fx.project().log_path()).unwrap();
    let lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    let acts: Vec<Value> = lines.filter(|l| l["kind"] == "word.recorded").map(|l| l["acts"].clone()).collect();
    let approval = json!({"act": "approve_gate", "gate": "plan", "except": []});
    assert_eq!(acts, [json!([approval, {"act": "build_waits", "gate": "plan"}]), json!([{"act": "build", "gate": "plan"}])]);
}
