//! The human's message is never lost (the prompt hook's record comes first).
//!
//! The prompt hook `bf human-turn` runs under the harness's time limit, `PROMPT_HOOK_TIMEOUT_S`. The log
//! of an intent can be held by a long reader (`bf status` on a large log holds its shared lock for
//! seconds), and the append of a message waits for that lock. So the hook does this, in order:
//!
//! 1. It writes a start mark (`started-*`), before anything that can be slow.
//! 2. It writes the message, sealed with the workspace's key, as one durable file of this folder
//!    (`turn-*`). This needs no lock of a log. Then it removes the start mark.
//! 3. Within its budget it writes the message to its log (the drain). Every later append to that log
//!    drains first, under the same lock, so the message keeps its place before anything written after it.
//!    Every command given `--quote` drains before it reads the log.
//! 4. Within its budget it runs the steps after the record (`follow-*`): the cost note, the turn's part of
//!    the human-absent flag and the renewal of the guard table. Each is skipped when the budget is nearly
//!    spent, and the next `bf human-turn`, `bf hook stop` or `bf next` catches it up. The note about the
//!    context share is skipped too; it is printed again with the next message.
//!
//! A start mark that outlives the hook's limit tells that the hook was stopped before the message was
//! written. A command given `--quote` then refuses and says so, until the human's next message is recorded.

use crate::events::{self, Place};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The time limit the harness gives the prompt hook, in seconds. `harness/claude/settings.fragment.json`
/// sets the same number for `bf human-turn`; a test compares the two.
pub const PROMPT_HOOK_TIMEOUT_S: u64 = 5;

/// What the hook keeps back from that limit: the start of the process, its output, a busy machine.
const MARGIN_MS: u64 = 1_500;

/// A step after the record starts only while at least this much of the budget is left: the write to the
/// log and the cost note need little, the flag's part of a turn reads the whole log, and the renewal of
/// the guard table reads the state of every live intent (seconds on a large, busy workspace).
const STEP_MS: u64 = 1_000;
const FLAG_STEP_MS: u64 = 2_000;
const GUARD_STEP_MS: u64 = 3_000;

/// The wait of the prompt hook for all its locks together, in milliseconds: a quarter of its limit.
pub const HOOK_WAIT_MS: u64 = PROMPT_HOOK_TIMEOUT_S * 1_000 / 4;

// The lock waits and the reserve of each step fit inside the hook's budget.
const _: () = assert!(
    HOOK_WAIT_MS < PROMPT_HOOK_TIMEOUT_S * 1_000 - MARGIN_MS
        && GUARD_STEP_MS < PROMPT_HOOK_TIMEOUT_S * 1_000 - MARGIN_MS
);

/// When this process started, for the budget of the prompt hook.
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Note the start of the process; the first call counts.
pub fn note_start() {
    START.get_or_init(Instant::now);
}

/// The start of the process as noted, or now.
pub fn hook_start() -> Instant {
    *START.get_or_init(Instant::now)
}

/// The folder of the spool: next to the key, outside the project.
fn dir(p: &Project) -> PathBuf {
    dir_of_state(&p.state_dir())
}

/// Its name in the state folder.
pub(crate) const FOLDER: &str = "turns";

fn dir_of_state(state: &Path) -> PathBuf {
    state.join(FOLDER)
}

/// The spool of the workspace at `root`, found with no read of its logs or its sessions: what a command
/// checks before it opens the project, so a command with nothing waiting pays one folder read.
pub fn dir_of_root(root: &Path) -> Option<PathBuf> {
    Project::state_dir_of_root(root).map(|s| dir_of_state(&s))
}

/// A name that sorts in the order of writing: nanoseconds, the process and a random part.
fn new_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let rand = util::random_hex(4).unwrap_or_default();
    format!("{nanos:020}-{}-{rand}", std::process::id())
}

/// Write a file so that it survives a stop of the process right after: a sibling file, synced, renamed.
fn durable_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        path.file_name().and_then(|n| n.to_str()).unwrap_or("x")
    ));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// The files of the spool whose names start with `prefix`, in the order they were written.
