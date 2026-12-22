//! T-16 (C-28, D-195, TH-32): with an agent bound to a kind, the guard still decides a call in a median of
//! 30 ms and a 99th percentile of 100 ms, reading one file.
//!
//! `timing_guard_bound_kind` runs the guard on a table with 50 bindings for a bound builder's write and a
//! bound designer's shell call, beside the same calls of today's agent type in the same run, 200 times each,
//! and asserts three lines: the bound median is at most 1.25 times the unbound median, the bound median is at
//! most 30 ms and the bound 99th percentile is at most 100 ms.
//!
//! The project is a fresh temporary one with its own `bf init` (`Fx::new`, under the temporary folder, never
//! the workspace's), and every call goes to the engine cargo built for this test (`common::bin`), never the
//! `bf` on the path, so no pass or binding lands in the live state folder. The test's name starts with
//! `timing_`, so the default suite and a unit's check leave it out and the extended suite runs it alone
//! (`.config/nextest.toml`); it is run at each checkpoint close, never in a unit's check.

mod common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

/// The agent files of the four roles, copied from the harness as the installer writes them.
const FILES: [&str; 4] = ["implementer", "reviewer", "verifier", "judge"];

/// How many bindings the guard table holds, and how many times each call is timed.
const BINDINGS: usize = 50;
const SAMPLES: usize = 200;

/// The limits of T-12 and the relative bound of R-95 (the designer's call, T-16).
const RELATIVE: f64 = 1.25;
const MEDIAN_MS: f64 = 30.0;
const P99_MS: f64 = 100.0;

fn agent_source(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/agents")
        .join(format!("{name}.md"))
}

/// The four agent files installed, and the guard table rewritten, so it marks the new harness.
fn install(fx: &Fx) {
    let d = fx.root.join(".claude/agents");
    fs::create_dir_all(&d).unwrap();
    for f in FILES {
        fs::copy(agent_source(f), d.join(format!("{f}.md"))).unwrap();
    }
    fx.project().write_guard().unwrap();
}

/// A guard payload of one call: with the agent type and id of an agent, or with neither.
fn payload(fx: &Fx, cwd: &Path, agent: Option<(&str, &str)>, tool: &str, input: Value) -> String {
    let mut p = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy(),
        "session_id": "sess-1"});
    if let Some((atype, id)) = agent {
        p["agent_type"] = json!(atype);
        p["agent_id"] = json!(id);
    }
    let _ = fx;
    p.to_string()
}

/// The guard's answer to a payload, read through the fixture's own call (which ties the session once).
fn decide(fx: &Fx, payload: &str) -> String {
    let o = fx.bf_stdin(&fx.root, &["guard"], payload);
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "abstain".into(),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            let d = h["permissionDecision"].as_str().unwrap().to_string();
            if d == "deny" {
                format!(
                    "deny: {}",
                    h["permissionDecisionReason"].as_str().unwrap_or("")
                )
            } else {
                d
            }
        }
    }
}

/// One timed call: the engine's own guard as a child process, with the standard input of the hook, and the
/// milliseconds it took from the start to the answer. It is spawned with no help of the fixture's, so the
/// time is the guard's and the process's alone. A call that is not answered with exit 0 fails the test.
fn timed_guard(fx: &Fx, cwd: &Path, payload: &str) -> f64 {
    use std::io::Write;
    let t = Instant::now();
    let mut c = Command::new(bin());
    c.env("BF_STATE_HOME", &fx.state_base)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .arg("guard")
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .ok();
    let o = child.wait_with_output().unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    ms
}

/// The median and the 99th percentile of the samples, in milliseconds.
fn stats(v: &[f64]) -> (f64, f64) {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (
        v[v.len() / 2],
        v[((v.len() as f64 - 1.0) * 0.99).round() as usize],
    )
}

/// The claim of an agent: the guard sees the call, then the command runs and binds the agent to the kind of
/// its token.
fn claim(fx: &Fx, agent: &str, key: &str) {
    let tok = bf::run::issue_token(&fx.project(), key).unwrap();
    let cmd = format!("bf roles claim --token {tok}");
    let p = payload(
        fx,
        &fx.root,
        Some(("implementer", agent)),
        "Bash",
        json!({"command": cmd}),
    );
    let d = decide(fx, &p);
    assert!(!d.starts_with("deny"), "{key}: {d}");
    let o = fx.bf_in(&fx.root, &["roles", "claim", "--token", &tok]);
    assert_eq!(o.code, 0, "{key}: {}", o.all());
}

fn bindings(fx: &Fx) -> Vec<Value> {
    let t: Value = serde_json::from_str(&fs::read_to_string(fx.project().guard_path()).unwrap())
        .expect("the guard table is JSON");
    t["bindings"].as_array().cloned().unwrap_or_default()
}

