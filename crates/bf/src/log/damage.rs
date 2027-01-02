//! The "no" to a log that does not verify, and what may still be written to one.

use super::load::Log;
use super::open_copy;
use crate::project::factory::{repository, KEPT};
use crate::refusal::R;
use crate::store::head::{read_head_at, Place};
use crate::store::Project;
use crate::strings;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// What an append does with a log that does not verify: a line of it was changed, or lines that its recorded head
/// counts are gone from the file, for now, as in the middle of a rebase of the state, or for good, as after a rollback.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnDamage {
    /// Write nothing. A line behind a broken one rests on something nobody can check, and it would be lost when the
    /// good copy of the file is put back.
    Refuse,
    /// Write all the same: the human takes the log as it stands, and their message is needed for that. The same step
    /// seals the whole log anew.
    Write,
}

/// Whether a log holds fewer events than its recorded head counts.
pub(crate) fn is_short(p: &Project, place: Place, log: &Log) -> bool {
    log.head_error.is_some()
        && read_head_at(p, place).is_some_and(|h| (log.events.len() as u64) < h.count)
}

/// The copy in git's own folder that holds the last line of a log that is shorter than its head says, in words. A printed
/// step made it before it brought an older version back, or it is the one that grows with the log, where its lines do not
/// go on from the log as it lies. Where they do, `open_copy::way_back` says so. No git process runs for it.
pub(crate) fn kept_copy(
    p: &Project,
    place: Place,
    events: &[Value],
    last_hash: &str,
) -> Option<String> {
    let (top, git, _) = repository(&p.root)?;
    let open = open_copy::of_log(p, place);
    let fits = open.is_some() && !open_copy::fitting(p, place, events).is_empty();
    let here: BTreeSet<&str> = events.iter().filter_map(|e| e["h"].as_str()).collect();
    let copies = fs::read_dir(git).ok()?.flatten().map(|e| e.path());
    let is_copy = |f: &PathBuf| {
        let name = f.file_name().map(|n| n.to_string_lossy());
        name.is_some_and(|n| n.starts_with(KEPT)) || (!fits && Some(f) == open.as_ref())
    };
    // How many lines of the copy are not here. One that holds nothing more brings nothing back.
    let more = |f: PathBuf| {
        let text = fs::read(&f).ok()?;
        let text = String::from_utf8_lossy(&text);
        let seal = |l: &str| {
            Some(
                serde_json::from_str::<Value>(l).ok()?["h"]
                    .as_str()?
                    .to_string(),
            )
        };
        let seals: BTreeSet<String> = text.lines().filter_map(seal).collect();
        let n = seals.iter().filter(|h| !here.contains(h.as_str())).count();
        // Of two that hold the same, the one that a step made is named: nothing writes to it again.
        let is_of_a_step = Some(&f) != open.as_ref();
        // The one that grows may end before the last line, when another engine wrote behind it. It is named all the same.
        let is_to_the_end = seals.contains(last_hash);
        (n > 0 && (is_to_the_end || !is_of_a_step)).then_some((is_to_the_end, n, is_of_a_step, f))
    };
    let (_, n, _, file) = copies.filter(is_copy).filter_map(more).max()?;
    // These words can go into the log, so they name no folder of this machine.
    let copy = match file.strip_prefix(&top) {
        Ok(below) => (
            "events.kept_copy.here",
            below.to_string_lossy().into_owned(),
        ),
        Err(_) => (
            "events.kept_copy.elsewhere",
            file.file_name()?.to_string_lossy().into_owned(),
        ),
    };
    let copy = strings::t(copy.0, &[("path", &copy.1)]);
    let key = match Some(&file) == open.as_ref() {
        true => "events.open_copy.unfit",
        false => "events.kept_copy",
    };
    Some(strings::t(key, &[("copy", &copy), ("n", &n.to_string())]))
}

/// The "no" to a log that does not verify, or nothing when it does.
pub(crate) fn refuse_damaged(place: Place, log: &Log) -> R<()> {
    refuse_unsound(
        place,
        log.chain_ok,
        log.chain_error.as_deref(),
        log.head_error.as_deref(),
    )
}

/// Whether these lines still go behind the damage of this log: the human's messages, which the hooks and any command that
/// finds one waiting write, and what they do to the absent flag, in the log of an intent that lost no line. A human who
/// comes back has to be able to end the flag while that log is damaged. The workspace log holds no flag, and takes nothing.
pub(crate) fn words_may_go(
    p: &Project,
    place: Place,
    log: &Log,
    items: &[(String, Value)],
) -> bool {
    place == Place::Intent
        && !is_short(p, place, log)
        && items.iter().all(|(kind, _)| kind.starts_with("absent."))
}

/// The refusal for a log whose chain is broken or whose head does not match.
pub(crate) fn refuse_unsound(
    place: Place,
    chain_ok: bool,
    chain_error: Option<&str>,
    head_error: Option<&str>,
) -> R<()> {
    let why = match chain_ok {
        true => head_error,
        false => Some(chain_error.unwrap_or_default()),
    };
    why.map_or(Ok(()), |why| Err(damaged(place, why)))
}

/// The one text of every "no" that rests on a log which does not verify. It names the ways on: the file is put back, the
/// human takes the log, or the work goes on in another session.
pub fn damaged(place: Place, why: &str) -> crate::refusal::Fail {
    let of = match place {
        Place::Workspace => "workspace",
        Place::Intent => "intent",
    };
    let text = |part: &str| strings::t(&format!("events.damaged_log.{part}.{of}"), &[]);
    crate::refusal::from_key(
        "events.damaged_log",
        &[
            ("which", &text("which")),
            ("why", why),
            ("elsewhere", &text("elsewhere")),
        ],
    )
}
