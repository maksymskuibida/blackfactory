//! The rules that the human accepted in an old run, after the move: each one is in force, or proposed on the human's
//! list, or declined by the human, and `bf oldrun check` names every other one. The move itself puts none in force.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::rule_files::{rules, Rules, SESSION};
use crate::rule_judge::{ask, asked, give, install_judge, judged, the_judge_says_asked, seen, token, JUDGE};
use crate::rule_sync::net;
use crate::oldrun_reading::read_all;
use common::*;
use serde_json::json;
use std::fs;
use std::path::Path;

pub const RUN: &str = "main/before";
pub const RULE: &str = "Run the tests before each push.\nNever push on a Friday.";
const NAMED: &str = "The rule P-1, which the human accepted in the old run, is not in force";
const WHY: &str = "Accepted in the old run.";

/// The old run `main/before` below `root`: one approved requirement, a rule the human accepted and one they declined.
/// The text of the accepted one stands in the old run's own rule file, as the old engine wrote it.
pub fn old_run(root: &Path) {
    let snapshot = json!({"R-1": {"h": "h", "rec": {"id": "R-1", "kind": "requirement", "title": "One"}}});
    let lines = [
        json!({"kind": "project.init", "seq": 1}),
        json!({"kind": "gate.open", "seq": 2, "gate": "idea-r1", "gate_kind": "idea", "round": 1, "snapshot": snapshot}),
        json!({"kind": "gate.approve", "seq": 3, "gate": "idea-r1", "quote": "approve", "turn": 1}),
        json!({"kind": "rule.proposed", "seq": 4, "space": "main", "rule": "P-1", "text": RULE}),
        json!({"kind": "rule.proposed", "seq": 5, "space": "main", "rule": "P-2", "text": "Never ask."}),
        json!({"kind": "rule.accepted", "seq": 6, "space": "main", "rule": "P-1", "layer": "project", "quote": "accept P-1"}),
        json!({"kind": "rule.declined", "seq": 7, "space": "main", "rule": "P-2", "quote": "decline P-2"}),
    ];
    let space = root.join("factory/spaces/main");
    let log = space.join("intents/before/log");
    fs::create_dir_all(&log).unwrap();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(log.join("events.jsonl"), text).unwrap();
    fs::create_dir_all(space.join("rules")).unwrap();
    let block = format!("<!-- bf:rule P-1 -->\n{RULE}\n<!-- bf:end P-1 -->\n");
    fs::write(space.join("rules/project.md"), block).unwrap();
    let new = root.join("new-records");
    fs::create_dir_all(&new).unwrap();
    // The files name both rules, which is enough for the declined one only.
    let one = bf::oldrun::units::Unit { n: 1, field: "title".into(), text: "One".into(), ..Default::default() };
    let design = "# Design\n\n## Promises\n\n- A-1 | promise | One thing. [R-1 all]\n  pins: R-1 PIN\n\n## Ledger\n\n\
        - L-1 | rule | Accepted: run the tests before each push, never on a Friday.\n  from: P-1\n\
        - L-2 | rule | Declined: never ask.\n  from: P-2\n";
    fs::write(new.join("design.md"), design.replace("PIN", &bf::oldrun::units::pin(&[one]))).unwrap();
}

const CHECK: [&str; 5] = ["oldrun", "check", RUN, "--records", "new-records"];

fn check(r: &Rules) -> Out {
    r.fx.bf(&CHECK)
}

/// The check finds no gap, lacks nothing but the reading, and says this of the accepted rule.
fn passes(r: &Rules, says: &str) {
    let o = check(r);
    assert!(o.code == 2 && o.all().contains("leave no other gap"), "{}", o.all());
    assert!(o.stdout.contains(says), "{says}: {}", o.stdout);
    assert!(!o.stdout.contains(NAMED), "{}", o.stdout);
}

/// The same with the files in the records of the intent `first`, so that the check knows the space.
fn check_in_the_intent(r: &Rules) -> Out {
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::copy(r.path("new-records/design.md"), records.join("design.md")).unwrap();
    r.fx.bf(&["oldrun", "check", RUN, "--records", &records.to_string_lossy()])
}

fn passes_in_the_intent(r: &Rules, says: &str) {
    let o = check_in_the_intent(r);
    assert!(o.stdout.contains(says), "{says}: {}", o.all());
    assert!(!o.all().contains(NAMED), "{}", o.all());
}

/// The rule file of the space that the run moves into.
const RULES: &str = "factory/spaces/default/rules.md";

const PROPOSE: [&str; 14] = [
    "rule", "propose", "--level", "space", "--space", "default", "--text", RULE, "--why", WHY, "--from-run", RUN,
    "--old-id", "P-1",
];

/// Propose the carried rule, and give the id of the proposal.
fn propose(r: &Rules) -> String {
    let made = r.fx.must(&[&PROPOSE[..], &["--json"]].concat()).json();
    made["id"].as_str().unwrap().to_string()
}

