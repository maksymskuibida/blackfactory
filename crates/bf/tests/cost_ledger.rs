//! The cost ledger (C-9, D-58, R-17, R-66, T-10, TH-12): the cost of each piece of work is read from
//! the harness's transcripts on the machine, never lower, never zero when unknown, and a space stops at
//! its cap. The transcripts are small invented files in the shape the harness writes.

mod common;
use common::Fx;
use std::fs;
use std::path::{Path, PathBuf};

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

fn usage_line(model: &str, input: u64, output: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({"type": "assistant", "message": {"model": model, "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_creation_input_tokens": 3, "cache_read_input_tokens": 4}}})
    )
}

fn first_line(text: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
    )
}

/// A fixture home whose transcript folder is the fixture's transcript root, so the adapter's `~` path
/// and the accepted policy's root name the same folder.
fn home_of(fx: &Fx) -> PathBuf {
    let h = fx.root.parent().unwrap().join("ledger-home");
    fs::create_dir_all(h.join(".claude")).unwrap();
    let link = h.join(".claude/projects");
    if !link.exists() {
        std::os::unix::fs::symlink(fx.transcript_root(), &link).unwrap();
    }
    h
}

/// The folder `HOME` and the harness's config variable name in these tests: not the account's home.
/// Forged transcripts with the same token and small numbers lie under it.
fn moved_of(fx: &Fx) -> PathBuf {
    fx.state_base.parent().unwrap().join("moved-home")
}

/// Forged transcripts of a piece of work under the moved home, at every place a build that read `HOME`
/// or the harness's variable could look for them. Each is a named pipe that is never to be opened (the
/// trap of `fifo_trap`), so a build that opens one hangs and the watchdog says so.
fn forge(fx: &Fx) -> Vec<Trap> {
    let m = moved_of(fx);
    let mut traps = Vec::new();
    for dir in [m.join(".claude/projects"), m.join("projects")] {
        fs::create_dir_all(&dir).unwrap();
        traps.push(fifo_trap(&dir.join("forged.jsonl")));
    }
    traps
}

/// A command of the engine with the account's home set by the one seam, and `HOME` and the harness's
/// config variable both set to the moved home.
fn bf(fx: &Fx, home: &Path, args: &[&str]) -> common::Out {
    let h = home.to_string_lossy().to_string();
    let m = moved_of(fx).to_string_lossy().to_string();
    fx.bf_env(
        &fx.root,
        args,
        "",
        &[
            ("BF_TEST_ACCOUNT_HOME", h.as_str()),
            ("HOME", m.as_str()),
            ("CLAUDE_CONFIG_DIR", m.as_str()),
        ],
    )
}

/// A named pipe that is never to be opened: a reader that opens it with no writer waits for ever, so a
/// build that opens it hangs. A watchdog lets a stuck reader go after twenty seconds and says so.
struct Trap(std::sync::Arc<std::sync::atomic::AtomicBool>);

fn fifo_trap(path: &Path) -> Trap {
    use std::os::unix::fs::OpenOptionsExt;
    let ok = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "mkfifo");
    let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (flag, p) = (released.clone(), path.to_path_buf());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        // A non-blocking open for writing succeeds only when a reader waits in its open.
        if fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&p)
            .is_ok()
        {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    });
    Trap(released)
}

impl Trap {
    fn assert_never_opened(&self) {
        assert!(
            !self.0.load(std::sync::atomic::Ordering::SeqCst),
            "the file outside the root was opened"
        );
    }
}

/// A session tied to a space and no intent (or to nothing), as the human's words leave its file, with
/// the transcript path the hook would have noted.
fn tie_session(fx: &Fx, id: &str, space: &str, transcript: Option<&Path>) {
    use bf::session::files::{self, SessionFile};
    files::write(
        &fx.project(),
        id,
        &SessionFile {
            space: Some(space.into()),
            intent: None,
            ..Default::default()
        },
    )
    .unwrap();
    if let Some(t) = transcript {
        files::note_transcript(&fx.project(), id, &t.to_string_lossy()).unwrap();
    }
    fx.project().write_guard().unwrap();
}

