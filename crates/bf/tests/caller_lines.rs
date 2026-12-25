//! The pass of a command that needs its caller, from the guard to the command: a plain call names who makes it, two
//! callers at once name nobody, and a line that is more than the call gets no pass.

use crate::common;
use common::*;
use serde_json::{json, Value};

/// Who makes a tool call: the session, and the agent's id or nothing.
type Who = (&'static str, &'static str);
const LEAD: Who = ("s-1", "");
const VERIFIER: Who = ("s-1", "v-1");
const OTHER: Who = ("s-2", "");

const RECORD: &str = "bf verify record --token T-1 --file r.md";

fn payload(fx: &Fx, who: Who, id: &str, command: &str) -> Value {
    let mut p = json!({"tool_name": "Bash", "tool_input": {"command": command}, "tool_use_id": id,
        "cwd": fx.root.to_string_lossy(), "session_id": who.0});
    if !who.1.is_empty() {
        p["agent_id"] = json!(who.1);
        p["agent_type"] = json!("verifier");
    }
    p
}

fn guard(fx: &Fx, who: Who, command: &str) {
    let p = payload(fx, who, &format!("call-{}{}", who.0, who.1), command);
    let o = fx.bf_stdin(&fx.root, &["guard"], &p.to_string());
    assert!(o.code == 0 && !o.stdout.contains("\"deny\""), "{command}: {}", o.all());
}

fn hook(fx: &Fx, who: Who, event: &str, more: Value) {
    let mut p = payload(fx, who, &format!("call-{}{}", who.0, who.1), "");
    p["tool_response"] = more;
    assert_eq!(fx.bf_stdin(&fx.root, &["hook", event], &p.to_string()).code, 0);
}

/// What the command says that runs now. The token is of no verification, so it is refused in any case.
fn said(fx: &Fx, command: &str) -> String {
    let args: Vec<&str> = command.split(' ').skip(1).collect();
    let o = fx.bf(&args);
    assert_ne!(o.code, 0, "{}", o.all());
    o.all()
}

const NONE: &str = "none was found";
const TWO: &str = "at about the same time";

#[test]
fn a_plain_call_names_its_caller_once() {
    let fx = Fx::light_intent();
    guard(&fx, VERIFIER, RECORD);
    let o = said(&fx, RECORD);
    assert!(!o.contains("know who runs it"), "{o}");
    assert!(said(&fx, RECORD).contains(NONE), "used once");
    // One that never ran is gone with its call.
    for (event, more) in [("post-tool", json!({})), ("stop", json!({}))] {
        guard(&fx, VERIFIER, RECORD);
        hook(&fx, VERIFIER, event, more);
        assert!(said(&fx, RECORD).contains(NONE), "{event}");
    }
}

/// A command that needs its caller is refused without a pass, whatever the line is that hides it.
#[test]
fn a_line_that_is_more_than_the_call_is_refused() {
    for line in [
        "cd . && bf verify record --token T-1 --file r.md",
        "bf verify record --token T-1 --file r.md | cat",
        "sh -c 'bf verify record --token T-1 --file r.md'",
        "echo T-1 | xargs bf verify record --file r.md --token",
        "T=T-1; bf verify record --file r.md --token $T",
        "bf verify record --file r.md --token $T",
        "until bf verify record --token T-1 --file r.md; do :; done",
    ] {
        let fx = Fx::light_intent();
        guard(&fx, VERIFIER, line);
        assert!(said(&fx, RECORD).contains(NONE), "{line}");
    }
}

/// Two callers of one call at once: neither is served, and one that asks again alone is.
#[test]
fn two_callers_at_once_are_both_refused() {
    for other in [LEAD, OTHER] {
        let fx = Fx::light_intent();
        guard(&fx, VERIFIER, RECORD);
        guard(&fx, other, RECORD);
        assert!(said(&fx, RECORD).contains(TWO), "{other:?}");
        assert!(said(&fx, RECORD).contains(NONE), "{other:?}");
        guard(&fx, VERIFIER, RECORD);
        assert!(!said(&fx, RECORD).contains("know who runs it"), "{other:?}");
    }
}

/// The other caller's longer line first, then the verifier's own call: the line may be the one that runs the command, so
/// the pass serves nobody. The same the other way round.
#[test]
fn a_longer_line_that_writes_the_call_out_takes_no_pass_of_another() {
    for line in [
        "sleep 5; bf verify record --token T-1 --file mine.md",
        "cargo test && bf verify record --token T-1 --file mine.md",
        "until bf verify record --token T-1 --file mine.md; do sleep 5; done",
        "sh -c 'sleep 5; bf verify record --token T-1 --file mine.md'",
        "sh x.sh && bf verify record --token T-1 --file mine.md",
    ] {
        for (who, first) in [(LEAD, true), (OTHER, true), (LEAD, false)] {
            let fx = Fx::light_intent();
            let (a, b) = ((who, line), (VERIFIER, RECORD));
            let order = if first { [a, b] } else { [b, a] };
            order.iter().for_each(|(who, line)| guard(&fx, *who, line));
            assert!(said(&fx, RECORD).contains(TWO), "{line}");
            assert!(said(&fx, RECORD).contains(NONE), "{line}");
            // Still under way, and then over.
            guard(&fx, VERIFIER, RECORD);
            assert!(said(&fx, RECORD).contains(TWO), "{line}");
            hook(&fx, who, "post-tool", json!({}));
            guard(&fx, VERIFIER, RECORD);
            assert!(!said(&fx, RECORD).contains("know who runs it"), "{line}");
        }
    }
    // A line about another token, and one whose token only the shell knows.
    let fx = Fx::light_intent();
    guard(&fx, LEAD, "sleep 5; bf verify record --token T-2 --file mine.md");
    guard(&fx, VERIFIER, RECORD);
    assert!(!said(&fx, RECORD).contains("know who runs it"));
    guard(&fx, VERIFIER, RECORD);
    guard(&fx, LEAD, "T=T-1; bf verify record --file mine.md --token $T");
    assert!(said(&fx, RECORD).contains(NONE));
}