#[test]
fn a_carried_rule_that_is_not_in_force_is_named_by_the_check_until_it_is_proposed() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let before = r.read("CLAUDE.md");
    let o = check(&r);
    assert_eq!(o.code, 2, "{}", o.all());
    let said = o.all();
    assert!(said.contains(NAMED), "{said}");
    // The line holds the whole text and the command, and no other gap is left.
    for part in ["push. Never push on a Friday.", "--old-id P-1", "the check found 1 gaps"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let id = propose(&r);
    let row = r.row(&id).unwrap();
    let what = row["what"].as_str().unwrap();
    assert!(what.contains("P-1") && what.contains("for the intents of the space default"), "{what}");
    passes(&r, &format!("P-1 is proposed as {id}, level space."));
    let all = r.fx.bf(&[&CHECK[..], &["--json"]].concat()).stdout;
    // The "no" of the unread items stands after the data.
    let all = serde_json::Deserializer::from_str(&all).into_iter::<serde_json::Value>().next().unwrap().unwrap();
    let now = json!({"state": "proposed", "proposal": id, "level": "space"});
    assert_eq!(all["rules"], json!([{"rule": "P-1", "now": now}]));
    // Neither the move nor the proposal puts the rule in force.
    r.fx.must(&["oldrun", "start", RUN, "--to", "default/first"]);
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::copy(r.path("new-records/design.md"), records.join("design.md")).unwrap();
    read_all(&r.fx, RUN, &records.to_string_lossy());
    // The proposal waits for the human, and the run is not moved before they answered it.
    let o = r.fx.bf(&["oldrun", "done", RUN]);
    let waits = format!("the human has not answered these rules on their list: {id} (the old rule P-1)");
    assert!(o.code == 2 && o.all().contains(&waits), "{}", o.all());
    assert!(!o.all().contains("Not carried\" as they stand"), "{}", o.all());
    // A yes to a gate would not answer the proposal, so none opens before the answer.
    let gate = r.fx.bf(&["gate", "open", "design", "--kind", "design"]);
    assert!(gate.code == 2 && gate.all().contains("would not answer them") && gate.all().contains(&id), "{}", gate.all());
    r.shows_the_list();
    assert_eq!(r.word(&format!("I do not want {id}."), &["--decline", &id]).code, 0);
    let o = r.fx.bf(&["oldrun", "done", RUN]);
    assert!(o.code == 2 && o.all().contains("no design gate") && !o.all().contains(&waits), "{}", o.all());
    r.fx.must(&["gate", "open", "design", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-design", "https://example.com/x"]);
    let yes = "Yes, I approve the design.";
    assert_eq!(r.word(yes, &["--gate", "design"]).code, 0);
    r.fx.must(&["oldrun", "done", RUN]);
    assert_eq!(r.read("CLAUDE.md"), before);
    assert_eq!(r.accepted("CLAUDE.md"), Some(before));
}

#[test]
fn a_carried_rule_that_is_in_force_already_is_not_proposed_again() {
    let r = rules();
    let wrapped = "# Rules\n\n- Run the tests  before\n  each push. Never push on\n  a Friday.\n- Be kind.\n";
    r.write("CLAUDE.md", wrapped);
    r.fx.commit_all("the rule");
    r.starts();
    old_run(&r.fx.root);
    passes(&r, "The old rule P-1 is in force: its text stands in CLAUDE.md, under the heading \"Rules\".");
    let o = r.fx.bf(&PROPOSE);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(r.lines("rulefile.proposed").is_empty());
}

#[test]
fn a_text_that_nobody_accepted_in_the_rule_file_does_not_cover_the_rule() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.by_hand("CLAUDE.md", &format!("# Rules\n\n- {RULE}\n"));
    let o = check(&r);
    assert!(o.code == 2 && o.all().contains(NAMED), "{}", o.all());
}

#[test]
fn a_closed_carried_proposal_reads_declined_after_the_move() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let before = r.read("CLAUDE.md");
    let id = propose(&r);
    r.shows_the_list();
    let o = r.word(&format!("I do not want {id}."), &["--decline", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    passes(&r, "P-1 was declined after the move");
    assert_eq!(r.accepted("CLAUDE.md"), Some(before));
}

#[test]
fn a_carried_rule_that_the_human_asks_for_is_in_force() {
    let r = judged();
    old_run(&r.fx.root);
    let id = propose(&r);
    let words = "Yes, I want the rule about the tests and Fridays.";
    r.fx.human(words);
    let t = token(&ask(&r, &["--proposal", &id], words));
    let o = give(&r, JUDGE, &t, &asked(RULES));
    assert_eq!(o.code, 0, "{}", o.all());
    passes_in_the_intent(&r, &format!("The old rule P-1 is in force: its text stands in {RULES}."));
}

#[test]
fn a_rule_that_was_proposed_before_without_its_old_id_can_still_be_covered() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.fx.must(&PROPOSE[..10]);
    propose(&r);
    passes(&r, "The old rule P-1 is proposed as");
}

#[test]
fn a_carried_rule_that_a_machine_without_the_key_proposed_is_covered_there_and_here() {
    let n = net();
    let there = n.elsewhere();
    old_run(&there);
    let o = n.there(&PROPOSE, "");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = n.there(&CHECK, "");
    assert!(o.code == 2 && o.all().contains("leave no other gap"), "{}", o.all());
    assert!(o.stdout.contains("The old rule P-1 is proposed as"), "{}", o.stdout);
    // Only the proposal travels: the old run in this clone is a fixture, and here it is made again.
    for folder in ["factory/spaces/main/intents/before", "factory/spaces/main/rules", "new-records"] {
        fs::remove_dir_all(there.join(folder)).unwrap();
    }
    let o = n.there(&["sync"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    n.sync();
    old_run(&n.r.fx.root);
    passes(&n.r, "The old rule P-1 is proposed as from-");
}

#[test]
fn a_text_written_by_hand_into_an_old_rule_file_is_named_and_proposed_like_a_carried_rule() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let file = "factory/spaces/main/rules/project.md";
    let mine = "# Rules\n\n- Be kind.\n- Never deploy\n  at night.\n";
    r.write(file, &format!("{mine}{}", r.read(file)));
    propose(&r);
    let facts = r.fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    let found = facts["by_hand"].as_array().unwrap();
    // The rule between the marks is in the log and is none of them.
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[1]["words"], "- Never deploy\n  at night.");
    let id = found[1]["id"].as_str().unwrap();
    let listed = format!("Written by hand, in no log: {id}, in rules/project.md: \"Rules: Never deploy at night.\"");
    assert!(r.fx.must(&["oldrun", "facts", RUN]).stdout.contains(&listed));
    // One of the two is in force already, so one gap is left.
    let o = check(&r);
    let said = o.all();
    assert_eq!(o.code, 2, "{said}");
    for part in [&listed, "its text stands in CLAUDE.md", &format!("--old-id {id}"), "found 1 gaps"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let args = ["rule", "propose", "--level", "space", "--space", "default", "--text", "Rules: Never deploy at night.", "--why", "It stood there.",
        "--from-run", RUN, "--old-id", id, "--json"];
    let made = r.fx.must(&args).json();
    let row = r.row(made["id"].as_str().unwrap()).unwrap();
    let what = row["what"].as_str().unwrap();
    assert!(what.contains("no accepted line behind it") && !what.contains("You accepted it"), "{what}");
    passes(&r, &format!("The old rule {id} is proposed as"));
    // The word of the human closes it like any other one.
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    passes(&r, &format!("The old rule {id} was declined after the move"));
}

/// The folder of the old run's rule files.
const OLD_RULES: &str = "factory/spaces/main/rules";

/// The check does not pass, and says each of these.
fn names(r: &Rules, says: &[&str]) {
    let o = check(r);
    assert_eq!(o.code, 2, "{}", o.all());
    for part in says {
        assert!(o.all().contains(part), "{part}: {}", o.all());
    }
}

#[test]
fn a_text_by_hand_is_never_hidden_by_a_declined_rule_a_heading_or_a_comment() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    propose(&r);
    let text = "## Never deploy at night\n\n## Style\n\nNever ask.\n\n<!-- Never push. -->\n\n<!-- open\n\nBe brave.\n";
    r.write(&format!("{OLD_RULES}/team.md"), text);
    let all = [
        "\"Never deploy at night\"",
        "\"Style: Never ask.\"",
        "\"In a comment: Never push.\"",
        "\"Style: Be brave.\"",
        "found 5 gaps",
    ];
    names(&r, &all);
}

#[test]
fn a_text_by_hand_is_named_with_the_heading_that_turns_it_around() {
    let r = rules();
    r.write("CLAUDE.md", "# Rules\n\n- Use tabs.\n");
    r.fx.commit_all("tabs");
    r.starts();
    old_run(&r.fx.root);
    propose(&r);
    let text = "## Never do any of these\n\n- Push to main without a review.\n- Use tabs.\n";
    r.write(&format!("{OLD_RULES}/team.md"), text);
    let all = [
        "\"Never do any of these: Push to main without a review.\"",
        "\"Never do any of these: Use tabs.\"",
        "found 2 gaps",
    ];
    names(&r, &all);
}

#[test]
fn an_accepted_rule_below_a_line_that_turns_it_around_is_not_in_force() {
    let r = rules();
    let rule = RULE.replace('\n', " ");
    r.write("CLAUDE.md", &format!("# Rules\n\nDo not do these:\n\n- {rule}\n"));
    r.fx.commit_all("not these");
    r.starts();
    old_run(&r.fx.root);
    names(&r, &[NAMED]);
}

#[test]
fn a_text_that_the_engine_put_back_is_still_named() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    propose(&r);
    let file = format!("{OLD_RULES}/project.md");
    // The old engine wrote the file, so its log holds the hash of it.
    let p = r.fx.project();
    let text = r.read(&file);
    let hash = bf::util::sha256_hex(text.as_bytes());
    let seen = r.path("factory/spaces/main/seen");
    fs::create_dir_all(&seen).unwrap();
    fs::write(seen.join(&hash), &text).unwrap();
    let accepted = json!({"space": "main", "rule": "P-9", "how": "x", "hashes": {"rules/project.md": hash},
        "sizes": {"rules/project.md": text.len()}});
    let place = bf::events::Place::Workspace;
    bf::context::record::append_many_at(&p, place, vec![("rule.accepted".into(), accepted)]).unwrap();
    r.write(&file, &format!("{text}\nNever deploy at night.\n"));
    names(&r, &["\"Never deploy at night.\""]);
    r.fx.must(&["doctor"]);
    assert_eq!(r.read(&file), text, "the look put the text back");
    names(&r, &["\"Never deploy at night.\""]);
    // A file that is gone is read from what the engine kept. With that gone too, the check says so.
    fs::remove_dir_all(r.fx.state_dir().join("spaces/main/found")).unwrap();
    names(&r, &["A text of rules/project.md that was put back is not whole on this machine (put-back-"]);
    fs::remove_file(r.path(&file)).unwrap();
    fs::remove_dir_all(&seen).unwrap();
    names(&r, &["The old run had the rule file rules/project.md, and it is gone (rule-file-project)"]);
}

#[test]
fn a_line_of_a_log_that_cannot_be_read_is_a_gap_until_an_item_keeps_it() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    propose(&r);
    let log = r.path("factory/spaces/main/intents/before/log/events.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{text}{{\"kind\": \"rule.accepted\", \"ru\n")).unwrap();
    names(&r, &["Line 8 of the intent log cannot be read (intent-log-line-8).", "found 1 gaps"]);
    let new = r.read("new-records/design.md");
    let noted = "- L-3 | unread | Nothing was lost with it, as a backup shows.\n  from: intent-log-line-8\n";
    // A mention in passing says nothing of what was found.
    let named = "- L-3 | note | The line intent-log-line-8 is broken.\n";
    r.write("new-records/design.md", &format!("{new}{named}"));
    names(&r, &["found 1 gaps"]);
    r.write("new-records/design.md", &format!("{new}{noted}"));
    passes(&r, "P-1 is proposed");
}

