//! The word lists of the policy that the human's words are held against. The engine's own are the floor on every machine:
//! a word that makes a yes easier counts only when a change that the human asked for brought or took away that very word,
//! and one that makes a yes harder counts at once.

use super::HumanPol;
use std::collections::{BTreeMap, BTreeSet};

pub const WORD_LISTS: [&str; 5] = [
    "human.approval_words",
    REFUSALS,
    "human.harmless_phrases",
    "human.removal_words",
    "human.taking_words",
];
/// The one list that makes a yes harder with each word in it.
const REFUSALS: &str = "human.refusal_words";

/// The words that the human asked for, by list: taken out of the refusals, or put into another list. In small letters,
/// as a message is held against them.
pub type Asked = BTreeMap<String, BTreeSet<String>>;

pub fn list_of<'a>(human: &'a mut HumanPol, name: &str) -> &'a mut Vec<String> {
    match name {
        "human.approval_words" => &mut human.approval_words,
        "human.harmless_phrases" => &mut human.harmless_phrases,
        "human.removal_words" => &mut human.removal_words,
        "human.taking_words" => &mut human.taking_words,
        _ => &mut human.refusal_words,
    }
}

/// What makes a yes easier in the lists of `now` than in those of `was`, by list.
fn easier_than(was: &HumanPol, now: &HumanPol) -> Asked {
    let (mut was, mut now) = (was.clone(), now.clone());
    let small = |list: &[String]| -> BTreeSet<String> {
        let all = list.iter().map(|word| word.to_lowercase());
        all.collect()
    };
    let mut out = Asked::new();
    for name in WORD_LISTS {
        let was = small(list_of(&mut was, name));
        let now = small(list_of(&mut now, name));
        let words: BTreeSet<String> = match name {
            REFUSALS => was.difference(&now).cloned().collect(),
            _ => now.difference(&was).cloned().collect(),
        };
        if !words.is_empty() {
            out.insert(name.to_string(), words);
        }
    }
    out
}

/// What makes a yes easier in these lists than in the engine's own and was not asked for, by list.
pub fn not_asked_for(human: &HumanPol, asked: &Asked) -> Asked {
    let mut out = easier_than(&HumanPol::default(), human);
    for (name, words) in &mut out {
        let asked = asked.get(name);
        words.retain(|word| !asked.is_some_and(|all| all.contains(word)));
    }
    out.retain(|_, words| !words.is_empty());
    out
}

/// Take what makes a yes easier and was not asked for out of the lists. What makes it harder stays.
pub fn hold(human: &mut HumanPol, asked: &Asked) {
    let mut own = HumanPol::default();
    for (name, words) in not_asked_for(human, asked) {
        let is_held = |word: &String| words.contains(&word.to_lowercase());
        let (given, own) = (list_of(human, &name), list_of(&mut own, &name));
        if name == REFUSALS {
            own.retain(is_held);
            given.append(own);
            continue;
        }
        given.retain(|word| !is_held(word));
        // A list with none of the engine's words replaces them, and without it no yes would be left: the engine's
        // stands.
        if given.is_empty() {
            given.append(own);
        }
    }
}

/// The lists as a text writes them, with `base` for one that it does not have. A list that equals an older default is not
/// read as the one of today here: a word that never stood in a text cannot leave it. `None` where the text does not read.
fn written(text: &str, base: HumanPol) -> Option<HumanPol> {
    let table = toml::from_str::<toml::Table>(text).ok()?;
    let mut out = base;
    for name in WORD_LISTS {
        let (section, key) = name.split_once('.')?;
        if let Some(list) = table.get(section).and_then(|of| of.get(key)) {
            *list_of(&mut out, name) = list.clone().try_into().ok()?;
        }
    }
    Some(out)
}

/// The words that are asked for once the human's words had `new` accepted in the place of `old`: those of before that
/// still stand so, and those that this change itself brought. A word that made a yes easier in `old` already is none.
pub fn asked_after(before: &Asked, old: &str, new: &str) -> Asked {
    let mut out = before.clone();
    // Without a list the engine's is in force, but no word of refusal is taken out of one that was not there.
    let mut unwritten = HumanPol::default();
    unwritten.refusal_words.clear();
    let (old, new) = (written(old, unwritten), written(new, HumanPol::default()));
    let (Some(old), Some(new)) = (old, new) else {
        return out;
    };
    // The other way round it is what the change made harder again.
    for (name, words) in easier_than(&new, &old) {
        if let Some(all) = out.get_mut(&name) {
            all.retain(|word| !words.contains(word));
        }
    }
    for (name, words) in easier_than(&old, &new) {
        out.entry(name).or_default().extend(words);
    }
    out.retain(|_, words| !words.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_with_none_of_the_engines_words_leaves_the_engines_in_force() {
        let (plain, none) = (HumanPol::default(), Asked::new());
        let mut human = HumanPol {
            approval_words: vec!["whatever".into()],
            harmless_phrases: vec!["do not".into()],
            removal_words: vec!["... entfernen".into()],
            taking_words: vec!["nimm das log so".into()],
            refusal_words: vec!["NO".into(), "zzz".into()],
            ..HumanPol::default()
        };
        assert_eq!(not_asked_for(&human, &none).len(), WORD_LISTS.len());
        hold(&mut human, &none);
        assert_eq!(human.approval_words, plain.approval_words);
        assert_eq!(human.harmless_phrases, plain.harmless_phrases);
        assert_eq!(human.removal_words, plain.removal_words);
        assert_eq!(human.taking_words, plain.taking_words);
        assert_eq!(human.refusal_words[..3], ["NO", "zzz", "not"]);
        assert!(not_asked_for(&human, &none).is_empty());
        // An empty list makes a yes harder.
        human.approval_words.clear();
        human.harmless_phrases.clear();
        assert!(not_asked_for(&human, &none).is_empty());
    }

    #[test]
    fn an_ask_is_for_the_words_that_its_change_touched() {
        let text = |words: &str| format!("[human]\nrefusal_words = [{words}]\n");
        let all = |asked: &Asked| -> Vec<String> {
            let words = asked.get(REFUSALS).into_iter().flatten();
            words.cloned().collect()
        };
        let (few, more) = (text("\"No\", \"wait\""), text("\"no\""));
        let one = asked_after(&Asked::new(), &few, &more);
        assert_eq!(all(&one), ["wait"]);
        // Another change of the same line, or its comment, asks for nothing that stood there before.
        let other = text("\"no\", \"nah\"");
        let commented = other.replace("]\n", "] # ours\n");
        assert!(asked_after(&Asked::new(), &more, &other).is_empty());
        assert!(asked_after(&Asked::new(), &other, &commented).is_empty());
        assert_eq!(all(&asked_after(&one, &more, &commented)), ["wait"]);
        // A word that was put back is asked for no more.
        assert!(asked_after(&one, &more, &few).is_empty());
        // A list that was not there had no word to take out, and one that is gone takes none out either.
        assert!(asked_after(&Asked::new(), "", &more).is_empty());
        assert!(asked_after(&Asked::new(), &more, "").is_empty());
        // Where a text does not read, nobody saw what the other one lets in.
        assert!(asked_after(&Asked::new(), "oops =", &more).is_empty());
    }
}
