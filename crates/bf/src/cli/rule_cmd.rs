//! `bf rule propose`: puts a rule worth keeping on the list for the human, for the factory or for one space, and
//! writes a rule of the intent in hand into its records. The work is done in `rulefiles::rule` and in
//! `around::intent_rules`. Any session may propose, because a proposal changes nothing by itself. Only a lead sets a rule
//! for its intent, because that rule holds at once.

use super::{out, project, read_stdin, start_dir, Args};
use crate::around::intent_rules;
use crate::around::setters::Asker;
use crate::cli::context_of;
use crate::hook::MakeCx;
use crate::refusal::{from_key, R};
use crate::rulefiles::quick;
use crate::rulefiles::rule::{
    file_of_space, in_force, one_line, propose, proposed_above, Carried, Level, New, Proposed,
    Step, What,
};
use crate::session::Named;
use crate::store::Project;
use crate::strings::{clean, t};
use serde_json::json;
use std::path::Path;

pub(crate) fn cmd_rule(args: &Args, make_cx: &MakeCx) -> R<()> {
    match args.pos.get(1).map(String::as_str).unwrap_or("") {
        "propose" => propose_one(args, make_cx),
        other => Err(from_key("rules.sub", &[("given", other)])),
    }
}

/// The project of the call. The rule files belong to it, so a session that works on no intent can propose too.
fn project_of(args: &Args, make_cx: &MakeCx) -> R<Project> {
    match args.ctx.as_ref().is_some_and(|c| c.intent.is_none()) {
        true => Project::discover_workspace(&start_dir(args)),
        false => project(args, make_cx),
    }
}

/// The words of a flag, or nothing when they are blank.
fn words(args: &Args, flag: &str) -> Option<String> {
    let words = clean(args.flag(flag).unwrap_or(""));
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_string())
}

/// The same for the words of a rule. From standard input no shell reads them.
fn rule_words(args: &Args, flag: &str) -> Option<String> {
    match args.flag(flag) {
        Some("-") => Some(clean(&read_stdin()).trim().to_string()).filter(|w| !w.is_empty()),
        _ => words(args, flag),
    }
}

/// The space of the call: the one that is named, or the one that the session works in.
fn space_of(args: &Args) -> R<String> {
    if let Some(space) = words(args, "space") {
        return Ok(space);
    }
    let works_in = context_of(args)?;
    let in_none =
        works_in.no_space || (works_in.named == Named::Workspace && works_in.intent.is_none());
    match in_none {
        true => Err(from_key("rules.propose.which_space", &[])),
        false => Ok(works_in.space),
    }
}

/// The space of the call for a rule of the old run `run`. Once the run was started to a new intent, its rules go to the
/// space of that one.
fn space_of_move(args: &Args, p: &Project, run: &str) -> R<String> {
    let Some(to) = crate::oldrun::moves_to(p, run) else {
        return space_of(args);
    };
    let space = to.split('/').next().unwrap_or("").to_string();
    match words(args, "space").filter(|named| *named != space) {
        Some(named) => {
            let places = [
                ("run", run),
                ("to", &to),
                ("space", &space),
                ("named", &named),
            ];
            Err(from_key("rules.propose.carried_space", &places))
        }
        None => Ok(space),
    }
}

/// What the call changes: one rule more, one in other words, one less, or the whole file.
fn what_of(args: &Args, p: &Project) -> R<What> {
    let given = |flag: &str| args.flag(flag).is_some() || args.has(flag);
    let from_stdin = ["text", "change", "remove", "new"].into_iter();
    if from_stdin.filter(|f| args.flag(f) == Some("-")).count() > 1 {
        return Err(from_key("rules.propose.one_stdin", &[]));
    }
    let which = [
        given("text"),
        given("change"),
        given("remove"),
        given("new"),
    ];
    let step = match which {
        [true, false, false, false] => Step {
            rule: rule_words(args, "text"),
            ..Step::default()
        },
        [true, true, false, false] => Step {
            rule: rule_words(args, "text"),
            replaces: rule_words(args, "change"),
            ..Step::default()
        },
        [false, false, true, false] => Step {
            replaces: rule_words(args, "remove"),
            ..Step::default()
        },
        [false, false, false, true] => {
            return match args.flag("new") {
                Some("-") => Ok(What::Whole(read_stdin())),
                Some(file) => Ok(What::Whole(std::fs::read_to_string(
                    p.safe_input(Path::new(file))?,
                )?)),
                None => Err(from_key("rules.propose.no_text_given", &[])),
            }
        }
        _ => return Err(from_key("rules.propose.no_text_given", &[])),
    };
    let blank =
        (which[0] && step.rule.is_none()) || ((which[1] || which[2]) && step.replaces.is_none());
    match blank {
        true => Err(from_key("rules.propose.no_text_given", &[])),
        false => Ok(What::One(step)),
    }
}

