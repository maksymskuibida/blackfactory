//! `bf sync`: commit the factory's own files on the state branch, fetch, put the local commits on top of
//! the remote's, push. Commits with a product file are not pushed to the main branch of the code ([`product`]). It stops at the first step that cannot be done, with a "no" to its own act. It never
//! makes a merge commit, never uses the stash and never resolves a conflict in a text file, but for the list of the linked articles ([`crate::project::linked`]). A log only
//! grows, and a machine without the project's key commits none. A log with new lines on both sides is joined
//! ([`super::join`]). With the key a sync also takes in the waiting branches it finds, and where the remote takes no
//! push to the state branch, the commits go to this machine's own ([`super::waiting`]).

use super::compare::{config_ignored, ignored};
use super::leave::on_it::Main;
use super::own::{Kind, Own};
use super::{apart, join, leave, notice, remotes, sessions, shown_dir, waiting, Factory, Upstream};
use crate::gitx::{How, Out};
use crate::lock::guards;
use crate::lock::guards::{Held, SyncHold};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::rulefiles::carry;
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{events, gitx};
use begin::Took;
use beside::Beside;
use choose::{Choice, Found};
use state_branch::{branch_to_carry, name_state_branch, record_branch};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) mod attach;
mod begin;
pub(super) mod beside;
mod choose;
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

