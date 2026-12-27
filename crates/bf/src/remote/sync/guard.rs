//! What is refused of the logs here before a commit: one that was cut, taken back, or that a machine without the key changed.

use super::report::LeftOut;
use super::sides::{begins, is_history};
use super::Run;
use crate::events;
use crate::log::place::log_at;
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::{behind_a_copy, copy_first, join, leave, shown_dir, taken};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

impl Run<'_, '_> {
    pub(super) fn command(&self, words: &str) -> String {
        format!("git -C {} {words}", shown_dir(&self.f.top))
    }

    /// The command that puts a file back as the last commit has it. It goes behind `leave::in_front`.
    pub(super) fn restore(&self, path: &str) -> R<String> {
        let shown = shown_dir(path.as_ref());
        let command = |words: &str| self.command(&format!("{words} {shown}"));
        Ok(if self.f.blob("HEAD", path)?.is_some() {
            command("restore --source=HEAD --staged --worktree --")
        } else if leave::is_staged(&self.f, path)? {
            // The branch in front of it holds what is staged. A file that git ignores can be staged by force.
            [command("restore --staged --"), command("clean -f -x -q --")].join(" && ")
        } else {
            command("clean -f --")
        })
    }

    /// How many lines of the log here the commit lacks.
    fn only_here(&self, path: &str, commit: &str) -> R<usize> {
        let here = fs::read(self.f.top.join(path)).unwrap_or_default();
        let here = String::from_utf8_lossy(&here).into_owned();
        let known = self.f.blob(commit, path)?;
        let known: BTreeSet<&str> = lines(known.as_deref()).into_iter().collect();
        let own = lines(Some(&here));
        Ok(own.iter().filter(|l| !known.contains(*l)).count())
    }

    /// The "no" for a changed log on a machine without the key. `back` takes the change out. When the file holds lines that
    /// `commit` lacks, `whole` does it, behind a copy of the file, and the key is the way that loses nothing.
    pub(super) fn log_keyless(&self, path: &str, commit: &str, back: &str, whole: &str) -> R<Fail> {
        let own = self.only_here(path, commit)?;
        let front = leave::in_front(&self.f, path, own > 0, &mut Vec::new())?;
        if own == 0 {
            let back = front.before(back);
            let of = [
                ("path", path),
                ("command", &*back.command),
                ("staged", &back.left),
            ];
            return Ok(from_key("sync.refuse.log_keyless", &of));
        }
        let (keep, copy) = copy_first(&self.f, path)?;
        let back = front.before(whole);
        Ok(from_key(
            "sync.refuse.log_keyless_only_here",
            &[
                ("path", path),
                ("n", &own.to_string()),
                ("copy", &copy),
                ("command", &format!("{keep} && {}", back.command)),
                ("staged", &back.left),
            ],
        ))
    }

    /// The logs among the changes that may not be committed: none may on a machine without the key, and
    /// with the key only one that grew from the last commit. The remote's is looked at after the fetch, when
    /// it is known as it is now (`guard_fetched`).
    pub(super) fn guard_logs(&mut self, changes: &mut BTreeMap<String, Kind>) -> R<()> {
        let logs: Vec<String> = changes
            .iter()
            .filter(|(_, k)| **k == Kind::Log)
            .map(|(p, _)| p.clone())
            .collect();
        let mut names = Vec::new();
        for path in logs {
            if !self.key {
                changes.remove(&path);
                let restore = self.restore(&path)?;
                let own = self.only_here(&path, "HEAD")?;
                let head = self.f.blob("HEAD", &path)?;
                let copied = |then: &str| behind_a_copy(&self.f, &path, head.as_deref(), then);
                let is_copied = !copied("").is_empty();
                let back = leave::in_front(&self.f, &path, is_copied, &mut names)?.before(&restore);
                let (restore, staged) = (copied(&back.command), back.left);
                self.report.left_out.push(LeftOut {
                    path,
                    restore,
                    staged,
                    own,
                });
                continue;
            }
            // Bytes that are no text must not hide which line holds them.
            let here_text = fs::read(self.f.top.join(&path)).ok();
            let here_text = here_text.map(|b| String::from_utf8_lossy(&b).into_owned());
            let head_text = self.f.blob("HEAD", &path)?;
            let tip = self.f.blob(&self.up.tracking, &path)?;
            let (was, now) = (head_text.as_deref(), here_text.as_deref());
            if !begins(&lines(was), &lines(now))
                && !self.came_back(&path, was, tip.as_deref(), now)
                && !taken::here(&self.f, &path, head_text.as_deref(), here_text.as_deref())?
            {
                // The log was mended after a line with a bad seal went into a commit: that commit is in the way.
                let tip = self.f.commit_of(&self.up.tracking)?;
                if let Some(base) = self.unsent_from(tip.as_deref())? {
                    self.guard_committed(&base, &path)?;
                }
                return Err(self.log_cut(&path));
            }
            let text = here_text.as_deref().unwrap_or("");
            let all: Vec<&str> = text.lines().collect();
            let old = head_text.is_none()
                && log_at(&self.f, &path).is_some_and(|(_, place)| is_history(place, &all));
            // What a commit holds already was odd before, and it stops nobody.
            let was_odd = self
                .f
                .blob_whole(&format!("HEAD:{path}"))?
                .is_some_and(|text| join::odd_end(&text).is_some());
            if !old && !was_odd {
                // git may write the breaks of another system into the files here, and store plain ones.
                let stored = match text.contains("\r\n") {
                    true => self.stored(&path)?,
                    false => None,
                };
                self.guard_ends(&path, stored.as_deref().unwrap_or(text))?;
            }
            // Before the commit, so that the log can still be mended without touching a commit.
            if let Some(seq) = self.bad_new(&path, head_text.as_deref(), here_text.as_deref()) {
                return Err(from_key(
                    "join.refuse.seal_here",
                    &[("path", &path), ("seq", &seq.to_string())],
                ));
            }
        }
        Ok(())
    }

