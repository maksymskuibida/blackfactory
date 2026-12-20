//! U-213 (C-49, D-244): the deciding locks take the context, renew it within the lock order and return a
//! guard typed by its rank; the repository locks and the inner leaves only borrow it. The order refuses a
//! lower rank, a held lock is taken again as the same hold, each guard renews and parses only the new
//! events, a bare leaf offers no ask, and `rotation` is let go when its holder dies.

mod common;
use bf::events::{self, Place};
use bf::loadstats::{get_at, Kind};
use bf::lock::guards;
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::json;
use std::marker::PhantomData;

fn setup() -> (Fx, Project) {
    let fx = Fx::tiny_project();
    let p = fx.project();
    (fx, p)
}

fn cost(p: &Project, place: Place, n: usize) {
    let items = (0..n)
        .map(|i| ("cost.recorded".to_string(), json!({"n": i})))
        .collect();
    events::append_many_at(p, place, items).unwrap();
}

/// The refusal is the `lock.order` refusal naming the rank taken and the rank held, not any error.
fn refused_as_order(r: bf::refusal::R<impl Sized>, taken: &str, held: &str) -> bool {
    match r {
        Ok(_) => false,
        Err(bf::refusal::Fail::Refused(r)) => {
            r.refused == bf::strings::t("lock.order.refused", &[("taken", taken), ("held", held)])
                && r.because == bf::strings::t("lock.order.because", &[])
        }
        Err(_) => false,
    }
}

#[test]
fn a_lower_rank_is_refused_and_a_held_lock_is_taken_again_as_the_same_hold() {
    let (_fx, p) = setup();
    let mut a = Cx::new(&p);
    let mut b = Cx::new(&p);
    {
        let mut log = guards::intent_log(&mut a, "x").unwrap();
        // The intent's log lock outranks the workspace and engine locks, so neither is taken after it.
        assert!(refused_as_order(
            guards::workspace(&mut b, "x"),
            "Workspace",
            "Log"
        ));
        assert!(refused_as_order(
            guards::engine(&mut b, "x"),
            "Engine",
            "Log"
        ));
        // Through the guard, the log lock again is the same hold.
        assert!(log.intent_log("x").is_ok());
    }
    {
        let mut eng = guards::engine(&mut a, "x").unwrap();
        {
            let mut ws = eng.workspace("x").unwrap();
            // A deciding lock taken inside another is taken through the outer guard, which renews again.
            assert!(ws.workspace("x").is_ok());
            assert!(ws.intent_log("x").is_ok());
        }
        assert!(eng.intent_log("x").is_ok());
        // The held engine lock taken again by another context is the same hold.
        assert!(guards::engine(&mut b, "x").is_ok());
    }
    // Both were let go with their guards.
    assert!(guards::workspace(&mut a, "x").is_ok());
    assert!(guards::engine(&mut b, "x").is_ok());
}

#[test]
fn a_step_lock_ranks_before_the_engine_lock_and_a_second_step_lock_is_refused() {
    let (_fx, p) = setup();
    let mut a = Cx::new(&p);
    let mut b = Cx::new(&p);
    let mut step = guards::rotation(&mut a, Place::Intent, "x").unwrap();
    assert!(step.workspace("x").is_ok());
    assert!(step.intent_log("x").is_ok());
    assert!(step.repo("code", "x").is_ok());
    // The same step lock again is the same hold; one of another name is refused.
    assert!(guards::rotation(&mut b, Place::Intent, "x").is_ok());
    // The refusal names the step lock held, not the highest rank held after it.
    assert!(step.workspace("x").is_ok());
    let ws_held = step.intent_log("x").unwrap();
    assert!(refused_as_order(
        guards::rotation(&mut b, Place::Workspace, "x"),
        "Step",
        "Step"
    ));
    drop(ws_held);
    assert!(refused_as_order(
        guards::unit_report(&mut b, "U-1"),
        "Step",
        "Step"
    ));
    assert!(refused_as_order(
        guards::turn(&mut b, "K-1"),
        "Step",
        "Step"
    ));
    // The engine lock ranks after it.
    assert!(step.workspace("x").is_ok());
    drop(step);
    let _eng = guards::engine(&mut a, "x").unwrap();
    // And a step lock is refused after the engine lock.
    assert!(refused_as_order(
        guards::unit_report(&mut b, "U-1"),
        "Step",
        "Engine"
    ));
}

#[test]
fn the_turn_takes_with_no_wait_and_is_none_while_another_holds_it() {
    let (_fx, p) = setup();
    let mut a = Cx::new(&p);
    let held = bf::lock::turn(&p, "K-1").unwrap().unwrap();
    assert!(guards::turn(&mut a, "K-1").unwrap().is_none());
    drop(held);
    let g = guards::turn(&mut a, "K-1").unwrap();
    assert!(g.is_some());
    assert!(bf::lock::turn_open(&p, "K-1"));
    drop(g);
    assert!(!bf::lock::turn_open(&p, "K-1"));
}

