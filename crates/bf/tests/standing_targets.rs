//! U-156 (C-36, R-110): the standing targets of a space are a `[targets]` section of its policy. The
//! policy check refuses a name off the list and a bound that is not a whole number above zero, the
//! targets come in, change and go only by the human's accepted words, and `bf plan check`, the plan
//! gate and an amendment's approval keep them.

mod common;
use common::*;
use serde_json::json;
use std::fs;

const WIDTH_2: &str = "[targets]\nplan_wave_width = 2\n\n[gates]";
const WIDTH_1: &str = "[targets]\nplan_wave_width = 1\n\n[gates]";

/// Add the targets section to the policy the way the human does: edit, say so, accept.
fn set_targets(fx: &Fx, from: &str, to: &str) {
    fx.set_policy(from, to);
}

/// What the plan gate needs before it opens: a test run with its plan questions answered.
fn ready_for_plan_gate(fx: &Fx) {
    fx.human("yes, make this a test run with simulated approvals");
    fx.must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, make this a test run with simulated approvals",
    ]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
}

fn edit_policy(fx: &Fx, from: &str, to: &str) {
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    assert!(t.contains(from), "{from} is not in the shipped policy");
    fs::write(&pol, t.replacen(from, to, 1)).unwrap();
}

#[test]
fn a_name_off_the_list_or_a_bad_bound_is_refused_when_the_policy_is_accepted() {
    for (section, key, range) in [
        ("plan_width = 3", "targets.plan_width", "one of"),
        ("plan_wave_width = 0", "targets.plan_wave_width", "whole number of 1 or more"),
        ("unit_estimate = -2", "targets.unit_estimate", "whole number of 1 or more"),
        ("amendment_units = 2.5", "targets.amendment_units", "whole number of 1 or more"),
        ("plan_wave_width = \"wide\"", "targets.plan_wave_width", "whole number of 1 or more"),
    ] {
        let fx = Fx::new_real();
        edit_policy(&fx, "[gates]", &format!("[targets]\n{section}\n\n[gates]"));
        fx.must(&["policy", "diff"]);
        fx.human("Yes, I accept the new policy.");
        let r = fx.refused(&["policy", "accept", "--quote", "I accept the new policy"]);
        let text = format!("{}{}", r.stdout, r.stderr);
        for want in [key, range, "do this", "it worked when"] {
            assert!(text.contains(want), "{section}: {want}: {text}");
        }
    }
}

#[test]
fn every_measure_of_the_list_is_accepted_with_a_whole_bound() {
    let fx = Fx::new_real();
    set_targets(
        &fx,
        "[gates]",
        "[targets]\nplan_wave_width = 2\nunit_estimate = 8\namendment_units = 12\n\n[gates]",
    );
    fx.must(&["status"]);
}

#[test]
fn a_plan_with_no_targets_set_shows_and_refuses_nothing_more() {
    let fx = Fx::tiny_project();
    let o = fx.must(&["plan", "check"]);
    assert!(!o.stdout.contains("Standing target"), "{}", o.stdout);
    let j = fx.must(&["plan", "check", "--json"]).json();
    assert!(j.get("targets").is_none(), "{j}");
}

