//! The line as a whole, before its commands are judged one by one: whether it poses as the human, files a pass, names the
//! state folder or chooses the session.

use super::super::absent;
use super::super::budget::budget_spent;
use super::super::engine_calls::{
    asks_for_help_of_a_variable, assigns_session_variable, is_help_call, is_help_command,
    judge_call, makes_a_pass, names_human_turn_call, posing_denial, with_values,
    word_of_a_variable,
};
use super::super::programs::{basename, text_words};
use super::super::refusals::No;
use super::super::state_home;
use super::super::state_reach::{
    ends_in_the_key, feeds_names, names_state, opens_the_state_home, read_names_from_texts,
};
use super::super::variables::{assigned_vars, var_readings};
use super::{no, spent};
use crate::shell::{Call, Parsed};
use serde_json::Value;

/// Refuse a line that poses as the human or files a pass. Gives the commands of the line.
pub(super) fn poses(cmd: &str, calls: &[Call]) -> Result<Vec<Parsed>, No> {
    if crate::shell::runtime_program_with_word(cmd, "human-turn")
        || crate::shell::interpreter_arg_with_phrase(cmd, "bf human-turn")
    {
        return Err(No::PosesAsHuman);
    }
    no(posing_denial(cmd, &crate::shell::commands(cmd)).or_else(|| absent::resume_denial(cmd)))?;
    if makes_a_pass(cmd, &crate::shell::commands(cmd)) {
        return Err(No::RunsGuard);
    }
    if budget_spent() {
        return Err(No::Budget);
    }
    let mut parsed = crate::shell::commands(cmd);
    read_names_from_texts(&mut parsed);
    let values = var_readings(&assigned_vars(&parsed));
    for c in calls {
        if is_help_call(c) || asks_for_help_of_a_variable(c, &parsed) {
            continue;
        }
        // A subcommand in a variable is judged by each value the line gives it.
        for words in with_values(&c.words, &values) {
            no(word_of_a_variable(c, &words))?;
            no(judge_call(&Call { words, ..c.clone() }))?;
        }
    }
    spent(cmd.len() / 16 + parsed.len())?;
    match runs_human_turn(cmd, &parsed) {
        true => Err(No::PosesAsHuman),
        false => Ok(parsed),
    }
}

fn runs_human_turn(cmd: &str, parsed: &[Parsed]) -> bool {
    // The engine's name followed by `human-turn` in any argument position, behind any wrapper program the
    // parse does not know (`stdbuf -o0 bf human-turn`, `find . -exec bf human-turn ;`), is the same call.
    if parsed.iter().any(|p| names_human_turn_call(&p.words)) {
        return true;
    }
    // `cargo run -- human-turn` runs the engine's own binary with that subcommand.
    // Cargo's own options and a toolchain may come first (`cargo -q run`, `cargo +stable run`).
    let runs: Vec<&Parsed> = parsed
        .iter()
        .filter(|p| !is_help_command(&p.words))
        .collect();
    runs.iter().any(|p| {
        crate::shell::program_index(&p.words).is_some_and(|i| {
            let w = &p.words[i..];
            basename(&w[0]) == "cargo"
                && w.get(1).is_some_and(|a| a == "run" || a == "r")
                // Cargo hands the words after the program's name to it, with or without `--`.
                && w.iter().skip(2).any(|a| a == "human-turn")
        }) || crate::shell::cargo_run_args(&p.words)
            .is_some_and(|args| args.iter().any(|a| a == "human-turn"))
    }) || crate::shell::engine_calls(cmd)
        .iter()
        // A cargo alias the line sets may be `run` (`CARGO_ALIAS_X='run --' cargo x human-turn`).
        .any(|c| c.cargo && !is_help_call(c) && c.words.iter().any(|w| w == "human-turn"))
}

/// The state folder, however it is spelled: no command word or redirect target may name it. The body
/// of a heredoc is not a word.
pub(super) fn names_the_state(
    table: &Value,
    cmd: &str,
    parsed: &[Parsed],
    calls_the_engine: bool,
) -> Result<(), No> {
    let feeds = feeds_names(cmd, parsed);
    for p in parsed {
        let message_at = text_words(&p.words);
        if opens_the_state_home(p, calls_the_engine) || state_home::uses(p, feeds) {
            return Err(No::StateFolder);
        }
        for (k, w) in p.named().enumerate() {
            spent(w.len() / 16 + 1)?;
            if !message_at.contains(&k) && (names_state(table, w) || ends_in_the_key(table, w)) {
                return Err(No::StateFolder);
            }
        }
    }
    Ok(())
}

/// A `bf` call whose line assigns, exports or unsets a session variable chooses the session by the
/// shell's word and not by the harness's file.
pub(super) fn chooses_the_session(
    table: &Value,
    parsed: &[Parsed],
    calls_the_engine: bool,
) -> Result<(), No> {
    match calls_the_engine && assigns_session_variable(table, parsed) {
        true => Err(No::SessionVariable),
        false => Ok(()),
    }
}
