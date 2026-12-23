//! Three ratchets that stop the structure of `crates/bf/src` from getting worse. Each keeps today's state in
//! a list next to this file, and each list only gets shorter.
//!
//! 1. `structure_pairs.txt`: pairs of top-level modules that import each other with `use crate::`. A module
//!    is a file or folder directly under `src`. Imports inside `#[cfg(test)]` code are not counted, and
//!    neither is a path written in full at its use (`crate::a::f()`), which is no `use`.
//! 2. `structure_files.txt`: source files over `FILE_LIMIT` lines, each with its line count as its ceiling.
//! 3. `structure_functions.txt`: functions over `FN_LIMIT` lines, from the line of `fn` to the line of the
//!    closing brace, test functions included, each by file and name with its length as its ceiling.
//!
//! A list entry that no longer matches the code fails too: a removed pair, or a file or function that shrank,
//! is taken off or lowered in the same change. `#` starts a comment in a list.

#[path = "support/rs_lex.rs"]
mod rs_lex;

use rs_lex::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const FILE_LIMIT: usize = 1500;
const FN_LIMIT: usize = 150;

const PAIRS: &str = "structure_pairs.txt";
const FILES: &str = "structure_files.txt";
const FUNCTIONS: &str = "structure_functions.txt";

const CHECK: &str = "Check: cargo nextest run -p bf -E 'test(structure_ratchet::)'";

/// (path under `src`, text), sorted by path.
type Sources = Vec<(String, String)>;
/// Two module names, the lesser first.
type Pair = (String, String);

fn line_of(text: &str, pos: usize) -> usize {
    text[..pos].bytes().filter(|b| *b == b'\n').count() + 1
}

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

/// The top-level module of a file, or none for the crate's roots.
fn module_of(rel: &str) -> Option<&str> {
    let first = rel.split('/').next().unwrap();
    let name = first.strip_suffix(".rs").unwrap_or(first);
    (name != "lib" && name != "main").then_some(name)
}

/// Every path of the `use` tree between `from` and `to`, each with the offset of its last written piece.
fn use_paths(
    m: &str,
    from: usize,
    to: usize,
    prefix: &[String],
    out: &mut Vec<(Vec<String>, usize)>,
) {
    let b = m.as_bytes();
    let mut path = prefix.to_vec();
    let mut i = skip_ws(m, from);
    let mut at = i;
    while i < to {
        if b[i] == b'{' {
            let close = close_of(m, i).expect("a use group closes");
            for (a, z) in split_top(m, i + 1, close) {
                use_paths(m, a, z, &path, out);
            }
            return;
        }
        let start = i;
        while i < to && (is_ident(b[i]) || b[i] == b'*' || b[i] == b'#') {
            i += 1;
        }
        if i == start {
            break;
        }
        at = start;
        path.push(m[start..i].trim_start_matches("r#").to_string());
        i = skip_ws(m, i);
        if !m[i..to].starts_with("::") {
            break;
        }
        i = skip_ws(m, i + 2);
    }
    out.push((path, at));
}

/// Every ordered pair (user, used) of top-level modules that a `use crate::` makes, with its first place.
fn module_uses(files: &Sources) -> BTreeMap<Pair, String> {
    let modules: BTreeSet<&str> = files.iter().filter_map(|(r, _)| module_of(r)).collect();
    let mut out = BTreeMap::new();
    for (rel, text) in files {
        let Some(from) = module_of(rel) else { continue };
        let m = mask(text);
        let tests = cfg_test_spans(&m);
        for kw in find_word(&m, "use") {
            let test_only = tests.iter().any(|(a, z)| kw > *a && kw < *z)
                || m[..kw].trim_end().ends_with("#[cfg(test)]");
            let Some(end) = m[kw..].find(';').map(|p| kw + p) else {
                continue;
            };
            if test_only {
                continue;
            }
            let mut paths = Vec::new();
            use_paths(&m, kw + 3, end, &[], &mut paths);
            for (path, at) in paths {
                let [root, to, ..] = path.as_slice() else {
                    continue;
                };
                if root == "crate" && to != from && modules.contains(to.as_str()) {
                    out.entry((from.to_string(), to.clone()))
                        .or_insert_with(|| format!("src/{rel}:{}", line_of(text, at)));
                }
            }
        }
    }
    out
}

/// The pairs that use each other, each with the two places that make it.
fn mutual(files: &Sources) -> BTreeMap<Pair, (String, String)> {
    let uses = module_uses(files);
    uses.iter()
        .filter(|((a, b), _)| a < b)
        .filter_map(|((a, b), there)| {
            let back = uses.get(&(b.clone(), a.clone()))?;
            Some(((a.clone(), b.clone()), (there.clone(), back.clone())))
        })
        .collect()
}

fn long_files(files: &Sources) -> BTreeMap<String, Vec<usize>> {
    files
        .iter()
        .map(|(rel, text)| (rel.clone(), text.lines().count()))
        .filter(|(_, n)| *n > FILE_LIMIT)
        .map(|(rel, n)| (rel, vec![n]))
        .collect()
}