#[test]
fn plan_check_prints_each_target_with_its_value_and_refuses_one_that_is_missed() {
    let fx = Fx::tiny_project();
    // The tiny plan has two units in two waves (width 1) and its largest unit is 2 points.
    set_targets(
        &fx,
        "[gates]",
        "[targets]\nplan_wave_width = 1\nunit_estimate = 2\namendment_units = 5\n\n[gates]",
    );
    let o = fx.must(&["plan", "check"]);
    for want in [
        "Standing target plan_wave_width: 1, wanted at least 1: met",
        "Standing target unit_estimate: 2, wanted at most 2: met",
        "Standing target amendment_units: wanted at most 5",
    ] {
        assert!(o.stdout.contains(want), "{want}: {}", o.stdout);
    }
    let j = fx.must(&["plan", "check", "--json"]).json();
    assert_eq!(j["targets"][0]["measure"], "plan_wave_width", "{j}");
    assert_eq!(j["targets"][0]["value"], 1, "{j}");
    assert_eq!(j["targets"][0]["met"], true, "{j}");

    set_targets(&fx, "plan_wave_width = 1", "plan_wave_width = 2");
    set_targets(&fx, "unit_estimate = 2", "unit_estimate = 1");
    let r = fx.refused(&["plan", "check"]);
    let text = format!("{}{}", r.stdout, r.stderr);
    for want in [
        "plan_wave_width is 1, wanted at least 2",
        "unit_estimate is 2, wanted at most 1",
        "do this",
        "it worked when",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
    assert_four_parts(&text);
}

#[test]
fn a_target_in_the_file_acts_only_after_the_human_accepts_it() {
    let fx = Fx::tiny_project();
    edit_policy(&fx, "[gates]", WIDTH_2);
    // Edited, not accepted: every command waits for the human instead of reading the target.
    let r = fx.refused(&["plan", "check"]);
    assert!(
        format!("{}{}", r.stdout, r.stderr).contains("accept"),
        "{}{}",
        r.stdout,
        r.stderr
    );
    // Words that are not a recorded human turn do not accept it.
    fx.must(&["policy", "diff"]);
    fx.refused(&["policy", "accept", "--quote", "I accept the new policy"]);
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "accept", "--quote", "I accept the new policy"]);
    let r = fx.refused(&["plan", "check"]);
    assert!(
        format!("{}{}", r.stdout, r.stderr).contains("plan_wave_width is 1"),
        "{}{}",
        r.stdout,
        r.stderr
    );
}

#[test]
fn an_agents_change_or_retirement_of_a_target_is_refused_until_the_human_accepts_it() {
    let fx = Fx::tiny_project();
    set_targets(&fx, "[gates]", WIDTH_2);
    fx.refused(&["plan", "check"]);
    // An agent edits the file to loosen the bound, and then to retire the target.
    for (from, to) in [("plan_wave_width = 2", "plan_wave_width = 1"), ("[targets]\nplan_wave_width = 1\n\n", "")] {
        edit_policy(&fx, from, to);
        // The accepted copy is still the policy in force: every command refuses, the target stands.
        let r = fx.refused(&["plan", "check"]);
        assert!(
            format!("{}{}", r.stdout, r.stderr).contains("accept"),
            "{}{}",
            r.stdout,
            r.stderr
        );
        // No human turn since the edit: the quoted words are tied to nothing.
        fx.must(&["policy", "diff"]);
        fx.refused(&["policy", "accept", "--quote", "loosen the target"]);
    }
}

#[test]
fn a_plan_gate_refused_for_a_missed_target_opens_once_the_human_retires_it() {
    let fx = Fx::tiny_project();
    set_targets(&fx, "[gates]", WIDTH_2);
    ready_for_plan_gate(&fx);
    let r = fx.refused(&["gate", "open", "plan"]);
    let text = format!("{}{}", r.stdout, r.stderr);
    assert!(text.contains("plan_wave_width is 1, wanted at least 2"), "{text}");
    assert_four_parts(&text);
    // The human retires the target with their own words; the gate then opens.
    set_targets(&fx, "[targets]\nplan_wave_width = 2\n\n", "");
    fx.must(&["gate", "open", "plan"]);
}

#[test]
fn a_plan_gate_refused_for_a_missed_target_opens_once_the_human_changes_its_bound() {
    let fx = Fx::tiny_project();
    set_targets(&fx, "[gates]", WIDTH_2);
    ready_for_plan_gate(&fx);
    fx.refused(&["gate", "open", "plan"]);
    set_targets(&fx, "plan_wave_width = 2", "plan_wave_width = 1");
    fx.must(&["gate", "open", "plan"]);
}

#[test]
fn a_plan_that_meets_its_targets_opens_the_gate_with_them_set() {
    let fx = Fx::tiny_project();
    set_targets(&fx, "[gates]", WIDTH_1);
    ready_for_plan_gate(&fx);
    fx.must(&["gate", "open", "plan"]);
}

