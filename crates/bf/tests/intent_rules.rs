//! The rules that bind the lead of one intent, which are items of kind `rule` in the records, and the line of the
//! checklist that asks for rules worth keeping while a final gate waits.

use crate::common;
use crate::rule_files::rules;
use crate::verify_final::{approve, records, verified};
use common::*;
use serde_json::Value;

const LEAD: &str = "11111111-aaaa-bbbb-cccc-1234567890ab";
const WORKER: &str = "22222222-aaaa-bbbb-cccc-1234567890ab";
/// The first message of a session that another session started.
const BRIEF: &str = "Task (from the session that started this one):\n\nBuild the parser.";

const DESIGN: &str = "# Design\n\n- N-1 | promise | It works.\n";

fn with(rules: &str) -> String {
    format!("{DESIGN}{rules}")
}

fn rows(fx: &Fx) -> Vec<Value> {
    let v = fx.must(&["decision", "list", "--json"]).json();
    let rows = v["open"].as_array().unwrap().iter();
    let mine = rows.filter(|r| r["id"].as_str().unwrap().starts_with("RI-"));
    mine.cloned().collect()
}

fn word(fx: &Fx, text: &str, acts: &[&str]) -> Out {
    fx.human(text);
    fx.bf(&[&["word", "--quote", text], acts].concat())
}

