//! The amendment page (C-22, R-32): the amendment's reason, its changed records field by field with the
//! old and the new value and the change list of each field (C-17), then its unchanged records.
//!
//! The page reads the amendment's set and its stored changes from the replayed run log and the records as
//! they stand. It copies the reason and the records' own fields and nothing else of the log: no working copy
//! path, no branch name and no artifact link reaches the data (TH-13).

use super::index::page_row;
use super::shared::*;
use crate::events::{Amend, State};
use crate::refusal::{self, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// A field's value as the page shows it in a line.
fn show(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(show).collect::<Vec<_>>().join("; "),
        other => other.to_string(),
    }
}

/// What the amendment is, in words: the first sentence of its reason, else the titles of the records it names,
/// else their IDs. The ID itself is shown beside it, small.
fn amendment_title(p: &Project, a: &Amend) -> String {
    if !a.title.trim().is_empty() {
        return a.title.trim().to_string();
    }
    let reason = reason_of(a);
    let first = reason
        .split(". ")
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches('.')
        .to_string();
    if !first.is_empty() {
        return shorten(&first, 140);
    }
    let titles: Vec<String> = a
        .ids
        .iter()
        .filter_map(|id| p.get_record(id).ok().flatten())
        .map(|r| show(&r["title"]))
        .filter(|t| !t.is_empty())
        .collect();
    if titles.is_empty() {
        a.ids.join(", ")
    } else {
        shorten(&titles.join("; "), 140)
    }
}

/// A text cut at a word boundary to at most `max` characters.
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(h, _)| h);
    format!("{}...", cut.trim_end_matches([',', ';', ' ']))
}

/// Why the amendment was made: the reasons its narrowing gave, once each, then the words of its withdrawal.
fn reasons_of(a: &Amend) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let s = s.trim();
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    };
    match &a.reasons {
        Value::String(s) => add(s),
        Value::Object(m) => m.values().for_each(|v| add(&show(v))),
        Value::Array(l) => l.iter().for_each(|v| add(&show(v))),
        _ => {}
    }
    add(&a.withdrawn_why);
    out
}

