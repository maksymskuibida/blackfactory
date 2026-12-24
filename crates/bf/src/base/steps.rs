//! Plain facts about the commands that the parts below the command line need as well.

/// The steps that must take the whole check, `load_whole`, whatever a cache holds (D-229): each calls it
/// and reads its receipts from their files.
pub const WHOLE_CHECK_STEPS: &[&str] = &[
    "bf log --verify",
    "bf doctor",
    "bf gate approve",
    "bf log rotate",
];

/// Whether the words of a command (its positional words, with `--verify` for the log check) begin with
/// the words of one of the steps of `WHOLE_CHECK_STEPS` (the entry's words after the program name): a
/// word the command ignores after them (`bf doctor x`) leaves it the step.
pub fn is_whole_check_step(words: &[&str]) -> bool {
    WHOLE_CHECK_STEPS.iter().any(|step| {
        let own: Vec<&str> = step.split(' ').skip(1).collect();
        words.len() >= own.len() && words[..own.len()] == own[..]
    })
}
