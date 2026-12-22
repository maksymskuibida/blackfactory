//! Timing tests. T-1: queries and state changes on 1,000 records. T-11: gate pages.
//! T-12: the guard hook. They print medians and fail only on gross regressions:
//! the thresholds are several times the design targets because the machine may be busy.
//! A budget timing measures processor time (C-60, D-240), not wall time, and fails over its limit
//! only in a release build; in a debug build it prints its time and passes. The wall-time test here
//! is `k11_...`, which checks a wait.
//! Run with `cargo test --package=bf timing:: -- --nocapture --test-threads=1` to see the numbers
//! (the test files are one program, so a file is selected by its test path, not by `--test`).

mod common;
use common::*;
#[path = "support/cpu_time.rs"]
mod cpu_time;
use cpu_time::{budget, measure, ms, stats};
use std::fs;
use std::time::Instant;

/// The processor time of one call of the engine through the fixture, in milliseconds.
fn cpu_ms<T>(f: impl FnOnce() -> T) -> (T, f64) {
    let (v, d) = measure(f);
    (v, ms(d))
}

fn time_cmd(fx: &Fx, args: &[&str], n: usize) -> (f64, f64) {
    let mut v = Vec::new();
    for _ in 0..n {
        let (o, t) = cpu_ms(|| fx.bf(args));
        v.push(t);
        assert!(o.code == 0 || o.code == 2, "{args:?}: {}", o.all());
    }
    stats(&mut v)
}

/// 1,000 records: 500 requirements, 200 components, 100 decisions, 100 units, 100 checks, 1 checkpoint.
fn big(fx: &Fx) {
    let dir = fx.root.join("factory/records");
    fs::create_dir_all(&dir).unwrap();
    let w = |id: &str, body: String| fs::write(dir.join(format!("{id}.toml")), body).unwrap();
    for i in 1..=500 {
        w(&format!("R-{i}"), format!("id=\"R-{i}\"\nkind=\"requirement\"\ntitle=\"Requirement number {i} says one clear thing\"\ntext=\"Some detail for requirement {i}.\"\nacceptance=[\"it works {i}\"]\n"));
    }
    for i in 1..=200 {
        w(
            &format!("C-{i}"),
            format!("id=\"C-{i}\"\nkind=\"component\"\ntitle=\"Component {i}\"\ndepends_on=[]\n"),
        );
    }
    for i in 1..=100 {
        w(&format!("D-{i}"), format!("id=\"D-{i}\"\nkind=\"decision\"\ntitle=\"Decision {i}\"\nchosen=\"A\"\nrejected=\"B\"\n"));
    }
    let mut proves = Vec::new();
    for u in 1..=100 {
        let mut del: Vec<String> = (0..5)
            .map(|k| format!("\"R-{}\"", (u - 1) * 5 + k + 1))
            .collect();
        del.extend((0..2).map(|k| format!("\"C-{}\"", (u - 1) * 2 + k + 1)));
        del.push(format!("\"D-{u}\""));
        let del = del.join(",");
        proves.push(del.clone());
        w(&format!("U-{u}"), format!("id=\"U-{u}\"\nkind=\"unit\"\ntitle=\"Unit {u}\"\ndelivers=[{del}]\nfiles=[\"src/u{u}/\"]\nfull_suite=\"fixture\"\ncheckpoint=\"K-1\"\n"));
        w(&format!("X-{u}"), format!("id=\"X-{u}\"\nkind=\"check\"\ntitle=\"Check {u}\"\nhow=\"command\"\ncommand=\"true\"\nproves=[{del}]\nscope=\"unit\"\nunit=\"U-{u}\"\n"));
    }
    let after: Vec<String> = (1..=100).map(|u| format!("\"U-{u}\"")).collect();
    let checks: Vec<String> = (1..=100).map(|u| format!("\"X-{u}\"")).collect();
    w("K-1", format!("id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"All\"\nafter=[{}]\nproves=[{}]\nchecks=[{}]\n", after.join(","), proves.join(","), checks.join(",")));
}