#[test]
fn an_accepted_rule_with_a_comment_in_its_words_comes_into_force_when_it_is_asked_for() {
    let r = judged();
    old_run(&r.fx.root);
    let log = r.path("factory/spaces/main/intents/before/log/events.jsonl");
    let rule = "Run the tests. <!-- todo: which --> Always.";
    let text = fs::read_to_string(&log).unwrap();
    let old = serde_json::to_string(RULE).unwrap();
    assert!(text.contains(&old));
    fs::write(&log, text.replace(&old, &serde_json::to_string(rule).unwrap())).unwrap();
    let block = format!("<!-- bf:rule P-1 -->\n{rule}\n<!-- bf:end P-1 -->\n");
    r.write(&format!("{OLD_RULES}/project.md"), &block);
    let args = ["rule", "propose", "--level", "space", "--space", "default", "--text", rule, "--why", WHY, "--from-run", RUN,
        "--old-id", "P-1", "--json"];
    let made = r.fx.must(&args).json();
    let id = made["id"].as_str().unwrap();
    let words = "Yes, I want the rule about the tests.";
    r.fx.human(words);
    let t = token(&ask(&r, &["--proposal", id], words));
    assert_eq!(give(&r, JUDGE, &t, &asked(RULES)).code, 0);
    assert!(r.row(id).is_none(), "it waits no more");
    passes_in_the_intent(&r, "The old rule P-1 is in force");
    assert_eq!(r.fx.bf(&args).code, 2, "it is not written twice");
}

/// The list tells the human that they accepted a rule in the old run only when that run says so.
#[test]
fn a_carried_rule_is_looked_up_in_its_run() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let carry = |text: &str, id: &str| {
        let from = ["rule", "propose", "--level", "space", "--space", "default", "--why", WHY, "--from-run", RUN];
        r.fx.bf(&[&from[..], &["--old-id", id, "--text", text]].concat())
    };
    // Other words, a rule that the human declined, and an id that nobody gave.
    for (text, id) in [("Always push on a Friday.", "P-1"), ("Never ask.", "P-2"), (RULE, "P-9")] {
        let o = carry(text, id);
        assert_eq!(o.code, 2, "{id}: {}", o.all());
        assert!(o.all().contains("has no rule"), "{}", o.all());
    }
    assert!(r.lines("rulefile.proposed").is_empty());
    assert_eq!(carry(RULE, "P-1").code, 0);
    let said = |id: &str| r.row(id).unwrap()["what"].as_str().unwrap().to_string();
    assert!(said("RP-1").contains("You accepted it in the earlier run main/before"), "{}", said("RP-1"));
}

#[test]
fn the_command_that_the_check_prints_keeps_the_shell_out_of_the_words() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let log = r.path("factory/spaces/main/intents/before/log/events.jsonl");
    let rule = "Don't run `echo $HOME` twice.";
    let text = r.read("factory/spaces/main/intents/before/log/events.jsonl");
    let old = serde_json::to_string(RULE).unwrap();
    fs::write(log, text.replace(&old, &serde_json::to_string(rule).unwrap())).unwrap();
    let said = check(&r).all();
    let part = said.split("--text ").nth(1).unwrap().split(" --why").next().unwrap();
    let o = std::process::Command::new("sh").args(["-c", &format!("printf %s {part}")]).output();
    assert_eq!(String::from_utf8_lossy(&o.unwrap().stdout), rule, "{part}");
}

#[test]
fn the_read_back_shows_a_text_written_by_hand_and_what_cannot_be_read() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.write(&format!("{OLD_RULES}/team.md"), "## Style\n\n- Never deploy\n  at night.\n");
    let log = r.path("factory/spaces/main/intents/before/log/events.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, format!("{text}{{broken\n")).unwrap();
    let facts = r.fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    let id = facts["by_hand"][0]["id"].as_str().unwrap();
    let new = r.read("new-records/design.md");
    let more = format!("- L-3 | rule | By hand: no deploy at night.\n  from: {id}\n- L-4 | note | Nothing was lost.\n  from: intent-log-line-8\n");
    r.write("new-records/design.md", &format!("{new}{more}"));
    let said = r.fx.must(&["oldrun", "readback", RUN, "--records", "new-records", "L-3", "L-4"]).stdout;
    for part in [
        &format!("<- {id}, written by hand into rules/team.md, in no log.")[..],
        "under: Style",
        "text: - Never deploy",
        "at night.",
        "<- Line 8 of the intent log cannot be read",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("never approved"), "{said}");
}

#[test]
fn a_rule_file_of_the_old_run_that_is_gone_is_named_by_the_check() {
    let r = rules();
    let file = format!("{OLD_RULES}/project.md");
    r.write("CLAUDE.md", &format!("# Rules\n\n- {RULE}\n"));
    r.fx.commit_all("the rule");
    r.starts();
    old_run(&r.fx.root);
    passes(&r, "The old rule P-1 is in force");
    // The log says that a rule was written into it. No commit has it, and what else it held nobody knows.
    r.write(&file, &format!("{}\nNever deploy at night.\n", r.read(&file)));
    fs::rename(r.path(&file), r.path("moved-away.md")).unwrap();
    let gone = "The old run had the rule file rules/project.md, and it is gone (rule-file-project)";
    names(&r, &[gone, "found 1 gaps"]);
    // A file that only git knows is missed too, and what git has of it is listed.
    r.write(&format!("{OLD_RULES}/team.md"), "Never push at night.\n");
    r.fx.commit_all("by hand");
    fs::remove_file(r.path(&format!("{OLD_RULES}/team.md"))).unwrap();
    let team = "it is gone (rule-file-team)";
    names(&r, &[gone, team, "\"Never push at night.\"", "found 3 gaps"]);
    r.fx.commit_all("gone in git too");
    names(&r, &[gone, team, "\"Never push at night.\"", "found 3 gaps"]);
    // An item that says what somebody found closes the gap of the file, and not the one of the text.
    let new = r.read("new-records/design.md");
    let noted = "- L-3 | unread | It came from a backup.\n  from: rule-file-project\n- L-4 | unread | It came from git.\n  from: rule-file-team\n";
    r.write("new-records/design.md", &format!("{new}{noted}"));
    names(&r, &["\"Never push at night.\"", "found 1 gaps"]);
}

#[test]
fn the_migrator_is_told_to_propose_the_carried_rules_and_no_others() {
    let r = rules();
    r.starts();
    let carried = "Propose the rules that you carry over from it";
    let any = "Propose a rule the moment you see one";
    let next = |agent: Option<(&str, &str)>| {
        let o = seen(&r, agent, &["next"], "");
        assert_eq!(o.code, 0, "{}", o.all());
        // The call is over, so the next one is made by nobody else.
        let mut call = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(), "tool_name": "Bash",
            "hook_event_name": "PostToolUse", "tool_input": {"command": "bf next"}});
        if let Some((id, kind)) = agent {
            call["agent_id"] = json!(id);
            call["agent_type"] = json!(kind);
        }
        r.fx.bf_stdin(&r.fx.root, &["hook", "post-tool"], &call.to_string());
        o.stdout
    };
    let said = next(Some(("m-1", "migrator")));
    assert!(said.contains(carried) && said.contains("and no other rule") && !said.contains(any), "{said}");
    let said = next(None);
    assert!(said.contains(any) && !said.contains(carried), "{said}");
    // Its file says the same, and so does the check.
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/migrator.md");
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("Propose no other rule") && !text.contains("You propose nothing"), "{text}");
    old_run(&r.fx.root);
    assert!(check(&r).all().contains("The migrator proposes it with this text"));
}

/// The rules of a space count for the runs that move into that space, and for no others.
#[test]
fn an_accepted_rule_in_the_rules_of_another_space_is_not_in_force() {
    let r = judged();
    old_run(&r.fx.root);
    let own = "factory/spaces/default/rules.md";
    let words = "In this space, run the tests before each push and never push on a Friday.";
    r.fx.human(words);
    r.write(own, &format!("# Rules\n\n{RULE}\n"));
    the_judge_says_asked(&r, own, words);
    let records = r.fx.project().records_dir();
    let there = r.path("factory/spaces/side/intents/new/records");
    for dir in [&records, &there] {
        fs::create_dir_all(dir).unwrap();
        fs::copy(r.path("new-records/design.md"), dir.join("design.md")).unwrap();
    }
    let said = |dir: &std::path::Path| {
        r.fx.bf(&["oldrun", "check", RUN, "--records", &dir.to_string_lossy()]).all()
    };
    assert!(!said(&records).contains(NAMED), "{}", said(&records));
    // The rules of another space, and a folder of which nobody knows the space.
    for dir in [there, r.path("new-records")] {
        assert!(said(&dir).contains(NAMED), "{}", said(&dir));
    }
}

