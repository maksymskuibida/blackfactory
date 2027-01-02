//! What stood on the article of each round of a gate, kept beside its page data, so that the page tool can say what came with which
//! version.
//!
//! A version is a round of which something was shown. Its text is the manifest of the article that was linked last in it. While the
//! round is open that text stands in the file of the linked article, which is written over. It gets a file of its own when the next
//! round opens, so a round has one file, however often its article was built. Only an article that is linked after the yes of its round
//! gets its own at once.
//!
//! The name of the file holds the start of the hash of its text and never the number of the round, because a sync can change that
//! number. So no such file is ever written over by another text or deleted, and two machines cannot write two texts under one name.
//! The sealed line of the link holds the whole hash, and a text that is another one is not used.

use super::events::{page_name, LastYes, Round};
use super::gather::data_dir;
use super::kept_page;
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// The field of the page data that lists the last versions before this round, the oldest first.
pub const VERSIONS: &str = "versions_before";
/// Why a version has no text: none is there that fits the log, or no article was linked in its round.
const NOT_KEPT: &str = "not_kept";
const NO_ARTICLE: &str = "no_article";
/// What the yes of a round was about: what this version showed, or another article, or one that the log cannot name.
const THIS: &str = "this";
const OTHER: &str = "other";

/// How many versions the page data lists. The texts of the ones before stay on disk.
const LISTED: usize = 5;

/// How much of the hash stands in the name of a file.
const IN_NAME: usize = 16;

fn name_of(gate: &str, hash: &str) -> String {
    let start = hash.get(..IN_NAME).unwrap_or(hash);
    format!("shown-{}-{start}.json", page_name(gate))
}

fn path_of(p: &Project, gate: &str, hash: &str) -> PathBuf {
    data_dir(p).join(name_of(gate, hash))
}

/// The text that is kept under this hash, when it is the one of the hash.
fn kept(p: &Project, gate: &str, hash: &str) -> Option<Vec<u8>> {
    let text = fs::read(path_of(p, gate, hash)).ok()?;
    (util::sha256_hex(&text) == hash).then_some(text)
}

/// The hash of each point of an article, by its id, as the page tool wrote them into the manifest.
fn points_of(manifest: &[u8]) -> Value {
    let whole = serde_json::from_slice::<Value>(manifest).unwrap_or_default();
    let points = whole["points"].as_array().into_iter().flatten();
    let hashes = points.filter_map(|x| Some((x["id"].as_str()?.to_string(), x["h"].clone())));
    Value::Object(hashes.collect())
}

fn hash_of(round: &Round) -> Option<&str> {
    round.shown.as_ref()?.manifest.as_deref()
}

/// Give each of these rounds of the gate a file of its own, from the files of the linked and of the approved article, before one of
/// them is written over. What an engine from before left there is kept too.
pub fn keep<'a>(p: &Project, gate: &str, rounds: impl Iterator<Item = &'a Round>) -> R<()> {
    for hash in rounds.filter_map(hash_of) {
        if kept(p, gate, hash).is_some() {
            continue;
        }
        if let Some(text) = kept_page::text_with(p, gate, hash) {
            util::atomic_write(&path_of(p, gate, hash), text.as_bytes())?;
        }
    }
    Ok(())
}

/// Give an article that was linked after the yes of its round a file of its own, because the next link writes over the one it stands in.
pub fn keep_text(p: &Project, gate: &str, hash: &str, text: &str) -> R<()> {
    util::atomic_write(&path_of(p, gate, hash), text.as_bytes())?;
    Ok(())
}

/// The rounds of the gate with their numbers, from the last one on whose page was of the other kind. The page of a result is not the
/// next version of the page of a design that had its name.
fn alike<'a>(rounds: &'a [Round], gate: &str, is_final: bool) -> Vec<(&'a Round, u64)> {
    let of_gate = rounds.iter().filter(|r| r.gate == gate).zip(1u64..);
    let of_gate: Vec<(&Round, u64)> = of_gate.collect();
    let other = of_gate.iter().rposition(|(r, _)| r.is_final() != is_final);
    of_gate[other.map_or(0, |at| at + 1)..].to_vec()
}

