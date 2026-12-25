//! Every path on which a quote reaches a gate, beside an answer to a proposed rule or to the list, held against a table. The
//! table was made by the engine as it stood before a proposed rule could be declined (an earlier engine, with `--keep` for
//! `--decline`, which it did not have). `gate_words.rs` holds the paths that name no answer, for more messages.

use crate::light_final::{designed, open_final, verify};
use crate::parts::{in_parts, Part};
use crate::rule_files::Rules;
use crate::rule_judge::{ask, asked, give, judged, token, JUDGE};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Each line: a word of marks for each of [`CASES`], then the message. Each word has the marks of `bf word --gate` and then
/// those of `bf gate approve`. `y` is approved and `n` is not. `r` is refused where that earlier engine approved, on purpose: the words
/// are no plain answer to the rule that the command names, so the whole command is refused.
const TABLE: &str = include_str!("fixtures/gate_paths.txt");

type Acts = &'static [&'static str];

const DECLINE: Acts = &["--decline", "RP-1"];
const KEEP: Acts = &["--keep", "RP-1"];
const SEEN: Acts = &["--seen"];
const SEEN_DECLINE: Acts = &["--seen", "--decline", "RP-1"];
const EXCEPT: Acts = &["--except", "RP-1"];

/// The kind of the gate, what became of the rule before, and what the command names beside the gate.
const CASES: [(&str, &str, &[Acts]); 6] = [
    ("design", "open", &[DECLINE, KEEP, SEEN, SEEN_DECLINE]),
    ("design", "declined", &[SEEN]),
    ("design", "seen", &[SEEN]),
    ("design", "judged", &[SEEN]),
    ("final", "open", &[&[], EXCEPT, DECLINE, SEEN]),
    ("final", "declined", &[&[], EXCEPT, SEEN]),
];

/// The gate `done` of this kind, open and linked, with RP-1, RP-2 and D-1 on the list that was shown.
fn gate_of(kind: &str) -> Rules {
    let propose = |r: &Rules| {
        for rule in ["Run the tests before each push.", "Names are lower case."] {
            r.fx.must(&["rule", "propose", "--level", "factory", "--text", rule, "--why", "It helps."]);
        }
    };
    if kind == "final" {
        let r = Rules { fx: designed() };
        propose(&r);
        r.fx.commit_all("rules");
        let p = r.fx.project();
        verify(&r.fx, &p, &[]);
        open_final(&p, &[]);
        r.shows_the_list();
        return r;
    }
    let r = judged();
    propose(&r);
    r.fx.must(&["decision", "add", "--important", "--what", "Use tabs.", "--why", "Short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n- N-2 | promise | It is blue.\n").unwrap();
    r.fx.must(&["gate", "open", "done", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-done", "https://example.com/pages/done"]);
    r.shows_the_list();
    r
}

fn settle(r: &Rules, state: &str) {
    match state {
        "declined" => assert_eq!(r.word("I do not want RP-1.", DECLINE).code, 0),
        "seen" => assert_eq!(r.word("I saw the list.", SEEN).code, 0),
        "judged" => {
            r.fx.human("Yes to RP-1.");
            let t = token(&ask(r, &["--proposal", "RP-1"], "Yes to RP-1."));
            assert_eq!(give(r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
        }
        _ => assert_eq!(state, "open"),
    }
    assert_eq!(r.row("RP-1").is_some(), state == "open", "{state}");
}

fn is_approved(r: &Rules) -> bool {
    let gates = r.fx.must(&["gate", "list", "--json"]).json();
    let gates = gates["items"].as_array().unwrap().clone();
    gates.iter().find(|g| g["name"] == "done").unwrap()["approved"] == json!(true)
}

/// The project and its state as they stand, to go back to after a command that recorded something.
struct Start {
    base: PathBuf,
    copy: tempfile::TempDir,
}

impl Start {
    fn of(r: &Rules) -> Start {
        let base = r.fx.state_base.parent().unwrap().canonicalize().unwrap();
        assert!(r.fx.root.canonicalize().unwrap().starts_with(&base));
        let copy = tempfile::tempdir().unwrap();
        let whole = format!("{}/.", base.display());
        assert!(Command::new("cp").arg("-a").arg(whole).arg(copy.path()).status().unwrap().success());
        Start { base, copy }
    }
    fn back(&self) {
        for entry in fs::read_dir(&self.base).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => fs::remove_dir_all(path).unwrap(),
                false => fs::remove_file(path).unwrap(),
            }
        }
        let whole = format!("{}/.", self.copy.path().display());
        assert!(Command::new("cp").arg("-a").arg(whole).arg(&self.base).status().unwrap().success());
    }
}

/// What the message does at the gate on each path of the case, `y` or `n` for each.
fn outcomes(r: &Rules, start: &Start, paths: &[Acts], message: &str) -> String {
    let commands: [Acts; 2] = [&["word", "--gate", "done"], &["gate", "approve", "done"]];
    let mut out = String::new();
    let lines = || r.fx.intent_log_lines().len();
    // What a command that recorded nothing leaves behind is what it found, the message included.
    let mut said_at = None;
    for command in commands {
        for acts in paths {
            if said_at != Some(lines()) {
                start.back();
                r.fx.human(message);
                said_at = Some(lines());
            }
            let o = r.fx.bf(&[command, &["--quote", message], acts].concat());
            // A gate that was approved is never told of with a refusal.
            let yes = o.code == 0 && is_approved(r);
            out.push(if yes { 'y' } else { 'n' });
        }
    }
    out
}

fn messages() -> Vec<(Vec<&'static str>, String)> {
    let lines = TABLE.lines().filter(|l| !l.starts_with('#'));
    let of = |l: &'static str| l.split_once('|').unwrap();
    let all = lines.map(|l| (of(l).0.split_whitespace().collect(), of(l).1.replace("\\n", "\n")));
    all.collect()
}

fn holds(case: usize, part: Part) {
    let (kind, state, paths) = CASES[case];
    let r = gate_of(kind);
    settle(&r, state);
    let start = Start::of(&r);
    let mut wrong = Vec::new();
    for (marks, message) in part.cells(messages()) {
        let now = marks[case].replace('r', "n");
        let got = outcomes(&r, &start, paths, &message);
        if got != now {
            wrong.push(format!("{} -> {got} | {message}", marks[case]));
        }
    }
    assert!(wrong.is_empty(), "{kind}, {state}:\n{}", wrong.join("\n"));
}

in_parts! {
    a_design_gate_beside_an_answer_to_a_rule_that_waits [a b c d] => |part| holds(0, part);
    a_design_gate_beside_the_list_as_seen_after_a_rule_was_declined [a b] => |part| holds(1, part);
    a_design_gate_beside_the_list_as_seen_after_the_list_was_seen_before [a b] => |part| holds(2, part);
    a_design_gate_beside_the_list_as_seen_after_a_rule_came_into_force [a b] => |part| holds(3, part);
    a_final_gate_while_a_rule_waits [a b c d e f g h] => |part| holds(4, part);
    a_final_gate_after_a_rule_was_declined [a b c d e f g h] => |part| holds(5, part);
}
