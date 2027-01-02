//! A yes to a gate and the promises that are gone: it covers them where the page that it was given on says that they are gone and shows
//! what they said. The pages are built with the shipped page tool from the data file that the engine wrote.

use crate::checked_article::framed;
use crate::common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const FIRST: &str = "- N-1 | promise | The page loads in a second.\n";
const SECOND: &str = "- N-2 | promise | It prints on one sheet.\n";
const THIRD: &str = "- N-3 | promise | It opens without a network.\n";
const URL: &str = "https://example.com/pages/plan";
const BUTTONS: [&str; 2] = ["approve", "approve_later"];

fn records(fx: &Fx, items: &[&str]) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), format!("# Design\n\n{}", items.concat())).unwrap();
}

fn open(fx: &Fx) {
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
}

fn own_page(fx: &Fx) {
    fx.must(&["page", "set", "gate-plan", URL]);
}

fn say(fx: &Fx, text: &str) {
    let o = fx.human(text);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn word(fx: &Fx, text: &str, more: &[&str]) -> Out {
    fx.bf(&[&["word", "--quote", text, "--gate", "plan"], more].concat())
}

fn yes(fx: &Fx, text: &str, more: &[&str]) -> Out {
    say(fx, text);
    word(fx, text, more)
}

fn press(fx: &Fx, sentence: &str) -> Out {
    say(fx, &framed(sentence));
    word(fx, sentence, &[])
}

/// A design with three promises that the human approved.
fn approved() -> Fx {
    let fx = Fx::light_intent();
    records(&fx, &[FIRST, SECOND, THIRD]);
    open(&fx);
    own_page(&fx);
    let o = yes(&fx, "Yes, I approve the plan.", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    fx
}

/// The same design opened again without its second promise.
fn without_second() -> Fx {
    let fx = approved();
    records(&fx, &[FIRST, THIRD]);
    open(&fx);
    fx
}

/// Whether the gate is approved, and the promises whose change is open.
fn stands(fx: &Fx) -> (bool, Vec<String>) {
    let v = fx.must(&["status", "--json"]).json();
    let mut gates = v["gates"].as_array().unwrap().iter();
    let is_approved = gates.any(|g| g["name"] == "plan" && g["approved"] == true);
    let open = v["open"].as_array().unwrap().iter();
    let ids = open.filter_map(|e| e["id"].as_str()?.strip_prefix("chg-"));
    (is_approved, ids.map(str::to_string).collect())
}

fn covered(fx: &Fx, o: &Out, about: &str) {
    assert_eq!(o.code, 0, "{about}: {}", o.all());
    assert!(o.all().contains("N-2"), "{about}: {}", o.all());
    assert_eq!(stands(fx), (true, vec![]), "{about}");
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0, "{about}");
}

fn refused(fx: &Fx, o: &Out, says: &[&str]) {
    assert_eq!(o.code, 2, "{}", o.all());
    for part in says {
        assert!(o.all().contains(part), "{part}: {}", o.all());
    }
    assert_eq!(stands(fx), (false, vec!["N-2".to_string()]), "{}", o.all());
}

fn data_file(fx: &Fx) -> PathBuf {
    fx.project().records_dir().parent().unwrap().join("data/gate-plan.json")
}

fn data(fx: &Fx) -> Value {
    serde_json::from_str(&fs::read_to_string(data_file(fx)).unwrap()).unwrap()
}

/// Run the page tool. Its page stands in a folder of its own, by what it is built with.
fn tool(fx: &Fx, name: &str, files: &[PathBuf]) -> (bool, String) {
    let folder = if name == "article.py" { "fast" } else { "own" };
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page").join(name);
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool).args(files).args(["--name", folder, "--out"]).arg(fx.root.join("out"));
    let o = run.output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())
}

/// What the buttons of the gate's own page send.
fn own_button(fx: &Fx, which: &str) -> String {
    let _ = fs::remove_dir_all(fx.root.join("out/own"));
    let (ok, said) = tool(fx, "build.py", &[data_file(fx)]);
    assert!(ok, "{said}");
    let built: Value = serde_json::from_str(&fs::read_to_string(fx.root.join("out/own/data.json")).unwrap()).unwrap();
    built["press"][which].as_str().unwrap().to_string()
}

