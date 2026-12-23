//! `bf human-turn`: the hook that records a message of the human.

use super::{pretty, project, read_stdin, start_dir, Args};
use crate::gates;
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::path::PathBuf;

pub(crate) fn cmd_human_turn(args: &Args, make_cx: &crate::hook::MakeCx) -> R<()> {
    let budget = crate::turn_spool::Budget::hook(crate::turn_spool::hook_start());
    let text = read_stdin();
    let waits_for_rebuild = crate::events::rebuild::is_awaited;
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
    // A payload with no `session_id` is the human's message with no session id (D-51).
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
    // Which intent the session works on is not known yet: the rebuild says it, and puts the message into its log.
    if waits {
        return Ok(());
    }
    // Everything after the record is best effort within the budget: the write to the log,
    // the flag's part of the turn, the guard table. What is skipped stays due (see `turn_spool`).
    let (mut say, written) = crate::turn_spool::catch_up(&mut cx, budget);
    if args.has("json") {
        let ev = written
            .iter()
            .find(|e| e.get("spool").and_then(|s| s.as_str()) == Some(id.as_str()))
            .cloned()
            .unwrap_or_else(|| json!({"spool": id, "written": false}));
        println!("{}", pretty(&json!({"recorded": recorded, "event": ev})));
    }
    // A message recorded in the workspace log, with no intent id, comes with the notice that asks the agent
    // to ask the human which intent to choose (D-51). A session tied to no intent has no run and no flag
    // to speak of.
    if !p.layout.has_intent() {
        // A session on an old run is told of the run by the stop hook, not asked to choose an intent.
        let mut notice = String::new();
        if recorded && !on_old {
            let space = file.as_ref().and_then(|f| f.space.as_deref());
            notice = crate::session::notice::given(&mut cx, space);
        }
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

/// The project a message of the human is written to, and whether its session is on a run of the old flow.
/// The log is the log of the intent the session works on, when its file names one. A session tied to a
/// space and no intent, and one tied to nothing, have the workspace log, with no intent id; the hook ties
/// nothing and writes no mark (D-51). A message with no session id goes to the log of the workspace's
/// current intent when one is set, else to the workspace log. `or_else` finds the project where the folder
/// belongs to none.
///
/// In the one flow a word is never written to a run of the old flow: not to its log, not to its spool. The
/// words of a session on one are kept in the workspace log, so that the human can ask for the run to be
/// taken over and a new intent can be made on those words.
pub(crate) fn place_of_turn(
    dir: &std::path::Path,
    session: &str,
    file: Option<&crate::session::files::SessionFile>,
    or_else: impl FnOnce() -> R<Project>,
) -> R<(Project, bool)> {
    let tied = if session.is_empty() {
        // The workspace's current intent, which a flat first intent never is by itself (D-51).
        let root = crate::store::layout::project_root(dir).unwrap_or_else(|| dir.to_path_buf());
        crate::session::current::of_root(&root)
    } else {
        file.and_then(|f| f.space.clone().zip(f.intent.clone()))
    };
    let p = match tied {
        Some((space, intent)) => {
            Project::discover_in(dir, &space, &intent).or_else(|_| workspace_only(dir))
        }
        None => workspace_only(dir),
    }
    .or_else(|_| or_else())?;
    let on_old = p.layout.has_intent() && !crate::hook::shape::writable(&p);
    Ok(if on_old {
        (workspace_only(dir)?, true)
    } else {
        (p, false)
    })
}

/// The project of the workspace with no intent in hand, even where the flat first intent of an old
/// project would be: a message of a session tied to no intent lies in the workspace log (D-52).
fn workspace_only(dir: &std::path::Path) -> R<Project> {
    let mut p = Project::discover_workspace(dir)?;
    p.layout.intent = None;
    Ok(p)
}
