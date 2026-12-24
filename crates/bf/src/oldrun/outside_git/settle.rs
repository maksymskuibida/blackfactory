//! What of the look the human has to know of before the move of a run ends: approved files that no branch of the project
//! has, the places that could not be read whole, and the ignored files that a record may mean. Each stands under short
//! hashes, so that an answer of the human counts for the files as they were, and a later look can tell a new one.
//!
//! A file on a branch of the project is none of them: whoever deletes a branch does it by name.

use super::{place, some_of, t, Group, Named, OutsideGit, NAMES_IN_A_LINE};
use crate::util::{sha256_file, sha256_hex};
use std::collections::BTreeMap;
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
    /// For the human's list: every file that has a hash of its own by its name, because their answer counts for each.
    pub whole: String,
    pub hashes: Vec<String>,
}

impl Matter {
    fn of(line: String, hashes: Vec<String>) -> Matter {
        let whole = line.clone();
        Matter {
            line,
            whole,
            hashes,
        }
    }
}

fn hash(parts: &[&str]) -> String {
    let mut hash = sha256_hex(parts.join("\0").as_bytes());
    hash.truncate(16);
    hash
}

/// Every one of these files, with each folder once.
fn by_folder(files: &[String]) -> String {
    let mut folders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for file in files {
        let (folder, name) = file.split_at(file.rfind('/').map_or(0, |x| x + 1));
        folders.entry(folder).or_default().push(name);
    }
    let one = |(folder, names): (&str, Vec<&str>)| {
        let of = [("folder", folder), ("names", &*names.join(", "))];
        t("oldrun.outside.matter.names", &of)
    };
    let all: Vec<String> = folders.into_iter().map(one).collect();
    all.join(", ")
}

fn of_named(copy: &str, x: &Named) -> Matter {
    let is_folder = x.path.ends_with('/');
    let one = std::slice::from_ref(&x.path);
    let files = if is_folder { &x.such_as[..] } else { one };
    let of_file = |file: &String| {
        let content = sha256_file(&Path::new(copy).join(file));
        hash(&["file", copy, file, &content.unwrap_or_default()])
    };
    let hashes = files.iter().map(of_file).collect();
    let said = |some: String| {
        let of = [
            ("path", x.path.as_str()),
            ("copy", copy),
            ("n", &x.files.to_string()),
            ("some", &some),
        ];
        match is_folder {
            true => t("oldrun.outside.matter.folder", &of),
            false => t("oldrun.outside.matter.file", &of),
        }
    };
    Matter {
        line: said(some_of(&x.such_as, x.files, NAMES_IN_A_LINE)),
        whole: said(by_folder(&x.such_as)),
        hashes,
    }
}

/// `within` is the folder that a record names around these files, or empty.
fn of_group(copy: &str, within: &str, g: &Group) -> Matter {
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
    let said = |some: String| {
        let of = [
            ("name", g.name.as_str()),
            ("copy", copy),
            ("n", &g.files.to_string()),
            ("some", &some),
            ("by", &who),
        ];
        t("oldrun.outside.matter.ignored", &of)
    };
    let short = some_of(&g.such_as, g.files, NAMES_IN_A_LINE);
    let whole = match g.files - shown.len() {
        0 => by_folder(&shown),
        more => {
            let of = [("some", &*by_folder(&shown)), ("n", &more.to_string())];
            t("oldrun.outside.and_more", &of)
        }
    };
    Matter {
        line: said(short),
        whole: said(whole),
        hashes,
    }
}

impl OutsideGit {
    /// The approved files of every copy first, then what could not be read, and the ignored files last. Has to be asked
    /// before [`OutsideGit::first_few`], which drops names.
    pub fn matters(&self) -> Vec<Matter> {
        let copies = self.copies.iter();
        let named = copies.flat_map(|c| c.named.iter().map(|x| of_named(&c.path, x)));
        let mut out: Vec<Matter> = named.collect();
        out.extend(self.going.iter().map(|x| {
            let places: Vec<String> = x.places.iter().map(place).collect();
            let of = [("path", x.path.as_str()), ("places", &places.join(", "))];
            // By the content alone: when one of its places is gone, nothing new is to be asked.
            let hashes = vec![hash(&["commit", &x.path, &x.hash])];
            Matter::of(t("oldrun.outside.matter.commit", &of), hashes)
        }));
        let unread = [
            ("oldrun.outside.matter.not_read", &self.not_read),
            ("oldrun.outside.matter.missing", &self.missing),
            ("oldrun.outside.matter.record", &self.records_not_read),
            ("oldrun.outside.matter.record", &self.records_unknown),
            ("oldrun.outside.matter.record", &self.runs_not_read),
        ];
        for (key, all) in unread {
            out.extend(all.iter().map(|what| {
                let line = t(key, &[("what", what)]);
                Matter::of(line, vec![hash(&[key, what])])
            }));
        }
        for c in &self.copies {
            for x in &c.ignored_in_named {
                let groups = x.groups.iter().filter(|g| !g.is_fetched());
                out.extend(groups.map(|g| of_group(&c.path, &x.path, g)));
            }
            let groups = c.same_name_in.iter().filter(|g| !g.is_fetched());
            out.extend(groups.map(|g| of_group(&c.path, "", g)));
        }
        out
    }

    /// How many uncommitted files of each copy no record names.
    pub fn others(&self) -> String {
        let some = self.copies.iter().filter(|c| c.others > 0);
        let one = some.map(|c| {
            let of = [("n", &*c.others.to_string()), ("copy", &c.path)];
            t("oldrun.outside.matter.others", &of)
        });
        let all: Vec<String> = one.collect();
        match all.is_empty() {
            true => t("oldrun.outside.matter.no_others", &[]),
            false => all.join(", "),
        }
    }
}
