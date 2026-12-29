//! The hook dispatcher of the one flow: `bf hook <event>` for every event of the harness, today's and
//! wider ones. It never fails the harness (every error ends in exit 0 with no output), answers an
//! event it does not know with nothing, and writes nothing to the log or the spool of a run of the old
//! flow. The hook table and the old-run notes (the reminders that end a turn) are called from here and
//! built where they belong; with none registered a call reads one small file in the state folder and
//! no log.

pub mod around;
mod pressed;
mod refuse;
mod turn_end;
mod unrecorded;

use crate::absent::Say;
use crate::around::wake;
use crate::base::args::{pretty, read_stdin, start_dir, Args};
pub(crate) use crate::context::open::MakeCx;
use crate::oldrun::detect;
use crate::refusal::R;
pub use crate::store::shape;
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::path::PathBuf;

/// The part of the answer hook's limit (10 s) the catch-up may use.
const PICKED_CATCH_UP_MS: u64 = 3_000;

/// `bf hook <event>` in the one flow.
pub(crate) fn run(args: &Args, make_cx: &MakeCx, warm: &MakeCx) -> R<()> {
    let event = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let payload: Value = serde_json::from_str(&read_stdin()).unwrap_or(Value::Null);
    let mut said = answer(args, event, &payload, make_cx, warm);
    if !crate::around::hooktable::MUTE_EVENTS.contains(&event) {
        said = with_copies(said);
    }
    if let Some(answer) = said {
        println!("{}", pretty(&answer));
    }
    // A stop past its deadline ends the process now.
    if crate::hooks::ended() {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        std::process::exit(0);
    }
    Ok(())
}

/// Takes away the callers' passes that nobody used: those of this tool call, or all of a caller whose turn or session ends.
fn end_passes(dir: &std::path::Path, event: &str, payload: &Value) {
    let root = crate::store::layout::project_root(dir);
    let found = root.and_then(|root| Some((Project::state_dir_of_root(&root)?, root)));
    let Some((state, root)) = found else {
        return;
    };
    match event {
        "post-tool" => crate::context::caller::call_ended(&state, payload),
        "session-end" => crate::context::caller::session_ended(&state, payload),
        _ => crate::context::caller::turn_ended(&state, &root, payload),
    }
}

/// What the event prints, or nothing. Any error is nothing.
fn answer(
    args: &Args,
    event: &str,
    payload: &Value,
    make_cx: &MakeCx,
    warm: &MakeCx,
) -> Option<Value> {
    // The unit map's stop hook belongs to the old flow: its script may still stand in an old project,
    // and it is answered with nothing.
    let named = crate::adapter::knows(event);
    if event == "stop-map" || !(named || crate::around::hooktable::EVENTS.contains(&event)) {
        return None;
    }
    let dir = payload
        .get("cwd")
        .and_then(|c| c.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| start_dir(args));
    let session = crate::gates::payload_session(payload);
    if matches!(
        event,
        "post-tool" | "stop" | "subagent-stop" | "session-end"
    ) {
        end_passes(&dir, event, payload);
        // A tool that failed has nothing else to answer: the table's entries are for the hook after a tool.
        if payload["hook_event_name"] == "PostToolUseFailure" {
            return None;
        }
    }
    if !named {
        let said = around::wider(&dir, session, event, payload, make_cx);
        return match event {
            "prompt" => turn_start(&dir, session, payload, said, make_cx),
            "post-tool" => {
                let said = with_message(said, pressed::taken(&dir, session, payload, make_cx));
                with_message(said, tie_to_say(&dir, session))
            }
            _ => said,
        };
    }
    // What the human picked in a question box is the human's word, recorded before anything that can wait.
    let mut said = None;
    if event == "ask-answer" {
        said = picked(&dir, session, payload, make_cx);
    }
    let p = crate::cli::hook::open_project(&dir, session)
        .or_else(|| crate::cli::hook::open_project(&start_dir(args), session))
        .or_else(|| crate::cli::hook::open_project(&harness_project()?, session))?;
    // The start of a session makes a state folder that says nothing of the project again. The session's own tie may
    // come with it, so the project is opened once more.
    let mut failed = None;
    let rebuilt = match event {
        "start" => {
            crate::upkeep::told::speaks_to(session);
            let done = crate::upkeep::rebuild::run_in_a_hook(&p);
            let done = done.unwrap_or_else(|_| {
                failed = Some(crate::reader::banner(&p));
                None
            });
            // What a pull brought before the session is known to its hooks from here on.
            let _ = crate::events::takein::run(&p);
            done
        }
        _ => None,
    };
    let p = match rebuilt {
        Some(_) => crate::cli::hook::open_project(&p.root, session).unwrap_or(p),
        None => p,
    };
    // A session that starts on an out-of-date harness is told in one line, also where nothing else is said.
    // It runs the harness of the checkout it stands in, which in a linked worktree is not the main one's.
    let behind = (event == "start")
        .then(|| crate::store::layout::own_checkout(&dir, &p.root))
        .filter(|folder| crate::around::harness::out_of_date(folder));
    let told = |v: Option<Value>| {
        let harness = behind.as_ref().map(|folder| {
            let folder = crate::remote::shown_dir(folder);
            let how = t("harness.update", &[("dir", &folder)]);
            [t("harness.start", &[("dir", &folder)]), how].join(" ")
        });
        let lines = rebuilt
            .iter()
            .map(|done| done.line())
            .chain(failed.clone())
            .chain(harness);
        lines.fold(v, |v, line| Some(around::also_at_start(v, &line)))
    };
    if event == "start" {
        let source = payload["source"].as_str().unwrap_or("");
        crate::rulefiles::told::session_starts(&p, session, source);
    }
    if event == "stop" {
        let said = turn_end::run(&p, payload, make_cx, warm);
        return with_message(said, tie_to_say(&dir, session));
    }
    // A machine without the key records nothing. The table's reminders are shown there.
    if crate::reader::is_reader(&p) {
        return told(around::on_reader(&p, event, payload, make_cx));
    }
    crate::around::hooktable::mark_reached(&p.state_dir(), event);
    with_message(told(named_event(&p, event, payload, make_cx, warm)), said)
}