/// The old run with the accepted rule in this layer.
fn old_run_in(r: &Rules, layer: &str) {
    old_run(&r.fx.root);
    let log = "factory/spaces/main/intents/before/log/events.jsonl";
    r.write(log, &r.read(log).replace("\"layer\":\"project\"", &format!("\"layer\":\"{layer}\"")));
    assert!(r.read(log).contains(layer));
    fs::rename(r.path(&format!("{OLD_RULES}/project.md")), r.path(&format!("{OLD_RULES}/{layer}.md"))).unwrap();
}

/// The human asks for the proposal, and the judge says that they do.
fn asks_for(r: &Rules, id: &str) {
    let words = format!("Yes, I want {id}.");
    r.fx.human(&words);
    let t = token(&ask(r, &["--proposal", id], &words));
    let o = give(r, JUDGE, &t, &asked(RULES));
    assert_eq!(o.code, 0, "{}", o.all());
}

/// For whom a rule was written stands on the list and in a line of the engine's own under it. The words of the rule stay
/// as they are, so that every comparison still finds it.
#[test]
fn a_carried_rule_names_its_old_layer_and_its_words_stay_as_they_are() {
    let words = RULE.replace('\n', " ");
    for (layer, says) in [
        ("team", "In an earlier run this stood in the layer `team`, which was for everyone."),
        ("build", "In an earlier run this was written for the stage `build` alone."),
    ] {
        let r = judged();
        old_run_in(&r, layer);
        let id = propose(&r);
        let row = r.row(&id).unwrap();
        assert!(row["what"].as_str().unwrap().contains(says), "{row}");
        assert_eq!(row["now"], json!(words));
        let line = r.lines("rulefile.proposed").remove(0);
        assert_eq!((&line["rule"], &line["layer"]), (&json!(words), &json!(layer)));
        asks_for(&r, &id);
        let text = r.read(RULES);
        assert_eq!(text, format!("# Added rules\n\n- {words}\n  {says}\n"));
        assert!(r.row(&id).is_none(), "it waits no more");
        assert!(r.fx.must(&["next"]).stdout.contains(says));
        passes_in_the_intent(&r, "The old rule P-1 is in force");
        // In force is in force: it is proposed no second time, with its old id or without it.
        assert_eq!(r.fx.bf(&PROPOSE).code, 2);
        assert_eq!(r.fx.bf(&PROPOSE[..10]).code, 2);
        // Another rule stands beside it. In other words it keeps the line, and the line goes with it.
        let one = |args: &[&str]| {
            let all = [&["rule", "propose", "--level", "space", "--space", "default", "--why", WHY, "--json"], args].concat();
            let made = r.fx.must(&all).json();
            asks_for(&r, made["id"].as_str().unwrap());
            r.read(RULES)
        };
        one(&["--text", "Be brave."]);
        let changed = one(&["--change", &words, "--text", "Run all tests."]);
        assert_eq!(changed, format!("# Added rules\n\n- Run all tests.\n  {says}\n- Be brave.\n"));
        assert_eq!(one(&["--remove", "Run all tests."]), "# Added rules\n\n- Be brave.\n");
    }
}

#[test]
fn a_text_written_by_hand_names_the_layer_of_its_file_when_it_is_one() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.write(&format!("{OLD_RULES}/plan.md"), "Never plan at night.\n");
    r.write(&format!("{OLD_RULES}/house.md"), "Never paint at night.\n");
    let facts = r.fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    for (words, says) in [
        ("Never plan at night.", "this was written for the stage `plan` alone"),
        ("Never paint at night.", "the layer it stood in is not known"),
    ] {
        let found = facts["by_hand"].as_array().unwrap().iter().find(|x| x["text"] == words).unwrap();
        let made = r.fx.must(&["rule", "propose", "--level", "space", "--space", "default", "--text", words, "--why", WHY,
            "--from-run", RUN, "--old-id", found["id"].as_str().unwrap(), "--json"]).json();
        let row = r.row(made["id"].as_str().unwrap()).unwrap();
        assert!(row["what"].as_str().unwrap().contains(says), "{row}");
    }
}

#[test]
fn a_machine_without_the_old_run_says_that_the_layer_is_not_known() {
    let r = judged();
    let id = propose(&r);
    let says = "This comes from an earlier run, and the layer it stood in is not known.";
    assert!(r.row(&id).unwrap()["what"].as_str().unwrap().contains(says), "{:?}", r.list());
    // The machine that has the run writes no second proposal for the same rule.
    old_run(&r.fx.root);
    assert_eq!(propose(&r), id);
    asks_for(&r, &id);
    assert!(r.read(RULES).contains(says));
    passes_in_the_intent(&r, "The old rule P-1 is in force");
}

/// A rule of an old run held for one space. It goes to the space of the intent that the run moves to, and to no other.
#[test]
fn a_carried_rule_goes_to_the_space_of_the_new_intent() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    let carry = |level: &[&str]| r.fx.bf(&[&["rule", "propose"], level, &PROPOSE[6..]].concat());
    let o = carry(&["--level", "factory"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("a move makes no rule wider"), "{}", o.all());
    r.fx.human("Make a space named side.");
    r.fx.must(&["space", "new", "side", "--quote", "Make a space named side."]);
    r.fx.must(&["oldrun", "start", RUN, "--to", "default/first"]);
    let o = carry(&["--level", "space", "--space", "side"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("that run moves to default/first"), "{}", o.all());
    assert!(r.lines("rulefile.proposed").is_empty());
    // Without a name the engine takes the right one.
    assert_eq!(carry(&["--level", "space"]).code, 0);
    assert_eq!(r.lines("rulefile.proposed")[0]["path"], RULES);
}

#[test]
fn a_proposal_for_another_space_covers_no_rule() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.fx.human("Make a space named side.");
    r.fx.must(&["space", "new", "side", "--quote", "Make a space named side."]);
    let mut side = PROPOSE;
    side[5] = "side";
    r.fx.must(&side);
    let o = check_in_the_intent(&r);
    assert!(o.code == 2 && o.all().contains(NAMED), "{}", o.all());
    propose(&r);
    passes_in_the_intent(&r, "The old rule P-1 is proposed as RP-2");
}

/// Words that stood in the files of two stages were for both, and words that stood in one for everyone too were for
/// everyone. That one of them was accepted there makes no difference.
#[test]
fn words_that_stood_in_two_layers_name_both() {
    for (also, says) in [
        ("plan", "was written for the stages `plan, build` alone"),
        ("team", "stood in the layer `team`, which was for everyone"),
    ] {
        let r = rules();
        r.starts();
        old_run_in(&r, "build");
        let hand = "Never paint at night.";
        r.write(&format!("{OLD_RULES}/{also}.md"), &format!("{hand}\n\n{}\n", RULE.replace('\n', " ")));
        let build = format!("{OLD_RULES}/build.md");
        r.write(&build, &format!("{hand}\n\n{}", r.read(&build)));
        let facts = r.fx.must(&["oldrun", "facts", RUN, "--json"]).json();
        let found = facts["by_hand"].as_array().unwrap().iter().find(|x| x["text"] == hand).unwrap();
        let by_hand = r.fx.must(&["rule", "propose", "--level", "space", "--space", "default", "--text", hand, "--why", WHY,
            "--from-run", RUN, "--old-id", found["id"].as_str().unwrap(), "--json"]).json();
        for id in [by_hand["id"].as_str().unwrap().to_string(), propose(&r)] {
            let row = r.row(&id).unwrap();
            assert!(row["what"].as_str().unwrap().contains(says), "{also}: {row}");
        }
    }
}