const GONE: &str = "<div data-item=\"chg-N-2\"></div>";

/// An article of the gate, with this in the point that tells what went and this outside of every point.
fn article(fx: &Fx, in_point: &str, outside: &str) -> (bool, String) {
    let page = fx.root.join("article.html");
    let html = format!(
        "<title>A fast page</title><p data-point=\"speed\" data-promise=\"N-1\">You do not wait.</p><p data-point=\"far\" data-promise=\"N-3\">It works on a train.</p>\
         <section data-point=\"paper\"><p>Nobody printed it in all of the last year, so it went.</p>{in_point}</section>{outside}<div data-kit=\"everything\"></div><div data-kit=\"gate\"></div>"
    );
    fs::write(&page, html).unwrap();
    tool(fx, "article.py", &[page, data_file(fx)])
}

fn built(fx: &Fx) {
    let (ok, said) = article(fx, GONE, "");
    assert!(ok, "{said}");
}

fn record_article(fx: &Fx) -> String {
    fx.must(&["page", "set", "gate-plan", URL, "--built", "out/fast"]).all()
}

fn article_button(fx: &Fx, which: &str) -> String {
    let html = fs::read_to_string(fx.root.join("out/fast/index.html")).unwrap();
    let from = html.split_once("id=\"kit-data\">").unwrap().1;
    let kit: Value = serde_json::from_str(from.split_once("</script>").unwrap().0).unwrap();
    kit["press"][which].as_str().unwrap().to_string()
}

fn manifest(fx: &Fx) -> Value {
    serde_json::from_str(&fs::read_to_string(fx.root.join("out/fast/manifest.json")).unwrap()).unwrap()
}

/// The article as a page tool of 0.1.7 leaves it: checked, and nothing said of what is gone.
fn as_an_older_tool(fx: &Fx) {
    let mut m = manifest(fx);
    m.as_object_mut().unwrap().remove("removed");
    fs::write(fx.root.join("out/fast/manifest.json"), m.to_string()).unwrap();
}

#[test]
fn both_ways_to_approve_on_the_gates_own_page_cover_the_removal_that_it_shows() {
    for which in BUTTONS {
        let fx = without_second();
        own_page(&fx);
        let d = data(&fx);
        assert_eq!(d["removed"], json!([{"id": "N-2", "item": "chg-N-2"}]));
        let list = &d["sections"][0];
        assert!(!list["note"].as_str().unwrap().contains("needs an answer of its own"), "{list}");
        let shown = list.to_string();
        assert!(shown.contains("N-2 is gone") && shown.contains("It prints on one sheet."), "{shown}");
        let o = press(&fx, &own_button(&fx, which));
        covered(&fx, &o, which);
        let waits = fx.must(&["status", "--json"]).json()["build_waits"].as_array().unwrap().len();
        assert_eq!(waits == 1, which == "approve_later");
    }
}

#[test]
fn both_ways_to_approve_on_an_article_cover_the_removal_that_it_shows() {
    for which in BUTTONS {
        let fx = without_second();
        built(&fx);
        assert_eq!(manifest(&fx)["removed"], json!(["N-2"]));
        let said = record_article(&fx);
        assert!(!said.contains("promises that are gone"), "{said}");
        let o = press(&fx, &article_button(&fx, which));
        covered(&fx, &o, which);
    }
}

/// Both pages of one round can be open at once, and each press is about the page that it was made on.
#[test]
fn a_press_on_the_gates_own_page_counts_by_that_page_beside_an_article_that_shows_less() {
    let fx = without_second();
    own_page(&fx);
    built(&fx);
    as_an_older_tool(&fx);
    record_article(&fx);
    let o = press(&fx, &article_button(&fx, "approve"));
    refused(&fx, &o, &["--change N-2"]);
    let o = press(&fx, &own_button(&fx, "approve"));
    covered(&fx, &o, "the gate's own page");
}

