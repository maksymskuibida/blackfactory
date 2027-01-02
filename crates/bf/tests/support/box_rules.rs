//! The rules of the boxes, for `structure_ratchet.rs`: each check takes what is found and what a list says, and
//! gives back one message for each thing that is wrong.

use super::rs_lex::*;
use super::rs_tree::*;
use super::rs_uses::*;
use std::collections::{BTreeMap, BTreeSet};

pub const BOXES: &str = "structure_boxes.txt";
pub const PAIRS: &str = "structure_pairs.txt";
pub const UPWARD: &str = "structure_upward.txt";
pub const SHIMS: &str = "structure_shims.txt";
pub const PLACES: &str = "structure_places.txt";

pub const CHECK: &str = "Check: cargo nextest run -p bf -E 'test(structure_ratchet::)'";

/// Two names, the lesser first.
pub type Pair = (String, String);

/// The boxes in order and the box of each file.
#[derive(Default, Debug)]
pub struct Boxes {
    pub order: Vec<String>,
    pub of: BTreeMap<String, String>,
}

impl Boxes {
    /// The list: `[box]` lines from the lowest box to the highest, and below each its files.
    pub fn read(lines: &[String]) -> (Boxes, Vec<String>) {
        let mut out = Boxes::default();
        let mut bad = Vec::new();
        for line in lines {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                if out.order.iter().any(|b| b == name) {
                    bad.push(format!(
                        "tests/{BOXES} names the box `{name}` twice. Do: keep one. {CHECK}"
                    ));
                }
                out.order.push(name.to_string());
            } else {
                let here = out.order.last().cloned().unwrap_or_default();
                if let Some(old) = out.of.insert(line.clone(), here.clone()) {
                    bad.push(format!(
                        "tests/{BOXES} puts `{line}` in `{old}` and in `{here}`. Do: keep one line. {CHECK}"
                    ));
                }
            }
        }
        (out, bad)
    }

    pub fn box_of(&self, rel: &str) -> String {
        self.of.get(rel).cloned().unwrap_or_default()
    }

    fn height(&self, name: &str) -> usize {
        self.order
            .iter()
            .position(|b| b == name)
            .unwrap_or(usize::MAX)
    }

    fn is_upward(&self, from: &str, to: &str) -> bool {
        // A file without a box fails by itself and says nothing here.
        let is_known = self.of.contains_key(from) && self.of.contains_key(to);
        is_known && self.height(&self.box_of(to)) > self.height(&self.box_of(from))
    }
}

pub fn check_boxes(sources: &Sources, boxes: &Boxes) -> Vec<String> {
    let files: BTreeSet<&str> = sources.iter().map(|(rel, _)| rel.as_str()).collect();
    let mut bad: Vec<String> = files
        .iter()
        .filter(|f| !boxes.of.contains_key(**f))
        .map(|f| {
            format!(
                "The file `{f}` has no box. Why: without one nobody can say what it may use. Do: put it in \
                 tests/{BOXES} under the lowest box that holds everything it uses. {CHECK}"
            )
        })
        .collect();
    for f in boxes.of.keys().filter(|f| !files.contains(f.as_str())) {
        bad.push(format!(
            "tests/{BOXES} lists `{f}`, which does not exist. Do: delete the line, or change its path if the \
             file moved. {CHECK}"
        ));
    }
    bad
}

/// The upward uses of each file: each in words, with its place, and the item it uses.
pub type Upward = BTreeMap<String, Vec<(String, Place)>>;

pub fn upward(uses: &Uses, boxes: &Boxes) -> Upward {
    let mut out = Upward::new();
    for (((file, item), (to, name)), place) in &uses.items {
        if boxes.is_upward(file, to) {
            let used = boxes.box_of(to);
            let what = format!("{place} `{item}` uses `{name}` of {to} (box `{used}`)");
            out.entry(file.clone())
                .or_default()
                .push((what, (to.clone(), name.clone())));
        }
    }
    out
}

/// One line of the list of upward uses: the file that had them, its ceiling, and where they are now.
#[derive(Debug, PartialEq)]
pub struct Share {
    pub origin: String,
    pub ceiling: usize,
    /// How many uses are there twice since a function was cut in parts that each use the same item, and which one.
    pub cut: usize,
    pub parts: Vec<(String, usize)>,
}