/// The line for the article that was linked last, when no text of it is kept because the file of the linked article was changed since.
fn changed_link(p: &Project, gate: &str, rounds: &[Round], versions: &[Version]) -> Option<String> {
    let of_gate = || rounds.iter().filter(|r| r.gate == gate);
    let last = of_gate().rev().find(|r| hash_of(r).is_some())?;
    let hash = hash_of(last)?;
    // A text that is there and is another one is said of its own file.
    if path_of(p, gate, hash).exists() {
        return None;
    }
    let is_last = |(round, ..): &&Version| std::ptr::eq(*round, last);
    let version = versions.iter().find(is_last)?.2.to_string();
    let known: Vec<&str> = of_gate()
        .flat_map(|r| &r.linked)
        .map(|h| h.as_str())
        .collect();
    let path = kept_page::changed_link(p, gate, &known)?;
    let of = [
        ("version", &*version),
        ("path", &path.display().to_string()),
    ];
    Some(t("flowcmd.kept_rounds.linked_changed", &of))
}

/// A round of which something was shown, with its number and that of the version.
type Version<'a> = (&'a Round, u64, u64);

/// The last versions before the round that opens now, for its page data, and a line for each file that holds another text than the log
/// names.
pub fn for_data(
    p: &Project,
    gate: &str,
    is_final: bool,
    rounds: &[Round],
) -> (Vec<Value>, Vec<String>) {
    let (mut rows, mut said) = (Vec::new(), Vec::new());
    let alike = alike(rounds, gate, is_final);
    let shown = alike.iter().filter(|(r, _)| r.shown.is_some()).zip(1u64..);
    let versions: Vec<Version> = shown.map(|((r, n), v)| (*r, *n, v)).collect();
    let first = versions.len().saturating_sub(LISTED);
    for (round, number, version) in &versions[first..] {
        let Some(shown) = &round.shown else { continue };
        let mut row = json!({"version": version, "round": number, "at": shown.at});
        match hash_of(round).and_then(|h| Some((h, kept(p, gate, h)?))) {
            Some((hash, text)) => {
                row["file"] = json!(name_of(gate, hash));
                row["sha256"] = json!(hash);
                row["points"] = points_of(&text);
            }
            None if shown.is_article => row["none"] = json!(NOT_KEPT),
            None => row["none"] = json!(NO_ARTICLE),
        }
        if let Some(yes) = &round.yes {
            let is_this = match yes {
                LastYes::Kept(hash) => hash_of(round) == Some(hash),
                LastYes::NoArticle => !shown.is_article,
                LastYes::Lost => false,
            };
            row["yes"] = json!(if is_this { THIS } else { OTHER });
        }
        let path = hash_of(round).map(|h| path_of(p, gate, h));
        if let Some(path) = path.filter(|f| row.get("none").is_some() && f.exists()) {
            let of = [
                ("version", row["version"].to_string()),
                ("path", path.display().to_string()),
            ];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            said.push(t("flowcmd.kept_rounds.other_text", &of));
        }
        rows.push(row);
    }
    said.extend(changed_link(p, gate, rounds, &versions[first..]));
    (rows, said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::GateKind::{Design, Final, Look};

    #[test]
    fn the_rounds_of_a_result_are_no_versions_of_the_design_that_had_its_name() {
        let round = |(at, kind)| Round::new(at, "plan", kind, "");
        let kinds = [Design, Look, Final, Final, Design];
        let mut rounds: Vec<Round> = (1..).zip(kinds).map(round).collect();
        rounds.insert(1, Round::new(9, "other", Design, ""));
        let numbers = |upto: usize, is_final: bool| -> Vec<u64> {
            let found = alike(&rounds[..upto], "plan", is_final);
            found.into_iter().map(|(_, n)| n).collect()
        };
        assert_eq!(numbers(3, false), [1, 2]);
        assert!(numbers(3, true).is_empty());
        assert_eq!(numbers(5, true), [3, 4]);
        assert_eq!(numbers(6, false), [5]);
    }
}
