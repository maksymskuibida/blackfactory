//! Which messages approve a gate, held against a table. The table was made by the engine as it stood before a proposed rule
//! could be declined: a gate is judged on the whole message, and an answer to a rule in it changes nothing.

use crate::parts::{in_parts, Part};
use crate::rule_files::Rules;
use crate::rule_judge::{ask, asked, give, judged, token, JUDGE};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Each line: what became of the gate on each path (`y` for approved) with the rule open, declined, seen and judged,
/// then the message.
const TABLE: &str = include_str!("fixtures/gate_words.txt");

/// The ways in which a quote reaches a gate.
const PATHS: [(&[&str], &[&str]); 4] = [
    (&["word", "--gate", "design"], &[]),
    (&["gate", "approve", "design"], &[]),
    (&["word", "--gate", "design"], &["--except", "RP-1"]),
    (&["gate", "approve", "design"], &["--except", "RP-1"]),
];

fn gate_opens(r: &Rules) {
    r.fx.must(&["gate", "open", "design", "--kind", "design"]);
    r.fx.must(&["page", "set", "gate-design", "https://example.com/pages/design"]);
}

/// RP-1, RP-2 and D-1 on the list that was shown, beside the open gate `design`.
fn waiting() -> Rules {
    let r = judged();
    for rule in ["Run the tests before each push.", "Names are lower case."] {
        r.fx.must(&["rule", "propose", "--level", "factory", "--text", rule, "--why", "It helps."]);
    }
    r.fx.must(&["decision", "add", "--important", "--what", "Use tabs.", "--why", "Short.", "--undo", "Use spaces.", "--redo-cost", "An hour."]);
    let records = r.fx.project().records_dir();
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("a.md"), "# A\n\n- N-1 | promise | It works.\n- N-2 | promise | It is blue.\n").unwrap();
    gate_opens(&r);
    r.shows_the_list();
    r
}

fn settled(state: &str) -> Rules {
    let r = waiting();
    match state {
        "declined" => {
            if r.word("I do not want RP-1.", &["--decline", "RP-1"]).code != 0 {
                assert_eq!(r.word("Keep RP-1.", &["--keep", "RP-1"]).code, 0);
            }
        }
        "seen" => assert_eq!(r.word("I saw the list.", &["--seen"]).code, 0),
        "judged" => {
            r.fx.human("Yes to RP-1.");
            let t = token(&ask(&r, &["--proposal", "RP-1"], "Yes to RP-1."));
            assert_eq!(give(&r, JUDGE, &t, &asked("CLAUDE.md")).code, 0);
        }
        _ => assert_eq!(state, "open"),
    }
    assert_eq!(r.row("RP-1").is_some(), state == "open", "{state}");
    r
}

fn is_approved(r: &Rules) -> bool {
    let gates = r.fx.must(&["gate", "list", "--json"]).json();
    let gates = gates["items"].as_array().unwrap().clone();
    gates.iter().rfind(|g| g["name"] == "design").unwrap()["approved"] == json!(true)
}

fn messages() -> Vec<(Vec<&'static str>, String)> {
    let lines = TABLE.lines().filter(|l| !l.starts_with('#'));
    let of = |l: &'static str| l.split_once('|').unwrap();
    let all = lines.map(|l| (of(l).0.split_whitespace().collect(), of(l).1.replace("\\n", "\n")));
    all.collect()
}

/// The project and its state as they stand, to go back to: what one message settles must not reach the next one.
struct Kept {
    base: PathBuf,
    copy: tempfile::TempDir,
}

fn copies(from: &Path, to: &Path) {
    let from = format!("{}/.", from.display());
    let o = Command::new("cp").arg("-a").arg(from).arg(to).status();
    assert!(o.unwrap().success());
}

impl Kept {
    fn of(r: &Rules) -> Kept {
        let base = r.fx.state_base.parent().unwrap().to_path_buf();
        assert!(r.fx.root.starts_with(&base) || r.fx.root.starts_with(base.canonicalize().unwrap()));
        let copy = tempfile::tempdir().unwrap();
        copies(&base, copy.path());
        Kept { base, copy }
    }
    fn back(&self) {
        for entry in fs::read_dir(&self.base).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => fs::remove_dir_all(path).unwrap(),
                false => fs::remove_file(path).unwrap(),
            }
        }
        copies(self.copy.path(), &self.base);
    }
}

/// What each path does with the message, each time from the same state.
fn outcomes(r: &Rules, kept: &Kept, message: &str) -> String {
    let mut is_said = false;
    let mut out = String::new();
    for (command, acts) in PATHS {
        if !is_said {
            kept.back();
            r.fx.human(message);
        }
        let o = r.fx.bf(&[command, &["--quote", message][..], acts].concat());
        let yes = is_approved(r);
        assert_eq!(o.code == 0, yes, "{message}: {}", o.all());
        // A refusal records nothing, so the message still stands there.
        is_said = !yes;
        out.push(if yes { 'y' } else { 'n' });
    }
    out
}

fn same_as_the_table(column: usize, state: &str, part: Part) {
    let r = settled(state);
    let kept = Kept::of(&r);
    let mut wrong = Vec::new();
    for (flags, message) in part.cells(messages()) {
        let got = outcomes(&r, &kept, &message);
        if got != flags[column] {
            wrong.push(format!("{} -> {got} | {message}", flags[column]));
        }
    }
    assert!(wrong.is_empty(), "{state}:\n{}", wrong.join("\n"));
}

in_parts! {
    a_gate_is_judged_on_the_whole_message_while_a_rule_waits [a b c d e f g h] => |part| same_as_the_table(0, "open", part);
    a_gate_is_judged_on_the_whole_message_after_a_rule_was_declined [a b c d e f g h] => |part| same_as_the_table(1, "declined", part);
    a_gate_is_judged_on_the_whole_message_after_the_list_was_seen [a b c d e f g h] => |part| same_as_the_table(2, "seen", part);
    a_gate_is_judged_on_the_whole_message_after_a_rule_came_into_force [a b c d e f g h] => |part| same_as_the_table(3, "judged", part);
}
