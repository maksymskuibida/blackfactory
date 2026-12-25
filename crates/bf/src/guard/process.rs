//! The guard as the hook runs it: a judge in a process of its own, and the answer when it fails.

use super::budget::{ANSWER_BY, BASH_SUBSTITUTIONS, STEPS};
use super::code_text::interpreter_paths;
use super::engine_calls::tokens;
use super::engine_folders::folders_of_the_engine;
use super::programs::{basename, is_interpreter};
use super::refusals::No;
use super::table::{bare_table, holds_any_key, poses_table, projects, reads_only_here, table_for};
use super::{decide, told, Decision};
use crate::base::paths::resolve;
use crate::context::caller;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub fn render(d: &Decision, explicit_allow: bool) -> String {
    if !d.allow {
        return json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": d.reason,
        }})
        .to_string();
    }
    if !explicit_allow {
        // Say nothing: the harness's own permission prompts stay on.
        return "{}".into();
    }
    json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "allow",
        "permissionDecisionReason": d.reason,
    }})
    .to_string()
}

/// The answer to the harness for a refusal.
fn refused(no: No) -> String {
    render(&told(Err(no)), false)
}

/// The absolute paths a command names as words, redirect targets or the paths in code given to an
/// interpreter: the places whose project may hold the table that judges the call.
fn absolute_words(cmd: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in crate::shell::commands(cmd) {
        for w in p.named() {
            out.extend(tokens(w));
        }
        if let Some(i) = crate::shell::program_index(&p.words) {
            if is_interpreter(basename(&p.words[i])) {
                out.extend(interpreter_paths(&p, &p.words[i + 1..]));
            }
        }
    }
    out.into_iter()
        .filter(|t| t.starts_with('/') || t.starts_with("~/"))
        .take(8)
        .collect()
}

/// The whole hook: stdin text in, stdout text out. A damaged or unsigned table in a project denies.
/// `root` (from `--root` or `$BF_ROOT`) names the project when the harness knows it.
pub fn run_hook(stdin: &str, process_cwd: &Path, root: Option<&str>) -> String {
    let input: Value = match serde_json::from_str(stdin) {
        Ok(v) => v,
        Err(_) => return refused(No::Payload),
    };
    // Everything after the payload is read, whatever the tool and the agent type, runs in one worker
    // under one limit of time. Past it, on a panic, or when the worker cannot start, the call is refused: a
    // hook that answers late or not at all lets the call through.
    install_fault_hook();
    let limit = STEPS.with(|s| s.get().1);
    let (tx, rx) = std::sync::mpsc::channel();
    let (cwd0, root0) = (process_cwd.to_path_buf(), root.map(str::to_string));
    let spawned = std::thread::Builder::new()
        .name(GUARD_WORKER.into())
        .stack_size(256 << 20)
        .spawn(move || {
            STEPS.with(|s| s.set((0, limit)));
            crate::missing::start();
            crate::shell::keep_readings();
            crate::shell::limit_substitutions(Some(BASH_SUBSTITUTIONS));
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                test_faults(&input);
                run_hook_body(input, &cwd0, root0.as_deref())
            }));
            let _ = tx.send(out.unwrap_or_else(|_| refused(No::Fault)));
        });
    let Ok(_handle) = spawned else {
        return refused(No::Fault);
    };
    match rx.recv_timeout(ANSWER_BY) {
        Ok(s) => s,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => refused(No::Late),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => refused(No::Fault),
    }
}

const GUARD_WORKER: &str = "bf-guard-worker";

/// The commands that make the worker panic, or get no processor for a while, in the unit tests (the one
/// place these can be injected).
#[cfg(test)]
pub(super) const TEST_PANIC: &str = "__bf_test_injected_panic__";

#[cfg(test)]
pub(super) const TEST_STARVED: &str = "__bf_test_starved_worker__";

#[cfg(test)]
pub(super) const TEST_STUCK: &str = "__bf_test_stuck_worker__";

#[cfg(test)]
fn test_faults(input: &Value) {
    let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    match input["tool_input"]["command"].as_str() {
        Some(TEST_PANIC) => panic!("injected"),
        Some(TEST_STARVED) => wait(2_500),
        Some(TEST_STUCK) => wait(6_000),
        _ => {}
    }
}

