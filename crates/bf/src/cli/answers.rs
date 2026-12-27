//! What the engine answers to each of its questions about a command, for every command word with every sub-word and
//! every flag that decides something: written down in `tests/command_answers.txt`, so that a change to the table of the
//! commands shows which commands it changes, and how.

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::base::commands::{
        answers_for_no_intent, empties_the_spool, goes_on_beside_an_old_run, is_heard, is_work,
        needs_no_intent, needs_the_state, readies_the_state, reads_an_intents_log, row_for,
        session_from, shows_a_run, takes_a_token, PassKind,
    };

    /// Every command word, the words that are none, and the help and the version by their flags.
    const WORDS: &[&str] = &[
        "",
        "-h",
        "nosuch",
        "absent",
        "amend",
        "answer",
        "ask",
        "audit",
        "brief",
        "change",
        "checkpoint",
        "checks",
        "clean",
        "cleanup",
        "cloud",
        "cost",
        "decision",
        "doctor",
        "duty",
        "evidence",
        "gate",
        "glossary",
        "guard",
        "hand-in",
        "harness",
        "head",
        "help",
        "hook",
        "hooks",
        "human-turn",
        "id",
        "init",
        "intent",
        "job",
        "judge",
        "knowledge",
        "ledger",
        "legal",
        "log",
        "map",
        "mockup",
        "next",
        "oldrun",
        "page",
        "plan",
        "policy",
        "preset",
        "progress",
        "pulse",
        "questions",
        "record",
        "render",
        "repair",
        "repo",
        "report",
        "review",
        "roles",
        "rule",
        "rules",
        "run",
        "scan",
        "space",
        "status",
        "stuck",
        "sync",
        "test-mode",
        "uiux",
        "unit",
        "verdict",
        "verify",
        "version",
        "view",
        "waiting",
        "watch",
        "word",
    ];

    /// Every sub-word that some question of some command turns on, and one that is none.
    const SUBS: &[&str] = &[
        "nosuch",
        "abandon",
        "accept",
        "add",
        "approve",
        "archive",
        "aside",
        "ask",
        "clear",
        "done",
        "drop",
        "edit",
        "give",
        "handback",
        "list",
        "mode",
        "new",
        "off",
        "on",
        "open",
        "outside-ask",
        "propose",
        "prove",
        "read",
        "record",
        "redone",
        "remove",
        "rotate",
        "run",
        "set",
        "setter",
        "show",
        "start",
        "status",
        "stays",
        "sync",
        "unarchive",
        "use",
    ];

    /// Third words that a question turns on.
    const THIRD: &[&str] = &["accept", "strict"];

    /// Flags that a question turns on.
    const FLAGS: &[&str] = &[
        "--json",
        "--help",
        "--version",
        "--verify",
        "--verify --all",
        "--whole",
        "--gate g",
        "--level intent",
        "--level space",
        "--token t",
    ];

    fn args(line: &str) -> Args {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        match line {
            "" => Args::parse(&[]),
            _ => Args::parse(&words),
        }
    }

    /// The answers for one command line, each a word. A question whose answer is the common one says nothing.
    fn answers(args: &Args) -> Vec<String> {
        let words: Vec<&str> = args.pos.iter().map(|w| w.as_str()).collect();
        let mut said: Vec<String> = Vec::new();
        let mut say = |yes: bool, what: &str| {
            if yes {
                said.push(what.to_string());
            }
        };
        say(row_for(args).is_gone, "gone");
        match session_from(args) {
            Session::Own => {}
            from => say(true, &format!("session-{from:?}").to_lowercase()),
        }
        say(!is_heard(args), "not-heard");
        say(!readies_the_state(args), "state-as-it-is");
        say(!needs_the_state(args), "no-state-needed");
        say(!empties_the_spool(args), "spool-stays");
        say(whole_check_gate_applies(args), "whole-check-first");
        say(events::is_whole_check_step(&words), "whole-check-step");
        say(needs_no_intent(args), "needs-no-intent");
        say(reads_an_intents_log(args), "reads-an-intents-log");
        say(answers_for_no_intent(args), "answers-for-no-intent");
        say(takes_a_token(args), "takes-a-token");
        say(is_work(args), "work");
        say(shows_a_run(args), "shows-a-run");
        say(goes_on_beside_an_old_run(args), "beside-an-old-run");
        if let Some(act) = crate::reader::sealed_act(&words) {
            // The act is named by its first two words.
            assert_eq!(act, words[..words.len().min(2)].join(" "));
            say(true, "sealed");
        }
        if let Some((command, pass)) = crate::context::caller::pass_for(args) {
            let kind = match pass {
                PassKind::No | PassKind::Tool => "",
                PassKind::Needed => "needed",
                PassKind::NeededInALine => "needed in-a-line",
                PassKind::ToolOfItsLine => "serves-its-line",
                PassKind::List => "list",
            };
            say(true, &format!("caller({command}: {kind})"));
        }
        said
    }

    /// What a further word or flag changes in the answers of a line.
    fn change(line: &str, more: &str) -> String {
        let plain = answers(&args(line));
        let further = answers(&args([line, more].join(" ").trim()));
        let less = plain.iter().filter(|a| !further.contains(a));
        let less = less.map(|a| format!("no {a}"));
        let new = further.iter().filter(|a| !plain.contains(a)).cloned();
        less.chain(new).collect::<Vec<_>>().join(", ")
    }

    /// The lines for one command line that say something else than those for the line `like`.
    fn lines_of(line: &str, like: Option<&str>) -> Vec<String> {
        let mut lines = Vec::new();
        let of = |line: &str| answers(&args(line)).join(", ");
        if like.is_none_or(|like| of(like) != of(line)) {
            lines.push(format!("{line}: {}", of(line)));
        }
        let flags = FLAGS
            .iter()
            .filter(|f| like.is_none_or(|like| change(like, f) != change(line, f)));
        // A bare word has no third word to compare with.
        let like = like.filter(|like| like.contains(' '));
        let third = THIRD.iter().filter(|w| {
            let of_like = like.map_or(String::new(), |like| change(like, w));
            line.contains(' ') && change(line, w) != of_like
        });
        let further = flags.chain(third);
        lines.extend(further.map(|more| format!("    {line} {more}: {}", change(line, more))));
        lines
    }

    /// The answers for a word that is no command, with what each flag changes in them. Then those of each command word,
    /// and of each of its sub-words, first of one that is none. A line whose answers are those of the line it is compared
    /// with is left out, but each command word has one.
    fn all_answers() -> String {
        let mut lines = lines_of("nosuch", None);
        for word in WORDS.iter().filter(|w| **w != "nosuch") {
            let own = lines_of(word, Some("nosuch"));
            if !own.iter().any(|l| l.starts_with(&format!("{word}:"))) {
                lines.push(format!("{word}: as nosuch"));
            }
            lines.extend(own);
            if word.is_empty() {
                continue;
            }
            let none = [*word, "nosuch"].join(" ");
            lines.extend(lines_of(&none, Some(word)));
            for sub in SUBS.iter().filter(|s| **s != "nosuch") {
                lines.extend(lines_of(&[*word, *sub].join(" "), Some(&none)));
            }
        }
        let trimmed = lines.iter().map(|l| l.trim_end());
        trimmed.collect::<Vec<_>>().join("\n") + "\n"
    }

    #[test]
    fn every_question_about_a_command_is_answered_as_it_is_written_down() {
        let written = include_str!("../../tests/command_answers.txt");
        let now = all_answers();
        if now == written {
            return;
        }
        let of = |text: &str| text.lines().map(String::from).collect::<Vec<_>>();
        let (was, is) = (of(written), of(&now));
        let gone = was
            .iter()
            .filter(|l| !is.contains(l))
            .map(|l| format!("- {l}"));
        let new = is
            .iter()
            .filter(|l| !was.contains(l))
            .map(|l| format!("+ {l}"));
        let all: Vec<String> = gone.chain(new).collect();
        panic!(
            "tests/command_answers.txt says otherwise:\n{}",
            all.join("\n")
        );
    }
}