#[test]
fn a_reject_lets_go_of_nothing_on_either_page() {
    for on_article in [false, true] {
        let fx = without_second();
        let sentence = match on_article {
            true => {
                built(&fx);
                record_article(&fx);
                article_button(&fx, "reject")
            }
            false => {
                own_page(&fx);
                own_button(&fx, "reject")
            }
        };
        let o = press(&fx, &sentence);
        refused(&fx, &o, &["Reject"]);
        assert!(!o.all().contains("--change"), "{}", o.all());
    }
}

#[test]
fn the_page_tool_refuses_an_article_that_does_not_show_what_is_gone() {
    let fx = without_second();
    for (in_point, outside) in [
        ("", ""),
        ("", GONE),
        ("<p>N-2 is gone.</p>", ""),
        ("<div hidden><div data-item=\"chg-N-2\"></div></div>", ""),
        ("<div style=\"display: none\" data-item=\"chg-N-2\"></div>", ""),
        ("<template><div data-item=\"chg-N-2\"></div></template>", ""),
    ] {
        let (ok, said) = article(&fx, in_point, outside);
        assert!(!ok && said.contains("promises that are gone") && said.contains("chg-N-2"), "{in_point}{outside}: {said}");
    }
    // A fold is fine: the reader opens it where the text tells why the promise went.
    let (ok, said) = article(&fx, "<details><summary>What it said</summary><div data-item=\"chg-N-2\"></div></details>", "");
    assert!(ok, "{said}");
    // The note on entries that a sentence tells already would lead to a page that is refused.
    assert!(!said.contains("chg-N-2 at"), "{said}");
    // The engine's own page is not built either from data that names a removal and not what the promise said.
    let mut d = data(&fx);
    d.as_object_mut().unwrap().remove("press");
    let facts = d["sections"][0]["groups"][0]["items"][0]["facts"].as_array_mut().unwrap();
    facts.retain(|f| f["k"] != "was");
    let bare = fx.root.join("bare.json");
    fs::write(&bare, d.to_string()).unwrap();
    let (ok, said) = tool(&fx, "build.py", &[bare]);
    assert!(!ok && said.contains("does not show what they said: N-2"), "{said}");
}

#[test]
fn a_press_on_an_article_that_did_not_show_it_is_refused_with_words_that_work() {
    let fx = without_second();
    built(&fx);
    as_an_older_tool(&fx);
    let said = record_article(&fx);
    assert!(said.contains("promises that are gone: N-2"), "{said}");
    let sentence = article_button(&fx, "approve");
    let o = press(&fx, &sentence);
    refused(&fx, &o, &["does not say that these promises are gone", "--change N-2", "`Approved, N-2 can go.`", "open the gate `plan` again"]);
    let o = yes(&fx, "Approved, N-2 can go.", &["--change", "N-2"]);
    covered(&fx, &o, "the words of the refusal");
}

#[test]
fn the_words_of_the_refusal_work_for_several_promises_too() {
    let fx = approved();
    records(&fx, &[FIRST]);
    open(&fx);
    fx.must(&["page", "set", "gate-plan", "--chat"]);
    let text = "Approved, N-2 and N-3 can go.";
    let o = yes(&fx, text, &[]);
    assert!(o.code == 2 && o.all().contains("--change N-2,N-3"), "{}", o.all());
    let o = word(&fx, text, &["--change", "N-2,N-3"]);
    covered(&fx, &o, text);
}

