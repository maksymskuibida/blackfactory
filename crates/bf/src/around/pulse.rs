//! The pulse: how the build of the intent in hand is doing, in numbers. It reads the files, the log and what git
//! holds here. It writes nothing and opens no connection. What this machine cannot know, it says so.

use crate::around::waiting::{self, Wait};
use crate::around::{watch, way};
use crate::context::caller::who::Who;
use crate::evidence::Receipt;
use crate::flow::decide::{Act, Standing};
use crate::flowcmd::events as flow;
use crate::jobs;
use crate::reader;
use crate::refusal::{Fail, R};
use crate::standing::{glossary, openlist, own};
use crate::statecache::Cx;
use crate::store::{layout, Project, Repo};
use crate::strings::t;
use crate::{events, gitx, util};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

/// Whether the engine action `pulse` can be registered.
pub const OFFERED: bool = true;

/// How many of the newest commits on the trunk are named.
const NEWEST: usize = 10;

const HOUR: u64 = 3600;
/// How many of the last hours are counted.
const HOURS: usize = 4;

/// The fewest commits that the hour before and the busiest hour need, so that a small number is no fall.
const FLOOR_BEFORE: usize = 4;
const FLOOR_BUSIEST: usize = 8;

/// The key of the slow place that the work fell off.
pub const RATE: &str = "rate";

/// A commit on the trunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub at: u64,
    pub subject: String,
}

/// What landed in one repository since the intent began. No count when this machine cannot know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landed {
    pub repo: String,
    pub trunk: String,
    pub count: Option<usize>,
    pub newest: Vec<Commit>,
    /// The branches that hold commits the trunk lacks and that no line of finished work names.
    pub others: usize,
    /// The commits of the trunk since the intent began.
    pub steps: Vec<Step>,
}

/// One commit of the trunk, for the counts by hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub at: u64,
    pub merge: bool,
}

/// The commits of the trunk that were made within one hour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hour {
    pub commits: usize,
    pub merges: usize,
}

impl Hour {
    fn add(&mut self, s: &Step) {
        self.commits += 1;
        self.merges += usize::from(s.merge);
    }
}

/// The last hours, the newest first, counted back from `now`.
fn last_hours<'a>(steps: impl Iterator<Item = &'a Step>, now: u64) -> [Hour; HOURS] {
    let mut out = [Hour::default(); HOURS];
    for s in steps {
        let ago = (now.saturating_sub(s.at) / HOUR) as usize;
        if let Some(h) = out.get_mut(ago) {
            h.add(s);
        }
    }
    out
}

/// The hour in which the most commits were made, whenever it began, and the moment of its last one.
fn busiest_hour<'a>(steps: impl Iterator<Item = &'a Step>) -> Option<(Hour, u64)> {
    let mut steps: Vec<&Step> = steps.collect();
    steps.sort_by_key(|s| s.at);
    let mut best: Option<(Hour, u64)> = None;
    let (mut from, mut hour) = (0, Hour::default());
    for s in &steps {
        hour.add(s);
        while s.at - steps[from].at >= HOUR {
            hour.commits -= 1;
            hour.merges -= usize::from(steps[from].merge);
            from += 1;
        }
        if best.is_none_or(|(b, _)| hour.commits > b.commits) {
            best = Some((hour, s.at));
        }
    }
    best
}

/// Where a time comes from, for the words that go with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The hand-back says it, or the log.
    Said,
    /// The time of the hand-back's file.
    File,
    /// The hand-back is on the remote only, and this is the time of its commit.
    Commit,
}

/// An open job with a hand-back whose branch holds commits that the trunk lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub job: String,
    pub repo: String,
    pub branch: String,
    /// How many commits the trunk lacks; `None` when no repository here has the branch.
    pub commits: Option<usize>,
    pub since: u64,
    pub from: From,
    /// What it waits for, when the hand-back or the job says so.
    pub waits_for: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whom {
    Human,
    Lead,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waits {
    /// What it is, for the memory of what was told.
    pub key: String,
    pub what: String,
    pub whom: Whom,
    pub since: Option<u64>,
    pub from: From,
    /// Whether it is a job whose work landed, so that only its file is still open.
    pub landed: bool,
}

/// The runs of one command, or of one check on a remote machine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub repo: String,
    pub command: String,
    pub remote: bool,
    pub runs: usize,
    pub failed: usize,
    pub seconds: f64,
    /// Runs that say no time.
    pub untimed: usize,
    /// How many of the last runs failed in a row, and when the first of them was.
    pub streak: usize,
    pub streak_since: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Pulse {
    pub now: u64,
    /// When the intent began, by the first line of its log.
    pub began: Option<u64>,
    pub landed: Vec<Landed>,
    pub finished: Vec<Finished>,
    pub waits: Vec<Waits>,
    /// Why a part of what waits could not be read.
    pub faults: Vec<String>,
    pub checks: Vec<Check>,
    /// The newest commit on any branch or the newest line of the log.
    pub moved: Option<u64>,
    /// The open jobs without a hand-back.
    pub running: Vec<String>,
    /// The open lines of the lead's list of what costs time. `None` when the project has no such list.
    pub slowness: Option<Vec<String>>,
    /// Whether a line names its repository.
    pub many: bool,
    /// Whether this machine lacks the key.
    pub unchecked: bool,
}

/// A hand-back found on a remote, for a job that has none here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Afar {
    pub text: String,
    pub at: u64,
}

