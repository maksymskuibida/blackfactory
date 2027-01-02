//! What stands in the intent in hand, said in the words of the parts around it: for `bf next`, `bf status` and
//! `bf waiting`, for the ledger data and for the hook that shows the checklist. Nothing here adds a rule.

use super::checklist::{self, checklist, Extra};
use super::policy::{self, Seen};
use super::{duties, hooktable, intent_rules, limits, watch, way};
use crate::context::caller::who::{under_another, Who};
use crate::facts::gather::{gather_any, Gathered, Want};
use crate::facts::{content, numbered, security};
use crate::flow::decide::Standing;
use crate::refusal::R;
use crate::standing::glossary::{self, Glossary};
use crate::standing::left_behind;
use crate::standing::openlist::{self, CHANGE_PREFIX};
use crate::standing::own;
use crate::standing::pagedata::Entry;
use crate::standing::waiting::{self, waiting};
use crate::state::own_words;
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

pub(crate) fn log_values(cx: &mut Cx) -> Vec<Value> {
    cx.log_lines().unwrap_or_default()
}

/// The hash of the policy text the last `policy.noticed` event holds.
pub(crate) fn noticed(events: &[Value]) -> Option<String> {
    events
        .iter()
        .rev()
        .find(|e| e["kind"] == NOTICED)
        .and_then(|e| e["hash"].as_str().map(str::to_string))
}

/// Whether an intent of the project ever noticed a policy text. The logs are searched as text, because one line is enough.
fn noticed_anywhere(p: &Project) -> bool {
    let line = format!("\"kind\":\"{NOTICED}\"");
    let holds = |q: &Project| {
        std::fs::read(q.log_path()).is_ok_and(|text| String::from_utf8_lossy(&text).contains(&line))
    };
    crate::events::takein::intents(p).iter().any(holds)
}

/// The advisor's text in force, and whether it differs from what was last noticed. A change of
/// `factory/policy.md` that is not accepted is no part of it.
pub(crate) fn policy_seen(p: &Project, events: &[Value]) -> (Option<String>, Seen) {
    let text = crate::rulefiles::advice_text(p);
    let seen = policy::seen(text.as_deref(), noticed(events).as_deref(), || {
        !noticed_anywhere(p)
    });
    (text, seen)
}

/// Records that the text changed, so that the edit is on the human's open list. A reader writes no event,
/// and nothing is written to a run of the old flow.
/// The line keeps a text of the usual size, because the question about the edit shows it and the next one shows it as the text before.
pub(crate) fn notice(cx: &mut Cx, seen: &Seen) -> R<()> {
    let Seen::Edited { hash, text } = seen else {
        return Ok(());
    };
    if crate::reader::is_reader(cx.project()) || !crate::store::shape::writable(cx.project()) {
        return Ok(());
    }
    let mut line = json!({"hash": hash});
    // A log only grows and every sync carries it, so it keeps no text that is larger than a rule file is read.
    if text.len() as u64 <= crate::state::rulefiles::watch::LIMIT {
        line["text"] = json!(text);
    }
    numbered::append(cx, NOTICED, line)?;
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
/// stands for, and whether the advisor's text changed.
/// And those that the approved intent left behind, which the standing takes.
fn extra(cx: &mut Cx, events: &[Value], standing: &mut Standing) -> Extra {
    let p = &cx.project().clone();
    let list = own::whole_cleanup(p, events);
    if p.layout.has_intent() && crate::reader::holds_key(p) {
        crate::standing::cleanup_kept::keep_targets(p, &list);
    }
    let named = crate::standing::cleanup_kept::named(p, &list);
    let sizes = crate::standing::cleanup_kept::kept_sizes(p);
    let nobodys = crate::standing::cleanup_kept::nobodys(p, &named);
    left_behind::note(cx, standing, &nobodys);
    Extra {
        // What was left behind has a line of its own.
        nobodys: nobodys
            .iter()
            .filter(|x| !standing.worktrees_left.contains(&x.path))
            .map(|x| crate::standing::cleanup::nobody_named(&x.path, &x.runs))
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
                    Some(size) => [what, crate::standing::sizes::human(size)].join(", "),
                    None => what,
                };
                let what = match e.key.starts_with(own::PREFIX) {
                    true => own::named(&what, &e.who),
                    false => what,
                };
                (e.key.clone(), what)
            })
            .collect(),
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
    /// What each id stands for.
    pub names: Glossary,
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

/// The jobs whose work the commit of the verification that counts does not hold. Nothing once the intent is finished.
fn not_in_verified(p: &Project, g: &Gathered, s: &Standing) -> Vec<String> {
    let Some((_, verified)) = g.verified(s).filter(|_| !s.finished) else {
        return Vec::new();
    };
    // While it is current, a later commit with the same files stands for it, such as the one of a merge.
    let is_current = s.verification.as_ref().is_some_and(|v| v.current);
    let now = is_current.then_some(&g.content);
    let on: Vec<_> = std::iter::once(verified).chain(now).collect();
    super::job_work::of(p, &on).lacks
}