#[test]
fn a_page_from_before_the_removal_does_not_cover_it() {
    // The page of the round that is open holds the promise, which went after it was made.
    let fx = approved();
    open(&fx);
    own_page(&fx);
    let sentence = own_button(&fx, "approve");
    records(&fx, &[FIRST, THIRD]);
    fx.must(&["status"]);
    let o = press(&fx, &sentence);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(stands(&fx), (true, vec!["N-2".to_string()]));
    // The page of an older round, pressed when a newer one shows the removal, approves nothing at all.
    let fx = approved();
    open(&fx);
    own_page(&fx);
    let sentence = own_button(&fx, "approve");
    records(&fx, &[FIRST, THIRD]);
    open(&fx);
    own_page(&fx);
    let o = press(&fx, &sentence);
    refused(&fx, &o, &["another page than the one of this gate"]);
    // So does an article that was recorded before the one that shows it.
    built(&fx);
    as_an_older_tool(&fx);
    record_article(&fx);
    let older = article_button(&fx, "approve");
    let (ok, said) = article(&fx, &format!("<p>It went.</p>{GONE}"), "");
    assert!(ok, "{said}");
    record_article(&fx);
    let o = press(&fx, &older);
    refused(&fx, &o, &["another page than the one of this gate"]);
    let o = press(&fx, &article_button(&fx, "approve"));
    covered(&fx, &o, "the newer article");
}

#[test]
fn typed_words_cover_what_the_page_showed_and_need_the_option_when_they_say_more() {
    for text in ["Approved.", "Yes", "ok", "I approve", "Yes, approved, thanks!", "Approved, build later."] {
        let fx = without_second();
        own_page(&fx);
        let o = yes(&fx, text, &[]);
        covered(&fx, &o, text);
    }
    // Words on what is gone need no id.
    for text in [
        "Approved, but keep the one-sheet printing.",
        "Approved. I still want it to print on one sheet.",
        "Yes, approved, with the printing.",
    ] {
        let fx = without_second();
        own_page(&fx);
        let o = yes(&fx, text, &[]);
        assert!(o.code == 2, "{text}: {}", o.all());
        assert!(!o.all().contains("Approved the gate"), "{text}: {}", o.all());
        assert_eq!(stands(&fx), (false, vec!["N-2".to_string()]), "{text}");
    }
    let fx = without_second();
    own_page(&fx);
    let o = yes(&fx, "Approved. I still want it to print on one sheet.", &[]);
    refused(&fx, &o, &["say more than a yes", "--change N-2", "Put the promises back"]);

    let fx = without_second();
    own_page(&fx);
    let text = "Approved, and N-2 may go.";
    let o = yes(&fx, text, &[]);
    refused(&fx, &o, &["say more than a yes", "--change N-2", "Put the promises back"]);
    let o = word(&fx, text, &["--change", "N-2"]);
    covered(&fx, &o, text);

    // The article that is linked did not show it, whatever the gate's own page shows.
    let fx = without_second();
    built(&fx);
    as_an_older_tool(&fx);
    record_article(&fx);
    let o = yes(&fx, "Approved.", &[]);
    refused(&fx, &o, &["--change N-2", "Put the promises back", "open the gate `plan` again"]);
    let o = word(&fx, "Approved.", &["--change", "N-2"]);
    covered(&fx, &o, "with the option");
}

#[test]
fn a_promise_that_is_back_when_the_press_comes_is_not_let_go() {
    let fx = without_second();
    own_page(&fx);
    let sentence = own_button(&fx, "approve");
    records(&fx, &[FIRST, SECOND, THIRD]);
    let o = press(&fx, &sentence);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("N-2"), "{}", o.all());
    assert_eq!(stands(&fx), (true, vec![]));
}

#[test]
fn a_removal_is_shown_under_the_id_that_the_page_gives_its_entry() {
    let fx = approved();
    records(&fx, &[FIRST, THIRD, "- chg-N-2 | note | An item with the id of the entry.\n"]);
    open(&fx);
    own_page(&fx);
    assert_eq!(data(&fx)["removed"], json!([{"id": "N-2", "item": "list.chg-N-2"}]));
    let o = press(&fx, &own_button(&fx, "approve"));
    covered(&fx, &o, "an entry with another id");
}

