//! Timing tests. T-1: queries and state changes on 1,000 records. T-11: gate pages.
//! T-12: the guard hook. They print medians and fail only on gross regressions:
//! the thresholds are several times the design targets because the machine may be busy.
//! A budget timing measures wall time, what the caller waits, and fails over its limit only in a release
//! build; in a debug build it prints its time and passes.
//! Run with `cargo test --package=bf timing:: -- --nocapture --test-threads=1` to see the numbers
//! (the test files are one program, so a file is selected by its test path, not by `--test`).

use crate::common;
use common::*;
#[path = "support/wall_time.rs"]
mod wall_time;
use wall_time::{budget, measure, ms, stats};
use std::fs;
use std::time::Instant;

/// The wall time of one call of the engine through the fixture, in milliseconds.
fn wall_ms<T>(f: impl FnOnce() -> T) -> (T, f64) {
    let (v, d) = measure(f);
    (v, ms(d))
}

fn time_cmd(fx: &Fx, args: &[&str], n: usize) -> (f64, f64) {
    let mut v = Vec::new();
    for _ in 0..n {
        let (o, t) = wall_ms(|| fx.bf(args));
        v.push(t);
        assert!(o.code == 0 || o.code == 2, "{args:?}: {}", o.all());
    }
    stats(&mut v)
}

#[test]
fn t12_the_guard_hook_is_fast() {
    let fx = Fx::light_intent();
    let calls = [
        serde_json::json!({"tool_name": "Write", "tool_input": {"file_path": fx.root.join("src/a.rs").to_string_lossy()}, "cwd": fx.root.to_string_lossy()}),
        serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "cargo test && git status | head"}, "cwd": fx.root.to_string_lossy()}),
        serde_json::json!({"tool_name": "Write", "tool_input": {"file_path": fx.root.join("factory/policy.toml").to_string_lossy()}, "cwd": fx.root.to_string_lossy()}),
    ];
    println!("\nT-12 bf guard, one child process per call (target median 30 ms, p99 100 ms):");
    for (i, c) in calls.iter().enumerate() {
        let payload = c.to_string();
        let mut v = Vec::new();
        for _ in 0..60 {
            let (o, t) = wall_ms(|| fx.bf_stdin(&fx.root, &["guard"], &payload));
            v.push(t);
            assert_eq!(o.code, 0);
        }
        let (m, p99) = stats(&mut v);
        println!(
            "  call {i} ({})   median {m:>6.1} ms   p99 {p99:>6.1} ms",
            c["tool_name"]
        );
        budget("guard median (target 30)", m, 100.0);
        budget("guard p99 (target 100)", p99, 400.0);
    }
}

#[test]
fn guard_stays_fast_with_a_full_table() {
    // T-12 with the most entries a table holds: refusals that do not match, notices, and one that stops the call.
    use bf::around::hooktable::*;
    let fx = Fx::light_intent();
    let mut table = Table::default();
    for i in 0..MAX_ENTRIES {
        let last = i + 1 == MAX_ENTRIES;
        let text = format!("The part {i} is off limits.");
        let new = New {
            event: "pre-tool".into(),
            tool: String::new(),
            command: if last { "git push*".into() } else { format!("tool{i} * --flag*") },
            path: String::new(),
            action: if i % 2 == 1 { Action::Refuse { text } } else { Action::Notice { text } },
            scope: Scope::Everyone,
            end: End::Always,
            intent: String::new(),
            by: "lead".into(),
            at: "2026-01-01T00:00:00Z".into(),
        };
        add(&mut table, new).unwrap();
    }
    write(&fx.state_dir(), &table).unwrap();
    let long = (0..400).map(|i| format!("echo {i} > out{i}.txt")).collect::<Vec<_>>();
    for (command, stopped) in [
        ("cargo test && git status | head".to_string(), false),
        (long.join(" && "), false),
        ("git push origin main".to_string(), true),
    ] {
        let payload = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": command},
            "session_id": "s", "agent_id": "a1", "agent_type": "builder",
            "cwd": fx.root.to_string_lossy()})
        .to_string();
        let mut v = Vec::new();
        for _ in 0..60 {
            let (o, t) = wall_ms(|| fx.bf_stdin(&fx.root, &["guard"], &payload));
            v.push(t);
            assert_eq!(o.stdout.contains("\"deny\""), stopped, "{}", o.all());
        }
        let (m, p99) = stats(&mut v);
        println!("  full table   median {m:>6.1} ms   p99 {p99:>6.1} ms");
        budget("guard median with a full table", m, 100.0);
        budget("guard p99 with a full table", p99, 400.0);
    }
}

