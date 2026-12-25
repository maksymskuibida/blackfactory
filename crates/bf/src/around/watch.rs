//! The watch: the pulse, waiting for a slow place. A session starts it in the background, and it ends when a slow
//! place shows that the session was not told of yet, or when the time is up. Each session has its own watch, with
//! a mark that names its process and a memory of what was told.

use crate::around::actions::{self, Ran};
use crate::around::hooktable::{self, Action, Call, End};
use crate::around::pulse::{self, Afar, Pulse, Slow};
use crate::around::wake::{self, Last};
use crate::context::caller::who::{under_another, Who};
use crate::events::hooklog;
use crate::gitx::{self, How};
use crate::refusal::{Fail, R};
use crate::remote::Factory;
use crate::session::proc;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::{jobs, reader, util};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Whether an entry for the event `watch` can be registered.
pub const OFFERED: bool = true;

/// How long a watch waits and how long a slow place takes, when nobody names another time, in minutes.
pub const MINUTES: f64 = 15.0;
/// How long a watch lives that ends for a slow place alone. Harnesses that limit a background command do so after about
/// two hours, and a watch has to end by itself before that.
pub const LIFE: f64 = 100.0;
pub const SLOW_AFTER: f64 = 20.0;

/// The time between two looks, and between two reads of the mark while it waits.
const LOOK: Duration = Duration::from_secs(30);
const MARK_LOOK: Duration = Duration::from_millis(500);
/// A watch with `--remote` fetches at its first look and at every fifth one after it.
const FETCH_EVERY: usize = 5;
/// The longest a fetch of all repositories may take.
const FETCH_LIMIT: Duration = Duration::from_secs(60);
/// The longest a command of the project's own rules may run.
fn rule_limit() -> Duration {
    // A test build may be told a shorter one.
    #[cfg(feature = "test_seam")]
    if let Some(ms) = std::env::var("BF_TEST_RULE_LIMIT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(20)
}
/// How long after its own end a watch may still be at its last look, in seconds.
const LAST_LOOK_SECS: u64 = 300;
/// How long the memory of a caller with no watch is kept, in seconds.
const KEEP_TOLD_SECS: u64 = 30 * 86_400;

/// The start of the key of a slow place that a rule of the project named.
const RULE: &str = "rule:";

/// What ends a watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wakes {
    /// A slow place, and the time. For a session that nothing else wakes by the clock.
    Time,
    /// A slow place alone. A scheduled task wakes the session each time this many minutes have passed, and the time of
    /// the watch is only how long it lives.
    Slow { every: u64 },
}

pub struct Ask {
    pub wakes: Wakes,
    pub minutes: f64,
    pub slow_after: f64,
    pub remote: bool,
}

/// Why a watch ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Slow(Vec<Slow>),
    /// The time is up. What is still slow and was told before goes with it.
    Time(Vec<Slow>),
    /// The same session started another watch.
    TakenOver,
}

pub struct Report {
    pub ended: Ended,
    pub wakes: Wakes,
    pub minutes: f64,
    pub pulse: Pulse,
    pub reminders: Vec<String>,
    /// Commands that failed or ran too long, a failed fetch and what the remote holds.
    pub notes: Vec<String>,
}

// ---- the mark and the memory ----

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Mark {
    /// Another one for each watch, so that a watch sees when its place was taken.
    token: String,
    session: String,
    agent: String,
    pid: i32,
    started: String,
    /// The second at which the time is up.
    ends: u64,
    /// When the process started. A mark of an older engine has none.
    #[serde(default)]
    start: i64,
}

/// One slow place that was told: which occurrence of it, and when it was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Told {
    since: u64,
    at: u64,
}

type Memory = BTreeMap<String, Told>;

/// The folder of the marks: with the key in the state folder of the intent, else in the local folder of the
/// project, which git does not carry.
pub(super) fn folder(p: &Project) -> PathBuf {
    if reader::is_reader(p) {
        p.layout.intent_bf().join("watch")
    } else {
        p.intent_state_file("watch")
    }
}

