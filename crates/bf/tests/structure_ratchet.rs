//! The structure of `crates/bf/src`, which may only get better. The files stand in boxes, and a box uses the boxes
//! below it and never one above it. What breaks that rule today is kept in lists next to this file, and a list
//! only gets shorter, but for `structure_boxes.txt`, `structure_shims.txt` and `structure_places.txt`, which may
//! gain a line on the conditions below.
//!
//! 1. `structure_boxes.txt`: the boxes, lowest first, and the box of each source file.
//! 2. `structure_upward.txt`: for each file, how many items of higher boxes it uses. `support/rs_uses.rs` says
//!    how a use is counted. `old.rs 9: old.rs 5, new.rs 4` says that a part moved from `old.rs` to `new.rs` and
//!    took its share along: the parts add up to the ceiling, and the ceiling never rises.
//! 3. `structure_pairs.txt`: pairs of boxes that use each other. Below them, as `module a b`, pairs of top-level
//!    modules that use each other inside one box.
//! 4. `structure_shims.txt`: re-exports (`pub use`) that point to a higher box, left at an old path by a move.
//!    It may grow with a move and ends empty.
//! 5. `structure_places.txt`: what is done in few places. `write` a file where the logs are kept, write a
//!    `head`, start a `program`, add a `method` to a type of another box. A path or name may change with a move.
//! 6. `structure_files.txt`: source files over `FILE_LIMIT` lines, each with its line count as its ceiling.
//! 7. `structure_functions.txt`: functions over `FN_LIMIT` lines, from the line of `fn` to the line of the
//!    closing brace, test functions included, each by file and name with its length as its ceiling.
//!
//! A list entry that no longer matches the code fails too: what is gone is taken off and what shrank is lowered in
//! the same change. A listed file or function that moves or is renamed keeps its line, under the new name, with the
//! same figure or a lower one. `#` starts a comment in a list. No test can see what a list said before, so whoever
//! reviews a change reads the lists: no number is higher, and no line is new but in `structure_boxes.txt` (for a
//! new file), `structure_shims.txt` (for the old path that a move leaves) and `structure_places.txt` (with a reason
//! that the reviewer accepts).
//!
//! What this test does not see, and the review looks for:
//! - A method that a value of a higher box brings along, called where nothing names the type.
//! - A log or a head that is written through a path which another function made: only a function that names the log
//!   itself, or stands in a box that works on the logs, is found.
//! - A method on a value of its own type that reads the disk, called from a box that only computes.
//! - A list that was edited to fit: a raised figure, a file put into another box, a boxed-in origin that is not true.
//! - New code and code cut out of a long file stays under 800 lines a file and 100 a function. The two ceilings here
//!   are for code that exists.

#[path = "support/box_cases.rs"]
mod box_cases;
#[path = "support/box_rules.rs"]
mod box_rules;
#[path = "support/rs_lex.rs"]
mod rs_lex;
#[path = "support/rs_tree.rs"]
mod rs_tree;
#[path = "support/rs_uses.rs"]
mod rs_uses;

use box_rules::*;
use rs_lex::*;
use rs_tree::*;
use rs_uses::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const FILE_LIMIT: usize = 1500;
const FN_LIMIT: usize = 150;

const FILES: &str = "structure_files.txt";
const FUNCTIONS: &str = "structure_functions.txt";

fn walk(dir: &Path, root: &Path, out: &mut Sources) {
    for e in fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            walk(&path, root, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            let rel = path.strip_prefix(root).unwrap().to_string_lossy();
            out.push((rel.replace('\\', "/"), fs::read_to_string(&path).unwrap()));
        }
    }
}

fn sources() -> Sources {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out.sort();
    out
}

/// What is over a limit, by key: each one's length and its first line, longest first.
type Found = BTreeMap<String, Vec<(usize, usize)>>;

fn long_files(files: &Sources) -> Found {
    files
        .iter()
        .map(|(rel, text)| (rel.clone(), text.lines().count()))
        .filter(|(_, n)| *n > FILE_LIMIT)
        .map(|(rel, n)| (rel, vec![(n, 1)]))
        .collect()
}

/// The long functions, as `path name` (two `impl`s of one file may each have a function of one name).
fn long_functions(files: &Sources) -> Found {
    let mut out = Found::new();
    for (rel, text) in files {
        for f in fns(&mask(text)) {
            let first = line_of(text, f.kw);
            let n = line_of(text, f.body.1) - first + 1;
            if n > FN_LIMIT {
                out.entry(format!("{rel} {}", f.name))
                    .or_default()
                    .push((n, first));
            }
        }
    }
    for v in out.values_mut() {
        v.sort_by(|a, b| b.cmp(a));
    }
    out
}

