//! The fingerprint of a promise and the hash of a promise set.
//!
//! The fingerprint is a SHA-256 over the promise's id, kind, sentence and all of its parts except `state`,
//! each text trimmed and with every run of white space collapsed to one space. Fields are length-prefixed, so
//! no two different promises share the bytes that are hashed.
//!
//! Order never counts. Reordering items in a file or between files changes no fingerprint (an item is hashed
//! alone). Reordering the parts of an item changes none either: the parts are sorted by name, then text,
//! before they are hashed. This is a choice of this module, since the specification is silent on it: a part
//! is a statement of the promise, and moving it around says nothing new.
//!
//! The hash of a promise set is a SHA-256 over the lines `id TAB fingerprint LF` sorted by id.
//! Both hashes start with a version line, so a later form can be told from this one.

use super::page::Item;
use crate::util::sha256_hex;

/// A promise as the engine knows it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Promise {
    pub id: String,
    /// The fingerprint, as lower-case hex.
    pub fp: String,
    /// The sentence, for the pages and the open list.
    pub text: String,
    /// Where it stands now, for an input error and for a command that prints the place.
    pub file: String,
    pub line: usize,
}

/// The part name that a fingerprint leaves out: where the promise stands is no part of what it says.
const LEFT_OUT: &str = "state";

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn field(out: &mut String, text: &str) {
    out.push_str(&text.len().to_string());
    out.push(':');
    out.push_str(text);
    out.push('\n');
}

/// The fingerprint of one item, whatever its kind.
pub fn fingerprint(item: &Item) -> String {
    let mut parts: Vec<(String, String)> = item
        .parts
        .iter()
        .filter(|(name, _)| name != LEFT_OUT)
        .map(|(name, text)| (name.clone(), collapse(text)))
        .collect();
    parts.sort();
    let mut buf = String::from("bf-promise-1\n");
    field(&mut buf, &collapse(&item.id));
    field(&mut buf, &collapse(&item.kind));
    field(&mut buf, &collapse(&item.sentence));
    for (name, text) in &parts {
        field(&mut buf, name);
        field(&mut buf, text);
    }
    sha256_hex(buf.as_bytes())
}

/// The hash of a set of promises, or of any list of (id, fingerprint) pairs, in any order.
pub fn promise_set_hash(set: &[Promise]) -> String {
    let mut pairs: Vec<(&str, &str)> = set.iter().map(|p| (p.id.as_str(), p.fp.as_str())).collect();
    pairs.sort();
    hash_pairs(&pairs)
}

