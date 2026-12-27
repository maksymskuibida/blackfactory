//! A range of ids, "D-4 to D-6", names each entry in it.

use super::lines::number_of;
use crate::flowcmd::clauses::phrases;
use crate::rulefiles::list::joins;
use std::collections::BTreeSet;

/// The signs that join two ids in one word: "D-4..D-6".
const JOINTS: [&str; 5] = ["...", "..", "\u{2013}", "\u{2014}", "-"];

/// The message with every id of a range written out. A range of rules names only its ends.
pub(in crate::flowcmd::word) fn spelled(text: &str, all_ids: &BTreeSet<String>) -> String {
    let to: Vec<String> = phrases("flowcmd.word.lines.to");
    let mut to = to;
    // "D-4 and D-6" is no range.
    to.retain(|w| !phrases("flowcmd.word.lines.and").contains(w));
    let words: Vec<&str> = text.split_inclusive(char::is_whitespace).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < words.len() {
        if let Some(all) = joined(words[i], all_ids) {
            out.push_str(&all);
            i += 1;
            continue;
        }
        let joint = words.get(i + 1).map(|w| w.trim().to_lowercase());
        let is_joint = joint.is_some_and(|w| to.contains(&w) || JOINTS.contains(&w.as_str()));
        let same_line = |w: &str| !w.contains('\n');
        let range = words
            .get(i + 2)
            .filter(|_| is_joint && same_line(words[i]) && same_line(words[i + 1]))
            .and_then(|last| range(words[i].trim(), last, all_ids));
        match range {
            Some(all) => {
                out.push_str(&all);
                i += 3;
            }
            None => {
                out.push_str(words[i]);
                i += 1;
            }
        }
    }
    out
}

/// A word that joins the ends of a range itself.
fn joined(word: &str, all_ids: &BTreeSet<String>) -> Option<String> {
    let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
    if all_ids.iter().any(|id| id.eq_ignore_ascii_case(bare)) {
        return None;
    }
    JOINTS.iter().find_map(|joint| {
        let mut places = word.match_indices(joint);
        places.find_map(|(at, _)| {
            let (first, last) = (&word[..at], &word[at + joint.len()..]);
            range(first, last, all_ids)
        })
    })
}

/// The ids from the first to the last, with what stands around them.
fn range(first: &str, last: &str, all_ids: &BTreeSet<String>) -> Option<String> {
    let is_sign = |c: char| !c.is_alphanumeric();
    let from = first.trim_start_matches(is_sign);
    let before = &first[..first.len() - from.len()];
    let from = from.trim_end_matches(['*', '_', '`']);
    if from.ends_with(is_sign) {
        return None;
    }
    let to = last.trim_matches(is_sign);
    let at = last.find(to)?;
    let behind = &last[at + to.len()..];
    let (letters, _) = from.rsplit_once('-')?;
    let low = number_of(from)?;
    let high = match to.rsplit_once('-') {
        Some((same, _)) if same.eq_ignore_ascii_case(letters) => number_of(to)?,
        Some(_) => return None,
        // "D-4 to 6 weeks" is no range.
        None if behind.trim().is_empty() && !behind.is_empty() && !behind.contains('\n') => {
            return None
        }
        None => to.parse().ok()?,
    };
    let is_in = |id: &&String| {
        let same = id
            .rsplit_once('-')
            .map(|(l, _)| l.eq_ignore_ascii_case(letters));
        let number = number_of(id).is_some_and(|n| low <= n && n <= high);
        same == Some(true) && number && !joins(id)
    };
    let mut ids: Vec<&String> = all_ids.iter().filter(is_in).collect();
    ids.sort_by_key(|id| number_of(id));
    if low >= high || ids.is_empty() {
        return None;
    }
    // The ends stay as they were written, also where they are no entry.
    let mut all = vec![from.to_string()];
    let ends = [low, high];
    let middle = ids
        .iter()
        .filter(|id| number_of(id).is_some_and(|n| !ends.contains(&n)));
    all.extend(middle.map(|id| id.to_string()));
    all.push(format!("{letters}-{high}"));
    Some([before, &all.join(" "), behind].concat())
}
