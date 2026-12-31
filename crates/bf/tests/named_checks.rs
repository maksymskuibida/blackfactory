//! The checks that are registered by name: who registers one, what the engine takes as one, and for every command that
//! registers, runs or reads one what it says of a receipt that was changed in each way a receipt can be.

use crate::common;
use crate::verify_final::items;
use bf::context::caller::Caller;
use bf::statecache::Cx;
use bf::verify::record::{record, Handed, Recorded};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const DESIGN: &str = "# Design\n\n## Requirements\n\n- N-1 | promise | The page loads in a second.\n";
/// The session that `Fx::in_harness` speaks for.
const MAIN: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";

fn who(session: &str) -> Caller {
    Caller {
        session: session.into(),
        agent: String::new(),
        agent_type: String::new(),
    }
}

/// An intent with an approved design.
fn project() -> Fx {
    let fx = Fx::light_intent();
    designed(&fx);
    fx
}

fn designed(fx: &Fx) {
    let p = fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    fx.commit_all("the design");
    let mut cx = Cx::new(&p);
    bf::flowcmd::gate::open(&mut cx, "design", "design", None).unwrap();
    bf::run::page_set(&p, "gate-design", "https://example.com/p").unwrap();
    assert_eq!(fx.human("I approve the design.").code, 0);
    let word = bf::flowcmd::word::WordIn {
        quote: "I approve the design".into(),
        gate: Some(("design".into(), vec![])),
        ..Default::default()
    };
    bf::flowcmd::word::record(&mut Cx::new(&p), &word).unwrap();
}

fn start(fx: &Fx, asker: &str) -> String {
    bf::verify::start::start(&mut Cx::new(&fx.project()), &who(asker), &[]).unwrap().token
}

fn add<'a>(name: &'a str, argv: &[&'a str]) -> Vec<&'a str> {
    [&["check", "add", name, "--why", "It shows the page.", "--"], argv].concat()
}

/// The main session runs a command, and it goes through.
fn main_does(fx: &Fx, args: &[&str]) -> String {
    fx.shows(args).stdout
}

/// Somebody runs a command as the harness runs it, and it is refused with the four parts.
fn no(fx: &Fx, agent: &str, args: &[&str]) -> String {
    let o = fx.in_harness(agent, args);
    assert_eq!(o.code, 2, "{args:?}: {}", o.all());
    assert_four_parts(&o.stderr);
    o.stderr
}

fn lines(fx: &Fx, kind: &str) -> Vec<Value> {
    let log = bf::events::load_log(&fx.project()).unwrap();
    assert!(log.chain_ok);
    log.events.into_iter().filter(|e| e["kind"] == kind).collect()
}

fn append(fx: &Fx, kind: &str, line: Value) {
    bf::context::record::append(&fx.project(), kind, line).unwrap();
}

/// The verifier records one item with this proof.
fn records_as(fx: &Fx, session: &str, token: &str, proof: &str) -> Recorded {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, format!("- N-1 | pass | It loads.\n  {proof}\n")).unwrap();
    let dirs = [fx.root.display().to_string()];
    let handed = Handed {
        token,
        file: &file,
        dirs: &dirs,
    };
    record(&mut Cx::new(&fx.project()), &who(session), &handed).unwrap()
}

fn records(fx: &Fx, token: &str, proof: &str) -> Recorded {
    records_as(fx, "verifier", token, proof)
}

/// The rows of a section of the page of a gate, opened now, each as one text.
fn page(fx: &Fx, gate: &str, kind: &str, section: &str) -> Vec<String> {
    let opened = bf::flowcmd::gate::open(&mut Cx::new(&fx.project()), gate, kind, None).unwrap();
    let data: Value = serde_json::from_str(&fs::read_to_string(opened.data_json).unwrap()).unwrap();
    items(&data, section).into_iter().map(Value::to_string).collect()
}

// ---- who registers ----

#[test]
fn only_the_main_session_registers_takes_off_and_declines() {
    let fx = project();
    let token = start(&fx, "asker");
    let ask = ["check", "ask", "wish", "--token", &token, "--why", "x", "--", "true"];
    assert_eq!(fx.in_harness("verifier-1", &ask).code, 0);
    main_does(&fx, &add("tests", &["true"]));
    let changes: [&[&str]; 3] = [
        &["check", "add", "more", "--why", "x", "--", "true"],
        &["check", "drop", "tests", "--why", "x"],
        &["check", "decline", "wish", "--why", "x"],
    ];
    for args in changes {
        // An agent of the main session.
        assert!(no(&fx, "builder-1", args).contains("you work under another"), "{args:?}");
        // Nobody the guard named, as from a script or a terminal.
        assert!(fx.refused(args).stderr.contains("cannot tell who asks"), "{args:?}");
        // The human's words are no way round it.
        let quoted = [&args[..3], &["--quote", "I approve the design."], &args[3..]].concat();
        no(&fx, "builder-1", &quoted);
    }
    // A session that another one started, and a session that the main session named to set rules.
    let brief = "Task (from the session that started this one):\n\nBuild the parser.";
    let said = json!({"session_id": "worker", "cwd": fx.root, "prompt": brief});
    assert_eq!(fx.bf_stdin(&fx.root, &["human-turn"], &said.to_string()).code, 0);
    main_does(&fx, &["hooks", "setter", "add", "setter-1"]);
    for session in ["worker", "setter-1"] {
        let line = "bf check add more --why x -- true";
        let call = json!({"session_id": session, "cwd": fx.root, "hook_event_name": "PreToolUse",
            "tool_name": "Bash", "tool_use_id": "t", "tool_input": {"command": line}});
        assert_eq!(fx.bf_stdin(&fx.root, &["guard"], &call.to_string()).code, 0);
        let env = [("CLAUDE_CODE_SESSION_ID", session)];
        let o = fx.bf_env(&fx.root, changes[0], "", &env);
        assert!(o.code == 2 && o.stderr.contains("you work under another"), "{session}: {}", o.all());
    }
    assert_eq!(lines(&fx, "check.added").len(), 1);
    assert!(lines(&fx, "check.dropped").is_empty() && lines(&fx, "check.declined").is_empty());
    for args in &changes {
        main_does(&fx, args);
    }
    assert_eq!(lines(&fx, "check.added")[1]["by"], MAIN);
}

