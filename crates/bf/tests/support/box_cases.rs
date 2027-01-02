//! Small sources that show what `rs_uses.rs` counts and what the rules of `box_rules.rs` refuse.

use super::box_rules::*;
use super::rs_lex::*;
use super::rs_tree::*;
use super::rs_uses::*;
use std::collections::BTreeMap;

fn source(rel: &str, text: &str) -> (String, String) {
    (rel.to_string(), text.to_string())
}

fn read(files: &[(&str, &str)]) -> Uses {
    uses_of(&files.iter().map(|(r, t)| source(r, t)).collect(), &|_| {
        String::new()
    })
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

/// The ordered pairs that `text`, as the file `rel`, makes with the modules `a` and `b`.
fn made_by(rel: &str, text: &str) -> Vec<String> {
    let mut files = vec![("a.rs", ""), ("b.rs", "")];
    files.retain(|(r, _)| *r != rel);
    files.push((rel, text));
    let uses = read(&files);
    let mut out: Vec<String> = uses
        .items
        .keys()
        .map(|((from, _), (to, _))| (module_of(from).unwrap(), module_of(to).unwrap()))
        .filter(|(from, to)| from != to)
        .map(|(from, to)| format!("{from} {to}"))
        .chain(
            uses.unread
                .iter()
                .filter(|(_, w)| w == ROOT_NAMED)
                .map(|_| "renamed".to_string()),
        )
        .collect();
    out.dedup();
    out
}

#[test]
fn a_grouped_import_over_several_lines_counts_each_module() {
    let uses = read(&[
        (
            "a.rs",
            "use crate::{\n    b::{self, X},\n    c::Y as Z,\n};\n#[cfg(test)]\nmod t {\n    use crate::d;\n}\nfn f() {}\n",
        ),
        ("b.rs", "struct X;\n"),
        ("b/inner.rs", "use crate::a::f;\n"),
        ("c.rs", "struct Y;\nfn f() {\n    use {std::fs, crate::a};\n}\n"),
        ("d.rs", "use crate::a;\n// use crate::c;\n"),
    ]);
    let found = module_pairs(&uses, None);
    assert_eq!(
        found,
        BTreeMap::from([
            (pair("a", "b"), pair("src/a.rs:2", "src/b/inner.rs:1")),
            (pair("a", "c"), pair("src/a.rs:3", "src/c.rs:3")),
        ])
    );
    let listed = ["module a b".to_string()];
    assert_eq!(check_pairs(&Mutual::new(), &found, &listed).len(), 1);
    assert_eq!(
        check_pairs(&Mutual::new(), &Mutual::new(), &listed).len(),
        1
    );
}

#[test]
fn a_path_counts_wherever_it_is_written() {
    for (rel, text) in [
        ("a.rs", "fn f() { crate::b::g(); }"),
        ("a.rs", "fn f(x: crate::b::T) {}"),
        (
            "a.rs",
            "fn f() { let v: Vec<crate::b::T> = crate :: b::g::<u8>(); }",
        ),
        ("a.rs", "fn f() { for x in crate::b::g() {} }"),
        ("a.rs", "macro_rules! m { () => { $crate::b::g() }; }"),
        ("a.rs", "use crate::{b::{self, X}};"),
        ("a.rs", "use crate::r#b;"),
        ("a.rs", "use crate::b::Facts as _;"),
        ("a.rs", "use crate::b as c;\nfn f() { c::g(); }"),
        ("a.rs", "fn f() { super::b::g(); }"),
        ("a/c.rs", "use super::super::b;"),
        ("a/c.rs", "use super::{super::b::X};"),
        ("a/c.rs", "fn f() { self::super::super::b::g(); }"),
        ("a/c/d.rs", "fn f() { super::super::super::b::g(); }"),
        ("a.rs", "mod m { fn f() { super::super::b::g(); } }"),
        (
            "a.rs",
            "#[cfg(test)]\nfn t() {}\nmod m {\n    use crate::b;\n}\n",
        ),
        (
            "a.rs",
            "#[cfg(test)]\nuse std::fs;\nfn f() { crate::b::g(); }",
        ),
        (
            "a.rs",
            "struct S {\n    #[cfg(test)]\n    x: u8,\n    y: crate::b::T,\n}\n",
        ),
    ] {
        assert_eq!(made_by(rel, text), ["a b"], "{rel}: {text}");
    }
    for (rel, text) in [
        ("a.rs", "use crate as root;\nfn f() { root::b::g(); }"),
        ("a.rs", "use crate::{self as root};"),
        ("a.rs", "extern crate self as root;"),
        ("a.rs", "use crate::*;"),
        ("a.rs", "use super::*;"),
        ("a.rs", "use super as root;"),
        ("a/c.rs", "use super::super::{self as root};"),
        (
            "a/c.rs",
            "use super::super as root;\nfn f() { root::b::g(); }",
        ),
        (
            "a/c.rs",
            "use super::{super as root};\nfn f() { root::b::g(); }",
        ),
        ("a/c.rs", "use self::super::super as root;"),
        ("a/c.rs", "use super::super::*;"),
        ("a/c.rs", "use super::{super::*};"),
        ("a/c.rs", "fn f() { use super::super as root; }"),
        ("a/c/d.rs", "use super::super::{super as root};"),
        ("a.rs", "mod m { use super::super as root; }"),
        ("a.rs", "pub use crate as root;"),
    ] {
        assert!(
            made_by(rel, text).contains(&"renamed".to_string()),
            "{rel}: {text}"
        );
    }
    for (rel, text) in [
        // Stays inside `a`.
        ("a/c.rs", "use super::b;"),
        ("a/c.rs", "use super as up;"),
        ("a.rs", "mod m { fn f() { super::b(); } }"),
        ("a/c.rs", "use super::*;"),
        // Another crate, a field, a method, a name of its own.
        ("a.rs", "use ::b::g;"),
        ("a.rs", "fn f(x: X) { x.b; x.b(); X { b: 1 }; let b = 2; }"),
        // Test code.
        (
            "a.rs",
            "#[cfg(test)]\nmod t {\n    fn f() { crate::b::g(); }\n}\n",
        ),
        (
            "a.rs",
            "#[cfg(test)]\n#[allow(dead_code)]\npub(crate) fn f() { crate::b::g(); }\n",
        ),
        (
            "a.rs",
            "fn f() {\n    #[cfg(test)]\n    crate::b::g();\n}\n",
        ),
        ("a.rs", "#[cfg(test)]\nuse crate::{b::X, b::Y};\n"),
        // Not code.
        (
            "a.rs",
            "// crate::b::g()\nconst S: &str = \"crate::b\";\npub(crate) fn f() {}\n",
        ),
    ] {
        assert_eq!(made_by(rel, text), Vec::<String>::new(), "{rel}: {text}");
    }
}

#[test]
fn a_file_declared_as_a_test_module_is_test_code() {
    let uses = read(&[
        (
            "a/mod.rs",
            "#[cfg(test)]\nmod t;\n#[cfg(test)]\nfn f() {}\nmod real;\n",
        ),
        ("a/t.rs", "use crate::b;\n"),
        ("a/t/deeper.rs", "use crate::c;\n"),
        ("a/real.rs", "use crate::d;\n"),
        ("b.rs", ""),
        ("c.rs", ""),
        ("d.rs", ""),
    ]);
    let used: Vec<&str> = uses.items.keys().map(|(_, (to, _))| to.as_str()).collect();
    assert_eq!(used, ["d.rs"]);
    // Declared a second time without the attribute it is code.
    let uses = read(&[
        (
            "a/mod.rs",
            "#[cfg(test)]\nmod t;\n#[cfg(not(test))]\nmod t;\n",
        ),
        ("a/t.rs", "use crate::b;\n"),
        ("b.rs", ""),
    ]);
    assert_eq!(uses.items.len(), 1);
}

/// The boxes `floor` (`low.rs`, `low/part.rs`, `store.rs`), `middle` (`mid.rs`) and `top` (`high.rs`, `new.rs`).
fn three_boxes() -> Boxes {
    let list = "[floor] low.rs low/part.rs store.rs [middle] mid.rs [top] high.rs new.rs lib.rs";
    let lines: Vec<String> = list.split(' ').map(str::to_string).collect();
    let (boxes, bad) = Boxes::read(&lines);
    assert_eq!(bad, Vec::<String>::new());
    boxes
}

const HIGH: &str = "pub struct Top;\npub fn act() {}\npub trait Facts {}\n";

/// What `files` break when every list is empty: upward uses, shims, places, and what cannot be counted.
fn broken(files: &[(&str, &str)]) -> Vec<String> {
    let boxes = three_boxes();
    let sources: Sources = files.iter().map(|(r, t)| source(r, t)).collect();
    let uses = uses_of(&sources, &|rel| boxes.box_of(rel));
    let up = upward(&uses, &boxes);
    let mut out: Vec<String> = up
        .iter()
        .map(|(f, u)| format!("up {f} {}", u.len()))
        .collect();
    out.extend(
        shims(&uses, &boxes)
            .into_keys()
            .map(|s| format!("shim {s}")),
    );
    out.extend(
        places(&sources, &uses, &boxes)
            .into_keys()
            .map(|(a, b, c)| format!("{a} {b} {c}")),
    );
    out.extend(
        uses.unread
            .iter()
            .map(|(place, _)| format!("unread {place}")),
    );
    out.extend(check_pure(&uses, &boxes));
    out
}

#[test]
fn an_upward_use_counts_through_every_detour() {
    let low = |text: &str| broken(&[("low.rs", text), ("high.rs", HIGH)]);
    for text in [
        "use crate::high::act;\nfn f() { act() }",
        "use crate::high::act;",
        "use crate::high::Facts;\nfn f() { x.told() }",
        "use crate::high;\nfn f() { high::act() }",
        "fn f() { crate::high::act() }",
        "fn f() {\n    use crate::high::act as other;\n    other()\n}",
        "type Mine = crate::high::Top;",
        "macro_rules! m { ($($t:tt)*) => { $($t)*::act() } }\nfn f() { m!(crate::high) }",
        "fn f() { crate::r#high::act() }",
        "mod m { pub use crate::high::act; }\nfn f() { m::act() }",
    ] {
        let found = low(text);
        assert!(
            found.contains(&"up low.rs 1".to_string()),
            "{text}: {found:?}"
        );
    }
    assert_eq!(
        low("type Mine = crate::high::Top;\nfn f() -> Mine {}"),
        ["up low.rs 2"]
    );
    // Downward there is nothing to say.
    assert_eq!(
        broken(&[
            ("low.rs", "pub fn g() {}"),
            ("high.rs", "use crate::low::g;")
        ]),
        Vec::<String>::new()
    );
}

#[test]
fn a_use_through_a_shim_counts_for_the_box_of_the_item() {
    // `low.rs` hands on what stands in `high.rs`: the user in `mid.rs` is counted, whichever way it takes.
    for shim in [
        "pub use crate::high::act;",
        "pub(crate) use crate::high::act;",
        "pub use crate::high::{act, Top};",
        "pub use crate::high::act as acted;\npub use self::acted as act;",
        "pub use part::act;",
    ] {
        let found = broken(&[
            ("low.rs", shim),
            ("low/part.rs", "pub use crate::high::act;"),
            ("mid.rs", "fn f() { crate::low::act() }"),
            ("high.rs", HIGH),
        ]);
        assert!(
            found.contains(&"up mid.rs 1".to_string()),
            "{shim}: {found:?}"
        );
        assert!(
            found.contains(&"shim low.rs act -> high.rs".to_string()),
            "{shim}: {found:?}"
        );
        assert!(
            !found.iter().any(|f| f.starts_with("up low.rs")),
            "{shim}: {found:?}"
        );
    }
    // A plain `use` in the parent hands nothing on that is not counted.
    let found = broken(&[
        ("low.rs", "use crate::high::act;"),
        ("low/part.rs", "fn f() { super::act() }"),
        ("high.rs", HIGH),
    ]);
    assert_eq!(found, ["up low.rs 1", "up low/part.rs 1"]);
    // The crate's root hands on as well.
    let found = broken(&[
        ("lib.rs", "pub mod high;\npub use high::act;"),
        ("low.rs", "fn f() { crate::act() }"),
        ("high.rs", HIGH),
    ]);
    assert_eq!(found, ["up low.rs 1"]);
    // Everything of another box at once cannot be counted.
    let found = broken(&[("low.rs", "pub use crate::high::*;"), ("high.rs", HIGH)]);
    assert!(
        found.contains(&"unread src/low.rs:1".to_string()),
        "{found:?}"
    );
}

#[test]
fn a_shim_has_to_be_listed_and_goes_when_it_is_gone() {
    let found = BTreeMap::from([(
        "low.rs act -> high.rs".to_string(),
        "src/low.rs:1".to_string(),
    )]);
    let listed = ["low.rs act -> high.rs".to_string()];
    assert_eq!(check_shims(&found, &listed), Vec::<String>::new());
    assert_eq!(check_shims(&found, &[]).len(), 1);
    assert_eq!(check_shims(&BTreeMap::new(), &listed).len(), 1);
}

#[test]
fn a_method_from_outside_is_named_and_its_calls_count() {
    for (made, call) in [
        ("impl crate::store::Project { pub fn save(&self) {} }", "p.save()"),
        ("use crate::store::Project as P;\nimpl P { pub(crate) fn save(&self) {} }", "p\n        .save()"),
        ("impl crate::store::Project { pub fn save(&self) {} }", "crate::store::Project::save(p)"),
        ("type Mine = crate::store::Project;\nimpl Mine { pub fn save(&self) {} }", "p.save()"),
        ("impl crate::store::Project { pub fn save(&self) {} }", "<crate::store::Project>::save(p)"),
        ("fn f() {\n    use crate::store::Project;\n    impl Project { pub fn save(&self) {} }\n}", "p.save()"),
        ("type P = u8;\nmod m { impl super::super::store::Project { pub fn save(&self) {} } }", "p.save()"),
    ] {
        let user = format!("fn f() {{ {call} }}");
        let found = broken(&[("store.rs", "pub struct Project;"), ("mid.rs", &user), ("high.rs", made)]);
        assert_eq!(found.len(), 2, "{made}: {found:?}");
        assert_eq!(found[0], "up mid.rs 1", "{made}");
        assert!(found[1].starts_with("method high.rs P"), "{made}: {found:?}");
    }
    let one = |text: &str| {
        broken(&[
            ("store.rs", "pub struct Project;\npub trait Beside {}"),
            ("high.rs", text),
        ])
    };
    // A trait of another crate for a type of another box hides a use as well.
    assert_eq!(
        one("impl std::fmt::Display for crate::store::Project {}"),
        ["method high.rs Project"]
    );
    // Its own type, its own trait, and a conversion from its own type are its own.
    for text in [
        "struct Mine;\nimpl crate::store::Beside for Mine {}",
        "trait Mine {}\nimpl Mine for crate::store::Project {}",
        "struct Mine;\nimpl From<Mine> for crate::store::Project {}",
        "struct Mine<'a>(&'a u8);\nimpl<'a> Mine<'a> { pub fn f(x: impl Fn(u8)) {} }",
    ] {
        assert_eq!(one(text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn what_cannot_be_followed_fails() {
    for text in [
        "macro_rules! m { ($x:ident) => { crate::$x::act() } }",
        "macro_rules! m { ($x:ty) => { impl $x { pub fn f() {} } } }",
        "fn f() { m!(crate) }",
        "#[path = \"../high.rs\"]\nmod copy;",
        "#[cfg_attr(all(), path = \"high.rs\")]\nmod copy;",
        "include!(\"high.rs\");",
        "#[macro_use]\nmod x {}",
        "struct S {\n    #[serde(with = \"crate::high\")]\n    x: u8,\n}",
        "fn f() { crate::nowhere::act() }",
    ] {
        let found = broken(&[("low.rs", text), ("high.rs", HIGH)]);
        assert!(
            found.iter().any(|f| f.starts_with("unread src/low.rs:")),
            "{text}: {found:?}"
        );
    }
}

#[test]
fn a_macro_that_reaches_another_box_fails() {
    let found = |rel: &str, low: &str| {
        let files = [
            (rel, "macro_rules! m { () => { $crate::high::act() } }"),
            ("low.rs", low),
            ("high.rs", HIGH),
        ];
        broken(&files)
            .iter()
            .any(|f| *f == format!("unread src/{rel}:1"))
    };
    assert!(found("lib.rs", "fn f() { m!() }"));
    // Inside one box a macro is counted where it is written.
    assert!(!found("new.rs", ""));
}

#[test]
fn a_file_has_one_box() {
    let boxes = three_boxes();
    let all: Vec<&str> = boxes.of.keys().map(String::as_str).collect();
    let files = |names: &[&str]| -> Sources { names.iter().map(|n| source(n, "")).collect() };
    assert_eq!(check_boxes(&files(&all), &boxes), Vec::<String>::new());
    assert_eq!(
        check_boxes(&files(&[&all[..], &["low/other.rs"]].concat()), &boxes).len(),
        1
    );
    assert_eq!(check_boxes(&files(&all[1..]), &boxes).len(), 1);
    let twice = ["[a]", "x.rs", "[b]", "x.rs", "[a]"].map(str::to_string);
    assert_eq!(Boxes::read(&twice).1.len(), 2);
}

/// The messages for these numbers of upward uses against these lines of the list.
fn told(found: &[(&str, usize)], listed: &[&str]) -> Vec<String> {
    // Every use is of an item of its own.
    let each = |f: &str, n: usize| {
        (0..n)
            .map(|i| ("use".to_string(), (f.to_string(), i.to_string())))
            .collect()
    };
    told_of(
        found
            .iter()
            .map(|(f, n)| (f.to_string(), each(f, *n)))
            .collect(),
        listed,
    )
}

fn told_of(found: Upward, listed: &[&str]) -> Vec<String> {
    let lines: Vec<String> = listed.iter().map(|l| l.to_string()).collect();
    check_upward(&found, &read_shares(&lines))
}

#[test]
fn a_function_that_is_cut_in_parts_says_which_uses_are_double() {
    let uses = |items: &[&str]| -> Vec<(String, Place)> {
        let one = |i: &&str| ("use".to_string(), ("high.rs".to_string(), i.to_string()));
        items.iter().map(one).collect()
    };
    // Before the cut `old.rs` used a, b and c. Now a and b are used by two parts.
    let one_file = || Upward::from([("old.rs".to_string(), uses(&["a", "b", "c", "a", "b"]))]);
    assert_eq!(
        told_of(one_file(), &["old.rs 3 (+2 cut long)"]),
        Vec::<String>::new()
    );
    assert_eq!(told_of(one_file(), &["old.rs 3"]).len(), 1);
    let two_files = || {
        let (old, new) = (uses(&["a", "b", "c"]), uses(&["a", "b"]));
        Upward::from([("old.rs".to_string(), old), ("new.rs".to_string(), new)])
    };
    assert_eq!(
        told_of(two_files(), &["old.rs 3: old.rs 3, new.rs 2 (+2 cut long)"]),
        Vec::<String>::new()
    );
    // A new item is no part of a cut.
    let new = Upward::from([("old.rs".to_string(), uses(&["a", "b", "c", "d"]))]);
    assert_eq!(told_of(new, &["old.rs 3 (+1 cut long)"]).len(), 1);
}

#[test]
fn a_part_that_moves_takes_its_share_and_no_more() {
    let none = Vec::<String>::new();
    assert_eq!(told(&[("old.rs", 9)], &["old.rs 9"]), none);
    // A split, a whole move, and one new file with parts of two others.
    assert_eq!(
        told(
            &[("old.rs", 5), ("new.rs", 4)],
            &["old.rs 9: old.rs 5, new.rs 4"]
        ),
        none
    );
    assert_eq!(told(&[("new.rs", 9)], &["old.rs 9: new.rs 9"]), none);
    let two = ["a.rs 3: a.rs 1, new.rs 2", "b.rs 2: new.rs 2"];
    assert_eq!(told(&[("a.rs", 1), ("new.rs", 4)], &two), none);
    // A new use, an unlisted file, a stale number, parts that exceed the ceiling, a ceiling left high.
    assert_eq!(told(&[("old.rs", 10)], &["old.rs 9"]).len(), 1);
    assert_eq!(
        told(&[("old.rs", 9), ("new.rs", 1)], &["old.rs 9"]).len(),
        1
    );
    assert_eq!(told(&[("old.rs", 8)], &["old.rs 9"]).len(), 1);
    assert_eq!(
        told(
            &[("old.rs", 6), ("new.rs", 4)],
            &["old.rs 9: old.rs 6, new.rs 4"]
        )
        .len(),
        1
    );
    assert_eq!(
        told(
            &[("old.rs", 5), ("new.rs", 3)],
            &["old.rs 9: old.rs 5, new.rs 3"]
        )
        .len(),
        1
    );
    assert_eq!(told(&[("old.rs", 1)], &["old.rs 1", "old.rs 0"]).len(), 1);
}

#[test]
fn boxes_that_use_each_other_are_a_pair() {
    let boxes = three_boxes();
    let sources = [
        source("low.rs", "fn f() { crate::mid::g() }"),
        source("low/part.rs", "pub fn h() { crate::store::s() }"),
        source("store.rs", "pub fn s() { crate::low::part::h() }"),
        source("mid.rs", "pub fn g() { crate::store::s() }"),
    ];
    let uses = uses_of(&sources.to_vec(), &|rel| boxes.box_of(rel));
    let of_boxes = box_pairs(&uses, &boxes);
    assert_eq!(
        of_boxes,
        BTreeMap::from([(
            pair("floor", "middle"),
            pair("src/low.rs:1", "src/mid.rs:1")
        )])
    );
    let modules = module_pairs(&uses, Some(&boxes));
    assert_eq!(modules.keys().collect::<Vec<_>>(), [&pair("low", "store")]);
    let listed = ["floor middle".to_string(), "module low store".to_string()];
    assert_eq!(
        check_pairs(&of_boxes, &modules, &listed),
        Vec::<String>::new()
    );
    assert_eq!(check_pairs(&of_boxes, &modules, &[]).len(), 2);
    assert_eq!(largest_cycle(&uses, &boxes), 2);
}

#[test]
fn a_pair_of_modules_keeps_its_line_under_a_new_name_and_a_new_one_has_none() {
    let boxes = Boxes::read(
        &[
            "[context]",
            "guardtable.rs",
            "[project]",
            "key.rs",
            "[remote]",
            "[history]",
        ]
        .map(str::to_string),
    )
    .0;
    let bad = |line: &str| {
        check_origins(
            &[line.to_string()],
            &["guardtable statecache", "key store"],
            &boxes,
        )
        .len()
    };
    for line in [
        "module key store",
        "module project store (was key store)",
        "module context guardtable (was guardtable statecache)",
        "module history remote (inside remote)",
        "context project",
    ] {
        assert_eq!(bad(line), 0, "{line}");
    }
    for line in [
        "module context guardtable",
        "module project sandbox (was key store)",
        "module project sandbox (was gitx sandbox)",
        "module key sandbox (inside key)",
        "module project sandbox (inside key)",
        "module project sandbox (because)",
    ] {
        assert_eq!(bad(line), 1, "{line}");
    }
    let found = Mutual::from([(pair("history", "remote"), pair("x", "y"))]);
    let line = ["module history remote (inside remote)".to_string()];
    assert_eq!(
        check_pairs(&Mutual::new(), &found, &line),
        Vec::<String>::new()
    );
}

#[test]
fn a_program_a_log_and_a_head_are_touched_in_named_places() {
    let boxes = Boxes::read(
        &["[base]", "util.rs", "[log]", "low.rs", "[high]", "high.rs"].map(str::to_string),
    )
    .0;
    let found = |rel: &str, text: &str| -> Vec<String> {
        let util = source(
            "util.rs",
            "pub fn atomic_write() {}\npub fn atomic_write_of() {}\npub fn write_head_at() {}\npub use std::process::Command;",
        );
        let sources = vec![source(rel, text), util];
        let uses = uses_of(&sources, &|rel| boxes.box_of(rel));
        let found = places(&sources, &uses, &boxes);
        found
            .into_keys()
            .map(|(a, b, c)| format!("{a} {b} {c}"))
            .filter(|l| !l.contains(" util.rs "))
            .collect()
    };
    for (rel, text, want) in [
        ("high.rs", "use std::process::Command;", "program high.rs -"),
        (
            "main.rs",
            "fn main() { std::process::Command::new(\"x\"); }",
            "program main.rs -",
        ),
        (
            "high.rs",
            "use std::process::{Command as C};\nfn f() { C::new(\"x\"); }",
            "program high.rs -",
        ),
        (
            "high.rs",
            "use std::process as p;\nfn f() { p::Command::new(\"x\"); }",
            "program high.rs -",
        ),
        (
            "high.rs",
            "fn f() { std::process::Command::new(\"x\"); }",
            "program high.rs -",
        ),
        (
            "high.rs",
            "fn f() { unsafe { libc::fork() }; }",
            "program high.rs -",
        ),
        (
            "high.rs",
            "fn f() { std::fs::write(p.log_path(), t); }",
            "write high.rs f",
        ),
        (
            "high.rs",
            "use std::fs::write;\nfn f() { write(p.log_path(), t); }",
            "write high.rs f",
        ),
        (
            "high.rs",
            "fn f() { crate::util::atomic_write(&p.log_path(), t); }",
            "write high.rs f",
        ),
        (
            "high.rs",
            "fn f() { crate::util::atomic_write_of(\"a\", &p.log_path(), t); }",
            "write high.rs f",
        ),
        (
            "high.rs",
            "use std::fs as disk;\nfn f() { disk::write(p.log_path(), t); }",
            "write high.rs f",
        ),
        (
            "low.rs",
            "use std::fs;\nfn f(x: &Path) { fs::write(x, t); }",
            "write low.rs f",
        ),
        (
            "low.rs",
            "use std::fs::File;\nfn f(x: &Path) { File::create(x); }",
            "write low.rs f",
        ),
        (
            "high.rs",
            "use crate::util::write_head_at as w;\nfn f() { w(p, place, &h)?; }",
            "head high.rs f",
        ),
        (
            "high.rs",
            "use crate::util::atomic_write;\nfn f() { atomic_write(&p.head_path(), t); }",
            "head high.rs f",
        ),
    ] {
        assert_eq!(found(rel, text), [want], "{text}");
    }
    for text in [
        "fn f() { std::process::id(); fs::read(p.log_path()); }",
        "fn f(x: &Path) { std::fs::write(x, t); }",
    ] {
        assert_eq!(found("high.rs", text), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_pure_box_reads_nothing_by_itself() {
    let boxes = Boxes::read(&["[base]", "util.rs", "[words]", "low.rs"].map(str::to_string)).0;
    let bad = |text: &str| {
        let sources = vec![
            source("util.rs", "pub fn now() { std::time::SystemTime::now(); }\npub fn hex() {}\npub fn later() { now() }\npub use std::fs;"),
            source("low.rs", text),
        ];
        check_pure(&uses_of(&sources, &|rel| boxes.box_of(rel)), &boxes).len()
    };
    for text in [
        "use std::fs;",
        "fn f() { std::env::var(\"X\"); }",
        "use std::time::Instant;",
        "use std::{process::id, fmt};",
        "use std as s;\nfn f() { s::fs::read(x); }",
        "use crate::util;\nfn f() { util::now(); }",
        "use crate::util::later;\nfn f() { later(); }",
        "use crate::util::fs;\nfn f() { fs::read(x); }",
    ] {
        assert!(bad(text) > 0, "{text}");
    }
    for text in [
        "use std::collections::BTreeMap;",
        "use crate::util;\nfn f() { util::hex(); }",
        "#[cfg(test)]\nuse std::fs;",
    ] {
        assert_eq!(bad(text), 0, "{text}");
    }
}

#[test]
fn masking_keeps_the_places_of_a_file() {
    let m = mask("let a = \"}\"; // }\n");
    assert_eq!(m.len(), 18);
    assert_eq!(line_of("a\nb", 2), 2);
}