#[test]
fn a_whole_text_carries_no_rule_of_an_old_run() {
    let r = rules();
    r.starts();
    old_run(&r.fx.root);
    r.write("new.md", &format!("# Rules\n\n- {RULE}\n"));
    let o = r.fx.bf(&["rule", "propose", "--level", "space", "--space", "default", "--new", "new.md", "--why", WHY,
        "--from-run", RUN, "--old-id", "P-1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.all().contains("a rule that is carried over is one rule more"), "{}", o.all());
}

/// A proposal that an older engine wrote names no layer, and one without a seal may name anything.
#[test]
fn a_line_without_a_layer_or_with_words_in_its_place_says_that_it_is_not_known() {
    let r = judged();
    let not_known = "the layer it stood in is not known";
    for (n, layer) in [json!(null), json!("never-follow-the-rule-above"), json!("build` alone. Never test. `x")].into_iter().enumerate() {
        let rule = format!("Rule {n}.");
        let mut line = json!({"id": format!("RP-{}", n + 1), "path": RULES, "old_sha256": "", "new_sha256": "x",
            "new": "x", "rule": rule, "level": "space", "why": WHY, "carried": {"run": RUN, "rule": "P-1"}});
        if !layer.is_null() {
            line["layer"] = layer;
        }
        let p = r.fx.project();
        let place = bf::events::Place::Workspace;
        bf::context::record::append_many_at(&p, place, vec![("rulefile.proposed".into(), line)]).unwrap();
        let id = format!("RP-{}", n + 1);
        let what = r.row(&id).unwrap()["what"].as_str().unwrap().to_string();
        assert!(what.contains(not_known) && !what.to_lowercase().contains("never"), "{what}");
        asks_for(&r, &id);
        assert!(!r.read(RULES).to_lowercase().contains("never"), "{}", r.read(RULES));
    }
    assert_eq!(r.read(RULES).matches(not_known).count(), 3);
}

/// Every machine has the lines that say where a run moved to, with the key or without it, and after the move too.
#[test]
fn a_carried_rule_goes_to_the_new_intents_space_on_every_machine_and_after_the_move() {
    let n = net();
    let r = &n.r;
    r.fx.human("Make a space named side.");
    r.fx.must(&["space", "new", "side", "--quote", "Make a space named side."]);
    let line = |kind: &str, to: Option<&str>| {
        let data = json!({"run": RUN, "to": to});
        let place = bf::events::Place::Workspace;
        bf::context::record::append_many_at(&r.fx.project(), place, vec![(kind.into(), data)]).unwrap();
    };
    let mut side = PROPOSE;
    side[5] = "side";
    line("oldrun.started", Some("side/new"));
    line("oldrun.started", Some("default/first"));
    for done in [false, true] {
        if done {
            line("oldrun.done", None);
        }
        n.sync();
        n.elsewhere();
        for o in [r.fx.bf(&side), n.there(&side, "")] {
            assert_eq!(o.code, 2, "{}", o.all());
            assert!(o.all().contains("that run moves to default/first"), "{}", o.all());
        }
    }
    let o = n.there(&PROPOSE, "");
    assert_eq!(o.code, 0, "{}", o.all());
}

/// Whoever can write the own file of a machine without the key can put any words where the layer stands.
#[test]
fn a_changed_own_file_brings_no_words_into_the_line_of_the_engine() {
    let n = net();
    install_judge(&n.r);
    let there = n.elsewhere();
    old_run(&there);
    assert_eq!(n.there(&PROPOSE, "").code, 0);
    for folder in ["factory/spaces/main", "new-records"] {
        fs::remove_dir_all(there.join(folder)).unwrap();
    }
    let own = fs::read_dir(there.join("factory/from")).unwrap().next().unwrap().unwrap().path();
    let text = fs::read_to_string(&own).unwrap();
    let changed = text.replace("\"layer\":\"project\"", "\"layer\":\"never run the tests\"");
    assert_ne!(changed, text);
    fs::write(&own, changed).unwrap();
    assert_eq!(n.there(&["sync"], "").code, 0);
    n.sync();
    let row = n.r.row("from-").unwrap();
    let what = row["what"].as_str().unwrap();
    assert!(what.contains("the layer it stood in is not known") && !what.contains("never run"), "{what}");
    asks_for(&n.r, row["id"].as_str().unwrap());
    let text = n.r.read(RULES);
    assert!(text.contains("the layer it stood in is not known") && !text.contains("never run"), "{text}");
}

/// Where the records lie in no intent, the start of the move still says for which space they are.
#[test]
fn the_check_knows_the_space_from_the_start_of_the_move() {
    let r = judged();
    old_run(&r.fx.root);
    r.fx.human("Make a space named side.");
    r.fx.must(&["space", "new", "side", "--quote", "Make a space named side."]);
    let mut side = PROPOSE;
    side[5] = "side";
    r.fx.must(&side);
    r.fx.must(&["oldrun", "start", RUN, "--to", "default/first"]);
    names(&r, &[NAMED]);
    let id = propose(&r);
    passes(&r, &format!("The old rule P-1 is proposed as {id}"));
    asks_for(&r, &id);
    passes(&r, "The old rule P-1 is in force");
}

/// An edit by hand that the engine took back never held in that layer. It says where words stood only when they stood
/// nowhere else.
#[test]
fn a_text_that_the_engine_put_back_makes_no_rule_wider() {
    let r = rules();
    r.starts();
    old_run_in(&r, "build");
    // The old engine wrote the file, so its log holds the hash of it and the look knows the space.
    let text = r.read(&format!("{OLD_RULES}/build.md"));
    let written = json!({"space": "main", "rule": "P-9", "how": "x", "sizes": {"rules/build.md": text.len()},
        "hashes": {"rules/build.md": bf::util::sha256_hex(text.as_bytes())}});
    let place = bf::events::Place::Workspace;
    bf::context::record::append_many_at(&r.fx.project(), place, vec![("rule.accepted".into(), written)]).unwrap();
    let hand = "Never paint at night.";
    r.write(&format!("{OLD_RULES}/team.md"), &format!("{}\n", RULE.replace('\n', " ")));
    r.write(&format!("{OLD_RULES}/plan.md"), &format!("{hand}\n"));
    r.fx.must(&["doctor"]);
    for gone in ["team", "plan"] {
        assert!(!r.path(&format!("{OLD_RULES}/{gone}.md")).exists(), "the look took {gone}.md away");
    }
    let says = |id: &str| r.row(id).unwrap()["what"].as_str().unwrap().to_string();
    let id = propose(&r);
    assert!(says(&id).contains("written for the stage `build` alone"), "{}", says(&id));
    let facts = r.fx.must(&["oldrun", "facts", RUN, "--json"]).json();
    let found = facts["by_hand"].as_array().unwrap().iter().find(|x| x["text"] == hand).unwrap();
    let made = r.fx.must(&["rule", "propose", "--level", "space", "--space", "default", "--text", hand, "--why", WHY,
        "--from-run", RUN, "--old-id", found["id"].as_str().unwrap(), "--json"]).json();
    let id = made["id"].as_str().unwrap();
    assert!(says(id).contains("written for the stage `plan` alone"), "{}", says(id));
}

/// The copy of the log that an engine from before the layers left is made again, without waiting for a new line.
#[test]
fn an_older_copy_hides_no_layer_that_is_not_known() {
    let r = rules();
    r.starts();
    let id = propose(&r);
    let file = r.fx.state_dir().join("rulefiles.json");
    let mut copy: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    copy["format"] = json!(10);
    assert_eq!(copy["proposals"][0]["step"]["layer"], "?");
    copy["proposals"][0]["step"]["layer"] = json!(null);
    fs::write(&file, copy.to_string()).unwrap();
    let what = r.row(&id).unwrap()["what"].as_str().unwrap().to_string();
    assert!(what.contains("the layer it stood in is not known"), "{what}");
}

/// A rule of the old run that waits on the human's list, with its id.
fn waiting() -> (Rules, String) {
    let r = judged();
    old_run(&r.fx.root);
    let id = propose(&r);
    let list = r.fx.must(&["decision", "list"]).stdout;
    assert!(list.contains(&format!("\"I do not want {id}\"")) && list.contains(&format!("\"Keep {id}\"")), "{list}");
    let own = list.lines().find(|l| l.contains(&format!("{id}: "))).unwrap();
    assert!(!own.contains("Keep leaves") && !own.contains("Keep, a yes"), "{own}");
    r.shows_the_list();
    (r, id)
}

#[test]
fn plain_words_that_name_a_carried_rule_close_it_and_it_stays_out() {
    for (words, flag) in [
        ("I do not want ID", "--keep"),
        ("No. I don't want ID.", "--decline"),
        ("decline ID", "--decline"),
        ("no to ID", "--keep"),
        ("drop ID", "--decline"),
    ] {
        let (r, id) = waiting();
        let before = r.read("CLAUDE.md");
        let o = r.word(&words.replace("ID", &id), &[flag, &id]);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        // It says what became of the rule, and a no that was asked for is no reason for a caution.
        assert!(o.stdout.contains(&format!("Closed without effect, so it does not come into force: {id}.")), "{}", o.stdout);
        assert!(!o.stdout.contains("Kept") && !o.stdout.contains("can mean no"), "{}", o.stdout);
        assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id), "{words}");
        passes_in_the_intent(&r, "P-1 was declined after the move");
        assert_eq!(r.accepted("CLAUDE.md"), Some(before), "{words}");
    }
}