/// The name of a caller's files. A caller with no session is told apart by the shell it runs in.
pub(super) fn name_of(who: &Who) -> String {
    let session = match who.session.as_str() {
        // SAFETY: the call takes nothing and cannot fail.
        "" => format!("unknown-{}", unsafe { libc::getppid() }),
        s => s.to_string(),
    };
    let name = match who.agent.as_str() {
        "" => session,
        agent => [&session, agent].join("-"),
    };
    match hooktable::safe_name(&name) {
        Some(n) => n.to_string(),
        None => util::sha256_hex(name.as_bytes()),
    }
}

pub(super) fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

pub(super) fn write<T: Serialize>(file: &Path, value: &T) -> R<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    util::atomic_write(file, serde_json::to_string(value)?.as_bytes())?;
    Ok(())
}

fn runs(pid: i32) -> bool {
    // SAFETY: signal 0 sends nothing and only asks whether the process is there.
    let there = pid > 0 && unsafe { libc::kill(pid, 0) } == 0;
    there || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) && pid > 0
}

/// Whether the process of this number is the one that started then. The clock that the start is reckoned from can
/// move by a second.
pub(super) fn same_process(pid: i32, start: i64) -> bool {
    let now = u32::try_from(pid).ok().and_then(proc::info);
    runs(pid) && (start == 0 || now.is_none_or(|i| (i.start - start).abs() <= 2))
}

/// A mark whose process is gone is no watch. Neither is one that should have ended long ago: its number belongs
/// to another process by now.
fn is_live(m: &Mark) -> bool {
    same_process(m.pid, m.start) && util::now_secs() <= m.ends.saturating_add(LAST_LOOK_SECS)
}

const MARK: &str = ".mark.json";
const TOLD: &str = ".told.json";

/// The marks of the intent, each with its file.
fn marks(p: &Project) -> Vec<(PathBuf, Mark)> {
    let files = fs::read_dir(folder(p)).into_iter().flatten().flatten();
    files
        .map(|e| e.path())
        .filter(|f| f.to_string_lossy().ends_with(MARK))
        .filter_map(|f| Some((f.clone(), read(&f)?)))
        .collect()
}

/// A watch in hand. Dropping it takes its mark away, unless another watch took the place.
struct Held<'a> {
    p: &'a Project,
    who: &'a Who,
    file: PathBuf,
    last: Last,
}

impl<'a> Held<'a> {
    fn take(p: &'a Project, who: &'a Who, minutes: f64) -> R<Held<'a>> {
        for (file, mark) in marks(p) {
            if !is_live(&mark) {
                let _ = fs::remove_file(file);
            }
        }
        forget_old(p);
        let file = folder(p).join([&name_of(who), MARK].concat());
        let token = util::random_hex(8)?;
        let ends = util::now_secs().saturating_add((minutes * 60.0) as u64);
        let pid = std::process::id();
        let last = Last {
            token: token.clone(),
            pid: pid as i32,
            start: proc::info(pid).map_or(0, |i| i.start),
            seen: util::now_secs(),
            ended: None,
            lived_out: false,
        };
        let mark = Mark {
            token,
            session: who.session.clone(),
            agent: who.agent.clone(),
            pid: last.pid,
            started: util::now(),
            ends,
            start: last.start,
        };
        write(&file, &mark)?;
        wake::note_watch(p, who, &last);
        Ok(Held { p, who, file, last })
    }

    /// Notes a look, so that a watch that is killed leaves the time at which it still ran.
    fn looked(&mut self) {
        if !self.taken_over() {
            self.last.seen = util::now_secs();
            wake::note_watch(self.p, self.who, &self.last);
        }
    }

    /// Whether the mark is no longer this watch's. A newer watch that ended already took its own mark away, so no
    /// mark says the same.
    fn taken_over(&self) -> bool {
        read::<Mark>(&self.file).is_none_or(|m| m.token != self.last.token)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if !self.taken_over() {
            // It ends by itself, which one that is killed cannot say.
            self.last.ended = Some(util::now_secs());
            wake::note_watch(self.p, self.who, &self.last);
            let _ = fs::remove_file(&self.file);
        }
    }
}

