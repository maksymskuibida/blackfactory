//! What wakes a lead while a build runs: its watch, and a scheduled task of the harness. Both can be gone without a
//! word. A harness that limits background commands ends a watch without waking anybody, and so does a machine that
//! restarts. So each session keeps a note of its last watch and of the scheduled task that wakes it, beside the mark
//! of the watch, and a line says when one of them is gone. It refuses nothing.
//!
//! The engine cannot make a scheduled task, because that is a tool of the harness. It only keeps the interval that the
//! session names with `bf watch --wake slow --every N`, and one entry on the cleanup list when the last job is closed.

use super::cleanup::{self, State};
use super::watch::{folder, name_of, read, same_process, write};
use crate::context::caller::who::Who;
use crate::flowcmd::numbered;
use crate::reader::is_reader;
use crate::refusal::R;
use crate::standing::own;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::{hook, jobs, util};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// How long after a watch ended by itself a new one is waited for, in seconds.
const RESTART_SECS: u64 = 5 * 60;
/// How long after the same line it is said again, and how much longer than its interval a scheduled wake may take, in
/// seconds.
const AGAIN_SECS: u64 = 15 * 60;

pub(super) const LAST: &str = ".last.json";
const WAKE: &str = ".wake.json";

/// The last watch of a caller. Only the watch itself writes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Last {
    /// The token of its mark.
    pub token: String,
    pub pid: i32,
    /// When its process started, so that another program with the same number is not taken for it.
    pub start: i64,
    /// Its last look.
    pub seen: u64,
    /// When it ended by itself. One that was killed has none.
    pub ended: Option<u64>,
    /// It ended because its time was up, and a scheduled task wakes the session by the clock.
    #[serde(default)]
    pub lived_out: bool,
}

/// The scheduled task that wakes a caller, and what the caller was told.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Wake {
    /// The session, for the entry on the cleanup list.
    session: String,
    /// The interval of the task in minutes, while the session says that there is one.
    every: Option<u64>,
    /// The last prompt that reached the session, or when the interval was named.
    prompted: u64,
    /// The entry on the cleanup list was made for this task.
    listed: bool,
    /// The watch whose end was told last, and when.
    told: Option<(String, u64)>,
}

fn file(p: &Project, who: &Who, end: &str) -> PathBuf {
    folder(p).join([&name_of(who), end].concat())
}

pub(super) fn note_watch(p: &Project, who: &Who, last: &Last) {
    let _ = write(&file(p, who, LAST), last);
}

/// The open jobs with no hand-back.
fn running(p: &Project) -> usize {
    let runs = |j: &&jobs::Job| j.handback.is_none() && jobs::is_open(&j.head);
    jobs::list(p).0.iter().filter(runs).count()
}

/// The command that starts the watch again as this caller had it.
fn command(wake: &Wake) -> String {
    match wake.every {
        Some(n) => t("around.wake.command.slow", &[("every", &n.to_string())]),
        None => t("around.wake.command.time", &[]),
    }
}

/// That the watch of this caller is gone and none runs, with the token of that watch. Nothing while no job is open, and
/// nothing to one that never had a watch.
fn gone(p: &Project, who: &Who, wake: &Wake) -> Option<(String, String)> {
    let last: Last = read(&file(p, who, LAST))?;
    let jobs = running(p);
    if jobs == 0 {
        return None;
    }
    let (since, key) = match last.ended {
        None if same_process(last.pid, last.start) => return None,
        None => (last.seen, "around.wake.killed"),
        // The scheduled task wakes the session, which then starts the watch again.
        Some(_) if last.lived_out && wake.every.is_some() => return None,
        Some(at) if util::now_secs() < at.saturating_add(RESTART_SECS) => return None,
        Some(at) => (at, "around.wake.ended"),
    };
    let (since, n) = (util::rfc3339(since), jobs.to_string());
    let of = [
        ("since", since.as_str()),
        ("jobs", &n),
        ("command", &command(wake)),
    ];
    Some((last.token, t(key, &of)))
}

/// The line for data, which tells nobody anything.
pub(crate) fn peek(p: &Project, who: &Who) -> Option<String> {
    if !p.layout.has_intent() {
        return None;
    }
    let wake: Wake = read(&file(p, who, WAKE)).unwrap_or_default();
    gone(p, who, &wake).map(|(_, said)| said)
}

/// The line for the session, once, and again after a quarter of an hour while it still holds.
pub(crate) fn tell(p: &Project, who: &Who) -> Option<String> {
    if !p.layout.has_intent() {
        return None;
    }
    let at = file(p, who, WAKE);
    let mut wake: Wake = read(&at).unwrap_or_default();
    let (watch, said) = gone(p, who, &wake)?;
    let now = util::now_secs();
    let told = wake.told.as_ref();
    if told.is_some_and(|(what, when)| *what == watch && now < when.saturating_add(AGAIN_SECS)) {
        return None;
    }
    wake.told = Some((watch, now));
    let _ = write(&at, &wake);
    Some(said)
}