// ---- what git holds ----

/// A branch as this copy knows it: the newer of the local one and the one the last fetch left.
#[derive(Clone, Debug)]
struct Tip {
    id: String,
    at: u64,
}

struct Refs {
    tips: BTreeMap<String, Tip>,
    newest: Option<u64>,
}

/// The branches of a repository, from one call of git. `None` when git cannot read it.
fn refs_of(dir: &Path) -> Option<Refs> {
    let remote = gitx::remote_of(dir);
    let below = remote.map(|r| format!("refs/remotes/{r}/"));
    let format = "--format=%(objectname) %(committerdate:unix) %(refname) %(symref)";
    let mut args = vec!["for-each-ref", format, "refs/heads/"];
    args.extend(below.as_deref());
    let out = gitx::run(dir, &args, &[]).ok().filter(|o| o.ok)?;
    let mut refs = Refs {
        tips: BTreeMap::new(),
        newest: None,
    };
    for line in out.stdout.lines() {
        let mut words = line.split(' ');
        let (Some(id), Some(at), Some(name)) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        // The remote's own default is a second name of a branch that stands here anyway.
        if words.next().is_some_and(|w| !w.is_empty()) {
            continue;
        }
        let name = name
            .strip_prefix("refs/heads/")
            .or_else(|| name.strip_prefix(below.as_deref()?));
        let (Some(name), Ok(at)) = (name, at.parse()) else {
            continue;
        };
        refs.newest = refs.newest.max(Some(at));
        let tip = Tip { id: id.into(), at };
        match refs.tips.get(name) {
            Some(had) if !is_newer(dir, &tip, had) => {}
            _ => {
                refs.tips.insert(name.to_string(), tip);
            }
        }
    }
    Some(refs)
}

fn is_newer(dir: &Path, a: &Tip, b: &Tip) -> bool {
    a.id != b.id && (a.at > b.at || (a.at == b.at && gitx::is_ancestor(dir, &b.id, &a.id)))
}

/// How many commits `tip` holds that `trunk` lacks.
fn lacking(dir: &Path, trunk: &str, tip: &str) -> Option<usize> {
    let range = format!("{trunk}..{tip}");
    let out = gitx::run(dir, &["rev-list", "--count", &range], &[]).ok()?;
    out.stdout.parse().ok().filter(|_| out.ok)
}

/// The commits of `trunk` since a moment: how many, and the newest.
fn landed_since(dir: &Path, trunk: &str, began: u64) -> Option<(usize, Vec<Commit>)> {
    let since = format!("--since=@{began} +0000");
    let count = gitx::run(dir, &["rev-list", "--count", &since, trunk], &[]).ok()?;
    let count: usize = count.stdout.parse().ok().filter(|_| count.ok)?;
    let most = format!("--max-count={NEWEST}");
    let log = ["log", "--format=%h %ct %s", &most, &since, trunk];
    let out = gitx::run(dir, &log, &[]).ok().filter(|o| o.ok)?;
    let newest = out
        .stdout
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, ' ');
            Some(Commit {
                id: parts.next()?.to_string(),
                at: parts.next()?.parse().ok()?,
                subject: parts.next().unwrap_or("").to_string(),
            })
        })
        .collect();
    Some((count, newest))
}

/// The commits of `trunk` since a moment, each at its own time. The history does not say when a commit reached the
/// trunk: a branch that took in the trunk and became its new tip has the trunk as any parent of its merge.
fn steps_since(dir: &Path, trunk: &str, began: u64) -> Option<Vec<Step>> {
    let since = format!("--since=@{began} +0000");
    let out = gitx::run(dir, &["log", "--format=%ct %P", &since, trunk], &[]);
    let out = out.ok().filter(|o| o.ok)?;
    let step = |line: &str| {
        let mut words = line.split_whitespace();
        Some(Step {
            at: words.next()?.parse().ok()?,
            merge: words.count() > 1,
        })
    };
    Some(out.stdout.lines().filter_map(step).collect())
}

/// The branches whose tip the trunk does not hold.
fn unlanded(dir: &Path, trunk: &str) -> HashSet<String> {
    let lacks = format!("--no-merged={trunk}");
    let args = ["for-each-ref", "--format=%(objectname)", &lacks];
    gitx::run(dir, &args, &[])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// One repository, read once: its branches and its trunk.
struct Place<'a> {
    repo: &'a Repo,
    trunk: String,
    refs: Option<Refs>,
    /// The branch the factory keeps its own files on, when it is one of this repository: no work of anybody.
    state: Option<&'a str>,
}

impl Place<'_> {
    fn trunk_tip(&self) -> Option<&str> {
        Some(self.refs.as_ref()?.tips.get(&self.trunk)?.id.as_str())
    }
}

fn places(p: &Project) -> Vec<Place<'_>> {
    let named = way::section(p).and_then(|s| way::trunk(&s));
    p.repos
        .iter()
        .map(|repo| Place {
            repo,
            trunk: named.clone().unwrap_or_else(|| repo.branch.clone()),
            refs: refs_of(&repo.path),
            state: (!p.workspace).then_some(p.config.state_branch.trim()),
        })
        .collect()
}

// ---- the jobs ----

/// An open job that has a hand-back, here or on the remote.
struct Back {
    job: jobs::Job,
    head: jobs::Head,
    since: u64,
    from: From,
}