/// Takes away the memory of callers that were not told anything for a long time.
fn forget_old(p: &Project) {
    for e in fs::read_dir(folder(p)).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|m| m.elapsed().is_ok_and(|d| d.as_secs() > KEEP_TOLD_SECS));
        let path = e.path();
        let name = path.to_string_lossy();
        if old && (name.ends_with(TOLD) || name.ends_with(wake::LAST)) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// The slow places that are new to this memory, which then holds them as told at `now`. One is told again after
/// `after` seconds, or when it is another occurrence. `gone` says whether a place that does not show now went
/// away, so that it is new when it comes back.
fn news(
    memory: &mut Memory,
    slow: &[Slow],
    after: u64,
    now: u64,
    gone: &dyn Fn(&str) -> bool,
) -> Vec<Slow> {
    let shows: BTreeSet<&str> = slow.iter().map(|s| s.key.as_str()).collect();
    memory.retain(|key, _| shows.contains(key.as_str()) || !gone(key));
    let mut out = Vec::new();
    for s in slow {
        let had = memory.get(&s.key);
        let known = had.is_some_and(|h| h.since == s.since && now.saturating_sub(h.at) < after);
        if !known {
            let told = Told {
                since: s.since,
                at: now,
            };
            memory.insert(s.key.clone(), told);
            out.push(s.clone());
        }
    }
    out
}

/// `news` against the memory on disk of this caller.
fn told_now(
    p: &Project,
    who: &Who,
    slow: &[Slow],
    after: u64,
    gone: &dyn Fn(&str) -> bool,
) -> R<Vec<Slow>> {
    let file = folder(p).join([&name_of(who), TOLD].concat());
    let before: Memory = read(&file).unwrap_or_default();
    let mut memory = before.clone();
    let new = news(&mut memory, slow, after, util::now_secs(), gone);
    if memory != before {
        write(&file, &memory)?;
    }
    Ok(new)
}

fn seconds(minutes: f64) -> u64 {
    (minutes * 60.0) as u64
}

/// The default slow places this caller was not told of yet, for the engine action `pulse`. It tells of them now.
pub(crate) fn untold(cx: &mut Cx, who: &Who) -> R<Vec<Slow>> {
    let after = seconds(SLOW_AFTER);
    let pulse = pulse::gather(cx, &BTreeMap::new())?;
    let slow = pulse::slow_places(&pulse, after);
    // It sees neither the project's rules nor the remote, so it cannot say that a place went away.
    told_now(cx.project(), who, &slow, after, &|_| false)
}

/// Whether a job is open with no hand-back and no lead watches the build. `None` for a caller under another and on
/// a machine without the key: the checklist then says nothing.
pub(crate) fn nobody_watches(cx: &mut Cx, who: &Who) -> Option<bool> {
    let p = cx.project().clone();
    if !p.layout.has_intent() || reader::is_reader(&p) {
        return None;
    }
    let runs = |j: &jobs::Job| j.handback.is_none() && jobs::is_open(&j.head);
    if !jobs::list(&p).0.iter().any(runs) {
        return Some(false);
    }
    if under_another(cx, who) {
        return None;
    }
    let live: Vec<Mark> = marks(&p).into_iter().map(|(_, m)| m).collect();
    let by_a_lead = live.iter().filter(|m| is_live(m)).any(|m| {
        let who = Who {
            session: m.session.clone(),
            agent: m.agent.clone(),
            ..Who::default()
        };
        !under_another(cx, &who)
    });
    Some(!by_a_lead)
}

// ---- the project's own rules ----

/// What the rules of the project said at one look.
#[derive(Default)]
struct Ruled {
    slow: Vec<Slow>,
    /// The commands that failed or ran too long.
    notes: Vec<String>,
    /// The rules whose command ran well, so that a place it no longer names went away.
    asked: BTreeSet<String>,
    reminders: Vec<String>,
    /// The entries that end once they have spoken, when this look is reported.
    once: Vec<String>,
}