fn session_transcript(fx: &Fx, name: &str, lines: &[String]) -> PathBuf {
    let f = fx.transcript_root().join(name);
    let mut text = first_line("hello");
    for l in lines {
        text.push_str(l);
    }
    fs::write(&f, text).unwrap();
    f
}

fn append(f: &Path, line: &str) {
    use std::io::Write;
    let mut h = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(f)
        .unwrap();
    h.write_all(line.as_bytes()).unwrap();
}

fn tokens_run(extra: &str) -> Fx {
    let fx = Fx::tiny_project();
    fx.set_policy("tokens = false", "tokens = true");
    fx.set_policy("unit = \"USD\"", &format!("unit = \"tokens\"{extra}"));
    fx.start_test_run();
    fx
}

fn worker_file(fx: &Fx, name: &str, token: &str, lines: &[String]) -> PathBuf {
    let f = fx.worker_dir().join(name);
    let mut text = first_line(&format!("You are the builder. Your token is {token}."));
    for l in lines {
        text.push_str(l);
    }
    fs::write(&f, text).unwrap();
    f
}

fn report_built(fx: &Fx, home: &Path, token: &str) -> common::Out {
    bf(
        fx,
        home,
        &[
            "report", "U-1", "--result", "built", "--role", "builder", "--token", token, "--json",
        ],
    )
}

#[test]
fn a_report_with_no_cost_records_the_cost_read_from_the_transcript() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20), usage_line("model-1", 1, 2)],
    );
    // A second small transcript with the same token adds, and cannot stand in for the first.
    worker_file(
        &fx,
        "agent-b.jsonl",
        &token,
        &[usage_line("model-1", 100, 0)],
    );
    // Forged transcripts with the same token and smaller numbers lie under the moved `HOME` and the
    // harness's config variable, which `bf` sets to it: they are neither read nor taken.
    let traps = forge(&fx);
    let o = report_built(&fx, &home, &token);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.json()["cost_note"]
        .as_str()
        .is_some_and(|n| !n.is_empty()));
    let c = bf(&fx, &home, &["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    // 10+20+3+4 and 1+2+3+4 and 100+0+3+4 tokens.
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 154.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 0, "{c}");
    let builder = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "builder")
        .unwrap();
    assert_eq!(builder["cost"].as_f64().unwrap(), 154.0, "{c}");
    // Read again, nothing is read twice.
    let again = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(again["intent_spent"].as_f64().unwrap(), 154.0);
    for t in &traps {
        t.assert_never_opened();
    }
}

/// Set a field of every piece in the intent's journal of work.
fn edit_journal(fx: &Fx, field: &str, value: serde_json::Value) {
    let path = fx.project().intent_state_file("cost-work.json");
    let mut j: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    for (_, piece) in j["pieces"].as_object_mut().unwrap() {
        piece[field] = value.clone();
    }
    fs::write(&path, j.to_string()).unwrap();
}

#[test]
fn a_piece_first_read_a_day_after_it_was_noted_is_still_read() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    report_built(&fx, &home, &token);
    // An idle night: the token was noted long ago and no `bf next` has read the piece yet.
    edit_journal(&fx, "issued", serde_json::json!(1));
    edit_journal(&fx, "walk_from", serde_json::json!(0));
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 0, "{c}");
}

#[test]
fn the_search_bound_stops_new_files_and_not_the_reading_of_the_files_found() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let f = worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
    // The search of the piece is over (a day passed since it began, or a close of its checkpoint).
    edit_journal(&fx, "walk_from", serde_json::json!(1));
    // The file it has grows, and a second file with the token appears.
    append(&f, &usage_line("model-1", 5, 0));
    worker_file(
        &fx,
        "agent-b.jsonl",
        &token,
        &[usage_line("model-1", 100, 0)],
    );
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 29.0, "{c}");
    // The same holds for a piece marked settled by the close of its own checkpoint.
    edit_journal(&fx, "settled", serde_json::json!(true));
    append(&f, &usage_line("model-1", 1, 0));
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 37.0, "{c}");
}