#[test]
fn a_longer_line_in_the_background_counts_until_its_session_ends() {
    let line = "sleep 700; bf verify record --token T-1 --file mine.md";
    for (command, answer) in [
        (format!("({line}) &"), json!({})),
        // The harness puts it there when it takes too long.
        (line.to_string(), json!({"backgroundTaskId": "b-1"})),
    ] {
        let fx = Fx::light_intent();
        let held = || {
            guard(&fx, VERIFIER, RECORD);
            said(&fx, RECORD).contains(TWO)
        };
        guard(&fx, LEAD, &command);
        hook(&fx, LEAD, "post-tool", answer);
        hook(&fx, LEAD, "stop", json!({}));
        assert!(held());
        hook(&fx, OTHER, "session-end", json!({}));
        assert!(held(), "another session's end changes nothing");
        hook(&fx, LEAD, "session-end", json!({}));
        assert!(!held());
    }
}

/// A line of somebody else that does not write the call out stands in nobody's way.
#[test]
fn a_line_that_only_might_make_the_call_spoils_no_pass() {
    let line = "(for c in next status; do bf $c; done; until bf verify show; do sleep 1; done) &";
    let fx = Fx::light_intent();
    guard(&fx, LEAD, line);
    guard(&fx, VERIFIER, RECORD);
    assert!(!said(&fx, RECORD).contains("know who runs it"));
}

/// The command runs in another session than the pass was filed for: it is refused, and the pass stays for its owner.
#[test]
fn a_pass_serves_only_the_session_it_was_filed_for() {
    let fx = Fx::light_intent();
    let layout = fx.project().layout;
    let command = format!("{RECORD} --space {} --intent {}", layout.space, layout.intent.unwrap());
    let args: Vec<&str> = command.split(' ').skip(1).collect();
    guard(&fx, LEAD, &command);
    let of = |session: &str| {
        let env = [("CLAUDE_CODE_SESSION_ID", session)];
        fx.bf_env(&fx.root, &args, "", &env).all()
    };
    let o = of("s-2");
    assert!(o.contains("belongs to another call"), "{o}");
    let o = of("s-1");
    assert!(!o.contains("know who runs it"), "{o}");
}

/// The refusals of the judge's commands say how to run them.
#[test]
fn a_refused_ask_and_a_refused_answer_say_how_to_run_them() {
    let fx = Fx::light_intent();
    let ask = fx.bf(&["verdict", "ask"]).all();
    assert!(ask.contains("directly on the line") && ask.contains("$(...)"), "{ask}");
    guard(&fx, OTHER, "bf verdict ask");
    guard(&fx, LEAD, "bf verdict ask");
    let ask = fx.bf(&["verdict", "ask"]).all();
    assert!(ask.contains("one caller at a time"), "{ask}");
}

/// The shell turns `~/v.md` into the path that a reader wrote out, so a call that hides its file takes away the pass that
/// the reader left behind.
#[test]
fn a_reading_that_hides_its_file_takes_no_pass_left_behind() {
    const READ: &str = "bf oldrun read a/b --records r --token T-1 --file /root/v.md";
    for file in ["~/v.md", "$HOME/v.md", "/root/v.m?", "/root/{v,}.md"] {
        let fx = Fx::light_intent();
        guard(&fx, VERIFIER, READ);
        guard(&fx, LEAD, &READ.replace("/root/v.md", file));
        assert!(said(&fx, READ).contains(NONE), "{file}");
    }
    // Another reader with a file of its own spoils nothing.
    let fx = Fx::light_intent();
    guard(&fx, VERIFIER, READ);
    guard(&fx, OTHER, &READ.replace("/root/v.md", "/root/w.md"));
    assert!(!said(&fx, READ).contains("know who runs it"));
}

/// The pass of a call that names no intent lies with the intent its session is tied to, whichever is in hand: the command of
/// that session looks there.
#[test]
fn the_pass_lies_with_the_intent_that_the_session_is_tied_to() {
    let fx = Fx::light_intent();
    fx.human("I want beta.");
    fx.must(&["intent", "new", "beta", "--quote", "I want beta."]);
    let p = fx.project();
    for (session, intent) in [("s-1", "first"), ("s-2", "beta")] {
        let file = bf::session::files::SessionFile {
            space: Some("default".to_string()),
            intent: Some(intent.to_string()),
            ..Default::default()
        };
        bf::session::files::write(&p, session, &file).unwrap();
    }
    p.write_guard().unwrap();
    let passes_of = |intent: &str| {
        let of = p.clone().with_intent("default", intent).unwrap();
        let dir = of.layout.intent_state(&of.state_dir());
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
        files.filter(|f| f.file_name().to_string_lossy().starts_with("caller-pass-")).count()
    };
    guard(&fx, LEAD, RECORD);
    assert_eq!((passes_of("first"), passes_of("beta")), (1, 0));
    guard(&fx, OTHER, RECORD);
    assert_eq!((passes_of("first"), passes_of("beta")), (1, 1));
}
