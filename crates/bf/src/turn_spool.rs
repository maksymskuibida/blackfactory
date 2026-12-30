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
use crate::state::delivered::{Delivered, TOLD_AT};
use crate::state::said_when::name_younger;
use crate::store::Project;
use crate::util;
use crate::words::thread::FROM_THREAD;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub use crate::base::limits::{HOOK_WAIT_MS, PROMPT_HOOK_TIMEOUT_S};

/// What the hook keeps back from that limit: the start of the process, its output, a busy machine.
const MARGIN_MS: u64 = 1_500;

/// A step after the record starts only while at least this much of the budget is left: the write to the
/// log and the cost note need little, the flag's part of a turn reads the whole log, and the renewal of
/// the guard table reads the state of every live intent (seconds on a large, busy workspace).
const STEP_MS: u64 = 1_000;
pub(crate) const FLAG_STEP_MS: u64 = 2_000;
pub(crate) const GUARD_STEP_MS: u64 = 3_000;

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
pub(crate) fn dir(p: &Project) -> PathBuf {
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
pub(crate) fn durable_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
pub(crate) fn files(d: &Path, prefix: &str) -> Vec<PathBuf> {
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

pub(crate) fn read_json(path: &Path) -> Option<Value> {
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
    pub(crate) fn left(&self, ms: u64) -> bool {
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
pub(crate) fn put_aside(f: &Path, session: &str) {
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
pub(crate) fn sealed_text(v: &Value) -> String {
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
    // The start of the hook and not this write, which a busy machine can hold up. A pick is known by its call alone.
    // A press from the thread of a page has the time of its comment.
    if !data["picked"].is_array() && !data[FROM_THREAD].is_object() {
        let took = hook_start().elapsed().as_millis() as u64;
        data[TOLD_AT] = json!(util::now_ms().saturating_sub(took));
    }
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
        if let Some((space, intent)) =
            tie.filter(|(s, i)| !crate::project::runs::is_closed(&p.root, s, i))
        {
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
pub(crate) fn for_old_run(p: &Project, v: &Value) -> bool {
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

/// A message of the human for this run that never reached its log. The old engine kept it in its spool, and
/// the new engine writes nothing to an old log, so this is the only place that has it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unrecorded {
    #[serde(skip)]
    pub spool: String,
    pub at: String,
    pub words: String,
    /// Whether the engine's seal on the message holds. Without it the words may not be the human's.
    pub sealed: bool,
}

/// The messages of the human for a run of the old flow that lie in the spool.
pub fn old_run_messages(p: &Project, space: &str, intent: &str) -> Vec<Unrecorded> {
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
        .map(|v| Unrecorded {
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
    let mut prompts = Delivered::default();
    for e in log.events.iter().filter(|e| e["kind"] == "human.turn") {
        prompts.is_again(e);
    }
    let mut add: Vec<(PathBuf, String, Value)> = Vec::new();
    let mut done = Vec::new();
    let is_sound = log.chain_ok && log.head_error.is_none();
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
        // Its place among the lines is read from their numbers, which a damaged log can lack.
        let is_from_thread = v["data"][FROM_THREAD].is_object();
        if is_from_thread && !is_sound {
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
        if kind == "human.turn" && prompts.is_again(&v["data"]) {
            done.push(f);
            continue;
        }
        let mut data = v["data"].clone();
        data["kind"] = json!(kind);
        data["typed_at"] = match data[FROM_THREAD]["at"].as_u64() {
            Some(at) => json!(util::rfc3339(at)),
            None => v["at"].clone(),
        };
        name_younger(&mut data, log.events.iter().chain(add.iter().map(|x| &x.2)));
        add.push((f, kind, data));
    }
    for (_, _, data) in &mut add {
        if let Some(data) = data.as_object_mut() {
            data.remove("kind");
        }
    }
    (add, done)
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

/// The messages that wait in the spool, for whichever log, each as its event will read.
pub(crate) fn waiting_messages(p: &Project) -> Vec<Value> {
    let all = sealed_entries(p).into_iter();
    all.map(|v| {
        let mut e = v["data"].clone();
        e["kind"] = v["kind"].clone();
        e["at"] = v["at"].clone();
        e
    })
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
