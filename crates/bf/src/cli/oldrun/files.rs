//! The files the migrator wrote, as the check and the read-back take them in: the records folder and the ledger
//! beside it.

use super::super::{start_dir, Args};
use crate::refusal::{from_key, Fail, R};
use std::fs;
use std::path::{Path, PathBuf};

/// Every file of the folder and of its folders, as name and text. Only `.md` files are records.
/// A folder or a file of records that cannot be read stops the command: its promises would be missed in silence.
fn files_under(dir: &Path, root: &Path, found: &mut Vec<(String, String)>) -> R<()> {
    let bad = |path: &Path, e: std::io::Error| {
        let (file, why) = (path.display().to_string(), e.to_string());
        from_key("oldrun.bad_file", &[("file", &file), ("why", &why)])
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // The folder that was named and is not there holds nothing, which the caller says.
        Err(_) if dir == root && !dir.exists() => return Ok(()),
        Err(e) => return Err(bad(dir, e)),
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        // A link that leads nowhere, or in a circle, may stand for a folder of records.
        if let Err(e) = fs::metadata(&path) {
            return Err(bad(&path, e));
        }
        if path.is_dir() {
            files_under(&path, root, found)?;
        } else if path.extension().is_some_and(|x| x == "md") {
            let text = fs::read_to_string(&path).map_err(|e| bad(&path, e))?;
            let name = path.strip_prefix(root).unwrap_or(&path);
            found.push((name.to_string_lossy().to_string(), text));
        }
    }
    Ok(())
}

/// The ledger of an intent whose `records` folder is `dir`: it lies beside that folder, not in it. Any other
/// folder has none, because a file beside it may belong to something else.
fn ledger_beside(dir: &Path) -> Option<PathBuf> {
    let dir = fs::canonicalize(dir).ok()?;
    if dir.file_name()? != "records" {
        return None;
    }
    Some(dir.parent()?.join("ledger.md")).filter(|f| f.is_file())
}

/// Whether a file that was read for `dir` is a record, which the gates and the verifier read. Given the folder of
/// an intent, only its `records` folder holds them, and the ledger never is one.
pub(super) fn is_record(dir: &Path, name: &str) -> bool {
    let whole = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let of_intent = !whole.ends_with("records") && whole.join("records").is_dir();
    if of_intent {
        Path::new(name).starts_with("records")
    } else {
        name != BESIDE_LEDGER
    }
}

/// The name the ledger beside the records folder is shown under.
const BESIDE_LEDGER: &str = "../ledger.md";

/// The folder `--records` names and every record file in it, as name and text, with the ledger beside it.
pub(super) fn new_files(args: &Args, run: &str) -> R<(String, Vec<(String, String)>)> {
    let Some(named) = args.flag("records") else {
        return Err(from_key("oldrun.no_records", &[("run", run)]));
    };
    let dir = from_here(args, named);
    let texts = texts_of(Path::new(&dir), run)?;
    Ok((dir, texts))
}

/// A path that a flag names. With `-C` a relative one is meant from that folder, as git means it.
pub(super) fn from_here(args: &Args, named: &str) -> String {
    match args.flag("C") {
        Some(_) => start_dir(args).join(named).to_string_lossy().into_owned(),
        None => named.to_string(),
    }
}

/// The same for a folder that is known already.
pub(super) fn texts_of(dir: &Path, run: &str) -> R<Vec<(String, String)>> {
    let mut texts = Vec::new();
    files_under(dir, dir, &mut texts)?;
    if texts.is_empty() {
        return Err(from_key(
            "oldrun.no_files",
            &[("dir", &dir.to_string_lossy()), ("run", run)],
        ));
    }
    if let Some(ledger) = ledger_beside(dir) {
        let text = fs::read_to_string(&ledger)
            .map_err(|e| Fail::Error(format!("{}: {e}", ledger.display())))?;
        texts.push((BESIDE_LEDGER.to_string(), text));
    }
    Ok(texts)
}
