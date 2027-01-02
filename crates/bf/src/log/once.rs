//! Files that the engine writes once and never again: the receipts of an intent, and what was kept as evidence. A change
//! of one says less than it did, and hides what it said. The human may let a file go as it stands now, and a sealed line
//! of the intent's log says so.

use super::kinds::lead::LET_GO;
use crate::gitx::{self, How};
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::path::Path;

/// The state of a file that is not there.
pub const GONE: &str = "gone";
/// What stands before the target of a link where its state is made.
const LINK: &[u8] = b"link\0";

/// The name by which a file is spoken of, when it is one that is written once: the id of a receipt, or the name of a
/// kept file. `path` may begin anywhere above the folder of the intent.
pub fn name_of(path: &str) -> Option<&str> {
    let (folder, name) = path.rsplit_once('/')?;
    match folder.rsplit('/').next()? {
        "receipts" => name.strip_suffix(".toml"),
        "evidence" => Some(name),
        _ => None,
    }
}

/// What a file is now: the hash of its bytes, or `GONE`. A link in its place is no text of the engine's, wherever it
/// leads, so it has a state of its own.
pub fn state_of(file: &Path) -> String {
    match std::fs::read_link(file) {
        Ok(to) => util::sha256_hex(&[LINK, to.to_string_lossy().as_bytes()].concat()),
        Err(_) => util::sha256_file(file).unwrap_or_else(|_| GONE.to_string()),
    }
}

/// Whether the human let the file at `path` go as it is now. `lines` are those of the intent's log that count: one that a
/// taking of the log left without a seal is not among them. `lost` is git's id of the text that would be lost. A run can
/// write a new receipt under the id of one that is gone, and the word for the old one says nothing of the new.
pub fn is_let_go(lines: &[Value], path: &str, state: &str, lost: Option<&str>) -> bool {
    let mut all = lines.iter().filter(|l| is_word_for(l, path, state));
    all.any(|l| lost.is_none_or(|id| l["lost"] == id))
}

/// Whether a line lets the file at `path` go as it is now.
pub fn is_word_for(line: &Value, path: &str, state: &str) -> bool {
    line["kind"] == LET_GO && line["path"] == path && line["state"] == state
}

/// Whether the text with git's id `id` is the one that a line let go, or the one that the branch held last when it did: a
/// commit that was never sent can have changed the file before it went.
pub fn is_of_text(line: &Value, id: &str) -> bool {
    line["lost"] == id || line["last"] == id
}

/// Git's id of the text that the branch held of a file last. None where git never held it or cannot say.
pub fn last_in_git(p: &Project, path: &str) -> Option<String> {
    let ask = |words: &[&str]| {
        let words = [words, &["--", path]].concat();
        let said = gitx::run_how(&p.root, &words, How::default()).ok();
        said.filter(|o| o.ok).map(|o| o.stdout)
    };
    let last = [
        "log",
        "-1",
        "--full-history",
        "--diff-filter=AMT",
        "--format=%H",
    ];
    let last = ask(&[&["--literal-pathspecs"], &last[..]].concat())?;
    let row = ask(&["--literal-pathspecs", "ls-tree", last.trim()])?;
    row.split_whitespace().nth(2).map(str::to_string)
}

/// Whether git is known to hold no other text of the file at `path` than the one that lies there, in its index, on any
/// branch and in what a branch held before. Where a call of git fails, or the clone holds a part of the history alone,
/// nobody can say that, and the answer is no. A project in no repository has nothing that could hold one.
pub fn never_held_more(p: &Project, path: &str) -> bool {
    if crate::project::factory::repository(&p.root).is_none() {
        return true;
    }
    held_ids(p, path).is_some_and(|(now, held)| held.iter().all(|id| *id == now))
}

/// Git's id of the text at `path` as it lies there, and those of every text that git holds of it. None when git cannot say.
fn held_ids(p: &Project, path: &str) -> Option<(String, Vec<String>)> {
    let ask = |words: &[&str]| {
        let said = gitx::run_how(&p.root, words, How::default()).ok();
        said.filter(|o| o.ok).map(|o| o.stdout)
    };
    if ask(&["rev-parse", "--is-shallow-repository"])?.trim() != "false" {
        return None;
    }
    let now = ask(&["hash-object", "--", path])?.trim().to_string();
    let staged = ask(&["--literal-pathspecs", "ls-files", "-s", "--", path])?;
    let all = [
        "--literal-pathspecs",
        "log",
        "--all",
        "--reflog",
        "--full-history",
        "-m",
        "--root",
        "--no-renames",
        "--diff-filter=AMT",
        "--raw",
        "--no-abbrev",
        "--format=",
        "--",
        path,
    ];
    let logged = ask(&all)?;
    // A row of the index: `100644 <id> 0 path`. One of the log has the text before and the one after:
    // `:100644 100644 <id> <id> M path`.
    let word = |text: &str, n: usize| -> Vec<String> {
        let words = text.lines().filter_map(|l| l.split_whitespace().nth(n));
        words.map(str::to_string).collect()
    };
    Some((now, [word(&staged, 1), word(&logged, 3)].concat()))
}

/// The intent as the name of such a file begins with it: its space stands before it, but for the default one.
pub fn shown_intent(p: &Project) -> String {
    match p.space() == crate::store::layout::DEFAULT_SPACE {
        true => p.intent().to_string(),
        false => format!("{}/{}", p.space(), p.intent()),
    }
}

/// The line that lets a file go: `lost` is git's id of the text that goes, and `was` says it in words.
pub fn line(name: &str, path: &str, state: &str, lost: &str, was: &str) -> Value {
    json!({"name": name, "path": path, "state": state, "lost": lost, "was": was})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_and_a_kept_file_have_a_name_and_no_other_file_does() {
        let at = |rel: &str| ["factory/spaces/default/intents/main/", rel].concat();
        assert_eq!(name_of(&at("receipts/rc-00001.toml")), Some("rc-00001"));
        assert_eq!(name_of(&at("evidence/u-1-a.txt")), Some("u-1-a.txt"));
        for rel in [
            "receipts/output-1.txt",
            "records/evidence.md",
            "log/events.jsonl",
        ] {
            assert_eq!(name_of(&at(rel)), None, "{rel}");
        }
    }

    #[test]
    fn a_file_is_let_go_only_as_it_stood() {
        let mut said = line("rc-1", "a/receipts/rc-1.toml", "abc", "id-1", "");
        said["kind"] = json!(LET_GO);
        let is = |state: &str, lost: Option<&str>| {
            is_let_go(
                std::slice::from_ref(&said),
                "a/receipts/rc-1.toml",
                state,
                lost,
            )
        };
        assert!(is("abc", None) && is("abc", Some("id-1")));
        assert!(!is(GONE, None) && !is("abc", Some("id-2")));
    }
}