fn files(d: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".json"))
        })
        .collect();
    v.sort();
    v
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// The time budget of one run of the prompt hook, counted from the start of the process.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    end: Instant,
}

impl Budget {
    /// The budget of the prompt hook that started at `start`.
    pub fn hook(start: Instant) -> Budget {
        Budget {
            end: start + Duration::from_millis(PROMPT_HOOK_TIMEOUT_S * 1_000 - MARGIN_MS),
        }
    }

    /// A budget for a command with a limit of its own, in milliseconds from now.
    pub fn of_ms(ms: u64) -> Budget {
        Budget {
            end: Instant::now() + Duration::from_millis(ms),
        }
    }

    /// Whether a short step may still start. A test makes it say no with `BF_TEST_HOOK_BUDGET_SPENT`.
    pub fn may_start(&self) -> bool {
        self.left(STEP_MS)
    }

    /// Whether at least `ms` of the budget is left.
    fn left(&self, ms: u64) -> bool {
        #[cfg(feature = "test_seam")]
        if std::env::var_os("BF_TEST_HOOK_BUDGET_SPENT").is_some() {
            return false;
        }
        self.end.saturating_duration_since(Instant::now()) >= Duration::from_millis(ms)
    }
}

/// The start mark of one run of the hook. Kept when the hook stops before the message is written.
pub struct Started {
    path: Option<PathBuf>,
    nanos: String,
    session: String,
}

impl Started {
    /// Write the start mark into the state folder of the workspace at `root`, before anything else.
    pub fn mark(root: &Path, session: &str) -> Started {
        let id = new_id();
        let nanos = id.split('-').next().unwrap_or("").to_string();
        let path = Project::state_dir_of_root(root)
            .map(|s| dir_of_state(&s).join(format!("started-{id}.json")));
        if let Some(path) = &path {
            let body = json!({"session": session, "at": util::now(), "at_secs": util::now_secs()});
            let _ = durable_write(path, body.to_string().as_bytes());
        }
        Started {
            path,
            nanos,
            session: session.to_string(),
        }
    }

    /// The message is written (or was meant to be dropped): the mark goes.
    pub fn done(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }

    /// A message of the human is written: every older start mark of the same session is overtaken by it,
    /// and so is every older mark with no session (it counts for every session). A mark of another
    /// session stays: its message is that session's to send again.
    pub fn clear_older(&self, p: &Project) {
        for f in files(&dir(p), "started-") {
            if read_json(&f).is_some_and(|v| {
                let of = v["session"].as_str().unwrap_or("");
                !of.is_empty() && of != self.session
            }) {
                continue;
            }
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let nanos = name
                .trim_start_matches("started-")
                .split('-')
                .next()
                .unwrap_or("");
            if !self.nanos.is_empty() && nanos < self.nanos.as_str() {
                let _ = fs::remove_file(&f);
            }
        }
    }
}

/// A start mark older than the hook's limit: a run of the hook that stopped before the message was written.
#[derive(Clone, Debug)]
pub struct Lost {
    pub session: String,
    pub at: String,
}

/// `lost`, for the spool folder `d`.
pub fn lost_in(d: &Path, session: Option<&str>) -> Option<Lost> {
    let now = util::now_secs();
    files(d, "started-")
        .into_iter()
        .rev()
        .filter_map(|f| read_json(&f))
        .find(|v| {
            let of = v["session"].as_str().unwrap_or("");
            v["at_secs"]
                .as_u64()
                .is_some_and(|t| now.saturating_sub(t) > PROMPT_HOOK_TIMEOUT_S)
                && (of.is_empty() || session.is_none_or(|s| s == of))
        })
        .map(|v| Lost {
            session: v["session"].as_str().unwrap_or("").to_string(),
            at: v["at"].as_str().unwrap_or("").to_string(),
        })
}

/// `refuse_if_lost`, for the spool folder `d`.
pub fn refuse_if_lost_in(d: &Path, session: Option<&str>) -> R<()> {
    match lost_in(d, session) {
        Some(l) => Err(crate::refusal::from_key(
            "turn_spool.lost",
            &[("at", &l.at), ("session", &l.session)],
        )),
        None => Ok(()),
    }
}

