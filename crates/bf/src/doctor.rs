//! `bf doctor`: health checks and `--perf` timings.

use crate::context::caller::origin::Transcripts;
use crate::evidence;
use crate::guard;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::time::Instant;

/// The workspace the engine acts on, as `bf doctor` names it for a command started in `start`: the main
/// checkout, also when `start` lies in a git worktree's copy of the workspace, and then the installed
/// instructions of the copy that differ from the main checkout's. Information and a warning, never a
/// problem: rows of `(name, note)` and the JSON field.
pub fn checkout(p: &Project, start: &std::path::Path) -> (Vec<(String, String)>, Value) {
    use crate::store::layout::{self, Checkout};
    let start = std::fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let root = p.root.to_string_lossy().to_string();
    let name = strings::t("worktree.doctor.workspace.name", &[]);
    let Checkout::Main { copy, .. } = layout::checkout_of(&start) else {
        let note = strings::t("worktree.doctor.workspace.main", &[("root", &root)]);
        return (vec![(name, note)], json!({"root": root}));
    };
    let copy_text = copy.to_string_lossy().to_string();
    let mut rows = vec![(
        name,
        strings::t(
            "worktree.doctor.workspace.copy",
            &[("root", &root), ("copy", &copy_text)],
        ),
    )];
    let differ = layout::installed_differences(&copy, &p.root);
    let shown: Vec<&str> = differ.iter().take(5).map(String::as_str).collect();
    let more = differ.len().saturating_sub(shown.len());
    let files = if more == 0 {
        shown.join(", ")
    } else {
        strings::t(
            "worktree.doctor.instructions.more",
            &[("files", &shown.join(", ")), ("more", &more.to_string())],
        )
    };
    rows.push((
        strings::t("worktree.doctor.instructions.name", &[]),
        if differ.is_empty() {
            strings::t("worktree.doctor.instructions.same", &[])
        } else {
            strings::t(
                "worktree.doctor.instructions.differ",
                &[
                    ("count", &differ.len().to_string()),
                    ("files", &files),
                    ("copy", &crate::remote::shown_dir(&copy)),
                ],
            )
        },
    ));
    (
        rows,
        json!({"root": root, "worktree": copy_text, "instructions_differ": differ}),
    )
}

/// The rows of the doctor's answer.
struct Rows {
    checks: Vec<Value>,
    holds_key: bool,
}

impl Rows {
    /// `needs_key`: what a machine without the key cannot check, and does not report as a problem.
    fn add(&mut self, name: &str, good: bool, note: String, needs_key: bool) {
        let unchecked = needs_key && !self.holds_key;
        self.checks.push(json!({
            "check": name,
            "ok": good || unchecked,
            "note": if unchecked { t("reader.doctor.unchecked") } else { note },
        }));
    }
}

fn t(key: &str) -> String {
    strings::t(key, &[])
}

/// The checks of the one flow: the key, the policy, the log, the signed table, the hooks and the disk.
/// Nothing here speaks of a plan, a checkpoint or an amendment.
pub fn doctor(cx: &mut Cx) -> R<Value> {
    use crate::hook::shape::{of, Shape};
    let p = &cx.project().clone();
    let is_old_run = p.layout.has_intent() && of(p) == Shape::Old;
    let mut rows = Rows {
        checks: Vec::new(),
        holds_key: crate::reader::holds_key(p),
    };
    machine(&mut rows, cx);
    project(&mut rows, p);
    // The rows of a log are left out where there is none to read: a session with no intent, and a
    // run of the old flow, whose log the one flow never replays.
    if is_old_run {
        let run = [p.space(), p.intent()].join("/");
        rows.add(
            &t("sweep_core.doctor.doctor.28"),
            true,
            strings::t("cli.old_run.said", &[("run", &run)]),
            false,
        );
    } else if p.layout.has_intent() {
        log(&mut rows, cx)?;
    }
    if !is_old_run && rows.holds_key {
        open_copies(&mut rows, p);
    }
    hooks(&mut rows, p);
    let checks = rows.checks;
    let ok = checks.iter().all(|c| c["ok"] == true);
    Ok(json!({"ok": ok, "checks": checks, "locks": locks_json(p)}))
}

