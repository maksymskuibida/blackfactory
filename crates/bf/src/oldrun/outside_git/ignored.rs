//! The files that git ignores or a build made. They can be very many, and most are dependencies and caches. One that a
//! record names by its own path is listed as any other approved file. The rest is counted, by the folder that git
//! ignores, with a few names, so that a drawing among them is seen and thousands of installed files are one line.
//!
//! A record can also give the end of a path, such as `looks/home.html`. When few files of the working copy fit it, each
//! is listed. When many do, as installed packages with the same folders, they are counted and stand first. A name with no
//! folder says less, so its files are only counted, but where few files of the copy have it, each is named.

use super::ends::{End, Ends};
use super::made::{is_fetched, is_made};
use super::names::{Among, Mentions, Parts};
use super::{some_of, t, Loose, NAMES_IN_A_LINE};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// How many groups one line has, and how many files it names of each.
const GROUPS_IN_A_LINE: usize = 12;
const NAMES_OF_A_GROUP: usize = 2;
const RARE_OF_A_GROUP: usize = 10;
/// How many files a name or the end of a path can fit in one working copy and still say which file is meant.
const FEW: usize = 5;

/// The ignored files that go by one name, wherever they lie: all `node_modules/`, or all `*.log`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Group {
    /// The last part of the path of the ignored folder, with a slash, or the ending of the ignored files.
    pub name: String,
    pub files: usize,
    /// The first of them.
    pub such_as: Vec<String>,
    /// Who gives the end of the path of one of them, or of a folder around it. Such files stand first.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub by: BTreeSet<String>,
    /// The folders that git ignores and the files of the group lie in.
    #[serde(skip)]
    pub folders: BTreeSet<String>,
    /// How many of them, from the first on, have a name that a record gives and that few files of the copy have.
    #[serde(skip)]
    pub rare: usize,
    /// The first file for each end of a path that a record gives.
    #[serde(skip)]
    pub firsts: Vec<String>,
    /// Who gives a name, the end of a path or a folder that fits a file of the group.
    #[serde(skip)]
    pub who: BTreeSet<String>,
}

impl Group {
    /// Whether all of it is installed packages or a cache, so that nobody has to be asked about it.
    pub(super) fn is_fetched(&self) -> bool {
        self.folders.iter().all(|x| is_fetched(x))
    }

    /// How many files a line names: the first ones, and more where they are rare.
    pub(super) fn shown(&self) -> usize {
        let shown = self.rare.clamp(NAMES_OF_A_GROUP, RARE_OF_A_GROUP);
        shown.min(self.such_as.len())
    }
}

/// A folder that a record names, with the files that git ignores in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InNamed {
    pub path: String,
    pub files: usize,
    pub by: BTreeSet<String>,
    pub groups: Vec<Group>,
}

struct Counted {
    path: String,
    /// Who gives the end of a path that fits it.
    by: Option<Rc<BTreeSet<String>>>,
    /// Who gives a name that it has.
    by_name: Option<Rc<BTreeSet<String>>>,
    rare: bool,
}

type Files = Vec<Counted>;

/// Who gives an end of a path that fits a file, and who gives its name or that of a folder around it.
#[derive(Default)]
struct Fits {
    end: Option<Rc<BTreeSet<String>>>,
    name: Option<Rc<BTreeSet<String>>>,
}

#[derive(Default)]
struct Groups(BTreeMap<String, (Files, BTreeSet<String>)>);

impl Groups {
    fn put(&mut self, f: &Loose, fits: Fits, rare: bool) {
        let of = self.0.entry(group_of(f)).or_default();
        of.0.push(Counted {
            path: f.path.clone(),
            by: fits.end,
            by_name: fits.name,
            rare,
        });
        let end = match f.under {
            0 => f.path.rfind('/').map_or(0, |x| x + 1),
            n => n,
        };
        if !of.1.contains(&f.path[..end]) {
            of.1.insert(f.path[..end].to_string());
        }
    }

    fn files(&self) -> usize {
        self.0.values().map(|(files, _)| files.len()).sum()
    }

