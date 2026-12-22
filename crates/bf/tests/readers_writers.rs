//! Readers do not starve writers and no hook is killed: a reader holds a log's lock only while it reads
//! the bytes and the head, and checks them after; every `bf hook <event>` waits for its locks within a
//! part of its limit; the stop hook answers by a deadline however long `bf next` takes; and a human turn
//! renews the guard table only when the turn changed a row of it.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CMD: &str = "/factory:human-absent";

fn say(fx: &Fx, session: &str, text: &str) {
    let payload = json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

fn hook_env(fx: &Fx, event: &str, session: &str, env: &[(&str, &str)]) -> Out {
    let payload = json!({"session_id": session, "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_env(&fx.root, &["hook", event], &payload.to_string(), env);
    assert_eq!(o.code, 0, "a hook always exits 0: {}", o.all());
    o
}

/// Whether nothing holds the lock file at `path`: an exclusive hold taken and given back at once.
fn free(path: &PathBuf) -> bool {
    use std::os::unix::io::AsRawFd;
    let Ok(f) = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
    else {
        return false;
    };
    // SAFETY: the descriptor is open for the life of `f`.
    let got = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if got {
        // SAFETY: as above.
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
    }
    got
}

#[test]
fn a_reader_holds_no_lock_of_the_log_while_it_checks_it() {
    let fx = Fx::tiny_run();
    say(&fx, "s1", "A message in the log.");
    let p = fx.project();
    let root = p.root.clone();
    let seen: Arc<Mutex<Vec<(String, String, bool)>>> = Arc::default();
    let s = seen.clone();
    bf::events::probe::set(Some(Box::new(move |q, place| {
        if q.root != root {
            return;
        }
        let path = match place {
            bf::events::Place::Intent => q.engine_lock_file("log.lock"),
            bf::events::Place::Workspace => q.workspace_lock_path("locks/workspace.lock"),
        };
        let reader = std::thread::current().name().unwrap_or("").to_string();
        s.lock()
            .unwrap()
            .push((reader, format!("{place:?}"), free(&path)));
    })));
    // Each reader on a thread of its own, so none is answered from a log remembered by another.
    type Reader = Box<dyn Fn(&bf::store::Project) + Send + Sync>;
    let readers: Vec<(&str, Reader)> = vec![
        ("load", Box::new(|q| drop(bf::events::load_log(q).unwrap()))),
        ("replay", Box::new(|q| drop(bf::events::replay(q).unwrap()))),
        (
            "workspace",
            Box::new(|q| drop(bf::events::load_workspace_log(q).unwrap())),
        ),
        (
            "summary",
            Box::new(|q| drop(bf::summary::read(q, q.space(), q.intent()))),
        ),
        ("guard", Box::new(|q| q.write_guard().unwrap())),
    ];
    for (name, read) in readers {
        let q = p.clone();
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || read(&q))
            .unwrap()
            .join()
            .unwrap_or_else(|_| panic!("{name}"));
    }
    bf::events::probe::set(None);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|(_, pl, _)| pl == "Intent"), "{seen:?}");
    // The renewal of the guard table holds the workspace lock as a writer of the table, and reads the
    // registry of intents under it: only that read is left out here.
    assert!(
        seen.iter()
            .filter(|(r, pl, _)| !(r == "guard" && pl == "Workspace"))
            .all(|(_, _, free)| *free),
        "a check ran with the log's lock held: {seen:?}"
    );
}

/// `bf next` is held far past a deadline that is short for the test.
const LATE: [(&str, &str); 2] = [
    ("BF_TEST_STOP_DEADLINE_MS", "300"),
    ("BF_TEST_STOP_NEXT_DELAY_MS", "60000"),
];

/// The stop hook held past its deadline: its first answer and the answer of a second stop.
fn late_stop(fx: &Fx) -> (Out, Out) {
    say(fx, "s1", CMD);
    let first = hook_env(fx, "stop", "s1", &LATE);
    let second = hook_env(fx, "stop", "s1", &LATE);
    (first, second)
}

#[test]
fn a_stop_past_its_deadline_is_turned_back_once_with_no_step_named() {
    let fx = Fx::tiny_run();
    let (o, second) = late_stop(&fx);
    let v = o.json();
    assert_eq!(v["decision"], "block");
    let reason = v["reason"].as_str().unwrap();
    assert!(reason.contains("bf next"), "{reason}");
    assert!(!reason.contains("start-unit"), "no step is named: {reason}");
    assert_eq!(
        second.stdout.trim(),
        "",
        "a second stop at the same head passes"
    );
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn timing_a_stop_past_its_deadline_returns_before_next_ends() {
    let fx = Fx::tiny_run();
    say(&fx, "s1", CMD);
    let t = Instant::now();
    hook_env(&fx, "stop", "s1", &LATE);
    assert!(
        t.elapsed() < Duration::from_secs(30),
        "the hook did not wait for `bf next`"
    );
}

/// The rows of the guard table: its sections without the stamps of the log, which a renewal moves on, and
/// the rows of the sessions.
fn rows(fx: &Fx) -> Value {
    let v: Value =
        serde_json::from_str(&fs::read_to_string(fx.root.join(".bf/guard.json")).unwrap()).unwrap();
    let mut sections = v["sections"].clone();
    for s in sections.as_array_mut().into_iter().flatten() {
        let s = s.as_object_mut().unwrap();
        s.remove("count");
        s.remove("hash");
    }
    json!({"sections": sections, "sessions": v["sessions"], "intents": v["intents"]})
}

#[test]
fn a_human_turn_renews_the_guard_table_only_when_it_changes_a_row() {
    let fx = Fx::tiny_run();
    say(&fx, "s1", "A first message.");
    let table = fx.root.join(".bf/guard.json");
    let before = fs::read(&table).unwrap();
    // The flag is off: the turn changes no row and the table is left as it is.
    say(&fx, "s1", "A second message.");
    assert_eq!(fs::read(&table).unwrap(), before, "no renewal");
    let kept = rows(&fx);
    fx.project().write_guard().unwrap();
    assert_eq!(rows(&fx), kept, "the rows equal a renewal's");
    // The flag is on: a turn marks the session as returning, in the table at once.
    say(&fx, "s1", CMD);
    say(&fx, "s1", "I am back.");
    let v: Value = serde_json::from_slice(&fs::read(&table).unwrap()).unwrap();
    let returning = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["absent"]["returning"].as_array().cloned().unwrap_or_default())
        .collect::<Vec<_>>();
    assert!(returning.contains(&json!("s1")), "{v}");
}

