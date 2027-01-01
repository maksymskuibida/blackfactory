//! Who sent a message, as the harness marked its row in the transcript.

mod folders;
mod held;
pub(crate) mod spoken;
mod started;
pub(crate) mod typed;

use crate::refusal::{from_key, Fail};
use crate::state::fold::Turn;
use crate::store::Project;
use crate::words::done::{answers_of, SENT_WITH_DONE};
use crate::words::host::typed_words;
use crate::words::thread::FROM_THREAD;
use held::{Ask, Held};
use serde_json::Value;
pub(crate) use started::Start;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// What the transcript rows of a message say about who wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Host(String),
    Human,
}

/// The marks by which the harness says that another session sent a message.
const OF_A_SESSION: &[&str] = &["peer", "coordinator"];

/// The app that a session names when it starts another one. The first message of the new session has it beside the mark of a
/// task notification.
const SEED: &str = "claude_code_mcp_seed";

/// The marks that say the harness itself wrote it. It spells some with `_` and some with `-`.
const OF_THE_HARNESS: &[&str] = &[
    "task-notification",
    "auto-continuation",
    "scheduled",
    "system",
];

/// A version of Claude Code.
type Version = [u32; 3];

/// From which version Claude Code writes `origin.kind = human` into the row of a typed message, by the kind of the row. Measured
/// in a terminal: 2.1.179 writes it in neither, 2.1.181 in both, and nobody published 2.1.180. The rows of older versions
/// do not say who typed them, so there only a mark that says "not typed" decides.
const MARKS_SINCE: [(RowKind, Version); 2] = [
    (RowKind::StartsATurn, [2, 1, 181]),
    (RowKind::Waited, [2, 1, 181]),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum RowKind {
    StartsATurn,
    /// The message came while Claude worked.
    Waited,
}

/// Whether a version marks the typed messages of a kind of row. One that is not known, or newer than all here, counts as one
/// that does.
fn marks_typed(version: Option<Version>, kind: RowKind) -> bool {
    let since = MARKS_SINCE.iter().find(|(k, _)| *k == kind);
    version.is_none_or(|v| since.is_none_or(|(_, first)| v >= *first))
}

fn version_of(text: &str) -> Option<Version> {
    let mut parts = text.split(['.', '-', '+']).map(|x| x.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Why a message does not count as typed by the human, the weakest reason first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Untyped {
    /// No transcript of its session is found.
    NoFile,
    /// The transcript has no row for it, or none yet.
    NoRow,
    /// No row of its own, and one with its id has the words among others and says "not typed": the mark. The hook is given the
    /// id of the prompt that runs, so this is mostly that prompt, and the row of the message comes a moment later.
    Quoted(String),
    /// It has a row, and no mark in it that says who wrote it.
    NoMark,
    /// A row says that the human did not type it: the mark.
    Marked(String),
    /// The human sent it with Done from a question page, which approves no gate.
    SentWithDone,
    /// It is a press on a button of the page of a gate, which answers that gate alone.
    Press,
}

impl Untyped {
    pub fn refusal(&self) -> Fail {
        match self {
            Untyped::NoFile => from_key("decisions.turn.no_file", &[]),
            Untyped::NoRow | Untyped::Quoted(_) => from_key("decisions.turn.no_row", &[]),
            Untyped::NoMark => from_key("decisions.turn.no_mark", &[]),
            Untyped::Marked(mark) => from_key("decisions.turn.not_typed", &[("mark", mark)]),
            Untyped::SentWithDone => from_key("decisions.turn.sent_with_done", &[]),
            Untyped::Press => from_key("decisions.turn.press", &[]),
        }
    }
}

/// Why a line of a log cannot decide a thing that is no gate, when it is a press on the page of one.
pub fn press_of(line: &Value) -> Option<Untyped> {
    let (text, whole) = crate::words::done::words_of(line);
    let picked = line["picked"].is_array();
    crate::words::done::is_press_of(&text, &whole, picked).then_some(Untyped::Press)
}

/// Whether a recorded message has the form of one that is typed in the chat: not picked in a question box, not sent with Done
/// and not read in the thread of a page.
pub fn is_typed_form(line: &Value) -> bool {
    line["kind"] == "human.turn"
        && !line["picked"].is_array()
        && line[FROM_THREAD].is_null()
        && line[SENT_WITH_DONE].is_null()
}

/// A message as a log holds it.
#[derive(Clone, Copy)]
pub struct Recorded<'a> {
    pub session: &'a str,
    /// The id of the prompt, empty where the harness gave none.
    pub prompt: &'a str,
    pub text: &'a str,
    /// It was picked in a question box, so it never waited as a message.
    pub is_picked: bool,
    /// A session took it from the thread of a page, as the hook after that tool was given it.
    pub is_from_thread: bool,
}

impl<'a> Recorded<'a> {
    /// The message of a line of a log.
    pub fn of_line(line: &'a Value) -> Recorded<'a> {
        let text = |k: &str| line[k].as_str().unwrap_or("");
        Recorded {
            session: text("session"),
            prompt: text("prompt_id"),
            // The transcript has the whole message that Done sent, and the text only the answers in it.
            text: match text(SENT_WITH_DONE) {
                "" => text("text"),
                whole => whole,
            },
            is_picked: line["picked"].is_array(),
            is_from_thread: line[FROM_THREAD].is_object(),
        }
    }

    pub fn of_turn(turn: &'a Turn) -> Recorded<'a> {
        Recorded {
            session: &turn.session,
            prompt: &turn.prompt,
            text: match turn.sent.is_empty() {
                true => &turn.text,
                false => &turn.sent,
            },
            is_picked: turn.picked,
            is_from_thread: turn.is_from_thread(),
        }
    }
}

/// The transcripts of the harness, as one command reads them. They are long, and a command asks for several messages of one
/// session, so what was read is held: the text read last, and of the others what the coming messages need.
pub struct Transcripts {
    /// The folders that hold a folder for each project: the one of the policy, and those that the prompt hook was told of.
    roots: Vec<PathBuf>,
    held: RefCell<Held>,
}

impl Transcripts {
    pub fn of(p: &Project) -> Transcripts {
        let mut all = Transcripts::below(root_of(p));
        all.roots.extend(folders::noted(p));
        all
    }

    fn below(root: PathBuf) -> Transcripts {
        let held = RefCell::default();
        let roots = vec![root];
        Transcripts { roots, held }
    }

    /// What `bf doctor` says of the transcripts of a session, when typed messages cannot be told apart in it.
    pub fn doctor_line(p: &Project, session: &str) -> Option<String> {
        let all = Transcripts::of(p);
        let rows = all.rows(&all.files(session), Ask::OfAnyPrompt);
        let version = rows.iter().filter_map(|r| r.version).max()?;
        let is_old = MARKS_SINCE
            .iter()
            .any(|(kind, _)| !marks_typed(Some(version), *kind));
        let since = MARKS_SINCE.iter().map(|(_, v)| *v).max()?;
        let shown = |v: Version| v.map(|x| x.to_string()).join(".");
        let values = [("version", shown(version)), ("since", shown(since))];
        let values = values.each_ref().map(|(k, v)| (*k, v.as_str()));
        is_old.then(|| crate::strings::t("doctor.transcripts.old", &values))
    }

    /// Names the messages that will be asked about, so that a session with transcripts in several folders has each of them
    /// read once. It changes no answer.
    pub fn expecting<'a>(self, messages: impl IntoIterator<Item = Recorded<'a>>) -> Transcripts {
        let mut held = self.held.borrow_mut();
        for m in messages {
            held.expect(name_of(m.session), m.prompt);
        }
        drop(held);
        self
    }

    /// Why this recorded message is not the human's word, or `None` when a row says that the human typed it. The prompt hook
    /// mostly runs before the row is written, so ask this when the words are used.
    ///
    /// Rows are asked in steps, in every folder, and each only when those before decide nothing. Among those with the id, one
    /// that says "not typed" wins over one that says "typed", in whatever order they stand.
    ///
    /// 1. Those with the id of the prompt and exactly the words. The harness can give the messages of the human and of a
    ///    session one id, so a row with other words says nothing.
    /// 2. Those with exactly the words under any id or none. A message that waited while Claude worked is in the transcript
    ///    without an id, or with another one than the hook was given: the hook is told the id of the prompt before. The last
    ///    of them decides, so that the same words of a session or in a comment do not outweigh those typed after them.
    /// 3. Those that have the words as whole lines: several messages that waited can arrive as one, and the harness can put a
    ///    block behind the words. One that says "not typed" needs the id.
    /// 4. Those with the id that have the words anywhere and say "not typed".
    ///
    /// When none decides, the version of Claude Code does: one that marks what is typed would have marked it, and from an older
    /// one the message counts (`MARKS_SINCE`). It is that of the row with the id. Any other row can be of an older message, so
    /// without one the newest version in the transcript has to be old too.
    ///
    /// What was picked in a question box has no row of its own, so it counts unless a row with its id says otherwise.
    ///
    /// What the human sent with Done from a question page counts as typed ([`Transcripts::sent_with_done`]).
    ///
    /// A press from the thread of a page has no row either. The hook held each of its marks against those of the owner's press
    /// before it wrote the line.
    pub fn why_untyped(&self, message: Recorded) -> Option<Untyped> {
        if message.is_from_thread {
            return None;
        }
        self.why_unmarked(message)
            .filter(|_| !self.sent_with_done(message))
    }

    /// Whether a row says that the human typed this recorded message, and none says otherwise. [`Self::why_untyped`] lets a
    /// message of an older Claude Code pass, which marks nothing. Here it does not, because the brief of a script reads the same.
    pub fn says_typed(&self, message: Recorded) -> bool {
        let is_it = |r: &Row| {
            !r.is_aside
                && r.says() == Some(Origin::Human)
                && (r.is(message.text) || r.has_lines(message.text))
        };
        let files = self.files(message.session);
        let asks = [Ask::OfPrompt(message.prompt), Ask::OfAnyPrompt];
        self.why_untyped(message).is_none()
            && asks
                .iter()
                .any(|ask| self.rows(&files, *ask).iter().any(is_it))
    }

    /// Whether a row of the session says that the human typed just these words, at `since` or later. Here the row has to be
    /// there: on a machine without the key nothing else holds the message.
    pub fn holds_typed(&self, session: &str, words: &str, since: &str) -> bool {
        // To the second: the rows name parts of it.
        let second = |at: &str| at.get(..19).unwrap_or(at).to_string();
        let rows = self.rows(&self.files(session), Ask::OfAnyPrompt);
        let mut own = rows.iter().filter(|r| !r.is_aside && r.is(words));
        own.any(|r| {
            r.says() == Some(Origin::Human) && (r.at.is_empty() || second(&r.at) >= second(since))
        })
    }

    /// Whether the human sent this message with the Done button of a question page. It is the app's frame around the page's text ([`answers_of`]), and a row
    /// of it has the human's kind. Such a row can have `mayNotBeTyped`, which every comment on a page has, and no other mark
    /// against it. Whoever can edit the page can send
    /// one, and the row does not tell them apart.
    pub fn sent_with_done(&self, message: Recorded) -> bool {
        if message.is_picked || answers_of(message.text).is_none() {
            return false;
        }
        let files = self.files(message.session);
        let of_human = |r: &Row| r.is(message.text) && r.says() == Some(Origin::Human);
        let is_of_human = |ask: Ask| self.rows_of_done(&files, ask).iter().any(of_human);
        why_untyped(message, |ask| self.rows_of_done(&files, ask)).is_none()
            && (is_of_human(Ask::OfPrompt(message.prompt)) || is_of_human(Ask::OfAnyPrompt))
    }

    /// The rows, with the mark of a comment taken off those that Done sent.
    fn rows_of_done(&self, files: &[PathBuf], ask: Ask) -> Vec<Row> {
        let mut rows = self.rows(files, ask);
        let is_done = |r: &&mut Row| answers_of(own_words(&r.texts.join("\n"))).is_some();
        for r in rows.iter_mut().filter(is_done) {
            r.marks.retain(|(field, _)| *field != MAY_NOT_BE_TYPED);
        }
        rows
    }

    fn why_unmarked(&self, message: Recorded) -> Option<Untyped> {
        let files = self.files(message.session);
        match why_untyped(message, |ask| self.rows(&files, ask))? {
            Untyped::NoRow if !files.iter().any(|f| f.is_file()) => Some(Untyped::NoFile),
            why => Some(why),
        }
    }

    /// The mark by which the harness says that this recorded message was not typed: written by the harness itself or sent by
    /// another session. `None` when no row says so, which does not say that the human typed it.
    pub fn marked_untyped(&self, message: Recorded) -> Option<String> {
        match self.why_untyped(message)? {
            Untyped::Marked(mark) | Untyped::Quoted(mark) => Some(mark),
            Untyped::NoFile
            | Untyped::NoRow
            | Untyped::NoMark
            | Untyped::SentWithDone
            | Untyped::Press => None,
        }
    }

    /// The transcripts of a session, one in each folder.
    fn files(&self, session: &str) -> Vec<PathBuf> {
        // A message without a session has no transcript, because no file has the empty name that it asks for.
        let plain = |s: &str| !s.contains(['/', '\\']) && !s.starts_with('.');
        if !plain(session) {
            return Vec::new();
        }
        let name = name_of(session);
        let folders = self.roots.iter().filter_map(|r| std::fs::read_dir(r).ok());
        let folders = folders.flatten().flatten();
        folders.map(|e| e.path().join(&name)).collect()
    }

    /// Whether the transcript marks a recorded message as sent by another session.
    pub fn sent_by_another_session(&self, message: Recorded) -> bool {
        self.marked_untyped(message)
            .is_some_and(|mark| is_peer_mark(&mark))
    }

    fn rows(&self, files: &[PathBuf], ask: Ask) -> Vec<Row> {
        let mut held = self.held.borrow_mut();
        let of_files = files.iter().map(|f| held.rows(f, ask));
        in_order(of_files.collect())
    }
}

/// The rows of the transcripts that one session has in several folders, in the order of time. Those of one file stay as they
/// stand in it.
fn in_order(mut files: Vec<Vec<Row>>) -> Vec<Row> {
    let newest = |rows: &Vec<Row>| rows.iter().map(|r| r.at.clone()).max();
    files.sort_by_cached_key(newest);
    files.into_iter().flatten().collect()
}

/// What the rows of a message say in the steps of [`Transcripts::why_untyped`].
fn why_untyped(message: Recorded, mut rows_of: impl FnMut(Ask) -> Vec<Row>) -> Option<Untyped> {
    let text = message.text;
    if text.trim().is_empty() {
        return Some(Untyped::NoRow);
    }
    let marked = |mark: String| Some(Untyped::Marked(mark));
    let rows = rows_of(Ask::OfPrompt(message.prompt));
    // A row of the human that only quotes the words is another message.
    let around = |has: &dyn Fn(&Row) -> bool| match said_by(rows.iter().filter(|r| has(r))) {
        Some(Origin::Host(mark)) => Some(mark),
        _ => None,
    };
    let exact = exactly(&rows, text);
    if message.is_picked {
        return match exact {
            Some(Origin::Host(mark)) => marked(mark),
            Some(Origin::Human) => None,
            None => around(&|r| r.contains(text)).and_then(marked),
        };
    }
    match exact {
        Some(Origin::Host(mark)) => return marked(mark),
        Some(Origin::Human) => return None,
        None => {}
    }
    let others = rows_of(Ask::OfAnyPrompt);
    let is_own = |r: &&Row| !r.is_aside && r.is(text);
    // A row of the message itself that says nothing is not made up for by another one with the same words.
    let own = rows.iter().rfind(is_own);
    // A version that does not mark what is typed cannot tell a message of a session from the human's same words.
    let telling = |r: &&Row| r.kind == RowKind::Waited || r.marks_typed() || r.says().is_none();
    let same = || others.iter().filter(telling);
    let last = same()
        .filter(is_own)
        .rfind(|r| r.says().is_some() || !r.is_meta);
    match last.map_or_else(|| exactly(same(), text), Row::says) {
        Some(Origin::Host(mark)) => return marked(mark),
        Some(Origin::Human) if own.is_none() => return None,
        _ => {}
    }
    if let Some(mark) = around(&|r| r.has_lines(text)) {
        return marked(mark);
    }
    let as_lines = |r: &Row| r.says() == Some(Origin::Human) && r.has_lines(text);
    if own.is_none() && last.is_none() && others.iter().any(as_lines) {
        return None;
    }
    if let Some(mark) = around(&|r| r.contains(text)) {
        return Some(Untyped::Quoted(mark));
    }
    if let Some(own) = own {
        return own.marks_typed().then_some(Untyped::NoMark);
    }
    let newest = others.iter().filter_map(|r| r.version).max();
    let would = |kind: RowKind| marks_typed(newest, kind);
    match last {
        Some(row) => (row.marks_typed() || would(row.kind)).then_some(Untyped::NoMark),
        None => {
            let all = MARKS_SINCE.iter().all(|(kind, _)| would(*kind));
            all.then_some(Untyped::NoRow)
        }
    }
}

/// The name of the transcript of a session.
fn name_of(session: &str) -> String {
    format!("{session}.jsonl")
}

/// What the rows with the id of a prompt and exactly its text say, in one transcript.
pub(crate) fn origin_in(file: &Path, pid: &str, prompt: &str) -> Option<Origin> {
    exactly(&of_prompt(&read(file)?, pid), prompt)
}

fn read(file: &Path) -> Option<String> {
    Some(text_of(std::fs::read(file).ok()?))
}

fn text_of(bytes: Vec<u8>) -> String {
    let lossy = |e: std::string::FromUtf8Error| String::from_utf8_lossy(e.as_bytes()).into_owned();
    String::from_utf8(bytes).unwrap_or_else(lossy)
}

/// The lines that hold some words. A transcript is long and few of its lines do, so the words are looked for and not each line.
fn lines_with<'a>(text: &'a str, words: &'a str) -> impl Iterator<Item = &'a str> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + memchr::memmem::find(&text.as_bytes()[from..], words.as_bytes())?;
        let begin = text[..at].rfind('\n').map_or(0, |n| n + 1);
        let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
        from = end;
        Some(&text[begin..end])
    })
}

