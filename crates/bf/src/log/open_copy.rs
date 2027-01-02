//! The copies of what no commit holds yet: the last lines of each log, and each receipt. `git reset --hard`, a forced
//! checkout, a stash and `git clean` can take those away, so they lie in git's own folder too, which none of these
//! commands touches.
//!
//! The copy of a log grows with it. Its first line is the last one that a commit held, so that the next line follows what
//! is there. Nothing is put back by itself: `bf log --bring-back` does it, and the seals say which lines fit.

use super::load::Log;
use super::tail::check_tail;
use crate::gitx;
use crate::project::factory::{repository, Factory};
use crate::project::kept;
use crate::refusal::R;
use crate::store::head::{read_head_at, Place, WORKSPACE_WORD};
use crate::store::shape::last_line;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How the name of such a copy begins. Those that a step makes before it writes over a file begin in another way: nothing
/// writes to them again.
const OPEN: &str = "bf-open-";
const LOG: &str = "events.jsonl";

/// How long the look for what a commit holds waits for a log that another command writes, in milliseconds. What it does
/// not get to stays for the next command.
const WAIT_MS: u64 = 500;

/// Whether this process wrote such a copy.
static WROTE: AtomicBool = AtomicBool::new(false);

/// What a copy is of.
#[derive(Clone, Debug)]
pub enum Of {
    Log(Place),
    /// The receipt with this id.
    Receipt(String),
}

/// One copy: the file, and the project opened on the intent that it belongs to.
#[derive(Clone, Debug)]
pub struct Copy {
    pub file: PathBuf,
    pub p: Project,
    pub of: Of,
}

impl Copy {
    /// The place of the log that it is a copy of.
    pub fn log(&self) -> Option<Place> {
        match self.of {
            Of::Log(place) => Some(place),
            Of::Receipt(_) => None,
        }
    }

    /// Where the file lies that it is a copy of.
    pub fn place(&self) -> PathBuf {
        match &self.of {
            Of::Log(place) => place.log_path(&self.p),
            Of::Receipt(id) => receipt_file(&self.p, id),
        }
    }

    /// The same as a path below the project's folder.
    pub fn shown(&self) -> String {
        self.p.layout.root_relative(&self.place())
    }
}

fn receipt_file(p: &Project, id: &str) -> PathBuf {
    p.receipts_dir().join(format!("{id}.toml"))
}

/// Git's folder, and how the names of the copies of this project begin there: two projects can lie in one repository. None
/// without a repository, where nothing takes a file away behind the engine's back.
fn names(p: &Project) -> Option<(PathBuf, String)> {
    let (_, git, prefix) = repository(&p.root)?;
    let of = [p.config.project_id.as_str(), &prefix].join("\n");
    let of = util::sha256_hex(of.as_bytes());
    Some((git, format!("{OPEN}{}-", &of[..8])))
}

fn file_of(p: &Project, of: &Of) -> Option<PathBuf> {
    let (git, begin) = names(p)?;
    // No name of a space, an intent or a receipt holds a dot.
    let intent = || format!("{}.{}", p.space(), p.intent());
    let name = match of {
        Of::Log(Place::Workspace) => format!("{WORKSPACE_WORD}.{LOG}"),
        Of::Log(Place::Intent) => format!("{}.{LOG}", intent()),
        Of::Receipt(id) => format!("{}.{id}.toml", intent()),
    };
    Some(git.join([begin, name].concat()))
}

/// The copy of the log of a place, whether or not it is there.
pub(crate) fn of_log(p: &Project, place: Place) -> Option<PathBuf> {
    file_of(p, &Of::Log(place))
}

