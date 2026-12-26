//! Commands that hand a text to a shell: what the text does stands in no file, and a reader sees one long word.

use super::feeds::handed_lines;
use super::find::exec_commands;
use super::wrappers::{resolve, shell_command_string};
use super::{basename, SHELLS};

/// Whether a command gives a shell a text to run, whatever the text holds: `sh -c TEXT`, `env -S TEXT`, `eval TEXT`,
/// also behind `env`, `timeout`, `nice`, `xargs` and the like.
pub fn runs_a_text(words: &[String]) -> bool {
    if !handed_lines(words).is_empty() {
        return true;
    }
    let Some((i, _)) = resolve(words) else {
        return false;
    };
    match basename(&words[i]) {
        "eval" => true,
        "find" => exec_commands(&words[i + 1..])
            .iter()
            .any(|inner| runs_a_text(inner)),
        program => SHELLS.contains(&program) && shell_command_string(words, i).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(line: &str) -> bool {
        let words: Vec<String> = line.split('|').map(str::to_string).collect();
        runs_a_text(&words)
    }

    #[test]
    fn a_shell_with_a_text_is_found_behind_the_programs_that_run_others() {
        for line in [
            "sh|-c|true",
            "/bin/bash|-ec|a; b",
            "bash|--norc|-c|true",
            "env|A=1|sh|-c|true",
            "env|-S|sh x.sh",
            "timeout|5|nice|-n|3|zsh|-c|true",
            "xargs|-n|1|sh|-c|true",
            "find|.|-exec|sh|-c|true|;",
            "eval|true",
        ] {
            assert!(asks(line), "{line}");
        }
        for line in [
            "sh|check.sh",
            "bash|-e|./check.sh|-c",
            "cargo|test|-c",
            "env|A=1|cargo|test",
            "./check.sh",
            "grep|-c|sh",
        ] {
            assert!(!asks(line), "{line}");
        }
    }
}