/// A spooled message that cannot be written (unreadable, or its seal does not hold) is put aside, never
/// written, and counts as lost: a start mark past the hook's limit makes every `--quote` command say so
/// until the human's next message of that session is recorded.
fn put_aside(f: &Path, session: &str) {
    // A drain writes every message of a place at once and takes their files away, so a file of the list it began with
    // may be gone. Its message is in the log and nothing is lost.
    if fs::rename(f, f.with_extension("unsealed")).is_err() && !f.exists() {
        return;
    }
    let secs = util::now_secs().saturating_sub(PROMPT_HOOK_TIMEOUT_S + 1);
    let id = format!(
        "{:020}-{}-{}",
        u128::from(secs) * 1_000_000_000,
        std::process::id(),
        util::random_hex(4).unwrap_or_default()
    );
    let body = json!({"session": session, "at": util::now(), "at_secs": secs, "put_aside": true});
    let _ = durable_write(
        &f.with_file_name(format!("started-{id}.json")),
        body.to_string().as_bytes(),
    );
}

/// The text the seal of a spooled message covers.
fn sealed_text(v: &Value) -> String {
    let mut m = v.as_object().cloned().unwrap_or_default();
    m.remove("mac");
    // A map of serde_json sorts its keys: the text is the same on every read.
    serde_json::to_string(&Value::Object(m)).unwrap_or_default()
}

/// Write the message (a `human.turn` or `human.turn.rejected` with its fields) for the log of `p`, sealed,
/// and return its id. The id goes into the event as `spool`, so a drain never writes it twice. `unplaced` says that
/// the state folder still has to be made again, so the log is not known yet.
pub fn put(p: &Project, kind: &str, mut data: Value, unplaced: bool) -> R<String> {
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    let id = new_id();
    data["spool"] = json!(id);
    let mut v = json!({
        "id": id,
        "kind": kind,
        "data": data,
        "workspace": !p.layout.has_intent(),
        "space": p.space(),
        "intent": p.intent(),
        "at": util::now(),
    });
    if unplaced {
        v[UNPLACED] = json!(true);
    }
    v["mac"] = json!(util::HmacKey::new(key.as_bytes()).hex(sealed_text(&v).as_bytes()));
    durable_write(
        &dir(p).join(format!("turn-{id}.json")),
        v.to_string().as_bytes(),
    )?;
    Ok(id)
}

/// The field of an entry that was written while the state folder said nothing of the project.
const UNPLACED: &str = "unplaced";

/// The human's messages that wait for the rebuild, each as its line will read, numbered in their order.
pub(crate) fn unplaced(p: &Project) -> Vec<Value> {
    sealed_entries(p)
        .into_iter()
        // One may have its log already, from a rebuild that failed after that.
        .filter(|v| v["kind"] == "human.turn" && !for_old_run(p, v))
        .enumerate()
        .map(|(i, v)| {
            let mut e = v["data"].clone();
            e["kind"] = v["kind"].clone();
            e["at"] = v["at"].clone();
            e["seq"] = json!(i as u64 + 1);
            // Whichever intent its session works on: what is judged on it concerns every log.
            if let Some(e) = e.as_object_mut() {
                e.retain(|k, _| k != "space" && k != "intent");
            }
            e
        })
        .collect()
}

/// Give every entry that waited for the rebuild the log its session works on, as the ties say now. The entries are
/// written to their logs as any other is.
pub(crate) fn place_waiting(p: &Project) -> R<()> {
    let Some(key) = p.read_key() else {
        return Ok(());
    };
    let mac = util::HmacKey::new(key.as_bytes());
    let d = dir(p);
    for f in files(&d, "turn-").into_iter().chain(files(&d, "follow-")) {
        let Some(mut v) = read_json(&f).filter(|v| v[UNPLACED] == json!(true)) else {
            continue;
        };
        // One whose seal does not hold is put aside by the drain.
        if v["mac"].as_str() != Some(mac.hex(sealed_text(&v).as_bytes()).as_str()) {
            continue;
        }
        let session = match v["data"]["session"].as_str() {
            Some(s) => s.to_string(),
            None => crate::gates::payload_session(&v["payload"]).to_string(),
        };
        let tie = match session.as_str() {
            "" => crate::session::current::read_in(&p.state_dir()),
            id => crate::session::files::read(p, id)
                .ok()
                .flatten()
                .and_then(|f| f.space.zip(f.intent)),
        };
        if let Some(o) = v.as_object_mut() {
            o.remove(UNPLACED);
        }
        if let Some((space, intent)) = tie.filter(|(s, i)| !crate::oldrun::is_old(&p.root, s, i)) {
            v["workspace"] = json!(false);
            v["space"] = json!(space);
            v["intent"] = json!(intent);
            if v["data"].get("text").is_some() && v["kind"] == "human.turn" {
                v["data"]["space"] = json!(space);
                v["data"]["intent"] = json!(intent);
                v["data"]["notice"] = json!(false);
            }
        }
        v["mac"] = json!(mac.hex(sealed_text(&v).as_bytes()));
        durable_write(&f, v.to_string().as_bytes())?;
    }
    Ok(())
}

