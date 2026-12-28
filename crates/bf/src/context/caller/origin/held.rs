//! What one command holds of the transcripts that it reads.
//!
//! One session can have a transcript in several folders, and then each message asks each of them. A transcript is long, so
//! the text of one alone is held. When the next one is read, the rows that the coming messages need are taken out of the
//! text before it goes, and they answer until the file changes.

use super::{of_any_prompt, of_prompt, with_a_tool, Row};
use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SECOND: i128 = 1_000_000_000;
/// How long a file must have been left alone before it is known again by its stamp: longer than a tick of the clock that the
/// disk writes times with. A disk that writes whole seconds has a longer tick.
const LEFT_ALONE: i128 = SECOND / 20;
const LEFT_ALONE_IN_SECONDS: i128 = 2 * SECOND;

/// What tells that a file is the one that was read, with nothing written since.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    device: u64,
    inode: u64,
    length: u64,
    changed: i128,
    modified: i128,
}

impl Stamp {
    fn of(m: &Metadata) -> Stamp {
        let time = |s: i64, ns: i64| i128::from(s) * SECOND + i128::from(ns);
        Stamp {
            device: m.dev(),
            inode: m.ino(),
            length: m.len(),
            changed: time(m.ctime(), m.ctime_nsec()),
            modified: time(m.mtime(), m.mtime_nsec()),
        }
    }

    /// Whether a later write would show in the stamp. One in the same tick of the clock as the last would not.
    fn shows_a_write(&self, now: i128) -> bool {
        let in_seconds = self.changed % SECOND == 0 && self.modified % SECOND == 0;
        let long = match in_seconds {
            true => LEFT_ALONE_IN_SECONDS,
            false => LEFT_ALONE,
        };
        self.changed.max(self.modified) + long < now
    }
}

/// Which rows of a transcript are asked for.
#[derive(Clone, Copy)]
pub(super) enum Ask<'a> {
    OfPrompt(&'a str),
    OfAnyPrompt,
    /// Those that hold the answer of a tool too. No word is judged by them.
    WithATool,
}

/// The rows of one transcript that were asked for, or will be.
#[derive(Default)]
struct Rows {
    of_prompts: HashMap<String, Vec<Row>>,
    of_any_prompt: Option<Vec<Row>>,
    with_a_tool: Option<Vec<Row>>,
}

impl Rows {
    fn get(&self, ask: Ask) -> Option<Vec<Row>> {
        match ask {
            Ask::OfPrompt(id) => self.of_prompts.get(id).cloned(),
            Ask::OfAnyPrompt => self.of_any_prompt.clone(),
            Ask::WithATool => self.with_a_tool.clone(),
        }
    }

    /// The same, looked for in the text when it was not asked for before.
    fn find(&mut self, ask: Ask, text: &str) -> &[Row] {
        match ask {
            Ask::OfPrompt(id) => {
                if !self.of_prompts.contains_key(id) {
                    self.of_prompts.insert(id.to_string(), of_prompt(text, id));
                }
                &self.of_prompts[id]
            }
            Ask::OfAnyPrompt => self
                .of_any_prompt
                .get_or_insert_with(|| of_any_prompt(text)),
            Ask::WithATool => self.with_a_tool.get_or_insert_with(|| with_a_tool(text)),
        }
    }
}

/// A transcript as it was read. One without a stamp is read again.
struct Transcript {
    stamp: Option<Stamp>,
    rows: Rows,
}

#[derive(Default)]
pub(super) struct Held {
    /// The messages that will be asked about: the name of the transcript and the id of the prompt.
    coming: HashSet<(String, String)>,
    /// The file asked last. While no other one is asked it counts as it was then.
    last: Option<PathBuf>,
    read: HashMap<PathBuf, Transcript>,
    /// The one text that is held, and its file.
    text: Option<(PathBuf, String)>,
    #[cfg(test)]
    pub(super) reads: usize,
}

