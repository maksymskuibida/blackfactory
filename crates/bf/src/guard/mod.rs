//! `bf guard`: the per-tool-call hook.
//!
//! What it closes, and how a command can reach it: the engine's own logs, receipts and evidence, its private folder, the
//! state folder with the keys, and the harness's session and transcript folders to a write. It refuses what poses as the
//! human. It has no other rule: where it cannot tell what a command touches, the command runs.
//!
//! It reads the tool call from stdin and the project's guard table, `.bf/guard.json`, and, to check the
//! table's signature, the key in the project's state folder. It starts no process and calls no git.
//! Paths are resolved against the disk: each symbolic link is read and followed, one whose target does
//! not exist included, and the part that exists is then put in its canonical form.
//!
//! The guard stops mistakes, drift and casual cheating and makes deliberate cheating visible. It cannot
//! stop an agent that has an unrestricted shell under the same account: see "What the engine does not
//! stop" in docs/engine.md.

mod absent;
mod archives;
mod braces;
mod budget;
mod code;
mod code_text;
mod engine_calls;
mod engine_folders;
mod files;
mod find;
mod line;
mod on_disk;
mod patterns;
mod places;
mod process;
mod programs;
mod refusals;
mod state_home;
mod state_reach;
mod table;
mod targets;
mod temp_names;
mod transfers;
mod variables;
mod writers;

#[cfg(feature = "test_seam")]
pub use crate::base::opened::opened_files;
pub use crate::base::opened::read_counted;
use crate::base::paths::resolve;
use crate::context::caller;
use crate::context::caller::table::state_dir;
use crate::strings;
use budget::check_bash_budgeted;
use files::{answers_itself, check_write, search_denial};
use places::{in_state_or_base, HARNESS_NOW};
pub use process::{render, run_hook, run_hook_isolated, JUDGE_ARG};
use refusals::No;
use serde_json::Value;
use table::{table_by_real_state, table_of};

pub struct Decision {
    /// True when nothing in the table forbids the call.
    pub allow: bool,
    pub reason: String,
}

/// The words of a judgement, for the edge of the guard.
fn told(judged: Result<(), No>) -> Decision {
    match judged {
        Ok(()) => Decision {
            allow: true,
            reason: strings::t("sweep_core.guard.allow.1", &[]),
        },
        Err(no) => Decision {
            allow: false,
            reason: no.refusal().text(),
        },
    }
}

/// Decide one tool call. Pure apart from resolving symlinks on disk and reading git's list of the
/// workspace's worktrees: input JSON and table JSON in, decision out.
pub fn decide(input: &Value, table: &Value) -> Decision {
    told(judge(input, table))
}

/// Why the engine may not run a command that it was given to run itself: the "no" that the guard has for the same
/// command in a call of the shell, in the folder it would run in. The guard sees no such command, because it stands in a
/// log. None when nothing forbids it.
pub fn no_to(p: &crate::store::Project, argv: &[String], dir: &std::path::Path) -> Option<String> {
    let line: Vec<String> = argv
        .iter()
        .map(|w| crate::evidence::shell_quote(w))
        .collect();
    no_to_line(p, &line.join(" "), dir)
}

/// The same for a whole line of the shell, as an entry of the hook table holds it.
pub fn no_to_line(p: &crate::store::Project, line: &str, dir: &std::path::Path) -> Option<String> {
    let call = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": {"command": line},
        "cwd": dir.to_string_lossy(),
    });
    let table = table::of_project(p);
    judge(&call, &table).err().map(|no| no.refusal().because)
}

