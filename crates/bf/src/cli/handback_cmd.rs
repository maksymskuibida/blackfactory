//! `bf job handback NAME`: hands a job back with one line for each duty that holds for it. A firm duty with neither
//! a proof nor a reason holds the hand-back, and then nothing is written. A reason always lets it through.

use super::{out, Args};
use crate::around::duties::{self, Met, Now, Owner};
use crate::around::hooktable::Scope;
use crate::around::job_branch::JobBranch;
use crate::context::caller::who::{under_another, Who};
use crate::events::{Item, HANDED_BACK};
use crate::jobs;
use crate::lock::guards;
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::statecache::Cx;
use crate::strings::{clean, t};
use crate::util;
use serde_json::json;
use std::collections::BTreeMap;

fn no(kind: &str, values: &[(&str, &str)]) -> Fail {
    from_key(&["duties.back", kind].join("."), values)
}

/// The reasons given, by duty.
fn reasons_of(args: &Args) -> R<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if args.has("reason") {
        return Err(no("reason", &[("given", "")]));
    }
    for given in args.multi.get("reason").into_iter().flatten() {
        let (name, why) = given.split_once('=').unwrap_or((given, ""));
        let why = clean(why).trim().trim_matches('"').trim().to_string();
        if name.trim().is_empty() || why.is_empty() {
            return Err(no("reason", &[("given", given)]));
        }
        out.insert(name.trim().to_string(), why);
    }
    Ok(out)
}

/// A firm duty that is missing: how to show it, and what falls short when something is there.
struct Lacks {
    name: String,
    how: String,
    short: Option<String>,
}

/// The refusal that names every firm duty that is missing, with why what is there does not count and the two ways on.
fn held(name: &str, at: &str, missing: &[Lacks], told: bool) -> Fail {
    let names: Vec<&str> = missing.iter().map(|l| l.name.as_str()).collect();
    let mut steps: Vec<String> = missing.iter().map(|l| l.how.clone()).collect();
    let listed: Vec<String> = missing
        .iter()
        .map(|l| match &l.short {
            Some(short) => [&l.name, " (", short, ")"].concat(),
            None => l.name.clone(),
        })
        .collect();
    let reasons: Vec<String> = names
        .iter()
        .map(|n| t("duties.back.held.reason", &[("duty", n)]))
        .collect();
    if !told {
        steps.push(t("duties.back.held.untold", &[]));
    }
    steps.push(t(
        "duties.back.held.or_reason",
        &[("name", name), ("at", at), ("reasons", &reasons.join(" "))],
    ));
    refuse_owned(
        t("duties.back.held.refused", &[("name", name)]),
        t(
            "duties.back.held.because",
            &[("duties", &listed.join(", "))],
        ),
        steps,
        t(
            "duties.back.held.worked_when",
            &[("name", name), ("at", at)],
        ),
    )
}

pub(crate) fn cmd_handback(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // Taken first: a pass that a refused command leaves behind would name its caller to the next one.
    let told = super::duty_cmd::told(args, &p);
    let name = args.pos.get(2).map(String::as_str).unwrap_or("");
    let job = jobs::read(&p, name)?;
    let head = jobs::head(&job);
    // Which version of the job this is about: its text may change later.
    let answers = ["sha256", &util::sha256_hex(job.as_bytes())].join(" ");
    let reasons = reasons_of(args)?;
    let state = args.flag("state").map(|s| clean(s).trim().to_string());
    if args.has("state") || state.as_deref() == Some("") {
        return Err(no("state", &[]));
    }
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    let owner = Owner {
        who: told.clone().unwrap_or_else(|| Who::session(session)),
        job: name.to_string(),
        job_for: duties::for_of(&head),
        untold: told.is_none(),
        under: told.as_ref().is_some_and(|w| {
            !w.agent.is_empty() && under_another(cx, &Who::session(Some(&w.session)))
        }),
    };
    let sealed = !crate::reader::is_reader(&p);
    let at_intent = super::job_cmd::naming(args, &p);
    let book = duties::book(cx)?;
    let mut now = Now::at_handback(&p, JobBranch::of(&p, &head));
    let (mut lines, mut held_by, mut with_reason) = (Vec::new(), Vec::new(), Vec::new());
    // Whose the duties for a role or a session are is not known with an untold caller: each is asked for like any
    // other. A machine without the key can tell nobody, and there they are only named.
    let unplaced = |d: &duties::Duty| told.is_none() && !duties::applies(d, &owner);
    let mine: Vec<_> = book
        .duties
        .iter()
        .filter(|d| duties::applies(d, &owner) || (sealed && unplaced(d)))
        .collect();
    if let Some(other) = reasons.keys().find(|r| !mine.iter().any(|d| d.name == **r)) {
        return Err(no(
            "no_such_duty",
            &[("name", name), ("duty", other), ("at", &at_intent)],
        ));
    }
    for d in &mine {
        let met = duties::look(&book, d, &owner, &mut now);
        let reason = reasons.get(&d.name).map(String::as_str);
        if d.firm && matches!(met, Met::Missing(_)) {
            match reason {
                Some(_) => with_reason.push(d.name.clone()),
                None => held_by.push(Lacks {
                    name: d.name.clone(),
                    how: duties::how_at_handback(&book, d, &at_intent, &now),
                    short: match &met {
                        Met::Missing(short) => short.clone(),
                        Met::Shown(_) => None,
                    },
                }),
            }
        }
        lines.push(clean(&match unplaced(d) {
            true => duties::unplaced(d, Some((&met, reason))),
            false => duties::line(d, &met, reason),
        }));
    }
    if !sealed {
        let of_role = |d: &&duties::Duty| matches!(d.scope, Scope::Role { .. }) && unplaced(d);
        let others = book.duties.iter().filter(of_role);
        lines.extend(others.map(|d| clean(&duties::unplaced(d, None))));
    } else if told.is_none() && !lines.is_empty() {
        lines.push(duties::untold_line());
    }
    if !held_by.is_empty() {
        return Err(held(name, &at_intent, &held_by, told.is_some() || !sealed));
    }
    let file = p.layout.handbacks_dir().join(name);
    let before = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let at = util::now();
    let mut text = jobs::with_head(&before, "at", &at);
    text = jobs::with_head(&text, jobs::ANSWERS, &answers);
    if let Some(state) = &state {
        text = jobs::with_head(&text, "state", state);
    }
    let text = jobs::with_section(&text, &duties::heading(), &lines, &duties::is_line);
    if sealed {
        let line = json!({
            "name": name, "lines": lines, "reasons": with_reason, "state": state,
            "answers": answers, "by": duties::who_json(told.as_ref()),
        });
        let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
        log.append(vec![Item::new(HANDED_BACK, line)])?;
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    util::atomic_write(&file, text.as_bytes())?;
    let path = file.display().to_string();
    let value = json!({"name": name, "file": path, "at": at, "duties": lines, "sealed": sealed, "answers": answers});
    out(args, &value, || {
        let mut said = lines.clone();
        if lines.is_empty() {
            said.push(t("duties.back.none", &[]));
        }
        said.push(t("duties.back.done", &[("name", name), ("path", &path)]));
        said.push(t("duties.back.answers", &[("answers", &answers)]));
        said.extend(crate::around::back_text::still_to_write(&p, name));
        said.join("\n")
    });
    Ok(())
}
