//! `bf next`, `bf waiting`, `bf status`, `bf progress` and `bf policy` in the one flow: the deciding
//! function's standing, said in the words of the parts around it. Nothing here adds a rule.

use super::{out, Args};
use crate::around::checklist::{self, checklist, Extra};
use crate::around::policy::{self, Seen};
use crate::around::waiting::{self, waiting};
use crate::around::who::{under_another, Who};
use crate::around::{
    duties, hooktable, intent_rules, limits, progress, space_rules, wake, watch, way,
};
use crate::flow::decide::Standing;
use crate::flowcmd::gather::{gather_any, records_line, Gathered, Want};
use crate::flowcmd::listing::{self, Prints};
use crate::flowcmd::numbered;
use crate::flowcmd::openlist;
use crate::flowcmd::pagedata::Entry;
use crate::flowcmd::word::CHANGE_PREFIX;
use crate::guard::caller::{self, Told};
use crate::reader::own;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};

const NOTICED: &str = "policy.noticed";

/// The facts of this moment. With no records yet, the log alone. The content of the repositories costs
/// git calls, so it is read only when a verification is on record to compare it with.
pub(crate) fn facts(cx: &mut Cx) -> R<Gathered> {
    let content = cx
        .log_lines()?
        .iter()
        .any(|e| e["kind"] == "verify.recorded");
    // A record that does not read is said, with its file and line: it never reads as removed promises.
    // A repository git cannot read is not: the content is then left out.
    gather_any(cx, Want { content }).or_else(|e| match content {
        true => gather_any(cx, Want::default()),
        false => Err(e),
    })
}

fn log_values(cx: &mut Cx) -> Vec<Value> {
    cx.log_lines().unwrap_or_default()
}

/// The hash of the policy text the last `policy.noticed` event holds.
fn noticed(events: &[Value]) -> Option<String> {
    events
        .iter()
        .rev()
        .find(|e| e["kind"] == NOTICED)
        .and_then(|e| e["hash"].as_str().map(str::to_string))
}

/// The advisor's text in force, and whether it differs from what was last noticed. A change of
/// `factory/policy.md` that is not accepted is no part of it.
fn policy_seen(p: &Project, events: &[Value]) -> (Option<String>, Seen) {
    let text = crate::rulefiles::advice_text(p);
    let seen = policy::seen(text.as_deref(), noticed(events).as_deref());
    (text, seen)
}

/// Records that the text changed, so that the edit is on the human's open list. A reader writes no event,
/// and nothing is written to a run of the old flow.
fn notice(cx: &mut Cx, seen: &Seen) -> R<()> {
    let Seen::Edited { hash } = seen else {
        return Ok(());
    };
    if crate::reader::is_reader(cx.project()) || !crate::hook::shape::writable(cx.project()) {
        return Ok(());
    }
    numbered::append(cx, NOTICED, json!({"hash": hash}))?;
    Ok(())
}

/// Notes a text that differs from the one noted last, for the end of a turn and for the list of what is open. An
/// intent that never noted one is left to the checklist and to the gate, which show it for the first time.
pub(crate) fn note_policy_change(cx: &mut Cx) -> R<()> {
    let events = log_values(cx);
    if noticed(&events).is_none() {
        return Ok(());
    }
    let (_, seen) = policy_seen(&cx.project().clone(), &events);
    notice(cx, &seen)
}

fn old_runs(p: &Project) -> Vec<(String, Option<String>)> {
    let state = p.state_dir();
    crate::oldrun::unhandled(&p.root, &state)
        .into_iter()
        .map(|run| {
            let started =
                crate::oldrun::state::entry(&state, &run).map(|e| crate::util::rfc3339(e.at()));
            (run, started)
        })
        .collect()
}