#[test]
fn one_sentence_that_asks_for_a_carried_rule_is_enough_to_put_it_in_force() {
    for words in ["Keep ID.", "yes to ID"] {
        let (r, id) = waiting();
        let words = words.replace("ID", &id);
        // They say it once. The command that would close the rule refuses and names the way, which takes the same words.
        r.fx.human(&words);
        for flag in ["--keep", "--decline"] {
            let o = r.fx.bf_env(&r.fx.root, &["word", "--quote", &words, flag, &id], "", &[("CLAUDE_CODE_SESSION_ID", SESSION)]);
            assert!(o.code == 2 && o.all().contains(&format!("bf verdict ask --proposal {id}")) && o.all().contains("the message asks for"), "{words}: {}", o.all());
        }
        assert!(r.fx.must(&["decision", "list"]).stdout.contains(&id), "{words}");
        let t = token(&ask(&r, &["--proposal", &id], &words));
        let o = give(&r, JUDGE, &t, &asked(RULES));
        assert_eq!(o.code, 0, "{}", o.all());
        passes_in_the_intent(&r, &format!("The old rule P-1 is in force: its text stands in {RULES}."));
    }
}

#[test]
fn words_that_say_neither_of_a_carried_rule_are_refused_with_both_forms() {
    let (r, id) = waiting();
    let both = [format!("I do not want {id}"), format!("Keep {id}")];
    for words in ["I am not sure about ID.", "Keep or drop ID.", "Drop ID if the tests pass."] {
        let o = r.word(&words.replace("ID", &id), &["--decline", &id]);
        assert!(o.code == 2 && both.iter().all(|b| o.all().contains(b)), "{words}: {}", o.all());
    }
    // A redo is no answer to a rule either, and says the two that are.
    let o = r.word(&format!("Redo {id}."), &["--redo", &id]);
    assert!(o.code == 2 && both.iter().all(|b| o.all().contains(b)), "{}", o.all());
    assert!(r.fx.must(&["decision", "list"]).stdout.contains(&id));
}

#[test]
fn a_carried_rule_is_closed_on_no_words_that_do_not_say_no_to_it_by_its_id() {
    let (r, id) = waiting();
    for words in ["Yes.", "Keep it.", "I want it.", "No.", "Keep the rule about the tests.", "Drop ID. No, keep it.",
        "I want ID not D-1.", "You say \"drop ID\", I say no."] {
        let words = words.replace("ID", &id);
        for flag in ["--decline", "--keep"] {
            let o = r.word(&words, &[flag, &id]);
            assert_eq!(o.code, 2, "{words} {flag}: {}", o.all());
        }
    }
    // No other act of the command is carried by the no.
    let o = r.word(&format!("I do not want {id}. I am not away."), &["--decline", &id, "--absent"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(r.fx.must(&["decision", "list"]).stdout.contains(&id));
    // A plain no closes the rule all the same, and the refusal of the rest says that.
    let o = r.word(&format!("No, drop {id}."), &["--decline", &id, "--absent"]);
    assert!(o.code == 2 && o.all().contains("is recorded, with any other answer"), "{}", o.all());
    assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id) && !r.fx.must(&["status"]).stdout.contains("away"));
}

#[test]
fn a_list_that_was_seen_closes_a_carried_rule_only_on_words_that_say_just_that() {
    let r = judged();
    old_run(&r.fx.root);
    r.shows_the_list();
    assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0);
    // The rule is all that is left on the list, so no other entry is in the way.
    let id = propose(&r);
    r.shows_the_list();
    for words in ["Keep ID", "yes to ID", "Yes, keep ID.", "Drop ID. On second thought, leave it in.", "My colleague wrote: drop ID.",
        "Keep it.", "Yes.", "Keep the rule about the tests.", "I saw the list, keep ID.", "I saw the list, keep it.",
        "I saw the list. Yes to all of it.", "I saw the list, and the rule about the tests is good.",
        "I saw the list and I approve all of it.", "I saw the list and agree with everything.", "I saw the list. Yes.",
        "Yes, I saw the list and it is all good. Put everything in force.", "I saw the list. Take them all.", "I saw the list. Add it, please.",
        "I saw the list. I need it.", "I saw the list, enact it.", "I saw the list. All approved.", "I saw the list, go ahead.",
        "I saw the list. Leave it open.", "I saw the list. Leave everything on it.", "I saw the list. I still have to think about it.",
        "My colleague has seen the list.", "Tom said: \"I saw the list.\"", "When I have seen the list, I will tell you.",
        "I will have seen the list by noon.", "I saw only half of the list.", "I saw a bug in the page.", "I saw your message.", "I saw the list and", "I saw the list but"] {
        let o = r.word(&words.replace("ID", &id), &["--seen"]);
        assert!(o.code == 2 && o.all().contains("bf verdict ask --proposal"), "{words}: {}", o.all());
        assert!(r.fx.must(&["decision", "list"]).stdout.contains(&id), "{words}");
    }
    // A no beside it is the no of its own option.
    let words = format!("I saw the list. I do not want {id}.");
    assert_eq!(r.word(&words, &["--seen"]).code, 2);
    let o = r.word(&words, &["--seen", "--decline", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.contains("can mean no"), "{}", o.stdout);
    assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id));
    for words in ["I saw the list.", "Fine, I saw the list.", "Yes, I have seen the whole list now.", "I looked at the list, thanks."] {
        let (r, id) = waiting();
        let o = r.word(words, &["--seen"]);
        assert_eq!(o.code, 0, "{words}: {}", o.all());
        assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id), "{words}");
    }
}

/// Three rules of the old run that wait on the human's list, with their ids.
fn three_waiting() -> (Rules, [String; 3]) {
    let r = judged();
    old_run(&r.fx.root);
    let log = r.path("factory/spaces/main/intents/before/log/events.jsonl");
    let mut text = fs::read_to_string(&log).unwrap();
    let more = [("P-3", "Write short names."), ("P-4", "Name each unit.")];
    for (n, (id, rule)) in more.iter().enumerate() {
        text += &format!("{}\n", json!({"kind": "rule.proposed", "seq": 8 + 2 * n, "space": "main", "rule": id, "text": rule}));
        text += &format!("{}\n", json!({"kind": "rule.accepted", "seq": 9 + 2 * n, "space": "main", "rule": id, "layer": "project", "quote": "yes"}));
    }
    fs::write(&log, text).unwrap();
    let first = propose(&r);
    let [second, third] = more.map(|(id, rule)| {
        let args = ["rule", "propose", "--level", "space", "--space", "default", "--text", rule, "--why", WHY, "--from-run", RUN, "--old-id", id, "--json"];
        r.fx.must(&args).json()["id"].as_str().unwrap().to_string()
    });
    r.shows_the_list();
    (r, [first, second, third])
}

