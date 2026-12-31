//! The waiting branches: those that a sync takes in, and this machine's own.

use super::report::{Kept, Waits};
use super::sides::begins;
use super::solved::conflicts_of;
use super::{Onto, Run, MOVE_MS};
use crate::gitx::{self, Out};
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::waiting::Branch;
use crate::remote::{apart, shown_name, taken, waiting};
use crate::rulefiles::carry;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// How many branches a host may refuse alone in one sync before the rest waits for the next.
const REFUSED_ALONE: usize = 3;

/// After how long a branch that was refused alone is tried alone again.
const ALONE_AGAIN_SECS: u64 = 24 * 60 * 60;

/// How much time the end of a turn needs for one more push, in milliseconds.
const ALONE_MS: u64 = 5_000;

/// The waiting branches that the remote did not let go alone, each with its commit and when that was, in the state folder.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Alone(BTreeMap<String, u64>);

impl Alone {
    fn file(p: &Project) -> PathBuf {
        p.state_dir().join("waiting-kept.json")
    }

    fn read(p: &Project) -> Alone {
        let text = fs::read_to_string(Alone::file(p)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write(&self, p: &Project) -> R<()> {
        fs::create_dir_all(p.state_dir())?;
        util::atomic_write(&Alone::file(p), serde_json::to_string(self)?.as_bytes())?;
        Ok(())
    }
}

impl Run<'_, '_> {
    /// Put the commits of the waiting branches on top of the commits here, the oldest branch first. One that does not go
    /// is left as it is and named: what waits never stands in the way of what this machine sends. One that the remote's
    /// state branch at `tip` has in it already is passed over. Gives the commit they end on and the branches taken.
    pub(super) fn take_waiting(&mut self, tip: &str, head: &str) -> R<(String, Vec<Branch>)> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let (mut aim, mut taken) = (head.to_string(), Vec::new());
        self.report.skipped.clear();
        for branch in waiting::still(&self.f, &self.up, tip)? {
            // What this machine sent there itself is in its own commits.
            if branch.name == own && self.is_ours(&branch.commit)? {
                continue;
            }
            // One that an earlier sync took here and could not send.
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
            return Err(apart::refused(&self.f, &self.up)?);
        }
        let base = meet.stdout;
        // Its new lines are lines from elsewhere: a log may only have grown, and each line has to carry a good seal.
        self.guard_fetched(&base, &base, &branch.commit)?;
        self.guard_product_waiting(&base, &branch.commit, tip)?;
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
        Ok(waiting::taken_at(&self.f, head)?
            .iter()
            .any(|c| c == commit))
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

    /// Delete the waiting branches whose commits are on the state branch now, which stands at `landed`, each only while it
    /// still stands at the commit that was taken. One that was in the state branch at `tip` already goes too, and when the
    /// remote does not let it go, nothing is said: the sync that took it in did.
    pub(super) fn delete_waiting(
        &mut self,
        taken: Vec<Branch>,
        tip: Option<&str>,
        landed: &str,
    ) -> R<()> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let all = waiting::known(&self.f, &self.up)?;
        let still = match tip {
            Some(tip) if self.key && !self.ask.waiting => waiting::still(&self.f, &self.up, tip)?,
            _ => all.clone(),
        };
        let (mut go, mut ours) = (Vec::new(), None);
        for branch in all {
            let is_ours = branch.name == own && self.is_ours(&branch.commit)?;
            if is_ours {
                ours = Some(branch.clone());
            }
            if is_ours || taken.contains(&branch) || !still.contains(&branch) {
                go.push(branch);
            }
        }
        let kept = self.deleted(&go)?;
        for (branch, kept) in go.into_iter().zip(kept) {
            if taken.contains(&branch) {
                self.report.taken.push((branch.name, kept));
            } else if ours.as_ref() == Some(&branch) {
                if kept == Some(Kept::Refused) {
                    self.empty_own(&branch, landed)?;
                }
            } else if kept.is_none() {
                self.report.cleared.push(branch.name);
            }
        }
        Ok(())
    }

    /// Delete waiting branches with one push, however many a host keeps, and say why each that still stands does. Git's own
    /// words for that differ with the host, so the remote is asked where they stand. A host may turn the whole push down
    /// over one of them, and then each goes alone.
    fn deleted(&self, go: &[Branch]) -> R<Vec<Option<Kept>>> {
        if go.is_empty() {
            return Ok(Vec::new());
        }
        let seen = match self.push_deletes(go)?.ok {
            true => None,
            false => Some(self.listing()?),
        };
        let mut out = Vec::new();
        for branch in go {
            out.push(match &seen {
                None => None,
                Some(seen) if !seen.ok => Some(Kept::Refused),
                // One that is not there went, by this push or by another machine.
                Some(seen) => waiting::refs(&seen.stdout)
                    .get(&branch.on_remote())
                    .map(|there| match *there == branch.commit {
                        true => Kept::Refused,
                        false => Kept::Moved,
                    }),
            });
        }
        if seen.is_some_and(|seen| seen.ok) {
            self.delete_alone(go, &mut out);
        }
        for (branch, kept) in go.iter().zip(&out) {
            if kept.is_none() {
                let tracking = waiting::tracking(&self.up, &branch.name);
                self.f.git(&["update-ref", "-d", &tracking])?;
            }
        }
        Ok(out)
    }

    /// One push that deletes these branches, each only while it stands at its commit.
    fn push_deletes(&self, go: &[Branch]) -> R<Out> {
        let names: Vec<String> = go.iter().map(Branch::on_remote).collect();
        let mut args = vec!["push".to_string(), "--quiet".into(), "--no-verify".into()];
        for (name, branch) in names.iter().zip(go) {
            args.push(format!("--force-with-lease={name}:{}", branch.commit));
        }
        args.push(self.up.remote.clone());
        args.extend(names.iter().map(|name| format!(":{name}")));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.f.git_remote(&args)
    }

    /// Nothing went with one push, so each branch that stands is tried by itself. A host that lets none go is not asked
    /// again and again: a few refusals end it for this sync, and a branch that was refused alone is left to the one push
    /// for a day. No trouble here is one of the sync, whose commits are on the state branch already.
    fn delete_alone(&self, go: &[Branch], out: &mut [Option<Kept>]) {
        let refused = |kept: &Option<Kept>| *kept == Some(Kept::Refused);
        // Where some went, the host looked at each by itself.
        if go.len() < 2 || out.iter().any(Option::is_none) {
            return;
        }
        let now = util::now_secs();
        let before = Alone::read(self.f.p);
        let mut noted = Alone::default();
        let mut left = REFUSED_ALONE;
        for (branch, kept) in go.iter().zip(out).filter(|(_, kept)| refused(kept)) {
            let name = format!("{} {}", branch.name, branch.commit);
            let last = before.0.get(&name).copied();
            if let Some(at) = last.filter(|at| now.saturating_sub(*at) < ALONE_AGAIN_SECS) {
                noted.0.insert(name, at);
                continue;
            }
            if left == 0 || gitx::time_for(ALONE_MS).is_err() {
                continue;
            }
            match self.push_deletes(std::slice::from_ref(branch)) {
                Ok(done) if done.ok => *kept = None,
                Ok(_) => {
                    noted.0.insert(name, now);
                    left -= 1;
                }
                Err(_) => left = 0,
            }
        }
        if noted != before {
            let _ = noted.write(self.f.p);
        }
    }

    /// Move this machine's own waiting branch, which it may not delete, to `landed`, where the state branch stands. A
    /// rebase gave them other hashes, and at the old ones it would look to every machine as if something still waits.
    /// When the remote does not take that either, the next sync with the key takes the branch in.
    fn empty_own(&self, branch: &Branch, landed: &str) -> R<()> {
        if self.f.holds(landed, &branch.commit)? {
            return Ok(());
        }
        let name = branch.on_remote();
        let lease = format!("--force-with-lease={name}:{}", branch.commit);
        let spec = format!("{landed}:{name}");
        let moved = self.f.git_remote(&[
            "push",
            "--quiet",
            "--no-verify",
            "--no-follow-tags",
            "--no-signed",
            &lease,
            &self.up.remote,
            &spec,
        ])?;
        if moved.ok {
            let tracking = waiting::tracking(&self.up, &branch.name);
            self.f.must(&["update-ref", &tracking, landed])?;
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