/// Whether the key of this machine is the one that seals the log now.
fn key(rows: &mut Rows, p: &Project) {
    use crate::key::Unfit;
    let mut logs = vec![crate::store::layout::workspace_log(&p.root)];
    if p.layout.has_intent() {
        logs.push(p.log_path());
    }
    let said = |key: &str, log: &std::path::Path| {
        let log = p.layout.root_relative(log);
        strings::t(key, &[("log", &log)])
    };
    match crate::key::unfit(&p.state_dir(), &p.root, &logs) {
        Some(Unfit::Used(log)) => {
            let stray = crate::key::file_of_no_log(&p.state_dir(), &p.root);
            let note = match stray {
                Some(file) => strings::t("key.doctor.stray", &[("file", &file.to_string_lossy())]),
                None => said("key.doctor.unfit", &log),
            };
            rows.add("key", false, note, false);
        }
        Some(Unfit::Beside(log)) => {
            rows.add("key", true, said("key.doctor.unfit_beside", &log), false);
        }
        Some(Unfit::Unused(log)) => {
            rows.add("key", true, said("key.doctor.unfit_unused", &log), false);
        }
        None => rows.add(
            "key",
            evidence::read_key(p).is_some(),
            t("sweep_core.doctor.doctor.1"),
            true,
        ),
    }
}

/// The key, the session, the state folder and the programs.
fn machine(rows: &mut Rows, cx: &mut Cx) {
    let p = &cx.project().clone();
    key(rows, p);
    if evidence::read_key(p).is_none() && claude_sandbox_is_on(p) {
        let name = t("doctor.claude_sandbox.name");
        rows.add(&name, true, t("doctor.claude_sandbox.no_key"), false);
    }
    for (name, note) in crate::session::doctor_lines() {
        rows.add(&name, true, note, false);
    }
    let session = crate::session::current().id.as_deref();
    if let Some(line) = session.and_then(|id| Transcripts::doctor_line(p, id)) {
        rows.add(&t("doctor.transcripts.name"), true, line, false);
    }
    if let Some(line) = crate::context::unguarded::line(p, session) {
        rows.add(&t("unguarded.name"), false, line, false);
    }
    // The look at the space's files adds its lines.
    for (good, line) in crate::spacefiles::look_cx(cx).checks() {
        rows.add(&t("spacefiles.doctor.name"), good, line, false);
    }
    if let Some(line) = crate::session::state::doctor_line(Some(p)) {
        rows.add(&t("sweep_core.doctor.doctor.3"), true, line, false);
    }
    rows.add(
        &t("reader.doctor.name"),
        true,
        crate::reader::doctor_line(p),
        false,
    );
    if let Some(line) = crate::reader::half_made_line(p) {
        rows.add(&t("reader.doctor.name"), true, line, false);
    }
    for line in crate::upkeep::rebuild::doctor_lines(p) {
        rows.add(&t("rebuild.doctor.name"), true, line, false);
    }
    if let Some(line) = crate::store::programs::doctor_line(p) {
        rows.add(&t("rebuild.doctor.programs.name"), true, line, false);
    }
    let unwatched = crate::rulefiles::watch::unwatched(p);
    if !unwatched.is_empty() {
        let files = unwatched.join(", ");
        rows.add(
            &t("rulefiles.doctor.name"),
            true,
            strings::t("rulefiles.doctor.unwatched", &[("files", &files)]),
            false,
        );
    }
}

/// Whether the settings files of Claude Code turn its sandbox on: `sandbox.enabled` of the first of the
/// project's local, the project's and the user's file that sets it. Managed settings and `--settings` are
/// not read.
fn claude_sandbox_is_on(p: &Project) -> bool {
    let user = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| crate::session::home::account_home().map(|h| h.join(".claude")));
    let project = p.root.join(".claude");
    [
        Some(project.join("settings.local.json")),
        Some(project.join("settings.json")),
        user.map(|dir| dir.join("settings.json")),
    ]
    .into_iter()
    .flatten()
    .filter_map(|file| std::fs::read_to_string(file).ok())
    .filter_map(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
    .find_map(|settings| settings["sandbox"]["enabled"].as_bool())
        == Some(true)
}

/// The copies of what no commit holds. The row stands there only when one cannot be written.
fn open_copies(rows: &mut Rows, p: &Project) {
    if let Err(why) = crate::log::open_copy::check(p) {
        let note = strings::t("doctor.open_copy.note", &[("why", &why.to_string())]);
        rows.add(&t("doctor.open_copy.name"), false, note, true);
    }
}