/// The names of the messages for runs of the old flow that were already told of, one to a line.
const OLD_RUN_TOLD: &str = "old-run-told";

/// Whether a spooled entry is for a run of the old flow. Nothing is written to such a run, so the entry can go
/// into no log: it stays where it is, `bf oldrun facts` lists its words, and it backs no command.
fn for_old_run(p: &Project, v: &Value) -> bool {
    v["workspace"] != json!(true)
        && crate::oldrun::is_old(
            &p.root,
            v["space"].as_str().unwrap_or(""),
            v["intent"].as_str().unwrap_or(""),
        )
}

/// What to say of the messages for runs of the old flow that are passed over. Each message is told of once.
pub fn tell_old_runs(p: &Project) -> Vec<String> {
    let d = dir(p);
    let mark = d.join(OLD_RUN_TOLD);
    let told = fs::read_to_string(&mark).unwrap_or_default();
    let mut names = Vec::new();
    let mut runs: std::collections::BTreeMap<String, usize> = Default::default();
    for f in files(&d, "turn-") {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if told.lines().any(|t| t == name) {
            continue;
        }
        if let Some(v) = read_json(&f).filter(|v| for_old_run(p, v)) {
            let run = [&v["space"], &v["intent"]].map(|x| x.as_str().unwrap_or(""));
            *runs.entry(run.join("/")).or_default() += 1;
            names.push(name.to_string());
        }
    }
    // Told only once it is noted, so a folder that cannot be written does not repeat it at every command.
    if names.is_empty()
        || durable_write(&mark, format!("{told}{}\n", names.join("\n")).as_bytes()).is_err()
    {
        return Vec::new();
    }
    runs.iter()
        .map(|(run, n)| {
            crate::strings::t("turn_spool.old_run", &[("run", run), ("n", &n.to_string())])
        })
        .collect()
}

/// The messages of the human for a run of the old flow that lie in the spool.
pub fn old_run_messages(
    p: &Project,
    space: &str,
    intent: &str,
) -> Vec<crate::oldrun::facts::Unrecorded> {
    let key = p.read_key();
    let mac = key.map(|k| util::HmacKey::new(k.as_bytes()));
    files(&dir(p), "turn-")
        .iter()
        .filter_map(|f| read_json(f))
        .filter(|v| {
            v["kind"] == "human.turn"
                && v["workspace"] != json!(true)
                && v["space"].as_str() == Some(space)
                && v["intent"].as_str() == Some(intent)
        })
        .map(|v| crate::oldrun::facts::Unrecorded {
            spool: v["id"].as_str().unwrap_or("").to_string(),
            at: v["at"].as_str().unwrap_or("").to_string(),
            words: v["data"]["text"].as_str().unwrap_or("").to_string(),
            sealed: mac.as_ref().is_some_and(|m| {
                v["mac"].as_str() == Some(m.hex(sealed_text(&v).as_bytes()).as_str())
            }),
        })
        .collect()
}

/// Whether any message waits in the spool folder to be written to a log.
pub(crate) fn has_pending(p: &Project) -> bool {
    waiting_in(&dir(p))
}

