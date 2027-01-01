//! `bf page set gate-NAME URL --built DIR`: an article as the page of a gate, held against what the page tool checked.
//!
//! The page tool leaves `manifest.json` beside a page that it built from the data file of a gate and found whole. The engine reads no
//! HTML. It compares hashes: the data the article was built from with that of the gate as it is open now, and the built file with
//! the one that was checked. It opens no network connection, so what stands at the link is not known to it.

use super::events::{
    self, strings_of, GATE_OPENED, PAGE_HASH, PAGE_PUBLISHED, REMOVED, REPORT, SHOWS,
};
use super::final_facts::FORM;
use super::gather::gather_log;
use super::kept_page;
use super::kept_rounds;
use super::word::press::{self, PRESS};
use crate::flow::decide::GateKind;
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
    line[events::MANIFEST] = json!(hash);
    crate::context::record::append(cx.project(), PAGE_PUBLISHED, line)?;
    let mut said = vec![checked_line(&page_hash)];
    if !has_buttons {
        said.push(t("flowcmd.built.no_buttons", &[]));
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
