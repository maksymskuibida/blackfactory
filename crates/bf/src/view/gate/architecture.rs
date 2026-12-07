//! The architecture gate's own data (C-19): the threats, markets and legal section first, each
//! component's four fields, the layer list, the graph, and the problem signals on the records they
//! concern. The gate module calls it for the architecture stage only.

use crate::layers;
use crate::refusal::R;
use crate::schema;
use crate::signals::{self, Signal};
use crate::store::{s, str_list, Project};
use serde_json::{json, Value};
use std::collections::HashMap;

/// The ID of the first section of the page.
pub const SECTION: &str = "threats_security_legal";
/// The key of the section's label in `views/contract/strings.json`.
pub const SECTION_KEY: &str = "section.threats_security_legal";

/// The points a field holds: a list as its items, a string as one point, nothing as none. A string is
/// never split by sentence, so the page shows only what the record holds.
fn points(rec: &Value, key: &str) -> Vec<String> {
    match rec.get(key) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.to_string())
            .collect(),
        Some(Value::String(t)) if !t.trim().is_empty() => vec![t.clone()],
        _ => Vec::new(),
    }
}

/// The words of a text that can be an ID: the runs of letters, digits and hyphens.
fn id_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
}

/// Whether a text names an ID as a whole word.
fn mentions(text: &str, id: &str) -> bool {
    id_words(text).any(|w| w == id)
}

fn links_to(rec: &Value, id: &str) -> bool {
    str_list(rec, "links").iter().any(|l| l == id)
}

