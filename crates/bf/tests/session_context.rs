//! U-10 (C-3, D-51, R-4, S-20, S-23, TH-5): the session's id from the harness's own file, the
//! fallback and its refusals, the session's file and its ties, the context in every output.
//!
//! Every test runs the engine as a child of this test process, with a fixture home that holds the
//! harness's folder (`BF_TEST_ACCOUNT_HOME`, `HOME` and the harness's config variable moved), so no
//! test reads or writes the developer's own session folder or state folder.

mod common;
#[path = "support/cpu_time.rs"]
mod cpu_time;
use bf::session::files::{self, Place, SessionFile, Words};
use bf::session::id::{self, Folder, IdRefusal, Vars};
use bf::session::proc;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A fixture home with the harness's session folder.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        let h = Home {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(h.sessions()).unwrap();
        h
    }
    fn sessions(&self) -> PathBuf {
        self.dir.path().join(".claude/sessions")
    }
    /// A file of a live process: this test process, or any pid and start given.
    fn put(&self, pid: u32, start: &str, id: &str) {
        let body = serde_json::json!({"pid": pid, "sessionId": id, "procStart": start});
        fs::write(
            self.sessions().join(format!("{pid}.json")),
            body.to_string(),
        )
        .unwrap();
    }
    fn put_me(&self, id: &str) {
        let pid = std::process::id();
        self.put(pid, &proc::start_of(pid).unwrap(), id);
    }
}

/// Run the engine as a child of this process with the fixture home and the variables given.
fn run(fx: &Fx, home: &Home, args: &[&str], vars: &[(&str, &str)]) -> Out {
    run_at(&fx.root, &fx.state_base, home, args, vars)
}