/// `file 9`, or `file 9: file 5, new/file 4` once a part of it moved. ` (+2 cut name)` at the end says that the
/// function `name` was cut in parts, and two items it used are used by two of them now.
pub fn read_shares(lines: &[String]) -> Vec<Share> {
    let entry = |text: &str, line: &str| -> (String, usize) {
        text.trim()
            .rsplit_once(' ')
            .and_then(|(f, n)| Some((f.trim().to_string(), n.parse().ok()?)))
            .unwrap_or_else(|| panic!("tests/{UPWARD}: no number after the file in `{line}`"))
    };
    lines
        .iter()
        .map(|line| {
            let (line, cut) = match line.split_once(" (+") {
                Some((line, cut)) => (line, cut.split(' ').next().and_then(|n| n.parse().ok())),
                None => (line.as_str(), Some(0)),
            };
            let cut =
                cut.unwrap_or_else(|| panic!("tests/{UPWARD}: no number after `(+` for `{line}`"));
            let (head, rest) = line.split_once(':').unwrap_or((line, ""));
            let (origin, ceiling) = entry(head, line);
            let parts = match rest.trim() {
                "" => vec![(origin.clone(), ceiling + cut)],
                rest => rest.split(',').map(|p| entry(p, line)).collect(),
            };
            Share {
                origin,
                ceiling,
                cut,
                parts,
            }
        })
        .collect()
}

pub fn check_upward(found: &Upward, listed: &[Share]) -> Vec<String> {
    let mut bad = Vec::new();
    let mut may: BTreeMap<&str, usize> = BTreeMap::new();
    let mut origins = BTreeSet::new();
    for s in listed {
        for (file, n) in &s.parts {
            *may.entry(file).or_default() += n;
        }
        let sum: usize = s.parts.iter().map(|(_, n)| n).sum();
        let (origin, ceiling) = (&s.origin, s.ceiling + s.cut);
        let used: Vec<&Place> = s
            .parts
            .iter()
            .flat_map(|(f, _)| found.get(f))
            .flatten()
            .map(|u| &u.1)
            .collect();
        let twice = used.len() - used.iter().collect::<BTreeSet<_>>().len();
        if s.cut > twice {
            bad.push(format!(
                "tests/{UPWARD} says that a cut made {} uses of `{origin}` double, and only {twice} are. Why: a \
                 cut names nothing new, it names the same items more than once. Do: lower the number after `+`, \
                 and remove the uses that are new. {CHECK}",
                s.cut
            ));
        }
        if !origins.insert(origin) {
            bad.push(format!(
                "tests/{UPWARD} has two lines for `{origin}`. Do: keep one. {CHECK}"
            ));
        }
        if sum > ceiling {
            bad.push(format!(
                "The parts of `{origin}` in tests/{UPWARD} add up to {sum}, more than its ceiling of {ceiling}. \
                 Why: a part that moves takes its share along, and a move makes no new upward use. Do: remove \
                 {} of them, and do not raise the ceiling. {CHECK}",
                sum - ceiling
            ));
        }
        if sum < ceiling {
            bad.push(format!(
                "The parts of `{origin}` in tests/{UPWARD} add up to {sum}, less than its ceiling of {ceiling}. \
                 Why: a high ceiling would let them grow back. Do: lower the ceiling to {sum}, or delete the \
                 line at 0. {CHECK}"
            ));
        }
    }
    let files: BTreeSet<&str> = found
        .keys()
        .map(String::as_str)
        .chain(may.keys().copied())
        .collect();
    for file in files {
        let now = found.get(file).map_or(&[][..], Vec::as_slice);
        let max = may.get(file).copied().unwrap_or(0);
        if now.len() > max {
            bad.push(format!(
                "`{file}` uses items of higher boxes: {} of them, and tests/{UPWARD} allows {max}. Why: a lower box \
                 that needs a higher one cannot be read or changed without it. Do: move what both need down, or \
                 hand it in from above, and raise no number. If the uses came here with code that moved out of \
                 a listed file, write that file's line as `old/file N: old/file A, {file} B`, where A and B \
                 together are at most N. If a function was cut in parts and M of its items are used by two parts \
                 now, add ` (+M cut NAME)` to the end of the line. The uses now:\n    {}\n  {CHECK}",
                now.len(),
                now.iter().map(|u| u.0.as_str()).collect::<Vec<_>>().join("\n    ")
            ));
        }
        if now.len() < max {
            bad.push(format!(
                "`{file}` uses items of higher boxes: {} of them, fewer than the {max} in tests/{UPWARD}. Why: a high \
                 number would let them grow back. Do: lower it to {}, and the ceiling of that line by as much. \
                 A part at 0 goes. {CHECK}",
                now.len(),
                now.len()
            ));
        }
    }
    bad
}

