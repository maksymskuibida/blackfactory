//! Kinds of programs, and how their arguments are read.

/// The places of the words of a `git commit`, `git tag` or `git notes` that are the message (`-m <text>`,
/// `-am <text>`, `--message <text>`, `--message=<text>`, `-m<text>`).
pub(super) fn commit_message_words(words: &[String]) -> Vec<usize> {
    let Some(i) = crate::shell::program_index(words) else {
        return Vec::new();
    };
    if basename(&words[i]) != "git" {
        return Vec::new();
    }
    let sub = words[i + 1..]
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(|s| s.as_str());
    if !matches!(sub, Some("commit" | "tag" | "notes")) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (k, a) in words.iter().enumerate().skip(i + 1) {
        if a == "--message" || (a.starts_with('-') && !a.starts_with("--") && a.ends_with('m')) {
            out.push(k + 1);
        } else if a.starts_with("--message=") || (a.starts_with("-m") && a.len() > 2) {
            out.push(k);
        }
    }
    out
}

/// The places of the words of a command that are text and name no file: a commit message, and what a search looks for.
pub(super) fn text_words(words: &[String]) -> Vec<usize> {
    let mut out = commit_message_words(words);
    out.extend(sought_word(words));
    out
}

//
// The shell rules work on the parsed command (see `shell`): the programs, their arguments, the
// redirects and the working directory after each `cd`. They ask where a command would write, delete or
// run, each resolved to a path, and never whether a word occurs in the text. Heredoc bodies and quoted
// strings are data.

pub(super) fn basename(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

/// Programs that run code given as text: a script on standard input, after `-c` or `-e`, or a file.
pub(super) fn is_interpreter(b: &str) -> bool {
    b.starts_with("python")
        || matches!(
            b,
            "node"
                | "nodejs"
                | "deno"
                | "bun"
                | "ruby"
                | "perl"
                | "php"
                | "lua"
                | "awk"
                | "gawk"
                | "mawk"
                | "Rscript"
        )
}

pub(super) const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

/// Programs that write or delete every path they are given.
pub(super) const WRITERS: &[&str] = &[
    "rm", "tee", "chmod", "chown", "truncate", "touch", "mkdir", "rmdir", "unlink", "shred",
    "patch", "mkfifo", "mknod", "mktemp", "sponge",
];

/// The compressors write a file next to the one they are given (or replace it), unless they print to
/// standard output.
pub(super) const COMPRESSORS: &[&str] = &[
    "gzip",
    "bzip2",
    "xz",
    "zstd",
    "lzma",
    "compress",
    "gunzip",
    "bunzip2",
    "unxz",
    "unzstd",
    "uncompress",
    "lz4",
    "brotli",
];

/// The line editors and full screen editors write the files they are given.
pub(super) const EDITORS: &[&str] = &[
    "ed", "ex", "vi", "vim", "nvim", "view", "nano", "pico", "emacs", "red",
];

/// Programs whose last argument (or `-t dir`) is where they write.
pub(super) const COPIERS: &[&str] = &["cp", "ln", "install", "rsync"];

pub(super) fn is_flag(a: &str) -> bool {
    a.starts_with('-') && a.len() > 1
}

/// Is `arg` (without a value after `=`) the long option `full`, written whole or shortened to at least
/// `min` characters? Git accepts a shortened long option when it is unambiguous.
pub(super) fn long_option(arg: &str, full: &str, min: usize) -> bool {
    let name = arg.split('=').next().unwrap_or(arg);
    name.len() >= min && full.starts_with(name)
}

/// The first letter of a bundle of short options that takes a value, with the letters before it and the value when it
/// stands in the same word: `-czf/tmp/a.tgz` gives `cz`, `f` and `/tmp/a.tgz`. `None` for a bundle with no such value.
pub(super) fn attached<'a>(a: &'a str, takes: &[char]) -> Option<(&'a str, char, &'a str)> {
    let letters = a.strip_prefix('-').filter(|l| !l.starts_with('-'))?;
    let (at, letter) = letters.char_indices().find(|(_, c)| takes.contains(c))?;
    let value = &letters[at + letter.len_utf8()..];
    (!value.is_empty()).then_some((&letters[..at], letter, value))
}

/// Whether a bundle of a search's short options ends with one whose value, the pattern, is the next word (`-rne`).
pub(super) fn ends_with_a_pattern(a: &str) -> bool {
    a.len() > 2 && !a.starts_with("--") && a.starts_with('-') && a.ends_with(['e', 'f'])
}

/// The place of the word that a search looks for: it is text, whatever it names. Only in the plain form, with options
/// that take no value: elsewhere every word may be a file.
fn sought_word(words: &[String]) -> Option<usize> {
    const LONG: [&str; 9] = [
        "--include=",
        "--exclude=",
        "--exclude-dir=",
        "--color=",
        "--recursive",
        "--line-number",
        "--ignore-case",
        "--fixed-strings",
        "--files-with-matches",
    ];
    let i = crate::shell::program_index(words)?;
    let from = match basename(&words[i]) {
        "grep" | "egrep" | "fgrep" | "rg" => i + 1,
        "git" if words.get(i + 1).is_some_and(|w| w == "grep") => i + 2,
        _ => return None,
    };
    let at = (from..words.len()).find(|k| !is_flag(&words[*k]))?;
    let plain = |a: &String| match a.starts_with("--") {
        true => LONG.iter().any(|l| a.starts_with(l)),
        false => a[1..].chars().all(|c| "rRnilFEHhowsqc".contains(c)),
    };
    // A file has to follow, else the word may be one that a pipe of names was meant for.
    let text = words[from..at].iter().all(plain) && !words[at].contains(['$', '`']);
    text.then_some(at)
}

/// Whether a bundle of short options holds `letter`, before any other that takes a value.
pub(super) fn attached_or_last(a: &str, letter: char, takes: &[char]) -> bool {
    a.strip_prefix('-')
        .filter(|l| !l.starts_with('-'))
        .and_then(|l| l.chars().find(|c| takes.contains(c)))
        == Some(letter)
}
