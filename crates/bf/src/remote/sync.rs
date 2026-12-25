//! `bf sync`: commit the factory's own files on the state branch, fetch, put the local commits on top of
//! the remote's, push. It stops at the first step that cannot be done, with a "no" to its own act. It never
//! makes a merge commit, never uses the stash and never resolves a conflict in a text file. A log only
//! grows, and a machine without the project's key commits none. A log with new lines on both sides is joined
//! ([`super::join`]). With the key a sync also takes in the waiting branches it finds, and where the remote takes no
//! push to the state branch, the commits go to this machine's own ([`super::waiting`]).

use super::compare::{config_ignored, ignored};
use super::own::{Kind, Own};
use super::{
    any_remote, join, notice, sessions, shown_dir, shown_name, waiting, Factory, Upstream,
};
use crate::gitx::{How, Out};
use crate::lock::guards;
use crate::lock::guards::{Held, SyncHold};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::rulefiles::carry;
use crate::statecache::Cx;
use crate::store::layout;
use crate::strings::t;
use crate::{events, gitx};
use state_branch::{branch_to_carry, name_state_branch, not_on_a_remote, record_branch};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) mod beside;
mod commit;
mod guard;
mod moved;
mod rebase;
mod report;
mod sides;
mod solved;
mod state_branch;
mod waiting_branches;

pub use report::{Ask, Joined, LeftOut, Report, Waits};

/// How often a push refused because the remote moved is tried again.
const RETRIES: u32 = 1;

/// The working copy a sync rebases in, below git's own folder.
const REBASE_COPY: &str = "bf-sync";

/// A "no" whose steps hold a list, which the strings cannot hold.
fn refuse_listing(stem: &str, values: &[(&str, &str)], list: &[String]) -> Fail {
    let part = |p: &str| t(&format!("{stem}.{p}"), values);
    let mut steps: Vec<String> = list.to_vec();
    steps.push(part("step"));
    refuse_owned(part("refused"), part("because"), steps, part("worked_when"))
}

/// The logs that a join wrote anew, by their path in the repository.
type Rewritten = BTreeMap<String, join::Log>;

/// Local commits put on top of others, as a commit that nothing points at yet.
struct Onto {
    aim: String,
    logs: Rewritten,
    solved: BTreeSet<String>,
}

struct Run<'a, 'c> {
    f: Factory<'a>,
    /// The lock of this sync.
    one: Option<Held<'c, SyncHold>>,
    own: Own,
    key: bool,
    up: Upstream,
    report: Report,
    ask: Ask,
    /// The commits that were the head here since the sync began: what they hold is this machine's own.
    heads: Vec<String>,
}

impl Run<'_, '_> {
    /// The remote's branch as it is now: fetched, or `None` when the remote holds no such branch. The waiting
    /// branches come along.
    fn fetch(&self) -> R<Option<String>> {
        let refuse = |why: &str| {
            from_key(
                "sync.refuse.fetch",
                &[("remote", &self.up.remote), ("why", why)],
            )
        };
        let seen = self.listing()?;
        if !seen.ok {
            return Err(refuse(&seen.stderr));
        }
        let refs = waiting::refs(&seen.stdout);
        let Some(_) = refs.get(&self.up.merge) else {
            return Ok(None);
        };
        let spec = format!("+{}:{}", self.up.merge, self.up.tracking);
        let mut args = vec!["fetch", "--quiet", &self.up.remote, &spec];
        let waiting = waiting::refspec(&self.up);
        let any = refs.len() > 1 || !waiting::known(&self.f, &self.up)?.is_empty();
        if any {
            args.insert(2, "--prune");
            args.push(&waiting);
        }
        let got = self.f.git_remote(&args)?;
        if !got.ok {
            return Err(refuse(&got.stderr));
        }
        self.f.commit_of(&self.up.tracking)
    }

    /// The files two commits differ in.
    fn between(&self, a: &str, b: &str) -> R<Vec<String>> {
        self.f
            .list(&["diff", "--name-only", "-z", "--no-renames", a, b])
    }