#[test]
fn the_pass_of_the_main_session_is_for_the_very_words_it_ran() {
    let fx = project();
    fx.call_under_way("", &add("tests", &["cargo", "test"]), "");
    for other in [&["true"][..], &["cargo", "test", "x"], &["cargo test"], &["cargo"]] {
        let o = fx.refused(&add("tests", other));
        assert!(o.stderr.contains("cannot tell who asks"), "{other:?}: {}", o.all());
    }
    fx.refused(&add("other", &["cargo", "test"]));
    fx.must(&add("tests", &["cargo", "test"]));
    // A word that the shell changes on its way is not the word that the guard saw.
    let line = "bf check add more --why x -- $CMD";
    let call = json!({"session_id": MAIN, "cwd": fx.root, "hook_event_name": "PreToolUse",
        "tool_name": "Bash", "tool_use_id": "t", "tool_input": {"command": line}});
    assert_eq!(fx.bf_stdin(&fx.root, &["guard"], &call.to_string()).code, 0);
    fx.refused(&["check", "add", "more", "--why", "x", "--", "true"]);
}

// ---- what is taken as a check ----

#[test]
fn a_command_whose_steps_a_reader_cannot_see_is_no_check() {
    let fx = project();
    let token = start(&fx, "asker");
    let cases: [(&[&str], &str); 19] = [
        (&[], "no command was given"),
        (&["true", "&&", "true"], "without a shell"),
        (&["true", "|", "cat"], "without a shell"),
        (&["true;", "false"], "without a shell"),
        (&["printf", "a\nb"], "line break"),
        (&["cargo", "test", "\u{202e}tset"], "does not see"),
        (&["cargo", "\u{1b}[8mtest"], "does not see"),
        (&["sh", "-c", "true"], "hands a text to a shell"),
        (&["bash", "-ec", "true"], "hands a text to a shell"),
        (&["env", "A=1", "sh", "-c", "true"], "hands a text to a shell"),
        (&["timeout", "5", "nice", "sh", "-c", "true"], "hands a text to a shell"),
        (&["xargs", "sh", "-c", "true"], "hands a text to a shell"),
        (&["/bin/true"], "outside the repository"),
        (&["sh", "/tmp/x.sh"], "outside the repository"),
        (&["sh", "~/x.sh"], "outside the repository"),
        (&["sh", "../x.sh"], "outside the repository"),
        (&["bf", "human-turn"], "guard refuses"),
        (&["env", "bf", "hook", "ask-answer"], "guard refuses"),
        (&["rm", "-rf", "factory/spaces/default/intents/first/log"], "guard refuses"),
    ];
    for (argv, why) in cases {
        // The guard may stop the call itself, so the words go to the command alone.
        let call = json!({"argv": argv});
        let given = bf::verify::checks::Named {
            name: "x",
            repo: None,
            argv: &argv.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
            why: "x",
        };
        let p = fx.project();
        for said in [
            bf::verify::checks::add(&mut Cx::new(&p), &given, MAIN, &bf::guard::no_to),
            bf::verify::checks::ask(&mut Cx::new(&p), 1, &given, "verifier", &bf::guard::no_to),
        ] {
            let said = said.expect_err(&call.to_string()).to_string();
            assert!(said.contains(why), "{argv:?}: {said}");
        }
    }
    assert!(lines(&fx, "check.added").is_empty() && lines(&fx, "check.asked").is_empty());
    // A script of the repository, a program by its name, and words that only look like a path.
    for (i, argv) in [&["sh", "check.sh"][..], &["cargo", "test", "-c"], &["grep", "-r", "a/../b", "src"]].iter().enumerate() {
        main_does(&fx, &add(&format!("c{i}"), argv));
    }
    let _ = token;
}

#[test]
fn a_command_that_poses_as_the_human_is_refused_again_when_it_runs() {
    let fx = project();
    let token = start(&fx, "asker");
    // As a line that an engine without this rule wrote.
    registered(&fx.project(), "poses", &["env", "bf", "human-turn"]);
    let o = fx.refused(&["verify", "run", "--token", &token, "poses"]);
    assert!(o.stderr.contains("guard refuses"), "{}", o.all());
    fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "poses"]);
    fx.must(&["duty", "add", "own", "--for", "everyone", "--proof", "check", "--why", "x"]);
    for args in [&["duty", "run", "d"][..], &["duty", "run", "own", "--", "env", "bf", "human-turn"]] {
        let o = fx.refused(args);
        assert!(o.stderr.contains("guard refuses"), "{args:?}: {}", o.all());
    }
    assert!(bf::evidence::load_receipts(&fx.project()).unwrap().is_empty());
}

