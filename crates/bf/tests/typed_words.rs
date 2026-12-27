//! Every command that takes the human's words, against every line that Claude Code can write in its transcript for a message:
//! there in time, late, missing and damaged. The words count only when a line says that the human typed them.

use crate::common;
use crate::parts::{in_parts, Part};
use crate::{repo_sync, rule_files, rule_judge, space_edit, sync_once};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

const MAIN: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const ID: &str = "p-1";

const NO_ROW: &str = "no line that shows who wrote it";
const NO_MARK: &str = "does not say that the human typed it";
const MARKED: &str = "not typed by the human";

/// A project in which one command waits for the human's words.
struct Case {
    fx: Fx,
    /// Folders beside the project that have to stay.
    _kept: Vec<Box<dyn std::any::Any>>,
    session: &'static str,
    /// The arguments without the quote.
    args: Vec<String>,
    words: &'static str,
}

impl Case {
    fn new(fx: Fx, args: &[&str], words: &'static str) -> Case {
        Case {
            fx,
            _kept: Vec::new(),
            session: MAIN,
            args: args.iter().map(|a| a.to_string()).collect(),
            words,
        }
    }

    fn file(&self) -> PathBuf {
        let folder = self.fx.transcript_root().join("rows");
        fs::create_dir_all(&folder).unwrap();
        folder.join(format!("{}.jsonl", self.session))
    }