/// Whether the engine's settings file does not read, so that the defaults stand in for it.
fn policy_broken(p: &Project) -> bool {
    let bad = |file: std::path::PathBuf| {
        crate::policy::space::settings(p, &file).is_some_and(|b| {
            let text = String::from_utf8(b);
            text.is_ok_and(|s| toml::from_str::<crate::policy::Policy>(&s).is_err())
        })
    };
    bad(crate::store::layout::policy_file(&p.root))
        || bad(crate::policy::space::file_of(p, p.space()))
}

/// What the checklist needs besides the standing: the worktrees no entry names, what each cleanup key
/// stands for, an old run nobody handled, and whether the advisor's text changed.
fn extra(p: &Project, events: &[Value]) -> Extra {
    let list = own::whole_cleanup(p, events);
    if p.layout.has_intent() && crate::reader::holds_key(p) {
        super::cleanup_cmd::keep_targets(p, &list);
    }
    let named = super::cleanup_cmd::named(p, &list);
    let sizes = super::cleanup_cmd::kept_sizes(p);
    Extra {
        nobodys: super::cleanup_cmd::nobodys(p, &named)
            .iter()
            .map(|(path, runs)| crate::around::cleanup::nobody_named(path, runs))
            .collect(),
        cleanup_names: list
            .entries
            .iter()
            .map(|e| {
                let mut what = format!("{} {}", e.kind, e.target);
                let another = !e.machine.is_empty() || list.places.contains_key(&e.key);
                if another && !e.remote && own::elsewhere(p, &list, e) {
                    what = t("reader.cleanup.what.another", &[("what", &what)]);
                }
                let what = match sizes.get(&e.key) {
                    Some(size) => [what, crate::around::sizes::human(size)].join(", "),
                    None => what,
                };
                let what = match e.key.starts_with(own::PREFIX) {
                    true => own::named(&what, &e.who),
                    false => what,
                };
                (e.key.clone(), what)
            })
            .collect(),
        // How far an old run is moved stands in the state folder of the key machine only.
        old_runs: if crate::reader::is_reader(p) {
            Vec::new()
        } else {
            old_runs(p)
        },
        policy_broken: policy_broken(p),
        ledger_fault: None,
        policy_edited: matches!(policy_seen(p, events).1, Seen::Edited { .. }),
        jobs_back: crate::jobs::waiting(p),
        not_sent: crate::remote::compare::not_sent(p),
        waiting: crate::remote::waiting::for_checklist(p),
        two_sessions: crate::remote::sessions::for_checklist(p),
        ..Extra::default()
    }
}

/// Notes an edit of the policy, so that it stands on the open list of the gate about to be opened.
pub(crate) fn note_policy_edit(cx: &mut Cx) -> R<()> {
    let events = log_values(cx);
    let (_, seen) = policy_seen(&cx.project().clone(), &events);
    notice(cx, &seen)
}

pub(crate) struct View {
    pub standing: Standing,
    /// What the engine knows, as data: promises, gates, the open list, the notes, the verification, the
    /// cleanup list, the registered hooks and the flag.
    pub data: Value,
    pub checklist: Vec<String>,
    pub waiting: Vec<String>,
    /// Both texts of each open change: a list that shows a change shows them.
    pub texts: Vec<String>,
    /// The rules others took off, as the checklist tells of them.
    pub off: limits::TakenOff,
}

/// The caller of a command that needs no pass: its session, where the command found it.
pub(crate) fn who_runs(args: &Args) -> Who {
    Who::session(args.ctx.as_ref().and_then(|c| c.session_id.as_deref()))
}

/// Whether the entry of this id comes from a line without a seal, so that no seal was left unchecked.
fn no_seal(id: &str) -> bool {
    id.starts_with(own::PREFIX)
}

/// How many rules were proposed or set in the intent, while a final gate waits to be closed. Nothing for a caller under
/// another.
fn rules_kept(cx: &mut Cx, who: &Who, s: &Standing) -> Option<usize> {
    let waits = s.final_gate.is_some() && !s.final_approved;
    (waits && !under_another(cx, who)).then(|| intent_rules::proposed_or_set(cx))
}