/// The pairs that use each other, each with the two places that make it.
pub type Mutual = BTreeMap<Pair, (String, String)>;

fn mutual<'a>(uses: impl Iterator<Item = (Pair, &'a String)>) -> Mutual {
    let mut first: BTreeMap<Pair, String> = BTreeMap::new();
    for (pair, place) in uses {
        first.entry(pair).or_insert_with(|| place.clone());
    }
    first
        .iter()
        .filter(|((a, b), _)| a < b)
        .filter_map(|((a, b), there)| {
            let back = first.get(&(b.clone(), a.clone()))?;
            Some(((a.clone(), b.clone()), (there.clone(), back.clone())))
        })
        .collect()
}

pub fn box_pairs(uses: &Uses, boxes: &Boxes) -> Mutual {
    mutual(uses.items.iter().filter_map(|((from, to), place)| {
        let pair = (boxes.box_of(&from.0), boxes.box_of(&to.0));
        let is_known = !pair.0.is_empty() && !pair.1.is_empty();
        (is_known && pair.0 != pair.1).then_some((pair, place))
    }))
}

/// The pairs of top-level modules that use each other. With `inside`, only by files of one box.
pub fn module_pairs(uses: &Uses, inside: Option<&Boxes>) -> Mutual {
    let mut out = Mutual::new();
    let all = uses.items.iter().filter_map(|((from, to), place)| {
        let pair = (
            module_of(&from.0)?.to_string(),
            module_of(&to.0)?.to_string(),
        );
        let is_inside = inside.is_none_or(|b| b.box_of(&from.0) == b.box_of(&to.0));
        let here = inside.map_or(String::new(), |b| b.box_of(&from.0));
        (pair.0 != pair.1 && is_inside).then_some((here, pair, place))
    });
    let mut by_box: BTreeMap<String, Vec<(Pair, &String)>> = BTreeMap::new();
    for (here, pair, place) in all {
        by_box.entry(here).or_default().push((pair, place));
    }
    for uses in by_box.into_values() {
        out.extend(mutual(uses.into_iter()));
    }
    out
}

/// The number of boxes in the largest set where each uses each other, straight or through more boxes.
pub fn largest_cycle(uses: &Uses, boxes: &Boxes) -> usize {
    let mut next: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (from, to) in uses.items.keys() {
        next.entry(boxes.box_of(&from.0))
            .or_default()
            .insert(boxes.box_of(&to.0));
    }
    let reach = |start: &String| {
        let mut seen = BTreeSet::new();
        let mut left = vec![start.clone()];
        while let Some(b) = left.pop() {
            for n in next.get(&b).into_iter().flatten() {
                if seen.insert(n.clone()) {
                    left.push(n.clone());
                }
            }
        }
        seen
    };
    let all: BTreeMap<&String, BTreeSet<String>> =
        boxes.order.iter().map(|b| (b, reach(b))).collect();
    let size = |b: &String| {
        let mutual = |o: &&String| *o == b || (all[b].contains(*o) && all[*o].contains(b));
        boxes.order.iter().filter(mutual).count()
    };
    boxes.order.iter().map(size).max().unwrap_or(0)
}

/// The pairs of modules inside one box when the list was made. Any other line says where it comes from.
pub const FIRST_PAIRS: [&str; 5] = [
    "absent gates",
    "gitx store",
    "guardtable statecache",
    "key store",
    "policy store",
];

/// A line `module a b (was c d)` carries a first pair over to the new name of one of its modules. `module a b (inside
/// a)` says that code of the module `a` moved into the folder of its box, `b`, so what lay inside one module is a
/// pair now.
pub fn check_origins(listed: &[String], first: &[&str], boxes: &Boxes) -> Vec<String> {
    let mut bad = Vec::new();
    for line in listed.iter().filter_map(|l| l.strip_prefix("module ")) {
        let (pair, from) = line.split_once(" (").unwrap_or((line, ""));
        let names: Vec<&str> = pair.split(' ').collect();
        let from = from.trim_end_matches(')');
        let is_true = match from.split_once(' ') {
            None => first.contains(&pair),
            Some(("was", old)) => {
                first.contains(&old) && old.split(' ').any(|o| names.contains(&o))
            }
            Some(("inside", old)) => {
                let folder = names.iter().find(|n| **n != old);
                names.contains(&old) && folder.is_some_and(|f| boxes.order.iter().any(|b| b == f))
            }
            _ => false,
        };
        if !is_true {
            bad.push(format!(
                "tests/{PAIRS}: the line `module {line}` does not say which pair it was. Why: a cycle that is new \
                 has no line. Do: take the cycle out. If one of the modules has a new name, end the line with \
                 `(was OLD PAIR)`, and if code moved out of one of them into the folder of its box, with \
                 `(inside OLD MODULE)`. {CHECK}"
            ));
        }
    }
    bad
}

