//! The manifest of the article that a yes was about, kept in git beside the page data of its gate.
//!
//! A yes is about the article that was recorded last with `bf page set --built` in the round it answers, before the human spoke:
//! a press on the article, a press on the gate's own page and words in the chat alike, because all of them approve the data of that
//! round. An article of another round, and one that was recorded after the human spoke, is not what they had before them.
//!
//! `bf page set --built` keeps the manifest of the article that it links, and those of the round that a message still waits on. The
//! yes keeps the one it is about. Both files are written over by the next, and `kept_rounds` keeps the text of each round before that.
//! The log holds the hash, and a text that is another one than the log names is not used. The next opening of the gate names the file in its data, or why
//! there is none, and the page tool marks what differs from it.

use super::events::{
    page_name, put_before, strings_of, LastYes, GATE_OPENED, IN_CHAT, MANIFEST, PAGE_HASH,
    PAGE_PUBLISHED, REMOVED, SHOWS,
};
use super::gather::data_dir;
use crate::flow::decide::in_ranges;
use crate::project::linked as file;
use crate::refusal::R;
use crate::state::fold::Turn;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The field of the page data that names the manifest of the page approved last, or in `none` why there is none.
pub const APPROVED_PAGE: &str = "approved_page";
const NO_ARTICLE: &str = "no_article";
const LOST: &str = "lost";

/// The names begin as no other file of the folder does: the name of a gate can hold a dot, so `gate-plan.page.json` could be the
/// data of a gate of its own.
fn linked(p: &Project, gate: &str) -> PathBuf {
    data_dir(p).join(file::name_of(&page_name(gate)))
}

fn approved_name(gate: &str) -> String {
    format!("approved-{}.json", page_name(gate))
}

/// Whether the human could know a line when they spoke at `turn`: it stands before their message, and is none that a sync put there
/// afterwards.
pub fn known_at(lines: &[Value], turn: u64) -> impl Fn(&Value) -> bool {
    let message = lines.iter().rfind(|l| l["seq"].as_u64() == Some(turn));
    let hidden = message.map(put_before).unwrap_or_default();
    move |l| {
        let seq = l["seq"].as_u64();
        seq.is_some_and(|seq| seq < turn && !in_ranges(&hidden, seq))
    }
}

/// The opening of the round that is open, and the lines of its articles, by the data that they show.
fn round_of<'a>(lines: &'a [Value], gate: &str) -> Option<(&'a Value, Vec<&'a Value>)> {
    let is_opening = |l: &Value| l["kind"] == GATE_OPENED && l["gate"] == gate;
    let at = lines.iter().rposition(is_opening)?;
    let (opened, page) = (&lines[at], page_name(gate));
    let is_article = |l: &&Value| {
        let has_page = l[PAGE_HASH].as_str().is_some_and(|h| !h.is_empty());
        let is_page = l["kind"] == PAGE_PUBLISHED && l["name"] == page.as_str();
        is_page && has_page && l[SHOWS] == opened["page_data_hash"]
    };
    Some((opened, lines[at..].iter().filter(is_article).collect()))
}

/// The article of the open round with a button that approves by this sentence. The sentence names the page, so it does not matter
/// where the line of its link came from.
pub fn pressed<'a>(lines: &'a [Value], gate: &str, said: &str) -> Option<&'a Value> {
    let (_, articles) = round_of(lines, gate)?;
    let mut articles = articles.into_iter().rev();
    articles.find(|l| crate::words::done::approves(&l["press"], said))
}

/// The line of the article that a yes to this gate is about when the human gave it at `turn`: the one that a press names, else the
/// last one of the open round that they could know. `press`: the message, when it is a press.
pub fn article_at<'a>(
    lines: &'a [Value],
    gate: &str,
    turn: u64,
    press: Option<&str>,
) -> Option<&'a Value> {
    if let Some(article) = press.and_then(|said| pressed(lines, gate, said)) {
        return Some(article);
    }
    let (opened, articles) = round_of(lines, gate)?;
    let is_known = known_at(lines, turn);
    is_known(opened).then_some(())?;
    articles.into_iter().rev().find(|l| is_known(l))
}

/// The removed promises that the page of a yes says are gone, with their words: the page that a press names, else the one that was
/// linked last when the human spoke at `turn`. A gate that was shown in the chat has no page that could say it.
pub fn removed_shown(lines: &[Value], gate: &str, turn: u64, press: Option<&str>) -> Vec<String> {
    if let Some(article) = press.and_then(|said| pressed(lines, gate, said)) {
        return strings_of(article, REMOVED);
    }
    let Some((opened, _)) = round_of(lines, gate) else {
        return Vec::new();
    };
    let of_opening = strings_of(opened, REMOVED);
    if press.is_some() {
        return of_opening;
    }
    let (page, is_known) = (page_name(gate), known_at(lines, turn));
    let is_link = |l: &&Value| l["kind"] == PAGE_PUBLISHED && l["name"] == page.as_str();
    let mut links = lines.iter().rev().filter(is_link);
    match links.find(|l| is_known(l)) {
        Some(link) if link["url"] == IN_CHAT => Vec::new(),
        Some(link) if link[PAGE_HASH].is_string() => strings_of(link, REMOVED),
        Some(_) => of_opening,
        None => Vec::new(),
    }
}