/// Every copy of this project.
pub fn all(p: &Project) -> Vec<Copy> {
    let Some((git, begin)) = names(p) else {
        return Vec::new();
    };
    let read = |file: PathBuf| {
        let name = file.file_name()?.to_str()?.to_string();
        let name = name.strip_prefix(&begin)?;
        if name == format!("{WORKSPACE_WORD}.{LOG}") {
            let (p, of) = (p.clone(), Of::Log(Place::Workspace));
            return Some(Copy { file, p, of });
        }
        let mut parts = name.splitn(3, '.');
        let (space, intent, last) = (parts.next()?, parts.next()?, parts.next()?);
        let of = match last.strip_suffix(".toml") {
            _ if last == LOG => Of::Log(Place::Intent),
            Some(id) if crate::base::names::safe_name(id).is_some() => Of::Receipt(id.to_string()),
            _ => return None,
        };
        let p = p.clone().with_intent(space, intent).ok()?;
        Some(Copy { file, p, of })
    };
    let files = fs::read_dir(git).into_iter().flatten().flatten();
    let mut all: Vec<Copy> = files.filter_map(|e| read(e.path())).collect();
    all.sort_by(|a, b| a.file.cmp(&b.file));
    all
}

/// The seal that a line had before any join moved it.
fn first_seal(line: &Value) -> Option<&str> {
    line[super::kinds::lead::FIRST_SEAL]
        .as_str()
        .or(line["h"].as_str())
}

fn seals(text: &[u8]) -> BTreeSet<String> {
    let text = String::from_utf8_lossy(text);
    let seal = |l: &str| {
        let line: Value = serde_json::from_str(l).ok()?;
        first_seal(&line).map(str::to_string)
    };
    text.lines().filter_map(seal).collect()
}

fn bytes(file: &Path) -> std::io::Result<Vec<u8>> {
    match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        read => read,
    }
}

/// Whether the file is one of its own. Anybody who can write in git's folder can put a link there, by either kind, and a
/// line added through it would go into another file, the log itself for one.
fn is_no_link(copy: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(copy).is_ok_and(|m| m.is_file() && m.nlink() == 1)
}

/// Whether the last line of the copy is the one with this seal, and whole.
fn ends_at(copy: &Path, seal: &str) -> bool {
    let last = || {
        let mut f = fs::File::open(copy).ok()?;
        std::io::Seek::seek(&mut f, std::io::SeekFrom::End(-1)).ok()?;
        let mut end = [0u8; 1];
        f.read_exact(&mut end).ok()?;
        let line: Value = serde_json::from_str(&last_line(copy)?).ok()?;
        (end[0] == b'\n').then(|| line["h"] == seal)
    };
    !seal.is_empty() && is_no_link(copy) && last() == Some(true)
}

/// The lines `text` were written to the log of `place` behind the one with the seal `last`. Its lock is held. A copy that
/// cannot be written stops nothing, and `bf doctor` says it.
pub(super) fn follow(p: &Project, place: Place, last: &str, text: &str) {
    let Some(copy) = of_log(p, place) else {
        return;
    };
    let add = || -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new().append(true).open(&copy)?;
        crate::base::crash::write(&mut f, text.as_bytes(), "open_copy")
    };
    let _ = match ends_at(&copy, last) {
        true => add().map_err(Into::into),
        false => make_anew(p, place, &copy),
    };
    WROTE.store(true, Ordering::Relaxed);
}

/// Make the copy again from the whole log. What a commit holds of it goes with the next look (`tidy`).
fn make_anew(p: &Project, place: Place, copy: &Path) -> R<()> {
    let log = bytes(&place.log_path(p))?;
    let old = bytes(copy)?;
    keep_what_the_log_lacks(p, place, &old, &log)?;
    Ok(util::atomic_write(copy, &log)?)
}

/// Lines of a copy that the log lacks are nowhere else, so they get a copy that no command writes over.
fn keep_what_the_log_lacks(p: &Project, place: Place, copy: &[u8], log: &[u8]) -> R<()> {
    match seals(copy).is_subset(&seals(log)) {
        true => Ok(()),
        false => kept::keep_open(p, &p.layout.root_relative(&place.log_path(p)), copy),
    }
}

