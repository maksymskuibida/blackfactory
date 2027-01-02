//! The judge on rule changes: whether the human's words ask for exactly this change. It is the judge of an edited
//! promise with another question, through the same pass of the guard, the same role file and a one-use token. The
//! token itself is written nowhere: the line of the ask holds its hash.

use super::layer;
use super::list::{newly_named, settings_changed};
use super::plain_answer::{plain_yes, reading, About, Reading};
use super::propose::{other_form, own_proposals, put_in, state, Change};
use super::quick::{self, Ask, Message, Pair, Quick};
use super::rule::{is_archived, made_in, step_of, text_now, Step};
use super::seen::Seen;
use super::stands::has_piece;
use super::turn::watch_of;
use super::watch::{is_raw, shown, Watch};
use super::{accepted_line, sha_of};
use crate::context::caller::asked::{asker_of, judge_of, not_judge, who, Called};
use crate::context::caller::origin::{self, Recorded, Transcripts};
use crate::context::record::append_many_at;
use crate::decisions::names::Known;
use crate::events::{
    load_whole, Place, RULEFILE_ACCEPTED, RULEFILE_ASKED, RULEFILE_JUDGED, RULEFILE_PROPOSED,
    TOKEN_HASH,
};
use crate::facts::reasons::{give_refusal, reason_of, with_new_ask};
use crate::flow::decide::Reason;
use crate::flowcmd::renamed::Renamed;
use crate::flowcmd::token;
use crate::log::kinds::flow::{GATE_OPENED, LIST_SHOWN};
use crate::refusal::{from_key, Fail, R};
use crate::remote::own::space_of_rules;
use crate::state::own_words;
use crate::state::rulefiles::in_force::knew;
use crate::state::rulefiles::is_proposal;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::{raw, t};
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One file the judge is to look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub proposal: Option<String>,
    pub was: Option<String>,
    pub now: Option<String>,
}