/// The four calls of the measure: a builder's write and a designer's shell call, each from a bound agent and
/// from an agent of today's type, with the payloads the hook sends.
struct Calls {
    cwd_build: PathBuf,
    bound_write: String,
    plain_write: String,
    bound_shell: String,
    plain_shell: String,
}

/// A project with a running unit, the four agent files installed and a guard table of `BINDINGS` bindings:
/// the filler agents of builder and designer kinds first, the measured builder and designer last, so the
/// lookup of the measured agents is as far into the table as it can be.
fn rig() -> (Fx, Calls) {
    let fx = Fx::new();
    fx.tiny();
    fx.start_test_run();
    install(&fx);
    let wc = PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    );
    let fillers = BINDINGS - 2;
    for i in 0..fillers {
        // The subject of a filler names no unit: the claim binds by the shape of the key.
        let key = if i % 2 == 0 {
            format!("F-{i}:builder")
        } else {
            format!("F-{i}:designer")
        };
        claim(&fx, &format!("ag-fill-{i}"), &key);
    }
    claim(&fx, "ag-designer", "design:designer");
    claim(&fx, "ag-builder", "U-1:builder");
    let b = bindings(&fx);
    assert_eq!(b.len(), BINDINGS, "the table holds the bindings: {b:?}");
    for (agent, kind) in [("ag-builder", "builder"), ("ag-designer", "designer")] {
        assert!(
            b.iter().any(|e| e["agent"] == agent && e["kind"] == kind),
            "{agent} is not bound to {kind}: {b:?}"
        );
    }

    let target = wc.join("src/hello.txt");
    let write = json!({"file_path": target.to_string_lossy(), "content": "x"});
    let shell = json!({"command": "bf record list --json"});
    let calls = Calls {
        bound_write: payload(
            &fx,
            &wc,
            Some(("implementer", "ag-builder")),
            "Write",
            write.clone(),
        ),
        plain_write: payload(&fx, &wc, Some(("builder", "ag-plain-b")), "Write", write),
        bound_shell: payload(
            &fx,
            &fx.root,
            Some(("implementer", "ag-designer")),
            "Bash",
            shell.clone(),
        ),
        plain_shell: payload(
            &fx,
            &fx.root,
            Some(("designer", "ag-plain-d")),
            "Bash",
            shell,
        ),
        cwd_build: wc,
    };
    (fx, calls)
}

#[test]
fn timing_guard_bound_kind() {
    let (fx, c) = rig();

    // The four calls are decided alike (none is refused), so the time is of the same path of the guard.
    for (name, p) in [
        ("bound builder write", &c.bound_write),
        ("builder write of today's type", &c.plain_write),
        ("bound designer shell call", &c.bound_shell),
        ("designer shell call of today's type", &c.plain_shell),
    ] {
        let d = decide(&fx, p);
        assert!(!d.starts_with("deny"), "{name} is refused: {d}");
    }

    // Warm the files and the process cache, then time the four calls in turn, the order rotating, so a
    // drift of the machine falls on each of them alike.
    let rows: [(&str, &String, &Path); 4] = [
        ("bound write", &c.bound_write, &c.cwd_build),
        ("plain write", &c.plain_write, &c.cwd_build),
        ("bound shell", &c.bound_shell, &fx.root),
        ("plain shell", &c.plain_shell, &fx.root),
    ];
    for (_, p, cwd) in &rows {
        for _ in 0..5 {
            timed_guard(&fx, cwd, p);
        }
    }
    let mut samples: [Vec<f64>; 4] = Default::default();
    for i in 0..SAMPLES {
        for k in 0..rows.len() {
            let at = (i + k) % rows.len();
            let (_, p, cwd) = rows[at];
            samples[at].push(timed_guard(&fx, cwd, p));
        }
    }

    println!(
        "\nT-16 bf guard with {BINDINGS} bindings, {SAMPLES} calls each (target median {MEDIAN_MS} ms, p99 {P99_MS} ms, bound/plain {RELATIVE}):"
    );
    let mut failures = Vec::new();
    for (bound, plain, what) in [(0, 1, "builder write"), (2, 3, "designer shell call")] {
        let (bm, bp99) = stats(&samples[bound]);
        let (pm, pp99) = stats(&samples[plain]);
        let ratio = bm / pm;
        println!(
            "  {what:<20} bound median {bm:>6.1} ms p99 {bp99:>6.1} ms | today's type median {pm:>6.1} ms p99 {pp99:>6.1} ms | ratio {ratio:.2}"
        );
        if ratio > RELATIVE {
            failures.push(format!(
                "{what}: the bound median {bm:.1} ms is {ratio:.2} times the median {pm:.1} ms of today's type (at most {RELATIVE})"
            ));
        }
        if bm > MEDIAN_MS {
            failures.push(format!(
                "{what}: the bound median {bm:.1} ms is over {MEDIAN_MS} ms"
            ));
        }
        if bp99 > P99_MS {
            failures.push(format!(
                "{what}: the bound 99th percentile {bp99:.1} ms is over {P99_MS} ms"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