impl Held {
    pub(super) fn expect(&mut self, name: String, prompt: &str) {
        self.coming.insert((name, prompt.to_string()));
    }

    /// The rows of a file as it is now. None for one that is not there.
    pub(super) fn rows(&mut self, file: &Path, ask: Ask) -> Vec<Row> {
        if self.last.as_deref() != Some(file) {
            let now = match std::fs::metadata(file) {
                Ok(m) if m.is_file() => Stamp::of(&m),
                _ => return Vec::new(),
            };
            self.last = Some(file.into());
            let is_as_read = |t: &Transcript| t.stamp.as_ref() == Some(&now);
            if !self.read.get(file).is_some_and(is_as_read) {
                self.read_again(file);
            }
        }
        if let Some(rows) = self.read.get(file).and_then(|t| t.rows.get(ask)) {
            return rows;
        }
        // Nobody said that these would be asked for, and the text is gone.
        if self.text.as_ref().is_none_or(|(of, _)| of != file) {
            self.read_again(file);
        }
        match (self.read.get_mut(file), &self.text) {
            (Some(t), Some((_, text))) => t.rows.find(ask, text).to_vec(),
            _ => Vec::new(),
        }
    }

    fn read_again(&mut self, file: &Path) {
        self.read.remove(file);
        // The one before goes first, so that two long texts are never held at once.
        let buffer = self.let_go();
        #[cfg(test)]
        {
            self.reads += 1;
        }
        match read(file, buffer) {
            Some((stamp, text)) => {
                let rows = Rows::default();
                self.read.insert(file.into(), Transcript { stamp, rows });
                self.text = Some((file.into(), text));
            }
            None => self.last = None,
        }
    }

    /// Lets the text go, and keeps the rows that will be asked for. Gives its memory for the next text.
    fn let_go(&mut self) -> Vec<u8> {
        let Some((file, text)) = self.text.take() else {
            return Vec::new();
        };
        if let Some(t) = self.read.get_mut(&file).filter(|t| t.stamp.is_some()) {
            let name = file.file_name().map(|n| n.to_string_lossy());
            for (_, id) in self
                .coming
                .iter()
                .filter(|(of, _)| Some(&**of) == name.as_deref())
            {
                t.rows.find(Ask::OfPrompt(id), &text);
            }
            t.rows.find(Ask::OfAnyPrompt, &text);
        }
        text.into_bytes()
    }
}

/// The text of a file, with a stamp when that is sure to be the one of this text.
fn read(file: &Path, mut buffer: Vec<u8>) -> Option<(Option<Stamp>, String)> {
    buffer.clear();
    let started = SystemTime::now().duration_since(UNIX_EPOCH);
    let started = started.map_or(0, |d| d.as_nanos() as i128);
    let mut open = File::open(file).ok()?;
    let before = Stamp::of(&open.metadata().ok()?);
    buffer.reserve(before.length as usize);
    open.read_to_end(&mut buffer).ok()?;
    let after = Stamp::of(&open.metadata().ok()?);
    let sure =
        before == after && before.length == buffer.len() as u64 && before.shows_a_write(started);
    Some((sure.then_some(before), super::text_of(buffer)))
}

#[cfg(test)]
mod tests {
    use super::super::{Recorded, Transcripts, Untyped};
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::io::Write;

    /// The reader of before: it held the text read last and nothing else.
    #[derive(Default)]
    struct Before(Option<(PathBuf, String)>);

    impl Before {
        fn rows(&mut self, file: &Path, ask: Ask) -> Vec<Row> {
            if self.0.as_ref().is_none_or(|(at, _)| at != file) {
                if !file.is_file() {
                    return Vec::new();
                }
                self.0 = None;
                self.0 = super::super::read(file).map(|text| (file.into(), text));
            }
            let text = self.0.as_ref().map_or("", |(_, text)| text);
            match ask {
                Ask::OfPrompt(id) => of_prompt(text, id),
                Ask::OfAnyPrompt => of_any_prompt(text),
                Ask::WithATool => with_a_tool(text),
            }
        }
    }