#[test]
fn a_verifier_and_a_worker_bring_no_command_of_their_own() {
    let fx = project();
    let token = start(&fx, "asker");
    main_does(&fx, &add("tests", &["true"]));
    for more in [&["--", "true"][..], &["--repo", "x"]] {
        let run = [&["verify", "run", "--token", &token, "tests"], more].concat();
        assert!(fx.refused(&run).stderr.contains("by its name alone"), "{more:?}");
    }
    let o = fx.refused(&["verify", "run", "--token", &token, "other"]);
    assert!(o.stderr.contains("bf check ask other"), "{}", o.all());
    fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--firm", "--why", "x", "--check", "tests"]);
    fx.refused(&["duty", "run", "d", "--", "true"]);
    let o = fx.refused(&["duty", "add", "e", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "nothing"]);
    assert!(o.stderr.contains("no check of that name"), "{}", o.all());
    // A check that a duty names stays, and a name that is taken too.
    assert!(no(&fx, "", &["check", "drop", "tests", "--why", "x"]).contains("these duties name it: d"));
    assert!(no(&fx, "", &add("tests", &["false"])).contains("the name is taken"));
}

// ---- the table ----

/// A project with the check `works` of the main session, a duty that names it, a verification under way, a receipt of the
/// check for the verification and one for the duty.
struct Table {
    fx: Fx,
    token: String,
}

impl Table {
    fn new() -> Table {
        let fx = project();
        fs::create_dir_all(fx.project().layout.jobs_dir()).unwrap();
        fs::write(fx.project().layout.jobs_dir().join("j"), "Do it.\n").unwrap();
        main_does(&fx, &add("works", &["test", "-e", "seed.txt"]));
        main_does(&fx, &add("other", &["true"]));
        fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--firm", "--why", "x", "--check", "works"]);
        fs::write(fx.root.join("seed.txt"), "seed\n").unwrap();
        fx.commit_all("the state");
        let token = start(&fx, "asker");
        fx.must(&["verify", "run", "--token", &token, "works"]);
        fx.must(&["duty", "run", "d"]);
        // A run of another check, which one of the changes puts in the place of the first.
        fx.must(&["verify", "run", "--token", &token, "other"]);
        Table { fx, token }
    }

    fn receipt(&self, n: u32) -> PathBuf {
        self.fx.project().receipts_dir().join(format!("rc-{n:05}.toml"))
    }

    fn edit(&self, was: &str, now: &str) {
        for n in [1, 2] {
            let text = fs::read_to_string(self.receipt(n)).unwrap();
            assert!(text.contains(was), "{was}: {text}");
            fs::write(self.receipt(n), text.replacen(was, now, 1)).unwrap();
        }
    }

    /// The check goes with a line of another machine, where no duty named it.
    fn dropped(&self) {
        let line = json!({"name": "works", "why": "It went there.", "by": "elsewhere"});
        append(&self.fx, "check.dropped", line);
    }
}

/// What each command says once the receipts were changed in one way.
struct Row {
    way: &'static str,
    change: fn(&Table),
    /// `verify record`: why the receipt does not count, or nothing when it does.
    record: &'static str,
    /// `duty list`: the same for the receipt of the duty.
    duty: &'static str,
    /// The final page: what is said when the change comes after the record. The record itself stands.
    after: &'static str,
    /// `verify run` and `duty run`: why the check does not run, or nothing when it does.
    run: &'static str,
    /// Whether `check list` shows the check as it was registered.
    listed: bool,
}

const SEAL: &str = "its seal does not hold";

