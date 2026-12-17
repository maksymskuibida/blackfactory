//! U-148 (C-27, R-83 acceptance 6): the saved old projects, whose logs, receipts and records name
//! today's role names, replay and show as before with the kind table in place; every role name they
//! hold is a kind of the table, and the keys of their tokens give their kinds.

mod common;
use crate::old_project::OldProject;
use bf::roles::kinds;
use serde_json::Value;

const CASES: [&str; 3] = ["old_project", "old_project_flight", "old_project_fix"];

/// The fixture as a copy, with the working copy of a unit in flight given back.
fn open_case(name: &str) -> OldProject {
    let p = OldProject::copy_of(name);
    if name == "old_project_flight" {
        p.restore_working_copy("U-2", "bf/U-2", "src/bye.txt", "U-2 content\n");
    }
    p
}

/// Every field of `old` stands in `new` with the same value (a field `new` adds is no fault here).
fn holds(path: &str, old: &Value, new: &Value) {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                let at = format!("{path}.{k}");
                let w = b
                    .get(k)
                    .unwrap_or_else(|| panic!("the new output lacks the field `{at}`"));
                holds(&at, v, w);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "the list `{path}` has another length");
            for (v, w) in a.iter().zip(b) {
                holds(&format!("{path}[]"), v, w);
            }
        }
        _ => assert_eq!(old, new, "the field `{path}` has another value"),
    }
}

/// The unit map step stands first in `bf next` when no map page is recorded: both sides leave it out.
fn without_map_step(mut v: Value) -> Value {
    if let Some(ds) = v["directives"].as_array_mut() {
        ds.retain(|d| d["action"] != "publish-map");
    }
    v
}

/// Every `role` the log of the fixture names, and the subject of its event.
fn roles_in(v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(o) => {
            if let Some(r) = o.get("role").and_then(|r| r.as_str()) {
                let subject = ["unit", "checkpoint", "subject"]
                    .iter()
                    .find_map(|k| o.get(*k).and_then(|x| x.as_str()))
                    .unwrap_or("")
                    .to_string();
                out.push((r.to_string(), subject));
            }
            o.values().for_each(|x| roles_in(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| roles_in(x, out)),
        _ => {}
    }
}

#[test]
fn the_old_projects_replay_and_show_as_before() {
    for name in CASES {
        let p = open_case(name);
        let before = p.hashes();
        let o = p.run(&["log", "--verify"]);
        assert_eq!(o.code, 0, "{name}: {}", o.all());
        let stored = p.stored("log-verify.txt");
        assert!(o.stdout.contains(stored.trim()), "{name}: {}", o.all());
        for (args, file) in [
            (["status", "--json"], "status.json"),
            (["next", "--json"], "next.json"),
        ] {
            let o = p.run(&args);
            assert_eq!(o.code, 0, "{name} {args:?}: {}", o.all());
            let old: Value = serde_json::from_str(&p.stored(file)).unwrap();
            holds(
                "",
                &without_map_step(old),
                &without_map_step(o.json()),
            );
        }
        // The list of the roles, which now adds the kinds, reads the project and writes none of its files.
        let o = p.run(&["roles", "list", "--json"]);
        assert_eq!(o.code, 0, "{name}: {}", o.all());
        let v = o.json();
        assert_eq!(v["roles"].as_array().unwrap().len(), 11, "{name}");
        assert_eq!(v["kinds"].as_array().unwrap().len(), 17, "{name}");
        assert_eq!(before, p.hashes(), "{name}: reading changed a file");
    }
}

#[test]
fn every_role_name_of_the_old_logs_is_a_kind_and_its_token_key_gives_it() {
    let mut seen = 0;
    for name in CASES {
        let p = open_case(name);
        let log = std::fs::read_to_string(p.root.join("factory/log/events.jsonl")).unwrap();
        let mut found: Vec<(String, String)> = Vec::new();
        for line in log.lines() {
            roles_in(&serde_json::from_str(line).unwrap(), &mut found);
        }
        assert!(!found.is_empty(), "{name}: no role in the log");
        let mut pr = bf::store::Project::discover_in(&p.root, "default", "first").unwrap();
        pr.state_base = Some(p.state_base.clone());
        pr.reload_policy().unwrap();
        for (role, subject) in found {
            let kind = kinds::get(&role)
                .unwrap_or_else(|| panic!("{name}: the role {role} of the log is no kind"));
            if !subject.is_empty() {
                let key = format!("{subject}:{role}");
                let got = kinds::of_key(&pr, &key)
                    .unwrap_or_else(|| panic!("{name}: the key {key} gives no kind"));
                assert_eq!(got.kind.name, kind.name, "{key}");
                assert_eq!(got.brief, Some(format!("{subject}-{role}.md")), "{key}");
            }
            seen += 1;
        }
        // The old harness installed no `implementer.md`, so the project keeps the base's behaviour.
        assert!(!kinds::new_harness(&pr), "{name}");
    }
    assert!(seen > 0);
}