/// The key of a line of a rule: its numbers count as one, because "31 minutes" is the same place as "30 minutes".
fn line_key(id: &str, line: &str, again: usize) -> String {
    let is_number = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        let digit = |c: char| c.is_ascii_digit();
        w.starts_with(digit) && w.ends_with(digit) && w.parse::<f64>().is_ok()
    };
    let words = line.split_whitespace();
    let words: Vec<&str> = words.map(|w| if is_number(w) { "#" } else { w }).collect();
    let hash = util::sha256_hex(words.join(" ").as_bytes());
    format!("{RULE}{id} {} {again}", &hash[..16])
}

fn rules(cx: &mut Cx, who: &Who) -> Ruled {
    let p = cx.project().clone();
    let mut out = Ruled::default();
    // A machine without the key shows the reminders and runs no command.
    let reader = reader::is_reader(&p);
    let mut entries = if reader {
        hooklog::shown_on_reader(&p.root)
    } else {
        hooktable::entries(&p.state_dir())
    };
    entries.retain(|e| e.event == hooktable::WATCH);
    if entries.is_empty() {
        return out;
    }
    let intent = [p.space(), p.intent()].join("/");
    let call = Call {
        event: hooktable::WATCH,
        session: &who.session,
        agent: &who.agent,
        role: &who.role,
        intent: &intent,
        ..Call::default()
    };
    for e in super::chosen::chosen(cx, &entries, &call) {
        let mut spoke = true;
        match &e.action {
            Action::Reminder { text } => out.reminders.push(reader::mark(&p, text)),
            Action::Command { argv } => {
                let env = [
                    ("BF_HOOK_EVENT", hooktable::WATCH),
                    ("BF_SESSION", who.session.as_str()),
                    ("BF_INTENT", intent.as_str()),
                ];
                let until = Instant::now() + rule_limit();
                let (ran, well) = actions::run_checked(argv, &p.root, &env, until);
                let named = [("id", e.id.as_str()), ("command", argv.as_str())];
                spoke = false;
                match ran {
                    Ran::Stopped => out.notes.push(t("around.watch.rule.stopped", &named)),
                    _ if !well => out.notes.push(t("around.watch.rule.failed", &named)),
                    ran => {
                        out.asked.insert(e.id.clone());
                        let Ran::Said(text) = ran else { continue };
                        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                            let n = seen.entry(line_key(&e.id, line, 0)).or_default();
                            *n += 1;
                            out.slow.push(Slow {
                                key: line_key(&e.id, line, *n),
                                since: 0,
                                said: line.to_string(),
                            });
                            spoke = true;
                        }
                    }
                }
            }
            _ => spoke = false,
        }
        if spoke && e.end == End::Once {
            out.once.push(e.id.clone());
        }
    }
    out
}

/// Ends the entries that speak once and have spoken.
fn end_spoken(p: &Project, ids: &[String]) {
    if reader::is_reader(p) {
        ids.iter()
            .for_each(|id| hooklog::fired_on_reader(&p.root, id));
    } else {
        let why = |id: &String| (id.clone(), t("rebuild.hooks.why.once", &[]));
        crate::context::hook_table::end(p, &ids.iter().map(why).collect::<Vec<_>>());
    }
}

// ---- the remote ----

/// What the last fetch found: the hand-backs that are not here, and the lines for the report.
#[derive(Default)]
struct Seen {
    afar: BTreeMap<String, Afar>,
    notes: Vec<String>,
}

/// Every repository of the project and the one that holds the factory, each once, with the remote it comes from.
fn remotes(p: &Project) -> Vec<(PathBuf, String)> {
    let factory = Factory::open(p).ok().flatten().map(|f| f.top);
    let dirs = p.repos.iter().map(|r| r.path.clone()).chain(factory);
    let mut seen = BTreeSet::new();
    dirs.filter(|d| seen.insert(fs::canonicalize(d).unwrap_or_else(|_| d.clone())))
        .filter_map(|d| Some((d.clone(), gitx::remote_of(&d)?)))
        .collect()
}