/// The two parts of the list of pairs: `a b` for boxes, `module a b` for modules inside one box.
pub fn check_pairs(boxes: &Mutual, modules: &Mutual, listed: &[String]) -> Vec<String> {
    let listed: Vec<String> = listed
        .iter()
        .map(|l| l.split(" (").next().unwrap().to_string())
        .collect();
    let name = |kind: &str, (a, b): &Pair| format!("{kind}{a} {b}");
    let mut now: BTreeMap<String, (&str, &Pair, &(String, String))> = BTreeMap::new();
    for (kind, word, pairs) in [("", "Boxes", boxes), ("module ", "Modules", modules)] {
        for (pair, places) in pairs {
            now.insert(name(kind, pair), (word, pair, places));
        }
    }
    let mut bad = Vec::new();
    for (key, (word, (a, b), (there, back))) in &now {
        if !listed.contains(key) {
            bad.push(format!(
                "{word} `{a}` and `{b}` now use each other: {there} uses `{b}`, and {back} uses `{a}`. \
                 Why: a new cycle means neither can be read or changed without the other. Do: remove one of \
                 the two directions, for example by moving the shared item to where both can use it. Only a pair that a move gave a new name \
                 keeps its line in tests/{PAIRS}, under that name. {CHECK}"
            ));
        }
    }
    for l in listed.iter().filter(|l| !now.contains_key(*l)) {
        bad.push(format!(
            "The pair `{l}` is listed but the two no longer use each other. Why: a stale line would let the \
             cycle come back. Do: delete the line from tests/{PAIRS}. {CHECK}"
        ));
    }
    bad
}

/// The re-exports that point to a higher box, as `file name -> file of the item`.
pub fn shims(uses: &Uses, boxes: &Boxes) -> BTreeMap<String, String> {
    uses.reexports
        .iter()
        .filter(|((file, _), (to, _), _)| boxes.is_upward(file, to))
        .map(|((file, name), (to, _), place)| (format!("{file} {name} -> {to}"), place.clone()))
        .collect()
}

pub fn check_shims(found: &BTreeMap<String, String>, listed: &[String]) -> Vec<String> {
    let mut bad = Vec::new();
    for (shim, place) in found {
        if !listed.contains(shim) {
            bad.push(format!(
                "{place} hands on a name of a higher box: `{shim}`. Why: such a line still ties the two files \
                 together. Do: use the new path and remove it. Only when code moved up and its old path has to \
                 stay for now, add `{shim}` to tests/{SHIMS}. {CHECK}"
            ));
        }
    }
    for l in listed.iter().filter(|l| !found.contains_key(*l)) {
        bad.push(format!(
            "tests/{SHIMS} lists `{l}`, which is gone. Do: delete the line. {CHECK}"
        ));
    }
    bad
}

/// What is done in few places and in no other: (what, file, function), each with its line in the sources.
pub type Places = BTreeMap<(String, String, String), String>;

/// The boxes whose files work on the logs. There every write of a file counts as one that may touch a log.
const LOG_BOXES: [&str; 4] = ["log", "history", "upkeep", "remote"];
/// The files of other boxes that work on the logs: the writer of the heads.
const LOG_KEEPERS: [&str; 1] = ["project/head.rs"];
/// What names the file of a log, and the file of a head.
const LOG_FILES: [&str; 5] = [
    "log_path",
    "workspace_log_path",
    "log_file",
    "flat_log_file",
    "workspace_log",
];
const HEAD_FILES: [&str; 2] = ["head_path", "workspace_head"];
const HEAD_WRITERS: [&str; 4] = ["write_head", "write_head_at", "create_head", "update_head"];
/// The paths by which a file is written, cut, moved or replaced. `set_len` is a method.
const FS_WRITES: [&str; 10] = [
    "std::fs::remove_file",
    "std::fs::remove_dir_all",
    "std::fs::write",
    "std::fs::rename",
    "std::fs::copy",
    "std::fs::hard_link",
    "std::fs::OpenOptions",
    "std::fs::File::create",
    "std::fs::File::create_new",
    "std::fs::File::options",
];