const TABLE: [Row; 14] = [
    Row { way: "nothing is changed", change: |_| {}, record: "", duty: "", after: "", run: "", listed: true },
    Row {
        way: "it is removed",
        change: |t| (1..=2).for_each(|n| fs::remove_file(t.receipt(n)).unwrap()),
        record: "there is no receipt",
        duty: "no proof yet",
        after: "are missing",
        run: "",
        listed: true,
    },
    Row {
        way: "it is no receipt any more",
        change: |t| (1..=2).for_each(|n| fs::write(t.receipt(n), "x [").unwrap()),
        record: "there is no receipt",
        duty: "no proof yet",
        after: "cannot be read",
        run: "",
        listed: true,
    },
    Row {
        way: "its command is edited",
        change: |t| t.edit("command = \"test -e seed.txt\"", "command = \"cargo test\""),
        record: "seal of rc-00001 does not hold",
        duty: SEAL,
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "a word of its command is edited",
        change: |t| t.edit("\"seed.txt\"", "\"other.txt\""),
        record: "seal of rc-00001 does not hold",
        duty: SEAL,
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "its name is edited",
        change: |t| t.edit("check = \"", "check = \"x"),
        record: "seal of rc-00001 does not hold",
        duty: SEAL,
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "the line of its check is edited",
        change: |t| t.edit("check_line = \"", "check_line = \"0"),
        record: "seal of rc-00001 does not hold",
        duty: SEAL,
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "its exit code is edited",
        change: |t| t.edit("exit = 0", "exit = 1"),
        record: "seal of rc-00001 does not hold",
        duty: SEAL,
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "the receipt of another check takes its place",
        change: |t| {
            let text = fs::read_to_string(t.receipt(3)).unwrap();
            for n in [1, 2] {
                fs::write(t.receipt(n), text.replace("rc-00003", &format!("rc-{n:05}"))).unwrap();
            }
        },
        record: "seal of rc-00001 does not hold",
        duty: "no proof yet",
        after: "their seal does not hold",
        run: "",
        listed: true,
    },
    Row {
        way: "a link stands in its place",
        change: |t| {
            for n in [1, 2] {
                let copy = t.receipt(n).with_extension("copy");
                fs::rename(t.receipt(n), &copy).unwrap();
                std::os::unix::fs::symlink(copy.file_name().unwrap(), t.receipt(n)).unwrap();
            }
        },
        record: "",
        duty: "",
        after: "a link stands in their place",
        run: "",
        listed: true,
    },
    Row {
        way: "its check is taken off",
        change: |t| t.dropped(),
        record: "was taken off after the run",
        duty: "its check was taken off after it",
        after: "Its check was taken off since",
        run: "no check of that name is registered",
        listed: false,
    },
    Row {
        way: "its check is taken off and registered again",
        change: |t| {
            t.dropped();
            registered(&t.fx.project(), "works", &["test", "-e", "seed.txt"]);
        },
        record: "was taken off after the run",
        duty: "its check was taken off after it",
        after: "Its check was taken off since",
        run: "",
        listed: true,
    },
    Row {
        way: "another machine registered another command under the name",
        change: |t| registered(&t.fx.project(), "works", &["true"]),
        record: "two machines registered different commands",
        duty: "two machines registered different commands",
        after: "different commands under its name since",
        run: "two machines registered different commands",
        listed: true,
    },
    Row {
        way: "another machine registered the same command under the name",
        change: |t| {
            let line = lines(&t.fx, "check.added").remove(0);
            let line = json!({"name": "works", "repo": line["repo"], "argv": line["argv"], "why": "x", "by": "y"});
            append(&t.fx, "check.added", line);
        },
        record: "",
        duty: "",
        after: "",
        run: "",
        listed: true,
    },
];

/// The commands that read a receipt, before a record rests on it.
fn before_the_record(row: &Row) {
    let t = Table::new();
    (row.change)(&t);
    let (fx, way) = (&t.fx, row.way);
    let has = |all: &str, said: &str| assert!(all.contains(said), "{way}: {said}: {all}");

    // `check list` reads the log and no receipt.
    let list = fx.must(&["check", "list"]).stdout;
    assert_eq!(list.lines().any(|l| l.starts_with("works: `test -e seed.txt`")), row.listed, "{way}: {list}");

    // `duty list`, `job handback` and `next` agree on the duty.
    let duties = fx.must(&["duty", "list"]).stdout;
    let next = main_does(fx, &["next"]);
    let back = fx.bf(&["job", "handback", "j"]);
    let is_open = !row.duty.is_empty();
    assert_eq!(next.contains("Show the duty d"), is_open, "{way}: {next}");
    assert_eq!(back.code, if is_open { 2 } else { 0 }, "{way}: {}", back.all());
    match is_open {
        true => has(&duties, row.duty),
        false => has(&duties, "exit 0"),
    }
    let contested = row.run.contains("two machines");
    assert_eq!(next.contains("Two machines registered"), contested, "{way}: {next}");

    // `check add`, `check drop` and `duty add` go by the lines that stand, and a changed receipt opens no way round.
    let gone = !row.listed;
    let o = fx.in_harness("", &add("works", &["true"]));
    assert_eq!(o.code == 0, gone, "{way}: {}", o.all());
    if !gone && !contested {
        has(&no(fx, "", &["check", "drop", "works", "--why", "x"]), "these duties name it: d");
    }

    // `verify record`, and the refusal of the final gate that rests on it.
    let done = records(fx, &t.token, "receipts: rc-00001");
    assert_eq!(done.passing, row.record.is_empty() && !gone, "{way}: {done:?}");
    has(&done.why.join("\n"), row.record);
    let counted = lines(fx, "verify.recorded").remove(0)["checks"].clone();
    assert_eq!(counted.as_array().unwrap().len(), usize::from(done.passing), "{way}: {counted}");
    let shown = fx.must(&["verify", "show"]).stdout;
    has(&shown, if done.passing { "every promise passed" } else { "pass without proof" });
    let gate = fx.bf(&["gate", "open", "done", "--kind", "final"]);
    assert_eq!(gate.code, if done.passing { 0 } else { 2 }, "{way}: {}", gate.all());
}

/// The commands that run a check, and what they write counts again.
fn runs_again(row: &Row) {
    let t = Table::new();
    (row.change)(&t);
    let (fx, way) = (&t.fx, row.way);
    let runs: [&[&str]; 2] = [
        &["verify", "run", "--json", "--token", &t.token, "works"],
        &["duty", "run", "d"],
    ];
    if !row.run.is_empty() {
        for args in [&["verify", "run", "--token", &t.token, "works"][..], runs[1]] {
            let o = fx.refused(args);
            assert!(o.stderr.contains(row.run), "{way}: {}", o.all());
        }
        return;
    }
    let made = fx.must(runs[0]).json();
    fx.must(runs[1]);
    fx.must(&["job", "handback", "j"]);
    let done = records(fx, &t.token, &format!("receipts: {}", made["id"].as_str().unwrap()));
    assert!(done.passing, "{way}: {done:?}");
}