/// Who the caller of `bf next` is where the guard saw the call: an agent runs in the session of its lead, so the session
/// alone does not tell the two apart. Side by side with the same call of an agent, nobody counts as the lead.
fn who_asks(args: &Args, p: &Project) -> Who {
    match caller::peek(p, args) {
        Told::By(c) => Who::of_caller(&c),
        Told::Contested { agent: true } => Who {
            agent: "?".into(),
            ..who_runs(args)
        },
        _ => who_runs(args),
    }
}

/// The type of the agent that moves an old run, by the name of its file.
const MIGRATOR: &str = "migrator";

/// What `bf next` tells a lead beside the checklist: to propose rules worth keeping when it sees them, what to read
/// again while an intent begins, that the way of building is its own to decide, how heavy the checks are, and what wakes it while a job is open.
/// The migrator of an old run has a line of its own: it proposes what it carries over and nothing else.
fn for_a_lead(cx: &mut Cx, who: &Who, s: &Standing) -> Vec<String> {
    let p = cx.project().clone();
    if who.role == MIGRATOR {
        return vec![t("rules.lead.migrator", &[])];
    }
    if !p.layout.has_intent() || s.finished || under_another(cx, who) {
        return Vec::new();
    }
    let open = crate::jobs::list(&p).0;
    let open = open.iter().any(|j| crate::jobs::is_open(&j.head));
    let no_way = way::missing(&p) == Some(true);
    let lines = [
        (true, "rules.lead.propose"),
        (!s.design_approved, "rules.lead.begin"),
        (true, "around.way.own"),
        (!s.design_approved || no_way, "around.way.decide"),
        (s.design_approved || open, "around.way.checks"),
        (open, "around.wake.looks"),
        (open, "around.wake.loop"),
        (open, "around.wake.checkers"),
        (open, "around.wake.lead"),
    ];
    let on = lines.into_iter().filter(|(on, _)| *on);
    on.map(|(_, key)| t(key, &[])).collect()
}

pub(crate) fn view(cx: &mut Cx, who: &Who) -> R<View> {
    view_for(cx, who, who)
}

/// The same, where the lines that only a lead gets go by `lead`, the caller as the guard saw it.
fn view_for(cx: &mut Cx, who: &Who, lead: &Who) -> R<View> {
    let p = cx.project().clone();
    let p = &p;
    let mut g = facts(cx)?;
    let standing = own::standing(cx, &mut g)?;
    let ledger = super::ledger_cmd::read_ledger(p);
    let mut extra = extra(p, &log_values(cx));
    extra.ledger_fault = ledger.fault.clone();
    extra.way_missing = !standing.finished && way::missing(p) == Some(true);
    extra.nobody_watches = watch::nobody_watches(cx, lead) == Some(true);
    extra.rules_kept = rules_kept(cx, lead, &standing);
    extra.rules = duties::rules(cx, who, standing.finished);
    let off = limits::taken_off(cx, who);
    (extra.rules_off, extra.off_on_word) = (off.untold.clone(), off.on_word.clone());
    let lists = openlist::lists(&g, &standing);
    let mut lines: Vec<String> = checklist(&standing, &extra)
        .iter()
        .map(|l| match l {
            // Each of these names who said it and that it has no seal.
            checklist::Line::CleanupLeft(keys) if keys.iter().all(|k| no_seal(k)) => {
                checklist::sentence(l)
            }
            _ => crate::reader::mark(p, &checklist::sentence(l)),
        })
        .collect();
    // Each open entry in its own words, and the notes with their number.
    lines.extend(lists.open.iter().map(|e| {
        let parts = [("id", e.id.as_str()), ("sentence", e.sentence.as_str())];
        let line = t("around.check.entry", &parts);
        match no_seal(&e.id) {
            true => line,
            false => crate::reader::mark(p, &line),
        }
    }));
    if !lists.notes.is_empty() {
        let n = lists.notes.len().to_string();
        let line = t("around.check.notes", &[("n", &n)]);
        lines.push(match lists.notes.iter().all(|e| no_seal(&e.id)) {
            true => line,
            false => crate::reader::mark(p, &line),
        });
    }
    if crate::reader::is_reader(p) && !crate::oldrun::old_runs(&p.root).is_empty() {
        lines.push(t("reader.oldrun.unknown", &[]));
    }
    lines.extend(own::read(p).left_out());
    lines.extend(crate::rulefiles::list::checklist(p));
    let mut data = data(p, &g, &standing, &extra, &lists);
    // Opening the final gate approves nothing.
    data["commits"] = match standing.final_approved {
        true => commits(&g, &log_values(cx)),
        false => json!([]),
    };
    let texts = lists.open.iter().flat_map(openlist::both_texts);
    Ok(View {
        data,
        texts: texts.map(|l| crate::reader::mark(p, &l)).collect(),
        checklist: lines,
        waiting: waiting(&standing, ledger.waits())
            .iter()
            .map(|l| match l {
                waiting::Wait::Entry(id) if no_seal(id) => waiting::sentence(l),
                _ => crate::reader::mark(p, &waiting::sentence(l)),
            })
            .chain(ledger.fault.clone())
            .collect(),
        standing,
        off,
    })
}