#[test]
fn a_rule_that_matches_stays_fast_for_a_worker_and_the_lead() {
    // T-12: who is under whom stands in the logs, and the hook keeps the answer while no log changes.
    let fx = Fx::light_intent();
    let add = ["hooks", "add", "pre-tool", "--refuse", "x", "--tool", "Bash"];
    fx.must(&add);
    let made = ["cleanup", "add", "session", "worker", "--why", "builds", "--intent", "first"];
    let env = [("CLAUDE_CODE_SESSION_ID", "lead"), ("BF_SESSION", "lead")];
    assert_eq!(fx.bf_env(&fx.root, &made, "", &env).code, 0);
    let p = fx.project();
    let note = |n: usize| {
        let text = format!("message {n}");
        let line = serde_json::json!({"text": text, "session": "lead", "prompt_id": text});
        ("human.turn".to_string(), line)
    };
    bf::events::append_many(&p, (0..1500).map(note).collect()).unwrap();
    let later = (bf::util::now_secs() + 600).to_string();
    for (session, stopped) in [("worker", true), ("lead", false)] {
        let payload = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "ls"},
            "session_id": session, "cwd": fx.root.to_string_lossy()})
        .to_string();
        let mut v = Vec::new();
        for _ in 0..60 {
            let env = [("BF_TEST_NOW", later.as_str())];
            let (o, t) = wall_ms(|| fx.bf_env(&fx.root, &["guard"], &payload, &env));
            v.push(t);
            assert_eq!(o.stdout.contains("\"deny\""), stopped, "{}", o.all());
        }
        let (m, p99) = stats(&mut v);
        println!("  {session} with a rule   median {m:>6.1} ms   p99 {p99:>6.1} ms");
        budget("guard median with a rule that matches", m, 100.0);
        budget("guard p99 with a rule that matches", p99, 400.0);
    }
}

#[test]
fn a_hook_with_nothing_to_say_stays_fast() {
    // The start and the end of a turn look at every rule file and read no log while nothing changed.
    let fx = Fx::light_intent();
    let rules = fx.root.join(".claude/rules");
    fs::create_dir_all(&rules).unwrap();
    for n in 0..20 {
        fs::write(rules.join(format!("r{n}.md")), "One rule.\n".repeat(400)).unwrap();
    }
    let p = fx.project();
    let note = |n: usize| {
        let line = serde_json::json!({"text": format!("line {n}")});
        ("workspace.note".to_string(), line)
    };
    let lines = (0..5000).map(note).collect();
    bf::events::append_many_at(&p, bf::events::Place::Workspace, lines).unwrap();
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let payload = serde_json::json!({"session_id": session, "tool_name": "Read",
        "tool_input": {"file_path": "README.md"}, "cwd": fx.root.to_string_lossy()});
    let payload = payload.to_string();
    // The first one makes the first sight.
    fx.bf_stdin(&fx.root, &["hook", "prompt"], &payload);
    fx.bf_stdin(&fx.root, &["hook", "stop"], &payload);
    for args in [&["hook", "prompt"][..], &["hook", "stop"], &["guard"]] {
        let mut v = Vec::new();
        for _ in 0..30 {
            let (o, t) = wall_ms(|| fx.bf_stdin(&fx.root, args, &payload));
            v.push(t);
            assert_eq!(o.code, 0);
            assert!(matches!(o.stdout.trim(), "" | "{}"), "{}", o.all());
        }
        let (m, p99) = stats(&mut v);
        println!("  bf {args:?}   median {m:>6.1} ms   p99 {p99:>6.1} ms");
        budget("a hook with nothing to say, median", m, 150.0);
    }
}

