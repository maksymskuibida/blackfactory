//! Copies of files that the engine shortens or writes anew. It takes nothing of a log away that it cannot give back whole,
//! so the bytes as they lie there go into git's own folder first, and the command names the copy.

use super::factory::{repository, KEPT};
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::strings::t;
use crate::util;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How much of the hash stands in the name of a copy, if that name is free.
const SHORT: usize = 8;

/// How many bytes of the file's own name stand in the name of its copy at most.
const NAME_MAX: usize = 150;

/// What was kept in this process and not said yet, in words.
static UNSAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Copy the file as it is now, and note it for the end of the command. The name comes from the bytes, so the same text is
/// kept once. Whoever writes to the file afterwards does so only when this went through.
pub fn keep_whole(p: &Project, file: &Path) -> R<()> {
    let root = fs::canonicalize(&p.root).unwrap_or_else(|_| p.root.clone());
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let log = real.strip_prefix(&root).unwrap_or(&real).to_string_lossy();
    keep_bytes(
        p,
        &log,
        &fs::read(file)?,
        ("events.no_copy", "events.no_copy_taken"),
        "events.kept_whole",
    )
}

/// Copy a text that was staged of the file at `path` in the repository, and that a commit of what lies there does not hold.
/// `is_there`: a file or a link lies there. Noted as above.
pub fn keep_staged(p: &Project, path: &str, bytes: &[u8], is_there: bool) -> R<()> {
    let said = match is_there {
        true => "sync.kept_staged",
        false => "sync.kept_staged.gone",
    };
    let no = ("sync.no_copy_staged", "sync.no_copy_staged_taken");
    keep_bytes(p, path, bytes, no, said)
}

/// Keep a copy of what no commit held (`log::open_copy`) under a name that nothing writes over: the file at `path` below
/// the project lacks what it holds. Noted as above.
pub fn keep_open(p: &Project, path: &str, bytes: &[u8]) -> R<()> {
    let no = ("events.no_copy", "events.no_copy_taken");
    keep_bytes(p, path, bytes, no, "events.kept_open")
}

/// The copy of these bytes, under the last part of `name`. `no` begins the words when none can be made, and those when
/// every name is taken. `said` are the words that name the copy.
fn keep_bytes(p: &Project, name: &str, bytes: &[u8], no: (&str, &str), said: &str) -> R<()> {
    let (top, folder) = match repository(&p.root) {
        Some((top, git, _)) => (top, git),
        None => (p.state_dir(), p.state_dir()),
    };
    let copy = match copy_into(&folder, name, bytes) {
        Ok(None) => return Ok(()),
        Ok(Some(copy)) => copy,
        Err(why) => {
            let hash = util::sha256_hex(bytes);
            let of = [
                ("log", name),
                ("folder", &*folder.to_string_lossy()),
                ("why", &why.to_string()),
                ("names", &[KEPT, &hash[..SHORT], "*"].concat()),
            ];
            let no = match why.kind() {
                ErrorKind::AlreadyExists => no.1,
                _ => no.0,
            };
            return Err(from_key(no, &of));
        }
    };
    let (key, shown) = match copy.strip_prefix(&top) {
        Ok(below) if below.starts_with(".git") => ("events.kept_copy.here", below),
        _ => ("events.kept_copy.elsewhere", copy.as_path()),
    };
    let copy = t(key, &[("path", &shown.to_string_lossy())]);
    let line = t(said, &[("log", name), ("copy", &copy)]);
    let mut unsaid = UNSAID.lock().unwrap_or_else(|e| e.into_inner());
    if !unsaid.contains(&line) {
        unsaid.push(line);
    }
    Ok(())
}

/// The copy of the bytes in this folder, made when it is not there. None when there are no bytes.
fn copy_into(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<Option<PathBuf>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let hash = util::sha256_hex(bytes);
    let last = name.rsplit('/').next().unwrap_or(name);
    // A file system takes no name over 255 bytes. The end of a long one is kept, which says what kind of file it is.
    let from =
        (0..=last.len()).find(|at| last.is_char_boundary(*at) && last.len() - at <= NAME_MAX);
    let last = &last[from.unwrap_or(0)..];
    // A file of that name with other bytes is a copy that was cut short. It stays, and this one gets a longer name.
    for n in [SHORT, 16, 64] {
        let copy = folder.join(format!("{KEPT}{}-{last}", &hash[..n]));
        match fs::read(&copy) {
            Ok(held) if held == bytes => return Ok(Some(copy)),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                util::atomic_write(&copy, bytes)?;
                return Ok(Some(copy));
            }
            // What stands there and cannot be read stays too. Any other error is no name that is taken.
            Err(e) if copy.symlink_metadata().is_err() => return Err(e),
            _ => {}
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// What was kept and not said yet. It counts as said then.
pub fn to_say() -> Vec<String> {
    std::mem::take(&mut *UNSAID.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_was_cut_short_stays_and_the_whole_one_gets_another_name() {
        let d = tempfile::tempdir().unwrap();
        let make = || copy_into(d.path(), "log/events.jsonl", b"one\ntwo");
        let copy = || make().unwrap().unwrap();
        let first = copy();
        assert_eq!(copy(), first);
        fs::write(&first, "one").unwrap();
        let second = copy();
        assert_ne!(second, first);
        assert_eq!(fs::read_to_string(&second).unwrap(), "one\ntwo");
        // With each name taken there is no copy.
        fs::write(&second, "one").unwrap();
        fs::write(copy(), "one").unwrap();
        let no = make().unwrap_err();
        assert_eq!(no.kind(), ErrorKind::AlreadyExists);
        // A long name is made shorter, and never in the middle of a letter.
        for name in ["n".repeat(250) + ".md", "\u{e4}".repeat(120) + "x.md"] {
            let copy = copy_into(d.path(), &name, b"long").unwrap().unwrap();
            assert_eq!(fs::read(&copy).unwrap(), b"long");
            assert!(copy.to_string_lossy().ends_with(".md"));
        }
    }
}
