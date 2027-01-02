//! What a command asks of a message of the human, and the message that answers it.

use super::acts::{acts_of, settles, without_settings};
use super::by_gate::{Form, Reader};
use super::by_line::{self, ByLine, Left};
use super::effect::{keep_texts, no_effect, standing_with, with_word};
use super::names::Names;
use super::refusals::agrees;
use super::{whole, WordIn};
use crate::decisions::names::holds_name;
use crate::decisions::{decide_turn_in, same_light_gate_waiting, Judging, Kind};
use crate::flow::decide::{decide, Act, Ev, NoWhy, Outdated, Standing};
use crate::flowcmd::declined::{Declined, Turn};
use crate::flowcmd::events::{decide_of, gate_kind_name, positions, word_recorded, Positions};
use crate::flowcmd::gather::{gather_any, Gathered, Want};
use crate::flowcmd::said::{self, Again, Said};
use crate::policy::HumanPol;
use crate::refusal::{from_key, R};
use crate::rulefiles::{list as rules, plain_answer};
use crate::standing::own;
use crate::statecache::Cx;
use crate::words::opposite::Does;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The acts of a command, with what they were read from.
pub(super) struct Asked {
    pub(super) g: Gathered,
    /// What was true before the word.
    pub(super) before: Standing,
    /// What joins the list after the function ran, and can be named too.
    pub(super) others: Vec<String>,
    pub(super) acts: Vec<Act>,
    pub(super) lines: Vec<Value>,
    /// What a final gate is about, read again now. The function compares it with the page.
    again: Option<(String, Again)>,
    positions: Positions,
    /// Where the message must lie after.
    after: u64,
}

/// How the message is held against the command.
pub(super) struct Read {
    /// The message, with the ids of a range and of "the rest" written out.
    pub(super) text: String,
    /// Its words of refusal were read line by line.
    pub(super) by_line: bool,
    /// What it says no to, and the command no longer names.
    pub(super) left: Left,
    /// The entries on which it leaves the decision to the session.
    pub(super) handed: Vec<String>,
    /// Its lines that were counted for no entry.
    pub(super) uncounted: Vec<String>,
}

/// The message of the human that a word rests on.
pub(super) struct Message {
    pub(super) turn: u64,
    /// Its words, without those of a yes to a design that let the build wait.
    pub(super) text: String,
    /// All of its words.
    pub(super) whole: String,
    /// It lets the build of the design that it approves wait.
    pub(super) lets_wait: bool,
    /// It puts the build of the design off, and what else it says is no plain yes. Then nobody can tell what it holds back.
    pub(super) is_unclear: bool,
    /// The question that a picked answer answers.
    pub(super) question: String,
    /// The question and the answer.
    pub(super) about: String,
    pub(super) picked: bool,
    pub(super) session: String,
    /// It was sent with Done from a question page. `text` is then the answers alone.
    pub(super) by_done: bool,
    /// The lines around the answers that the engine does not know as the app's.
    pub(super) new_lines: Vec<String>,
    /// It is a press on a button of the page of a gate.
    pub(super) is_press: bool,
    /// The session worked on the intent because of words that do not name it.
    pub(super) by_meaning: bool,
    /// It tied the session itself, so it was written before.
    pub(super) carried: bool,
}

impl Message {
    pub(super) fn of_turn(x: &crate::state::fold::Turn) -> Message {
        Message {
            turn: x.seq,
            text: x.text.clone(),
            whole: x.text.clone(),
            lets_wait: false,
            is_unclear: false,
            question: x.asked.clone(),
            about: x.about(),
            picked: x.picked,
            session: x.session.clone(),
            by_done: x.by_done(),
            new_lines: x.new_lines(),
            is_press: x.is_press(),
            by_meaning: x.by_meaning,
            carried: x.carried,
        }
    }

    pub(super) fn said_there<'a>(&'a self, lines: &'a [Value]) -> Turn<'a> {
        Turn {
            seq: self.turn,
            text: &self.text,
            question: &self.question,
            picked: self.picked,
            lines,
        }
    }
}