#[test]
fn a_rule_of_the_intent_is_an_item_of_the_records_and_shows_on_the_list() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let rule = "- R-1 | rule | I merge nothing on a Friday.\n  why: Nobody looks on Saturday.\n";
    // One that comes from an earlier run is history and binds nobody.
    records(&p, &with(&format!("{rule}- R-2 | rule | Ask before a merge.\n  from: P-1\n")));
    let found = rows(&fx);
    assert_eq!(found.len(), 1, "{found:?}");
    let said = found[0]["what"].as_str().unwrap();
    for part in [
        "R-1: \"I merge nothing on a Friday.\"",
        "it holds already",
        "Why: Nobody looks on Saturday.",
        "\nKeep leaves R-1 as it stands in the record design.md.",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let id = found[0]["id"].as_str().unwrap().to_string();
    // The human names it by the id that the record gives it. Redo says that the lead writes the record.
    fx.shows(&["decision", "list"]);
    let o = word(&fx, "Redo R-1.", &["--redo", &id]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("Change the item R-1 in design.md"), "{}", o.all());
    let o = word(&fx, "Keep R-1.", &["--keep", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(rows(&fx).is_empty());
    // Other words are another rule, which the human has not seen.
    records(&p, &with("- R-1 | rule | I merge nothing on a Sunday.\n"));
    assert_eq!(rows(&fx).len(), 1);
    fx.shows(&["decision", "list"]);
    assert_eq!(word(&fx, "I saw the list.", &["--seen"]).code, 0);
    assert!(rows(&fx).is_empty());
    // Where the record asks for approval of its rules they are promises, and the gates look after them.
    records(&p, "# Design\n\napprove: rule\n\n- N-1 | promise | It works.\n- R-1 | rule | No Fridays.\n");
    assert!(rows(&fx).is_empty());
}

/// How many rules the line of the checklist counts, or nothing when it is not there.
fn counted(fx: &Fx, session: &str) -> Option<String> {
    let args = ["next", "--json", "--intent", "first"];
    let o = fx.bf_env(&fx.root, &args, "", &[("CLAUDE_CODE_SESSION_ID", session)]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    let mut lines = v["checklist"].as_array().unwrap().iter().filter_map(|l| l.as_str());
    let line = lines.find(|l| l.starts_with("rules worth keeping:"))?;
    Some(line.rsplit(' ').next().unwrap().to_string())
}

#[test]
fn the_final_gate_always_asks_for_rules_worth_keeping_and_counts_them() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let brief = serde_json::json!({"session_id": WORKER, "cwd": fx.root.to_string_lossy(), "prompt": BRIEF});
    fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    fx.commit_all("all");
    let root = fx.root.display().to_string();
    verified(&fx, &p, "# Results\n\n- N-1 | pass | I saw it work.\n  steps: Opened it.\n");
    assert_eq!(counted(&fx, LEAD), None, "no final gate was asked for");
    let open = ["gate", "open", "done", "--kind", "final", "--dir", &root];
    let said = fx.must(&open).stdout;
    assert!(said.contains("Proposed or set in this intent: 0"), "{said}");
    assert_eq!(counted(&fx, LEAD).as_deref(), Some("0"));
    assert_eq!(counted(&fx, WORKER), None, "a session under another is not asked");
    // Three of different kinds. None of them takes the line off, and none is refused because of it.
    fx.must(&["rule", "propose", "--level", "factory", "--text", "Test first.", "--why", "It pays."]);
    fx.must(&["duty", "add", "review", "--for", "everyone", "--proof", "record", "--why", "Two read."]);
    assert_eq!(counted(&fx, LEAD).as_deref(), Some("2"));
    fx.must(&["hooks", "add", "pre-tool", "--refuse", "No pushes.", "--match", "git push *", "--intent", "first"]);
    assert_eq!(counted(&fx, LEAD).as_deref(), Some("3"));
    let design = with("- R-1 | rule | I ask first.\n");
    records(&p, &design);
    assert_eq!(counted(&fx, LEAD).as_deref(), Some("4"));
    records(&p, DESIGN);
    // It goes when the gate is closed.
    fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
    let o = word(&fx, "Yes, I approve the gate done as it stands.", &["--gate", "done"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(counted(&fx, LEAD), None, "{}", o.all());
}

#[test]
fn bf_next_tells_a_lead_to_propose_and_what_wakes_it() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let brief = serde_json::json!({"session_id": WORKER, "cwd": fx.root.to_string_lossy(), "prompt": BRIEF});
    fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
    let next = |session: &str| {
        let args = ["next", "--intent", "first"];
        let o = fx.bf_env(&fx.root, &args, "", &[("CLAUDE_CODE_SESSION_ID", session)]);
        assert_eq!(o.code, 0, "{}", o.all());
        o.stdout
    };
    let (propose, begin, wake) = (
        "Propose a rule the moment you see one",
        "say what you reuse",
        "A watch does not last",
    );
    let said = next(LEAD);
    assert!(said.contains(propose) && said.contains(begin) && !said.contains(wake), "{said}");
    std::fs::create_dir_all(p.layout.jobs_dir()).unwrap();
    std::fs::write(p.layout.jobs_dir().join("door"), "Fix the door.\n").unwrap();
    records(&p, DESIGN);
    approve(&fx, &p, "plan", "design");
    let said = next(LEAD);
    assert!(said.contains(propose) && !said.contains(begin) && said.contains(wake), "{said}");
    let said = next(WORKER);
    assert!(!said.contains(propose) && !said.contains(wake), "{said}");
}

fn set(fx: &Fx, session: &str, rule: &str, more: &[&str]) -> Out {
    let args = ["rule", "propose", "--level", "intent", "--intent", "first", "--text", rule, "--why", "It pays.", "--json"];
    fx.bf_env(&fx.root, &[&args[..], more].concat(), "", &[("CLAUDE_CODE_SESSION_ID", session)])
}

#[test]
fn a_lead_sets_a_rule_of_the_intent_with_the_command() {
    let fx = Fx::light_intent();
    let p = fx.project();
    records(&p, &with("- R-4 | rule | I ask first.\n"));
    let o = set(&fx, LEAD, "- I merge nothing\n  on a Friday.", &[]);
    assert_eq!(o.code, 0, "{}", o.all());
    let made = o.json();
    assert_eq!((&made["id"], &made["file"]), (&"R-5".into(), &"rules.md".into()));
    let file = p.records_dir().join("rules.md");
    let text = std::fs::read_to_string(&file).unwrap();
    let item = "\n\n- R-5 | rule | I merge nothing on a Friday.\n  why: It pays.\n";
    assert!(text.ends_with(item), "{text}");
    // It holds and is on the list, and no judge and no proposal is needed.
    let shown = rows(&fx);
    let row = shown.iter().find(|r| r["id"] == made["entry"]).unwrap();
    assert!(row["what"].as_str().unwrap().contains("holds already"), "{row}");
    let known = set(&fx, LEAD, "I merge nothing on a Friday.", &[]).json();
    assert_eq!((&known["id"], &known["known"]), (&"R-5".into(), &true.into()));
    assert_eq!(set(&fx, LEAD, "I test first.", &[]).json()["id"], "R-6");
    // It names no file and no other step.
    let before = std::fs::read_to_string(&file).unwrap();
    for more in [&["--file", "CLAUDE.md"][..], &["--change", "I test first."], &["--new", "-"], &["--remove", "x"]] {
        assert_eq!(set(&fx, LEAD, "Another.", more).code, 2, "{more:?}");
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    // Where the record asks for approval of its rules, an item there is a promise and holds nothing.
    let asks = "# Rules\n\napprove: rule\n\n- R-5 | rule | One.\n";
    std::fs::write(&file, asks).unwrap();
    let o = set(&fx, LEAD, "Another.", &[]);
    assert!(o.code == 2 && o.all().contains("asks for the approval"), "{}", o.all());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), asks);
}

#[test]
fn a_session_under_another_and_an_agent_set_no_rule_of_the_intent() {
    let fx = Fx::light_intent();
    let brief = serde_json::json!({"session_id": WORKER, "cwd": fx.root.to_string_lossy(), "prompt": BRIEF});
    fx.bf_stdin(&fx.root, &["human-turn"], &brief.to_string());
    let o = set(&fx, WORKER, "I ask first.", &[]);
    assert!(o.code == 2 && o.all().contains("only the lead"), "{}", o.all());
    let args = ["rule", "propose", "--level", "intent", "--text", "I ask first.", "--why", "It pays."];
    let o = fx.in_harness("a-1", &args);
    assert!(o.code == 2 && o.all().contains("only the lead"), "{}", o.all());
    assert!(!fx.project().records_dir().join("rules.md").exists());
    // While the agent's call is under way nobody can say who asks, so the lead is told to wait.
    let mut call = fx.call_under_way("a-1", &args, "");
    let o = fx.in_harness("", &args);
    assert!(o.code == 2 && o.all().contains("more than one caller"), "{}", o.all());
    assert!(o.all().contains("wait until the other command has ended"), "{}", o.all());
    assert!(!fx.project().records_dir().join("rules.md").exists());
    call["hook_event_name"] = "PostToolUse".into();
    fx.bf_stdin(&fx.root, &["hook", "post-tool"], &call.to_string());
    // The same agent may propose, and the session it works in may set.
    let space = ["rule", "propose", "--level", "space", "--text", "We ask first.", "--why", "It pays."];
    let o = fx.in_harness("a-1", &space);
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.in_harness("", &args);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// RP-1 with these words, proposed at this level.
fn proposed(level: &str) -> Fx {
    let fx = Fx::light_intent();
    fx.commit_all("rules");
    fx.human("Good morning.");
    fx.must(&["rule", "propose", "--level", level, "--text", TURNED_DOWN, "--why", "It pays."]);
    fx.shows(&["decision", "list"]);
    fx
}

const TURNED_DOWN: &str = "Merge nothing on a Friday.";

/// What the command answers at this level for a rule that has a proposal, and that nothing came into force by it.
fn again(fx: &Fx, level: &str, words: &str) -> (i32, String, Value) {
    let args = ["rule", "propose", "--level", level, "--text", words, "--why", "It pays."];
    let said = fx.bf(&args);
    let answer = fx.bf(&[&args[..], &["--json"]].concat()).json();
    assert!(rows(fx).is_empty(), "{level}: {}", said.all());
    assert!(!fx.project().records_dir().join("rules.md").exists(), "{level}");
    (said.code, said.stdout, answer)
}

#[test]
fn a_rule_that_the_human_turned_down_or_has_to_answer_is_set_for_no_intent() {
    for above in ["space", "factory"] {
        for answers in [&[][..], &["I do not want RP-1."], &["I do not want RP-1.", "No, not that rule."]] {
            let fx = proposed(above);
            for (n, words) in answers.iter().enumerate() {
                let o = word(&fx, words, &["--decline", "RP-1"]);
                assert_eq!(o.code == 0, n == 0, "{words}: {}", o.all());
            }
            let is_closed = !answers.is_empty();
            let at_intent = again(&fx, "intent", TURNED_DOWN);
            assert_eq!((&at_intent.2["id"], &at_intent.2["closed"]), (&"RP-1".into(), &is_closed.into()));
            // It is what the level of the proposal says, in the same words.
            assert_eq!(at_intent, again(&fx, above, TURNED_DOWN), "{above} {answers:?}");
            let broken = again(&fx, "intent", "- Merge nothing\n  on a Friday.");
            assert_eq!(broken, at_intent, "{above} {answers:?}");
        }
    }
    // Another rule is set as before.
    let fx = proposed("space");
    fx.must(&["rule", "propose", "--level", "intent", "--text", "Merge nothing on a Sunday.", "--why", "It pays."]);
    assert_eq!(rows(&fx).len(), 1);
}

/// A file that a turn took away waits as a proposal of no text. It is no answer to a rule.
#[test]
fn a_rule_file_that_was_taken_away_holds_up_no_rule_of_an_intent() {
    for path in ["factory/policy.toml", "CLAUDE.md"] {
        for is_closed in [false, true] {
            let r = rules();
            r.starts();
            std::fs::remove_file(r.path(path)).unwrap();
            r.ends();
            assert!(r.row("RP-1").is_some(), "{path}: {:?}", r.list());
            if is_closed {
                r.shows_the_list();
                let o = r.word("I do not want RP-1.", &["--decline", "RP-1"]);
                assert_eq!(o.code, 0, "{}", o.all());
            }
            let args = ["rule", "propose", "--level", "intent", "--text", TURNED_DOWN, "--why", "It pays."];
            let o = r.fx.must(&args);
            assert_eq!(rows(&r.fx).len(), 1, "{path} {is_closed}: {}", o.all());
        }
    }
}