/// The change comes after the record: the record stands, and the final page says what became of the receipt.
fn after_the_record(row: &Row) {
    let t = Table::new();
    let done = records(&t.fx, &t.token, "receipts: rc-00001");
    assert!(done.passing, "{}: {done:?}", row.way);
    (row.change)(&t);
    let opened = bf::flowcmd::gate::open(&mut Cx::new(&t.fx.project()), "done", "final", None).unwrap();
    let data = fs::read_to_string(opened.data_json).unwrap();
    assert!(data.contains(row.after), "{}: {}: {data}", row.way, row.after);
    if row.after.is_empty() {
        assert!(!data.contains("Caution") && !data.contains("since."), "{}: {data}", row.way);
    }
}

macro_rules! table {
    ($($name:ident: $rows:expr,)*) => {
        $(mod $name {
            use super::*;

            #[test]
            fn what_reads_a_receipt() {
                TABLE[$rows].iter().for_each(before_the_record);
            }

            #[test]
            fn what_runs_a_check() {
                TABLE[$rows].iter().for_each(runs_again);
            }

            #[test]
            fn what_the_final_page_says_after_the_record() {
                TABLE[$rows].iter().for_each(after_the_record);
            }
        })*
    };
}

table! {
    rows_1: 0..4,
    rows_2: 4..8,
    rows_3: 8..11,
    rows_4: 11..14,
}

// ---- receipts and who made them ----

#[test]
fn the_session_that_records_did_not_register_the_check_unless_it_asked_for_the_verification() {
    for (asker, passes) in [("asker", false), (MAIN, true)] {
        let fx = project();
        main_does(&fx, &add("works", &["true"]));
        let token = start(&fx, asker);
        fx.must(&["verify", "run", "--token", &token, "works"]);
        // The asker itself never records. An agent of it does, and it registered nothing.
        let agent = Caller {
            session: MAIN.into(),
            agent: "verifier-1".into(),
            agent_type: "verifier".into(),
        };
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("results.md");
        fs::write(&file, "- N-1 | pass | It loads.\n  receipts: rc-00001\n").unwrap();
        let handed = Handed {
            token: &token,
            file: &file,
            dirs: &[],
        };
        let done = record(&mut Cx::new(&fx.project()), &agent, &handed).unwrap();
        assert_eq!(done.passing, passes, "{asker}: {done:?}");
        assert_eq!(done.why.join(" ").contains("your own session registered"), !passes, "{done:?}");
    }
}

#[test]
fn a_receipt_of_another_verification_or_of_a_duty_proves_nothing() {
    let t = Table::new();
    let done = records(&t.fx, &t.token, "receipts: rc-00002");
    assert!(!done.passing && done.why[0].contains("made for a duty"), "{done:?}");
    let token = start(&t.fx, "asker");
    let done = records(&t.fx, &token, "receipts: rc-00001");
    assert!(!done.passing && done.why[0].contains("another verification"), "{done:?}");
}

/// How things stand when the records of the log were written by an engine that let the verifier bring its command: they
/// name no line of a check.
fn standing_of_an_older_record(fx: &Fx) -> bf::flow::decide::Standing {
    let mut cx = Cx::new(&fx.project());
    let want = bf::flowcmd::gather::Want { content: true };
    let mut g = bf::flowcmd::gather::gather(&mut cx, None, want).unwrap();
    let mut lines = bf::events::load_log(&fx.project()).unwrap().events;
    for l in lines.iter_mut().filter(|l| l["kind"] == "verify.recorded") {
        assert!(l.as_object_mut().unwrap().remove("checks").is_some());
    }
    let state = cx.state().unwrap();
    g.log = bf::state::flow::decode_with(&lines, &state.human_words, &state.absent_moves);
    bf::flow::decide::decide(&g.input())
}

/// A final gate that waits does not rest on a receipt of an older engine, and one that the human approved stays approved.
#[test]
fn a_record_of_an_older_engine_opens_no_final_gate_and_an_approved_one_stays() {
    for (proof, passes) in [("receipts: rc-00001", false), ("steps: Opened it.", true)] {
        let fx = project();
        registered(&fx.project(), "works", &["true"]);
        let token = start(&fx, "asker");
        fx.must(&["verify", "run", "--token", &token, "works"]);
        assert!(records(&fx, &token, proof).passing);
        let of = standing_of_an_older_record(&fx);
        assert_eq!(of.verification.unwrap().passing, passes, "{proof}");
        if passes {
            continue;
        }
        fx.must(&["gate", "open", "done", "--kind", "final"]);
        fx.must(&["page", "set", "gate-done", "https://example.com/y"]);
        assert!(!standing_of_an_older_record(&fx).final_approved);
        assert_eq!(fx.human("I approve the final gate done.").code, 0);
        fx.must(&["gate", "approve", "done", "--quote", "I approve the final gate done."]);
        assert!(standing_of_an_older_record(&fx).final_approved);
    }
}

/// The gate opened after an earlier yes: the record behind it is one of an older engine, which says so itself.
#[test]
fn a_final_gate_after_an_earlier_yes_does_not_rest_on_a_record_of_an_older_engine_either() {
    let fx = project();
    registered(&fx.project(), "works", &["true"]);
    let token = start(&fx, "asker");
    fx.must(&["verify", "run", "--token", &token, "works"]);
    assert!(records(&fx, &token, "receipts: rc-00001").passing);
    let mut line = lines(&fx, "verify.recorded").remove(0);
    for key in ["checks", "h", "prev", "seq", "at", "kind"] {
        line.as_object_mut().unwrap().remove(key);
    }
    line["n"] = json!(2);
    start(&fx, "asker");
    append(&fx, "verify.recorded", line);
    let o = fx.refused(&["gate", "open", "done", "--kind", "final"]);
    assert!(o.stderr.contains("V-2 was recorded by an older engine"), "{}", o.all());
}