#[test]
fn a_human_turn_reads_each_log_at_most_once() {
    let fx = Fx::tiny_run();
    say(&fx, "s1", "A first message.");
    let stats = fx.root.join("load-stats.json");
    let payload = json!({
        "session_id": "s1",
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": "A second message.",
    });
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload.to_string(),
        &[("BF_TEST_LOAD_STATS", stats.to_str().unwrap())],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let v: Value = serde_json::from_str(&fs::read_to_string(&stats).unwrap()).unwrap();
    // One read of the intent's log and at most one of the workspace's.
    assert!(v["reads"].as_u64().unwrap() <= 2, "{v}");
}

/// Append `n` well-formed, chained events of about `pad` bytes each straight to the log.
fn long_log(fx: &Fx, n: usize, pad: usize) {
    use serde_json::Map;
    let p = fx.project();
    let key = p.read_key().unwrap();
    let log = p.log_path();
    let text = fs::read_to_string(&log).unwrap();
    let mut count = text.lines().count();
    let mut prev = text
        .lines()
        .last()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["h"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .unwrap_or_default();
    let mut out = text;
    let filler = "x".repeat(pad);
    for _ in 0..n {
        count += 1;
        let mut m = Map::new();
        m.insert("seq".into(), json!(count));
        m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
        m.insert("kind".into(), json!("note"));
        m.insert("prev".into(), json!(prev));
        m.insert("text".into(), json!(format!("filler {count} {filler}")));
        let h = bf::events::event_hash(&key, &prev, &m);
        m.insert("h".into(), json!(h));
        prev = h;
        out.push_str(&serde_json::to_string(&Value::Object(m)).unwrap());
        out.push('\n');
    }
    fs::write(&log, out).unwrap();
    let mut head = bf::events::read_head(&p).unwrap_or_default();
    head.count = count as u64;
    head.last_hash = prev;
    bf::events::write_head(&p, &head).unwrap();
}

/// On a large log, a writer gets the lock within seconds while four readers check the log in a loop.
#[test]
fn timing_a_writer_gets_the_log_while_readers_loop() {
    let fx = Fx::tiny_run();
    long_log(&fx, 14_000, 1_900);
    fx.must(&["log", "--verify"]);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let worst = std::thread::scope(|sc| {
        for _ in 0..4 {
            sc.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    fx.bf(&["status"]);
                }
            });
        }
        // Let the readers overlap first.
        std::thread::sleep(Duration::from_secs(2));
        let mut worst = Duration::ZERO;
        for i in 0..3 {
            let t = Instant::now();
            let o = fx.human(&format!("A message while the log is read, number {i}."));
            assert_eq!(o.code, 0, "{}", o.all());
            worst = worst.max(t.elapsed());
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        worst
    });
    eprintln!("writer under four looping readers: worst {worst:?}");
    assert!(worst < Duration::from_secs(20), "the writer waited {worst:?}");
    fx.must(&["log", "--verify"]);
}

/// Every hook answers within its limit on a large log, and again while another process holds the log.
#[test]
fn timing_every_hook_answers_within_its_limit_on_a_large_log_and_with_the_log_held() {
    let fx = Fx::tiny_run();
    say(&fx, "s1", CMD);
    long_log(&fx, 14_000, 1_900);
    let limits: Vec<(&str, u64)> = vec![
        ("permission", 5),
        ("elicitation", 5),
        ("ask-answer", 10),
        ("idle", 5),
        ("start", 10),
        ("stop", 30),
    ];
    let run = |held: bool| {
        for (event, limit) in &limits {
            let t = Instant::now();
            hook_env(&fx, event, "s1", &[]);
            let took = t.elapsed();
            eprintln!("{event} (log held: {held}): {took:?}");
            assert!(
                took < Duration::from_secs(*limit),
                "{event} took {took:?}, its limit is {limit} s (log held: {held})"
            );
        }
    };
    run(false);
    let p = fx.project();
    let held = bf::lock::intent_log(&p, "hold the log as a long writer would").unwrap();
    run(true);
    drop(held);
}
