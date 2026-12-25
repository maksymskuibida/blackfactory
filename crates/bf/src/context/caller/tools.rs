//! Which tools run a command line or type a text, and in which field: the adapter's lists and the policy's.

use crate::adapter::ToolField;
use serde_json::Value;

/// Does the tool name match a policy entry, by name or by prefix (a trailing `*` is dropped)?
fn named_by(entry: &str, tool: &str) -> bool {
    let e = entry.trim().trim_end_matches('*');
    !e.is_empty() && tool.starts_with(e)
}

fn policy_list(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
}

/// The field of a tool in an adapter list, when the tool is one of its entries.
fn adapter_entry<'a>(list: &'a [ToolField], tool: &str) -> Option<&'a ToolField> {
    list.iter().find(|e| e.tool == tool)
}

/// Every string in a value, keys left out.
fn texts_of(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| texts_of(x, out)),
        Value::Object(m) => m.values().for_each(|x| texts_of(x, out)),
        _ => {}
    }
}

/// The texts a tool's input carries in a field, or every text of the input when the field is empty.
pub(crate) fn input_texts(ti: &Value, field: &str) -> Vec<String> {
    let mut out = Vec::new();
    if field.is_empty() {
        texts_of(ti, &mut out);
    } else if let Some(v) = ti.get(field) {
        texts_of(v, &mut out);
    }
    out
}

/// How a tool is listed for a rule: by the adapter with its field, or by the policy (every text).
pub(crate) fn listed(adapter: &[ToolField], policy: &Value, tool: &str) -> Option<String> {
    if let Some(e) = adapter_entry(adapter, tool) {
        return Some(e.field.to_string());
    }
    policy_list(policy)
        .any(|e| named_by(e, tool))
        .then(String::new)
}
