//! The project's key: the one place that opens the key file or reads the variable that may hold it.
//!
//! A lasting machine keeps the key in the file `key` of the state folder. A cloud machine gets the same text
//! from the environment. A file wins over the variable, and a key from the environment counts only when it made
//! the seal of a line of this project's logs. Nothing here prints the key or says anything about its text.

use crate::events::event_hash;
use crate::refusal::{from_key, R};
use crate::store::layout;
use crate::util;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// The variable that holds the key on a machine without a key file.
pub const VARIABLE: &str = "BF_PROJECT_KEY";
const FILE: &str = "key";

/// What this machine has as the project's key. It has no `Debug`, so no message can show the text by accident.
pub enum Found {
    File(String),
    Environment(String),
    /// No key file, and the variable is not set or is empty.
    Missing,
    /// The variable holds a text that made no seal of this project.
    Wrong,
    /// The variable holds a text, and no log here has a line that could confirm it. It is not used.
    Unconfirmed,
    /// There is a key file and it cannot be read, for the reason given. The variable does not take its place.
    Unreadable(String),
}

impl Found {
    pub fn text(self) -> Option<String> {
        match self {
            Found::File(k) | Found::Environment(k) => Some(k),
            _ => None,
        }
    }
}

/// Whether the workspace log of `root` is the work of the key file in `state_dir`: the key sealed a line of it, or it
/// holds no whole line yet.
pub fn file_began_the_log(state_dir: &Path, root: &Path) -> bool {
    let Ok(Some(key)) = in_file(state_dir) else {
        return false;
    };
    let log = fs::read(layout::workspace_log(root)).unwrap_or_default();
    !log.contains(&b'\n') || confirmed(root, &key) == Some(true)
}

/// The path of the key file of a state folder.
pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

fn filled(text: String) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The text of the key file, or `None` when there is no file or an empty one.
fn in_file(state_dir: &Path) -> std::io::Result<Option<String>> {
    match fs::read_to_string(file(state_dir)) {
        Ok(text) => Ok(filled(text)),
        // A plain file beside the state folders is no state folder, and holds no key.
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e),
    }
}

fn in_variable() -> Option<String> {
    std::env::var(VARIABLE).ok().and_then(filled)
}

/// Whether the variable holds a text, right or wrong.
pub fn variable_is_set() -> bool {
    in_variable().is_some()
}

/// Whether the state folder holds a key file that can be read and has a text in it.
pub fn file_holds_a_key(state_dir: &Path) -> bool {
    matches!(in_file(state_dir), Ok(Some(_)))
}

/// Whether the state folder holds a key file with a text in it, or one that cannot be read.
pub fn file_is_there(state_dir: &Path) -> bool {
    !matches!(in_file(state_dir), Ok(None))
}

/// The key of the project at `root` whose state folder is `state_dir`.
pub fn find(state_dir: &Path, root: &Path) -> Found {
    match in_file(state_dir) {
        Ok(Some(k)) => return Found::File(k),
        Ok(None) => {}
        Err(e) => return Found::Unreadable(e.to_string()),
    }
    let Some(k) = in_variable() else {
        return Found::Missing;
    };
    match confirmed(root, &k) {
        Some(true) => Found::Environment(k),
        Some(false) => Found::Wrong,
        None => Found::Unconfirmed,
    }
}

/// A key of this machine that did not seal the newest line of a log.
#[derive(Debug, PartialEq, Eq)]
pub enum Unfit {
    /// The key that is used. With the log.
    Used(PathBuf),
    /// The variable, beside a key file that fits and wins over it. It has one name for all projects, so it may hold the
    /// key of another one, and nothing is wrong here.
    Beside(PathBuf),
    /// The variable on a machine with no key file, which is a reader as it would be without the variable.
    Unused(PathBuf),
}

/// Which key of this machine does not fit the newest line of one of the logs, or none. That a key sealed some older
/// line is not enough: it may be the one that was given up.
pub fn unfit(state_dir: &Path, root: &Path, logs: &[PathBuf]) -> Option<Unfit> {
    let wrong = |key: &str| {
        let is_wrong = |log: &&PathBuf| newest_fits(log, key) == Some(false);
        logs.iter().find(is_wrong).cloned()
    };
    let variable = in_variable();
    let Some(used) = find(state_dir, root).text() else {
        return wrong(&variable?).map(Unfit::Unused);
    };
    if let Some(log) = wrong(&used) {
        return Some(Unfit::Used(log));
    }
    let other = variable.filter(|v| *v != used)?;
    wrong(&other).map(Unfit::Beside)
}

