//! `bf page set gate-NAME URL --built DIR`: an article as the page of a gate, held against what the page tool checked.
//!
//! The page tool leaves `manifest.json` beside a page that it built from the data file of a gate and found whole. The engine reads no
//! HTML. It compares hashes: the data the article was built from with that of the gate as it is open now, and the built file with
//! the one that was checked. It opens no network connection, so what stands at the link is not known to it.

use super::events::{
    self, strings_of, GATE_OPENED, PAGE_HASH, PAGE_PUBLISHED, REMOVED, REPORT, SHOWS,
};
use super::final_facts::FORM;
use super::gather::{gather, gather_log, Want};
use super::kept_page;
use super::kept_rounds;
use super::word::press::{self, PRESS};
use crate::flow::decide::{decide, GateKind, Note};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The two files that the page tool leaves in the folder of an article.
const MANIFEST_FILE: &str = "manifest.json";
const PAGE: &str = "index.html";
/// The form of the manifest that this engine reads.
const CONTRACT: &str = "article/1";

/// The field that says which page the article was checked as. A page tool from before 0.1.7 does not know what a final page has to show.
const CHECKED: &str = "checked";
/// What stands there for an article that was built with `--added`: it says that what is new in it changes no promise.
const ADDED: &str = "added/1";

/// Record the link of an article and what was checked of it. The answer has the lines that the session has to hear.
pub fn set(cx: &mut Cx, page: &str, url: &str, dir: &Path) -> R<(Value, Vec<String>)> {
    crate::state::fold::require_sound(cx.state_now()?)?;
    crate::run::refuse_bad_link(page, url)?;
    let g = gather_log(cx)?;
    let of_page = |gate: &str| events::page_name(gate) == page;
    let Some(opened) = g.log.opened.iter().rev().find(|o| of_page(&o.gate)) else {
        return Err(from_key("flowcmd.built.not_open", &[("page", page)]));
    };
    let folder = dir.display().to_string();
    let of = [
        ("page", page),
        ("name", opened.gate.as_str()),
        ("dir", &folder),
    ];
    let read = |name: &str| fs::read(dir.join(name)).ok();
    let manifest = read(MANIFEST_FILE).and_then(|b| {
        let whole = serde_json::from_slice::<Value>(&b).ok()?;
        (whole["contract"] == CONTRACT).then_some((whole, b))
    });
    let (Some((manifest, as_built)), Some(html)) = (manifest, read(PAGE)) else {
        return Err(from_key("flowcmd.built.no_manifest", &of));
    };
    if opened.kind == GateKind::Final && manifest[CHECKED] != FORM {
        return Err(from_key("flowcmd.built.final", &of));
    }
    if manifest["page_data_hash"] != opened.page_data_hash.as_str() {
        return Err(from_key("flowcmd.built.other_data", &of));
    }
    let page_hash = util::sha256_hex(&html);
    if manifest["page_hash"] != page_hash.as_str() {
        return Err(from_key("flowcmd.built.edited", &of));
    }
    let is_added = manifest[CHECKED] == ADDED;
    let gates = decide(&g.input()).gates;
    let is_approved = gates.iter().any(|i| i.name == opened.gate && i.approved);
    let moved = match is_approved {
        // A record that does not read stops only the page that speaks for the promises.
        true => {
            promises_moved(cx, opened).or_else(|e| if is_added { Err(e) } else { Ok(vec![]) })?
        }
        false => Vec::new(),
    };
    let ids = moved.join(", ");
    let of_moved = [&of[..], &[("ids", &*ids)]].concat();
    if is_added && !moved.is_empty() {
        return Err(from_key("flowcmd.built.moved", &of_moved));
    }
    if is_added && !is_approved {
        return Err(from_key("flowcmd.built.no_yes", &of));
    }
    let report = manifest[REPORT].as_str().unwrap_or("");
    let mut line = json!({
        "name": page, "url": url, SHOWS: opened.page_data_hash, PAGE_HASH: page_hash, REPORT: report,
    });
    if let Some(id) = manifest[PRESS].as_str() {
        let lines = cx.log_lines()?;
        match press::of_article(&lines, &opened.gate, id, &String::from_utf8_lossy(&html)) {
            Some(press) => line[PRESS] = press,
            None => return Err(from_key("flowcmd.built.other_buttons", &of)),
        }
    }
    let has_buttons = line.get(PRESS).is_some();
    let (lines, turns) = (cx.log_lines()?, cx.state()?.turns.clone());
    let (shown, not_shown) = removed_of(&lines, &opened.gate, &manifest);
    if !shown.is_empty() {
        line[REMOVED] = json!(shown);
    }
    let as_built = String::from_utf8_lossy(&as_built);
    let of_round = (&lines[..], &turns[..]);
    // The file that is written over now can hold an article of a round before that a sync brought.
    let of_gate = g.log.rounds.iter().filter(|r| r.gate == opened.gate);
    let before = of_gate.rev().skip(1);
    kept_rounds::keep(cx.project(), &opened.gate, before)?;
    let hash = kept_page::keep_linked(cx.project(), &opened.gate, &as_built, of_round)?;
    if is_approved {
        // Each page after a yes is a version of its own, and the next one names what came with it.
        kept_rounds::keep_text(cx.project(), &opened.gate, &hash, &as_built)?;
    }
    line[events::MANIFEST] = json!(hash);
    crate::context::record::append(cx.project(), PAGE_PUBLISHED, line)?;
    let mut said = vec![checked_line(&page_hash)];
    if !has_buttons && !is_added {
        said.push(t("flowcmd.built.no_buttons", &[]));
    }
    // The page tool adds nothing to the page of a final gate.
    if is_approved && !is_added && opened.kind != GateKind::Final {
        let key = match moved.is_empty() {
            true => "flowcmd.built.name_added",
            false => "flowcmd.built.name_open",
        };
        said.push(t(key, &of_moved));
    }
    if !not_shown.is_empty() {
        let of = [("ids", not_shown.join(", "))];
        let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
        said.push(t("flowcmd.built.removed_missing", &of));
    }
    said.push(report_line(!report.is_empty()));
    let v = json!({
        "name": page, "url": url, PAGE_HASH: page_hash, "buttons": has_buttons, REPORT: !report.is_empty(),
    });
    Ok((v, said))
}

