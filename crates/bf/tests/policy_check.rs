//! A policy file with nothing odd in it gets no note.

use crate::common;
use common::*;

#[test]
fn a_clean_policy_says_nothing_extra() {
    let fx = Fx::new_real();
    let doc = fx.must(&["doctor", "--json"]).json();
    assert!(doc.get("policy_notes").is_none(), "{doc}");
}

#[test]
fn a_key_nobody_knows_a_retired_one_and_a_word_outside_its_range_are_each_named_by_doctor() {
    let fx = Fx::new();
    let file = fx.root.join("factory/policy.toml");
    let t = std::fs::read_to_string(&file).unwrap();
    let t = t
        .replace("[exec]", "[exec]\nno_such_key = 1\ncompile_cache = \"\"")
        .replace("sync = \"auto\"", "sync = \"sometimes\"");
    std::fs::write(&file, t).unwrap();
    let o = fx.bf(&["doctor"]);
    for named in ["exec.no_such_key", "exec.compile_cache", "repo.sync is sometimes"] {
        assert!(o.all().contains(named), "{named}: {}", o.all());
    }
}
