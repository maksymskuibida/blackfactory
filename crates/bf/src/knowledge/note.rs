//! The parse of the code knowledge note (component C-33, requirement R-99, decision D-203): the Markdown
//! note into its seven parts and their entries, and the refusal of a note that lacks a part, an entry's
//! name or list of files, that holds two entries of one name in a part, a proposed behaviour with no
//! `Pinned by:` line or a coverage entry that does not name its one path with one `Read:` word.

use crate::refusal::{from_key, R};

/// The seven parts of a note, in their order: each is a `## ` heading of the note.
pub const PARTS: [&str; 7] = [
    "Purpose and users",
    "Main parts and flows",
    "Build test and run",
    "Conventions",
    "Traps",
    "Proposed behaviours",
    "Coverage",
];
/// The index in `PARTS` of the part of proposed behaviours.
pub const PROPOSED: usize = 5;
/// The index in `PARTS` of the part of coverage.
pub const COVERAGE: usize = 6;
/// The words of a coverage entry's `Read:` line.
pub const READ_WORDS: [&str; 3] = ["deeply", "skimmed", "left out"];

const FILES: &str = "Files:";
const PINNED: &str = "Pinned by:";
const READ: &str = "Read:";

/// One entry of a part: its name, the paths it was read from and the lines of its own kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub files: Vec<String>,
    /// The words after `Pinned by:` of a proposed behaviour.
    pub pinned_by: Option<String>,
    /// The word after `Read:` of a coverage entry.
    pub read: Option<String>,
    /// The entry's lines from its heading on, without the blank lines at the end: what a rescan
    /// compares byte for byte.
    pub text: String,
}

/// One part of a note with its entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: &'static str,
    pub entries: Vec<Entry>,
}

/// A note parsed: its seven parts, in the order of `PARTS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub parts: Vec<Part>,
}

impl Note {
    /// The entries on any of the given files, as part name and entry. An entry is on a file when one of
    /// its paths is that file, or lies under that file when it is a folder, or holds it when the entry
    /// names a folder (D-204).
    pub fn entries_on(&self, files: &[String]) -> Vec<(&'static str, &Entry)> {
        let mut out = Vec::new();
        for part in &self.parts {
            for e in &part.entries {
                if e.files.iter().any(|p| files.iter().any(|f| covers(p, f))) {
                    out.push((part.name, e));
                }
            }
        }
        out
    }
}

/// Whether two paths are the same, or one is a folder that holds the other.
fn covers(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches('/'), b.trim_end_matches('/'));
    a == b || under(a, b) || under(b, a)
}

fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// An entry as the lines gave it, before any check.
struct Raw {
    name: String,
    files: Vec<String>,
    files_lines: usize,
    pinned: Vec<String>,
    reads: Vec<String>,
    text: String,
}

/// The parts the lines of a note gave: for each part of `PARTS` how many headings it had and its entries.
struct Scanned {
    headings: [usize; 7],
    entries: [Vec<Raw>; 7],
}

/// The part a `## ` heading names, matched without regard to case.
fn part_of(heading: &str) -> Option<usize> {
    let h = heading.trim();
    PARTS.iter().position(|p| p.eq_ignore_ascii_case(h))
}

/// The paths a `Files:` line lists, each in backticks.
fn paths_of(rest: &str) -> Vec<String> {
    rest.split('`')
        .skip(1)
        .step_by(2)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn scan(text: &str) -> Scanned {
    let mut s = Scanned {
        headings: [0; 7],
        entries: Default::default(),
    };
    let mut part: Option<usize> = None;
    let mut fenced = false;
    // The byte range of the entry being read, from its heading on.
    let mut open: Option<usize> = None;
    let mut at = 0usize;
    let close = |s: &mut Scanned, part: Option<usize>, open: &mut Option<usize>, end| {
        if let (Some(p), Some(start)) = (part, open.take()) {
            if let Some(r) = s.entries[p].last_mut() {
                r.text = text[start..end].trim_end().to_string();
            }
        }
    };
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let bare = line.trim_end_matches(['\n', '\r']);
        let t = bare.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced {
            if let Some(h) = bare.strip_prefix("## ") {
                close(&mut s, part, &mut open, start);
                part = part_of(h);
                if let Some(p) = part {
                    s.headings[p] += 1;
                }
                continue;
            }
            let entry_heading = bare
                .strip_prefix("###")
                .filter(|rest| !rest.starts_with('#'));
            if let Some(h) = entry_heading {
                close(&mut s, part, &mut open, start);
                if let Some(p) = part {
                    s.entries[p].push(Raw {
                        name: h.trim().to_string(),
                        files: Vec::new(),
                        files_lines: 0,
                        pinned: Vec::new(),
                        reads: Vec::new(),
                        text: String::new(),
                    });
                    open = Some(start);
                }
                continue;
            }
            if let (Some(p), Some(_)) = (part, open) {
                let raw = s.entries[p].last_mut().expect("an open entry");
                if let Some(rest) = bare.strip_prefix(FILES) {
                    raw.files_lines += 1;
                    raw.files.extend(paths_of(rest));
                } else if let Some(rest) = bare.strip_prefix(PINNED) {
                    raw.pinned.push(rest.trim().to_string());
                } else if let Some(rest) = bare.strip_prefix(READ) {
                    raw.reads.push(rest.trim().to_string());
                }
            }
        }
    }
    close(&mut s, part, &mut open, text.len());
    s
}

