//! What the hook table and the built-in notices say: at an event of the harness, and before a tool call
//! the guard allows. Nothing here refuses or turns a call away, and every failure is silence. The one entry that
//! stops a call, set by the lead, is asked first and stands in `refuse`.

use crate::around::actions;
use crate::around::hooktable::{self, Action, Call, End, Entry};
use crate::around::notices::{self, Facts, Public};
use crate::around::who::Who;
use crate::around::{duties, limits, paths, pulse};
use crate::events::hooklog;
use crate::flow::decide::decide;
use crate::flowcmd::gather::{gather, gather_log, Gathered, Want};
use crate::hook::MakeCx;
use crate::remote::notice;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The part of a tool call's hook limit a command entry may use: the guard's own judging comes first.
const BEFORE_TOOL_LIMIT_SECS: u64 = 2;
/// The part of that limit all waits for a lock may take together, in milliseconds.
const LOCK_WAIT_MS: u64 = 1_500;
/// The limit of an event's hook that the adapter does not name, in seconds.
const EVENT_LIMIT_SECS: u64 = 5;
/// The seconds of a hook's limit kept for reading and writing the answer.
const MARGIN_SECS: u64 = 1;

fn text_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

pub(super) fn intent_of(p: &Project) -> String {
    if p.layout.has_intent() {
        format!("{}/{}", p.space(), p.intent())
    } else {
        String::new()
    }
}

pub(super) fn call_of<'a>(event: &'a str, payload: &'a Value, intent: &'a str) -> Call<'a> {
    Call {
        event,
        tool: text_of(payload, "tool_name"),
        command: payload
            .get("tool_input")
            .map_or("", |i| text_of(i, "command")),
        session: text_of(payload, "session_id"),
        // A subagent's payload names its agent; the main session has no role.
        role: text_of(payload, "agent_type"),
        agent: text_of(payload, "agent_id"),
        intent,
        paths: &[],
    }
}