    /// The prompt hook gets the words. The id in the payload keeps the fixture from writing a line of its own.
    fn says(&self) {
        let payload = json!({"session_id": self.session, "prompt_id": ID, "prompt": self.words, "cwd": self.fx.root,
            "transcript_path": self.file(), "permission_mode": "default", "hook_event_name": "UserPromptSubmit"});
        let o = self.fx.bf_stdin(&self.fx.root, &["human-turn"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// The guard sees the command first, as in a session, so that the engine knows who runs it.
    fn runs(&self) -> Out {
        let mut args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        args.extend(["--quote", self.words]);
        let line: Vec<String> = args.iter().map(|a| format!("'{a}'")).collect();
        let call = json!({"tool_name": "Bash", "session_id": self.session, "cwd": self.fx.root, "tool_use_id": "t1",
            "tool_input": {"command": format!("bf {}", line.join(" "))}});
        let seen = self.fx.bf_stdin(&self.fx.root, &["guard"], &call.to_string());
        assert!(seen.code == 0 && !seen.stdout.contains("\"deny\""), "{}", seen.all());
        self.fx.bf_env(&self.fx.root, &args, "", &[("BF_SESSION", self.session)])
    }

    fn refuses(&self, why: &str, about: &str) {
        let o = self.runs();
        assert_eq!(o.code, 2, "{:?}, {about}: {}", self.args, o.all());
        assert!(o.all().contains(why), "{:?}, {about}: {}", self.args, o.all());
    }

    fn takes(&self, about: &str) {
        let o = self.runs();
        assert_eq!(o.code, 0, "{:?}, {about}: {}", self.args, o.all());
    }
}

fn typed(fx: &Fx, args: &[&str], words: &str) {
    assert_eq!(fx.human(words).code, 0);
    let o = fx.bf_env(&fx.root, &[args, &["--quote", words]].concat(), "", &[("BF_SESSION", MAIN)]);
    assert_eq!(o.code, 0, "{args:?}: {}", o.all());
}

fn gate() -> Fx {
    let fx = Fx::light_intent();
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), "# Design\n\n- N-1 | promise | The page loads in a second.\n").unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/x"]);
    fx
}

type Make = fn() -> Case;

const NEW_INTENT: &str = "Create the intent beta.";
const NEW_SPACE: &str = "Make a new space called docs.";

fn with_intent() -> Fx {
    let fx = Fx::light_intent();
    typed(&fx, &["intent", "new", "beta", "--do-not-make-current"], NEW_INTENT);
    fx
}

fn with_space() -> Fx {
    let fx = Fx::light_intent();
    typed(&fx, &["space", "new", "docs"], NEW_SPACE);
    fx
}

fn with_rule(args: &[&str]) -> Fx {
    let fx = Fx::light_intent();
    fx.must(args);
    fx
}

/// The commands, by the words of the help that take `--quote`.
const CASES: &[(&str, Make)] = &[
    ("intent new", || Case::new(Fx::light_intent(), &["intent", "new", "beta"], NEW_INTENT)),
    ("intent use", || Case::new(with_intent(), &["intent", "use", "beta"], "Work on the intent beta now.")),
    ("intent archive", || Case::new(with_intent(), &["intent", "archive", "beta"], "Archive the intent beta.")),
    ("intent unarchive", || {
        let fx = with_intent();
        typed(&fx, &["intent", "archive", "beta"], "Archive the intent beta.");
        Case::new(fx, &["intent", "unarchive", "beta"], "Unarchive the intent beta.")
    }),
    ("space new", || Case::new(Fx::light_intent(), &["space", "new", "docs"], NEW_SPACE)),
    ("space use", || Case::new(with_space(), &["space", "use", "docs"], "Work in the space docs now.")),
    ("space archive", || Case::new(with_space(), &["space", "archive", "docs"], "Archive the space docs.")),
    ("space unarchive", || {
        let fx = with_space();
        typed(&fx, &["space", "archive", "docs"], "Archive the space docs.");
        Case::new(fx, &["space", "unarchive", "docs"], "Unarchive the space docs.")
    }),
    ("space edit accept", || {
        let fx = Fx::new();
        space_edit::put_in_force(&fx, "rules/team.md", "Team rules.\n");
        space_edit::ready(&fx);
        fs::write(space_edit::copy_dir(&fx).join("rules/team.md"), "Be kind.\n").unwrap();
        assert_eq!(space_edit::bfs(&fx, space_edit::A, &["space", "edit", "diff"]).code, 0);
        let words = "Yes, approved: accept the change of the space default.";
        let case = Case::new(fx, &["space", "edit", "accept"], words);
        Case { session: space_edit::A, ..case }
    }),
    ("word", || Case::new(gate(), &["word", "--gate", "plan"], "I approve the plan.")),
    ("gate approve", || Case::new(gate(), &["gate", "approve", "plan"], "I approve the plan.")),
    ("verdict ask", || {
        let rules = rule_judge::judged();
        rules.write("CLAUDE.md", rule_judge::BRIEF);
        let case = Case::new(rules.fx, &["verdict", "ask", "--rule", "CLAUDE.md"], rule_judge::WORDS);
        Case { session: rule_files::SESSION, ..case }
    }),
    ("duty add", || {
        let args = ["duty", "add", "tests", "--for", "everyone", "--proof", "record", "--why", "x"];
        Case::new(Fx::light_intent(), &args, "Please set the duty tests.")
    }),
    ("duty drop", || {
        let fx = with_rule(&["duty", "add", "tests", "--for", "everyone", "--proof", "record", "--why", "x"]);
        Case::new(fx, &["duty", "drop", "tests", "--why", "x"], "Take the duty tests off.")
    }),
    ("check security aside", || {
        let fx = Fx::light_intent();
        let id = crate::security_pass::finds(&fx, "A token stands in the log.");
        let args = ["check", "security", "aside", &id, "--why", "x"];
        Case::new(fx, &args, "Leave the token for later.")
    }),
    ("sync", || {
        let net = sync_once::net(true);
        let receipts = net.fx.project().receipts_dir();
        fs::remove_file(receipts.join("rc-00001.toml")).unwrap();
        assert_eq!(net.fx.bf(&["sync"]).code, 2);
        let (fx, tmp) = net.parts();
        let mut case = Case::new(fx, &["sync", "--let-go", "first/rc-00001"], "first/rc-00001 can go.");
        case._kept.push(Box::new(tmp));
        case
    }),
    ("hooks add", || {
        let args = ["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*"];
        Case::new(Fx::light_intent(), &args, "Nobody pushes to main today.")
    }),
    ("hooks remove", || {
        let fx = with_rule(&["hooks", "add", "pre-tool", "--refuse", "x", "--match", "git push*"]);
        Case::new(fx, &["hooks", "remove", "H-1", "--why", "x"], "Take the rule H-1 off, please.")
    }),
    ("judge mode", || {
        let fx = with_rule(&["judge", "mode", "strict"]);
        Case::new(fx, &["judge", "mode", "normal"], "Make the judge less strict.")
    }),
    ("repo sync", || {
        let (fx, bare, other) = repo_sync::world();
        repo_sync::set_sync(&fx, "ask");
        repo_sync::remote_commit(&other, "one.txt");
        let args = ["--space", "docs", "--intent", "one", "repo", "sync", "app"];
        let words = "Yes, the engine may bring main in from the remote by itself in docs.";
        let mut case = Case::new(fx, &args, words);
        case.session = repo_sync::SESSION;
        case._kept.push(Box::new((bare, other)));
        case
    }),
    ("head accept", || {
        let fx = Fx::light_intent();
        let log = fx.project().log_path();
        let text = fs::read_to_string(&log).unwrap();
        fs::write(&log, text.replacen("a first word", "another word", 1)).unwrap();
        // A session is told first what is wrong, and only words from after that take the log.
        assert!(fx.bf_env(&fx.root, &["status"], "", &[("BF_SESSION", MAIN)]).all().contains("does not verify"));
        Case::new(fx, &["head", "accept"], "Take the logs.")
    }),
];

/// The line of a message, with the marks and the texts put in.
fn row(marks: Value, content: Value) -> Value {
    let mut v = json!({"type": "user", "promptId": ID, "message": {"role": "user", "content": content}});
    for (k, x) in marks.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn waited(words: &str, more: Value) -> Vec<Value> {
    let mut a = json!({"type": "queued_command", "prompt": words, "commandMode": "prompt", "origin": {"kind": "human"},
        "humanTurn": true});
    for (k, x) in more.as_object().unwrap() {
        a[k] = x.clone();
    }
    let queued = json!({"type": "queue-operation", "operation": "enqueue", "content": words});
    vec![queued, json!({"type": "attachment", "attachment": a, "renderedRole": "system"})]
}

type Rows = fn(&str) -> Vec<Value>;

/// The lines of real transcripts by their names, and why the words are refused, or nothing when they count.
const SHAPES: &[(&str, Rows, &str)] = &[
    ("typed", |w| vec![row(json!({"origin": {"kind": "human"}, "promptSource": "sdk", "turnOrigin": "human",
        "clientPlatform": "desktop_app", "turnAttributionKey": "k"}), json!(w))], ""),
    ("typed in a terminal", |w| vec![row(json!({"origin": {"kind": "human"}, "promptSource": "typed",
        "turnOrigin": "human"}), json!(w))], ""),
    ("typed in the middle of a turn", |w| waited(w, json!({})), ""),
    // The hook is given the id of the prompt before, and the line has one of its own.
    ("typed and waited for the next turn", |w| vec![row(json!({"origin": {"kind": "human"}, "promptId": "p-2",
        "promptSource": "queued", "turnOrigin": "human"}), json!(w))], ""),
    // Local sessions in the desktop app, 2.1.347 to 2.1.354.
    ("typed on a phone", |w| vec![row(json!({"origin": {"kind": "human"}, "promptSource": "sdk", "turnOrigin": "human",
        "clientPlatform": "android", "entrypoint": "claude-desktop", "version": "2.1.352"}), json!(w))], ""),
    ("typed, without a source", |w| vec![row(json!({"origin": {"kind": "human"}, "turnOrigin": "human",
        "clientPlatform": "desktop_app", "entrypoint": "claude-desktop", "version": "2.1.352"}), json!(w))], ""),
    ("a short answer from a phone with every other mark", |w| vec![row(json!({"origin": {"kind": "human"},
        "promptSource": "sdk", "turnOrigin": "human", "hostSaysNotTyped": true, "mayNotBeTyped": true, "textNotTyped": true,
        "clientPlatform": "android", "version": "2.1.354"}), json!(w))], ""),
    ("typed in the middle of a turn, though the host says not", |w| waited(w, json!({"hostSaysNotTyped": true})), ""),
    ("text in the middle of a turn that was not typed", |w| waited(w, json!({"textNotTyped": true})), MARKED),
    ("typed, maybe from a link", |w| vec![row(json!({"origin": {"kind": "human"}, "promptSource": "sdk",
        "turnOrigin": "human", "mayBeFromLink": true, "clientPlatform": "desktop_app", "version": "2.1.354"}), json!(w))], ""),
    // The hook is given the id of the prompt that runs, and that one can hold the words among others.
    ("typed while a prompt with the words runs", |w| [vec![summary(w)], waited(w, json!({}))].concat(), ""),
    ("typed while a report with the words runs", |w| [waited(w, json!({})), vec![report(w)]].concat(), ""),
    ("typed in the middle of a turn after a comment with the words", |w|
        [waited(w, json!({"mayNotBeTyped": true})), waited(w, json!({}))].concat(), ""),
    ("typed in the middle of a turn after a session sent the words", |w|
        [waited(w, json!({"origin": {"kind": "peer"}})), waited(w, json!({}))].concat(), ""),
    ("a comment with the words after they were typed", |w|
        [waited(w, json!({})), waited(w, json!({"mayNotBeTyped": true}))].concat(), MARKED),
    ("a prompt with the words runs, and no line yet", |w| vec![report(w)], NO_ROW),
    ("the words from before an update, and no line yet", |w| vec![row(json!({"version": "2.1.108", "promptId": "p-0"}), json!(w)),
        row(json!({"promptId": "p-0"}), json!("The tests pass."))], NO_MARK),
    ("typed in 2.1.108", |w| vec![row(json!({"version": "2.1.108"}), json!(w))], ""),
    ("typed in 2.1.167", |w| vec![row(json!({"version": "2.1.167", "promptSource": "typed"}), json!(w))], ""),
    ("typed in the middle of a turn in 2.1.167", |w| vec![json!({"type": "attachment", "version": "2.1.167",
        "attachment": {"type": "queued_command", "prompt": w, "commandMode": "prompt"}})], ""),
    ("no line in 2.1.167", |_| vec![row(json!({"version": "2.1.167"}), json!("The tests pass."))], ""),
    ("report of an agent in 2.1.167", |w| vec![row(json!({"version": "2.1.167", "origin": {"kind": "peer"}}), json!(w))], MARKED),
    ("the words only in the summary of the conversation", |w| vec![summary(w)], NO_ROW),
    ("the words only among others of the human", |w| vec![row(json!({"origin": {"kind": "human"}}),
        json!(format!("Do not say yet: {w}")))], NO_ROW),
    ("what the harness goes on with", |w| vec![row(json!({"promptSource": "sdk", "clientPlatform": "desktop_app",
        "rowSource": "local", "turnOrigin": "auto_continuation", "hostSaysNotTyped": true}), json!(w))], MARKED),
    ("a turn of the human and no origin", |w| vec![row(json!({"turnOrigin": "human", "promptSource": "typed"}), json!(w))], NO_MARK),
    ("message of a session in the middle of a turn", |w| waited(w, json!({"origin": {"kind": "peer"}, "humanTurn": null})), MARKED),
    ("comment on an artifact", |w| waited(w, json!({"mayNotBeTyped": true})), MARKED),
    ("task notification", |w| vec![row(json!({"origin": {"kind": "task-notification"}, "promptSource": "system",
        "rowSource": "harness", "turnOrigin": "task_notification"}), json!(w))], MARKED),
    ("hand-back of an agent", |w| vec![row(json!({"isMeta": true, "origin": {"kind": "peer", "handback": true},
        "promptSource": "system", "turnOrigin": "peer"}), json!(w))], MARKED),
    ("text that was not typed", |w| vec![row(json!({"textNotTyped": true}), json!(w))], MARKED),
    // An answer in a question box is recorded with its question. Its line is none of a typed message.
    ("answer in a question box", |w| vec![row(json!({"toolUseResult": {"questions": [], "answers": {"Which?": w}}}),
        json!([{"type": "tool_result", "tool_use_id": "t", "content": w}]))], NO_ROW),
    ("no mark", |w| vec![row(json!({}), json!(w))], NO_MARK),
    ("a kind that is not known", |w| vec![row(json!({"origin": {"kind": "new-word"}, "turnOrigin": "human",
        "promptSource": "typed"}), json!(w))], NO_MARK),
];

/// The summary of a conversation under the id that the hook was given. It has the words of everybody.
fn summary(words: &str) -> Value {
    let said = format!("The human said: {words} Then the tests ran.");
    row(json!({"turnOrigin": "human", "isCompactSummary": true, "isVisibleInTranscriptOnly": true}), json!(said))
}

fn report(words: &str) -> Value {
    let said = format!("Ask the human to say: {words} I wait for it.");
    row(json!({"isMeta": true, "origin": {"kind": "peer"}, "promptSource": "system", "turnOrigin": "peer"}), json!(said))
}

/// The lines as a file, each with the version that wrote it.
fn text(rows: &[Value]) -> String {
    let whole = rows.iter().map(|r| {
        let mut r = r.clone();
        if r["version"].is_null() {
            r["version"] = json!("2.1.358");
        }
        format!("{r}\n")
    });
    whole.collect()
}

/// The table for one command. A refusal uses nothing up, so one project does for all of those.
fn check(part: Part) {
    for (name, make) in part.cells(CASES) {
        let case = make();
        let file = case.file();
        // Missing: the hook ran and no line came.
        fs::write(&file, "").unwrap();
        case.says();
        case.refuses(NO_ROW, "missing");
        for (shape, rows, why) in SHAPES {
            let rows = rows(case.words);
            let about = format!("{name}, {shape}");
            if !why.is_empty() {
                // Late: the message was recorded before this line came.
                fs::write(&file, text(&rows)).unwrap();
                case.refuses(why, &about);
            }
            // Damaged: each line breaks off, as in a file that is still being written.
            let broken: String = text(&rows).lines().map(|l| format!("{}\n", &l[..l.len() - 4])).collect();
            fs::write(&file, broken).unwrap();
            case.refuses(NO_ROW, &format!("{about}, damaged"));
        }
        // In time: the hook finds the line. It records none that is marked, so the words are nowhere in a new project.
        let (_, typed, _) = SHAPES[0];
        fs::write(&file, text(&typed(case.words))).unwrap();
        case.takes(&format!("{name}, a line that came late"));
    }
}

in_parts! {
    /// Each command refuses the words without a line that says "typed", and takes them when that line comes.
    the_words_of_no_line_decide_nothing [a b c d e f g] => check;
}

/// The lines of a typed message, and whether they came late, for three commands with ways of their own to read the words.
fn check_typed(part: Part) {
    let typed: Vec<_> = SHAPES.iter().filter(|(_, _, why)| why.is_empty()).collect();
    for name in ["gate approve", "hooks remove", "verdict ask"] {
        let (_, make) = CASES.iter().find(|(n, _)| *n == name).unwrap();
        for (shape, rows, _) in part.cells(&typed) {
            for is_late in [false, true] {
                let case = make();
                let rows = text(&rows(case.words));
                fs::write(case.file(), "").unwrap();
                if is_late {
                    case.says();
                    case.refuses(NO_ROW, shape);
                }
                fs::write(case.file(), rows).unwrap();
                if !is_late {
                    case.says();
                }
                case.takes(&format!("{name}, {shape}, late: {is_late}"));
            }
        }
    }
}

in_parts! {
    /// Every line of a typed message counts, whether it was there when the hook ran or came later.
    every_line_of_a_typed_message_counts [a b c d] => check_typed;
}

/// A line that is there before the hook runs keeps the words out of the log, or refuses them when they are used.
#[test]
fn a_line_in_time_that_says_not_typed_leaves_no_words_to_use() {
    for (shape, rows, _) in SHAPES.iter().filter(|(_, _, why)| !why.is_empty()) {
        let case = Case::new(gate(), &["gate", "approve", "plan"], "I approve the plan.");
        fs::write(case.file(), text(&rows(case.words))).unwrap();
        case.says();
        let o = case.runs();
        assert_eq!(o.code, 2, "{shape}: {}", o.all());
    }
}

/// The table above has every command whose help takes the words.
#[test]
fn no_command_that_takes_the_words_is_left_out() {
    let help = fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("strings/en/help.toml")).unwrap();
    let mut found = Vec::new();
    for line in help.lines().filter(|l| l.contains("--quote \"WORDS\"")) {
        let line = line.trim_start_matches("bf ");
        let words = line.split(' ').take_while(|w| w.chars().all(|c| c.is_ascii_lowercase()));
        let words: Vec<&str> = words.filter(|w| *w != "normal").collect();
        found.push(words.join(" "));
    }
    found.sort();
    let mut known: Vec<String> = CASES.iter().map(|(n, _)| n.to_string()).collect();
    known.sort();
    assert_eq!(found, known);
}

/// A way out that the refusal names: the human says it again, and the new message has its line.
#[test]
fn the_same_words_said_again_count_when_their_line_is_there() {
    let case = Case::new(gate(), &["gate", "approve", "plan"], "I approve the plan.");
    case.says();
    case.refuses(NO_ROW, "first");
    assert_eq!(case.fx.human(case.words).code, 0);
    case.takes("said again");
}

/// Claude Code whose own folder was moved keeps its transcripts where no policy says. The hook is told the place.
#[test]
fn the_words_count_when_the_transcripts_lie_where_the_policy_does_not_say() {
    let elsewhere = tempfile::tempdir().unwrap();
    let case = Case::new(gate(), &["gate", "approve", "plan"], "I approve the plan.");
    let session = "a-session-elsewhere";
    let case = Case { session, ..case };
    let file = elsewhere.path().join("projects/a-project").join(format!("{session}.jsonl"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    // A message that was recorded without the place: no transcript is found.
    case.says();
    case.refuses("no transcript of its session is found", "not told");
    let payload = json!({"session_id": session, "prompt_id": ID, "prompt": case.words, "cwd": case.fx.root,
        "transcript_path": file, "hook_event_name": "UserPromptSubmit"});
    let said = case.fx.bf_stdin(&case.fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(said.code, 0, "{}", said.all());
    let (_, report, _) = SHAPES.iter().find(|(n, ..)| *n == "hand-back of an agent").unwrap();
    fs::write(&file, text(&report(case.words))).unwrap();
    case.refuses(MARKED, "told, a report");
    fs::write(&file, text(&SHAPES[0].1(case.words))).unwrap();
    case.takes("told");
}

#[test]
fn the_doctor_names_a_version_that_does_not_mark_what_is_typed() {
    let case = Case::new(Fx::light_intent(), &[], "Go on.");
    let doctor = || case.fx.bf_env(&case.fx.root, &["doctor"], "", &[("BF_SESSION", MAIN)]).all();
    for (version, is_old) in [("2.1.108", true), ("2.1.179", true), ("2.1.181", false), ("2.1.358", false)] {
        fs::write(case.file(), text(&[row(json!({"version": version}), json!("Go on."))])).unwrap();
        let said = doctor();
        let line = format!("Claude Code {version} does not mark");
        assert_eq!(said.contains(&line), is_old, "{said}");
        assert_eq!(said.contains("2.1.181 or later"), is_old, "{said}");
    }
}