fn run_at(
    root: &Path,
    state_base: &Path,
    home: &Home,
    args: &[&str],
    vars: &[(&str, &str)],
) -> Out {
    let mut c = Command::new(bin());
    c.env("BF_STATE_HOME", state_base)
        .env("BF_TEST_ACCOUNT_HOME", home.dir.path())
        .env("HOME", state_base.join("moved-home"))
        .env("CLAUDE_CONFIG_DIR", state_base.join("moved-config"))
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION");
    for (k, v) in vars {
        c.env(k, v);
    }
    let o = c
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

fn session_file_of(fx: &Fx, id: &str) -> Option<SessionFile> {
    files::read(&fx.project(), id).unwrap()
}

fn doctor_notes(o: &Out) -> String {
    let j = o.json();
    j["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["check"] == "session id")
        .map(|c| c["note"].as_str().unwrap().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- the id rule and the process's start -----------------------------------------------------------

#[test]
fn the_id_rule_is_letters_digits_and_dashes_of_at_most_64() {
    assert!(id::valid_id("0b6f1c3e-aaaa-bbbb-cccc-1234567890ab"));
    assert!(id::valid_id(&"a".repeat(64)));
    for bad in ["", "a/b", "a.b", "../x", "a b", "a_b", &"a".repeat(65)] {
        assert!(!id::valid_id(bad), "{bad:?}");
    }
}

#[test]
fn the_start_is_written_as_the_harness_writes_it_in_utc() {
    // `ps` in UTC gives the form of `procStart` (confirmed on a live session of the harness).
    let pid = std::process::id();
    let o = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("TZ", "UTC")
        .output();
    // `ps` may not run in the sandbox of the checks; the comparison is made where it does.
    if let Ok(o) = o {
        let ps = String::from_utf8_lossy(&o.stdout).to_string();
        if !ps.trim().is_empty() {
            assert_eq!(
                proc::normal(&proc::start_of(pid).unwrap()),
                proc::normal(&ps)
            );
            assert!(proc::matches_live(pid, &ps));
        }
    }
    assert!(!proc::matches_live(pid, "Mon Jan  1 00:00:00 2001"));
    assert_eq!(
        proc::normal(&proc::format_start(0)),
        "Thu Jan 1 00:00:00 1970"
    );
    assert!(proc::parent_of(pid).is_some());
}

// ---- the walk --------------------------------------------------------------------------------------

#[test]
fn a_command_run_from_a_child_finds_the_file_of_its_ancestor() {
    let fx = Fx::new();
    let home = Home::new();
    home.put_me("sess-walk-1");
    let o = run(&fx, &home, &["next", "--json"], &[]);
    assert_ne!(o.code, 1, "{}", o.all());
    let f = session_file_of(&fx, "sess-walk-1").expect("the session's file was written");
    // The engine ties nothing on its own: the session's file holds no space and no intent (D-51).
    assert_eq!((f.space, f.intent), (None, None));
    // `bf doctor` names the source: the harness's file.
    let d = run(&fx, &home, &["doctor", "--json"], &[]);
    assert!(
        doctor_notes(&d).contains("harness's session file"),
        "{}",
        doctor_notes(&d)
    );
}

#[test]
fn the_walk_passes_a_file_whose_start_is_not_the_live_start() {
    let fx = Fx::new();
    let home = Home::new();
    home.put(std::process::id(), "Mon Jan  1 00:00:00 2001", "sess-old");
    let o = run(&fx, &home, &["next", "--json"], &[]);
    assert_ne!(o.code, 1, "{}", o.all());
    assert!(session_file_of(&fx, "sess-old").is_none());
    let d = run(&fx, &home, &["doctor", "--json"], &[]);
    assert!(doctor_notes(&d).contains("unknown"), "{}", doctor_notes(&d));
}

#[test]
fn a_session_file_that_is_a_link_is_refused_and_doctor_names_why() {
    let fx = Fx::new();
    let home = Home::new();
    let real = home.dir.path().join("real.json");
    let pid = std::process::id();
    let body = serde_json::json!({"pid": pid, "sessionId": "sess-link",
        "procStart": proc::start_of(pid).unwrap()});
    fs::write(&real, body.to_string()).unwrap();
    std::os::unix::fs::symlink(&real, home.sessions().join(format!("{pid}.json"))).unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-link")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("not sound"), "{}", o.stderr);
    assert!(session_file_of(&fx, "sess-link").is_none());
    // `bf doctor` and `bf status` are spared, with the id unknown.
    for cmd in ["doctor", "status"] {
        let d = run(&fx, &home, &[cmd, "--json"], &[("BF_SESSION", "sess-link")]);
        assert_eq!(d.code, 0, "{cmd}: {}", d.all());
        assert!(session_file_of(&fx, "sess-link").is_none());
    }
    let d = run(&fx, &home, &["doctor", "--json"], &[]);
    assert!(
        doctor_notes(&d).contains("not sound"),
        "{}",
        doctor_notes(&d)
    );
}

#[test]
fn a_large_or_unparsed_file_is_not_sound() {
    for body in ["x".repeat(70_000), "{not json".to_string()] {
        let fx = Fx::new();
        let home = Home::new();
        fs::write(
            home.sessions().join(format!("{}.json", std::process::id())),
            body,
        )
        .unwrap();
        let o = run(&fx, &home, &["next"], &[]);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(o.stderr.contains("not sound"), "{}", o.stderr);
    }
}

#[test]
fn a_variable_that_disagrees_with_the_file_is_refused() {
    let fx = Fx::new();
    let home = Home::new();
    home.put_me("sess-file");
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-other")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("another id"), "{}", o.stderr);
    assert!(!o.stderr.contains("sess-other") && !o.stderr.contains("sess-file"));
    assert!(session_file_of(&fx, "sess-file").is_none());
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-other")],
    );
    assert_eq!(d.code, 0, "{}", d.all());
    // The same id in both gives no refusal.
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-file")]);
    assert_ne!(o.code, 2, "{}", o.all());
}

// ---- the fallback ----------------------------------------------------------------------------------

#[test]
fn with_no_file_the_variable_chooses_the_id_and_the_harness_variable_comes_first() {
    let fx = Fx::new();
    let home = Home::new();
    let o = run(
        &fx,
        &home,
        &["next"],
        &[("CLAUDE_CODE_SESSION_ID", "sess-var")],
    );
    assert_ne!(o.code, 2, "{}", o.all());
    assert!(session_file_of(&fx, "sess-var").is_some());
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-var")],
    );
    let n = doctor_notes(&d);
    assert!(n.contains("variable"), "{n}");
    assert!(n.contains("holds no file of a live process"), "{n}");
}

#[test]
fn two_variables_that_differ_are_refused_and_neither_value_is_printed() {
    let fx = Fx::new();
    let home = Home::new();
    let vars = [
        ("CLAUDE_CODE_SESSION_ID", "sess-aaa"),
        ("BF_SESSION", "sess-bbb"),
    ];
    let o = run(&fx, &home, &["next"], &vars);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("CLAUDE_CODE_SESSION_ID") && o.stderr.contains("BF_SESSION"));
    assert!(!o.all().contains("sess-aaa") && !o.all().contains("sess-bbb"));
    let d = run(&fx, &home, &["doctor", "--json"], &vars);
    assert_eq!(d.code, 0, "{}", d.all());
    assert!(!d.all().contains("sess-aaa") && !d.all().contains("sess-bbb"));
    assert!(doctor_notes(&d).contains("differ"));
}

#[test]
fn an_id_that_fails_the_name_rule_is_refused_for_every_command() {
    let fx = Fx::new();
    let home = Home::new();
    for cmd in ["next", "doctor", "status"] {
        let o = run(&fx, &home, &[cmd], &[("BF_SESSION", "../evil")]);
        assert_eq!(o.code, 2, "{cmd}: {}", o.all());
        assert!(o.stderr.contains("rule for a name"), "{}", o.stderr);
    }
    // No path is built from it.
    assert!(!fx.state_base.join("evil.json").exists());
}

#[test]
fn a_command_outside_the_harness_is_refused_while_a_live_file_exists() {
    let fx = Fx::new();
    let home = Home::new();
    // A live process that is no ancestor of the engine.
    let mut other = Command::new("sleep").arg("30").spawn().unwrap();
    let pid = other.id();
    home.put(pid, &proc::start_of(pid).unwrap(), "sess-other-live");
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("outside the harness"), "{}", o.stderr);
    assert!(o.stderr.contains(&pid.to_string()), "{}", o.stderr);
    for cmd in ["doctor", "status"] {
        let d = run(&fx, &home, &[cmd, "--json"], &[("BF_SESSION", "sess-x")]);
        assert_eq!(d.code, 0, "{cmd}: {}", d.all());
    }
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-x")],
    );
    assert!(doctor_notes(&d).contains(&pid.to_string()));
    // With no variable set the command is never refused by this check.
    let o = run(&fx, &home, &["next"], &[]);
    assert_ne!(o.code, 2, "{}", o.all());
    let _ = other.kill();
    let _ = other.wait();
}

#[test]
fn a_folder_past_the_limit_counts_as_live_and_doctor_lists_the_files_to_remove() {
    let fx = Fx::new();
    let home = Home::new();
    for n in 0..1001u32 {
        home.put(4_000_000 + n, "Mon Jan  1 00:00:00 2001", "sess-gone");
    }
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("1000"), "{}", o.stderr);
    assert!(o.stderr.contains("remove"), "{}", o.stderr);
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-x")],
    );
    assert_eq!(d.code, 0, "{}", d.all());
    let n = doctor_notes(&d);
    assert!(n.contains("remove 4000000.json"), "{n}");
    assert!(!n.contains("sess-gone"));
}