/// Fetches the branches of one remote into the names a fetch keeps them under, and moves nothing else.
fn fetch(dir: &Path, remote: &str) -> Result<(), String> {
    let spec = format!("+refs/heads/*:refs/remotes/{remote}/*");
    let args = [
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=30",
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-recurse-submodules",
        remote,
        &spec,
    ];
    let how = How {
        remote: true,
        ..How::default()
    };
    match gitx::run_how(dir, &args, how) {
        Ok(o) if o.ok => Ok(()),
        Ok(o) => Err(o.stderr.lines().last().unwrap_or("").to_string()),
        Err(Fail::Error(why)) => Err(why),
        Err(Fail::Refused(r)) => Err(r.because),
    }
}

/// Fetches every remote at once and waits for all of them within one limit. A failure is a line of the report.
fn fetch_all(from: &[(PathBuf, String)]) -> Vec<String> {
    let until = Instant::now() + FETCH_LIMIT;
    let running: Vec<_> = from
        .iter()
        .map(|(dir, remote)| {
            let (send, got) = std::sync::mpsc::channel();
            let (dir, name) = (dir.clone(), remote.clone());
            std::thread::spawn(move || send.send(fetch(&dir, &name)));
            (remote, got)
        })
        .collect();
    let failed = |(remote, got): (&String, std::sync::mpsc::Receiver<Result<(), String>>)| {
        let left = until.saturating_duration_since(Instant::now());
        let why = match got.recv_timeout(left) {
            Ok(Ok(())) => return None,
            Ok(Err(why)) => why,
            Err(_) => t("around.watch.fetch.slow", &[]),
        };
        Some(t(
            "around.watch.fetch.failed",
            &[("remote", remote), ("why", &why)],
        ))
    };
    running.into_iter().filter_map(failed).collect()
}

/// Looks at the remote: fetches, then counts the branches and the hand-backs there.
fn look_afar(p: &Project) -> Seen {
    let from = remotes(p);
    let mut out = Seen::default();
    if from.is_empty() {
        out.notes.push(t("around.watch.fetch.none", &[]));
        return out;
    }
    out.notes = fetch_all(&from);
    let branches: usize = from.iter().map(|(d, r)| tips(d, r).0).sum();
    let found = handbacks_afar(p).unwrap_or_default();
    let missing = |name: &&String| !p.layout.handbacks_dir().join(name).is_file();
    let new: Vec<String> = found.keys().filter(missing).cloned().collect();
    let (h, b) = (found.len().to_string(), branches.to_string());
    out.notes.push(t(
        "around.watch.remote",
        &[("handbacks", &h), ("branches", &b)],
    ));
    if !new.is_empty() {
        let names = new.join(", ");
        out.notes
            .push(t("around.watch.remote.new", &[("names", &names)]));
    }
    out.afar = found;
    out
}

/// The branches a remote had at the last fetch: how many, and the commits at their tips.
fn tips(dir: &Path, remote: &str) -> (usize, BTreeSet<String>) {
    let below = format!("refs/remotes/{remote}/");
    let args = ["for-each-ref", "--format=%(objectname) %(symref)", &below];
    let Some(out) = gitx::run(dir, &args, &[]).ok().filter(|o| o.ok) else {
        return (0, BTreeSet::new());
    };
    let own: Vec<&str> = out.stdout.lines().map(str::trim).collect();
    let own: Vec<&&str> = own.iter().filter(|l| !l.contains(' ')).collect();
    (own.len(), own.iter().map(|l| l.to_string()).collect())
}

/// The hand-backs of the intent on the branches of the factory's remote, each from the branch that changed it last.
fn handbacks_afar(p: &Project) -> Option<BTreeMap<String, Afar>> {
    let f = Factory::open(p).ok()??;
    let remote = gitx::remote_of(&f.top)?;
    let folder = p.layout.handbacks_dir();
    let folder = folder.strip_prefix(&p.root).ok()?.to_string_lossy();
    let folder = [f.prefix.as_str(), &folder, "/"].concat();
    let ask = |args: &[&str]| gitx::run(&f.top, args, &[]).ok().filter(|o| o.ok);
    let mut found: BTreeMap<String, Afar> = BTreeMap::new();
    let mut read = BTreeSet::new();
    for tip in tips(&f.top, &remote).1 {
        let Some(list) = ask(&["ls-tree", &tip, "--", &folder]) else {
            continue;
        };
        for line in list.stdout.lines() {
            let Some((about, path)) = line.split_once('\t') else {
                continue;
            };
            let name = path.rsplit('/').next().unwrap_or("");
            // Most branches carry the same files: each one is read once.
            if !jobs::is_name(name) || !read.insert((name.to_string(), about.to_string())) {
                continue;
            }
            let blob = about.rsplit(' ').next().unwrap_or("");
            let Some(text) = ask(&["cat-file", "blob", blob]) else {
                continue;
            };
            let when = ask(&["log", "-1", "--format=%ct", &tip, "--", path]);
            let at = when.and_then(|o| o.stdout.parse().ok()).unwrap_or(0);
            if found.get(name).is_none_or(|had| had.at < at) {
                let text = text.stdout;
                found.insert(name.to_string(), Afar { text, at });
            }
        }
    }
    Some(found)
}

