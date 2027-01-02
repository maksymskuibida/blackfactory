//! Who sets a rule for others and takes one off: a refusing entry of the hook table, a duty. The main session
//! does, and a session it names. A caller under another gets a "no", unless it brings the human's own words. When
//! the engine cannot tell the caller, the act counts and its line says so.

use crate::around::rule_words::{self, No, Rule, Said};
use crate::base::args::Args;
use crate::context::caller::origin::{self, spoken, Recorded, Transcripts};
use crate::context::caller::who::{under_another, Who};
use crate::context::caller::{self, Told};
use crate::context::record::append_many_at;
use crate::decisions::{asked_opposite, asking_session, first_hit, judge_words, Decide};
use crate::events::{Place, SETTER_ADDED, SETTER_DROPPED};
use crate::facts::security::Pass;
use crate::flowcmd::events::{list_shown, LIST_SHOWN};
use crate::flowcmd::renamed::Renamed;
use crate::hook::shape;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::words::clauses::phrases;
use crate::words::leave::{is_no, is_no_that_keeps};
use crate::words::meaning::shares_a_word;
use crate::words::opposite::{is_opposite, Does};
use crate::words::thread::FROM_THREAD;
use crate::words::waits::{self, Finding, Says};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// Who asks. It uses up the guard's pass, so a command that may change a rule makes one before anything can end
/// it: a pass left behind would name this caller to the next one.
#[derive(Clone, Debug)]
pub struct Asker {
    /// The caller the guard named.
    told: Option<Who>,
    /// The caller, or with no name from the guard the session the command found itself in.
    who: Who,
    /// Several callers run a command with these words right now.
    contested: bool,
    /// The same, and one of them is an agent.
    agent_too: bool,
}

/// A rule that is taken off: what the human's words are held against.
pub struct Off<'a> {
    /// The id or the name of the rule.
    pub rule: &'a str,
    /// When it was set. Words from before then are not about it.
    pub since: &'a str,
    pub is_duty: bool,
}

impl Off<'_> {
    fn named(&self) -> Rule<'_> {
        Rule {
            name: self.rule,
            is_duty: self.is_duty,
        }
    }
}

/// What an asker wants to do, for the check of the human's words.
pub enum Act<'a> {
    /// Set a new rule. The texts are what it is about: its name, what it matches.
    Set(&'a [&'a str]),
    /// Leave a security finding for later.
    Aside(&'a Pass),
    TakeOff(Off<'a>),
    /// Let a file go that is lost with it. The words say that and nothing else.
    LetGo(Off<'a>),
}

/// The human's message that an act rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub quote: String,
    /// The question it answers, when it was picked in a question box.
    pub question: String,
    /// The whole message.
    pub message: String,
    /// The log the message is in, and its number there.
    pub log: String,
    pub turn: u64,
}

/// Leave to change a rule, as its line keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setting {
    /// The session, with the agent after a slash. Empty when the engine could not tell.
    pub by: String,
    pub word: Option<Word>,
    /// The word was brought by a caller under another: the lead is told of what it took off.
    pub under: bool,
}

impl Setting {
    /// Who and on whose word, as the fields of a line.
    pub fn fields(&self) -> Map<String, Value> {
        let mut line = Map::new();
        line.insert("by".into(), json!(self.by));
        if let Some(w) = &self.word {
            // Kept as one part: at the top of a line `turn` and `log` would mark the message as used.
            let word = json!({"quote": w.quote, "question": w.question, "message": w.message, "log": w.log, "turn": w.turn});
            line.insert("word".into(), word);
            line.insert("under".into(), json!(self.under));
        }
        line
    }

    /// The same into a line that is made already.
    pub fn put(&self, line: &mut Value) {
        for (field, value) in self.fields() {
            line[field] = value;
        }
    }
}

