//! Whether the receipts and the kept evidence of an intent are what they were when the engine wrote them
//! (`log::once`). Asked where a verification is recorded, where a final gate opens and by `bf log --verify --all`. It
//! stops nothing: it says what is missing or changed, so that nobody takes the rest for all there was.

use crate::events::{DUTY_PROVED, UNSEALED};
use crate::evidence::{read_receipt_file, Receipt};
use crate::gitx::{self, How};
use crate::log::kinds::lead::LET_GO;
use crate::log::once::{
    is_let_go, is_of_text, is_word_for, last_in_git, never_held_more, shown_intent, state_of, GONE,
};
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// How many names stand in one sentence.
const NAMED: usize = 8;
/// From how many missing numbers on a gap is said by its ends.
const LONG_GAP: u32 = 50;

/// What is wrong with files that are written once, by their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Receipts that are missing in the row of their numbers, or that a line of the log or a commit names.
    missing: Vec<String>,
    /// Receipts that cannot be read.
    unread: Vec<String>,
    /// Receipts that a killed process left unfinished, as the human names them.
    unfinished: Vec<String>,
    /// Receipts that a link stands in the place of.
    linked: Vec<String>,
    /// The folders of the receipts and of the evidence that are links.
    linked_folders: Vec<String>,
    /// Receipts whose seal does not hold.
    unsealed: Vec<String>,
    /// Receipts that the engine wrote for another intent.
    foreign: Vec<String>,
    /// Evidence that is gone, and evidence that is another file now.
    gone: Vec<String>,
    changed: Vec<String>,
    /// What the human let go, each with what it held.
    let_go: Vec<String>,
}

impl Kept {
    /// Whether everything is as it was, but for what the human let go.
    pub fn is_whole(&self) -> bool {
        let let_go = self.let_go.clone();
        *self
            == Kept {
                let_go,
                ..Kept::default()
            }
    }

    /// One sentence for each thing that is wrong, and one for what was let go.
    pub fn sentences(&self) -> Vec<String> {
        let said = self.wrong().into_iter();
        said.map(|(key, names)| {
            let of = [("names", some(names)), ("first", names[0].clone())];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            t(&format!("verify.kept.{key}"), &of)
        })
        .collect()
    }

    /// The same for a page: each sentence in words, without the names, with the sentence that has them.
    pub fn page_lines(&self) -> Vec<(String, String)> {
        let words = self.wrong().into_iter();
        let words = words.map(|(key, _)| t(&format!("verify.kept.page.{key}"), &[]));
        words.zip(self.sentences()).collect()
    }

    /// What there is something to say of, each with its names.
    fn wrong(&self) -> Vec<(&'static str, &Vec<String>)> {
        let said = [
            ("missing", &self.missing),
            ("unread", &self.unread),
            ("unfinished", &self.unfinished),
            ("linked", &self.linked),
            ("linked_folders", &self.linked_folders),
            ("unsealed", &self.unsealed),
            ("foreign", &self.foreign),
            ("gone", &self.gone),
            ("changed", &self.changed),
            ("let_go", &self.let_go),
        ];
        let said = said.into_iter().filter(|(_, names)| !names.is_empty());
        said.collect()
    }
}

fn some(names: &[String]) -> String {
    let shown = names[..names.len().min(NAMED)].join(", ");
    match names.len().checked_sub(NAMED).filter(|n| *n > 0) {
        Some(n) => t(
            "verify.kept.more",
            &[("names", &shown), ("n", &n.to_string())],
        ),
        None => shown,
    }
}

/// The files of the intent of `p`, held against each other and against the lines of its log. `sealed`: its receipts with
/// what their seals say.
pub fn look(p: &Project, lines: &[Value], sealed: &[Receipt]) -> Kept {
    let lines: Vec<Value> = lines
        .iter()
        .filter(|l| l[UNSEALED] != true)
        .cloned()
        .collect();
    let mut out = Kept::default();
    receipts(p, &lines, sealed, &mut out);
    let folders = [p.receipts_dir(), p.layout.intent_git().join("evidence")];
    let folders = folders.iter().filter(|x| x.is_symlink());
    out.linked_folders = folders.map(|x| p.layout.root_relative(x)).collect();
    evidence(p, &lines, &mut out);
    for l in lines.iter().filter(|l| l["kind"] == LET_GO) {
        let (path, state) = (text(l, "path"), text(l, "state"));
        // One that is back says again what it said.
        let is_text = || last_in_git(p, path).is_none_or(|id| is_of_text(l, &id));
        if state_of(&p.root.join(path)) == state && (state != GONE || is_text()) {
            let values = [("name", text(l, "name")), ("was", text(l, "was"))];
            out.let_go.push(t("verify.kept.held", &values));
        }
    }
    out.let_go.dedup();
    out
}

