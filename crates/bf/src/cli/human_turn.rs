//! `bf human-turn`: the hook that records a message of the human.

use super::{pretty, project, read_stdin, start_dir, Args};
use crate::context::open::place_of_turn;
use crate::flowcmd::word::new_lines_text;
use crate::flowcmd::word::press::{came_text, is_of_an_open_page};
use crate::gates;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::words::done::{sent_in, Sent};
use crate::words::host::typed_words;
use serde_json::{json, Value};
use std::path::PathBuf;

/// What a session with no intent is told of a press: the intent whose page it is from, with the way to count it.
fn came_untied(cx: &mut Cx, sent: &Sent) -> String {
    let open = crate::session::notice::open_intents_cx(cx).unwrap_or_default();
    let is_its = |(space, name): &&(String, String)| {
        let lines = cx.of_intent(space, name).and_then(|mut of| of.log_lines());
        lines.is_ok_and(|lines| is_of_an_open_page(&sent.answers, &lines))
    };
    match open.iter().find(is_its) {
        Some((_, name)) => {
            let words = sent.answers.trim().lines().next().unwrap_or("");
            t(
                "flowcmd.press.came_untied",
                &[("name", name), ("words", words)],
            )
        }
        None => t("flowcmd.press.came_from_elsewhere", &[]),
    }
}

pub(crate) fn cmd_human_turn(args: &Args, make_cx: &crate::hook::MakeCx) -> R<()> {
    let budget = crate::turn_spool::Budget::hook(crate::turn_spool::hook_start());
    let text = read_stdin();
    let waits_for_rebuild = crate::upkeep::rebuild::is_awaited;
    if crate::store::Project::discover_workspace(&start_dir(args))
        .is_ok_and(|p| crate::reader::is_reader(&p) && !waits_for_rebuild(&p))
    {
        return Ok(());
    }
    let payload: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        // The one flow never fails the harness's hook: a payload that is not JSON is no word.
        Err(_) => return Ok(()),
    };
    let dir = payload
        .get("cwd")
        .and_then(|c| c.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| start_dir(args));
    // A payload with no `session_id` is the human's message with no session id.
    let session = crate::gates::payload_session(&payload);
    let root = crate::store::layout::project_root(&dir).unwrap_or_else(|| dir.clone());
    // The start mark comes first: if the hook is stopped before the message is written, a command given
    // `--quote` can tell that the human's last message has no record.
    let mut mark = crate::turn_spool::Started::mark(&root, session);
    // Asked once, and before the session's tie is read: the rebuild may end while this hook runs.
    let waits = Project::discover_workspace(&dir).is_ok_and(|p| waits_for_rebuild(&p));
    let file = (!session.is_empty())
        .then(|| {
            Project::state_dir_of_root(&root)
                .and_then(|d| crate::session::files::read_in(&d, session).ok().flatten())
        })
        .flatten();
    let (p, on_old) = match place_of_turn(&dir, session, file.as_ref(), || project(args, make_cx)) {
        Ok(found) => found,
        // No project to write to: in the one flow the hook ends quietly.
        Err(_) => return Ok(()),
    };
    let mut cx = make_cx(&p);
    // The record: the one step before anything that can wait for a lock or read a whole log.
    let (recorded, id) = gates::human_turn_spooled(&cx, &payload, waits)?;
    mark.done();
    if recorded {
        mark.clear_older(&p);
    }
    // The note of the steps after the record is best effort too: the message is safe already.
    let _ = crate::turn_spool::put_follow(&p, &id, &payload, recorded, waits);
    // A press on the page of a gate, and lines around what Done sent that the engine does not know: the session hears of both
    // before it goes on.
    let new_lines = payload["prompt"]
        .as_str()
        .filter(|_| recorded)
        .map(typed_words)
        .and_then(sent_in);
    let said = |sent: Sent| {
        let lines = || cx.log_lines().unwrap_or_default();
        let came = sent.is_press.then(lines);
        // A press that comes to a session with no intent is known by the log of the intent that its sentence names.
        let came = match p.layout.has_intent() {
            true => came.and_then(|lines| came_text(&sent, &lines)),
            false => came.map(|_| came_untied(&mut cx, &sent)),
        };
        let both = [came, new_lines_text(&sent.new_lines)];
        let both: Vec<String> = both.into_iter().flatten().collect();
        (!both.is_empty()).then(|| both.join("\n"))
    };
    let new_lines = new_lines.and_then(said);
    // Which intent the session works on is not known yet: the rebuild says it, and puts the message into its log.
    if waits {
        if let Some(text) = new_lines {
            println!("{}", pretty(&told(&text)));
        }
        return Ok(());
    }
    // Everything after the record is best effort within the budget: the write to the log,
    // the flag's part of the turn, the guard table. What is skipped stays due (see `turn_spool`).
    let (mut say, written) = crate::upkeep::catch_up::catch_up(&mut cx, budget);
    // The harness shows nobody the standard error of a hook that went well.
    say.human.extend(crate::project::kept::to_say());
    say.conductor.extend(new_lines.clone());
    if args.has("json") {
        let ev = written
            .iter()
            .find(|e| e.get("spool").and_then(|s| s.as_str()) == Some(id.as_str()))
            .cloned()
            .unwrap_or_else(|| json!({"spool": id, "written": false}));
        println!("{}", pretty(&json!({"recorded": recorded, "event": ev})));
    }
    // A message recorded in the workspace log, with no intent id, comes with the notice that asks the agent
    // to ask the human which intent to choose. A session tied to no intent has no run and no flag
    // to speak of.
    if !p.layout.has_intent() {
        // A session on an old run is told of the run by the stop hook, not asked to choose an intent.
        let mut notice = String::new();
        if recorded && !on_old {
            let space = file.as_ref().and_then(|f| f.space.as_deref());
            notice = crate::session::notice::given(&mut cx, space);
            say.human.extend(crate::project::kept::to_say());
        }
        let notice: Vec<String> = [new_lines, Some(notice)].into_iter().flatten().collect();
        let notice = notice.join("\n\n").trim().to_string();
        let mut out = json!({});
        if !notice.is_empty() {
            out["hookSpecificOutput"] = json!({
                "hookEventName": "UserPromptSubmit",
                "additionalContext": notice,
            });
        }
        // What the catch-up says is marked as said, so it is said here too.
        if !say.human.is_empty() {
            out["systemMessage"] = json!(say.human.join("\n\n"));
        }
        if out != json!({}) {
            println!("{}", pretty(&out));
        }
        return Ok(());
    }
    // Stdout of this hook is added to the session's context: it is empty unless the flag has something to
    // say, which goes as the harness's JSON form.
    if !say.is_empty() {
        // The words may have ended the flag: the list of what was decided without the human comes first then.
        if budget.may_start() && crate::flowcmd::word::list_first(&mut cx).unwrap_or(false) {
            say.conductor.push(t("flowcmd.word.done.reminder", &[]));
        }
        let mut out = json!({
            "hookSpecificOutput": {
                "hookEventName": "UserPromptSubmit",
                "additionalContext": say.conductor.join("\n\n"),
            }
        });
        if !say.human.is_empty() {
            out["systemMessage"] = json!(say.human.join("\n\n"));
        }
        println!("{}", pretty(&out));
    }
    Ok(())
}

/// What the hook says to the session, in the harness's form.
fn told(text: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": text}})
}
