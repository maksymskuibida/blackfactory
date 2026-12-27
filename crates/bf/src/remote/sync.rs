//! `bf sync`: commit the factory's own files on the state branch, fetch, put the local commits on top of
//! the remote's, push. Commits with a product file are not pushed to the main branch of the code ([`product`]). It stops at the first step that cannot be done, with a "no" to its own act. It never
//! makes a merge commit, never uses the stash and never resolves a conflict in a text file. A log only
//! grows, and a machine without the project's key commits none. A log with new lines on both sides is joined
//! ([`super::join`]). With the key a sync also takes in the waiting branches it finds, and where the remote takes no
//! push to the state branch, the commits go to this machine's own ([`super::waiting`]).

use super::compare::{config_ignored, ignored};
use super::leave::on_it::Main;
use super::own::{Kind, Own};
use super::{join, leave, notice, remotes, sessions, shown_dir, waiting, Factory, Upstream};
use crate::gitx::{How, Out};
use crate::lock::guards;
use crate::lock::guards::{Held, SyncHold};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::rulefiles::carry;
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{events, gitx};
use beside::Beside;
use state_branch::{branch_to_carry, name_state_branch, record_branch};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) mod attach;
pub(super) mod beside;
mod commit;
mod guard;
mod moved;
mod no_upstream;
pub(crate) mod product;
mod rebase;
mod report;
mod sides;
mod solved;
mod state_branch;
mod waiting_branches;