    /// Those of which a record gives more than a name first, then the smallest: what a person put there is few files,
    /// and what a program put there is many.
    fn sorted(self) -> Vec<Group> {
        let group = |(name, (mut files, folders)): (String, (Files, BTreeSet<String>))| {
            // Then those that lie highest: a person puts a file there sooner than deep in a package.
            files.sort_by_cached_key(|x| {
                let depth = x.path.matches('/').count();
                (!x.rare, x.by.is_none(), depth, x.path.clone())
            });
            // The files that fit one end share one set, and those of one name do.
            let mut seen = HashSet::new();
            let mut firsts = Vec::new();
            let (mut by, mut who) = (BTreeSet::new(), BTreeSet::new());
            for x in &files {
                if let Some(set) = x.by.as_ref().filter(|set| seen.insert(Rc::as_ptr(set))) {
                    firsts.push(x.path.clone());
                    by.extend(set.iter().cloned());
                }
                let name = x.by_name.as_ref();
                if let Some(set) = name.filter(|set| seen.insert(Rc::as_ptr(set))) {
                    who.extend(set.iter().cloned());
                }
            }
            who.extend(by.iter().cloned());
            Group {
                name,
                files: files.len(),
                rare: files.iter().filter(|x| x.rare).count(),
                such_as: files.into_iter().map(|x| x.path).collect(),
                by,
                folders,
                firsts,
                who,
            }
        };
        let mut all: Vec<Group> = self.0.into_iter().map(group).collect();
        all.sort_by(|a, b| {
            let key = |g: &Group| (g.rare == 0 && g.by.is_empty(), g.files, g.name.clone());
            key(a).cmp(&key(b))
        });
        all
    }
}

fn group_of(f: &Loose) -> String {
    let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    if let Some(folder) = f.path.get(..f.under).and_then(|x| x.strip_suffix('/')) {
        return last(folder) + "/";
    }
    let name = last(&f.path);
    match name.rsplit_once('.') {
        Some((before, ending)) if !before.is_empty() => ["*.", ending].concat(),
        _ => name,
    }
}

/// What the records say of the folders around some files.
#[derive(Clone)]
enum Around {
    /// The whole path of one: how many parts it has, and who names it.
    Whole(usize, BTreeSet<String>),
    /// The end of the path of one: that end, and who gives it.
    End(String, Rc<BTreeSet<String>>),
    /// A name alone, and who gives it.
    Name(Rc<BTreeSet<String>>),
    None,
}

/// The path of a folder that a record names, and who names it.
type InFolder = (String, BTreeSet<String>);

/// The files that fit one end of a path.
#[derive(Default)]
struct Fitting<'f> {
    by: BTreeSet<String>,
    /// Each with the folder around it that a record names, if one does.
    files: Vec<(&'f Loose, Option<InFolder>)>,
}

/// Whether a text has a name at all. Few names are asked about again and again.
struct Said<'a> {
    names: &'a Mentions<'a>,
    known: HashMap<String, bool>,
}

impl Said<'_> {
    fn has(&mut self, name: &str) -> bool {
        if let Some(said) = self.known.get(name) {
            return *said;
        }
        let said = self.names.has(name);
        self.known.insert(name.to_string(), said);
        said
    }
}

/// The ignored files of one working copy, taken one after another.
pub(super) struct Ignored<'a, 'f> {
    names: &'a Mentions<'a>,
    said: Said<'a>,
    of_ends: Ends<'a>,
    /// The answer for the folder asked about last.
    last: Option<(String, Around)>,
    ends: BTreeMap<String, Fitting<'f>>,
    named: BTreeMap<String, (BTreeSet<String>, Groups)>,
    in_part: Groups,
    /// The files that a record gives the name of and no more, by that name.
    by_name: BTreeMap<String, Vec<&'f str>>,
    /// The files that are counted once all were taken, each with the folder around it that a record names.
    counted: Vec<(&'f Loose, Option<InFolder>, Fits)>,
    rest: usize,
}

/// What is known of the ignored files of a working copy once all were taken.
pub(super) struct Sorted<'f> {
    /// Each file that is listed, with who names it.
    pub listed: Vec<(&'f Loose, BTreeSet<String>)>,
    /// The others in a folder that a record names.
    pub in_named: Vec<InNamed>,
    /// Those that have only a name, the end of a path or a folder that a record gives.
    pub same_name: usize,
    pub same_name_in: Vec<Group>,
    pub rest: usize,
}

impl<'a, 'f> Ignored<'a, 'f> {
    pub fn new(names: &'a Mentions<'a>) -> Ignored<'a, 'f> {
        Ignored {
            names,
            said: Said {
                names,
                known: HashMap::new(),
            },
            of_ends: Ends::new(names),
            last: None,
            ends: BTreeMap::new(),
            named: BTreeMap::new(),
            in_part: Groups::default(),
            by_name: BTreeMap::new(),
            counted: Vec::new(),
            rest: 0,
        }
    }

    /// Who names this file by its whole path in the working copy. `above` are the folders over the copy.
    pub fn by_path(&mut self, above: &Parts, inside: &Parts) -> BTreeSet<String> {
        // Most files lie in a folder that no text has the name of, and are not looked up.
        if !inside.iter().rev().all(|name| self.said.has(name)) {
            return BTreeSet::new();
        }
        self.names
            .of_file(&whole(above, inside), inside, Among::Ignored)
    }

