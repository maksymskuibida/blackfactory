//! `bf cleanup add|done|stays|list`: the cleanup list of the intent. Each of the first three writes one event;
//! `list` reads the log, looks at the disk and measures sizes. Whether an entry blocks the finish is the
//! deciding function's word, not this command's. A machine without the key writes its own file instead of the
//! log, and every machine lists those lines with the sealed entries (`reader::own`).

use super::{checked, out, Args};
use crate::around::cleanup::{self, Entry, Input, OldRuns, Presence};
use crate::around::setters::Asker;
use crate::around::sizes::{self, Size};
use crate::around::worktrees;
use crate::cli::context_of;
use crate::events;
use crate::flowcmd::events::{list_shown, LIST_SHOWN};
use crate::hook::MakeCx;
use crate::oldrun::outside_git::Folder;
use crate::oldrun::state::Entry as RunState;
use crate::reader::own::{self, CleanupList, PREFIX};
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::IDS_BEFORE;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MEASURE_CAP: Duration = Duration::from_secs(3);
const MEASURE_THREADS: usize = 4;

pub(crate) fn cmd_cleanup(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    // The bare word lists.
    if !matches!(sub, "" | "add" | "done" | "stays" | "list") {
        return Err(from_key("around.cleanup.refuse.sub", &[]));
    }
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    if matches!(sub, "" | "list") {
        crate::around::wake::list_what_is_left(&mut cx);
    }
    let log = cx.log_lines()?;
    let lines = own::read(&p);
    let joined = own::cleanup_list(&own::sealed_cleanup(&log), &log, &lines);
    let reader = crate::reader::is_reader(&p);
    match sub {
        "add" => add(args, &mut cx, &joined.entries, reader),
        "done" => {
            let marked = done(args, &p, &joined, &log, reader);
            // What was marked done names no worktree from here on, also when only some of it could be.
            refresh_targets(&p, &mut cx);
            marked
        }
        "stays" => stays(args, &p, &joined, &log, reader),
        _ => {
            list(args, &cx, &joined, &lines)?;
            note_read(args, &p, &log, reader);
            Ok(())
        }
    }
}

/// The session's identity, as its own file names it.
fn speaker(args: &Args) -> String {
    let session = context_of(args).ok().and_then(|c| c.session_id);
    own::identity(session.as_deref())
}

fn input_error(e: Input, kind: &str, key: &str) -> Fail {
    match e {
        Input::UnknownKind(k) => from_key("around.cleanup.refuse.kind", &[("kind", &k)]),
        Input::EmptyTarget => from_key("around.cleanup.refuse.target", &[]),
        Input::EmptyWhy if !key.is_empty() => {
            from_key("around.cleanup.refuse.why", &[("key", key)])
        }
        Input::EmptyWhy => from_key("around.cleanup.refuse.target", &[("kind", kind)]),
        Input::BadKey(k) => from_key("around.cleanup.refuse.bad_key", &[("key", &k)]),
        Input::KeyUsed(k) | Input::UnknownKey(k) => {
            from_key("around.cleanup.refuse.key", &[("key", &k)])
        }
    }
}

/// Who runs the command, as the guard named the call: the session, with the agent after a slash. Empty when the
/// engine could not tell. The entry of a session keeps it, because it says whether that session is under another.
fn by(p: &Project, args: &Args) -> String {
    let named = crate::guard::caller::take(p, args).ok();
    named.map(|c| c.who()).unwrap_or_default()
}

fn who() -> String {
    std::env::var("CLAUDE_CODE_SESSION_ID")
        .or_else(|_| std::env::var("CLAUDE_SESSION_ID"))
        .unwrap_or_default()
}

/// The words after the sub-command, from this place on. A call may name several things at once.
fn several(args: &Args, from: usize) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for word in args.pos.iter().skip(from).map(String::as_str) {
        if !out.contains(&word) {
            out.push(word);
        }
    }
    if out.is_empty() {
        out.push("");
    }
    out
}