/// The manifests that are kept for this round, as they were built.
fn texts_of(p: &Project, gate: &str) -> Vec<String> {
    let held = fs::read_to_string(linked(p, gate));
    held.map_or(Vec::new(), |held| file::manifests(&held))
}

/// The file of the linked article, when it is not as a link wrote it: it cannot be read, holds no text, or holds one that is none of
/// `known`, the hashes that the log names. A file that only lacks a text is none: the lines of the log can come before the files.
pub fn changed_link(p: &Project, gate: &str, known: &[&str]) -> Option<PathBuf> {
    let path = linked(p, gate);
    let held = match fs::read(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        held => held.unwrap_or_default(),
    };
    let texts = file::manifests(&String::from_utf8_lossy(&held));
    let is_known = |x: &String| known.contains(&util::sha256_hex(x.as_bytes()).as_str());
    (texts.is_empty() || !texts.iter().all(is_known)).then_some(path)
}

/// Keep the manifest of the article that is linked now, beside those that a message without a recorded word could still be about.
/// Gives its hash, for the line of the link.
pub fn keep_linked(
    p: &Project,
    gate: &str,
    manifest: &str,
    (lines, turns): (&[Value], &[Turn]),
) -> R<String> {
    let waiting = turns.iter().filter(|x| !x.used);
    let needed: Vec<String> = waiting
        .filter_map(|x| {
            let press = x.is_press().then_some(x.text.as_str());
            hash_in(article_at(lines, gate, x.seq, press)?)
        })
        .collect();
    let hash = util::sha256_hex(manifest.as_bytes());
    let mut texts = texts_of(p, gate);
    texts.retain(|x| {
        let of = util::sha256_hex(x.as_bytes());
        of != hash && needed.contains(&of)
    });
    texts.push(manifest.to_string());
    fs::create_dir_all(data_dir(p))?;
    util::atomic_write(&linked(p, gate), file::to_text(&texts).as_bytes())?;
    Ok(hash)
}

/// The manifest with this hash, when it is still kept.
pub fn linked_text(p: &Project, gate: &str, hash: &str) -> Option<String> {
    let mut texts = texts_of(p, gate).into_iter();
    texts.find(|x| util::sha256_hex(x.as_bytes()) == hash)
}

/// The manifest with this hash, from the file of the linked article or from that of the approved one.
pub fn text_with(p: &Project, gate: &str, hash: &str) -> Option<String> {
    let approved = || fs::read_to_string(data_dir(p).join(approved_name(gate))).ok();
    let is_it = |x: &String| util::sha256_hex(x.as_bytes()) == hash;
    linked_text(p, gate, hash).or_else(|| approved().filter(is_it))
}

/// Keep the manifest of the article that the yes is about. False when it could not be written.
pub fn keep_approved(p: &Project, gate: &str, manifest: &str) -> bool {
    let file = data_dir(p).join(approved_name(gate));
    util::atomic_write(&file, manifest.as_bytes()).is_ok()
}

/// What the page data says of the article of the last yes: the file beside it and its hash, or why there is none. When the file is
/// gone or another one, also the line that says so.
pub fn for_data(
    p: &Project,
    gate: &str,
    last: Option<&LastYes>,
) -> (Option<Value>, Option<String>) {
    let none = |why: &str| Some(json!({ "none": why }));
    let hash = match last {
        None => return (None, None),
        Some(LastYes::NoArticle) => return (none(NO_ARTICLE), None),
        Some(LastYes::Lost) => return (none(LOST), None),
        Some(LastYes::Kept(hash)) => hash,
    };
    let file = approved_name(gate);
    let path = data_dir(p).join(&file);
    match fs::read(&path).is_ok_and(|b| util::sha256_hex(&b) == *hash) {
        true => (Some(json!({"file": file, "sha256": hash})), None),
        false => {
            let path = path.display().to_string();
            (
                none(LOST),
                Some(t("flowcmd.kept_page.gone", &[("path", &path)])),
            )
        }
    }
}

/// The hash of the manifest in the line of a link. An engine from before wrote none.
pub fn hash_in(line: &Value) -> Option<String> {
    let hash = line[MANIFEST].as_str().filter(|h| !h.is_empty());
    hash.map(String::from)
}
