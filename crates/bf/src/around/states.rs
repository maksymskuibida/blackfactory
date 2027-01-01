//! What each session says it does now: the ledger of the lead and, for each job, the file `states/<job>` that its
//! session writes while it works. A job belongs to the session that gave it, and a hand-back means that the work is
//! over, so neither can hold it. The engine reads these files and writes none. It knows when a text was written, whether
//! work went on after it, and says so once at the start of a later turn. Nothing here is refused.

use super::reading;
use crate::around::hooktable::safe_name;
use crate::around::paths;
use crate::jobs;
use crate::standing::ledger::{text_of, FILE};
use crate::standing::ledger_view;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{gitx, util};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const FOLDER: &str = "states-seen";

/// The sub-commands of git that say that work went on. A file that a shell command writes is not seen.
const WORK: [&str; 6] = ["commit", "merge", "rebase", "cherry-pick", "revert", "am"];

// ---- when a text was written ----

fn secs(path: &Path) -> Option<u64> {
    let at = fs::metadata(path).ok()?.modified().ok()?;
    let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(since.as_secs())
}

/// When a file was written. The file's own time is that of the last sync on a machine that only received it, so the
/// commit counts where the file is as it was committed, and whichever of the two is older.
fn written(path: &Path) -> Option<u64> {
    let own = secs(path)?;
    let by_commit = || -> Option<u64> {
        let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
        let name = format!("./{name}");
        let same = gitx::run(dir, &["diff", "--quiet", "HEAD", "--", &name], &[]).ok()?;
        let log = ["log", "-1", "--format=%ct", "--", &name];
        let last = gitx::run(dir, &log, &[]).ok().filter(|o| o.ok && same.ok)?;
        last.stdout.trim().parse().ok()
    };
    Some(by_commit().map_or(own, |at| at.min(own)))
}

fn time(at: Option<u64>) -> Value {
    json!(at.map(util::rfc3339))
}

fn hash_of(path: &Path) -> String {
    fs::read(path).map_or(String::new(), |b| util::sha256_hex(&b))
}

// ---- what the sessions of this machine did after a text ----

/// What is remembered of one session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Seen {
    /// The file that the session writes its state into.
    file: PathBuf,
    /// The hash of the text when the last turn ended.
    last: String,
    /// The session did work in this turn.
    worked: bool,
    /// How many turns with work ended since the text was written.
    #[serde(default)]
    turns: u32,
    /// The session wrote this file with a file tool, so the state is its own. One that only looked at the job did not.
    #[serde(default)]
    wrote: bool,
    /// The text of its own after which a turn with work ended.
    behind: Option<String>,
    /// The text for which the session was reminded.
    reminded: Option<String>,
}

fn folder(p: &Project) -> PathBuf {
    p.dot_bf().join(FOLDER)
}

fn seen_file(p: &Project, session: &str) -> Option<PathBuf> {
    Some(folder(p).join([safe_name(session)?, "json"].join(".")))
}

fn read_seen(path: &Path) -> Option<Seen> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write_seen(path: &Path, seen: &Seen) {
    let _ = path.parent().map(fs::create_dir_all);
    if let Ok(text) = serde_json::to_string(seen) {
        let _ = util::atomic_write(path, text.as_bytes());
    }
}

/// Whether a session of this machine ended a turn with work after it wrote this text.
fn worked_after(p: &Project, path: &Path) -> bool {
    let now = hash_of(path);
    let all = fs::read_dir(folder(p)).into_iter().flatten().flatten();
    all.filter_map(|e| read_seen(&e.path()))
        .any(|s| s.file == path && s.behind.as_ref() == Some(&now))
}

// ---- the texts as data ----

fn stamps(p: &Project, path: &Path) -> Value {
    json!({"written": time(written(path)), "worked_after": worked_after(p, path)})
}

/// When the ledger was written, and whether its session worked on after it.
pub(crate) fn of_ledger(p: &Project) -> Value {
    stamps(p, &p.layout.intent_git().join(FILE))
}