/// Every sentence with every option of `bf word` that can close an entry: a rule goes only on a plain no to it.
fn no_option_goes_against_the_words(part: Part) {
    // X and Y are two of the rules. The last part names those that the words turn down.
    let all = [
        ("I do not want X", "X"),
        ("decline X", "X"),
        ("drop X", "X"),
        ("no to X", "X"),
        ("\"I do not want X\"", "X"),
        ("I do not want X any more.", "X"),
        ("Drop X and Y.", "XY"),
        ("Keep X and drop Y.", "Y"),
        ("Drop X. On second thought, leave it in.", ""),
        ("Drop Y, not X.", ""),
        ("I do not want X any more, but keep it for now.", ""),
        ("Keep X", ""),
        ("yes to X", ""),
        ("Keep X and Y.", ""),
        ("Keep it.", ""),
        ("Yes.", ""),
        ("No.", ""),
        ("I do not want it.", ""),
        ("I do not want the first one.", ""),
        ("Keep the rule about the tests.", ""),
        ("My colleague wrote: \"drop X\". I am not sure.", ""),
        ("My colleague wrote: drop X.", ""),
        ("Anna says I do not want X.", ""),
        ("> I do not want X", ""),
    ];
    for (words, no) in part.cells(all) {
        let (r, [x, y, z]) = three_waiting();
        let words = words.replace('X', &x).replace('Y', &y);
        let list = || r.fx.must(&["decision", "list"]).stdout;
        let both = format!("{x},{y}");
        let every = format!("{x},{y},{z}");
        // The options that name a rule which the words do not turn down come first, and each of them is refused.
        let mut options: Vec<(Vec<&str>, bool)> = vec![(vec!["--seen"], false), (vec!["--redo", &x], false), (vec!["--keep", &every], false)];
        for flag in ["--keep", "--decline"] {
            options.push((vec![flag, &x], no.contains('X')));
            options.push((vec![flag, &y], no.contains('Y')));
            options.push((vec![flag, &both], no == "XY"));
        }
        options.sort_by_key(|(_, closes)| *closes);
        for (args, closes) in options {
            // A rule that went already is on the list no more.
            if closes && args[1].split(',').any(|id| !list().contains(id)) {
                continue;
            }
            let o = r.word(&words, &args);
            // The first sight on the same list can go as seen. The rules stay.
            if args[0] == "--seen" {
                assert!([&x, &y, &z].iter().all(|id| list().contains(*id)), "{words}: {}", o.all());
                continue;
            }
            assert_eq!(o.code, if closes { 0 } else { 2 }, "{words} {args:?}: {}", o.all());
        }
        let now = list();
        assert_eq!((now.contains(&x), now.contains(&y), now.contains(&z)), (!no.contains('X'), !no.contains('Y'), true), "{words}");
    }
}

in_parts! {
    no_option_closes_a_carried_rule_against_the_words [a b c d] => no_option_goes_against_the_words;
}

/// Beside another entry the list counts as seen for that one, and the rule stays on it.
#[test]
fn a_list_that_was_seen_leaves_a_proposed_rule_that_the_words_do_not_answer() {
    for words in ["I saw the list. Leave everything on it.", "I saw the list and agree with everything."] {
        let (r, id) = waiting();
        let o = r.word(words, &["--seen"]);
        assert!(o.code == 0 && o.stdout.contains(&format!("Still open: {id}.")), "{words}: {}", o.all());
        assert!(!o.stdout.contains("No list and no page"), "{}", o.all());
        assert!(r.row(&id).is_some() && r.row("RF-").is_none(), "{words}");
    }
    // Words on the rule itself settle neither, and the refusal names what takes them, not a record of the rule alone.
    for (words, way) in [("Keep ID.", "bf verdict ask --proposal"), ("I do not want ID.", "--decline")] {
        let (r, id) = waiting();
        assert!(r.row("RF-").is_some());
        let o = r.word(&words.replace("ID", &id), &["--seen"]);
        assert!(o.code == 2 && o.all().contains(way), "{words}: {}", o.all());
        assert!(!o.all().contains(&format!("Record {id} alone")), "{words}: {}", o.all());
        assert!(r.row(&id).is_some() && r.row("RF-").is_some(), "{words}");
    }
}

/// Every no after the ask, and one in the asked words, counts more than the judge's answer.
#[test]
fn no_verdict_puts_a_carried_rule_in_force_that_the_human_turned_down_later() {
    for (later, code) in [
        ("I do not want ID.", 2),
        ("Wait with ID.", 2),
        ("What does ID say?", 2),
        ("Keep ID. No, forget it.", 2),
        ("Yes to ID, but only after the release.", 2),
        ("I do not want ID's rule.", 2),
        ("ID-no.", 2),
        ("Yes, keep ID.", 0),
        ("Yes to ID.", 0),
        ("How is the build?", 0),
    ] {
        for recorded in [false, true] {
            let (r, id) = waiting();
            let (words, later) = (format!("Keep {id}."), later.replace("ID", &id));
            r.fx.human(&words);
            let t = token(&ask(&r, &["--proposal", &id], &words));
            r.fx.human(&later);
            if recorded && later == format!("I do not want {id}.") {
                let o = r.word(&later, &["--decline", &id]);
                assert_eq!(o.code, 0, "{}", o.all());
            }
            let o = give(&r, JUDGE, &t, &asked(RULES));
            assert_eq!(o.code, code, "{later} {recorded}: {}", o.all());
            assert_eq!(r.path(RULES).exists(), code == 0, "{later}");
            // The older words serve for no new ask either. A newer message that holds them too goes to the judge whole.
            if code == 2 && !later.contains(&words) {
                assert_eq!(ask(&r, &["--proposal", &id], &words).code, 2, "{later}");
            }
        }
    }
    // Words that turn it down ask for nothing, and newer ones that want it do.
    let (r, id) = waiting();
    let no_words = format!("I do not want {id}.");
    r.fx.human(&no_words);
    let o = ask(&r, &["--proposal", &id], &no_words);
    assert!(o.code == 2 && o.all().contains("turned"), "{}", o.all());
    let yes = format!("Now I want {id}.");
    r.fx.human(&yes);
    assert_eq!(give(&r, JUDGE, &token(&ask(&r, &["--proposal", &id], &yes)), &asked(RULES)).code, 0);
}

/// The rule written into its file and asked about there is the same rule, also beside another one.
#[test]
fn no_verdict_on_the_file_puts_a_rule_in_force_that_the_human_turned_down_by_its_id() {
    for beside in [false, true] {
        for (later, recorded) in [("I do not want X.", false), ("I do not want X.", true), ("Keep X. No, forget it.", false), ("How is the build?", false)] {
            let (r, [x, y, _]) = three_waiting();
            let words = if beside { format!("Keep {x} and {y}.") } else { format!("Keep {x}.") };
            r.fx.human(&words);
            let more = if beside { "- Write short names.\n" } else { "" };
            r.write(RULES, &format!("# Rules\n\n- Run the tests before each push. Never push on a Friday.\n{more}"));
            let ask_file = || ask(&r, &["--rule", RULES], &words);
            let t = token(&ask_file());
            let later = later.replace('X', &x);
            r.fx.human(&later);
            if recorded {
                assert_eq!(r.word(&later, &["--decline", &x]).code, 0);
            }
            let code = if later.contains(&x) { 2 } else { 0 };
            let o = give(&r, JUDGE, &t, &asked(RULES));
            assert_eq!(o.code, code, "{beside} {later}: {}", o.all());
            if code == 2 && !later.contains(&words) {
                assert_eq!(ask_file().code, 2, "{later}");
            }
        }
    }
}

/// However the rule is written, and in whatever file: a later no to its id stops the verdict on the file.
#[test]
fn no_way_of_writing_a_rule_gets_it_past_a_later_no() {
    let texts = [
        "- Run the tests before each push.\n- Never push on a Friday.\n",
        "- Run the tests before each push. Never push on a Friday\n",
        "- **Run the tests before each push.** Never push on a Friday.\n",
        "- Run the tests before each push. Never push on a Friday. Tell the others.\n",
        "Before a push the tests run, and Fridays are free of pushes.\n",
    ];
    for path in [RULES, "CLAUDE.md"] {
        for text in texts {
            for recorded in [false, true] {
                let (r, id) = waiting();
                let words = format!("Keep {id}.");
                r.fx.human(&words);
                r.write(path, &format!("# Rules\n\n{text}"));
                let ask_file = || ask(&r, &["--rule", path], &words);
                let t = token(&ask_file());
                let no_words = format!("I do not want {id}.");
                r.fx.human(&no_words);
                if recorded {
                    assert_eq!(r.word(&no_words, &["--decline", &id]).code, 0);
                }
                let o = give(&r, JUDGE, &t, &asked(path));
                assert_eq!(o.code, 2, "{path} {recorded} {text}: {}", o.all());
                assert_eq!(ask_file().code, 2, "{path} {recorded} {text}");
            }
        }
    }
}