impl Item {
    fn change(&self) -> Change {
        Change {
            path: self.path.clone(),
            old: self.was.clone(),
            new: self.now.clone(),
            back: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub token: String,
    /// A word that no text can know. It stands in every mark, so that a text cannot end its own part.
    pub mark: String,
    pub items: Vec<Item>,
    /// The human's whole message with the quote marked in it.
    pub message: String,
    /// The files with an older ask that waited for its verdict. This ask ended it.
    pub ended: Vec<String>,
}

/// A message of the human as a log holds it.
#[derive(Clone)]
struct Said {
    message: Message,
    text: String,
    /// The question of a picked answer. The judge reads it with the answer, but it is not the human's words.
    question: String,
    session: String,
    /// The line itself.
    line: Value,
}

fn messages(log: &str, events: &[Value]) -> Vec<Said> {
    let of = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
    events
        .iter()
        .filter(|e| e["kind"] == "human.turn" && e[crate::events::UNSEALED] != true)
        .map(|e| Said {
            message: Message {
                log: log.to_string(),
                seq: e["seq"].as_u64().unwrap_or(0),
                at: quick::said_at(e),
            },
            text: crate::words::done::words_of(e).0,
            question: crate::gates::question_of(e),
            session: of(e, "session"),
            line: e.clone(),
        })
        .collect()
}

/// All messages of the workspace log and of the intent.
fn all_messages(cx: &mut Cx, workspace: &[Value]) -> R<Vec<Said>> {
    let p = cx.project().clone();
    let mut all = messages(&Place::Workspace.show(&p), workspace);
    if p.layout.has_intent() {
        all.extend(messages(&Place::Intent.show(&p), &cx.log_lines()?));
    }
    Ok(all)
}

/// The newest message of this session's human that holds the quote. Text that a program, a hook or another session
/// wrote is none. The message is not used up, so it may have decided something else before.
/// It comes with all messages of both logs, whose lines say what each of them knew.
fn find_quote(
    cx: &mut Cx,
    workspace: &[Value],
    session: &str,
    quote: &str,
) -> R<(Said, Vec<Said>)> {
    let p = cx.project().clone();
    let q = quote.trim();
    if q.is_empty() {
        return Err(from_key("rulefiles.ask.no_words", &[]));
    }
    let all = all_messages(cx, workspace)?;
    let holds = |m: &&Said| {
        let has = m.text.contains(q) && m.session == session;
        has && !crate::gates::recorded_text_is_host(&m.text)
    };
    let asked: Vec<&Said> = all.iter().filter(holds).collect();
    let transcripts =
        Transcripts::of(&p).expecting(asked.iter().map(|m| Recorded::of_line(&m.line)));
    let mut why = None;
    let mut fits: Vec<&Said> = Vec::new();
    for m in asked {
        let untyped = transcripts.why_untyped(Recorded::of_line(&m.line));
        match untyped.or(origin::press_of(&m.line)) {
            None => fits.push(m),
            found => why = why.max(found),
        }
    }
    let newest = fits.into_iter().reduce(|a, b| {
        if before(&a.message, &b.message, &all) {
            b
        } else {
            a
        }
    });
    let said = newest.cloned();
    let said = said.ok_or_else(|| match why {
        Some(why) => why.refusal(),
        None => from_key("rulefiles.ask.no_quote", &[]),
    })?;
    Ok((said, all))
}

/// Refuse a change that the human turned down in the words themselves or later. Later are a word that closed the proposal, and a message
/// or a picked answer that names it and is no plain yes: nobody can show the judge what came after the ask.
fn refuse_turned_down(
    p: &Project,
    q: &Quick,
    said: &Message,
    changes: &[(Change, Option<String>)],
    all: &[Said],
) -> R<()> {
    let proposed = super::list::proposed(p);
    let mut named: Vec<String> = Vec::new();
    for (change, id) in changes {
        // An ask about a file can bring a proposed rule in any words, and no comparing of texts finds them all. So there every
        // proposal for the file counts, and every one that the quoted message names. An ask with the id counts its own only, unless the message names
        // others and not this one: then it is one of those in other words.
        let quoted = all.iter().find(|m| m.message == *said);
        let also = |path: &str, other: &str| {
            let names = |id: &str| {
                let holds = |text: &String| reading(text, id, About::Brings).is_some();
                quoted.is_some_and(|m| holds(&m.text) || holds(&m.question))
            };
            match id {
                None => path == change.path || names(other),
                Some(own) => names(other) && !names(own),
            }
        };
        let mut ids = ids_of(p, q, change, &also);
        // "Keep RP-1. I do not want RP-2." asks for the file with RP-1 in it, once that is all that was written.
        let mixed = quoted.filter(|m| id.is_none() && holds_the_wanted(p, q, change, &m.text));
        if let Some(m) = mixed {
            let brought = ids_of(p, q, change, &|_, _| false);
            let declined = |id: &String| {
                let about = proposed.get(id).copied().unwrap_or(About::Brings);
                reading(&m.text, id, about) == Some(Reading::Declines)
            };
            ids.retain(|id| brought.contains(id) || !declined(id));
        }
        let mut closed = ids.iter().filter_map(|id| q.closed.get(id));
        if closed.any(|last| before(said, last, all)) {
            return Err(from_key("rulefiles.ask.closed", &[("path", &change.path)]));
        }
        named.extend(ids);
        named.extend(id.clone());
    }
    for id in &named {
        let about = proposed.get(id).copied().unwrap_or(About::Brings);
        let mut own = all.iter().filter(|m| m.message == *said);
        let no_itself = own.any(|m| reading(&m.text, id, about) == Some(Reading::Declines));
        let names = |text: &str| reading(text, id, about).is_some();
        let agrees = |m: &Said| plain_yes(&m.text, id, about);
        if no_itself || newer_against(said, all, &names, &agrees).is_some() {
            let mut no = from_key(
                "rulefiles.ask.turned_down",
                &[("id", id), ("entry", &own_words::entry(id))],
            );
            let of_file = changes.iter().any(|(_, asked)| asked.is_none());
            if let (Fail::Refused(r), true) = (&mut no, of_file) {
                r.do_this
                    .push(t("rulefiles.ask.turned_down.mixed", &[("id", id)]));
            }
            return Err(no);
        }
    }
    Ok(())
}

/// Whether the change is what the message asks for of the proposals for this file, and nothing else: each rule that it wants, made
/// one after the other in the text from before. Only then is it sure that no rule is in it that the message turns down in other
/// words. Lines count in any order. Blank ones do not, nor the heading that the engine puts over added rules.
fn holds_the_wanted(p: &Project, q: &Quick, change: &Change, message: &str) -> bool {
    let proposed = super::list::proposed(p);
    let sealed = q.proposals.iter().map(|x| (&x.id, &x.path, &x.step));
    let own = own_proposals(p);
    let all = sealed.chain(own.iter().map(|x| (&x.id, &x.path, &x.step)));
    let wanted = all.filter(|(id, path, _)| {
        let about = proposed.get(*id).copied().unwrap_or(About::Brings);
        **path == change.path && reading(message, id, about) == Some(Reading::Wants)
    });
    let mut text = change.old.clone();
    let mut any = false;
    for (_, _, step) in wanted {
        if !step.is_one() {
            return false;
        }
        let Ok(made) = made_in(step, text.as_deref()) else {
            return false;
        };
        (text, any) = (Some(made), true);
    }
    let own = t("rules.heading", &[]);
    let counts = |l: &String| !l.is_empty() && l.trim_start_matches('#').trim() != own;
    let lines = |text: &Option<String>| {
        let text = text.as_deref().unwrap_or("");
        let all = text.lines().map(|l| l.trim().to_string());
        let mut all: Vec<String> = all.filter(counts).collect();
        all.sort();
        all
    };
    any && lines(&text) == lines(&change.new)
}

/// The mark of a pair of an ask whose change was on the list as one made by hand.
const BY_HAND: &str = "by_hand";

/// Refuse a change by hand that newer words on its file speak against, with the check of `bf word --keep`. It is for a change
/// that was on the list by the time the judge was asked: another session can put an edit of this turn there later, and no
/// Keep was asked for then. It answers the same after the human took the change out of the file.
fn refuse_newer_on_file(cx: &mut Cx, said: &Message, change: &Change, all: &[Said]) -> R<()> {
    let naming = Naming::with(cx.project(), Some(change));
    let here = Here::of(cx)?;
    naming.refuse_newer(said, all, &super::list::outside_id(change), &here)
}

/// The changes by hand that stand in their files now, and where the lines of the intent showed each.
struct Here {
    standing: BTreeSet<String>,
    seen: Seen,
    log: String,
}

impl Here {
    fn of(cx: &mut Cx) -> R<Here> {
        let p = cx.project().clone();
        let lines = match p.layout.has_intent() {
            true => cx.log_lines()?,
            false => Vec::new(),
        };
        Ok(Here {
            standing: super::list::standing(&p),
            seen: Seen::of(&lines),
            log: Place::Intent.show(&p),
        })
    }

    /// Whether the change stands in its file, and the human had seen it when they typed this message.
    fn was_known(&self, m: &Said, id: &str) -> bool {
        self.standing.contains(id)
            && m.question.is_empty()
            && m.message.log == self.log
            && self.seen.before(id, m.message.seq, &[])
    }
}

/// The newest message of the human after `from` that names a thing, when one of those stands against what was said before: it
/// names the thing and does not agree, or it is a bare answer to a question about it.
fn newer_against<'a>(
    from: &Message,
    all: &'a [Said],
    names: &dyn Fn(&str) -> bool,
    agrees: &dyn Fn(&Said) -> bool,
) -> Option<&'a Said> {
    let about = |m: &&Said| {
        !crate::gates::recorded_text_is_host(&m.text)
            && (names(&m.text) || names(&m.question))
            && before(from, &m.message, all)
    };
    let newer: Vec<&Said> = all.iter().filter(about).collect();
    let is_against = |m: &&Said| !names(&m.text) || !agrees(m);
    if !newer.iter().any(is_against) {
        return None;
    }
    let later = |a: &'a Said, b: &'a Said| match before(&a.message, &b.message, all) {
        true => b,
        false => a,
    };
    newer.into_iter().reduce(later)
}