impl Asker {
    pub fn of(p: &Project, args: &Args) -> Asker {
        let (told, contested, agent_too) = match caller::told(p, args) {
            Told::By(c) => (
                Some(crate::context::caller::who::of_caller(&c)),
                false,
                false,
            ),
            Told::Contested { agent } => (None, true, agent),
            Told::Untold => (None, false, false),
        };
        let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
        let who = told.clone().unwrap_or_else(|| Who::session(session));
        Asker {
            told,
            who,
            contested,
            agent_too,
        }
    }

    /// The session that a list counts for which this caller prints for its own reading. An agent reads a list for itself,
    /// and where two callers contest one call nobody can say who read it. A caller whom the guard did not name counts as
    /// the session of the command, which has no name in a terminal of the human.
    pub fn reads_for(&self) -> Option<&str> {
        let is_named = self.told.as_ref().is_some_and(|w| w.agent.is_empty());
        (is_named || (self.told.is_none() && !self.contested)).then_some(self.who.session.as_str())
    }

    /// Whether the asker counts as a lead: no agent, and no session under another. While an agent runs the same command
    /// nobody can say, and the asker is told to wait.
    pub fn is_lead(&self, cx: &mut Cx) -> R<bool> {
        if self.agent_too {
            return Err(from_key("around.setters.refuse.contested", &[]));
        }
        Ok(!under_another(cx, &self.who))
    }

    /// The caller that the guard named.
    pub fn told(&self) -> Option<&Who> {
        self.told.as_ref()
    }

    /// Whether an agent is among several callers of these very words, so that this one may be it.
    pub fn may_be_an_agent(&self) -> bool {
        self.agent_too
    }

    /// The asker's session, empty when nothing names one.
    pub fn session(&self) -> &str {
        &self.who.session
    }

    /// Whether the id is the asker's own session.
    pub fn is_session(&self, id: &str) -> bool {
        self.who.session == id
    }

    /// Note that this caller read the entries whose id stood for another one before a sync. An agent reads a list for
    /// itself, so its list counts for nobody.
    pub fn note_read(&self, cx: &mut Cx, ids: &[&str]) -> R<()> {
        let Some(who) = self.told.as_ref().filter(|w| w.agent.is_empty()) else {
            return Ok(());
        };
        if crate::reader::is_reader(cx.project()) {
            return Ok(());
        }
        let workspace = cx.workspace_lines()?;
        let all = Renamed {
            own: &[],
            workspace: &workspace,
        };
        let renamed = all.ids();
        let new = ids.iter().map(|id| id.to_string());
        let new = new.filter(|id| renamed.contains(id) && !all.shown(id, &who.session, None));
        let new: Vec<String> = new.collect();
        if new.is_empty() {
            return Ok(());
        }
        let mut line = list_shown(&[], &new, &[]);
        line["session"] = json!(who.session);
        let line = vec![(LIST_SHOWN.to_string(), line)];
        append_many_at(cx.project(), Place::Workspace, line).map(|_| ())
    }

    /// Refuse to take an entry off by an id that stood for another one before a sync, until this session read the list
    /// again. Nobody is held whom the guard did not name.
    pub fn knows_entry(&self, cx: &mut Cx, id: &str) -> R<()> {
        let Some(who) = &self.told else {
            return Ok(());
        };
        let workspace = cx.workspace_lines()?;
        let all = Renamed {
            own: &[],
            workspace: &workspace,
        };
        match all.ids().contains(id) && !all.shown(id, &who.session, None) {
            true => Err(renamed(id)),
            false => Ok(()),
        }
    }

    /// The caller as one text, empty when the engine could not tell.
    pub fn by(&self) -> String {
        self.told.as_ref().map(name).unwrap_or_default()
    }

    /// Leave to set a rule or to take one off. With `quote`, the human's recorded words give it
    /// to every caller.
    pub fn may_set(&self, cx: &mut Cx, quote: Option<&str>, act: &Act) -> R<Setting> {
        let word = match quote {
            Some(q) => Some(word(cx, &self.who, q, act)?),
            None => None,
        };
        // With an agent among the callers of these words, this one may be the agent.
        let under = self.agent_too || (!is_setter(cx, &self.who)? && under_another(cx, &self.who));
        if word.is_none() && self.agent_too {
            return Err(from_key("around.setters.refuse.contested", &[]));
        }
        if word.is_none() && under {
            return Err(from_key("around.setters.refuse.below", &[]));
        }
        Ok(Setting {
            by: self.by(),
            word,
            under,
        })
    }