/// The fields that hold a mark.
const KIND: &str = "origin.kind";
const TURN: &str = "turnOrigin";
const SOURCE: &str = "promptSource";
const MODE: &str = "commandMode";
const PLATFORM: &str = "clientPlatform";
/// The fields that say by themselves that a message was not typed, or may not have been.
const NOT_TYPED: &[&str] = &[MAY_NOT_BE_TYPED, "textNotTyped"];
const MAY_NOT_BE_TYPED: &str = "mayNotBeTyped";

/// A row of a transcript that can hold a message.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Its texts, each by itself.
    texts: Vec<String>,
    /// Its marks, each with the name of its field.
    marks: Vec<(&'static str, String)>,
    is_meta: bool,
    /// The summary of a conversation, which repeats what everybody said, or a row beside the main chain, of an agent. It can
    /// say that a message was not typed, and never that it was.
    is_aside: bool,
    kind: RowKind,
    version: Option<Version>,
    /// When it was written, empty where the row does not say.
    at: String,
    /// The session that the row names, empty where it names none. The transcript of a fork can begin with rows of another.
    session: String,
}

impl Row {
    /// The marks stand in the row, in what is attached to it, or in both. None for a row without a text.
    fn of(v: &Value, content: &Value) -> Option<Row> {
        let texts = match content {
            Value::String(x) => match as_command(x) {
                Some(line) => vec![x.clone(), line],
                None => vec![x.clone()],
            },
            Value::Array(a) => {
                let texts = a.iter().filter_map(|b| b["text"].as_str());
                texts.map(str::to_string).collect()
            }
            _ => return None,
        };
        let places = [v, &v["attachment"]];
        let marks = places.iter().flat_map(|x| {
            [
                (KIND, &x["origin"]["kind"]),
                (TURN, &x["turnOrigin"]),
                (SOURCE, &x["promptSource"]),
                (MODE, &x["commandMode"]),
            ]
        });
        let marks = marks.filter_map(|(name, x)| Some((name, x.as_str()?.to_string())));
        let mut marks: Vec<_> = marks.collect();
        for x in places {
            // An origin that cannot be read is one that is not known.
            if !x["origin"].is_null() && !x["origin"]["kind"].is_string() {
                marks.push((KIND, String::new()));
            }
            let is_set = |field: &&&str| !x[**field].is_null() && x[**field] != false;
            let set = NOT_TYPED.iter().filter(is_set);
            marks.extend(set.map(|field| (*field, "true".to_string())));
        }
        let is_notice = |(field, x): &(&str, String)| *field == KIND && x == "task-notification";
        if v[PLATFORM] == SEED && marks.iter().any(is_notice) {
            marks.push((PLATFORM, SEED.to_string()));
        }
        Some(Row {
            texts,
            marks,
            is_meta: places.iter().any(|x| x["isMeta"] == true),
            is_aside: v["isCompactSummary"] == true || v["isSidechain"] == true,
            kind: match v["attachment"].is_object() {
                true => RowKind::Waited,
                false => RowKind::StartsATurn,
            },
            version: v["version"].as_str().and_then(version_of),
            at: v["timestamp"].as_str().unwrap_or("").to_string(),
            session: v["sessionId"].as_str().unwrap_or("").to_string(),
        })
    }

