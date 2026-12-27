//! The messages of a session as its transcript has them, and which of them the human typed.

use super::{as_command, own_words, Ask, Origin, Row, Transcripts, MAY_NOT_BE_TYPED, SOURCE};
use crate::util;
use crate::words::done::{holds_a_press, sent_in};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One message of the transcript.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    /// When it was sent, as the row says it, or empty.
    pub at: String,
    /// The forms in which the prompt hook can have been given it, with every white space as one space.
    pub forms: Vec<String>,
    /// The words, when the human typed them and they are no command.
    pub typed: Option<String>,
    /// Something stands beside a press of Done, or two presses are in one row. Then nothing says which words are the app's, so
    /// the row is shown whole.
    pub is_mixed: bool,
}

impl Said {
    pub fn second(&self) -> Option<u64> {
        util::secs_of(&self.at)
    }
}

/// What the app writes in the place of a message when the human stops Claude. It goes on in one way or another to a `]`.
const STOPPED: &str = "[Request interrupted by user";

/// The elements in which the app puts what is not the human's words: its own notes, the parts of a slash command, a command for
/// the shell, the output of a command, and what is open in an editor.
const OF_THE_APP: &[&str] = &[
    "system-reminder",
    "command-name",
    "command-message",
    "command-args",
    "bash-input",
    "bash-stdout",
    "bash-stderr",
    "local-command-stdout",
    "local-command-stderr",
    "local-command-caveat",
    "ide_opened_file",
    "ide_selection",
    "ide_diagnostics",
];

/// The words with every white space as one space: the hook and the transcript can have other line ends.
pub(crate) fn plain(text: &str) -> String {
    own_words(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The messages of a session in their order, whoever sent them. `None` when it has no transcript, or one that cannot be read
/// to its end.
pub(crate) fn all(of: &Transcripts, session: &str) -> Option<Vec<Said>> {
    let mut files = of.files(session);
    files.retain(|f| f.exists());
    if files.is_empty() || !files.iter().all(|f| ends_whole(f).unwrap_or(false)) {
        return None;
    }
    let mut out: Vec<Said> = Vec::new();
    let kinds = [Ask::OfAnyPrompt, Ask::WithATool];
    let mut rows: Vec<(String, Row)> = kinds
        .into_iter()
        .flat_map(|ask| with_times(of.rows(&files, ask)))
        .collect();
    rows.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (_, row) in rows {
        let is_of_another = !row.session.is_empty() && row.session != session;
        // What the app adds beside a message can have its words, and is none.
        let is_beside = row.is_meta && row.says().is_none();
        if row.is_aside || is_beside || row.texts.is_empty() || is_of_another {
            continue;
        }
        let one = said(&row);
        // One session can have the same row in the transcripts of two folders.
        if one.at.is_empty() || !out.contains(&one) {
            out.push(one);
        }
    }
    Some(out)
}

/// The rows, each with its time. One without a time has that of the row before it, so that it is not taken for the oldest.
fn with_times(rows: Vec<Row>) -> Vec<(String, Row)> {
    let mut last = String::new();
    let timed = rows.into_iter().map(|row| {
        if !row.at.is_empty() {
            last = row.at.clone();
        }
        (last.clone(), row)
    });
    timed.collect()
}

/// Whether the last line of a transcript is whole. Claude Code may be writing it.
fn ends_whole(file: &Path) -> std::io::Result<bool> {
    let mut open = File::open(file)?;
    let length = open.metadata()?.len();
    let mut size = 64 * 1024;
    loop {
        let from = length.saturating_sub(size);
        open.seek(SeekFrom::Start(from))?;
        let mut end = Vec::new();
        open.by_ref().take(length - from).read_to_end(&mut end)?;
        let line = match end.iter().rposition(|b| *b == b'\n') {
            Some(at) => &end[at + 1..],
            None if from == 0 => &end[..],
            None => {
                size *= 8;
                continue;
            }
        };
        let is_blank = line.trim_ascii().is_empty();
        return Ok(is_blank || serde_json::from_slice::<serde_json::Value>(line).is_ok());
    }
}

fn said(row: &Row) -> Said {
    // A slash command stands in the row as its parts, and maybe as the line that the human typed for them too.
    let commands: Vec<String> = row.texts.iter().filter_map(|x| as_command(x)).collect();
    let mut blocks = commands.clone();
    let others = row.texts.iter().filter(|x| !commands.contains(x));
    blocks.extend(others.map(|x| without_the_apps(x).to_string()));
    blocks.retain(|x| !x.trim().is_empty());
    let whole = row.texts.join("\n");
    // Nobody but the human puts a note of the app around everything in a row that names the human.
    let words = match blocks.is_empty() && whole.trim_start().starts_with("<system-reminder>") {
        true => whole.clone(),
        false => blocks.join("\n"),
    };
    // A block is no form of the whole: a record of one says nothing of the others.
    let mut forms = vec![plain(&whole), plain(&words)];
    forms.retain(|x| !x.is_empty());
    let words = words.trim();
    let is_press = holds_a_press(words);
    // Of a press of Done with nothing beside it only the answers are the human's.
    let sent = sent_in(words).filter(|sent| sent.new_lines.is_empty());
    let is_mixed = is_press && sent.is_none();
    let is_typed = !is_of_the_app(words) && is_of_the_human(row, is_press);
    let typed = || sent.map_or_else(|| words.to_string(), |sent| sent.answers);
    Said {
        at: row.at.clone(),
        forms,
        typed: is_typed.then(typed),
        is_mixed,
    }
}

/// Whether the row names the human as the sender. The source of the prompt does not count here: a row can have the human's kind
/// and a source of the app, and then no word of it decides anything, but it is shown. A press of Done has the mark of a comment.
fn is_of_the_human(row: &Row, is_press: bool) -> bool {
    let mut row = row.clone();
    row.marks
        .retain(|(field, _)| *field != SOURCE && !(is_press && *field == MAY_NOT_BE_TYPED));
    row.says() == Some(Origin::Human)
}

/// A text without the elements of the app in front of it.
fn without_the_apps(text: &str) -> &str {
    let mut rest = text.trim();
    let after = |rest: &'_ str| {
        OF_THE_APP.iter().find_map(|tag| {
            let inside = rest.strip_prefix(&format!("<{tag}>"))?;
            let end = format!("</{tag}>");
            Some(rest.len() - inside.len() + inside.find(&end)? + end.len())
        })
    };
    while let Some(at) = after(rest) {
        rest = rest[at..].trim_start();
    }
    rest
}

/// Whether nothing here is words of the human: nothing at all, the mark of a stopped turn alone, or a command with no words
/// behind its name. Claude Code runs many commands without the prompt hook.
fn is_of_the_app(words: &str) -> bool {
    let is_stop = words
        .strip_prefix(STOPPED)
        .and_then(|x| x.split_once(']'))
        .is_some_and(|(_, rest)| rest.trim().is_empty());
    let is_command = words
        .strip_prefix('/')
        .is_some_and(|name| !name.contains(|c: char| c == '/' || c.is_whitespace()));
    words.is_empty() || is_stop || is_command
}
