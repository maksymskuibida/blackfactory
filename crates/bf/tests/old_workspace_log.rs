//! A workspace log that the engine of before wrote is still read: a log with every kind of event it had gives the
//! spaces, the intents and the accepted files it gave then, and the events of what is gone change nothing.

use crate::common;
use bf::events::Place;
use common::*;
use serde_json::{json, Value};

fn put(p: &bf::store::Project, rows: Vec<(&str, Value)>) {
    let items = rows.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    bf::context::record::append_many_at(p, Place::Workspace, items).unwrap();
}

#[test]
fn a_workspace_log_with_every_old_kind_is_read_and_goes_on() {
    let fx = Fx::new();
    let p = fx.project();
    let file = |h: &str| json!({"rules.md": h});
    put(
        &p,
        vec![
            ("space.created", json!({"space": "team", "hashes": file("a1")})),
            ("intent.created", json!({"space": "team", "intent": "alpha", "log": "workspace"})),
            ("intent.created", json!({"space": "team", "intent": "beta"})),
            ("intent.archived", json!({"space": "team", "intent": "alpha"})),
            ("intent.unarchived", json!({"space": "team", "intent": "alpha"})),
            ("intent.archived", json!({"space": "team", "intent": "beta"})),
            ("intent.current.set", json!({"space": "team", "intent": "alpha", "message": 1, "log": "workspace"})),
            ("session.switched", json!({"space": "team", "intent": "alpha", "session": "s1"})),
            ("intent.moved", json!({"space": "default", "intent": "first"})),
            ("rule.accepted", json!({"space": "team", "id": "R-1", "hashes": file("a2")})),
            ("rule.retired", json!({"space": "team", "id": "R-1", "hashes": file("a3")})),
            ("space.edit.listed", json!({"space": "team", "change": "c1", "paths": ["rules.md"]})),
            ("space.edit.dropped", json!({"space": "team"})),
            ("space.edit.listed", json!({"space": "team", "change": "c2", "paths": ["rules.md"]})),
            ("space.edit.accepted", json!({"space": "team", "hashes": file("a4")})),
            ("space.edit.put_back", json!({"space": "team", "path": "rules.md"})),
            ("knowledge.asked", json!({"space": "team", "intent": "alpha", "repo": "code", "commit": "c0"})),
            ("knowledge.put", json!({"space": "team", "repo": "code", "commit": "c0", "hash": "h"})),
            ("knowledge.refreshed", json!({"space": "team", "repo": "code"})),
            ("repo.synced", json!({"space": "team", "intent": "alpha", "repo": "code", "from": "c0", "to": "c1"})),
            ("repo.sync.stopped", json!({"space": "team", "intent": "beta", "repo": "code", "why": "x"})),
            ("repo.sync.allowed", json!({"space": "team"})),
            ("space.created", json!({"space": "old"})),
            ("space.archived", json!({"space": "old"})),
            ("space.unarchived", json!({"space": "old"})),
            ("space.archived", json!({"space": "old"})),
            ("cost.recorded", json!({"n": 1})),
            ("no.such.kind", json!({"x": 1})),
        ],
    );
    let check = |st: &bf::state::workspace::WorkspaceState| {
        assert!(st.chain_ok, "{:?}", st.chain_error);
        assert!(!st.spaces["team"].archived && st.spaces["old"].archived);
        let of = |i: &str| &st.intents[&("team".to_string(), i.to_string())];
        assert!(!of("alpha").archived && of("beta").archived);
        assert!(st.waiting.is_empty(), "{:?}", st.waiting);
        assert_eq!(st.accepted["team"]["rules.md"], "a4");
        assert!(st.sync_allowed.contains("team"));
    };
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    check(&st);
    // The engine goes on in that log: a new space, a message of the human, and the same reading after it.
    let o = fx.human("go on");
    assert_eq!(o.code, 0, "{}", o.all());
    put(&p, vec![("space.created", json!({"space": "new"}))]);
    let st = bf::state::workspace::replay_workspace(&p).unwrap();
    check(&st);
    assert!(st.spaces.contains_key("new"));
    let reg = bf::intents::Registry::load(&p).unwrap();
    assert!(reg.intents.contains_key(&("team".into(), "alpha".into())));
    let o = fx.bf(&["intent", "list", "--all-spaces"]);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.stdout.contains("alpha"), "{}", o.all());
}
