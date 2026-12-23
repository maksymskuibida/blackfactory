//! The one table of the engine's commands: which words the engine has, which are new, and which belong to the
//! old flow, which no longer runs.
//!
//! A command word, with an optional sub-word, is in one of three classes:
//!
//! - `Kept`: the match in `cli::dispatch` serves the word.
//! - `New`: the handler in the table serves it.
//! - `Old`: the word belongs to the old flow. The engine answers it with one sentence, from `old_answer` and
//!   nowhere else.

use super::Args;
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::statecache::Cx;

/// How a command word is served.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    /// Runs as it is, through the match of `cli::dispatch`.
    Kept,
    /// A word of the new flow only.
    New(Handler),
    /// A word of the old flow.
    Old,
}

/// How a handler is called. The dispatch opens the project and makes the command's context for the two
/// forms that take one.
#[derive(Clone, Copy)]
pub(crate) enum Handler {
    /// Opens what it needs itself.
    Args(fn(&Args) -> R<()>),
    /// Opens what it needs itself, and makes its context the way it is handed.
    Opens(fn(&Args, &MakeCx) -> R<()>),
    /// The same, with contexts that start from what the last command left in the state folder.
    OpensWarm(fn(&Args, &MakeCx) -> R<()>),
    /// Takes the command's context.
    Context(fn(&Args, &mut Cx) -> R<()>),
    /// The status line's command: takes the context, and says nothing when no project opens.
    Line(fn(&Args, &mut Cx) -> R<()>),
}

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

const TABLE: &[Row] = &[
    // The new flow's own words.
    row(
        "word",
        &[],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_word)),
    ),
    row(
        "verdict",
        &[],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_verdict)),
    ),
    row(
        "decision",
        &[],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_decision)),
    ),
    row(
        "change",
        &[],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_change)),
    ),
    row(
        "verify",
        &[],
        Class::New(Handler::Context(super::verify::cmd_verify)),
    ),
    row(
        "cleanup",
        &[],
        Class::New(Handler::Opens(super::cleanup_cmd::cmd_cleanup)),
    ),
    row(
        "hooks",
        &[],
        Class::New(Handler::Opens(super::hooks_cmd::cmd_hooks)),
    ),
    // Served by the match of `cli::dispatch`, which makes its context.
    row("sync", &[], Class::Kept),
    row(
        "duty",
        &[],
        Class::New(Handler::Context(super::duty_cmd::cmd_duty)),
    ),
    row(
        "job",
        &["handback"],
        Class::New(Handler::Context(super::handback_cmd::cmd_handback)),
    ),
    row(
        "job",
        &[],
        Class::New(Handler::Opens(super::job_cmd::cmd_job)),
    ),
    row(
        "pulse",
        &[],
        Class::New(Handler::Context(super::pulse_cmd::cmd_pulse)),
    ),
    row(
        "watch",
        &[],
        Class::New(Handler::Context(super::watch_cmd::cmd_watch)),
    ),
    row(
        "rule",
        &[],
        Class::New(Handler::Opens(super::rule_cmd::cmd_rule)),
    ),
    row(
        "judge",
        &[],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_judge)),
    ),
    row(
        "harness",
        &[],
        Class::New(Handler::Args(super::harness_cmd::cmd_harness)),
    ),
    row(
        "oldrun",
        &[],
        Class::New(Handler::Opens(super::oldrun::cmd_oldrun)),
    ),
    row(
        "cloud",
        &[],
        Class::New(Handler::Args(super::cloud::cmd_cloud)),
    ),
    // Words that mean something new.
    row(
        "gate",
        &["open", "approve", "list", "show"],
        Class::New(Handler::OpensWarm(super::flow_cmd::cmd_gate)),
    ),
    row("gate", &[], Class::Old),
    row(
        "ledger",
        &[""],
        Class::New(Handler::Context(super::ledger_cmd::cmd_ledger)),
    ),
    row("ledger", &[], Class::Old),
    row("roles", &[], Class::Old),
    row("policy", &["accept"], Class::Old),
    row(
        "policy",
        &[],
        Class::New(Handler::Context(super::views_cmd::cmd_policy)),
    ),
    row(
        "progress",
        &[],
        Class::New(Handler::Line(super::views_cmd::cmd_progress)),
    ),
    row(
        "next",
        &[],
        Class::New(Handler::Context(super::views_cmd::cmd_next)),
    ),
    row(
        "waiting",
        &[],
        Class::New(Handler::Context(super::views_cmd::cmd_waiting)),
    ),
    row(
        "status",
        &[],
        Class::New(Handler::Context(super::views_cmd::cmd_status)),
    ),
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
    row("evidence", &[], Class::Old),
    row("knowledge", &[], Class::Old),
    row("rules", &[], Class::Old),
    row("ask", &[], Class::Old),
    row("answer", &[], Class::Old),
    row("questions", &[], Class::Old),
    // The panel reads the list of records; the records of the one flow are text files, so it is empty.
    row(
        "record",
        &["list"],
        Class::New(Handler::Args(super::views_cmd::cmd_record_list)),
    ),
    row("record", &[], Class::Old),
    row("id", &[], Class::Old),
    row("clean", &[], Class::Old),
    row("test-mode", &[], Class::Old),
    row("view", &[], Class::Old),
    row("render", &[], Class::Old),
    // Every other word runs as it is.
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