fn list(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read tests/{name}: {e}"))
        .lines()
        .map(|l| l.split('#').next().unwrap().trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// A list whose lines end in a ceiling: `key count`.
fn ceilings(name: &str) -> BTreeMap<String, Vec<usize>> {
    let mut out: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for line in list(name) {
        let parsed = line
            .rsplit_once(' ')
            .and_then(|(k, n)| Some((k, n.parse().ok()?)));
        let (key, n) =
            parsed.unwrap_or_else(|| panic!("tests/{name}: no line count at the end of `{line}`"));
        out.entry(key.to_string()).or_default().push(n);
    }
    for v in out.values_mut() {
        v.sort_by(|a, b| b.cmp(a));
    }
    out
}

/// The function name of a `path name` key; a file's key has none.
fn name_part(key: &str) -> Option<&str> {
    key.split_once(' ').map(|(_, n)| n)
}

fn check_ceilings(
    what: &str,
    limit: usize,
    name: &str,
    found: &Found,
    listed: &BTreeMap<String, Vec<usize>>,
) -> Vec<String> {
    let keys: BTreeSet<&String> = found.keys().chain(listed.keys()).collect();
    let mut bad = Vec::new();
    // Found and not listed: key, length, note. Listed and not found: key, ceiling.
    let mut new: Vec<(&str, usize, String)> = Vec::new();
    let mut gone: Vec<(&str, usize)> = Vec::new();
    for key in keys {
        let now = found.get(key).map_or(&[][..], Vec::as_slice);
        let max = listed.get(key).map_or(&[][..], Vec::as_slice);
        // Equal figures are each other's, whatever their order.
        let mut max_left = max.to_vec();
        let now_left: Vec<(usize, usize)> = now
            .iter()
            .filter(|(n, _)| match max_left.iter().position(|m| m == n) {
                Some(i) => {
                    max_left.remove(i);
                    false
                }
                None => true,
            })
            .copied()
            .collect();
        for i in 0..now_left.len().max(max_left.len()) {
            let note = |line: usize| {
                if now.len().max(max.len()) < 2 {
                    return String::new();
                }
                let at: Vec<String> = now
                    .iter()
                    .map(|(n, l)| format!("{n} at line {l}"))
                    .collect();
                format!(
                    " (the one at line {line}; this name has {} long functions here: {}; \
                     tests/{name} holds one line for each, now {max:?})",
                    now.len(),
                    at.join(", ")
                )
            };
            match (now_left.get(i), max_left.get(i)) {
                (Some(&(n, line)), None) => new.push((key, n, note(line))),
                (Some(&(n, line)), Some(&m)) if n > m => bad.push(format!(
                    "The {what} `{key}`{} grew to {n} lines, past its ceiling of {m}. Why: what is already \
                     over {limit} lines may only shrink. Do: put the new code elsewhere or make room first, \
                     and do not raise the number in tests/{name}. {CHECK}",
                    note(line)
                )),
                (Some(&(n, line)), Some(&m)) => bad.push(format!(
                    "The {what} `{key}`{} shrank to {n} lines, below its ceiling of {m}. Why: a high ceiling \
                     would let it grow back. Do: lower the number to {n} in tests/{name}. {CHECK}",
                    note(line)
                )),
                (None, Some(&m)) => gone.push((key, m)),
                (None, None) => {}
            }
        }
    }
    // A new one that fits under the figure of a gone one may be that one, moved or renamed.
    for (key, n, note) in new {
        let fit = gone
            .iter()
            .enumerate()
            .filter(|(_, (_, m))| *m >= n)
            .min_by_key(|(_, (old, m))| {
                let same_name = name_part(old).is_some() && name_part(old) == name_part(key);
                let same_file = old.split(' ').next() == key.split(' ').next();
                (!same_name, !same_file, *m)
            })
            .map(|(i, _)| i);
        match fit {
            Some(i) => {
                let (old, m) = gone.remove(i);
                bad.push(format!(
                    "The {what} `{key}`{note} has {n} lines and is not listed, and the listed `{old}` is gone. \
                     Why: a {what} that moves or is renamed keeps its line, with the same figure or a lower \
                     one. Do: if it is the same {what}, replace the line `{old} {m}` with `{key} {n}` in \
                     tests/{name}; if it is not, delete `{old} {m}` and split the new one. {CHECK}"
                ));
            }
            None => bad.push(format!(
                "The {what} `{key}`{note} has {n} lines and is not listed. Why: the limit is {limit} lines, \
                 because longer ones are hard to read and review. Do: split it, and do not add it to \
                 tests/{name}. A listed {what} that moved or was renamed is recorded by changing the name \
                 on its line, with the same figure or a lower one, never a higher one. {CHECK}"
            )),
        }
    }
    for (key, m) in gone {
        bad.push(format!(
            "The {what} `{key}` is listed at {m} lines but is now gone or at most {limit}. Why: a stale line \
             would let it grow back. Do: delete the line from tests/{name}; if the {what} moved or was renamed \
             and is still over {limit} lines, change the name on the line instead and keep or lower the \
             figure. {CHECK}"
        ));
    }
    bad
}

fn report(bad: Vec<String>) {
    assert!(bad.is_empty(), "\n{}\n", bad.join("\n"));
}

/// The sources with their boxes and uses, read once for the tests of one process.
fn engine() -> &'static (Sources, Boxes, Uses) {
    static ENGINE: std::sync::OnceLock<(Sources, Boxes, Uses)> = std::sync::OnceLock::new();
    ENGINE.get_or_init(|| {
        let src = sources();
        let boxes = Boxes::read(&list(BOXES)).0;
        let uses = uses_of(&src, &|rel| boxes.box_of(rel));
        (src, boxes, uses)
    })
}

#[test]
fn every_source_file_has_one_box() {
    let (boxes, mut bad) = Boxes::read(&list(BOXES));
    bad.extend(check_boxes(&sources(), &boxes));
    report(bad);
}

#[test]
fn no_file_uses_more_of_the_boxes_above_it() {
    let (_, boxes, uses) = engine();
    let mut bad = check_unread(uses);
    bad.extend(check_upward(
        &upward(uses, boxes),
        &read_shares(&list(UPWARD)),
    ));
    report(bad);
}

#[test]
fn no_new_pair_of_boxes_or_modules_uses_each_other() {
    let (_, boxes, uses) = engine();
    let modules = module_pairs(uses, Some(boxes));
    let mut bad = check_origins(&list(PAIRS), &FIRST_PAIRS, boxes);
    bad.extend(check_pairs(&box_pairs(uses, boxes), &modules, &list(PAIRS)));
    report(bad);
}

#[test]
fn a_reexport_of_a_higher_box_is_listed() {
    let (_, boxes, uses) = engine();
    report(check_shims(&shims(uses, boxes), &list(SHIMS)));
}

#[test]
fn logs_heads_and_programs_are_touched_in_the_listed_places_only() {
    let (src, boxes, uses) = engine();
    let mut bad = check_places(&places(src, uses, boxes), &list(PLACES));
    bad.extend(check_pure(uses, boxes));
    report(bad);
}

#[test]
fn no_source_file_grows_past_its_ceiling() {
    let found = long_files(&sources());
    report(check_ceilings(
        "file",
        FILE_LIMIT,
        FILES,
        &found,
        &ceilings(FILES),
    ));
}

#[test]
fn no_function_grows_past_its_ceiling() {
    let found = long_functions(&sources());
    report(check_ceilings(
        "function",
        FN_LIMIT,
        FUNCTIONS,
        &found,
        &ceilings(FUNCTIONS),
    ));
}

/// The brackets of every source file still pair after masking, so no literal or comment leaked into a count.
#[test]
fn every_source_file_masks_to_paired_braces() {
    for (rel, text) in sources() {
        let m = mask(&text);
        let mut depth = 0i64;
        for c in m.bytes() {
            depth += i64::from(c == b'{') - i64::from(c == b'}');
            assert!(depth >= 0, "src/{rel}: a brace closes before it opens");
        }
        assert_eq!(depth, 0, "src/{rel}: a brace is left open");
    }
}

#[test]
fn braces_in_literals_and_comments_do_not_end_a_function() {
    let body = [
        "let a = \"}\";",
        "let b = \"\\\"}\";",
        "let c = r#\"\" }\"#;",
        "let d = br\"}\";",
        "let e = ['}', '\\'', '}', '\\\\', '}', '\\u{7d}'];",
        "let f = b'}';",
        "// }",
        "/* } /* } */ } */",
    ]
    .join("\n");
    let src = format!(
        "fn long<'a>(x: &'a str) -> [u8; 2] {{\n{body}\n{}}}\nfn short() {{}}\n",
        "x();\n".repeat(FN_LIMIT)
    );
    let found = long_functions(&vec![("x.rs".to_string(), src.clone())]);
    let want = src.lines().count() - 1;
    assert_eq!(
        found,
        Found::from([("x.rs long".to_string(), vec![(want, 1)])])
    );
}

#[test]
fn only_a_mod_right_after_the_attribute_is_a_test_module() {
    let m = mask("#[cfg(test)]\nfn f() {}\nmod plain {\n    fn g() {}\n}\n");
    assert_eq!(cfg_test_spans(&m), []);
    let m = mask("#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod t {\n}\n");
    assert_eq!(cfg_test_spans(&m).len(), 1);
}

#[test]
fn a_long_function_with_a_raw_name_is_counted() {
    let src = format!("fn r#type() {{\n{}}}\n", "x();\n".repeat(FN_LIMIT + 48));
    let found = long_functions(&vec![source("x.rs", &src)]);
    assert_eq!(
        found,
        Found::from([("x.rs type".to_string(), vec![(FN_LIMIT + 50, 1)])])
    );
}

fn source(rel: &str, text: &str) -> (String, String) {
    (rel.to_string(), text.to_string())
}

/// The messages for these found figures and listed figures, with a limit of 10.
fn told(found: &[(&str, usize)], listed: &[(&str, usize)]) -> Vec<String> {
    let mut f = Found::new();
    for (i, (k, n)) in found.iter().enumerate() {
        f.entry(k.to_string()).or_default().push((*n, i + 1));
    }
    let mut l: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, n) in listed {
        l.entry(k.to_string()).or_default().push(*n);
    }
    check_ceilings("function", 10, "l.txt", &f, &l)
}