fn text<'a>(line: &'a Value, key: &str) -> &'a str {
    line[key].as_str().unwrap_or("")
}

/// The number at the end of a receipt's name and what stands before it: `rc-` and 12 for `rc-00012`. A machine that has
/// the key from its environment counts its own row.
fn numbered(name: &str) -> Option<(&str, u32)> {
    let at = name.rfind('-')? + 1;
    let (stem, digits) = name.split_at(at);
    let is_ours = stem.starts_with("rc-") && digits.len() >= 5;
    digits.parse().ok().filter(|_| is_ours).map(|n| (stem, n))
}

/// The names that lines of the log give of receipts that were there: those that a verification counted, and those of a
/// scan.
fn in_lines(lines: &[Value]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in lines {
        out.extend(l["receipt"].as_str().map(str::to_string));
        let items = l["items"].as_array().into_iter().flatten();
        // What a verifier only said was never held against a file.
        let counted = items.filter(|i| i["receipts_ok"] == true);
        let ids = counted.filter_map(|i| i["receipts"].as_array()).flatten();
        out.extend(ids.filter_map(|x| x.as_str().map(str::to_string)));
    }
    out
}

/// Whether the file of a receipt is one that a killed process left unfinished: it cannot be read, git is known to hold no
/// other text of it, and no line of the log names it as a proof. `lines` are those of the intent's log that count.
pub fn is_unfinished(p: &Project, lines: &[Value], file: &Path) -> bool {
    let is_file = std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file());
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    is_file
        && numbered(&name).is_some()
        && read_receipt_file(file).is_none()
        && !in_lines(lines).contains(&*name)
        && never_held_more(p, &p.layout.root_relative(file))
}

/// The names of the receipts that a commit of this branch ever added. None where git cannot say.
fn in_git(p: &Project) -> BTreeSet<String> {
    let folder = p.layout.root_relative(&p.receipts_dir());
    let words = [
        "--literal-pathspecs",
        "log",
        "--full-history",
        "-m",
        "--no-renames",
        "--diff-filter=A",
        "--name-only",
        "--format=",
        "-z",
        "--",
        &folder,
    ];
    let said = gitx::run_how(&p.root, &words, How::default()).ok();
    let said = said.filter(|o| o.ok).map(|o| o.stdout).unwrap_or_default();
    let names = said.split('\0').filter_map(|x| x.trim().rsplit('/').next());
    let names = names.filter_map(|x| x.strip_suffix(".toml"));
    let names = names.filter(|name| numbered(name).is_some());
    names.map(str::to_string).collect()
}

/// Whether the human let the file at `path` go as it is now, `state`. Where it is gone, the text that git held of it last
/// must be the one that was let go: a new receipt can have had the same number.
fn is_by_word(p: &Project, lines: &[Value], path: &str, state: &str) -> bool {
    if state != GONE {
        return is_let_go(lines, path, state, None);
    }
    let mut words = lines.iter().filter(|l| is_word_for(l, path, state));
    let last = last_in_git(p, path);
    words.any(|l| last.as_ref().is_none_or(|id| is_of_text(l, id)))
}

/// The numbers that a row lacks before its last one, as pairs of the first and the last of each gap.
fn gaps(there: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let before = std::iter::once(0).chain(there.iter().copied());
    let pairs = before.zip(there.iter().copied());
    let open = pairs.filter(|(a, b)| a + 1 < *b);
    open.map(|(a, b)| (a + 1, b - 1)).collect()
}