/// The same for pairs already at hand (a snapshot, an approved set).
pub fn hash_pairs(pairs: &[(&str, &str)]) -> String {
    let mut sorted = pairs.to_vec();
    sorted.sort();
    let mut buf = String::from("bf-promise-set-1\n");
    for (id, fp) in sorted {
        buf.push_str(id);
        buf.push('\t');
        buf.push_str(fp);
        buf.push('\n');
    }
    sha256_hex(buf.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::gen::Rng;
    use super::super::page::{parse, promise_set, Fault};
    use super::*;

    fn item(text: &str) -> Item {
        parse("t.md", text).unwrap().items.remove(0)
    }

    const BASE: &str = "## S\n- N-1 | promise | The page says hello.\n  quote: hi there\n  more: detail\n  state: open\n";

    #[test]
    fn the_fingerprint_is_stable_hex() {
        let a = fingerprint(&item(BASE));
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(a, fingerprint(&item(BASE)));
    }

    #[test]
    fn state_is_left_out_and_every_other_part_counts() {
        let a = fingerprint(&item(BASE));
        let other_state = BASE.replace("state: open", "state: done");
        assert_eq!(a, fingerprint(&item(&other_state)));
        let no_state = BASE.replace("  state: open\n", "");
        assert_eq!(a, fingerprint(&item(&no_state)));
        let edited = BASE.replace("detail", "details");
        assert_ne!(a, fingerprint(&item(&edited)));
        let sentence = BASE.replace("hello", "hullo");
        assert_ne!(a, fingerprint(&item(&sentence)));
        let kind = BASE.replace("promise", "rule");
        assert_ne!(a, fingerprint(&item(&kind)));
        let id = BASE.replace("N-1", "N-2");
        assert_ne!(a, fingerprint(&item(&id)));
    }

    #[test]
    fn white_space_and_part_order_change_nothing() {
        let a = fingerprint(&item(BASE));
        let spaced = "## S\n- N-1   |  promise |  The   page  says hello. \n    quote:   hi    there\n    more: detail\n";
        assert_eq!(a, fingerprint(&item(spaced)));
        let swapped =
            "## S\n- N-1 | promise | The page says hello.\n  more: detail\n  quote: hi there\n";
        assert_eq!(a, fingerprint(&item(swapped)));
        let folded = "## S\n- N-1 | promise | The page says hello.\n  quote: hi\n    there\n  more: detail\n";
        assert_eq!(a, fingerprint(&item(folded)));
    }

    #[test]
    fn a_word_moved_between_fields_is_another_promise() {
        let a = fingerprint(&item("## S\n- N-1 | promise | ab\n  more: c\n"));
        let b = fingerprint(&item("## S\n- N-1 | promise | a\n  more: bc\n"));
        assert_ne!(a, b);
    }

    #[test]
    fn a_part_added_twice_counts_twice() {
        let one = fingerprint(&item("## S\n- N-1 | promise | x\n  link: a\n"));
        let two = fingerprint(&item("## S\n- N-1 | promise | x\n  link: a\n  link: a\n"));
        assert_ne!(one, two);
    }

    fn random_set(rng: &mut Rng) -> String {
        let mut out = String::from("# T\napprove: rule\n\n## S\n");
        let count = 2 + rng.below(12);
        for i in 0..count {
            let kind = *rng.pick(&["promise", "rule", "context"]);
            out.push_str(&format!(
                "- P-{i} | {kind} | Sentence {} here.\n",
                rng.below(5)
            ));
            for name in ["quote", "more", "undo"] {
                if rng.chance(40) {
                    out.push_str(&format!("  {name}: text {}\n", rng.below(4)));
                }
            }
        }
        out
    }

    #[test]
    fn the_set_hash_ignores_the_order_of_items_and_of_files() {
        for seed in 1..60 {
            let mut rng = Rng::new(seed);
            let text = random_set(&mut rng);
            let page = parse("a.md", &text).unwrap();
            let whole = promise_set(std::slice::from_ref(&page)).unwrap();
            let reference = promise_set_hash(&whole);
            // The items in another order, and split over two files.
            let mut items = page.items.clone();
            rng.shuffle(&mut items);
            let cut = rng.below(items.len() + 1);
            let first = super::super::page::Page {
                file: "b.md".into(),
                items: items[..cut].to_vec(),
                ..page.clone()
            };
            let second = super::super::page::Page {
                file: "c.md".into(),
                items: items[cut..].to_vec(),
                ..page.clone()
            };
            let mut files = vec![first, second];
            if rng.chance(50) {
                files.reverse();
            }
            let moved = promise_set(&files).unwrap();
            assert_eq!(reference, promise_set_hash(&moved), "seed {seed}");
            assert_eq!(whole.len(), moved.len());
        }
    }

    #[test]
    fn the_set_hash_follows_one_edit_one_add_and_one_removal() {
        let text = "## S\n- A-1 | promise | one\n- A-2 | promise | twin\n";
        let base = promise_set(&[parse("a.md", text).unwrap()]).unwrap();
        let h = promise_set_hash(&base);
        let edited = promise_set(&[parse("a.md", &text.replace("twin", "tw")).unwrap()]).unwrap();
        assert_ne!(h, promise_set_hash(&edited));
        let added = promise_set(&[parse("a.md", &format!("{text}- A-3 | promise | x\n")).unwrap()])
            .unwrap();
        assert_ne!(h, promise_set_hash(&added));
        let removed =
            promise_set(&[parse("a.md", "## S\n- A-1 | promise | one\n").unwrap()]).unwrap();
        assert_ne!(h, promise_set_hash(&removed));
        // An edit that is taken back leaves the hash as it was.
        let back = promise_set(&[
            parse("a.md", &text.replace("twin", "tw").replace("tw", "twin")).unwrap(),
        ])
        .unwrap();
        assert_eq!(h, promise_set_hash(&back));
    }

    #[test]
    fn a_non_promise_item_is_not_in_the_set() {
        let set = promise_set(&[
            parse("a.md", "## S\n- C-1 | context | x\n- A-1 | promise | y\n").unwrap(),
        ])
        .unwrap();
        assert_eq!(
            set.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["A-1"]
        );
    }

    #[test]
    fn an_id_used_twice_is_an_error_that_names_both_places() {
        let a = parse("a.md", "## S\n- A-1 | promise | y\n").unwrap();
        let b = parse("b.md", "## S\n\n- A-1 | promise | z\n").unwrap();
        let err = promise_set(&[a, b]).unwrap_err();
        assert_eq!((err.file.as_str(), err.line), ("b.md", 3));
        assert_eq!(
            err.fault,
            Fault::DuplicateId {
                id: "A-1".into(),
                first_file: "a.md".into(),
                first_line: 2
            }
        );
    }

    #[test]
    fn a_promise_may_move_to_another_file() {
        let before = promise_set(&[
            parse("a.md", "## S\n- A-1 | promise | y\n- A-2 | promise | z\n").unwrap(),
            parse("b.md", "## S\n").unwrap(),
        ])
        .unwrap();
        let after = promise_set(&[
            parse("a.md", "## S\n- A-1 | promise | y\n").unwrap(),
            parse("c.md", "# Other\n## T\n### G\n- A-2 | promise | z\n").unwrap(),
        ])
        .unwrap();
        assert_eq!(promise_set_hash(&before), promise_set_hash(&after));
    }
}