/// The file the call writes, for a table that has an entry with a path. Else it is not looked for.
pub(super) fn paths_of(p: &Project, entries: &[Entry], payload: &Value) -> Vec<String> {
    if entries.iter().all(|e| e.path.is_empty()) {
        return Vec::new();
    }
    let input = payload.get("tool_input").unwrap_or(&Value::Null);
    let cwd = payload.get("cwd").and_then(Value::as_str);
    let cwd = cwd.map_or(p.root.as_path(), Path::new);
    paths::written(text_of(payload, "tool_name"), input, cwd, p)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the table says at an event on a machine without the key: its reminders and notices, each marked as not
/// checked here. No command and no engine action runs. A run of the old flow is treated as elsewhere.
pub(super) fn on_reader(
    p: &Project,
    event: &str,
    payload: &Value,
    make_cx: &MakeCx,
) -> Option<Value> {
    let shown = hooklog::shown_on_reader(&p.root);
    if shown.iter().all(|e| e.event != event) {
        return None;
    }
    reminders(&mut make_cx(&with_no_old_run(p.clone())), event, payload)
}

/// The answer to an event of the harness from the entries registered for it, or nothing.
pub(super) fn reminders(cx: &mut Cx, event: &str, payload: &Value) -> Option<Value> {
    let p = cx.project().clone();
    let reader = crate::reader::is_reader(&p);
    // A machine without the key may have no state folder: what a hook remembers there lies in the project's
    // local folder.
    let (state, entries) = if reader {
        (p.dot_bf(), hooklog::shown_on_reader(&p.root))
    } else {
        (p.state_dir(), hooktable::entries(&p.state_dir()))
    };
    hooktable::mark_reached(&state, event);
    // A stop is turned back once in a turn, and only that: a command or an action of the engine runs at
    // every stop, and a reminder is not used up on a stop that cannot be turned back.
    let stop = matches!(event, "stop" | "subagent-stop");
    let owed = stop && !reader && duties::any(&state);
    if !owed && entries.iter().all(|e| e.event != event) {
        return None;
    }
    let intent = intent_of(&p);
    let written = paths_of(&p, &entries, payload);
    let mut call = call_of(event, payload, &intent);
    call.paths = &written;
    // Each agent ends its own turns: its stop is counted apart from the main session's.
    let turn = match text_of(payload, "agent_id") {
        "" => call.session.to_string(),
        agent => format!("{}-{agent}", call.session),
    };
    let may_say = !stop || {
        let active = payload
            .get("stop_hook_active")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let last = hooktable::read_stop_mark(&state, &turn);
        hooktable::stop_may_turn_back(active, last, now_secs())
    };
    let run: Vec<Entry> = entries
        .into_iter()
        .filter(|e| {
            let says = may_say && !hooktable::MUTE_EVENTS.contains(&event);
            says || match &e.action {
                // It remembers what it told, so it waits for a stop that can tell.
                Action::Engine { name } => name != hooktable::PULSE,
                action => matches!(action, Action::Command { .. }),
            }
        })
        .collect();
    let limit = crate::hooks::limit_secs(event).unwrap_or(EVENT_LIMIT_SECS);
    let mut texts = fire(cx, &run, &call, limit);
    // The open duties stand in one text with the reminders, so a turn is still turned back at most once.
    if owed && may_say {
        texts.extend(duties::at_turn_end(cx, &Who::of_payload(payload)));
    }
    if !may_say || texts.is_empty() || hooktable::MUTE_EVENTS.contains(&event) {
        return None;
    }
    let text = texts.join("\n\n");
    let answer = crate::hooks::answer_for(event, &text).or_else(|| wider_answer(event, &text))?;
    if stop {
        let _ = hooktable::write_stop_mark(&state, &turn, now_secs());
    }
    Some(answer)
}

/// The answer form of an event that the adapter does not name, where only the table speaks.
fn wider_answer(event: &str, text: &str) -> Option<Value> {
    let context = |name: &str| json!({"hookSpecificOutput": {"hookEventName": name, "additionalContext": text}});
    match event {
        "subagent-stop" => Some(json!({"decision": "block", "reason": text})),
        "post-tool" => Some(context("PostToolUse")),
        "prompt" => Some(context("UserPromptSubmit")),
        _ => None,
    }
}

/// The answer of a session's start with one more line of context.
pub(super) fn also_at_start(answer: Option<Value>, line: &str) -> Value {
    also_in_context(answer, "SessionStart", line)
}

/// The answer of an event, named as the harness names it, with one more line of context.
pub(super) fn also_in_context(answer: Option<Value>, event: &str, line: &str) -> Value {
    let mut v = answer.unwrap_or_else(|| json!({}));
    let out = &mut v["hookSpecificOutput"];
    let before = out["additionalContext"].as_str().unwrap_or("").to_string();
    out["hookEventName"] = json!(event);
    out["additionalContext"] = json!(if before.is_empty() {
        line.to_string()
    } else {
        format!("{before}\n\n{line}")
    });
    v
}

/// An event the adapter does not name: the entries registered for it, or nothing. These come with every
/// tool call and prompt, so with no entry for the event only the table is read.
pub(super) fn wider(
    dir: &Path,
    session: &str,
    event: &str,
    payload: &Value,
    make_cx: &MakeCx,
) -> Option<Value> {
    let root = crate::store::layout::project_root(dir)?;
    if crate::reader::is_reader_at(&root) {
        let p = crate::cli::hook::open_project(dir, session)?;
        let _cap = crate::lock::cap_wait(1000);
        return on_reader(&p, event, payload, make_cx);
    }
    let state = Project::state_dir_of_root(&root)?;
    let owed = event == "subagent-stop" && duties::any(&state);
    if !owed && !hooktable::is_there(&state) {
        return None;
    }
    hooktable::mark_reached(&state, event);
    if !owed && hooktable::entries(&state).iter().all(|e| e.event != event) {
        return None;
    }
    let p = crate::cli::hook::open_project(dir, session)?;
    if crate::reader::is_reader(&p) {
        return None;
    }
    // On a run of the old flow only what is listed for everyone or for the session is said.
    let p = with_no_old_run(p);
    let _cap = crate::lock::cap_wait(1000);
    reminders(&mut make_cx(&p), event, payload)
}

/// The project with no run in hand, where the run in hand is one of the old flow: its log is not read.
fn with_no_old_run(mut p: Project) -> Project {
    if super::shape::of(&p) == super::shape::Shape::Old {
        p.layout.intent = None;
    }
    p
}

/// The entries that apply to a call. One whose gate is approved has ended, but on a machine without the key none is
/// taken out.
pub(crate) fn chosen<'a>(cx: &mut Cx, entries: &'a [Entry], call: &Call) -> Vec<&'a Entry> {
    let asked = RefCell::new(&mut *cx);
    // The standing is read only when an entry that fits this call ends at a gate, once for each intent.
    let known: RefCell<BTreeMap<String, Option<BTreeSet<String>>>> = RefCell::default();
    let found = RefCell::new(BTreeSet::new());
    let gate_approved = |e: &Entry, gate: &str| {
        let mut known = known.borrow_mut();
        let is = known
            .entry(e.intent.clone())
            .or_insert_with(|| approved_gates(&mut asked.borrow_mut(), &e.intent))
            .as_ref()
            .is_some_and(|gates| gates.contains(gate));
        if is {
            found.borrow_mut().insert(e.id.clone());
        }
        is
    };
    let selected = hooktable::select(entries, call, &gate_approved);
    let found = found.into_inner();
    // The end of a refusing entry is a line of the log, so it is not taken out here.
    let why = |e: &Entry| match &e.end {
        End::Gate { name } => t("rebuild.hooks.why.gate", &[("name", name)]),
        _ => String::new(),
    };
    let ended: Vec<(String, String)> = entries
        .iter()
        .filter(|e| !e.is_refusal() && found.contains(&e.id))
        .filter(|e| !e.intent.is_empty() && e.intent == call.intent)
        .map(|e| (e.id.clone(), why(e)))
        .collect();
    let p = cx.project();
    if !crate::reader::is_reader(p) {
        hooklog::end(p, &ended);
    }
    selected
}

