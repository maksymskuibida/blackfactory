//! The places that belong to another intent or run. A file there is no question of the move in hand, so the look names the
//! place once, and says whose it is.

use super::{CopyOf, OutsideGit, Place};
use crate::strings::t;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// A place of another intent or run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfOther {
    pub path: String,
    /// The intents or runs, each as `space/intent`.
    pub of: Vec<String>,
    /// How many files there are approved by the run in hand, or may be, and are on no branch of the project.
    pub files: usize,
    /// Some of it could not be read, or its folder is not there.
    pub not_whole: bool,
}

/// The folder that a place goes with. A branch of the project goes with none.
pub(super) fn copy_of(x: &Place) -> Option<&String> {
    match x {
        Place::Branch { .. } => None,
        Place::Detached { copy }
        | Place::Clone { copy, .. }
        | Place::Stash { copy }
        | Place::OwnStash { copy } => Some(copy),
    }
}

/// What is known of one place of another.
#[derive(Default)]
struct Found {
    /// A file can be committed there and lie changed beside it.
    named: BTreeSet<String>,
    grouped: usize,
    not_whole: bool,
}

impl Found {
    fn add(&mut self, c: &CopyOf) {
        for x in &c.named {
            match x.path.ends_with('/') {
                true => self.named.extend(x.such_as.iter().cloned()),
                false => self.named.extend([x.path.clone()]),
            }
        }
        let around = c.ignored_in_named.iter().flat_map(|x| &x.groups);
        let groups = around.chain(&c.same_name_in).filter(|g| !g.is_fetched());
        self.grouped += groups.map(|g| g.files).sum::<usize>();
    }
}

impl OutsideGit {
    /// Every folder that something was found in, but for the main checkouts, which are the project's own.
    pub fn places(&self) -> BTreeSet<String> {
        let copies = self.copies.iter().filter(|c| !c.single).map(|c| &c.path);
        let named = self.committed.iter().flat_map(|x| &x.places);
        let going = self.going.iter().flat_map(|x| &x.places);
        let others = self.committed_others.iter().map(|x| &x.place);
        let committed = named.chain(going).chain(others).filter_map(copy_of);
        let all = copies.chain(committed);
        let all = all.chain(&self.not_read).chain(&self.missing);
        all.filter(|x| !self.is_own(x)).cloned().collect()
    }

    /// Whether it is a main checkout of the project, where nobody's clean-up takes a file away.
    pub(super) fn is_own(&self, copy: &str) -> bool {
        let at = crate::project::worktrees::resolved(copy.as_ref());
        self.own.contains(&at)
    }

    /// Take out what lies only in the places of others, and give it back: `owners` has these places, each with whose it
    /// is. A file that lies in another place too stays with that one. Has to be asked before
    /// [`OutsideGit::first_few`].
    pub fn set_apart(&mut self, owners: &BTreeMap<String, Vec<String>>) -> OutsideGit {
        let is_theirs = |x: &String| owners.contains_key(x);
        let of_place = |x: &Place| copy_of(x).is_some_and(is_theirs);
        let mut apart = OutsideGit::default();
        let mut found: BTreeMap<String, Found> = BTreeMap::new();
        let copies = std::mem::take(&mut self.copies).into_iter();
        (apart.copies, self.copies) = copies.partition(|c| !c.single && is_theirs(&c.path));
        for c in &apart.copies {
            found.entry(c.path.clone()).or_default().add(c);
        }
        for x in &self.going {
            for copy in x.places.iter().filter_map(copy_of).filter(|c| is_theirs(c)) {
                let there = found.entry(copy.clone()).or_default();
                there.named.insert(x.path.clone());
            }
        }
        let going = std::mem::take(&mut self.going).into_iter();
        (apart.going, self.going) = going.partition(|x| x.places.iter().all(of_place));
        for x in &mut self.going {
            x.places.retain(|p| !of_place(p));
        }
        self.committed.retain_mut(|x| {
            x.places.retain(|p| !of_place(p));
            !x.places.is_empty()
        });
        self.committed_others.retain(|x| !of_place(&x.place));
        for list in [&mut self.not_read, &mut self.missing] {
            for x in list.iter().filter(|x| is_theirs(x)) {
                found.entry(x.clone()).or_default().not_whole = true;
            }
        }
        let of = |list: &mut Vec<String>| std::mem::take(list).into_iter().partition(is_theirs);
        (apart.not_read, self.not_read) = of(&mut self.not_read);
        (apart.missing, self.missing) = of(&mut self.missing);
        let row = |(path, x): (String, Found)| OfOther {
            of: owners.get(&path).cloned().unwrap_or_default(),
            files: x.named.len() + x.grouped,
            not_whole: x.not_whole,
            path,
        };
        let rows = found.into_iter().map(row);
        self.of_others = rows.filter(|x| x.files > 0 || x.not_whole).collect();
        apart
    }

    /// One line for each place of another intent or run.
    pub fn lines_of_others_places(&self) -> Vec<String> {
        let line = |x: &OfOther| {
            let of = [
                ("path", x.path.as_str()),
                ("of", &x.of.join(", ")),
                ("n", &x.files.to_string()),
            ];
            match x.not_whole {
                true => t("oldrun.outside.of_other.not_whole", &of),
                false => t("oldrun.outside.of_other", &of),
            }
        };
        self.of_others.iter().map(line).collect()
    }
}
