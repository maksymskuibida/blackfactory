//! The words of a simple command, and whether they fit a pattern of words.

use super::wrappers::resolve;

/// The index of the program word of a simple command (after assignments, keywords and wrappers).
pub fn program_index(words: &[String]) -> Option<usize> {
    resolve(words).map(|(i, _)| i)
}

pub(crate) fn git_sub(w: &[String]) -> Option<(usize, &str)> {
    let mut i = 1;
    while i < w.len() {
        match w[i].as_str() {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => i += 2,
            x if x.starts_with('-') => i += 1,
            x => return Some((i, x)),
        }
    }
    None
}

/// The words of a pattern: whitespace apart. A word is text with `*` standing for any run of characters.
pub fn pattern_words(pattern: &str) -> Vec<&str> {
    pattern.split_whitespace().collect()
}

/// Whether one word of a command fits one word of a pattern.
pub(crate) fn word_fits(pattern: &str, word: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == word;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !word.starts_with(first) || word.len() < first.len() + last.len() {
        return false;
    }
    if !word.ends_with(last) {
        return false;
    }
    let mut at = first.len();
    let end = word.len() - last.len();
    for mid in &parts[1..parts.len() - 1] {
        match word[at..end].find(mid) {
            Some(i) => at += i + mid.len(),
            None => return false,
        }
    }
    true
}

/// Whether the words of one command fit a pattern. The pattern's words are matched from the program word
/// on; a last pattern word of `*` alone fits any rest, none included.
pub fn words_fit(pattern: &str, words: &[String]) -> bool {
    command_fits(pattern, &command_words(words))
}

/// The same for words that `command_words` gave.
pub(crate) fn command_fits(pattern: &str, words: &[String]) -> bool {
    let pw = pattern_words(pattern);
    if pw.is_empty() {
        return false;
    }
    // A star at the end of the pattern takes the rest of the line.
    let open_end = pw.last().is_some_and(|w| w.ends_with('*'));
    let fixed = if pw.last() == Some(&"*") {
        pw.len() - 1
    } else {
        pw.len()
    };
    if words.len() < fixed || (!open_end && words.len() != fixed) {
        return false;
    }
    pw[..fixed].iter().zip(words).all(|(p, w)| word_fits(p, w))
}

/// The words of a simple command from its program word on, with the options of `git` that come before
/// its subcommand left out (`git -C dir push` reads as `git push`).
pub fn command_words(words: &[String]) -> Vec<String> {
    let start = program_index(words).unwrap_or(0);
    let rest = &words[start.min(words.len())..];
    let program = rest
        .first()
        .map(|w| w.rsplit('/').next().unwrap_or(w).to_string())
        .unwrap_or_default();
    // One reading of git's options for the table and the guard.
    let i = match program.as_str() {
        "git" => git_sub(rest).map_or(1, |(i, _)| i),
        _ => 1,
    };
    let mut out = vec![program];
    out.extend(rest.iter().skip(i).cloned());
    out
}