impl Asked {
    /// Read what the command names, and refuse acts that would do nothing.
    pub(super) fn of(cx: &mut Cx, w: &WordIn) -> R<Asked> {
        let mut g = gather_any(cx, Want::default())?;
        let mut before = decide(&g.input());
        own::join(cx, &mut g, &mut before)?;
        plain_answer::only_proposed(cx.project(), &w.decline)?;
        rules::refuse_redo(cx.project(), &w.redo)?;
        let mut others = own::decision_ids(cx.project());
        others.extend(rules::ids(cx.project()));
        let acts = acts_of(cx.project(), w, &before, &g, &others)?;
        let lines = cx.log_lines()?;
        let again = w.gate.as_ref().and_then(|(name, _)| {
            let read = said::read_again(cx.project(), &g, &lines, name)?;
            Some((name.clone(), read))
        });
        let mut asked = Asked {
            g,
            before,
            others,
            acts,
            positions: positions(&lines),
            lines,
            again,
            after: 0,
        };
        if let Some((name, _)) = &w.gate {
            let then = asked.standing(u64::MAX);
            let was = asked.before.gates.iter();
            let was = was.filter(|i| i.approved).any(|i| &i.name == name);
            let now = then.gates.iter();
            let now = now.filter(|i| i.approved || i.outdated.is_some());
            if was || !now.into_iter().any(|i| &i.name == name) {
                return Err(no_effect(name, &asked.before));
            }
        }
        let st = cx.state()?;
        let absence = st.absence_before(&asked.acts, &[]);
        asked.after = asked.positions.after(&asked.acts).max(absence);
        Ok(asked)
    }

    /// What the acts do: the function answers with the word added as the human's.
    pub(super) fn standing(&self, turn: u64) -> Standing {
        self.standing_of(&self.acts, turn)
    }

    /// The same for these acts.
    pub(super) fn standing_of(&self, acts: &[Act], turn: u64) -> Standing {
        let events = self.g.log.events.clone();
        let events = with_word(events, turn, acts, self.again.as_ref());
        standing_with(&self.g, &events)
    }

    /// The same for a log of other events.
    pub(super) fn standing_on(&self, events: Vec<Ev>, turn: u64) -> Standing {
        let events = with_word(events, turn, &self.acts, self.again.as_ref());
        standing_with(&self.g, &events)
    }

    /// The human's turn, by the check the engine has always made of the human's words.
    pub(super) fn message(&self, cx: &mut Cx, w: &WordIn) -> R<Message> {
        let st = cx.state()?.clone();
        // Where the same kind of gate waits in several intents, the project can ask for the intent's name.
        let same_wait = match &w.gate {
            Some((gate, _)) if cx.project().policy.human.name_same_wait => {
                let kind = self.g.log.opened.iter().rev().find(|o| &o.gate == gate);
                let kind = kind.map(|o| gate_kind_name(o.kind)).unwrap_or("");
                same_light_gate_waiting(cx.project(), kind)
            }
            _ => 1,
        };
        let mut pick = |acts: &[Act], after: u64| {
            // What a no to a page asks for was read before it came here.
            let is_no = acts.iter().any(|a| matches!(a, Act::TurnDown { .. }));
            let judging = Judging {
                same_wait,
                settles: settles(acts),
                reads_refusal: agrees(acts) || is_no,
                // A no asks for putting the build off and for leaving an entry open. One to an approval is found by
                // `refuse_refusing`, which says what the act needs.
                does: does(acts),
                takes_no: !acts.iter().any(|a| {
                    matches!(
                        a,
                        Act::Redo { .. } | Act::RedoChanges { .. } | Act::SetAbsent { .. }
                    )
                }),
                is_gate: acts.iter().any(|a| matches!(a, Act::ApproveGate { .. })),
                takes_press: acts.iter().any(|a| {
                    matches!(
                        a,
                        Act::ApproveGate { .. }
                            | Act::TurnDown { .. }
                            | Act::Build { .. }
                            | Act::BuildWaits { .. }
                    )
                }),
                ..Judging::default()
            };
            let (kind, what) = (decide_of(acts), Kind::Gate);
            decide_turn_in(cx, &st, after, kind, what, &w.quote, judging)
        };
        let acts = &self.acts;
        // A press that was read late comes too late for a setting that was made after it.
        let found = pick(acts, self.after).and_then(|(turn, text)| {
            let is_late = |a: &Act| st.is_set_since(a, turn) || st.too_late(a, turn, &[]);
            match acts.iter().any(is_late) {
                true => Err(from_key("flowcmd.press.setting_newer", &[])),
                false => Ok((turn, text)),
            }
        });
        let (turn, text) = match found {
            Ok(found) => found,
            Err(no) => {
                // The message may be too old for one act alone. Then the way out is to leave that one out.
                let without_late = without_settings(acts).into_iter().find(|(_, rest)| {
                    let after = self.positions.after(rest);
                    let after = after.max(st.absence_before(rest, &[]));
                    // Any other reason keeps its own refusal.
                    let late = |a: &&Act| !rest.contains(a);
                    pick(rest, after).is_ok_and(|(turn, _)| {
                        let mut left_out = acts.iter().filter(late);
                        left_out.all(|a| st.is_set_since(a, turn) || st.too_late(a, turn, &[]))
                    })
                });
                return Err(match without_late {
                    Some((options, _)) => {
                        from_key("flowcmd.word.act_late", &[("options", &options)])
                    }
                    None => no,
                });
            }
        };
        let intent = cx.project().intent().to_string();
        if let Some(x) = st.turns.iter().find(|x| x.seq == turn) {
            return Ok(self.without_build(w, Message::of_turn(x), &intent));
        }
        let message = Message {
            turn,
            about: text.clone(),
            whole: text.clone(),
            lets_wait: false,
            is_unclear: false,
            text,
            question: String::new(),
            picked: false,
            session: String::new(),
            by_done: false,
            new_lines: Vec::new(),
            is_press: false,
            by_meaning: false,
            carried: false,
        };
        Ok(self.without_build(w, message, &intent))
    }