/// The key file, when the logs here hold lines and the key made the seal of none.
pub fn file_of_no_log(state_dir: &Path, root: &Path) -> Option<PathBuf> {
    let key = in_file(state_dir).ok()??;
    sealed_nothing_here(root, &key).then(|| file(state_dir))
}

/// Whether the key made the seal of no line of any log here. Logs too long to be searched to their start say nothing.
pub fn sealed_nothing_here(root: &Path, key: &str) -> bool {
    let of_intent = |(space, intent): (String, String)| {
        let of = layout::Layout::new(root.to_path_buf()).with_intent(&space, &intent);
        of.ok().map(|l| l.log_file())
    };
    let intents = layout::intents_of(root).into_iter().filter_map(of_intent);
    let mut left = SEARCHED;
    for log in std::iter::once(layout::workspace_log(root)).chain(intents) {
        if sealed_by(&log, key, &mut left) == Some(true) || left == 0 {
            return false;
        }
    }
    true
}

/// Whether the key made the seal of a line of this text of a log.
pub fn sealed_a_line_of(text: &str, key: &str) -> bool {
    text.lines().any(|l| sealed_line(l.as_bytes(), key))
}

/// Whether the key made the seal of the newest line of the log that can be read. `None` when there is no such line.
fn newest_fits(log: &Path, key: &str) -> Option<bool> {
    let text = fs::read(log).ok()?;
    crate::base::opened::note_opened(log);
    let is_line = |l: &&[u8]| {
        let line = serde_json::from_slice::<Map<String, Value>>(l);
        line.is_ok_and(|m| m.contains_key("h"))
    };
    let newest = text.rsplit(|b| *b == b'\n').find(is_line)?;
    Some(sealed_line(newest, key))
}

/// The text of the key, or `None` on a reader.
pub fn read(state_dir: &Path, root: &Path) -> Option<String> {
    find(state_dir, root).text()
}

/// The state folder of this project that holds its key, when the one in use does not: the folder was named for one command
/// only, and what the human said lies in the other.
pub fn elsewhere(p: &crate::store::Project) -> Option<PathBuf> {
    let here = p.state_dir();
    layout::usual_state_bases()
        .into_iter()
        .map(|base| base.join(&p.config.project_id))
        .find(|dir| *dir != here && !p.config.project_id.is_empty() && file_is_there(dir))
}

/// The answers of this process: every command asks for the key many times.
static ASKED: Mutex<Option<Answers>> = Mutex::new(None);
/// By project and by the hash of the key asked about: what `confirmed` found.
type Answers = HashMap<(PathBuf, String), Option<bool>>;

/// How much of the logs is searched for a line the key sealed, from the end. A right key is found at the first
/// lines. A wrong one costs a look at all of this, and the hooks and the guard have to answer in time.
const SEARCHED: u64 = 16 * 1024 * 1024;
/// The logs are read from the end in pieces of this size.
const PIECE: u64 = 64 * 1024;

/// Whether the key made the seal of a line of the project's workspace log, or, where that log holds no line, of
/// a line of an intent's log. `None` when no log holds a line.
fn confirmed(root: &Path, key: &str) -> Option<bool> {
    let of = (root.to_path_buf(), util::sha256_hex(key.as_bytes()));
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let asked = asked.get_or_insert_with(HashMap::new);
    if let Some(known) = asked.get(&of) {
        return *known;
    }
    let mut left = SEARCHED;
    let answer = sealed_by(&layout::workspace_log(root), key, &mut left).or_else(|| {
        let mut any = None;
        for (space, intent) in layout::intents_of(root) {
            let log = layout::Layout::new(root.to_path_buf()).with_intent(&space, &intent);
            match log
                .ok()
                .and_then(|l| sealed_by(&l.log_file(), key, &mut left))
            {
                Some(true) => return Some(true),
                Some(false) => any = Some(false),
                None => {}
            }
        }
        any
    });
    asked.insert(of, answer);
    answer
}

