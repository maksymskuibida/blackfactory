//! Cutting the page template down to the parts one page uses.
//!
//! `views/dev/build.py` puts every part of the joined template between two comments and writes a plan in front of the first
//! one, naming the parts each page kind uses:
//!
//! ```text
//! <!--bf:pages {"kinds":{"map":{"parts":["common-bar","map"]}},"blocks":{"meter":["run"]},"when":{"questions":["questions"]}}-->
//! <!--bf:part common-bar-->
//! ...the part...
//! <!--/bf:part-->
//! ```
//!
//! `trim` keeps the parts the plan lists for the page's kind, adds the parts a field of the page data calls for (`when`, for
//! the kind or for every kind) and the parts that draw a type of section block the page carries (`blocks`, for every kind: the
//! contract lets any page carry any section block), leaves the rest out and removes every comment. A template with no plan, and a page whose
//! kind the plan does not list, come out whole, so a template of someone else's renders as it always did.

use crate::refusal::{refuse, Fail, R};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeSet;

const PLAN_OPEN: &str = "<!--bf:pages ";
const COMMENT_END: &str = "-->\n";
const PART_OPEN: &str = "<!--bf:part ";
const PART_CLOSE: &str = "<!--/bf:part-->\n";

/// Whether a field of the page data is there to draw: not missing, null, false, zero or empty text, and not an empty list. An
/// object counts even when it has no key, as it does in the page's own script (`{}` is true there).
fn present(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::Array(a) => !a.is_empty(),
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::Bool(true) | Value::Object(_) => true,
    }
}

/// The types of the section blocks of the page: `sections[].blocks[].type`.
fn block_types(data: &Value) -> BTreeSet<&str> {
    let sections = data["sections"].as_array().into_iter().flatten();
    let blocks = sections.flat_map(|s| s["blocks"].as_array().into_iter().flatten());
    blocks.filter_map(|b| b["type"].as_str()).collect()
}

fn broken(why: impl Into<String>) -> Fail {
    refuse(
        "cut the template down to the parts of the page",
        why,
        &["Build the template again with `python3 views/dev/build.py`."],
        "`python3 views/dev/build.py --check` passes.",
    )
}

fn names(v: &Value, what: &str) -> R<Vec<String>> {
    v.as_array()
        .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect())
        .ok_or_else(|| {
            broken(format!(
                "{what} of the page plan is not a list of part names"
            ))
        })
}

/// The names of the parts the page needs, or `None` when the plan does not list the page's kind (every part stays).
fn wanted(plan: &Value, data: &Value) -> R<Option<BTreeSet<String>>> {
    let Some(entry) = data["kind"].as_str().and_then(|k| plan["kinds"].get(k)) else {
        return Ok(None);
    };
    let mut keep: BTreeSet<String> = names(&entry["parts"], "the parts of a kind")?
        .into_iter()
        .collect();
    for when in [&entry["when"], &plan["when"]] {
        for (field, parts) in when.as_object().into_iter().flatten() {
            if present(&data[field.as_str()]) {
                keep.extend(names(parts, "a `when` entry")?);
            }
        }
    }
    let types = block_types(data);
    for (kind, parts) in plan["blocks"].as_object().into_iter().flatten() {
        if types.contains(kind.as_str()) {
            keep.extend(names(parts, "a `blocks` entry")?);
        }
    }
    Ok(Some(keep))
}

/// The template with the parts the page does not use cut out, and the plan and part comments taken out.
pub fn trim<'a>(template: &'a str, data: &Value) -> R<Cow<'a, str>> {
    cut(template, Some(data))
}

/// The template with every part, and the plan and part comments taken out. For tests that compare it with the cut page.
#[doc(hidden)]
pub fn whole(template: &str) -> R<Cow<'_, str>> {
    cut(template, None)
}

fn cut<'a>(template: &'a str, page: Option<&Value>) -> R<Cow<'a, str>> {
    let Some(start) = template.find(PLAN_OPEN) else {
        return Ok(Cow::Borrowed(template));
    };
    let json_at = start + PLAN_OPEN.len();
    let end = template[json_at..]
        .find(COMMENT_END)
        .ok_or_else(|| broken("the page plan comment is not closed"))?
        + json_at;
    let keep = match page {
        Some(data) => {
            let plan: Value = serde_json::from_str(&template[json_at..end])
                .map_err(|e| broken(format!("the page plan is not JSON: {e}")))?;
            wanted(&plan, data)?
        }
        None => None,
    };
    let mut out = String::with_capacity(template.len());
    out.push_str(&template[..start]);
    let mut rest = &template[end + COMMENT_END.len()..];
    let mut seen = BTreeSet::new();
    while let Some(i) = rest.find(PART_OPEN) {
        out.push_str(&rest[..i]);
        let after = &rest[i + PART_OPEN.len()..];
        let name_end = after
            .find(COMMENT_END)
            .ok_or_else(|| broken("a part comment is not closed"))?;
        let (name, body) = (&after[..name_end], &after[name_end + COMMENT_END.len()..]);
        let close = body
            .find(PART_CLOSE)
            .filter(|c| !body[..*c].contains(PART_OPEN))
            .ok_or_else(|| broken(format!("the part `{name}` is never closed")))?;
        if keep.as_ref().is_none_or(|k| k.contains(name)) {
            out.push_str(&body[..close]);
        }
        seen.insert(name.to_string());
        rest = &body[close + PART_CLOSE.len()..];
    }
    out.push_str(rest);
    if let Some(missing) = keep.iter().flatten().find(|n| !seen.contains(*n)) {
        return Err(broken(format!(
            "the page plan names the part `{missing}` and the template has none"
        )));
    }
    Ok(Cow::Owned(out))
}
