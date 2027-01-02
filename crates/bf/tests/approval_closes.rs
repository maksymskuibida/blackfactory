//! What a yes to a gate closes on the list for the human: only what the page of the gate showed. The page says it before
//! the yes, and the answer of the command names each entry after it.

use crate::common::Fx;
use crate::rule_files::{rules, Rules};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;

const POLICY: &str = "# Policy\n\nAsk before a release.\n\n## The way of building\n\n";
const URL: &str = "https://example.com/pages/plan";

fn record(r: &Rules, text: &str) {
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), format!("# A\n\n{text}")).unwrap();
}

/// Open the design gate and give the section of its page that holds the open list.
fn opens(r: &Rules, name: &str) -> Value {
    let args = ["gate", "open", name, "--kind", "design", "--json"];
    let opened = r.fx.must(&args).json();
    r.fx.must(&["page", "set", &format!("gate-{name}"), URL]);
    let page = fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap();
    let page: Value = serde_json::from_str(&page).unwrap();
    let mut sections = page["sections"].as_array().unwrap().iter();
    sections.find(|s| s["name"] == "Open list").unwrap().clone()
}

fn ids(rows: &[Value]) -> BTreeSet<String> {
    let of = |x: &Value| x["id"].as_str().unwrap().to_string();
    rows.iter().map(of).collect()
}

fn shown(open: &Value) -> BTreeSet<String> {
    let groups = open["groups"].as_array().unwrap().iter();
    groups.flat_map(|g| ids(g["items"].as_array().unwrap())).collect()
}

fn decides(r: &Rules, what: &str) {
    let texts = ["--why", "w", "--undo", "u", "--redo-cost", "c"];
    r.fx.must(&[&["decision", "add", "--important", "--what", what][..], &texts].concat());
}

/// Two edits of the way of building, the first sight of the rule files, a decision, a proposed rule and a rule file that
/// was changed by hand.
fn with_a_list() -> Rules {
    let r = rules();
    r.starts();
    for way in ["One.\n", "Two.\n"] {
        r.write("factory/policy.md", &[POLICY, way].concat());
        r.fx.must(&["next"]);
    }
    decides(&r, "Chose blue.");
    let rule = ["rule", "propose", "--level", "factory", "--text", "Be brief.", "--why", "x"];
    r.fx.must(&rule);
    r.by_hand("CLAUDE.md", "By hand.\n");
    record(&r, "- N-1 | promise | It works.\n");
    r
}

#[test]
fn a_yes_closes_what_the_page_showed_and_the_answer_names_each() {
    let r = with_a_list();
    let id_of = |start: &str| r.row(start).unwrap()["id"].as_str().unwrap().to_string();
    let (hand, sight) = (id_of("RC-"), id_of("RF-"));
    let open = opens(&r, "plan");
    let on_page = shown(&open);
    let note = open["note"].as_str().unwrap();
    assert!(note.contains("A yes to this gate keeps them as they stand here and closes them, but not RP-1:"), "{note}");
    assert!(note.contains("NOT in force") && note.contains(&format!("type `Keep {hand}`")), "{note}");
    // What comes after the page was made is not on it.
    decides(&r, "Chose green.");

    let o = r.word("Approved.", &["--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    for line in [
        "- The change of the policy, P-1: The policy file differs from the one you accepted.",
        "- The change of the policy, P-2: The section on the way of building in the policy file was changed.",
        "- The decision D-1: Chose blue.",
        &format!("- The change of a rule file, {hand}: CLAUDE.md was changed outside a turn and is not accepted"),
        &format!("- The rule files as first seen, {sight}: These rule files were taken as accepted as they stand: CLAUDE.md"),
        &format!("NOT in force: the change of the rule file behind {hand}."),
        &format!("`bf word --quote \"Keep {hand}\" --keep {hand}`"),
        "Still open: the proposed rule RP-1.",
    ] {
        assert!(o.stdout.contains(line), "{line}\n{}", o.stdout);
    }
    assert!(!o.stdout.contains(" RP-1:") && !o.stdout.contains("D-2"), "{}", o.stdout);

    let left = ids(&r.list());
    assert_eq!(left, ["D-2", "RP-1"].map(String::from).into());
    let closed: BTreeSet<String> = [&hand, &sight, "P-1", "P-2", "D-1"].map(|x| x.to_string()).into();
    assert!(closed.is_subset(&on_page), "{on_page:?}");
    assert_eq!(on_page.difference(&closed).collect::<Vec<_>>(), ["RP-1"]);

    // The changed text by hand is not in force, and the human can still accept it.
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("# Rules\n\nBe kind.\n"));
    let keep = format!("Keep {hand}");
    let o = r.word(&keep, &["--keep", &hand]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.accepted("CLAUDE.md").as_deref(), Some("By hand.\n"));
}

