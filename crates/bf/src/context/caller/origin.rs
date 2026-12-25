//! Who sent a message, as the harness marked its row in the transcript.

mod held;

use crate::state::fold::Turn;
use crate::store::Project;
use crate::words::host::typed_words;
use held::{Ask, Held};
use serde_json::Value;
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

/// The marks that say the harness itself wrote it. It spells some with `_` and some with `-`.
const OF_THE_HARNESS: &[&str] = &[
    "task-notification",
    "auto-continuation",
    "scheduled",
    "system",
];

/// A message as a log holds it.
#[derive(Clone, Copy)]
pub struct Recorded<'a> {
    pub session: &'a str,
    /// The id of the prompt, empty where the harness gave none.
    pub prompt: &'a str,
    pub text: &'a str,
    /// It was picked in a question box, so it never waited as a message.
    pub is_picked: bool,
}

impl<'a> Recorded<'a> {
    /// The message of a line of a log.
    pub fn of_line(line: &'a Value) -> Recorded<'a> {
        let text = |k: &str| line[k].as_str().unwrap_or("");
        Recorded {
            session: text("session"),
            prompt: text("prompt_id"),
            text: text("text"),
            is_picked: line["picked"].is_array(),
        }
    }

    pub fn of_turn(turn: &'a Turn) -> Recorded<'a> {
        Recorded {
            session: &turn.session,
            prompt: &turn.prompt,
            text: &turn.text,
            is_picked: turn.picked,
        }
    }
}

/// The transcripts of the harness, as one command reads them. They are long, and a command asks for several messages of one
/// session, so what was read is held: the text read last, and of the others what the coming messages need.
pub struct Transcripts {
    /// The folder that holds a folder for each project.
    root: PathBuf,
    held: RefCell<Held>,
}

impl Transcripts {
    pub fn of(p: &Project) -> Transcripts {
        Transcripts::below(expand_home(&p.policy.human.transcript_root).into())
    }

    fn below(root: PathBuf) -> Transcripts {
        let held = RefCell::default();
        Transcripts { root, held }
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

    /// The mark by which the harness says that this recorded message was not typed: written by the harness itself or
    /// sent by another session. The prompt hook mostly runs before the row is written, so the row is read again when
    /// the words are used. `None` when no row says so, which decides nothing: a mark that is not known to say "not the
    /// human" refuses nobody's words.
    ///
    /// Rows are asked in two steps, in every folder, and the second only when the first decides nothing. Among those of one
    /// step, one that says "not typed" wins over one that says "typed", in whatever order they stand.
    ///
    /// 1. Those with the id of the prompt and exactly the words. The harness can give the messages of the human and of a
    ///    session one id, so a row with other words says nothing.
    /// 2. Those of messages that waited while Claude worked, with exactly the words, and those with the id that have more
    ///    around the words. The first have no id, so an old one of the human does not outweigh one of the second.
    pub fn not_typed(&self, message: Recorded) -> Option<String> {
        let session = message.session;
        let plain = |s: &str| !s.is_empty() && !s.contains(['/', '\\']) && !s.starts_with('.');
        if !plain(session) {
            return None;
        }
        let name = name_of(session);
        let folders = std::fs::read_dir(&self.root).ok()?.flatten();
        let files: Vec<PathBuf> = folders.map(|e| e.path().join(&name)).collect();
        mark_of(message, |ask| self.rows(&files, ask))
    }

    /// Whether the transcript marks a recorded message as sent by another session.
    pub fn sent_by_another_session(&self, message: Recorded) -> bool {
        self.not_typed(message)
            .is_some_and(|mark| is_peer_mark(&mark))
    }

    fn rows(&self, files: &[PathBuf], ask: Ask) -> Vec<Row> {
        let mut held = self.held.borrow_mut();
        files.iter().flat_map(|f| held.rows(f, ask)).collect()
    }
}

/// What the rows of a message say in the two steps of [`Transcripts::not_typed`].
fn mark_of(message: Recorded, mut rows_of: impl FnMut(Ask) -> Vec<Row>) -> Option<String> {
    let text = message.text;
    let rows = rows_of(Ask::OfPrompt(message.prompt));
    let mut waited = || match message.is_picked {
        true => Vec::new(),
        false => rows_of(Ask::Waited),
    };
    let found = exactly(&rows, text).or_else(|| {
        let around = said_by(rows.iter().filter(|r| r.contains(text)));
        strongest([exactly(&waited(), text), around])
    });
    match found? {
        Origin::Host(mark) => Some(mark),
        Origin::Human => None,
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
}

impl Row {
    /// The marks stand in the row, in what is attached to it, or in both. None for a row without a text.
    fn of(v: &Value, content: &Value) -> Option<Row> {
        let texts = match content {
            Value::String(x) => vec![x.clone()],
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
        Some(Row {
            texts,
            marks: marks.collect(),
            is_meta: places.iter().any(|x| x["isMeta"] == true),
            is_aside: v["isCompactSummary"] == true || v["isSidechain"] == true,
        })
    }

    /// Whether the row or one of its texts is these words, without the blocks that the harness puts in front.
    fn is(&self, words: &str) -> bool {
        let words = typed_words(words).trim();
        let is = |said: &str| typed_words(said).trim() == words;
        is(&self.texts.join("\n")) || self.texts.iter().any(|x| is(x))
    }

    fn contains(&self, words: &str) -> bool {
        self.texts.join("\n").contains(words.trim())
    }

    fn says(&self) -> Option<Origin> {
        let has =
            |field: &str, mark: &str| self.marks.iter().any(|(f, x)| *f == field && x == mark);
        let is_human_kind = has(KIND, "human");
        let named = |known: &[&str]| {
            // The kind of the message itself says more than how its turn began.
            let counts = |field: &str| field != TURN || !is_human_kind;
            let is_of = |x: &str| known.contains(&x.replace('_', "-").as_str());
            let mut all = self.marks.iter();
            all.find(|(field, x)| counts(field) && is_of(x))
                .map(|(field, x)| Origin::Host(format!("{field} = {x}")))
        };
        let is_human = is_human_kind || has(TURN, "human") || has(SOURCE, "typed");
        // The mark of another session says more than that the message was not typed, so it is named first.
        named(OF_A_SESSION)
            .or_else(|| named(OF_THE_HARNESS))
            .or_else(|| (is_human && !self.is_aside).then_some(Origin::Human))
    }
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

/// What the rows with exactly these words say. The harness marks what it adds beside a message as `isMeta`, and that can have the
/// words of the human, so this mark counts only here and when no other one decides.
fn exactly(rows: &[Row], words: &str) -> Option<Origin> {
    let own = || rows.iter().filter(|r| r.is(words));
    let meta = || Origin::Host("isMeta = true".to_string());
    said_by(own()).or_else(|| own().any(|r| r.is_meta).then(meta))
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

/// The rows of the messages that waited. They name no prompt.
fn waited(text: &str) -> Vec<Row> {
    let all = lines_with(text, WAITED).filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let own = all.filter(|v| v["type"] == "attachment" && v["attachment"]["type"] == WAITED);
    own.filter_map(|v| Row::of(&v, &v["attachment"]["prompt"]))
        .collect()
}

/// Whether a mark of a transcript row (`Transcripts::not_typed`) says that another session sent the message, and not that the
/// harness wrote it.
pub(crate) fn is_peer_mark(mark: &str) -> bool {
    mark.ends_with("= peer") || mark.ends_with("= coordinator")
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
        Transcripts::below(tmp.path().into()).not_typed(message)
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
        ("typed", "", "", Typed),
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
        for (source, turn, kind, is) in [TABLE[0], TABLE[4]] {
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
        // Beside a row of the id that has more around the words, whichever says "not typed" decides.
        let around = format!("As I was told: {WORDS}");
        let of_the_human = row(marked("sdk", "human", "human"), &around);
        let of_a_session = row(marked("system", "peer", "peer"), &around);
        assert!(refused(&[waiting("peer", WORDS), of_the_human]).is_some());
        assert!(refused(&[waiting("human", WORDS), of_a_session]).is_some());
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
            };
            assert_eq!(all.not_typed(message).is_some(), never, "{session}");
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
