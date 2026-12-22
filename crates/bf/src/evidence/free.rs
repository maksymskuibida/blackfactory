//! A verifier's receipt: the engine runs a command in a folder and seals the result under a free name.
//!
//! There is no check record and no unit. The receipt names the verification and the intent it was made for,
//! the repository the folder is, and the content of that folder's files when the command started. Where a
//! receipt counts is judged elsewhere, from those sealed fields.

use super::{
    exec_capture_cache, failing_tests, keep_outputs_bounded, machine_load, sandbox_name,
    shell_operator_word, write_output_ignore, write_receipt, CHECK_SHELL,
};
use crate::refusal::{refuse, R};
use crate::statecache::Cx;
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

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
}

/// Run `ask.argv` in `ask.dir` and write a sealed receipt. The command runs the way a check's does (no
/// network, the sandbox where there is one). A command that changes the files of the folder while it runs
/// is refused: the receipt would not describe the content it started on.
pub fn run(cx: &mut Cx, ask: &FreeRun) -> R<Value> {
    let p = &cx.project().clone();
    let name = ask.name.trim();
    if name.is_empty() || name.contains(char::is_whitespace) || name.contains('/') {
        return Err(refuse(
            strings::t("verify.run.no_name.refused", &[]),
            strings::t("verify.run.no_name.because", &[("name", ask.name)]),
            &[&strings::t("verify.run.no_name.step", &[])],
            strings::t("verify.run.no_name.worked", &[]),
        ));
    }
    if ask.argv.is_empty() {
        return Err(refuse(
            strings::t("verify.run.no_command.refused", &[]),
            strings::t("verify.run.no_command.because", &[]),
            &[&strings::t("verify.run.no_command.step", &[])],
            strings::t("verify.run.no_command.worked", &[]),
        ));
    }
    if let Some(w) = shell_operator_word(ask.argv, false) {
        return Err(refuse(
            strings::t("verify.run.operator.refused", &[("name", name)]),
            strings::t("verify.run.operator.because", &[("word", &w)]),
            &[&strings::t("verify.run.operator.step", &[])],
            strings::t("verify.run.operator.worked", &[]),
        ));
    }
    let before = p.content_hash(ask.dir)?;
    let (load, cores) = machine_load();
    let program_note = crate::programs::verify(p, name, &ask.argv[0])?;
    if let Some(n) = &program_note {
        eprintln!(
            "{}",
            strings::t("sweep_core.evidence.run_with.25", &[("n", &n.to_string())])
        );
    }
    let started = std::time::Instant::now();
    fs::create_dir_all(p.receipts_dir())?;
    write_output_ignore(p);
    let pending = p
        .receipts_dir()
        .join(format!(".output-{}.txt", std::process::id()));
    let (exit, tail, out_hash, total, sandboxed) = exec_capture_cache(
        p,
        ask.dir,
        ask.argv,
        p.policy.evidence.tail_bytes,
        Some(&pending),
        None,
        None,
    )?;
    let after = p.content_hash(ask.dir)?;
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
    let v = json!({
        "type": "run",
        "check": name,
        "intent": ask.intent,
        "verification": ask.verification,
        "repo": ask.repo,
        "command": ask.argv.join(" "),
        "program": CHECK_SHELL,
        "sandbox": sandbox_name(sandboxed, false),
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
    write_receipt(p, v)
}