#[test]
fn t12_the_guard_stays_fast_with_twenty_intents() {
    // R-12: one table with a section for each of 20 intents.
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf")).unwrap();
    let work = root.join(".bf/work");
    let mut sections = Vec::new();
    let mut entries = Vec::new();
    let mut sessions = Vec::new();
    for n in 0..20 {
        let name = format!("intent-{n}");
        sections.push(
            serde_json::json!({"space": "default", "intent": name, "count": 40, "hash": "h",
            "state": "/nonexistent", "worktrees": [],
            "absent": {"on": false, "returning": [], "deny_tools": []}}),
        );
        entries.push(serde_json::json!({"space": "default", "intent": name, "flat": false,
            "drafts": format!(".bf/intents/default/{name}/drafts"), "pages": format!(".bf/intents/default/{name}/pages"),
            "idea": format!("factory/spaces/default/intents/{name}/idea.md")}));
        sessions.push(serde_json::json!({"id": format!("s{n}"), "space": "default", "intent": name, "conductor": false}));
    }
    let fx = Fx::new();
    let state = fx.state_base.join("p1");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("key"), "k").unwrap();
    let table = serde_json::json!({"v": 2, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
        "state_dir": state.to_string_lossy(), "state_id": "p1", "deny_commands": [], "work_prefix": work.to_string_lossy(), "sections": sections,
        "intents": entries, "sessions": sessions});
    write_signed(&root, table);
    // The table counts: a write into the log it covers is refused.
    let closed = serde_json::json!({"tool_name": "Write", "session_id": "s2",
        "tool_input": {"file_path": root.join("factory/log/events.jsonl").to_string_lossy()}, "cwd": root.to_string_lossy()});
    let o = fx.bf_stdin(&root, &["guard"], &closed.to_string());
    assert!(o.stdout.contains("deny"), "{}", o.all());
    let payload = serde_json::json!({"tool_name": "Write", "session_id": "s2", "agent_type": "builder",
        "tool_input": {"file_path": root.join("src/a.rs").to_string_lossy()}, "cwd": root.to_string_lossy()})
    .to_string();
    let mut v = Vec::new();
    for _ in 0..60 {
        let (o, t) = wall_ms(|| fx.bf_stdin(&root, &["guard"], &payload));
        v.push(t);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(!o.stdout.contains("deny"), "{}", o.stdout);
    }
    let (m, p99) = stats(&mut v);
    println!("  20 intents   median {m:>6.1} ms   p99 {p99:>6.1} ms");
    budget("guard median with 20 intents", m, 100.0);
    budget("guard p99 with 20 intents", p99, 400.0);
}

#[test]
fn t4_the_guard_stays_fast_on_a_long_heredoc_and_a_long_command() {
    let fx = Fx::new();
    fx.project().write_guard().unwrap();
    // A script body of about 200 KB on the standard input of an interpreter, and a long chain.
    let body = "x = 'factory/records .bf/guard.json'\n".repeat(6000);
    let chain = (0..400)
        .map(|i| format!("echo {i} > out{i}.txt"))
        .collect::<Vec<_>>()
        .join(" && ");
    for cmd in [
        format!("python3 - <<'EOF'\n{body}EOF"),
        format!("cat > a.txt <<'EOF'\n{body}EOF"),
        chain,
    ] {
        let payload = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": fx.root.to_string_lossy()}).to_string();
        let mut v = Vec::new();
        for _ in 0..20 {
            let (o, t) = wall_ms(|| fx.bf_stdin(&fx.root, &["guard"], &payload));
            v.push(t);
            assert_eq!(o.code, 0);
            assert!(!o.stdout.contains("deny"), "{}", o.stdout);
        }
        let (m, p99) = stats(&mut v);
        println!("  T-4 long command  median {m:>6.1} ms   p99 {p99:>6.1} ms");
        budget("guard median on a long command", m, 100.0);
        budget("guard p99 on a long command", p99, 400.0);
    }
}

