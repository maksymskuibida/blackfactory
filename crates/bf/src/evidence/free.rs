//! A receipt of a verifier, or of a worker for a duty: the engine runs a command in a folder and seals the result
//! under a free name.
//!
//! There is no check record and no unit. The receipt names the verification and the intent it was made for,
//! the repository the folder is, and the content of that folder's files when the command started. Where a
//! receipt counts is judged elsewhere, from those sealed fields.

use super::{
    exec_capture, failing_tests, keep_outputs_bounded, machine_load, put_receipt, sandbox_name,
    shell_operator_word, write_output_ignore, write_receipt, CHECK_SHELL,
};
use crate::refusal::{refuse, R};
use crate::state::checks::{Check, ARGV, CHECK_LINE};
use crate::state::duties::Duty;
use crate::statecache::Cx;
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The checkout that the engine made for a run.
#[derive(Clone, Copy)]
pub struct Made<'a> {
    pub commit: &'a str,
    /// The hash of its files before the command starts.
    pub files: &'a str,
    /// What it lacks because this machine does not hold it, in words.
    pub gaps: &'a [String],
}

/// What a verifier asks the engine to run.
pub struct FreeRun<'a> {
    /// The verifier's own name for the receipt.
    pub name: &'a str,
    pub intent: &'a str,
    /// The verification it is for (`V-3`).
    pub verification: &'a str,
    /// The repository the folder is.
    pub repo: &'a str,
    pub argv: &'a [String],
    /// The folder to run in.
    pub dir: &'a Path,
    /// The checkout that the engine made for this run. A run for a duty has none: it runs where the worker is.
    pub made: Option<Made<'a>>,
    /// Who runs it for a duty, as the guard saw the call; empty when that is not known.
    pub by: &'a str,
}

/// The hash of the folder's files, taken as a verification takes it.
fn files_of(p: &crate::store::Project, dir: &Path) -> R<String> {
    crate::verify::content::disk_hash(dir, p.workspace)
}

/// Run `ask.argv` in `ask.dir` and write a sealed receipt. The command runs the way a check's does (no
/// network, the sandbox where there is one). A command that changes the files of the folder while it runs
/// is refused: the receipt would not describe the content it started on.
pub fn run(cx: &mut Cx, ask: &FreeRun) -> R<Value> {
    run_with(cx, ask, &[])
}

/// The same for a check that the main session registered: the receipt names the line that did it.
pub fn run_check(cx: &mut Cx, ask: &FreeRun, check: &Check) -> R<Value> {
    run_with(cx, ask, &[(CHECK_LINE, json!(check.seal))])
}

/// The same for a duty: the receipt names the duty, the line of the log that set it, the checkout and its commit. It names
/// no verification, so no verification counts it. `ran_in` is the session of the environment, for a run whose caller
/// nobody told.
pub fn run_for_duty(
    cx: &mut Cx,
    ask: &FreeRun,
    duty: &Duty,
    check: Option<&Check>,
    ran_in: &str,
) -> R<Value> {
    let checkout = crate::state::duties::checkout_id(ask.dir);
    let ask = FreeRun {
        verification: "",
        ..*ask
    };
    // Taken before the command starts, as the hash of the files is.
    let commit = crate::verify::content::head_commit(ask.dir).unwrap_or_default();
    let whole = cx.project().workspace;
    let files = match commit.as_str() {
        "" => String::new(),
        c => crate::verify::content::tree_files_hash(ask.dir, c, whole)?,
    };
    let more = [
        ("duty", json!(duty.name)),
        ("duty_set", json!(duty.set)),
        ("duty_line", json!(duty.seal())),
        ("checkout", json!(checkout)),
        ("duty_branch", json!(branch_of(ask.dir))),
        ("duty_commit", json!(commit)),
        ("duty_commit_files", json!(files)),
        ("ran_in", json!(ran_in)),
        (CHECK_LINE, json!(check.map_or("", |c| c.seal.as_str()))),
    ];
    run_with(cx, &ask, &more)
}

/// The branch a checkout is on, or its commit when it is on none. Empty when git cannot say.
fn branch_of(dir: &Path) -> String {
    let said = |args: &[&str]| {
        let out = crate::gitx::run(dir, args, &[]).ok().filter(|o| o.ok)?;
        Some(out.stdout.trim().to_string()).filter(|s| !s.is_empty())
    };
    said(&["symbolic-ref", "--short", "-q", "HEAD"])
        .or_else(|| said(&["rev-parse", "--short", "HEAD"]))
        .unwrap_or_default()
}