    /// Whether the version that wrote the row marks what is typed in a row of its kind.
    fn marks_typed(&self) -> bool {
        marks_typed(self.version, self.kind)
    }

    /// Whether the row or one of its texts is these words, without the blocks that the harness puts in front. The hook and the
    /// transcript can have other line ends and spaces.
    fn is(&self, words: &str) -> bool {
        let words = own_words(words);
        let is = |said: &str| {
            own_words(said)
                .split_whitespace()
                .eq(words.split_whitespace())
        };
        is(&self.texts.join("\n")) || self.texts.iter().any(|x| is(x))
    }

    fn contains(&self, words: &str) -> bool {
        self.texts.join("\n").contains(words.trim())
    }

    /// Whether the words are one or more whole lines of a text, one after the other.
    fn has_lines(&self, words: &str) -> bool {
        let words: Vec<&str> = own_words(words).trim().lines().map(str::trim).collect();
        let has = |said: &String| {
            let lines: Vec<&str> = said.lines().map(str::trim).collect();
            lines.windows(words.len().max(1)).any(|w| w == words)
        };
        self.texts.iter().any(has)
    }

    fn says(&self) -> Option<Origin> {
        let has =
            |field: &str, mark: &str| self.marks.iter().any(|(f, x)| *f == field && x == mark);
        let mut kinds = self.marks.iter().filter(|(f, _)| *f == KIND).peekable();
        let has_kind = kinds.peek().is_some();
        let is_human_kind = has_kind && kinds.all(|(_, x)| x == "human");
        let named = |known: &[&str]| {
            // The kind of the message itself says more than how its turn began.
            let counts = |field: &str| field != TURN || !is_human_kind;
            let is_of = |x: &str| known.contains(&x.replace('_', "-").as_str());
            let mut all = self.marks.iter();
            all.find(|(field, x)| counts(field) && is_of(x))
                .map(|(field, x)| Origin::Host(format!("{field} = {x}")))
        };
        let seed = || has(PLATFORM, SEED).then(|| Origin::Host(format!("{PLATFORM} = {SEED}")));
        // A message that starts a turn and has the human's kind can have these marks and still be typed: a short answer from a
        // phone had them all. In the middle of a turn they mark a comment on an artifact.
        let not_typed = || {
            if is_human_kind && self.kind == RowKind::StartsATurn {
                return None;
            }
            let field = NOT_TYPED.iter().find(|field| has(field, "true"))?;
            Some(Origin::Host(format!("{field} = true")))
        };
        // The mark of another session says more than that the message was not typed, so it is named first.
        named(OF_A_SESSION)
            .or_else(seed)
            .or_else(|| named(OF_THE_HARNESS))
            .or_else(not_typed)
            .or_else(|| (is_human_kind && !self.is_aside).then_some(Origin::Human))
    }
}

