//! The waiting branches: those that a sync takes in, and this machine's own.

use super::report::Waits;
use super::sides::begins;
use super::solved::conflicts_of;
use super::{Onto, Run, MOVE_MS};
use crate::gitx;
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::waiting::Branch;
use crate::remote::{shown_name, taken, waiting};
use crate::rulefiles::carry;
use crate::strings::t;

impl Run<'_, '_> {
    /// Put the commits of the waiting branches on top of the commits here, the oldest branch first. One that does not go
    /// is left as it is and named: what waits never stands in the way of what this machine sends. Gives the commit they
    /// end on and the branches taken.
    pub(super) fn take_waiting(&mut self, tip: &str) -> R<(String, Vec<Branch>)> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let (mut aim, mut taken) = (tip.to_string(), Vec::new());
        self.report.skipped.clear();
        for branch in waiting::known(&self.f, &self.up)? {
            // What this machine sent there itself is in its own commits.
            if branch.name == own && self.is_ours(&branch.commit)? {
                continue;
            }
            // One that an earlier sync took and did not delete.
            if self.is_in(&branch.commit, &aim)? {
                taken.push(branch);
                continue;
            }
            match self.take_one(&branch, &aim) {
                Ok(on) => {
                    aim = on;
                    taken.push(branch);
                }
                Err(Fail::Refused(no)) => {
                    let files = conflicts_of(&no);
                    let why = match files.is_empty() {
                        true => no.because,
                        false => t("join.skipped.conflict", &[("files", &files.join(", "))]),
                    };
                    self.report.skipped.push((branch.name, why));
                }
                Err(broken) => return Err(broken),
            }
        }
        Ok((aim, taken))
    }

    fn take_one(&mut self, branch: &Branch, tip: &str) -> R<String> {
        gitx::time_for(MOVE_MS)?;
        let meet = self.f.git(&["merge-base", &branch.commit, tip])?;
        if !meet.ok {
            return Err(from_key("sync.refuse.unrelated", &[]));
        }
        let base = meet.stdout;
        // Its new lines are lines from elsewhere: a log may only have grown, and each line has to carry a good seal.
        self.guard_fetched(&base, &base, &branch.commit)?;
        let paths = self.between(&base, &branch.commit)?;
        let stay = carry::not_taken_back(&self.f, &branch.commit, &paths)?;
        if !stay.is_empty() {
            let files = stay.join(", ");
            return Err(from_key("join.refuse.rule_file", &[("files", &files)]));
        }
        self.guard_taken_waiting(&base, branch, tip, &paths)?;
        let Onto { aim, logs, .. } = self.rebased(&base, &branch.commit, tip, Some(branch))?;
        self.told_of(&logs);
        Ok(aim)
    }

    /// The "no" for a waiting branch with a log that the human took, when the log on `tip` has lines that they did not know
    /// of then.
    fn guard_taken_waiting(
        &self,
        base: &str,
        branch: &Branch,
        tip: &str,
        paths: &[String],
    ) -> R<()> {
        for path in paths {
            if self.own.kind(path) != Some(Kind::Log) {
                continue;
            }
            let of = |commit: &str| self.f.blob(commit, path);
            let (was, there, waits) = (of(base)?, of(tip)?, of(&branch.commit)?);
            let (tip_lines, wait_lines) = (lines(there.as_deref()), lines(waits.as_deref()));
            if !begins(&tip_lines, &wait_lines)
                && !begins(&wait_lines, &tip_lines)
                && taken::since(&self.f, path, was.as_deref(), waits.as_deref())?
                && !taken::since(&self.f, path, there.as_deref(), waits.as_deref())?
            {
                let commit = &branch.commit;
                let diff = self.command(&format!("diff HEAD {commit}"));
                let restore = self.command(&format!("restore --source={commit} -- <file>"));
                let words = format!(
                    "push {} --delete {}",
                    shown_name(&self.up.remote),
                    shown_name(&branch.name)
                );
                return Err(from_key(
                    "join.refuse.taken_waits",
                    &[
                        ("path", path),
                        ("diff", &diff),
                        ("restore", &restore),
                        ("delete", &self.command(&words)),
                    ],
                ));
            }
        }
        Ok(())
    }

    /// Whether the commits up to `head` took in the commit of a waiting branch.
    pub(super) fn is_in(&self, commit: &str, head: &str) -> R<bool> {
        Ok(self.taken_at(head)?.iter().any(|c| c == commit))
    }

    /// Whether a commit is one this machine had before the sync moved its commits.
    fn is_ours(&self, commit: &str) -> R<bool> {
        for head in &self.heads {
            if self
                .f
                .git(&["merge-base", "--is-ancestor", commit, head])?
                .ok
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Delete the waiting branches whose commits are on the state branch now, each only while it still stands at the
    /// commit that was taken.
    pub(super) fn delete_waiting(&mut self, taken: Vec<Branch>) -> R<()> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let mut gone = taken.clone();
        for branch in waiting::known(&self.f, &self.up)? {
            if branch.name == own && !gone.contains(&branch) && self.is_ours(&branch.commit)? {
                gone.push(branch);
            }
        }
        for branch in gone {
            let name = branch.on_remote();
            let lease = format!("--force-with-lease={name}:{}", branch.commit);
            let spec = format!(":{name}");
            let done = self.f.git_remote(&[
                "push",
                "--quiet",
                "--no-verify",
                &lease,
                &self.up.remote,
                &spec,
            ])?;
            if done.ok {
                let tracking = waiting::tracking(&self.up, &branch.name);
                self.f.git(&["update-ref", "-d", &tracking])?;
            }
            if taken.contains(&branch) {
                let why = (!done.ok).then_some(done.stderr);
                self.report.taken.push((branch.name, why));
            }
        }
        Ok(())
    }

    /// Push the commits up to `head` to this machine's own waiting branch. `why` is git's reason when the state branch did not
    /// take them.
    pub(super) fn push_waiting(&mut self, head: &str, why: Option<String>) -> R<()> {
        let branch = waiting::own_name(self.f.p, &self.up)?;
        let (replaced, was) = self.replaced_by(head, &branch)?;
        let spec = format!("+{head}:refs/heads/{branch}");
        let pushed = self.f.git_remote(&[
            "push",
            "--quiet",
            "--no-verify",
            "--no-follow-tags",
            "--no-signed",
            &self.up.remote,
            &spec,
        ])?;
        if !pushed.ok {
            let mut values = vec![
                ("remote", self.up.remote.as_str()),
                ("branch", &branch),
                ("also", &pushed.stderr),
            ];
            return Err(match &why {
                Some(why) => {
                    values.push(("why", why));
                    from_key("join.refuse.nowhere", &values)
                }
                None => from_key("join.refuse.only_waiting", &values),
            });
        }
        let tracking = waiting::tracking(&self.up, &branch);
        self.f.must(&["update-ref", &tracking, head])?;
        self.report.waits = Some(Waits {
            replaced,
            was,
            branch,
            why,
        });
        Ok(())
    }
}
