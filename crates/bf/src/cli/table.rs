//! The one table of the engine's commands: which words the engine has, which are new, and which belong to the
//! old flow, which no longer runs.
//!
//! A command word, with an optional sub-word, is in one of four classes:
//!
//! - `Kept`: the word runs as it is. The match in `cli::dispatch` serves it.
//! - `Replaced`: the word has a new meaning. The shipped engine runs the new handler. A test build runs the
//!   old arm instead while the old flow is on (see `old_flow_enabled`).
//! - `New`: the word exists only in the new flow. Its handler is in the table.
//! - `Old`: the word belongs to the old flow. The shipped engine answers it with one sentence, from
//!   `old_answer` and nowhere else. A test build runs the old arm while the old flow is on.
//!
//! A stream that builds a command replaces `unbuilt` in its row by its handler. Nothing else changes in this file.
//! The old words are deleted from the table, with the code that served them, by the removal of the old flow.

use super::Args;
use crate::refusal::{Fail, R};

/// How a command word is served.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    /// Runs as it is, through the match of `cli::dispatch`.
    Kept,
    /// A word whose meaning is new: the handler serves it, and the old arm only while the old flow is on.
    Replaced(Handler),
    /// A word of the new flow only.
    New(Handler),
    /// A word of the old flow.
    Old,
}

pub(crate) type Handler = fn(&Args) -> R<()>;

/// One row: the word, the sub-words it holds (an empty list is every sub-word, `""` is no sub-word at all),
/// and the class. The first row that fits is the one that counts, so a narrow row stands before its word's
/// general row.
struct Row {
    word: &'static str,
    subs: &'static [&'static str],
    class: Class,
}

const fn row(word: &'static str, subs: &'static [&'static str], class: Class) -> Row {
    Row { word, subs, class }
}

/// The answer of a word whose command is named and not built yet. A stream that builds it puts its own
/// handler in the row.
pub(crate) fn unbuilt(args: &Args) -> R<()> {
    let word = args
        .pos
        .iter()
        .take(2)
        .map(|x| x.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Err(super::not_built(&word))
}

const UB: Handler = unbuilt;

const TABLE: &[Row] = &[
    // The new flow's own words.
    row("word", &[], Class::New(UB)),
    row("verdict", &[], Class::New(UB)),
    row("decision", &[], Class::New(UB)),
    row("verify", &[], Class::New(UB)),
    row("cleanup", &[], Class::New(UB)),
    row("hooks", &[], Class::New(UB)),
    row("judge", &[], Class::New(UB)),
    row("harness", &[], Class::New(UB)),
    row("oldrun", &[], Class::New(UB)),
    // Words that mean something new.
    row(
        "gate",
        &["open", "approve", "list", "show"],
        Class::Replaced(UB),
    ),
    row("gate", &[], Class::Old),
    row("ledger", &[""], Class::Replaced(UB)),
    row("ledger", &[], Class::Old),
    row("roles", &["claim"], Class::Kept),
    row("roles", &[], Class::Old),
    row("policy", &[], Class::Replaced(UB)),
    // Words of the old flow.
    row("unit", &[], Class::Old),
    row("checkpoint", &[], Class::Old),
    row("amend", &[], Class::Old),
    row("plan", &[], Class::Old),
    row("review", &[], Class::Old),
    row("brief", &[], Class::Old),
    row("report", &[], Class::Old),
    row("run", &[], Class::Old),
    row("checks", &[], Class::Old),
    row("legal", &[], Class::Old),
    row("preset", &[], Class::Old),
    row("uiux", &[], Class::Old),
    row("mockup", &[], Class::Old),
    row("map", &[], Class::Old),
    row("stuck", &[], Class::Old),
    row("repair", &[], Class::Old),
    row("hand-in", &[], Class::Old),
    row("cost", &[], Class::Old),
    row("knowledge", &[], Class::Old),
    row("rules", &[], Class::Old),
    row("ask", &[], Class::Old),
    row("answer", &[], Class::Old),
    row("questions", &[], Class::Old),
    row("record", &[], Class::Old),
    row("id", &[], Class::Old),
    row("clean", &[], Class::Old),
    row("test-mode", &[], Class::Old),
    // Every other word runs as it is. `status`, `progress`, `waiting` and `next` still read the old state:
    // the stream that rebuilds them on the new standing takes them over.
];

/// The class of the command the arguments name. A word that no row names is `Kept`: the match in
/// `cli::dispatch` serves it, or says that there is no such command.
pub(crate) fn class_of(args: &Args) -> Class {
    let word = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    TABLE
        .iter()
        .find(|r| r.word == word && (r.subs.is_empty() || r.subs.contains(&sub)))
        .map(|r| r.class)
        .unwrap_or(Class::Kept)
}

/// Whether this process runs the old flow. Only a test build can: the old flow is on there unless the
/// variable `BF_TEST_OLD_FLOW` is `0`, so the old tests run as they are and the tests of the new flow switch it
/// off. A release build has no way to turn it on.
pub(crate) fn old_flow_enabled() -> bool {
    #[cfg(feature = "test_seam")]
    {
        std::env::var("BF_TEST_OLD_FLOW").as_deref() != Ok("0")
    }
    #[cfg(not(feature = "test_seam"))]
    {
        false
    }
}

/// The one answer of the engine to a word of the old flow, or `None` when the word is served. This is the
/// only place that says it.
pub(crate) fn old_answer(args: &Args) -> Option<Fail> {
    if old_flow_enabled() || !matches!(class_of(args), Class::Old) {
        return None;
    }
    let word = args
        .pos
        .iter()
        .take(2)
        .map(|x| x.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Some(crate::refusal::from_key(
        "flow.old_command",
        &[("command", &word)],
    ))
}

/// The handler the table gives the command, when the new flow serves it: a word of the new flow always,
/// a word that changed its meaning unless the old flow is on.
pub(crate) fn handler(args: &Args) -> Option<Handler> {
    match class_of(args) {
        Class::New(h) => Some(h),
        Class::Replaced(h) if !old_flow_enabled() => Some(h),
        _ => None,
    }
}

/// The usage text for the engine in hand.
pub(crate) fn help_key() -> &'static str {
    if old_flow_enabled() {
        "help.text"
    } else {
        "flow.help.text"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Args {
        Args::parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_narrow_row_stands_before_the_general_row_of_its_word() {
        assert!(matches!(
            class_of(&args(&["gate", "open"])),
            Class::Replaced(_)
        ));
        assert!(matches!(class_of(&args(&["gate", "status"])), Class::Old));
        assert!(matches!(class_of(&args(&["ledger"])), Class::Replaced(_)));
        assert!(matches!(class_of(&args(&["ledger", "check"])), Class::Old));
        assert!(matches!(class_of(&args(&["roles", "claim"])), Class::Kept));
        assert!(matches!(class_of(&args(&["roles", "token"])), Class::Old));
    }

    #[test]
    fn a_word_that_no_row_names_is_kept() {
        for w in [
            "init",
            "hook",
            "guard",
            "human-turn",
            "doctor",
            "log",
            "intent",
        ] {
            assert!(matches!(class_of(&args(&[w])), Class::Kept), "{w}");
        }
    }
}
