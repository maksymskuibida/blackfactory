//! Two intents that write the note of the main branch for different repositories lose nothing.

use crate::common;
use common::*;

#[test]
fn branches_intents_two_intents_writing_the_note_for_different_repositories_lose_nothing() {
    let w = TwoIntents::new();
    let a = w.project("default", "alpha");
    let b = w.project("default", "beta");
    let entry = |c: &str| bf::events::RepoHead {
        branch: Some("main".into()),
        commit: Some(c.into()),
        by: None,
    };
    let write = |p: &bf::store::Project, repo: &str| {
        for i in 0..25 {
            let mut before = std::collections::BTreeMap::new();
            before.insert(repo.to_string(), entry("0"));
            let mut after = std::collections::BTreeMap::new();
            after.insert(repo.to_string(), entry(&format!("c{i}")));
            bf::events::write_note(p, &before, &after, Some(p.intent().to_string())).unwrap();
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| write(&a, "one"));
        s.spawn(|| write(&b, "two"));
    });
    let note = bf::events::read_note(&a);
    assert_eq!(note["one"].commit.as_deref(), Some("c24"));
    assert_eq!(note["two"].commit.as_deref(), Some("c24"));
}