/// The loads the intent's cells see.
fn counts() -> Vec<u64> {
    vec![
        get_at(Kind::LogWholeReads, Place::Intent),
        get_at(Kind::LogEventsAfterHead, Place::Intent),
        get_at(Kind::LogWholeReads, Place::Workspace),
    ]
}

/// Another process's events, then a guard of each kind: it parses only the new ones, none whole. The
/// same guard taken again with nothing written meanwhile reads and writes nothing.
fn renews(take: impl Fn(&mut Cx)) {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    cost(&p, Place::Intent, 3);
    let before = counts();
    take(&mut cx);
    let after = counts();
    assert_eq!(after[0], before[0], "no whole read");
    assert_eq!(after[1] - before[1], 3, "only the new events");
    let steady = counts();
    take(&mut cx);
    assert_eq!(counts(), steady);
}

#[test]
fn the_engine_guard_renews_and_parses_only_the_new_events() {
    renews(|cx| {
        assert!(guards::engine(cx, "x").is_ok());
    });
}

#[test]
fn the_workspace_guard_renews_and_parses_only_the_new_events() {
    renews(|cx| {
        assert!(guards::workspace(cx, "x").is_ok());
    });
}

#[test]
fn the_log_guard_renews_and_parses_only_the_new_events() {
    renews(|cx| {
        assert!(guards::intent_log(cx, "x").is_ok());
    });
}

#[test]
fn the_step_guards_renew_and_parse_only_the_new_events() {
    renews(|cx| {
        assert!(guards::rotation(cx, Place::Intent, "x").is_ok());
    });
    renews(|cx| {
        assert!(guards::unit_report(cx, "U-1").is_ok());
    });
    renews(|cx| {
        assert!(guards::turn(cx, "K-1").unwrap().is_some());
    });
}

#[test]
fn a_guard_taken_through_an_outer_guard_renews_again() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    let mut eng = guards::engine(&mut cx, "x").unwrap();
    cost(&p, Place::Intent, 2);
    let before = counts();
    let mut inner = eng.workspace("x").unwrap();
    assert_eq!(counts()[1] - before[1], 2, "the inner take sees the events");
    drop(inner.intent_log("x").unwrap());
    let _ = &mut inner;
}

#[test]
fn the_log_guard_reads_no_workspace_log_and_the_workspace_guard_does() {
    let (_fx, p) = setup();
    // A fresh context, its workspace cell empty: the log guard fills it before its lock is taken, so
    // nothing asked under the log lock reads the workspace log.
    let mut cx = Cx::new(&p);
    let mut log = guards::intent_log(&mut cx, "x").unwrap();
    let held = counts();
    assert!(log.state().is_ok());
    assert!(log.plan().is_ok());
    assert_eq!(counts()[2], held[2], "no workspace read under the log lock");
    drop(log);
    cost(&p, Place::Workspace, 2);
    let before = counts();
    drop(guards::intent_log(&mut cx, "x").unwrap());
    assert_eq!(counts()[2], before[2], "the order allows no read of it");
    let mut ws = guards::workspace(&mut cx, "x").unwrap();
    assert!(ws.workspace_state().is_ok());
    drop(ws);
    let mut other = Cx::new(&p);
    let mut eng = guards::engine(&mut other, "x").unwrap();
    let want = events::replay_workspace(&p).unwrap();
    assert_eq!(
        format!("{:?}", eng.workspace_state().unwrap()),
        format!("{want:?}")
    );
}

#[test]
fn a_fresh_context_under_a_held_log_lock_is_refused_not_read_with_no_lock() {
    let (_fx, p) = setup();
    let mut a = Cx::new(&p);
    let mut b = Cx::new(&p);
    let _log = guards::intent_log(&mut a, "x").unwrap();
    let before = counts();
    // The order refuses the shared workspace hold the fill needs; the read is not run with no lock.
    assert!(refused_as_order(
        guards::intent_log(&mut b, "x"),
        "Workspace",
        "Log"
    ));
    assert_eq!(counts(), before);
}

#[test]
fn the_step_guards_take_the_engine_lock_inside_and_renew_again() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    cx.state().unwrap();
    {
        let mut step = guards::rotation(&mut cx, Place::Intent, "x").unwrap();
        cost(&p, Place::Intent, 2);
        let before = counts();
        let mut eng = step.engine("x").unwrap();
        assert_eq!(counts()[0], before[0], "no whole read");
        assert_eq!(
            counts()[1] - before[1],
            2,
            "the engine take sees the events"
        );
        assert!(eng.state().is_ok());
        let steady = counts();
        drop(eng);
        drop(step.engine("again").unwrap());
        assert_eq!(counts(), steady);
    }
    {
        let mut step = guards::turn(&mut cx, "K-1").unwrap().unwrap();
        cost(&p, Place::Intent, 3);
        let before = counts();
        let mut eng = step.engine("x").unwrap();
        assert_eq!(counts()[0], before[0], "no whole read");
        assert_eq!(
            counts()[1] - before[1],
            3,
            "the engine take sees the events"
        );
        // The engine guard takes the deciding locks after it, as under any engine guard.
        assert!(eng.workspace("x").is_ok());
        assert!(eng.intent_log("x").is_ok());
    }
    let mut step = guards::unit_report(&mut cx, "U-1").unwrap();
    assert!(step.engine("x").is_ok());
}

