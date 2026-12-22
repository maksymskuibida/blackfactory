//! U-9 (C-4, D-49, D-50, TH-9, TH-11, R-10): the sealed log of each intent and of the workspace, their
//! heads and locks, the name inside the seal and the one order of the locks.

mod common;
use common::*;
use serde_json::json;
use std::fs;

use bf::events::{self, Event, Place, Scope};
use bf::lock;
use bf::store::Project;

/// A workspace of today's kind with two more intents of the default space, `alpha` and `beta`, each
/// with a head from birth. The flat first intent stays where it is.
fn with_intents(names: &[&str]) -> (Fx, Vec<Project>) {
    let fx = Fx::new();
    let mut out = Vec::new();
    for n in names {
        fs::create_dir_all(
            fx.root
                .join("factory/spaces/default/intents")
                .join(n)
                .join("records"),
        )
        .unwrap();
        let mut p = Project::discover_in(&fx.root, "default", n).unwrap();
        p.state_base = Some(fx.state_base.clone());
        events::create_head(&p).unwrap();
        out.push(p);
    }
    (fx, out)
}

fn intent_scope(n: &str) -> Scope {
    Scope::Intent {
        space: "default".into(),
        intent: n.into(),
    }
}

fn say(p: &Project, n: &str, what: u64) {
    events::append_to(
        p,
        &intent_scope(n),
        Event::new("cost.recorded", json!({"n": what})),
    )
    .unwrap();
}

#[test]
fn intent_logs_each_intent_holds_only_its_own_events() {
    let (_fx, ps) = with_intents(&["alpha", "beta"]);
    say(&ps[0], "alpha", 1);
    say(&ps[0], "alpha", 2);
    say(&ps[1], "beta", 3);
    let a = events::load_log(&ps[0]).unwrap();
    let b = events::load_log(&ps[1]).unwrap();
    assert!(a.chain_ok && a.head_error.is_none(), "{:?}", a.chain_error);
    assert!(b.chain_ok && b.head_error.is_none(), "{:?}", b.chain_error);
    assert_eq!(a.events.len(), 2);
    assert_eq!(b.events.len(), 1);
    assert!(a.events.iter().all(|e| e["_in"] == "default/alpha"));
    assert!(b.events.iter().all(|e| e["_in"] == "default/beta"));
    // The first intent's log is not touched.
    let flat = events::load_log(&Project::discover(&ps[0].root).unwrap()).unwrap();
    assert!(flat.events.iter().all(|e| e.get("_in").is_none()));
}

#[test]
fn intent_logs_an_intent_head_is_written_at_creation_with_a_count_of_zero() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let h = events::read_head(&ps[0]).unwrap();
    assert_eq!(h.count, 0);
    assert!(h.last_hash.is_empty());
    say(&ps[0], "alpha", 1);
    assert_eq!(events::read_head(&ps[0]).unwrap().count, 1);
}

#[test]
fn intent_logs_no_limit_on_the_number_of_intents() {
    let names: Vec<String> = (0..25).map(|i| format!("intent-{i}")).collect();
    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let (_fx, ps) = with_intents(&refs);
    for (p, n) in ps.iter().zip(&names) {
        say(p, n, 1);
    }
    for p in &ps {
        let l = events::load_log(p).unwrap();
        assert!(l.chain_ok && l.head_error.is_none());
        assert_eq!(l.events.len(), 1);
    }
}

#[test]
fn intent_logs_a_log_copied_into_another_intent_is_refused_with_its_place_named() {
    let (_fx, ps) = with_intents(&["alpha", "beta"]);
    say(&ps[0], "alpha", 1);
    say(&ps[0], "alpha", 2);
    // With the head copied too.
    fs::create_dir_all(ps[1].log_path().parent().unwrap()).unwrap();
    fs::copy(ps[0].log_path(), ps[1].log_path()).unwrap();
    fs::copy(ps[0].head_path(), ps[1].head_path()).unwrap();
    let l = events::load_log(&ps[1]).unwrap();
    assert!(!l.chain_ok);
    let e = l.chain_error.unwrap();
    assert!(
        e.contains("default/beta") && e.contains("default/alpha"),
        "{e}"
    );
    // Without a head.
    fs::remove_file(ps[1].head_path()).unwrap();
    let l = events::load_log(&ps[1]).unwrap();
    assert!(l.head_error.is_some());
    assert!(events::require_chain(&ps[1]).is_err());
}

