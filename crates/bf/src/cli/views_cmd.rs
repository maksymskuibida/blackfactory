//! `bf next`, `bf waiting`, `bf status`, `bf progress` and `bf policy` in the one flow: the deciding
//! function's standing, said in the words of the parts around it. Nothing here adds a rule.

use super::{out, Args};
use crate::around::checklist::{self};
use crate::around::policy::{self, Seen};
use crate::around::view::{
    content_of_the_gate, facts, gates_with_pages, log_values, notice, policy_seen, view, view_for,
    View,
};
use crate::around::{limits, progress, space_rules, wake, way};
use crate::context::caller::who::{under_another, Who};
use crate::context::caller::{self, Told};
use crate::flow::decide::Standing;
use crate::flowcmd::gather::records_line;
use crate::flowcmd::listing::{self, Prints};
use crate::refusal::R;
use crate::standing::{left_behind, own};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};

/// The line for a session that runs without the guard.
pub(crate) fn without_guard(args: &Args, p: &Project) -> Option<String> {
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    crate::context::unguarded::line(p, session)
}

/// The caller of a command that needs no pass: its session, where the command found it.
pub(crate) fn who_runs(args: &Args) -> Who {
    Who::session(args.ctx.as_ref().and_then(|c| c.session_id.as_deref()))
}

/// Who the caller of `bf next` is where the guard saw the call: an agent runs in the session of its lead, so the session
/// alone does not tell the two apart. Side by side with the same call of an agent, nobody counts as the lead.
fn who_asks(args: &Args, p: &Project) -> Who {
    match caller::peek(p, args) {
        Told::By(c) => crate::context::caller::who::of_caller(&c),
        Told::Contested { agent: true } => Who {
            agent: "?".into(),
            ..who_runs(args)
        },
        _ => who_runs(args),
    }
}

/// What `bf next` tells a lead beside the checklist: to propose rules worth keeping when it sees them, what to read
/// again while an intent begins, that the way of building is its own to decide, how heavy the checks are, and what wakes it while a job is open.
fn for_a_lead(cx: &mut Cx, who: &Who, s: &Standing) -> Vec<String> {
    let p = cx.project().clone();
    if !p.layout.has_intent() || s.finished || under_another(cx, who) {
        return Vec::new();
    }
    let open = crate::jobs::list(&p).0;
    let open = open.iter().any(|j| crate::jobs::is_open(&j.head));
    let no_way = way::missing(&p) == Some(true);
    // While the build waits for the human's word, nothing is said of how to build.
    let builds = !s.build_held;
    let lines = [
        (true, "rules.lead.propose"),
        (!s.design_approved, "rules.lead.begin"),
        (builds, "around.way.own"),
        (
            builds && (!s.design_approved || no_way),
            "around.way.decide",
        ),
        (builds && (s.design_approved || open), "around.way.checks"),
        (open, "around.wake.looks"),
        (open, "around.wake.loop"),
        (open, "around.wake.checkers"),
        (open, "around.wake.lead"),
    ];
    let on = lines.into_iter().filter(|(on, _)| *on);
    on.map(|(_, key)| t(key, &[])).collect()
}

fn commit_lines(data: &Value) -> Vec<String> {
    let short = |v: &Value| v.as_str().map(|s| s.chars().take(10).collect::<String>());
    data["commits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let repo = r["repo"].as_str()?;
            let approved = short(&r["approved"])?;
            let key = match short(&r["now"]) {
                Some(now) if now != approved => {
                    let parts = [("repo", repo), ("approved", &approved), ("now", &now)];
                    return Some(t("around.status.commit_moved", &parts));
                }
                _ => "around.status.commit",
            };
            Some(t(key, &[("repo", repo), ("approved", &approved)]))
        })
        .collect()
}

fn lines_or(lines: &[String], empty_key: &str) -> String {
    if lines.is_empty() {
        t(empty_key, &[])
    } else {
        lines.join("\n")
    }
}

/// Notes what the list shows that the main session prints. The data form shows the human nothing: the panel reads it
/// all the time. A list that does not count says so in its last line. The answer is whether it counts.
pub(crate) fn shown(args: &Args, cx: &mut Cx, v: &mut View, prints: Prints) -> bool {
    if args.has("json") {
        return false;
    }
    let noted = listing::note(args, cx, &v.standing, prints);
    v.texts.extend(noted.line);
    // The checklist is printed where the texts are.
    if prints != Prints::Names {
        limits::seen(cx.project(), &who_runs(args), &v.off);
    }
    noted.counts
}