    fn around(&mut self, above: &Parts, folder: &str, inside: &Parts) -> Around {
        if let Some((_, said)) = self.last.as_ref().filter(|(of, _)| of == folder) {
            return said.clone();
        }
        let folders = &inside[..inside.len().saturating_sub(1)];
        let most = folders.iter().take_while(|x| self.said.has(x)).count();
        let any = folders.iter().any(|x| self.said.has(x));
        let whole = whole(above, inside);
        let named = self.names.of_folder(&whole, inside, Among::Ignored, most);
        let said = match named {
            Some((n, by)) => Around::Whole(n, by),
            None if !any => Around::None,
            None => match self.of_ends.of_folder(inside, &mut |x| self.said.has(x)) {
                (n, End::Path(parts, by)) => Around::End(inside[n - parts..n].join("/") + "/", by),
                (_, End::Name(by)) => Around::Name(by),
                (_, End::None) => Around::None,
            },
        };
        self.last = Some((folder.to_string(), said.clone()));
        said
    }

    /// Take a file that no record names by its whole path.
    pub fn take(&mut self, f: &'f Loose, above: &Parts, inside: &Parts) {
        let folder = f.path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let around = self.around(above, folder, inside);
        let own = self.of_ends.of_file(inside, &mut |x| self.said.has(x));
        let named = match &around {
            Around::Whole(n, by) => {
                let path: Vec<&str> = f.path.split('/').take(*n).collect();
                Some((path.join("/") + "/", by.clone()))
            }
            _ => None,
        };
        if let (End::Name(_), Some(name)) = (&own, inside.last()) {
            match self.by_name.get_mut(name) {
                Some(files) => files.push(&f.path),
                None => drop(self.by_name.insert(name.clone(), vec![&f.path])),
            }
        }
        let name = match (&own, &around) {
            (End::Name(by), _) | (_, Around::Name(by)) => Some(by.clone()),
            _ => None,
        };
        let end = match (own, around) {
            (End::Path(parts, by), _) => Some((inside[inside.len() - parts..].join("/"), by)),
            (_, Around::End(end, by)) => Some((end, by)),
            _ => None,
        };
        if let Some((end, by)) = end {
            let of = self.ends.entry(end).or_default();
            of.by.extend(by.iter().cloned());
            of.files.push((f, named));
        } else if named.is_some() || name.is_some() {
            self.counted.push((f, named, Fits { end: None, name }));
        } else {
            self.rest += 1;
        }
    }

    fn count(&mut self, f: &Loose, named: Option<InFolder>, fits: Fits, rare: &HashSet<&str>) {
        let rare = rare.contains(f.path.as_str());
        match named {
            Some((folder, who)) => {
                let of = self.named.entry(folder).or_default();
                of.0.extend(who);
                of.1.put(f, fits, rare);
            }
            None => self.in_part.put(f, fits, rare),
        }
    }

    pub fn end(mut self) -> Sorted<'f> {
        let mut listed = Vec::new();
        let by_name = std::mem::take(&mut self.by_name);
        let few = by_name.values().filter(|files| files.len() <= FEW);
        let rare: HashSet<&str> = few.flatten().copied().collect();
        for (f, named, fits) in std::mem::take(&mut self.counted) {
            self.count(f, named, fits, &rare);
        }
        for (_, of) in std::mem::take(&mut self.ends) {
            let few = of.files.len() <= FEW;
            let by = Rc::new(of.by);
            for (f, named) in of.files {
                match few && !is_made(&f.path) {
                    true => listed.push((f, BTreeSet::clone(&by))),
                    false => {
                        let end = Some(by.clone());
                        self.count(f, named, Fits { end, name: None }, &rare);
                    }
                }
            }
        }
        let row = |(path, (by, groups)): (String, (BTreeSet<String>, Groups))| {
            let files = groups.files();
            let mut groups = groups.sorted();
            for g in &mut groups {
                g.who.extend(by.iter().cloned());
            }
            InNamed {
                path,
                files,
                by,
                groups,
            }
        };
        Sorted {
            listed,
            in_named: self.named.into_iter().map(row).collect(),
            same_name: self.in_part.files(),
            same_name_in: self.in_part.sorted(),
            rest: self.rest,
        }
    }
}

fn whole(above: &Parts, inside: &Parts) -> Parts {
    above.iter().chain(inside).cloned().collect()
}

/// The groups with the first names of each, for one line. `all` leaves out no group: the names stand below it then.
pub(super) fn groups_line(groups: &[Group], all: bool) -> String {
    let one = |g: &Group| {
        let some = g.such_as[..g.shown()].join(", ");
        let by: Vec<String> = g.by.iter().cloned().collect();
        let of = [
            ("name", g.name.as_str()),
            ("n", &g.files.to_string()),
            ("some", &some),
            ("by", &some_of(&by, by.len(), NAMES_IN_A_LINE)),
        ];
        match by.is_empty() {
            true => t("oldrun.outside.group", &of),
            false => t("oldrun.outside.group.end", &of),
        }
    };
    let some: Vec<String> = groups.iter().map(one).collect();
    let limit = if all { usize::MAX } else { GROUPS_IN_A_LINE };
    some_of(&some, some.len(), limit)
}