#[test]
fn intent_logs_an_unnamed_line_verifies_only_in_the_flat_place() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let flat = Project::discover(&ps[0].root).unwrap();
    let mut flat = flat;
    flat.state_base = ps[0].state_base.clone();
    events::append(&flat, "note.x", json!({})).unwrap();
    let l = events::load_log(&flat).unwrap();
    assert!(l.chain_ok && l.head_error.is_none(), "{:?}", l.chain_error);
    // The same unnamed log put in an intent's place is refused.
    fs::create_dir_all(ps[0].log_path().parent().unwrap()).unwrap();
    fs::copy(flat.log_path(), ps[0].log_path()).unwrap();
    let h = events::read_head(&flat).unwrap();
    events::write_head(&ps[0], &h).unwrap();
    let l = events::load_log(&ps[0]).unwrap();
    assert!(!l.chain_ok);
    let e = l.chain_error.unwrap();
    assert!(
        e.contains("belongs to \"\"") && e.contains("not to default/alpha"),
        "{e}"
    );
    // A named line sealed so that it chains at the end of the flat log is refused for its name.
    let text = fs::read_to_string(flat.log_path()).unwrap();
    let last: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    let key = flat.read_key().unwrap();
    let prev = last["h"].as_str().unwrap().to_string();
    let mut m = serde_json::Map::new();
    m.insert("seq".into(), json!(last["seq"].as_u64().unwrap() + 1));
    m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
    m.insert("kind".into(), json!("note.x"));
    m.insert("prev".into(), json!(prev));
    m.insert("_in".into(), json!("default/alpha"));
    let h = events::event_hash(&key, &prev, &m);
    m.insert("h".into(), json!(h));
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open(flat.log_path())
        .unwrap();
    use std::io::Write;
    writeln!(f, "{}", serde_json::Value::Object(m)).unwrap();
    let l = events::load_log(&flat).unwrap();
    assert!(!l.chain_ok);
    let e = l.chain_error.unwrap();
    assert!(
        e.contains("belongs to \"default/alpha\"")
            && e.contains(&format!("line {}", last["seq"].as_u64().unwrap() + 1)),
        "{e}"
    );
}

#[test]
fn intent_logs_caller_data_with_a_name_key_never_breaks_the_flat_log() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let mut flat = Project::discover(&ps[0].root).unwrap();
    flat.state_base = ps[0].state_base.clone();
    events::append(&flat, "note.x", json!({"_in": "default/alpha"})).unwrap();
    let l = events::load_log(&flat).unwrap();
    assert!(l.chain_ok && l.head_error.is_none(), "{:?}", l.chain_error);
    assert!(l.events.iter().all(|e| e.get("_in").is_none()));
}

#[test]
fn intent_logs_a_shared_hold_is_not_handed_back_as_an_exclusive_one() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let shared = lock::raw::intent_log_shared(&ps[0], "read").unwrap();
    // Nothing to hold when no lock file exists yet; make the file exist and take it again.
    drop(shared);
    drop(lock::intent_log(&ps[0], "write").unwrap());
    let shared = lock::raw::intent_log_shared(&ps[0], "read").unwrap();
    assert!(lock::intent_log(&ps[0], "write").is_err());
    drop(shared);
    assert!(lock::intent_log(&ps[0], "write").is_ok());
}

#[test]
fn intent_logs_the_workspace_log_is_its_own_chain_with_its_own_head() {
    let (_fx, ps) = with_intents(&["alpha"]);
    assert_eq!(events::workspace_count(&ps[0]).unwrap(), 0);
    assert!(!ps[0].workspace_log_path().exists());
    events::append_to(
        &ps[0],
        &Scope::Workspace,
        Event::new("space.created", json!({"space": "docs"})),
    )
    .unwrap();
    events::append_to(
        &ps[0],
        &Scope::Workspace,
        Event::new("intent.created", json!({"space": "docs", "intent": "one"})),
    )
    .unwrap();
    assert_eq!(events::workspace_count(&ps[0]).unwrap(), 2);
    let w = events::load_workspace_log(&ps[0]).unwrap();
    assert!(w.chain_ok && w.head_error.is_none());
    assert!(w.events.iter().all(|e| e["_in"] == "workspace"));
    assert!(ps[0].workspace_head_path().is_file());
    // The intent's log did not move.
    assert_eq!(events::load_log(&ps[0]).unwrap().events.len(), 0);
    // The workspace log put in an intent's place is refused.
    fs::create_dir_all(ps[0].log_path().parent().unwrap()).unwrap();
    fs::copy(ps[0].workspace_log_path(), ps[0].log_path()).unwrap();
    assert!(!events::load_log(&ps[0]).unwrap().chain_ok);
}

