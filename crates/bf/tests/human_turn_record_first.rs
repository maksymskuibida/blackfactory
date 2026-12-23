//! The human's message is never lost: the prompt hook writes it before anything that can wait, the steps
//! after it are skipped when the hook's budget is spent and caught up later, and a message whose hook was
//! stopped before the write is named as such by every command given `--quote`.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::time::{Duration, Instant};

const CMD: &str = "/factory:human-absent";

fn payload(fx: &Fx, session: &str, text: &str) -> String {
    json!({
        "session_id": session,
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text,
    })
    .to_string()
}

fn hook(fx: &Fx, session: &str, text: &str, env: &[(&str, &str)]) -> Out {
    let o = fx.bf_env(&fx.root, &["human-turn"], &payload(fx, session, text), env);
    assert_eq!(o.code, 0, "the hook exits 0: {}", o.all());
    o
}

/// The same with the id the host gives a prompt.
fn with_id(fx: &Fx, text: &str) {
    let mut v: Value = serde_json::from_str(&payload(fx, "s1", text)).unwrap();
    v["prompt_id"] = json!(format!("p-{}", text.len()));
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &v.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The texts of the `human.turn` events of the intent's log.
fn turns(fx: &Fx) -> Vec<String> {
    fs::read_to_string(fx.project().log_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["kind"] == "human.turn")
        .filter_map(|v| v["text"].as_str().map(String::from))
        .collect()
}

fn kinds(fx: &Fx) -> Vec<String> {
    fs::read_to_string(fx.project().log_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["kind"].as_str().map(String::from))
        .collect()
}

/// The files of the spool folder whose names start with `prefix`.
fn spool(fx: &Fx, prefix: &str) -> Vec<String> {
    fs::read_dir(fx.state_dir().join("turns"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| n.starts_with(prefix) && n.ends_with(".json"))
        .collect()
}

#[test]
fn the_message_is_written_while_a_reader_holds_the_log() {
    let fx = Fx::new().light();
    let p = fx.project();
    // A long reader (as `bf status` on a large log) holds the log; the hook's own lock waits are capped.
    let held = bf::lock::intent_log(&p, "hold the log as a long reader would").unwrap();
    hook(&fx, "s1", "Ship the first unit.", &[]);
    // A prompt with an id, by which a second copy is told later.
    with_id(&fx, "Ship the second unit.");
    // Not in the log yet: in the spool, durable, with the steps after it still due.
    assert!(!turns(&fx).contains(&"Ship the first unit.".to_string()));
    assert_eq!(spool(&fx, "turn-").len(), 2);
    assert_eq!(spool(&fx, "follow-").len(), 2);
    drop(held);
    // The next command that reads the steps of the run writes the message first.
    fx.must(&["next"]);
    assert!(turns(&fx).contains(&"Ship the first unit.".to_string()));
    assert!(spool(&fx, "turn-").is_empty());
    assert!(spool(&fx, "follow-").is_empty());
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

/// The prompt hook returns under its time limit while a reader holds the log.
#[test]
fn timing_the_message_is_written_while_a_reader_holds_the_log_within_the_hook_limit() {
    let fx = Fx::new().light();
    let p = fx.project();
    let held = bf::lock::intent_log(&p, "hold the log as a long reader would").unwrap();
    let t = Instant::now();
    // The id of the prompt starts no look at the log before the message is written.
    with_id(&fx, "Ship the first unit.");
    let took = t.elapsed();
    drop(held);
    assert!(
        took < Duration::from_millis(bf::turn_spool::PROMPT_HOOK_TIMEOUT_S * 1_000),
        "the hook took {took:?}"
    );
}

/// With the workspace lock held, the prompt hook keeps the message and leaves the steps it could not
/// do due, and the next command writes them: what the engine records, with no clock (the wall-time
/// check of the same wait is `timing.rs` k11).
#[test]
fn with_the_workspace_lock_held_the_message_is_kept_and_its_steps_stay_due_until_the_next_command() {
    let fx = Fx::new().light();
    let p = fx.project();
    let held = bf::lock::workspace(&p, "hold the workspace lock").unwrap();
    hook(&fx, "sess-capped", "hello there", &[("BF_TEST_UNTIED", "1")]);
    drop(held);
    // Kept in the spool with its steps due, and in no log yet.
    assert_eq!(spool(&fx, "turn-").len(), 1);
    assert_eq!(spool(&fx, "follow-").len(), 1);
    let logs = |p: &bf::store::Project| {
        fs::read_to_string(p.workspace_log_path()).unwrap_or_default()
            + &fs::read_to_string(p.log_path()).unwrap_or_default()
    };
    assert!(!logs(&p).contains("hello there"));
    // The next command writes them.
    fx.must(&["next"]);
    assert!(logs(&p).contains("hello there"), "the message is kept");
    assert!(spool(&fx, "turn-").is_empty());
    assert!(spool(&fx, "follow-").is_empty());
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn a_spooled_message_keeps_its_place_before_later_events() {
    let fx = Fx::new().light();
    let p = fx.project();
    let held = bf::lock::intent_log(&p, "hold the log").unwrap();
    hook(&fx, "s1", "First words.", &[]);
    drop(held);
    // Any append drains first, under the same lock.
    hook(&fx, "s1", "Second words.", &[]);
    let t = turns(&fx);
    let a = t.iter().position(|x| x == "First words.").unwrap();
    let b = t.iter().position(|x| x == "Second words.").unwrap();
    assert!(a < b, "{t:?}");
    assert_eq!(t.iter().filter(|x| *x == "First words.").count(), 1);
}

#[test]
fn skipped_steps_after_the_record_are_caught_up() {
    let fx = Fx::new().light();
    // The budget is spent before any step after the record: the message is kept, nothing else runs.
    hook(&fx, "s1", CMD, &[("BF_TEST_HOOK_BUDGET_SPENT", "1")]);
    assert!(!turns(&fx).contains(&CMD.to_string()));
    assert!(!kinds(&fx).contains(&"absent.set".to_string()));
    assert_eq!(spool(&fx, "turn-").len(), 1);
    assert_eq!(spool(&fx, "follow-").len(), 1);
    // Who asks for the flag now is told what the human typed, not what was before.
    let other = Fx::new().light();
    hook(&other, "s1", CMD, &[("BF_TEST_HOOK_BUDGET_SPENT", "1")]);
    assert_eq!(other.must(&["absent", "status", "--json"]).json()["on"], true);
    // The end of the conductor's turn catches up: the message is written and the flag is set once.
    let stop = json!({
        "session_id": "s1",
        "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "Stop",
    })
    .to_string();
    let o = fx.bf_stdin(&fx.root, &["hook", "stop"], &stop);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(turns(&fx).contains(&CMD.to_string()));
    let sets = kinds(&fx).iter().filter(|k| *k == "absent.set").count();
    assert_eq!(sets, 1, "{:?}", kinds(&fx));
    assert!(
        o.stdout.contains("I'm here"),
        "what the flag says goes out with the hook: {}",
        o.stdout
    );
    assert!(spool(&fx, "follow-").is_empty());
    // A second catch-up finds nothing due and writes nothing of the flag.
    let flag = |fx: &Fx| kinds(fx).iter().filter(|k| k.starts_with("absent.")).count();
    let before = flag(&fx);
    fx.must(&["next"]);
    assert_eq!(flag(&fx), before);
}

#[test]
fn a_follow_note_that_does_not_match_the_record_is_put_aside() {
    let fx = Fx::new().light();
    hook(&fx, "s1", "Just a plain message.", &[("BF_TEST_HOOK_BUDGET_SPENT", "1")]);
    let dir = fx.state_dir().join("turns");
    let name = spool(&fx, "follow-").pop().unwrap();
    // Another prompt in the note: its seal fails, and the flag's part never reads it.
    let path = dir.join(&name);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("Just a plain message.", CMD)).unwrap();
    fx.must(&["next"]);
    assert!(turns(&fx).contains(&"Just a plain message.".to_string()));
    assert!(!kinds(&fx).contains(&"absent.set".to_string()));
    assert!(spool(&fx, "follow-").is_empty());
}

/// A start mark as a hook leaves it when the harness stops it before the message is written.
fn stopped_hook_mark(fx: &Fx, session: &str) {
    let dir = fx.state_dir().join("turns");
    fs::create_dir_all(&dir).unwrap();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 60;
    let nanos = secs as u128 * 1_000_000_000;
    fs::write(
        dir.join(format!("started-{nanos:020}-1-abcd0123.json")),
        json!({"session": session, "at": "2026-12-08T10:00:00Z", "at_secs": secs}).to_string(),
    )
    .unwrap();
}

#[test]
fn a_lost_message_is_named_and_no_older_message_stands_in() {
    let fx = Fx::new().light();
    fx.human("Yes, start the second intent.");
    // The human's next message is lost: its hook was stopped before it wrote it.
    stopped_hook_mark(&fx, "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab");
    // The words of the older message are not taken in its place, and the refusal says why.
    let o = fx.bf(&[
        "intent",
        "new",
        "second",
        "--quote",
        "Yes, start the second intent.",
    ]);
    assert_ne!(o.code, 0, "{}", o.all());
    let all = o.all();
    assert!(all.contains("has no record"), "{all}");
    assert!(all.contains("send their message again"), "{all}");
    assert!(!all.contains("is not in the human's message"), "{all}");
    // The human sends it again: the newer message replaces the lost one and its words are taken.
    fx.human("Yes, start the second intent, again.");
    fx.must(&[
        "intent",
        "new",
        "second",
        "--quote",
        "Yes, start the second intent, again.",
    ]);
}

#[test]
fn words_not_in_the_message_still_read_as_not_matching() {
    let fx = Fx::new().light();
    fx.human("Yes, start the second intent.");
    let o = fx.bf(&["intent", "new", "second", "--quote", "words the human never typed"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("has no record"), "{}", o.all());
}

/// The harness's settings give `bf human-turn` the time limit the engine's budget is made from.
#[test]
fn the_hook_budget_and_the_harness_timeout_agree() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/settings.fragment.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let hooks: Vec<&Value> = v["hooks"]["UserPromptSubmit"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|h| h["hooks"].as_array().unwrap().iter())
        .filter(|h| {
            h["command"]
                .as_str()
                .is_some_and(|c| c.contains("human-turn"))
        })
        .collect();
    assert_eq!(hooks.len(), 1);
    assert_eq!(
        hooks[0]["timeout"].as_u64(),
        Some(bf::turn_spool::PROMPT_HOOK_TIMEOUT_S)
    );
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

/// On a large workspace (14,000 events of 2 KB, 2,000 records) with a reader holding the log, the hook
/// returns well within the harness's limit and its message is kept.
#[test]
fn timing_the_hook_on_a_large_workspace_stays_well_under_its_limit() {
    let fx = Fx::light_intent();
    let dir = fx.root.join("factory/records");
    fs::create_dir_all(&dir).unwrap();
    for i in 1..=2000 {
        fs::write(
            dir.join(format!("R-{i}.toml")),
            format!("id=\"R-{i}\"\nkind=\"requirement\"\ntitle=\"Requirement {i}\"\ntext=\"Detail {i}.\"\nacceptance=[\"ok {i}\"]\n"),
        )
        .unwrap();
    }
    long_log(&fx, 14_000, 1_900);
    let p = fx.project();
    let mut worst = Duration::ZERO;
    for i in 0..3 {
        let held = (i == 2).then(|| bf::lock::intent_log(&p, "a long reader").unwrap());
        let t = Instant::now();
        hook(&fx, "s1", &format!("Message {i} on a large log."), &[]);
        let took = t.elapsed();
        drop(held);
        println!("hook on a 14,000-event log (reader holds it: {}): {took:?}", i == 2);
        worst = worst.max(took);
    }
    fx.must(&["next"]);
    for i in 0..3 {
        assert!(turns(&fx).contains(&format!("Message {i} on a large log.")));
    }
    let limit = Duration::from_millis(bf::turn_spool::PROMPT_HOOK_TIMEOUT_S * 1_000 / 2);
    assert!(worst < limit, "the hook took {worst:?}, limit {limit:?}");
}

#[test]
fn a_tampered_spooled_message_is_never_written_and_reads_as_lost() {
    let fx = Fx::new().light();
    let p = fx.project();
    let held = bf::lock::intent_log(&p, "hold the log").unwrap();
    hook(&fx, "s1", "Words the human typed.", &[]);
    drop(held);
    let dir = fx.state_dir().join("turns");
    let name = spool(&fx, "turn-").pop().unwrap();
    let path = dir.join(&name);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("Words the human typed.", "Words nobody typed.")).unwrap();
    // The drain puts it aside; its follow note no longer holds back later messages.
    fx.must(&["next"]);
    assert!(!turns(&fx).iter().any(|t| t.contains("typed.")), "{:?}", turns(&fx));
    assert!(spool(&fx, "turn-").is_empty());
    assert!(spool(&fx, "follow-").is_empty());
    // A command that takes the human's words says the last message has no record.
    let o = fx.bf(&["intent", "new", "second", "--quote", "Words nobody typed."]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("has no record"), "{}", o.all());
}

#[test]
fn a_message_already_in_the_log_is_not_written_twice() {
    let fx = Fx::new().light();
    let p = fx.project();
    let held = bf::lock::intent_log(&p, "hold the log").unwrap();
    hook(&fx, "s1", "Only once, please.", &[]);
    drop(held);
    let dir = fx.state_dir().join("turns");
    let name = spool(&fx, "turn-").pop().unwrap();
    let kept = fs::read(dir.join(&name)).unwrap();
    fx.must(&["next"]);
    assert_eq!(turns(&fx).iter().filter(|t| *t == "Only once, please.").count(), 1);
    // A drain stopped between its write and the removal of the file leaves the file behind.
    fs::write(dir.join(&name), kept).unwrap();
    hook(&fx, "s1", "A later message.", &[]);
    fx.must(&["next"]);
    assert_eq!(turns(&fx).iter().filter(|t| *t == "Only once, please.").count(), 1);
    assert!(spool(&fx, "turn-").is_empty());
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn a_left_file_does_not_raise_the_workspace_count_of_a_message() {
    let fx = Fx::new().light();
    let untied = [("BF_TEST_UNTIED", "1")];
    let p = fx.project();
    // The first message of a session tied to no intent waits in the spool while the workspace log is held.
    let held = bf::lock::workspace(&p, "hold the workspace log").unwrap();
    hook(&fx, "s-untied", "First, with no intent.", &untied);
    drop(held);
    let dir = fx.state_dir().join("turns");
    let name = spool(&fx, "turn-").pop().unwrap();
    let kept = fs::read(dir.join(&name)).unwrap();
    fx.must(&["next"]);
    // Its file is put back, as a drain stopped before the removal leaves it.
    fs::write(dir.join(&name), kept).unwrap();
    let ws_log = p.workspace_log_path();
    let before = fs::read_to_string(&ws_log).unwrap().lines().count() as u64;
    hook(&fx, "s-untied", "Second, with no intent.", &untied);
    let second = fs::read_to_string(&ws_log)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["text"] == "Second, with no intent.")
        .and_then(|v| v["count"].as_u64())
        .unwrap();
    assert_eq!(second, before, "the left file is not counted");
}