fn propose_one(args: &Args, make_cx: &MakeCx) -> R<()> {
    let p = project_of(args, make_cx)?;
    // Who asks is taken first: a pass that a refused command leaves behind would name its caller to the next one.
    let asker = Asker::of(&p, args);
    let from_run = words(args, "from-run");
    let level = match words(args, "level").as_deref() {
        None => return Err(from_key("rules.propose.no_level", &[])),
        // Every rule of an earlier engine held for one space, and a move makes none of them wider.
        Some("factory") if from_run.is_some() => {
            return Err(from_key("rules.propose.carried_level", &[]))
        }
        Some("factory") => Level::Factory,
        Some("space") if from_run.is_some() => {
            Level::Space(space_of_move(args, &p, from_run.as_deref().unwrap_or(""))?)
        }
        Some("space") => Level::Space(space_of(args)?),
        Some("intent") => return set_one(args, make_cx, &asker),
        Some(word) => return Err(from_key("rules.propose.unknown_level", &[("given", word)])),
    };
    if level != Level::Factory && (args.flag("file").is_some() || args.has("file")) {
        return Err(from_key("rules.propose.space_file", &[]));
    }
    let why = words(args, "why").ok_or_else(|| from_key("rules.propose.no_why", &[]))?;
    let what = what_of(args, &p)?;
    let carried = match (from_run, words(args, "old-id")) {
        (None, None) => None,
        (Some(run), Some(rule)) => Some(Carried { run, rule }),
        _ => return Err(from_key("rules.propose.half_carried", &[])),
    };
    let found = match (&carried, &what) {
        (Some(from), What::One(step)) => match (&step.rule, &step.replaces) {
            (Some(rule), None) => super::oldrun::found(&make_cx(&p), from, rule)?,
            _ => return Err(from_key("rules.propose.carried_step", &[])),
        },
        // A whole text holds more than the one rule, and nothing says there which one was carried over.
        (Some(_), What::Whole(_)) => return Err(from_key("rules.propose.carried_step", &[])),
        _ => None,
    };
    let new = New {
        spaces: make_cx(&p).registry()?.spaces.keys().cloned().collect(),
        found: found.as_ref().map(|(found, _)| *found),
        layer: found.map(|(_, layer)| layer),
        level,
        file: words(args, "file"),
        what,
        why,
        carried,
    };
    let session = context_of(args).ok().and_then(|c| c.session_id);
    let done = propose(&p, session.as_deref().unwrap_or(""), &new)?;
    print(args, &done);
    Ok(())
}

fn print(args: &Args, done: &Proposed) {
    let mut v = json!({
        "id": done.id, "path": done.path, "level": done.level.word(), "known": done.known,
        "closed": done.closed,
    });
    if let Level::Space(space) = &done.level {
        v["space"] = json!(space);
    }
    out(args, &v, || said(done));
}

fn said(d: &Proposed) -> String {
    let level = d.level.shown();
    let places = [("id", d.id.as_str()), ("path", &d.path), ("level", &level)];
    let first = match (d.known, d.closed) {
        (_, true) => "rules.propose.said.closed",
        (true, _) => "rules.propose.said.known",
        _ => "rules.propose.said.new",
    };
    let mut lines = vec![t(first, &places)];
    if !d.closed {
        lines.push(t("rules.propose.said.next", &places));
    }
    lines.join("\n")
}

/// A rule for the intent in hand: the lead's own commitment, which holds from the moment it is written.
fn set_one(args: &Args, make_cx: &MakeCx, asker: &Asker) -> R<()> {
    // Without an intent the call is refused here.
    let p = project(args, make_cx)?;
    if !asker.is_lead(&mut make_cx(&p))? {
        return Err(from_key("rules.propose.not_a_lead", &[]));
    }
    let given = |flag: &&str| args.flag(flag).is_some() || args.has(flag);
    let others = ["file", "new", "change", "remove", "from-run", "old-id"];
    if others.iter().any(given) {
        return Err(from_key("rules.propose.intent_form", &[]));
    }
    let why = words(args, "why").ok_or_else(|| from_key("rules.propose.no_why", &[]))?;
    let rule = rule_words(args, "text");
    let rule = rule.ok_or_else(|| from_key("rules.propose.intent_form", &[]))?;
    let q = quick::fresh(&p)?;
    let of_space = file_of_space(&q.prefix, p.space());
    if let Some(there) = in_force(&q, &of_space, &one_line(&rule)) {
        return Err(from_key("rules.propose.in_force", &[("path", &there)]));
    }
    // Words that the human turned down, or that still wait for them, come into force at no level by another way.
    if let Some(there) = proposed_above(&p, p.space(), &rule)? {
        print(args, &there);
        return Ok(());
    }
    let done = intent_rules::set(&p, &rule, &why)?;
    let of = &done.rule;
    let v = json!({
        "id": of.id, "entry": of.entry, "file": of.file, "level": "intent", "known": done.known,
    });
    let places = [
        ("id", of.id.as_str()),
        ("entry", &of.entry),
        ("file", &of.file),
    ];
    let key = match done.known {
        true => "rules.propose.said.intent_known",
        false => "rules.propose.said.intent",
    };
    out(args, &v, || t(key, &places));
    Ok(())
}
