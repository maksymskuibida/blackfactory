//! `bf job list` and `bf job show <name>`: the jobs of the intent in hand and their hand-backs. Claude
//! writes a job by hand, hands it back with `bf job handback` or by hand, and closes a job by editing its head line. A session that works on no intent,
//! as in a fresh clone on another machine, reads the jobs of every open intent; nothing is tied by that.

use super::{has_no_intent, out, project_unchecked, refuse_no_intent, start_dir, Args};
use crate::around::checklist::{sentence, Line};
use crate::around::{duties, policy, space_rules, way};
use crate::around::{jobs_read, wake};
use crate::hook::MakeCx;
use crate::jobs::{self, is_open};
use crate::refusal::{err, R};
use crate::store::{layout, Project};
use crate::strings::t;
use serde_json::{json, Value};

pub(crate) fn cmd_job(args: &Args, make_cx: &MakeCx) -> R<()> {
    match args.pos.get(1).map(String::as_str) {
        Some("list") => list(args, make_cx),
        Some("show") => show(args, make_cx),
        _ => Err(err(t("jobs.usage", &[]))),
    }
}

/// The project with its intent in hand. Jobs are plain files, so neither the log nor the policy has to be
/// in order for a session to read what it was asked to do.
fn opened(args: &Args, make_cx: &MakeCx) -> R<Project> {
    refuse_no_intent(args, make_cx)?;
    project_unchecked(args)
}

/// The workspace once for each open intent. When the log that says which are open cannot be read, every
/// intent with a folder counts: a job is a plain file and waits for no log.
fn open_ones(args: &Args, make_cx: &MakeCx) -> R<Vec<Project>> {
    let p = Project::discover_workspace(&start_dir(args))?;
    let open = crate::session::notice::open_intents_cx(&mut make_cx(&p))
        .unwrap_or_else(|_| layout::intents_of(&p.root));
    open.iter()
        .map(|(space, intent)| p.clone().with_intent(space, intent))
        .collect()
}

fn intent_name(p: &Project) -> String {
    format!("{}/{}", p.space(), p.intent())
}

/// The project whose intent holds the job `name`: the intent in hand or, with none in hand, the one open
/// intent that has a job of that name.
fn holder(args: &Args, name: &str, make_cx: &MakeCx) -> R<Project> {
    if !has_no_intent(args) {
        return opened(args, make_cx);
    }
    if !jobs::is_name(name) {
        return Err(err(t("jobs.name.bad", &[("name", name)])));
    }
    let mut found: Vec<Project> = open_ones(args, make_cx)?
        .into_iter()
        .filter(|p| p.layout.jobs_dir().join(name).is_file())
        .collect();
    match found.len() {
        0 => Err(err(t("jobs.name.nowhere", &[("name", name)]))),
        1 => Ok(found.remove(0)),
        _ => {
            let ways: Vec<String> = found
                .iter()
                .map(|p| {
                    t(
                        "jobs.name.way",
                        &[("name", name), ("space", p.space()), ("intent", p.intent())],
                    )
                })
                .collect();
            Err(err(t(
                "jobs.name.several",
                &[("name", name), ("ways", &ways.join(", "))],
            )))
        }
    }
}

/// Whether the caller works on an intent without naming it, so that a command it is told to run needs no name.
fn in_hand(args: &Args) -> bool {
    !has_no_intent(args) && !args.ctx.as_ref().is_some_and(|c| c.from_flags())
}

/// The words that name the intent in a command for the reader to type, with a blank before them: empty where the
/// caller has the intent in hand.
pub(super) fn naming(args: &Args, p: &Project) -> String {
    match in_hand(args) {
        true => String::new(),
        false => duties::naming(p.space(), p.intent()),
    }
}

/// The same for the intent that the command itself works on.
pub(super) fn naming_here(args: &Args) -> String {
    let here = args.ctx.as_ref().filter(|_| !in_hand(args));
    here.and_then(|c| Some(duties::naming(&c.space, c.intent.as_deref()?)))
        .unwrap_or_default()
}

