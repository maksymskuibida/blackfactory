//! The files that both sides changed and that the human took as they stand here.

use super::Run;
use crate::refusal::R;
use crate::remote::{copy_first, shown_dir};
use crate::rulefiles::carry;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// What the last "no" for a conflict listed, kept in the state folder: the remote's commit and the files.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Listed {
    pub(super) tip: String,
    pub(super) files: Vec<String>,
}

impl Listed {
    fn file(p: &Project) -> PathBuf {
        p.state_dir().join("sync-conflict.json")
    }

    fn read(p: &Project) -> Option<Listed> {
        serde_json::from_str(&fs::read_to_string(Listed::file(p)).ok()?).ok()
    }

    pub(super) fn write(&self, p: &Project) -> R<()> {
        fs::create_dir_all(p.state_dir())?;
        util::atomic_write(&Listed::file(p), serde_json::to_string(self)?.as_bytes())?;
        Ok(())
    }
}

/// The files that the "no" for a conflict lists before its first step, the one that names the command to go on with.
pub(super) fn conflicts_of(no: &crate::refusal::Refusal) -> Vec<String> {
    let of_conflict = no.because == t("sync.refuse.conflict.because", &[]);
    let is_step = |line: &String| line.contains("`bf sync --solved ");
    let files = no.do_this.iter().position(is_step).unwrap_or(0);
    match of_conflict {
        true => no.do_this[..files].to_vec(),
        false => Vec::new(),
    }
}

impl Run<'_, '_> {
    /// The files of the last "no" that were solved for the remote's own text. A rule file among them may be accepted
    /// only by the lines that this sync brings, and the remote holds its text already. The check before the push looks
    /// at it again.
    pub(super) fn solved_for_theirs(&self) -> R<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        let (Some(of), Some(named)) = (&self.ask.solved, Listed::read(self.f.p)) else {
            return Ok(out);
        };
        for path in named.files.into_iter().filter(|_| named.tip == *of) {
            // A text that the remote has replaced since is not its own any more.
            let there = self.f.blob(of, &path)?;
            if self.f.blob(&self.up.tracking, &path)? != there {
                continue;
            }
            let is_theirs = match self.f.top.join(&path).symlink_metadata() {
                Ok(m) => m.is_file() && carry::holds_the_same(&self.f, of, &path)?,
                // The remote removed the file, and so did whoever solved it here.
                Err(_) => there.is_none(),
            };
            if is_theirs {
                out.insert(path);
            }
        }
        Ok(out)
    }

    /// The "no" for a rule file that was solved here with a text that nobody accepted: neither that text nor the older
    /// one of the last commit may take the place of the remote's.
    pub(super) fn guard_solved(&self) -> R<()> {
        let (Some(of), Some(named)) = (&self.ask.solved, Listed::read(self.f.p)) else {
            return Ok(());
        };
        let held = &self.report.rules_held;
        let mut files = Vec::new();
        for path in named.files {
            // The last commit holds the solved section, and beside it the text that the remote has too.
            if named.tip == *of
                && held.contains(&path)
                && !carry::differs_in_the_section_alone(&self.f, "HEAD", of, &path)?
            {
                files.push(path);
            }
        }
        if files.is_empty() {
            return Ok(());
        }
        let mut steps: Vec<String> = files
            .iter()
            .map(|path| t("rulefiles.push.ask", &[("path", &shown_dir(path.as_ref()))]))
            .collect();
        let command = self.command(&format!("show {of}:"));
        let (mut texts, mut keeps, mut gone) = (false, Vec::new(), Vec::new());
        for path in &files {
            let file = self.f.top.join(path);
            // A file that was taken away here leaves nothing to keep.
            let keep = match file.is_file() {
                true => Some(copy_first(&self.f, path)?.0),
                false => None,
            };
            match (self.f.blob(of, path)?, keep) {
                (Some(_), keep) => {
                    texts = true;
                    keeps.extend(keep);
                }
                (None, Some(keep)) => gone.push((keep, shown_dir(&file))),
                (None, None) => {}
            }
        }
        if texts {
            steps.push(t(
                "join.refuse.solved_held.theirs",
                &[("command", &command)],
            ));
        }
        if !keeps.is_empty() {
            let keep = keeps.join(" && ");
            steps.push(t("join.refuse.solved_held.keep", &[("keep", &keep)]));
        }
        for (keep, file) in &gone {
            let of = [("file", file.as_str()), ("keep", keep)];
            steps.push(t("join.refuse.solved_held.gone", &of));
        }
        steps.push(t("join.refuse.solved_held.again", &[("tip", of)]));
        Err(crate::refusal::refuse_owned(
            t("join.refuse.solved_held.refused", &[]),
            t(
                "join.refuse.solved_held.because",
                &[("files", &files.join(", "))],
            ),
            steps,
            t("join.refuse.solved_held.worked_when", &[]),
        ))
    }

    /// The files that were solved here: the ones the last "no" listed, when the sync is asked for with the commit it
    /// named and the remote's text of the file is still the one of that commit.
    pub(super) fn solved_for(&self, tip: &str) -> R<BTreeSet<String>> {
        let named = Listed::read(self.f.p);
        let (Some(of), Some(named)) = (&self.ask.solved, named) else {
            return Ok(BTreeSet::new());
        };
        let known = self.f.git(&["merge-base", "--is-ancestor", of, tip])?.ok;
        let mut out = BTreeSet::new();
        for path in named.files {
            if known && named.tip == *of && self.f.blob(of, &path)? == self.f.blob(tip, &path)? {
                out.insert(path);
            }
        }
        Ok(out)
    }
}