fn receipts(p: &Project, lines: &[Value], sealed: &[Receipt], out: &mut Kept) {
    let dir = p.receipts_dir();
    let file_of = |name: &str| dir.join(format!("{name}.toml"));
    let is_gone_by_word = |name: &str| {
        let file = file_of(name);
        is_by_word(p, lines, &p.layout.root_relative(&file), &state_of(&file))
    };
    let mut rows: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut there = BTreeSet::new();
    let all = std::fs::read_dir(&dir).into_iter().flatten().flatten();
    for file in all.map(|e| e.path()) {
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let is_receipt = file.extension().is_some_and(|e| e == "toml");
        let Some((stem, n)) = numbered(&name).filter(|_| is_receipt) else {
            continue;
        };
        rows.entry(stem.to_string()).or_default().insert(n);
        there.insert(name.to_string());
        if is_gone_by_word(&name) {
            continue;
        }
        if file.is_symlink() {
            out.linked.push(name.to_string());
        } else if read_receipt_file(&file).is_none() {
            match is_unfinished(p, lines, &file) {
                true => out.unfinished.push(format!("{}/{name}", shown_intent(p))),
                false => out.unread.push(name.to_string()),
            }
        }
    }
    let mut missing: BTreeSet<String> = in_lines(lines).into_iter().chain(in_git(p)).collect();
    missing.retain(|name| !there.contains(name));
    let mut long = Vec::new();
    for (stem, there) in &rows {
        for (first, last) in gaps(there) {
            // One file with a high number leaves a gap that nobody reads name by name.
            if last - first >= LONG_GAP {
                let ends = [first, last].map(|n| format!("{stem}{n:05}"));
                let of = [("first", ends[0].as_str()), ("last", &ends[1])];
                long.push(t("verify.kept.gap", &of));
            } else {
                missing.extend((first..=last).map(|n| format!("{stem}{n:05}")));
            }
        }
    }
    missing.retain(|name| !is_gone_by_word(name));
    out.missing = long.into_iter().chain(missing).collect();
    let named = |r: &&Receipt| there.contains(r.id()) && !is_gone_by_word(r.id());
    let linked = std::mem::take(&mut out.linked);
    let own = sealed.iter().filter(named);
    let own: Vec<&Receipt> = own
        .filter(|r| !linked.iter().any(|x| x == r.id()))
        .collect();
    if crate::reader::holds_key(p) {
        let bad = own.iter().filter(|r| !r.seal_ok);
        out.unsealed.extend(bad.map(|r| r.id().to_string()));
    }
    // A receipt of the earlier flow and one of a scan name no intent.
    let of_another = |r: &&&Receipt| {
        let of = r.v["intent"].as_str().unwrap_or("");
        r.seal_ok && !of.is_empty() && of != p.intent()
    };
    let foreign = own.iter().filter(of_another);
    out.foreign.extend(foreign.map(|r| r.id().to_string()));
    out.linked = linked;
    out.unread.sort();
    out.unfinished.sort();
    out.linked.sort();
}

fn evidence(p: &Project, lines: &[Value], out: &mut Kept) {
    let proved = lines.iter().filter(|l| l["kind"] == DUTY_PROVED);
    let kept: BTreeMap<&str, &str> = proved
        .map(|l| (text(l, "file"), text(l, "sha256")))
        .collect();
    for (file, hash) in kept.into_iter().filter(|(file, _)| !file.is_empty()) {
        let state = state_of(&p.root.join(file));
        if state == hash || is_by_word(p, lines, file, &state) {
            continue;
        }
        let name = file.rsplit('/').next().unwrap_or(file).to_string();
        match state == GONE {
            true => out.gone.push(name),
            false => out.changed.push(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_receipt_holds_its_row_and_its_number() {
        assert_eq!(numbered("rc-00012"), Some(("rc-", 12)));
        assert_eq!(numbered("rc-1a2b-00003"), Some(("rc-1a2b-", 3)));
        for other in [
            "from-1a2b3c4d",
            "from-00000001",
            "rc-notes",
            "notes",
            "rc-12",
        ] {
            assert_eq!(numbered(other), None, "{other}");
        }
    }

    #[test]
    fn a_gap_is_known_by_its_ends() {
        let of = |all: &[u32]| gaps(&all.iter().copied().collect());
        assert_eq!(of(&[1, 2, 3]), []);
        assert_eq!(
            of(&[2, 3, 7, 4_000_000_000]),
            [(1, 1), (4, 6), (8, 3_999_999_999)]
        );
        assert_eq!(of(&[]), []);
    }

    #[test]
    fn a_long_list_ends_with_its_number() {
        let names: Vec<String> = (1..=10).map(|n| format!("n{n}")).collect();
        assert!(some(&names[..8]).ends_with("n8"));
        let long = some(&names);
        assert!(
            long.contains("n8") && !long.contains("n9") && long.contains('2'),
            "{long}"
        );
    }
}
