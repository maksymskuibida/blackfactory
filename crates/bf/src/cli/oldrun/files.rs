//! The files the migrator wrote, as the check and the read-back take them in: the records folder and the ledger
//! beside it.

use super::super::Args;
use crate::refusal::{from_key, Fail, R};
use std::fs;
use std::path::{Path, PathBuf};

/// Every file of the folder and of its folders, as name and text. A file that is not text is left out.
fn files_under(dir: &Path, root: &Path, found: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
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
        if path.is_dir() {
            files_under(&path, root, found);
        } else if path.extension().is_some_and(|x| x == "md") {
            if let Ok(text) = fs::read_to_string(&path) {
                let name = path.strip_prefix(root).unwrap_or(&path);
                found.push((name.to_string_lossy().to_string(), text));
            }
        }
    }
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
    let dir = PathBuf::from(named);
    let mut texts = Vec::new();
    files_under(&dir, &dir, &mut texts);
    if texts.is_empty() {
        return Err(from_key("oldrun.no_files", &[("dir", named)]));
    }
    if let Some(ledger) = ledger_beside(&dir) {
        let text = fs::read_to_string(&ledger)
            .map_err(|e| Fail::Error(format!("{}: {e}", ledger.display())))?;
        texts.push((BESIDE_LEDGER.to_string(), text));
    }
    Ok((named.to_string(), texts))
}