/// Whether the spool of the state folder holds a message for the run `space/intent`.
pub fn holds_for(state: &Path, run: &str) -> bool {
    files(&dir_of_state(state), "turn-")
        .iter()
        .filter_map(|f| read_json(f))
        .any(|v| {
            v["workspace"] != json!(true)
                && run.split_once('/') == v["space"].as_str().zip(v["intent"].as_str())
        })
}

/// The spooled messages for the log of `place` in `p`, in order, whose seal holds, as (file, kind, data),
/// and the files whose message the log already holds (a drain stopped after its write). A message whose
/// seal does not hold is renamed aside and never written.
pub(crate) fn pending_for(
    p: &Project,
    place: Place,
    key: &str,
    log: &events::Log,
) -> (Vec<(PathBuf, String, Value)>, Vec<PathBuf>) {
    let d = dir(p);
    let all = files(&d, "turn-");
    if all.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mac = util::HmacKey::new(key.as_bytes());
    let mut written = spool_ids(log);
    // Two settings files can each name the prompt hook, and then one prompt arrives twice. The hook saves both,
    // since it waits for nothing; the second is dropped here.
    let prompt_of = |e: &Value| {
        let id = e["prompt_id"].as_str().filter(|x| !x.is_empty())?;
        Some((
            e["session"].as_str().unwrap_or("").to_string(),
            id.to_string(),
        ))
    };
    let turns = log.events.iter().filter(|e| e["kind"] == "human.turn");
    let mut prompts: std::collections::BTreeSet<_> = turns.filter_map(prompt_of).collect();
    let mut add = Vec::new();
    let mut done = Vec::new();
    for f in all {
        let Some(v) = read_json(&f) else {
            put_aside(&f, "");
            continue;
        };
        // Its log is not known yet (`place_waiting`).
        if v[UNPLACED] == json!(true) {
            continue;
        }
        let mine = match place {
            Place::Workspace => v["workspace"] == json!(true),
            Place::Intent => {
                v["workspace"] == json!(false)
                    && v["space"].as_str() == Some(p.space())
                    && v["intent"].as_str() == Some(p.intent())
            }
        };
        if !mine {
            continue;
        }
        let session = v["data"]["session"].as_str().unwrap_or("");
        if v["mac"].as_str() != Some(mac.hex(sealed_text(&v).as_bytes()).as_str()) {
            put_aside(&f, "");
            continue;
        }
        let id = v["id"].as_str().unwrap_or("").to_string();
        // A second file with the same id is written once.
        if !written.insert(id) {
            done.push(f);
            continue;
        }
        let kind = v["kind"].as_str().unwrap_or("").to_string();
        if kind != "human.turn" && kind != "human.turn.rejected" {
            put_aside(&f, session);
            continue;
        }
        if kind == "human.turn" && prompt_of(&v["data"]).is_some_and(|x| !prompts.insert(x)) {
            done.push(f);
            continue;
        }
        let mut data = v["data"].clone();
        data["typed_at"] = v["at"].clone();
        add.push((f, kind, data));
    }
    (add, done)
}

