//! `bf check security clean|open|aside|fixed`: records that somebody looked the product over for security, on the content of now. It
//! writes one line and decides nothing.

use super::{out, Args};
use crate::around::setters::{Act, Asker};
use crate::context::caller::who::{human_typed_in, under_another};
use crate::events::{Item, REMOTE_CHECK};
use crate::facts::security::{self, New, Who};
use crate::flowcmd::decision::{self, NewDecision};
use crate::lock::guards;
use crate::refusal::{from_key, R};
use crate::standing::own;
use crate::statecache::Cx;
use crate::strings::{clean, t};
use crate::verify::content::{self, Place};
use serde_json::{json, Value};

/// The longest line on what was looked at, in characters: it stands at the top of a page.
const MAX_SAW: usize = 500;

/// What the caller of the command is, as the guard named it.
fn recorder(asker: &Asker, cx: &mut Cx) -> Who {
    if asker.may_be_an_agent() {
        return Who::Agent;
    }
    let Some(who) = asker.told().cloned() else {
        return match crate::reader::is_reader(cx.project()) {
            true => Who::Reader,
            false => Who::Unknown,
        };
    };
    match (who.agent.is_empty(), under_another(cx, &who)) {
        (false, _) => Who::Agent,
        (true, true) => Who::Session,
        (true, false) => Who::Main,
    }
}

/// The repositories that the pass saw: those named with `--repo`, else all of them.
fn places(args: &Args, cx: &Cx) -> R<Vec<Place>> {
    let p = cx.project();
    let named = args.multi.get("repo").cloned().unwrap_or_default();
    for name in &named {
        p.repo(name)?;
    }
    let all = content::places_of(p, &super::verify::dirs(args))?;
    let is_seen = |place: &Place| named.is_empty() || named.contains(&place.repo);
    Ok(all.into_iter().filter(is_seen).collect())
}

/// What the main session decides about a finding.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Settles {
    Aside,
    Fixed,
}

/// The words of the human that a decision rests on, when it names some.
fn word_of(args: &Args, cx: &mut Cx, asker: &Asker, id: &str) -> R<Option<Value>> {
    if args.flag("quote").is_none() && !args.has("quote") {
        return Ok(None);
    }
    let quote = args.flag("quote").unwrap_or("");
    let (p, log) = (cx.project().clone(), cx.log_lines()?);
    let open = security::findings(&p, &log);
    let finding = open.iter().find(|pass| pass.id == id);
    // An id that is not open is told after the words.
    let ids = [id];
    let act = finding.map_or(Act::Set(&ids), Act::Aside);
    let word = asker.may_set(cx, Some(quote), &act)?.word;
    Ok(word.map(|w| json!({"quote": w.quote, "message": w.message})))
}

/// `bf check security aside|fixed ID --why ".."`: the main session leaves an open finding for later, or says that an open one
/// or one that was set aside is fixed. It is a decision like any other of the lead, with the finding in a field of its own.
fn settle(args: &Args, cx: &mut Cx, asker: &Asker, by: Who, how: Settles) -> R<()> {
    let (p, by_id) = (cx.project().clone(), asker.by());
    let word = if how == Settles::Aside {
        "aside"
    } else {
        "fixed"
    };
    if crate::reader::is_reader(&p) {
        let act = ["check", "security", word].join(" ");
        return Err(crate::reader::sealed_no(&p, &act));
    }
    let given = args.pos.get(3).map(String::as_str).unwrap_or("");
    // The words are looked at first: whoever the caller is, words that nobody typed are the first thing to say.
    let quoted = match how {
        Settles::Aside => word_of(args, cx, asker, given)?,
        // Dropping it without a word would let the caller believe that the human's words are kept.
        Settles::Fixed if args.flag("quote").is_some() || args.has("quote") => {
            return Err(from_key("security.no.quote", &[]));
        }
        Settles::Fixed => None,
    };
    // The human's own words in a session under another set a finding aside there. Its own judgement does not.
    let on_word = by == Who::Session
        && quoted.is_some()
        && asker
            .told()
            .cloned()
            .is_some_and(|who| human_typed_in(cx, &who));
    match (by, how) {
        (Who::Session, Settles::Aside) if !on_word => {
            return Err(from_key("security.no.aside_below", &[]));
        }
        (Who::Session, Settles::Fixed) | (Who::Agent, _) => {
            return Err(from_key("security.no.below", &[("word", word)]));
        }
        _ => {}
    }
    let log = cx.log_lines()?;
    let open = security::findings(&p, &log).into_iter();
    let mut found: Vec<(String, String)> = open.map(|pass| (pass.id, pass.saw)).collect();
    if how == Settles::Fixed {
        found.extend(security::set_aside(&p, &log));
    }
    let Some((_, saw)) = found.iter().find(|(id, _)| id == given) else {
        let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
        let ids = match ids.is_empty() {
            true => t("security.no.finding.none", &[]),
            false => ids.join(", "),
        };
        let key = match how {
            Settles::Aside => "security.no.finding",
            Settles::Fixed => "security.no.finding_fixed",
        };
        return Err(from_key(key, &[("given", given), ("ids", &ids)]));
    };
    let why = clean(args.flag("why").unwrap_or(""));
    if why.trim().is_empty() {
        return Err(from_key("security.no.why", &[("word", word)]));
    }
    let mut field = json!({"finding": given, "by_role": by.word(), "by": by_id});
    if let Some(quoted) = quoted {
        field["word"] = quoted;
    }
    let decision = NewDecision {
        what: t(
            &["security", word, "what"].join("."),
            &[("id", given), ("saw", saw), ("who", &by.words())],
        ),
        why: why.trim().to_string(),
        who: by_id,
        ..NewDecision::default()
    };
    let id = match how {
        Settles::Aside => decision::add_aside(cx, decision, field)?,
        Settles::Fixed => decision::add_fixed(cx, decision, field)?,
    };
    out(args, &json!({"id": given, "decision": id}), || {
        let of = [("id", given), ("decision", id.as_str())];
        t(&["security", word, "done"].join("."), &of)
    });
    Ok(())
}

