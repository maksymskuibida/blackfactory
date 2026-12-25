//! The snapshot of a gate: for each promise in the records its id, its text and its fingerprint, kept with
//! the gate as it was opened.
//!
//! The text is the whole item as the record writes it (the sentence and every part), because a part counts
//! in the fingerprint: a judge that saw only the sentence could not tell what an edit of a part changed.

use crate::flow::fingerprint::fingerprint;
use crate::flow::page::{promise_set, Item, Page, ParseError};
use serde_json::{json, Value};

/// One promise as a gate opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snap {
    pub id: String,
    pub fp: String,
    pub text: String,
}

/// An item of the records that is no promise, as the page of a gate showed it: what it said, and under which section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Also {
    pub id: String,
    pub kind: String,
    pub section: String,
    pub fp: String,
}

/// The items of these records that are no promise. The human's yes to a gate approves no text of them, but the gate
/// says that they were on its page.
pub fn also(pages: &[Page]) -> Vec<Also> {
    let mut out = Vec::new();
    for page in pages {
        let promises: Vec<usize> = page.promises().iter().map(|i| i.line).collect();
        let others = page.items.iter().filter(|i| !promises.contains(&i.line));
        out.extend(others.map(|i| Also {
            id: i.id.clone(),
            kind: i.kind.to_ascii_lowercase(),
            section: i.section.clone(),
            fp: fingerprint(i),
        }));
    }
    out
}

pub fn also_json(also: &[Also]) -> Value {
    let of = |a: &Also| json!({"id": a.id, "kind": a.kind, "section": a.section, "fp": a.fp});
    also.iter().map(of).collect()
}

/// Read back from an event. A gate that an older engine opened has none.
pub fn also_from_json(v: &Value) -> Vec<Also> {
    let text = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    let all = v.as_array().into_iter().flatten();
    all.map(|e| Also {
        id: text(e, "id"),
        kind: text(e, "kind"),
        section: text(e, "section"),
        fp: text(e, "fp"),
    })
    .collect()
}

/// The item written as a record writes it: the line of the item, then each part indented, a part with
/// more than one line continuing on lines indented deeper.
pub fn render_item(item: &Item) -> String {
    let mut out = format!("- {} | {} | {}\n", item.id, item.kind, item.sentence);
    for (name, text) in &item.parts {
        let mut lines = text.split('\n');
        let first = lines.next().unwrap_or("");
        if name.is_empty() {
            out.push_str(&format!("  {first}\n"));
        } else {
            out.push_str(&format!("  {name}: {first}\n"));
        }
        for more in lines {
            out.push_str(&format!("    {more}\n"));
        }
    }
    out
}

/// The snapshot of the promises of these records, sorted by id. A duplicate promise id is the parser's
/// input error.
pub fn take(pages: &[Page]) -> Result<Vec<Snap>, ParseError> {
    let set = promise_set(pages)?;
    let mut out = Vec::with_capacity(set.len());
    for p in set {
        let item = pages
            .iter()
            .flat_map(|pg| pg.promises())
            .find(|it| it.id == p.id && fingerprint(it) == p.fp);
        let text = item.map(render_item).unwrap_or_default();
        out.push(Snap {
            id: p.id,
            fp: p.fp,
            text,
        });
    }
    Ok(out)
}

/// The snapshot as the event keeps it.
pub fn to_json(snap: &[Snap]) -> Value {
    Value::Array(
        snap.iter()
            .map(|s| json!({"id": s.id, "fp": s.fp, "text": s.text}))
            .collect(),
    )
}

/// The snapshot read back from an event. An entry that lacks an id or a fingerprint is left out.
pub fn from_json(v: &Value) -> Vec<Snap> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let id = e["id"].as_str().filter(|x| !x.is_empty())?;
                    let fp = e["fp"].as_str().filter(|x| !x.is_empty())?;
                    Some(Snap {
                        id: id.to_string(),
                        fp: fp.to_string(),
                        text: e["text"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;

    const REC: &str = "# R\n\napprove: rule\n\n## S\n- N-1 | promise | One.\n  quote: the words\n    that go on\n  state: open\n- N-2 | rule | Two.\n- N-3 | context | Not a promise.\n";

    fn page(text: &str) -> Page {
        parse("r.md", text).unwrap()
    }

    #[test]
    fn a_snapshot_holds_each_promise_with_its_whole_text() {
        let s = take(&[page(REC)]).unwrap();
        let ids: Vec<&str> = s.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["N-1", "N-2"]);
        assert_eq!(
            s[0].text,
            "- N-1 | promise | One.\n  quote: the words\n    that go on\n  state: open\n"
        );
        assert_eq!(s[0].fp.len(), 64);
    }

    #[test]
    fn the_rendered_text_reads_back_to_the_same_fingerprint() {
        let s = take(&[page(REC)]).unwrap();
        for snap in &s {
            let back = page(&snap.text);
            assert_eq!(back.items.len(), 1);
            assert_eq!(fingerprint(&back.items[0]), snap.fp);
        }
    }

    #[test]
    fn a_part_that_changes_changes_the_text_and_the_fingerprint() {
        let a = take(&[page(REC)]).unwrap();
        let b = take(&[page(&REC.replace("the words", "other words"))]).unwrap();
        assert_ne!(a[0].fp, b[0].fp);
        assert_ne!(a[0].text, b[0].text);
        assert_eq!(a[1], b[1]);
    }

    #[test]
    fn a_snapshot_goes_through_json_unchanged() {
        let s = take(&[page(REC)]).unwrap();
        assert_eq!(from_json(&to_json(&s)), s);
    }

    #[test]
    fn what_is_no_promise_is_kept_with_its_section_and_goes_through_json_unchanged() {
        let a = also(&[page(REC)]);
        let of: Vec<(&str, &str)> = a.iter().map(|x| (&*x.id, &*x.section)).collect();
        assert_eq!(of, [("N-3", "S")]);
        assert_eq!(also_from_json(&also_json(&a)), a);
        assert_eq!(also_from_json(&Value::Null), []);
        let changed = also(&[page(&REC.replace("Not a promise", "No promise"))]);
        assert_ne!(a, changed);
    }

    #[test]
    fn a_promise_id_used_twice_is_the_parsers_input_error() {
        let e = take(&[page(REC), page(REC)]).unwrap_err();
        assert_eq!(e.file, "r.md");
    }
}
