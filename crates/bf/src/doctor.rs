//! `bf doctor`: health checks and `--perf` timings.

use crate::events;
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

/// The checks of the one flow: the key, the policy, the log, the signed table, the hooks and the disk.
/// Nothing here speaks of a plan, a checkpoint or an amendment.
pub fn doctor(cx: &mut Cx) -> R<Value> {
    let p = &cx.project().clone();
    use crate::hook::shape::{self, Shape};
    let has_intent = p.layout.has_intent();
    let old_run = has_intent && shape::of(p) == Shape::Old;
    let holds_key = crate::reader::holds_key(p);
    let mut checks: Vec<Value> = Vec::new();
    // `needs_key`: what a machine without the key cannot check, and does not report as a problem.
    let mut add = |name: &str, good: bool, note: String, needs_key: bool| {
        let unchecked = needs_key && !holds_key;
        checks.push(json!({
            "check": name,
            "ok": good || unchecked,
            "note": if unchecked { strings::t("reader.doctor.unchecked", &[]) } else { note },
        }));
    };
    let t = |key: &str| strings::t(key, &[]);
    add(
        "key",
        evidence::read_key(p).is_some(),
        t("sweep_core.doctor.doctor.1"),
        true,
    );
    for (name, note) in crate::session::doctor_lines() {
        add(&name, true, note, false);
    }
    // The look at the space's files adds its lines.
    for line in crate::spacefiles::look_cx(cx) {
        add(&t("spacefiles.doctor.name"), true, line, false);
    }
    if let Some(line) = crate::session::state::doctor_line(Some(p)) {
        add(&t("sweep_core.doctor.doctor.3"), true, line, false);
    }
    add(
        &t("reader.doctor.name"),
        true,
        crate::reader::doctor_line(p),
        false,
    );
    for line in events::rebuild::doctor_lines(p) {
        add(&t("rebuild.doctor.name"), true, line, false);
    }
    if let Some(line) = crate::store::programs::doctor_line(p) {
        add(&t("rebuild.doctor.programs.name"), true, line, false);
    }
    let unwatched = crate::rulefiles::watch::unwatched(p);
    if !unwatched.is_empty() {
        let files = unwatched.join(", ");
        add(
            &t("rulefiles.doctor.name"),
            true,
            strings::t("rulefiles.doctor.unwatched", &[("files", &files)]),
            false,
        );
    }
    let sandbox = p.policy.exec.sandbox && crate::sandbox::available();
    add(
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
        add(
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
    add(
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
        add(
            &t("sweep_core.doctor.doctor.11"),
            missing.is_empty() || !put.is_empty(),
            note,
            false,
        );
    }
    // The rows of a log are left out where there is none to read: a session with no intent (D-51), and a
    // run of the old flow, whose log the one flow never replays.
    if old_run {
        let run = [p.space(), p.intent()].join("/");
        add(
            &t("sweep_core.doctor.doctor.28"),
            true,
            strings::t("oldrun.here.said", &[("run", &run)]),
            false,
        );
    } else if has_intent {
        let st = cx.state_now()?.clone();
        add(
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
        add(
            &t("sweep_core.doctor.doctor.18"),
            st.head_error.is_none(),
            st.head_error
                .clone()
                .unwrap_or_else(|| t("sweep_core.doctor.doctor.19")),
            true,
        );
        add(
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
        add(
            &t("sweep_core.doctor.doctor.31"),
            st.ignored.is_empty(),
            if st.ignored.is_empty() {
                t("sweep_core.doctor.doctor.31_none")
            } else {
                st.ignored.join("; ")
            },
            false,
        );
    }
    let table = std::fs::read_to_string(p.guard_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    add(
        &t("sweep_core.doctor.doctor.29"),
        table.is_some(),
        t("sweep_core.doctor.doctor.guard_json_readable"),
        true,
    );
    let never = crate::hooks::unreached_list(p);
    add(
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
    add(
        ".gitignore",
        ignore
            .lines()
            .any(|l| l.trim() == ".bf/" || l.trim() == ".bf"),
        t("sweep_core.doctor.doctor.30"),
        false,
    );
    let ok = checks.iter().all(|c| c["ok"] == true);
    Ok(json!({"ok": ok, "checks": checks, "locks": locks_json(p)}))
}

/// Each lock of the workspace with the holder its lock file names (F-121).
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