/// Whether the key made the seal of a line of the log, looked for from the end in at most `left` bytes, which are
/// counted down. `None` when the log holds no line.
fn sealed_by(log: &Path, key: &str, left: &mut u64) -> Option<bool> {
    let mut f = fs::File::open(log).ok()?;
    crate::base::opened::note_opened(log);
    let mut at = f.metadata().ok()?.len();
    let mut seen = false;
    // The bytes from `at` on that belong to a line whose start is not read yet.
    let mut rest: Vec<u8> = Vec::new();
    while at > 0 && *left > 0 {
        let n = PIECE.min(at);
        at -= n;
        *left = left.saturating_sub(n);
        let mut piece = vec![0u8; n as usize];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut piece).ok()?;
        piece.append(&mut rest);
        // The first line of the piece may begin before it.
        let from = match at {
            0 => 0,
            _ => match piece.iter().position(|b| *b == b'\n') {
                Some(i) => i + 1,
                None => {
                    rest = piece;
                    continue;
                }
            },
        };
        for line in piece[from..].split(|b| *b == b'\n').rev() {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            seen = true;
            if sealed_line(line, key) {
                return Some(true);
            }
        }
        piece.truncate(from);
        rest = piece;
    }
    (seen || !rest.is_empty()).then_some(false)
}

fn sealed_line(line: &[u8], key: &str) -> bool {
    serde_json::from_slice::<Map<String, Value>>(line).is_ok_and(|m| {
        let prev = m.get("prev").and_then(Value::as_str).unwrap_or("");
        m.get("h").and_then(Value::as_str) == Some(event_hash(key, prev, &m).as_str())
    })
}

/// Write a key file where the machine has no key: the key an older project kept in its own tree, or a new one.
/// Returns whether one was written.
pub fn make(state_dir: &Path, root: &Path) -> R<bool> {
    // An empty file is no key: the machine is a reader until it has one.
    match find(state_dir, root) {
        Found::File(_) | Found::Environment(_) => return Ok(false),
        // The file may hold the only copy of the key.
        Found::Unreadable(why) => return Err(from_key("key.init.unreadable", &[("why", &why)])),
        Found::Missing | Found::Wrong | Found::Unconfirmed => {}
    }
    let old = layout::workspace_bf_file(root, FILE);
    let text = match fs::read_to_string(&old) {
        Ok(t) if !t.trim().is_empty() => Some(t),
        _ => None,
    };
    let is_moved = text.is_some();
    let text = match text {
        Some(t) => t,
        None => util::random_hex(32)?,
    };
    let path = file(state_dir);
    util::atomic_write_of("key", &path, text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    // Only now: the old file held the only copy.
    if is_moved {
        let _ = fs::remove_file(&old);
    }
    Ok(true)
}

/// Take the variable out of the environment of a process the engine starts. Call it last, after every variable
/// the process gets. The engine's own child process that needs the key keeps it.
pub fn hide(command: &mut Command) {
    command.env_remove(VARIABLE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(key: &str, text: &str) -> String {
        let mut m = json!({"seq": 1, "prev": "", "text": text})
            .as_object()
            .unwrap()
            .clone();
        let h = event_hash(key, "", &m);
        m.insert("h".into(), json!(h));
        Value::Object(m).to_string()
    }

    fn asked(text: &str, key: &str, mut left: u64) -> Option<bool> {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("log");
        fs::write(&f, text).unwrap();
        sealed_by(&f, key, &mut left)
    }

    #[test]
    fn a_key_fits_by_the_newest_line_that_can_be_read() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("log");
        assert_eq!(newest_fits(&f, "new"), None);
        let text = [&line("old", "a"), &line("new", "b"), "{\"cut"].join("\n");
        fs::write(&f, text).unwrap();
        assert_eq!(newest_fits(&f, "new"), Some(true));
        assert_eq!(newest_fits(&f, "old"), Some(false));
    }

    #[test]
    fn a_line_is_found_from_the_end_across_the_pieces_and_within_the_limit() {
        assert_eq!(asked("", "k", SEARCHED), None);
        assert_eq!(asked("\n \n", "k", SEARCHED), None);
        let own = line("k", "mine");
        let long = line("other", &"x".repeat(3 * PIECE as usize));
        // First in the log, behind a line longer than a piece and many short ones.
        let many = [line("other", "short"), String::new()]
            .join("\n")
            .repeat(2000);
        let text = format!("{own}\n{long}\n{many}");
        assert_eq!(asked(&text, "k", SEARCHED), Some(true));
        assert_eq!(asked(&text, "wrong", SEARCHED), Some(false));
        // A long line of its own is read whole.
        let text = format!("{}\n{many}", line("k", &"y".repeat(3 * PIECE as usize)));
        assert_eq!(asked(&text, "k", SEARCHED), Some(true));
        // A last line without a line end, and one that lies outside the limit.
        assert_eq!(asked(&own, "k", SEARCHED), Some(true));
        assert_eq!(asked(&format!("{own}\n{many}"), "k", PIECE), Some(false));
    }
}