/// Say what was done to each. One thing keeps the form it always had, and several are a list under `word`. What was
/// written before a failure is said all the same, so that nobody writes it twice.
fn said(args: &Args, word: &str, done: Vec<(Value, String)>, failed: Option<Fail>) -> R<()> {
    let (mut data, lines): (Vec<Value>, Vec<String>) = done.into_iter().unzip();
    if !lines.is_empty() {
        let one = data.len() == 1 && failed.is_none();
        let data = if one {
            data.remove(0)
        } else {
            json!({word: data})
        };
        out(args, &data, || lines.join("\n"));
    }
    failed.map_or(Ok(()), Err)
}

fn add(args: &Args, cx: &mut Cx, entries: &[Entry], reader: bool) -> R<()> {
    let p = &cx.project().clone();
    let kind = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    let targets = several(args, 3);
    let why = args.flag("why").unwrap_or("");
    let given = args.flag("key").filter(|k| !k.trim().is_empty());
    if let Some(k) = given.filter(|k| k.starts_with(PREFIX)) {
        return Err(from_key("around.cleanup.refuse.key_taken", &[("key", k)]));
    }
    if let Some(k) = given.filter(|_| targets.len() > 1) {
        return Err(from_key("around.cleanup.refuse.one_key", &[("key", k)]));
    }
    // A path is stored whole, so that it names the same thing from any folder.
    let whole = |target: &str| match cleanup::names_a_path(kind)
        && !target.is_empty()
        && !args.has("remote")
    {
        true => crate::around::worktrees::norm(&super::start_dir(args).join(target)),
        false => target.to_string(),
    };
    let mut targets: Vec<String> = targets.into_iter().map(whole).collect();
    // Two ways to write one path are one thing.
    let mut seen = BTreeSet::new();
    targets.retain(|x| seen.insert(x.clone()));
    let by = by(p, args);
    // Each is looked at before the first is written: a call is taken whole or not at all.
    let mut events = Vec::new();
    for target in &targets {
        let (k, mut data) = cleanup::add_event(entries, kind, target, &who(), why, given)
            .map_err(|e| input_error(e, kind, ""))?;
        if kind == "session" && !reader {
            data["by"] = json!(by);
        }
        // A sealed entry says where its thing is, so that another machine with the key does not look for it here.
        if !reader {
            data["machine"] = json!(own::machine(p)?);
            if args.has("remote") {
                data["place"] = json!("remote");
            }
        }
        events.push((k, data));
    }
    let mut write = |k: &str, data: Value| -> R<String> {
        if reader {
            let mut line = data;
            line["place"] = json!(match args.has("remote") {
                true => "remote",
                false => "machine",
            });
            return own::write(p, &speaker(args), k, line);
        }
        match given {
            Some(key) => {
                events::append(p, k, data)?;
                Ok(key.to_string())
            }
            None => crate::flowcmd::numbered::append(cx, k, data),
        }
    };
    let (mut done, mut failed) = (Vec::new(), None);
    for (target, (k, data)) in targets.iter().zip(events) {
        match write(&k, data) {
            Ok(key) => {
                let of = [("key", key.as_str()), ("kind", kind), ("target", target)];
                let line = t("around.cleanup.added", &of);
                done.push((json!({"key": key, "kind": kind, "target": target}), line));
            }
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    refresh_targets(p, cx);
    said(args, "added", done, failed)
}

fn path_of(e: &Entry) -> Option<PathBuf> {
    cleanup::names_a_path(&e.kind).then(|| PathBuf::from(&e.target))
}

/// The entries to which a sync gave a new key: the present one, and those they had before.
fn moved(log: &[Value]) -> impl Iterator<Item = (&str, Vec<&str>)> {
    let added = log.iter().filter(|l| l["kind"] == cleanup::ADDED);
    added.filter_map(|l| {
        let before = l[IDS_BEFORE].as_array()?;
        let before = before.iter().filter_map(Value::as_str).collect();
        Some((l["key"].as_str()?, before))
    })
}

/// Whether the session read the list since the key stands for another entry.
fn was_read(log: &[Value], key: &str, session: &str) -> bool {
    log.iter().any(|l| {
        let mut keys = l["cleanup"].as_array().into_iter().flatten();
        l["kind"] == LIST_SHOWN && l["session"] == session && keys.any(|k| k == key)
    })
}

/// The entries that had this key before a sync gave them a new one, each with its present key.
fn renamed_from(list: &CleanupList, log: &[Value], key: &str) -> Vec<String> {
    let now = moved(log).filter(|(_, before)| before.contains(&key));
    let now = now.map(|(now, _)| now);
    now.map(|key| {
        let entry = list.entries.iter().find(|e| e.key == key);
        t("around.cleanup.named", &named_in_words(key, entry))
    })
    .collect()
}

/// Refuse a key that stood for another entry before a sync, until this session read the list again: whoever knew the key
/// from before may mean the other entry.
fn knows_key(asker: &Asker, list: &CleanupList, log: &[Value], key: &str) -> R<()> {
    let now = renamed_from(list, log, key);
    if now.is_empty() || was_read(log, key, asker.session()) {
        return Ok(());
    }
    let entry = list.entries.iter().find(|e| e.key == key);
    let here = t("around.cleanup.what", &named_in_words(key, entry));
    let of = [("key", key), ("now", &now.join(", ")), ("here", &here)];
    Err(from_key("around.cleanup.refuse.renamed", &of))
}

/// Note that this session read the entries whose key stood for another one before a sync. The data form shows nobody
/// anything. The list is printed all the same when the line cannot be written, and a later command says what to do.
fn note_read(args: &Args, p: &Project, log: &[Value], reader: bool) {
    if reader || args.has("json") || !crate::hook::shape::writable(p) {
        return;
    }
    let mut keys: BTreeSet<&str> = moved(log).flat_map(|(_, before)| before).collect();
    if keys.is_empty() {
        return;
    }
    let asker = Asker::of(p, args);
    let Some(session) = asker.reads_for() else {
        return;
    };
    keys.retain(|key| !was_read(log, key, session));
    if keys.is_empty() {
        return;
    }
    // Apart from the entries of the open list: a key that somebody chose may look like the id of one.
    let mut line = list_shown(&[], &[], &[]);
    line["cleanup"] = json!(keys);
    line["session"] = json!(session);
    let _ = events::append(p, LIST_SHOWN, line);
}

/// Whether the caller may close an entry. A reader closes only what its own session added without a seal; a sealed entry
/// takes the key.
fn may_close(
    args: &Args,
    p: &Project,
    list: &CleanupList,
    key: &str,
    reader: bool,
    word: &str,
) -> R<()> {
    if !reader {
        return Ok(());
    }
    let me = speaker(args);
    let here = own::machine(p)?;
    let mine = |e: &Entry| {
        let from = list.places.get(key).map_or("", |(machine, _)| machine);
        e.key == key && key.starts_with(PREFIX) && own::same_speaker((&e.who, from), (&me, &here))
    };
    if !list.entries.iter().any(mine) {
        return Err(crate::reader::sealed_no(p, &["cleanup", word].join(" ")));
    }
    Ok(())
}

/// Record that an entry was closed, after [`may_close`].
fn close(args: &Args, p: &Project, reader: bool, (kind, data): (String, Value)) -> R<()> {
    match reader {
        true => own::write(p, &speaker(args), &kind, data).map(drop),
        false => events::append(p, &kind, data).map(drop),
    }
}

fn done(args: &Args, p: &Project, list: &CleanupList, log: &[Value], reader: bool) -> R<()> {
    let asker = Asker::of(p, args);
    let each = several(args, 2).into_iter();
    let ready: Vec<_> = each
        .map(|key| Ok((key, done_ready(args, p, list, log, reader, &asker, key)?)))
        .collect::<R<_>>()?;
    let (mut lines, mut failed) = (Vec::new(), None);
    for (key, event) in ready {
        match close(args, p, reader, event) {
            Ok(()) => lines.push(done_said(p, list, key)),
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    said(args, "done", lines, failed)
}

/// The event that takes one entry off, or the refusal.
fn done_ready(
    args: &Args,
    p: &Project,
    list: &CleanupList,
    log: &[Value],
    reader: bool,
    asker: &Asker,
    key: &str,
) -> R<(String, Value)> {
    let entries = &list.entries;
    let (k, mut data) = cleanup::done_event(entries, key).map_err(|e| input_error(e, "", key))?;
    if !reader {
        knows_key(asker, list, log, key)?;
        data["by"] = json!(asker.by());
    }
    let entry = entries.iter().find(|e| e.key == key);
    let another = entry.is_some_and(|e| elsewhere_word(p, list, e) == Some("machine"));
    // The key machine closes an entry without a seal, or one of another machine, with a sentence of why.
    if !reader && (key.starts_with(PREFIX) || another) {
        let why = args.flag("why").unwrap_or("").trim().to_string();
        if why.is_empty() {
            let refusal = match key.starts_with(PREFIX) {
                true => "reader.cleanup.why",
                false => "reader.cleanup.why_there",
            };
            return Err(from_key(refusal, &[("key", key)]));
        }
        data["why"] = json!(why);
    }
    may_close(args, p, list, key, reader, "done")?;
    Ok((k, data))
}

/// What is said of an entry that was taken off.
fn done_said(p: &Project, list: &CleanupList, key: &str) -> (Value, String) {
    let entry = list.entries.iter().find(|e| e.key == key);
    let another = entry.is_some_and(|e| elsewhere_word(p, list, e) == Some("machine"));
    // A path that is still there is not refused: the mark is recorded and the list shows it as still there.
    let still = entry
        .filter(|e| !own::elsewhere(p, list, e))
        .and_then(path_of)
        .filter(|path| path.exists());
    let note = still.map(|path| {
        let size = sizes::disk_use(&path, MEASURE_CAP);
        cleanup::still_there_note(size.as_ref())
    });
    let data = json!({"key": key, "still_there": note.is_some()});
    let mut lines = vec![t("around.cleanup.done", &named_in_words(key, entry))];
    lines.extend(note);
    if another {
        lines.push(t("reader.cleanup.done_there", &[]));
    }
    (data, lines.join("\n"))
}

/// The entry that a key stands for: a sync can give the key to the entry of another machine.
fn named_in_words<'a>(key: &'a str, entry: Option<&'a Entry>) -> [(&'a str, &'a str); 3] {
    let of = |field: fn(&Entry) -> &str| entry.map_or("", field);
    [
        ("key", key),
        ("kind", of(|e| &e.kind)),
        ("target", of(|e| &e.target)),
    ]
}

fn stays(args: &Args, p: &Project, list: &CleanupList, log: &[Value], reader: bool) -> R<()> {
    let entries = &list.entries;
    let why = args.flag("why").unwrap_or("");
    let asker = Asker::of(p, args);
    let mut ready = Vec::new();
    for key in several(args, 2) {
        let event = cleanup::stays_event(entries, key, why).map_err(|e| input_error(e, "", key))?;
        if !reader {
            knows_key(&asker, list, log, key)?;
        }
        may_close(args, p, list, key, reader, "stays")?;
        ready.push((key, event));
    }
    let (mut lines, mut failed) = (Vec::new(), None);
    for (key, event) in ready {
        if let Err(e) = close(args, p, reader, event) {
            failed = Some(e);
            break;
        }
        let entry = entries.iter().find(|e| e.key == key);
        let mut line = t("around.cleanup.stays_done", &named_in_words(key, entry));
        if entry.is_some_and(|e| elsewhere_word(p, list, e) == Some("machine")) {
            line = [line, t("around.cleanup.stays_there", &[])].join(" ");
        }
        lines.push((json!({"key": key, "stays": true}), line));
    }
    said(args, "stays", lines, failed)
}

fn refresh_targets(p: &Project, cx: &mut Cx) {
    if let Ok(log) = cx.log_lines() {
        keep_targets(p, &own::whole_cleanup(p, &log));
    }
}

fn targets_file(p: &Project) -> PathBuf {
    p.state_dir().join("cleanup-targets.json")
}

type Targets = std::collections::BTreeMap<String, std::collections::BTreeSet<String>>;

/// The paths each intent's list names: a worktree another intent's list holds is not nobody's.
fn kept_targets(p: &Project) -> Targets {
    let text = std::fs::read_to_string(targets_file(p)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// The paths on this machine that the list still names: not what was taken off, and nothing of another machine.
pub(crate) fn named(p: &Project, list: &CleanupList) -> Vec<PathBuf> {
    let entries = list.entries.iter();
    entries
        .filter(|e| e.state != cleanup::State::Done && !own::elsewhere(p, list, e))
        .filter_map(path_of)
        .collect()
}

/// The folders and files on this machine that the list names. An entry of the kind `other` can name one too, and keeps
/// its path as it was typed: one that is not whole is looked for in the project, unless a branch has that name.
fn folders(p: &Project, list: &CleanupList) -> Vec<Folder> {
    let here = list.entries.iter().filter(|e| !own::elsewhere(p, list, e));
    // Branches are entries of this kind too, and a branch can have the name of a folder of the project.
    let is_branch = |name: &str| {
        let branch = ["refs/heads/", name].concat();
        let args = ["show-ref", "--verify", "--quiet", &branch];
        let mut asked = p
            .repos
            .iter()
            .map(|r| crate::gitx::run(&r.path, &args, &[]));
        !Path::new(name).is_absolute() && asked.any(|o| o.is_ok_and(|o| o.ok))
    };
    let path =
        |e: &&Entry| cleanup::names_a_path(&e.kind) || (e.kind == "other" && !is_branch(&e.target));
    here.filter(path)
        .map(|e| Folder {
            path: p.root.join(&e.target),
            build: e.kind == "build",
        })
        .collect()
}

/// The folders that the list of the intent in hand names, and those that the lists of the other intents named when they
/// were read last. A list that cannot be read is left out: the commands of an old run stop at no log but their own.
pub(crate) fn listed_folders(cx: &mut Cx) -> Vec<Folder> {
    let p = &cx.project().clone();
    let mut all = match p.layout.has_intent() {
        true => folders(
            p,
            &own::whole_cleanup(p, &cx.log_lines().unwrap_or_default()),
        ),
        false => Vec::new(),
    };
    for path in kept_targets(p).into_values().flatten().map(PathBuf::from) {
        if !all.iter().any(|x| x.path == path) {
            let build = path.ends_with("target") || path.ends_with("node_modules");
            all.push(Folder { path, build });
        }
    }
    all
}

/// Keeps what the list of the intent in hand names now. Every read of the list calls it, so that entries
/// made before, or brought by sync, are known too.
pub(crate) fn keep_targets(p: &Project, list: &CleanupList) {
    let mine: std::collections::BTreeSet<String> = named(p, list)
        .iter()
        .map(|x| x.to_string_lossy().into_owned())
        .collect();
    let mut all = kept_targets(p);
    let intent = [p.space(), p.intent()].join("/");
    // An old project is read and nothing of it changes, and a list that never held a path leaves no file.
    let nothing = mine.is_empty() && !all.contains_key(&intent);
    if nothing || all.get(&intent) == Some(&mine) || !crate::hook::shape::writable(p) {
        return;
    }
    all.insert(intent, mine);
    // Without the kept copy the worktree shows as nobody's in the other intents, and no more.
    let _ = std::fs::create_dir_all(p.state_dir());
    let _ = crate::util::atomic_write(&targets_file(p), json!(all).to_string().as_bytes());
}

fn size_json(s: &Option<Size>) -> Value {
    match s {
        Some(s) => json!({"bytes": s.bytes, "files": s.files, "partial": s.partial}),
        None => Value::Null,
    }
}

fn sizes_file(p: &Project) -> PathBuf {
    let name = ["cleanup-sizes", p.space(), p.intent(), "json"].join(".");
    p.state_dir().join(name)
}

/// The sizes the last `bf cleanup list` measured, by key: the status is polled and never measures.
pub(crate) fn kept_sizes(p: &Project) -> std::collections::BTreeMap<String, Size> {
    let text = std::fs::read_to_string(sizes_file(p)).unwrap_or_default();
    let kept: std::collections::BTreeMap<String, (u64, bool)> =
        serde_json::from_str(&text).unwrap_or_default();
    kept.into_iter()
        .map(|(key, (bytes, partial))| {
            let size = Size {
                bytes,
                files: 0,
                partial,
            };
            (key, size)
        })
        .collect()
}

fn keep_sizes(p: &Project, entries: &[Entry], measured: &[Option<Size>]) {
    let kept: std::collections::BTreeMap<&str, (u64, bool)> = entries
        .iter()
        .zip(measured)
        .filter_map(|(e, s)| s.map(|s| (e.key.as_str(), (s.bytes, s.partial))))
        .collect();
    // Without the kept copy the status names no sizes, and no more.
    let _ = std::fs::create_dir_all(p.state_dir());
    let text = json!(kept).to_string();
    let _ = crate::util::atomic_write(&sizes_file(p), text.as_bytes());
}

fn list(args: &Args, cx: &Cx, joined: &CleanupList, read: &own::Lines) -> R<()> {
    let p = cx.project();
    let entries = &joined.entries;
    keep_targets(p, joined);
    let measure = !args.has("no-size");
    let paths: Vec<(usize, PathBuf)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !own::elsewhere(p, joined, e))
        .filter_map(|(i, e)| path_of(e).filter(|x| x.exists()).map(|x| (i, x)))
        .collect();
    let mut measured: Vec<Option<Size>> = vec![None; entries.len()];
    if measure && !paths.is_empty() {
        let just: Vec<PathBuf> = paths.iter().map(|(_, x)| x.clone()).collect();
        for ((i, _), s) in paths
            .iter()
            .zip(sizes::measure_all(&just, MEASURE_THREADS, MEASURE_CAP))
        {
            measured[*i] = s;
        }
    }
    if measure {
        keep_sizes(p, entries, &measured);
    }
    let presence = |e: &Entry| match path_of(e).filter(|_| !own::elsewhere(p, joined, e)) {
        None => Presence::NoPath,
        Some(x) if x.exists() => Presence::Still,
        Some(_) => Presence::Gone,
    };
    let nobodys = nobodys(p, &named(p, joined));
    let rows: Vec<Value> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({
                "key": e.key, "kind": e.kind, "target": e.target, "why": e.why,
                "state": match e.state {
                    cleanup::State::Left => "left",
                    cleanup::State::Done => "done",
                    cleanup::State::Stays => "stays",
                },
                "stays_why": e.stays_why,
                "present": match presence(e) {
                    Presence::Still => json!(true),
                    Presence::Gone => json!(false),
                    Presence::NoPath => Value::Null,
                },
                "size": size_json(&measured[i]),
                "elsewhere": elsewhere_word(p, joined, e),
                "who": e.who,
                "sealed": !e.key.starts_with(PREFIX),
            })
        })
        .collect();
    let ignored: Vec<Value> = joined
        .ignored
        .iter()
        .map(|(key, who)| json!({"key": key, "who": who}))
        .collect();
    let mut outside = super::oldrun::outside_git(cx, &folders(p, joined));
    outside.first_few();
    let of_runs: Vec<Value> = nobodys
        .iter()
        .filter(|x| !x.runs.is_empty())
        .map(|x| {
            let waits = x.old == OldRuns::Waiting;
            let set_aside = x.old == OldRuns::SetAside;
            json!({"path": x.path, "runs": x.runs, "waits": waits, "set_aside": set_aside})
        })
        .collect();
    let paths: Vec<&String> = nobodys.iter().map(|x| &x.path).collect();
    let v = json!({"entries": rows, "nobodys": paths, "of_old_runs": of_runs, "outside_git": outside, "ignored": ignored, "skipped": read.skipped,
        "damaged": read.damaged,
        "checked": crate::reader::holds_key(p)});
    out(args, &v, || {
        let mut lines: Vec<String> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let line = cleanup::line(e, measured[i].as_ref(), presence(e));
                own::row_words(p, joined, e, line)
            })
            .collect();
        if lines.is_empty() {
            lines.push(cleanup::empty_line());
        }
        // Before the entries: whoever takes them off one by one reads this first.
        lines.splice(0..0, outside.lines(false, &super::oldrun::all_of(None)));
        for (key, who) in &joined.ignored {
            lines.push(t("reader.cleanup.ignored", &[("key", key), ("who", who)]));
        }
        for x in &nobodys {
            lines.push(cleanup::nobody_line(&x.path, &x.runs, x.old));
        }
        lines.extend(read.left_out());
        lines.join("\n")
    });
    Ok(())
}

