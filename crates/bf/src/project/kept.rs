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

/// What was kept in this process and not said yet, in words.
static UNSAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Copy the file as it is now, and note it for the end of the command. The name comes from the bytes, so the same text is
/// kept once. Whoever writes to the file afterwards does so only when this went through.
pub fn keep_whole(p: &Project, file: &Path) -> R<()> {
    let root = fs::canonicalize(&p.root).unwrap_or_else(|_| p.root.clone());
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let log = real.strip_prefix(&root).unwrap_or(&real).to_string_lossy();
    let (top, folder) = match repository(&p.root) {
        Some((top, git, _)) => (top, git),
        None => (p.state_dir(), p.state_dir()),
    };
    let copy = match copy_into(&folder, file) {
        Ok(None) => return Ok(()),
        Ok(Some(copy)) => copy,
        Err(why) => {
            let why = match why.kind() {
                ErrorKind::AlreadyExists => t("events.no_copy.taken", &[]),
                _ => why.to_string(),
            };
            let of = [
                ("log", &*log),
                ("folder", &*folder.to_string_lossy()),
                ("why", &why),
            ];
            return Err(from_key("events.no_copy", &of));
        }
    };
    let (key, shown) = match copy.strip_prefix(&top) {
        Ok(below) if below.starts_with(".git") => ("events.kept_copy.here", below),
        _ => ("events.kept_copy.elsewhere", copy.as_path()),
    };
    let copy = t(key, &[("path", &shown.to_string_lossy())]);
    let line = t("events.kept_whole", &[("log", &log), ("copy", &copy)]);
    let mut unsaid = UNSAID.lock().unwrap_or_else(|e| e.into_inner());
    if !unsaid.contains(&line) {
        unsaid.push(line);
    }
    Ok(())
}

/// The copy of the file in this folder, made when it is not there. None for an empty file.
fn copy_into(folder: &Path, file: &Path) -> std::io::Result<Option<PathBuf>> {
    let bytes = fs::read(file)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let hash = util::sha256_hex(&bytes);
    let last = file.file_name().unwrap_or_default().to_string_lossy();
    // A file of that name with other bytes is a copy that was cut short. It stays, and this one gets a longer name.
    for n in [8, 16, 64] {
        let copy = folder.join(format!("{KEPT}{}-{last}", &hash[..n]));
        match fs::read(&copy) {
            Ok(held) if held == bytes => return Ok(Some(copy)),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                util::atomic_write(&copy, &bytes)?;
                return Ok(Some(copy));
            }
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
        let file = d.path().join("events.jsonl");
        fs::write(&file, "one\ntwo").unwrap();
        let copy = || copy_into(d.path(), &file).unwrap().unwrap();
        let first = copy();
        assert_eq!(copy(), first);
        fs::write(&first, "one").unwrap();
        let second = copy();
        assert_ne!(second, first);
        assert_eq!(fs::read_to_string(&second).unwrap(), "one\ntwo");
        // With each name taken there is no copy.
        fs::write(&second, "one").unwrap();
        fs::write(copy(), "one").unwrap();
        let no = copy_into(d.path(), &file).unwrap_err();
        assert_eq!(no.kind(), ErrorKind::AlreadyExists);
    }
}
