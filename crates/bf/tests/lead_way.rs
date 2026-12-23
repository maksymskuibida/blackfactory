//! The way of building: a section of the policy that the checklist asks for, and that a job and the checklist
//! show whole.

use crate::common;
use common::*;
use std::fs;

const LINE: &str = "how this gets built: not agreed and not waived";
const HEADING: &str = "## The way of building";

fn policy(fx: &Fx, text: &str) {
    fs::write(fx.root.join("factory/policy.md"), text).unwrap();
}

fn job(fx: &Fx) {
    let dir = fx.project().layout.jobs_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("door"), "Fix the door.\n").unwrap();
}

/// How often the checklist carries the line.
fn asked(fx: &Fx) -> usize {
    let v = fx.must(&["next", "--json"]).json();
    let lines = v["checklist"].as_array().unwrap();
    lines.iter().filter(|l| *l == LINE).count()
}

#[test]
fn way_line_shows_while_the_section_is_empty() {
    let fx = Fx::light_intent();
    job(&fx);
    let file = fx.root.join("factory/policy.md");
    let _ = fs::remove_file(&file);
    assert_eq!(asked(&fx), 1, "no policy file");
    for text in [
        "Knock first.\n",
        "## The way of building\n\n  \n",
        "## The way of building\n\n## Taste\nPlain.\n",
    ] {
        policy(&fx, text);
        assert_eq!(asked(&fx), 1, "{text}");
        let said = fx.must(&["job", "show", "door"]).stdout;
        assert_eq!(said.matches(LINE).count(), 1, "{said}");
        // Nothing is refused because of the line.
        fx.must(&["decision", "add", "--note", "--what", "Use blue", "--why", "It is calm"]);
    }
    // A machine without the key says it too.
    let state = tempfile::tempdir().unwrap();
    let state = state.path().to_string_lossy().to_string();
    let env = [("BF_STATE_HOME", state.as_str())];
    let o = fx.bf_env(&fx.root, &["next", "--intent", "first"], "", &env);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains(LINE), "{}", o.stdout);
}

#[test]
fn way_line_leaves_on_an_agreement_or_a_reason() {
    let fx = Fx::light_intent();
    for text in [
        "## The way of building\n\nOne worker, one branch, lands on main each evening.\n",
        "## The way of building\nNobody was asked: one small change.\n",
    ] {
        policy(&fx, text);
        assert_eq!(asked(&fx), 0, "{text}");
        policy(&fx, "## The way of building\n");
        assert_eq!(asked(&fx), 1);
    }
    // With no intent in hand there is nothing to build.
    let env = [
        ("BF_TEST_NO_CURRENT", "1"),
        ("CLAUDE_CODE_SESSION_ID", "5c1d7f7e-aaaa-bbbb-cccc-1234567890ab"),
    ];
    let o = fx.bf_env(&fx.root, &["next"], "", &env);
    assert!(!o.all().contains(LINE), "{}", o.all());
}

#[test]
fn job_show_and_next_print_the_section_in_full() {
    let fx = Fx::light_intent();
    job(&fx);
    let advice: String = (1..=45).map(|i| format!("Advice {i}.\n")).collect();
    let way: String = (1..=50).map(|i| format!("Step {i}.\n")).collect();
    // Behind the first 40 lines, and before them.
    for text in [
        format!("{advice}\n{HEADING}\n\n{way}\n## Taste\nPlain.\n"),
        format!("{HEADING}\n\n{way}\n## Taste\n{advice}"),
    ] {
        policy(&fx, &text);
        for args in [&["next"][..], &["job", "show", "door"]] {
            let said = fx.must(args).stdout;
            assert_eq!(said.matches(HEADING).count(), 1, "{said}");
            for i in 1..=50 {
                assert_eq!(said.matches(&format!("Step {i}.\n")).count(), 1, "{i}: {said}");
            }
            assert!(said.contains("Advice 30."), "{said}");
            assert!(!said.contains("Advice 45."), "{said}");
            assert!(said.contains("more lines are in the policy file"), "{said}");
            let v = fx.must(&[args, &["--json"]].concat()).json();
            assert!(v["way"].as_str().unwrap().ends_with("Step 50."), "{v}");
            assert!(!v["policy"].as_str().unwrap().contains("Step"), "{v}");
        }
    }
}
