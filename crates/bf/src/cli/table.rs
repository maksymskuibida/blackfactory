//! The handler of every command word the engine serves. What the engine needs to know of a command before it runs is
//! in the one table of the commands, `base/commands.rs`: a word is in both, and a word of the old flow in that one
//! alone. The engine answers such a word with one sentence, from `old_answer` and nowhere else.

use super::{
    absent, audit, check_cmd, cleanup_cmd, cloud, doctor, duty_cmd, flow_cmd, glossary_cmd, group,
    guard, handback_cmd, harness_cmd, head, hook, hooks_cmd, human_turn, init, intent, job_cmd,
    ledger_cmd, log, page, pulse_cmd, repo, rule_cmd, space, sync_cmd, verify, views_cmd,
    watch_cmd, Args,
};
use crate::base::commands;
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::statecache::Cx;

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
    /// Works on the workspace, whatever intent is in hand.
    Workspace(fn(&Args, &mut Cx) -> R<()>),
    /// Answers a hook of the harness, with both ways to make a context.
    Hook(fn(&Args, &MakeCx, &MakeCx) -> R<()>),
    /// The status line's command: takes the context, and says nothing when no project opens.
    Line(fn(&Args, &mut Cx) -> R<()>),
}

/// One row: the word, the sub-words it holds as in the table of the commands, and the handler. The first row that
/// fits is the one that counts.
struct Row {
    word: &'static str,
    subs: &'static [&'static str],
    handler: Handler,
}

