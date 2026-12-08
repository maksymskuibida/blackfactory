//! The engine checks its policy file as it reads it: a key it does not know is named and never
//! refused, a retired key is named once, and a value outside its range is refused when a changed
//! file is accepted.

mod common;
use common::*;
use std::fs;

fn edit(fx: &Fx, from: &str, to: &str) {
    let pol = fx.root.join("factory/policy.toml");
    let t = fs::read_to_string(&pol).unwrap();
    assert!(t.contains(from), "{from} is not in the shipped policy");
    fs::write(&pol, t.replacen(from, to, 1)).unwrap();
}

fn accept(fx: &Fx) {
    fx.must(&["policy", "diff"]);
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "accept", "--quote", "I accept the new policy"]);
}

#[test]
fn an_unknown_key_is_named_by_diff_and_doctor_and_stops_nothing() {
    let fx = Fx::new_real();
    edit(&fx, "max_rounds = 3", "max_rounds = 3\nmax_roundz = 5");
    let d = fx.must(&["policy", "diff"]);
    assert!(d.stdout.contains("limits.max_roundz"), "{}", d.stdout);
    let j = fx.must(&["policy", "diff", "--json"]).json();
    assert_eq!(j["unknown_keys"][0], "limits.max_roundz", "{j}");
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "accept", "--quote", "I accept the new policy"]);
    let doc = fx.must(&["doctor"]);
    assert!(doc.stdout.contains("limits.max_roundz"), "{}", doc.stdout);
    let p = fx.must(&["policy"]);
    assert!(p.stdout.contains("limits.max_roundz"), "{}", p.stdout);
    let st = fx.must(&["status"]);
    assert!(!st.stdout.contains("max_roundz"), "{}", st.stdout);
}

#[test]
fn a_clean_policy_says_nothing_extra() {
    let fx = Fx::new_real();
    let doc = fx.must(&["doctor", "--json"]).json();
    assert!(doc.get("policy_notes").is_none(), "{doc}");
}

#[test]
fn a_retired_key_is_named_once_and_does_not_refuse() {
    let fx = Fx::new_real();
    edit(&fx, "required = true", "required = true\nscope_review = true");
    let d = fx.must(&["policy", "diff"]);
    assert_eq!(d.stdout.matches("no longer used").count(), 1, "{}", d.stdout);
    assert!(d.stdout.contains("no longer used"), "{}", d.stdout);
    assert!(!d.stdout.contains("do not know"), "{}", d.stdout);
    fx.human("Yes, I accept the new policy.");
    fx.must(&["policy", "accept", "--quote", "I accept the new policy"]);
    let doc = fx.must(&["doctor"]);
    assert_eq!(doc.stdout.matches("review.scope_review").count(), 1, "{}", doc.stdout);
}

#[test]
fn a_new_value_outside_its_range_is_refused_with_the_range() {
    for (from, to, key, value, range) in [
        ("max_attempts = 10", "max_attempts = 0", "limits.max_attempts", "0", "1 or more"),
        ("max_share = 40", "max_share = 150", "context.max_share", "150", "0 to 100"),
        ("cap = 0.0", "cap = -5.0", "budget.cap", "-5", "0 or more"),
        ("builder = \"standard\"", "builder = \"huge\"", "tiers.builder", "huge", "cheap, standard, strong"),
        ("allow = \"abstain\"", "allow = \"yes\"", "guard.allow", "yes", "abstain, allow"),
    ] {
        let fx = Fx::new_real();
        edit(&fx, from, to);
        let d = fx.must(&["policy", "diff"]);
        assert!(d.stdout.contains(key) && d.stdout.contains(range), "{}", d.stdout);
        fx.human("Yes, I accept the new policy.");
        let r = fx.refused(&["policy", "accept", "--quote", "I accept the new policy"]);
        let text = format!("{}{}", r.stdout, r.stderr);
        for want in [key, value, range, "do this", "it worked when"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        // The file is not taken, and a command that needs the accepted policy still says so.
        let st = fx.must(&["status"]);
        assert!(st.stdout.contains("waits to be accepted"), "{}", st.stdout);
    }
}

#[test]
fn a_value_at_the_edge_of_its_range_is_accepted() {
    let fx = Fx::new_real();
    edit(&fx, "max_attempts = 10", "max_attempts = 1");
    edit(&fx, "max_share = 40", "max_share = 100");
    accept(&fx);
    fx.must(&["status"]);
}