impl Back {
    /// What it waits for: the word of the hand-back, else the one somebody noted in the job since.
    fn waits_for(&self) -> Option<&String> {
        self.head.waits.as_ref().or(self.job.head.waits.as_ref())
    }
}

fn backs(p: &Project, open: &[jobs::Job], afar: &BTreeMap<String, Afar>) -> Vec<Back> {
    let read = |job: &jobs::Job| {
        let file = p.layout.handbacks_dir().join(&job.name);
        let (text, at, from) = match fs::read_to_string(&file) {
            Ok(text) => {
                let at = fs::metadata(&file).and_then(|m| m.modified()).ok();
                let at = at.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
                (text, at.map_or(0, |d| d.as_secs()), From::File)
            }
            Err(_) => {
                let far = afar.get(&job.name)?;
                (far.text.clone(), far.at, From::Commit)
            }
        };
        let head = jobs::head(&text);
        let said = head.at.as_deref().and_then(util::secs_of);
        let (since, from) = said.map_or((at, from), |s| (s, From::Said));
        Some(Back {
            job: job.clone(),
            head,
            since,
            from,
        })
    };
    open.iter().filter_map(read).collect()
}

/// That a job is handed back and open, and what it waits for when that is said.
fn wait_of_job(b: &Back) -> String {
    let said = t("around.pulse.wait.job", &[("job", &b.job.name)]);
    match b.waits_for() {
        Some(what) => [said, t("around.pulse.wait.job.for", &[("what", what)])].join(" "),
        None => said,
    }
}

/// The words of a head line that names several things.
pub(super) fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split([',', ' ', '\t'])
        .map(|w| w.trim_matches(['`', '"', '\'', '.', ';']))
        .filter(|w| !w.is_empty())
}

/// The work of a job that is handed back and did not land, one entry for each branch and repository.
fn unlanded_work(places: &[Place], b: &Back) -> Vec<Finished> {
    let (own, asked) = (&b.head, &b.job.head);
    let Some(line) = own.branch.as_ref().or(asked.branch.as_ref()) else {
        return Vec::new();
    };
    let repos = own.repositories.as_ref().or(asked.repositories.as_ref());
    let named: BTreeSet<&str> = repos.into_iter().flat_map(|l| words(l)).collect();
    let is_named = |pl: &&Place| named.contains(pl.repo.name.as_str());
    let any_named = places.iter().any(|pl| is_named(&pl));
    let entry = |repo: &str, branch: &str, commits| Finished {
        job: b.job.name.clone(),
        repo: repo.to_string(),
        branch: branch.to_string(),
        commits,
        since: b.since,
        from: b.from,
        waits_for: b.waits_for().cloned(),
    };
    let mut out = Vec::new();
    let mut seen = false;
    for word in words(line) {
        let branch = word.strip_prefix("refs/heads/").unwrap_or(word);
        let short = branch.split_once('/').map_or(branch, |(_, rest)| rest);
        for pl in places.iter().filter(|pl| !any_named || is_named(pl)) {
            let Some(refs) = &pl.refs else { continue };
            let found = [branch, short]
                .into_iter()
                .find_map(|n| Some((n, refs.tips.get(n)?)));
            let (Some((name, tip)), Some(trunk)) = (found, pl.trunk_tip()) else {
                continue;
            };
            seen = true;
            let n = lacking(&pl.repo.path, trunk, &tip.id).unwrap_or(0);
            if n > 0 {
                out.push(entry(&pl.repo.name, name, Some(n)));
            }
        }
    }
    if !seen {
        out.push(entry("", line, None));
    }
    out
}

// ---- what waits ----

/// Since when an entry of `bf waiting` waits, from the log. `None` when no line of it tells.
fn waits_since(w: &Wait, st: &Standing, log: &[Value]) -> Option<u64> {
    let at = |e: &Value| e["at"].as_str().and_then(util::secs_of);
    let last = |fits: &dyn Fn(&Value) -> bool| log.iter().rposition(fits);
    match w {
        Wait::Gate(g) | Wait::GateNoLink(g) => {
            let opened = last(&|e| e["kind"] == flow::GATE_OPENED && e["gate"] == g.as_str())?;
            let page = flow::page_name(g);
            let linked = log[opened..]
                .iter()
                .find(|e| e["kind"] == flow::PAGE_PUBLISHED && e["name"] == page.as_str());
            at(linked.unwrap_or(&log[opened]))
        }
        Wait::Build(g) => last(&|e| {
            let lets_wait = |a: &Act| matches!(a, Act::BuildWaits { gate } if gate == g);
            e["kind"] == flow::WORD_RECORDED && flow::acts_in(e).iter().any(lets_wait)
        })
        .and_then(|i| at(&log[i])),
        Wait::Entry(id) => last(&|e| {
            let kind = e["kind"].as_str().unwrap_or("");
            match kind {
                flow::DECISION_ADDED | flow::POLICY_NOTICED => e["id"] == id.as_str(),
                flow::ENTRY_REDONE => e["entry"] == id.as_str(),
                _ => false,
            }
        })
        .and_then(|i| at(&log[i])),
        // An edit of a record has no line of its own: the first list that showed it has.
        Wait::Change(id) => {
            let now = &st.open_changes.iter().find(|c| c.id == *id)?.now;
            last(&|e| {
                e["kind"] == flow::LIST_SHOWN
                    && e["changes"].as_array().is_some_and(|l| {
                        l.iter()
                            .any(|c| c["id"] == id.as_str() && c["to"] == json!(now))
                    })
            })
            .and_then(|i| at(&log[i]))
        }
        Wait::Ledger { .. } => None,
    }
}