/// The line for the human about a tie of this session on words that do not name the intent, once. The engine says it itself, so
/// that a wrong reading is seen by the one who can tell.
fn tie_to_say(dir: &std::path::Path, session: &str) -> Option<Say> {
    let root = crate::store::layout::project_root(dir)?;
    let state = Project::state_dir_of_root(&root)?;
    let owed = crate::session::files::read_in(&state, session).ok()??;
    if owed.to_say.is_empty() {
        return None;
    }
    let p = Project::discover_workspace(dir).ok()?;
    let line = crate::session::files::take_to_say(&p, session)?;
    Some(Say {
        human: vec![line],
        conductor: Vec::new(),
    })
}

/// The answer with what a pick has to say: the text for the human, and the one for Claude in the context.
fn with_message(answer: Option<Value>, said: Option<Say>) -> Option<Value> {
    let Some(said) = said.filter(|s| !s.is_empty()) else {
        return answer;
    };
    let mut v = answer
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let joined = |before: Option<&str>, more: &[String]| {
        let all: Vec<&str> = before
            .into_iter()
            .chain(more.iter().map(String::as_str))
            .collect();
        serde_json::json!(all.join("\n\n"))
    };
    if !said.human.is_empty() {
        v["systemMessage"] = joined(v["systemMessage"].as_str(), &said.human);
    }
    if !said.conductor.is_empty() {
        let own = &v["hookSpecificOutput"];
        let context = joined(own["additionalContext"].as_str(), &said.conductor);
        v["hookSpecificOutput"]["hookEventName"] = serde_json::json!("PostToolUse");
        v["hookSpecificOutput"]["additionalContext"] = context;
    }
    Some(v)
}

/// The answer of a hook with the copies that it kept of the logs, for the human. The harness shows nobody what a hook that
/// went well writes to standard error.
pub(crate) fn with_copies(answer: Option<Value>) -> Option<Value> {
    if answer.as_ref().is_some_and(|v| !v.is_object()) {
        return answer;
    }
    let copies = Say {
        human: crate::project::kept::to_say(),
        conductor: Vec::new(),
    };
    with_message(answer, Some(copies))
}

/// The project the harness says its session belongs to. A session may stand in a folder outside it.
fn harness_project() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from)
}

/// The start of a turn: what the rule files hold is noted, so that its end knows what the turn changed. A session that
/// runs hears here that the rules changed.
fn turn_start(
    dir: &std::path::Path,
    session: &str,
    payload: &Value,
    said: Option<Value>,
    make_cx: &MakeCx,
) -> Option<Value> {
    let prompt = payload["prompt"].as_str().unwrap_or("");
    let by_host = crate::gates::recorded_text_is_host(prompt);
    let Some(p) = crate::cli::hook::open_project(dir, session)
        .or_else(|| crate::cli::hook::open_project(&harness_project()?, session))
    else {
        return said;
    };
    let changed = crate::rulefiles::turn::start(&p, session, by_host, make_cx);
    let who = crate::context::caller::who::Who::session(Some(session));
    let gone = wake::at_a_prompt(&mut make_cx(&p), &who);
    let lines = changed.into_iter();
    let lines = lines.chain(turn_end::waiting(&p, session)).chain(gone);
    let lines = lines.chain(unrecorded::once(&p, session, prompt, make_cx));
    let lines = lines.chain(pressed::at_a_notice(&p, prompt, make_cx));
    lines.fold(said, |said, line| {
        Some(around::also_in_context(said, "UserPromptSubmit", &line))
    })
}