/// What the start of a prompt tells the session: that its watch is gone, and that its scheduled task did not wake it
/// when no prompt came for longer than the interval of that task.
pub(crate) fn at_a_prompt(cx: &mut Cx, who: &Who) -> Vec<String> {
    let p = cx.project().clone();
    if !p.layout.has_intent() {
        return Vec::new();
    }
    list_what_is_left(cx);
    let at = file(&p, who, WAKE);
    let mut out = Vec::new();
    let kept = read::<Wake>(&at).and_then(|w| Some((w.every?, w)));
    if let Some((every, mut wake)) = kept {
        let now = util::now_secs();
        let long = every.saturating_mul(60).saturating_add(AGAIN_SECS);
        if now > wake.prompted.saturating_add(long) && running(&p) > 0 {
            let (since, every) = (util::rfc3339(wake.prompted), every.to_string());
            let of = [("every", every.as_str()), ("since", &since)];
            out.push(t("around.wake.overdue", &of));
        }
        wake.prompted = now;
        let _ = write(&at, &wake);
    }
    out.extend(tell(&p, who));
    out
}

/// The words that name the scheduled task of a session on the cleanup list.
fn target(session: &str) -> String {
    t("around.wake.entry.what", &[("session", session)])
}

/// Whether the entry for the scheduled task of a session is left on the cleanup list. An error when the log does not
/// read, which says nothing of the entry.
fn is_left(p: &Project, cx: &mut Cx, session: &str) -> R<bool> {
    let log = cx.log_lines()?;
    let what = target(session);
    let all = own::all_cleanup(p, &log);
    Ok(all
        .iter()
        .any(|e| e.state == State::Left && e.target == what))
}

/// Keep the interval of the scheduled task that wakes this caller, in minutes, or with `None` that no such task does.
/// The entry on the cleanup list stays: the task may still stand in the harness.
pub(super) fn keep(cx: &mut Cx, who: &Who, every: Option<u64>) -> R<()> {
    let p = cx.project().clone();
    let at = file(&p, who, WAKE);
    let before: Option<Wake> = read(&at);
    if before.is_none() && every.is_none() {
        return Ok(());
    }
    let session = name_of(who);
    let listed = every.is_some() && is_left(&p, cx, &session)?;
    let wake = Wake {
        session,
        every,
        prompted: util::now_secs(),
        listed,
        told: None,
    };
    write(&at, &wake)
}

/// Put one entry on the cleanup list for each scheduled task that still wakes a session when every job is closed, and
/// forget the task whose entry was closed. A job is closed by an edit of its file, so this is asked wherever the list or
/// the jobs are looked at.
pub(crate) fn list_what_is_left(cx: &mut Cx) {
    let p = cx.project().clone();
    if !p.layout.has_intent() || !(is_reader(&p) || hook::shape::writable(&p)) {
        return;
    }
    let files = fs::read_dir(folder(&p)).into_iter().flatten().flatten();
    let wakes = files
        .map(|e| e.path())
        .filter(|f| f.to_string_lossy().ends_with(WAKE))
        .filter_map(|f| Some((f.clone(), read::<Wake>(&f)?)))
        .filter(|(_, w)| w.every.is_some());
    let wakes: Vec<(PathBuf, Wake)> = wakes.collect();
    if wakes.is_empty() {
        return;
    }
    let all = jobs::list(&p).0;
    let closed = !all.is_empty() && !all.iter().any(|j| jobs::is_open(&j.head));
    for (file, mut wake) in wakes {
        if wake.listed && is_left(&p, cx, &wake.session).is_ok_and(|left| !left) {
            (wake.every, wake.listed) = (None, false);
        } else if !wake.listed && closed && add_entry(cx, &wake.session).is_ok() {
            wake.listed = true;
        } else {
            continue;
        }
        let _ = write(&file, &wake);
    }
}

fn add_entry(cx: &mut Cx, session: &str) -> R<()> {
    let p = cx.project().clone();
    let mut line: Value = json!({"thing": "other", "target": target(session), "who": session,
        "why": t("around.wake.entry.why", &[]), "place": "remote"});
    if is_reader(&p) {
        own::write(&p, &own::identity(Some(session)), cleanup::ADDED, line)?;
        return Ok(());
    }
    // The harness keeps the task outside this machine, so the entry is one of the remote.
    line["machine"] = json!(own::machine(&p)?);
    numbered::append(cx, cleanup::ADDED, line)?;
    Ok(())
}