/// The words of a message without the blocks that the harness puts in front and behind, or the whole of one that is nothing
/// else.
fn own_words(text: &str) -> &str {
    let mut words = typed_words(text).trim_end();
    while words.ends_with("</system-reminder>") {
        let Some(at) = words.rfind("<system-reminder>") else {
            break;
        };
        words = words[..at].trim_end();
    }
    match words.trim().is_empty() {
        true => text,
        false => words,
    }
}

/// The line that the human typed for a row that holds a slash command, which the harness writes as its parts.
fn as_command(said: &str) -> Option<String> {
    let part = |tag: &str| {
        let (_, rest) = said.split_once(&format!("<{tag}>"))?;
        Some(rest.split_once(&format!("</{tag}>"))?.0.trim())
    };
    if !said.trim_start().starts_with("<command-") {
        return None;
    }
    let args = part("command-args").unwrap_or("");
    Some(format!("{} {args}", part("command-name")?))
}

/// What several rows say together: one that says "not typed" decides, and another session before the harness.
fn said_by<'a>(rows: impl Iterator<Item = &'a Row>) -> Option<Origin> {
    strongest(rows.map(Row::says))
}

fn strongest(all: impl IntoIterator<Item = Option<Origin>>) -> Option<Origin> {
    let rank = |x: &Origin| match x {
        Origin::Host(mark) => 1 + u8::from(is_peer_mark(mark)),
        Origin::Human => 0,
    };
    all.into_iter().flatten().max_by_key(rank)
}

/// What the rows with exactly these words say. Only `origin.kind = human` says that the human typed them: the summary of a
/// conversation can have `turnOrigin = human`, and what the harness goes on with by itself `promptSource = sdk`. The harness marks what it adds beside a message as `isMeta`, and that can have the
/// words of the human, so this mark counts only here and when no other one decides.
fn exactly<'a>(rows: impl IntoIterator<Item = &'a Row>, words: &str) -> Option<Origin> {
    let own: Vec<&Row> = rows.into_iter().filter(|r| r.is(words)).collect();
    let meta = || Origin::Host("isMeta = true".to_string());
    said_by(own.iter().copied()).or_else(|| own.iter().any(|r| r.is_meta).then(meta))
}

/// The rows of a transcript with the id of a prompt.
fn of_prompt(text: &str, pid: &str) -> Vec<Row> {
    if pid.is_empty() {
        return Vec::new();
    }
    let all = lines_with(text, pid).filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let own = all.filter(|v| {
        let id = v.get("promptId").or_else(|| v.get("prompt_id"));
        id.and_then(|x| x.as_str()) == Some(pid)
    });
    own.filter_map(|v| Row::of(&v, &v["message"]["content"]))
        .collect()
}

/// The kind of the row of a message that waited while Claude worked.
const WAITED: &str = "queued_command";

/// The rows that hold the answer of a tool and a text beside it.
fn with_a_tool(text: &str) -> Vec<Row> {
    // Most answers of tools have no origin. Quotes inside a text are written with a backslash.
    let all = lines_with(text, "\"tool_use_id\"").filter(|l| l.contains("\"origin\""));
    let all = all.filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let all = all.filter(|v| v["type"] == "user");
    let all = all.filter_map(|v| Row::of(&v, &v["message"]["content"]));
    all.filter(|r| !r.texts.is_empty()).collect()
}

/// The rows of every message, whatever prompt they name. The messages that waited name none. The last one has no text and
/// says which version wrote last.
fn of_any_prompt(text: &str) -> Vec<Row> {
    let parsed = |l: &str| serde_json::from_str::<Value>(l).ok();
    let placed = |l: &str| Some((l.as_ptr() as usize, parsed(l)?));
    let waited = lines_with(text, WAITED).filter_map(placed);
    let waited =
        waited.filter(|(_, v)| v["type"] == "attachment" && v["attachment"]["type"] == WAITED);
    let waited = waited.filter_map(|(at, v)| Some((at, Row::of(&v, &v["attachment"]["prompt"])?)));
    // The answers of tools are rows of the same type, many and long. Quotes inside a text are written with a backslash, so
    // this field is never one of a message.
    let said = lines_with(text, "\"user\"").filter(|l| !l.contains("\"tool_use_id\""));
    let said = said.filter_map(placed).filter(|(_, v)| v["type"] == "user");
    let said = said.filter_map(|(at, v)| Some((at, Row::of(&v, &v["message"]["content"])?)));
    let mut versions = text.rsplit('\n').filter(|l| l.contains("\"version\""));
    let last = versions.find_map(|l| version_of(parsed(l)?["version"].as_str()?));
    let last = last.map(|version| Row {
        texts: Vec::new(),
        marks: Vec::new(),
        is_meta: false,
        is_aside: true,
        kind: RowKind::StartsATurn,
        version: Some(version),
        at: String::new(),
        session: String::new(),
    });
    // In the order in which they stand in the file.
    let mut all: Vec<(usize, Row)> = waited.chain(said).collect();
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, row)| row).chain(last).collect()
}

/// Whether a mark of a transcript row (`Transcripts::marked_untyped`) says that another session sent the message, and not that the
/// harness wrote it.
pub(crate) fn is_peer_mark(mark: &str) -> bool {
    mark.ends_with("= peer") || mark.ends_with("= coordinator") || mark.ends_with(SEED)
}

