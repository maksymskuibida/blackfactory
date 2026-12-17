//! `bf doctor`: health checks and `--perf` timings.

use crate::events;
use crate::evidence;
use crate::guard;
use crate::plan;
use crate::refusal::R;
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
                    ("copy", &copy_text),
                ],
            )
        },
    ));
    (
        rows,
        json!({"root": root, "worktree": copy_text, "instructions_differ": differ}),
    )
}

pub fn doctor(p: &Project) -> R<Value> {
    // A session in a space with no intent has no intent's log to replay: the checks of the workspace
    // and of the space's policy only (D-51, R-15).
    let has_intent = p.layout.has_intent();
    let st = if has_intent {
        events::replay(p)?
    } else {
        events::State {
            chain_ok: true,
            ..Default::default()
        }
    };
    let mut checks = Vec::new();
    let mut ok = true;
    let mut add = |name: &str, good: bool, note: String| {
        if !good {
            ok = false;
        }
        checks.push(json!({"check": name, "ok": good, "note": note}));
    };
    add(
        "key",
        evidence::read_key(p).is_some(),
        strings::t("sweep_core.doctor.doctor.1", &[]),
    );
    add(
        "policy",
        p.policy_state == crate::store::PolicyState::Accepted,
        strings::t(
            if p.policy_state == crate::store::PolicyState::Accepted {
                "sweep_core.doctor.doctor.2"
            } else {
                "sweep_core.doctor.doctor.2b"
            },
            &[("policy_state", &format!("{:?}", p.policy_state))],
        ),
    );
    for a in st.amends.iter().filter(|a| a.status == "narrowed") {
        let (wrong, lost) = crate::amend::wrong_before(&st, a);
        if !wrong.is_empty() {
            add(
                &strings::t("cli.amend.again.doctor.name", &[]),
                false,
                strings::t(
                    "cli.amend.again.doctor.wrong",
                    &[("amend", &a.id), ("ids", &wrong.join(", "))],
                ),
            );
        }
        if !lost.is_empty() {
            add(
                &strings::t("cli.amend.again.doctor.name", &[]),
                false,
                strings::t(
                    "cli.amend.again.doctor.lost",
                    &[("amend", &a.id), ("ids", &lost.join(", "))],
                ),
            );
        }
    }
    let sb = p.policy.exec.sandbox && crate::sandbox::available();
    for (name, note) in crate::session::doctor_lines() {
        add(&name, true, note);
    }
    // The look at the space's files and the code knowledge add their lines when they are built.
    let (look_lines, ws) = crate::spacefiles::look_state(p);
    for line in look_lines {
        add(
            &crate::strings::t("spacefiles.doctor.name", &[]),
            true,
            line,
        );
    }
    // The state the look ended on serves the code knowledge too: the log is replayed once.
    let knowledge = match &ws {
        Some(ws) => crate::knowledge::doctor_lines_in(p, ws),
        None => Vec::new(),
    };
    for (name, note) in knowledge {
        add(&name, true, note);
    }
    if let Some(line) = crate::session::state::doctor_line(Some(p)) {
        add(&strings::t("sweep_core.doctor.doctor.3", &[]), true, line);
    }
    add(
        "sandbox",
        true,
        if sb {
            strings::t("sweep_core.doctor.doctor.4", &[]).to_string()
        } else {
            strings::t("sweep_core.doctor.doctor.5", &[]).to_string()
        },
    );
    for (name, note) in crate::sandbox::compile_cache::lines::doctor_lines_in(
        p,
        crate::session::home::account_home().as_deref(),
    ) {
        add(&name, true, note);
    }
    for r in &p.repos {
        if r.configured != r.branch {
            add(
                &strings::t("sweep_core.doctor.doctor.6", &[]),
                false,
                strings::t(
                    "sweep_core.doctor.doctor.7",
                    &[
                        ("configured", &r.configured.to_string()),
                        ("name", &r.name.to_string()),
                        ("branch", &r.branch.to_string()),
                    ],
                ),
            );
        }
    }
    // The rows that read an intent's log are left out for a session with no intent: they would say ok
    // about a log never read (D-51, R-15).
    if has_intent {
        add(
            &strings::t("sweep_core.doctor.doctor.8", &[]),
            true,
            match st.human_turns_note() {
                Some(n) => strings::t("sweep_core.doctor.doctor.9", &[("n", &n.to_string())]),
                None => strings::t(
                    "sweep_core.doctor.doctor.10",
                    &[("human_events", &st.human_events.to_string())],
                ),
            },
        );
    }
    if p.workspace && !p.nested_repo_lines().is_empty() {
        let missing = p.missing_excludes();
        if missing.is_empty() {
            add(
                &strings::t("sweep_core.doctor.doctor.11", &[]),
                true,
                strings::t("sweep_core.doctor.doctor.12", &[]).to_string(),
            );
        } else {
            // Put back (a fresh clone of the workspace has no exclude file), then say so.
            let put = p.ensure_excludes().unwrap_or_default();
            add(
                &strings::t("sweep_core.doctor.doctor.11", &[]),
                !put.is_empty(),
                if put.is_empty() {
                    strings::t(
                        "sweep_core.doctor.doctor.13",
                        &[("v1", &missing.join(", ").to_string())],
                    )
                } else {
                    strings::t(
                        "sweep_core.doctor.doctor.14",
                        &[("v1", &put.join(", ").to_string())],
                    )
                },
            );
        }
    }
    let notes = crate::evidence::path_notes(p);
    add(
        &strings::t("sweep_core.doctor.doctor.15", &[]),
        true,
        if notes.is_empty() {
            strings::t("sweep_core.doctor.doctor.16", &[]).to_string()
        } else {
            strings::t(
                "sweep_core.doctor.doctor.17",
                &[("v1", &notes.join("; ").to_string())],
            )
        },
    );
    if has_intent {
        add(
            &strings::t("sweep_core.doctor.doctor.18", &[]),
            st.head_error.is_none(),
            st.head_error
                .clone()
                .unwrap_or_else(|| strings::t("sweep_core.doctor.doctor.19", &[])),
        );
        let mirror_path = p.checks_mirror_path();
        let mirror = std::fs::read_to_string(&mirror_path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let (mirror_ok, mirror_note) = match mirror {
            None if !mirror_path.exists() => {
                let decided = st
                    .checks_proposals
                    .iter()
                    .any(|x| x.used && (x.scope == "default" || x.scope == "both"));
                if decided || !st.checks_default.is_empty() {
                    (
                        false,
                        strings::t("sweep_core.doctor.doctor.20", &[]).to_string(),
                    )
                } else {
                    (
                        true,
                        strings::t("sweep_core.doctor.doctor.21", &[]).to_string(),
                    )
                }
            }
            None => (
                false,
                strings::t("sweep_core.doctor.doctor.22", &[]).to_string(),
            ),
            Some(v) => {
                let file: std::collections::BTreeMap<String, String> = v["off"]
                    .as_object()
                    .map(|o| {
                        o.iter()
                            .map(|(k, r)| (k.clone(), r.as_str().unwrap_or("").to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                if file == st.checks_default {
                    (
                        true,
                        strings::t("sweep_core.doctor.doctor.23", &[]).to_string(),
                    )
                } else {
                    (
                        false,
                        strings::t("sweep_core.doctor.doctor.24", &[]).to_string(),
                    )
                }
            }
        };
        add(
            &strings::t("sweep_core.doctor.doctor.25", &[]),
            mirror_ok,
            mirror_note,
        );
        let drift = crate::gates::drift(p, &st)?;
        add(
            &strings::t("sweep_core.doctor.doctor.26", &[]),
            drift.is_empty(),
            if drift.is_empty() {
                strings::t("sweep_core.doctor.doctor.27", &[])
            } else {
                drift.join("; ")
            },
        );
        add(
            &strings::t("sweep_core.doctor.doctor.28", &[]),
            st.chain_ok,
            st.chain_error.clone().unwrap_or_else(|| {
                strings::t(
                    "sweep_core.doctor.doctor.38",
                    &[("event_count", &st.event_count.to_string())],
                )
            }),
        );
    }
    let table = std::fs::read_to_string(p.guard_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    add(
        &strings::t("sweep_core.doctor.doctor.29", &[]),
        table.is_some(),
        strings::t("sweep_core.doctor.doctor.guard_json_readable", &[]),
    );
    let gi = std::fs::read_to_string(p.root.join(".gitignore")).unwrap_or_default();
    add(
        ".gitignore",
        gi.lines().any(|l| l.trim() == ".bf/" || l.trim() == ".bf"),
        strings::t("sweep_core.doctor.doctor.30", &[]),
    );
    if has_intent {
        add(
            &strings::t("sweep_core.doctor.doctor.31", &[]),
            st.ignored.is_empty(),
            if st.ignored.is_empty() {
                strings::t("sweep_core.doctor.doctor.31_none", &[])
            } else {
                st.ignored.join("; ")
            },
        );
    }
    // The records, the plan and the checkpoints are an intent's: a session with no intent has none.
    if p.layout.has_intent() {
        let pl = plan::load(p)?;
        add(
            &strings::t("sweep_core.doctor.doctor.32", &[]),
            pl.bad.is_empty(),
            if pl.bad.is_empty() {
                strings::t("sweep_core.doctor.doctor.33", &[]).to_string()
            } else {
                pl.bad
                    .iter()
                    .map(|(f, e)| format!("{f}: {e}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            },
        );
        // Before the plan gate is approved no plan is expected: a part without a unit is no problem yet.
        if st.gate_passed("plan", None) {
            add(
                "plan",
                pl.problems.is_empty(),
                crate::strings::t(
                    "cli.design.doctor.plan_problems",
                    &[("n", &pl.problems.len().to_string())],
                ),
            );
            // A checkpoint whose IDs only a design review proves cannot close: name it and the repair.
            let (good, note) = crate::reviewonly::doctor(&pl, &st);
            add(
                &crate::strings::t("review_only.doctor.name", &[]),
                good,
                note,
            );
        } else {
            add(
                "plan",
                true,
                crate::strings::t("cli.design.doctor.plan_not_expected", &[]),
            );
        }
        // A checkpoint's working copy with changes nobody committed: a landing that stopped half way.
        let mut dirty: Vec<String> = Vec::new();
        for c in &pl.checkpoints {
            let k = c["id"].as_str().unwrap_or("");
            if k.is_empty() || st.closed.contains_key(k) {
                continue;
            }
            // A fix, sync or landing of the checkpoint works in its working copy: its edits are its work.
            if crate::repaircopy::busy(p, &st, k) {
                continue;
            }
            let stray = crate::repaircopy::stray_or_none(&p.copy_dir(k));
            if !stray.is_empty() {
                dirty.push(strings::t(
                    "sweep_core.doctor.doctor.34",
                    &[
                        ("k", k),
                        ("files", &crate::repaircopy::line(&stray)),
                        ("command", &crate::repaircopy::command(k)),
                    ],
                ));
            }
        }
        // A review round is open and the reviewer's copy is gone: say so, with the command that makes it again.
        let lost: Vec<String> = pl
            .checkpoints
            .iter()
            .filter_map(|c| c["id"].as_str())
            .filter(|k| !k.is_empty() && !st.closed.contains_key(*k))
            .filter_map(|k| crate::ckreview::missing_copy_note(p, k))
            .collect();
        add(
            &strings::t("review_copy.doctor.name", &[]),
            lost.is_empty(),
            if lost.is_empty() {
                strings::t("review_copy.doctor.ok", &[])
            } else {
                lost.join("; ")
            },
        );
        // A copy recorded in a worktree whose folder is gone, or one in the main checkout that this
        // session, in a worktree, cannot write: each named with the command that makes it again here.
        let moves: Vec<String> = crate::copyplace::misplaced(p, &st)
            .into_iter()
            .map(|m| {
                let key = if m.lost {
                    "copy_place.doctor.lost"
                } else {
                    "copy_place.doctor.main"
                };
                strings::t(
                    key,
                    &[
                        ("id", &m.id),
                        ("path", &m.at.to_string_lossy()),
                        ("command", &crate::copyplace::command(&m.id)),
                    ],
                )
            })
            .collect();
        add(
            &strings::t("copy_place.doctor.name", &[]),
            moves.is_empty(),
            if moves.is_empty() {
                strings::t("copy_place.doctor.ok", &[])
            } else {
                moves.join("; ")
            },
        );
        add(
            &strings::t("sweep_core.doctor.doctor.35", &[]),
            dirty.is_empty(),
            if dirty.is_empty() {
                strings::t("sweep_core.doctor.doctor.36", &[]).to_string()
            } else {
                strings::t(
                    "sweep_core.doctor.doctor.37",
                    &[("v1", &dirty.join("; ").to_string())],
                )
            },
        );
    }
    // The disk the run holds and the waits for a place are an intent's run: a session with no intent has none.
    let disk = if p.layout.has_intent() {
        // The disk the run holds: information and a warning, never a problem (D-109).
        let look = crate::run::cleanup::disk::look(p);
        add("disk", true, look.line());
        json!({
            "held_bytes": look.held,
            "free_bytes": look.free,
            "warn": look.warn,
            "low": look.low,
        })
    } else {
        json!({})
    };
    // A check that waited over ten minutes for a place of the heavy checks: information, no problem. It
    // is told for every intent of the workspace, since the tickets of the places name their own (D-59).
    let long_rows = evidence::long_wait_rows(p);
    let heavy_waits: Vec<String> = long_rows
        .iter()
        .map(crate::waits::heavy_doctor_line)
        .collect();
    let heavy_rows: Vec<Value> = long_rows.iter().map(|w| w.to_json()).collect();
    // Each lock of the workspace with the holder its lock file names (F-121).
    let locks: Vec<Value> = crate::lock::held(p)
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
        .collect();
    Ok(
        json!({"ok": ok, "checks": checks, "disk": disk, "heavy_waits": heavy_waits,
        "heavy_wait_rows": heavy_rows, "locks": locks}),
    )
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

/// Median and 99th percentile of each class of command, run in this process,
/// plus `bf guard` as a real child process.
pub fn perf(p: &Project, exe: &std::path::Path) -> R<Value> {
    let mut rows = Vec::new();
    let mut add = |name: &str, (m, p99): (f64, f64)| {
        rows.push(json!({"command": name, "median_ms": (m * 100.0).round() / 100.0, "p99_ms": (p99 * 100.0).round() / 100.0}))
    };
    // The rows that read an intent's records, plan or run are left out when no intent is in hand.
    if p.layout.has_intent() {
        add(
            &strings::t("sweep_core.doctor.perf.1", &[]),
            time_ms(20, || {
                let _ = p.list_records(None);
            }),
        );
        add(
            &strings::t("sweep_core.doctor.perf.2", &[]),
            time_ms(10, || {
                if let Ok(pl) = plan::load(p) {
                    let _ = crate::ledger::check(p, &pl, false);
                }
            }),
        );
        add(
            &strings::t("sweep_core.doctor.perf.3", &[]),
            time_ms(10, || {
                let _ = plan::load(p);
            }),
        );
        add(
            &strings::t("sweep_core.doctor.perf.4", &[]),
            time_ms(5, || {
                let _ = crate::view::build(p, "index", None);
            }),
        );
        add(
            "status",
            time_ms(5, || {
                let _ = crate::run::status(p);
            }),
        );
    }
    let payload = json!({"tool_name": "Write", "tool_input": {"file_path": "src/x.rs"}, "cwd": p.root.to_string_lossy()}).to_string();
    add(
        &strings::t("sweep_core.doctor.perf.5", &[]),
        time_ms(200, || {
            let _ = guard::run_hook(&payload, &p.root, None);
        }),
    );
    let mut v = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        let mut c = std::process::Command::new(exe);
        c.arg("guard")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null());
        if let Ok(mut child) = c.spawn() {
            if let Some(mut si) = child.stdin.take() {
                use std::io::Write;
                let _ = si.write_all(payload.as_bytes());
            }
            let _ = child.wait();
        }
        v.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    add(
        &strings::t("sweep_core.doctor.perf.6", &[]),
        (util::median(&mut v.clone()), util::percentile(&mut v, 0.99)),
    );
    Ok(json!({"rows": rows, "note": &strings::t("sweep_core.doctor.perf.7", &[])}))
}