/// Where the thing is when it is not on this machine: `remote` or `machine`.
fn elsewhere_word(p: &Project, list: &CleanupList, e: &Entry) -> Option<&'static str> {
    if !own::elsewhere(p, list, e) {
        return None;
    }
    let remote = match list.places.get(&e.key) {
        Some((_, place)) => place == "remote",
        None if e.remote => true,
        // A sealed entry that names no machine: nothing says where its thing is.
        None if e.machine.is_empty() => return None,
        None => false,
    };
    Some(if remote { "remote" } else { "machine" })
}

/// What is left on the cleanup list, one line each, for a hook: who said it and that it has no seal where
/// that is so, and no look at a path of another machine. No size is measured.
pub(crate) fn left_lines(p: &Project, log: &[Value]) -> Vec<String> {
    let joined = own::cleanup_list(&own::sealed_cleanup(log), log, &own::read(p));
    joined
        .entries
        .iter()
        .filter(|e| e.state == cleanup::State::Left)
        .map(|e| {
            let present = if !cleanup::names_a_path(&e.kind) || own::elsewhere(p, &joined, e) {
                Presence::NoPath
            } else if Path::new(&e.target).exists() {
                Presence::Still
            } else {
                Presence::Gone
            };
            own::row_words(p, &joined, e, cleanup::line(e, None, present))
        })
        .collect()
}