fn key_of(w: &Wait) -> String {
    let (kind, id) = match w {
        Wait::Gate(g) | Wait::GateNoLink(g) => ("gate", g),
        Wait::Build(g) => ("build", g),
        Wait::Change(id) | Wait::Entry(id) => ("entry", id),
        Wait::Ledger { id, sentence } if id.is_empty() => ("ledger", sentence),
        Wait::Ledger { id, .. } => ("ledger", id),
    };
    [kind, id].join(" ")
}

fn words_of(f: Fail) -> String {
    match f {
        Fail::Refused(r) => [r.refused, r.because].join(": "),
        Fail::Error(why) => why,
    }
}

/// What waits for the human, as `bf waiting` says it.
fn waits_for_human(cx: &mut Cx, log: &[Value], out: &mut Pulse) {
    let ledger = crate::standing::ledger::peek_ledger(cx.project());
    let standing = crate::around::view::facts(cx).and_then(|mut g| {
        let st = own::standing(cx, &mut g)?;
        let lists = openlist::lists(&g, &st);
        let names = glossary::of(&g, &st, &lists, ledger.view.as_ref());
        Ok((st, names))
    });
    let (st, names) = match standing {
        Ok(both) => both,
        Err(f) => {
            out.faults.push(words_of(f));
            return;
        }
    };
    out.faults.extend(ledger.fault.clone());
    for w in waiting::waiting(&st, ledger.waits()) {
        out.waits.push(Waits {
            key: key_of(&w),
            what: waiting::sentence(&w, &names),
            whom: Whom::Human,
            since: waits_since(&w, &st, log),
            from: From::Said,
            landed: false,
        });
    }
}

// ---- the checks ----

/// One run, from a receipt or from a recorded remote check.
struct Run {
    at: u64,
    key: (String, bool, String),
    failed: bool,
    seconds: Option<f64>,
}

fn runs_of(receipts: &[Receipt], log: &[Value]) -> Vec<Run> {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let at = |v: &Value| v["at"].as_str().and_then(util::secs_of).unwrap_or(0);
    let mut runs: Vec<Run> = receipts
        .iter()
        .map(|r| Run {
            at: at(&r.v),
            key: (text(&r.v, "repo"), false, text(&r.v, "command")),
            failed: r.v["exit"].as_i64() != Some(0),
            seconds: r.v["seconds"].as_f64(),
        })
        .collect();
    let remote = log.iter().filter(|e| e["kind"] == events::REMOTE_CHECK);
    let remote = remote.filter(|e| !crate::facts::security::is_pass(e));
    runs.extend(remote.map(|e| Run {
        at: at(e),
        key: (text(e, "repo"), true, text(e, "name")),
        failed: e["result"] != PASSED,
        seconds: e["minutes"].as_f64().map(|m| m * 60.0),
    }));
    runs.sort_by_key(|r| r.at);
    runs
}

/// The words of the result of a remote check in the log.
pub const PASSED: &str = "passed";
pub const FAILED: &str = "failed";

fn checks_of(runs: Vec<Run>) -> Vec<Check> {
    let mut by: BTreeMap<(String, bool, String), Check> = BTreeMap::new();
    for r in runs {
        let (repo, remote, command) = r.key.clone();
        let c = by.entry(r.key).or_insert_with(|| Check {
            repo,
            command,
            remote,
            ..Check::default()
        });
        c.runs += 1;
        c.seconds += r.seconds.unwrap_or(0.0);
        c.untimed += usize::from(r.seconds.is_none());
        if r.failed {
            c.failed += 1;
            if c.streak == 0 {
                c.streak_since = r.at;
            }
            c.streak += 1;
        } else {
            c.streak = 0;
        }
    }
    by.into_values().collect()
}

/// The newest run of each check that stands, and of each that was recorded from a remote machine, by name: whether it
/// passed, and when. A check that never ran is not there.
pub(crate) fn last_runs(cx: &mut Cx) -> R<Value> {
    let log = cx.log_lines()?;
    let book = crate::state::checks::fold(&log);
    let receipts = cx.receipts()?;
    let at = |v: &Value| v["at"].as_str().unwrap_or("").to_string();
    let here = receipts.iter().filter_map(|r| {
        let check = book.of_receipt(r).ok()?;
        Some((check.name.clone(), r.v["exit"] == 0, at(&r.v)))
    });
    let remote = log.iter().filter(|e| e["kind"] == events::REMOTE_CHECK);
    let remote = remote.filter(|e| !crate::facts::security::is_pass(e));
    let remote = remote.filter_map(|e| {
        let name = e["name"].as_str()?.to_string();
        Some((name, e["result"] == PASSED, at(e)))
    });
    let mut last: BTreeMap<String, (bool, String)> = BTreeMap::new();
    for (name, passed, at) in here.chain(remote) {
        let run = last.entry(name).or_default();
        if at >= run.1 {
            *run = (passed, at);
        }
    }
    let rows = last
        .into_iter()
        .map(|(name, (passed, at))| json!({"name": name, "passed": passed, "at": at}));
    Ok(rows.collect())
}

// ---- the list of slowness ----