// ---- the wait ----

/// Watches until a slow place shows that this caller was not told of, or until the time is up.
pub(crate) fn run(cx: &mut Cx, who: &Who, ask: &Ask) -> R<Report> {
    let p = cx.project().clone();
    let every = match ask.wakes {
        Wakes::Time => None,
        Wakes::Slow { every } => Some(every),
    };
    wake::keep(cx, who, every)?;
    let mut held = Held::take(&p, who, ask.minutes)?;
    let started = Instant::now();
    let long = Duration::try_from_secs_f64(ask.minutes * 60.0).unwrap_or(Duration::MAX);
    let left = || long.saturating_sub(started.elapsed());
    let after = seconds(ask.slow_after);
    let mut afar = Seen::default();
    // What went wrong at any look is named once in the report.
    let mut wrong: BTreeSet<String> = BTreeSet::new();
    let mut last = Pulse::default();
    let mut looks = 0usize;
    loop {
        let look = looks;
        looks += 1;
        if ask.remote && look.is_multiple_of(FETCH_EVERY) {
            afar = look_afar(&p);
        }
        let ending = left().is_zero();
        let found = cx.renew().and_then(|_| pulse::gather(cx, &afar.afar));
        match found {
            Ok(found) => last = found,
            // A log or a record that somebody writes at this moment reads at the next look.
            Err(f) if ending || look == 0 => return Err(f),
            Err(_) => {}
        }
        let ruled = rules(cx, who);
        wrong.extend(ruled.notes);
        let slow = [pulse::slow_places(&last, after), ruled.slow].concat();
        let gone = |key: &str| match key.strip_prefix(RULE) {
            Some(rest) => rest
                .split(' ')
                .next()
                .is_some_and(|id| ruled.asked.contains(id)),
            // The hours move with the clock, so the rate can cross its limit many times in a few minutes. Only the
            // time makes it new.
            None => key != pulse::RATE,
        };
        if held.taken_over() {
            return Ok(report(Ended::TakenOver, ask, last, vec![], vec![]));
        }
        let new = told_now(&p, who, &slow, after, &gone)?;
        let ended = match (new.is_empty(), ending) {
            (false, _) => Ended::Slow(new),
            (true, true) => {
                held.last.lived_out = every.is_some();
                Ended::Time(slow)
            }
            (true, false) => {
                held.looked();
                wait(&held, left().min(LOOK));
                continue;
            }
        };
        end_spoken(&p, &ruled.once);
        let notes = wrong.into_iter().chain(afar.notes).collect();
        return Ok(report(ended, ask, last, ruled.reminders, notes));
    }
}

/// Waits this long, or until another watch of the same caller takes the place.
fn wait(held: &Held, long: Duration) {
    let until = Instant::now() + long;
    while Instant::now() < until && !held.taken_over() {
        std::thread::sleep(MARK_LOOK.min(until.saturating_duration_since(Instant::now())));
    }
}

fn report(
    ended: Ended,
    ask: &Ask,
    pulse: Pulse,
    reminders: Vec<String>,
    notes: Vec<String>,
) -> Report {
    Report {
        ended,
        wakes: ask.wakes,
        minutes: ask.minutes,
        pulse,
        reminders,
        notes,
    }
}

// ---- the words ----