/// The reasons as one text: one reason as it is, several as sentences one after the other, so a reason that already
/// ends in a full stop is not followed by a semicolon.
fn join_reasons(all: &[String]) -> String {
    if all.len() < 2 {
        return all.first().cloned().unwrap_or_default();
    }
    all.iter()
        .map(|s| {
            if s.ends_with(['.', '!', '?']) {
                s.clone()
            } else {
                format!("{s}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn reason_of(a: &Amend) -> String {
    join_reasons(&reasons_of(a))
}

/// The change list of one record: its words and fields that differ between the approved version and the
/// version now, worked out by the revision code of C-17, grouped by field.
fn field_changes(id: &str, was: &Value, now: &Value) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if !was.is_object() || !now.is_object() {
        return out;
    }
    let (old, new) = (json!({id: {"rec": was}}), json!({id: {"rec": now}}));
    let all = revision_changes(&[(1, &old), (2, &new)]);
    for c in all.get(id).cloned().unwrap_or_default() {
        let f = c["field"].as_str().unwrap_or("").to_string();
        out.entry(f).or_default().push(c);
    }
    out
}

/// The fields of a changed record, old and new, in field order, with each field's change list.
fn changed_fields(id: &str, was: &Value, now: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut lists = field_changes(id, was, now);
    let (empty, w, n) = (Map::new(), was.as_object(), now.as_object());
    let (w, n) = (w.unwrap_or(&empty), n.unwrap_or(&empty));
    let mut names: Vec<&String> = w.keys().chain(n.keys()).collect();
    names.sort();
    names.dedup();
    let mut fields = Vec::new();
    let mut all = Vec::new();
    for f in names {
        let (o, nv) = (
            w.get(f).cloned().unwrap_or(Value::Null),
            n.get(f).cloned().unwrap_or(Value::Null),
        );
        let changes = lists.remove(f).unwrap_or_default();
        all.extend(changes.iter().cloned());
        fields
            .push(json!({"field": f, "old": o, "new": nv, "changed": o != nv, "changes": changes}));
    }
    (fields, all)
}

/// The words a changed row carries for how its record changed, read from the strings.
fn how_word(how: &str) -> String {
    match how {
        "new" => t("view.amendment.how.new", &[]),
        "removed" => t("view.amendment.how.removed", &[]),
        _ => t("view.amendment.how.changed", &[]),
    }
}

fn changed_entry(c: &Value) -> (Value, Value) {
    let (id, rec, was) = (c["id"].as_str().unwrap_or(""), &c["record"], &c["was"]);
    let how = c["how"].as_str().unwrap_or("changed");
    let title = match rec["title"].as_str().filter(|s| !s.is_empty()) {
        Some(x) => x.to_string(),
        None => show(&was["title"]),
    };
    let (fields, _) = changed_fields(id, was, rec);
    let mut entry =
        json!({"id": id, "title": title, "how": how, "kept": c["kept"] == true, "fields": fields});
    if c["mark"].is_object() {
        entry["mark"] = c["mark"].clone();
    }
    // The row carries no body and no change list: the page reads them from `amendment.changed`, which holds
    // each record once.
    let row = json!({"id": id, "title": title,
        "handled": {"tone": if c["kept"] == true { "open" } else { "accepted" }, "text": how_word(how)}});
    (entry, row)
}

pub(crate) fn build(p: &Project, st: &State, arg: Option<&str>) -> R<Value> {
    let Some(a) = arg.and_then(|id| st.amends.iter().find(|a| a.id == id)) else {
        return Err(refusal::from_key(
            "view.amendment.not_amendment",
            &[("id", arg.unwrap_or(""))],
        ));
    };
    // The set: what the amendment names, what its operations touch and what its narrowing kept.
    let mut set: Vec<&String> = a
        .ids
        .iter()
        .chain(a.touched.iter())
        .chain(a.keep.iter())
        .collect();
    set.sort();
    set.dedup();
    let (mut changed, mut changed_rows) = (Vec::new(), Vec::new());
    for c in &a.changes {
        let (e, r) = changed_entry(c);
        changed.push(e);
        changed_rows.push(r);
    }
    // What the held checkpoint operations leave, as the plan will read after the approval.
    let held = crate::held::of(p, st)?.filter(|h| h.amend == a.id);
    let mut leave = held.as_ref().map(|h| h.changes()).unwrap_or_default();
    // A record the narrowing already lists keeps its approved old version; it takes the record the operations
    // leave and the mark of what they do.
    for c in changed.iter_mut() {
        if let Some(i) = leave.iter().position(|l| l["id"] == c["id"]) {
            let l = leave.remove(i);
            let (e, _) = changed_entry(&json!({"id": c["id"], "how": c["how"], "kept": c["kept"],
                "record": l["record"], "was": a.changes.iter().find(|x| x["id"] == c["id"]).map(|x| x["was"].clone()).unwrap_or(Value::Null),
                "mark": l["mark"]}));
            *c = e;
        }
    }
    for c in leave {
        let (e, r) = changed_entry(&c);
        changed.push(e);
        changed_rows.push(r);
    }
    let (mut unchanged, mut unchanged_rows) = (Vec::new(), Vec::new());
    for id in set {
        if a.changes.iter().any(|c| c["id"] == id.as_str())
            || changed.iter().any(|c| c["id"] == id.as_str())
        {
            continue;
        }
        let Some(rec) = p.get_record(id)? else {
            continue;
        };
        let title = show(&rec["title"]);
        let mut fields = Vec::new();
        for (f, v) in rec.as_object().into_iter().flatten() {
            fields.push(json!({"field": f, "value": v}));
        }
        unchanged.push(json!({"id": id, "title": title, "fields": fields}));
        unchanged_rows.push(json!({"id": id, "title": title,
            "handled": {"tone": "accepted", "text": t("view.amendment.unchanged_tag", &[])}}));
    }
    let reason = reason_of(a);
    let reasons = reasons_of(a);
    let title_ids = amendment_title(p, a);
    let status = match a.status.as_str() {
        "approved" => "ok",
        "withdrawn" => "accepted",
        _ => "wait",
    };
    let page_title = title_ids.clone();
    let mut v = base(
        p,
        "amendment",
        &format!("amendment-{}", a.id),
        vec![
            t("view.amendment.crumb.all", &[]),
            p.config.project.clone(),
            a.id.clone(),
        ],
        (&a.status, status),
        &page_title,
        &reason,
        vec![
            fact(
                &t("view.amendment.fact.changed", &[]),
                changed.len(),
                &t("view.amendment.fact.changed_sub", &[]),
            ),
            fact(
                &t("view.amendment.fact.unchanged", &[]),
                unchanged.len(),
                &t("view.amendment.fact.unchanged_sub", &[]),
            ),
        ],
    );
    if let Some(o) = v.as_object_mut() {
        o.remove("built_at");
    }
    v["amendment"] = json!({"id": a.id, "title": title_ids, "status": a.status, "reason": reason,
        "reasons": reasons, "changed": changed, "unchanged": unchanged});
    if let Some(h) = &held {
        v["amendment"]["held"] = h.page();
    }
    v["back"] = json!({"text": t("view.amendment.back", &[]), "href": "index.html"});
    // The findings of the amendment's design review, as a gate page carries them.
    v["review"] = crate::checks::review::page_section(p, st, &a.id)?;
    v["sections"] = json!([
        {"id": "changed", "title": t("view.amendment.section.changed", &[]),
            "hint": t("view.amendment.section.changed_hint", &[]), "open": true, "blocks": [], "rows": changed_rows},
        {"id": "unchanged", "title": t("view.amendment.section.unchanged", &[]),
            "hint": t("view.amendment.section.unchanged_hint", &[]), "open": false, "blocks": [], "rows": unchanged_rows},
    ]);
    Ok(v)
}

/// The rows this page kind adds to the index's state section: one for each amendment.
pub(crate) fn index_rows(p: &Project, st: &State) -> R<Vec<Value>> {
    Ok(st
        .amends
        .iter()
        .map(|a| {
            page_row(
                &a.id,
                &amendment_title(p, a),
                &format!("amendment-{}.html", a.id),
                "",
                &a.status,
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::join_reasons;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn several_reasons_read_as_sentences_and_never_end_in_a_full_stop_and_a_semicolon() {
        let one = join_reasons(&v(&["It stays as it is"]));
        assert_eq!(one, "It stays as it is");
        let two = join_reasons(&v(&["First reason.", "Second reason"]));
        assert_eq!(two, "First reason. Second reason.");
        assert!(!two.contains(".;") && !two.contains(';'), "{two}");
        assert_eq!(join_reasons(&[]), "");
    }
}