/// What to remind of about the security pass, from the first verification until the final gate is approved, and of a finding
/// that is still open from the moment it is recorded. An approval that counts is not taken back, so nothing is said after it.
fn security_pass(cx: &mut Cx, g: &Gathered, s: &Standing) -> Option<String> {
    let log = log_values(cx);
    let is_near = security::is_near(&log);
    if s.final_approved || !(is_near || !security::findings(cx.project(), &log).is_empty()) {
        return None;
    }
    let places = content::places_of(cx.project(), &[]).unwrap_or_default();
    // The facts hold the content only once a verification is recorded.
    let read = match g.content.repos.is_empty() {
        true => content::folder_content(&places).ok(),
        false => None,
    };
    let now = read.as_ref().unwrap_or(&g.content);
    let said = security::said(cx, &log, now, &places);
    (is_near || said.is_open())
        .then(|| said.reminder(&[]))
        .flatten()
}

pub(crate) fn view(cx: &mut Cx, who: &Who) -> R<View> {
    view_for(cx, who, who)
}

/// The same, where the lines that only a lead gets go by `lead`, the caller as the guard saw it.
pub(crate) fn view_for(cx: &mut Cx, who: &Who, lead: &Who) -> R<View> {
    let p = cx.project().clone();
    let p = &p;
    let mut g = facts(cx)?;
    let mut standing = own::standing(cx, &mut g)?;
    let ledger = crate::standing::ledger::read_ledger(p);
    let log = log_values(cx);
    let mut extra = extra(cx, &log, &mut standing);
    extra.ledger_fault = ledger.fault.clone();
    extra.way_missing = !standing.finished && way::missing(p) == Some(true);
    extra.nobody_watches = watch::nobody_watches(cx, lead) == Some(true);
    extra.rules_kept = rules_kept(cx, lead, &standing);
    extra.rules = duties::rules(cx, who, standing.finished);
    if !under_another(cx, lead) {
        let checks = crate::state::checks::fold(&log_values(cx));
        extra.checks = crate::verify::checks::for_checklist(p, &checks, standing.under_way);
    }
    extra.not_in_verified = not_in_verified(p, &g, &standing);
    extra.security = security_pass(cx, &g, &standing);
    let off = limits::taken_off(cx, who);
    (extra.rules_off, extra.off_on_word) = (off.untold.clone(), off.on_word.clone());
    let lists = openlist::lists(&g, &standing);
    let mut names = glossary::of(&g, &standing, &lists, ledger.view.as_ref());
    for (key, what) in &extra.cleanup_names {
        names.add(key, "cleanup", what);
    }
    names.add_passes(&security::passes(p, &log_values(cx)));
    names.add_of_project(p);
    extra.names = names.clone();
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
        let id = own_words::at_start(&e.id);
        let parts = [("id", id.as_str()), ("sentence", e.sentence.as_str())];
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
                waiting::Wait::Entry(id) if no_seal(id) => waiting::sentence(l, &names),
                _ => crate::reader::mark(p, &waiting::sentence(l, &names)),
            })
            .chain(ledger.fault.clone())
            .collect(),
        standing,
        off,
        names,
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
        "verification": s.verification.as_ref().map(|v| json!({"n": v.n, "current": v.current, "passing": v.passing, "of_nothing": v.of_nothing})),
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
        "build_waits": s.builds_waiting(),
        "final_approved": s.final_approved,
        "finished": s.is_said_finished(),
        "worktrees_left": s.worktrees_left,
        "nothing_checked": s.final_of_nothing().is_some(),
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
pub(crate) fn gate_rows(s: &Standing) -> Vec<Value> {
    s.gates
        .iter()
        .map(|g| {
            let mut row = json!({"name": g.name, "page_linked": g.page_linked, "approved": g.approved, "moved": g.moved});
            if let Some(why) = g.turned_down {
                row["turned_down"] = json!(why.word());
            }
            if g.answered_later {
                row["answered_later"] = json!(true);
            }
            if let Some(d) = &g.outdated {
                row["outdated"] = json!(crate::facts::said::outdated_words(d));
            }
            row
        })
        .collect()
}

/// The rows of the gates, each with the address of its page where one is linked, so that the human can go there.
pub(crate) fn gates_with_pages(s: &Standing, events: &[Value]) -> Vec<Value> {
    use crate::flowcmd::events::{page_name, PAGE_PUBLISHED};
    let mut rows = gate_rows(s);
    for row in rows.iter_mut().filter(|r| r["page_linked"] == true) {
        let page = page_name(row["name"].as_str().unwrap_or(""));
        let is_its = |e: &&Value| e["kind"] == PAGE_PUBLISHED && e["name"] == page.as_str();
        if let Some(line) = events.iter().rev().find(is_its) {
            row["page"] = line["url"].clone();
        }
    }
    rows
}

/// The content that the final gate was opened on last.
pub(crate) fn content_of_the_gate(events: &[Value]) -> Option<&Value> {
    let mut opened = events.iter().rev().filter(|e| e["kind"] == "gate.opened");
    opened.find_map(|e| e.get("content"))
}

/// The commits the final gate was opened on, each beside the one of now.
fn commits(g: &Gathered, events: &[Value]) -> Value {
    let rows = content_of_the_gate(events).and_then(|content| content["repos"].as_array());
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
