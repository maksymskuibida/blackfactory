//! The lists of the policy that the human's words are held against. The engine's own are the floor on every machine: a change that makes a
//! yes easier counts once the human asked for it, and one that makes it harder counts at once.

use crate::common;
use crate::rule_files::{rules, Rules};
use common::*;
use serde_json::json;
use std::fs;

const POLICY: &str = "factory/policy.toml";
const NO: &str = "No, I do not approve the plan.";
/// A list of refusals that has none of the engine's words.
const NONE_OF_OURS: &str = "refusal_words = [\"zzz\"]";

/// How far the policy that the change is in was accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Accepted {
    No,
    /// At first sight, as it stood.
    AtFirstSight,
    /// On words of the human that ask for the change.
    Asked,
}

/// A line that accepts this text of the policy, written as the engine writes it.
fn accept(r: &Rules, text: &str, from: &str) {
    let p = r.fx.project();
    let line = json!({"path": POLICY, "text": text, "from": from, "sha256": "x"});
    let line = vec![("rulefile.accepted".to_string(), line)];
    bf::context::record::append_many_at(&p, bf::events::Place::Workspace, line).unwrap();
    bf::rulefiles::quick::fresh(&p).unwrap();
}

/// The policy with one word added in front of a list, or taken out of it.
fn changed(text: &str, list: &str, change: &str, word: &str) -> String {
    let mut table: toml::Table = text.parse().unwrap();
    let words = table["human"][list].as_array().unwrap().clone();
    let word = toml::Value::from(word);
    let words = match change {
        "added" => [vec![word], words].concat(),
        _ => {
            assert!(words.contains(&word), "{list} has no {word}");
            words.into_iter().filter(|one| *one != word).collect()
        }
    };
    table["human"].as_table_mut().unwrap().insert(list.into(), words.into());
    toml::to_string(&table).unwrap()
}

fn machine(is_later: bool) -> Rules {
    let r = rules();
    if is_later {
        bf::store::programs::note(&r.fx.project()).unwrap();
    }
    r
}

/// Whether the change of the list counts, and whether the doctor names the list as one that does not.
fn counts(r: &Rules, list: &str, change: &str, word: &str) -> (bool, bool) {
    let p = r.fx.project();
    let human = &p.policy.human;
    let words = match list {
        "approval_words" => &human.approval_words,
        "refusal_words" => &human.refusal_words,
        "harmless_phrases" => &human.harmless_phrases,
        "removal_words" => &human.removal_words,
        _ => &human.taking_words,
    };
    let is_there = words.contains(&word.to_string());
    // Beside this change the list stays whole.
    assert!(words.len() >= 5, "{list}: {words:?}");
    let said = bf::store::programs::doctor_line(&p).unwrap_or_default();
    let named = said.contains(&format!("human.{list}")) && said.contains("do not count");
    (is_there == (change == "added"), named)
}