#[test]
fn intent_logs_a_workspace_log_that_is_shorter_than_its_head_is_refused() {
    let (_fx, ps) = with_intents(&["alpha"]);
    for i in 0..3 {
        events::append_to(
            &ps[0],
            &Scope::Workspace,
            Event::new("space.created", json!({"space": format!("s{i}")})),
        )
        .unwrap();
    }
    let text = fs::read_to_string(ps[0].workspace_log_path()).unwrap();
    let first: String = text.lines().take(1).map(|l| format!("{l}\n")).collect();
    fs::write(ps[0].workspace_log_path(), first).unwrap();
    let w = events::load_workspace_log(&ps[0]).unwrap();
    assert!(w.head_error.is_some());
}

#[test]
fn intent_logs_the_workspace_log_replays_the_state_of_the_spaces() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let w = |k: &str, d: serde_json::Value| {
        events::append_to(&ps[0], &Scope::Workspace, Event::new(k, d)).unwrap();
    };
    w("space.created", json!({"space": "docs"}));
    w(
        "space.edit.listed",
        json!({"space": "docs", "change": "c1", "paths": ["a.md"]}),
    );
    let st = events::replay_workspace(&ps[0]).unwrap();
    assert_eq!(st.waiting["docs"].paths, vec!["a.md".to_string()]);
    w(
        "space.edit.accepted",
        json!({"space": "docs", "change": "c1", "turn": 4, "hashes": {"a.md": "h1"}}),
    );
    w(
        "space.edit.put_back",
        json!({"space": "docs", "path": "b.md"}),
    );
    w("space.archived", json!({"space": "docs"}));
    let st = events::replay_workspace(&ps[0]).unwrap();
    assert!(st.waiting.is_empty());
    assert_eq!(st.accepted["docs"]["a.md"], "h1");
    assert_eq!(st.put_back, vec![("docs".to_string(), "b.md".to_string())]);
    assert!(st.spaces["docs"].archived);
    assert!(st.chain_ok);
}