#[test]
fn t1_queries_and_state_changes_on_1000_records() {
    let fx = Fx::new();
    big(&fx);
    let n = fs::read_dir(fx.root.join("factory/records"))
        .unwrap()
        .count();
    assert_eq!(n, 1001);
    fx.must(&["plan", "check"]);

    // Queries: design target median 50 ms, p99 200 ms. Failing thresholds: 5x and 5x.
    let queries: Vec<(&str, Vec<&str>)> = vec![
        ("record get", vec!["record", "get", "R-250"]),
        (
            "record list --kind unit",
            vec!["record", "list", "--kind", "unit"],
        ),
        ("id new", vec!["id", "new", "requirement"]),
        ("plan check", vec!["plan", "check"]),
        ("ledger check --plan", vec!["ledger", "check", "--plan"]),
        ("ledger impact", vec!["ledger", "impact", "R-7"]),
        ("status", vec!["status"]),
        ("view coverage", vec!["view", "coverage"]),
    ];
    println!("\nT-1 queries, 1,001 records (target median 50 ms, p99 200 ms):");
    for (name, a) in &queries {
        let (m, p99) = time_cmd(&fx, a, 15);
        println!("  {name:<26} median {m:>7.1} ms   p99 {p99:>7.1} ms");
        budget(&format!("{name}: median"), m, 250.0);
        budget(&format!("{name}: p99"), p99, 1000.0);
    }

    // State changes: design target median 150 ms, p99 500 ms. Failing thresholds: 5x.
    println!("T-1 state changes (target median 150 ms, p99 500 ms):");
    let mut put = Vec::new();
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..15 {
        let f = tmp.path().join(format!("n{i}.toml"));
        fs::write(
            &f,
            format!(
                "id=\"R-{}\"\nkind=\"requirement\"\ntitle=\"New {i}\"\n",
                1000 + i
            ),
        )
        .unwrap();
        let (o, t) = cpu_ms(|| {
            fx.bf(&[
                "record",
                "put",
                "requirement",
                "--file",
                f.to_str().unwrap(),
            ])
        });
        put.push(t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let (m, p99) = stats(&mut put);
    println!(
        "  {:<26} median {m:>7.1} ms   p99 {p99:>7.1} ms",
        "record put"
    );
    budget("record put: median", m, 750.0);
    budget("record put: p99", p99, 2500.0);
    let mut turn = Vec::new();
    for i in 0..15 {
        let (o, t) = cpu_ms(|| fx.human(&format!("message {i}")));
        turn.push(t);
        assert_eq!(o.code, 0);
    }
    let (m, p99) = stats(&mut turn);
    println!(
        "  {:<26} median {m:>7.1} ms   p99 {p99:>7.1} ms",
        "human-turn"
    );
    budget("human-turn: median", m, 750.0);
    budget("human-turn: p99", p99, 2500.0);
    let ((), gate_ms) = cpu_ms(|| {
        fx.must(&["gate", "open", "architecture"]);
    });
    println!(
        "  {:<26} once         {gate_ms:>7.1} ms (snapshots 300 records)",
        "gate open"
    );
    budget("gate open", gate_ms, 2500.0);
}

#[test]
fn t11_gate_pages_are_built_in_under_a_second() {
    let fx = Fx::new();
    big(&fx);
    println!("\nT-11 gate pages on 1,001 records (target < 1 s):");
    for gate in ["requirements", "architecture", "plan"] {
        let mut v = Vec::new();
        for _ in 0..5 {
            let (o, t) = cpu_ms(|| fx.must(&["view", "gate", gate]));
            v.push(t);
            assert!(o.stdout.contains("\"contract\": 1"));
        }
        let (m, _) = stats(&mut v);
        println!("  gate {gate:<14} median {m:>7.1} ms");
        budget(&format!("gate {gate}"), m, 1000.0);
    }
}

#[test]
fn t12_the_guard_hook_is_fast() {
    let fx = Fx::new();
    big(&fx);
    fx.must(&["status"]); // any state change rewrites the table; the status call does not, so put one record
    fx.put(
        "requirement",
        "id=\"R-900\"\nkind=\"requirement\"\ntitle=\"x\"\n",
    );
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
            let (o, t) = cpu_ms(|| fx.bf_stdin(&fx.root, &["guard"], &payload));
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
fn t12_the_guard_stays_fast_with_twenty_intents_of_which_five_build() {
    // R-12: one table with a section for each of 20 intents, five of them with working copies.
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf")).unwrap();
    let work = root.join(".bf/work");
    let mut sections = Vec::new();
    let mut entries = Vec::new();
    let mut sessions = Vec::new();
    for n in 0..20 {
        let name = format!("intent-{n}");
        let rows: Vec<serde_json::Value> = if n < 5 {
            ["U-1", "U-2", "K-1"]
                .iter()
                .map(|id| {
                    serde_json::json!({"kind": if id.starts_with('U') { "unit" } else { "checkpoint" },
                        "id": id, "space": "default", "intent": name,
                        "path": work.join("default").join(&name).join(id).to_string_lossy(),
                        "branch": format!("bf/default/{name}/{id}"), "files": ["src/a.rs", "src/b.rs"]})
                })
                .collect()
        } else {
            vec![]
        };
        sections.push(
            serde_json::json!({"space": "default", "intent": name, "count": 40, "hash": "h",
            "state": "/nonexistent", "worktrees": rows,
            "absent": {"on": false, "returning": [], "deny_tools": []}}),
        );
        entries.push(serde_json::json!({"space": "default", "intent": name, "flat": false,
            "drafts": format!(".bf/intents/default/{name}/drafts"), "pages": format!(".bf/intents/default/{name}/pages"),
            "idea": format!("factory/spaces/default/intents/{name}/idea.md")}));
        sessions.push(serde_json::json!({"id": format!("s{n}"), "space": "default", "intent": name, "conductor": false}));
    }
    let table = serde_json::json!({"v": 2, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
        "deny_commands": [], "work_prefix": work.to_string_lossy(), "sections": sections,
        "intents": entries, "sessions": sessions});
    fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
    let wc = work.join("default/intent-2/U-1");
    fs::create_dir_all(&wc).unwrap();
    let payload = serde_json::json!({"tool_name": "Write", "session_id": "s2", "agent_type": "builder",
        "tool_input": {"file_path": wc.join("src/a.rs").to_string_lossy()}, "cwd": wc.to_string_lossy()})
    .to_string();
    let fx = Fx::new();
    let mut v = Vec::new();
    for _ in 0..60 {
        let (o, t) = cpu_ms(|| fx.bf_stdin(&root, &["guard"], &payload));
        v.push(t);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(!o.stdout.contains("deny"), "{}", o.stdout);
    }
    let (m, p99) = stats(&mut v);
    println!("  20 intents, 5 build   median {m:>6.1} ms   p99 {p99:>6.1} ms");
    budget("guard median with 20 intents", m, 100.0);
    budget("guard p99 with 20 intents", p99, 400.0);
}

#[test]
fn t4_the_guard_stays_fast_on_a_long_heredoc_and_a_long_command() {
    let fx = Fx::new();
    fx.tiny();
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
            let (o, t) = cpu_ms(|| fx.bf_stdin(&fx.root, &["guard"], &payload));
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

#[test]
fn t12_a_line_of_two_hundred_kilobytes_of_brace_groups_is_refused_well_inside_a_second() {
    // The brace expansion of the lock rule is counted before it is made, so its work stays bounded.
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf")).unwrap();
    let table = serde_json::json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
        "deny_commands": [], "work_prefix": root.join(".bf/work").to_string_lossy(), "worktrees": []});
    fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
    let fx = Fx::new();
    let cmd = format!("rm x{} .bf/locks/workspace.lock", "{a,b}".repeat(40_000));
    // Every payload kind this test claims: no agent type and each agent type, with and without
    // `--root`.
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
            let (o, took) = cpu_ms(|| fx.bf_stdin(&root, &args, &p.to_string()));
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

/// The payload kinds of a call to the guard: no agent type, and each type that gets its own checks.
const AGENTS: [&str; 8] = [
    "",
    "builder",
    "reviewer",
    "designer",
    "verifier",
    "fix-designer",
    "knowledge-writer",
    "rule-proposer",
];

#[test]
fn t12_a_long_tangled_line_is_answered_inside_the_hooks_limit() {
    // The guard spends a budget on one shell line (about 2 s) and refuses past it: the hook's own limit
    // is 5 s, and a call that runs past that is let through.
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf/locks")).unwrap();
    let fx = Fx::new();
    let l = ".bf/locks/workspace.lock";
    let lines = [
        format!("echo {}; rm {l}", "$(echo a)x".repeat(30_000)),
        format!("echo {}; rm {l}", "$(echo a)".repeat(8000)),
        format!(
            "{}rm {l}",
            (0..8000).map(|i| format!("A{i}=x; ")).collect::<String>()
        ),
        format!(
            "{}cd {} && rm {l}",
            "cd a && ".repeat(700),
            "../".repeat(700)
        ),
        format!("{}flock engine.lock true", "cd .bf && ".repeat(1000)),
    ];
    // Every payload kind this test claims: no agent type and each agent type, with and without
    // `--root`, with the human-absent flag on and off.
    for absent in [false, true] {
        let table = serde_json::json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
            "deny_commands": [], "work_prefix": root.join(".bf/work").to_string_lossy(), "worktrees": [],
            "absent": {"on": absent, "returning": [], "deny_tools": []}});
        fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
        for agent in AGENTS {
            for with_root in [false, true] {
                for line in &lines {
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
                    let (o, took) = cpu_ms(|| fx.bf_stdin(&root, &args, &p.to_string()));
                    assert_eq!(o.code, 0, "{}", o.all());
                    assert_eq!(o.stdout.trim().lines().count(), 1, "{}", o.stdout);
                    assert!(o.stdout.contains("deny"), "{}", o.stdout);
                    budget(
                        &format!(
                            "{agent:?} root={with_root} absent={absent}: a line of {} bytes",
                            line.len()
                        ),
                        took,
                        4500.0,
                    );
                }
            }
        }
    }
}

#[test]
fn t12_the_guard_needs_only_stdin_and_one_file() {
    // A directory with nothing but .bf/guard.json: no git repository, no factory folder.
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    fs::create_dir_all(root.join(".bf")).unwrap();
    let table = serde_json::json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/"], "deny_commands": [], "worktrees": [], "worker_bf_allow": []});
    fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
    let payload = serde_json::json!({"tool_name": "Write", "tool_input": {"file_path": root.join("factory/x").to_string_lossy()}, "cwd": root.to_string_lossy()});
    let fx = Fx::new();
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

/// K-11 r2.6: the prompt hook is ended by the harness after 5 s, so every lock it takes waits within
/// one shared limit (`HOOK_WAIT_MS`), from its first step on, and the hook is refused as a wait is.
#[test]
fn k11_the_prompt_hook_under_a_held_lock_returns_within_its_wait_cap() {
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

/// A table of 20 intents, five of them building, with the harness's folders under `home`, written
/// unsigned into a folder with no `factory/` (T-2, C-6).
fn twenty_intent_table(root: &std::path::Path, home: &std::path::Path, state: &std::path::Path) {
    let work = root.join(".bf/work");
    let (mut sections, mut entries, mut sessions) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..20 {
        let name = format!("intent-{n}");
        let rows: Vec<serde_json::Value> = if n < 5 {
            ["U-1", "U-2", "K-1"]
                .iter()
                .map(|id| {
                    serde_json::json!({"kind": if id.starts_with('U') { "unit" } else { "checkpoint" },
                        "id": id, "space": "default", "intent": name,
                        "path": work.join("default").join(&name).join(id).to_string_lossy(),
                        "branch": format!("bf/default/{name}/{id}"), "files": ["src/a.rs"]})
                })
                .collect()
        } else {
            vec![]
        };
        sections.push(
            serde_json::json!({"space": "default", "intent": name, "count": 40, "hash": "h",
            "state": "/nonexistent", "worktrees": rows,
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
    fs::write(root.join(".bf/guard.json"), table.to_string()).unwrap();
}

#[test]
fn timing_guard_twenty_intents() {
    // T-2: 20 intents, five of them building, 500 calls in each series, with a state variable set and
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
    let wc = root.join(".bf/work/default/intent-2/U-1");
    fs::create_dir_all(&wc).unwrap();
    let fx = Fx::new();
    let write = |p: String| {
        serde_json::json!({"tool_name": "Write", "session_id": "s2", "agent_type": "builder",
            "tool_input": {"file_path": p}, "cwd": wc.to_string_lossy()})
        .to_string()
    };
    let wcs = wc.to_string_lossy().to_string();
    let series: Vec<(&str, String, bool)> = vec![
        ("plain", write(format!("{wcs}/src/a.rs")), false),
        ("dotdot", write(format!("{wcs}/src/../src/a.rs")), false),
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
                let (o, t) = cpu_ms(|| fx.bf_env(&root, &["guard"], payload, &env_ref));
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

#[test]
fn t14_map_stale_on_a_long_log_takes_a_few_milliseconds() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    long_log(&fx, 20_000);
    // The first call after the filler may rebuild the cache; the calls after it read nothing but the tail.
    let first = fx.bf(&["map", "stale"]);
    assert_eq!(first.code, 1, "{}", first.all());
    fx.must(&["page", "set", "map", "https://pages.example/map"]);
    assert_eq!(fx.bf(&["map", "stale"]).code, 0);
    let mut v = Vec::new();
    for _ in 0..15 {
        let (o, t) = cpu_ms(|| fx.bf(&["map", "stale"]));
        v.push(t);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let (med, p99) = stats(&mut v);
    println!("map stale on a 20,000-event log: median {med:.0} ms, p99 {p99:.0} ms");
    budget("map stale", med, 100.0);
    // A few events after the cache: still only the tail is read.
    fx.must(&["unit", "start", "U-1"]);
    let (o, after) = cpu_ms(|| fx.bf(&["map", "stale"]));
    assert_eq!(o.code, 1);
    println!("map stale after an append: {after:.0} ms");
    budget("map stale after an append", after, 150.0);
}

/// R-120 acceptance 7: a budget timing runs and prints its processor time in either kind of build, and
/// fails over its limit only in a release build. A measured time set over its limit is tried in the
/// kind of build this test runs in, and in each kind by `budget_in`.
#[test]
fn the_budget_fails_over_its_limit_only_in_a_release_build() {
    let (_, cpu) = cpu_ms(fx_free_work);
    assert!(cpu >= 0.0);
    // A limit set below the measured time, tried in both kinds of build.
    let limit = (cpu / 2.0).min(cpu - 0.001).max(0.0);
    cpu_time::budget_in(false, "a debug build prints and passes", cpu + 1.0, limit);
    let release = std::panic::catch_unwind(|| {
        cpu_time::budget_in(true, "a release build fails", cpu + 1.0, limit)
    });
    assert!(release.is_err(), "a release build must fail over its limit");
    cpu_time::budget_in(true, "a release build passes under", 1.0, 2.0);
    // The build this test runs in.
    let here = std::panic::catch_unwind(|| budget("this build", cpu + 1.0, limit));
    assert_eq!(here.is_err(), !cfg!(debug_assertions));
}

/// A little work that spends processor time in a child process.
fn fx_free_work() {
    let (o, d) = cpu_time::output_cpu(
        std::process::Command::new("sh").args(["-c", "i=0; while [ $i -lt 2000 ]; do i=$((i+1)); done"]),
        "",
    )
    .unwrap();
    assert!(o.status.success());
    println!("  a child of the helper: {d:?} of processor time");
}

/// T-15: a put of 30 record files in one call takes at most a fifth of the wall time of 30 puts of one
/// file each. Both ways put the same 30 drafts on fresh projects of the same size, three times each, and
/// the medians are compared, so a loaded machine slows both sides alike (R-95).
#[test]
fn timing_record_put_batch() {
    fn drafts(fx: &Fx) -> Vec<String> {
        let dir = fx.root.join("drafts-timing");
        fs::create_dir_all(&dir).unwrap();
        (0..30)
            .map(|i| {
                let f = dir.join(format!("d{i}.toml"));
                let n = 100 + i;
                fs::write(
                    &f,
                    format!("id=\"R-{n}\"\nkind=\"requirement\"\ntitle=\"Requirement {n}\"\ntext=\"Detail {n}.\"\nacceptance=[\"it works {n}\"]\n"),
                )
                .unwrap();
                f.to_str().unwrap().to_string()
            })
            .collect()
    }
    let (mut single, mut batch) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        let fx = Fx::tiny_project();
        let files = drafts(&fx);
        let t = Instant::now();
        for f in &files {
            let o = fx.bf(&["record", "put", "requirement", "--file", f]);
            assert_eq!(o.code, 0, "{}", o.all());
        }
        single.push(t.elapsed().as_secs_f64() * 1000.0);

        let fx = Fx::tiny_project();
        let files = drafts(&fx);
        let mut args = vec!["record", "put"];
        for f in &files {
            args.push("--file");
            args.push(f);
        }
        let t = Instant::now();
        let o = fx.bf(&args);
        batch.push(t.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(o.code, 0, "{}", o.all());
    }
    let (single, _) = stats(&mut single);
    let (batch, _) = stats(&mut batch);
    println!("30 files: one call {batch:.0} ms, 30 calls {single:.0} ms");
    assert!(
        batch * 5.0 <= single,
        "a put of 30 files took {batch:.0} ms, more than a fifth of the {single:.0} ms of 30 single puts"
    );
}