/// The state file of a job, or null when its session wrote none.
fn state_of(p: &Project, name: &str) -> Value {
    let path = p.layout.states_dir().join(name);
    let mut v = match text_of(&path) {
        Ok(None) => return Value::Null,
        Ok(Some(text)) => json!(ledger_view::read(&text)),
        Err(e) => json!({"fault": e.to_string()}),
    };
    let stamps = stamps(p, &path);
    v["written"] = stamps["written"].clone();
    v["worked_after"] = stamps["worked_after"].clone();
    v
}

/// Every job with what its session says, and the state files that no job has.
pub(crate) fn jobs_json(p: &Project) -> (Value, Value) {
    let (all, _) = jobs::list(p);
    let rows = all.iter().map(|j| {
        let text = jobs::read(p, &j.name).unwrap_or_default();
        json!({
            "name": j.name,
            "title": jobs::title(&text),
            "for": j.head.for_who,
            "branch": j.head.branch,
            "waits": j.head.waits,
            "open": jobs::is_open(&j.head),
            "read": time(super::jobs_read::last_read(p, &j.name)),
            "handback": j.handback.as_ref().map(|h| json!({
                "state": h.state, "at": h.at, "waits": h.waits,
            })),
            "state": state_of(p, &j.name),
        })
    });
    let rows: Vec<Value> = rows.collect();
    let alone = jobs::states(p).into_iter();
    let alone = alone.filter(|name| all.iter().all(|j| j.name != *name));
    let alone: Vec<Value> = alone
        .map(|name| json!({"name": name, "state": state_of(p, &name)}))
        .collect();
    (json!(rows), json!(alone))
}

/// One mark of the ledger, the jobs, the hand-backs and the states: it changes when one of these texts does. An edit of
/// them writes no line into the log.
pub(crate) fn mark(p: &Project) -> String {
    let mut files = vec![p.layout.intent_git().join(FILE)];
    for dir in [
        p.layout.jobs_dir(),
        p.layout.handbacks_dir(),
        p.layout.states_dir(),
    ] {
        let found = fs::read_dir(dir).into_iter().flatten().flatten();
        files.extend(found.map(|e| e.path()).filter(|f| f.is_file()));
    }
    files.sort();
    let lines = files.iter().map(|f| {
        let name = f.strip_prefix(p.layout.intent_git()).unwrap_or(f);
        [name.to_string_lossy().as_ref(), &hash_of(f)].join("\n")
    });
    let all = lines.collect::<Vec<_>>().join("\n");
    util::sha256_hex(all.as_bytes())[..16].to_string()
}

// ---- the reminder ----

/// The file that the session writes its state into: the ledger of the intent it is tied to or, with no such tie, the
/// state file of the open job it works on. None for a lead with no ledger, and for a session that wrote no state, whatever
/// jobs it looked at.
fn file_of(p: &Project, session: &str) -> Option<PathBuf> {
    if p.layout.has_intent() {
        let ledger = p.layout.intent_git().join(FILE);
        let is_there = crate::store::shape::writable(p) && ledger.is_file();
        return is_there.then_some(ledger);
    }
    let (p, name) = reading::work_of(p, session)?;
    Some(p.layout.states_dir().join(name))
}

/// The job whose state file the call writes, with its intent in hand.
fn job_written(p: &Project, payload: &Value) -> Option<(Project, String)> {
    let tool = payload["tool_name"].as_str().unwrap_or("");
    let cwd = payload["cwd"].as_str().map_or(p.root.as_path(), Path::new);
    let files = paths::written(tool, &payload["tool_input"], cwd, p);
    let intents = layout::intents_of(&p.root).into_iter();
    let mut all = intents.filter_map(|(space, intent)| p.clone().with_intent(&space, &intent).ok());
    all.find_map(|p| {
        let dir = p.layout.states_dir();
        let dir = dir.strip_prefix(&p.root).ok()?;
        let mut names = files
            .iter()
            .filter_map(|f| Path::new(f).strip_prefix(dir).ok()?.to_str());
        let name = names.find(|name| jobs::read(&p, name).is_ok())?.to_string();
        Some((p, name))
    })
}

/// What a tool call did.
#[derive(PartialEq)]
enum Did {
    Nothing,
    /// It wrote a file of the project, or moved a branch on with git.
    Work,
    /// It wrote the state itself.
    State,
}