/// The checklist, then the advisor's text. A changed text is noted for the human here.
pub(crate) fn cmd_next(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // Steps after a human message that its hook had no time for are done first.
    let said = if crate::hook::shape::writable(&p) {
        crate::upkeep::catch_up::catch_up(cx, crate::turn_spool::Budget::of_ms(60_000)).0
    } else {
        Default::default()
    };
    // The notice of a changed text is an entry of the list, so it is there before the list is made.
    let (text, seen) = policy_seen(&p, &log_values(cx));
    notice(cx, &seen)?;
    wake::list_what_is_left(cx);
    let who = who_runs(args);
    let asks = who_asks(args, &p);
    let mut v = view_for(cx, &who, &asks)?;
    // To tell an agent of the watch of its lead would keep the word from the lead.
    let watches = !under_another(cx, &asks);
    let lead = for_a_lead(cx, &asks, &v.standing);
    // The whole text stands where the list has to show that it was edited.
    let is_new = listing::policy_is_new(cx, &v.standing);
    let whole = shown(args, cx, &mut v, Prints::WordsAndPolicy) && is_new;
    // The list that finds the change says so, and no later one does.
    let changed = checklist::sentence(&checklist::Line::PolicyEdited);
    if matches!(seen, Seen::Edited { .. }) && !v.checklist.contains(&changed) {
        v.checklist.insert(0, changed);
    }
    // The section on the way of building is whole and stands once, however far down the file it is.
    let (rest, way) = text.as_deref().map(way::split).unwrap_or_default();
    let shown = text.is_some().then(|| match whole {
        true => (rest.trim_end().to_string(), 0),
        false => policy::advisor(&rest),
    });
    let space_rules = space_rules::text(cx);
    let no_guard = without_guard(args, &p);
    let value = json!({
        "checklist": v.checklist,
        "open": v.data["open"],
        "notes": v.data["notes"],
        "guard": no_guard,
        "policy": shown.as_ref().map(|(t, _)| t),
        "way": way,
        "space_rules": space_rules,
        "lead": lead,
        "wake": watches.then(|| wake::peek(&p, &who)).flatten(),
        "said": said.all(),
        "checked": crate::reader::holds_key(&p),
        "records": p.records_dir().display().to_string(),
    });
    out(args, &value, || {
        let mut all = said.all();
        all.extend(no_guard.clone());
        all.push(lines_or(&v.checklist, "around.check.clear"));
        all.extend(watches.then(|| wake::tell(&p, &who)).flatten());
        all.extend(v.texts.iter().cloned());
        if let Some((text, hidden)) = &shown {
            if !text.trim().is_empty() {
                all.push(text.clone());
            }
            all.extend(policy::more_line(*hidden, &policy::file_shown(&p)));
        }
        all.extend(way.clone());
        all.extend(space_rules.clone());
        all.extend(lead.iter().cloned());
        all.push(records_line(&p.records_dir()));
        all.join("\n")
    });
    Ok(())
}

pub(crate) fn cmd_waiting(args: &Args, cx: &mut Cx) -> R<()> {
    let mut v = view(cx, &who_runs(args))?;
    shown(args, cx, &mut v, Prints::Names);
    let dir = cx.project().records_dir();
    let value = json!({"waiting": v.waiting, "records": dir.display().to_string(),
        "checked": crate::reader::holds_key(cx.project())});
    out(args, &value, || {
        let mut all = vec![lines_or(&v.waiting, "around.wait.none")];
        all.extend(v.texts.iter().cloned());
        all.push(records_line(&dir));
        all.join("\n")
    });
    Ok(())
}

pub(crate) fn cmd_status(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let mut v = view(cx, &who_runs(args))?;
    shown(args, cx, &mut v, Prints::Words);
    let ignored = cx.state()?.ignored.clone();
    // The count the panel polls: it reads the rest again only when this changes.
    let events = log_values(cx);
    let count = events.len();
    let approved = content_of_the_gate(&events).filter(|_| v.standing.final_approved);
    let trunk = approved.map(|c| crate::flowcmd::on_commit::fetched_beside(&p, c));
    let trunk = trunk.unwrap_or_default();
    let line = crate::reader::mark(&p, &progress::progress(&v.standing));
    let bad_log = crate::upkeep::take::workspace_line(&p);
    let no_guard = without_guard(args, &p);
    let value = json!({
        "progress": line,
        "progress_plain": crate::reader::mark(&p, &progress::plain(&v.standing)),
        "workspace_log": bad_log,
        "guard": no_guard,
        "waiting": v.waiting,
        "checklist": v.checklist,
        "open": v.data["open"],
        "notes": v.data["notes"],
        "commits": v.data["commits"],
        "trunk": trunk,
        "gates": gates_with_pages(&v.standing, &events),
        "design_approved": v.standing.design_approved,
        "build_waits": v.standing.builds_waiting(),
        "final_approved": v.standing.final_approved,
        "absent": v.standing.absent,
        "finished": v.standing.is_said_finished(),
        "worktrees_left": v.standing.worktrees_left,
        "nothing_checked": v.standing.final_of_nothing().is_some(),
        "ignored_events": ignored,
        "events": count,
        "texts": crate::around::states::mark(&p),
        "checked": crate::reader::holds_key(&p),
        "records": p.records_dir().display().to_string(),
    });
    out(args, &value, || {
        let mut all = vec![line.clone()];
        all.extend(bad_log.clone());
        all.extend(no_guard.clone());
        let commits = commit_lines(&v.data);
        let commits = commits.iter().chain(&trunk);
        all.extend(commits.map(|l| crate::reader::mark(&p, l)));
        // The checklist says of a build that waits what the list for the human does.
        let builds = v.standing.builds_waiting().into_iter();
        let builds = builds.map(|g| t("around.wait.build", &[("gate", g)]));
        let builds: Vec<String> = builds.map(|l| crate::reader::mark(&p, &l)).collect();
        all.extend(v.waiting.iter().filter(|l| !builds.contains(l)).cloned());
        all.extend(v.checklist.iter().cloned());
        all.extend(v.texts.iter().cloned());
        all.push(records_line(&p.records_dir()));
        all.join("\n")
    });
    Ok(())
}