    /// Count what changed from `a` to `b` by kind: a file once, a log by the lines it gained.
    fn count(&self, a: &str, b: &str) -> R<BTreeMap<Kind, usize>> {
        let mut out = BTreeMap::new();
        let rows = self
            .f
            .list(&["diff", "--numstat", "-z", "--no-renames", a, b])?;
        for row in rows {
            let mut cols = row.splitn(3, '\t');
            let (Some(added), _, Some(path)) = (cols.next(), cols.next(), cols.next()) else {
                continue;
            };
            let kind = self.own.kind(path).unwrap_or(Kind::Other);
            let n = match kind {
                Kind::Log => added.parse().unwrap_or(0),
                _ => 1,
            };
            if n > 0 {
                *out.entry(kind).or_insert(0) += n;
            }
        }
        Ok(out)
    }

    /// Note the first push to a remote, and what went.
    fn pushed(&mut self, went: BTreeMap<Kind, usize>, url: &str) -> R<()> {
        self.report.went = went;
        if !notice::pushed_before(self.f.p, url) {
            notice::remember_push(self.f.p, url)?;
        }
        Ok(())
    }

    /// A rule change that came without a verdict waits as a proposal. The accepted text goes back and travels with
    /// this sync.
    /// So does one that was accepted here on words which the human took back later on another machine; `before` are the
    /// files that held their accepted text.
    fn judge_what_came(&mut self, before: &BTreeMap<String, String>) -> R<()> {
        let mut came = carry::expected(self.f.p);
        if self.key {
            for path in carry::closed_since(self.f.p, before)? {
                if !came.contains(&path) {
                    came.push(path);
                }
            }
        }
        if came.is_empty() {
            return Ok(());
        }
        carry::expect(self.f.p, &came)?;
        let back = carry::brought(self.f.p, &came)?;
        if !back.is_empty() {
            for (path, is_closed) in back {
                match is_closed {
                    true => self.report.rules_closed.push(path),
                    false => self.report.rules_back.push(path),
                }
            }
            self.commit_first()?;
        }
        carry::expect(self.f.p, &[])
    }

    /// Take in what the remote has, and with the key the waiting branches too. Those that came in: they can go once the
    /// commits here are pushed.
    fn take_in(&mut self, tip: &str) -> R<Vec<waiting::Branch>> {
        let mut taken = Vec::new();
        if !self.key {
            let known = waiting::known(&self.f, &self.up)?;
            self.report.known = known.into_iter().map(|b| b.name).collect();
        }
        let before = match self.key {
            true => carry::standing(self.f.p)?,
            false => BTreeMap::new(),
        };
        self.bring_in(tip)?;
        if self.key && !self.ask.waiting {
            let head = self.f.must(&["rev-parse", "HEAD"])?;
            let joined = self.report.joined.clone();
            let (aim, branches) = self.take_waiting(&head)?;
            match self.bring_in(&aim) {
                Ok(()) => taken = branches,
                // What waits does not hold up the commits of this machine.
                Err(Fail::Refused(no)) => {
                    self.report.joined = joined;
                    for b in branches {
                        self.report.skipped.push((b.name, no.because.clone()));
                    }
                }
                Err(broken) => return Err(broken),
            }
        }
        self.judge_what_came(&before)?;
        Ok(taken)
    }

    /// Hold every log that is about to go to the remote against what is there.
    fn guard_pushed(&self, from: &str) -> R<()> {
        if !self.key {
            return Ok(());
        }
        for path in self.between(from, "HEAD")? {
            if self.own.kind(&path) == Some(Kind::Log) {
                self.guard_between(from, &path)?;
            }
        }
        Ok(())
    }