fn what_it_did(p: &Project, payload: &Value, state: &Path) -> Did {
    let tool = payload["tool_name"].as_str().unwrap_or("");
    let input = &payload["tool_input"];
    let cwd = payload["cwd"].as_str().map_or(p.root.as_path(), Path::new);
    let files = paths::written(tool, input, cwd, p);
    let state = state.strip_prefix(&p.root).unwrap_or(state);
    if files.iter().any(|f| Path::new(f) == state) {
        return Did::State;
    }
    match !files.is_empty() || runs_work(payload) {
        true => Did::Work,
        false => Did::Nothing,
    }
}

fn runs_work(payload: &Value) -> bool {
    let command = payload["tool_input"]["command"].as_str().unwrap_or("");
    let pattern = |verb: &&str| ["git", *verb, "*"].join(" ");
    command.contains("git")
        && WORK
            .iter()
            .any(|verb| super::hooktable::runs(command, &pattern(verb)))
}

/// After a tool call: note that the session worked, or that it wrote its state.
pub(crate) fn after_a_tool(dir: &Path, session: &str, payload: &Value) {
    // What an agent does is no work of the session that leads it, and nobody can tell whose state it writes.
    if !payload["agent_id"].as_str().unwrap_or("").is_empty() {
        return;
    }
    let writes = paths::names_a_file(payload["tool_name"].as_str().unwrap_or(""));
    if !(writes || runs_work(payload)) {
        return;
    }
    let Some(p) = crate::context::open::open_project(dir, session) else {
        return;
    };
    if writes {
        if let Some((p, job)) = job_written(&p, payload) {
            reading::works_on(&p, session, &job);
        }
    }
    let Some(path) = seen_file(&p, session) else {
        return;
    };
    let had = read_seen(&path);
    let Some(file) = file_of(&p, session) else {
        return;
    };
    let had = had.filter(|s| s.file == file);
    let did = what_it_did(&p, payload, &file);
    if did == Did::Nothing {
        return;
    }
    // In the first turn that is seen nobody knows whether the text was written in it, so no text is kept as the one before.
    let mut seen = had.clone().unwrap_or_else(|| Seen {
        file,
        ..Seen::default()
    });
    match did {
        Did::State => seen.wrote = true,
        _ => seen.worked = true,
    }
    if had.as_ref() != Some(&seen) {
        write_seen(&path, &seen);
    }
}

/// How many turns with work have to end on the same text before the session hears of it.
const TURNS: u32 = 2;

/// At the end of a turn: count it, when the session worked in it and its state still says what it said before. An end that
/// was turned back before belongs to a turn that was counted.
pub(crate) fn turn_ends(p: &Project, session: &str, again: bool) {
    let found = seen_file(p, session).and_then(|path| Some((read_seen(&path)?, path)));
    let Some((seen, path)) = found else { return };
    let now = hash_of(&seen.file);
    let mut next = Seen {
        last: now.clone(),
        worked: false,
        ..seen.clone()
    };
    if seen.last != now {
        next.turns = 0;
    } else if seen.worked && !again {
        next.turns += 1;
    }
    if next.turns > 0 && seen.wrote {
        next.behind = Some(now);
    }
    if next != seen {
        write_seen(&path, &next);
    }
}

/// At the start of a turn: one line, when the session worked on for some turns and its state still says what it said
/// before. Once for each text. It is context and holds nothing up.
pub(crate) fn at_turn_start(p: &Project, session: &str) -> Option<String> {
    let path = seen_file(p, session)?;
    let seen = read_seen(&path).filter(|s| s.turns >= TURNS)?;
    let now = hash_of(&seen.file);
    let is_due = seen.last == now && seen.reminded.as_ref() != Some(&now);
    if !is_due || file_of(p, session).as_ref() != Some(&seen.file) {
        return None;
    }
    let shown = seen.file.strip_prefix(&p.root).unwrap_or(&seen.file);
    let shown = shown.display().to_string();
    let job = seen.file.file_name().unwrap_or_default();
    let job = job.to_string_lossy().into_owned();
    let line = match p.layout.has_intent() {
        true => t("around.state.remind", &[("path", &shown)]),
        false => t(
            "around.state.remind.job",
            &[("path", &shown), ("job", &job)],
        ),
    };
    write_seen(
        &path,
        &Seen {
            reminded: Some(now),
            ..seen
        },
    );
    Some(line)
}