    /// Leave to register a check, to take one off or to decline one, and who asks as the line keeps it: the main session
    /// alone, so the engine has to know who it is. No words of the human stand in for it.
    pub fn may_register(&self, cx: &mut Cx) -> R<String> {
        if self.told.is_none() {
            return Err(from_key("checks.no.untold", &[]));
        }
        if is_setter(cx, &self.who)? || under_another(cx, &self.who) {
            return Err(from_key("checks.no.below", &[]));
        }
        Ok(self.by())
    }

    /// Leave to name a session that sets rules, or to take the name off: the lead's alone, so the engine has to
    /// know who asks.
    pub fn may_name(&self, cx: &mut Cx) -> R<Setting> {
        if self.told.is_none() {
            return Err(from_key("around.setters.refuse.untold", &[]));
        }
        if is_setter(cx, &self.who)? || under_another(cx, &self.who) {
            return Err(from_key("around.setters.refuse.name", &[]));
        }
        Ok(Setting {
            by: self.by(),
            ..Setting::default()
        })
    }
}

/// A caller as one text, as a rule keeps who set it.
pub fn name(who: &Who) -> String {
    match who.agent.as_str() {
        "" => who.session.clone(),
        agent => format!("{}/{agent}", who.session),
    }
}

/// Who set a rule, in words: `by` as a line keeps it.
pub fn said_by(by: &str, on_word: bool) -> String {
    let who = match by.split_once('/') {
        _ if by.is_empty() => t("around.setters.by.untold", &[]),
        Some((session, agent)) => t(
            "around.setters.by.agent",
            &[("session", session), ("agent", agent)],
        ),
        None => t("around.setters.by.session", &[("session", by)]),
    };
    if on_word {
        t("around.setters.by.word", &[("who", &who)])
    } else {
        who
    }
}

/// The sessions the lead named, from the lines of the workspace log.
pub fn named(lines: &[Value]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in lines {
        let session = l["session"].as_str().unwrap_or("").to_string();
        match l["kind"].as_str() {
            Some(SETTER_ADDED) => {
                out.insert(session);
            }
            Some(SETTER_DROPPED) => {
                out.remove(&session);
            }
            _ => {}
        }
    }
    out
}

/// Whether the caller is a session the lead named. An agent of such a session is not.
fn is_setter(cx: &mut Cx, who: &Who) -> R<bool> {
    Ok(who.agent.is_empty()
        && !who.session.is_empty()
        && named(&cx.workspace_lines()?).contains(&who.session))
}

/// The log of the intent in hand and of every other open one, by the name of the intent. A run of the old flow and a
/// log that does not read are left out.
pub(crate) fn open_logs(cx: &mut Cx) -> Vec<(String, Vec<Value>)> {
    let mut out = Vec::new();
    let p = cx.project().clone();
    let is_light = |p: &Project| shape::of(p) == shape::Shape::Light;
    let in_hand = (p.space().to_string(), p.intent().to_string());
    if p.layout.has_intent() && is_light(&p) {
        out.extend(cx.log_lines().map(|l| (in_hand.clone(), l)));
    }
    let open: Vec<(String, String)> = match cx.registry() {
        Ok(reg) => {
            let shut = |space: &str| reg.spaces.get(space).is_some_and(|s| s.archived);
            let all = reg.intents.iter();
            all.filter(|((space, _), i)| !i.archived && !shut(space))
                .map(|(name, _)| name.clone())
                .collect()
        }
        Err(_) => Vec::new(),
    };
    for name in open {
        if p.layout.has_intent() && name == in_hand {
            continue;
        }
        let Ok(mut other) = cx.of_intent(&name.0, &name.1) else {
            continue;
        };
        if is_light(other.project()) {
            out.extend(other.log_lines().map(|l| (name, l)));
        }
    }
    out.into_iter()
        .map(|((space, intent), lines)| (format!("{space}/{intent}"), lines))
        .collect()
}