/// The lines of the list that say no time after: `- what | time | cause | what was done | time after`.
fn open_lines(text: &str) -> Vec<String> {
    let lines = text.lines().filter_map(|l| l.strip_prefix("- "));
    lines
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            l.split('|')
                .nth(4)
                .is_none_or(|after| after.trim().is_empty())
        })
        .map(str::to_string)
        .collect()
}

// ---- the whole ----

/// The pulse of the intent in hand. `afar` holds the hand-backs that only the remote has.
pub(crate) fn gather(cx: &mut Cx, afar: &BTreeMap<String, Afar>) -> R<Pulse> {
    let p = cx.project().clone();
    let log = cx.log_lines()?;
    let at = |e: &Value| e["at"].as_str().and_then(util::secs_of);
    let mut out = Pulse {
        now: util::now_secs(),
        began: log.first().and_then(at),
        many: p.repos.len() > 1,
        unchecked: reader::is_reader(&p),
        ..Pulse::default()
    };
    let open: Vec<jobs::Job> = jobs::list(&p)
        .0
        .into_iter()
        .filter(|j| jobs::is_open(&j.head))
        .collect();
    let backs = backs(&p, &open, afar);
    let back = |j: &&jobs::Job| backs.iter().any(|b| b.job.name == j.name);
    out.running = open
        .iter()
        .filter(|j| !back(j))
        .map(|j| j.name.clone())
        .collect();

    let list = fs::read_to_string(layout::slowness_file(&p.root)).ok();
    out.slowness = list.map(|text| open_lines(&text));

    let places = places(&p);
    out.finished = backs
        .iter()
        .flat_map(|b| unlanded_work(&places, b))
        .collect();
    for pl in &places {
        out.landed.push(landed_in(pl, out.began, &out.finished));
    }

    waits_for_human(cx, &log, &mut out);
    let finished = &out.finished;
    let of_jobs = backs.iter().map(|b| Waits {
        key: ["job", &b.job.name].join(" "),
        what: wait_of_job(b),
        whom: Whom::Lead,
        since: Some(b.since),
        from: b.from,
        landed: b.head.branch.is_some() || b.job.head.branch.is_some(),
    });
    let of_jobs = of_jobs.map(|w| Waits {
        landed: w.landed && !finished.iter().any(|f| w.key == ["job", &f.job].join(" ")),
        ..w
    });
    out.waits.extend(of_jobs);

    out.checks = checks_of(runs_of(&cx.receipts()?, &log));
    let commits = places.iter().filter_map(|pl| pl.refs.as_ref()?.newest);
    out.moved = commits.chain(log.last().and_then(at)).max();
    Ok(out)
}

fn landed_in(pl: &Place, began: Option<u64>, finished: &[Finished]) -> Landed {
    let dir = &pl.repo.path;
    let mut l = Landed {
        repo: pl.repo.name.clone(),
        trunk: pl.trunk.clone(),
        count: None,
        newest: Vec::new(),
        others: 0,
        steps: Vec::new(),
    };
    let (Some(refs), Some(trunk)) = (&pl.refs, pl.trunk_tip()) else {
        return l;
    };
    if let Some((count, newest)) = began.and_then(|b| landed_since(dir, trunk, b)) {
        l.count = Some(count);
        l.newest = newest;
        l.steps = began
            .and_then(|b| steps_since(dir, trunk, b))
            .unwrap_or_default();
    }
    let lacks = unlanded(dir, trunk);
    let told = |name: &str| {
        finished
            .iter()
            .any(|f| f.repo == l.repo && f.branch == name)
    };
    l.others = refs
        .tips
        .iter()
        .filter(|(name, _)| pl.state != Some(name.as_str()))
        .filter(|(name, tip)| lacks.contains(&tip.id) && !told(name))
        .count();
    l
}

// ---- the slow places ----

/// A slow place: what it is, since when, and the sentence that names the item and the number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slow {
    pub key: String,
    /// The start of this occurrence. A place that went away and came back has another one.
    pub since: u64,
    pub said: String,
}

/// The five slow places every watch looks for. `after` is the limit of the first, the second and the fourth, in
/// seconds.
pub fn slow_places(p: &Pulse, after: u64) -> Vec<Slow> {
    let late = |since: u64| p.now.saturating_sub(since) >= after;
    let span = |since: u64| span(p.now.saturating_sub(since));
    let mut out = Vec::new();
    let landing: Vec<&Finished> = p
        .finished
        .iter()
        .filter(|f| f.commits.is_some() && late(f.since))
        .collect();
    for f in &landing {
        out.push(Slow {
            key: ["landing", &f.job, &f.repo, &f.branch].join(" "),
            since: f.since,
            said: t(
                "around.slow.landing",
                &[
                    ("job", &f.job),
                    ("branch", &f.branch),
                    ("in", &in_repo(p, &f.repo)),
                    ("span", &span(f.since)),
                ],
            ),
        });
    }
    for w in &p.waits {
        let Some(since) = w.since.filter(|s| late(*s)) else {
            continue;
        };
        // The job of work that did not land is named already.
        if landing.iter().any(|f| w.key == ["job", &f.job].join(" ")) {
            continue;
        }
        out.push(Slow {
            key: ["wait", &w.key].join(" "),
            since,
            said: t(
                "around.slow.wait",
                &[("what", &w.what), ("span", &span(since))],
            ),
        });
    }
    for c in p.checks.iter().filter(|c| c.streak >= 2) {
        out.push(Slow {
            key: ["check", &c.repo, &c.command].join(" "),
            since: c.streak_since,
            said: t(
                "around.slow.check",
                &[
                    ("n", &c.streak.to_string()),
                    ("command", &c.command),
                    ("in", &in_repo(p, &c.repo)),
                ],
            ),
        });
    }
    if let Some(moved) = p.moved.filter(|m| !p.running.is_empty() && late(*m)) {
        out.push(Slow {
            key: "still".into(),
            since: moved,
            said: t(
                "around.slow.still",
                &[("span", &span(moved)), ("jobs", &p.running.join(", "))],
            ),
        });
    }
    if let Some((key, now, then)) = fell(p).filter(|_| !p.running.is_empty()) {
        let (now, then) = (now.to_string(), then.to_string());
        out.push(Slow {
            key: RATE.into(),
            // The hours move on with the clock, so an occurrence has no start of its own.
            since: 0,
            said: t(
                key,
                &[
                    ("now", &now),
                    ("then", &then),
                    ("jobs", &p.running.join(", ")),
                ],
            ),
        });
    }
    out
}