// ---- a log that was taken ----

/// The human takes the log of the intent, and the workspace log with it.
fn take(fx: &Fx) -> String {
    let p = fx.project();
    let tie = bf::session::files::SessionFile {
        space: Some(p.space().to_string()),
        intent: Some(p.intent().to_string()),
        ..Default::default()
    };
    bf::session::files::write(&p, MAIN, &tie).unwrap();
    // The "no" says what is wrong, and words from before it take nothing.
    fx.bf(&["head", "accept", "--quote", "take the logs"]);
    assert_eq!(fx.human("Yes, take the logs.").code, 0);
    fx.must(&["head", "accept", "--quote", "take the logs"]).stdout
}

/// A project that was cloned from elsewhere brings no command that runs: neither a check nor a command that an older
/// engine kept in a duty, and what was taken off does not come back.
#[test]
fn a_log_taken_under_a_new_key_brings_no_check_that_runs() {
    let fx = project();
    let mark = fx.root.parent().unwrap().join("ran");
    let mark = mark.to_str().unwrap();
    registered(&fx.project(), "off", &["touch", mark]);
    main_does(&fx, &["check", "drop", "off", "--why", "x"]);
    registered(&fx.project(), "made", &["touch", mark]);
    fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "made"]);
    let old = json!({"name": "old", "scope": {"kind": "everyone"}, "proof": "check", "firm": false, "why": "x",
        "command": format!("touch {mark}"), "what": "the duty old"});
    append(&fx, "duty.added", old);
    fs::remove_dir_all(fx.state_dir()).unwrap();
    fx.must(&["init", "--new-key"]);
    let said = take(&fx);
    assert!(said.contains(&format!("made: `touch {mark}`")) && said.contains(&format!("old: `touch {mark}`")), "{said}");
    let token = start(&fx, "asker");
    for name in ["made", "off"] {
        fx.refused(&["verify", "run", "--token", &token, name]);
    }
    for name in ["d", "old"] {
        fx.refused(&["duty", "run", name]);
    }
    assert!(!fs::exists(mark).unwrap(), "a command of the clone ran");
    let list = fx.must(&["check", "list"]).stdout;
    assert!(list.contains("Taken off: made") && list.contains("Taken off: off"), "{list}");
    main_does(&fx, &add("made", &["true"]));
    fx.must(&["verify", "run", "--token", &token, "made"]);
}

/// Writes a line at the end of the log of the intent, as a hand does that has no key. `seq`: its number, or what stands in
/// the place of one.
fn forge(fx: &Fx, mut line: Value, seq: impl Fn(u64) -> Value) {
    let log = fx.project().log_path();
    let mut text = fs::read_to_string(&log).unwrap();
    let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    let next = seq(text.lines().count() as u64 + 1);
    if !next.is_null() {
        line["seq"] = next;
    }
    line["prev"] = last["h"].clone();
    line["at"] = json!(bf::util::now());
    line["h"] = json!("0".repeat(64));
    text.push_str(&format!("{line}\n"));
    fs::write(&log, text).unwrap();
}

/// What stands as the number of a forged line, made of the number it would have.
type Number = fn(u64) -> Value;

/// Lines that somebody wrote into the log by hand before the key was new, with a number, with none, and with a text for one,
/// and such ones that a line from after the new key seems to take off: the taking leaves that line out.
#[test]
fn a_forged_line_that_the_taking_changes_brings_no_command_either() {
    let ways: [(&str, Number, bool); 4] = [
        ("numbered", |n| json!(n), false),
        ("no number", |_| Value::Null, false),
        ("a text for a number", |n| json!(n.to_string()), false),
        ("taken off after the new key", |n| json!(n), true),
    ];
    for (way, seq, is_dropped) in ways {
        let fx = project();
        registered(&fx.project(), "good", &["true"]);
        let mark = fx.root.parent().unwrap().join("ran");
        let mark = mark.to_str().unwrap();
        let repo = fx.project().repos[0].name.clone();
        let duty = |name: &str, key: &str, value: &str| {
            json!({"kind": "duty.added", "name": name, "scope": {"kind": "everyone"}, "proof": "check", "firm": false,
                "why": "x", key: value})
        };
        forge(&fx, duty("d", "check", "made"), seq);
        forge(&fx, duty("old", "command", &format!("touch {mark}")), seq);
        let made = json!({"kind": "check.added", "name": "made", "repo": repo, "argv": ["touch", mark], "why": "x", "by": MAIN});
        forge(&fx, made, seq);
        fs::remove_file(fx.project().key_path()).unwrap();
        fx.must(&["init", "--new-key"]);
        if is_dropped {
            forge(&fx, json!({"kind": "check.dropped", "name": "made", "why": "x", "by": MAIN}), seq);
            forge(&fx, json!({"kind": "duty.dropped", "name": "old", "why": "x"}), seq);
        }
        let said = take(&fx);
        assert!(said.contains("made: `touch") && said.contains("old: `touch"), "{way}: {said}");
        let token = start(&fx, "asker");
        for args in [&["verify", "run", "--token", &token, "made"][..], &["duty", "run", "d"], &["duty", "run", "old"]] {
            assert_ne!(fx.bf(args).code, 0, "{way}: {args:?}");
        }
        assert!(!fs::exists(mark).unwrap(), "{way}: a forged command ran");
        let list = fx.must(&["check", "list"]).stdout;
        assert!(list.contains("Taken off: made"), "{way}: {list}");
    }
}