/// The hidden argument that tells `bf guard` it is the judge, run by the hook's own process as a child.
/// It is an argument and not a variable, so a stray or leaked environment cannot make a hook run as the
/// judge, and the hook always answers through its own process.
pub const JUDGE_ARG: &str = "--bf-guard-judge";

/// How long the hook's process waits for its judge. The judge answers a call it cannot finish in
/// `ANSWER_BY` by itself; this is for a judge that does not answer at all. The hook's own limit is 5 s.
const JUDGE_WAIT: std::time::Duration = std::time::Duration::from_millis(4000);

/// Whether text is exactly the one answer a hook gives: `{}`, or a decision of the harness's form.
fn is_one_answer(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return false;
    };
    match v.as_object() {
        Some(o) if o.is_empty() => true,
        Some(o) => {
            o.len() == 1
                && matches!(
                    v["hookSpecificOutput"]["permissionDecision"].as_str(),
                    Some("allow") | Some("deny")
                )
        }
        None => false,
    }
}

/// The whole hook, judged by a child process of this program: the child ends in any way it can (an
/// abort, a stack overflow, an allocation that fails, a kill, no answer, more than one answer, a
/// wrong exit), and this process still prints exactly one answer, a refusal unless the child gave a
/// usable one and ended well.
pub fn run_hook_isolated(stdin: &str, root: Option<&str>) -> String {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let Ok(exe) = std::env::current_exe() else {
        return refused(No::Unanswered);
    };
    let mut c = Command::new(exe);
    c.arg("guard");
    if let Some(r) = root {
        c.arg("--root").arg(r);
    }
    c.arg(JUDGE_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = c.spawn() else {
        return refused(No::Unanswered);
    };
    let pid = child.id();
    let (Some(mut to), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return refused(No::Unanswered);
    };
    let payload = stdin.to_string();
    std::thread::spawn(move || {
        let _ = to.write_all(payload.as_bytes());
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        // An answer is a few kilobytes: a child that writes more is not answering.
        let _ = (&mut from).take(1 << 20).read_to_end(&mut out);
        let status = child.wait();
        let _ = tx.send((status.map(|s| s.success()).unwrap_or(false), out));
    });
    match rx.recv_timeout(JUDGE_WAIT) {
        Ok((true, out)) => {
            let text = String::from_utf8_lossy(&out).to_string();
            if is_one_answer(&text) {
                text.trim().to_string()
            } else {
                refused(No::Unanswered)
            }
        }
        Ok((false, _)) => refused(No::Unanswered),
        Err(_) => {
            // SAFETY: `kill` on the id of the child just started; a wrong id cannot be reached since
            // the child has not been waited for.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
            refused(No::Late)
        }
    }
}

/// A build that aborts on a panic cannot catch it: its panic hook answers for the worker instead, with a
/// refusal, and ends the process.
fn install_fault_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if cfg!(panic = "abort") {
            let prior = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if std::thread::current().name() == Some(GUARD_WORKER) {
                    println!("{}", refused(No::Fault));
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    std::process::exit(0);
                }
                prior(info);
            }));
        }
    });
}