/// Runs the entries that apply and gives their texts. An entry that fires once is taken out. On a machine without
/// the key the entries are reminders and notices only (`hooklog::shown_on_reader`), and none is taken out.
fn fire(cx: &mut Cx, entries: &[Entry], call: &Call, limit_secs: u64) -> Vec<String> {
    let p = cx.project().clone();
    let fired = chosen(cx, entries, call);
    let reader = crate::reader::is_reader(&p);
    // One deadline for every command of this hook together.
    let until = Instant::now() + actions::deadline_for(limit_secs, MARGIN_SECS);
    let once = hooktable::spent(&fired);
    let mut texts = Vec::new();
    for e in &fired {
        if reader && once.contains(&e.id) {
            hooklog::fired_on_reader(&p.root, &e.id);
        } else if once.contains(&e.id) {
            // With no time left a command waits for the next call. Else the entry is taken out right
            // before it runs, so two hooks at once never both fire it.
            let late = matches!(e.action, Action::Command { .. }) && Instant::now() >= until;
            let fired = [(e.id.clone(), t("rebuild.hooks.why.once", &[]))];
            if late || hooklog::end(&p, &fired).is_empty() {
                continue;
            }
        }
        let said = match &e.action {
            Action::Reminder { text } | Action::Notice { text } => Some(text.clone()),
            Action::Engine { name } => engine(cx, name, call),
            // It answers before the call and never fires.
            Action::Refuse { .. } => None,
            Action::Command { argv } => match actions::run_command(
                argv,
                &p.root,
                &[
                    ("BF_HOOK_EVENT", call.event),
                    ("BF_SESSION", call.session),
                    ("BF_INTENT", call.intent),
                ],
                until,
            ) {
                actions::Ran::Said(text) => {
                    hooktable::clear_stopped(&p.state_dir(), &e.id);
                    Some(text)
                }
                actions::Ran::Nothing => {
                    hooktable::clear_stopped(&p.state_dir(), &e.id);
                    None
                }
                actions::Ran::Stopped => {
                    // At the end of a turn a line would turn the turn back: `bf hooks list` says it.
                    hooktable::mark_stopped(&p.state_dir(), &e.id);
                    (!matches!(call.event, "stop" | "subagent-stop"))
                        .then(|| t("around.hooks.stopped", &[("id", &e.id)]))
                }
            },
        };
        if let Some(s) = said.filter(|s| !s.trim().is_empty()) {
            texts.push(if reader {
                t("reader.marked", &[("line", &s)])
            } else {
                s
            });
        }
    }
    texts
}

fn facts_of(cx: &mut Cx, content: bool) -> Option<Gathered> {
    gather(cx, None, Want { content })
        .or_else(|_| gather_log(cx))
        .ok()
}