#[test]
fn a_transcript_that_grows_is_taken_once_more_and_a_shorter_one_keeps_the_higher_reading() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let f = worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
    let mut text = fs::read_to_string(&f).unwrap();
    text.push_str(&usage_line("model-1", 5, 0));
    fs::write(&f, &text).unwrap();
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 29.0, "{c}");
    // The transcript is replaced by a shorter one: the higher reading holds and the event is shown.
    fs::write(&f, first_line(&token)).unwrap();
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 29.0, "{c}");
    assert_eq!(c["lower_readings"].as_u64().unwrap(), 1, "{c}");
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("lower second reading"), "{}", t.stdout);
}

#[test]
fn work_with_no_transcript_is_unknown_and_never_zero() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
    let unit = &c["units"].as_array().unwrap()[0];
    assert_eq!(unit["unknown"].as_u64().unwrap(), 1, "{c}");
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("unknown"), "{}", t.stdout);
    assert!(!t.stdout.contains("U-1  0"), "{}", t.stdout);
}

#[test]
fn a_cost_passed_by_hand_is_taken_and_the_engines_reading_replaces_it() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let o = bf(
        &fx,
        &home,
        &[
            "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
            "500",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 500.0, "{c}");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
}

#[test]
fn a_repeated_unit_report_keeps_what_the_first_report_recorded() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let args = [
        "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
        "500",
    ];
    let o = bf(&fx, &home, &args);
    assert_eq!(o.code, 0, "{}", o.all());
    // The same report again: the hand cost is not counted twice and the first record stays.
    let again = [
        "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
        "500", "--json",
    ];
    let r = bf(&fx, &home, &again);
    assert_eq!(r.code, 0, "{}", r.all());
    assert_eq!(r.json()["taken"], true, "{}", r.all());
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 500.0, "{c}");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
}

#[test]
fn a_unit_report_cut_before_it_was_marked_is_completed_with_the_hand_of_its_first_event() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let o = bf(
        &fx,
        &home,
        &[
            "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
            "500",
        ],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    // The cut: the cost event was written, the work was never marked reported.
    edit_journal(&fx, "reported", serde_json::Value::Null);
    // The repeat carries another cost: the hand its first event counted is the one recorded.
    let r = bf(
        &fx,
        &home,
        &[
            "report", "U-1", "--result", "built", "--role", "builder", "--token", &token, "--cost",
            "9", "--json",
        ],
    );
    assert_eq!(r.code, 0, "{}", r.all());
    assert_eq!(r.json()["taken"], true, "{}", r.all());
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 17.0, "{c}");
}

#[test]
fn a_transcript_outside_the_root_is_not_read() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    let outside = fx.root.parent().unwrap().join("outside.jsonl");
    fs::write(
        &outside,
        format!("{}{}", first_line(&token), usage_line("model-1", 10, 20)),
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside, fx.worker_dir().join("link.jsonl")).unwrap();
    // A second link points at a named pipe outside the root: a build that opens it before the check of
    // the real path waits for ever, and the watchdog says so.
    let pipe = fx.root.parent().unwrap().join("outside-pipe.jsonl");
    let trap = fifo_trap(&pipe);
    std::os::unix::fs::symlink(&pipe, fx.worker_dir().join("pipe.jsonl")).unwrap();
    report_built(&fx, &home, &token);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 0.0, "{c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
    trap.assert_never_opened();
}

#[test]
fn a_space_at_its_cap_stops_its_work_with_the_stopped_line() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 20.0");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20)],
    );
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("budget cap"), "{}", o.stderr);
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("stopped"), "{}", t.stdout);
}

