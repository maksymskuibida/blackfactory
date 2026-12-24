//! The ends of paths that the texts give, such as `looks/home.html` for `web/looks/home.html`. Installed packages have
//! the same few ends thousands of times, and a text can name one of them many times. So the answer for an end is kept,
//! and a path is followed towards its root only as far as a text goes on.

use super::names::{begins, ends_before, names_a_folder, starts_after, Mentions, Parts, Text};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// How much of a path the texts give, where none gives all of it in the working copy.
#[derive(Clone)]
pub(super) enum End {
    None,
    /// The last part alone, and who gives it.
    Name(Rc<BTreeSet<String>>),
    /// This many parts from its end, two or more, and who gives them.
    Path(usize, Rc<BTreeSet<String>>),
}

impl End {
    /// Take in a text that gives the last part with this many folders before it.
    fn add(&mut self, of: &Text, folders: usize) {
        let (parts, by) = match self {
            End::Path(parts, by) if folders > 0 => (Some(parts), by),
            End::Name(by) if folders == 0 => (None, by),
            End::Path(..) => return,
            _ => {
                let by = Rc::new(BTreeSet::from([of.by.clone()]));
                *self = match folders {
                    0 => End::Name(by),
                    n => End::Path(n + 1, by),
                };
                return;
            }
        };
        if let Some(parts) = parts {
            *parts = (*parts).max(folders + 1);
        }
        if !by.contains(&of.by) {
            Rc::make_mut(by).insert(of.by.clone());
        }
    }
}

/// A place where a text gives an end and has a slash before it, so that it may give more of the path.
struct Open<'a> {
    of: &'a Text,
    /// The text before the end.
    before: &'a str,
    /// The name counts also without a folder.
    alone: bool,
}

/// What the texts say of one end.
struct Known<'a> {
    /// By the texts that give no more than this end.
    settled: End,
    open: Vec<Open<'a>>,
    /// By all of them, when none goes on with the next folder of the path.
    closed: End,
}

impl<'a> Known<'a> {
    fn new(settled: End, open: Vec<Open<'a>>, folders: usize) -> Known<'a> {
        let mut closed = settled.clone();
        for x in &open {
            x.stop(folders, &mut closed);
        }
        Known {
            settled,
            open,
            closed,
        }
    }
}

impl Open<'_> {
    fn stop(&self, folders: usize, end: &mut End) {
        if (folders > 0 || self.alone) && begins(self.before) {
            end.add(self.of, folders);
        }
    }
}

pub(super) struct Ends<'a> {
    names: &'a Mentions<'a>,
    /// By whether a folder is asked for, and the end.
    known: HashMap<(bool, String), Known<'a>>,
}

impl<'a> Ends<'a> {
    pub fn new(names: &'a Mentions<'a>) -> Ends<'a> {
        Ends {
            names,
            known: HashMap::new(),
        }
    }

    /// Where the texts have this name. A record of the plan names files, and its folders do not count.
    fn first(&self, name: &str, is_folder: bool) -> Known<'a> {
        let (mut settled, mut open) = (End::None, Vec::new());
        for (of, before, after) in self.names.named(name) {
            if !ends_before(after, name) || (is_folder && of.plan) {
                continue;
            }
            // A single word is a folder only with a slash after it.
            let alone = !is_folder || names_a_folder(after, 0);
            if is_folder && !names_a_folder(after, 1) {
                continue;
            }
            if before.ends_with('/') {
                open.push(Open { of, before, alone });
            } else if alone && starts_after(before, name) {
                settled.add(of, 0);
            }
        }
        Known::new(settled, open, 0)
    }

    /// The same for an end with one folder more. `folders` are those of the shorter end.
    fn longer(shorter: &Known<'a>, folder: &str, folders: usize) -> Known<'a> {
        let (mut settled, mut open) = (shorter.settled.clone(), Vec::new());
        for x in &shorter.open {
            let above = x.before.strip_suffix('/').unwrap_or(x.before);
            match above.strip_suffix(folder) {
                Some(before) if before.ends_with('/') => open.push(Open { before, ..*x }),
                Some(before) if starts_after(before, folder) => settled.add(x.of, folders + 1),
                _ => x.stop(folders, &mut settled),
            }
        }
        Known::new(settled, open, folders + 1)
    }

    /// What the texts give of a path that none gives whole. `is_said` tells whether a text has a name at all.
    fn ask(
        &mut self,
        path: &[String],
        is_folder: bool,
        is_said: &mut dyn FnMut(&str) -> bool,
    ) -> End {
        let Some((name, above)) = path.split_last() else {
            return End::None;
        };
        if !is_said(name) {
            return End::None;
        }
        let mut key = (is_folder, name.clone());
        if !self.known.contains_key(&key) {
            let first = self.first(name, is_folder);
            self.known.insert(key.clone(), first);
        }
        for (folders, folder) in above.iter().rev().enumerate() {
            let shorter = &self.known[&key];
            if shorter.open.is_empty() || !is_said(folder) {
                return shorter.closed.clone();
            }
            let end = [folder, "/", &key.1].concat();
            let next = (is_folder, end);
            if !self.known.contains_key(&next) {
                let longer = Ends::longer(shorter, folder, folders);
                self.known.insert(next.clone(), longer);
            }
            key = next;
        }
        self.known[&key].settled.clone()
    }

    pub fn of_file(&mut self, inside: &Parts, is_said: &mut dyn FnMut(&str) -> bool) -> End {
        self.ask(inside, false, is_said)
    }

    /// The same for the folders of a file: the outermost one of which a text gives two parts or more, with the number
    /// of parts down to it.
    pub fn of_folder(
        &mut self,
        inside: &Parts,
        is_said: &mut dyn FnMut(&str) -> bool,
    ) -> (usize, End) {
        let mut found = (0, End::None);
        for n in 1..inside.len() {
            match self.ask(&inside[..n], true, is_said) {
                End::None => {}
                name @ End::Name(_) => found.1 = name,
                path => return (n, path),
            }
        }
        found
    }
}