    /// Whether the log at `path` came back at the remote in its joined form while `base` holds the older one. `there` is the
    /// remote's text and `here` the one on this side. Every line of all three has a good seal, and each is known by its
    /// first one. The remote's holds all of `base` in its order. So does the one here, and all that only it has stands behind
    /// everything that both have: put after the remote's lines, each line still comes after those that it knew.
    pub(super) fn came_back(
        &self,
        path: &str,
        base: Option<&str>,
        there: Option<&str>,
        here: Option<&str>,
    ) -> bool {
        let Some(((p, place), key)) = log_at(&self.f, path).zip(self.f.p.read_key()) else {
            return false;
        };
        let read = |text: Option<&str>| -> Option<Vec<String>> {
            let all = lines(text);
            if all.is_empty()
                || is_history(place, &all)
                || join::bad_seal(&key, place.seal_name(&p).as_deref(), &all, 0).is_some()
            {
                return None;
            }
            let first = |l: &&str| {
                let e: serde_json::Value = serde_json::from_str(l).ok()?;
                let seal = e[events::FIRST_SEAL].as_str().or(e["h"].as_str())?;
                Some(seal.to_string())
            };
            let seals: Vec<String> = all.iter().filter_map(first).collect();
            let each: BTreeSet<&String> = seals.iter().collect();
            (each.len() == all.len()).then_some(seals)
        };
        let (Some(base), Some(there), Some(here)) = (read(base), read(there), read(here)) else {
            return false;
        };
        let in_order = |some: &[String], all: &[String]| {
            let mut rest = all.iter();
            some.iter().all(|seal| rest.any(|one| one == seal))
        };
        let both = here.iter().take_while(|seal| there.contains(seal)).count();
        let (both, own) = here.split_at(both);
        in_order(&base, &there)
            && in_order(&base, &here)
            && in_order(both, &there)
            && !own.iter().any(|seal| there.contains(seal))
    }

    /// The "no" for a log here that no longer begins with what it held.
    pub(super) fn log_cut(&self, path: &str) -> Fail {
        let words = format!("diff HEAD -- {}", shown_dir(path.as_ref()));
        let of = [("path", path), ("command", &self.command(&words))];
        from_key("sync.refuse.log_cut", &of)
    }

    /// The text that a commit would hold of the file at `path`.
    fn stored(&self, path: &str) -> R<Option<String>> {
        let blob = self.f.must(&["hash-object", "-w", "--", path])?;
        self.f.blob_whole(&blob)
    }

    /// The "no" for a log here with a line that does not end with one plain line break.
    pub(super) fn guard_ends(&self, path: &str, text: &str) -> R<()> {
        let Some(line) = join::odd_end(text) else {
            return Ok(());
        };
        Err(from_key(
            "join.refuse.line_end",
            &[("path", path), ("line", &line.to_string())],
        ))
    }

    /// The first line that does not end as it should in the log at `path` of a commit, when the log of `base` had no
    /// such line. The engine would not read what stands after the last line break.
    pub(super) fn odd_since(&self, base: &str, commit: &str, path: &str) -> R<Option<u64>> {
        let odd = |of: &str| -> R<Option<u64>> {
            let text = self
                .f
                .blob_whole(&format!("{of}:{path}"))?
                .unwrap_or_default();
            let all: Vec<&str> = text.lines().collect();
            let old = log_at(&self.f, path).is_some_and(|(_, place)| is_history(place, &all));
            Ok(join::odd_end(&text).filter(|_| !old))
        };
        match odd(commit)? {
            Some(line) if odd(base)?.is_none() => Ok(Some(line)),
            _ => Ok(None),
        }
    }
}