/// The human's message with these words, from the session that asks: the newest one that may decide it. It is not
/// used up: one message may set several rules, and it may approve a gate too.
fn word(cx: &mut Cx, who: &Who, quote: &str, act: &Act) -> R<Word> {
    let q = quote.trim();
    if q.is_empty() {
        return Err(from_key("decisions.quote_missing", &[]));
    }
    let p = cx.project().clone();
    // A session may have moved since the human wrote, and a command may name another intent.
    let mut places = vec![("workspace".to_string(), cx.workspace_lines()?)];
    places.extend(open_logs(cx));
    let session = Some(who.session.clone())
        .filter(|s| !s.is_empty())
        .or_else(asking_session);
    // With no session known nobody can say whose words these are.
    let Some(session) = session else {
        return Err(from_key("around.setters.refuse.no_session", &[]));
    };
    let in_hand = [p.space(), p.intent()].join("/");
    let is_own = |l: &Value| text(l, "session") == session;
    let mut turns: Vec<(&String, &Value)> = places
        .iter()
        .flat_map(|(log, lines)| lines.iter().map(move |l| (log, l)))
        .filter(|(_, l)| l["kind"] == "human.turn" && l[crate::events::UNSEALED] != true)
        .filter(|(_, l)| !crate::gates::recorded_text_is_host(&text(l, "text")))
        .collect();
    // The newest message first. Two of one second stay in the order of their log.
    turns.sort_by_key(|(_, l)| said_at(l));
    turns.reverse();
    let (own, foreign): (Vec<_>, Vec<_>) = turns.into_iter().partition(|(_, l)| is_own(l));
    let holds = |l: &Value| text(l, "text").contains(q);
    let mut first_no = None;
    for (at, (log, line)) in own.iter().enumerate().filter(|(_, (_, l))| holds(l)) {
        // The newest word about a rule is the one that counts.
        let stops = |newer: &Value, off: &Off| {
            let (message, question) = (text(newer, "text"), crate::gates::question_of(newer));
            let said = Said {
                message: &message,
                quote: &message,
                question: &question,
                refusal: &p.policy.human.refusal_words,
                removal: &p.policy.human.removal_words,
            };
            rule_words::stops(&said, &off.named())
        };
        let taken_back = match act {
            Act::TakeOff(off) | Act::LetGo(off) => {
                own[..at].iter().any(|(_, newer)| stops(newer, off))
            }
            Act::Set(_) | Act::Aside(_) => false,
        };
        // After a sync the id may stand for the entry of another machine, which the human was never shown.
        let unsure = match act {
            Act::TakeOff(off) if !off.is_duty => {
                let in_workspace = log.as_str() == "workspace";
                let lines = |name: &str| {
                    let of = places.iter().find(|(l, _)| l == name);
                    of.map_or(&[][..], |(_, lines)| lines)
                };
                let all = Renamed {
                    own: if in_workspace { &[] } else { lines(log) },
                    workspace: lines("workspace"),
                };
                all.unsure(off.rule, line, in_workspace)
            }
            _ => false,
        };
        let answer = match act {
            _ if taken_back => Err(from_key("around.setters.refuse.newer", &[])),
            Act::TakeOff(off) if unsure => Err(renamed(off.rule)),
            Act::Aside(finding) => {
                let by_line = (**log == in_hand).then(|| line["seq"].as_u64()).flatten();
                let before = own.get(at + 1).map(|(_, l)| *l);
                decides(&p, line, q, act)
                    .and_then(|()| answers_finding(&p, (line, by_line), before, (finding, q)))
            }
            _ => decides(&p, line, q, act),
        };
        match answer {
            Ok(()) => {
                return Ok(Word {
                    quote: q.to_string(),
                    question: crate::gates::question_of(line),
                    message: text(line, "text"),
                    log: log.to_string(),
                    turn: line["seq"].as_u64().unwrap_or(0),
                })
            }
            Err(no) => first_no = first_no.or(Some(no)),
        }
    }
    if let Some(no) = first_no {
        return Err(no);
    }
    if foreign.iter().any(|(_, l)| holds(l)) {
        return Err(from_key("decisions.other_session", &[]));
    }
    let Some((_, last)) = own.first() else {
        return Err(from_key("decisions.turn.no_message", &[]));
    };
    let shown = start_of(&text(last, "text"));
    Err(from_key("decisions.quote_absent", &[("message", &shown)]))
}