    /// Numbers that look random and are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    const PROMPTS: [&str; 5] = ["p-1", "p-2", "p-3", "p-4", ""];

    /// A row of some message, of the human, of a session or without a mark. All rows are equally long, so a file can be
    /// written anew with other words and the same length.
    fn line(dice: &mut Dice) -> String {
        let kind = ["human", "peer.", "other"][dice.below(3) as usize].trim_end_matches('.');
        let words = ["Yes, go.", "No, stop"][dice.below(2) as usize];
        let id = PROMPTS[dice.below(4) as usize];
        let v = match dice.below(4) {
            0 => json!({"type": "attachment", "attachment": {"type": super::super::WAITED,
                "prompt": words, "origin": {"kind": kind}}}),
            _ => json!({"type": "user", "promptId": id, "origin": {"kind": kind},
                "message": {"role": "user", "content": words}}),
        };
        format!("{v:<190}\n")
    }

    fn lines(dice: &mut Dice) -> String {
        (0..1 + dice.below(5)).map(|_| line(dice)).collect()
    }

    struct Case {
        _root: tempfile::TempDir,
        files: Vec<PathBuf>,
        old: Before,
        new: Held,
        /// The same through the question of the engine: each with its own old reader for all folders.
        whole: Transcripts,
        whole_old: Before,
    }

    impl Case {
        fn new(dice: &mut Dice) -> Case {
            let root = tempfile::tempdir().unwrap();
            let mut files = Vec::new();
            for folder in 0..1 + dice.below(3) {
                let file = root.path().join(format!("project-{folder}/s-1.jsonl"));
                fs::create_dir(file.parent().unwrap()).unwrap();
                fs::write(&file, lines(dice)).unwrap();
                files.push(file);
            }
            let mut new = Held::default();
            for id in PROMPTS {
                new.expect("s-1.jsonl".to_string(), id);
            }
            let asked = PROMPTS.iter().map(|id| message(id, ""));
            let whole = Transcripts::below(root.path().into()).expecting(asked);
            let (old, whole_old) = Default::default();
            Case {
                _root: root,
                files,
                old,
                new,
                whole,
                whole_old,
            }
        }

        /// Something happens to one of the files, as a session or a person could do it.
        fn happens(&self, dice: &mut Dice) {
            let file = &self.files[dice.below(self.files.len() as u64) as usize];
            let length = fs::metadata(file).map_or(0, |m| m.len());
            let same = |dice: &mut Dice| (0..length / 191).map(|_| line(dice)).collect::<String>();
            match dice.below(6) {
                0 | 1 => {
                    let open = fs::OpenOptions::new().append(true).create(true).open(file);
                    open.unwrap().write_all(lines(dice).as_bytes()).unwrap();
                }
                // Another file takes its place, as long as the one before.
                2 => {
                    let beside = file.with_extension("new");
                    fs::write(&beside, same(dice)).unwrap();
                    fs::rename(beside, file).unwrap();
                }
                // Written over where it is, as long as before and with the time of before.
                3 => {
                    let was = fs::metadata(file).and_then(|m| m.modified());
                    fs::write(file, same(dice)).unwrap();
                    if let Ok(was) = was {
                        let open = fs::OpenOptions::new().write(true).open(file).unwrap();
                        open.set_modified(was).unwrap();
                    }
                }
                4 => fs::write(file, lines(dice)).unwrap(),
                _ => {
                    let _ = fs::remove_file(file);
                }
            }
        }