#[test]
fn intent_logs_the_old_project_log_still_verifies_in_place() {
    let fx = Fx::new();
    let p = fx.project();
    let l = events::load_log(&p).unwrap();
    assert!(l.chain_ok && l.head_error.is_none());
    assert!(!p.workspace_log_path().exists());
    let o = fx.bf(&["log", "--verify", "--all"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn intent_logs_the_log_of_all_verifies_every_intent_and_the_workspace() {
    let (fx, ps) = with_intents(&["alpha", "beta"]);
    say(&ps[0], "alpha", 1);
    events::append_to(
        &ps[0],
        &Scope::Workspace,
        Event::new("space.created", json!({"space": "docs"})),
    )
    .unwrap();
    let o = fx.bf(&["log", "--verify", "--all", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.items();
    let places: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["place"].as_str().unwrap())
        .collect();
    assert!(
        places.contains(&"default/alpha")
            && places.contains(&"default/beta")
            && places.contains(&"workspace")
    );
    // A copied log in beta breaks only beta.
    fs::create_dir_all(ps[1].log_path().parent().unwrap()).unwrap();
    fs::copy(ps[0].log_path(), ps[1].log_path()).unwrap();
    fs::copy(ps[0].head_path(), ps[1].head_path()).unwrap();
    let o = fx.bf(&["log", "--verify", "--all", "--json"]);
    assert_ne!(o.code, 0);
    let v = o.items();
    for r in v.as_array().unwrap() {
        let bad = r["place"] == "default/beta";
        assert_eq!(r["chain_ok"], !bad, "{r}");
    }
}

// ---- locks ----

#[test]
fn intent_logs_a_lock_file_holds_its_holder_while_held_and_nothing_after() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let path = ps[0].workspace_lock_path("locks/workspace.lock");
    {
        let _g = lock::workspace(&ps[0], "test").unwrap();
        let h = lock::read_holder(&path).unwrap();
        assert_eq!(h.pid, std::process::id());
        assert_eq!(h.space, "default");
        assert_eq!(h.intent, "alpha");
        let held = lock::inspect(&path);
        assert!(held.held && held.engine_command);
        assert_eq!(held.holder.unwrap().pid, std::process::id());
    }
    assert!(lock::read_holder(&path).is_none());
    assert!(!lock::inspect(&path).held);
}

#[test]
fn intent_logs_a_lock_held_by_no_engine_command_is_given_so_and_refused_with_todays_text() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let path = ps[0].workspace_lock_path("locks/workspace.lock");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // A process that is no engine command: it takes the file lock and writes nothing.
    let foreign = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .unwrap();
    foreign.lock().unwrap();
    std::env::set_var("BF_LOCK_WAIT_MS", "150");
    let r = std::thread::spawn({
        let p = ps[0].clone();
        move || lock::workspace(&p, "write the workspace log").err()
    })
    .join()
    .unwrap();
    let text = format!("{:?}", r.expect("refused"));
    assert!(text.contains("another engine command is running"), "{text}");
    assert!(!text.to_lowercase().contains("pid"), "{text}");
    let held = lock::held(&ps[0]);
    let w = held.iter().find(|h| h.path == path).unwrap();
    assert!(w.held && !w.engine_command && w.holder.is_none());
}

#[test]
fn intent_logs_the_locks_are_taken_only_in_the_one_order() {
    let (_fx, ps) = with_intents(&["alpha"]);
    {
        let _e = lock::engine(&ps[0], "x").unwrap();
        let _r = lock::repo(&ps[0], "code", "x").unwrap();
        let _w = lock::workspace(&ps[0], "x").unwrap();
        let _l = lock::intent_log(&ps[0], "x").unwrap();
        // The same lock again is the same hold.
        let _l2 = lock::intent_log(&ps[0], "x").unwrap();
    }
    let _l = lock::intent_log(&ps[0], "x").unwrap();
    let w = lock::workspace(&ps[0], "x");
    assert!(w.is_err());
    let e = lock::engine(&ps[0], "x");
    assert!(e.is_err());
    // An append still goes through under the log lock held by this thread.
    say(&ps[0], "alpha", 1);
}

#[test]
fn intent_logs_the_repository_locks_lie_under_the_locks_folder() {
    let (_fx, ps) = with_intents(&["alpha"]);
    let g = lock::repo(&ps[0], "code", "x").unwrap();
    let path = ps[0].repo_lock_path("code");
    assert!(
        path.starts_with(ps[0].workspace_lock_path("locks")),
        "{path:?}"
    );
    assert!(lock::inspect(&path).held);
    drop(g);
}

#[test]
fn intent_logs_an_intents_locks_lie_in_its_own_folder_and_the_old_intent_keeps_the_old_files() {
    let (fx, ps) = with_intents(&["alpha"]);
    let _g = lock::engine(&ps[0], "x").unwrap();
    assert!(ps[0]
        .engine_lock_file("engine.lock")
        .starts_with(fx.root.join(".bf/intents/default/alpha")));
    let flat = Project::discover(&fx.root).unwrap();
    assert_eq!(
        flat.engine_lock_file("engine.lock"),
        fx.root.join(".bf/engine.lock")
    );
    assert_eq!(
        flat.engine_lock_file("log.lock"),
        fx.root.join(".bf/log.lock")
    );
    // Two intents' engine locks do not stop each other.
    let _h = lock::engine(
        &{
            let mut q = Project::discover_in(&fx.root, "default", "alpha").unwrap();
            q.state_base = ps[0].state_base.clone();
            q
        },
        "x",
    );
    let _f = lock::engine(&flat, "x").unwrap();
}

#[test]
fn intent_logs_the_place_of_a_place_is_named_in_its_seal_name() {
    let (_fx, ps) = with_intents(&["alpha"]);
    assert_eq!(Place::Intent.seal_name(&ps[0]).unwrap(), "default/alpha");
    assert_eq!(Place::Workspace.seal_name(&ps[0]).unwrap(), "workspace");
    let flat = Project::discover(&ps[0].root).unwrap();
    assert!(Place::Intent.seal_name(&flat).is_none());
}

#[test]
fn intent_logs_a_line_changed_after_it_was_sealed_breaks_the_chain() {
    let (_fx, ps) = with_intents(&["alpha"]);
    say(&ps[0], "alpha", 1);
    say(&ps[0], "alpha", 2);
    assert!(events::load_log(&ps[0]).unwrap().chain_ok);
    let text = fs::read_to_string(ps[0].log_path()).unwrap();
    let first = text.lines().next().unwrap();
    assert!(first.contains("\"n\":1"), "{first}");
    // A field changed, the hash left as it was.
    fs::write(ps[0].log_path(), text.replacen("\"n\":1", "\"n\":9", 1)).unwrap();
    assert!(!events::load_log(&ps[0]).unwrap().chain_ok);
    // The hash changed, the rest left as it was.
    let h = first
        .split("\"h\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let flipped = if h.starts_with('0') { "1" } else { "0" };
    let bad = text.replacen(h, &format!("{flipped}{}", &h[1..]), 1);
    fs::write(ps[0].log_path(), bad).unwrap();
    assert!(!events::load_log(&ps[0]).unwrap().chain_ok);
}