/// The threats, markets and legal section, built from the rows the gate module already made for
/// the threat, markets and legal records, which keep their round marks and change lists.
fn threat_section(p: &Project, rows: Vec<Value>) -> R<Value> {
    let mut rows = rows;
    let threats = p.list_records(schema::kind_by_name("threat"))?;
    let titles = designed_titles(p)?;
    for row in rows.iter_mut() {
        let id = row["id"].as_str().unwrap_or("").to_string();
        if let Some(t) = threats.iter().find(|t| s(t, "id") == id) {
            let body = row["body"].as_array().cloned().unwrap_or_default();
            // The points of a threat replace the one paragraph the plain row made of them.
            let labels: Vec<String> = [
                "sweep_core.view.label.6",
                "sweep_core.view.design_row.1",
                "sweep_core.view.design_row.2",
                "sweep_core.view.label.5",
            ]
            .iter()
            .map(|k| format!("{}: ", crate::strings::t(k, &[])))
            .collect();
            let mut out: Vec<Value> = body
                .into_iter()
                .filter(|b| {
                    let line = b["text"].as_str().unwrap_or("");
                    !labels.iter().any(|pre| line.starts_with(pre.as_str()))
                })
                .collect();
            for f in ["attack", "mitigation", "rejected", "not_covered"] {
                out.push(json!({"type": "list", "field": f, "items": points(t, f)}));
            }
            row["body"] = json!(out);
            row["threat"] = threat_fields(t, &titles);
        }
    }
    // The legal rows come through the gate module's own loop, so they keep their round marks and
    // change list; only their own fields are added here.
    let legals = p.list_records(schema::kind_by_name("legal"))?;
    for row in rows.iter_mut() {
        let id = row["id"].as_str().unwrap_or("").to_string();
        let Some(l) = legals.iter().find(|l| s(l, "id") == id) else {
            continue;
        };
        for k in ["severity", "market", "where", "action", "outcome"] {
            let v = s(l, k);
            if !v.is_empty() {
                let line = crate::strings::t(&format!("pages.k2.legal.{k}"), &[("value", v)]);
                if let Some(b) = row["body"].as_array_mut() {
                    b.push(json!({"type": "text", "text": line}));
                }
            }
        }
    }
    for m in p.list_records(schema::kind_by_name("markets"))? {
        // A markets record already in the rows keeps its list of markets as points.
        if let Some(row) = rows.iter_mut().find(|r| r["id"] == s(&m, "id")) {
            row["body"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type": "list", "field": "markets", "items": points(&m, "markets")}));
        }
    }
    Ok(json!({
        "id": SECTION,
        "title": crate::strings::t("pages.k2.arch.threats_title", &[]),
        "label_key": SECTION_KEY,
        "hint": "",
        "open": true,
        "blocks": [],
        "rows": rows,
    }))
}

/// The title of every designed record, by ID, for the records a threat links to.
fn designed_titles(p: &Project) -> R<HashMap<String, String>> {
    let mut titles = HashMap::new();
    for k in schema::KINDS.iter().filter(|k| k.designed) {
        for r in p.list_records(Some(k))? {
            titles.insert(s(&r, "id").to_string(), s(&r, "title").to_string());
        }
    }
    Ok(titles)
}

/// The records a threat's card links to: the ones its `links` name, then the ones its `protects` text
/// names. Each shows once, with its title when the record exists. The threat is never its own link.
fn linked_records(t: &Value, titles: &HashMap<String, String>) -> Vec<Value> {
    let own = s(t, "id");
    let mut ids = str_list(t, "links");
    ids.extend(
        id_words(s(t, "protects"))
            .filter(|w| titles.contains_key(*w))
            .map(|w| w.to_string()),
    );
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for id in ids {
        if id == own || seen.contains(&id) {
            continue;
        }
        out.push(json!({"id": id, "title": titles.get(&id).cloned().unwrap_or_default()}));
        seen.push(id);
    }
    out
}

/// The threat's own data for its card. `severity` and `links` are left out when the record has none, so a
/// record written before they existed gives the data it always gave.
fn threat_fields(t: &Value, titles: &HashMap<String, String>) -> Value {
    let mut out = json!({
        "protects": s(t, "protects"),
        "attack": points(t, "attack"),
        "mitigation": points(t, "mitigation"),
        "rejected": points(t, "rejected"),
        "not_covered": points(t, "not_covered"),
    });
    let severity = s(t, "severity");
    if !severity.is_empty() {
        out["severity"] = json!(severity);
    }
    let linked = linked_records(t, titles);
    if !linked.is_empty() {
        out["links"] = json!(linked);
    }
    out
}

/// Puts the threats, markets and legal section before every other one. The rows the plain threat and
/// markets sections held move into it, so no record shows twice.
pub fn place(p: &Project, sections: &mut Vec<Value>) -> R<()> {
    let mut moved: Vec<Value> = Vec::new();
    sections.retain(|sec| {
        let id = sec["id"].as_str().unwrap_or("");
        if id == "threat" || id == "markets" || id == "legal" {
            moved.extend(sec["rows"].as_array().cloned().unwrap_or_default());
            false
        } else {
            true
        }
    });
    sections.retain(|sec| sec["id"] != SECTION);
    sections.insert(0, threat_section(p, moved)?);
    Ok(())
}

/// Each signal as the problem a row shows.
fn problem(sig: &Signal) -> Value {
    json!({"kind": "signal", "signal": sig.kind, "detail": sig.detail, "ids": sig.ids})
}

fn named(rec: &Value) -> Value {
    json!({"id": s(rec, "id"), "title": s(rec, "title")})
}

/// Adds the component fields and the signals to the rows, and gives the graph data under
/// `architecture`.
pub fn enrich(p: &Project, sections: &mut [Value], v: &mut Value) -> R<()> {
    let list_of = |k: &str| p.list_records(schema::kind_by_name(k));
    let reqs = list_of("requirement")?;
    let comps = list_of("component")?;
    let units = list_of("unit")?;
    let decisions = list_of("decision")?;
    let threats = list_of("threat")?;
    let layer_list = layers::layer_list(p)?;
    let own = decisions
        .iter()
        .find(|d| d.get("layers").is_some())
        .map(|d| s(d, "id").to_string());
    let sigs = signals::compute(&reqs, &comps, &units, &layer_list);

    let known = |c: &Value| {
        c.get("layer")
            .and_then(|l| l.as_str())
            .is_some_and(|l| layer_list.iter().any(|x| x == l))
    };
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut details = Vec::new();
    for c in &comps {
        let id = s(c, "id");
        let layer = c.get("layer").cloned().unwrap_or(Value::Null);
        nodes.push(
            json!({"id": id, "title": s(c, "title"), "layer": layer, "known_layer": known(c)}),
        );
        for d in str_list(c, "depends_on") {
            if comps.iter().any(|x| s(x, "id") == d) {
                edges.push(json!({"from": id, "to": d}));
            }
        }
        let title_of = |x: &str| {
            reqs.iter()
                .find(|r| s(r, "id") == x)
                .map(|r| s(r, "title").to_string())
        };
        let requirements: Vec<Value> = str_list(c, "links")
            .iter()
            .filter_map(|l| title_of(l).map(|t| json!({"id": l, "title": t})))
            .collect();
        details.push(json!({
            "id": id,
            "title": s(c, "title"),
            "layer": layer,
            "known_layer": known(c),
            "depends_on": str_list(c, "depends_on"),
            "depended_by": comps.iter().filter(|x| str_list(x, "depends_on").iter().any(|d| d == id)).map(|x| s(x, "id")).collect::<Vec<_>>(),
            "files": str_list(c, "files"),
            "entities": c.get("entities").cloned().unwrap_or_else(|| json!([])),
            "requirements": requirements,
            "decisions": decisions.iter().filter(|d| links_to(d, id)).map(named).collect::<Vec<_>>(),
            "threats": threats.iter().filter(|t| links_to(t, id) || mentions(s(t, "protects"), id)).map(named).collect::<Vec<_>>(),
            "signals": sigs.iter().filter(|g| g.ids.iter().any(|i| i == id)).map(problem).collect::<Vec<_>>(),
        }));
    }
    let gaps = threats
        .iter()
        .filter(|t| !points(t, "not_covered").is_empty())
        .count();
    for sec in sections.iter_mut() {
        let sid = sec["id"].as_str().unwrap_or("").to_string();
        let Some(rows) = sec["rows"].as_array_mut() else {
            continue;
        };
        for row in rows.iter_mut() {
            let id = row["id"].as_str().unwrap_or("").to_string();
            if sid == "component" {
                if let Some(d) = details.iter().find(|d| d["id"] == id.as_str()) {
                    row["component"] = json!({
                        "depends_on": d["depends_on"],
                        "layer": d["layer"],
                        "known_layer": d["known_layer"],
                        "files": d["files"],
                        "entities": d["entities"],
                    });
                }
            }
            let mine: Vec<Value> = sigs
                .iter()
                .filter(|g| g.ids.contains(&id))
                .map(problem)
                .collect();
            if mine.is_empty() {
                continue;
            }
            match row["problems"].as_array_mut() {
                Some(a) => a.extend(mine),
                None => row["problems"] = json!(mine),
            }
        }
    }
    v["architecture"] = json!({
        "layers": {
            "list": layer_list,
            "source": if own.is_some() { "project" } else { "preset" },
            "decision": own,
        },
        "nodes": nodes,
        "edges": edges,
        "components": details,
        "signals": sigs.iter().map(|g| json!({"kind": g.kind, "ids": g.ids, "detail": g.detail})).collect::<Vec<_>>(),
        "threats": {"count": threats.len(), "gaps_open": gaps},
    });
    Ok(())
}