/// The long functions, as `path name` to their lengths, longest first (two `impl`s of one file may each
/// have a function of one name).
fn long_functions(files: &Sources) -> BTreeMap<String, Vec<usize>> {
    let mut out: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (rel, text) in files {
        for f in fns(&mask(text)) {
            let n = line_of(text, f.body.1) - line_of(text, f.kw) + 1;
            if n > FN_LIMIT {
                out.entry(format!("{rel} {}", f.name)).or_default().push(n);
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

fn check_pairs(found: &BTreeMap<Pair, (String, String)>, listed: &[String]) -> Vec<String> {
    let listed: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
    let mut bad = Vec::new();
    for ((a, b), (there, back)) in found {
        if !listed.contains(format!("{a} {b}").as_str()) {
            bad.push(format!(
                "Modules `{a}` and `{b}` now use each other: {there} uses `{b}`, and {back} uses `{a}`. \
                 Why: a new cycle means neither module can be read or changed without the other. \
                 Do: remove one of the two directions, for example by moving the shared item into the module \
                 that both can use. {CHECK}"
            ));
        }
    }
    let now: BTreeSet<String> = found.keys().map(|(a, b)| format!("{a} {b}")).collect();
    for l in listed.iter().filter(|l| !now.contains(**l)) {
        bad.push(format!(
            "The pair `{l}` is listed but the two modules no longer use each other. \
             Why: a stale line would let the cycle come back. Do: delete the line from tests/{PAIRS}. {CHECK}"
        ));
    }
    bad
}

fn check_ceilings(
    what: &str,
    limit: usize,
    name: &str,
    found: &BTreeMap<String, Vec<usize>>,
    listed: &BTreeMap<String, Vec<usize>>,
) -> Vec<String> {
    let keys: BTreeSet<&String> = found.keys().chain(listed.keys()).collect();
    let mut bad = Vec::new();
    for key in keys {
        let now = found.get(key).map_or(&[][..], Vec::as_slice);
        let max = listed.get(key).map_or(&[][..], Vec::as_slice);
        for i in 0..now.len().max(max.len()) {
            match (now.get(i), max.get(i)) {
                (Some(n), None) => bad.push(format!(
                    "The {what} `{key}` has {n} lines and is not listed. Why: the limit is {limit} lines, \
                     because longer ones are hard to read and review. Do: split it, and do not add it to \
                     tests/{name}. {CHECK}"
                )),
                (Some(n), Some(m)) if n > m => bad.push(format!(
                    "The {what} `{key}` grew to {n} lines, past its ceiling of {m}. Why: what is already over \
                     {limit} lines may only shrink. Do: put the new code elsewhere or make room first, and do \
                     not raise the number in tests/{name}. {CHECK}"
                )),
                (Some(n), Some(m)) if n < m => bad.push(format!(
                    "The {what} `{key}` shrank to {n} lines, below its ceiling of {m}. Why: a high ceiling would \
                     let it grow back. Do: lower the number to {n} in tests/{name}. {CHECK}"
                )),
                (None, Some(m)) => bad.push(format!(
                    "The {what} `{key}` is listed at {m} lines but is now gone or at most {limit}. Why: a stale \
                     line would let it grow back. Do: delete the line from tests/{name}. {CHECK}"
                )),
                _ => {}
            }
        }
    }
    bad
}

fn report(bad: Vec<String>) {
    assert!(bad.is_empty(), "\n{}\n", bad.join("\n"));
}

#[test]
fn no_new_pair_of_modules_uses_each_other() {
    report(check_pairs(&mutual(&sources()), &list(PAIRS)));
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
    assert_eq!(found, BTreeMap::from([("x.rs long".to_string(), vec![want])]));
}

#[test]
fn a_grouped_import_over_several_lines_counts_each_module() {
    let file = |r: &str, t: &str| (r.to_string(), t.to_string());
    let files = vec![
        file(
            "a.rs",
            "use crate::{\n    b::{self, X},\n    c::Y as Z,\n};\n#[cfg(test)]\nmod t {\n    use crate::d;\n}\n",
        ),
        file("b/inner.rs", "pub(crate) use crate::a::f;\n"),
        file("c.rs", "fn f() {\n    use {std::fs, crate::a};\n}\n"),
        file("d.rs", "use crate::a;\n// use crate::c;\n"),
    ];
    let found = mutual(&files);
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        found,
        BTreeMap::from([
            (pair("a", "b"), pair("src/a.rs:2", "src/b/inner.rs:1")),
            (pair("a", "c"), pair("src/a.rs:3", "src/c.rs:2")),
        ])
    );
    assert_eq!(check_pairs(&found, &["a b".to_string()]).len(), 1);
    assert_eq!(check_pairs(&BTreeMap::new(), &["a b".to_string()]).len(), 1);
}

#[test]
fn a_ceiling_holds_both_ways() {
    let map = |v: &[usize]| BTreeMap::from([("k".to_string(), v.to_vec())]);
    let none = BTreeMap::new();
    let n = |f: &BTreeMap<String, Vec<usize>>, l: &BTreeMap<String, Vec<usize>>| {
        check_ceilings("file", 10, "l.txt", f, l).len()
    };
    assert_eq!(n(&map(&[20]), &map(&[20])), 0);
    assert_eq!(n(&map(&[21]), &map(&[20])), 1);
    assert_eq!(n(&map(&[19]), &map(&[20])), 1);
    assert_eq!(n(&map(&[20]), &none), 1);
    assert_eq!(n(&none, &map(&[20])), 1);
}

/// Prints the three lists as the code stands, for a person who reviews them.
#[test]
#[ignore = "prints the current lists; run with --ignored --nocapture"]
fn print_the_lists() {
    let src = sources();
    println!("== {PAIRS}");
    for (a, b) in mutual(&src).keys() {
        println!("{a} {b}");
    }
    for (name, found) in [
        (FILES, long_files(&src)),
        (FUNCTIONS, long_functions(&src)),
    ] {
        println!("== {name}");
        for (key, lengths) in found {
            for n in lengths {
                println!("{key} {n}");
            }
        }
    }
}