// A bare leaf or repository lock offers no ask: the probe finds the marker of the asks only where a
// guard has them.
struct Probe<T>(PhantomData<T>);
trait Fallback {
    fn asks(&self) -> bool {
        false
    }
}
impl<T> Fallback for Probe<T> {}
impl<T: guards::OffersAsk> Probe<T> {
    fn asks(&self) -> bool {
        true
    }
}

#[test]
fn a_bare_leaf_offers_no_ask_and_a_leaf_through_a_guard_offers_its_guards() {
    let (_fx, p) = setup();
    let mut cx = Cx::new(&p);
    // The compiler enforces it: `Held` has no `state`, `plan` or `registry` method, so `held.state()`
    // does not compile. Here the leaf holds its lock and the context is borrowed by it.
    {
        let held = guards::tokens(&mut cx).unwrap();
        let _ = &held;
    }
    {
        let mut held = guards::repo(&mut cx, "code", "x").unwrap();
        // A deciding lock inside a bare repository lock goes through its `Held`.
        let mut ws = held.workspace("x").unwrap();
        assert!(ws.registry().is_ok());
    }
    {
        let mut eng = guards::engine(&mut cx, "x").unwrap();
        let mut leaf = eng.state_leaf("sessions.lock", "x").unwrap();
        // Through a deciding guard the leaf offers that guard's asks and takes of its own locks again.
        assert!(leaf.state().is_ok());
        assert!(leaf.registry().is_ok());
        // It takes again the engine lock the outer guard holds; the workspace and log locks, which the
        // outer guard does not hold, are not offered at all (the compile-fail doctests of `Held` and
        // `LeafIn` in lock/guards.rs prove the absence of those takes and of the asks of a bare leaf).
        assert!(leaf.engine("x").is_ok());
    }
    {
        let mut ws = guards::workspace(&mut cx, "x").unwrap();
        let mut log = ws.intent_log("x").unwrap();
        let mut leaf = log.state_leaf("sessions.lock", "x").unwrap();
        // The switch's shape: the leaf under the workspace and log guards takes those two holds again.
        assert!(leaf.registry().is_ok());
        assert!(leaf.workspace("x").is_ok());
        assert!(leaf.intent_log("x").is_ok());
    }
    {
        let mut log = guards::intent_log(&mut cx, "x").unwrap();
        let mut leaf = log.tokens().unwrap();
        // Under a bare log guard the leaf answers the intent's cells only.
        assert!(leaf.state().is_ok());
    }
    assert!(Probe::<guards::Locked<'static, guards::Engine>>(PhantomData).asks());
    assert!(Probe::<guards::Locked<'static, guards::Log>>(PhantomData).asks());
    assert!(Probe::<guards::HeldIn<'static, guards::Workspace>>(PhantomData).asks());
    assert!(!Probe::<guards::Held<'static>>(PhantomData).asks());
    assert!(!Probe::<guards::Held<'static, guards::RepoHold>>(PhantomData).asks());
}

/// The holder of the rotation lock in another process: it takes the lock, says so, and waits to be killed.
#[test]
fn lock_guards_rotation_holder_child() {
    let Ok(root) = std::env::var("BF_ROTATION_CHILD_ROOT") else {
        return;
    };
    let state = std::env::var("BF_ROTATION_CHILD_STATE").unwrap();
    let mut p = Project::discover(std::path::Path::new(&root)).unwrap();
    p.state_base = Some(state.into());
    let _lock = bf::lock::rotation(&p, Place::Intent, "child").unwrap();
    println!("ROTATION-HELD");
    std::thread::sleep(std::time::Duration::from_secs(120));
}

#[test]
fn the_rotation_lock_is_let_go_when_its_holder_dies() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let (fx, p) = setup();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "lock_guards::lock_guards_rotation_holder_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("BF_ROTATION_CHILD_ROOT", &fx.root)
        .env("BF_ROTATION_CHILD_STATE", &fx.state_base)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(out.read_line(&mut line).unwrap() > 0, "the child took it");
        if line.contains("ROTATION-HELD") {
            break;
        }
    }
    let path = Place::Intent.head_path(&p).with_file_name("rotate.lock");
    assert!(bf::lock::inspect(&path).held);
    std::env::set_var("BF_LOCK_WAIT_MS", "200");
    let mut cx = Cx::new(&p);
    assert!(
        guards::rotation(&mut cx, Place::Intent, "wait").is_err(),
        "a living holder is waited for and then refused"
    );
    child.kill().unwrap();
    child.wait().unwrap();
    std::env::set_var("BF_LOCK_WAIT_MS", "5000");
    assert!(!bf::lock::inspect(&path).held);
    let again = guards::rotation(&mut cx, Place::Intent, "after").unwrap();
    drop(again);
}
