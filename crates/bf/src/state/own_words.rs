//! The engine's own entries in words. Records use the same ids: a project can number its promises `P-1`, `P-2` as the
//! engine numbers the edits of the policy. So wherever an entry is named, it is said what it is.
//!
//! Only ids of entries belong here. An id alone does not tell an entry from a promise, so the caller has to know.

use crate::strings::t;

/// The start of the ids of each kind, and the words for one entry and for more of them.
const KINDS: [(&str, &str, &str); 8] = [
    ("P-", "entry.own.policy", "entry.own.policy.more"),
    ("D-", "entry.own.decision", "entry.own.decision.more"),
    (
        "V-",
        "entry.own.verification",
        "entry.own.verification.more",
    ),
    ("RP-", "entry.own.proposal", "entry.own.proposal.more"),
    ("RC-", "entry.own.rule_file", "entry.own.rule_file.more"),
    ("RF-", "entry.own.taken", "entry.own.taken.more"),
    ("RA-", "entry.own.settings", "entry.own.settings.more"),
    ("RI-", "entry.own.intent_rule", "entry.own.intent_rule.more"),
];

fn kind_of(id: &str) -> Option<usize> {
    KINDS.iter().position(|(start, ..)| id.starts_with(start))
}

/// The text with a capital in front.
pub fn with_capital(text: &str) -> String {
    let mut signs = text.chars();
    let first = signs.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + signs.as_str()
}

/// An entry for the middle of a sentence: "the change of the policy, P-1". An id of another form, such as the one of a
/// change of a promise on a list, stands as it is.
pub fn entry(id: &str) -> String {
    match kind_of(id) {
        Some(k) => t(KINDS[k].1, &[("ids", id)]),
        None => id.to_string(),
    }
}

/// The same for the start of a line.
pub fn at_start(id: &str) -> String {
    match kind_of(id) {
        Some(_) => with_capital(&entry(id)),
        None => id.to_string(),
    }
}

/// Entries in a sentence, those of one kind together.
pub fn entries(ids: &[String]) -> String {
    let mut kinds: Vec<(Option<usize>, Vec<&str>)> = Vec::new();
    for id in ids {
        let kind = kind_of(id);
        match kinds.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, same)) => same.push(id),
            None => kinds.push((kind, vec![id])),
        }
    }
    let said = kinds.iter().map(|(kind, same)| match (kind, &same[..]) {
        (Some(_), [one]) => entry(one),
        (Some(k), _) => t(KINDS[*k].2, &[("ids", &same.join(", "))]),
        (None, _) => same.join(", "),
    });
    said.collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_said_in_words_and_any_other_id_stands_alone() {
        assert_eq!(entry("P-1"), "the change of the policy, P-1");
        assert_eq!(at_start("P-1"), "The change of the policy, P-1");
        assert_eq!(at_start("chg-P-1"), "chg-P-1");
        let ids = ["D-1", "P-1", "D-2"].map(String::from);
        let said = "the decisions D-1, D-2; the change of the policy, P-1";
        assert_eq!(entries(&ids), said);
        for (start, one, more) in KINDS {
            let (one, more) = (t(one, &[("ids", "X")]), t(more, &[("ids", "X")]));
            assert!(
                one.contains('X') && more.contains('X') && one != more,
                "{start}"
            );
        }
    }
}