/// A worktree that no entry names.
pub(crate) struct Nobodys {
    pub path: String,
    /// The old runs it belongs to.
    pub runs: Vec<String>,
    pub old: OldRuns,
}

/// The worktrees of the project's repositories that no entry names, each with the old runs it belongs to. A repository
/// git cannot list is skipped.
pub(crate) fn nobodys(p: &Project, named: &[PathBuf]) -> Vec<Nobodys> {
    let mut named = named.to_vec();
    named.extend(kept_targets(p).into_values().flatten().map(PathBuf::from));
    let named = named.as_slice();
    let mut found = Vec::new();
    for repo in &p.repos {
        let Ok(listing) = crate::gitx::run(&repo.path, &["worktree", "list", "--porcelain"], &[])
        else {
            continue;
        };
        if !listing.ok {
            continue;
        }
        let all = worktrees::parse_porcelain(&listing.stdout);
        let main: &Path = &repo.path;
        let of = worktrees::nobodys(&all, named).into_iter();
        found.extend(of.filter(|w| w.path != main).cloned());
    }
    let asked: Vec<&worktrees::Worktree> = found.iter().collect();
    let mut runs = crate::oldrun::places::runs(&p.root, &p.state_dir(), &asked);
    let waiting = match runs.is_empty() {
        true => Vec::new(),
        false => crate::oldrun::unhandled(&p.root, &p.state_dir()),
    };
    let states = crate::oldrun::state::read(&p.state_dir());
    let aside = |run: &String| matches!(states.get(run), Some(RunState::Aside { .. }));
    let one = |w: &worktrees::Worktree| {
        let runs: Vec<String> = runs.remove(&w.path).unwrap_or_default();
        let old = if runs.iter().any(|run| waiting.contains(run)) {
            OldRuns::Waiting
        } else if runs.iter().any(aside) {
            OldRuns::SetAside
        } else {
            OldRuns::Past
        };
        Nobodys {
            path: w.path.to_string_lossy().into_owned(),
            old,
            runs,
        }
    };
    found.iter().map(one).collect()
}