/// The same key and a log that was edited: a check that the key sealed goes on with its receipts, an edited one ends.
#[test]
fn a_check_that_the_key_sealed_keeps_its_receipts_when_an_edited_log_is_taken() {
    let fx = project();
    registered(&fx.project(), "edited", &["true"]);
    registered(&fx.project(), "good", &["true"]);
    let token = start(&fx, "asker");
    fx.must(&["verify", "run", "--token", &token, "good"]);
    fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "good"]);
    fx.must(&["duty", "run", "d"]);
    let log = fx.project().log_path();
    let text = fs::read_to_string(&log).unwrap();
    let line = text.lines().find(|l| l.contains("\"edited\"")).unwrap();
    fs::write(&log, text.replace(line, &line.replace("[\"true\"]", "[\"false\"]"))).unwrap();
    take(&fx);
    let list = fx.must(&["check", "list"]).stdout;
    assert!(list.contains("good: `true`") && !list.lines().any(|l| l.starts_with("edited")), "{list}");
    let duties = fx.must(&["duty", "list"]).stdout;
    assert!(duties.contains("exit 0") && !duties.contains("no proof yet"), "{duties}");
    let done = records(&fx, &token, "receipts: rc-00001");
    assert!(done.passing, "{done:?}");
}

/// What the end of a turn reads follows a check that goes.
#[test]
fn the_end_of_a_turn_names_a_duty_whose_check_was_taken_off() {
    let fx = project();
    main_does(&fx, &add("works", &["true"]));
    main_does(&fx, &["duty", "add", "d", "--for", &format!("session:{MAIN}"), "--proof", "check", "--why", "x", "--check", "works"]);
    fx.must(&["duty", "run", "d"]);
    let stop = || {
        let said = json!({"session_id": MAIN, "cwd": fx.root, "hook_event_name": "Stop"});
        fx.bf_stdin(&fx.root, &["hook", "stop"], &said.to_string()).stdout
    };
    assert!(!stop().contains("- d ("), "it is shown");
    // Another machine took it off, where no duty names it, and the next command here writes the copy.
    append(&fx, "check.dropped", json!({"name": "works", "why": "x", "by": "elsewhere"}));
    main_does(&fx, &add("works", &["true"]));
    assert!(stop().contains("- d ("), "{}", stop());
}

// ---- the page of a gate ----

#[test]
fn every_gate_shows_the_checks_and_what_changed_since_the_page_that_was_approved() {
    let fx = project();
    fs::write(fx.root.join("check.sh"), "true\n").unwrap();
    fx.commit_all("a script");
    main_does(&fx, &add("stays", &["sh", "check.sh"]));
    main_does(&fx, &add("goes", &["true"]));
    main_does(&fx, &add("turns", &["true"]));
    let rows = page(&fx, "look", "look", "Checks");
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows[0].contains("stays: `sh check.sh`") && rows[0].contains("It shows the page."), "{rows:?}");
    assert!(rows.iter().all(|r| r.contains("added since the page you approved last")), "{rows:?}");
    fx.must(&["page", "set", "gate-look", "https://example.com/l"]);
    assert_eq!(fx.human("I approve the look.").code, 0);
    fx.must(&["gate", "approve", "look", "--quote", "I approve the look."]);
    main_does(&fx, &["check", "drop", "goes", "--why", "It shows nothing."]);
    main_does(&fx, &["check", "drop", "turns", "--why", "x"]);
    main_does(&fx, &add("turns", &["false"]));
    let token = start(&fx, "asker");
    main_does(&fx, &add("late", &["true"]));
    fs::write(fx.root.join("check.sh"), "exit 0\n").unwrap();
    fx.commit_all("the script is another one");
    let rows = page(&fx, "look-2", "look", "Checks");
    let row = |name: &str| rows.iter().find(|r| r.contains(&format!("{name}: `"))).unwrap();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(row("stays").contains("changed after it was registered: check.sh"), "{rows:?}");
    assert!(!row("stays").contains("since the page"), "{rows:?}");
    assert!(row("goes").contains("taken off since") && row("goes").contains("It shows nothing."), "{rows:?}");
    assert!(row("turns").contains("where it was `true`"), "{rows:?}");
    assert!(row("late").contains("after the verification V-1 was started"), "{rows:?}");
    let _ = token;
}

#[test]
fn a_failed_run_stands_on_the_final_page_under_whatever_name_it_ran() {
    let fx = project();
    registered(&fx.project(), "bad", &["false"]);
    registered(&fx.project(), "good", &["true"]);
    let token = start(&fx, "asker");
    fx.must(&["verify", "run", "--token", &token, "bad"]);
    fx.must(&["verify", "run", "--token", &token, "good"]);
    assert!(records(&fx, &token, "receipts: rc-00002").passing);
    let rows = page(&fx, "done", "final", "Verification").join("\n");
    assert!(rows.contains("under any name: 1") && rows.contains("rc-00001 (bad): `false`"), "{rows}");
}

// ---- a verifier asks ----

