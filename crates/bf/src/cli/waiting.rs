//! `bf waiting`: every step the engine asks of the human in the workspace, with its space, its intent,
//! what it waits for and the link of its page; a hold of a space once, with the intents it stops; the
//! proposed rules and the changes of a space's files in groups apart (S-15, C-10).
//!
//! The command holds no list of kinds: the word and the sentence of each row come from the wait
//! registry's keys.

use super::{out, project, Args};
use crate::refusal::R;
use crate::strings::{self, t};
use crate::waits::{self, Entry, Kind};
use serde_json::Value;
use std::collections::BTreeSet;

fn is_hold(e: &Entry) -> bool {
    matches!(e.kind, Kind::Policy | Kind::BudgetCap)
}

pub(crate) fn cmd_waiting(args: &Args) -> R<()> {
    let p = project(args)?;
    let w = waits::list(&p)?;
    let mut v = w.to_json();
    v["workspace"] = Value::String(p.config.project.clone());
    let own = args
        .ctx
        .as_ref()
        .and_then(|c| c.intent.clone().map(|i| (c.space.clone(), i)));
    out(args, &v, || text(&p.config.project, &w, own.as_ref()));
    Ok(())
}

fn text(workspace: &str, w: &waits::Waiting, own: Option<&(String, String)>) -> String {
    let mut lines: Vec<String> = vec![format!(
        "{}: {}",
        t("cli.label.workspace", &[]),
        strings::clean(workspace)
    )];
    let mut parts: Vec<String> = Vec::new();
    if w.nothing() {
        parts.push(t("cli.waiting.none", &[]));
    } else {
        parts.push(first_group(w, own));
        parts.push(proposals_group(w));
        parts.push(space_changes_group(w));
        parts.push(t(
            "cli.waiting.count",
            &[
                ("entries", &w.entries.len().to_string()),
                ("intents", &w.intents_waiting().to_string()),
            ],
        ));
    }
    let mut body = strings::groups(&parts);
    for h in &w.heavy {
        body.push_str(&format!("{}\n", strings::clean(&waits::heavy_line(h))));
    }
    body.push_str(&format!("\n{}\n", t("cli.waiting.footer", &[])));
    lines.push(body);
    lines.join("\n")
}

fn first_group(w: &waits::Waiting, own: Option<&(String, String)>) -> String {
    let heading = t("cli.waiting.intents.heading", &[]);
    let rows_entries: Vec<&Entry> = w.entries.iter().filter(|e| !is_hold(e)).collect();
    let spaces: BTreeSet<String> = w
        .holds
        .iter()
        .map(|h| h.space.clone())
        .chain(rows_entries.iter().map(|e| e.space.clone()))
        .collect();
    let mut out = format!("{}\n", strings::clean(&heading));
    if spaces.is_empty() {
        out.push_str(&format!("{}\n", t("cli.waits.nothing", &[])));
        return out;
    }
    for space in spaces {
        for h in w.holds.iter().filter(|h| h.space == space) {
            out.push_str(&format!(
                "{}\n",
                t(
                    "cli.waiting.hold.head",
                    &[("space", &h.space), ("word", &h.kind.word())]
                )
            ));
            out.push_str(&format!("    {}\n", strings::clean(&h.sentence())));
            for (name, state) in &h.intents {
                out.push_str(&format!(
                    "    {}\n",
                    t(
                        "cli.waiting.hold.intent",
                        &[("intent", name), ("state", state)]
                    )
                ));
            }
        }
        let mine: Vec<&&Entry> = rows_entries.iter().filter(|e| e.space == space).collect();
        let rows: Vec<Vec<String>> = mine
            .iter()
            .map(|e| {
                let mark = if own.is_some_and(|(s, i)| *s == e.space && *i == e.intent) {
                    t("cli.intents.current", &[])
                } else {
                    String::new()
                };
                let word = e.kind.word();
                vec![
                    mark,
                    e.space.clone(),
                    e.intent.clone(),
                    if word.is_empty() { String::new() } else { word },
                    e.thing.clone(),
                    if e.link.is_empty() {
                        t("cli.waiting.no_link", &[])
                    } else {
                        e.link.clone()
                    },
                ]
            })
            .collect();
        for (line, e) in strings::columns(&rows).iter().zip(mine.iter()) {
            out.push_str(&format!("{line}\n    {}\n", strings::clean(&e.sentence())));
            if e.fields["decides_merge"] == true {
                out.push_str(&format!("    {}\n", t("cli.waits.note.decides_merge", &[])));
            }
        }
    }
    out
}

/// The link of a row, or the word for no recorded link.
fn link_text(r: &Value) -> String {
    match r["link"].as_str().filter(|l| !l.is_empty()) {
        Some(l) => strings::clean(l),
        None => t("cli.waiting.no_link", &[]),
    }
}

fn proposals_group(w: &waits::Waiting) -> String {
    let mut s = format!("{}\n", t("cli.waiting.proposals.heading", &[]));
    if w.proposals.is_empty() {
        s.push_str(&format!("{}\n", t("cli.waits.nothing", &[])));
    } else {
        for r in &w.proposals {
            s.push_str(&format!(
                "{}: {} {}\n",
                strings::clean(r["space"].as_str().unwrap_or("")),
                r["count"],
                link_text(r)
            ));
        }
        s.push_str(&format!("{}\n", t("cli.waiting.proposals.note", &[])));
    }
    s
}

fn space_changes_group(w: &waits::Waiting) -> String {
    let mut s = format!("{}\n", t("cli.waiting.space_changes.heading", &[]));
    if w.space_changes.is_empty() {
        s.push_str(&format!("{}\n", t("cli.waits.nothing", &[])));
    } else {
        for r in &w.space_changes {
            s.push_str(&format!(
                "{}\n",
                t(
                    "cli.waiting.space_changes.row",
                    &[
                        ("space", r["space"].as_str().unwrap_or("")),
                        ("files", &r["files"].to_string()),
                        ("since", r["since"].as_str().unwrap_or("")),
                        ("link", &link_text(r)),
                    ]
                )
            ));
        }
        s.push_str(&format!("{}\n", t("cli.waiting.space_changes.note", &[])));
    }
    s
}