/// A project with its signed guard table: the root and the path of its log, which the guard keeps closed.
fn guarded() -> (Fx, std::path::PathBuf, &'static str) {
    let fx = Fx::light_intent();
    fx.project().write_guard().unwrap();
    let root = fs::canonicalize(&fx.root).unwrap();
    (fx, root, "factory/log/events.jsonl")
}

#[test]
fn t12_a_line_of_two_hundred_kilobytes_of_brace_groups_is_refused_well_inside_a_second() {
    // The brace expansion is counted before it is made, so its work stays bounded, and the closed path that
    // stands beside it is still seen.
    let (fx, root, log) = guarded();
    let cmd = format!("rm x{} {log}", "{a,b}".repeat(40_000));
    for agent in AGENTS {
        for with_root in [false, true] {
            let mut p = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                "cwd": root.to_string_lossy(), "session_id": "s"});
            if !agent.is_empty() {
                p["agent_type"] = serde_json::json!(agent);
            }
            let root_s = root.to_string_lossy().to_string();
            let args: Vec<&str> = if with_root {
                vec!["guard", "--root", &root_s]
            } else {
                vec!["guard"]
            };
            let (o, took) = wall_ms(|| fx.bf_stdin(&root, &args, &p.to_string()));
            assert_eq!(o.code, 0, "{}", o.all());
            assert!(o.stdout.contains("deny"), "{agent:?}: {}", o.stdout);
            budget(
                &format!("{agent:?} root={with_root}: a line of 200 KB of brace groups"),
                took,
                1000.0,
            );
        }
    }
}

/// The payload kinds of a call to the guard, which has no rule for a kind of agent: none, and one.
const AGENTS: [&str; 2] = ["", "builder"];

#[test]
fn t12_a_long_tangled_line_is_answered_inside_the_hooks_limit() {
    // The guard spends a budget of steps on one shell line and refuses past it, or at the last safe
    // moment: the hook's own limit is 5 s, and a call that runs past that is let through.
    let (fx, root, l) = guarded();
    let lines = [
        format!("echo {}; rm {l}", "$(echo a)x".repeat(30_000)),
        format!("echo {}; rm {l}", "$(echo a)".repeat(8000)),
        format!(
            "{}rm {l}",
            (0..8000).map(|i| format!("A{i}=x; ")).collect::<String>()
        ),
        format!("{}rm {l}", "cd factory && cd .. && ".repeat(700)),
        format!("{}rm events.jsonl", "cd factory/log && cd ../.. && ".repeat(500) + "cd factory/log && "),
    ];
    for agent in AGENTS {
        for with_root in [false, true] {
            for (n, line) in lines.iter().enumerate() {
                let mut p = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": line},
                    "cwd": root.to_string_lossy(), "session_id": "s"});
                if !agent.is_empty() {
                    p["agent_type"] = serde_json::json!(agent);
                }
                let root_s = root.to_string_lossy().to_string();
                let args: Vec<&str> = if with_root {
                    vec!["guard", "--root", &root_s]
                } else {
                    vec!["guard"]
                };
                let (o, took) = wall_ms(|| fx.bf_stdin(&root, &args, &p.to_string()));
                assert_eq!(o.code, 0, "{}", o.all());
                assert_eq!(o.stdout.trim().lines().count(), 1, "{}", o.stdout);
                assert!(o.stdout.contains("deny"), "line {n}: {}", o.stdout);
                budget(
                    &format!("{agent:?} root={with_root}: line {n} of {} bytes", line.len()),
                    took,
                    4500.0,
                );
            }
        }
    }
}

