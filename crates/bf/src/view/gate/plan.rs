//! The plan gate's own data: the review findings left open at the gate (R-31), and their problems on
//! the records they name. The gate module calls it for the plan stage only.

use crate::checks::review;
use crate::refusal::R;
use crate::store::{s, Project};
use serde_json::{json, Value};

/// The findings of the plan gate's review that the human accepted in their own words, each with its
/// title, level, the human's words as the engine recorded them with the reason and the follow-up they gave
/// (one line each, after the words; none for an accept made without them), and the records it names.
pub fn open_findings(p: &Project) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for f in review::findings(p, "plan")? {
        if f.outcome != "accepted" {
            continue;
        }
        let rec = p.require_record(&f.id)?;
        let level = if f.severity.is_empty() {
            "medium".to_string()
        } else {
            f.severity.clone()
        };
        out.push(json!({
            "id": f.id,
            "title": f.title,
            "level": level,
            "where": s(&rec, "where"),
            "words": f.words,
            "records": named_records(&rec),
        }));
    }
    Ok(out)
}

/// The record IDs a finding names: the record of its pin, and any ID written in its `where`.
fn named_records(rec: &Value) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    if let Some(r) = rec["pin"]["record"].as_str() {
        ids.push(r.to_string());
    }
    for w in s(rec, "where").split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')) {
        let mut parts = w.splitn(2, '-');
        let (a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let shaped = !a.is_empty()
            && a.chars().all(|c| c.is_ascii_uppercase())
            && !b.is_empty()
            && b.chars().all(|c| c.is_ascii_digit());
        if shaped && !ids.iter().any(|i| i == w) {
            ids.push(w.to_string());
        }
    }
    ids
}

/// The findings block of the page: the findings with a count per level, or nothing when none is open.
pub fn block(findings: &[Value]) -> Option<Value> {
    if findings.is_empty() {
        return None;
    }
    let count = |l: &str| findings.iter().filter(|f| f["level"] == l).count();
    Some(json!({
        "counts": {
            "critical": count("critical"), "high": count("high"),
            "medium": count("medium"), "low": count("low"),
        },
        "findings": findings,
    }))
}

/// Puts each finding's problem on the rows of the records it names.
pub fn apply_problems(sections: &mut [Value], findings: &[Value]) {
    for sec in sections.iter_mut() {
        let Some(rows) = sec["rows"].as_array_mut() else {
            continue;
        };
        for row in rows.iter_mut() {
            let id = row["id"].as_str().unwrap_or("").to_string();
            let mine: Vec<Value> = findings
                .iter()
                .filter(|f| {
                    f["records"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|x| x.as_str() == Some(id.as_str())))
                })
                .map(|f| json!({"kind": "finding", "id": f["id"], "title": f["title"], "level": f["level"]}))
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
}