fn state_word(open: bool) -> String {
    t(
        if open {
            "jobs.state.open"
        } else {
            "jobs.state.closed"
        },
        &[],
    )
}

fn list(args: &Args, make_cx: &MakeCx) -> R<()> {
    if !has_no_intent(args) {
        let (value, text) = listed(&opened(args, make_cx)?);
        out(args, &value, || text);
        return Ok(());
    }
    let mut values = Vec::new();
    let mut texts = Vec::new();
    for p in open_ones(args, make_cx)? {
        let (mut value, text) = listed(&p);
        value["intent"] = json!(intent_name(&p));
        values.push(value);
        texts.push(t("jobs.intent", &[("intent", &intent_name(&p))]));
        texts.push(text);
    }
    if texts.is_empty() {
        texts.push(t("jobs.list.no_intent", &[]));
    }
    out(args, &json!({"intents": values}), || texts.join("\n"));
    Ok(())
}

/// The jobs of the intent in hand of `p`, as data and as text.
fn listed(p: &Project) -> (Value, String) {
    let (found, others) = jobs::list(p);
    let (misnamed, alone) = jobs::stray_handbacks(p);
    let dir = p.layout.jobs_dir().display().to_string();
    let value = json!({
        "folder": dir,
        "jobs": found
            .iter()
            .map(|j| json!({
                "name": j.name,
                "for": j.head.for_who,
                "open": is_open(&j.head),
                "handback": j.handback.as_ref().map(|h| json!({"state": h.state})),
            }))
            .collect::<Vec<_>>(),
        "not_read": others,
        "handbacks_not_read": misnamed,
        "handbacks_without_job": alone,
    });
    let mut lines = Vec::new();
    for j in &found {
        let mut parts = vec![j.name.clone(), state_word(is_open(&j.head))];
        if let Some(who) = &j.head.for_who {
            parts.push(t("jobs.list.for", &[("who", who)]));
        }
        parts.push(match &j.handback {
            None => t("jobs.list.no_handback", &[]),
            Some(h) => match &h.state {
                Some(state) => t("jobs.list.handback_state", &[("state", state)]),
                None => t("jobs.list.handback", &[]),
            },
        });
        lines.push(parts.join(", "));
    }
    if found.is_empty() {
        lines.push(t("jobs.list.none", &[("dir", &dir)]));
    }
    lines.extend(
        others
            .iter()
            .map(|name| t("jobs.list.not_read", &[("name", name)])),
    );
    for (key, names) in [
        ("jobs.list.handback_not_read", &misnamed),
        ("jobs.list.handback_alone", &alone),
    ] {
        lines.extend(names.iter().map(|name| t(key, &[("name", name)])));
    }
    (value, lines.join("\n"))
}

/// The rules that fit the job, and the duties of its hand-back.
fn duties_shown(d: &duties::ForJob) -> Vec<String> {
    let mut lines = Vec::new();
    let mut block = |key: &str, said: &[String]| {
        if !said.is_empty() {
            lines.push(t(key, &[]));
            lines.extend(said.iter().map(|l| format!("  {l}")));
        }
    };
    block("duties.job.rules", &d.rules);
    block("duties.job.sealed", &d.sealed);
    block("duties.job.edited", &d.edited);
    block("duties.job.gone", &d.gone);
    if d.unsealed {
        lines.push(t("duties.job.unsealed", &[]));
    }
    lines
}

fn who_session(args: &Args) -> Option<&str> {
    args.ctx.as_ref()?.session_id.as_deref()
}

/// What is said after a command: which jobs have another text than the one this session read.
pub(super) fn changed_since_read(args: &Args) -> Vec<String> {
    let Some(session) = who_session(args) else {
        return Vec::new();
    };
    let Ok(p) = Project::discover_workspace(&start_dir(args)) else {
        return Vec::new();
    };
    let words: Vec<&str> = args.pos.iter().map(String::as_str).collect();
    let handed_back = match words.as_slice() {
        ["job", "handback", name, ..] => Some(*name),
        _ => None,
    };
    jobs_read::changed(&p, session, handed_back)
}

