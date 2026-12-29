//! The "no" of a sync whose state branch tracks nothing. A sync asks each remote whether it has the branch, so that only a
//! branch that a remote lacks is pushed by hand: that first push publishes every commit, and the text says so.

use super::{choose, Ready};
use crate::refusal::{refuse_owned, Fail, R};
use crate::remote::leave::{self, on_it::Sends};
use crate::remote::own::{Kind, Own};
use crate::remote::{remotes, shown_dir, shown_name, waiting, Upstream};
use crate::strings::t;

/// What is known of the branch at one remote.
enum There {
    Has,
    Lacks,
    /// Nothing here says it, and it was not asked.
    Unasked,
    /// It could not be asked, with the reason.
    Away(String),
}

impl Ready<'_> {
    /// The branch here tracks nothing. Where the remote has it and no commit here is ahead of it, a sync has the branch track
    /// it and goes on, and so it does with an empty remote when only the factory's files would go.
    pub(super) fn tracked(&self, may_ask: bool) -> R<Option<Upstream>> {
        let remote = match (&self.choice, remotes(&self.f)?.as_slice()) {
            (Some(choice), _) => choice.remote.clone(),
            (None, [one]) => one.clone(),
            _ => return Ok(None),
        };
        let up = leave::on(remote, &self.branch);
        // An empty remote gets the branch as it is here, and the sync stops over a product file in it.
        if self.choice.as_ref().is_some_and(|c| c.is_empty) {
            return Ok(Some(up));
        }
        if may_ask && !matches!(self.ask(&up)?, There::Has) {
            return Ok(None);
        }
        let local = self.f.commit_of(&format!("refs/heads/{}", self.branch))?;
        let there = self.f.commit_of(&up.tracking)?;
        let (Some(local), Some(there)) = (local, there) else {
            return Ok(None);
        };
        if !self.f.holds(&there, &local)? {
            return Ok(None);
        }
        if may_ask {
            choose::track(&self.f, &self.branch, &up)?;
        }
        Ok(Some(up))
    }

    pub(super) fn no_upstream(&self, may_ask: bool) -> R<Fail> {
        let branch = self.branch.as_str();
        let remotes = self.f.must(&["remote"])?;
        let remotes: Vec<&str> = remotes.lines().collect();
        let mut steps = Vec::new();
        let commits = self.not_at(None)?;
        if remotes.len() > 1 {
            let of = [("branch", branch), ("remotes", &*remotes.join(", "))];
            steps.push(t("leave.which.ask", &of));
        }
        if remotes.is_empty() {
            steps.push(t("sync.no_upstream.no_remote", &[]));
        }
        for remote in &remotes {
            let step = self.step(remote, may_ask)?;
            steps.push(match remotes.len() {
                1 => step,
                _ => t(
                    "sync.no_upstream.when",
                    &[("remote", remote), ("step", &step)],
                ),
            });
        }
        steps.push(t("sync.no_upstream.again", &[]));
        let of = [("branch", branch), ("commits", &commits)];
        let because = t("sync.no_upstream.because", &of);
        let refused = t("sync.no_upstream.refused", &[]);
        let worked = t("sync.no_upstream.worked_when", &[]);
        Ok(refuse_owned(refused, because, steps, worked))
    }

    /// The commits of the branch that a remote lacks as of the last fetch, or that every one lacks, in words.
    fn not_at(&self, remote: Option<&str>) -> R<String> {
        let local = format!("refs/heads/{}", self.branch);
        if self.f.commit_of(&local)?.is_none() {
            return Ok(t("sync.commits.none", &[]));
        }
        let not = match remote {
            Some(remote) => format!("--remotes={remote}/*"),
            None => "--remotes".to_string(),
        };
        let args = ["log", "--format=%h %s", &local, "--not", &not, "--"];
        leave::in_short(&self.f.must(&args)?)
    }

    fn ask(&self, up: &Upstream) -> R<There> {
        let _may = crate::gitx::may_fetch();
        let seen = self.f.git_remote(&["ls-remote", &up.remote, &up.merge])?;
        if !seen.ok {
            return Ok(There::Away(seen.stderr));
        }
        if !waiting::refs(&seen.stdout).contains_key(&up.merge) {
            return Ok(There::Lacks);
        }
        let spec = format!("+{}:{}", up.merge, up.tracking);
        let got = self
            .f
            .git_remote(&["fetch", "--quiet", &up.remote, &spec])?;
        Ok(match got.ok {
            true => There::Has,
            false => There::Away(got.stderr),
        })
    }

    /// What to do when the state belongs on the branch of this remote.
    fn step(&self, remote: &str, may_ask: bool) -> R<String> {
        let (f, branch) = (&self.f, self.branch.as_str());
        let up = leave::on(remote.to_string(), branch);
        let there = match may_ask {
            true => self.ask(&up)?,
            false if f.commit_of(&up.tracking)?.is_some() => There::Has,
            false => There::Unasked,
        };
        let of = [("remote", remote), ("branch", branch)];
        let with = |key: &str, more: &[(&str, &str)]| t(key, &[&of, more].concat());
        Ok(match there {
            // The way of one remote asks the human first, before any push is printed.
            There::Lacks if self.choice.is_none() && remotes(f)?.len() > 1 => {
                let more = [("shown", &*shown_name(remote))];
                with("sync.no_upstream.lacks.several", &more)
            }
            There::Lacks => {
                let (top, to, name) = (shown_dir(&f.top), shown_name(remote), shown_name(branch));
                let of = [("top", &*top), ("remote", &to), ("branch", &name)];
                let command = t("sync.no_upstream.command.push", &of);
                let more = [
                    ("commits", &*self.not_at(Some(remote))?),
                    ("command", &command),
                ];
                with("sync.no_upstream.lacks", &more)
            }
            There::Has => {
                let own = Own::read(f)?;
                let carried = |path: &str| {
                    let kind = own.kind(path);
                    kind.is_some_and(|kind| self.key || kind != Kind::Log)
                };
                let sends = Sends {
                    branch,
                    up: &up,
                    carried: &carried,
                };
                let way = sends.without(f, &[])?;
                let left = match way.left.is_empty() {
                    true => String::new(),
                    false => format!(" {}", way.left),
                };
                let more = [("command", &*way.command), ("left", &left)];
                with("sync.no_upstream.has", &more)
            }
            There::Unasked => with("sync.no_upstream.unasked", &[]),
            There::Away(why) => with("sync.no_upstream.away", &[("why", &why)]),
        })
    }
}