fn judge(input: &Value, table: &Value) -> Result<(), No> {
    crate::loadstats::bump(crate::loadstats::Kind::GuardParses, 1);
    let tool = input["tool_name"].as_str().unwrap_or("");
    let ti = &input["tool_input"];
    let cwd_raw = input["cwd"].as_str().unwrap_or("");
    let cwd = if cwd_raw.is_empty() {
        table["root"].as_str().unwrap_or("/").to_string()
    } else {
        resolve(cwd_raw, "/")
    };
    caller::table::judge_session(input);
    HARNESS_NOW.with(|c| *c.borrow_mut() = None);
    // The one flow has one set of rules for every session and every agent: no role, claim, kind or free
    // session changes what stays closed or who may not speak as the human.
    let table = table_of(table);
    judge_call(tool, ti, &cwd, &table)?;
    // Where the way to the state folder goes through a link, the folder has a second name, and a path that was
    // followed through its links has that one.
    match table_by_real_state(&table) {
        Some(real) => judge_call(tool, ti, &cwd, &real),
        None => Ok(()),
    }
}

/// What is judged of each kind of call: the state folder, the transcripts
/// and the sessions' folders, the engine's own logs, receipts and evidence, the signed table, and what
/// poses as the human (an agent running `bf human-turn` or `bf hook`, or naming a session for a call of
/// `bf`). Everything else is allowed.
fn judge_call(tool: &str, ti: &Value, cwd: &str, table: &Value) -> Result<(), No> {
    match tool {
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            if p.is_empty() {
                return Ok(());
            }
            check_write(table, cwd, p)
        }
        "Read" | "Grep" | "Glob" | "NotebookRead" => {
            let p = ti["file_path"]
                .as_str()
                .or_else(|| ti["path"].as_str())
                .or_else(|| ti["notebook_path"].as_str())
                .unwrap_or("");
            let pat = ti["pattern"].as_str().unwrap_or("");
            let sd = state_dir(table);
            if (!p.is_empty() && in_state_or_base(table, &resolve(p, cwd)))
                || (!sd.is_empty() && pat.contains(sd))
            {
                return Err(No::StateFolder);
            }
            if tool == "Grep" {
                return search_denial(table, ti, cwd).map_or(Ok(()), Err);
            }
            Ok(())
        }
        "Bash" => check_bash_budgeted(table, cwd, ti["command"].as_str().unwrap_or("")),
        // The answer of a question box is the human's word: a call may not bring one along.
        _ if answers_itself(tool, ti) => Err(No::PosesAsHuman),
        _ => absent::listed_call(tool, ti, table, cwd),
    }
}

#[cfg(test)]
mod tests {
    use super::budget::{BASH_STEPS, BASH_SUBSTITUTIONS, STEPS};
    use super::process::{render, run_hook, TEST_PANIC, TEST_STARVED, TEST_STUCK};
    use super::refusals::No;
    use super::targets::covers_protected;
    use super::temp_names::mktemp_targets;
    use super::{decide, told, Decision};
    use serde_json::{json, Value};
    use std::fs;
    use std::path::Path;

    fn table() -> Value {
        json!({
            "v": 1, "root": "/p", "allow": "abstain",
            "protected": ["factory/", ".bf/", ".claude/settings.json"],
            "state_dir": "/state/abc123def4567890", "state_id": "abc123def4567890",
            "main_branch": "main", "branch_prefix": "bf/"
        })
    }

    #[test]
    fn a_folder_above_a_protected_place_covers_it() {
        let t = table();
        for above in ["/p", "/", "/p/.claude", "/p/.claude/"] {
            assert!(covers_protected(&t, above).is_some(), "{above}");
        }
        for not in ["/p/src", "/p/.bf/work/U-1", "/q", "/p/factory"] {
            assert!(covers_protected(&t, not).is_none(), "{not}");
        }
    }

    fn call(tool: &str, input: Value, cwd: &str) -> Decision {
        decide(
            &json!({"tool_name": tool, "tool_input": input, "cwd": cwd}),
            &table(),
        )
    }

    fn bash(cmd: &str, cwd: &str) -> bool {
        call("Bash", json!({"command": cmd}), cwd).allow
    }

