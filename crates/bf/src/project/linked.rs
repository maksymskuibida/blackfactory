//! The file with the manifests of the linked articles of a gate, as the page data and the sync both read it.
//!
//! Each link writes the file over, so two machines that link within one round leave two texts of it. Both hold a list, and nothing
//! in the list depends on its order, so the two lists make one that lacks nothing.

use serde_json::{json, Value};

/// The name of the file for the page of a gate.
pub fn name_of(page: &str) -> String {
    format!("linked-{page}.json")
}

/// Whether the file at `path`, one of the factory's own, is such a file.
pub fn is_one(path: &str) -> bool {
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    name.starts_with("linked-gate-") && name.ends_with(".json") && parts.next() == Some("data")
}

pub fn to_text(manifests: &[String]) -> String {
    json!({ "manifests": manifests }).to_string()
}

/// The manifests in such a file, as they were built. A file with no list is one manifest: an engine from before wrote it so.
pub fn manifests(held: &str) -> Vec<String> {
    let whole = serde_json::from_str::<Value>(held).unwrap_or_default();
    match whole["manifests"].as_array() {
        Some(list) => {
            let texts = list.iter().filter_map(|x| x.as_str());
            texts.map(String::from).collect()
        }
        None => vec![held.to_string()],
    }
}

/// The same, when the file is whole: a list of texts alone, or one manifest.
fn whole(held: &str) -> Option<Vec<String>> {
    let read = serde_json::from_str::<Value>(held).ok()?;
    let is_whole = match read.get("manifests") {
        Some(list) => list.as_array()?.iter().all(Value::is_string),
        None => read["contract"].is_string(),
    };
    is_whole.then(|| manifests(held))
}

/// One text with the manifests of both, those of `there` first. None when one of the two cannot be read as such a file.
pub fn both(there: &str, here: &str) -> Option<String> {
    let mut all = whole(there)?;
    for text in whole(here)? {
        if !all.contains(&text) {
            all.push(text);
        }
    }
    Some(to_text(&all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_files_make_one_that_lacks_nothing_and_holds_nothing_twice() {
        let of = |all: &[&str]| to_text(&all.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(
            both(&of(&["a", "b"]), &of(&["b", "c"])),
            Some(of(&["a", "b", "c"]))
        );
        let old = "{\"contract\": \"article/1\",\n \"points\": []}\n";
        assert_eq!(both(old, &of(&["a"])), Some(of(&[old, "a"])));
        for broken in [
            "",
            "{\"manifests\": [\"a\"",
            "{\"manifests\": [1]}",
            "{\"manifests\": 1}",
            "[]",
        ] {
            assert_eq!(both(broken, &of(&["a"])), None, "{broken}");
            assert_eq!(both(&of(&["a"]), broken), None, "{broken}");
        }
    }

    #[test]
    fn only_the_file_of_a_linked_article_is_one() {
        let data = "factory/spaces/s/intents/i/data";
        assert!(is_one(&format!("{data}/linked-gate-plan.v2.json")));
        for other in [
            "approved-gate-plan.json",
            "gate-linked-gate-a.json",
            "linked-gate-plan.md",
        ] {
            assert!(!is_one(&format!("{data}/{other}")), "{other}");
        }
        assert!(!is_one(
            "factory/spaces/s/intents/i/records/linked-gate-plan.json"
        ));
    }
}
