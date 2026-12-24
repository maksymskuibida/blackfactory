//! Who a receipt of `bf duty run` names: the guard files the caller of a line, and every run of that line names it.

use crate::common;
use common::*;
use std::fs;

/// What the harness says of one Bash call, to the guard before it and to a hook after it.
fn told_harness(fx: &Fx, args: &[&str], event: &str, id: &str, agent: &str, line: &str) {
    let said = serde_json::json!({"session_id": "lead", "agent_id": agent, "cwd": fx.root,
        "hook_event_name": event, "tool_use_id": id, "tool_name": "Bash",
        "tool_input": {"command": line}});
    let o = fx.bf_stdin(&fx.root, args, &said.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A duty with a check, and a run for it with who the receipt names.
struct Runs {
    fx: Fx,
    p: bf::store::Project,
}

impl Runs {
    fn new() -> Runs {
        let fx = Fx::light_intent();
        for name in ["x", "a", "b", "c"] {
            let why = ["--proof", "check", "--why", "x"];
            fx.must(&[&["duty", "add", name, "--for", "everyone"][..], &why].concat());
        }
        let p = fx.project();
        Runs { fx, p }
    }

    fn before(&self, id: &str, agent: &str, line: &str) {
        told_harness(&self.fx, &["guard"], "PreToolUse", id, agent, line);
    }

    fn after(&self, id: &str, agent: &str) {
        told_harness(&self.fx, &["hook", "post-tool"], "PostToolUse", id, agent, "");
    }

    fn turn_ends(&self, agent: &str) {
        told_harness(&self.fx, &["hook", "subagent-stop"], "SubagentStop", "", agent, "");
    }

    fn run(&self) -> Out {
        let args = ["duty", "run", "x", "--", "true"];
        let env = [("CLAUDE_CODE_SESSION_ID", "lead")];
        self.fx.bf_env(&self.fx.root, &args, "", &env)
    }

    /// Who the receipt of one more run names.
    fn ran_by(&self) -> String {
        let o = self.run();
        assert_eq!(o.code, 0, "{}", o.all());
        let all = bf::evidence::load_receipts(&self.p).unwrap();
        let newest = all.iter().max_by_key(|r| r.id().to_string()).unwrap();
        newest.v["ran_by"].as_str().unwrap_or("").to_string()
    }
}

const LINES: [&str; 3] = [
    "env X=1 bf duty run x -- true",
    "for f in a b c; do bf duty run $f -- true; done",
    "cd . && sh -c 'bf duty run x -- true' && timeout 60 bf duty run x -- true",
];

#[test]
fn an_agent_is_named_in_every_run_of_its_line_until_the_line_is_over() {
    let r = Runs::new();
    for (i, line) in LINES.iter().enumerate() {
        let id = format!("t{i}");
        r.before(&id, "a1", line);
        for _ in 0..3 {
            assert_eq!(r.ran_by(), "lead/a1", "{line}");
        }
        r.after(&id, "a1");
        assert_eq!(r.ran_by(), "", "the line is over: {line}");
    }
}

#[test]
fn a_session_is_named_in_every_run_of_its_line() {
    let r = Runs::new();
    for (i, line) in LINES.iter().enumerate() {
        let id = format!("t{i}");
        r.before(&id, "", line);
        for _ in 0..3 {
            assert_eq!(r.ran_by(), "lead", "{line}");
        }
        r.after(&id, "");
    }
    // Forms whose name only the shell knows, or that end the loop.
    for line in [
        "T=x; bf duty run \"$T\" -- true",
        "t() { bf duty run $1 -- true; }; t x; t x",
        "while read t; do bf duty run $t -- true; done < names.txt",
        "bf duty run $(cat name.txt) -- true",
        "for f in a b; do bf duty run $f -- true && break; done",
    ] {
        r.before("u", "", line);
        for _ in 0..2 {
            assert_eq!(r.ran_by(), "lead", "{line}");
        }
        r.after("u", "");
    }
    // The line of an agent that is under way lends the session no name.
    r.before("v", "a1", LINES[1]);
    r.before("a", "", LINES[0]);
    assert_eq!(r.ran_by(), "", "two callers, so nobody is named");
}

#[test]
fn a_run_late_in_its_line_and_one_beside_another_keep_their_caller() {
    let r = Runs::new();
    r.before("t1", "a1", LINES[1]);
    r.before("t2", "a1", LINES[1]);
    r.after("t2", "a1");
    assert_eq!(r.ran_by(), "lead/a1", "the first line is still under way");
    // The first run of the line took an hour.
    age_passes(&r, 3600);
    assert_eq!(r.ran_by(), "lead/a1");
}

/// Make every caller's pass older, signed as the guard signs it.
fn age_passes(r: &Runs, secs: u64) {
    let key = r.p.read_key().unwrap();
    let dirs = [r.fx.state_dir(), r.p.intent_state_file("x").parent().unwrap().to_path_buf()];
    let files = dirs.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten());
    let mut aged = std::collections::BTreeSet::new();
    for f in files.filter(|f| f.file_name().to_string_lossy().starts_with("caller-pass-")) {
        if !aged.insert(f.path()) {
            continue;
        }
        let mut v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(f.path()).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("sig");
        for time in ["at", "over"] {
            if let Some(at) = v[time].as_u64() {
                v[time] = serde_json::json!(at - secs);
            }
        }
        let sig = bf::util::hmac_sha256_hex(key.trim().as_bytes(), v.to_string().as_bytes());
        v["sig"] = serde_json::json!(sig);
        fs::write(f.path(), v.to_string()).unwrap();
    }
    assert!(!aged.is_empty());
}

#[test]
fn a_run_in_the_background_is_named_beyond_the_turn_for_a_while() {
    let r = Runs::new();
    r.before("t1", "a1", &format!("({}) &", LINES[1]));
    r.after("t1", "a1");
    age_passes(&r, 3600);
    assert_eq!(r.ran_by(), "lead/a1", "the turn goes on");
    r.turn_ends("a1");
    assert_eq!(r.ran_by(), "lead/a1");
    assert_eq!(r.ran_by(), "lead/a1");
    age_passes(&r, 700);
    assert_eq!(r.ran_by(), "", "the pass is no longer good");
}