#[test]
fn more_unknown_pieces_than_the_limit_hold_the_space() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 1000.0\nunknown_limit = 0");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(t.stdout.contains("unknown cost"), "{}", t.stdout);
}

#[test]
fn the_sessions_own_work_counts_as_the_conductor_and_is_read_once() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    // The hook records the session's transcript.
    fx.human("hello there");
    let tr = fx.transcript_root().join("transcript.jsonl");
    let mut text = fs::read_to_string(&tr).unwrap();
    text.push_str(&usage_line("model-1", 40, 0));
    fs::write(&tr, &text).unwrap();
    let h = home.to_string_lossy().to_string();
    let env = [
        ("BF_TEST_ACCOUNT_HOME", h.as_str()),
        ("BF_SESSION", SESSION),
    ];
    let c = fx
        .bf_env(&fx.root, &["cost", "status", "--json"], "", &env)
        .json();
    let conductor = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "conductor")
        .unwrap_or_else(|| panic!("{c}"));
    assert_eq!(conductor["cost"].as_f64().unwrap(), 47.0, "{c}");
    let c = fx
        .bf_env(&fx.root, &["cost", "status", "--json"], "", &env)
        .json();
    let conductor = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "conductor")
        .unwrap();
    assert_eq!(conductor["cost"].as_f64().unwrap(), 47.0, "{c}");
}