#[test]
fn a_ceiling_holds_both_ways() {
    let n = |f: &[(&str, usize)], l: &[(&str, usize)]| told(f, l).len();
    assert_eq!(n(&[("k", 20)], &[("k", 20)]), 0);
    assert_eq!(n(&[("k", 21)], &[("k", 20)]), 1);
    assert_eq!(n(&[("k", 19)], &[("k", 20)]), 1);
    assert_eq!(n(&[("k", 20)], &[]), 1);
    assert_eq!(n(&[], &[("k", 20)]), 1);
}

#[test]
fn a_moved_or_renamed_entry_is_told_how_to_record_the_move() {
    for (to, n) in [("b.rs f", 20), ("a.rs g", 19), ("b.rs g", 20)] {
        let said = told(&[(to, n)], &[("a.rs f", 20)]);
        assert_eq!(said.len(), 1, "{said:?}");
        let how = format!("replace the line `a.rs f 20` with `{to} {n}` in tests/l.txt");
        assert!(said[0].contains(&how), "{said:?}");
    }
    // The one of the same name is taken, not the one with the nearest figure.
    let said = told(&[("c.rs f", 15)], &[("a.rs f", 30), ("a.rs g", 15)]);
    assert!(
        said.iter()
            .any(|s| s.contains("replace the line `a.rs f 30`")),
        "{said:?}"
    );
    // A longer one is never offered the line.
    let said = told(&[("b.rs f", 21)], &[("a.rs f", 20)]);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said.iter().all(|s| !s.contains("replace the line")),
        "{said:?}"
    );
}