/// The sandbox, the code repositories and what git is kept from.
fn project(rows: &mut Rows, p: &Project) {
    let sandbox = p.policy.exec.sandbox && crate::sandbox::available();
    rows.add(
        "sandbox",
        true,
        t(if sandbox {
            "sweep_core.doctor.doctor.4"
        } else {
            "sweep_core.doctor.doctor.5"
        }),
        false,
    );
    for r in p.repos.iter().filter(|r| r.configured != r.branch) {
        rows.add(
            &t("sweep_core.doctor.doctor.6"),
            false,
            strings::t(
                "sweep_core.doctor.doctor.7",
                &[
                    ("configured", &r.configured),
                    ("name", &r.name),
                    ("branch", &r.branch),
                ],
            ),
            false,
        );
    }
    let notes = evidence::path_notes(p);
    rows.add(
        &t("sweep_core.doctor.doctor.15"),
        true,
        if notes.is_empty() {
            t("sweep_core.doctor.doctor.16")
        } else {
            strings::t("sweep_core.doctor.doctor.17", &[("v1", &notes.join("; "))])
        },
        false,
    );
    if p.workspace && !p.nested_repo_lines().is_empty() {
        excludes(rows, p);
    }
}

fn excludes(rows: &mut Rows, p: &Project) {
    // Put back (a fresh clone of the workspace has no exclude file), then say so.
    let missing = p.missing_excludes();
    let put = if missing.is_empty() {
        Vec::new()
    } else {
        p.ensure_excludes().unwrap_or_default()
    };
    let note = if missing.is_empty() {
        t("sweep_core.doctor.doctor.12")
    } else if put.is_empty() {
        strings::t(
            "sweep_core.doctor.doctor.13",
            &[("v1", &missing.join(", "))],
        )
    } else {
        strings::t("sweep_core.doctor.doctor.14", &[("v1", &put.join(", "))])
    };
    rows.add(
        &t("sweep_core.doctor.doctor.11"),
        missing.is_empty() || !put.is_empty(),
        note,
        false,
    );
}

/// The log of the intent: the messages of the human, the head, the seals, and the lines that count for nothing.
fn log(rows: &mut Rows, cx: &mut Cx) -> R<()> {
    let st = cx.state_now()?.clone();
    rows.add(
        &t("sweep_core.doctor.doctor.8"),
        true,
        match st.human_turns_note() {
            Some(n) => strings::t("sweep_core.doctor.doctor.9", &[("n", &n)]),
            None => strings::t(
                "sweep_core.doctor.doctor.10",
                &[("human_events", &st.human_events.to_string())],
            ),
        },
        false,
    );
    rows.add(
        &t("sweep_core.doctor.doctor.18"),
        st.head_error.is_none(),
        st.head_error
            .clone()
            .unwrap_or_else(|| t("sweep_core.doctor.doctor.19")),
        true,
    );
    rows.add(
        &t("sweep_core.doctor.doctor.28"),
        st.chain_ok,
        st.chain_error.clone().unwrap_or_else(|| {
            strings::t(
                "sweep_core.doctor.doctor.38",
                &[("event_count", &st.event_count.to_string())],
            )
        }),
        true,
    );
    rows.add(
        &t("sweep_core.doctor.doctor.31"),
        st.ignored.is_empty(),
        if st.ignored.is_empty() {
            t("sweep_core.doctor.doctor.31_none")
        } else {
            st.ignored.join("; ")
        },
        false,
    );
    Ok(())
}

/// The table of the guard, the hooks that were never reached, and the ignore file.
fn hooks(rows: &mut Rows, p: &Project) {
    rows.add(
        &t("sweep_core.doctor.doctor.29"),
        p.last_table().is_some(),
        t("sweep_core.doctor.doctor.guard_json_signed"),
        true,
    );
    let never = crate::hooks::unreached_list(p);
    rows.add(
        &t("doctor.hooks.name"),
        true,
        // The hooks leave no mark on a machine without the key, so nobody counted there.
        if crate::reader::is_reader(p) {
            t("doctor.hooks.not_counted")
        } else if never.is_empty() {
            t("doctor.hooks.all")
        } else {
            strings::t("doctor.hooks.never", &[("events", &never)])
        },
        false,
    );
    let ignore = std::fs::read_to_string(p.root.join(".gitignore")).unwrap_or_default();
    rows.add(
        ".gitignore",
        ignore
            .lines()
            .any(|l| l.trim() == ".bf/" || l.trim() == ".bf"),
        t("sweep_core.doctor.doctor.30"),
        false,
    );
}

/// Each lock of the workspace with the holder its lock file names.
fn locks_json(p: &Project) -> Vec<Value> {
    crate::lock::held(p)
        .iter()
        .map(|l| {
            json!({
                "held": l.held,
                "engine_command": l.engine_command,
                "holder": l.holder.as_ref().map(|h| json!({
                    "pid": h.pid, "command": h.command, "space": h.space, "intent": h.intent,
                })),
            })
        })
        .collect()
}