/// Which texts name an entry about a rule file: by its id, and a file that was changed by hand by its name too.
struct Naming {
    files: super::list::FileNames,
    proposed: BTreeMap<String, About>,
}

impl Naming {
    fn of(p: &Project) -> Naming {
        Naming::with(p, None)
    }

    fn with(p: &Project, change: Option<&Change>) -> Naming {
        Naming {
            files: super::list::FileNames::with(p, change),
            proposed: super::list::proposed(p),
        }
    }

    fn is_rule(&self, id: &str) -> bool {
        self.proposed.contains_key(id) || super::list::is_outside(id)
    }

    fn read(&self, text: &str, id: &str) -> Option<Reading> {
        let about = self.proposed.get(id).copied();
        reading(text, id, about.unwrap_or(About::Brings))
    }

    fn names(&self, text: &str, id: &str) -> bool {
        let by_file = !self.proposed.contains_key(id) && !self.files.held(text, id).is_empty();
        by_file || self.read(text, id).is_some()
    }

    /// Refuse words on this entry when a newer message names it and says something else. "Keep CLAUDE.md." says the same
    /// as a yes to the change while that stands in the file.
    fn refuse_newer(&self, said: &Message, all: &[Said], id: &str, here: &Here) -> R<()> {
        let agrees = |m: &Said| match self.proposed.get(id) {
            None => {
                self.files.keep_edit(&m.text, id)
                    || (here.was_known(m, id) && self.files.keep_file(&m.text, id))
            }
            Some(About::Overtaken) => true,
            Some(_) => self.read(&m.text, id) == Some(Reading::Declines),
        };
        let names = |text: &str| self.names(text, id);
        let Some(newer) = newer_against(said, all, &names, &agrees) else {
            return Ok(());
        };
        let words = match newer.question.is_empty() {
            true => newer.text.trim().to_string(),
            false => t(
                "rules.answer.picked",
                &[("question", &newer.question), ("text", &newer.text)],
            ),
        };
        Err(from_key(
            "rules.answer.newer",
            &[
                ("id", id),
                ("entry", &own_words::entry(id)),
                ("message", &words),
            ],
        ))
    }
}

/// Every message of the human that the two logs hold, but for `said` itself, which its own checks read.
fn others(cx: &mut Cx, said: &Message) -> R<Vec<Said>> {
    let p = cx.project().clone();
    let mut all = all_messages(cx, &load_whole(&p, Place::Workspace)?.events)?;
    all.retain(|m| m.message != *said);
    Ok(all)
}