/// The "no" for an id that stood for another entry before a sync.
fn renamed(id: &str) -> crate::refusal::Fail {
    from_key("around.setters.refuse.renamed", &[("rule", id)])
}

fn text(line: &Value, key: &str) -> String {
    if key == "text" {
        return crate::words::done::words_of(line).0;
    }
    line[key].as_str().unwrap_or("").to_string()
}

fn start_of(message: &str) -> String {
    message.chars().take(300).collect()
}

/// When the human said a message. A press from the thread of a page has the time of its comment.
fn said_at(line: &Value) -> String {
    match line[FROM_THREAD].is_object() {
        true => text(line, "typed_at"),
        false => text(line, "at"),
    }
}

/// Whether a message of the human that holds the quote may decide the act. Words that take a rule off name it in the
/// sentence that is quoted. The question that they answer does not count for it.
fn decides(p: &Project, line: &Value, quote: &str, act: &Act) -> R<()> {
    let message = text(line, "text");
    // An answer picked in a question box is about its question, and nothing else.
    let asked = crate::gates::question_of(line);
    let said = Said {
        message: &message,
        quote,
        question: &asked,
        refusal: &p.policy.human.refusal_words,
        removal: &p.policy.human.removal_words,
    };
    let asked_else = |name: &str| {
        let values = [("question", asked.as_str()), ("name", name)];
        from_key("decisions.turn.asked_else", &values)
    };
    let (words, name) = match act {
        Act::Set(ways) => {
            let names: Vec<String> = ways.iter().map(|w| w.to_string()).collect();
            let about = [asked.as_str(), &message].join("\n");
            let mut ways = ways.iter().filter(|w| !w.is_empty());
            let first = ways.clone().next().copied().unwrap_or("");
            if !asked.is_empty() && !ways.any(|w| about.contains(*w)) {
                return Err(asked_else(first));
            }
            if is_no(&message) || is_no_that_keeps(&message, &[first]) {
                return Err(from_key(
                    "around.setters.refuse.only_no",
                    &[("words", &message)],
                ));
            }
            if is_opposite(&asked, &message, Does::Set, &names) {
                return Err(asked_opposite(&asked, &message, Does::Set, first));
            }
            (rule_words::set(&said), first)
        }
        Act::Aside(finding) => {
            let id = finding.id.as_str();
            if !asked.is_empty() && ![asked.as_str(), &message].iter().any(|t| t.contains(id)) {
                return Err(asked_else(id));
            }
            // What was picked is no part of a sentence. What it says of the finding is read with its question.
            let words = match asked.is_empty() {
                true => rule_words::set(&said),
                false => Ok(()),
            };
            (words, id)
        }
        Act::TakeOff(off) => {
            if said_at(line).as_str() < off.since {
                let rule = [("rule", off.rule)];
                return Err(from_key("around.setters.refuse.early", &rule));
            }
            (rule_words::take_off(&said, &off.named()), off.rule)
        }
        Act::LetGo(off) => (rule_words::let_go(&said, &off.named()), off.rule),
    };
    if let Err(no) = words {
        let key = match no {
            No::Unnamed if !asked.is_empty() => "picked",
            No::Unnamed => "unnamed",
            No::NoOff => "no_off",
            No::Doubt if !matches!(act, Act::Set(_) | Act::Aside(_)) => "doubt_off",
            No::More => "more",
            No::Doubt => "doubt",
            No::Asks => "asks",
            No::Other => "other",
            No::Part => "part",
        };
        let key = format!("around.setters.refuse.{key}");
        let named = match act {
            Act::TakeOff(off) if off.is_duty => t("around.setters.named.duty", &[("rule", name)]),
            _ => name.to_string(),
        };
        let values = [("rule", name), ("named", &named), ("question", &asked)];
        return Err(from_key(&key, &values));
    }
    if let Err(why) = judge_words(&message, Decide::Approve, quote) {
        return Err(from_key(
            "decisions.check_failed",
            &[("why", &why), ("message", &start_of(&message))],
        ));
    }
    let untyped = Transcripts::of(p).why_untyped(Recorded::of_line(line));
    match untyped.or(origin::press_of(line)) {
        Some(why) => Err(why.refusal()),
        None => Ok(()),
    }
}