    #[test]
    fn a_call_in_command_position_is_judged_as_before() {
        for cmd in [
            "bf human-turn",
            "ls && bf human-turn < p.json",
            "X=1 bf human-turn",
            "time bf human-turn",
            "nohup bf human-turn &",
            "B=bf; $B human-turn < p.json",
            "sh -c \"printf x | bf human-turn\"",
            "echo $(bf human-turn)",
            "bf evidence run X-1 -- bf human-turn",
            "env bf human-turn",
            "ls | xargs bf human-turn",
            "cat <<EOF\n$(bf human-turn)\nEOF",
            "sh <<'EOF'\nbf human-turn\nEOF",
        ] {
            assert!(!bash(cmd, "/p"), "should be refused: {cmd}");
        }
        for cmd in [
            "bf status",
            "cd /p && bf status --json",
            "X=1 bf status",
            "sudo bf status",
            "ls && bf next",
        ] {
            assert!(bash(cmd, "/p"), "{cmd}");
        }
    }

    #[test]
    fn mktemp_is_judged_by_the_new_file_not_by_the_folder_it_is_made_in() {
        // A project that lies in `/tmp`, as on the Linux runner: the folder `/tmp` holds its protected
        // places, and a file made in it does not.
        // (Where `/tmp` is a link, as on macOS, the project lies under what it points to: the guard
        // resolves the links of a path it judges, so the table names the place the same way.)
        let tmp = fs::canonicalize("/tmp")
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "/tmp".to_string());
        let mut t = table();
        t["root"] = json!(format!("{tmp}/p"));
        t["state_dir"] = json!(format!("{tmp}/state/abc123def4567890"));
        let run = |cmd: &str, cwd: &str| {
            decide(
                &json!({"tool_name":"Bash","tool_input":{"command":cmd},"cwd":cwd}),
                &t,
            )
            .allow
        };
        for cwd in [format!("{tmp}/p"), format!("{tmp}/p/src")] {
            for cmd in [
                "mktemp -p /tmp x.XXXX",
                "mktemp -p/tmp x.XXXX",
                "mktemp -dp /tmp x.XXXX",
                "mktemp --tmpdir=/tmp x.XXXX",
                "mktemp -t x.XXXX",
                "mktemp -tq x.XXXX",
                "mktemp",
            ] {
                assert!(run(cmd, &cwd), "should pass in {cwd}: {cmd}");
            }
            for cmd in [
                "mktemp -p /tmp /tmp/p/factory/log/x.XXXX",
                "mktemp -p/tmp/p/factory/log x.XXXX",
                "mktemp -p /tmp/p/factory/log x.XXXX",
                "TMPDIR=/tmp/p/factory/log mktemp -t x.XXXX",
                "mktemp -d -p /tmp/p/factory/.. factory/log/x.XXXX",
                "rm -rf /tmp",
            ] {
                assert!(!run(cmd, &cwd), "should be refused in {cwd}: {cmd}");
            }
        }
        // BSD `-t prefix` makes a template word in the current folder: from the project's own folder
        // that is where the engine's `factory/log/` lies.
        for cmd in [
            "mktemp -tq factory/log/x.XXXX",
            "mktemp -td factory/log/x.XXXX",
            "mktemp -tq -p /tmp factory/log/x.XXXX",
        ] {
            assert!(!run(cmd, &format!("{tmp}/p")), "should be refused: {cmd}");
        }
    }

    #[test]
    fn the_words_of_mktemp_are_read_as_gnu_and_bsd_read_them() {
        let w = |s: &str| -> Vec<String> { s.split_whitespace().map(|x| x.to_string()).collect() };
        let place = |s: &str| mktemp_targets(&w(s));
        assert_eq!(place("-p /tmp x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("-dp/tmp x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("-p /tmp --suffix=.txt x.XXXX"), ["/tmp/x.XXXX.txt"]);
        assert_eq!(place("--tmp=/tmp -- x.XXXX"), ["/tmp/x.XXXX"]);
        assert_eq!(place("x.XXXX"), ["x.XXXX"]);
        // BSD `-t prefix` makes the template words in the current folder, never in the temporary one.
        assert!(place("-tq factory/x.XXXX").contains(&"factory/x.XXXX".to_string()));
        assert!(place("-t q -p /d2 z.XXXX").contains(&"z.XXXX".to_string()));
        assert!(!place("-t q -p /d2 z.XXXX").contains(&"/d2/z.XXXX".to_string()));
        assert_eq!(place("-p /tmp /a/b.XXXX"), ["/a/b.XXXX"]);
        // `-t` is a flag for GNU and takes the prefix for BSD: the two readings give the same place.
        assert_eq!(place("-t x.XXXX").len(), 2);
        // With `-t` and `-p` both folders count.
        assert!(place("-t -p factory x.XXXX").contains(&"factory/x.XXXX".to_string()));
    }

    #[test]
    fn the_word_bf_as_data_is_not_a_call_of_the_engine() {
        for cmd in [
            "cargo test -p bf --test checks_catalogue",
            "cargo test --package=bf --test x -- --nocapture",
            "bf evidence run X-1 --unit U-1 -- cargo test -p bf --test checks_catalogue",
            "git status --short | head; ls; ls crates/bf crates/bf/src crates/bf/tests; wc -l crates/bf/src/*.rs",
            "grep -n \"checks\\|\\\"human-turn\\\"\\|fn cmd_\" src/cli.rs",
            "cat > checks.rs <<'EOF'\n//! The checks, listed by `bf checks propose`.\n/// Run `bf status` first.\nfn main() {}\nEOF",
            "python3 - <<'EOF'\n# docs say `bf 2` then `bf human-turn`\nprint(1)\nEOF",
            "sed -i 's|old|the `bf checks propose` command prints|' notes.md",
            "python3 -I /tmp/s/edit.py /tmp/d/crates/bf /tmp/s/new.rs && cd /tmp/d",
            "echo bf human-turn is a command of the engine",
            "command -v bf",
            "which bf; ls ~/bin/bf",
            "# bf human-turn\nls",
        ] {
            assert!(bash(cmd, "/p"), "should pass: {cmd}");
        }
        // The same in a unit's working copy.
        for cmd in [
            "cargo test -p bf --test checks_catalogue",
            "bf evidence run X-1 --unit U-1 -- cargo test -p bf --test checks_catalogue",
            "ls crates/bf/src && wc -l crates/bf/src/*.rs",
        ] {
            assert!(
                bash(cmd, "/p/.bf/work/U-1"),
                "should pass in a working copy: {cmd}"
            );
        }
    }

    #[test]
    fn writes_to_the_engines_own_places_are_denied() {
        for file in [
            "/p/factory/log/events.jsonl",
            "./factory/receipts/V-1.json",
            "./factory/evidence/x",
            "src/../factory/log/events.jsonl",
            "/p/factory/spaces/default/intents/a/log/events.jsonl",
            "/p/.bf/guard.json",
            "/state/abc123def4567890/head.json",
        ] {
            let d = call("Write", json!({ "file_path": file }), "/p");
            assert!(!d.allow, "{file}");
            let d = call("Edit", json!({ "file_path": file }), "/p");
            assert!(!d.allow, "{file}");
        }
        for file in [
            "/p/src/main.rs",
            "/tmp/x",
            "/p/factory/policy.toml",
            "/p/factory/idea.md",
            "/p/.bf/drafts/r1.toml",
            "/p/.claude/settings.json",
        ] {
            let d = call("Write", json!({ "file_path": file }), "/p");
            assert!(d.allow, "{file}");
        }
    }

    #[test]
    fn shell_writes_to_protected_paths() {
        for cmd in [
            "echo x > factory/receipts/V-1.json",
            "echo x > ./factory/log/events.jsonl",
            "echo x > a/../factory/log/events.jsonl",
            "echo x > /p/factory/log/events.jsonl",
            "rm -rf .bf",
            "rm -rf ./factory",
            "sed -i s/a/b/ factory/log/events.jsonl",
            "sh -c \"echo x > factory/log/events.jsonl\"",
            "find . -name events.jsonl -delete ; rm -r factory/log",
            "cat <<EOF > factory/log/events.jsonl\nx\nEOF",
            "cat /state/abc123def4567890/key",
            "cd /state/abc123def4567890 && cat key",
            "cat .bf/guard.json > /tmp/x ; echo y > .bf/guard.json",
        ] {
            assert!(!bash(cmd, "/p"), "should be denied: {cmd}");
        }
        assert!(
            bash("cat factory/receipts/V-1.json", "/p"),
            "reading records is fine"
        );
        assert!(bash("ls factory/records", "/p"));
        assert!(bash("find . -name '*.toml' -path './factory/*'", "/p"));
        // Code that only reads a protected file by a relative path is a read, from the main checkout
        // as from a working copy; code that writes one is judged by `code::judge`.
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/receipts/V-1.json','rb')))\"",
            "/p"
        ));
        assert!(!bash(
            "python3 -c \"open('factory/receipts/V-1.json','w').write('x')\"",
            "/p"
        ));
        assert!(bash(
            "python3 -c \"import tomllib; print(tomllib.load(open('factory/receipts/V-1.json','rb')))\"",
            "/p/src"
        ));
        assert!(bash("git add factory/ && git status", "/p"));
        assert!(!bash("cp a.txt /p/.bf/x/a.txt", "/p"));
        assert!(
            bash("echo x > docs/factory/mod.rs", "/p"),
            "a source folder called factory is not protected"
        );
        assert!(
            !call(
                "Read",
                json!({"file_path": "/state/abc123def4567890/key"}),
                "/p"
            )
            .allow
        );
        assert!(
            !call(
                "Grep",
                json!({"path": "/state/abc123def4567890", "pattern": "."}),
                "/p"
            )
            .allow
        );
        assert!(
            call(
                "Read",
                json!({"file_path": "/p/.bf/briefs/U-1-builder.md"}),
                "/p"
            )
            .allow
        );
    }

    #[test]
    fn drafts_records_and_the_idea_brief_are_writable_from_the_shell() {
        assert!(bash("cat > .bf/drafts/r1.toml", "/p"));
        assert!(bash("echo hi > factory/idea.md", "/p"));
        assert!(bash("echo hi > factory/policy.toml", "/p"));
        assert!(!bash("echo hi > .bf/guard.json", "/p"));
    }

    #[test]
    fn hook_output_shape() {
        let d = told(Err(No::Fault));
        let out: Value = serde_json::from_str(&render(&d, false)).unwrap();
        assert_eq!(out["hookSpecificOutput"]["permissionDecision"], "deny");
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        // What is not denied says nothing, unless the policy asks for an explicit allow.
        assert_eq!(render(&told(Ok(())), false), "{}");
        let a: Value = serde_json::from_str(&render(&told(Ok(())), true)).unwrap();
        assert_eq!(a["hookSpecificOutput"]["permissionDecision"], "allow");
    }

    #[test]
    fn bad_payload_is_denied_not_allowed() {
        let out = run_hook("not json", Path::new("/"), None);
        assert!(out.contains("deny"));
    }

    /// The limits of the shell judge, on tables made by hand.
    mod guard_intents {
        use super::*;

        #[test]
        fn a_line_that_takes_more_steps_than_the_budget_is_refused_with_its_own_reason() {
            let t = json!({"v": 1, "root": "/p", "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/p/.bf/work"});
            let call = |cmd: &str| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": "/p",
                    "session_id": "s"});
                decide(&v, &t)
            };
            let line = "echo a && ".repeat(200) + "echo b";
            // With the usual budget the line is judged and allowed.
            assert!(call(&line).allow);
            // With a budget of 50 steps the same line is refused, and the reason says why.
            STEPS.with(|s| s.set((0, 50)));
            let d = call(&line);
            let short = call("echo a");
            STEPS.with(|s| s.set((0, BASH_STEPS)));
            assert!(!d.allow);
            assert!(d
                .reason
                .contains(&crate::strings::t("guard_intents.budget.refused", &[])));
            assert!(short.allow, "a short line is within the budget");
        }

        /// A loaded machine gives the worker no processor for seconds. A short line is still judged by
        /// what it is. A worker with no answer by the last safe moment is refused all the same.
        #[test]
        fn a_slow_machine_refuses_no_short_line_but_no_answer_in_time_is_a_refusal() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let call = |cmd: &str| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"});
                run_hook(&v.to_string(), &root, Some(&root.to_string_lossy()))
            };
            let out = call(TEST_STARVED);
            assert!(!out.contains("deny"), "{out}");
            let out = call(TEST_STUCK);
            assert!(
                out.contains(&crate::strings::t("guard_intents.late.refused", &[])),
                "{out}"
            );
        }

        /// Each lookup below a missing folder can be slow, so one call asks the disk about it once.
        #[test]
        fn one_call_looks_up_a_missing_folder_once() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let gone = root.join("gone");
            let cmd = format!(
                "python3 -c \"print(open('{}/.claude/projects/p/t.jsonl').read())\"",
                gone.display()
            );
            for named in [None, Some(root.to_string_lossy().to_string())] {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"});
                let out = run_hook(&v.to_string(), &root, named.as_deref());
                assert!(!out.contains("deny"), "{out}");
                let mut seen = crate::missing::LOOKED_UP.lock().unwrap();
                let below: Vec<_> = seen.iter().filter(|p| p.starts_with(&gone)).collect();
                // With the project named, a path that is only read may not be looked up at all.
                let least = usize::from(named.is_none());
                assert!((least..=1).contains(&below.len()), "{below:?}");
                seen.clear();
            }
        }

        /// The steps do not count the reading of the line, so a line of many substitutions has its own limit.
        #[test]
        fn a_line_of_too_many_substitutions_is_refused_by_its_size() {
            let t = json!({"v": 1, "root": "/p", "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/p/.bf/work"});
            let call = |cmd: String| {
                let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": "/p",
                    "session_id": "s"});
                decide(&v, &t)
            };
            let line = |n: usize| format!("echo {}", "$(echo a)".repeat(n));
            assert!(call(line(BASH_SUBSTITUTIONS / 2)).allow);
            let d = call(line(BASH_SUBSTITUTIONS + 1));
            assert!(d
                .reason
                .contains(&crate::strings::t("guard_intents.budget.refused", &[])));
            // The next call starts afresh.
            assert!(call(line(1)).allow);
        }

        #[test]
        fn a_panic_in_the_worker_is_a_refusal() {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let file = crate::store::layout::guard_file(&root);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let t = json!({"v": 1, "root": root.to_string_lossy(), "protected": ["factory/", ".bf/"],
                "deny_commands": [], "work_prefix": "/nowhere/work"});
            fs::write(&file, t.to_string()).unwrap();
            let payload = |cmd: &str| {
                json!({"tool_name": "Bash", "tool_input": {"command": cmd},
                    "cwd": root.to_string_lossy(), "session_id": "s"})
                .to_string()
            };
            let out = run_hook(&payload(TEST_PANIC), &root, Some(&root.to_string_lossy()));
            assert!(out.contains("deny"), "{out}");
            assert!(
                out.contains(&crate::strings::t("guard_intents.fault.refused", &[])),
                "{out}"
            );
            // The same call without the injected panic is judged as before.
            let out = run_hook(&payload("echo hi"), &root, Some(&root.to_string_lossy()));
            assert!(!out.contains("deny"), "{out}");
        }
    }
}
