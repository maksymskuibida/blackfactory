//! U-204 (C-48, D-244): the holds the log's own code takes, moved into `lock::raw`, keep their rank,
//! their wait and their holder note.

mod common;
use common::*;
use std::fs;

use bf::lock::{self, raw};
use bf::store::Project;

fn fixture() -> (Fx, Project) {
    let fx = Fx::new();
    fs::create_dir_all(
        fx.root
            .join("factory/spaces/default/intents/alpha/records"),
    )
    .unwrap();
    let mut p = Project::discover_in(&fx.root, "default", "alpha").unwrap();
    p.state_base = Some(fx.state_base.clone());
    bf::events::create_head(&p).unwrap();
    (fx, p)
}

#[test]
fn lock_raw_the_holds_keep_the_one_order() {
    let (_fx, p) = fixture();
    {
        let _e = lock::engine(&p, "x").unwrap();
        let _r = raw::repo(&p, "code", "x").unwrap();
        let _w = raw::workspace(&p, "x").unwrap();
        let _l = raw::intent_log(&p, "x").unwrap();
        // The same lock again is the same hold.
        let _l2 = raw::intent_log(&p, "x").unwrap();
        let _l3 = raw::intent_log_shared(&p, "x").unwrap();
    }
    let _l = raw::intent_log(&p, "x").unwrap();
    assert!(raw::workspace(&p, "x").is_err());
    assert!(raw::workspace_shared(&p, "x").is_err());
    assert!(raw::repo(&p, "code", "x").is_err());
    assert!(lock::engine(&p, "x").is_err());
}

#[test]
fn lock_raw_a_shared_hold_is_not_raised_to_an_exclusive_one() {
    let (_fx, p) = fixture();
    drop(raw::intent_log(&p, "write").unwrap());
    let shared = raw::intent_log_shared(&p, "read").unwrap();
    assert!(raw::intent_log(&p, "write").is_err());
    drop(shared);
    assert!(raw::intent_log(&p, "write").is_ok());
    drop(raw::workspace(&p, "write").unwrap());
    let shared = raw::workspace_shared(&p, "read").unwrap();
    assert!(raw::workspace(&p, "write").is_err());
    drop(shared);
    assert!(raw::workspace(&p, "write").is_ok());
}

#[test]
fn lock_raw_the_holds_share_the_file_of_the_base_locks() {
    let (_fx, p) = fixture();
    // A raw hold and a base hold of the same lock are one lock: the base one is the same hold again.
    let a = raw::intent_log(&p, "x").unwrap();
    let b = lock::intent_log(&p, "x").unwrap();
    drop(b);
    drop(a);
    let w = raw::workspace(&p, "x").unwrap();
    let w2 = lock::workspace(&p, "x").unwrap();
    drop(w2);
    drop(w);
    let r = raw::repo(&p, "code", "x").unwrap();
    assert!(lock::inspect(&p.repo_lock_path("code")).held);
    drop(r);
    assert!(!lock::inspect(&p.repo_lock_path("code")).held);
}

#[test]
fn lock_raw_an_exclusive_hold_writes_the_holder_and_a_shared_one_does_not() {
    let (_fx, p) = fixture();
    let ws = p.workspace_lock_path("locks/workspace.lock");
    let log = p.engine_lock_file("log.lock");
    let note = p.workspace_lock_path("locks/main-note.lock");
    let g1 = raw::workspace(&p, "x").unwrap();
    let g2 = raw::intent_log(&p, "x").unwrap();
    for path in [&ws, &log] {
        let h = lock::inspect(path);
        assert!(h.held && h.engine_command, "{path:?}");
        assert_eq!(h.holder.unwrap().pid, std::process::id());
    }
    drop(g2);
    drop(g1);
    assert!(lock::inspect(&ws).holder.is_none());
    {
        let _n = raw::main_note_file(&p, "x").unwrap();
        let h = lock::inspect(&note);
        // The leaf of the note writes no holder, as before the move.
        assert!(h.held && h.holder.is_none());
    }
    assert!(!lock::inspect(&note).held);
    // A shared hold leaves no holder.
    let _s = raw::workspace_shared(&p, "x").unwrap();
    let _t = raw::intent_log_shared(&p, "x").unwrap();
    assert!(lock::inspect(&ws).holder.is_none());
    assert!(lock::inspect(&log).holder.is_none());
}

#[test]
fn lock_raw_a_hold_waits_and_is_refused_when_the_time_passes() {
    let (_fx, p) = fixture();
    let path = p.workspace_lock_path("locks/workspace.lock");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let foreign = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .unwrap();
    foreign.lock().unwrap();
    std::env::set_var("BF_LOCK_WAIT_MS", "150");
    for shared in [false, true] {
        let r = std::thread::spawn({
            let p = p.clone();
            move || {
                if shared {
                    raw::workspace_shared(&p, "read the workspace log").err()
                } else {
                    raw::workspace(&p, "write the workspace log").err()
                }
            }
        })
        .join()
        .unwrap();
        let text = format!("{:?}", r.expect("refused"));
        assert!(text.contains("another engine command is running"), "{text}");
    }
}