const fn row(word: &'static str, subs: &'static [&'static str], handler: Handler) -> Row {
    Row {
        word,
        subs,
        handler,
    }
}

use Handler::*;

const TABLE: &[Row] = &[
    row("", &[], Args(cmd_help)),
    row("help", &[], Args(cmd_help)),
    row("version", &[], Args(cmd_version)),
    row("word", &[], OpensWarm(flow_cmd::cmd_word)),
    row("verdict", &[], OpensWarm(flow_cmd::cmd_verdict)),
    row("decision", &[], OpensWarm(flow_cmd::cmd_decision)),
    row("change", &[], OpensWarm(flow_cmd::cmd_change)),
    row("judge", &[], OpensWarm(flow_cmd::cmd_judge)),
    row("gate", &[], OpensWarm(flow_cmd::cmd_gate)),
    row("verify", &[], Context(verify::cmd_verify)),
    row("cleanup", &[], Opens(cleanup_cmd::cmd_cleanup)),
    row("hooks", &[], Opens(hooks_cmd::cmd_hooks)),
    row("duty", &[], Context(duty_cmd::cmd_duty)),
    row("check", &[], Context(check_cmd::cmd_check)),
    row("job", &["handback"], Context(handback_cmd::cmd_handback)),
    row("job", &[], Opens(job_cmd::cmd_job)),
    row("pulse", &[], Context(pulse_cmd::cmd_pulse)),
    row("watch", &[], Context(watch_cmd::cmd_watch)),
    row("rule", &[], Opens(rule_cmd::cmd_rule)),
    row("harness", &[], Args(harness_cmd::cmd_harness)),
    row("cloud", &[], Args(cloud::cmd_cloud)),
    row("ledger", &[], Context(ledger_cmd::cmd_ledger)),
    row("glossary", &[], Context(glossary_cmd::cmd_glossary)),
    row("policy", &[], Context(views_cmd::cmd_policy)),
    row("progress", &[], Line(views_cmd::cmd_progress)),
    row("next", &[], Context(views_cmd::cmd_next)),
    row("waiting", &[], Context(views_cmd::cmd_waiting)),
    row("status", &[], Context(views_cmd::cmd_status)),
    row("record", &[], Args(views_cmd::cmd_record_list)),
    row("guard", &[], Opens(guard::cmd_guard)),
    row("human-turn", &[], Opens(human_turn::cmd_human_turn)),
    row("hook", &[], Hook(hook::cmd_hook)),
    row("init", &[], Args(init::cmd_init)),
    row("sync", &[], Workspace(sync_cmd::cmd_sync)),
    row("scan", &[], Opens(group::cmd_scan)),
    row("log", &[], Opens(log::cmd_log)),
    row("repo", &[], Opens(repo::cmd_repo)),
    row("page", &[], Opens(page::cmd_page)),
    row("head", &[], Opens(head::cmd_head)),
    row("absent", &[], Opens(absent::cmd_absent)),
    row("doctor", &[], Opens(doctor::cmd_doctor)),
    row("intent", &[], Opens(intent::cmd_intent)),
    row("space", &[], Opens(space::cmd_space)),
    row("audit", &[], Opens(audit::cmd_audit)),
];

fn cmd_help(args: &Args) -> R<()> {
    println!("{}", super::help::help_for(args));
    Ok(())
}

fn cmd_version(args: &Args) -> R<()> {
    super::print_version(args);
    Ok(())
}

/// The one sentence the engine answers to a word of the old flow, or `None` when the word is served. This is
/// the only place that says it.
pub(crate) fn old_answer(args: &Args) -> Option<String> {
    if !commands::row_for(args).is_gone {
        return None;
    }
    let words = commands::words(args);
    let word = words[..words.len().min(2)].join(" ");
    Some(crate::strings::t("flow.old_command", &[("command", &word)]))
}

/// The handler of the command, when the engine has the word.
pub(crate) fn handler(args: &Args) -> Option<Handler> {
    if commands::row_for(args).is_gone {
        return None;
    }
    let words = commands::words(args);
    commands::first_fit(TABLE, |r| (r.word, r.subs), &words).map(|r| r.handler)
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

    fn is_gone(words: &[&str]) -> bool {
        commands::row_of(words).is_gone
    }

    #[test]
    fn a_narrow_row_stands_before_the_general_row_of_its_word() {
        assert!(!is_gone(&["gate", "open"]));
        assert!(is_gone(&["gate", "status"]));
        assert!(!is_gone(&["ledger"]));
        assert!(is_gone(&["ledger", "check"]));
        assert!(is_gone(&["roles", "token"]));
        assert!(!is_gone(&["policy"]));
        assert!(is_gone(&["policy", "accept"]));
        // A mistyped word behind one that is served is no word of the old flow.
        assert!(!is_gone(&["gate", "opne"]) && !is_gone(&["ledger", "chekc"]));
    }

    /// The sub-words of a row, and for the general row of a word one that no other row holds.
    fn subs_of(row: &commands::Row) -> &[&'static str] {
        match row.subs {
            [] => &["any other"],
            subs => subs,
        }
    }

    #[test]
    fn every_served_row_has_a_handler_and_every_handler_a_served_row() {
        for row in commands::ROWS {
            let subs = subs_of(row);
            for sub in subs {
                let has = handler(&args(&[row.word, sub])).is_some();
                assert_eq!(has, !row.is_gone, "{} {sub}", row.word);
            }
        }
        for of in TABLE {
            let mut rows = commands::ROWS.iter().filter(|r| !r.is_gone);
            let subs = of.subs;
            let served = rows.any(|r| r.word == of.word && subs.iter().all(|s| r.subs.contains(s)));
            assert!(served, "{} {subs:?}", of.word);
        }
        assert!(handler(&args(&["nosuch"])).is_none());
    }

    /// A row that stands behind a more general one of its word, or that says a sub-word again, is never reached.
    #[test]
    fn every_row_is_reached() {
        for (i, row) in commands::ROWS.iter().enumerate() {
            let subs = subs_of(row);
            for sub in subs {
                let first = commands::row_of(&[row.word, sub]);
                assert!(
                    std::ptr::eq(first, &commands::ROWS[i]),
                    "{} {sub}",
                    row.word
                );
            }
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
                if commands::row_for(&Args::parse(&call)).is_gone {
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
