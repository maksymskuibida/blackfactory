//! A line under way that may still call a command that needs its caller: a pass that somebody else gets meanwhile
//! serves nobody, so no loop answers or asks under another's name.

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

/// Whether the command that runs now is told that its pass names nobody. The token is of no verification, so a call
/// whose caller is known is refused for that.
fn spoiled(fx: &Fx, command: &str) -> bool {
    let args: Vec<&str> = command.split(' ').skip(1).collect();
    let o = fx.bf(&args);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(!o.all().contains("none was found"), "{command}: {}", o.all());
    o.all().contains("at about the same time")
}

/// The other caller's line first, then the verifier's own call, as the guard sees them.
fn after(line: &str, who: Who, command: &str) -> bool {
    let fx = Fx::light_intent();
    guard(&fx, who, line);
    guard(&fx, VERIFIER, command);
    spoiled(&fx, command)
}

#[test]
fn a_line_under_way_takes_no_pass_that_comes_later() {
    for line in [
        "until bf verify record --token T-1 --file mine.md; do :; done",
        "sleep 5; bf verify record --token T-1 --file mine.md",
        "sh -c 'sleep 5; bf verify record --token T-1 --file mine.md'",
        "echo T-1 | xargs bf verify record --file mine.md --token",
        "echo T-1 | xargs -I{} bf verify record --file mine.md --token {}",
        "echo record --token T-1 --file mine.md | xargs bf verify",
        "T=T-1; bf verify record --file mine.md --token $T",
        "bf verify record --file mine.md --token $T",
    ] {
        assert!(after(line, LEAD, RECORD), "{line}");
        assert!(after(line, OTHER, RECORD), "{line}");
    }
    for (line, command) in [
        ("until bf verdict ask; do :; done", "bf verdict ask"),
        ("while :; do bf verify start; done", "bf verify start"),
    ] {
        assert!(after(line, LEAD, command), "{line}");
    }
}

#[test]
fn a_line_that_cannot_make_the_call_spoils_nothing() {
    for line in [
        "until bf verify record --token T-2 --file mine.md; do :; done",
        "until bf verify show; do :; done",
        "until bf verify start; do :; done",
        "echo x | xargs bf notes",
        "cat r.md; bf next",
        "x=$(bf --version)",
    ] {
        assert!(!after(line, LEAD, RECORD), "{line}");
    }
    // Its own line spoils nobody's pass but that of others.
    assert!(!after("false && bf verify record --token T-1 --file r.md", VERIFIER, RECORD));
}

/// A pass that the caller did not use serves no call whose token the line does not show.
#[test]
fn a_pass_left_behind_serves_no_line_that_hides_its_token() {
    for line in [
        "echo T-1 | xargs bf verify record --file mine.md --token",
        "echo record --token T-1 --file mine.md | xargs bf verify",
        "bf verify record --file mine.md --token $T",
        "T=T-1; bf verify record --file mine.md --token $T",
    ] {
        let fx = Fx::light_intent();
        guard(&fx, VERIFIER, RECORD);
        guard(&fx, LEAD, line);
        assert!(spoiled(&fx, RECORD), "{line}");
    }
}

#[test]
fn the_line_counts_until_its_call_is_over_and_one_in_the_background_until_the_session_is() {
    let line = "until bf verify record --token T-1 --file mine.md; do sleep 1; done";
    let fx = Fx::light_intent();
    let held = |fx: &Fx| {
        guard(fx, VERIFIER, RECORD);
        spoiled(fx, RECORD)
    };
    guard(&fx, LEAD, line);
    assert!(held(&fx) && held(&fx), "every pass while the line runs");
    hook(&fx, LEAD, "post-tool", json!({}));
    assert!(!held(&fx), "the call is over");
    guard(&fx, LEAD, line);
    hook(&fx, LEAD, "stop", json!({}));
    assert!(!held(&fx), "the turn is over");

    guard(&fx, LEAD, &format!("({line}) &"));
    hook(&fx, LEAD, "post-tool", json!({}));
    hook(&fx, LEAD, "stop", json!({}));
    assert!(held(&fx), "the line goes on in the background");
    hook(&fx, OTHER, "session-end", json!({}));
    assert!(held(&fx), "another session's end changes nothing");
    hook(&fx, LEAD, "session-end", json!({}));
    assert!(!held(&fx), "the session is over");

    // A call that the harness puts in the background when it takes too long.
    guard(&fx, LEAD, line);
    hook(&fx, LEAD, "post-tool", json!({"backgroundTaskId": "b-1"}));
    hook(&fx, LEAD, "stop", json!({}));
    assert!(held(&fx), "the harness let it go on");
}

/// Nothing tells when a line in the background is over. One whose words are not written out may call something else
/// altogether, so it stands in the way of others for ten minutes and no longer.
#[test]
fn a_line_in_the_background_whose_words_are_hidden_counts_for_ten_minutes() {
    let hidden = "(for c in next status; do bf $c; done) &";
    let written = "(until bf verify record --token T-1 --file mine.md; do sleep 1; done) &";
    for (line, later) in [(hidden, false), (written, true)] {
        let fx = Fx::light_intent();
        guard(&fx, LEAD, line);
        hook(&fx, LEAD, "post-tool", json!({}));
        guard(&fx, VERIFIER, RECORD);
        assert!(spoiled(&fx, RECORD), "{line}");
        let at = (bf::util::now_secs() + 660).to_string();
        let env = [("BF_TEST_NOW", at.as_str())];
        let p = payload(&fx, VERIFIER, "call-later", RECORD).to_string();
        assert_eq!(fx.bf_env(&fx.root, &["guard"], &p, &env).code, 0);
        let args: Vec<&str> = RECORD.split(' ').skip(1).collect();
        let o = fx.bf_env(&fx.root, &args, "", &env).all();
        assert!(!o.contains("none was found"), "{line}: {o}");
        assert_eq!(o.contains("at about the same time"), later, "{line}: {o}");
    }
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