#[test]
fn a_verifier_asks_and_the_human_sees_what_it_did_not_get() {
    let fx = project();
    let token = start(&fx, "asker");
    let ask = |name: &str, argv: &[&str]| {
        let args = [&["check", "ask", name, "--token", &token, "--why", "It opens the page.", "--"], argv].concat();
        fx.in_harness("verifier-1", &args)
    };
    for (name, argv) in [("met", ["true"]), ("declined", ["true"]), ("other", ["true"]), ("open", ["true"]), ("off", ["true"])] {
        assert_eq!(ask(name, &argv).code, 0, "{name}");
    }
    assert_eq!(ask("open", &["false"]).code, 2, "one of the name waits");
    assert_eq!(lines(&fx, "check.asked")[0]["n"], 1);
    let next = main_does(&fx, &["next"]);
    assert!(next.contains("asks for the check open") && next.contains("bf check add open --why \"..\" -- true"), "{next}");
    // An agent is not told: it could not answer.
    assert!(!fx.in_harness("builder-1", &["next"]).stdout.contains("asks for the check"));
    // Nothing runs before the answer.
    fx.refused(&["verify", "run", "--token", &token, "met"]);
    main_does(&fx, &add("met", &["true"]));
    main_does(&fx, &["check", "decline", "declined", "--why", "It needs the network."]);
    main_does(&fx, &add("other", &["test", "-d", "."]));
    main_does(&fx, &add("off", &["true"]));
    main_does(&fx, &["check", "drop", "off", "--why", "x"]);
    assert!(no(&fx, "", &["check", "decline", "declined", "--why", "x"]).contains("nobody waits"));
    let next = main_does(&fx, &["next"]);
    assert_eq!(next.matches("asks for the check").count(), 1, "{next}");
    assert!(ask("met", &["true"]).stderr.contains("a check of that name is registered"));
    let list = fx.must(&["check", "list"]).stdout;
    assert!(list.contains("The main session said no: It needs the network."), "{list}");
    // A no that was thought better of says so.
    main_does(&fx, &add("declined", &["true"]));
    // Starting again hides no answer.
    fx.must(&["verify", "abandon", "V-1", "--why", "x"]);
    let token = start(&fx, "asker");
    assert!(records(&fx, &token, "steps: Opened it.").passing);
    let rows = page(&fx, "done", "final", "Verification");
    let row = |name: &str| rows.iter().find(|r| r.contains(&format!("asked for the check {name}:")));
    assert!(row("met").is_none(), "{rows:?}");
    for (name, said) in [
        ("declined", "said no: It needs the network. It registered the check later."),
        ("other", "registered another command under the name: `test -d .`"),
        ("open", "Nobody answered."),
        ("off", "took it off again"),
    ] {
        assert!(row(name).is_some_and(|r| r.contains(said) && r.contains("V-1")), "{name}: {rows:?}");
    }
}

#[test]
fn only_the_verifier_of_an_open_verification_asks() {
    let fx = project();
    let ask = |token: &str| fx.in_harness("v", &["check", "ask", "x", "--token", token, "--why", "x", "--", "true"]);
    assert_eq!(ask("made-up").code, 2);
    let token = start(&fx, "asker");
    let newer = start(&fx, "asker");
    assert_eq!(ask(&token).code, 2, "a newer one took its place");
    assert_eq!(ask(&newer).code, 0);
    records(&fx, &newer, "steps: Opened it.");
    assert_eq!(ask(&newer).code, 2, "it is used");
}

// ---- machines ----

/// A machine without the key cannot check who registered a command, so it runs none that a log alone brings.
#[test]
fn a_reader_runs_nothing_by_its_name() {
    let fx = project();
    let mark = fx.root.parent().unwrap().join("ran");
    registered(&fx.project(), "works", &["touch", mark.to_str().unwrap()]);
    fx.must(&["duty", "add", "d", "--for", "everyone", "--proof", "check", "--why", "x", "--check", "works"]);
    fx.commit_all("all");
    let copy = fx.root.parent().unwrap().join("copy");
    git(&fx.root, &["clone", "-q", ".", copy.to_str().unwrap()]);
    let empty = tempfile::tempdir().unwrap();
    let env = [("BF_STATE_HOME", empty.path().to_str().unwrap())];
    let intent = ["--intent", "first"];
    for args in [&["verify", "run", "works"][..], &["duty", "run", "d"]] {
        let o = fx.bf_env(&copy, &[args, &intent].concat(), "", &env);
        assert_eq!(o.code, 2, "{args:?}: {}", o.all());
        assert!(o.stderr.contains("does not hold the project's key"), "{}", o.all());
        // The line it prints is whole, and so is the one that shows the command.
        let line = format!("`bf {} --intent first -- touch {}`", args.join(" "), mark.display());
        let list = format!("`bf {} list --intent first`", if args[0] == "duty" { "duty" } else { "check" });
        assert!(o.stderr.contains(&line) && o.stderr.contains(&list), "{}", o.all());
    }
    assert!(!mark.exists());
    let list = fx.bf_env(&copy, &["check", "list", "--intent", "first"], "", &env);
    assert!(list.code == 0 && list.stdout.contains("works: `touch"), "{}", list.all());
    let o = fx.bf_env(&copy, &["verify", "run", "works", "--intent", "first", "--", "true"], "", &env);
    assert!(o.code == 0 && o.stdout.contains("carries no seal"), "{}", o.all());
}