/// The one sentence the engine answers to a word of the old flow, or `None` when the word is served. This is
/// the only place that says it.
pub(crate) fn old_answer(args: &Args) -> Option<String> {
    if !matches!(class_of(args), Class::Old) {
        return None;
    }
    let word = args
        .pos
        .iter()
        .take(2)
        .map(|x| x.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Some(crate::strings::t("flow.old_command", &[("command", &word)]))
}

/// The handler the table gives the command, when the table serves it.
pub(crate) fn handler(args: &Args) -> Option<Handler> {
    match class_of(args) {
        Class::New(h) => Some(h),
        _ => None,
    }
}

/// The usage text for the engine in hand.
pub(crate) fn help_key() -> &'static str {
    "flow.help.text"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Args {
        Args::parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_narrow_row_stands_before_the_general_row_of_its_word() {
        assert!(matches!(class_of(&args(&["gate", "open"])), Class::New(_)));
        assert!(matches!(class_of(&args(&["gate", "status"])), Class::Old));
        assert!(matches!(class_of(&args(&["ledger"])), Class::New(_)));
        assert!(matches!(class_of(&args(&["ledger", "check"])), Class::Old));
        assert!(matches!(class_of(&args(&["roles", "token"])), Class::Old));
        assert!(matches!(class_of(&args(&["policy"])), Class::New(_)));
        assert!(matches!(class_of(&args(&["policy", "accept"])), Class::Old));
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

    /// The calls of the engine a text names: the words after each `bf `, up to the first that is no word.
    fn calls(text: &str) -> Vec<Vec<String>> {
        text.match_indices("bf ")
            .filter(|(at, _)| {
                let before = text[..*at].chars().next_back();
                !before.is_some_and(|c| c.is_alphanumeric() || "-_./".contains(c))
            })
            .map(|(at, _)| {
                text[at + 3..]
                    .split(' ')
                    .take(2)
                    .map_while(|w| {
                        let word = w.trim_end_matches(['`', '.', ',', ';', ':', ')', '\n']);
                        let plain = !word.is_empty()
                            && word.chars().all(|c| c.is_ascii_lowercase() || c == '-');
                        plain.then(|| word.to_string())
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn no_text_tells_anyone_to_run_a_command_that_is_gone() {
        let mut found = Vec::new();
        let mut seen = 0;
        for key in crate::strings::keys() {
            for call in calls(crate::strings::raw(key).unwrap_or("")) {
                seen += 1;
                if matches!(class_of(&Args::parse(&call)), Class::Old) {
                    found.push(format!("{key}: bf {}", call.join(" ")));
                }
            }
        }
        assert!(seen > 200, "the texts name the engine's commands: {seen}");
        assert!(found.is_empty(), "{found:#?}");
        // The search sees a call inside a sentence, quoted or not.
        assert_eq!(calls("Run `bf report <id>` now."), [["report"]]);
        assert_eq!(calls("see bf ledger check, then"), [["ledger", "check"]]);
        assert!(calls("a file .bf work").is_empty());
    }
}
