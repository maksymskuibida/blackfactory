//! Probe of the K-19 review: R-100 acceptance 11. A full scan takes a new id only of the files its
//! coverage lists as read deeply or skimmed, and keeps the old id of every other file an entry names, so
//! an entry the full scan kept whose file it lists as left out, and which changed, is still stale.

use bf::knowledge::files::{self, Ids, Tree};
use bf::knowledge::note::{self, COVERAGE, PARTS, PROPOSED};
use bf::knowledge::rescan::Scan;

const TRAPS: usize = 4;

fn text_of(entries: &[(usize, &str, &[&str], &str)]) -> String {
    let mut s = String::from("Code knowledge of `app`.\n\n");
    for (i, part) in PARTS.iter().enumerate() {
        s.push_str(&format!("## {part}\n\n"));
        for (_, name, fs, body) in entries.iter().filter(|e| e.0 == i) {
            let list: Vec<String> = fs.iter().map(|f| format!("`{f}`")).collect();
            s.push_str(&format!("### {name}\n\nFiles: {}\n", list.join(", ")));
            if i == PROPOSED {
                s.push_str("Pinned by: none\n");
            }
            if i == COVERAGE {
                s.push_str(&format!("Read: {body}\n"));
            } else {
                s.push_str(&format!("\n{body}\n"));
            }
            s.push('\n');
        }
    }
    s
}

#[test]
fn a_full_scan_keeps_the_old_id_of_a_file_it_lists_as_left_out() {
    // The first full scan reads both files deeply, both at their first id.
    let first: &[(usize, &str, &[&str], &str)] = &[
        (TRAPS, "On a", &["a.rs"], "about a"),
        (TRAPS, "On b", &["b.rs"], "about b"),
        (COVERAGE, "a.rs", &["a.rs"], "deeply"),
        (COVERAGE, "b.rs", &["b.rs"], "deeply"),
    ];
    let n1 = note::parse("app", &text_of(first)).expect("a note that parses");
    let t1 = Tree::from_pairs([("a.rs", "a1"), ("b.rs", "b1")]);
    let ids = files::next_ids(&Ids::default(), &n1, &Scan::Full, &t1);
    assert_eq!(ids.get("Traps", "On b", "b.rs").map(|s| s.as_str()), Some("b1"));
    // `b.rs` changes on the main branch; the next full scan keeps `On b` and lists `b.rs` as left out.
    let second: &[(usize, &str, &[&str], &str)] = &[
        (TRAPS, "On a", &["a.rs"], "about a"),
        (TRAPS, "On b", &["b.rs"], "about b"),
        (COVERAGE, "a.rs", &["a.rs"], "deeply"),
        (COVERAGE, "b.rs", &["b.rs"], "left out"),
    ];
    let n2 = note::parse("app", &text_of(second)).expect("a note that parses");
    let t2 = Tree::from_pairs([("a.rs", "a1"), ("b.rs", "b2")]);
    let ids2 = files::next_ids(&ids, &n2, &Scan::Full, &t2);
    assert_eq!(
        ids2.get("Traps", "On b", "b.rs").map(|s| s.as_str()),
        Some("b1"),
        "the full scan left b.rs out, so it must keep the old id of On b"
    );
    let stale = files::stale("app", &n2, &ids2, &t2);
    assert!(
        stale.iter().any(|s| s.entry == "On b"),
        "On b names a file that changed and that the full scan left out, so it must stay stale"
    );
    assert!(
        !stale.iter().any(|s| s.entry == "On a"),
        "On a was read deeply and has not changed"
    );
}

#[test]
fn a_full_scan_takes_a_new_id_of_a_file_under_a_folder_it_lists_as_skimmed() {
    let first: &[(usize, &str, &[&str], &str)] = &[
        (TRAPS, "On lib", &["src/lib.rs"], "about lib"),
        (COVERAGE, "src", &["src"], "skimmed"),
    ];
    let n = note::parse("app", &text_of(first)).expect("a note that parses");
    let t1 = Tree::from_pairs([("src", "d1"), ("src/lib.rs", "l1")]);
    let ids = files::next_ids(&Ids::default(), &n, &Scan::Full, &t1);
    // The file changes; the next full scan skims the folder again and so reads the file.
    let t2 = Tree::from_pairs([("src", "d2"), ("src/lib.rs", "l2")]);
    let ids2 = files::next_ids(&ids, &n, &Scan::Full, &t2);
    assert_eq!(
        ids2.get("Traps", "On lib", "src/lib.rs").map(|s| s.as_str()),
        Some("l2"),
        "a file under a folder listed as skimmed is read by the full scan"
    );
    let stale = files::stale("app", &n, &ids2, &t2);
    assert!(
        !stale.iter().any(|s| s.entry == "On lib"),
        "the entry was read again and is not stale"
    );
}

#[test]
fn a_full_scan_gives_no_id_to_a_file_its_coverage_does_not_list() {
    let first: &[(usize, &str, &[&str], &str)] = &[
        (TRAPS, "On c", &["c.rs"], "about c"),
        (COVERAGE, "a.rs", &["a.rs"], "deeply"),
    ];
    let n = note::parse("app", &text_of(first)).expect("a note that parses");
    let t = Tree::from_pairs([("a.rs", "a1"), ("c.rs", "c1")]);
    let ids = files::next_ids(&Ids::default(), &n, &Scan::Full, &t);
    assert_eq!(ids.get("Traps", "On c", "c.rs"), None);
}