pub use report::{Ask, Joined, Kept, LeftOut, Report, Short, Waits};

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
    /// The logs that were short when this sync first held their locks. The lines of the remote can make such a log verify
    /// again, and then nothing says any more that a line is gone.
    short: Option<Vec<Short>>,
    /// What came is in, and only the push was held back.
    is_held_back: bool,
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
            let known = waiting::still(&self.f, &self.up, tip)?;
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
            let (aim, branches) = self.take_waiting(tip, &head)?;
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

    /// Hold every log that is about to go to the remote with the commits up to `head` against what is there.
    fn guard_pushed(&self, from: &str, head: &str) -> R<()> {
        if !self.key {
            return Ok(());
        }
        for path in self.between(from, head)? {
            if self.own.kind(&path) == Some(Kind::Log) {
                self.guard_between(from, head, &path)?;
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
            // What is checked and named below is what goes. A commit that is made meanwhile waits for the next sync.
            let Some(head) = self.f.commit_of("HEAD")? else {
                return Ok(());
            };
            let range = match &tip {
                Some(tip) => format!("{tip}..{head}"),
                None => head.clone(),
            };
            let ahead = self.f.must(&["log", "--format=%h %s", &range])?;
            if ahead.is_empty() {
                return self.delete_waiting(taken, tip.as_deref(), &head);
            }
            carry::check_push(&self.f, tip.as_deref(), &head)?;
            self.guard_pushed(tip.as_deref().unwrap_or(&empty), &head)?;
            self.guard_product(tip.as_deref(), &head)?;
            let others: Vec<String> = ahead
                .lines()
                .filter(|l| l.split_once(' ').map_or("", |x| x.1) != ours)
                .map(str::to_string)
                .collect();
            if !others.is_empty() {
                say(&others);
            }
            let went = self.count(tip.as_deref().unwrap_or(&empty), &head)?;
            self.report.first_push = !notice::told_before(&self.f, &self.up, &url)?;
            if self.ask.waiting {
                if !waiting::holds(&self.f, &self.up, &head)? {
                    self.push_waiting(&head, None)?;
                    self.pushed(went, &url)?;
                }
                return Ok(());
            }
            let spec = format!("{head}:{}", self.up.merge);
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
                return self.delete_waiting(taken, tip.as_deref(), &head);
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
    let lines: Vec<String> = taken.into_iter().chain(kept).collect();
    and_says(e, &lines)
}

/// The "no" with these lines behind its reason.
fn and_says(e: Fail, lines: &[String]) -> Fail {
    if lines.is_empty() {
        return e;
    }
    let line = lines.join("\n");
    match e {
        Fail::Refused(mut no) => {
            no.because = [no.because, line].join("\n");
            Fail::Refused(no)
        }
        Fail::Error(what) => Fail::Error([what, line].join("\n")),
    }
}

/// The "no" with the steps that carry on as the sync was asked for: one that goes to the waiting branch says so again.
fn asked_again(e: Fail, ask: &Ask) -> Fail {
    let Fail::Refused(mut no) = e else {
        return e;
    };
    if ask.waiting {
        let steps = no.do_this.iter_mut().chain([&mut no.worked_when]);
        for step in steps {
            for which in ["alone", "solved"] {
                let plain = t(&format!("sync.command.{which}"), &[]);
                let waiting = t(&format!("sync.command.{which}.waiting"), &[]);
                *step = step.replace(&plain, &waiting);
            }
        }
    }
    Fail::Refused(no)
}

/// The "no" with a line on the commits that its steps leave in place and that the next sync sends, when they hold more than
/// files of the factory.
fn told_what_goes(e: Fail, p: &Project) -> R<Fail> {
    let Fail::Refused(mut no) = e else {
        return Ok(e);
    };
    let Some(f) = Factory::open(p)? else {
        return Ok(Fail::Refused(no));
    };
    let unfinished = unfinished(&f)?;
    let now = f.current_branch()?;
    // While a rebase is under way no branch is checked out, and the one it began on comes back. The command acts on what is
    // checked out then, so it is printed for the state branch alone.
    let now = match now {
        None if unfinished => rebased_branch(&f)?,
        now => now,
    };
    let state = f.state_branch();
    let branch = now.filter(|now| state.as_ref().is_none_or(|state| state == now));
    let up = match &branch {
        Some(branch) => f.upstream(branch)?,
        None => None,
    };
    if let (Some(branch), Some(up)) = (branch, up) {
        // A sync of a factory that git ignores sends nothing.
        if !config_ignored(&f)? {
            let own = Own::read(&f)?;
            let to_main = product::is_main(&f, &own, &up, false)?;
            let is_product = |path: &str| match to_main {
                Main::No => own.kind(path).is_none(),
                _ => own.is_product(path),
            };
            let said = no.do_this.join("\n");
            let of = (&*branch, &up);
            let line = leave::on_it::still_go(&f, of, &is_product, &said, (unfinished, to_main))?;
            if let Some(line) = line {
                no.because = [no.because, line].join("\n");
            }
        }
    }
    Ok(Fail::Refused(no))
}

/// The branch that a rebase under way began on. None for one that began on no branch.
fn rebased_branch(f: &Factory) -> R<Option<String>> {
    for mark in ["rebase-merge/head-name", "rebase-apply/head-name"] {
        let path = f.must(&["rev-parse", "--git-path", mark])?;
        if let Ok(name) = std::fs::read_to_string(f.top.join(path)) {
            return Ok(name.trim().strip_prefix("refs/heads/").map(str::to_string));
        }
    }
    Ok(None)
}

/// What a sync needs before it begins, found out without a change and without the network.
struct Ready<'a> {
    f: Factory<'a>,
    key: bool,
    branch: String,
    /// This sync names the state branch.
    naming: bool,
    beside: Option<Beside>,
}

fn ready(p: &Project) -> R<Ready<'_>> {
    let Some(f) = Factory::open(p)? else {
        let dir = p.root.display().to_string();
        return Err(from_key("sync.refuse.no_repo", &[("dir", &dir)]));
    };
    if unfinished(&f)? {
        let dir = shown_dir(&f.top);
        return Err(from_key("sync.refuse.unfinished", &[("dir", &dir)]));
    }
    let key = crate::reader::holds_key(p) || crate::upkeep::rebuild::waits_for_a_sync();
    let (branch, naming, beside) = branch_to_carry(&f, key)?;
    Ok(Ready {
        f,
        key,
        branch,
        naming,
        beside,
    })
}

impl Ready<'_> {
    /// What the state branch tracks, or the "no" with the commands that set it. Only a sync that `may_ask` reaches a
    /// remote to find that out.
    fn upstream(&self, may_ask: bool) -> R<Upstream> {
        let (f, branch) = (&self.f, &self.branch);
        let up = match self.beside {
            Some(_) => beside::upstream(f, branch)?,
            None => f.upstream(branch)?,
        };
        if let Some(up) = up {
            return Ok(up);
        }
        if self.beside.is_some() && remotes(f)?.len() > 1 {
            return Err(leave::which_remote(f, branch)?);
        }
        Err(self.no_upstream(may_ask)?)
    }
}

/// What a sync would do where no branch is checked out.
#[derive(Clone, Debug, Default)]
pub struct Would {
    /// It checks this state branch out.
    pub uses: Option<String>,
    /// These files stand in the way, so only the lines of the logs would go.
    pub blocked: Vec<String>,
    /// It sends nothing, because these commits hold product files and would go to the main branch of the code.
    pub product: Vec<String>,
    /// That holds only when the branch is the first one of the remote, which a look does not ask.
    pub is_unasked: bool,
}

