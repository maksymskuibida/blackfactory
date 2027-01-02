//! The help of the engine. `bf help`, `bf --help` and `bf -h` print the whole usage; `bf <command> --help` and
//! `bf help <command>` print the forms of that command alone, and with a sub-command those of it. Every text is a key
//! of the strings: `flow.help.text`, and `help.of.<command>` for one command.

use super::Args;
use crate::base::forms::Wrong;
use crate::refusal::{from_key, Fail};
use crate::strings::t;

/// The help the arguments ask for. A command that has no help of its own, or that does not exist, gets the whole usage.
pub(crate) fn help_for(args: &Args) -> String {
    let words: Vec<&str> = args
        .pos
        .iter()
        .map(String::as_str)
        .filter(|w| *w != "-h")
        .collect();
    let words = match words.split_first() {
        Some((&"help", rest)) => rest,
        _ => &words[..],
    };
    let of_command = words
        .first()
        .map(|w| t(&key_of(w), &[]))
        .filter(|text| !text.is_empty());
    match of_command {
        Some(text) => forms(&text, words),
        None => t(super::table::help_key(), &[]),
    }
}

/// Whether the call asks for help and runs nothing.
pub(crate) fn asked(args: &Args) -> bool {
    args.has("help") || args.pos.iter().any(|x| x == "-h")
}

/// Whether the call asks for the help of a command that has one. Such a call is answered with it, though the bare word
/// may belong to the old flow, as `bf gate` does.
pub(crate) fn asked_of_a_command(args: &Args) -> bool {
    let word = args.pos.first().map(String::as_str).unwrap_or("");
    asked(args) && !t(&key_of(word), &[]).is_empty()
}

/// The "no" to a word that is no command, or to an option that the command does not take.
pub(crate) fn no_such(wrong: &Wrong) -> Fail {
    let quoted = |all: &[String]| {
        let all: Vec<String> = all.iter().map(|x| ["`", x, "`"].concat()).collect();
        all.join(", ")
    };
    let typed = |call: &str| ["bf", call].join(" ").trim_end().to_string();
    match wrong {
        Wrong::Word {
            given,
            nearest,
            of_the_word,
        } => {
            let all: Vec<String> = of_the_word.iter().map(|c| typed(c)).collect();
            let word = given.split(' ').next().unwrap_or("");
            let (key, near) = match (nearest, all.is_empty()) {
                (Some(near), _) => ("cli.unknown_command.near", typed(near)),
                (None, false) if !given.contains(' ') => {
                    ("cli.unknown_command.bare", String::new())
                }
                (None, false) => ("cli.unknown_command.of_word", String::new()),
                (None, true) => ("cli.unknown_command", String::new()),
            };
            let all = quoted(&all);
            let of = [
                ("command", given.as_str()),
                ("nearest", &near),
                ("all", &all),
                ("word", word),
            ];
            from_key(key, &of)
        }
        Wrong::Option { call, given, takes } => {
            let key = match takes.is_empty() {
                true => "cli.unknown_option.none",
                false => "cli.unknown_option",
            };
            let of = [
                ("command", typed(call)),
                ("option", given.clone()),
                ("takes", quoted(takes)),
            ];
            from_key(key, &of.each_ref().map(|(k, v)| (*k, v.as_str())))
        }
    }
}

/// The key of a command's help. A key takes no dash.
fn key_of(command: &str) -> String {
    ["help", "of", &command.replace('-', "_")].join(".")
}

/// The forms of a command's help that start with the words given. Each further word narrows them, up to the first that
/// is no sub-command but a name or a mistake.
fn forms(text: &str, words: &[&str]) -> String {
    let mut found: Vec<Vec<&str>> = Vec::new();
    for line in text.trim().lines() {
        match found.last_mut() {
            Some(form) if line.starts_with(' ') => form.push(line),
            _ => found.push(vec![line]),
        }
    }
    for (i, word) in words.iter().enumerate() {
        let fits = |form: &Vec<&str>| form[0].split(' ').nth(i + 1) == Some(*word);
        if !found.iter().any(fits) {
            break;
        }
        found.retain(fits);
    }
    let found: Vec<String> = found.iter().map(|form| form.join("\n")).collect();
    found.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn help(words: &[&str]) -> String {
        help_for(&Args::parse(
            &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(),
        ))
    }

    fn heads(words: &[&str]) -> Vec<String> {
        let text = help(words);
        let heads = text.lines().filter(|l| !l.starts_with(' '));
        heads.map(str::to_string).collect()
    }

    #[test]
    fn each_word_narrows_the_forms_up_to_the_first_that_is_a_name() {
        assert!(heads(&["intent", "--help"]).len() == 5);
        for asked in [
            &["intent", "new", "--help"][..],
            &["intent", "new", "billing", "--help"],
            &["intent", "new", "-h"],
            &["help", "intent", "new"],
        ] {
            let heads = heads(asked);
            assert_eq!(heads.len(), 1, "{asked:?}: {heads:?}");
            assert!(heads[0].starts_with("bf intent new NAME"), "{heads:?}");
        }
        assert_eq!(heads(&["space", "edit", "--help"]).len(), 4);
        assert_eq!(
            heads(&["space", "edit", "drop", "-h"]),
            ["bf space edit drop"]
        );
        // A word that is no sub-command narrows nothing.
        assert_eq!(heads(&["intent", "nwe", "--help"]).len(), 5);
    }

    #[test]
    fn a_call_that_names_no_command_gets_the_whole_usage() {
        let whole = t(super::super::table::help_key(), &[]);
        for asked in [&["--help"][..], &["-h"], &["help"], &["nosuch", "--help"]] {
            assert_eq!(help(asked), whole, "{asked:?}");
        }
    }

    /// Every command the whole usage names has a help of its own, whose forms are calls of that command.
    #[test]
    fn every_command_of_the_whole_usage_has_its_own_help() {
        let whole = t(super::super::table::help_key(), &[]);
        let lines = whole.lines().filter_map(|l| l.split_once(": "));
        let mut seen = 0;
        for (_, line) in lines.filter(|(group, _)| !group.contains(' ')) {
            for item in line.split(" | ") {
                let word = item.trim().split([' ', '|']).next().unwrap_or("");
                if word.starts_with('-') || matches!(word, "help" | "the") {
                    continue;
                }
                seen += 1;
                let key = key_of(word);
                let own = t(&key, &[]);
                assert!(!own.is_empty(), "{key} is missing: {item}");
            }
        }
        assert!(seen > 30, "{seen}");
        for key in crate::strings::keys().filter(|k| k.starts_with("help.of.")) {
            let start = format!(
                "bf {}",
                key.trim_start_matches("help.of.").replace('_', "-")
            );
            for line in t(key, &[]).trim().lines().filter(|l| !l.starts_with(' ')) {
                let fits = line == start || line.starts_with(&format!("{start} "));
                assert!(fits, "{key}: {line}");
            }
        }
    }
}
