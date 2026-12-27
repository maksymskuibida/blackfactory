//! What of the look the human has to know of before the move of a run ends: approved files that no branch of the project
//! has, the places that could not be read whole, and the ignored files that a record may mean. Each stands under short
//! hashes, so that a later look can tell a new one. An answer of the human for a working copy, a clone or a folder
//! holds for that place: a file that comes there later is no new question. In a main checkout, where work goes on, an
//! answer counts for the files as they were.
//!
//! A file on a branch of the project is none of them: whoever deletes a branch does it by name.
//!
//! There can be thousands. The entry of the human says how many, and names them behind folds: one for each place, and in it
//! each folder with its files, one on a line.

use super::made::made_folder;
use super::whose::copy_of;
use super::{place, some_of, t, CopyOf, Group, Named, OutsideGit, Place, NAMES_IN_A_LINE};
use crate::util::{sha256_file, sha256_hex};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A group of ignored files up to this size stands with each path. The files of a larger one change with every build,
/// so it stands with the ignored folders that they lie in, with the files that have a rare name, and with the first file for
/// each end of a path that a record gives.
const FILES_OF_A_GROUP: usize = 200;

/// One thing the human has to know of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matter {
    /// For a refusal: the first few files of a folder.
    pub line: String,
    pub hashes: Vec<String>,
    /// How many files it is.
    pub count: usize,
    /// The places it lies in. Empty where one of them is a main checkout.
    pub places: BTreeSet<String>,
    /// An answer for each of these places holds for it. A place that cannot be read is asked about by itself.
    pub by_place: bool,
    /// Its file is named also in a folder of packages: nobody answers for one that a record means and that they were not
    /// shown.
    meant: bool,
    /// For the human's list: the fold it stands behind.
    under: Under,
    listed: Listed,
}

/// What the files behind one fold have in common.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Under {
    Copy(String),
    Commits(Vec<String>),
    Ignored(String),
    Unread,
}

/// What a matter puts behind its fold: every file that has a hash of its own, because the answer of the human counts for
/// each. Those in a folder of packages, of a cache or of a build can be thousands, so a line has their number and the first
/// names. That changes only what is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Listed {
    Files(Vec<String>),
    /// Files of a group that is not named whole: what it is, those named, and how many more.
    Group(String, Vec<String>, usize),
    Line,
}

/// A fold of the entry: its name on the first line, and one line for each file.
struct Fold<'a> {
    under: &'a Under,
    count: usize,
    files: Vec<&'a String>,
    meant: Vec<&'a String>,
    lines: Vec<String>,
}

impl Fold<'_> {
    fn text(mut self) -> String {
        let n = self.count.to_string();
        let name = match self.under {
            Under::Copy(copy) => t("oldrun.outside.fold.copy", &[("n", &n), ("copy", copy)]),
            Under::Commits(places) => {
                let places = some_of(places, places.len(), NAMES_IN_A_LINE);
                t(
                    "oldrun.outside.fold.commits",
                    &[("n", &n), ("places", &places)],
                )
            }
            Under::Ignored(copy) => t("oldrun.outside.fold.ignored", &[("n", &n), ("copy", copy)]),
            Under::Unread => t("oldrun.outside.fold.unread", &[("n", &n)]),
        };
        let mut lines = vec![name];
        let is_made = |x: &&&String| !made_folder(x).is_empty();
        let (made, own): (Vec<&String>, Vec<&String>) = self.files.iter().partition(is_made);
        lines.extend(by_folder(&[own, self.meant].concat()));
        lines.extend(by_made_folder(&made));
        lines.append(&mut self.lines);
        lines.join("\n")
    }
}