/// Copy a receipt that was just written. One that cannot be copied stops nothing.
pub(crate) fn receipt(p: &Project, id: &str) {
    let Some(copy) = file_of(p, &Of::Receipt(id.to_string())) else {
        return;
    };
    let keep = || -> R<()> {
        let file = receipt_file(p, id);
        let (now, old) = (fs::read(&file)?, bytes(&copy)?);
        // The number of one that is gone was given again.
        if !old.is_empty() && old != now {
            kept::keep_open(p, &p.layout.root_relative(&file), &old)?;
        }
        Ok(util::atomic_write(&copy, &now)?)
    };
    let _ = keep();
    WROTE.store(true, Ordering::Relaxed);
}

/// The human took the log of `place` as it stands, and it lies there so: its copy goes, and with the log of an intent
/// those of its receipts that are not here. Lines of the copy that the log lacks are kept under a name that the command
/// says, because one of them can be a word of the human that no text told of. Where that fails the copy stays.
pub(crate) fn forget(p: &Project, place: Place) {
    if let Some(copy) = of_log(p, place) {
        let goes = || -> R<()> {
            keep_what_the_log_lacks(p, place, &bytes(&copy)?, &bytes(&place.log_path(p))?)?;
            Ok(fs::remove_file(&copy)?)
        };
        let _ = goes();
    }
    if place == Place::Intent {
        let is_ours = |c: &Copy| (c.p.space(), c.p.intent()) == (p.space(), p.intent());
        for copy in gone(p).iter().filter(|c| is_ours(c)) {
            drop_copy(copy);
        }
    }
}

/// Throw a copy away.
pub(crate) fn drop_copy(copy: &Copy) {
    let _ = fs::remove_file(&copy.file);
}

/// Whether this process wrote a copy, so that a look for what a commit holds is worth its git call.
pub fn is_written() -> bool {
    WROTE.load(Ordering::Relaxed)
}

/// Throw away what the state branch here holds byte for byte, or the commit that is checked out before a state branch is
/// named. Of the copy of a log its last line that a commit holds stays. Whatever goes wrong leaves the copies as they are.
pub fn tidy(p: &Project) {
    let all = all(p);
    if all.is_empty() || crate::reader::is_reader(p) {
        return;
    }
    let _cap = crate::lock::cap_wait(WAIT_MS);
    for (copy, held) in all.iter().zip(held(p, &all).unwrap_or_default()) {
        let Some(held) = held.filter(|held| !held.is_empty()) else {
            continue;
        };
        let _ = match &copy.of {
            Of::Receipt(_) => drop_receipt(copy, &held),
            Of::Log(place) => shorten(copy, *place, &held),
        };
    }
}

fn drop_receipt(copy: &Copy, held: &[u8]) -> R<()> {
    if fs::read(&copy.file)? == held {
        fs::remove_file(&copy.file)?;
    }
    Ok(())
}

/// Take the lines away that `held` ends with, all but the last of them.
fn shorten(copy: &Copy, place: Place, held: &[u8]) -> R<()> {
    let _lock = place.lock(&copy.p)?;
    let text = fs::read(&copy.file)?;
    let Some(from) = joint(&text, held) else {
        return Ok(());
    };
    Ok(util::atomic_write(&copy.file, &text[from..])?)
}

/// Where the last line of `held` begins in `text`, when it is not the first one there and `held` ends with everything up to
/// it.
fn joint(text: &[u8], held: &[u8]) -> Option<usize> {
    let whole = held.strip_suffix(b"\n")?;
    let begin = whole
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    let last = &held[begin..];
    let mut at = 0;
    for line in text.split_inclusive(|b| *b == b'\n') {
        if line == last {
            return (at > 0 && held.ends_with(&text[..at + line.len()])).then_some(at);
        }
        at += line.len();
    }
    None
}