#[test]
fn t12_the_guard_needs_only_stdin_the_table_and_the_key() {
    // No git repository and no factory folder: what is left is the signed table and the state folder.
    let (fx, root, log) = guarded();
    fs::remove_dir_all(root.join(".git")).unwrap();
    fs::remove_dir_all(root.join("factory")).unwrap();
    let payload = serde_json::json!({"tool_name": "Write", "tool_input": {"file_path": root.join(log).to_string_lossy()}, "cwd": root.to_string_lossy()});
    let o = fx.bf_stdin(&root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(o.json()["hookSpecificOutput"]["permissionDecision"], "deny");
}

/// Append `n` well-formed, correctly chained events straight to the log and move the head with them.
fn long_log(fx: &Fx, n: usize) {
    use serde_json::{json, Map, Value};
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
    for _ in 0..n {
        count += 1;
        let mut m = Map::new();
        m.insert("seq".into(), json!(count));
        m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
        m.insert("kind".into(), json!("note"));
        m.insert("prev".into(), json!(prev));
        m.insert("text".into(), json!(format!("filler event {count}")));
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

#[test]
fn t13_status_on_a_long_log_stays_quick() {
    let fx = Fx::new();
    long_log(&fx, 20_000);
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    let (med, p99) = time_cmd(&fx, &["status"], 5);
    println!("status on a 20,000-event log: median {med:.0} ms, p99 {p99:.0} ms");
    budget("status", med, 1500.0);
    let (med, _) = time_cmd(&fx, &["next"], 3);
    println!("next on a 20,000-event log: median {med:.0} ms");
    budget("next", med, 1500.0);
}

/// The calls a session waits for all the time, on an intent of the one flow with a long log: the guard, the
/// end of a turn, a permission prompt while the human is away, the status line and `bf next`. The hooks and the
/// guard may not grow with the log, so each is also held against the same call on a short one.
#[test]
fn timing_the_calls_of_the_one_flow_on_a_long_log() {
    let session = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
    let timed = |events: usize| -> Vec<(&'static str, f64)> {
        let fx = Fx::light_intent();
        fx.human("/factory:human-absent");
        long_log(&fx, events);
        fx.must(&["next"]);
        let cwd = fx.root.to_string_lossy().to_string();
        let hook = |name: &str| {
            serde_json::json!({"session_id": session, "cwd": cwd, "hook_event_name": name,
                "tool_name": "Bash", "tool_input": {"command": "git status"}})
            .to_string()
        };
        let calls: [(&'static str, &[&str], String); 5] = [
            ("guard", &["guard"], hook("PreToolUse")),
            ("hook stop", &["hook", "stop"], hook("Stop")),
            ("hook permission", &["hook", "permission"], hook("PermissionRequest")),
            ("status line", &["progress"], hook("Status")),
            ("next", &["next"], String::new()),
        ];
        let mut out = Vec::new();
        for (name, args, payload) in &calls {
            let mut v = Vec::new();
            for _ in 0..15 {
                let (o, t) = wall_ms(|| fx.bf_stdin(&fx.root, args, payload));
                assert_eq!(o.code, 0, "{name}: {}", o.all());
                if *name == "hook permission" {
                    assert!(o.stdout.contains("deny"), "{}", o.stdout);
                }
                v.push(t);
            }
            out.push((*name, stats(&mut v).0));
        }
        out
    };
    let (short, long) = (timed(20), timed(5_000));
    for ((name, before), (_, after)) in short.iter().zip(&long) {
        println!("{name}: {before:.1} ms on a short log, {after:.1} ms on one of 5,000 lines");
        match *name {
            "status line" => budget(name, *after, 500.0),
            "next" => budget(name, *after, 1500.0),
            _ => {
                budget(name, *after, 150.0);
                budget(&format!("{name}, what the long log adds"), after - before, 60.0);
            }
        }
    }
}

/// K-11 r2.6: the prompt hook is ended by the harness after 5 s, so every lock it takes waits within
/// one shared limit (`HOOK_WAIT_MS`), from its first step on, and the hook is refused as a wait is.
#[test]
fn the_prompt_hook_under_a_held_lock_returns_within_its_wait_cap() {
    let fx = Fx::new();
    let p = fx.project();
    let held = bf::lock::workspace(&p, "hold the workspace lock").unwrap();
    let payload = serde_json::json!({
        "cwd": fx.root.to_string_lossy(),
        "hook_event_name": "UserPromptSubmit",
        "prompt": "hello there",
        "session_id": "sess-capped",
    })
    .to_string();
    let t = Instant::now();
    let o = fx.bf_env(
        &fx.root,
        &["human-turn"],
        &payload,
        &[("BF_TEST_UNTIED", "1")],
    );
    let took = t.elapsed();
    drop(held);
    // The message is written before any lock is waited for; the steps after it wait up to the cap and
    // no further, and what they could not do stays due. The hook never fails for it.
    assert_eq!(o.code, 0, "{}", o.all());
    let cap = std::time::Duration::from_millis(bf::lock::HOOK_WAIT_MS);
    assert!(
        took < cap + std::time::Duration::from_millis(2500),
        "the hook waited {took:?}"
    );
    fx.must(&["next"]);
    let log = fs::read_to_string(p.workspace_log_path()).unwrap_or_default()
        + &fs::read_to_string(p.log_path()).unwrap_or_default();
    assert!(log.contains("hello there"), "the message is kept");
}

/// A table of 20 intents, with the harness's folders under `home`, written
/// unsigned into a folder with no `factory/` (T-2, C-6).
fn twenty_intent_table(root: &std::path::Path, home: &std::path::Path, state: &std::path::Path) {
    let work = root.join(".bf/work");
    let (mut sections, mut entries, mut sessions) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..20 {
        let name = format!("intent-{n}");
        sections.push(
            serde_json::json!({"space": "default", "intent": name, "count": 40, "hash": "h",
            "state": "/nonexistent", "worktrees": [],
            "absent": {"on": false, "returning": [], "deny_tools": []}}),
        );
        entries.push(serde_json::json!({"space": "default", "intent": name, "flat": false,
            "drafts": format!(".bf/intents/default/{name}/drafts"), "pages": format!(".bf/intents/default/{name}/pages"),
            "idea": format!("factory/spaces/default/intents/{name}/idea.md")}));
        sessions.push(serde_json::json!({"id": format!("s{n}"), "space": "default", "intent": name, "conductor": false}));
    }
    let folder = |kind: &str, d: &str| {
        let p = home.join(d).to_string_lossy().to_string();
        serde_json::json!({"kind": kind, "abs": p, "real": p})
    };
    let table = serde_json::json!({"v": 2, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
        "deny_commands": [], "work_prefix": work.to_string_lossy(), "sections": sections,
        "intents": entries, "sessions": sessions, "state_dir": state.to_string_lossy(),
        "state_id": "p1",
        "harness": {"folders": [folder("session", ".claude/sessions"), folder("transcript", ".claude/projects")],
            "variables": ["CLAUDE_CODE_SESSION_ID", "BF_SESSION"]}});
    write_signed(root, table);
}

/// Write a guard table sealed with the key `k`, as the engine seals its own. One with no seal counts for nothing
/// where no project's settings lie beside it, and a test on it would measure nothing.
fn write_signed(root: &std::path::Path, mut table: serde_json::Value) {
    let sig = bf::util::hmac_sha256_hex(b"k", serde_json::to_string(&table).unwrap().as_bytes());
    table["sig"] = serde_json::json!(sig);
    fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
}

#[test]
fn timing_guard_twenty_intents() {
    // T-2: 20 intents, 500 calls in each series, with a state variable set and
    // with none, under a fixture home given by the test seam. The series write by plain paths, by paths
    // with `..` parts, through a link, and by a `..` that follows a link; a last series runs the call
    // that files the pass of an acceptance with 20 passes in the folder, 19 of them old.
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let root = base.join("proj");
    let home = base.join("home");
    // The state folder the call finds by the resolver: `BF_STATE_HOME`'s base with the project id under
    // it, or `.local/state/blackfactory` under the fixture home when no variable is set.
    let state_base = base.join("state");
    let home_state_base = home.join(".local/state/blackfactory");
    let state = state_base.join("p1");
    let home_state = home_state_base.join("p1");
    fs::create_dir_all(&home_state).unwrap();
    fs::write(home_state.join("key"), "k").unwrap();
    for d in [
        root.join(".bf"),
        home.join(".claude/sessions"),
        home.join("sub"),
        state.clone(),
    ] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(state.join("key"), "k").unwrap();
    twenty_intent_table(&root, &home, &state);
    let lnk = base.join("lnk");
    std::os::unix::fs::symlink(home.join("sub"), &lnk).unwrap();
    let lnk2 = base.join("lnk2");
    std::os::unix::fs::symlink(home.join(".claude"), &lnk2).unwrap();
    let fx = Fx::new();
    let write = |p: String| {
        serde_json::json!({"tool_name": "Write", "session_id": "s2", "agent_type": "builder",
            "tool_input": {"file_path": p}, "cwd": root.to_string_lossy()})
        .to_string()
    };
    let here = root.to_string_lossy().to_string();
    let series: Vec<(&str, String, bool)> = vec![
        ("plain", write(format!("{here}/src/a.rs")), false),
        ("dotdot", write(format!("{here}/src/../src/a.rs")), false),
        ("link", write(format!("{}/x.rs", lnk.display())), false),
        ("dotdot after link", write(format!("{}/../.claude/sessions/1.json", lnk.display())), true),
        ("link to harness", write(format!("{}/sessions/1.json", lnk2.display())), true),
        (
            "harness folder",
            write(format!("{}/.claude/sessions/1.json", home.display())),
            true,
        ),
        (
            "accept",
            serde_json::json!({"tool_name": "Bash", "session_id": "s2",
                "tool_input": {"command": "bf space edit accept --quote hi"}, "cwd": root.to_string_lossy()})
            .to_string(),
            false,
        ),
    ];
    for state_var in [true, false] {
        for (name, payload, denied) in &series {
            let pass_dir = if state_var { &state } else { &home_state }.join("space-edit-passes");
            let mut v = Vec::new();
            for _ in 0..500 {
                if *name == "accept" {
                    fs::create_dir_all(&pass_dir).unwrap();
                    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
                    for i in 0..19 {
                        let f = fs::File::create(pass_dir.join(format!("old-{i}.json"))).unwrap();
                        f.set_modified(old).unwrap();
                    }
                    fs::write(pass_dir.join("fresh.json"), "{}").unwrap();
                }
                let mut env: Vec<(&str, String)> =
                    vec![("BF_TEST_ACCOUNT_HOME", home.to_string_lossy().to_string())];
                if state_var {
                    // The variable names the base folder; the call joins the project id under it.
                    env.push(("BF_STATE_HOME", state_base.to_string_lossy().to_string()));
                } else {
                    // Neither variable: the call finds the state folder by the account lookup.
                    env.push(("BF_STATE_HOME", UNSET_VARIABLE.to_string()));
                    env.push(("XDG_STATE_HOME", UNSET_VARIABLE.to_string()));
                }
                let env_ref: Vec<(&str, &str)> =
                    env.iter().map(|(k, x)| (*k, x.as_str())).collect();
                // The setup of the call is not the hook's time: only the call is timed.
                let (o, t) = wall_ms(|| fx.bf_env(&root, &["guard"], payload, &env_ref));
                v.push(t);
                assert_eq!(o.code, 0, "{}", o.all());
                // The timed call is the one it should be: the decision is the expected one, and the
                // accept call files its pass and removes the 19 old ones, not an early deny or abstain.
                assert_eq!(
                    o.stdout.contains("\"deny\""),
                    *denied,
                    "{name}: {}",
                    o.all()
                );
                if *name == "accept" {
                    assert!(pass_dir.join("s2.json").is_file(), "{name}: no pass filed");
                    let left: Vec<String> = fs::read_dir(&pass_dir)
                        .unwrap()
                        .flatten()
                        .map(|e| e.file_name().to_string_lossy().to_string())
                        .collect();
                    assert!(
                        left.iter().all(|n| !n.starts_with("old-")),
                        "{name}: {left:?}"
                    );
                }
            }
            let (m, p99) = stats(&mut v);
            println!(
                "  {name:<18} state variable {state_var:<5} median {m:>6.1} ms   p99 {p99:>6.1} ms"
            );
            budget(&format!("{name}: guard median with 20 intents"), m, 100.0);
            budget(&format!("{name}: guard p99 with 20 intents"), p99, 400.0);
        }
    }
}

/// A budget timing runs and prints its time in either kind of build, and
/// fails over its limit only in a release build. A measured time set over its limit is tried in the
/// kind of build this test runs in, and in each kind by `budget_in`.
#[test]
fn the_budget_fails_over_its_limit_only_in_a_release_build() {
    let (_, took) = wall_ms(fx_free_work);
    assert!(took >= 0.0);
    // A limit set below the measured time, tried in both kinds of build.
    let limit = (took / 2.0).min(took - 0.001).max(0.0);
    wall_time::budget_in(false, "a debug build prints and passes", took + 1.0, limit);
    let release = std::panic::catch_unwind(|| {
        wall_time::budget_in(true, "a release build fails", took + 1.0, limit)
    });
    assert!(release.is_err(), "a release build must fail over its limit");
    wall_time::budget_in(true, "a release build passes under", 1.0, 2.0);
    // The build this test runs in.
    let here = std::panic::catch_unwind(|| budget("this build", took + 1.0, limit));
    assert_eq!(here.is_err(), !cfg!(debug_assertions));
}

/// A little work in a child process.
fn fx_free_work() {
    let (o, d) = wall_time::output_timed(
        std::process::Command::new("sh").args(["-c", "i=0; while [ $i -lt 2000 ]; do i=$((i+1)); done"]),
        "",
    )
    .unwrap();
    assert!(o.status.success());
    println!("  a child of the helper: {d:?}");
}


/// A log of about 4 MB that was synced 1,000 times, 2 GB of versions in all. The hook at the start of a session looks
/// at it for six seconds at most.
#[test]
fn a_long_history_is_compared_in_the_time_of_a_hook() {
    use std::io::Write;
    let fx = Fx::light_intent();
    let p = fx.project();
    let mut to = std::process::Command::new("git")
        .args(["-C", fx.root.to_str().unwrap(), "fast-import", "--quiet"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = String::new();
    {
        let mut w = std::io::BufWriter::new(to.stdin.take().unwrap());
        for i in 0..10_000u64 {
            // Text that does not pack well, as real lines do not.
            let text: String = (0..6).map(|k| bf::util::sha256_hex(format!("{i} {k}").as_bytes())).collect();
            log.push_str(&format!("{{\"seq\":{},\"text\":\"{text}\"}}\n", i + 1));
            if i % 10 == 9 {
                let at = 1_700_000_000 + i;
                write!(w, "commit refs/remotes/origin/main\ncommitter a <a@example.com> {at} +0000\ndata 1\nx\n").unwrap();
                write!(w, "M 100644 inline factory/log/events.jsonl\ndata {}\n{log}\n", log.len()).unwrap();
            }
        }
    }
    assert!(to.wait().unwrap().success());
    git(&fx.root, &["remote", "add", "origin", "/nowhere"]);
    let branch = git(&fx.root, &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(branch.trim(), "main");
    fs::write(p.log_path(), &log).unwrap();
    let (found, took) = wall_ms(|| bf::remote::witness::check(&p, bf::events::Place::Intent, &[]).unwrap());
    println!("{} versions of {} bytes: {took:.0} ms", found.versions, log.len());
    assert_eq!((found.versions, found.compared, found.cut), (1000, 1000, None));
    budget("the look at a long history", took, 6_000.0);
}