fn data(p: &Project, g: &Gathered, s: &Standing, x: &Extra, lists: &openlist::Lists) -> Value {
    let entry = |e: &Entry| json!({"id": e.id, "kind": e.kind, "sentence": e.sentence, "redo_asked": redo_asked(s, &e.id)});
    let promises: Vec<Value> = g
        .promises
        .iter()
        .map(|pr| {
            let state = if s.needs_verdict.contains(&pr.id) {
                "needs_verdict"
            } else if s.approved.get(&pr.id) == Some(&pr.fp) {
                "approved"
            } else {
                "not_approved"
            };
            json!({"id": pr.id, "sentence": pr.text, "state": state})
        })
        .collect();
    let named = |key: &String| match x.cleanup_names.get(key) {
        Some(what) => json!({"key": key, "what": what}),
        None => json!({"key": key}),
    };
    // What a machine cannot know is null, never an empty list.
    let (hooks, hooks_fault) = match crate::reader::holds_key(p) {
        true => match hooktable::read(&p.state_dir()) {
            hooktable::Read::Ignored(why) => (None, Some(why)),
            _ => {
                let entries = Some(hooktable::entries(&p.state_dir())).filter(|e| {
                    !e.is_empty() || !crate::events::hooklog::may_lack_the_old_table(p)
                });
                (entries, None)
            }
        },
        // An empty list only where the log says that no table is missing.
        false => {
            let entries = Some(crate::events::hooklog::on_reader(&p.root).entries)
                .filter(|e| !e.is_empty() || crate::events::hooklog::is_whole_on_reader(&p.root));
            (entries, None)
        }
    };
    json!({
        "promises": promises,
        "gates": gate_rows(s),
        "open": lists.open.iter().map(entry).collect::<Vec<_>>(),
        "notes": {"count": lists.notes.len(), "entries": lists.notes.iter().map(entry).collect::<Vec<_>>()},
        "verification": s.verification.as_ref().map(|v| json!({"n": v.n, "current": v.current, "passing": v.passing})),
        "under_way": s.under_way,
        "cleanup": {
            "left": s.cleanup_left.iter().map(named).collect::<Vec<_>>(),
            "stays": s.cleanup_stays.iter().map(named).collect::<Vec<_>>(),
        },
        "hooks": hooks,
        "hooks_fault": hooks_fault,
        "checked": crate::reader::holds_key(p),
        "absent": s.absent,
        "design_approved": s.design_approved,
        "final_approved": s.final_approved,
        "finished": s.finished,
    })
}