/// The approved gates of the intent an entry was made for, and of the one in hand for an entry that names none.
/// The caller's own intent does not matter. `None` when they cannot be read, as for a run of the old flow.
pub(super) fn approved_gates(cx: &mut Cx, intent: &str) -> Option<BTreeSet<String>> {
    let of = |cx: &mut Cx| -> Option<BTreeSet<String>> {
        let g = facts_of(cx, false)?;
        let gates = decide(&g.input()).gates.into_iter();
        Some(gates.filter(|g| g.approved).map(|g| g.name).collect())
    };
    if intent.is_empty() || intent == intent_of(cx.project()) {
        return of(cx);
    }
    let (space, name) = intent.split_once('/')?;
    let mut other = cx.of_intent(space, name).ok()?;
    if super::shape::of(other.project()) == super::shape::Shape::Old {
        return None;
    }
    of(&mut other)
}

/// The text of an engine action, or nothing.
fn engine(cx: &mut Cx, name: &str, call: &Call) -> Option<String> {
    // Every action speaks of the intent in hand: with none there is nothing to say.
    if !cx.project().layout.has_intent() {
        return None;
    }
    let who = Who {
        session: call.session.to_string(),
        agent: call.agent.to_string(),
        role: call.role.to_string(),
    };
    match name {
        hooktable::PULSE => pulse::untold(cx, &who),
        "checklist" => Some(match crate::cli::views_cmd::view(cx, &who) {
            Ok(v) => {
                if who.agent.is_empty() {
                    limits::seen(cx.project(), &who, &v.off);
                }
                v.checklist.join("\n")
            }
            // A record that does not read is named, with its file and line.
            Err(crate::refusal::Fail::Refused(r)) => [r.refused, r.because].join(": "),
            Err(crate::refusal::Fail::Error(why)) => why,
        }),
        "cleanup-list" => cleanup_text(cx),
        "ledger" => {
            let _ = crate::cli::ledger_cmd::refresh(cx);
            None
        }
        _ => None,
    }
}

/// The cleanup list without sizes: a hook never measures a folder.
fn cleanup_text(cx: &mut Cx) -> Option<String> {
    let log = cx.log_lines().ok()?;
    let lines = crate::cli::cleanup_cmd::left_lines(cx.project(), &log);
    (!lines.is_empty()).then(|| lines.join("\n"))
}

struct Machine<'a> {
    p: &'a Project,
}

impl Facts for Machine<'_> {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
    fn repo_public(&self, dir: &Path) -> Public {
        // The repository whose checkout holds the folder, the deepest one when checkouts nest.
        let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let repo = self
            .p
            .repos
            .iter()
            .filter(|r| dir.starts_with(&r.path))
            .max_by_key(|r| r.path.components().count());
        match repo.and_then(|r| r.public) {
            Some(true) => Public::Yes,
            Some(false) => Public::No,
            None => Public::Unknown,
        }
    }
    fn has_intent(&self) -> bool {
        self.p.layout.has_intent()
    }
}

/// Where a tool call is made, with the entries of the project's table for it. They are read once for the refusal
/// and the notices.
pub(super) struct Place {
    pub dir: PathBuf,
    pub project: PathBuf,
    /// Whether this machine is without the project's key: the entries are then what its log reads, to be shown.
    pub reader: bool,
    /// The entries for `pre-tool`; none with no table.
    pub entries: Vec<Entry>,
}

impl Place {
    pub fn of(dir: &Path) -> Option<Place> {
        let project = crate::store::layout::project_root(dir)?;
        let reader = crate::reader::is_reader_at(&project);
        let mut entries = if reader {
            hooklog::shown_on_reader(&project)
        } else {
            Project::state_dir_of_root(&project)
                .filter(|s| hooktable::is_there(s))
                .map_or_else(Vec::new, |s| hooktable::entries(&s))
        };
        entries.retain(|e| e.event == "pre-tool");
        Some(Place {
            dir: dir.to_path_buf(),
            project,
            reader,
            entries,
        })
    }
}

/// What to tell Claude with a tool call the guard allows: the built-in notices of its command and the
/// entries registered for `pre-tool`. A call that could call for neither costs one `stat`.
fn before_tool(place: &Place, payload: &Value, make_cx: &MakeCx) -> Option<String> {
    let said = [
        rules_changed(place, payload, make_cx),
        before_this_tool(place, payload, make_cx),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join("\n\n"))
}

/// The line to a running session that the rules changed. An agent of the session leaves it to the session.
fn rules_changed(place: &Place, payload: &Value, make_cx: &MakeCx) -> Option<String> {
    if !text_of(payload, "agent_id").is_empty() {
        return None;
    }
    crate::rulefiles::told::notice(&place.project, text_of(payload, "session_id"), make_cx)
}