pub(super) fn cmd_security(args: &Args, cx: &mut Cx) -> R<()> {
    // Who asks is taken first: a pass that a refused command leaves behind would name its caller to the next one.
    let asker = Asker::of(cx.project(), args);
    let by = recorder(&asker, cx);
    let result = args.pos.get(2).map(String::as_str).unwrap_or("");
    let is_open = match result {
        "clean" => false,
        "open" => true,
        "aside" => return settle(args, cx, &asker, by, Settles::Aside),
        "fixed" => return settle(args, cx, &asker, by, Settles::Fixed),
        given => return Err(from_key("security.no.result", &[("given", given)])),
    };
    let saw = clean(args.flag("saw").unwrap_or(""));
    let saw = saw.trim();
    if saw.is_empty() || saw.chars().count() > MAX_SAW {
        let max = MAX_SAW.to_string();
        return Err(from_key("security.no.saw", &[("max", &max)]));
    }
    let did = match args.flag("did") {
        None if !args.has("did") => by,
        given => {
            let given = given.unwrap_or("");
            Who::named(given).ok_or_else(|| from_key("security.no.did", &[("given", given)]))?
        }
    };
    let places = places(args, cx)?;
    let now = content::folder_content(&places)?;
    let is_loose = |place: &&Place| {
        let is_it = |r: &&crate::flow::decide::RepoContent| r.repo == place.repo;
        now.repos.iter().find(is_it).is_none_or(|r| {
            let files = content::tree_files_hash(&place.dir, &r.commit, place.whole);
            // What cannot be read is no proof that the pass saw the commit.
            !files.is_ok_and(|files| files == r.files_hash)
        })
    };
    let loose: Vec<String> = match now.clean {
        true => Vec::new(),
        false => {
            let loose = places.iter().filter(is_loose);
            loose.map(|place| place.repo.clone()).collect()
        }
    };
    let line = security::line(&New {
        is_open,
        did,
        by,
        by_id: &asker.by(),
        saw,
        content: &now,
        loose: &loose,
    });
    let p = cx.project().clone();
    let is_reader = crate::reader::is_reader(&p);
    if is_reader {
        let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
        own::write(&p, &own::identity(session), REMOTE_CHECK, line.clone())?;
    } else {
        let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
        log.append(vec![Item::new(REMOTE_CHECK, line.clone())])?;
    }
    out(args, &line, || {
        let at = now.repos.iter().map(|r| {
            let commit = crate::facts::trunk::short(&r.commit);
            t(
                "security.recorded.at",
                &[("repo", &r.repo), ("commit", commit)],
            )
        });
        let at: Vec<String> = at.collect();
        let key = ["security.recorded", result].join(".");
        let id = security::id_of(&line);
        let mut said = vec![t(&key, &[("content", &at.join(", ")), ("id", &id)])];
        if !loose.is_empty() {
            let repos = loose.join(", ");
            said.push(t("security.recorded.loose", &[("repos", &repos)]));
        }
        if is_reader {
            said.push(t("security.recorded.unsealed", &[]));
        }
        said.join(" ")
    });
    Ok(())
}
