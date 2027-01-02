//! The tools that read, write or search files.

use super::places::{
    closed_rel, copy_denial, harness_text, in_state, in_state_or_base, in_transcripts,
    lookalike_of_closed, transcript_write_ok, under,
};
use super::refusals::No;
use super::state_reach::{above_state, filter_lets_state_through};
use crate::base::paths::resolve;
use serde_json::Value;

pub(super) fn check_write(table: &Value, cwd: &str, raw: &str) -> Result<(), No> {
    // The harness's own folders: by the text as written and with `.` and `..` taken out; then by where
    // the path leads (the real path, read from the path as written). A place of the transcript folder a
    // write may land on (a project's memory folder) is judged by where it leads.
    let abs = resolve(raw, cwd);
    if harness_text(raw) && !transcript_write_ok(table, &abs) {
        return Err(No::HarnessFolder);
    }
    if in_state(table, &abs) || in_state_or_base(table, &abs) {
        return Err(No::StateFolder);
    }
    if in_transcripts(table, &abs) {
        return Err(No::HarnessFolder);
    }
    if let Some(no) = copy_denial(table, &abs, raw) {
        return Err(no);
    }
    let root = table["root"].as_str().unwrap_or("");
    let Some(rel) = under(&abs, root) else {
        return Ok(());
    };
    if closed_rel(rel) || lookalike_of_closed(rel) {
        let rel = rel.to_string();
        Err(No::EngineFile { rel })
    } else {
        Ok(())
    }
}

/// The search tool, which reads every file below its folder that its filters let through.
pub(super) fn search_denial(table: &Value, ti: &Value, cwd: &str) -> Option<No> {
    let at = ti["path"].as_str().filter(|p| !p.is_empty()).unwrap_or(".");
    if !above_state(table, &resolve(at, cwd)) {
        return None;
    }
    if ti["type"]
        .as_str()
        .is_some_and(|t| t != "all" && !t.starts_with("json"))
    {
        return None;
    }
    let wanted: Vec<String> = ti["glob"]
        .as_str()
        .into_iter()
        .flat_map(|g| g.split_whitespace())
        .map(str::to_string)
        .collect();
    filter_lets_state_through(table, &wanted).then_some(No::StateFolder)
}

/// Does a call of a question box carry an answer or a note of its own? The human gives them in the box.
pub(super) fn answers_itself(tool: &str, ti: &Value) -> bool {
    let given = |k: &str| ti[k].as_object().is_some_and(|m| !m.is_empty());
    crate::adapter::DATA
        .question_tools
        .iter()
        .any(|q| q.tool == tool)
        && (given("answers") || given("annotations"))
}

/// The hook events whose payload is a word of the human.
pub(super) fn speaks(event: &str) -> bool {
    event.contains(['$', '`'])
        || crate::hooks::knows(event)
        || crate::around::hooktable::EVENTS.contains(&event)
}