/// The two units of the tiny plan with their estimates changed to `estimate`.
fn unit_text(n: u32, estimate: u32) -> String {
    match n {
        1 => format!("id=\"U-1\"\nkind=\"unit\"\ntitle=\"Greeting\"\ndelivers=[\"R-1\",\"C-1\"]\nfiles=[\"src/hello.txt\"]\ncheckpoint=\"K-1\"\nestimate={estimate}\nfull_suite=\"The fixture has no tests.\"\n"),
        _ => format!("id=\"U-2\"\nkind=\"unit\"\ntitle=\"Farewell\"\ndelivers=[\"R-2\"]\nfiles=[\"src/bye.txt\"]\ndepends_on=[\"U-1\"]\ncheckpoint=\"K-1\"\nestimate={estimate}\nfull_suite=\"The fixture has no tests.\"\n"),
    }
}

/// An amendment that repairs both units of the tiny plan (a repair holds no design part).
fn open_repair_of_both_units(fx: &Fx) {
    let opened = fx
        .must(&["amend", "open", "--repair", "U-1", "U-2", "--json"])
        .json();
    let keep: Vec<String> = opened["impact_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    let u1 = fx.root.join("u1.toml");
    let u2 = fx.root.join("u2.toml");
    fs::write(&u1, unit_text(1, 3)).unwrap();
    fs::write(&u2, unit_text(2, 3)).unwrap();
    for f in [&u1, &u2] {
        fx.must(&[
            "record",
            "put",
            "unit",
            "--file",
            f.to_str().unwrap(),
            "--replace",
        ]);
    }
    let n = fx.root.join("narrow.json");
    fs::write(
        &n,
        json!({"amend": "A-1", "keep": keep, "waive": []}).to_string(),
    )
    .unwrap();
    fx.must(&["amend", "narrow", "--file", n.to_str().unwrap()]);
}

#[test]
fn an_amendment_is_refused_while_it_changes_more_units_than_the_bound() {
    let fx = Fx::tiny_project();
    set_targets(&fx, "[gates]", "[targets]\namendment_units = 1\n\n[gates]");
    open_repair_of_both_units(&fx);
    fx.human("Yes, approve the new estimates.");
    let r = fx.refused(&["amend", "approve", "A-1", "--quote", "approve the new estimates"]);
    let text = format!("{}{}", r.stdout, r.stderr);
    assert!(text.contains("amendment_units is 2, wanted at most 1"), "{text}");
    assert_four_parts(&text);
    // The human changes the bound to one the amendment meets.
    set_targets(&fx, "amendment_units = 1", "amendment_units = 2");
    fx.human("Yes, approve the new estimates.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new estimates"]);
}

#[test]
fn an_amendment_is_refused_while_the_plan_it_leaves_misses_a_target() {
    let fx = Fx::tiny_project();
    // The repair raises both estimates to 3, past the bound the plan met before.
    set_targets(&fx, "[gates]", "[targets]\nunit_estimate = 2\n\n[gates]");
    open_repair_of_both_units(&fx);
    fx.human("Yes, approve the new estimates.");
    let r = fx.refused(&["amend", "approve", "A-1", "--quote", "approve the new estimates"]);
    let text = format!("{}{}", r.stdout, r.stderr);
    assert!(text.contains("unit_estimate is 3, wanted at most 2"), "{text}");
    assert!(text.contains("A-1"), "{text}");
    // The human retires the target; the approval then goes through.
    set_targets(&fx, "[targets]\nunit_estimate = 2\n\n", "");
    fx.human("Yes, approve the new estimates.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new estimates"]);
}

#[test]
fn an_amendment_with_no_targets_set_is_approved_as_before() {
    let fx = Fx::tiny_project();
    open_repair_of_both_units(&fx);
    fx.human("Yes, approve the new estimates.");
    fx.must(&["amend", "approve", "A-1", "--quote", "approve the new estimates"]);
}