pub const FOREIGN: &str = "method";
const WRITE: &str = "write";
const HEAD: &str = "head";
const PROGRAM: &str = "program";

/// The file as the root of a crate.
fn as_root(files: Sources) -> Sources {
    files
        .into_iter()
        .map(|(_, t)| ("lib.rs".to_string(), t))
        .collect()
}

/// Where a file is written that is a log or may be one, where a head is written, which files start a program,
/// and which files add methods to a type of another box.
pub fn places(sources: &Sources, uses: &Uses, boxes: &Boxes) -> Places {
    let mut out = Places::new();
    for i in &uses.foreign {
        let key = (FOREIGN.to_string(), i.file.clone(), i.of.clone());
        out.entry(key).or_insert_with(|| i.place.clone());
    }
    // The program's own file is a crate of its own, so its paths are read by themselves.
    let main: Sources = sources
        .iter()
        .filter(|(rel, _)| rel == "main.rs")
        .cloned()
        .collect();
    let main = uses_of(&as_root(main), &|_| String::new());
    for (rel, text) in sources {
        let (uses, key) = match rel.as_str() {
            "main.rs" => (&main, "lib.rs"),
            _ => (uses, rel.as_str()),
        };
        let Some(code) = uses.code.get(key) else {
            continue;
        };
        let fs = fns(code);
        let mut add = |what: &str, of: String, at: usize| {
            out.entry((what.to_string(), rel.clone(), of))
                .or_insert_with(|| format!("src/{rel}:{}", line_of(text, at)));
        };
        let paths = uses.paths.get(key).map_or(&[][..], Vec::as_slice);
        // Its own name after `fn` is no call.
        let own = |name: &str| -> Vec<usize> {
            let calls = paths.iter().filter(|(path, at)| {
                path.rsplit_once(' ').is_some_and(|(_, n)| n == name)
                    && !code[..*at].trim_end().ends_with("fn")
            });
            calls.map(|(_, at)| *at).collect()
        };
        let mut writes = own("atomic_write");
        writes.extend(own("atomic_write_of"));
        writes.extend(find_word(code, "set_len"));
        writes.extend(paths.iter().filter_map(|(path, at)| {
            let of =
                |w: &&str| path == *w || path.strip_prefix(*w).is_some_and(|r| r.starts_with("::"));
            FS_WRITES.iter().any(of).then_some(*at)
        }));
        let is_log_box = LOG_BOXES.contains(&boxes.box_of(rel).as_str())
            || LOG_KEEPERS.contains(&rel.as_str());
        for at in writes {
            // An import, whose calls are found by themselves.
            let Some(f) = enclosing(&fs, at) else {
                continue;
            };
            let body = &code[f.body.0..f.body.1];
            let names = |files: &[&str]| files.iter().any(|w| !find_word(body, w).is_empty());
            if names(&HEAD_FILES) {
                add(HEAD, f.name.clone(), at);
            }
            if is_log_box || names(&LOG_FILES) {
                add(WRITE, f.name.clone(), at);
            }
        }
        for at in HEAD_WRITERS.iter().flat_map(|w| own(w)) {
            let of = enclosing(&fs, at).map_or("(no function)", |f| f.name.as_str());
            add(HEAD, of.to_string(), at);
        }
        // With imports followed, so another name for it is found too.
        for (path, at) in paths {
            let names: Vec<&str> = path.split("::").filter(|n| !n.is_empty()).collect();
            let is_command = names.windows(2).any(|w| w == ["process", "Command"]);
            let is_open = [
                "std::process",
                "std::process::*",
                "std",
                "std::*",
                "libc",
                "libc::*",
            ]
            .contains(&names.join("::").as_str());
            let is_libc = names.first() == Some(&"libc")
                && names.last().is_some_and(|n| LIBC_STARTS.contains(n));
            if is_command || is_open || is_libc {
                add(PROGRAM, "-".to_string(), *at);
            }
        }
    }
    out
}

const LIBC_STARTS: [&str; 9] = [
    "fork",
    "vfork",
    "execv",
    "execve",
    "execvp",
    "execl",
    "posix_spawn",
    "posix_spawnp",
    "system",
];