        fn asks(&mut self, dice: &mut Dice) {
            for _ in 0..1 + dice.below(8) {
                let ask = match dice.below(4) {
                    0 => Ask::OfAnyPrompt,
                    _ => Ask::OfPrompt(PROMPTS[dice.below(5) as usize]),
                };
                for file in &self.files {
                    assert_eq!(self.new.rows(file, ask), self.old.rows(file, ask));
                }
                let id = PROMPTS[dice.below(5) as usize];
                let words = ["Yes, go.", "No, stop", "go"][dice.below(3) as usize];
                let old = |ask: Ask| {
                    let old = &mut self.whole_old;
                    let folders = fs::read_dir(self._root.path()).unwrap().flatten();
                    let files = folders.map(|e| e.path().join("s-1.jsonl"));
                    files.flat_map(|f| old.rows(&f, ask)).collect::<Vec<Row>>()
                };
                let old = super::super::why_untyped(message(id, words), old);
                // A file that is gone is told apart by the engine alone.
                let new = self.whole.why_untyped(message(id, words));
                let new = new.map(|x| match x {
                    Untyped::NoFile => Untyped::NoRow,
                    x => x,
                });
                assert_eq!(new, old);
            }
        }
    }

    fn message<'a>(prompt: &'a str, text: &'a str) -> Recorded<'a> {
        Recorded {
            session: "s-1",
            prompt,
            text,
            is_picked: false,
            is_from_thread: false,
        }
    }

    fn leave_alone() {
        std::thread::sleep(std::time::Duration::from_millis(80));
    }

    /// The rows and the answers are those of the reader of before, whatever happens to the files between two questions.
    #[test]
    fn it_answers_as_the_reader_of_before_while_files_grow_go_and_are_replaced() {
        let mut dice = Dice(7);
        let mut cases: Vec<Case> = (0..300).map(|_| Case::new(&mut dice)).collect();
        for round in 0..12 {
            // Each second round the files are so new that their times say nothing.
            if round % 2 == 0 {
                leave_alone();
            }
            for case in &mut cases {
                case.asks(&mut dice);
                for _ in 0..dice.below(3) {
                    case.happens(&mut dice);
                }
                case.asks(&mut dice);
            }
        }
        let reads: usize = cases.iter().map(|c| c.new.reads).sum();
        assert!(reads > 1_000, "{reads}");
    }

    #[test]
    fn each_folder_is_read_once_for_many_messages_and_again_when_its_file_changes() {
        let mut dice = Dice(1);
        let mut case = Case::new(&mut dice);
        while case.files.len() != 2 {
            case = Case::new(&mut dice);
        }
        leave_alone();
        let ask_all = |case: &mut Case| {
            for id in PROMPTS {
                for ask in [Ask::OfPrompt(id), Ask::OfAnyPrompt] {
                    for file in &case.files {
                        assert_eq!(case.new.rows(file, ask), case.old.rows(file, ask));
                    }
                }
            }
            case.new.reads
        };
        assert_eq!(ask_all(&mut case), 2);
        assert_eq!(ask_all(&mut case), 2);
        let row = line(&mut dice);
        let open = fs::OpenOptions::new().append(true).open(&case.files[0]);
        open.unwrap().write_all(row.as_bytes()).unwrap();
        leave_alone();
        assert_eq!(ask_all(&mut case), 3);
    }

    #[test]
    fn a_stamp_is_trusted_only_when_a_later_write_would_show() {
        let of = |changed: i128, modified: i128| Stamp {
            device: 1,
            inode: 1,
            length: 1,
            changed,
            modified,
        };
        let now = 1_000 * SECOND;
        assert!(of(now - SECOND + 1, now - SECOND).shows_a_write(now));
        assert!(!of(now - 1, now - SECOND).shows_a_write(now));
        assert!(!of(now - SECOND, now + 1).shows_a_write(now));
        // Whole seconds alone tell of a disk that writes no parts of them.
        assert!(!of(now - SECOND, now - SECOND).shows_a_write(now));
        assert!(of(now - 3 * SECOND, now - 3 * SECOND).shows_a_write(now));
    }
}