#[test]
fn two_functions_of_one_name_are_told_apart() {
    let listed = [("a.rs f", 30), ("a.rs f", 20)];
    assert_eq!(told(&[("a.rs f", 20), ("a.rs f", 30)], &listed).len(), 0);
    let said = told(&[("a.rs f", 30), ("a.rs f", 25)], &listed);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("the one at line 2"), "{said:?}");
    assert!(said[0].contains("30 at line 1, 25 at line 2"), "{said:?}");
}

/// Prints the lists as the code stands, but for the boxes, for a person who reviews them.
#[test]
#[ignore = "prints the current lists; run with --ignored --nocapture"]
fn print_the_lists() {
    let (src, boxes, uses) = engine();
    let up: usize = upward(uses, boxes).values().map(Vec::len).sum();
    let pairs = box_pairs(uses, boxes);
    println!("pairs of boxes / upward uses / boxes in the largest cycle");
    println!("{} / {up} / {}", pairs.len(), largest_cycle(uses, boxes));
    println!("== {PAIRS}");
    for (a, b) in pairs.keys() {
        println!("{a} {b}");
    }
    for (a, b) in module_pairs(uses, Some(boxes)).keys() {
        println!("module {a} {b}");
    }
    println!("== {UPWARD}");
    for (file, uses) in upward(uses, boxes) {
        println!("{file} {}", uses.len());
    }
    println!("== {SHIMS}");
    for shim in shims(uses, boxes).keys() {
        println!("{shim}");
    }
    println!("== {PLACES}");
    for (what, file, of) in places(src, uses, boxes).keys() {
        println!("{what} {file} {of}");
    }
    for (name, found) in [(FILES, long_files(src)), (FUNCTIONS, long_functions(src))] {
        println!("== {name}");
        for (key, lengths) in found {
            for (n, _) in lengths {
                println!("{key} {n}");
            }
        }
    }
}

/// Prints every upward use, and the problems, for a person who takes them out.
#[test]
#[ignore = "prints every upward use; run with --ignored --nocapture"]
fn print_the_upward_uses() {
    let (_, boxes, uses) = engine();
    for (file, uses) in upward(uses, boxes) {
        println!(
            "{file} {}\n    {}",
            uses.len(),
            uses.iter()
                .map(|u| u.0.as_str())
                .collect::<Vec<_>>()
                .join("\n    ")
        );
    }
    for (place, what) in &uses.unread {
        println!("not counted: {place}: {what}");
    }
}
