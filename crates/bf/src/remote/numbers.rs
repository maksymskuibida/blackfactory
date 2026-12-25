//! The numbers and ids in a line: how a field is reached, which id the engine counted, and the next free one. Which
//! fields of a line hold them says the table of the kinds (`log::kinds`).

use crate::facts::own_lines::PREFIX;
use crate::flow::page::ID_MAX;
use crate::flowcmd::events as flow;
pub use crate::log::kinds::moves::{In, Row, VERIFICATION};
pub use crate::log::kinds::{row_of, TABLE};
use serde_json::Value;
use std::collections::BTreeSet;

/// Call `f` on every value at `path` in `v`.
pub fn each_at(v: &mut Value, path: &str, f: &mut dyn FnMut(&mut Value)) {
    let (first, rest) = match path.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (path, None),
    };
    let mut go = |x: &mut Value| match rest {
        Some(rest) => each_at(x, rest, f),
        None => f(x),
    };
    match first.strip_suffix("[]") {
        Some(name) => {
            let items = v.get_mut(name).and_then(Value::as_array_mut);
            items.into_iter().flatten().for_each(&mut go);
        }
        None => {
            if let Some(x) = v.get_mut(first) {
                go(x);
            }
        }
    }
}

/// The id a line was given by the engine's count, with its letter: `("D", 4)` for `D-4`. None for a line that has
/// none, or whose id somebody chose.
pub fn counted(line: &Value) -> Option<(&'static str, u64)> {
    let row = row_of(line["kind"].as_str()?)?;
    let (letter, path) = row.counted?;
    let mut at = line;
    for part in path.split('.') {
        at = at.get(part)?;
    }
    Some((letter, number_of(at, letter)?))
}

/// The fields that may hold a key of the cleanup list which somebody chose.
const KEYS: &[(&str, &str)] = &[
    (flow::CLEANUP_ADDED, "key"),
    (flow::CLEANUP_REMOVED, "key"),
    (flow::CLEANUP_STAYS, "key"),
    (flow::LIST_SHOWN, "cleanup[]"),
];

/// Whether the field at this path of a line of this kind holds a key of the cleanup list.
pub fn holds_key(kind: &str, path: &str) -> bool {
    KEYS.contains(&(kind, path))
}

/// The key that a line puts on the cleanup list.
pub fn key_added(line: &Value) -> Option<&str> {
    let added = line["kind"] == flow::CLEANUP_ADDED;
    added.then(|| line["key"].as_str()).flatten()
}

/// The next free key after one that somebody chose, such as `tree-2`. It never looks like a key that the engine counts
/// or like one of an entry without a seal.
pub fn free_key(key: &str, used: &BTreeSet<String>) -> String {
    let ours = |k: &str| number_of(&Value::from(k), "C").is_some() || k.starts_with(PREFIX);
    let made = |n: u64, sign: char| {
        let end = format!("{sign}{n}");
        let room = ID_MAX.saturating_sub(end.len());
        let start: String = key.chars().take(room).collect();
        start + &end
    };
    let all = (2..).flat_map(|n| [made(n, '-'), made(n, '.')]);
    let mut free = all.filter(|k| !ours(k) && !used.contains(k));
    free.next().unwrap_or_default()
}

/// The number of an id of this letter, as text (`D-4`) or, for a verification, as the number alone.
pub fn number_of(v: &Value, letter: &str) -> Option<u64> {
    if letter == VERIFICATION {
        if let Some(n) = v.as_u64() {
            return Some(n);
        }
    }
    v.as_str()?
        .strip_prefix(letter)?
        .strip_prefix('-')?
        .parse()
        .ok()
}

/// The letter and the number an id is made of.
pub fn split(id: &str) -> Option<(&str, u64)> {
    let (letter, n) = id.split_once('-')?;
    Some((letter, n.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::NEW_KINDS;
    use serde_json::json;

    #[test]
    fn a_kind_has_one_row() {
        let kinds: BTreeSet<&str> = TABLE.iter().map(|r| r.kind).collect();
        assert_eq!(kinds.len(), TABLE.len());
    }

    #[test]
    fn every_kind_the_engine_appends_has_a_row() {
        let missing: Vec<&&str> = NEW_KINDS.iter().filter(|k| row_of(k).is_none()).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_path_reaches_every_value_it_stands_for() {
        let mut v = json!({"acts": [{"entries": ["D-1", "D-2"]}, {"x": 1}, {"entries": ["D-3"]}],
            "source": {"seq": 7}});
        let mut seen = Vec::new();
        each_at(&mut v, "acts[].entries[]", &mut |x| seen.push(x.clone()));
        assert_eq!(seen, [json!("D-1"), json!("D-2"), json!("D-3")]);
        each_at(&mut v, "source.seq", &mut |x| *x = json!(9));
        assert_eq!(v["source"]["seq"], 9);
        each_at(&mut v, "nothing.here[]", &mut |_| panic!());
    }

    #[test]
    fn a_free_key_looks_like_no_key_of_the_engine() {
        let used: BTreeSet<String> = ["tree", "tree-2", "C.2"].map(str::to_string).into();
        assert_eq!(free_key("tree", &used), "tree.2");
        assert_eq!(free_key("from", &used), "from.2");
        assert_eq!(free_key("C", &used), "C.3");
        let long = free_key(&"a".repeat(ID_MAX), &used);
        assert!(crate::flow::page::id_ok(&long) && long.ends_with("a-2"));
    }

    #[test]
    fn an_id_somebody_chose_is_not_counted() {
        let of = |v: Value| counted(&v);
        assert_eq!(
            of(json!({"kind": "decision.added", "id": "D-4"})),
            Some(("D", 4))
        );
        assert_eq!(
            of(json!({"kind": "verify.started", "n": 2})),
            Some(("V", 2))
        );
        assert_eq!(of(json!({"kind": "cleanup.added", "key": "my-tree"})), None);
        assert_eq!(
            of(json!({"kind": "hook.added", "id": "H-3"})),
            Some(("H", 3))
        );
        assert_eq!(of(json!({"kind": "word.recorded"})), None);
    }
}