#[test]
fn a_folder_that_is_a_link_a_plain_file_or_a_link_above_it_is_not_sound() {
    use std::os::unix::fs::symlink;
    let fx = Fx::new();
    // The harness's folder made a link to an empty folder.
    let home = Home::new();
    fs::remove_dir_all(home.sessions()).unwrap();
    let elsewhere = home.dir.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    symlink(&elsewhere, home.sessions()).unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("it is a link"), "{}", o.stderr);
    assert!(!o.all().contains("elsewhere"), "no target is printed");
    // A plain file in its place.
    let home = Home::new();
    fs::remove_dir_all(home.sessions()).unwrap();
    fs::write(home.sessions(), "x").unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("not a folder"), "{}", o.stderr);
    // `~/.claude` a link whose target lacks `sessions`.
    let home = Home::new();
    fs::remove_dir_all(home.dir.path().join(".claude")).unwrap();
    let empty = home.dir.path().join("empty-target");
    fs::create_dir_all(&empty).unwrap();
    symlink(&empty, home.dir.path().join(".claude")).unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("~/.claude"), "{}", o.stderr);
    assert!(!o.all().contains("empty-target"));
    // A link above that leads to a folder with an empty `sessions`: the variable is read.
    let home = Home::new();
    let moved = home.dir.path().join("moved");
    fs::rename(home.dir.path().join(".claude"), &moved).unwrap();
    symlink(&moved, home.dir.path().join(".claude")).unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-x")]);
    assert_ne!(o.code, 2, "{}", o.all());
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-x")],
    );
    let n = doctor_notes(&d);
    assert!(n.contains("~/.claude"), "{n}");
    assert!(!n.contains("moved"), "{n}");
}

#[test]
fn a_missing_folder_and_a_missing_home_fall_back_to_the_variables() {
    let fx = Fx::new();
    let home = Home::new();
    fs::remove_dir_all(home.dir.path().join(".claude")).unwrap();
    let o = run(&fx, &home, &["next"], &[("BF_SESSION", "sess-abs")]);
    assert_ne!(o.code, 2, "{}", o.all());
    assert!(session_file_of(&fx, "sess-abs").is_some());
    let d = run(
        &fx,
        &home,
        &["doctor", "--json"],
        &[("BF_SESSION", "sess-abs")],
    );
    assert!(doctor_notes(&d).contains("no session folder found"));
    // No home for the account: the empty test variable.
    let mut c = Command::new(bin());
    let o = c
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_TEST_ACCOUNT_HOME", "")
        .env("BF_SESSION", "sess-nohome")
        .args(["doctor", "--json"])
        .current_dir(&fx.root)
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stdout).contains("no home for this user id"));
}

#[test]
fn the_walk_is_bounded_and_resolves_from_the_library() {
    let home = Home::new();
    home.put_me("sess-lib");
    // The library resolves through the account's home; the test build answers with the fixture home
    // only from a child, so here the folder is the real one, and the call must never panic or hang.
    let r = id::resolve(&Vars::default());
    let _ = r.refusal;
    const { assert!(id::MAX_STEPS == 64 && id::MAX_FILES == 1000 && id::MAX_FILE == 64 * 1024) };
    assert!(matches!(
        id::open_folder(),
        Folder::NoHome | Folder::Absent | Folder::Sound { .. } | Folder::Unsound { .. }
    ));
    assert!(IdRefusal::VarsDiffer.spared() && !IdRefusal::Form.spared());
}

/// T-16: the walk and the scan of an empty folder are fast. The test names the timing family so the
/// default suite leaves it out.
#[test]
fn timing_session_walk_is_short_for_a_command() {
    let fx = Fx::new();
    let home = Home::new();
    home.put_me("sess-time");
    let (o, t0) = cpu_time::measure(|| run(&fx, &home, &["--version"], &[]));
    assert!(o.code == 0);
    let (o, with_walk) = cpu_time::measure(|| run(&fx, &home, &["doctor", "--json"], &[]));
    assert_eq!(o.code, 0, "{}", o.all());
    cpu_time::budget(
        &format!("the walk and the scan, against {t0:?} for a version"),
        cpu_time::ms(with_walk),
        cpu_time::ms(t0) + 1500.0,
    );
}

// ---- the session's file and the ties ---------------------------------------------------------------

/// The events of the intent's log in hand: the session's events go to the intent's own log (U-9).
fn intent_count(p: &bf::store::Project) -> u64 {
    bf::events::load_log(p).unwrap().events.len() as u64
}

fn place(space: &str, intent: Option<&str>) -> Place {
    Place {
        space: space.into(),
        intent: intent.map(str::to_string),
    }
}