fn before_this_tool(place: &Place, payload: &Value, make_cx: &MakeCx) -> Option<String> {
    let Place { dir, entries, .. } = place;
    let session = text_of(payload, "session_id");
    let tool = text_of(payload, "tool_name");
    let input = payload.get("tool_input").unwrap_or(&Value::Null);
    let command = text_of(input, "command");
    let command = if command.is_empty() {
        crate::adapter::DATA
            .command_tools
            .iter()
            .find(|f| f.tool == tool)
            .map_or("", |f| text_of(input, f.field))
    } else {
        command
    };
    let trigger = notices::could_trigger(command);
    let elsewhere = notice::could_apply(tool, input);
    let has_table = !entries.is_empty();
    if !trigger && !elsewhere && !has_table {
        return None;
    }
    let p = crate::cli::hook::open_project(dir, session)?;
    // A run of the old flow is told of a leak and of nothing else.
    let old = super::shape::of(&p) == super::shape::Shape::Old;
    let has_table = has_table && !old;
    let state = p.state_dir();
    let mut texts = Vec::new();
    if trigger {
        let mut found = notices::for_command(command, dir, &Machine { p: &p });
        if old {
            found.retain(|n| n.id == "leak-audit");
        }
        let keys: Vec<String> = found
            .iter()
            .map(|n| format!("{} {}", n.id, n.target))
            .collect();
        let fresh = notices::told::fresh(&state, session, &keys);
        for (n, key) in found.iter().zip(&keys) {
            // A push is spoken of each time: what it carries is new each time.
            if n.every_time || fresh.contains(&key) {
                texts.push(n.text.clone());
            }
        }
        notices::told::remember(&state, session, &fresh);
    }
    if elsewhere && !old {
        let found = notice::for_call(&p, dir, tool, input);
        texts.extend(found.unsent);
        // The remote is told of once in a session, and the first push ends it for good.
        if let Some((url, text)) = found.leak {
            let key = [format!("sync {url}")];
            let fresh = notices::told::fresh(&state, session, &key);
            if !fresh.is_empty() {
                texts.push(text);
                notices::told::remember(&state, session, &fresh);
            }
        }
    }
    if has_table {
        if !place.reader {
            hooktable::mark_reached(&state, "pre-tool");
        }
        let intent = intent_of(&p);
        let written = paths_of(&p, entries, payload);
        let mut call = call_of("pre-tool", payload, &intent);
        call.paths = &written;
        let mut cx = make_cx(&p);
        texts.extend(fire(&mut cx, entries, &call, BEFORE_TOOL_LIMIT_SECS));
    }
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

/// The guard's answer with the text to tell Claude added. A refusal and an answer that cannot be read
/// stay as they are, and no permission is ever given or taken away.
pub(crate) fn with_notice(
    answer: &str,
    root: Option<&str>,
    stdin: &str,
    make_cx: &MakeCx,
) -> String {
    let added = || -> Option<String> {
        let mut v: Value = serde_json::from_str(answer).ok()?;
        if v["hookSpecificOutput"]["permissionDecision"] == json!("deny") {
            return None;
        }
        let payload: Value = serde_json::from_str(stdin).ok()?;
        // The harness ends this hook after a few seconds: no lock is waited for longer than that.
        let _cap = crate::lock::cap_wait(LOCK_WAIT_MS);
        let dir = payload.get("cwd").and_then(Value::as_str).or(root);
        let place = dir.and_then(|d| Place::of(Path::new(d)));
        if let Some(no) = super::refuse::answer(place.as_ref(), root, &payload, make_cx) {
            return Some(no.to_string());
        }
        let text = before_tool(place.as_ref()?, &payload, make_cx)?;
        let out = v.as_object_mut()?;
        let inner = out
            .entry("hookSpecificOutput")
            .or_insert_with(|| json!({"hookEventName": "PreToolUse"}));
        inner
            .as_object_mut()?
            .insert("additionalContext".into(), json!(text));
        Some(v.to_string())
    };
    added().unwrap_or_else(|| answer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_and_a_broken_answer_are_left_as_they_are() {
        // None of these comes as far as a context.
        let cx: &MakeCx = &|_| unreachable!();
        let deny = r#"{"hookSpecificOutput":{"permissionDecision":"deny"}}"#;
        assert_eq!(with_notice(deny, None, "{}", cx), deny);
        assert_eq!(with_notice("nonsense", None, "{}", cx), "nonsense");
        assert_eq!(with_notice("{}", None, "not json", cx), "{}");
    }
}