pub use choose::named;
pub(super) use choose::upstream;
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
    /// The state branch that a commit made beside it is to name in the configuration.
    name: Option<String>,
    /// Somebody picked that branch.
    picked: bool,
    /// The remote has no branch at all.
    is_empty: bool,
    /// Only the records may go there ([`Choice::is_shared`]).
    is_shared: bool,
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
            // Where a push goes elsewhere, git noted here what the last one brought there.
            return match notice::is_seen_again(&self.f, &self.up.remote)? {
                true => Ok(None),
                false => self.f.commit_of(&self.up.tracking),
            };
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

    /// The "no" when the branch says that the state moved to another one, which the remote has: what is written on this one
    /// from here on would be read by nobody.
    fn guard_moved(&self, tip: &str) -> R<()> {
        if self.ask.state_branch.is_some() {
            return Ok(());
        }
        let there = self.up.merge.trim_start_matches("refs/heads/");
        let Some(to) = self.f.state_branch_in(tip)? else {
            return Ok(());
        };
        if to == there || to == self.report.branch || !super::is_branch_name(&self.f, &to) {
            return Ok(());
        }
        // The log of the branch tells a move, also one back: it named this branch once, and a newer line names the other.
        let said = choose::said_in(&self.f, tip)?;
        let left = said.last() == Some(&to) && said.iter().any(|name| name == there);
        if !left {
            // Where the branch said so before anything here parted from it, the other name is a change made here.
            let meet = self.f.git(&["merge-base", "HEAD", tip])?;
            let base = if meet.ok { &meet.stdout } else { "HEAD" };
            if self.f.state_branch_in(base)?.as_ref() == Some(&to) {
                return Ok(());
            }
        }
        let name = format!("refs/heads/{to}");
        let seen = self.f.git_remote(&["ls-remote", &self.up.remote, &name])?;
        if !waiting::refs(&seen.stdout).contains_key(&name) {
            return Ok(());
        }
        let of = [
            ("was", there),
            ("remote", &self.up.remote),
            ("to", &to),
            ("shown", &super::shown_name(&to)),
        ];
        Err(from_key("sync.refuse.moved", &of))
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
    fn pushed(&mut self, went: BTreeMap<Kind, usize>, urls: &[String]) -> R<()> {
        // A sync that names the state branch pushes once more, with the name.
        for (kind, n) in went {
            *self.report.went.entry(kind).or_insert(0) += n;
        }
        let (p, branch) = (self.f.p, begin::there(&self.up));
        let to = self.report.waits.as_ref().map_or(branch, |w| &w.branch);
        self.report
            .sent_to
            .insert(format!("{}/{to}", self.up.remote));
        if !urls.iter().all(|url| notice::has_gone(p, url, branch)) {
            notice::remember_push(p, urls, branch)?;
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
        let urls = notice::push_urls(&self.f, &self.up.remote)?;
        let ours = t("sync.commit.message", &[]);
        let mut tries = 0;
        loop {
            let tip = self.fetch()?;
            match &tip {
                Some(tip) => self.guard_moved(tip)?,
                None => {
                    let there = self.up.merge.trim_start_matches("refs/heads/");
                    choose::guard_gone(&self.f, &self.up.remote, there, &self.ask)?;
                }
            }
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
            self.report.first_push |= !notice::told_before(&self.f, &self.up, &urls)?;
            if self.ask.waiting {
                if !waiting::holds(&self.f, &self.up, &head)? {
                    self.push_waiting(&head, None)?;
                    self.pushed(went, &urls)?;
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
                self.pushed(went, &urls)?;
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
                    return self.pushed(went, &urls);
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

/// The "no" of a sync that pushed something before it stopped. It says what went where, and what of the "no" is left.
fn after_a_push(e: Fail, report: &Report) -> Fail {
    if report.sent_to.is_empty() {
        return e;
    }
    let to: Vec<&str> = report.sent_to.iter().map(String::as_str).collect();
    let refused = t("sync.after_push.refused", &[("to", &to.join(", "))]);
    match e {
        // Said by the first one that knew it.
        Fail::Refused(no) if no.refused == refused => Fail::Refused(no),
        Fail::Refused(mut no) => {
            no.because = t("sync.after_push.because", &[("why", &no.because)]);
            no.refused = refused;
            Fail::Refused(no)
        }
        Fail::Error(what) => Fail::Error([refused, what].join("\n")),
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
    // The question before the first push of a workspace names itself what goes along.
    if no.refused == t("sync.first.refused", &[]) && apart::is_workspace(&f) {
        return Ok(Fail::Refused(no));
    }
    let unfinished = unfinished(&f)?;
    let now = f.current_branch()?;
    // While a rebase is under way no branch is checked out, and the one it began on comes back. The command acts on what is
    // checked out then, so it is printed for the state branch alone.
    let now = match now {
        None if unfinished => rebased_branch(&f)?,
        now => now,
    };
    // Before a name stands in the configuration it is the branch that a sync would take.
    let state = match f.state_branch() {
        None => match choose::find(&f, holds_key(p), &Ask::default(), false) {
            Ok(Found::Picked(choice)) => Some(choice.branch),
            Ok(_) => None,
            Err(_) => return Ok(Fail::Refused(no)),
        },
        named => named,
    };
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

/// The repository of the factory, when a sync can begin in it.
fn opened(p: &Project) -> R<Factory<'_>> {
    let Some(f) = Factory::open(p)? else {
        let dir = p.root.display().to_string();
        return Err(from_key("sync.refuse.no_repo", &[("dir", &dir)]));
    };
    if unfinished(&f)? {
        let dir = shown_dir(&f.top);
        return Err(from_key("sync.refuse.unfinished", &[("dir", &dir)]));
    }
    Ok(f)
}

fn holds_key(p: &Project) -> bool {
    crate::reader::holds_key(p) || crate::upkeep::rebuild::waits_for_a_sync()
}

/// What a sync needs before it begins, found out without a change.
struct Ready<'a> {
    f: Factory<'a>,
    key: bool,
    branch: String,
    /// What the sync found by itself, when the configuration does not say it all.
    choice: Option<Choice>,
    beside: Option<Beside>,
}

fn ready(p: &Project, choice: Option<Choice>) -> R<Ready<'_>> {
    let f = opened(p)?;
    let key = holds_key(p);
    let (branch, beside) = branch_to_carry(&f, key, choice.as_ref())?;
    Ok(Ready {
        f,
        key,
        branch,
        choice,
        beside,
    })
}

impl Ready<'_> {
    /// What the state branch tracks, or the "no" with the commands that set it. Only a sync that `may_ask` reaches a
    /// remote to find that out.
    fn upstream(&self, may_ask: bool, ask: &Ask) -> R<Upstream> {
        let (f, branch) = (&self.f, &self.branch);
        let remote = self.choice.as_ref().map(|c| c.remote.as_str());
        let up = match self.beside {
            Some(_) => choose::upstream(f, branch, remote)?,
            None => f.upstream(branch)?,
        };
        if let Some(up) = up {
            return Ok(up);
        }
        if self.beside.is_some() && remotes(f)?.len() > 1 {
            return Err(leave::which_remote(f, branch)?);
        }
        if let Some(up) = self.tracked(may_ask)? {
            return Ok(up);
        }
        // Its steps can print a push, and before the first one the human is asked.
        let remote = match (remote, remotes(f)?.as_slice()) {
            (Some(remote), _) => Some(remote.to_string()),
            (None, [one]) => Some(one.clone()),
            _ => None,
        };
        if let Some(remote) = remote.filter(|_| may_ask) {
            may_go(self, &leave::on(remote, branch), ask)?;
        }
        Err(self.no_upstream(may_ask)?)
    }
}

/// The "no" of a factory with no remote. The branch that is checked out stands for the one of the state.
fn no_remote(f: Factory) -> R<Fail> {
    let branch = match f.current_branch()? {
        Some(now) => now,
        None => f.p.config.main_branch.clone(),
    };
    let ready = Ready {
        key: false,
        branch,
        choice: None,
        beside: None,
        f,
    };
    ready.no_upstream(false)
}

/// What a sync would do that is not plain from what is checked out.
#[derive(Clone, Debug, Default)]
pub struct Would {
    /// The remote that a sync found by itself.
    pub remote: Option<String>,
    /// A sync would name this branch, or ask about it, with the reason.
    pub names: Option<(String, String)>,
    /// No branch of this remote is known here, so nothing says which one a sync would take.
    pub asks: Option<String>,
    /// The remote holds nothing of the factory yet, so a sync first asks for a yes or no.
    pub is_first: bool,
    /// This clone does not know the branch that the configuration names, so only a sync finds out whether that holds.
    pub is_unknown: bool,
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
        let mut out = Would::default();
        let found = choose::find(&opened(p)?, holds_key(p), ask, false)?;
        let choice = match found {
            Found::Named => None,
            Found::Picked(choice) => Some(*choice),
            Found::NoRemote => return Err(no_remote(opened(p)?)?),
            Found::Unasked(remote) => {
                out.asks = Some(remote);
                return Ok(out);
            }
        };
        out.remote = choice.as_ref().map(|c| c.remote.clone());
        if let Some(choice) = choice.as_ref().filter(|c| c.naming) {
            out.names = Some((choice.branch.clone(), choice.why.clone()));
        }
        let f = opened(p)?;
        let asks = would_ask(&f, choice.as_ref(), ask)?;
        if asks != Some(false) {
            let named = f.state_branch().map(|b| (b, t("sync.why.named", &[])));
            out.names = out.names.or(named);
            out.is_first = asks.is_some();
            out.is_unknown = asks.is_none();
            return Ok(out);
        }
        if choice.as_ref().is_some_and(|c| !c.begins.is_empty()) {
            return Ok(out);
        }
        let q = choice.as_ref().map(|c| named(p, &c.branch));
        let ready = ready(q.as_ref().unwrap_or(p), choice)?;
        let up = ready.upstream(false, ask)?;
        let (f, own) = (&ready.f, Own::read(&ready.f)?);
        // The waiting branch takes them.
        let waits = ask.waiting && !product::is_picked(f, &up)?;
        if ready.beside.is_none() && !waits {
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
        let tip = f.commit_of(&up.tracking)?;
        if let Some(tip) = tip.filter(|_| ready.key) {
            if attach::is_apart(f, &tip)? {
                return Ok(out);
            }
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

/// The addresses that an answer of the human can be about: those of the remote that was named, of the one that the state
/// branch tracks, or of all. No remote is asked, so that a no is noted also while one is out of reach.
pub fn addresses(p: &Project, ask: &Ask) -> R<Vec<String>> {
    let f = opened(p)?;
    let mut all = remotes(&f)?;
    let tracked = match f.state_branch() {
        Some(branch) => f.upstream(&branch)?.map(|up| up.remote),
        None => None,
    };
    if let Some(remote) = ask.on_remote.clone().or(tracked) {
        if !all.contains(&remote) {
            let of = [("remote", remote.as_str()), ("remotes", &all.join(", "))];
            return Err(from_key("sync.refuse.no_such_remote", &of));
        }
        all = vec![remote];
    }
    if all.is_empty() {
        return Err(no_remote(f)?);
    }
    let mut urls: Vec<String> = Vec::new();
    for remote in all {
        for url in notice::push_urls(&f, &remote)? {
            if !urls.contains(&url) {
                urls.push(url);
            }
        }
    }
    Ok(urls)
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

/// The "no" while this machine holds the key, and with it what the human said, in another state folder than the one in use.
pub fn refuse_elsewhere(p: &Project) -> R<()> {
    let dir = match crate::reader::is_reader(p) {
        true => crate::key::elsewhere(p),
        false => None,
    };
    let Some(dir) = dir else {
        return Ok(());
    };
    let of = [("dir", &*shown_dir(&dir))];
    Err(from_key("sync.send.key_elsewhere", &of))
}

/// What a sync finds before a push to one branch.
enum Consent {
    Settled,
    /// The human said no, to the whole address or to this branch of it.
    No {
        url: String,
        is_whole: bool,
    },
    Open {
        url: String,
        moves: bool,
        /// What is known of the branch at this address.
        known: begin::Known,
    },
}

/// The human says once for each branch of an address whether the state may go there, and a no stands for this machine. A
/// branch is settled by its own yes, by an earlier push of this machine, or when the address is the one that is fetched from
/// and the state is on that branch already: a push can go elsewhere than a fetch, and to several places. `holds` tells whether
/// the branch holds the state, and whether any does. A sync that names a branch after a no to another one asks once more.
fn consent(
    f: &Factory,
    up: &Upstream,
    by_name: bool,
    holds: impl FnOnce() -> R<(bool, bool)>,
) -> R<Consent> {
    let (p, there) = (f.p, begin::there(up));
    refuse_elsewhere(p)?;
    let urls = notice::push_urls(f, &up.remote)?;
    for url in &urls {
        let is_whole = notice::said_no(p, url);
        let is_shut = is_whole && !notice::may_push(p, url, there);
        if !is_shut && !notice::said_no_on(p, url, there) {
            continue;
        }
        let url = url.clone();
        // Whatever lies there, it takes a yes to this branch now.
        return Ok(match by_name && !notice::said_no_on(p, &url, there) {
            true => Consent::Open {
                moves: notice::is_agreed(p, &url),
                url,
                known: begin::Known::HadNo,
            },
            // With a yes to another branch since then it is about this one.
            false => Consent::No {
                is_whole: is_whole && !notice::is_agreed(p, &url),
                url,
            },
        });
    }
    let mut open = urls;
    open.retain(|url| !notice::may_push(p, url, there));
    let fetched = notice::fetch_urls(f, &up.remote)?;
    // An older `bf` pushed what the fetched address holds, and kept no branch.
    let is_known = |url: &String| fetched.contains(url) || notice::is_of_old(p, url);
    let mut is_held = false;
    if open.iter().any(is_known) {
        let is_there;
        (is_there, is_held) = holds()?;
        if is_there {
            open.retain(|url| !is_known(url));
        }
    }
    let Some(url) = open.into_iter().next() else {
        return Ok(Consent::Settled);
    };
    let moves = match is_known(&url) {
        true => is_held,
        false => notice::pushed_before(p, &url),
    };
    let known = match fetched.contains(&url) {
        true => begin::Known::Lacks,
        false => begin::Known::Unseen,
    };
    Ok(Consent::Open { url, moves, known })
}

/// The "no" of a sync after the human's no.
fn after_a_no(f: &Factory, up: &Upstream, url: &str, is_whole: bool, ask: &Ask) -> R<Fail> {
    let key = match is_whole {
        true => "sync.refuse.said_no",
        false => "sync.refuse.said_no_on",
    };
    let own = begin::own_way(f, &up.remote, ask, url)?;
    let of = [
        ("remote", up.remote.as_str()),
        ("address", &notice::shown_address(url)),
        ("branch", begin::there(up)),
        ("own", &own),
        ("more", &ask.more()),
    ];
    Ok(from_key(key, &of))
}

/// How the records go to a branch of their own on the remote with this address, in words, for after a no.
pub fn own_way(p: &Project, ask: &Ask, url: &str) -> R<String> {
    let f = opened(p)?;
    for remote in remotes(&f)? {
        if notice::push_urls(&f, &remote)?.iter().any(|to| to == url) {
            return begin::own_way(&f, &remote, ask, url);
        }
    }
    Ok(String::new())
}

/// The "no" while the human has not said yes to this branch.
fn may_go(ready: &Ready, up: &Upstream, ask: &Ask) -> R<()> {
    let (f, there) = (&ready.f, begin::there(up));
    let holds = || match &ready.choice {
        Some(choice) if choice.naming => Ok((choice.is_there, choice.is_held)),
        _ => choose::holds_state(f, &up.remote, there, true),
    };
    let by_name = ask.state_branch.is_some();
    let (url, moves, known) = match consent(f, up, by_name, holds)? {
        Consent::Settled => return Ok(()),
        Consent::No { url, is_whole } => {
            // A later yes answers this.
            notice::note_asked(f.p, &url, there, (by_name, !is_whole))?;
            return Err(after_a_no(f, up, &url, is_whole, ask)?);
        }
        Consent::Open { url, moves, known } => (url, moves, known),
    };
    let choice = ready.choice.as_ref();
    let why = choice.map(|c| c.why.clone()).filter(|why| !why.is_empty());
    let first = begin::First {
        url: &url,
        up,
        why: &why.unwrap_or_else(|| t("sync.why.named", &[])),
        moves,
        known,
        is_shared: choice.is_some_and(|c| c.is_shared),
        others: choice.map_or(&[], |c| &c.others),
    };
    Err(first.question(f, ask)?)
}

/// What a look says of the first push, as of the last fetch: whether the sync asks the human before it. None when this clone
/// does not know the branch that the configuration names, so that only a sync finds out.
fn would_ask(f: &Factory, choice: Option<&Choice>, ask: &Ask) -> R<Option<bool>> {
    let naming = choice.filter(|c| c.naming);
    let up = match (naming, f.state_branch()) {
        (Some(choice), _) => leave::on(choice.remote.clone(), &choice.there),
        (None, Some(name)) => {
            let all = remotes(f)?;
            let found = choice.map(|c| &c.remote);
            let only = found.or(all.first().filter(|_| all.len() == 1));
            match (f.upstream(&name)?, only) {
                (Some(up), _) => up,
                (None, Some(remote)) => leave::on(remote.clone(), &name),
                _ => return Ok(Some(false)),
            }
        }
        _ => return Ok(Some(false)),
    };
    let there = begin::there(&up);
    let holds = || match naming {
        Some(choice) => Ok((choice.is_there, choice.is_held)),
        None => choose::holds_state(f, &up.remote, there, false),
    };
    // The state may lie there, or have to begin there.
    let is_unknown = naming.is_none() && f.commit_of(&up.tracking)?.is_none();
    Ok(match consent(f, &up, ask.state_branch.is_some(), holds)? {
        Consent::No { url, is_whole } => return Err(after_a_no(f, &up, &url, is_whole, ask)?),
        _ if is_unknown => None,
        Consent::Settled => Some(false),
        Consent::Open { .. } => Some(true),
    })
}

/// The same with the lock of the sync held.
fn run_held(
    p: &Project,
    one: Held<SyncHold>,
    ask: &Ask,
    say: &mut dyn FnMut(&[String]),
) -> R<Report> {
    let f = opened(p)?;
    if config_ignored(&f)? {
        let (top, file) = (shown_dir(&f.top), shown_dir(&layout::config_file(&p.root)));
        let command = format!("git -C {top} check-ignore -v {file}");
        return Err(from_key("sync.refuse.ignored", &[("command", &command)]));
    }
    let choice = match choose::find(&f, holds_key(p), ask, true)? {
        Found::NoRemote => return Err(no_remote(f)?),
        Found::Picked(choice) => Some(*choice),
        Found::Named | Found::Unasked(_) => None,
    };
    // The clone may hold the remote's branch only since now, and a new machine is made from the logs with it.
    if crate::store::machine::is_due(p) {
        let _ = crate::upkeep::rebuild::run(p);
    }
    let olds = choice.as_ref().map(|c| c.olds.clone()).unwrap_or_default();
    let left_on = choice.as_ref().and_then(|c| c.left_on.clone());
    let untold: Vec<(String, String)> = left_on
        .map(|(was, remote)| (was, t("sync.moved_off.remote", &[("remote", &remote)])))
        .into_iter()
        .collect();
    if let Some(choice) = choice.as_ref().filter(|c| c.is_asked_for) {
        notice::note_picked(p, &choice.there)?;
    }
    let begins = choice.as_ref().is_some_and(|c| !c.begins.is_empty());
    let q = choice.as_ref().map(|c| named(p, &c.branch));
    let p = q.as_ref().unwrap_or(p);
    if !begins {
        let (ready, up) = to_carry(p, choice, ask)?;
        return carry(
            ready,
            up,
            one,
            (ask, &olds),
            Report {
                untold,
                ..Report::default()
            },
            say,
        );
    }
    // Nothing holds the state yet. It begins with a commit of its own, and then the sync is one of any clone.
    let choice = choice.unwrap_or_default();
    let up = leave::on(choice.remote.clone(), &choice.there);
    let first = Ready {
        f,
        key: holds_key(p),
        branch: choice.branch.clone(),
        choice: Some(choice.clone()),
        beside: None,
    };
    may_go(&first, &up, ask)?;
    // Said before the push, as the question said it.
    let along = begin::go_along(&first.f, &up, choice.is_shared)?;
    if first.f.commit_of(&up.tracking)?.is_none() && !along.is_empty() {
        say(&along);
    }
    let mut run = first.into_run(up, one, ask, Report::default())?;
    let begun = {
        let _may = crate::gitx::may_fetch();
        run.begin(&choice)?
    };
    // From here on something is on the remote, and a "no" says so.
    let sent = Report {
        sent_to: run.report.sent_to.clone(),
        ..Report::default()
    };
    let told = |e: Fail| after_a_push(e, &sent);
    name_state_branch(p, &begun.branch, run.picked).map_err(told)?;
    crate::rulefiles::watch::keep_branch(p, Some(&begun.branch));
    if run.report.waits.is_none() {
        run.go_on_from(&begun.branch).map_err(told)?;
    }
    if remotes(&run.f)?.len() > 1 {
        choose::track(&run.f, &begun.branch, &run.up)?;
    }
    let refused = begun.refused.map(|why| {
        let of = [("first", choice.there.as_str()), ("why", &why)];
        t("sync.why.refused", &of)
    });
    let seed = Report {
        named: true,
        why: refused.unwrap_or(choice.why),
        went: run.report.went,
        kept_on: run.report.kept_on,
        moved_from: run.report.moved_from,
        left_behind: run.report.left_behind,
        sent_to: run.report.sent_to,
        untold,
        ..Report::default()
    };
    // The remote lacks the branch, and the commits wait for a machine that may make it: there is nothing to go on with.
    if !begun.is_there {
        let mut report = Report {
            remote: run.report.remote,
            branch: begun.branch.clone(),
            waits: run.report.waits,
            ..seed
        };
        report.commit = run.f.must(&["rev-parse", "--short", "HEAD"])?;
        record_branch(&named(p, &begun.branch), &begun.branch)?;
        return Ok(report);
    }
    let one = run.one.take().expect("the lock of the sync is held");
    drop(run.f);
    let q = named(p, &begun.branch);
    record_branch(&q, &begun.branch)?;
    let line = said_name(&seed, &begun.branch);
    let carried = to_carry(&q, None, ask);
    let carried = carried.and_then(|(ready, up)| carry(ready, up, one, (ask, &olds), seed, say));
    carried.map_err(|e| and_says(told(e), &[line]))
}

/// The one line that says which branch it is, why, and how to change it.
pub fn said_name(r: &Report, branch: &str) -> String {
    t("sync.named", &[("branch", branch), ("why", &r.why)])
}

/// What is ready to be carried and where to, once the human said yes where that was open.
fn to_carry<'a>(p: &'a Project, choice: Option<Choice>, ask: &Ask) -> R<(Ready<'a>, Upstream)> {
    let ready = ready(p, choice)?;
    // The name of the state branch counts for the rule files from now on: at once when the configuration names this
    // branch, also where no remote is, and else when the sync went through.
    if !ready.is_naming() {
        crate::rulefiles::watch::keep_branch(p, Some(&ready.branch));
    }
    let up = ready.upstream(true, ask)?;
    may_go(&ready, &up, ask)?;
    Ok((ready, up))
}

impl<'a> Ready<'a> {
    fn is_naming(&self) -> bool {
        self.choice.as_ref().is_some_and(|c| c.naming)
    }

    fn into_run<'c>(
        self,
        up: Upstream,
        one: Held<'c, SyncHold>,
        ask: &Ask,
        report: Report,
    ) -> R<Run<'a, 'c>> {
        let own = Own::read(&self.f)?;
        let picked = ask.state_branch.is_some() || product::is_picked(&self.f, &up)?;
        let mut run = Run {
            key: self.key,
            own,
            report: Report {
                remote: up.remote.clone(),
                branch: self.branch,
                ..report
            },
            up,
            f: self.f,
            one: Some(one),
            ask: ask.clone(),
            heads: Vec::new(),
            short: None,
            is_held_back: false,
            name: None,
            picked,
            is_empty: self.choice.as_ref().is_some_and(|c| c.is_empty),
            is_shared: self.choice.is_some_and(|c| c.is_shared),
        };
        // What a killed sync left behind stands in the way of the fetch too.
        run.drop_copy(&run.copy_place()?);
        run.report.ignored = ignored(&run.f, &run.own)?;
        Ok(run)
    }
}

/// The exchange with the remote, on the state branch or beside it. A sync that names the branch does so after its first push
/// went through, and pushes once more with the name.
fn carry(
    ready: Ready,
    up: Upstream,
    one: Held<SyncHold>,
    (ask, olds): (&Ask, &[String]),
    seed: Report,
    say: &mut dyn FnMut(&[String]),
) -> R<Report> {
    let p = ready.f.p;
    let naming = ready.is_naming();
    let why = ready.choice.as_ref().map(|c| c.why.clone());
    let (branch, beside) = (ready.branch.clone(), ready.beside.clone());
    let mut run = ready.into_run(up, one, ask, seed)?;
    let on_none = beside.as_ref().is_some_and(|b| b.on_none);
    let beside = match on_none && run.attach()? {
        true => None,
        false => beside,
    };
    let mut beside = match beside {
        None => run.beside_itself(&branch)?,
        beside => beside,
    };
    if beside.is_some() {
        run.refuse_a_link()?;
    }
    if !naming {
        record_branch(p, &branch)?;
    }
    if naming {
        run.take_the_name(&branch)?;
    }
    run.report.beside = beside.as_ref().map(|b| b.now.clone());
    let before = sessions::standing(run.f.p);
    let mut exchanged = run.round(&beside, naming.then_some(&branch), say)?;
    if naming && exchanged.is_ok() && beside.is_none() && run.report.went.is_empty() {
        exchanged = run.push_the_name(&branch);
    }
    if naming && exchanged.is_ok() {
        run.report.named = true;
        run.report.why = why.unwrap_or_default();
        name_state_branch(p, &branch, run.picked)?;
        if remotes(&run.f)?.len() > 1 {
            choose::track(&run.f, &branch, &run.up)?;
        }
        record_branch(p, &branch)?;
        let next = run.round(&beside, None, say);
        exchanged = next.map_err(|e| after_a_push(e, &run.report))?;
    }
    let may_go_on = exchanged.is_ok() && run.report.waits.is_none() && beside.is_some();
    if may_go_on && run.key && run.goes_on(&branch)? {
        beside = None;
        let next = run.round(&beside, None, say);
        exchanged = next.map_err(|e| after_a_push(e, &run.report))?;
    }
    if exchanged.is_ok() && run.report.waits.is_none() && !olds.is_empty() {
        let _may = crate::gitx::may_fetch();
        run.tell_the_old(olds, &branch)?;
    }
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
        let e = after_a_push(e, &run.report);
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

impl Run<'_, '_> {
    /// The remote's branch names itself in a text that is the one here with the name: a first push went through, and nothing
    /// was written here after it. The two texts would stand against each other.
    fn take_the_name(&self, branch: &str) -> R<()> {
        let there = self
            .f
            .blob_whole(&format!("{}:{}", self.up.tracking, self.config_path()))?;
        let here = std::fs::read_to_string(layout::config_file(&self.f.p.root))?;
        if there == Some(state_branch::with_name(&here, branch, self.picked)) {
            name_state_branch(self.f.p, branch, self.picked)?;
        }
        Ok(())
    }

    /// The state branch is checked out in a workspace and shares no commit with the remote's, which holds this factory: the
    /// lines go as from another branch first.
    fn beside_itself(&self, branch: &str) -> R<Option<Beside>> {
        let f = &self.f;
        let Some(head) = f
            .commit_of("HEAD")?
            .filter(|_| self.key && apart::is_workspace(f))
        else {
            return Ok(None);
        };
        let tip = match f.commit_of(&self.up.tracking)? {
            Some(tip) => Some(tip),
            None => {
                let _may = crate::gitx::may_fetch();
                self.fetch()?
            }
        };
        let Some(tip) = tip else {
            return Ok(None);
        };
        let is_ours = choose::project_in(f, &tip)?.as_ref() == Some(&f.p.config.project_id);
        let is_it = is_ours && apart::are(f, &head, &tip)?;
        Ok(is_it.then(|| Beside {
            state: branch.to_string(),
            now: branch.to_string(),
            on_none: false,
        }))
    }

    /// After the lines went from a workspace that shares no commit with the state branch: whether it goes on there now. Else the
    /// report says why not, and what to do.
    fn goes_on(&mut self, branch: &str) -> R<bool> {
        let Some(head) = self.f.commit_of("HEAD")? else {
            return Ok(false);
        };
        match self.take_up(branch, &head, false)? {
            Took::Up => {
                self.report.beside = None;
                self.report.stays.clear();
                self.report.blocked.clear();
                return Ok(true);
            }
            Took::Not => {}
            Took::Code => {
                self.report.on_the_code = Some(apart::free_branch(&self.f, &self.up.remote)?);
            }
            Took::Blocked(files) => {
                let now = self.report.beside.clone().unwrap_or_default();
                self.report.in_between = Some((now, files));
                self.report.beside_command = apart::beside_the_code(&self.f, &self.up);
            }
        }
        Ok(false)
    }

    /// One commit and one exchange. The outer answer is a "no" before anything was exchanged.
    fn round(
        &mut self,
        beside: &Option<Beside>,
        name: Option<&String>,
        say: &mut dyn FnMut(&[String]),
    ) -> R<R<()>> {
        self.name = name.cloned();
        if beside.is_none() {
            if let Err(e) = self.commit_first() {
                return Err(told_with(e, &self.report.unfinished));
            }
        }
        let _may = crate::gitx::may_fetch();
        Ok(match beside {
            Some(beside) => self.carry_beside(beside),
            None => self.exchange(say),
        })
    }
}