    /// Push, and once more after a fetch when the remote moved in between.
    fn exchange(&mut self, say: &mut dyn FnMut(&[String])) -> R<()> {
        let empty = self.empty()?;
        let url = notice::push_url(&self.f, &self.up.remote)?;
        let ours = t("sync.commit.message", &[]);
        let mut tries = 0;
        loop {
            let tip = self.fetch()?;
            self.heads.extend(self.f.commit_of("HEAD")?);
            // Before anything comes in: the way back would take what came back too.
            if self.key && self.f.commit_of("HEAD")?.is_some() {
                if let Some(base) = self.unsent_from(tip.as_deref())? {
                    self.guard_new(&base)?;
                }
            }
            let taken = match &tip {
                Some(tip) => self.take_in(tip)?,
                None => Vec::new(),
            };
            if self.f.commit_of("HEAD")?.is_none() {
                return Ok(());
            }
            let range = match &tip {
                Some(tip) => format!("{tip}..HEAD"),
                None => "HEAD".to_string(),
            };
            let ahead = self.f.must(&["log", "--format=%h %s", &range])?;
            if ahead.is_empty() {
                return self.delete_waiting(taken);
            }
            carry::check_push(&self.f, tip.as_deref())?;
            self.guard_pushed(tip.as_deref().unwrap_or(&empty))?;
            let others: Vec<String> = ahead
                .lines()
                .filter(|l| l.split_once(' ').map_or("", |x| x.1) != ours)
                .map(str::to_string)
                .collect();
            if !others.is_empty() {
                say(&others);
            }
            let went = self.count(tip.as_deref().unwrap_or(&empty), "HEAD")?;
            self.report.first_push = !notice::told_before(&self.f, &self.up, &url)?;
            if self.ask.waiting {
                let head = self.f.must(&["rev-parse", "HEAD"])?;
                if !waiting::holds(&self.f, &self.up, &head)? {
                    self.push_waiting(&head, None)?;
                    self.pushed(went, &url)?;
                }
                return Ok(());
            }
            let spec = format!("HEAD:{}", self.up.merge);
            let pushed = self.f.git_remote(&[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--no-signed",
                &self.up.remote,
                &spec,
            ])?;
            if pushed.ok {
                self.pushed(went, &url)?;
                return self.delete_waiting(taken);
            }
            let refused: Vec<&str> = pushed
                .stdout
                .lines()
                .filter(|l| l.starts_with('!'))
                .collect();
            // Asked of the remote, not read from git's words, which differ with who saw the move first.
            let seen = self.listing()?;
            let there = waiting::refs(&seen.stdout).remove(&self.up.merge);
            let moved = seen.ok && there != tip;
            if !moved || tries >= RETRIES {
                let why = format!("{}\n{}", refused.join("\n"), pushed.stderr);
                // The remote answers and still stands where it stood: it is this push that it does not take.
                if seen.ok && !moved {
                    let head = self.f.must(&["rev-parse", "HEAD"])?;
                    self.push_waiting(&head, Some(why.trim().to_string()))?;
                    return self.pushed(went, &url);
                }
                return Err(from_key(
                    "sync.refuse.push",
                    &[("remote", &self.up.remote), ("why", why.trim())],
                ));
            }
            tries += 1;
        }
    }
}

/// How often the files are tried to be moved while sessions commit here.
const MOVED_TRIES: u32 = 3;

/// How much time the end of a turn needs for moving the files, in milliseconds.
const MOVE_MS: u64 = 10_000;

/// A git call in the working copy of the rebase.
fn git_in(copy: &Path, args: &[&str]) -> R<Out> {
    let how = How {
        writes_factory: true,
        ..How::default()
    };
    gitx::run_how(copy, args, how)
}

fn must_in(copy: &Path, args: &[&str]) -> R<String> {
    let o = git_in(copy, args)?;
    match o.ok {
        true => Ok(o.stdout),
        false => Err(from_key("sync.refuse.blocked", &[("why", &o.stderr)])),
    }
}

