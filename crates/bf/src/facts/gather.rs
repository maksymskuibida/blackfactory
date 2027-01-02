//! The one place that gathers what the deciding function needs: the events of the intent in order, the
//! promises as the records say now, the content as it is now and the judge mode. Every command of the flow
//! calls [`gather`], builds the [`Input`] from the result and asks the function. No command reads the log or
//! the records on its own, so no two commands can disagree about what the facts are.
//!
//! This module reads files and calls git for the content. It decides nothing.

use crate::events::Item;
use crate::facts::{content, product};
use crate::flow::decide::{decide, Content, Ev, Input, JudgeMode, Standing};
use crate::flow::fingerprint::Promise;
use crate::flow::page::{self, Fault, Page, ParseError};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::state::flow::{decode_with, Decoded};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// What a command needs besides the events and the records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    /// Read the content of the code repositories now (git calls). Only the final gate and the verification
    /// use it.
    pub content: bool,
}

/// The facts of one moment of an intent.
#[derive(Clone, Debug)]
pub struct Gathered {
    /// The log read and decoded: the events for the function, and the words that go with them.
    pub log: Decoded,
    /// The records as parsed, in the order of their names.
    pub pages: Vec<Page>,
    /// The records as text: (name, text), in the same order.
    pub records: Vec<(String, String)>,
    /// The promises of the records now, in the order of the records.
    pub promises: Vec<Promise>,
    pub content: Content,
    /// The mode the intent started in.
    pub mode: JudgeMode,
}

impl Gathered {
    /// The input of the deciding function. It borrows from this value, so the answer is about these facts.
    pub fn input(&self) -> Input<'_> {
        Input {
            events: &self.log.events,
            promises: &self.promises,
            content: &self.content,
            mode: self.mode,
        }
    }

    /// The number of the verification that counts, and the content it was recorded for.
    pub fn verified(&self, s: &Standing) -> Option<(u64, &Content)> {
        let n = s.verification.as_ref()?.n;
        self.log.events.iter().rev().find_map(|e| match e {
            Ev::VerifyRecorded { n: m, content, .. } if *m == n => Some((n, content)),
            _ => None,
        })
    }
}

/// The folder the engine writes page data to for the intent in hand.
pub fn data_dir(p: &Project) -> PathBuf {
    p.layout.intent_git().join("data")
}

/// The sentence that names the folder of the records, so a session in another checkout edits the right copy.
pub fn records_line(dir: &Path) -> String {
    t(
        "flowcmd.records.folder",
        &[("dir", &dir.display().to_string())],
    )
}

/// The "no" to a folder of the records that does not read.
fn folder_unread(dir: &Path, why: &std::io::Error) -> Fail {
    from_key(
        "flowcmd.records.folder_unread",
        &[
            ("dir", &dir.display().to_string()),
            ("why", &why.to_string()),
        ],
    )
}

/// The record files of a folder, at any depth, sorted by their path: every `.md` file whose name does
/// not start with a dot. The records folder may be missing: then there are none. A folder that is there and does
/// not read is an error, or the promises in it would pass for removed ones.
pub(crate) fn record_files(dir: &Path) -> R<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = match fs::read_dir(&d) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound && d == dir => continue,
            Err(e) => return Err(folder_unread(&d, &e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| folder_unread(&d, &e))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            // A link to nothing is no folder. Anything else that cannot be looked at may be one that holds promises.
            let is_dir = match fs::metadata(&path) {
                Ok(m) => m.is_dir(),
                Err(e) if e.kind() == ErrorKind::NotFound => false,
                Err(e) => return Err(folder_unread(&path, &e)),
            };
            if is_dir {
                stack.push(path);
            } else if name.ends_with(".md") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What lies in the records folder, to see whether it changed: each file with the hash of its bytes, or with why it
/// does not read.
pub fn records_as_they_lie(p: &Project) -> Vec<(PathBuf, String)> {
    let dir = p.records_dir();
    match record_files(&dir) {
        Err(_) => vec![(dir, "unread".into())],
        Ok(files) => files
            .into_iter()
            .map(|f| {
                let read = fs::read(&f).map_or_else(|e| e.to_string(), |b| util::sha256_hex(&b));
                (f, read)
            })
            .collect(),
    }
}

/// Read the records: the files named, or every record of the intent. A name is the path below the
/// records folder, or the path as given for a file outside it.
pub fn read_records(p: &Project, files: Option<&[PathBuf]>) -> R<Vec<(String, String)>> {
    let dir = p.records_dir();
    let paths: Vec<PathBuf> = match files {
        // A name from the folder the command runs in is the same file as its whole path.
        Some(f) => f
            .iter()
            .map(|x| match (fs::canonicalize(x), fs::canonicalize(&dir)) {
                (Ok(file), Ok(real)) => match file.strip_prefix(&real) {
                    Ok(below) => dir.join(below),
                    Err(_) => file,
                },
                _ => x.clone(),
            })
            .collect(),
        None => record_files(&dir)?,
    };
    if paths.is_empty() {
        return Err(from_key(
            "flowcmd.records.none",
            &[("dir", &dir.display().to_string())],
        ));
    }
    let mut out = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|e| {
            from_key(
                "flowcmd.records.read",
                &[
                    ("file", &path.display().to_string()),
                    ("why", &e.to_string()),
                ],
            )
        })?;
        let name = path
            .strip_prefix(&dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push((name, text));
    }
    Ok(out)
}