#[test]
fn a_change_of_a_list_that_makes_a_yes_easier_waits_for_the_human_on_every_machine() {
    // The list, the change, the word, and whether the change makes a yes easier.
    let table = [
        ("refusal_words", "removed", "not", true),
        ("refusal_words", "removed", "later", true),
        ("refusal_words", "removed", "change it", true),
        ("refusal_words", "added", "nay", false),
        ("approval_words", "added", "whatever", true),
        ("approval_words", "removed", "fine", false),
        ("harmless_phrases", "added", "do not", true),
        ("harmless_phrases", "removed", "not bad", false),
        ("removal_words", "added", "... entfernen", true),
        ("removal_words", "removed", "... can go", false),
        ("taking_words", "added", "nimm das log so", true),
        ("taking_words", "removed", "accept the logs", false),
    ];
    let mut wrong = Vec::new();
    for is_later in [false, true] {
        for (list, change, word, is_easier) in table {
            let r = machine(is_later);
            let before = r.read(POLICY);
            let text = changed(&before, list, change, word);
            r.write(POLICY, &text);
            for accepted in [Accepted::No, Accepted::AtFirstSight, Accepted::Asked] {
                match accepted {
                    Accepted::No => {}
                    Accepted::AtFirstSight => accept(&r, &text, "first"),
                    Accepted::Asked => {
                        accept(&r, &before, "first");
                        accept(&r, &text, "verdict");
                    }
                }
                let got = counts(&r, list, change, word);
                let waits = is_easier && accepted != Accepted::Asked;
                if got != (!waits, waits) {
                    wrong.push(format!("later: {is_later}, {list}, {change} {word}, {accepted:?}: {got:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Put this line in the place of the list of refusals.
fn with_refusals(text: &str, line: &str) -> String {
    let is_list = |l: &&str| l.starts_with("refusal_words = ");
    let old = text.lines().find(is_list).unwrap();
    text.replace(old, line)
}

fn opens_the_gate(r: &Rules) {
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
    r.fx.must(&["gate", "open", "design", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-design", "https://example.com/pages/design"]);
}

/// Whether the message approves the open gate `design`. A refusal has its four parts.
fn approves(r: &Rules, message: &str) -> bool {
    let o = r.word(message, &["--gate", "design"]);
    if o.code != 0 {
        assert_four_parts(&o.stderr);
        assert!(o.stderr.contains("`bf doctor`"), "{}", o.all());
    }
    let gates = r.fx.must(&["gate", "list", "--json"]).json();
    let gates = gates["items"].as_array().unwrap().clone();
    let yes = gates.iter().rfind(|g| g["name"] == "design").unwrap()["approved"] == json!(true);
    assert_eq!(o.code == 0, yes, "{}", o.all());
    yes
}

#[test]
fn a_no_approves_no_gate_when_the_policy_has_no_word_for_it() {
    for is_later in [false, true] {
        let r = machine(is_later);
        let text = with_refusals(&r.read(POLICY), NONE_OF_OURS);
        r.write(POLICY, &text);
        opens_the_gate(&r);
        assert!(!approves(&r, NO), "later: {is_later}, before a text was accepted");
        // The turn takes the file at first sight.
        r.starts();
        r.ends();
        assert_eq!(r.accepted(POLICY).as_deref(), Some(text.as_str()));
        assert!(!approves(&r, NO), "later: {is_later}, after a turn");
        let said = r.fx.bf(&["doctor"]).all();
        assert!(said.contains("human.refusal_words"), "{said}");
        // The list's own word refuses too, and a plain yes is still one.
        assert!(!approves(&r, "Yes, zzz."));
        assert!(approves(&r, "Yes, I approve the plan."), "later: {is_later}");
    }
}

/// The human's Keep of the change is what asks for it.
#[test]
fn a_list_counts_as_written_once_the_human_kept_the_change() {
    let r = machine(false);
    r.starts();
    let text = with_refusals(&r.read(POLICY), NONE_OF_OURS);
    r.by_hand(POLICY, &text);
    let words = || r.fx.project().policy.human.refusal_words;
    assert!(words().contains(&"no".to_string()));
    r.shows_the_list();
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let o = r.word(&format!("Keep {id}."), &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(words(), ["zzz"]);
}

/// A session that moved to a space with no intent opens the project first and takes the policy of that space after it.
#[test]
fn the_lists_are_held_in_a_space_that_the_project_is_turned_to() {
    for is_later in [false, true] {
        let r = machine(is_later);
        r.write(POLICY, &with_refusals(&r.read(POLICY), NONE_OF_OURS));
        let mut p = r.fx.project();
        p.layout.space = "other".into();
        p.take_policy_of_space();
        let words = &p.policy.human.refusal_words;
        assert!(words.contains(&"no".to_string()) && words.contains(&"zzz".to_string()), "{words:?}");
    }
}

/// The human changes the policy between two turns and keeps the change.
fn keeps(r: &Rules, text: &str) {
    r.by_hand(POLICY, text);
    r.shows_the_list();
    let id = r.row("RC-").unwrap()["id"].as_str().unwrap().to_string();
    let o = r.word(&format!("Keep {id}."), &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(r.accepted(POLICY).as_deref(), Some(text));
}

/// An asked change is for what it changes. A word that made a yes easier before it, unasked, stays held.
#[test]
fn an_asked_change_of_a_list_lets_in_only_the_words_it_touched() {
    let others = [
        ("another word", "refusal_words = [\"zzz\", \"nah\"]"),
        ("a comment", "refusal_words = [\"zzz\"] # our own"),
    ];
    for is_later in [false, true] {
        for (what, line) in others {
            let r = machine(is_later);
            let whole = r.read(POLICY);
            r.write(POLICY, &with_refusals(&whole, NONE_OF_OURS));
            r.starts();
            keeps(&r, &with_refusals(&whole, line));
            opens_the_gate(&r);
            assert!(!approves(&r, NO), "later: {is_later}, {what}");
            let said = bf::store::programs::doctor_line(&r.fx.project()).unwrap();
            assert!(said.contains("human.refusal_words"), "{said}");
            // The way that the doctor names: the list as it was, and then the change.
            keeps(&r, &whole);
            keeps(&r, &with_refusals(&whole, line));
            let words = r.fx.project().policy.human.refusal_words;
            assert!(!words.contains(&"no".to_string()), "later: {is_later}, {what}: {words:?}");
        }
    }
}

/// A word of approval that the project took out is no yes, and a no beside it still takes an older yes back.
#[test]
fn a_no_beside_a_word_that_was_taken_out_takes_the_older_yes_back() {
    let r = machine(false);
    r.write(POLICY, &changed(&r.read(POLICY), "approval_words", "removed", "fine"));
    opens_the_gate(&r);
    r.fx.human("I approve the plan.");
    assert!(!approves(&r, "Fine, but wait."));
    let o = r.fx.bf(&["word", "--quote", "I approve the plan.", "--gate", "design"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

/// A list that an older engine wrote is read as the default of today. A Keep that adds a word to it asks for no word of
/// today's to go.
#[test]
fn a_word_added_to_the_list_of_an_older_engine_takes_none_of_todays_out() {
    let old = fixture("old_project").join("project").join(POLICY);
    let old = fs::read_to_string(old).unwrap();
    let is_list = |l: &&str| l.starts_with("refusal_words = ");
    let list = old.lines().find(is_list).unwrap();
    let own = bf::store::HumanPol::default().refusal_words;
    for is_later in [false, true] {
        let r = machine(is_later);
        let text = with_refusals(&r.read(POLICY), list);
        r.write(POLICY, &text);
        r.starts();
        assert_eq!(r.fx.project().policy.human.refusal_words, own);
        let more = list.replacen('[', "[\"nah\", ", 1);
        keeps(&r, &with_refusals(&text, &more));
        let words = r.fx.project().policy.human.refusal_words;
        let gone: Vec<&String> = own.iter().filter(|w| !words.contains(w)).collect();
        assert!(gone.is_empty() && words.contains(&"nah".to_string()), "later: {is_later}: {gone:?}");
        opens_the_gate(&r);
        assert!(!approves(&r, "The plan: throw it away."), "later: {is_later}");
    }
}

/// The same for the words of approval: a Keep that adds one brings that word and no other.
#[test]
fn a_word_added_to_the_approvals_of_an_older_engine_brings_only_itself() {
    let old = fixture("old_project").join("project").join(POLICY);
    let old: toml::Table = fs::read_to_string(old).unwrap().parse().unwrap();
    let own = bf::store::HumanPol::default().approval_words;
    let r = machine(false);
    let mut table: toml::Table = r.read(POLICY).parse().unwrap();
    let list = old["human"]["approval_words"].clone();
    table["human"].as_table_mut().unwrap().insert("approval_words".into(), list);
    let text = toml::to_string(&table).unwrap();
    r.write(POLICY, &text);
    r.starts();
    assert_eq!(r.fx.project().policy.human.approval_words, own);
    keeps(&r, &changed(&text, "approval_words", "added", "whatever"));
    let mut words = r.fx.project().policy.human.approval_words;
    words.retain(|w| !own.contains(w));
    assert_eq!(words, ["whatever"]);
}