/// What the state branch here holds of the file of each copy, from one git call.
fn held(p: &Project, all: &[Copy]) -> R<Vec<Option<Vec<u8>>>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Vec::new());
    };
    let of = f
        .state_branch()
        .map_or("HEAD".to_string(), |b| format!("refs/heads/{b}"));
    let asked: String = all
        .iter()
        .map(|c| format!("{of}:{}{}\n", f.prefix, c.shown()))
        .collect();
    let mut out = Vec::new();
    gitx::stream(&f.top, &["cat-file", "--batch"], asked, |from| {
        for _ in all {
            out.push(next_blob(from)?);
        }
        Ok(())
    })?;
    Ok(out)
}

/// The next answer of `git cat-file --batch`. None for an object that git lacks or that is no content.
fn next_blob(from: &mut dyn BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut head = String::new();
    from.read_line(&mut head)?;
    let words: Vec<&str> = head.split_whitespace().collect();
    let [_, kind, size] = words[..] else {
        return Ok(None);
    };
    let Ok(size) = size.parse::<u64>() else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    from.take(size + 1).read_to_end(&mut bytes)?;
    bytes.truncate(size as usize);
    Ok((kind == "blob").then_some(bytes))
}

/// The lines of the copy that go on from the last of `events`, each with a good seal, number and place, when they bring the
/// log to the very line that its head stands on. Good seals alone do not say that: after a taking or a join the lines from
/// before have them too. `events` are those of a log whose own chain holds.
pub(crate) fn fitting(p: &Project, place: Place, events: &[Value]) -> Vec<String> {
    let Some(head) = read_head_at(p, place).filter(|h| h.count > events.len() as u64) else {
        return Vec::new();
    };
    let (Some(copy), Some(key)) = (of_log(p, place), p.read_key()) else {
        return Vec::new();
    };
    let last = events.last().and_then(|e| e["h"].as_str()).unwrap_or("");
    let (mut last, mut out) = (last.to_string(), Vec::new());
    let mut is_at_the_head = false;
    for line in util::lines_text(&copy).lines() {
        let count = (events.len() + out.len()) as u64;
        match check_tail(p, place, line, &key, count, &last) {
            Some((_, seal)) => last = seal,
            None if out.is_empty() => continue,
            None => break,
        }
        out.push(line.to_string());
        is_at_the_head |= count + 1 == head.count && last == head.last_hash;
    }
    match is_at_the_head {
        true => out,
        false => Vec::new(),
    }
}

/// The receipts that this machine wrote and that are not here.
pub fn gone(p: &Project) -> Vec<Copy> {
    let is_gone = |c: &Copy| {
        let look = fs::symlink_metadata(c.place());
        matches!(c.of, Of::Receipt(_)) && look.is_err_and(|e| e.kind() == ErrorKind::NotFound)
    };
    let mut all = all(p);
    all.retain(is_gone);
    all
}

/// The way back for a log that is shorter than its head, in words: none when the copy holds no line that fits.
pub(crate) fn way_back(p: &Project, place: Place, events: &[Value]) -> Option<String> {
    let lines = fitting(p, place, events);
    let last = lines.last()?;
    let n = lines.len().to_string();
    let file = place.log_path(p);
    let key = match is_stashed(p, &file, |text| text.lines().any(|l| l == last)) {
        true => "events.open_copy.stash",
        false => "events.open_copy.back",
    };
    Some(t(key, &[("n", &n)]))
}