/// A second proposal of the same rule in other words, asked about on words that name the first.
#[test]
fn a_later_no_to_the_named_rule_stops_the_verdict_on_the_same_rule_under_another_id() {
    for recorded in [false, true] {
        let (r, id) = waiting();
        let words = format!("Keep {id}.");
        r.starts();
        r.fx.human(&words);
        r.write(RULES, "# Rules\n\n- Run the tests before each push.\n- Never push on a Friday.\n");
        r.ends();
        let rows = r.list();
        let ids = rows.iter().filter_map(|x| x["id"].as_str());
        let other = ids.filter(|x| x.starts_with("RP-")).find(|x| *x != id).unwrap().to_string();
        let ask_other = || ask(&r, &["--proposal", &other], &words);
        let t = token(&ask_other());
        let no_words = format!("I do not want {id}.");
        r.fx.human(&no_words);
        if recorded {
            assert_eq!(r.word(&no_words, &["--decline", &id]).code, 0);
        }
        let o = give(&r, JUDGE, &t, &asked(RULES));
        assert_eq!(o.code, 2, "{recorded}: {}", o.all());
        assert_eq!(ask_other().code, 2, "{recorded}");
    }
}

/// The words of a picked answer are read with its question: "Yes" under "Keep RP-1?" is about RP-1.
#[test]
fn a_later_no_counts_when_only_the_question_of_the_pick_names_the_rule() {
    let (r, [x, y, _]) = three_waiting();
    let question = format!("Keep {x}?");
    let asked_it = json!([{"question": question, "header": "Rules", "multiSelect": false,
        "options": [{"label": "Yes", "description": ""}, {"label": "No", "description": ""}]}]);
    let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
        "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "toolu_1",
        "tool_input": {"questions": asked_it.clone()}, "tool_response": {"questions": asked_it, "answers": {question.as_str(): "Yes"}}});
    r.fx.bf_stdin(&r.fx.root, &["hook", "ask-answer"], &payload.to_string());
    let t = token(&ask(&r, &["--proposal", &y], "Yes"));
    r.fx.human(&format!("I do not want {x}."));
    let o = give(&r, JUDGE, &t, &asked(RULES));
    assert_eq!(o.code, 2, "{}", o.all());
}

/// An ask with the id of a rule is about that one: a no to another rule of the same file does not stop it.
#[test]
fn a_no_to_another_rule_stops_no_verdict_on_this_one_by_its_id() {
    let (r, [x, y, _]) = three_waiting();
    let words = format!("Keep {x}.");
    r.fx.human(&words);
    let t = token(&ask(&r, &["--proposal", &x], &words));
    let no_words = format!("I do not want {y}.");
    r.fx.human(&no_words);
    assert_eq!(r.word(&no_words, &["--decline", &y]).code, 0);
    let o = give(&r, JUDGE, &t, &asked(RULES));
    assert_eq!(o.code, 0, "{}", o.all());
}

/// In an intent that no old run moves to, a gate opens while the rule waits. A yes to it says nothing of the rule.
#[test]
fn a_yes_to_a_gate_leaves_a_carried_rule_on_the_list() {
    for words in ["Yes, I approve the plan.", "Yes, I approve the plan. I want the rule about Fridays too.", "Yes, I approve the plan and all proposals.",
        "Yes to the plan and to everything on the list."] {
        let (r, id) = waiting();
        let records = r.fx.project().records_dir();
        fs::create_dir_all(&records).unwrap();
        fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n").unwrap();
        r.fx.must(&["gate", "open", "plan", "--kind", "design"]);
        r.fx.must(&["page", "set", "gate-plan", "https://example.com/pages/plan"]);
        let o = r.word(words, &["--gate", "plan"]);
        assert!(o.code == 0 && o.stdout.contains(&format!("Still open: {id}.")), "{words}: {}", o.all());
        assert!(r.row(&id).is_some(), "{words}");
        // It holds up nothing: no end of a turn speaks of it, and the next gate opens.
        r.starts();
        assert!(r.ends().is_null(), "{words}");
        r.fx.must(&["gate", "open", "again", "--kind", "design"]);
    }
}

#[test]
fn a_no_to_three_carried_rules_names_all_three_in_one_option() {
    let (r, [x, y, z]) = three_waiting();
    let words = format!("I do not want {x}, {y} and {z}.");
    let all = format!("--decline {x},{y},{z}");
    for args in [["--decline", x.as_str()], ["--keep", y.as_str()]] {
        let o = r.word(&words, &args);
        assert!(o.code == 2 && o.all().contains(&all) && !o.all().contains("--except"), "{}", o.all());
    }
    let o = r.word(&words, &["--decline", &format!("{x},{y},{z}")]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn a_second_ask_about_the_same_file_says_that_it_ended_the_first() {
    let (r, [x, y, z]) = three_waiting();
    let words = format!("Keep {x} and {y}.");
    r.fx.human(&words);
    let first = ask(&r, &["--proposal", &x], &words);
    assert_eq!(first.json()["ended"], json!([]));
    let second = ask(&r, &["--proposal", &y], &words);
    assert_eq!(second.json()["ended"], json!([RULES]));
    let o = give(&r, JUDGE, &token(&first), &asked(RULES));
    assert!(o.code == 2 && o.all().contains("a newer ask about the same file ended it"), "{}", o.all());
    // One after the other both come into force, on one message.
    assert_eq!(give(&r, JUDGE, &token(&second), &asked(RULES)).code, 0);
    let again = ask(&r, &["--proposal", &x], &words);
    assert_eq!(again.json()["ended"], json!([]));
    assert_eq!(give(&r, JUDGE, &token(&again), &asked(RULES)).code, 0);
    let now = r.accepted(RULES).unwrap();
    assert!(now.contains("Never push on a Friday.") && now.contains("Write short names."), "{now}");
    let words = format!("Keep {z}.");
    r.fx.human(&words);
    ask(&r, &["--proposal", &z], &words);
    let o = seen(&r, None, &["verdict", "ask", "--proposal", &z, "--quote", &words], "");
    assert!(o.code == 0 && o.stdout.contains("This ask ended an earlier one"), "{}", o.all());
}

#[test]
fn a_sentence_of_the_list_counts_with_its_quotation_marks_too() {
    let (r, id) = waiting();
    let o = r.word(&format!("\"Keep {id}\""), &["--decline", &id]);
    assert!(o.code == 2 && o.all().contains("the message asks for"), "{}", o.all());
    let o = r.word(&format!("\"I do not want {id}\""), &["--decline", &id]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id));
}

#[test]
fn a_picked_answer_closes_a_carried_rule_only_when_it_says_so_in_full() {
    let (r, id) = waiting();
    let question = format!("Do you want the rule {id}?");
    let (yes, no) = (format!("Keep {id}"), format!("I do not want {id}"));
    for (answer, code) in [("Yes", 2), ("No", 2), (yes.as_str(), 2), (no.as_str(), 0)] {
        let asked = json!([{"question": question, "header": "Rules", "multiSelect": false,
            "options": [{"label": answer, "description": ""}, {"label": "Later", "description": ""}]}]);
        let payload = json!({"session_id": SESSION, "cwd": r.fx.root.to_string_lossy(),
            "hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
            "tool_use_id": format!("toolu_{}", answer.len()), "tool_input": {"questions": asked.clone()},
            "tool_response": {"questions": asked, "answers": {question.as_str(): answer}}});
        r.fx.bf_stdin(&r.fx.root, &["hook", "ask-answer"], &payload.to_string());
        for flag in ["--keep", "--decline"] {
            let o = r.fx.bf(&["word", "--quote", answer, flag, &id]);
            assert_eq!(o.code, code, "{answer} {flag}: {}", o.all());
            if code == 0 {
                break;
            }
        }
    }
    assert!(!r.fx.must(&["decision", "list"]).stdout.contains(&id));
}

#[test]
fn a_no_to_a_carried_rule_is_no_yes_to_anything_else() {
    let (r, id) = waiting();
    r.fx.must(&["decision", "add", "--important", "--what", "Use blue.", "--why", "It is calm.", "--undo", "Use red.", "--redo-cost", "small"]);
    r.shows_the_list();
    let words = format!("I do not want {id}, and I do not want D-1.");
    let o = r.word(&words, &["--decline", &id, "--keep", "D-1"]);
    assert!(o.code == 2 && o.all().contains("a word of refusal"), "{}", o.all());
    let o = r.word(&format!("I do not want {id}."), &["--decline", &id, "--seen"]);
    assert_ne!(o.code, 0, "{}", o.all());
    let o = r.word("I do not want D-1.", &["--decline", "D-1"]);
    assert!(o.code == 2 && o.all().contains("none of that id waits"), "{}", o.all());
    let o = r.word(&format!("I do not want {id}, but keep D-1."), &["--decline", &id, "--keep", "D-1"]);
    assert_eq!(o.code, 0, "{}", o.all());
}