/// Whether the work of the last hour fell off: below half of the hour before it, or below a quarter of the busiest
/// hour. With it the commits of the last hour and of the hour it is held against.
fn fell(p: &Pulse) -> Option<(&'static str, usize, usize)> {
    let [now, before, ..] = p.hours().map(|h| h.commits);
    let busiest = p.busiest().map_or(0, |(h, _)| h.commits);
    if before >= FLOOR_BEFORE && now * 2 < before {
        Some(("around.slow.rate.before", now, before))
    } else if busiest >= FLOOR_BUSIEST && now * 4 < busiest {
        Some(("around.slow.rate.busiest", now, busiest))
    } else {
        None
    }
}

fn in_repo(p: &Pulse, repo: &str) -> String {
    if p.many && !repo.is_empty() {
        t("around.pulse.in", &[("repo", repo)])
    } else {
        String::new()
    }
}

// ---- the words ----

/// A length of time in words: minutes, then hours and minutes, then days and hours.
pub fn span(secs: u64) -> String {
    let (m, h, d) = (secs / 60, secs / 3600, secs / 86_400);
    let (key, a, b) = match (d, h) {
        (0, 0) => ("around.pulse.span.min", m, 0),
        (0, _) => ("around.pulse.span.hours", h, m % 60),
        _ => ("around.pulse.span.days", d, h % 24),
    };
    t(key, &[("a", &a.to_string()), ("b", &b.to_string())])
}

fn when(p: &Pulse, since: Option<u64>, from: From) -> String {
    let Some(since) = since else {
        return t("around.pulse.since.unknown", &[]);
    };
    let key = match from {
        From::Said => "around.pulse.since",
        From::File => "around.pulse.since.file",
        From::Commit => "around.pulse.since.commit",
    };
    let for_how_long = span(p.now.saturating_sub(since));
    t(
        key,
        &[("at", &util::rfc3339(since)), ("span", &for_how_long)],
    )
}

/// The numbers of the last hours, the newest first.
fn row(hours: &[Hour], of: fn(&Hour) -> usize) -> String {
    let all: Vec<String> = hours.iter().map(|h| of(h).to_string()).collect();
    all.join(", ")
}

/// The thing that waits the longest: what it is, since when, and where the time comes from.
struct Longest {
    what: String,
    since: u64,
    from: From,
}

impl Pulse {
    fn steps(&self) -> impl Iterator<Item = &Step> {
        self.landed.iter().flat_map(|l| &l.steps)
    }

    /// The commits of the trunks of all repositories in the last hours, the newest first.
    fn hours(&self) -> [Hour; HOURS] {
        last_hours(self.steps(), self.now)
    }

    fn busiest(&self) -> Option<(Hour, u64)> {
        busiest_hour(self.steps())
    }

    /// The oldest thing that is finished and not landed, or asked and not answered. What has no known start and
    /// work that landed do not count.
    fn longest(&self) -> Option<Longest> {
        let finished = self.finished.iter().filter(|f| f.commits.is_some());
        let finished = finished.map(|f| Longest {
            what: t(
                "around.pulse.longest.finished",
                &[
                    ("job", &f.job),
                    ("branch", &f.branch),
                    ("in", &in_repo(self, &f.repo)),
                    ("for", &waits_for(f)),
                ],
            ),
            since: f.since,
            from: f.from,
        });
        let asked = self.waits.iter().filter(|w| !w.landed).filter_map(|w| {
            Some(Longest {
                what: self.marked(w.what.clone()),
                since: w.since?,
                from: w.from,
            })
        });
        finished.chain(asked).min_by_key(|l| l.since)
    }

    fn longest_line(&self) -> String {
        match self.longest() {
            None => t("around.pulse.longest.none", &[]),
            Some(l) => {
                let since = when(self, Some(l.since), l.from);
                t(
                    "around.pulse.longest",
                    &[("since", &since), ("what", &l.what)],
                )
            }
        }
    }