/// Whether the newest stash holds the file with a text that `holds` takes. Git is asked only when there is a stash.
pub(crate) fn is_stashed(p: &Project, file: &Path, holds: impl Fn(&str) -> bool) -> bool {
    let look = || -> R<bool> {
        let Some(f) = Factory::open(p)? else {
            return Ok(false);
        };
        let path = format!("{}{}", f.prefix, p.layout.root_relative(file));
        // The third parent of a stash holds the files that git did not know.
        for of in ["refs/stash", "refs/stash^3"] {
            if f.blob(of, &path)?.is_some_and(|text| holds(&text)) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    look().unwrap_or_default()
}

/// What came of putting one log back.
pub struct Back {
    pub log: String,
    pub lines: usize,
    /// How many lines that this machine counted are still not here.
    pub lacks: u64,
}

/// Whether `put_log_back` would write lines now.
pub fn is_back_near(copy: &Copy, place: Place) -> bool {
    let log = super::load::load_whole(&copy.p, place);
    log.is_ok_and(|log| log.chain_ok && !fitting(&copy.p, place, &log.events).is_empty())
}

/// Write the lines behind the log of a copy that go on from it. None when there is nothing to put back: the log holds them
/// all. A log that is changed in itself, and not only shorter, gets none.
pub fn put_log_back(copy: &Copy, place: Place) -> R<Option<Back>> {
    let p = &copy.p;
    let file = place.log_path(p);
    let _lock = place.lock(p)?;
    let log: Log = super::load::load_log_unlocked(p, place)?;
    let count = read_head_at(p, place).map_or(0, |h| h.count);
    let lines = match log.chain_ok || log.events.is_empty() {
        true => fitting(p, place, &log.events),
        false => Vec::new(),
    };
    let lacks = count.saturating_sub((log.events.len() + lines.len()) as u64);
    if lines.is_empty() && lacks == 0 {
        return Ok(None);
    }
    if !lines.is_empty() {
        let mut text = bytes(&file)?;
        if log.file_len != log.valid_len {
            kept::keep_whole(p, &file)?;
            text.truncate(log.valid_len);
        }
        for line in &lines {
            text.extend_from_slice(line.as_bytes());
            text.push(b'\n');
        }
        util::atomic_write(&file, &text)?;
    }
    Ok(Some(Back {
        log: copy.shown(),
        lines: lines.len(),
        lacks,
    }))
}

/// Make each copy that does not end where its log ends. Gives why one cannot be written.
pub fn check(p: &Project) -> R<()> {
    let mut places = vec![Place::Workspace];
    if p.layout.has_intent() {
        places.push(Place::Intent);
    }
    for place in places {
        let Some(copy) = of_log(p, place) else {
            return Ok(());
        };
        let _lock = place.lock(p)?;
        let log = super::load::load_log_unlocked(p, place)?;
        let is_sound = log.chain_ok && log.head_error.is_none();
        if is_sound && !log.events.is_empty() && !ends_at(&copy, &log.last_hash) {
            make_anew(p, place, &copy)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_commit_holds_goes_and_its_last_line_stays() {
        let at = |text: &str, held: &str| joint(text.as_bytes(), held.as_bytes());
        assert_eq!(at("a\nb\nc\n", "a\nb\n"), Some(2));
        assert_eq!(at("b\nc\nd\n", "a\nb\nc\n"), Some(2));
        // All of it is held: one line stays.
        assert_eq!(at("a\nb\n", "a\nb\n"), Some(2));
        // Nothing to take away: the line is the first one already, is not there, or other bytes stand before it.
        assert_eq!(at("b\nc\n", "a\nb\n"), None);
        assert_eq!(at("a\nc\n", "a\nb\n"), None);
        assert_eq!(at("x\nb\nc\n", "a\nb\n"), None);
        assert_eq!(at("a\nb\n", "a\nb"), None);
        assert_eq!(at("", "a\n"), None);
    }

    #[test]
    fn an_answer_of_git_is_read_whole_and_a_missing_one_is_none() {
        let mut from = &b"aa blob 3\nx\ny\nmain:no missing\nbb tree 1\nz\ncc blob 0\n\n"[..];
        let mut next = || next_blob(&mut from).unwrap();
        assert_eq!(next().as_deref(), Some(&b"x\ny"[..]));
        assert_eq!(next(), None);
        assert_eq!(next(), None);
        assert_eq!(next().as_deref(), Some(&b""[..]));
    }
}