/// Whether a message lets a finding wait: it is newer, it names the finding or answers what the session wrote of it just
/// before, and it does not say the opposite (`words/waits.rs`). `by_line`: the number of its line, when it lies in the log that the finding is in. `before`: the message before it.
fn answers_finding(
    p: &Project,
    (line, by_line): (&Value, Option<u64>),
    before: Option<&Value>,
    (finding, quote): (&Pass, &str),
) -> R<()> {
    let second = |l: &Value| crate::util::secs_of(&said_at(l)).unwrap_or(0);
    let of = [("id", finding.id.as_str()), ("saw", &finding.saw)];
    // The clock of the machine that recorded the finding can be ahead, and the log knows the order.
    let is_behind = by_line
        .zip(finding.line_in_log())
        .is_some_and(|(l, f)| l > f);
    if second(line) < finding.second() && !is_behind {
        return Err(from_key("security.no.word_older", &of));
    }
    let names_it = |text: &str| {
        text.contains(&finding.id)
            || shares_a_word(text, &finding.saw)
            || first_hit(text, &phrases("security.finding_words")).is_some()
    };
    let message = text(line, "text");
    let is_picked = line["picked"].is_array();
    let asked = match is_picked {
        true => crate::gates::question_of(line),
        false => {
            // What was written in the second of the message before stood there already.
            let from = before.map_or(0, |l| second(l) + 1);
            let session = text(line, "session");
            spoken::between(p, &session, from, second(line)).unwrap_or_default()
        }
    };
    // What was picked was held against its question before.
    if !is_picked && !names_it(&message) && !names_it(&asked) {
        return Err(from_key("security.no.word_unnamed", &of));
    }
    let about = Finding {
        id: &finding.id,
        saw: &finding.saw,
    };
    let human = p.policy.human.words();
    let key = match waits::says((&message, quote), &asked, &about, &human) {
        Says::Waits => return Ok(()),
        // An answer in a box is short, so a word of refusal in it that the reading does not know can be the answer.
        Says::Unread if !is_picked || human.refusal_in(&message).is_none() => return Ok(()),
        Says::Not => "security.no.word_not",
        Says::Unclear | Says::Unread => "security.no.word_unclear",
    };
    let asked = match is_picked {
        true => t("security.no.word_asked", &[("question", &start_of(&asked))]),
        false => String::new(),
    };
    let words = start_of(&message);
    let of = [
        ("id", finding.id.as_str()),
        ("words", &words),
        ("asked", &asked),
    ];
    Err(from_key(key, &of))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_named_until_it_is_dropped() {
        let line = |kind: &str, s: &str| json!({"kind": kind, "session": s});
        let lines = [
            line(SETTER_ADDED, "a"),
            line(SETTER_ADDED, "b"),
            line(SETTER_DROPPED, "a"),
            line("session.switched", "c"),
        ];
        assert_eq!(named(&lines), BTreeSet::from(["b".to_string()]));
    }
}