fn show(args: &Args, make_cx: &MakeCx) -> R<()> {
    let name = args
        .pos
        .get(2)
        .cloned()
        .ok_or_else(|| err(t("jobs.usage", &[])))?;
    let p = holder(args, &name, make_cx)?;
    let text = jobs::read(&p, &name)?;
    wake::list_what_is_left(&mut make_cx(&p));
    let who = super::views_cmd::who_runs(args);
    let changed = who_session(args).and_then(|s| jobs_read::note(&p, s, &name, &text));
    crate::around::reading::note(args, &p);
    let head = jobs::head(&text);
    let records = p.records_dir();
    let named = jobs::records_named(&records, &head);
    let handback = p.layout.handbacks_dir().join(&name);
    let advice = crate::rulefiles::advice_text(&p).unwrap_or_default();
    let duties = duties::for_job(&mut make_cx(&p), &name, &head);
    let (advice, way) = way::split(&advice);
    let (advice, hidden) = policy::advisor(&advice);
    let policy_file = policy::file_shown(&p);
    let space_rules = space_rules::text(&mut make_cx(&p));
    let shown = |path: &std::path::Path| path.display().to_string();
    let value = json!({
        "name": name,
        "intent": intent_name(&p),
        "job": text,
        "changed": changed,
        "open": is_open(&head),
        "records_folder": shown(&records),
        "records": named
            .iter()
            .map(|(n, f)| json!({"name": n, "file": f.as_deref().map(shown)}))
            .collect::<Vec<_>>(),
        "handback": handback.is_file().then(|| shown(&handback)),
        "rules": duties.rules,
        "handback_duties": {
            "lines": duties.sealed,
            "edited": duties.edited,
            "gone": duties.gone,
            "not_sealed": duties.unsealed,
            "failed_not_named": duties.failed,
        },
        "policy": advice,
        "policy_more_lines": hidden,
        "policy_file": policy_file,
        "way": way,
        "space_rules": space_rules,
        "wake": wake::peek(&p, &who),
    });
    out(args, &value, || {
        let mut lines = vec![text.trim_end().to_string(), String::new()];
        lines.extend(changed.clone());
        lines.push(t("jobs.intent", &[("intent", &intent_name(&p))]));
        lines.push(t("jobs.show.records_folder", &[("dir", &shown(&records))]));
        for (n, file) in &named {
            lines.push(match file {
                Some(f) => t("jobs.show.record", &[("path", &shown(f))]),
                None => t("jobs.show.record_missing", &[("name", n)]),
            });
        }
        if handback.is_file() {
            lines.push(t("jobs.show.handback", &[("path", &shown(&handback))]));
        } else {
            lines.push(t(
                "duties.job.write_handback",
                &[
                    ("name", &name),
                    ("at", &naming(args, &p)),
                    ("path", &shown(&handback)),
                ],
            ));
        }
        if is_open(&head) && !handback.is_file() {
            let state = shown(&p.layout.states_dir().join(&name));
            lines.push(t("jobs.show.state", &[("name", &name), ("path", &state)]));
        }
        // Beside the hand-back, before what it says of itself.
        lines.extend(duties.failed.clone());
        lines.extend(duties_shown(&duties));
        if !advice.trim().is_empty() {
            lines.push(String::new());
            lines.push(t("jobs.show.policy", &[]));
            lines.push(advice.trim_end().to_string());
            lines.extend(policy::more_line(hidden, &policy_file));
        }
        lines.push(String::new());
        lines.push(way.clone().unwrap_or_else(|| sentence(&Line::WayMissing)));
        lines.extend(space_rules.iter().flat_map(|r| [String::new(), r.clone()]));
        lines.extend(wake::tell(&p, &who));
        lines.join("\n")
    });
    Ok(())
}