/// The promises of now that are others than those of the page data of this opening: edited, gone or new. An edit that the judge called
/// a fix is none, and neither is a promise whose text has a yes through another gate, because this page may have been opened over some
/// records alone. The page tool finds the same (`promises_moved` of `article.py`).
fn promises_moved(cx: &mut Cx, opened: &events::Opened) -> R<Vec<String>> {
    let g = gather(cx, None, Want { content: false })?;
    let st = decide(&g.input());
    let fp_now = |id: &str| g.promises.iter().find(|p| p.id == id).map(|p| &p.fp);
    let is_open = |id: &String| st.open_changes.iter().any(|c| &c.id == id);
    let is_fix = |id: &String, from: &String, to: &String| {
        let (id, from, to) = (id.clone(), from.clone(), to.clone());
        !is_open(&id) && st.notes.contains(&Note::Fix { id, from, to })
    };
    let same = |id: &String, fp: &String| fp_now(id).is_some_and(|n| n == fp || is_fix(id, fp, n));
    let edited = opened.snapshot.iter().filter(|s| !same(&s.id, &s.fp));
    // The last opening of each other gate that has its yes, without what the yes left out.
    let others = st
        .gates
        .iter()
        .filter(|i| i.approved && i.name != opened.gate);
    let last = |name: &String| g.log.opened.iter().rfind(|o| &o.gate == name);
    let approved: Vec<_> = others
        .filter_map(|i| last(&i.name))
        .flat_map(|o| &o.snapshot)
        .collect();
    let has_yes =
        |id: &String| !is_open(id) && approved.iter().any(|s| &s.id == id && same(id, &s.fp));
    let on_page = |id: &String| opened.snapshot.iter().any(|s| &s.id == id);
    let new = g
        .promises
        .iter()
        .filter(|p| !on_page(&p.id) && !has_yes(&p.id));
    Ok(edited
        .map(|s| s.id.clone())
        .chain(new.map(|p| p.id.clone()))
        .collect())
}

/// The promises that the gate says are gone: those that the article shows as gone, and the others.
fn removed_of(lines: &[Value], gate: &str, manifest: &Value) -> (Vec<String>, Vec<String>) {
    let is_opening = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == gate;
    let opened = lines.iter().rev().find(is_opening);
    let of_gate = opened.map(|l| strings_of(l, REMOVED)).unwrap_or_default();
    let on_article = strings_of(manifest, REMOVED);
    of_gate.into_iter().partition(|id| on_article.contains(id))
}

/// The line that names the page that was checked, by the start of its hash.
pub fn checked_line(page_hash: &str) -> String {
    let start = page_hash.get(..8).unwrap_or(page_hash);
    t("flowcmd.built.checked", &[("hash", start)])
}

/// The line on the report of whoever read the article cold: it is on the page, or a warning that none is.
pub fn report_line(is_there: bool) -> String {
    let key = match is_there {
        true => "flowcmd.built.report",
        false => "flowcmd.built.no_report",
    };
    t(key, &[])
}