/// Refuses a name and a command that cannot be run, before anything is made for them.
pub fn fits(name: &str, argv: &[String]) -> R<()> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_whitespace) || name.contains('/') {
        return Err(refuse(
            strings::t("verify.run.no_name.refused", &[]),
            strings::t("verify.run.no_name.because", &[("name", name)]),
            &[&strings::t("verify.run.no_name.step", &[])],
            strings::t("verify.run.no_name.worked", &[]),
        ));
    }
    if argv.is_empty() {
        return Err(refuse(
            strings::t("verify.run.no_command.refused", &[]),
            strings::t("verify.run.no_command.because", &[]),
            &[&strings::t("verify.run.no_command.step", &[])],
            strings::t("verify.run.no_command.worked", &[]),
        ));
    }
    if argv
        .iter()
        .any(|w| w.contains(crate::state::receipts::SEPARATOR))
        || name.contains(crate::state::receipts::SEPARATOR)
    {
        return Err(crate::refusal::from_key("verify.run.separator", &[]));
    }
    if let Some(w) = shell_operator_word(argv, false) {
        return Err(refuse(
            strings::t("verify.run.operator.refused", &[("name", name)]),
            strings::t("verify.run.operator.because", &[("word", &w)]),
            &[&strings::t("verify.run.operator.step", &[])],
            strings::t("verify.run.operator.worked", &[]),
        ));
    }
    Ok(())
}

fn run_with(cx: &mut Cx, ask: &FreeRun, more: &[(&str, Value)]) -> R<Value> {
    let p = &cx.project().clone();
    fits(ask.name, ask.argv)?;
    let name = ask.name.trim();
    let before = match ask.made {
        Some(made) => made.files.to_string(),
        None => files_of(p, ask.dir)?,
    };
    let (load, cores) = machine_load();
    // The pinned programs live in the state folder: a reader has none to compare with.
    let program_note = if crate::reader::is_reader(p) {
        None
    } else {
        crate::programs::verify(p, name, &ask.argv[0])?
    };
    if let Some(n) = &program_note {
        eprintln!(
            "{}",
            strings::t("verify.run.program_note", &[("n", &n.to_string())])
        );
    }
    let started = std::time::Instant::now();
    fs::create_dir_all(p.receipts_dir())?;
    write_output_ignore(p);
    let pending = p
        .receipts_dir()
        .join(format!(".output-{}.txt", std::process::id()));
    let (exit, tail, out_hash, total, sandboxed) = exec_capture(
        p,
        ask.dir,
        ask.argv,
        p.policy.evidence.tail_bytes,
        Some(&pending),
    )?;
    crate::base::crash::at("receipt", "ran");
    let after = files_of(p, ask.dir)?;
    if before != after {
        let _ = fs::remove_file(&pending);
        return Err(refuse(
            strings::t("verify.run.changed.refused", &[("name", name)]),
            strings::t("verify.run.changed.because", &[]),
            &[
                &strings::t("verify.run.changed.step_find", &[]),
                &strings::t("verify.run.changed.step_ignore", &[]),
                &strings::t("verify.run.changed.step_again", &[]),
            ],
            strings::t("verify.run.changed.worked", &[]),
        ));
    }
    // A failed run keeps its whole output and names every failing test.
    let (mut failing, mut output_file) = (Vec::new(), String::new());
    if exit != 0 {
        let whole = fs::read(&pending).unwrap_or_default();
        failing = failing_tests(&String::from_utf8_lossy(&whole));
        let kept = p.receipts_dir().join(format!("output-{out_hash}.txt"));
        if fs::rename(&pending, &kept).is_ok() {
            output_file = p.layout.root_relative(&kept);
            keep_outputs_bounded(p);
        }
    } else {
        let _ = fs::remove_file(&pending);
    }
    let folder = ask
        .dir
        .strip_prefix(&p.root)
        .map(|r| r.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut v = json!({
        "type": "run",
        "check": name,
        "intent": ask.intent,
        "verification": ask.verification,
        "repo": ask.repo,
        "ran_by": ask.by,
        "command": ask.argv.join(" "),
        ARGV: ask.argv,
        "program": CHECK_SHELL,
        "sandbox": sandbox_name(sandboxed),
        "program_note": program_note.unwrap_or_default(),
        "exit": exit,
        "content_hash": before,
        "output_hash": out_hash,
        "bytes": total,
        "output_tail": tail,
        "output_file": output_file,
        "failing_tests": failing.iter().map(|(n, h)| json!({"name": n, "head": h})).collect::<Vec<_>>(),
        "at": util::now(),
        "seconds": started.elapsed().as_secs_f64(),
        "load": (load * 100.0).round() / 100.0,
        "cores": cores,
        "folder": folder,
    });
    if let Some(made) = &ask.made {
        v["commit"] = json!(made.commit);
        v["gaps"] = json!(made.gaps.join("; "));
    }
    for (key, value) in more {
        v[*key] = value.clone();
    }
    if crate::reader::is_reader(p) {
        write_unsealed(p, v)
    } else {
        write_receipt(p, v)
    }
}

/// A reader's receipt: no seal, it says so, and its name cannot meet a sealed receipt's or another clone's.
fn write_unsealed(p: &crate::store::Project, mut v: Value) -> R<Value> {
    v["sealed"] = json!(false);
    loop {
        let id = ["from", &util::random_hex(4)?].join("-");
        v["id"] = json!(id);
        // A name that is taken is no place for this one.
        if put_receipt(p, &id, &v)? {
            return Ok(v);
        }
    }
}