/// Write every spooled message of the workspace to its log. Returns the events written. A place that
/// cannot be written to (its lock is busy, its intent is gone) does not hold back the others; the
/// first such refusal is returned once every place was tried.
/// Messages for a run of the old flow are passed over; `catch_up` says so, because what it says is shown.
pub fn drain_all(p: &Project) -> R<Vec<Value>> {
    // A message that came while the state folder was made again may have missed its placing.
    if !crate::reader::is_reader(p) {
        place_waiting(p)?;
    }
    let mut out = Vec::new();
    let mut first_err = None;
    let mut seen: Vec<(bool, String, String)> = Vec::new();
    for f in files(&dir(p), "turn-") {
        let Some(v) = read_json(&f) else {
            put_aside(&f, "");
            continue;
        };
        let place = (
            v["workspace"] == json!(true),
            v["space"].as_str().unwrap_or("").to_string(),
            v["intent"].as_str().unwrap_or("").to_string(),
        );
        if for_old_run(p, &v) {
            continue;
        }
        if seen.contains(&place) {
            continue;
        }
        seen.push(place.clone());
        let written = if place.0 {
            let mut q = p.clone();
            q.layout.intent = None;
            events::append_many_at(&q, Place::Workspace, Vec::new())
        } else {
            // An intent exists while its head does: it is written when the intent is created. A message
            // is never written into a log at the path of an intent that is not there.
            match p
                .clone()
                .with_intent(&place.1, &place.2)
                .ok()
                .filter(|q| Place::Intent.head_path(q).exists())
            {
                Some(q) => events::append_many_at(&q, Place::Intent, Vec::new()),
                None => {
                    // The intent is gone: its messages can be written nowhere and count as lost.
                    for g in files(&dir(p), "turn-") {
                        let same = read_json(&g).is_some_and(|w| {
                            w["workspace"] == json!(false)
                                && w["space"].as_str() == Some(place.1.as_str())
                                && w["intent"].as_str() == Some(place.2.as_str())
                        });
                        if same {
                            put_aside(&g, "");
                        }
                    }
                    Ok(Vec::new())
                }
            }
        };
        match written {
            Ok(w) => out.extend(w),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// The sealed spooled entries, in order, as (entry, place matches the log of `p`).
fn sealed_entries(p: &Project) -> Vec<Value> {
    let Some(key) = p.read_key() else {
        return Vec::new();
    };
    let mac = util::HmacKey::new(key.as_bytes());
    files(&dir(p), "turn-")
        .into_iter()
        .filter_map(|f| read_json(&f))
        .filter(|v| v["mac"].as_str() == Some(mac.hex(sealed_text(v).as_bytes()).as_str()))
        .collect()
}

/// The names of the messages that wait in the spool, for whichever log.
pub(crate) fn waiting_names(p: &Project) -> Vec<String> {
    let all = sealed_entries(p).into_iter();
    all.filter_map(|v| Some(v["id"].as_str()?.to_string()))
        .collect()
}

/// The messages still in the spool for the log of `p` (the intent's, or the workspace log for a project
/// with no intent in hand), each as its event will read: the kind and the fields.
/// A message the log already holds (a drain stopped before it removed its file) is left out.
pub fn spooled_for(p: &Project, log: &events::Log) -> Vec<Value> {
    let ws = !p.layout.has_intent();
    let held = spool_ids(log);
    sealed_entries(p)
        .into_iter()
        .filter(|v| {
            !held.contains(v["id"].as_str().unwrap_or(""))
                && v["workspace"] == json!(ws)
                && (ws
                    || (v["space"].as_str() == Some(p.space())
                        && v["intent"].as_str() == Some(p.intent())))
        })
        .map(|v| {
            let mut e = v["data"].clone();
            e["kind"] = v["kind"].clone();
            e
        })
        .collect()
}

/// How many messages wait in the spool for the workspace log `log` (as just read): they lie in it before
/// anything after. One the log already holds is not counted twice.
pub fn spooled_in_workspace(p: &Project, log: &events::Log) -> u64 {
    let held = spool_ids(log);
    sealed_entries(p)
        .iter()
        .filter(|v| v["workspace"] == json!(true) && !held.contains(v["id"].as_str().unwrap_or("")))
        .count() as u64
}

/// The spool ids of the messages a log holds.
fn spool_ids(log: &events::Log) -> std::collections::BTreeSet<String> {
    log.events
        .iter()
        .filter_map(|e| e.get("spool").and_then(|s| s.as_str()))
        .map(String::from)
        .collect()
}

/// `waiting`, for the spool folder `d`.
pub fn waiting_in(d: &Path) -> bool {
    let all = files(d, "turn-");
    if all.is_empty() {
        return false;
    }
    // A message for a run of the old flow stays here for good. Once it was told of, it waits for nothing.
    let told = fs::read_to_string(d.join(OLD_RUN_TOLD)).unwrap_or_default();
    all.iter().any(|f| {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        !told.lines().any(|t| t == name)
    })
}

/// Note the steps after the record for the message `id`, done by `catch_up`.
pub fn put_follow(p: &Project, id: &str, payload: &Value, recorded: bool, unplaced: bool) -> R<()> {
    let key = p.read_key().ok_or_else(|| crate::reader::no_write(p))?;
    // The note names the log the message goes to, so its steps find it whatever the session does next.
    let mut v = json!({
        "id": id,
        "payload": payload,
        "recorded": recorded,
        "workspace": !p.layout.has_intent(),
        "space": p.space(),
        "intent": p.intent(),
    });
    if unplaced {
        v[UNPLACED] = json!(true);
    }
    v["mac"] = json!(util::HmacKey::new(key.as_bytes()).hex(sealed_text(&v).as_bytes()));
    durable_write(
        &dir(p).join(format!("follow-{id}.json")),
        v.to_string().as_bytes(),
    )?;
    Ok(())
}

/// The context for the log of `q`: the one in hand when that is its place, else one made from it, kept in `other`.
fn context_of<'a>(cx: &'a mut Cx, other: &'a mut Option<Cx>, q: &Project) -> &'a mut Cx {
    let at = |p: &Project| (p.space().to_string(), p.layout.intent.clone());
    if at(cx.project()) == at(q) {
        return cx;
    }
    other.insert(cx.at(q))
}

/// The event the log holds for the spooled message `id`, looked for in `fresh` first.
fn event_of(q: &Cx, place: Place, id: &str, fresh: &[Value]) -> Option<Value> {
    let hit = |e: &&Value| e.get("spool").and_then(|s| s.as_str()) == Some(id);
    if let Some(e) = fresh.iter().find(hit) {
        return Some(e.clone());
    }
    let log = q.log_at(place).ok()?;
    log.events.iter().rev().find(hit).cloned()
}

/// Whether the turn's part of the flag already wrote its event: every event it writes for a turn names
/// that turn (`turn`). A part that wrote nothing changes nothing when it runs again.
fn flag_part_ran(q: &Cx, tseq: u64) -> bool {
    q.log().is_ok_and(|log| {
        log.events.iter().any(|e| {
            e["kind"].as_str().is_some_and(|k| k.starts_with("absent."))
                && e["turn"].as_u64() == Some(tseq)
        })
    })
}

/// Run the steps after the record that are still due, oldest message first, while the budget allows:
/// write the spooled messages to their logs, then for each message the cost note and the turn's part of
/// the human-absent flag, and last the renewal of the guard table of each intent a message went to. A
/// step that fails or is not reached stays due; a renewal not reached is noted (`guard-*`). Only one
/// process catches up at a time; another finds the work taken and returns.
pub fn catch_up(cx: &mut Cx, budget: Budget) -> (absent::Say, Vec<Value>) {
    let p = &cx.project().clone();
    let mut say = absent::Say::default();
    let d = dir(p);
    let due = |prefix: &str| !files(&d, prefix).is_empty();
    if !due("follow-") && !waiting_in(&d) && !due("guard-") {
        return (say, Vec::new());
    }
    let Ok(lockf) = fs::create_dir_all(&d).and_then(|_| {
        fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(d.join("follow.lock"))
    }) else {
        return (say, Vec::new());
    };
    if lockf.try_lock().is_err() || !budget.may_start() {
        return (say, Vec::new());
    }
    // Said here only: a hook's text is shown to the human, and what another command writes to standard error,
    // such as a status asked for by a timer, may be read by nobody.
    say.human.extend(tell_old_runs(p));
    let fresh = drain_all(p).unwrap_or_default();
    let Some(key) = p.read_key() else {
        return (say, fresh);
    };
    let mac = util::HmacKey::new(key.as_bytes());
    // The logs that take no message now, as one that does not verify. They hold back no step for another log.
    let mut held: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for f in files(&d, "follow-") {
        if !budget.may_start() {
            break;
        }
        // Only a sealed note is followed; another is put aside.
        let Some(v) = read_json(&f)
            .filter(|v| v["mac"].as_str() == Some(mac.hex(sealed_text(v).as_bytes()).as_str()))
        else {
            let _ = fs::rename(&f, f.with_extension("unsealed"));
            continue;
        };
        // The steps of a message that is passed over are never due, and hold back no later one.
        if for_old_run(p, &v) {
            continue;
        }
        let of_log = json!([v["workspace"], v["space"], v["intent"]]).to_string();
        if held.contains(&of_log) {
            continue;
        }
        let id = v["id"].as_str().unwrap_or("");
        let payload = &v["payload"];
        let recorded = v["recorded"].as_bool().unwrap_or(false);
        // The message's own place: the turn file is gone once written, so the event is looked for in
        // both logs the message can lie in.
        let session = crate::gates::payload_session(payload).to_string();
        let place = if v["workspace"] == json!(true) {
            let mut w = p.clone();
            w.layout.intent = None;
            Some((w, Place::Workspace))
        } else {
            p.clone()
                .with_intent(
                    v["space"].as_str().unwrap_or(""),
                    v["intent"].as_str().unwrap_or(""),
                )
                .ok()
                .map(|q| (q, Place::Intent))
        };
        let mut other = None;
        let found = place.and_then(|(q, pl)| {
            let q = context_of(cx, &mut other, &q);
            event_of(q, pl, id, &fresh).map(|e| (q, e))
        });
        let Some((q, ev)) = found else {
            // Still in the spool: it stays due, and so does every later one of the same log. A message that is in no
            // log and no longer in the spool (put aside, or its intent is gone) has no steps left.
            if d.join(format!("turn-{id}.json")).exists() {
                held.insert(of_log);
                continue;
            }
            let _ = fs::remove_file(&f);
            continue;
        };
        // The steps act on the message as the log holds it: a note whose words differ is put aside.
        let words = |k: &str| payload.get(k).and_then(|x| x.as_str());
        let prompt = if ev["kind"] == "human.turn" {
            words("prompt").or_else(|| words("user_prompt"))
        } else {
            words("prompt")
        }
        .unwrap_or("");
        // The log holds the human's words; a message an older build recorded holds the whole prompt.
        let said = ev["text"].as_str();
        if (said != Some(prompt) && said != Some(crate::gates::typed_words(prompt)))
            || ev["session"].as_str().is_some_and(|s| s != session)
        {
            let _ = fs::rename(&f, f.with_extension("unsealed"));
            continue;
        }
        if q.project().layout.has_intent() {
            if !budget.left(FLAG_STEP_MS) {
                break;
            }
            let tseq = ev["seq"].as_u64().unwrap_or(0);
            // A message this catch-up just wrote has had no flag part yet: no read of the log to ask.
            let just_written = fresh.iter().any(|e| e.get("spool") == ev.get("spool"));
            // The table is renewed for a message only when it changed a row of it: while the flag is on
            // (it may mark the session returning). With the flag off the rows stay as they are, and the
            // section's stamp is brought up to date by the next renewal of any command (TH-7).
            let mut renew = false;
            if just_written || !flag_part_ran(q, tseq) {
                match absent::on_turn_with(q, payload, recorded, &ev) {
                    Ok((s, r)) => {
                        say.human.extend(s.human);
                        say.conductor.extend(s.conductor);
                        renew = r;
                    }
                    Err(_) => break,
                }
            } else if recorded {
                // The flag's part ran in an earlier catch-up that stopped before the renewal.
                renew = q.state_now().map_or(true, absent::turn_changes_guard);
            }
            // The renewal of the guard table is due for this intent (done below, once).
            if renew {
                let note = json!({"space": q.project().space(), "intent": q.project().intent()});
                let _ = durable_write(
                    &d.join(format!(
                        "guard-{}.json",
                        util::sha256_hex(note.to_string().as_bytes())
                    )),
                    note.to_string().as_bytes(),
                );
            }
        }
        let _ = fs::remove_file(&f);
    }
    for g in files(&d, "guard-") {
        if !budget.left(GUARD_STEP_MS) {
            break;
        }
        let Some(v) = read_json(&g) else {
            let _ = fs::remove_file(&g);
            continue;
        };
        let q = p.clone().with_intent(
            v["space"].as_str().unwrap_or(""),
            v["intent"].as_str().unwrap_or(""),
        );
        // An intent that is gone needs no table of its own: the note goes.
        let renewed = |q: &Project| {
            let mut other = None;
            crate::guardtable::write(context_of(cx, &mut other, q)).is_ok()
        };
        if q.as_ref().map_or(true, renewed) {
            let _ = fs::remove_file(&g);
        }
    }
    // The steps wrote to the logs beside what the context holds.
    cx.freshen();
    (say, fresh)
}

use crate::absent;