/// A session the human's words tied to a place: its file as the tie leaves it.
fn tied(p: &bf::store::Project, id: &str, space: &str, intent: Option<&str>) {
    files::write(
        p,
        id,
        &SessionFile {
            space: Some(space.into()),
            intent: intent.map(str::to_string),
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn a_new_session_is_given_a_file_tied_to_nothing_with_no_event() {
    let fx = Fx::new();
    let p = fx.project();
    let before = intent_count(&p);
    let f = files::settle_new(&p, "sess-1").unwrap();
    assert_eq!((f.space.clone(), f.intent.clone()), (None, None));
    assert_eq!(intent_count(&p), before, "no tie, no event");
    // A second call changes nothing and writes nothing.
    assert_eq!(files::settle_new(&p, "sess-1").unwrap(), f);
    assert_eq!(intent_count(&p), before);
    // The file on disk holds no mark: the field is gone from what the engine writes.
    let text = fs::read_to_string(files::path(&p, "sess-1").unwrap()).unwrap();
    assert!(!text.contains("\"mark\""), "{text}");
}

#[test]
fn a_new_session_file_records_when_the_session_first_met_the_engine() {
    let fx = Fx::new();
    let p = fx.project();
    let t0 = bf::util::now_secs();
    let f = files::settle_new(&p, "sess-fs").unwrap();
    assert!(f.first_seen >= t0 && f.first_seen <= bf::util::now_secs());
    // Later calls and later writes keep the first time.
    let again = files::settle_new(&p, "sess-fs").unwrap();
    assert_eq!(again.first_seen, f.first_seen);
    files::update(&p, "sess-fs", |f| {
        f.unknown_counted = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        files::read(&p, "sess-fs").unwrap().unwrap().first_seen,
        f.first_seen
    );
    // A session that has no file yet gets the time from an update too.
    files::update(&p, "sess-fs2", |_| Ok(())).unwrap();
    let g = files::read(&p, "sess-fs2").unwrap();
    assert!(g.unwrap().first_seen >= t0);
}

#[test]
fn a_session_file_of_an_older_build_has_no_first_time_and_keeps_none() {
    let fx = Fx::new();
    let p = fx.project();
    let path = files::path(&p, "sess-old").unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, r#"{"space":null,"intent":null,"conductor":false,"transcripts":{},"saved_at":5}"#).unwrap();
    assert_eq!(files::read(&p, "sess-old").unwrap().unwrap().first_seen, 0);
    files::update(&p, "sess-old", |f| {
        f.unknown_counted = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(files::read(&p, "sess-old").unwrap().unwrap().first_seen, 0);
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("first_seen"), "{text}");
}

#[test]
fn a_session_file_of_an_older_build_with_a_mark_is_read_and_the_mark_ignored() {
    let fx = Fx::new();
    let p = fx.project();
    let path = files::path(&p, "sess-old-mark").unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        r#"{"space":"default","intent":"first","mark":true,"conductor":false}"#,
    )
    .unwrap();
    let f = files::read(&p, "sess-old-mark").unwrap().unwrap();
    assert_eq!(f.intent.as_deref(), Some("first"));
    // Writing it again drops the old field.
    files::write(&p, "sess-old-mark", &f).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("\"mark\""));
}

#[test]
fn a_move_of_a_tied_session_needs_the_humans_words_and_the_session_stays_put() {
    let fx = Fx::new();
    let p = fx.project();
    tied(&p, "sess-m", "default", Some("first"));
    let before = intent_count(&p);
    for to in [
        place("default", Some("second")),
        place("docs", None),
        place("docs", Some("x")),
    ] {
        let e = files::switch(&p, "sess-m", &to, None).unwrap_err();
        let bf::refusal::Fail::Refused(r) = e else {
            panic!("a refusal")
        };
        assert!(r.because.contains("human's own words"), "{}", r.because);
        assert!(r.do_this.len() == 2);
    }
    let f = files::read(&p, "sess-m").unwrap().unwrap();
    assert_eq!(f.intent.as_deref(), Some("first"));
    assert_eq!(intent_count(&p), before, "nothing written");
}

#[test]
fn a_move_on_words_writes_both_events_with_the_message_and_sets_no_mark() {
    let fx = Fx::new();
    let p = fx.project();
    tied(&p, "sess-w", "default", Some("first"));
    let before = intent_count(&p);
    let entered = p.clone().with_intent("docs", "site").unwrap();
    let before_entered = intent_count(&entered);
    let words = Words {
        log: "workspace".into(),
        number: 7,
    };
    let f = files::switch(&p, "sess-w", &place("docs", Some("site")), Some(words)).unwrap();
    assert_eq!(f.space.as_deref(), Some("docs"));
    // The log the session leaves gets two events: the reading made first (C-9, D-58), which is a
    // cost.recorded event of unknown cost because this session has no recorded transcript, and the
    // move. The log it enters gets only the move.
    assert_eq!(intent_count(&p), before + 2);
    assert_eq!(
        intent_count(&entered),
        before_entered + 1,
        "the log of docs/site"
    );
    let in_entered = bf::events::load_log(&entered).unwrap();
    let e = in_entered.events.last().unwrap();
    assert_eq!(e["kind"], "session.switched");
    assert_eq!(e["message"], 7);
    assert_eq!(e["to"]["intent"], "site");
    let log = bf::events::load_log(&p).unwrap();
    let last = log.events.last().unwrap();
    assert_eq!(last["kind"], "session.switched");
    assert_eq!(last["message"], 7);
    assert_eq!(last["log"], "workspace");
    assert_eq!(last["to"]["intent"], "site");
    assert_eq!(last["from"]["intent"], "first");
}

#[test]
fn no_tie_is_made_with_no_words_whatever_the_session_was_tied_to() {
    let fx = Fx::new();
    let p = fx.project();
    // A session tied to a space and no intent, one with no file and one tied to nothing: a tie to an
    // intent of its own space, to any intent and to a space each need the human's words.
    files::write(
        &p,
        "sess-s",
        &SessionFile {
            space: Some("docs".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let before = intent_count(&p);
    for (id, to) in [
        ("sess-s", place("other", Some("x"))),
        ("sess-s", place("docs", None)),
        ("sess-s", place("docs", Some("site"))),
        ("sess-new", place("anywhere", Some("x"))),
        ("sess-new2", place("docs", None)),
    ] {
        let e = files::switch(&p, id, &to, None).unwrap_err();
        let bf::refusal::Fail::Refused(r) = e else {
            panic!("a refusal")
        };
        assert!(r.because.contains("human's own words"), "{}", r.because);
    }
    let f = files::read(&p, "sess-s").unwrap().unwrap();
    assert_eq!(
        (f.space.as_deref(), f.intent.as_deref()),
        (Some("docs"), None)
    );
    assert!(files::read(&p, "sess-new").unwrap().is_none());
    assert_eq!(intent_count(&p), before, "nothing written, no switch event");
}

#[test]
fn the_id_rule_holds_before_any_path_is_built() {
    let fx = Fx::new();
    let p = fx.project();
    assert!(files::path(&p, "../x").is_err());
    assert!(files::read(&p, "a/b").is_err());
    assert!(files::path(&p, "ok-1").is_ok());
}

#[test]
fn the_conductor_mark_is_kept_for_good_and_a_file_removal_never_shortens_the_list() {
    let fx = Fx::new();
    let p = fx.project();
    tied(&p, "sess-c", "default", Some("first"));
    assert!(!files::read(&p, "sess-c").unwrap().unwrap().conductor);
    files::mark_conductor(&p, "sess-c").unwrap();
    assert!(files::read(&p, "sess-c").unwrap().unwrap().conductor);
    assert_eq!(files::marked_ids(&p), vec!["sess-c".to_string()]);
    // A switch clears nothing.
    let f = files::switch(
        &p,
        "sess-c",
        &place("docs", None),
        Some(Words {
            log: "workspace".into(),
            number: 1,
        }),
    )
    .unwrap();
    assert!(f.conductor);
    fs::remove_file(files::path(&p, "sess-c").unwrap()).unwrap();
    assert_eq!(files::marked_ids(&p), vec!["sess-c".to_string()]);
    // A new file of that id carries the mark again.
    let f = files::settle_new(&p, "sess-c").unwrap();
    assert!(f.conductor);
}

#[test]
fn a_command_that_writes_work_to_a_log_gains_the_conductor_mark_and_keeps_it() {
    let fx = Fx::tiny_run();
    let home = Home::new();
    let vars = [("BF_SESSION", "sess-cm")];
    // A first tie and a read are no work: no mark.
    let o = run(&fx, &home, &["status", "--json"], &vars);
    assert_eq!(o.code, 0, "{}", o.all());
    let f = session_file_of(&fx, "sess-cm").unwrap();
    assert!(!f.conductor, "a command that reads is no work");
    assert_eq!((f.space, f.intent), (None, None), "tied to nothing");
    assert!(files::marked_ids(&fx.project()).is_empty());
    // A session tied to nothing acts in no intent: the command that needs one is refused and writes nothing.
    let o = run(
        &fx,
        &home,
        &["ask", "--unit", "U-1", "--title", "Which greeting?"],
        &vars,
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(!session_file_of(&fx, "sess-cm").unwrap().conductor);
    // The same command naming the intent by its flag writes an event to that intent's log that is no
    // human turn, no switch and no cost reading, and gains the conductor mark, in the file and in the
    // list of the state folder.
    let o = run(
        &fx,
        &home,
        &[
            "--intent",
            "first",
            "ask",
            "--unit",
            "U-1",
            "--title",
            "Which greeting?",
        ],
        &vars,
    );
    let f = session_file_of(&fx, "sess-cm").unwrap();
    assert!(f.conductor, "{}", o.all());
    assert_eq!(
        files::marked_ids(&fx.project()),
        vec!["sess-cm".to_string()]
    );
    // The mark is kept by later commands that only read, and a second session has none.
    run(&fx, &home, &["status", "--json"], &vars);
    assert!(session_file_of(&fx, "sess-cm").unwrap().conductor);
    run(
        &fx,
        &home,
        &["status", "--json"],
        &[("BF_SESSION", "sess-other")],
    );
    assert!(!session_file_of(&fx, "sess-other").unwrap().conductor);
    assert_eq!(
        files::marked_ids(&fx.project()),
        vec!["sess-cm".to_string()]
    );
}

#[test]
fn old_files_are_removed_at_a_tie_and_nothing_is_printed() {
    let fx = Fx::new();
    let p = fx.project();
    files::settle_new(&p, "sess-old").unwrap();
    let path = files::path(&p, "sess-old").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(31 * 24 * 3600);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    files::settle_new(&p, "sess-new").unwrap();
    assert!(!path.exists());
    assert!(files::path(&p, "sess-new").unwrap().exists());
}

// ---- the context in every output -------------------------------------------------------------------

fn flat_names(o: &Out) -> (String, String) {
    let j = o.json();
    (
        j["space"].as_str().unwrap_or("").to_string(),
        j["intent"].as_str().unwrap_or("").to_string(),
    )
}

#[test]
fn every_data_form_gives_the_space_and_the_intent() {
    let fx = Fx::new();
    let o = fx.must(&["status", "--json"]);
    assert_eq!(flat_names(&o), ("default".into(), "first".into()));
    let o = fx.must(&["doctor", "--json"]);
    assert_eq!(flat_names(&o), ("default".into(), "first".into()));
    // A refusal names them too, in both forms.
    let o = fx.bf(&["status", "--space", "default", "--intent", "nope", "--json"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json().get("space").is_some());
}

#[test]
fn the_human_form_opens_with_the_context_line_and_a_refusal_names_the_context() {
    let fx = Fx::new();
    let o = fx.must(&["status"]);
    assert_eq!(
        o.stdout.lines().next().unwrap(),
        "space: default  intent: first"
    );
    let o = fx.bf(&["frobnicate"]);
    assert_eq!(o.code, 2);
    assert!(
        o.stderr.contains("space: default  intent: first"),
        "{}",
        o.stderr
    );
}

#[test]
fn a_command_with_no_flag_and_no_id_acts_on_the_workspaces_current_intent() {
    let fx = Fx::new();
    let a = fx.must(&["status", "--json"]);
    let b = fx.must(&["status", "--json", "--intent", "first"]);
    assert_eq!(a.json(), b.json());
}

#[test]
fn a_session_tied_to_nothing_is_named_so_in_every_output() {
    let fx = Fx::new();
    let home = Home::new();
    let vars = [("BF_SESSION", "sess-nothing")];
    let p = fx.project();
    // Every command settles the session, so each check starts from a file tied to nothing.
    let fresh = || files::write(&p, "sess-nothing", &SessionFile::default()).unwrap();
    fresh();
    // The human form opens with the context line for a session tied to no space, exit code 0.
    let o = run(&fx, &home, &["status"], &vars);
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(
        o.stdout.lines().next().unwrap(),
        "space: none  intent: none",
        "{}",
        o.stdout
    );
    fresh();
    // The data form names no space and no intent.
    let o = run(&fx, &home, &["status", "--json"], &vars);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(o.json()["space"].is_null(), "{}", o.stdout);
    assert!(o.json()["intent"].is_null(), "{}", o.stdout);
    // A refusal names it too, in both forms, with exit code 2.
    fresh();
    let o = run(&fx, &home, &["frobnicate"], &vars);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("space: none  intent: none"),
        "{}",
        o.stderr
    );
    fresh();
    let o = run(&fx, &home, &["frobnicate", "--json"], &vars);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.json()["space"].is_null() && o.json()["intent"].is_null());
    // A command that settles the session ties nothing, the workspace having an open intent or not: the
    // session stays tied to nothing and the next output names no intent (D-51).
    fresh();
    let o = run(&fx, &home, &["next", "--json"], &vars);
    assert_ne!(o.code, 1, "{}", o.all());
    let f = session_file_of(&fx, "sess-nothing").unwrap();
    assert_eq!((f.space, f.intent), (None, None), "{}", o.all());
    let o = run(&fx, &home, &["status", "--json"], &vars);
    assert!(o.json()["intent"].is_null(), "{}", o.stdout);
}

#[test]
fn two_sessions_each_keep_their_own_place() {
    // R-4: two sessions that conduct two intents of one workspace, their commands interleaved, each
    // gives the answer it gives when the other does not exist.
    let w = TwoIntents::new();
    let home = Home::new();
    let pa = w.project("default", "alpha");
    for (id, intent) in [("sess-a", "alpha"), ("sess-b", "beta")] {
        files::write(
            &pa,
            id,
            &SessionFile {
                space: Some("default".into()),
                intent: Some(intent.into()),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let ask = |id: &str, args: &[&str]| {
        run_at(&w.root, &w.state_base, &home, args, &[("BF_SESSION", id)])
    };
    let alone_a = ask("sess-a", &["status", "--json"]).json();
    let alone_b = ask("sess-b", &["status", "--json"]).json();
    for _ in 0..2 {
        let a = ask("sess-a", &["status", "--json"]);
        let b = ask("sess-b", &["status", "--json"]);
        assert_eq!(a.code, 0, "{}", a.all());
        assert_eq!(b.code, 0, "{}", b.all());
        assert_eq!(a.json(), alone_a);
        assert_eq!(b.json(), alone_b);
        assert_eq!(a.json()["intent"], "alpha");
        assert_eq!(b.json()["intent"], "beta");
        assert_eq!(a.json()["space"], "default");
    }
    // A switch of one session changes nothing for the other.
    files::switch(
        &pa,
        "sess-a",
        &place("default", Some("beta")),
        Some(Words {
            log: "workspace".into(),
            number: 1,
        }),
    )
    .unwrap();
    // The switch wrote its event to beta's log, so only the count of events differs.
    let mut after = ask("sess-b", &["status", "--json"]).json();
    let mut before = alone_b.clone();
    assert_eq!(
        after["events"].as_u64(),
        Some(before["events"].as_u64().unwrap() + 1)
    );
    after["events"] = serde_json::Value::Null;
    before["events"] = serde_json::Value::Null;
    assert_eq!(after, before);
    assert_eq!(
        ask("sess-a", &["status", "--json"]).json()["intent"],
        "beta"
    );
    // Both sessions keep their files.
    assert_eq!(
        files::read(&pa, "sess-b")
            .unwrap()
            .unwrap()
            .intent
            .as_deref(),
        Some("beta")
    );
}

// ---- the context line first in every output that prints data (D-38) -------------------------------

#[test]
fn every_output_that_prints_data_opens_with_the_context_line() {
    let fx = Fx::tiny_run();
    let ctx = "space: default  intent: first";
    // Every command here must run: a command that fails or prints nothing fails the test, and no
    // command is exempt from the line or from the two fields (the three one-value outputs have a test
    // of their own).
    let cases: &[&[&str]] = &[
        &["status"],
        &["doctor"],
        &["next"],
        &["cost"],
        &["policy", "diff"],
        &["stuck", "--dry-run"],
        &["record", "list", "--kind", "unit"],
        &["record", "get", "U-1"],
        &["questions", "--open"],
        &["checks", "list"],
        &["log", "--tail", "3"],
        &["log", "--verify"],
        &["plan", "check"],
        &["ledger", "impact", "R-1"],
        &["view", "run"],
        &["evidence", "verify", "--unit", "U-1"],
    ];
    for args in cases {
        let o = fx.bf(args);
        assert!(
            o.code == 0 || (o.code == 2 && args[0] == "evidence"),
            "{args:?} did not run: {}",
            o.all()
        );
        if args[0] == "view" {
            // `bf view` prints data in one form only: an object with the two fields.
            let j = o.json();
            assert_eq!(
                (&j["space"], &j["intent"]),
                (&"default".into(), &"first".into())
            );
            continue;
        }
        assert_eq!(
            o.stdout.lines().next().unwrap_or_default(),
            ctx,
            "{args:?}: {}",
            o.stdout
        );
        let mut j = args.to_vec();
        j.push("--json");
        let o = fx.bf(&j);
        assert!(o.code == 0 || o.code == 2, "{j:?}: {}", o.all());
        let v: serde_json::Value = serde_json::from_str(&o.stdout)
            .unwrap_or_else(|e| panic!("{j:?} prints no data form: {e}: {}", o.stdout));
        assert!(v.is_object(), "{j:?} is not an object: {}", o.stdout);
        assert_eq!(v["space"], "default", "{j:?}: {}", o.stdout);
        assert_eq!(v["intent"], "first", "{j:?}: {}", o.stdout);
        if ["record list", "log", "questions"]
            .contains(&args[..args.len().min(2)].join(" ").as_str())
            || args[0] == "log" && args.len() > 1 && args[1] == "--tail"
        {
            assert!(v["items"].is_array(), "{j:?}: {}", o.stdout);
        }
    }
    // One event printed whole carries the two fields too, and a record read with `get` goes back
    // through `put`, which ignores the two fields and stores a record free of them.
    let o = fx.must(&["log", "--whole", "1"]);
    assert_eq!(o.json()["space"], "default", "{}", o.stdout);
    let rec = fx.must(&["record", "get", "U-1", "--json"]).json();
    assert_eq!(
        (&rec["space"], &rec["intent"]),
        (&"default".into(), &"first".into())
    );
    let f = fx.root.join("round-trip.json");
    fs::write(&f, rec.to_string()).unwrap();
    let o = fx.bf(&["record", "put", "unit", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.all());
    let stored = fs::read_to_string(
        fs::read_dir(fx.root.join("factory/records"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .find(|p| p.file_stem().unwrap() == "U-1")
            })
            .ok()
            .flatten()
            .expect("the stored record"),
    )
    .unwrap();
    assert!(
        !stored.contains("space") && !stored.contains("intent"),
        "{stored}"
    );
    let o = fx.must(&[
        "ask",
        "--unit",
        "U-1",
        "--title",
        "Which greeting?",
        "--json",
    ]);
    assert_eq!(o.json()["space"], "default", "{}", o.stdout);
    assert!(o.json()["items"].is_array(), "{}", o.stdout);
    // The ledger's gaps in the data form carry the fields too.
    let o = fx.bf(&["ledger", "check", "--json"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert_eq!(o.json()["space"], "default", "{}", o.stdout);
    assert_eq!(o.json()["intent"], "first", "{}", o.stdout);
    // The status line is one line that begins with the names (S-23).
    let o = fx.must(&["progress"]);
    assert!(o.stdout.starts_with("default/first"), "{}", o.stdout);
}

#[test]
fn an_output_that_is_one_value_keeps_the_value_alone_and_gives_the_fields_in_data() {
    let fx = Fx::tiny_run();
    let o = fx.must(&["id", "new", "question"]);
    assert_eq!(o.stdout.trim().lines().count(), 1, "{}", o.stdout);
    assert!(o.stdout.trim().starts_with("Q-"), "{}", o.stdout);
    let o = fx.must(&["id", "new", "question", "--json"]);
    assert_eq!(o.json()["space"], "default");
    assert_eq!(o.json()["intent"], "first");
}

#[test]
fn the_three_one_value_outputs_stay_exempt_in_human_form_and_carry_the_fields_in_data() {
    // The human decided: `bf brief`, `bf id new` and `bf gate open` print their one value alone.
    let fx = Fx::tiny_run();
    let o = fx.must(&["brief", "U-1", "--role", "builder"]);
    assert_eq!(o.stdout.trim().lines().count(), 1, "{}", o.stdout);
    assert!(Path::new(o.stdout.trim()).is_file(), "{}", o.stdout);
    let o = fx.must(&["brief", "U-1", "--role", "builder", "--json"]);
    assert_eq!(o.json()["space"], "default");
    assert_eq!(o.json()["intent"], "first");
    let o = fx.must(&["id", "new", "question"]);
    assert_eq!(o.stdout.trim().lines().count(), 1, "{}", o.stdout);
    let fx = Fx::new();
    let o = fx.must(&["gate", "open", "architecture"]);
    assert_eq!(o.stdout.trim(), "architecture-r1", "{}", o.stdout);
}

// ---- the state folder (D-48, C-3, S-20) -----------------------------------------------------------

/// Run the engine with exactly the state variables given (`None` leaves one unset).
fn run_state(
    fx: &Fx,
    account_home: Option<&Path>,
    bf_state: Option<&Path>,
    xdg: Option<&Path>,
    home_var: Option<&Path>,
    args: &[&str],
) -> Out {
    let mut c = Command::new(bin());
    c.env_remove("BF_STATE_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("HOME")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION");
    c.env(
        "BF_TEST_ACCOUNT_HOME",
        account_home.map(|p| p.as_os_str()).unwrap_or_default(),
    );
    if let Some(p) = bf_state {
        c.env("BF_STATE_HOME", p);
    }
    if let Some(p) = xdg {
        c.env("XDG_STATE_HOME", p);
    }
    if let Some(p) = home_var {
        c.env("HOME", p);
    }
    let o = c
        .args(args)
        .current_dir(&fx.root)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

fn state_spared(run: impl Fn(&[&str]) -> Out, doctor_only: bool) {
    let d = run(&["doctor", "--json"]);
    assert!(
        d.json()["checks"].is_array(),
        "doctor is spared: {}",
        d.all()
    );
    let s = run(&["status"]);
    if doctor_only {
        assert_eq!(s.code, 2, "status is refused: {}", s.all());
        assert!(s.stderr.contains("no home for this user id"), "{}", s.all());
    } else {
        // `bf status` is spared the refusal of the missing key (it may meet another refusal, of the
        // policy accepted in the state folder that is empty here).
        assert!(!s.stderr.contains("holds no key"), "{}", s.all());
        assert!(
            !s.stderr.contains("on this machine in the state"),
            "{}",
            s.all()
        );
    }
}

#[test]
fn a_state_folder_with_no_key_is_refused_and_names_the_variable_that_chose_it() {
    let fx = Fx::tiny_run();
    let empty = tempfile::tempdir().unwrap();
    let acct = tempfile::tempdir().unwrap();
    let o = run_state(
        &fx,
        Some(acct.path()),
        Some(empty.path()),
        None,
        None,
        &["next"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stderr.contains("BF_STATE_HOME"), "{}", o.stderr);
    assert!(
        o.stderr.contains(&empty.path().display().to_string()),
        "{}",
        o.stderr
    );
    assert!(o.stderr.contains("own terminal"), "{}", o.stderr);
    // Nothing was written, and no key was made.
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);
    state_spared(
        |a| run_state(&fx, Some(acct.path()), Some(empty.path()), None, None, a),
        false,
    );
    let o = run_state(
        &fx,
        Some(acct.path()),
        None,
        Some(empty.path()),
        None,
        &["next", "--json"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(o.stdout.contains("XDG_STATE_HOME"), "{}", o.stdout);
    assert!(
        o.stdout
            .contains(&empty.path().join("blackfactory").display().to_string()),
        "{}",
        o.stdout
    );
}

#[test]
fn a_missing_key_under_the_accounts_home_names_the_second_folder_only_when_home_differs() {
    let fx = Fx::tiny_run();
    let acct = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let o = run_state(
        &fx,
        Some(acct.path()),
        None,
        None,
        Some(other.path()),
        &["next"],
    );
    assert_eq!(o.code, 2, "{}", o.all());
    let second = other
        .path()
        .join(".local/state/blackfactory")
        .display()
        .to_string();
    assert!(o.stderr.contains(&second), "{}", o.stderr);
    assert!(
        o.stderr.contains(
            &acct
                .path()
                .join(".local/state/blackfactory")
                .display()
                .to_string()
        ),
        "{}",
        o.stderr
    );
    // The second folder is only named: nothing was made there.
    assert!(!other.path().join(".local").exists());
    state_spared(
        |a| run_state(&fx, Some(acct.path()), None, None, Some(other.path()), a),
        false,
    );
    // HOME unset: no second folder and no step about variables; the key is not on this machine.
    let o = run_state(&fx, Some(acct.path()), None, None, None, &["next"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr
            .contains("no key of this project is on this machine"),
        "{}",
        o.stderr
    );
    assert!(!o.stderr.contains("BF_STATE_HOME"), "{}", o.stderr);
    assert!(o.stderr.contains("bf head accept"), "{}", o.stderr);
    assert!(!acct.path().join(".local").exists());
    // HOME equal to the account's home reads the same.
    let o = run_state(
        &fx,
        Some(acct.path()),
        None,
        None,
        Some(acct.path()),
        &["next"],
    );
    assert!(
        o.stderr
            .contains("no key of this project is on this machine"),
        "{}",
        o.stderr
    );
}

#[test]
fn no_state_folder_at_all_is_refused_and_only_doctor_is_spared() {
    let fx = Fx::tiny_run();
    // The test variable set and empty: the account database gives no home; no state variable.
    let o = run_state(&fx, None, None, None, None, &["next"]);
    assert_eq!(o.code, 2, "{}", o.all());
    assert!(
        o.stderr.contains("no home for this user id"),
        "{}",
        o.stderr
    );
    assert!(o.stderr.contains("BF_STATE_HOME"), "{}", o.stderr);
    state_spared(|a| run_state(&fx, None, None, None, None, a), true);
}

// ---- the two switching commands from a working copy (C-3, D-51) -----------------------------------

#[test]
fn the_switching_commands_are_refused_from_a_working_copy() {
    let fx = Fx::tiny_run();
    let wc = fx.project().work_dir().join("U-1");
    fs::create_dir_all(&wc).unwrap();
    for args in [
        &["intent", "use", "first", "--quote", "go on with first"][..],
        &["space", "use", "default", "--quote", "the default space"],
    ] {
        let o = fx.bf_in(&wc, args);
        assert_eq!(o.code, 2, "{}", o.all());
        assert!(
            o.stderr.contains("working copy of U-1") && o.stderr.contains("nothing was written"),
            "{}",
            o.stderr
        );
    }
    // The tie call refuses it too, whoever calls it.
    let _g = std::env::set_current_dir(&wc);
    let r = files::switch(
        &fx.project(),
        "sess-wc",
        &place("default", Some("first")),
        None,
    );
    let _ = std::env::set_current_dir(&fx.root);
    assert!(r.is_err());
}

/// The commands that need an intent, each with the arguments that would act on the intent in hand.
fn commands_that_need_an_intent() -> Vec<Vec<&'static str>> {
    vec![
        vec!["ask", "--unit", "U-1", "--title", "Which greeting?"],
        vec!["questions"],
        vec!["stuck"],
        vec!["cost"],
        vec!["audit"],
        vec!["view"],
        vec!["page"],
        vec!["id", "unit"],
        vec!["absent", "status"],
        vec!["repo"],
    ]
}

#[test]
fn a_session_tied_to_nothing_writes_nothing_to_any_intent_and_is_refused_with_the_steps() {
    let fx = Fx::tiny_run();
    let home = Home::new();
    let vars = [("BF_SESSION", "sess-untied")];
    let p = fx.project();
    let before = intent_count(&p);
    for cmd in commands_that_need_an_intent() {
        // No session file, then a file with no space and no intent, then a file with a space and no
        // intent: each is a session that works in no intent.
        for file in [
            None,
            Some(SessionFile::default()),
            Some(SessionFile {
                space: Some("default".into()),
                ..Default::default()
            }),
        ] {
            let _ = fs::remove_file(files::path(&p, "sess-untied").unwrap());
            if let Some(f) = &file {
                files::write(&p, "sess-untied", f).unwrap();
            }
            let o = run(&fx, &home, &cmd, &vars);
            assert_eq!(o.code, 2, "{cmd:?} {file:?}: {}", o.all());
            assert!(
                o.stderr.contains("bf intent use") && o.stderr.contains("--quote"),
                "{cmd:?} {file:?} names the steps: {}",
                o.stderr
            );
            assert_eq!(
                intent_count(&p),
                before,
                "{cmd:?} {file:?} wrote to an intent's log"
            );
            assert!(
                session_file_of(&fx, "sess-untied").is_none_or(|f| !f.conductor),
                "{cmd:?} {file:?}"
            );
        }
    }
    // The same command, naming the intent by its flag, acts there and the session gains the mark.
    let o = run(
        &fx,
        &home,
        &[
            "--intent",
            "first",
            "ask",
            "--unit",
            "U-1",
            "--title",
            "Which greeting?",
        ],
        &vars,
    );
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(intent_count(&p), before + 1);
}

#[test]
fn the_commands_that_only_read_still_answer_for_a_session_tied_to_nothing() {
    let fx = Fx::tiny_run();
    let home = Home::new();
    let vars = [("BF_SESSION", "sess-untied-read")];
    for cmd in [
        vec!["status", "--json"],
        vec!["progress", "--json"],
        vec!["next", "--json"],
        vec!["doctor", "--json"],
        vec!["log"],
        vec!["policy", "diff"],
    ] {
        let o = run(&fx, &home, &cmd, &vars);
        assert!(o.code != 2, "{cmd:?}: {}", o.all());
        assert!(!o.stderr.contains("bf intent use"), "{cmd:?}: {}", o.stderr);
    }
    // What reads an intent's own log, or decides, needs an intent: refused with the steps (F-923, F-924).
    for cmd in [
        vec!["log", "--verify"],
        vec!["log", "--whole", "1"],
        vec!["head", "accept"],
    ] {
        let o = run(&fx, &home, &cmd, &vars);
        assert_eq!(o.code, 2, "{cmd:?}: {}", o.all());
    }
}