#[test]
fn a_space_at_its_cap_stops_both_its_intents_and_not_another_spaces() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 20.0");
    let home = home_of(&fx);
    let session = "sess-multi";
    let say = |text: &str| {
        use std::io::Write;
        let tr = fx.transcript_root().join("transcript.jsonl");
        let payload = serde_json::json!({
            "session_id": session, "transcript_path": tr.to_string_lossy(),
            "cwd": fx.root.to_string_lossy(), "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit", "prompt": text
        });
        let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        let line = format!(
            "{}\n",
            serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
        );
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&tr)
            .unwrap();
        f.write_all(line.as_bytes()).unwrap();
    };
    let h = home.to_string_lossy().to_string();
    let sbf = |args: &[&str]| {
        fx.bf_env(
            &fx.root,
            args,
            "",
            &[
                ("BF_SESSION", session),
                ("BF_TEST_ACCOUNT_HOME", h.as_str()),
            ],
        )
    };
    // The first intent of the default space spends past the cap.
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-m.jsonl",
        &token,
        &[usage_line("model-1", 10, 20)],
    );
    report_built(&fx, &home, &token);
    // A second intent of that space, and a space of its own with an intent and no cap.
    let words = "Make a new space called docs.";
    say(words);
    let o = sbf(&["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work second in space default.";
    say(words);
    let o = sbf(&[
        "--space", "default", "intent", "new", "second", "--quote", words,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work early in space docs.";
    say(words);
    let o = sbf(&[
        "--space", "docs", "intent", "new", "early", "--quote", words,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    // The first `bf next` after the report takes the cost, and is refused at the cap.
    let o = sbf(&["--space", "default", "--intent", "first", "next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    // The list is read from the default space, then from the docs space (it lists the holds of the
    // space of the intent in hand).
    let docs = sbf(&["--space", "docs", "--intent", "early", "waiting", "--json"]).json();
    assert!(
        docs["holds"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["kind"] != "budget_cap" || x["space"] != "docs"),
        "{docs}"
    );
    let w = sbf(&[
        "--space", "default", "--intent", "first", "waiting", "--json",
    ])
    .json();
    let holds = w["holds"].as_array().unwrap();
    let caps: Vec<&serde_json::Value> =
        holds.iter().filter(|x| x["kind"] == "budget_cap").collect();
    assert_eq!(caps.len(), 1, "{w}");
    assert_eq!(caps[0]["space"], "default", "{w}");
    let names: Vec<&str> = caps[0]["intents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["intent"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"first") && names.contains(&"second"), "{w}");
    assert!(!names.contains(&"early"), "{w}");
}

#[test]
fn the_doctor_says_the_account_database_gives_no_home() {
    let fx = Fx::tiny_project();
    let o = fx.bf_env(&fx.root, &["doctor"], "", &[("BF_TEST_ACCOUNT_HOME", "")]);
    let line = bf::strings::t("cli.doctor.session_no_home", &[]);
    assert!(!line.is_empty());
    assert!(o.stdout.contains(&line), "{}", o.all());
}

#[test]
fn a_session_with_no_recorded_transcript_is_unknown() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    let h = home.to_string_lossy().to_string();
    // A command of a session that never spoke through the hook: its file has no transcript.
    let env = [
        ("BF_TEST_ACCOUNT_HOME", h.as_str()),
        ("BF_SESSION", "11111111-aaaa-bbbb-cccc-1234567890ab"),
    ];
    fx.bf_env(&fx.root, &["status"], "", &env);
    // The session is tied to nothing, so its work counts for the default space, unknown here.
    let c = bf(&fx, &home, &["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    assert!(c["unknown"].as_u64().unwrap() >= 1, "{c}");
    assert_eq!(
        c["no_intent_sessions"]["unknown"].as_u64().unwrap(),
        1,
        "{c}"
    );
}

/// The transcript of a session of its own: the fixture's own session writes to another file.
fn transcript_of(fx: &Fx, session: &str) -> PathBuf {
    fx.transcript_root().join(format!("{session}.jsonl"))
}

/// The hook records a message of a session, then the harness appends it to the session's transcript.
fn say(fx: &Fx, session: &str, text: &str) {
    let tr = transcript_of(fx, session);
    let payload = serde_json::json!({
        "session_id": session, "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(), "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit", "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    append(&tr, &first_line(text));
}

fn conductor_cost(c: &serde_json::Value) -> f64 {
    c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "conductor")
        .unwrap_or_else(|| panic!("no conductor row: {c}"))["cost"]
        .as_f64()
        .unwrap()
}

/// One case of the moved home: only one of `HOME` and the harness's config variable names the folder
/// of forged transcripts, and the other is not set to it.
fn moved_case(only: &str) {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20)],
    );
    let traps = forge(&fx);
    let h = home.to_string_lossy().to_string();
    let m = moved_of(&fx).to_string_lossy().to_string();
    let empty = fx.state_base.parent().unwrap().join("account-home");
    fs::create_dir_all(&empty).unwrap();
    let e = empty.to_string_lossy().to_string();
    let env: Vec<(&str, &str)> = if only == "HOME" {
        vec![
            ("BF_TEST_ACCOUNT_HOME", h.as_str()),
            ("HOME", m.as_str()),
            ("CLAUDE_CONFIG_DIR", e.as_str()),
        ]
    } else {
        vec![
            ("BF_TEST_ACCOUNT_HOME", h.as_str()),
            ("HOME", e.as_str()),
            ("CLAUDE_CONFIG_DIR", m.as_str()),
        ]
    };
    let run = |args: &[&str]| fx.bf_env(&fx.root, args, "", &env);
    let o = run(&[
        "report", "U-1", "--result", "built", "--role", "builder", "--token", &token,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let c = run(&["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    // The real transcript is 10+20+3+4; the forged ones would give 9.
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 37.0, "{only}: {c}");
    assert_eq!(c["unknown"].as_u64().unwrap(), 0, "{only}: {c}");
    for t in &traps {
        t.assert_never_opened();
    }
}

#[test]
fn a_moved_home_does_not_move_the_reading() {
    moved_case("HOME");
}

#[test]
fn the_harness_config_variable_does_not_move_the_reading() {
    moved_case("CLAUDE_CONFIG_DIR");
}

#[test]
fn with_no_home_for_the_account_a_tilde_root_gives_an_unknown_cost_never_zero() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    // The policy names the harness's folder with a `~`, as a real one does.
    fx.set_policy(
        &format!("transcript_root = {:?}", fx.transcript_root().to_string_lossy()),
        "transcript_root = \"~/.claude/projects\"",
    );
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20)],
    );
    let traps = forge(&fx);
    let m = moved_of(&fx).to_string_lossy().to_string();
    // The seam is set and empty: the account database gives no home.
    let env = [
        ("BF_TEST_ACCOUNT_HOME", ""),
        ("HOME", m.as_str()),
        ("CLAUDE_CONFIG_DIR", m.as_str()),
    ];
    let run = |args: &[&str]| fx.bf_env(&fx.root, args, "", &env);
    let o = run(&[
        "report", "U-1", "--result", "built", "--role", "builder", "--token", &token,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    let c = run(&["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 0.0, "{c}");
    // The piece of work is unknown (the session that said the policy words is too, for its own
    // transcript cannot be placed either).
    let builder = c["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["role"] == "builder")
        .unwrap();
    assert_eq!(builder["unknown"].as_u64().unwrap(), 1, "{c}");
    let t = run(&["cost", "status"]);
    assert!(t.stdout.contains("unknown"), "{}", t.stdout);
    // With the home back, the same work is read from the real folder.
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["intent_spent"].as_f64().unwrap(), 37.0, "{c}");
    for t in &traps {
        t.assert_never_opened();
    }
}

#[test]
fn a_session_that_switches_intent_splits_its_cost_between_the_two() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    let session = "sess-switch";
    let h = home.to_string_lossy().to_string();
    let sbf = |args: &[&str]| {
        fx.bf_env(
            &fx.root,
            args,
            "",
            &[
                ("BF_SESSION", session),
                ("BF_TEST_ACCOUNT_HOME", h.as_str()),
            ],
        )
    };
    let tr = transcript_of(&fx, session);
    say(&fx, session, "Hello.");
    append(&tr, &usage_line("model-1", 10, 0));
    let words = "Start the work second in space default.";
    say(&fx, session, words);
    let o = sbf(&[
        "--space", "default", "intent", "new", "second", "--quote", words,
    ]);
    assert_eq!(o.code, 0, "{}", o.all());
    append(&tr, &usage_line("model-1", 5, 0));
    // Before the switch 10+0+3+4, after it 5+0+3+4, and nothing is counted twice.
    let first = sbf(&[
        "--space", "default", "--intent", "first", "cost", "status", "--json",
    ]);
    assert_eq!(first.code, 0, "{}", first.all());
    assert_eq!(conductor_cost(&first.json()), 17.0, "{}", first.stdout);
    let second = sbf(&[
        "--space", "default", "--intent", "second", "cost", "status", "--json",
    ]);
    assert_eq!(second.code, 0, "{}", second.all());
    assert_eq!(conductor_cost(&second.json()), 12.0, "{}", second.stdout);
    let again = sbf(&[
        "--space", "default", "--intent", "first", "cost", "status", "--json",
    ]);
    assert_eq!(conductor_cost(&again.json()), 17.0, "{}", again.stdout);
}

#[test]
fn a_transcript_with_no_role_token_adds_to_the_conductors_cost() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.human("hello there");
    // A worker the session started with no token: a transcript in the session's own folder.
    let dir = fx.transcript_root().join("transcript");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("agent-x.jsonl"),
        format!(
            "{}{}",
            first_line("Please look at the file."),
            usage_line("model-1", 100, 0)
        ),
    )
    .unwrap();
    let h = home.to_string_lossy().to_string();
    let env = [
        ("BF_TEST_ACCOUNT_HOME", h.as_str()),
        ("BF_SESSION", SESSION),
    ];
    let c = fx.bf_env(&fx.root, &["cost", "status", "--json"], "", &env);
    assert_eq!(c.code, 0, "{}", c.all());
    // 100+0+3+4, and the session's own transcript holds no usage line.
    assert_eq!(conductor_cost(&c.json()), 107.0, "{}", c.stdout);
    let again = fx
        .bf_env(&fx.root, &["cost", "status", "--json"], "", &env)
        .json();
    assert_eq!(conductor_cost(&again), 107.0, "{again}");
}

fn space_log_rows(fx: &Fx, space: &str) -> Vec<serde_json::Value> {
    bf::events::load_workspace_log(&fx.project())
        .unwrap()
        .events
        .into_iter()
        .filter(|e| e["kind"] == "cost.recorded" && e["space"] == space && e["what"] == "session")
        .collect()
}

#[test]
fn a_session_tied_to_a_space_and_no_intent_is_counted_with_no_command_and_stops_the_cap() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 20.0");
    let home = home_of(&fx);
    let tr = session_transcript(&fx, "c-transcript.jsonl", &[usage_line("model-1", 10, 20)]);
    // The session ran no command of the engine: its file is the human's tie and nothing else.
    tie_session(&fx, "sess-c", "default", Some(&tr));
    let c = bf(&fx, &home, &["cost", "status", "--json"]);
    assert_eq!(c.code, 0, "{}", c.all());
    let c = c.json();
    assert_eq!(
        c["no_intent_sessions"]["spent"].as_f64().unwrap(),
        37.0,
        "{c}"
    );
    assert_eq!(
        c["no_intent_sessions"]["unknown"].as_u64().unwrap(),
        0,
        "{c}"
    );
    assert_eq!(c["spent"].as_f64().unwrap(), 37.0, "{c}");
    // Its cost is in the workspace log for the space.
    let rows = space_log_rows(&fx, "default");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["delta"].as_f64().unwrap(), 37.0, "{rows:?}");
    // The cap check of the space finds it counted.
    let o = bf(&fx, &home, &["next"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("budget cap"), "{}", o.stderr);
    // The transcript grows and the session still runs no command: the next reading takes the new lines.
    append(&tr, &usage_line("model-1", 5, 0));
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(
        c["no_intent_sessions"]["spent"].as_f64().unwrap(),
        49.0,
        "{c}"
    );
    // Read once: a further reading finds nothing new.
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(
        c["no_intent_sessions"]["spent"].as_f64().unwrap(),
        49.0,
        "{c}"
    );
    // A session whose transcript was never recorded is one unknown piece of work.
    tie_session(&fx, "sess-d", "default", None);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(
        c["no_intent_sessions"]["unknown"].as_u64().unwrap(),
        1,
        "{c}"
    );
    let t = bf(&fx, &home, &["cost", "status"]);
    assert!(
        t.stdout.contains("sessions outside any intent"),
        "{}",
        t.stdout
    );
}

#[test]
fn a_unit_start_and_a_status_read_the_sessions_before_the_cap_is_checked() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 20.0");
    let home = home_of(&fx);
    let tr = session_transcript(&fx, "c-transcript.jsonl", &[usage_line("model-1", 10, 20)]);
    tie_session(&fx, "sess-c", "default", Some(&tr));
    // `bf status` reads the session: its spend is in the workspace log afterwards.
    assert!(space_log_rows(&fx, "default").is_empty());
    let o = bf(&fx, &home, &["status"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let rows = space_log_rows(&fx, "default");
    assert_eq!(rows.len(), 1, "{rows:?}");
    // A session that grew since is read by `bf unit start` before it checks the cap.
    append(&tr, &usage_line("model-1", 5, 0));
    let o = bf(&fx, &home, &["unit", "start", "U-1"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.stderr.contains("budget cap"), "{}", o.stderr);
    let rows = space_log_rows(&fx, "default");
    assert_eq!(rows.len(), 2, "{rows:?}");
}

#[test]
fn an_unknown_session_settles_when_its_transcript_is_recorded_and_read() {
    let fx = tokens_run("");
    fx.set_policy("cap = 0.0", "cap = 1000.0\nunknown_limit = 0");
    let home = home_of(&fx);
    tie_session(&fx, "sess-d", "default", None);
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["unknown"].as_u64().unwrap(), 1, "{c}");
    assert_eq!(c["stopped"], "unknown", "{c}");
    // The hook records the transcript later, and the reading takes it with a known cost.
    let tr = session_transcript(&fx, "d-transcript.jsonl", &[usage_line("model-1", 3, 0)]);
    bf::session::files::note_transcript(&fx.project(), "sess-d", &tr.to_string_lossy()).unwrap();
    let c = bf(&fx, &home, &["cost", "status", "--json"]).json();
    assert_eq!(c["unknown"].as_u64().unwrap(), 0, "{c}");
    assert_eq!(
        c["no_intent_sessions"]["spent"].as_f64().unwrap(),
        10.0,
        "{c}"
    );
    assert!(c["stopped"].is_null(), "{c}");
}

#[test]
fn the_summary_at_the_end_of_a_run_shows_the_recorded_cost_and_the_unknown() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 0)],
    );
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["run", "stop"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let line = bf::cost::run_summary_line(17.0, "tokens", 0);
    assert!(o.stdout.lines().any(|l| l == line), "{}", o.stdout);
    // A run whose work has no transcript shows the word for unknown, never a plain zero.
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    report_built(&fx, &home, &token);
    let o = bf(&fx, &home, &["run", "stop"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let line = bf::cost::run_summary_line(0.0, "tokens", 1);
    assert!(line.contains("unknown"), "{line}");
    assert!(o.stdout.lines().any(|l| l == line), "{}", o.stdout);
}

#[test]
fn the_cost_is_read_with_the_network_denied() {
    let fx = tokens_run("");
    let home = home_of(&fx);
    fx.must(&["unit", "start", "U-1"]);
    let token = fx.take_token("U-1", "builder");
    worker_file(
        &fx,
        "agent-a.jsonl",
        &token,
        &[usage_line("model-1", 10, 20)],
    );
    report_built(&fx, &home, &token);
    // The reading runs under a profile that denies every network operation; where that profile cannot
    // start (the unit's check already runs in one), the whole test run is the denial.
    let mut c = if common::sandbox_probe() {
        let mut c = std::process::Command::new("/usr/bin/sandbox-exec");
        c.args([
            "-p",
            "(version 1)(allow default)(deny network*)",
            common::bin(),
        ]);
        c
    } else {
        std::process::Command::new(common::bin())
    };
    let o = c
        .args(["cost", "status", "--json"])
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_TEST_ACCOUNT_HOME", &home)
        .env_remove("BF_SESSION")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["intent_spent"].as_f64().unwrap(), 37.0, "{v}");
}

#[test]
fn the_policy_diff_prints_the_s16_labels_and_the_footer() {
    let fx = tokens_run("");
    let pol = fx.root.join("factory/policy.toml");
    let text = fs::read_to_string(&pol).unwrap();
    fs::write(
        &pol,
        text.replace("unit = \"tokens\"", "unit = \"credits\""),
    )
    .unwrap();
    let o = fx.must(&["policy", "diff"]);
    for key in [
        "cli.policy.diff.heading",
        "cli.policy.diff.building.heading",
    ] {
        let want = bf::strings::t(key, &[("space", "default")]);
        assert!(o.stdout.lines().any(|l| l == want), "{key}: {}", o.stdout);
    }
    let last = o.stdout.lines().last().unwrap();
    assert_eq!(
        last,
        bf::strings::t("cli.policy.diff.footer", &[]),
        "{}",
        o.stdout
    );
    // Accepting prints the label, the quoted words and the line that the work goes on.
    let words = "Yes, I accept the new policy.";
    fx.human(words);
    let a = fx.must(&["policy", "accept", "--quote", words]);
    for want in [
        bf::strings::t("cli.policy.accepted", &[("space", "default")]),
        bf::strings::t("cli.decision.quote", &[("quote", words)]),
        bf::strings::t("cli.policy.accepted.goes_on", &[("space", "default")]),
    ] {
        assert!(a.stdout.lines().any(|l| l == want), "{want}: {}", a.stdout);
    }
}