/// What a sync would do or say before it reaches the remote, its "no" included. It changes nothing, and what the remote has
/// is as of the last fetch. A factory that git ignores is private to this machine, and there is no "no" for that here.
pub fn would(p: &Project, ask: &Ask) -> R<Would> {
    let look = || {
        let ready = ready(p)?;
        let up = ready.upstream(false)?;
        let mut out = Would::default();
        let (f, own) = (&ready.f, Own::read(&ready.f)?);
        // The waiting branch takes them.
        if ready.beside.is_none() && !ask.waiting {
            out.product = match product::is_main(f, &own, &up, false)? {
                Main::No => Vec::new(),
                to_main => {
                    out.is_unasked = to_main == Main::Unasked;
                    product::known(f, &own, &up)?
                }
            };
        }
        if !ready.beside.as_ref().is_some_and(|b| b.on_none) {
            return Ok(out);
        }
        if let Some(no) = attach::in_the_way(f, &own, &up, &ready.branch, ready.key)? {
            return Err(no);
        }
        if ready.key {
            out.blocked = attach::not_carried(f, &own, &up.tracking)?;
        }
        if out.blocked.is_empty() {
            out.uses = Some(ready.branch);
        }
        Ok(out)
    };
    look().or_else(|e| Err(asked_again(told_what_goes(e, p)?, ask)))
}

/// The same, as it is asked for.
pub fn run_to(cx: &mut Cx, ask: Ask, say: &mut dyn FnMut(&[String])) -> R<Report> {
    run_as(cx, &ask, say).map_err(|e| asked_again(e, &ask))
}

fn run_as(cx: &mut Cx, ask: &Ask, say: &mut dyn FnMut(&[String])) -> R<Report> {
    let p = cx.project().clone();
    let what = t("sync.lock.what", &[]);
    let one = guards::sync(cx, &what)?;
    run_held(&p, one, ask, say).or_else(|e| Err(told_what_goes(e, &p)?))
}

/// The same with the lock of the sync held.
fn run_held(
    p: &Project,
    one: Held<SyncHold>,
    ask: &Ask,
    say: &mut dyn FnMut(&[String]),
) -> R<Report> {
    let ready = ready(p)?;
    if config_ignored(&ready.f)? {
        let (top, file) = (
            shown_dir(&ready.f.top),
            shown_dir(&layout::config_file(&p.root)),
        );
        let command = format!("git -C {top} check-ignore -v {file}");
        return Err(from_key("sync.refuse.ignored", &[("command", &command)]));
    }
    // The name of the state branch counts for the rule files from now on: at once when the configuration names this
    // branch, also where no remote is, and else when the sync went through.
    if !ready.naming {
        crate::rulefiles::watch::keep_branch(p, Some(&ready.branch));
    }
    let up = ready.upstream(true)?;
    let Ready {
        f,
        key,
        branch,
        naming,
        beside,
    } = ready;
    if naming {
        name_state_branch(p, &branch)?;
    }
    let own = Own::read(&f)?;
    let report = Report {
        remote: up.remote.clone(),
        branch: branch.clone(),
        named: naming,
        ..Report::default()
    };
    let mut run = Run {
        key,
        own,
        up,
        report,
        f,
        one: Some(one),
        ask: ask.clone(),
        heads: Vec::new(),
        short: None,
        is_held_back: false,
    };
    // What a killed sync left behind stands in the way of the fetch too.
    run.drop_copy(&run.copy_place()?);
    let on_none = beside.as_ref().is_some_and(|b| b.on_none);
    let beside = match on_none && run.attach()? {
        true => None,
        false => beside,
    };
    record_branch(p, &branch)?;
    run.report.beside = beside.as_ref().map(|b| b.now.clone());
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
    let short = run.short.take().unwrap_or_default();
    run.report.short = beside::short_after(&run.f, short);
    exchanged.map_err(|e| {
        let e = match run.is_held_back {
            true => product::with_what_came(e, &run.report),
            false => e,
        };
        let over = run.report.short.iter().filter(|s| s.is_over);
        let over: Vec<String> = over.map(Short::says).collect();
        and_says(told_with(e, &run.report.unfinished), &over)
    })?;
    sessions::settle(run.f.p, &before, &run.report.joined);
    crate::rulefiles::watch::keep_branch(p, Some(&run.report.branch));
    let mut report = run.report;
    report.kept = crate::project::kept::to_say();
    if report.beside.is_none() {
        report.commit = run.f.must(&["rev-parse", "--short", "HEAD"])?;
    }
    Ok(report)
}