/// The status line's command: one line, or nothing. It never fails the harness.
pub(crate) fn cmd_progress(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // The project of an old layout opens on its first intent, also where the session works on none.
    if !p.layout.has_intent() || super::no_intent_ctx(args).is_some() {
        let Ok(rows) = open_waits(cx) else {
            return Ok(());
        };
        if let Some(line) = progress::of_open(&rows) {
            let of = |r: &progress::OpenIntent| json!({"space": r.space, "intent": r.name, "waits": r.waits});
            let rows: Vec<Value> = rows.iter().map(of).collect();
            match args.has("json") {
                true => out(args, &json!({"line": line, "intents": rows}), String::new),
                false => println!("{line}"),
            }
        }
        return Ok(());
    }
    let mut line = || -> R<String> {
        let mut g = facts(cx)?;
        let mut standing = own::standing(cx, &mut g)?;
        left_behind::note_if_finished(cx, &mut standing);
        Ok(crate::reader::mark(&p, &progress::progress(&standing)))
    };
    if let Ok(line) = line() {
        if args.has("json") {
            out(args, &json!({"line": line}), || line.clone());
        } else {
            // One line and no second one: the harness draws it under the chat.
            println!("{line}");
        }
    }
    Ok(())
}

/// The open intents with what waits for the human in each, in the words of `bf intent list`.
pub(crate) fn open_waits(cx: &mut Cx) -> R<Vec<progress::OpenIntent>> {
    let p = cx.project().clone();
    let mut rows = Vec::new();
    for (space, name) in crate::session::notice::open_intents_cx(cx)? {
        // An intent that does not read hides no other, and says so in its place.
        let kinds = crate::standing::summary::of(cx, &space, &name)
            .map_or_else(|_| vec!["records".to_string()], |s| s.wait_kinds);
        let waits = super::intent::waits_words(&kinds);
        let waits = waits.iter().map(|w| crate::reader::mark(&p, w)).collect();
        rows.push(progress::OpenIntent { space, name, waits });
    }
    Ok(rows)
}

/// The policy file's text, the first lines of it unless `--all`. Reading a changed file records that it
/// was seen.
pub(crate) fn cmd_policy(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let events = log_values(cx);
    let (text, seen) = policy_seen(&p, &events);
    let Some(text) = text else {
        out(args, &json!({"policy": Value::Null}), || {
            t("around.policy.none", &[])
        });
        return Ok(());
    };
    notice(cx, &seen)?;
    let (shown, hidden) = if args.has("all") {
        (text.trim_end().to_string(), 0)
    } else {
        policy::advisor(&text)
    };
    let changed = matches!(seen, Seen::Edited { .. });
    let value = json!({"policy": shown, "more_lines": hidden, "changed": changed});
    out(args, &value, || {
        let mut all = vec![shown.clone()];
        all.extend(policy::more_line(hidden, &policy::file_shown(&p)));
        all.join("\n")
    });
    Ok(())
}

/// `bf record list`, for a panel of an earlier version that still asks for it. The records are text files that Claude
/// shapes, and no list of the old kind exists: the answer is an empty one.
pub(crate) fn cmd_record_list(args: &Args) -> R<()> {
    out(args, &json!([]), || t("around.records.none", &[]));
    Ok(())
}

/// Answers a command that shows a run, when the run in hand is one of the old flow. Returns whether it did.
pub(crate) fn answered_for_old_run(args: &Args) -> bool {
    if !crate::base::commands::shows_a_run(args) {
        return false;
    }
    let line = args.pos.first().is_some_and(|w| w == "progress");
    let found = if line {
        super::project_unchecked(&super::status::line_args(args))
    } else {
        super::project_unchecked(args)
    };
    let Some(p) = found.ok().filter(crate::hook::shape::is_old_run) else {
        return false;
    };
    let run = [p.space(), p.intent()].join("/");
    let key = if line {
        "cli.old_run.line"
    } else {
        "cli.old_run.said"
    };
    let said = t(key, &[("run", &run)]);
    if line && !args.has("json") {
        println!("{said}");
        return true;
    }
    let field = if line { "line" } else { "say" };
    out(args, &json!({"old_run": run, field: said}), || said.clone());
    true
}