pub fn check_places(found: &Places, listed: &[String]) -> Vec<String> {
    let line = |(what, file, of): &(String, String, String)| format!("{what} {file} {of}");
    let now: BTreeSet<String> = found.keys().map(line).collect();
    let mut bad = Vec::new();
    for (key, place) in found {
        let l = line(key);
        if listed.contains(&l) {
            continue;
        }
        let (file, of) = (&key.1, &key.2);
        let (what, why, how) = match key.0.as_str() {
            FOREIGN => (
                format!("`{file}` adds to `{of}`, whose type and trait stand in another box"),
                "a file that calls such a method shows no use of this one",
                "make it a function, or move it to the box that defines the type",
            ),
            HEAD => (
                format!("`{of}` in `{file}` writes the head of a log"),
                "a head that is written in many places vouches for nothing",
                "leave it to the functions that are listed",
            ),
            WRITE => (
                format!("`{of}` in `{file}` writes a file where the logs are kept"),
                "lines go into a log through few functions, each of which holds the lock",
                "append through the log's own function; a file that is no log may be added to the list",
            ),
            _ => (
                format!("`{file}` starts a program"),
                "each program that the engine starts is a way out of what it checks",
                "use a function of a listed file",
            ),
        };
        bad.push(format!(
            "{place}: {what}, and tests/{PLACES} has no line `{l}`. Why: {why}. Do: {how}. {CHECK}"
        ));
    }
    for l in listed.iter().filter(|l| !now.contains(*l)) {
        bad.push(format!(
            "tests/{PLACES} lists `{l}`, which is gone. Do: delete the line, or change its path and name if it \
             moved. {CHECK}"
        ));
    }
    bad
}

/// Boxes that read nothing but what they are given.
const PURE: [&str; 3] = ["flow", "words", "shell"];

/// Whether a path of another crate reaches the disk, a program, a variable, the clock or the net.
fn reaches_out(path: &str) -> bool {
    let mut names = path.split("::").filter(|n| !n.is_empty());
    let first = names.next().unwrap_or("");
    let second = names.next().unwrap_or("");
    const OUT: [&str; 7] = ["fs", "process", "env", "time", "net", "*", ""];
    first == "libc" || (first == "std" && OUT.contains(&second))
}

/// The pure boxes name none of these, and use no item that does, straight or through others.
pub fn check_pure(uses: &Uses, boxes: &Boxes) -> Vec<String> {
    let mut bad = Vec::new();
    let is_pure = |file: &str| PURE.contains(&boxes.box_of(file).as_str());
    let out_of = |item: &Place| {
        let paths = uses.outer.get(item).into_iter().flatten();
        paths.into_iter().find(|p| reaches_out(p))
    };
    let starts: BTreeSet<&Place> = uses.near.keys().chain(uses.outer.keys()).collect();
    for start in starts.into_iter().filter(|(file, _)| is_pure(file)) {
        // From the item along everything it uses, each with the item that led there.
        let mut from: BTreeMap<&Place, Option<&Place>> = BTreeMap::from([(start, None)]);
        let mut left = vec![start];
        while let Some(item) = left.pop() {
            if let Some(path) = out_of(item) {
                let mut way = vec![format!("`{}` of {}", item.1, item.0)];
                let mut at = item;
                while let Some(Some(before)) = from.get(at) {
                    at = before;
                    way.push(format!("`{}` of {}", at.1, at.0));
                }
                way.reverse();
                bad.push(format!(
                    "{} uses `{path}`, and `{}` is in the box `{}`. Why: the boxes {PURE:?} touch no file, program, \
                     variable or clock, so the same input always gives the same answer. Do: read it in a higher \
                     box and hand it in. {CHECK}",
                    way.join(", which uses "),
                    start.0,
                    boxes.box_of(&start.0)
                ));
                break;
            }
            for next in uses.near.get(item).into_iter().flatten() {
                // An upward use is counted by itself.
                if !boxes.is_upward(&item.0, &next.0) && !from.contains_key(next) {
                    from.insert(next, Some(item));
                    left.push(next);
                }
            }
        }
    }
    bad
}

pub fn check_unread(uses: &Uses) -> Vec<String> {
    uses.unread
        .iter()
        .map(|(place, what)| {
            format!(
                "{place}: {what}. Why: the uses through it cannot be counted, so a new cycle could pass. Do: \
                 write each use as `crate::module::item`. {CHECK}"
            )
        })
        .collect()
}