/// The note read without any refusal: the entries as far as the text gives them. A note taken by the
/// engine always parses; a file changed by hand may not, and what it holds still reads as far as it goes.
pub fn read(text: &str) -> Note {
    let s = scan(text);
    let parts = s
        .entries
        .into_iter()
        .enumerate()
        .map(|(i, raws)| Part {
            name: PARTS[i],
            entries: raws.into_iter().map(entry_of).collect(),
        })
        .collect();
    Note { parts }
}

fn entry_of(r: Raw) -> Entry {
    Entry {
        name: r.name,
        files: r.files,
        pinned_by: r.pinned.into_iter().next(),
        read: r.reads.into_iter().next(),
        text: r.text,
    }
}

/// The note parsed with every check of R-99: the first fault is refused with the four-part refusal that
/// names the repository, the part and the entry.
pub fn parse(repo: &str, text: &str) -> R<Note> {
    let s = scan(text);
    for (i, part) in PARTS.iter().enumerate() {
        match s.headings[i] {
            0 => {
                return Err(from_key(
                    "knowledge.note.part",
                    &[("repo", repo), ("part", part)],
                ))
            }
            1 => {}
            _ => {
                return Err(from_key(
                    "knowledge.note.part_twice",
                    &[("repo", repo), ("part", part)],
                ))
            }
        }
    }
    for (i, raws) in s.entries.iter().enumerate() {
        let part = PARTS[i];
        let mut seen: Vec<&str> = Vec::new();
        for (n, r) in raws.iter().enumerate() {
            if r.name.is_empty() {
                return Err(from_key(
                    "knowledge.note.name",
                    &[
                        ("repo", repo),
                        ("part", part),
                        ("position", &(n + 1).to_string()),
                    ],
                ));
            }
            let at = [("repo", repo), ("part", part), ("entry", r.name.as_str())];
            if seen.contains(&r.name.as_str()) {
                return Err(from_key("knowledge.note.twice", &at));
            }
            seen.push(&r.name);
            if r.files.is_empty() {
                return Err(from_key("knowledge.note.files", &at));
            }
            if i == PROPOSED && r.pinned.first().is_none_or(|w| w.is_empty()) {
                return Err(from_key("knowledge.note.pinned", &at));
            }
            if i == COVERAGE {
                if r.files.len() != 1 {
                    return Err(from_key(
                        "knowledge.note.paths",
                        &[
                            ("repo", repo),
                            ("part", part),
                            ("entry", r.name.as_str()),
                            ("count", &r.files.len().to_string()),
                        ],
                    ));
                }
                if let [word] = r.reads.as_slice() {
                    if !READ_WORDS.contains(&word.as_str()) {
                        return Err(from_key(
                            "knowledge.note.read_word",
                            &[
                                ("repo", repo),
                                ("part", part),
                                ("entry", r.name.as_str()),
                                ("word", word.as_str()),
                            ],
                        ));
                    }
                } else {
                    return Err(from_key(
                        "knowledge.note.read",
                        &[
                            ("repo", repo),
                            ("part", part),
                            ("entry", r.name.as_str()),
                            ("count", &r.reads.len().to_string()),
                        ],
                    ));
                }
            }
        }
    }
    Ok(read(text))
}