/// Refuse to settle a proposed rule, or a rule file changed by hand, on the message `said` when a newer one names it and says
/// something else. It is the check of [`ask`], so older words count the same way in both.
pub fn refuse_older(cx: &mut Cx, said: &Message, ids: &[String]) -> R<()> {
    let naming = Naming::of(cx.project());
    let ids: Vec<&String> = ids.iter().filter(|id| naming.is_rule(id)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let all = others(cx, said)?;
    let here = Here::of(cx)?;
    ids.into_iter()
        .try_for_each(|id| naming.refuse_newer(said, &all, id, &here))
}

/// The rules, of these with the line that showed each, that any message of the human since then names. The list as seen
/// closes none of them, whatever the message says. The name of a file counts only in a message newer than `said`: people
/// speak of `CLAUDE.md` for other reasons too, and what they say of the list later is newer than that.
pub fn named_since(
    cx: &mut Cx,
    said: &Message,
    shown: &[(String, Message)],
) -> R<BTreeSet<String>> {
    let naming = Naming::of(cx.project());
    let mut shown: Vec<&(String, Message)> = shown.iter().collect();
    shown.retain(|(id, _)| naming.is_rule(id));
    if shown.is_empty() {
        return Ok(BTreeSet::new());
    }
    let all = others(cx, said)?;
    let is_named = |(id, from): &&&(String, Message)| {
        let by_id = |text: &str| naming.read(text, id).is_some();
        let by_file = |text: &str| naming.names(text, id);
        newer_against(from, &all, &by_id, &|_| false).is_some()
            || newer_against(said, &all, &by_file, &|_| false).is_some()
    };
    let named = shown.iter().filter(is_named);
    Ok(named.map(|(id, _)| id.clone()).collect())
}

/// Whether `a` was said before `b`. In one log the numbers say it, whatever the clock did. Two messages of which a sync
/// put one before the other did not know each other, so there, and between two logs, the time decides.
fn before(a: &Message, b: &Message, all: &[Said]) -> bool {
    if a.log != b.log {
        return a.at < b.at;
    }
    let (first, last) = if a.seq < b.seq { (a, b) } else { (b, a) };
    let moved = all
        .iter()
        .find(|m| m.message.log == last.log && m.message.seq == last.seq)
        .is_some_and(|m| !knew(&m.line, first.seq));
    match moved && a.at != b.at {
        true => a.at < b.at,
        false => a.seq < b.seq,
    }
}

/// Refuse words when a proposal that they or the command name had its id from another one before a sync, until this
/// session showed the list again.
fn refuse_renamed(cx: &mut Cx, workspace: &[Value], said: &Said, items: &[Item]) -> R<()> {
    let p = cx.project().clone();
    let own = match p.layout.has_intent() {
        true => cx.log_lines()?,
        false => Vec::new(),
    };
    let all = Renamed {
        own: &own,
        workspace,
    };
    let in_workspace = said.message.log == Place::Workspace.show(&p);
    let asked: Vec<&String> = items.iter().filter_map(|i| i.proposal.as_ref()).collect();
    let known = Known::new(all.ids());
    let mut ids = all.ids().into_iter().filter(|id| is_proposal(id));
    let unsure = ids.find(|id| {
        let named = known.holds(&said.text, std::slice::from_ref(id));
        (asked.contains(&id) || named) && all.unsure(id, &said.line, in_workspace)
    });
    match unsure {
        Some(id) => Err(from_key(
            "rulefiles.ask.renamed",
            &[("id", &id), ("entry", &own_words::entry(&id))],
        )),
        None => Ok(()),
    }
}

/// The proposal of this id, open or closed: its path, and the text it is to bring now.
fn proposal(
    p: &Project,
    q: &Quick,
    events: &[Value],
    id: &str,
) -> Option<(String, Option<String>)> {
    let of = |v: &Value, k: &str| v[k].as_str().map(str::to_string);
    let sealed = events
        .iter()
        .find(|e| e["kind"] == RULEFILE_PROPOSED && e["id"] == id);
    if let Some(e) = sealed {
        let path = of(e, "path")?;
        let new = text_now(q, &path, &step_of(e), of(e, "new"));
        return Some((path, new));
    }
    own_proposals(p).into_iter().find(|w| w.id == id).map(|w| {
        let new = text_now(q, &w.path, &w.step, w.new);
        (w.path, new)
    })
}

/// The ids under which the human knows this change: the proposals, sealed or not, that bring this text or whose step is made in it
/// beside others, and the change as it stood in the file outside a turn. One rule is the same text whatever else the file
/// holds by now. `also` says of the path and the id of any other proposal whether it counts too.
fn ids_of(p: &Project, q: &Quick, c: &Change, also: &dyn Fn(&str, &str) -> bool) -> Vec<String> {
    let new = c.new_sha();
    // Without the lines on the layer: the same rule has another one where the old run is not known.
    let plain = |text: Option<&str>| text.map(layer::without);
    let mine = plain(c.new.as_deref());
    let (was, now) = (
        c.old.as_deref().unwrap_or(""),
        c.new.as_deref().unwrap_or(""),
    );
    let comes = |rule: &Option<String>| {
        let rule = rule.as_deref();
        rule.is_none_or(|rule| has_piece(now, rule) && !has_piece(was, rule))
    };
    let goes = |rule: &Option<String>| {
        let rule = rule.as_deref();
        rule.is_none_or(|rule| has_piece(was, rule) && !has_piece(now, rule))
    };
    let brings = |step: &Step| {
        let whole = || plain(text_now(q, &c.path, step, None).as_deref()) == mine;
        step.is_one() && ((comes(&step.rule) && goes(&step.replaces)) || whole())
    };
    let sealed = q
        .proposals
        .iter()
        .filter(|x| {
            also(&x.path, &x.id) || (x.path == c.path && x.new_sha == new) || brings(&x.step)
        })
        .map(|x| x.id.clone());
    let own = own_proposals(p)
        .into_iter()
        .filter(|x| {
            let same = x.path == c.path && sha_of(x.new.as_deref()) == new;
            also(&x.path, &x.id) || same || brings(&x.step)
        })
        .map(|x| x.id);
    sealed
        .chain(own)
        .chain(std::iter::once(super::list::outside_id(c)))
        .collect()
}

/// The path of a rule file as the lines name it, from what the command was given: from the top of the repository, from
/// the project's folder, or as a whole path.
fn named(w: &Watch, path: &str) -> R<String> {
    let given = path.trim().trim_start_matches("./");
    let below = std::path::Path::new(given)
        .strip_prefix(&w.top)
        .map(|x| x.to_string_lossy().to_string());
    let path = below.unwrap_or_else(|_| given.to_string());
    [path.clone(), format!("{}{path}", w.prefix)]
        .into_iter()
        .find(|x| w.is_rule(x))
        .ok_or_else(|| from_key("rulefiles.ask.no_rule", &[("path", given)]))
}

/// The files of these items with an ask that has no verdict yet.
fn waiting_for(q: &Quick, items: &[Item]) -> Vec<String> {
    let open = q.asks.iter().filter(|a| a.open).flat_map(|a| &a.pairs);
    let open: BTreeSet<&str> = open.map(|x| x.path.as_str()).collect();
    let paths = items.iter().map(|i| &i.path);
    paths
        .filter(|p| open.contains(p.as_str()))
        .cloned()
        .collect()
}

/// Whether a list or the page of a gate showed the entry of this id, by the lines of the intent.
fn was_shown(lines: &[Value], id: &str) -> bool {
    let mut shown = lines.iter().flat_map(|l| match l["kind"].as_str() {
        Some(LIST_SHOWN) => l["unsealed"].as_array().into_iter().flatten(),
        Some(GATE_OPENED) => l["shown"].as_array().into_iter().flatten(),
        _ => None.into_iter().flatten(),
    });
    shown.any(|x| x == id)
}

/// The paths of these files whose change stands on the list as made by hand, as it is asked about. A proposal can bring the
/// very text of such a change. Then it is one when the words name the change by its id or its file, or answer a question
/// that does, and also after the human took the change out of the file again.
fn by_hand_on_list(
    cx: &mut Cx,
    w: &Watch,
    q: &Quick,
    items: &[Item],
    said: &Said,
) -> R<BTreeSet<String>> {
    let p = cx.project().clone();
    let on_list = super::turn::outside(&p, w, q);
    let mut out = BTreeSet::new();
    for i in items {
        let change = i.change();
        let same = |c: &Change| (&c.path, &c.old, &c.new) == (&i.path, &i.was, &i.now);
        let stands = on_list.iter().any(same);
        let is_one = match i.proposal {
            None => stands,
            Some(_) => {
                let id = super::list::outside_id(&change);
                let naming = Naming::with(&p, Some(&change));
                (naming.names(&said.text, &id) || naming.names(&said.question, &id))
                    && (stands || (p.layout.has_intent() && was_shown(&cx.log_lines()?, &id)))
            }
        };
        if is_one {
            out.insert(i.path.clone());
        }
    }
    Ok(out)
}

/// The whole message for the judge, with the quoted words marked and the question that a picked answer answers.
fn marked_message(said: &Said, quote: &str, mark: &str) -> String {
    let marked = format!(">>>{mark} {quote} {mark}<<<");
    // The same words may stand in the message more than once, and nobody knows which of them were meant.
    let marked = said.text.replace(quote, &marked);
    match said.question.is_empty() {
        true => marked,
        false => raw("rulefiles.ask.answer")
            .unwrap_or("")
            .replace("{question}", &said.question)
            .replace("{text}", &marked),
    }
}

/// `bf verdict ask --rule <path> --proposal <id> --quote <words>`: record who asked about which texts on which words,
/// and give the judge's token. A refusal says what becomes of a text that was written into a rule file for it.
pub fn ask(
    cx: &mut Cx,
    caller: &Called,
    rules: &[String],
    proposals: &[String],
    quote: &str,
) -> R<Asked> {
    let mut asked = ask_judge(cx, caller, rules, proposals, quote);
    if let Err(Fail::Refused(r)) = &mut asked {
        let p = cx.project().clone();
        r.do_this.extend(what_stands(&p, rules));
    }
    asked
}

/// What becomes of the text in those of these files that hold another one than the accepted. A change that was there before the turn
/// is no text of the session: it stays, and nobody may take it out for this ask.
fn what_stands(p: &Project, rules: &[String]) -> Vec<String> {
    let q = quick::fresh(p).ok();
    let Some((q, w)) = q.and_then(|q| Some((q.clone(), watch_of(p, &q)?))) else {
        return Vec::new();
    };
    let by_hand = super::turn::outside(p, &w, &q);
    let paths = rules.iter().filter_map(|path| named(&w, path).ok());
    let differs = paths.filter(|path| state(&w, &q, path) != q.accepted(path));
    differs
        .map(|path| match by_hand.iter().find(|c| c.path == path) {
            Some(c) => t(
                "rulefiles.ask.by_hand",
                &[("path", &path), ("id", &super::list::outside_id(c))],
            ),
            None => t("rulefiles.ask.written", &[("path", &path)]),
        })
        .collect()
}

fn ask_judge(
    cx: &mut Cx,
    caller: &Called,
    rules: &[String],
    proposals: &[String],
    quote: &str,
) -> R<Asked> {
    let asker = asker_of(caller)?;
    let p = cx.project().clone();
    let q = super::propose::settle(&p)?;
    let Some(w) = watch_of(&p, &q) else {
        return Err(from_key("rulefiles.ask.no_watch", &[]));
    };
    let events = load_whole(&p, Place::Workspace)?.events;
    let mut items: Vec<Item> = Vec::new();
    for path in rules {
        let path = named(&w, path)?;
        let now = state(&w, &q, &path);
        items.push(Item {
            was: q.accepted(&path),
            path,
            proposal: None,
            now,
        });
    }
    for id in proposals {
        let Some((path, now)) = proposal(&p, &q, &events, id) else {
            return Err(from_key("rulefiles.ask.no_proposal", &[("id", id)]));
        };
        if !w.is_rule(&path) {
            return Err(from_key("rulefiles.ask.no_rule", &[("path", &path)]));
        }
        items.push(Item {
            was: q.accepted(&path),
            path,
            proposal: Some(id.clone()),
            now,
        });
    }
    let factory = format!("{}factory", w.prefix);
    for (i, item) in items.iter().enumerate() {
        if is_archived(&q, &item.path) {
            return Err(from_key("rulefiles.ask.archived", &[("path", &item.path)]));
        }
        if let Some(space) = space_of_rules(&factory, &item.path).filter(|_| item.now.is_some()) {
            if !cx.registry()?.spaces.contains_key(space) {
                let of = [("path", item.path.as_str()), ("space", space)];
                return Err(from_key("rulefiles.ask.no_space", &of));
            }
        }
        if is_raw(item.was.as_deref()) || is_raw(item.now.as_deref()) {
            return Err(from_key("rulefiles.ask.unwatched", &[("path", &item.path)]));
        }
        let change = item.change();
        if other_form(&w, &change) {
            return Err(from_key("rulefiles.ask.link", &[("path", &item.path)]));
        }
        if item.was == item.now {
            let id = item.proposal.as_deref();
            let key = match id {
                Some(_) => "rulefiles.ask.nothing_left",
                None => "rulefiles.ask.same",
            };
            let entry = own_words::entry(id.unwrap_or(""));
            let places = [("path", item.path.as_str()), ("entry", &entry)];
            return Err(from_key(key, &places));
        }
        if items[..i].iter().any(|x| x.path == item.path) {
            return Err(from_key("rulefiles.ask.twice", &[("path", &item.path)]));
        }
    }
    let (said, all) = find_quote(cx, &events, &asker.session, quote)?;
    refuse_renamed(cx, &events, &said, &items)?;
    let by_hand = by_hand_on_list(cx, &w, &q, &items, &said)?;
    for item in &items {
        let rests = q.files.get(&item.path).and_then(|h| h.rests_on.as_ref());
        if rests.is_some_and(|last| before(&said.message, last, &all)) {
            return Err(from_key("rulefiles.ask.old_words", &[("path", &item.path)]));
        }
        let (old, new) = (sha_of(item.was.as_deref()), sha_of(item.now.as_deref()));
        let change = item.change();
        // The human answered this very text already. Older words do not turn that answer around.
        let change = [(change, item.proposal.clone())];
        refuse_turned_down(&p, &q, &said.message, &change, &all)?;
        if by_hand.contains(&item.path) {
            refuse_newer_on_file(cx, &said.message, &change[0].0, &all)?;
        }
        let judged = q.not_asked.iter().rev().find(|n| {
            n.path == item.path && n.old_sha == old && n.new_sha == new && n.message == said.message
        });
        if let Some(n) = judged {
            return Err(from_key(
                "rulefiles.ask.answered",
                &[("path", &item.path), ("why", &n.why)],
            ));
        }
    }
    let ended = waiting_for(&q, &items);
    let token = token::fresh()?;
    let pairs: Vec<Value> = items
        .iter()
        .map(|i| {
            let (old, new) = (sha_of(i.was.as_deref()), sha_of(i.now.as_deref()));
            let mut pair = pair_json(&i.path, &old, &new, i.proposal.as_deref());
            if by_hand.contains(&i.path) {
                pair[BY_HAND] = json!(true);
            }
            pair
        })
        .collect();
    let line = json!({
        "who": who(&asker.session, &asker.agent),
        "pairs": pairs,
        "quote": quote.trim(),
        TOKEN_HASH: token::hash(&token),
        "message_log": said.message.log,
        "message": said.message.seq,
        "message_at": said.message.at,
    });
    append_many_at(
        &p,
        Place::Workspace,
        vec![(RULEFILE_ASKED.to_string(), line)],
    )?;
    quick::fresh(&p)?;
    let mark = util::random_hex(4)?;
    let message = marked_message(&said, quote.trim(), &mark);
    Ok(Asked {
        token,
        mark,
        items,
        message,
        ended,
    })
}

fn pair_json(path: &str, old: &str, new: &str, proposal: Option<&str>) -> Value {
    let mut v = json!({"path": path, "old_sha256": old, "new_sha256": new});
    if let Some(id) = proposal {
        v["proposal"] = json!(id);
    }
    v
}

/// The text of a key with the mark, and with one place filled by a text as it is, line breaks included.
fn with_text(key: &str, mark: &str, text: &str) -> String {
    raw(key)
        .unwrap_or("")
        .replace("{mark}", mark)
        .replace("{text}", text)
}

/// What `bf verdict ask` prints: all that the judge gets.
pub fn ask_text(a: &Asked) -> String {
    let mut out = vec![t(
        "rulefiles.ask.head",
        &[("token", &a.token), ("mark", &a.mark)],
    )];
    for i in &a.items {
        out.push(match &i.proposal {
            Some(id) => t(
                "rulefiles.ask.item_proposal",
                &[("path", &i.path), ("id", id)],
            ),
            None => t("rulefiles.ask.item", &[("path", &i.path)]),
        });
        out.push(with_text(
            "rulefiles.ask.was",
            &a.mark,
            shown(i.was.as_deref()).trim_end(),
        ));
        out.push(with_text(
            "rulefiles.ask.now",
            &a.mark,
            shown(i.now.as_deref()).trim_end(),
        ));
    }
    out.push(with_text(
        "rulefiles.ask.message",
        &a.mark,
        a.message.trim_end(),
    ));
    out.push(t("rulefiles.ask.next", &[("token", &a.token)]));
    if !a.ended.is_empty() {
        let files = a.ended.join(", ");
        out.push(t("rulefiles.ask.ended", &[("files", &files)]));
    }
    out.join("\n")
}

/// The ask that a token was given out for, whether it is still open or not.
fn asked_of(q: &Quick, token: &str) -> Option<Ask> {
    let hash = token::hash(token);
    q.asks.iter().rev().find(|a| a.token_hash == hash).cloned()
}

/// Whether the token belongs to an ask about rule files.
pub fn is_mine(p: &Project, token: &str) -> bool {
    quick::fresh(p).is_ok_and(|q| asked_of(&q, token).is_some())
}

/// One answer of the judge, from a line `- <path> | asked | One sentence why.`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub path: String,
    pub asked: bool,
    pub why: String,
}