fn time_ms<F: FnMut()>(n: usize, mut f: F) -> (f64, f64) {
    let mut v = Vec::new();
    for _ in 0..n {
        let t = Instant::now();
        f();
        v.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    (util::median(&mut v.clone()), util::percentile(&mut v, 0.99))
}

/// Median and 99th percentile of the wall time of `runs` calls of the engine as a child process, with the
/// state folders under `state` when one is given.
fn child_ms(
    exe: &std::path::Path,
    dir: &std::path::Path,
    args: &[&str],
    input: &str,
    state: Option<&std::path::Path>,
) -> (f64, f64) {
    time_ms(30, || {
        use std::process::Stdio;
        let mut c = std::process::Command::new(exe);
        if let Some(base) = state {
            c.env("BF_STATE_HOME", base);
        }
        c.args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut child) = c.spawn() {
            if let Some(mut si) = child.stdin.take() {
                use std::io::Write;
                let _ = si.write_all(input.as_bytes());
            }
            let _ = child.wait();
        }
    })
}

/// Median and 99th percentile of each class of command, run in this process, plus as real child
/// processes the guard, the status line and `bf next`.
pub fn perf(p: &Project, exe: &std::path::Path) -> R<Value> {
    let mut rows = Vec::new();
    let mut add = |name: &str, (m, p99): (f64, f64)| {
        rows.push(json!({"command": name, "median_ms": (m * 100.0).round() / 100.0, "p99_ms": (p99 * 100.0).round() / 100.0}))
    };
    let payload = json!({"tool_name": "Write", "tool_input": {"file_path": "src/x.rs"}, "cwd": p.root.to_string_lossy()}).to_string();
    add(
        &strings::t("sweep_core.doctor.perf.5", &[]),
        time_ms(200, || {
            let _ = guard::run_hook(&payload, &p.root, None);
        }),
    );
    add(
        &strings::t("sweep_core.doctor.perf.6", &[]),
        child_ms(exe, &p.root, &["guard"], &payload, None),
    );
    {
        let line = json!({"cwd": p.root.to_string_lossy()}).to_string();
        add(
            &strings::t("sweep_core.doctor.perf.8", &[]),
            child_ms(exe, &p.root, &["progress"], &line, None),
        );
        add(
            &strings::t("sweep_core.doctor.perf.9", &[]),
            child_ms(exe, &p.root, &["next"], "", None),
        );
    }
    if p.layout.has_intent() {
        if let Some(copy) = StopCopy::of(p) {
            // The session of the call is tied to the intent, as the main session's is.
            let end = json!({"hook_event_name": "Stop", "session_id": PERF_SESSION,
                "cwd": copy.root.to_string_lossy()});
            add(
                &strings::t("sweep_core.doctor.perf.10", &[]),
                child_ms(
                    exe,
                    &copy.root,
                    &["hook", "stop"],
                    &end.to_string(),
                    Some(&copy.state),
                ),
            );
        }
    }
    Ok(json!({"rows": rows, "note": &strings::t("sweep_core.doctor.perf.7", &[])}))
}

/// The session of the copy that `StopCopy` makes.
const PERF_SESSION: &str = "perf";

/// A copy of the project's `factory/` folder and of its state folder to time the end of a turn on. The real
/// one runs what is registered in the hook table and marks the event as reached, so it is not called for a
/// measurement. The copy lies inside the closed state folder and goes when it is dropped.
struct StopCopy {
    top: std::path::PathBuf,
    root: std::path::PathBuf,
    state: std::path::PathBuf,
}

impl StopCopy {
    /// None when the copy cannot be made: the row is then left out.
    fn of(p: &Project) -> Option<StopCopy> {
        let real = p.state_dir();
        let top = real.join(format!("perf-{}", std::process::id()));
        let copy = StopCopy {
            root: top.join("project"),
            state: top.join("state"),
            top,
        };
        let state = copy.state.join(real.file_name()?);
        copy_tree(
            &p.factory(),
            &crate::store::layout::workspace_git(&copy.root),
            &["evidence", "receipts"],
        )
        .ok()?;
        use crate::around::hooktable::{COPY, FILE};
        copy_tree(&real, &state, &["perf-", FILE, COPY]).ok()?;
        let mut q = p.clone();
        q.state_base = Some(copy.state.clone());
        let tie = crate::session::files::SessionFile {
            space: Some(p.space().to_string()),
            intent: Some(p.intent().to_string()),
            ..Default::default()
        };
        crate::session::files::write(&q, PERF_SESSION, &tie).ok()?;
        Some(copy)
    }
}

impl Drop for StopCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

/// Copy the files under `from`, without links and without the entries whose name starts with one of `skip`.
fn copy_tree(from: &std::path::Path, to: &std::path::Path, skip: &[&str]) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if skip.iter().any(|s| name.to_string_lossy().starts_with(s)) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(&name), skip)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}