/// Whether the name of one of these folds, as an entry holds them, names this place: what the human was shown.
pub fn names_place(folds: &[String], copy: &str) -> bool {
    let of = [("n", ""), ("copy", copy), ("branch", "")];
    let whole = ["oldrun.outside.fold.copy", "oldrun.outside.fold.ignored"].map(|key| t(key, &of));
    let clone = t("oldrun.outside.place.clone", &of);
    let alone = t("oldrun.outside.place.detached", &of);
    let stash = t("oldrun.outside.place.stash", &of);
    let more = t("oldrun.outside.and_more", &[("some", ""), ("n", "\0")]);
    let more = more.split('\0').next().unwrap_or_default();
    let ends = |rest: &str| [", ", ": ", more].iter().any(|x| rest.starts_with(x));
    let commits = t("oldrun.outside.fold.commits", &[("n", ""), ("places", "")]);
    let commits = commits.trim_end_matches([':', ' ']);
    folds.iter().filter_map(|x| x.lines().next()).any(|name| {
        let is_count = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
        let mut wholes = whole.iter().filter_map(|x| name.strip_prefix(x.as_str()));
        wholes.any(is_count)
            || name.starts_with(commits)
                && (name.contains(&clone)
                    || [&alone, &stash].into_iter().any(|place| {
                        let mut at = name.match_indices(place.as_str());
                        at.any(|(at, _)| ends(&name[at + place.len()..]))
                    }))
    })
}

/// The matters behind folds, in their order: one fold for each place that has any.
pub fn folds(matters: &[&Matter]) -> Vec<String> {
    let mut all: Vec<Fold> = Vec::new();
    for m in matters {
        let at = all.iter().position(|x| x.under == &m.under);
        let at = at.unwrap_or_else(|| {
            all.push(Fold {
                under: &m.under,
                count: 0,
                files: Vec::new(),
                meant: Vec::new(),
                lines: Vec::new(),
            });
            all.len() - 1
        });
        let fold = &mut all[at];
        fold.count += m.count;
        match &m.listed {
            Listed::Files(files) if m.meant => fold.meant.extend(files),
            Listed::Files(files) => fold.files.extend(files),
            Listed::Line => fold.lines.push(m.line.clone()),
            Listed::Group(what, files, more) => {
                fold.lines.push(what.clone());
                fold.lines
                    .extend(by_folder(&files.iter().collect::<Vec<_>>()));
                if *more > 0 {
                    let of = [("n", &*more.to_string())];
                    fold.lines.push(t("oldrun.outside.fold.more", &of));
                }
            }
        }
    }
    all.into_iter().map(Fold::text).collect()
}

fn hash(parts: &[&str]) -> String {
    let mut hash = sha256_hex(parts.join("\0").as_bytes());
    hash.truncate(16);
    hash
}

/// One line for each folder of packages, of a cache or of a build, with the number of these files in it and the first names.
fn by_made_folder(files: &[&String]) -> Vec<String> {
    let mut folders: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for file in files {
        folders.entry(made_folder(file)).or_default().insert(file);
    }
    let line = |(folder, files): (&str, BTreeSet<&str>)| {
        let first = files.iter().take(NAMES_IN_A_LINE);
        let first: Vec<String> = first.map(|x| x.to_string()).collect();
        let of = [
            ("folder", folder),
            ("n", &*files.len().to_string()),
            ("some", &some_of(&first, files.len(), NAMES_IN_A_LINE)),
        ];
        t("oldrun.outside.fold.made", &of)
    };
    folders.into_iter().map(line).collect()
}

/// Every one of these files on a line, below a line for its folder with the count.
fn by_folder(files: &[&String]) -> Vec<String> {
    let mut folders: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for file in files {
        let folder = &file[..file.rfind('/').map_or(0, |x| x + 1)];
        folders.entry(folder).or_default().insert(file.as_str());
    }
    let mut out = Vec::new();
    for (folder, files) in folders {
        let n = files.len().to_string();
        out.push(match folder {
            "" => t("oldrun.outside.fold.top", &[("n", &n)]),
            _ => t(
                "oldrun.outside.fold.folder",
                &[("folder", folder), ("n", &n)],
            ),
        });
        out.extend(files.into_iter().map(str::to_string));
    }
    out
}