pub fn parse(text: &str) -> R<Vec<Answer>> {
    let mut out: Vec<Answer> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let bad = || from_key("rulefiles.give.bad_line", &[("line", line)]);
        let rest = line.strip_prefix("- ").ok_or_else(bad)?;
        let parts: Vec<&str> = rest.splitn(3, '|').map(str::trim).collect();
        let [path, answer, why] = parts.as_slice() else {
            return Err(bad());
        };
        let asked = match *answer {
            "asked" => true,
            "not asked" => false,
            _ => return Err(bad()),
        };
        if path.is_empty() || why.is_empty() || out.iter().any(|a| a.path == *path) {
            return Err(bad());
        }
        out.push(Answer {
            path: path.to_string(),
            asked,
            why: why.to_string(),
        });
    }
    Ok(out)
}

/// What the judge's answer did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    pub asked: Vec<String>,
    pub not_asked: Vec<String>,
    /// Accepted texts that could not be put into their file, because the file holds another one now.
    pub not_put_in: Vec<String>,
}

/// `bf verdict give` for an ask about rule files. A token is one try: a refused one is written down with its reason and
/// spends the token.
pub fn give(cx: &mut Cx, caller: &Called, token: &str, text: &str) -> R<Given> {
    let p = cx.project().clone();
    // From the look at the texts to the lines nothing else is accepted.
    let _lock = Place::Workspace.lock(&p)?;
    let q = quick::fresh(&p)?;
    let Some(ask) = asked_of(&q, token) else {
        return Err(give_refusal(&[Reason::NoToken]));
    };
    if !ask.open {
        return Err(from_key("rulefiles.give.over", &[]));
    }
    let events = load_whole(&p, Place::Workspace)?.events;
    let all = all_messages(cx, &events)?;
    let judged = judge(&p, &q, &ask, caller, text).and_then(|judged| {
        let of = |c: &Change| {
            let pair = ask.pairs.iter().find(|x| x.path == c.path);
            (c.clone(), pair.and_then(|x| x.proposal.clone()))
        };
        let changes: Vec<_> = judged.accept.iter().map(of).collect();
        refuse_turned_down(&p, &q, &ask.message, &changes, &all)?;
        let line = events
            .iter()
            .find(|e| e["kind"] == RULEFILE_ASKED && e["seq"].as_u64() == Some(ask.seq));
        let pairs = line.and_then(|e| e["pairs"].as_array());
        for pair in pairs.into_iter().flatten().filter(|x| x[BY_HAND] == true) {
            let of = |c: &&Change| pair["path"] == c.path.as_str();
            if let Some(change) = judged.accept.iter().find(of) {
                refuse_newer_on_file(cx, &ask.message, change, &all)?;
            }
        }
        Ok(judged)
    });
    let judged = match judged {
        Ok(x) => x,
        Err(e) => {
            let line = json!({"ask": ask.seq, "who": "", "refused": reason_of(&e)});
            append_many_at(
                &p,
                Place::Workspace,
                vec![(RULEFILE_JUDGED.to_string(), line)],
            )?;
            quick::fresh(&p)?;
            return Err(with_new_ask(e));
        }
    };
    // A message that waits in the spool goes into the log now, so that the number of the next line is known.
    append_many_at(&p, Place::Workspace, Vec::new())?;
    let next = load_whole(&p, Place::Workspace)?
        .events
        .last()
        .and_then(|e| e["seq"].as_u64())
        .unwrap_or(0)
        + 1;
    let accepted = |judged_at: u64| -> Vec<(String, Value)> {
        let of = |c: &Change| {
            let mut line = accepted_line(&c.path, c.new.as_deref(), "verdict");
            line["judged"] = json!(judged_at);
            line["message"] = json!(ask.message.seq);
            line["message_log"] = json!(ask.message.log);
            line["message_at"] = json!(ask.message.at);
            (RULEFILE_ACCEPTED.to_string(), line)
        };
        judged.accept.iter().map(of).collect()
    };
    let mut items = vec![(RULEFILE_JUDGED.to_string(), judged.line.clone())];
    items.extend(accepted(next));
    items.extend(newly_named(&p, &judged.watch, &q, &judged.accept));
    let written = append_many_at(&p, Place::Workspace, items)?;
    let at = written
        .iter()
        .find(|e| e["kind"] == RULEFILE_JUDGED)
        .and_then(|e| e["seq"].as_u64());
    // A message came in between after all: the texts are accepted once more, under the right number.
    if let Some(at) = at.filter(|at| *at != next && !judged.accept.is_empty()) {
        append_many_at(&p, Place::Workspace, accepted(at))?;
    }
    quick::fresh(&p)?;
    let mut given = judged.given;
    for c in &judged.accept {
        // An edit by hand that stands in the file stays: the judge did not see it.
        let text = c.new.as_deref();
        if !put_in(&p, &judged.watch, &q, &c.path, &c.old_sha(), text) {
            given.not_put_in.push(c.path.clone());
        }
    }
    settings_changed(&p, judged.accept.iter().map(|c| c.path.as_str()))?;
    Ok(given)
}