/// The words of a parse fault, from the strings.
pub(crate) fn fault_words(f: &Fault) -> String {
    match f {
        Fault::TabIndent => t("flowcmd.records.parse.tab", &[]),
        Fault::BadItemLine { text } => t("flowcmd.records.parse.bad_item", &[("text", text)]),
        Fault::IndentedItem { text } => t("flowcmd.records.parse.indented_item", &[("text", text)]),
        Fault::CutOff { text } => t("flowcmd.records.parse.cut_off", &[("text", text)]),
        Fault::BadId { id } => t("flowcmd.records.parse.bad_id", &[("id", id)]),
        Fault::DuplicateId {
            id,
            first_file,
            first_line,
        } => t(
            "flowcmd.records.parse.duplicate",
            &[
                ("id", id),
                ("first_file", first_file),
                ("first_line", &first_line.to_string()),
            ],
        ),
    }
}

/// A parse that stopped, as a refusal that names the file and the line.
pub fn parse_refusal(e: &ParseError) -> Fail {
    refuse_owned(
        t(
            "flowcmd.records.parse.refused",
            &[("file", &e.file), ("line", &e.line.to_string())],
        ),
        fault_words(&e.fault),
        vec![t("flowcmd.records.parse.step", &[])],
        t("flowcmd.records.parse.worked_when", &[]),
    )
}

/// Parse the records and take the promises of all of them.
pub fn parse_records(records: &[(String, String)]) -> R<(Vec<Page>, Vec<Promise>)> {
    let mut pages = Vec::new();
    for (name, text) in records {
        pages.push(page::parse(name, text).map_err(|e| parse_refusal(&e))?);
    }
    let promises = page::promise_set(&pages).map_err(|e| parse_refusal(&e))?;
    Ok((pages, promises))
}

/// The content of the code repositories as it is now, and whether the folders are clean checkouts of it.
/// `dirs` names the folder of a repository (`--dir`); the rest are found as `content::places_of` says.
pub fn content_now(p: &Project, dirs: &[String]) -> R<Content> {
    content::folder_content(&content::places_of(p, dirs)?)
}

/// The content of now. Where only the harness differs from what the newest verification saw, it is named as the verified one.
fn content_for(p: &Project, g: &Gathered, dirs: &[String]) -> R<Content> {
    let mut now = content_now(p, dirs)?;
    let is_recorded = |e: &Ev| matches!(e, Ev::VerifyRecorded { .. });
    if g.log.events.iter().any(is_recorded) {
        let standing = decide(&g.input());
        if let Some((_, was)) = g.verified(&standing).filter(|(_, was)| !was.same_as(&now)) {
            product::name_as(&mut now, was, &content::places_of(p, dirs)?);
        }
    }
    Ok(now)
}

/// Gather the facts. `files` names the record files to read (all the records of the intent when `None`).
pub fn gather(cx: &mut Cx, files: Option<&[PathBuf]>, want: Want) -> R<Gathered> {
    gather_at(cx, files, want, &[])
}

/// `gather`, with the folders the caller named for the repositories (`--dir`).
pub fn gather_at(
    cx: &mut Cx,
    files: Option<&[PathBuf]>,
    want: Want,
    dirs: &[String],
) -> R<Gathered> {
    let lines = cx.log_lines()?;
    let st = cx.state()?;
    let (human, moves) = (st.human_words.clone(), st.absent_moves.clone());
    let p = cx.project().clone();
    let p = &p;
    let log = decode_with(&lines, &human, &moves);
    let records = read_records(p, files)?;
    let (pages, promises) = parse_records(&records)?;
    let mode = log.start_mode.unwrap_or(JudgeMode::Normal);
    let mut g = Gathered {
        log,
        pages,
        records,
        promises,
        content: Content {
            repos: Vec::new(),
            clean: false,
        },
        mode,
    };
    if want.content {
        g.content = content_for(p, &g, dirs)?;
    }
    Ok(g)
}

/// The facts for a question that may be asked before any record is written: the records are read when
/// there are any, so that an approved promise is never taken for a removed one. With no record file at
/// all the promises are none, which is then the truth.
pub fn gather_any(cx: &mut Cx, want: Want) -> R<Gathered> {
    if record_files(&cx.project().records_dir())?.is_empty() {
        return gather_log(cx);
    }
    gather(cx, None, want)
}

/// The facts of the log alone, with no records read: enough to list and show gates.
pub fn gather_log(cx: &mut Cx) -> R<Gathered> {
    let lines = cx.log_lines()?;
    let st = cx.state()?;
    let (human, moves) = (st.human_words.clone(), st.absent_moves.clone());
    let log = decode_with(&lines, &human, &moves);
    let mode = log.start_mode.unwrap_or(JudgeMode::Normal);
    Ok(Gathered {
        log,
        pages: Vec::new(),
        records: Vec::new(),
        promises: Vec::new(),
        content: Content {
            repos: Vec::new(),
            clean: false,
        },
        mode,
    })
}

/// Append events to the log of the intent through the context, in one write. Each item is a
/// kind and its payload; the payload never names a field the log sets itself.
pub fn append(cx: &mut Cx, items: Vec<(String, serde_json::Value)>) -> R<Vec<serde_json::Value>> {
    cx.append(
        items
            .into_iter()
            .map(|(kind, data)| Item::new(&kind, data))
            .collect(),
    )
}