#[test]
fn the_json_answer_and_the_short_form_name_them_and_a_named_entry_is_told_once() {
    let r = with_a_list();
    opens(&r, "plan");
    r.fx.human("Approve the plan and keep D-1.");
    let words = ["--quote", "Approve the plan and keep D-1.", "--keep", "D-1", "--json"];
    let o = r.fx.must(&[&["gate", "approve", "plan"][..], &words].concat()).json();
    let closed = o["closed"].as_array().unwrap();
    assert!(ids(closed).contains("P-1") && !ids(closed).contains("D-1"), "{o}");
    assert_eq!(closed[0]["what"], "The policy file differs from the one you accepted.");
}

#[test]
fn an_approval_that_closes_nothing_else_says_nothing_of_the_list() {
    let r = rules();
    r.starts();
    record(&r, "- N-1 | promise | It works.\n");
    opens(&r, "plan");
    let o = r.word("Approved.", &["--gate", "plan"]);
    assert!(o.stdout.contains("also closed"), "{}", o.all());
    let open = opens(&r, "plan");
    assert_eq!(open["note"], "Nothing waits for your word.");
    let o = r.word("Approved.", &["--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("also closed"), "{}", o.stdout);
}

/// The list as seen closes what it had shown, alone and beside a yes that is refused. Each entry is named, and so is a rule
/// file whose change by hand is not in force.
#[test]
fn the_list_as_seen_names_what_it_closed() {
    for (words, flags, code) in [
        ("I saw the list.", &["--seen"][..], 0),
        ("I saw the list. Yes, but rename the button.", &["--gate", "plan", "--seen"], 2),
        ("I saw the list. I do not want RP-1.", &["--loosen-judge", "--seen", "--decline", "RP-1"], 2),
    ] {
        let r = with_a_list();
        let hand = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
        opens(&r, "plan");
        r.shows_the_list();
        let o = r.word(words, flags);
        assert_eq!(o.code, code, "{words}: {}", o.all());
        for line in [
            "- The decision D-1: Chose blue.",
            &format!("- The change of a rule file, {hand}: CLAUDE.md was changed outside a turn and is not accepted"),
            &format!("NOT in force: the change of the rule file behind {hand}."),
            &format!("`bf word --quote \"Keep {hand}\" --keep {hand}`"),
        ] {
            assert!(o.all().contains(line), "{words}: {line}\n{}", o.all());
        }
        assert_ne!(r.accepted("CLAUDE.md").as_deref(), Some("By hand.\n"));
        assert!(r.row("RC-").is_none() && r.row("D-1").is_none(), "{words}");
    }
}

/// A change whose text is on the page is closed with it. One that asks for a redo, and a change that the page leaves out,
/// stay.
#[test]
fn the_page_says_which_entries_a_yes_leaves_open() {
    let r = rules();
    record(&r, "- N-1 | promise | One.\n");
    opens(&r, "plan");
    assert_eq!(r.word("Approved.", &["--gate", "plan"]).code, 0);
    decides(&r, "Chose blue.");
    r.shows_the_list();
    assert_eq!(r.word("Redo D-1.", &["--redo", "D-1"]).code, 0);
    record(&r, "- N-1 | promise | One.\n- N-2 | promise | Two.\n");
    let open = opens(&r, "plan");
    assert_eq!(shown(&open), ["D-1", "chg-N-2"].map(String::from).into());
    let note = open["note"].as_str().unwrap();
    assert!(note.contains("but not D-1: each"), "{note}");
    // A redo waits for Claude, and the yes answers the change.
    assert!(!waits(&open, "D-1") && !waits(&open, "chg-N-2"), "{open}");
    let o = r.word("Approved.", &["--gate", "plan"]);
    assert!(o.stdout.contains("- chg-N-2: N-2 is a new promise since you last approved."), "{}", o.all());
    assert!(!o.stdout.contains("D-1:"), "{}", o.stdout);
    assert_eq!(ids(&r.list()), ["D-1".to_string()].into());

    // The page of one record shows the change of the other one, and approves no text of it.
    let records = r.fx.project().records_dir();
    fs::write(records.join("b.md"), "# B\n\n- N-3 | promise | Three.\n").unwrap();
    let file = records.join("a.md").display().to_string();
    let args = ["gate", "open", "part", "--kind", "look", "--file", &file, "--json"];
    let opened = r.fx.must(&args).json();
    r.fx.must(&["page", "set", "gate-part", URL]);
    let page = fs::read_to_string(opened["data_json"].as_str().unwrap()).unwrap();
    assert!(page.contains("A yes to this gate closes none of them"), "{page}");
    let o = r.word("Approved.", &["--gate", "part"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("also closed"), "{}", o.stdout);
    assert_eq!(ids(&r.list()), ["D-1", "chg-N-3"].map(String::from).into());
}

/// Whether an entry of the open list says on the page that it waits for the human.
fn waits(open: &Value, id: &str) -> bool {
    let items = open["groups"][0]["items"].as_array().unwrap();
    let item = items.iter().find(|i| i["id"] == id).unwrap();
    let facts = item["facts"].as_array().into_iter().flatten();
    facts.into_iter().any(|f| f["k"] == "waits" && f["value"] == "you")
}

/// The page says that a yes leaves a proposal on the list. That holds for one that can no longer be made too.
#[test]
fn a_yes_leaves_a_proposal_that_can_no_longer_be_made() {
    let r = rules();
    r.starts();
    record(&r, "- N-1 | promise | It works.\n");
    let change = ["rule", "propose", "--level", "factory", "--change", "Be kind.", "--text", "Be brief.", "--why", "x"];
    r.fx.must(&change);
    // The human accepts another text by hand, in which the rule does not stand.
    r.by_hand("CLAUDE.md", "# Rules\n\nBe quick.\n");
    let hand = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    r.shows_the_list();
    let o = r.word(&format!("Keep {hand}"), &["--keep", &hand]);
    assert_eq!(o.code, 0, "{}", o.all());
    let row = r.row("RP-1").unwrap();
    assert!(row["what"].as_str().unwrap().contains("can no longer be made"), "{row}");
    let open = opens(&r, "plan");
    assert!(open["note"].as_str().unwrap().contains("not RP-1"), "{open}");
    // The page never hides it: it waits for an answer of its own.
    assert!(waits(&open, "RP-1"), "{open}");
    let o = r.word("Approved.", &["--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("Still open: the proposed rule RP-1."), "{}", o.stdout);
    assert!(r.row("RP-1").is_some(), "{}", json!(r.list()));
}

/// A page whose policy entry P-1 has a text that nothing holds any more: a large one, noted by its hash, and gone since.
/// A decision D-1 waits beside it.
fn with_a_gone_text(change: &dyn Fn(&Rules)) -> (Rules, Value) {
    let r = Rules { fx: Fx::new_real().light() };
    r.write("factory/policy.md", &format!("{POLICY}{}", "One more line.\n".repeat(20_000)));
    r.fx.must(&["policy"]);
    change(&r);
    decides(&r, "Chose A.");
    record(&r, "- N-1 | promise | It works.\n");
    let open = opens(&r, "plan");
    (r, open)
}

fn edits_again(r: &Rules) {
    r.write("factory/policy.md", &format!("{POLICY}In pairs.\n"));
}

fn deletes(r: &Rules) {
    fs::remove_file(r.path("factory/policy.md")).unwrap();
}

fn on_the_list(r: &Rules) -> BTreeSet<String> {
    ids(&r.list())
}

/// The gate is approved and what its page showed is closed. The edit whose text it could not show stays, and both the page
/// and the answer say so.
#[test]
fn a_yes_leaves_an_edit_of_the_policy_open_whose_text_the_page_could_not_show() {
    for (change, closed) in [
        (&edits_again as &dyn Fn(&Rules), &["D-1", "P-2"][..]),
        (&deletes, &["D-1"]),
    ] {
        for next in [false, true] {
            let (r, open) = with_a_gone_text(change);
            let note = open["note"].as_str().unwrap();
            let left = "but not P-1 (this page cannot show its text: type `Keep P-1` in a message of its own to close it): each";
            assert!(note.contains(left), "{note}");
            assert_eq!(note.matches("P-1").count(), 2, "{note}");
            if next {
                r.fx.shows(&["next"]);
            }
            let o = r.word("Yes, I approve the plan.", &["--gate", "plan"]);
            assert_eq!(o.code, 0, "{}", o.all());
            assert!(o.stdout.contains("Approved the gate plan."), "{}", o.all());
            for id in closed {
                assert!(o.stdout.contains(&format!(" {id}: ")), "{}", o.all());
            }
            assert!(!o.stdout.contains(", P-1: "), "{}", o.all());
            assert!(o.stdout.contains("Still open: the change of the policy, P-1. Its text could not be shown, so this word does not close it."), "{}", o.all());
            assert_eq!(on_the_list(&r), BTreeSet::from(["P-1".to_string()]));
            // The way on that the answer names.
            let o = r.word("Keep P-1.", &["--keep", "P-1"]);
            assert_eq!(o.code, 0, "{}", o.all());
            assert!(on_the_list(&r).is_empty());
        }
    }
}

/// No page and no list showed the text, so words on the whole list and a yes that names no id do not close the edit either.
/// `bf next` says that the text is missing.
#[test]
fn only_its_own_id_closes_an_edit_whose_text_could_not_be_shown() {
    let left = BTreeSet::from(["P-1".to_string()]);
    for change in [&edits_again as &dyn Fn(&Rules), &deletes] {
        let (r, _) = with_a_gone_text(change);
        for _ in 0..2 {
            let shown = r.fx.shows(&["next"]).stdout;
            assert!(shown.contains("P-1: This text cannot be shown."), "{shown}");
            assert!(shown.contains("`Keep P-1` does."), "{shown}");
        }
        let o = r.word("Yes, keep it.", &["--keep", "P-1"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("could not be shown to the human"), "{}", o.all());
        let o = r.word("I have seen the list.", &["--seen"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(o.stdout.contains("- The decision D-1: ") && !o.stdout.contains(", P-1: "), "{}", o.all());
        assert_eq!(o.stdout.matches("Still open: the change of the policy, P-1.").count(), 1, "{}", o.all());
        assert_eq!(on_the_list(&r), left);
        // Nothing else is on the list now.
        let o = r.word("I have seen the list.", &["--seen"]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.all().contains("could not be shown to the human"), "{}", o.all());
        let o = r.word("Keep P-1.", &["--keep", "P-1"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(on_the_list(&r).is_empty());
    }
}

#[test]
fn the_list_as_seen_beside_a_yes_leaves_an_edit_open_whose_text_could_not_be_shown() {
    let words = "I have seen the list. Yes, I approve the plan.";
    let flags = ["--gate", "plan", "--seen"];
    for next in [false, true] {
        for json in [false, true] {
            let (r, _) = with_a_gone_text(&edits_again);
            if next {
                r.fx.shows(&["next"]);
            }
            let o = match json {
                false => r.word(words, &flags),
                true => r.word(words, &[&flags[..], &["--json"]].concat()),
            };
            assert_eq!(o.code, 0, "{}", o.all());
            match json {
                false => assert_eq!(o.stdout.matches("Still open: the change of the policy, P-1.").count(), 1, "{}", o.all()),
                true => assert_eq!(o.json()["without_text"], json!(["P-1"]), "{}", o.all()),
            }
            assert_eq!(on_the_list(&r), BTreeSet::from(["P-1".to_string()]));
        }
    }
}

/// A list that showed the text while it was in force counts, though the text is missing now. A yes to a page without it
/// does not close the edit all the same.
#[test]
fn an_edit_whose_text_was_shown_once_is_closed_by_the_list_as_seen_and_by_no_yes() {
    for (words, flags, is_left) in [
        ("I have seen the list.", &["--seen"][..], false),
        ("Yes, I approve the plan.", &["--gate", "plan"], true),
    ] {
        let (r, _) = with_a_gone_text(&|r| {
            let shown = r.fx.shows(&["next"]).stdout;
            assert!(shown.contains("One more line."));
            edits_again(r);
        });
        r.fx.shows(&["next"]);
        let o = r.word(words, flags);
        assert_eq!(o.code, 0, "{}", o.all());
        assert_eq!(on_the_list(&r).contains("P-1"), is_left, "{}", o.all());
    }
}

/// A project can number its promises as the engine numbers the edits of the policy. Each is named as what it is.
#[test]
fn an_edit_of_the_policy_and_a_promise_of_the_same_id_are_told_apart() {
    let r = with_a_list();
    record(&r, "- P-1 | promise | It works.\n- P-2 | promise | It is fast.\n");
    let next = r.fx.must(&["next"]).stdout;
    assert!(next.contains("The change of the policy, P-1: The policy file differs"), "{next}");
    let waits = r.fx.must(&["waiting"]).stdout;
    assert!(waits.contains("The change of the policy, P-1 is on the open list"), "{waits}");
    assert!(!waits.contains("P-1 (It works)"), "{waits}");

    opens(&r, "plan");
    let o = r.word("Approved.", &["--gate", "plan"]);
    for line in ["- The change of the policy, P-1: The policy", "- The change of the policy, P-2: The section", "- The decision D-1: Chose"] {
        assert!(o.stdout.contains(line), "{line}\n{}", o.all());
    }

    record(&r, "- P-1 | promise | It works well.\n");
    let next = r.fx.must(&["next"]).stdout;
    assert!(next.contains("P-1 (It works)") && next.contains("P-2 (It is fast)"), "{next}");
    assert!(!next.contains("(An edit of the policy file)"), "{next}");
    // The panel reads this one, and the twin under `list.` tells it that the id means two things.
    let known = r.fx.must(&["ledger", "--json"]).json()["engine"]["glossary"]["ids"].clone();
    assert_eq!(known["P-1"]["title"], "It works.", "{known}");
    assert_eq!(known["list.P-1"]["label"], "Policy edit", "{known}");
}