/// The files a rebase stopped at.
fn conflicts_in(copy: &Path) -> R<Vec<String>> {
    Ok(
        git_in(copy, &["diff", "--name-only", "-z", "--diff-filter=U"])?
            .stdout
            .split('\0')
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

fn under_way(f: &Factory, marks: &[&str]) -> R<bool> {
    for mark in marks {
        let path = f.must(&["rev-parse", "--git-path", mark])?;
        if f.top.join(path).exists() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A merge, a rebase or a pick left unfinished: no commit and no rebase can be made over it.
fn unfinished(f: &Factory) -> R<bool> {
    Ok(!f.must(&["ls-files", "--unmerged"])?.is_empty()
        || under_way(
            f,
            &[
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
            ],
        )?)
}

/// Carry the factory's state. `say` is told the subjects of the commits that are not the sync's own and
/// that are about to be pushed.
pub fn run(cx: &mut Cx, say: &mut dyn FnMut(&[String])) -> R<Report> {
    run_to(cx, Ask::default(), say)
}

/// The "no" of a sync that took the unfinished end of a log away before: it says that too.
fn told_with(e: Fail, unfinished: &[String]) -> Fail {
    let kept = crate::project::kept::to_say();
    if unfinished.is_empty() && kept.is_empty() {
        return e;
    }
    let logs = unfinished.join(", ");
    let taken = (!logs.is_empty()).then(|| t("join.unfinished", &[("logs", &logs)]));
    let line: Vec<String> = taken.into_iter().chain(kept).collect();
    let line = line.join("\n");
    match e {
        Fail::Refused(mut no) => {
            no.because = [no.because, line].join("\n");
            Fail::Refused(no)
        }
        Fail::Error(what) => Fail::Error([what, line].join("\n")),
    }
}

/// The same, as it is asked for.
pub fn run_to(cx: &mut Cx, ask: Ask, say: &mut dyn FnMut(&[String])) -> R<Report> {
    let p = cx.project().clone();
    let what = t("sync.lock.what", &[]);
    let one = guards::sync(cx, &what)?;
    let Some(f) = Factory::open(&p)? else {
        let dir = p.root.display().to_string();
        return Err(from_key("sync.refuse.no_repo", &[("dir", &dir)]));
    };
    if unfinished(&f)? {
        let dir = shown_dir(&f.top);
        return Err(from_key("sync.refuse.unfinished", &[("dir", &dir)]));
    }
    let key = crate::reader::holds_key(&p) || crate::upkeep::rebuild::waits_for_a_sync();
    let (branch, naming, beside) = branch_to_carry(&f, key)?;
    if config_ignored(&f)? {
        let (top, file) = (shown_dir(&f.top), shown_dir(&layout::config_file(&p.root)));
        let command = format!("git -C {top} check-ignore -v {file}");
        return Err(from_key("sync.refuse.ignored", &[("command", &command)]));
    }
    // The name of the state branch counts for the rule files from now on: at once when the configuration names this
    // branch, also where no remote is, and else when the sync went through.
    if !naming {
        crate::rulefiles::watch::keep_branch(&p, Some(&branch));
    }
    let up = match beside {
        Some(_) => beside::upstream(&f, &branch)?,
        None => f.upstream(&branch)?,
    };
    let Some(up) = up else {
        let dir = shown_dir(&f.top);
        let remote = any_remote(&f)?.unwrap_or_else(|| "<remote>".to_string());
        let (to, name) = (shown_name(&remote), shown_name(&branch));
        let command = format!("git -C {dir} push -u {to} {name}");
        let commits = not_on_a_remote(&f, &branch)?;
        // Without a state branch the next sync takes the branch that is checked out for it.
        let key = match naming {
            true => "sync.refuse.no_upstream_unnamed",
            false => "sync.refuse.no_upstream",
        };
        let of = [
            ("branch", branch.as_str()),
            ("command", &command),
            ("commits", &commits),
        ];
        return Err(from_key(key, &of));
    };
    if naming {
        name_state_branch(&p, &branch)?;
    }
    record_branch(&p, &branch)?;
    let own = Own::read(&f)?;
    let report = Report {
        remote: up.remote.clone(),
        branch,
        named: naming,
        beside: beside.as_ref().map(|b| b.now.clone()),
        ..Report::default()
    };
    let mut run = Run {
        key,
        own,
        up,
        report,
        f,
        one: Some(one),
        ask,
        heads: Vec::new(),
    };
    // What a killed sync left behind stands in the way of the fetch too.
    run.drop_copy(&run.copy_place()?);
    run.report.ignored = ignored(&run.f, &run.own)?;
    let before = sessions::standing(run.f.p);
    if beside.is_none() {
        if let Err(e) = run.commit_first() {
            return Err(told_with(e, &run.report.unfinished));
        }
    }
    let exchanged = {
        let _may = crate::gitx::may_fetch();
        match &beside {
            Some(beside) => run.carry_beside(beside),
            None => run.exchange(say),
        }
    };
    // Also after a "no": what came is in the logs. What cannot be taken in now is by the next command.
    let _ = crate::upkeep::rebuild::run(run.f.p);
    let _ = events::takein::run(run.f.p);
    exchanged.map_err(|e| told_with(e, &run.report.unfinished))?;
    sessions::settle(run.f.p, &before, &run.report.joined);
    crate::rulefiles::watch::keep_branch(&p, Some(&run.report.branch));
    let mut report = run.report;
    report.kept = crate::project::kept::to_say();
    if report.beside.is_none() {
        report.commit = run.f.must(&["rev-parse", "--short", "HEAD"])?;
    }
    Ok(report)
}