    /// The counts of the last hours and the busiest one, once anything came to a trunk.
    fn hour_lines(&self) -> Vec<String> {
        let Some((most, until)) = self.busiest() else {
            return Vec::new();
        };
        let line = |key: &str, l: Option<&Landed>, hours: &[Hour]| {
            let at = l.map_or(String::new(), |l| in_repo(self, &l.repo));
            t(
                key,
                &[
                    ("trunk", l.map_or("", |l| &l.trunk)),
                    ("in", &at),
                    ("commits", &row(hours, |h| h.commits)),
                    ("merges", &row(hours, |h| h.merges)),
                ],
            )
        };
        let known = self.landed.iter().filter(|l| l.count.is_some());
        let mut out: Vec<String> = known
            .map(|l| {
                let hours = last_hours(l.steps.iter(), self.now);
                line("around.pulse.hours", Some(l), &hours)
            })
            .collect();
        if self.many {
            out.push(line("around.pulse.hours.all", None, &self.hours()));
        }
        out.push(t(
            "around.pulse.busiest",
            &[
                ("commits", &most.commits.to_string()),
                ("merges", &most.merges.to_string()),
                ("at", &util::rfc3339(until)),
            ],
        ));
        out
    }

    /// The five groups, one line each item, the open lines of the list of slowness when there is one, and the
    /// longest wait.
    pub fn text(&self) -> String {
        let mut out = Vec::new();
        let mut group = |key: &str, lines: Vec<String>| {
            out.push(t(key, &[]));
            if lines.is_empty() {
                out.push(["  ", &t("around.pulse.nothing", &[])].concat());
            }
            out.extend(lines.iter().map(|l| ["  ", l].concat()));
        };
        group("around.pulse.head.landed", self.landed_lines());
        group("around.pulse.head.finished", self.finished_lines());
        group("around.pulse.head.waits", self.wait_lines());
        group("around.pulse.head.checks", self.check_lines());
        let still = self.moved.map(|m| when(self, Some(m), From::Said));
        group("around.pulse.head.still", still.into_iter().collect());
        if let Some(open) = &self.slowness {
            group("around.pulse.head.slowness", open.clone());
        }
        out.push(self.longest_line());
        out.join("\n")
    }

    fn landed_lines(&self) -> Vec<String> {
        let mut out = self.hour_lines();
        for l in &self.landed {
            let trunk = [("trunk", l.trunk.as_str()), ("in", &in_repo(self, &l.repo))];
            match l.count {
                None => out.push(t("around.pulse.landed.unknown", &trunk)),
                Some(0) if !self.many => {}
                Some(n) => {
                    let n = n.to_string();
                    let parts = [trunk[0], trunk[1], ("n", n.as_str())];
                    out.push(t("around.pulse.landed.count", &parts));
                }
            }
            out.extend(l.newest.iter().map(|c| {
                [
                    "  ",
                    &[util::rfc3339(c.at), c.id.clone(), c.subject.clone()].join(" "),
                ]
                .concat()
            }));
        }
        out
    }

    fn finished_lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .finished
            .iter()
            .map(|f| {
                let (key, n) = match f.commits {
                    Some(n) => ("around.pulse.finished", n.to_string()),
                    None => ("around.pulse.finished.unknown", String::new()),
                };
                let parts = [
                    ("job", f.job.as_str()),
                    ("branch", &f.branch),
                    ("n", &n),
                    ("in", &in_repo(self, &f.repo)),
                    ("since", &when(self, Some(f.since), f.from)),
                    ("for", &waits_for(f)),
                ];
                t(key, &parts)
            })
            .collect();
        out.extend(self.landed.iter().filter(|l| l.others > 0).map(|l| {
            let parts = [
                ("n", l.others.to_string()),
                ("trunk", l.trunk.clone()),
                ("in", in_repo(self, &l.repo)),
            ];
            let parts: Vec<(&str, &str)> = parts.iter().map(|(k, v)| (*k, v.as_str())).collect();
            t("around.pulse.others", &parts)
        }));
        out
    }

    /// A line of something the log says, with the words of a machine that cannot check it.
    fn marked(&self, line: String) -> String {
        if self.unchecked {
            t("reader.marked", &[("line", &line)])
        } else {
            line
        }
    }

    fn wait_lines(&self) -> Vec<String> {
        let line = |w: &Waits| {
            let key = match w.whom {
                Whom::Human => "around.pulse.wait.human",
                Whom::Lead => "around.pulse.wait.lead",
            };
            let since = when(self, w.since, w.from);
            self.marked(t(key, &[("what", &w.what), ("since", &since)]))
        };
        self.waits
            .iter()
            .map(line)
            .chain(self.faults.iter().cloned())
            .collect()
    }

    fn check_lines(&self) -> Vec<String> {
        let line = |c: &Check| {
            let took = if c.untimed == c.runs {
                t("around.pulse.check.untimed", &[])
            } else {
                t("around.pulse.check.took", &[("time", &took(c.seconds))])
            };
            let key = if c.remote {
                "around.pulse.check.remote"
            } else {
                "around.pulse.check"
            };
            self.marked(t(
                key,
                &[
                    ("command", &c.command),
                    ("in", &in_repo(self, &c.repo)),
                    ("runs", &c.runs.to_string()),
                    ("took", &took),
                    ("failed", &c.failed.to_string()),
                ],
            ))
        };
        let mut out: Vec<String> = self.checks.iter().map(line).collect();
        if self.unchecked {
            out.push(t("around.pulse.check.elsewhere", &[]));
        }
        out
    }

    pub fn json(&self) -> Value {
        let time = |at: Option<u64>| at.map(util::rfc3339);
        let from = |f: From| match f {
            From::Said => "said",
            From::File => "file",
            From::Commit => "commit",
        };
        let hour = |h: &Hour| json!({"commits": h.commits, "merges": h.merges});
        let hours = |all: &[Hour]| all.iter().map(hour).collect::<Vec<_>>();
        json!({
            "at": util::rfc3339(self.now),
            "began": time(self.began),
            "checked": !self.unchecked,
            "landed": self.landed.iter().map(|l| json!({
                "repo": l.repo,
                "trunk": l.trunk,
                "count": l.count,
                "newest": l.newest.iter().map(|c| json!({
                    "commit": c.id, "at": util::rfc3339(c.at), "subject": c.subject,
                })).collect::<Vec<_>>(),
                "other_branches": l.others,
                "hours": l.count.map(|_| hours(&last_hours(l.steps.iter(), self.now))),
            })).collect::<Vec<_>>(),
            "hours": hours(&self.hours()),
            "busiest_hour": self.busiest().map(|(h, until)| json!({
                "commits": h.commits, "merges": h.merges, "until": util::rfc3339(until),
            })),
            "finished": self.finished.iter().map(|f| json!({
                "job": f.job,
                "repo": f.repo,
                "branch": f.branch,
                "commits": f.commits,
                "since": util::rfc3339(f.since),
                "since_from": from(f.from),
                "waits_for": f.waits_for,
            })).collect::<Vec<_>>(),
            "longest_wait": self.longest().map(|l| json!({
                "what": l.what,
                "since": util::rfc3339(l.since),
                "since_from": from(l.from),
            })),
            "waits": self.waits.iter().map(|w| json!({
                "what": w.what,
                "for": if w.whom == Whom::Human { "human" } else { "lead" },
                "since": time(w.since),
                "since_from": w.since.map(|_| from(w.from)),
            })).collect::<Vec<_>>(),
            "faults": self.faults,
            "checks": self.checks.iter().map(|c| json!({
                "repo": c.repo,
                "command": c.command,
                "remote": c.remote,
                "runs": c.runs,
                "failed": c.failed,
                "seconds": c.seconds,
                "runs_without_a_time": c.untimed,
                "failed_in_a_row": c.streak,
            })).collect::<Vec<_>>(),
            "moved": time(self.moved),
            "running": self.running,
            "slowness": self.slowness,
        })
    }
}