/// Notes the folder of the transcript that the prompt hook was given, when it is not the one of the policy.
pub(crate) fn note_folder(p: &Project, transcript: &str, session: &str) {
    folders::note(p, transcript, session);
}

fn root_of(p: &Project) -> PathBuf {
    expand_home(&p.policy.human.transcript_root).into()
}

/// The policy's folder of transcripts with the home put in for `~/`. No other form of a home is known here.
pub(crate) fn expand_home(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(_) => crate::session::home::resolve_tilde(p)
            .map(|h| h.to_string_lossy().into_owned())
            .unwrap_or_default(),
        None => p.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WORDS: &str = "Approve the plan.";

    #[test]
    fn a_line_with_the_words_is_given_once_and_whole() {
        let of = |text: &'static str| lines_with(text, "ab").collect::<Vec<_>>();
        assert_eq!(of("ab"), ["ab"]);
        assert_eq!(of("x\nab ab\n\nxab\ny\nab\n"), ["ab ab", "xab", "ab"]);
        assert!(of("").is_empty() && of("a\nb").is_empty());
    }

    /// A row with these marks and words, as the harness writes one.
    fn row(marks: Value, said: &str) -> Value {
        let mut v = json!({"type": "user", "promptId": "p-1", "message": {"role": "user", "content": said}});
        for (k, x) in marks.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    fn marked(source: &str, turn: &str, kind: &str) -> Value {
        let mut v = json!({});
        for (k, x) in [("promptSource", source), ("turnOrigin", turn)] {
            if !x.is_empty() {
                v[k] = json!(x);
            }
        }
        if !kind.is_empty() {
            v["origin"] = json!({"kind": kind});
        }
        v
    }

    fn waiting(kind: &str, said: &str) -> Value {
        let mut v = json!({"type": "attachment", "attachment": {"type": WAITED, "prompt": said}});
        if !kind.is_empty() {
            v["attachment"]["origin"] = json!({"kind": kind});
        }
        v
    }

    /// Whether the message is refused, with these rows in each of the folders, and the message's own id.
    fn refused_as(pid: &str, folders: &[Vec<Value>], words: &str) -> Option<String> {
        let message = Recorded {
            session: "s-1",
            prompt: pid,
            text: words,
            is_picked: false,
            is_from_thread: false,
        };
        refused_with(message, folders)
    }

    fn refused_with(message: Recorded, folders: &[Vec<Value>]) -> Option<String> {
        let tmp = tempfile::tempdir().unwrap();
        for (n, rows) in folders.iter().enumerate() {
            let dir = tmp.path().join(format!("project-{n}"));
            std::fs::create_dir(&dir).unwrap();
            let rows: String = rows.iter().map(|r| format!("{r}\n")).collect();
            std::fs::write(dir.join("s-1.jsonl"), rows).unwrap();
        }
        Transcripts::below(tmp.path().into()).marked_untyped(message)
    }

    #[test]
    fn a_message_is_said_to_be_typed_only_where_a_row_says_so() {
        let says = |rows: &[Value]| {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("project");
            std::fs::create_dir(&dir).unwrap();
            let rows: String = rows.iter().map(|r| format!("{r}\n")).collect();
            std::fs::write(dir.join("s-1.jsonl"), rows).unwrap();
            let all = Transcripts::below(tmp.path().into());
            let message = Recorded {
                session: "s-1",
                prompt: "p-1",
                text: WORDS,
                is_picked: false,
                is_from_thread: false,
            };
            (all.says_typed(message), all.why_untyped(message).is_none())
        };
        for (source, turn, kind, is) in TABLE {
            let one = row(marked(source, turn, kind), WORDS);
            assert_eq!(says(std::slice::from_ref(&one)).0, *is == Typed, "{one}");
        }
        assert!(says(&[waiting("human", WORDS)]).0);
        // An older version marks nothing, so a script's brief passes as a message there, and nothing says that it was typed.
        let mut old = row(marked("sdk", "", ""), WORDS);
        old["version"] = json!("2.1.100");
        assert_eq!(says(&[old]), (false, true));
        assert_eq!(says(&[]), (false, false));
    }

    fn refused(rows: &[Value]) -> Option<String> {
        refused_as("p-1", &[rows.to_vec()], WORDS)
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Is {
        Typed,
        Never,
        Undecided,
    }
    use Is::*;

    /// Every combination of marks that was counted in real transcripts, and those that the rule names.
    const TABLE: &[(&str, &str, &str, Is)] = &[
        ("sdk", "human", "human", Typed),
        ("", "human", "human", Typed),
        ("", "", "human", Typed),
        ("typed", "", "", Undecided),
        // The summary of a conversation, and what the harness goes on with by itself.
        ("", "human", "", Undecided),
        ("system", "peer", "peer", Never),
        ("system", "task_notification", "task-notification", Never),
        ("system", "", "task-notification", Never),
        ("system", "scheduled", "", Never),
        ("system", "system", "", Never),
        ("system", "", "", Never),
        ("", "", "task-notification", Never),
        ("", "", "coordinator", Never),
        ("", "", "auto-continuation", Never),
        ("", "coordinator", "", Never),
        ("sdk", "auto_continuation", "", Never),
        ("sdk", "sdk", "", Undecided),
        ("sdk", "a_word_unknown", "", Undecided),
        ("", "", "unclassified", Undecided),
        ("", "", "", Undecided),
        // A row with marks of both kinds.
        ("system", "human", "human", Never),
        ("sdk", "human", "peer", Never),
        // The kind of the message goes before how its turn began, and before nothing else.
        ("typed", "peer", "human", Typed),
        ("", "task_notification", "human", Typed),
    ];

    #[test]
    fn each_mark_decides_as_the_table_says_beside_every_other_one() {
        for (source, turn, kind, is) in TABLE {
            let one = row(marked(source, turn, kind), WORDS);
            assert_eq!(
                refused(std::slice::from_ref(&one)).is_some(),
                *is == Never,
                "{one}"
            );
            for (source, turn, kind, other) in TABLE {
                let two = row(marked(source, turn, kind), WORDS);
                let never = [*is, *other].contains(&Never);
                // In either order, in one folder and in two.
                for rows in [[&one, &two], [&two, &one]] {
                    let rows = rows.map(Value::clone);
                    assert_eq!(refused(&rows).is_some(), never, "{rows:?}");
                    let apart = rows.map(|r| vec![r]);
                    assert_eq!(
                        refused_as("p-1", &apart, WORDS).is_some(),
                        never,
                        "{apart:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_summary_and_a_row_of_an_agent_can_refuse_and_never_make_typed() {
        for (source, turn, kind, is) in TABLE {
            for beside in ["isCompactSummary", "isSidechain"] {
                let mut other = row(marked(source, turn, kind), WORDS);
                other[beside] = json!(true);
                let never = *is == Never;
                assert_eq!(
                    refused(std::slice::from_ref(&other)).is_some(),
                    never,
                    "{other}"
                );
                // The words of a session do not pass by one that is marked as the human's.
                let sent = row(marked("system", "peer", "peer"), WORDS);
                assert!(refused(&[sent, other.clone()]).is_some(), "{other}");
                let sent = row(marked("system", "peer", "peer"), &format!("I say: {WORDS}"));
                assert!(refused(&[sent, other.clone()]).is_some(), "{other}");
                // Words around those of the human refuse nothing.
                let typed = row(marked("sdk", "human", "human"), WORDS);
                other["message"]["content"] = json!(format!("The human said: {WORDS}"));
                assert_eq!(refused(&[typed, other.clone()]), None, "{other}");
            }
        }
    }

    /// The rule of before: the last row that has the words decides, or ends the search without a mark that it knows.
    fn was_refused(rows: &[Value]) -> bool {
        let text = |v: &Value| v["message"]["content"].as_str().unwrap_or("").to_string();
        let Some(last) = rows.iter().rev().find(|v| text(v).contains(WORDS)) else {
            return false;
        };
        let (source, turn) = (&last["promptSource"], &last["turnOrigin"]);
        let kind = &last["origin"]["kind"];
        if kind == "human" || turn == "human" || source == "typed" {
            return false;
        }
        let known = [
            "task-notification",
            "coordinator",
            "peer",
            "auto-continuation",
        ];
        source == "system"
            || turn == "task_notification"
            || turn == "peer"
            || known.iter().any(|k| kind == k)
    }

    /// What was refused is refused, but for one case that the rule is made for: a row of the human is exactly the message,
    /// and only rows with more words around them say otherwise.
    #[test]
    fn what_was_refused_before_still_is() {
        let around = format!("The human said: {WORDS}");
        let mut all = Vec::new();
        for (source, turn, kind, _) in TABLE {
            for aside in ["", "isCompactSummary", "isSidechain", "isMeta"] {
                for said in [WORDS, &around, "The tests pass."] {
                    let mut one = row(marked(source, turn, kind), said);
                    if !aside.is_empty() {
                        one[aside] = json!(true);
                    }
                    all.push(one);
                }
            }
        }
        let is_exact = |v: &Value| v["message"]["content"] == WORDS;
        let (mut both, mut only_now, mut only_before) = (0, 0, 0);
        for one in &all {
            for two in &all {
                let rows = [one.clone(), two.clone()];
                let texts: String = rows.iter().map(|r| format!("{r}\n")).collect();
                let found = of_prompt(&texts, "p-1");
                let now = exactly(&found, WORDS)
                    .or_else(|| said_by(found.iter().filter(|r| r.contains(WORDS))));
                let now = matches!(now, Some(Origin::Host(_)));
                match (was_refused(&rows), now) {
                    (true, true) => both += 1,
                    (false, true) => only_now += 1,
                    (true, false) => {
                        only_before += 1;
                        let exact: Vec<&Value> = rows.iter().filter(|v| is_exact(v)).collect();
                        assert!(
                            exact.len() == 1 && !was_refused(&[exact[0].clone()]),
                            "{rows:?}"
                        );
                        assert_eq!(refused(&[exact[0].clone()]), None, "{rows:?}");
                    }
                    (false, false) => {}
                }
            }
        }
        assert!(
            both > 1_000 && only_now > 1_000 && only_before > 100,
            "{both} {only_now} {only_before}"
        );
    }

    #[test]
    fn a_row_of_the_same_id_with_other_words_says_nothing() {
        let typed = |x: &str| row(marked("sdk", "human", "human"), x);
        let sent = |x: &str| row(marked("system", "peer", "peer"), x);
        let around = format!("The human said: {WORDS} So go on.");
        for rows in [
            vec![typed(WORDS), sent("The tests pass.")],
            vec![sent("The tests pass."), typed(WORDS)],
            // One that quotes the words of the human is not the message, and theirs is there.
            vec![typed(WORDS), sent(&around)],
            vec![sent(&around), typed(WORDS)],
        ] {
            assert_eq!(refused(&rows), None, "{rows:?}");
        }
        for rows in [
            vec![sent(WORDS), typed(&around)],
            vec![typed(&around), sent(WORDS)],
            // Without a row of exactly these words, one that has them counts.
            vec![sent(&around)],
            vec![row(json!({}), WORDS), sent(&around)],
        ] {
            assert_eq!(
                refused(&rows).as_deref(),
                Some("origin.kind = peer"),
                "{rows:?}"
            );
        }
    }

    #[test]
    fn the_words_are_found_behind_a_block_and_in_one_text_of_several() {
        let block = "<system-reminder>A note.</system-reminder>\n";
        let quoted = format!("As I was told: {WORDS}");
        for (source, turn, kind, is) in [
            ("sdk", "human", "human", Typed),
            ("system", "peer", "peer", Never),
        ] {
            let mut parts = row(marked(source, turn, kind), "");
            parts["message"]["content"] = json!([{"type": "image"}, {"type": "text", "text": WORDS},
                {"type": "text", "text": block}]);
            let other = match is {
                Never => row(marked("sdk", "human", "human"), &quoted),
                _ => row(marked("system", "peer", "peer"), &quoted),
            };
            let blocked = row(marked(source, turn, kind), &format!("{block}{WORDS}"));
            for own in [parts, blocked] {
                assert_eq!(
                    refused(&[own.clone(), other.clone()]).is_some(),
                    is == Never,
                    "{own}"
                );
            }
        }
    }

    #[test]
    fn what_the_harness_adds_beside_a_message_refuses_only_as_the_message_itself() {
        let meta = |x: &str| row(json!({"isMeta": true}), x);
        assert_eq!(refused(&[meta(WORDS)]).as_deref(), Some("isMeta = true"));
        // Beside a row of the human with the same words it is what was added.
        let typed = row(marked("sdk", "human", "human"), WORDS);
        for rows in [[typed.clone(), meta(WORDS)], [meta(WORDS), typed]] {
            assert_eq!(refused(&rows), None, "{rows:?}");
        }
        assert_eq!(refused(&[meta(&format!("Asked for: {WORDS}"))]), None);
    }

    #[test]
    fn a_message_that_waited_is_known_by_its_words() {
        for (kind, is) in [
            ("human", Typed),
            ("peer", Never),
            ("task-notification", Never),
            ("coordinator", Never),
            ("unclassified", Undecided),
            ("", Undecided),
        ] {
            let one = waiting(kind, WORDS);
            for pid in ["p-1", ""] {
                let said = refused_as(pid, &[vec![one.clone()]], WORDS);
                assert_eq!(said.is_some(), is == Never, "{pid} {one}");
            }
            // A row with the message's own id goes before it, and one that only has the words in it says nothing.
            let typed = row(marked("sdk", "human", "human"), WORDS);
            assert_eq!(refused(&[typed, one.clone()]), None, "{one}");
            assert_eq!(
                refused(&[waiting(kind, &format!("He said: {WORDS}"))]),
                None
            );
            // A pick in the question box is no message, whatever id its call has.
            for prompt in ["toolu_1", "call_1", ""] {
                let line =
                    json!({"session": "s-1", "prompt_id": prompt, "text": WORDS, "picked": [{}]});
                let picked = refused_with(Recorded::of_line(&line), &[vec![one.clone()]]);
                assert_eq!(picked, None, "{prompt} {one}");
            }
            let mut of_an_agent = one;
            of_an_agent["isSidechain"] = json!(true);
            assert_eq!(refused(&[of_an_agent]).is_some(), is == Never);
        }
        // The hook was given the id of the prompt before, and that one can have the words among others. A row of exactly the
        // words goes before it, whoever wrote either.
        let around = format!("As I was told: {WORDS}");
        let of_the_human = row(marked("sdk", "human", "human"), &around);
        let of_a_session = row(marked("system", "peer", "peer"), &around);
        assert!(refused(&[waiting("peer", WORDS), of_the_human]).is_some());
        assert_eq!(
            read_as("p-1", &[waiting("human", WORDS), of_a_session]),
            None
        );
        let trailed = format!("{WORDS}\n<system-reminder>A note.</system-reminder>");
        for (source, turn, kind, is) in TABLE {
            let own = row(marked(source, turn, kind), &trailed);
            for rows in [
                [waiting("human", WORDS), own.clone()],
                [own, waiting("human", WORDS)],
            ] {
                assert_eq!(refused(&rows).is_some(), *is == Never, "{rows:?}");
            }
        }
        let both = [waiting("human", WORDS), waiting("peer", WORDS)];
        assert_eq!(refused(&both).as_deref(), Some("origin.kind = peer"));
    }

    /// The marks of a message that waited can stand in the row, in what is attached to it, or in both.
    #[test]
    fn a_message_that_waited_is_refused_by_a_mark_in_either_place() {
        let said = |outer: Value, inner: Value| {
            let mut v = waiting("", WORDS);
            for (k, x) in outer.as_object().unwrap() {
                v[k] = x.clone();
            }
            for (k, x) in inner.as_object().unwrap() {
                v["attachment"][k] = x.clone();
            }
            refused(&[v])
        };
        let (peer, human) = (
            json!({"origin": {"kind": "peer"}}),
            json!({"origin": {"kind": "human"}}),
        );
        assert_eq!(said(human.clone(), human.clone()), None);
        for none in [
            json!({}),
            json!({"origin": {}}),
            json!({"origin": null}),
            human.clone(),
        ] {
            for (outer, inner) in [(&peer, &none), (&none, &peer)] {
                let mark = said(outer.clone(), inner.clone());
                assert_eq!(
                    mark.as_deref(),
                    Some("origin.kind = peer"),
                    "{outer} {inner}"
                );
            }
        }
        for (mark, named) in [
            (json!({"isMeta": true}), "isMeta = true"),
            (json!({"turnOrigin": "peer"}), "turnOrigin = peer"),
            (json!({"promptSource": "system"}), "promptSource = system"),
            (
                json!({"commandMode": "task-notification"}),
                "commandMode = task-notification",
            ),
        ] {
            assert_eq!(
                said(json!({}), mark.clone()).as_deref(),
                Some(named),
                "{mark}"
            );
            assert_eq!(
                said(mark.clone(), json!({})).as_deref(),
                Some(named),
                "{mark}"
            );
        }
        assert_eq!(said(json!({}), json!({"commandMode": "prompt"})), None);
    }

    /// What the transcripts of a session with these rows say of the words, under the id that the hook was given.
    fn read_as(pid: &str, rows: &[Value]) -> Option<Untyped> {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("a")).unwrap();
        let rows: String = rows.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(tmp.path().join("a/s-1.jsonl"), rows).unwrap();
        let message = Recorded {
            session: "s-1",
            prompt: pid,
            text: WORDS,
            is_picked: false,
            is_from_thread: false,
        };
        Transcripts::below(tmp.path().into()).why_untyped(message)
    }

    #[test]
    fn words_are_typed_only_when_a_row_says_so() {
        assert_eq!(read_as("p-1", &[]), Some(Untyped::NoRow));
        let other = row(marked("sdk", "human", "human"), "The tests pass.");
        assert_eq!(read_as("p-1", &[other]), Some(Untyped::NoRow));
        for (source, turn, kind, is) in TABLE {
            let one = row(marked(source, turn, kind), WORDS);
            // The id of the row, none, and the one of another prompt, as for a message that waited.
            for pid in ["p-1", "", "p-0"] {
                let read = read_as(pid, std::slice::from_ref(&one));
                match is {
                    Typed => assert_eq!(read, None, "{one}"),
                    Never => assert!(matches!(read, Some(Untyped::Marked(_))), "{one}"),
                    Undecided => assert_eq!(read, Some(Untyped::NoMark), "{one}"),
                }
            }
            for field in NOT_TYPED {
                let mut one = one.clone();
                one[field] = json!(true);
                let read = read_as("p-1", &[one.clone()]);
                match is {
                    Typed => assert_eq!(read, None, "{one}"),
                    _ => assert!(matches!(read, Some(Untyped::Marked(_))), "{one}"),
                }
                let mut in_a_turn = waiting("human", WORDS);
                in_a_turn["attachment"][field] = json!(true);
                let read = read_as("p-1", &[in_a_turn]);
                assert_eq!(read, Some(Untyped::Marked(format!("{field} = true"))));
                one[field] = json!(false);
                assert_eq!(read_as("p-1", &[one]).is_none(), *is == Typed);
            }
        }
        // A kind that is not known is not outweighed by how the turn began.
        for origin in [json!({"kind": "new-word"}), json!({}), json!("human")] {
            let mut one = row(marked("typed", "human", ""), WORDS);
            one["origin"] = origin;
            assert_eq!(read_as("p-1", &[one]), Some(Untyped::NoMark));
        }
    }

    #[test]
    fn a_version_that_does_not_mark_what_is_typed_refuses_only_what_says_not_typed() {
        let of = |version: &str, mut v: Value| {
            v["version"] = json!(version);
            v
        };
        let news = || row(marked("system", "peer", "peer"), "The tests pass.");
        for (version, is_old) in [
            ("2.0.9", true),
            ("2.1.47", true),
            ("2.1.108", true),
            ("2.1.167", true),
            ("2.1.179", true),
            ("2.1.181", false),
            ("2.1.224", false),
            ("2.1.358", false),
            ("2.2.0", false),
            ("3.0.0-beta.1", false),
            ("a word", false),
        ] {
            let says = |rows: Vec<Value>| {
                let rows: Vec<Value> = rows.into_iter().map(|r| of(version, r)).collect();
                ["p-1", ""].map(|pid| read_as(pid, &rows))
            };
            let counts = |rows: Vec<Value>, why: Untyped| {
                let expected = (!is_old).then_some(why);
                assert_eq!(says(rows), [expected.clone(), expected], "{version}");
            };
            counts(vec![row(json!({}), WORDS)], Untyped::NoMark);
            counts(vec![row(marked("typed", "", ""), WORDS)], Untyped::NoMark);
            counts(vec![waiting("", WORDS)], Untyped::NoMark);
            // No row of the message: the others say which version runs.
            counts(vec![news()], Untyped::NoRow);
            // An older message of a session with the same words tells nothing where the human's has no mark.
            let mut sent = row(marked("system", "peer", "peer"), WORDS);
            sent["promptId"] = json!("p-0");
            let both = says(vec![sent, row(json!({}), WORDS)]);
            assert_eq!(both.map(|x| x.is_none()), [is_old, is_old], "{version}");
            for marks in [
                marked("system", "peer", "peer"),
                json!({"textNotTyped": true}),
            ] {
                let said = read_as("p-1", &[of(version, row(marks, WORDS))]);
                assert!(matches!(said, Some(Untyped::Marked(_))), "{version}");
            }
            let said = says(vec![waiting("peer", WORDS)]);
            assert!(
                said.iter().all(|x| matches!(x, Some(Untyped::Marked(_)))),
                "{version}"
            );
        }
        // The row's own version decides, and not the one that runs now.
        let old = of("2.1.108", row(json!({}), WORDS));
        assert_eq!(read_as("p-1", &[old, of("2.1.358", news())]), None);
        let updated = [of("2.1.108", news()), of("2.1.358", news())];
        assert_eq!(read_as("p-1", &updated), Some(Untyped::NoRow));
    }

    #[test]
    fn of_several_rows_with_the_same_words_and_no_id_the_last_one_decides() {
        let mut comment = waiting("human", WORDS);
        comment["attachment"]["mayNotBeTyped"] = json!(true);
        let mut sent = row(marked("system", "peer", "peer"), WORDS);
        sent["promptId"] = json!("p-8");
        let mut queued = row(marked("queued", "human", "human"), WORDS);
        queued["promptId"] = json!("p-9");
        for other in [comment, waiting("peer", WORDS), sent] {
            for typed in [waiting("human", WORDS), queued.clone()] {
                let says = |rows: &[&Value]| {
                    let rows: Vec<Value> = rows.iter().map(|r| (*r).clone()).collect();
                    read_as("p-1", &rows)
                };
                assert_eq!(says(&[&other, &typed]), None, "{other} {typed}");
                let refused = says(&[&typed, &other]);
                assert!(
                    matches!(refused, Some(Untyped::Marked(_))),
                    "{typed} {other}"
                );
                assert_eq!(says(&[&typed, &other, &typed]), None);
            }
        }
        // What the harness added beside the message, and an unmarked row that came later.
        let mut meta = row(json!({"isMeta": true}), WORDS);
        meta["promptId"] = json!("p-9");
        assert_eq!(read_as("p-1", &[queued.clone(), meta]), None);
        let mut plain = row(json!({}), WORDS);
        plain["promptId"] = json!("p-9");
        assert_eq!(read_as("p-1", &[queued, plain]), Some(Untyped::NoMark));
    }

    #[test]
    fn transcripts_in_several_folders_are_read_in_the_order_of_time() {
        let at = |time: &str, kind: &str| {
            let mut v = waiting(kind, WORDS);
            v["timestamp"] = json!(time);
            vec![v]
        };
        let (early, late) = ("2026-01-01T10:00:00Z", "2026-01-01T11:00:00Z");
        for (peer, human, never) in [(early, late, false), (late, early, true)] {
            for folders in [
                [at(peer, "peer"), at(human, "human")],
                [at(human, "human"), at(peer, "peer")],
            ] {
                assert_eq!(refused_as("p-1", &folders, WORDS).is_some(), never);
            }
        }
    }

    #[test]
    fn an_unmarked_row_from_before_an_update_lends_its_version_to_no_later_message() {
        let of = |version: &str, id: &str, said: &str| {
            let mut v = row(json!({"version": version}), said);
            v["promptId"] = json!(id);
            v
        };
        let old = of("2.1.108", "p-0", WORDS);
        let news = of("2.1.358", "p-2", "The tests pass.");
        assert_eq!(read_as("p-1", &[old.clone(), news]), Some(Untyped::NoMark));
        assert_eq!(read_as("p-1", std::slice::from_ref(&old)), None);
    }

    #[test]
    fn a_prompt_that_only_quotes_the_words_says_that_the_row_is_not_there_yet() {
        let quoted = row(
            marked("system", "peer", "peer"),
            &format!("Say: {WORDS} So."),
        );
        let read = read_as("p-1", &[quoted]).unwrap();
        assert_eq!(read, Untyped::Quoted("origin.kind = peer".to_string()));
        assert_eq!(
            read.refusal().to_string(),
            Untyped::NoRow.refusal().to_string()
        );
    }

    #[test]
    fn a_session_without_a_transcript_is_told_apart_from_a_message_without_a_row() {
        let tmp = tempfile::tempdir().unwrap();
        let message = Recorded {
            session: "s-1",
            prompt: "p-1",
            text: WORDS,
            is_picked: false,
            is_from_thread: false,
        };
        let all = Transcripts::below(tmp.path().into());
        assert_eq!(all.why_untyped(message), Some(Untyped::NoFile));
    }

    #[test]
    fn a_message_without_a_mark_is_not_made_typed_by_an_older_one_with_the_same_words() {
        let mut older = row(marked("typed", "human", "human"), WORDS);
        older["promptId"] = json!("p-0");
        let own = row(json!({}), WORDS);
        assert_eq!(read_as("p-1", &[older, own]), Some(Untyped::NoMark));
    }

    #[test]
    fn a_message_of_the_human_that_quotes_the_words_does_not_make_them_typed() {
        let quoted = format!("Is this so: {WORDS}");
        let quoted = row(marked("typed", "human", "human"), &quoted);
        assert_eq!(read_as("p-1", &[quoted]), Some(Untyped::NoRow));
        let behind = format!("{WORDS}\n<system-reminder>A note.</system-reminder>");
        let behind = row(marked("typed", "human", "human"), &behind);
        assert_eq!(read_as("p-1", &[behind]), None);
    }

    #[test]
    fn a_slash_command_other_line_ends_and_messages_that_arrive_as_one_are_known() {
        let typed = |x: &str| row(marked("typed", "human", "human"), x);
        let text = |words: &str, said: &str| {
            let found = of_any_prompt(&format!("{}\n", typed(said)));
            let message = Recorded {
                session: "s-1",
                prompt: "p-1",
                text: words,
                is_picked: false,
                is_from_thread: false,
            };
            why_untyped(message, |ask| match ask {
                Ask::OfPrompt(_) => Vec::new(),
                Ask::OfAnyPrompt | Ask::WithATool => found.clone(),
            })
        };
        let command = "<command-message>go</command-message>\n<command-name>/go</command-name>\n<command-args>on now</command-args>";
        assert_eq!(text("/go on now", command), None);
        assert_eq!(text("/go off", command), Some(Untyped::NoRow));
        assert_eq!(text("One.\r\nTwo.", "One.\nTwo.\n"), None);
        for words in ["One.", "Two.\nThree.", "One.\nTwo.\nThree."] {
            assert_eq!(text(words, "One.\nTwo.\nThree."), None, "{words}");
        }
        for words in ["One", "One.\nThree.", "", " "] {
            let read = text(words, "One.\nTwo.\nThree.");
            assert_eq!(read, Some(Untyped::NoRow), "{words}");
        }
    }

    /// One reader answers for several messages and sessions, whichever file it read last.
    #[test]
    fn one_reader_answers_for_several_messages() {
        let tmp = tempfile::tempdir().unwrap();
        for (folder, session, marks) in [
            ("a", "s-1", marked("sdk", "human", "human")),
            ("b", "s-1", marked("system", "peer", "peer")),
            ("a", "s-2", marked("sdk", "human", "human")),
        ] {
            let dir = tmp.path().join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join(format!("{session}.jsonl")),
                format!("{}\n", row(marks, WORDS)),
            )
            .unwrap();
        }
        let all = Transcripts::below(tmp.path().into());
        for (session, never) in [
            ("s-1", true),
            ("s-2", false),
            ("s-1", true),
            ("s-3", false),
            ("s-1", true),
        ] {
            let message = Recorded {
                session,
                prompt: "p-1",
                text: WORDS,
                is_picked: false,
                is_from_thread: false,
            };
            assert_eq!(all.marked_untyped(message).is_some(), never, "{session}");
        }
    }

    #[test]
    fn a_session_is_named_before_the_harness() {
        let rows = [
            row(marked("system", "", ""), WORDS),
            row(marked("system", "peer", "peer"), WORDS),
        ];
        assert!(refused(&rows).is_some_and(|m| is_peer_mark(&m)));
    }
}
