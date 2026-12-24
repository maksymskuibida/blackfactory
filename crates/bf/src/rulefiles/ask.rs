//! The judge on rule changes: whether the human's words ask for exactly this change. It is the judge of an edited
//! promise with another question, through the same pass of the guard, the same role file and a one-use token. The
//! token itself is written nowhere: the line of the ask holds its hash.

use super::layer;
use super::list::{newly_named, settings_changed};
use super::plain_answer::{plain_yes, reading, About, Reading};
use super::propose::{other_form, own_proposals, put_in, state, Change};
use super::quick::{self, Ask, Message, Pair, Quick};
use super::rule::{is_archived, text_now, Step};
use super::stands::has_piece;
use super::turn::watch_of;
use super::watch::{is_raw, shown, Watch};
use super::{accepted_line, sha_of};
use crate::decisions::names::Known;
use crate::events::rulefile::knew;
use crate::events::{
    append_many_at, load_whole, Place, RULEFILE_ACCEPTED, RULEFILE_ASKED, RULEFILE_JUDGED,
    RULEFILE_PROPOSED, TOKEN_HASH,
};
use crate::flow::decide::Reason;
use crate::flowcmd::renamed::Renamed;
use crate::flowcmd::token;
use crate::flowcmd::verdict::{
    asker_of, give_refusal, judge_of, not_judge, reason_of, who, with_new_ask, Called,
};
use crate::refusal::{from_key, R};
use crate::remote::own::space_of_rules;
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
    prompt: String,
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
            text: of(e, "text"),
            question: crate::gates::question_of(e),
            session: of(e, "session"),
            prompt: of(e, "prompt_id"),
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
    let fits = |m: &&Said| {
        m.text.contains(q)
            && m.session == session
            && !crate::gates::recorded_text_is_host(&m.text)
            && crate::gates::not_typed(&p, &m.session, &m.prompt, &m.text).is_none()
    };
    let newest = all.iter().filter(fits).reduce(|a, b| {
        if before(&a.message, &b.message, &all) {
            b
        } else {
            a
        }
    });
    let said = newest.cloned();
    let said = said.ok_or_else(|| from_key("rulefiles.ask.no_quote", &[]))?;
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
        let ids = ids_of(p, q, change, &also);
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
        let agrees = |text: &str| plain_yes(text, id, about);
        if no_itself || newer_against(said, all, &names, &agrees).is_some() {
            return Err(from_key("rulefiles.ask.turned_down", &[("id", id)]));
        }
    }
    Ok(())
}

/// The newest message of the human after `from` that names a thing, when one of those stands against what was said before: it
/// names the thing and does not agree, or it is a bare answer to a question about it.
fn newer_against<'a>(
    from: &Message,
    all: &'a [Said],
    names: &dyn Fn(&str) -> bool,
    agrees: &dyn Fn(&str) -> bool,
) -> Option<&'a Said> {
    let about = |m: &&Said| {
        !crate::gates::recorded_text_is_host(&m.text)
            && (names(&m.text) || names(&m.question))
            && before(from, &m.message, all)
    };
    let newer: Vec<&Said> = all.iter().filter(about).collect();
    let is_against = |m: &&Said| !names(&m.text) || !agrees(&m.text);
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
        Naming {
            files: super::list::FileNames::of(p),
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
    for id in ids {
        let agrees = |text: &str| match naming.proposed.get(id) {
            None => naming.files.keep_edit(text, id),
            Some(About::Overtaken) => true,
            Some(_) => naming.read(text, id) == Some(Reading::Declines),
        };
        let names = |text: &str| naming.names(text, id);
        if let Some(newer) = newer_against(said, &all, &names, &agrees) {
            let words = match newer.question.is_empty() {
                true => newer.text.trim().to_string(),
                false => t(
                    "rules.answer.picked",
                    &[("question", &newer.question), ("text", &newer.text)],
                ),
            };
            return Err(from_key(
                "rules.answer.newer",
                &[("id", id), ("message", &words)],
            ));
        }
    }
    Ok(())
}

/// The rules, of these with the line that showed each, that any message of the human since then names. The list as seen
/// closes none of them, whatever the message says. Only the id is a name here: people speak of `CLAUDE.md` for other reasons too.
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
        newer_against(from, &all, &|text| naming.read(text, id).is_some(), &|_| {
            false
        })
        .is_some()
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
    let mut ids = all.ids().into_iter().filter(|id| id.starts_with("RP-"));
    let unsure = ids.find(|id| {
        let named = known.holds(&said.text, std::slice::from_ref(id));
        (asked.contains(&id) || named) && all.unsure(id, &said.line, in_workspace)
    });
    match unsure {
        Some(id) => Err(from_key("rulefiles.ask.renamed", &[("id", &id)])),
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
        let new = text_now(q, &path, &Step::of(e), of(e, "new"));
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

/// `bf verdict ask --rule <path> --proposal <id> --quote <words>`: record who asked about which texts on which words,
/// and give the judge's token.
pub fn ask(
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
        let change = Change {
            path: item.path.clone(),
            old: item.was.clone(),
            new: item.now.clone(),
            back: None,
        };
        if other_form(&w, &change) {
            return Err(from_key("rulefiles.ask.link", &[("path", &item.path)]));
        }
        if item.was == item.now {
            let id = item.proposal.as_deref();
            let key = match id {
                Some(_) => "rulefiles.ask.nothing_left",
                None => "rulefiles.ask.same",
            };
            let places = [("path", item.path.as_str()), ("id", id.unwrap_or(""))];
            return Err(from_key(key, &places));
        }
        if items[..i].iter().any(|x| x.path == item.path) {
            return Err(from_key("rulefiles.ask.twice", &[("path", &item.path)]));
        }
    }
    let (said, all) = find_quote(cx, &events, &asker.session, quote)?;
    refuse_renamed(cx, &events, &said, &items)?;
    for item in &items {
        let rests = q.files.get(&item.path).and_then(|h| h.rests_on.as_ref());
        if rests.is_some_and(|last| before(&said.message, last, &all)) {
            return Err(from_key("rulefiles.ask.old_words", &[("path", &item.path)]));
        }
        let (old, new) = (sha_of(item.was.as_deref()), sha_of(item.now.as_deref()));
        let change = Change {
            path: item.path.clone(),
            old: item.was.clone(),
            new: item.now.clone(),
            back: None,
        };
        // The human answered this very text already. Older words do not turn that answer around.
        let change = [(change, item.proposal.clone())];
        refuse_turned_down(&p, &q, &said.message, &change, &all)?;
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
            pair_json(&i.path, &old, &new, i.proposal.as_deref())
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
    let marked = format!(">>>{mark} {} {mark}<<<", quote.trim());
    // The same words may stand in the message more than once, and nobody knows which of them were meant.
    let marked = said.text.replace(quote.trim(), &marked);
    let message = match said.question.is_empty() {
        true => marked,
        false => raw("rulefiles.ask.answer")
            .unwrap_or("")
            .replace("{question}", &said.question)
            .replace("{text}", &marked),
    };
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
    if let Some(why) = crate::judge::role_file_problem(p) {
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