fn of_named(c: &CopyOf, places: &BTreeSet<String>, x: &Named) -> Matter {
    let copy = c.path.as_str();
    let is_folder = x.path.ends_with('/');
    let one = std::slice::from_ref(&x.path);
    let files = if is_folder { &x.such_as[..] } else { one };
    let of_file = |file: &String| {
        let content = sha256_file(&Path::new(copy).join(file));
        hash(&["file", copy, file, &content.unwrap_or_default()])
    };
    let hashes = files.iter().map(of_file).collect();
    let of = [
        ("path", x.path.as_str()),
        ("copy", copy),
        ("n", &x.files.to_string()),
        ("some", &some_of(&x.such_as, x.files, NAMES_IN_A_LINE)),
    ];
    Matter {
        line: match is_folder {
            true => t("oldrun.outside.matter.folder", &of),
            false => t("oldrun.outside.matter.file", &of),
        },
        hashes,
        count: x.files,
        places: places.clone(),
        by_place: true,
        meant: x.meant,
        under: Under::Copy(copy.to_string()),
        listed: Listed::Files(files.to_vec()),
    }
}

/// `within` is the folder that a record names around these files, or empty.
fn of_group(c: &CopyOf, places: &BTreeSet<String>, within: &str, g: &Group) -> Matter {
    let copy = c.path.as_str();
    let each = |files: &[String]| -> Vec<String> {
        let files = files.iter();
        files.map(|x| hash(&["ignored", copy, x])).collect()
    };
    let is_small = g.files <= FILES_OF_A_GROUP;
    let own = if is_small { g.files } else { g.rare };
    let mut shown = g.such_as[..own.min(g.such_as.len())].to_vec();
    if !is_small {
        // The first file for each end of a path that a record gives shows what is meant.
        let firsts = g.firsts.iter().filter(|x| !shown.contains(x));
        let firsts: Vec<String> = firsts.cloned().collect();
        shown.extend(firsts);
    }
    // What stands with its own hash is named, so that nobody answers for a file that they were not shown.
    let mut hashes = each(&shown);
    if !is_small {
        let folders = g.folders.iter();
        hashes.extend(folders.map(|x| hash(&["group", copy, within, &g.name, x])));
        // No fewer files are named than in a refusal.
        for x in g.such_as.iter().take(NAMES_IN_A_LINE) {
            if shown.len() < NAMES_IN_A_LINE && !shown.contains(x) {
                shown.push(x.clone());
            }
        }
    }
    // Not everybody whose words fit: of a long and a short end only the long one is kept.
    let who: Vec<&str> = g.who.iter().map(String::as_str).collect();
    let who = who[..who.len().min(NAMES_IN_A_LINE)].join(", ");
    let of = [
        ("name", g.name.as_str()),
        ("copy", copy),
        ("n", &g.files.to_string()),
        ("some", &some_of(&g.such_as, g.files, NAMES_IN_A_LINE)),
        ("by", &who),
    ];
    let more = g.files - shown.len();
    Matter {
        line: t("oldrun.outside.matter.ignored", &of),
        hashes,
        count: g.files,
        places: places.clone(),
        by_place: true,
        meant: false,
        under: Under::Ignored(copy.to_string()),
        listed: Listed::Group(t("oldrun.outside.fold.group", &of), shown, more),
    }
}