    /// The gates that wait for the human's word.
    pub(super) fn waiting(&self) -> Vec<String> {
        let gates = self.before.gates.iter();
        let waiting = gates.filter(|i| i.page_linked && !i.approved && i.outdated.is_none());
        waiting.map(|i| i.name.clone()).collect()
    }

    /// What the words on each gate are read with: every gate of the intent, whatever it waits for.
    pub(super) fn reader<'a>(
        &self,
        all_ids: &'a BTreeSet<String>,
        names: &'a Names,
        human: &'a HumanPol,
    ) -> Reader<'a> {
        Reader {
            gates: self.before.gates.iter().map(|i| i.name.clone()).collect(),
            all_ids,
            names,
            human,
        }
    }

    /// Another gate that waits and that the message names and says yes to, when it can approve that gate.
    pub(super) fn yes_to_another(
        &self,
        reader: &Reader,
        message: &str,
        gate: &str,
        turn: u64,
    ) -> Option<String> {
        let approves = |other: &String| {
            let act = Act::ApproveGate {
                gate: other.clone(),
                except: Vec::new(),
            };
            let own = reader.yes_beside(message, other);
            own.is_some_and(|own| holds_name(&own, other)) && self.positions.after(&[act]) < turn
        };
        let mut others = self.waiting().into_iter().filter(|other| other != gate);
        others.find(approves)
    }

    /// The no to each other gate that the message holds, for those that waited for a word when it was written.
    pub(super) fn noes_beside(&self, reader: &Reader, message: &str, turn: u64) -> Vec<Act> {
        let of = self.acts.iter().find_map(|a| match a {
            Act::ApproveGate { gate, .. } | Act::TurnDown { gate, .. } => Some(gate),
            _ => None,
        });
        let Some(gate) = of else {
            return Vec::new();
        };
        let waiting = self.waiting();
        let others = reader.read(message, gate).others;
        let of = |other: &String, form: Form| others.contains(&(other.clone(), form));
        // Only a plain no is recorded, and none where the message says yes to that gate too.
        let is_no = |other: &String| of(other, Form::No) && !of(other, Form::Yes);
        let noes = waiting.into_iter().filter(is_no);
        noes.map(|gate| Act::TurnDown {
            gate,
            why: NoWhy::HeldBack,
        })
        .filter(|act| self.positions.after(std::slice::from_ref(act)) < turn)
        .collect()
    }

    /// Read a message that answers the ids of the command one by one, and take out of the command what it says no to.
    pub(super) fn read_by_line(
        &mut self,
        cx: &Cx,
        w: &mut WordIn,
        m: &Message,
        all_ids: &BTreeSet<String>,
        names: &Names,
    ) -> R<Read> {
        let mut read = Read {
            text: m.text.clone(),
            by_line: false,
            left: Left::new(),
            handed: Vec::new(),
            uncounted: Vec::new(),
        };
        if m.picked || !by_line::is_by_id(w) {
            return Ok(read);
        }
        read.text = by_line::spelled(&m.text, all_ids);
        let human = &cx.project().policy.human;
        let reader = ByLine::new(&self.acts, &self.before, all_ids, names, human);
        if let Some(found) = reader.read(&read.text, &m.text)? {
            *w = by_line::without_left(w, &mut self.acts, &self.before, &found.left);
            read.by_line = true;
            read.left = found.left;
            read.uncounted = found.uncounted;
            read.handed = found.handed.into_iter().collect();
            // "The rest is up to you" names them as a range names what is in it.
            read.text = [&read.text, "\n", &found.rest.join(" ")].concat();
        }
        Ok(read)
    }

    /// Mark the entries that the message names. The question is Claude's, so an id in it alone is not named by the human. Nor
    /// is one that only a range holds, because other words of the message can take it out: "Keep D-1 to D-4 except D-2." An entry
    /// that was never shown is kept by its id alone, not by the file that it is about.
    pub(super) fn mark_named(&mut self, names: &Names, text: &str) {
        for a in &mut self.acts {
            if let Act::Keep { entries, named } = a {
                let named_here = entries.iter().filter(|id| names.by_id(text, id));
                *named = named_here.cloned().collect();
            }
        }
    }

    /// Refuse a message that speaks against what the command takes from it.
    pub(super) fn judge(
        &self,
        cx: &mut Cx,
        w: &WordIn,
        m: &Message,
        read: &Read,
        all_ids: &BTreeSet<String>,
        names: &Names,
    ) -> R<()> {
        // The whole sentence of the button is known, and held against the page that is open, so no word of it is read.
        if m.is_press {
            return Ok(());
        }
        let waiting = self.waiting();
        let no = Declined::of(cx, w, &self.before, m.said_there(&self.lines))?;
        // The yes to this gate beside a no to another is judged by the words on this one. What else the command takes from
        // the message is judged by all of it.
        let human = cx.project().policy.human.clone();
        let own = w
            .gate
            .as_ref()
            .filter(|_| !m.picked && whole::is_gate_alone(w));
        let own = own.and_then(|(gate, _)| {
            let reader = self.reader(all_ids, names, &human);
            reader.no_in(&m.text, &[])?;
            reader.yes_beside(&m.text, gate)
        });
        let whole = whole::Whole {
            text: own.as_ref().unwrap_or(&read.text),
            read_by_line: read.by_line,
            about: m.picked.then_some(&m.about),
            acts: &self.acts,
            w,
            g: &self.g,
            before: &self.before,
            all_ids,
            names,
            waiting: &waiting,
            no: &no,
        };
        whole.judge(cx)
    }

    /// A message that a sync moved behind the opening of the gate does not speak of it.
    pub(super) fn refuse_from_elsewhere(&self, cx: &mut Cx, w: &WordIn, turn: u64) -> R<()> {
        let unknown = cx.state()?.unknown_to.get(&turn).cloned();
        let unknown = unknown.unwrap_or_default();
        let gate = w.gate.as_ref().map(|(name, _)| name.as_str());
        let elsewhere =
            |g: &&str| !unknown.is_empty() && !self.positions.answers(g, turn, &unknown);
        match gate.filter(elsewhere) {
            Some(name) => {
                let is_it = |x: &crate::state::fold::Turn| x.seq == turn && x.is_from_thread();
                let key = match cx.state()?.turns.iter().any(is_it) {
                    true => "flowcmd.press.too_early",
                    false => "flowcmd.word.gate_from_elsewhere",
                };
                Err(from_key(key, &[("name", name)]))
            }
            None => Ok(()),
        }
    }

    /// The line of the word as the log holds it.
    pub(super) fn payload(
        &self,
        m: &Message,
        said: &Said,
        acts: &[Act],
        outdated: Option<&Outdated>,
        unsealed: &[String],
    ) -> Value {
        let mut payload = word_recorded(m.turn, &said.quote, self.after, acts);
        keep_texts(&mut payload, &self.g);
        if let Some((_, read)) = &self.again {
            payload["final"] = read.json();
        }
        if let Some(d) = outdated {
            payload["not_counted"] = json!(said::outdated_words(d));
        }
        if !said.caution.is_empty() {
            payload["caution"] = json!(said.caution);
        }
        if !unsealed.is_empty() {
            payload["unsealed"] = json!(unsealed);
        }
        payload
    }
}

/// What a command of one act does, for the question that asks for its opposite. One of several acts has a question about more.
fn does(acts: &[Act]) -> Option<Does> {
    let [act] = acts else {
        return None;
    };
    match act {
        Act::ApproveGate { .. } => Some(Does::Approve),
        Act::ApproveChanges { .. } => Some(Does::Change),
        Act::Redo { .. } | Act::RedoChanges { .. } => Some(Does::Redo),
        Act::Keep { .. } => Some(Does::Keep),
        Act::Build { .. } => Some(Does::Build),
        _ => None,
    }
}