struct Judged {
    line: Value,
    accept: Vec<Change>,
    given: Given,
    watch: Watch,
}

fn judge(p: &Project, q: &Quick, ask: &Ask, caller: &Called, text: &str) -> R<Judged> {
    let judge = judge_of(caller)?;
    if let Some(why) = crate::context::caller::judge::role_file_problem(p) {
        return Err(not_judge(why));
    }
    let by = who(&judge.session, &judge.agent);
    if by == ask.who {
        return Err(give_refusal(&[Reason::SameIdentity]));
    }
    let answers = parse(text)?;
    let listed = |a: &Answer| ask.pairs.iter().any(|x| x.path == a.path);
    if answers.len() != ask.pairs.len() || !answers.iter().all(listed) {
        let files: Vec<&str> = ask.pairs.iter().map(|x| x.path.as_str()).collect();
        return Err(from_key(
            "rulefiles.give.other_files",
            &[("files", &files.join(", "))],
        ));
    }
    let Some(watch) = watch_of(p, q) else {
        return Err(from_key("rulefiles.ask.no_watch", &[]));
    };
    let mut given = Given::default();
    let mut accept = Vec::new();
    let mut lines = Vec::new();
    for pair in &ask.pairs {
        // The space may have been archived since the ask.
        if is_archived(q, &pair.path) {
            return Err(from_key("rulefiles.ask.archived", &[("path", &pair.path)]));
        }
        let Some(change) = current(p, q, &watch, pair)? else {
            return Err(from_key("rulefiles.give.stale", &[("path", &pair.path)]));
        };
        let Some(a) = answers.iter().find(|a| a.path == pair.path) else {
            continue;
        };
        let id = pair.proposal.as_deref();
        let mut line = pair_json(&pair.path, &pair.old_sha, &pair.new_sha, id);
        line["asked"] = json!(a.asked);
        line["why"] = json!(a.why);
        lines.push(line);
        if a.asked {
            given.asked.push(a.path.clone());
            accept.push(change);
        } else {
            given.not_asked.push(a.path.clone());
        }
    }
    Ok(Judged {
        line: json!({"ask": ask.seq, "who": by, "answers": lines}),
        accept,
        given,
        watch,
    })
}