impl OutsideGit {
    /// The approved files of every copy first, then what could not be read, and the ignored files last. Has to be asked
    /// before [`OutsideGit::first_few`], which drops names.
    pub fn matters(&self) -> Vec<Matter> {
        let mut out = Vec::new();
        for c in &self.copies {
            let places = self.place_of(c);
            out.extend(c.named.iter().map(|x| of_named(c, &places, x)));
        }
        out.extend(self.going.iter().map(|x| {
            let places: Vec<String> = x.places.iter().map(place).collect();
            let of = [
                ("path", x.path.as_str()),
                ("places", &some_of(&places, places.len(), NAMES_IN_A_LINE)),
            ];
            // By the content alone: when one of its places is gone, nothing new is to be asked.
            let hashes = vec![hash(&["commit", &x.path, &x.hash])];
            Matter {
                line: t("oldrun.outside.matter.commit", &of),
                hashes,
                count: 1,
                places: self.places_of(&x.places),
                by_place: true,
                meant: x.meant,
                under: Under::Commits(places),
                listed: Listed::Files(vec![x.path.clone()]),
            }
        }));
        let unread = [
            ("oldrun.outside.matter.not_read", &self.not_read),
            ("oldrun.outside.matter.missing", &self.missing),
            ("oldrun.outside.matter.record", &self.records_not_read),
            ("oldrun.outside.matter.record", &self.records_unknown),
            ("oldrun.outside.matter.record", &self.runs_not_read),
        ];
        for (key, all) in unread {
            out.extend(all.iter().map(|what| Matter {
                line: t(key, &[("what", what)]),
                hashes: vec![hash(&[key, what])],
                count: 1,
                places: [what.clone()].into(),
                by_place: false,
                meant: false,
                under: Under::Unread,
                listed: Listed::Line,
            }));
        }
        for c in &self.copies {
            let places = self.place_of(c);
            for x in &c.ignored_in_named {
                let groups = x.groups.iter().filter(|g| !g.is_fetched());
                out.extend(groups.map(|g| of_group(c, &places, &x.path, g)));
            }
            let groups = c.same_name_in.iter().filter(|g| !g.is_fetched());
            out.extend(groups.map(|g| of_group(c, &places, "", g)));
        }
        out
    }

    /// The place whose answer holds for all files of a working copy. A main checkout is none.
    fn place_of(&self, c: &CopyOf) -> BTreeSet<String> {
        let is_place = !c.single && !self.is_own(&c.path);
        is_place.then(|| c.path.clone()).into_iter().collect()
    }

    /// The places of a committed file, or nothing when one of them is no such place.
    fn places_of(&self, all: &BTreeSet<Place>) -> BTreeSet<String> {
        let copy = |x: &Place| copy_of(x).filter(|c| !self.is_own(c)).cloned();
        let all: Option<BTreeSet<String>> = all.iter().map(copy).collect();
        all.unwrap_or_default()
    }

    /// The last fold: what is only counted, one line for each place. Nothing when there is none.
    pub fn counted(&self) -> Option<String> {
        let lines = self.lines_of_unnamed(false);
        let name = t("oldrun.outside.fold.counted", &[]);
        (!lines.is_empty()).then(|| [vec![name], lines].concat().join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry of an older engine has only these names, so an answer to it holds for the places that they say.
    #[test]
    fn the_name_of_a_fold_says_its_places_and_no_other() {
        let clone = |copy: &str| Place::Clone {
            copy: copy.into(),
            branch: "HEAD".into(),
        };
        let matter = |under: Under| Matter {
            line: "x".into(),
            hashes: vec![],
            count: 12,
            places: BTreeSet::new(),
            by_place: true,
            meant: false,
            under,
            listed: Listed::Files(vec!["in the clone /w/listed on x".into()]),
        };
        let stash = Place::Stash {
            copy: "/w/stash".into(),
        };
        let alone = Place::Detached {
            copy: "/w/tree".into(),
        };
        let all = [
            matter(Under::Copy("/w/copy".into())),
            matter(Under::Ignored("/w/ignored".into())),
            matter(Under::Commits(
                [clone("/w/clone"), stash, alone]
                    .iter()
                    .map(place)
                    .collect(),
            )),
            matter(Under::Unread),
        ];
        let folds = folds(&all.iter().collect::<Vec<_>>());
        for named in ["/w/copy", "/w/ignored", "/w/clone", "/w/stash", "/w/tree"] {
            assert!(names_place(&folds, named), "{named}: {folds:?}");
        }
        for other in [
            "/w",
            "/w/cop",
            "/w/copy, not",
            "/w/clone/in",
            "/w/stas",
            "/w/listed",
            "",
        ] {
            assert!(!names_place(&folds, other), "{other}: {folds:?}");
        }
    }
}