/// What finished work waits for, as the words that end its line.
fn waits_for(f: &Finished) -> String {
    match &f.waits_for {
        Some(what) => t("around.pulse.for", &[("what", what)]),
        None => t("around.pulse.for.unknown", &[]),
    }
}

/// How long runs took: seconds below two minutes, for a check may be short.
fn took(seconds: f64) -> String {
    if seconds < 120.0 {
        let s = format!("{seconds:.1}");
        t("around.pulse.span.secs", &[("a", &s)])
    } else {
        span(seconds as u64)
    }
}

/// The one line of the engine action `pulse`: the slow places that this caller was not told of yet.
pub(crate) fn untold(cx: &mut Cx, who: &Who) -> Option<String> {
    let new = watch::untold(cx, who).ok()?;
    watch::untold_line(&new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_is_said_in_two_units_at_most() {
        assert_eq!(span(59), "0 min");
        assert_eq!(span(35 * 60), "35 min");
        assert_eq!(span(2 * 3600 + 5 * 60), "2 h 5 min");
        assert_eq!(span(3 * 86_400 + 3600), "3 d 1 h");
    }

    /// This many commits at each minute, the first of them a merge.
    fn at_minutes(all: &[(u64, usize)]) -> Vec<Step> {
        let steps = |(m, many): &(u64, usize)| {
            let at = 1_000_000 + m * 60;
            (0..*many).map(move |n| Step { at, merge: n == 0 })
        };
        all.iter().flat_map(steps).collect()
    }

    fn hour(commits: usize, merges: usize) -> Hour {
        Hour { commits, merges }
    }

    #[test]
    fn the_hours_are_counted_back_from_now_and_the_busiest_begins_anywhere() {
        let steps = at_minutes(&[(0, 9), (50, 5), (70, 6), (109, 1), (200, 2), (299, 3)]);
        let now = 1_000_000 + 300 * 60;
        let hours = last_hours(steps.iter(), now);
        assert_eq!(hours, [hour(3, 1), hour(2, 1), hour(0, 0), hour(7, 2)]);
        // From minute 0 to 50 there are 14, and an hour is over when 60 minutes have passed.
        let (most, until) = busiest_hour(steps.iter()).unwrap();
        assert_eq!((most, until), (hour(14, 2), 1_000_000 + 50 * 60));
        assert_eq!(busiest_hour([].iter()), None);
        let apart = at_minutes(&[(0, 4), (60, 4)]);
        assert_eq!(busiest_hour(apart.iter()).unwrap().0, hour(4, 1));
    }

    #[test]
    fn a_streak_is_the_failed_runs_at_the_end() {
        let run = |at, failed| Run {
            at,
            key: ("r".into(), false, "make".into()),
            failed,
            seconds: Some(2.0),
        };
        let all = vec![run(1, true), run(2, false), run(3, true), run(4, true)];
        let c = &checks_of(all)[0];
        assert_eq!((c.runs, c.failed, c.streak, c.streak_since), (4, 3, 2, 3));
        assert_eq!(c.seconds, 8.0);
        let c = &checks_of(vec![run(1, true), run(2, true), run(3, false)])[0];
        assert_eq!(c.streak, 0);
    }
}