/// What an event that the harness's settings name prints: the engine's own answer and the entries of the hook
/// table. `warm` makes a context that starts from the kept state: the cost of the flag's own answers does not grow
/// with the log.
fn named_event(
    p: &Project,
    event: &str,
    payload: &Value,
    make_cx: &MakeCx,
    warm: &MakeCx,
) -> Option<Value> {
    // A run of the old flow is never written to; the detector may still say that it is waiting to be
    // taken over. What the hook table lists for everyone is said there too, with no run in hand.
    if shape::of(p).is_closed() {
        let mut none = p.clone();
        none.layout.intent = None;
        return old_run(p, event, payload)
            .or_else(|| around::reminders(&mut make_cx(&none), event, payload));
    }
    // A session tied to no intent has no flag to speak of.
    let own = match p.layout.has_intent() {
        true => crate::hooks::run(&mut warm(p), event, payload)
            .ok()
            .flatten(),
        false => None,
    };
    match (own, around::reminders(&mut make_cx(p), event, payload)) {
        (Some(own), Some(also)) => Some(joined(own, &also)),
        (own, also) => own.or(also),
    }
}

/// The engine's own answer with the text of the registered entries added to its context. An answer that
/// has no context, such as the no to a permission prompt, stands as it is.
fn joined(mut own: Value, also: &Value) -> Value {
    let text = |v: &Value| {
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .map(str::to_string)
    };
    if let (Some(a), Some(b)) = (text(&own), text(also)) {
        own["hookSpecificOutput"]["additionalContext"] = serde_json::json!([a, b].join("\n\n"));
    }
    own
}

/// Records the answer of a question box as a message of the human, where a typed message of the session
/// would lie. The write to the log is caught up at once when the lock is free, and by the next command or
/// the end of the turn when it is not. Returns what is said of it: the texts of the catch-up, or that the
/// answer could not be recorded.
fn picked(dir: &std::path::Path, session: &str, payload: &Value, make_cx: &MakeCx) -> Option<Say> {
    let told_human = |key: &str| Say {
        human: vec![t(key, &[])],
        conductor: Vec::new(),
    };
    if crate::gates::picked_answers(payload).is_empty() {
        return None;
    }
    let file = crate::store::layout::project_root(dir)
        .and_then(|root| Project::state_dir_of_root(&root))
        .and_then(|d| crate::session::files::read_in(&d, session).ok().flatten());
    // Asked before the session's tie is used, which the rebuild may bring in the middle of this hook.
    let waits =
        Project::discover_workspace(dir).is_ok_and(|p| crate::upkeep::rebuild::is_awaited(&p));
    let none = || Err(crate::refusal::from_key("events.old_run", &[]));
    let place = crate::context::open::place_of_turn(dir, session, file.as_ref(), none);
    let (p, _) = place.ok()?;
    if crate::reader::is_reader(&p) && !waits {
        return None;
    }
    let mut cx = make_cx(&p);
    match crate::gates::picked_answer_spooled(&cx, payload, waits) {
        // The answer lies in the spool until the state folder is made again, and then goes to its log.
        Ok(true) if waits => None,
        Ok(true) => {
            let _cap = crate::lock::cap_wait(PICKED_CATCH_UP_MS);
            let budget = crate::turn_spool::Budget::of_ms(PICKED_CATCH_UP_MS);
            let (say, _) = crate::upkeep::catch_up::catch_up(&mut cx, budget);
            Some(say)
        }
        Ok(false) if p.policy.human.transcript_match == "strict" => {
            Some(told_human("hook.picked.typed_only"))
        }
        Ok(false) => None,
        Err(_) => Some(told_human("hook.picked.not_written")),
    }
}

/// Call-out of the old-run detector: what the end of a turn says to the main session of a run of the
/// old flow. It reads the state folder only and writes its own told mark there, never the run's log.
fn old_run(p: &Project, event: &str, payload: &Value) -> Option<Value> {
    if event != "stop" {
        return None;
    }
    let state_dir = p.state_dir();
    let outcome = detect::decide(&detect::Input {
        payload,
        root: Some(&p.root),
        state_dir: &state_dir,
        now: crate::util::now_secs(),
    });
    match outcome {
        detect::Outcome::Fire { reason, .. } => {
            Some(serde_json::json!({"decision": "block", "reason": reason}))
        }
        detect::Outcome::Silent(_) => None,
    }
}
