//! The project's layer list (D-14, R-15, R-16): the one decision that holds `layers`, or else the preset.
//! A component's `layer` is checked against the list only when the component is put (R-15); a later
//! revision of the list leaves it valid.

use crate::refusal::{from_key, R};
use crate::store::{str_list, Project};
use serde_json::Value;

/// The preset layers, in order (D-14, D-53).
pub const PRESET: [&str; 4] = ["interface", "application", "domain", "infrastructure"];

/// The IDs of the decisions that hold `layers`.
fn holders(decisions: &[Value]) -> Vec<String> {
    decisions
        .iter()
        .filter(|d| d.get("layers").is_some())
        .filter_map(|d| d.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
        .collect()
}

/// The list from a set of decisions: the one decision's `layers`, else the preset. More than one holder
/// is refused, naming them.
pub fn list_of(decisions: &[Value]) -> R<Vec<String>> {
    let held = holders(decisions);
    match held.len() {
        0 => Ok(PRESET.iter().map(|s| s.to_string()).collect()),
        1 => Ok(decisions
            .iter()
            .find(|d| d.get("layers").is_some())
            .map(|d| str_list(d, "layers"))
            .unwrap_or_default()),
        _ => Err(from_key(
            "cli.layers.two",
            &[("ids", &held.join(", ")), ("id", &held[0])],
        )),
    }
}

/// The project's layer list, in order.
pub fn layer_list(p: &Project) -> R<Vec<String>> {
    let kind = crate::schema::kind_by_name("decision");
    list_of(&p.list_records(kind)?)
}

/// The checks of a put that need the project: a component's layer is in the list, and a decision that
/// holds `layers` is the only one.
pub fn check_put(p: &Project, kind: &str, rec: &Value) -> R<()> {
    let id = rec.get("id").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "component" => {
            if let Some(layer) = rec.get("layer").and_then(|v| v.as_str()) {
                let list = layer_list(p)?;
                if !list.iter().any(|l| l == layer) {
                    return Err(from_key(
                        "cli.layers.outside",
                        &[("layer", layer), ("list", &list.join(", "))],
                    ));
                }
            }
        }
        "decision" => {
            if rec.get("layers").is_some() {
                let others: Vec<String> =
                    holders(&p.list_records(crate::schema::kind_by_name("decision"))?)
                        .into_iter()
                        .filter(|o| o != id)
                        .collect();
                if let Some(first) = others.first() {
                    return Err(from_key(
                        "cli.layers.second",
                        &[("id", id), ("other", first)],
                    ));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preset_when_no_decision_holds_layers() {
        let l = list_of(&[json!({"id":"D-1"})]).unwrap();
        assert_eq!(l, PRESET);
    }

    #[test]
    fn the_one_decision_gives_the_list() {
        let l = list_of(&[json!({"id":"D-1"}), json!({"id":"D-2","layers":["a","b"]})]).unwrap();
        assert_eq!(l, ["a", "b"]);
    }

    #[test]
    fn two_holders_are_refused() {
        let d = [
            json!({"id":"D-1","layers":["a"]}),
            json!({"id":"D-2","layers":["b"]}),
        ];
        assert!(list_of(&d).is_err());
    }
}