/// The change of a pair while it is current: the accepted text is still the one the judge saw, and the file holds the new
/// text, or went back and the new text is kept as a proposal. `back` is what the file holds in that second case: the
/// accepted text, or an edit by hand that the turn had found.
fn current(p: &Project, q: &Quick, w: &Watch, pair: &Pair) -> R<Option<Change>> {
    let old = q.accepted(&pair.path);
    if sha_of(old.as_deref()) != pair.old_sha {
        return Ok(None);
    }
    let now = state(w, q, &pair.path);
    let change = |new: Option<String>, back: Option<String>| Change {
        path: pair.path.clone(),
        old: old.clone(),
        new,
        back,
    };
    let here = sha_of(now.as_deref());
    if here == pair.new_sha {
        return Ok(Some(change(now, old.clone())));
    }
    let kept = q
        .proposals
        .iter()
        .find(|x| x.path == pair.path && x.new_sha == pair.new_sha);
    let id = pair.proposal.clone().or(kept.map(|x| x.id.clone()));
    let left = kept.and_then(|x| x.left_sha.clone());
    // The text of a proposal is judged for itself. What the file holds stays there when it is no accepted text.
    if pair.proposal.is_none() && here != pair.old_sha && Some(&here) != left.as_ref() {
        return Ok(None);
    }
    let events = load_whole(p, Place::Workspace)?.events;
    let text = id.and_then(|id| proposal(p, q, &events, &id));
    Ok(text
        .filter(|(_, text)| sha_of(text.as_deref()) == pair.new_sha)
        .map(|(_, text)| change(text, now)))
}

/// The words `bf verdict give` prints.
pub fn given_text(g: &Given) -> String {
    let mut out = vec![t("rulefiles.give.line", &[])];
    for (key, files) in [
        ("rulefiles.give.asked", &g.asked),
        ("rulefiles.give.not_asked", &g.not_asked),
        ("rulefiles.give.not_put_in", &g.not_put_in),
    ] {
        if !files.is_empty() {
            out.push(t(key, &[("files", &files.join(", "))]));
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_asked_or_not_asked_with_a_reason() {
        let got = parse("- CLAUDE.md | asked | The words say so.\n\n- factory/policy.md | not asked | It does more.\n")
            .unwrap();
        assert_eq!((got[0].asked, got[1].asked), (true, false));
        assert_eq!(got[1].why, "It does more.");
        for bad in [
            "CLAUDE.md | asked | No dash.",
            "- CLAUDE.md | maybe | Unsure.",
            "- CLAUDE.md | asked |",
            "- CLAUDE.md | asked",
            "- a | asked | One.\n- a | not asked | Two.",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