/// Whether the human asked to redo this entry of the list and it is not recorded redone.
fn redo_asked(s: &Standing, id: &str) -> bool {
    s.redo_asked.iter().any(|e| e == id)
        || id
            .strip_prefix(CHANGE_PREFIX)
            .is_some_and(|id| s.open_changes.iter().any(|c| c.redo && c.id == id))
}

/// The gates as the ledger data and the status give them.
fn gate_rows(s: &Standing) -> Vec<Value> {
    s.gates
        .iter()
        .map(|g| {
            let mut row = json!({"name": g.name, "page_linked": g.page_linked, "approved": g.approved, "moved": g.moved});
            if let Some(d) = &g.outdated {
                row["outdated"] = json!(crate::flowcmd::said::outdated_words(d));
            }
            row
        })
        .collect()
}

/// The commits the final gate was opened on, each beside the one of now.
fn commits(g: &Gathered, events: &[Value]) -> Value {
    let last = events
        .iter()
        .rev()
        .find(|e| e["kind"] == "gate.opened" && e.get("content").is_some());
    let rows = last.and_then(|e| e["content"]["repos"].as_array());
    let now = |repo: &Value| {
        g.content
            .repos
            .iter()
            .find(|r| repo == r.repo.as_str())
            .map(|r| r.commit.clone())
    };
    json!(rows
        .into_iter()
        .flatten()
        .map(|r| json!({"repo": r["repo"], "approved": r["commit"], "now": now(&r["repo"])}))
        .collect::<Vec<_>>())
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
        crate::turn_spool::catch_up(cx, crate::turn_spool::Budget::of_ms(60_000)).0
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
    let value = json!({
        "checklist": v.checklist,
        "open": v.data["open"],
        "notes": v.data["notes"],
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
    let count = log_values(cx).len();
    let line = crate::reader::mark(&p, &progress::progress(&v.standing));
    let bad_log = crate::events::workspace_line(&p);
    let value = json!({
        "progress": line,
        "workspace_log": bad_log,
        "waiting": v.waiting,
        "checklist": v.checklist,
        "open": v.data["open"],
        "notes": v.data["notes"],
        "commits": v.data["commits"],
        "gates": gate_rows(&v.standing),
        "design_approved": v.standing.design_approved,
        "final_approved": v.standing.final_approved,
        "absent": v.standing.absent,
        "finished": v.standing.finished,
        "ignored_events": ignored,
        "events": count,
        "checked": crate::reader::holds_key(&p),
        "records": p.records_dir().display().to_string(),
    });
    out(args, &value, || {
        let mut all = vec![line.clone()];
        all.extend(bad_log.clone());
        let commits = commit_lines(&v.data);
        all.extend(commits.iter().map(|l| crate::reader::mark(&p, l)));
        all.extend(v.waiting.iter().cloned());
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
    let mut line = || -> R<String> {
        let mut g = facts(cx)?;
        let standing = own::standing(cx, &mut g)?;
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

/// The commands that show how a run stands. On a run of the old flow they answer with one sentence that
/// names the run and the way on, and read none of its log.
fn shows_a_run(args: &Args) -> bool {
    let word = |i: usize| args.pos.get(i).map(|x| x.as_str()).unwrap_or("");
    match word(0) {
        "status" | "next" | "waiting" | "progress" | "view" | "render" => true,
        "gate" => matches!(word(1), "list" | "show"),
        "cleanup" => word(1) == "list",
        "ledger" | "pulse" => word(1).is_empty(),
        "absent" => word(1) == "status",
        "page" => word(1) == "list",
        "audit" => true,
        _ => false,
    }
}

/// Answers a command that shows a run, when the run in hand is one of the old flow. Returns whether it did.
pub(crate) fn answered_for_old_run(args: &Args) -> bool {
    if !shows_a_run(args) {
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
        "oldrun.here.line"
    } else {
        "oldrun.here.said"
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