/// The gate as its page shows it, and the answer that the human picked under this question.
fn picks(fx: &Fx, question: &str, answer: &str) {
    let payload = json!({"session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": format!("box-{}", question.replace(' ', "-")),
        "tool_input": {"questions": [{"question": question}]},
        "tool_response": {"questions": [{"question": question}], "answers": {question: answer}}});
    let o = fx.bf_stdin(&fx.root, &["hook", "ask-answer"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_picked_yes_covers_no_removal_that_its_question_wants_to_undo() {
    let fx = without_second();
    own_page(&fx);
    for (question, answer) in [
        ("Approve the gate plan, and keep the printing?", "Yes"),
        ("Approve the gate plan and keep the printing?", "Yes (Recommended)"),
        ("Do you approve the plan? And should N-2 stay?", "Approve"),
        ("Approve the gate plan, the printed sheet stays?", "Yes"),
    ] {
        picks(&fx, question, answer);
        let o = word(&fx, answer, &[]);
        refused(&fx, &o, &["these promises are kept, and they are gone: N-2", "put N-2 back", "--change N-2"]);
    }
    // The question of the refusal works, with its command.
    let question = "Do you approve the gate plan, and can N-2 go?";
    picks(&fx, question, "Yes");
    let o = word(&fx, "Yes", &["--change", "N-2"]);
    covered(&fx, &o, question);
}

#[test]
fn a_picked_yes_to_a_plain_question_still_covers_the_removal() {
    for question in [
        "Do you approve the gate plan?",
        "Approve the gate plan, and let the printing go?",
        "The printing is gone and the rest stays, approve the plan?",
        "You wanted to keep the printing, and it went. Approve the plan?",
        "Approve the plan, with the printing gone and the speed kept?",
        "Approve the plan without keeping the printing?",
        "Approve the plan? The printing is gone to keep the page light.",
        "Approve the plan, and keep the colours as they are?",
        // In doubt it covers the removal.
        "Approve the plan, and the sheet of colours stays?",
        "For the gate plan: should I keep what the page shows as gone?",
    ] {
        let fx = without_second();
        own_page(&fx);
        picks(&fx, question, "Yes");
        let o = word(&fx, "Yes", &[]);
        covered(&fx, &o, question);
        // The human hears what went, and how it comes back.
        assert!(o.all().contains("- N-2: It prints on one sheet.") && o.all().contains("wants one back"), "{}", o.all());
    }
}

/// A keeping that is the side not picked, that is said no to, or that only tells something, is no plain one.
#[test]
fn a_picked_yes_covers_the_removal_where_its_question_keeps_the_promise_in_doubt() {
    const PRINTS: &str = "It prints on one sheet.";
    const PLACE: &str = "The page keeps your place.";
    const ORDERS: &str = "It keeps orders on one page.";
    for (gone, question, answer) in [
        (PRINTS, "Do you approve the plan, or do you want to keep the printing?", "Approve"),
        (PRINTS, "Do you approve the plan, or should the printing stay?", "Approve"),
        (PRINTS, "Approve the plan, or first restore the printing?", "Approve"),
        (PRINTS, "Do you approve the plan, or keep the printing?", "Yes, approve"),
        (PRINTS, "Approve the plan, now that we keep one sheet fewer?", "Yes"),
        (PLACE, "Approve the plan, and stop keeping your place?", "Yes"),
        (PLACE, "Approve the plan, and never keep your place?", "Yes"),
        (PLACE, "Is it right that the page keeps your place is gone? Approve the plan?", "Yes"),
        (ORDERS, "Approve the plan, which keeps orders on one page?", "Yes"),
    ] {
        let fx = Fx::light_intent();
        let second = format!("- N-2 | promise | {gone}\n");
        records(&fx, &[FIRST, &second, THIRD]);
        open(&fx);
        own_page(&fx);
        assert_eq!(yes(&fx, "Yes, I approve the plan.", &[]).code, 0);
        records(&fx, &[FIRST, THIRD]);
        open(&fx);
        own_page(&fx);
        picks(&fx, question, answer);
        let o = word(&fx, answer, &[]);
        covered(&fx, &o, question);
        assert!(o.all().contains(&format!("- N-2: {gone}")), "{}", o.all());
    }
}