fn joined(slow: &[Slow]) -> String {
    let said: Vec<&str> = slow.iter().map(|s| s.said.as_str()).collect();
    said.join(" ")
}

/// The line of the engine action `pulse`.
pub(crate) fn untold_line(slow: &[Slow]) -> Option<String> {
    (!slow.is_empty()).then(|| t("around.watch.slow", &[("what", &joined(slow))]))
}

/// What to do at a wake, whatever ended the watch: look how the build goes, and look for a rule worth keeping.
fn wake_words() -> String {
    t("around.watch.wake", &[])
}

impl Report {
    /// Why the watch ended, in one line.
    pub fn reason(&self) -> String {
        let span = pulse::span(seconds(self.minutes));
        match &self.ended {
            Ended::Slow(s) => t("around.watch.slow", &[("what", &joined(s))]),
            Ended::Time(s) => {
                let key = match s.is_empty() {
                    true => "around.watch.time",
                    false => "around.watch.time.told",
                };
                let said = t(key, &[("span", &span), ("what", &joined(s))]);
                match self.wakes {
                    Wakes::Time => said,
                    Wakes::Slow { .. } => [said, t("around.watch.time.slow", &[])].join(" "),
                }
            }
            Ended::TakenOver => t("around.watch.taken_over", &[]),
        }
    }

    /// The reason, then the pulse and what goes with it.
    pub fn text(&self) -> String {
        let mut out = vec![self.reason()];
        if self.ended != Ended::TakenOver {
            out.push(self.pulse.text());
            out.extend(self.notes.iter().cloned());
            out.extend(self.reminders.iter().cloned());
        }
        out.push(wake_words());
        out.join("\n")
    }

    pub fn json(&self) -> Value {
        let (ended, slow) = match &self.ended {
            Ended::Slow(s) => ("slow", s.as_slice()),
            Ended::Time(s) => ("time", s.as_slice()),
            Ended::TakenOver => ("taken-over", &[][..]),
        };
        json!({
            "ended": ended,
            "reason": self.reason(),
            "next": wake_words(),
            "slow": slow.iter().map(|s| s.said.clone()).collect::<Vec<_>>(),
            "reminders": self.reminders,
            "notes": self.notes,
            "pulse": self.pulse.json(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slow(key: &str, since: u64) -> Slow {
        Slow {
            key: key.into(),
            since,
            said: key.into(),
        }
    }

    #[test]
    fn a_place_is_told_once_and_again_after_the_same_time_or_when_it_came_back() {
        let mut m = Memory::new();
        let keys = |v: Vec<Slow>| v.into_iter().map(|s| s.key).collect::<Vec<_>>();
        let all = |_: &str| true;
        let a = [slow("a", 5)];
        assert_eq!(keys(news(&mut m, &a, 100, 1000, &all)), ["a"]);
        assert!(news(&mut m, &a, 100, 1099, &all).is_empty());
        assert_eq!(keys(news(&mut m, &a, 100, 1100, &all)), ["a"]);
        // Another start is another occurrence, also when nobody saw it go.
        let b = [slow("a", 6)];
        assert_eq!(keys(news(&mut m, &b, 100, 1101, &all)), ["a"]);
        // One that was seen to go is new when it comes back.
        assert!(news(&mut m, &[], 100, 1102, &all).is_empty());
        assert_eq!(keys(news(&mut m, &b, 100, 1103, &all)), ["a"]);
        // One that nobody could look for did not go.
        assert!(news(&mut m, &[], 100, 1104, &|_| false).is_empty());
        assert!(news(&mut m, &b, 100, 1105, &all).is_empty());
    }

    #[test]
    fn a_line_of_a_rule_is_one_place_whatever_its_numbers() {
        let key = |line| line_key("H-1", line, 1);
        assert_eq!(key("main is 31 minutes old"), key("main is 32 minutes old"));
        assert_eq!(key("load 3.5, up"), key("load 4.25, up"));
        assert_ne!(key("worker-1 is quiet"), key("worker-2 is quiet"));
        assert_ne!(line_key("H-1", "x", 1), line_key("H-1", "x", 2));
    }
}