fn run_hook_body(input: Value, process_cwd: &Path, root: Option<&str>) -> String {
    let cwd = input["cwd"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(|| process_cwd.to_path_buf());
    let cwd = crate::missing::canonicalize(&cwd).unwrap_or(cwd);
    // Every place the call touches may belong to a project: the working directory, the file written,
    // and the absolute paths a shell command names.
    let mut starts: Vec<PathBuf> = Vec::new();
    // When the harness names the project, that folder is the project: a `factory/` folder further up
    // cannot take its place.
    if let Some(r) = root {
        starts.push(PathBuf::from(r));
    } else {
        starts.push(cwd.clone());
    }
    let ti = &input["tool_input"];
    if root.is_none() {
        for k in ["file_path", "notebook_path", "path"] {
            if let Some(p) = ti[k].as_str() {
                let abs = resolve(p, &cwd.to_string_lossy());
                starts.push(
                    Path::new(&abs)
                        .parent()
                        .map(|x| x.to_path_buf())
                        .unwrap_or_else(|| PathBuf::from("/")),
                );
            }
        }
        if let Some(c) = ti["command"].as_str() {
            for a in absolute_words(c) {
                let abs = resolve(&a, &cwd.to_string_lossy());
                starts.push(
                    Path::new(&abs)
                        .parent()
                        .map(|x| x.to_path_buf())
                        .unwrap_or_else(|| PathBuf::from("/")),
                );
            }
        }
    }
    // The engine works on the project of the folder the call stands in, which can be another than the named one: a
    // worktree that is a workspace of its own, or the workspace above a code repository with a `factory/`.
    let engines = crate::store::layout::project_root(&cwd);
    if root.is_some() {
        starts.extend(engines.clone());
        // The workspace above the named folder too, wherever the call stands.
        starts.extend(root.and_then(|r| {
            let named = fs::canonicalize(r).ok()?;
            crate::store::layout::project_root(&named)
        }));
        let line = ti["command"].as_str().unwrap_or("");
        let sent = folders_of_the_engine(line, &cwd.to_string_lossy());
        starts.extend(
            sent.iter()
                .filter_map(|d| crate::store::layout::project_root(d)),
        );
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut explicit = false;
    let mut any = false;
    let mut tables: Vec<Value> = Vec::new();
    for s in starts {
        // A place in a worktree's copy of a workspace belongs to the workspace in the main checkout, whose
        // table judges the call; the copy holds no table of its own (C-1).
        let s = crate::store::layout::as_in_main(&crate::missing::canonicalize(&s).unwrap_or(s));
        // Where the harness names the project, a folder further up cannot take its place.
        for loc in projects(&s, root.is_some()) {
            if seen.contains(&loc.dir) {
                continue;
            }
            seen.push(loc.dir.clone());
            any = true;
            // A machine without the key has no table of its own: the project denies no call there.
            if loc.table_text.is_none() && reads_only_here(&loc.dir) {
                continue;
            }
            let read = table_for(&loc);
            let table = match read {
                Ok(t) => t,
                // The same for a table that came along from another machine.
                Err(_) if reads_only_here(&loc.dir) => continue,
                Err(why) => return refused(No::Table(why)),
            };
            let d = decide(&input, &table);
            if !d.allow {
                return render(&d, false);
            }
            tables.push(table.clone());
            explicit |= table["allow"].as_str() == Some("allow");
        }
    }
    // No table of a project judged the call: it is no factory project, or one whose key is not here. The state
    // folder with the keys of every project stays closed all the same, and so does what poses as the human. A
    // machine that holds no key at all denies nothing in a project it only reads.
    if tables.is_empty() {
        // While the state folder still has to be made again, a message is kept and sealed all the same.
        let awaited = seen
            .iter()
            .any(|dir| crate::upkeep::rebuild::is_awaited_at(dir));
        // `bf human-turn` takes its project from the message, so with the key in the environment the direct call is held
        // in every folder. The folder of the call cannot show for which project the key is.
        if crate::key::variable_is_set() {
            let d = decide(&input, &poses_table(awaited));
            if !d.allow {
                return render(&d, false);
            }
        }
        if !any || holds_any_key() {
            if let Some(d) = bare_table()
                .map(|t| decide(&input, &t))
                .filter(|d| !d.allow)
            {
                return render(&d, false);
            }
        }
        return "{}".into();
    }
    // What follows writes, and what was missing may be made.
    crate::missing::stop();
    // The judge's pass is written only when every project table has allowed the call, and for the project the engine
    // will work on. Where the line moves to another folder that is not known here, each of them gets one.
    let moves = ti["command"].as_str().is_some_and(|c| {
        c.split_whitespace()
            .any(|w| w == "-C" || w == "cd" || w == "pushd")
    });
    let of_engine = |t: &&Value| {
        engines
            .as_ref()
            .is_some_and(|e| t["root"] == json!(e.to_string_lossy()))
    };
    let known = !moves && tables.iter().any(|t| of_engine(&t));
    for table in tables.iter().filter(|t| !known || of_engine(t)) {
        caller::write_caller_pass(&input, table);
    }
    render(&told(Ok(())), explicit)
}
