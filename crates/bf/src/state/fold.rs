//! The state of an intent, folded from the lines of its log: the messages of the human, which of them decided something,
//! the absent flag, and where the gates stand.

use super::delivered::SENT_APART;
use super::workspace::WorkspaceState;
use crate::events::{load_log, refuse_unsound, Log, UNSEALED};
use crate::log::kinds::{Flow, Human, Name, Spaces};
use crate::refusal::R;
use crate::store::head::Place;
use crate::store::Project;
use crate::strings;
use crate::words::decide::{judge_words, judged_part, judges_turn, Decide, Words};
use crate::words::thread::FROM_THREAD;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// A decision is valid only if its turn exists, is unused, comes in the right place, and the quote
/// and the message pass the decision rules.
#[allow(clippy::too_many_arguments)]
pub(crate) fn decision_turn_ok(
    event_kind: &str,
    st: &State,
    ix: &HashMap<u64, usize>,
    tseq: u64,
    after: u64,
    before: u64,
    quote: &str,
    kind: Decide,
) -> bool {
    // The one tie of the list: a replay path that judges a turn for a kind outside `judges_turn` stops
    // here, so the recheck under the log's lock never skips it.
    assert!(
        judges_turn(event_kind),
        "the replay judges a turn for `{event_kind}`, which is not in TURN_JUDGED_KINDS"
    );
    let Some(&i) = ix.get(&tseq) else {
        return false;
    };
    let t: &Turn = &st.turns[i];
    !t.used && t.seq > after && t.seq < before && judge_words(&t.text, kind, quote).is_ok()
}

/// The field of a message that says that its session was tied on words that do not name the intent.
pub const BY_MEANING: &str = "by_meaning";
/// The field of a message that tied its session and was put into the log of the intent: its number in the workspace log.
pub const CARRIED_FROM: &str = "carried_from";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Turn {
    pub seq: u64,
    pub text: String,
    pub at: String,
    pub used: bool,
    /// What the harness's transcript said about this prompt when it was recorded:
    /// `match`, `differs`, `unparsed` or `absent`. Information only.
    pub transcript: String,
    /// The session the hook saw the message in; empty for an older record.
    pub session: String,
    /// The id the harness gave the prompt; empty for an older record.
    pub prompt: String,
    /// The space and the intent the session worked on when the message was written; empty for an
    /// older record or a session tied to nothing.
    pub space: String,
    pub intent: String,
    /// The count of the workspace log when the message was recorded; zero for an older record.
    pub count: u64,
    /// The session was tied with no words since its message before. Only a log that an
    /// unreleased build wrote holds it: no later build writes it.
    pub mark: bool,
    /// The hook gave the notice with this message: its session works on no intent. Read as
    /// false when absent.
    pub notice: bool,
    /// An earlier turn of the same session id in the same log has `notice` set; for a turn with no
    /// session id, an earlier turn with no session id in that log. Read as false when absent.
    pub after_notice: bool,
    /// The message was recorded by the hook with no session id of the payload, by an engine that
    /// stores the notice's fields: a message with no session id, as opposed to an older record that
    /// carries no session id because that engine stored none.
    pub no_id: bool,
    /// The session carried the conductor mark when the message was recorded.
    pub conductor: bool,
    /// The line had no good seal when a log was taken after a new key was made (`UNSEALED`). It decides nothing new.
    pub unsealed: bool,
    /// The question this message answers, when the human picked it in a question box. Claude wrote it, so it is
    /// never a word of the human: it only says what the answer is about.
    pub asked: String,
    /// The human picked this message in a question box.
    pub picked: bool,
    /// The whole message, when the human sent it with Done from a question page. `text` is then the answers in it.
    #[serde(default)]
    pub sent: String,
    /// The id of the comment, when a session took the message from the thread of a page. Empty for any other message.
    #[serde(default)]
    pub comment: String,
    /// The second in which the human said it, as far as the line tells (`said_when::second_of`).
    #[serde(default)]
    pub said_at: u64,
    /// The second in which it came, which is later for a press that waited.
    #[serde(default)]
    pub came_at: u64,
    /// The thread of the page and the second in which it was sent, for a press or what Done sent, whichever way it came.
    #[serde(default)]
    pub sent_from: Option<(String, u64)>,
    /// The session worked on the intent because of words that do not name it (`intents::by_meaning`).
    #[serde(default)]
    pub by_meaning: bool,
    /// The message tied its session, and goes on in the log of the intent because it names what it is about.
    #[serde(default)]
    pub carried: bool,
}

impl Turn {
    /// The lines around the answers that Done sent, which are not known as the app's.
    pub fn new_lines(&self) -> Vec<String> {
        let sent = crate::words::done::sent_in(&self.sent);
        sent.map(|x| x.new_lines).unwrap_or_default()
    }

    /// Whether the human sent it with Done from a question page.
    pub fn by_done(&self) -> bool {
        !self.sent.is_empty()
    }

    /// Whether a button of a page sent it, taken from its thread or handed over by the app.
    pub fn is_from_page(&self) -> bool {
        self.sent_from.is_some()
    }

    /// Whether both are the same press: one comment, or its message and its comment.
    pub(super) fn is_same_press(&self, other: &Turn) -> bool {
        let is_one = || {
            let (Some((x, at)), Some((y, then))) = (&self.sent_from, &other.sent_from) else {
                return false;
            };
            let words = |t: &Turn| t.text.split_whitespace().collect::<Vec<_>>().join(" ");
            x == y && at.abs_diff(*then) <= SENT_APART && words(self) == words(other)
        };
        let is_comment = self.is_from_thread() && self.comment == other.comment;
        is_comment || (self.is_from_thread() != other.is_from_thread() && is_one())
    }

    /// Whether a session took it from the thread of a page.
    pub fn is_from_thread(&self) -> bool {
        !self.comment.is_empty()
    }

    /// Whether it is a press on a button of the page of a gate, sent from there or copied into the chat.
    pub fn is_press(&self) -> bool {
        crate::words::done::is_press_of(&self.text, &self.sent, self.picked)
    }

    /// What the message is about, for a check of names: its text, with the question it answers before it.
    pub fn about(&self) -> String {
        if !self.picked {
            return self.text.clone();
        }
        [self.asked.as_str(), &self.text].join("\n")
    }
}

/// What the replay of an intent's log leaves: whether the log is whole, the human's messages and which
/// of them decided something, the human-absent flag and the published pages. The gates, verdicts,
/// verifications and the lists of the intent are read from the log's events by `flowcmd::events`.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    pub head_error: Option<String>,
    pub words_approve: Vec<String>,
    pub words_refuse: Vec<String>,
    pub words_harmless: Vec<String>,
    pub event_count: usize,
    pub turns: Vec<Turn>,
    /// How many messages of the human the log holds, recorded or rejected.
    pub human_events: usize,
    /// The workspace log holds a message of the human since the intent was created.
    pub human_elsewhere: bool,
    /// How many events tell of work, and not of the start of the project, a message or the flag.
    pub work_events: usize,
    /// Page name -> (its address, when it was published).
    pub pages: BTreeMap<String, (String, String)>,
    /// What the replay did not take in, one sentence each.
    pub ignored: Vec<String>,
    /// The messages a decision of the registry marked used, with what it was: (decision, thing, hash).
    pub marked_first: BTreeMap<u64, (String, String, String)>,
    /// The human-absent flag.
    pub absent: super::absent::Flag,
    /// The sessions started by another session: their messages move no flag.
    pub absent_nested: std::collections::BTreeSet<String>,
    /// The sessions whose first mark was read.
    pub absent_known: std::collections::BTreeSet<String>,
    /// The log positions of the words the replay took as the human's.
    pub human_words: std::collections::BTreeSet<u64>,
    /// Where the flag moved or was kept: the log position, and whether it is on from there.
    pub absent_moves: BTreeMap<u64, bool>,
    /// Where the newest gate was opened and where the page of each gate was linked.
    pub flow_positions: super::flow::Positions,
    /// The human's messages with the id of a prompt, to know a second delivery of one.
    pub prompts: super::delivered::Delivered,
    /// The lines that a moved message did not know, because a sync put them before it: by the position of the message.
    #[serde(default)]
    pub unknown_to: BTreeMap<u64, Vec<(u64, u64)>>,
    /// The words of the human that said something of the absent flag.
    #[serde(default)]
    pub absent_words: std::collections::BTreeSet<u64>,
    /// When the judge and the absent flag were set.
    #[serde(default)]
    pub settings: Vec<Setting>,
    /// The highest number of each kind of entry the engine numbers.
    pub flow_numbers: super::numbers::Numbers,
}

/// A line that set the judge or the absent flag, and the second of the human's words for it, or of the line itself.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Setting {
    pub of_flag: bool,
    pub second: u64,
}

impl State {
    /// The lines that this line, or the message it names, did not know.
    fn unknown_for(&self, ev: &Value) -> Vec<(u64, u64)> {
        let mut unknown = super::flow::put_before(ev);
        let of = ev["turn"].as_u64().and_then(|t| self.unknown_to.get(&t));
        unknown.extend(of.into_iter().flatten());
        unknown
    }

    /// Whether one of these lines set, kept or ended the absent flag.
    fn absence_set_in(&self, ranges: &[(u64, u64)]) -> bool {
        ranges.iter().any(|(from, to)| {
            self.absent_words.range(from..=to).next().is_some()
                || self.absent_moves.range(from..=to).next().is_some()
        })
    }

    /// The position the human's message must lie after to move the absent flag: the last line that set, kept or
    /// ended it, but for the lines in `hides`, which the message did not know. Zero for a word that moves no flag.
    pub fn absence_before(&self, acts: &[crate::flow::decide::Act], hides: &[(u64, u64)]) -> u64 {
        let moves =
            |a: &crate::flow::decide::Act| matches!(a, crate::flow::decide::Act::SetAbsent { .. });
        if !acts.iter().any(moves) {
            return 0;
        }
        let known = |seq: &&u64| !hides.iter().any(|(from, to)| (from..=to).contains(seq));
        let by_word = self.absent_words.iter().rev().find(known);
        let by_hook = self.absent_moves.keys().rev().find(known);
        by_word.max(by_hook).copied().unwrap_or(0)
    }

    /// Whether the judge or the absent flag, which this act would move, was set again after the human pressed what came as the
    /// message of `turn`. The times say it, on whichever machine each was made. In one second the setting is the newer one.
    pub fn is_set_since(&self, act: &crate::flow::decide::Act, turn: u64) -> bool {
        use crate::flow::decide::Act;
        let of_flag = match act {
            Act::SetAbsent { .. } => true,
            Act::LoosenMode => false,
            _ => return false,
        };
        let is_it = |x: &&Turn| x.seq == turn && x.is_from_page();
        let Some(said) = self.turns.iter().rev().find(is_it) else {
            return false;
        };
        let mut all = self.settings.iter();
        all.any(|s| s.of_flag == of_flag && s.second >= said.said_at)
    }

    /// Whether an act that sets the judge or the absent flag comes too late: the message of `turn` was written before
    /// the setting was made that stands now, but for what it did not know. The other acts of its line count all the same.
    pub fn too_late(
        &self,
        act: &crate::flow::decide::Act,
        turn: u64,
        hides: &[(u64, u64)],
    ) -> bool {
        use crate::flow::decide::Act;
        let one = std::slice::from_ref(act);
        // A press that was read late is older than its place in the log says.
        let is_from_thread = |x: &&Turn| x.seq == turn && x.is_from_thread();
        if self.turns.iter().rev().any(|x| is_from_thread(&x)) && self.is_set_since(act, turn) {
            return true;
        }
        match act {
            Act::LoosenMode => self.flow_positions.after_hiding(one, hides) >= turn,
            Act::SetAbsent { .. } => self.absence_before(one, hides) >= turn,
            _ => false,
        }
    }

    /// One line of information when the factory has been at work and not one message of the human has
    /// been recorded or rejected since the project started: the hook that records them is not loaded.
    pub fn human_turns_note(&self) -> Option<String> {
        if self.work_events > 0 && self.human_events == 0 && !self.human_elsewhere {
            Some(strings::t("sweep_core.events.human_turns_note.1", &[]).to_string())
        } else {
            None
        }
    }
}

pub fn replay(p: &Project) -> R<State> {
    crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
    let log = load_log(p)?;
    let mut st = replay_log_with(&log, &p.policy.human.words());
    derive(p, &mut st);
    Ok(st)
}

/// The pass that runs again over a folded state: `human_elsewhere` from the workspace state, with no read
/// of the workspace log as text.
pub fn derive(p: &Project, st: &mut State) {
    if st.work_events > 0 && st.human_events == 0 {
        st.human_elsewhere = human_elsewhere(p);
    }
}

/// The same, answered from the workspace state a command's context holds.
pub fn derive_human_with(p: &Project, st: &mut State, ws: &WorkspaceState) {
    if st.work_events > 0 && st.human_events == 0 {
        st.human_elsewhere = human_elsewhere_with(p, ws);
    }
}

/// Does the workspace's own log hold a message of the human, recorded or rejected, from the one the
/// creation of the intent in hand used onwards? A session tied to no intent records its messages there,
/// so an intent made on those words holds none in its own log, and the hook that recorded them is
/// loaded all the same. Messages from before the intent was made say nothing of the hook now.
/// Answered from `last_human_seq` and the intent's `created_turn` of the workspace state.
fn human_elsewhere(p: &Project) -> bool {
    if p.workspace_log_path() == p.log_path() || p.intent().is_empty() {
        return false;
    }
    super::memo::peek_workspace(p)
        .map(|ws| ws.human_elsewhere(p.space(), p.intent()))
        .unwrap_or(false)
}

/// `human_elsewhere` from a workspace state in hand.
fn human_elsewhere_with(p: &Project, ws: &WorkspaceState) -> bool {
    if p.workspace_log_path() == p.log_path() || p.intent().is_empty() {
        return false;
    }
    ws.human_elsewhere(p.space(), p.intent())
}

pub fn replay_log(log: &Log) -> State {
    let h = crate::policy::HumanPol::default();
    replay_log_with(log, &h.words())
}

/// The replay of a log as a fold over its events: events appended later extend it, and `derive` runs on a
/// copy of the folded state.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Fold {
    pub st: State,
    /// The log position of a message -> its place in `st.turns`.
    turn_ix: HashMap<u64, usize>,
}

impl Fold {
    pub fn new(words: &Words) -> Fold {
        Fold {
            st: State {
                words_approve: words.approve.clone(),
                words_refuse: words.refuse.clone(),
                words_harmless: words.harmless.clone(),
                ..Default::default()
            },
            turn_ix: HashMap::new(),
        }
    }

    /// Take the events after the ones folded. The state is what a fold over all of them gives.
    pub fn extend(&mut self, events: &[Value]) {
        for ev in events {
            self.take(ev);
        }
    }

    /// The state the fold gives, before the derived pass.
    pub fn into_state(self) -> State {
        self.st
    }

    /// A copy of the state the fold gives, for the derived pass to work on.
    pub fn state(&self) -> State {
        self.st.clone()
    }

    fn take(&mut self, ev: &Value) {
        self.st.event_count += 1;
        let kind = ev["kind"].as_str().unwrap_or("");
        let name = Name::of(kind);
        self.count(kind, name);
        match name {
            Some(Name::Human(name)) => self.human(name, ev),
            Some(Name::Flow(name)) => self.flow(name, ev),
            // They use no message and decide nothing.
            Some(
                Name::Verify(_)
                | Name::Spaces(_)
                | Name::Hooks(_)
                | Name::Duties(_)
                | Name::Checks(_)
                | Name::Sync(_)
                | Name::RuleFiles(_)
                | Name::OldRun(_)
                | Name::Past(_),
            )
            | None => {}
        }
        self.st.flow_positions.take(ev);
        self.st.flow_numbers.take(ev);
    }

    /// Whether the line is one of the human's or work of the factory. A line of the lead's tools, of the state folder,
    /// of a joined log or of the rule files is neither (`LEAD_KINDS`). One of a kind that this engine does not know is work.
    fn count(&mut self, kind: &str, name: Option<Name>) {
        match name {
            Some(Name::Human(Human::Turn | Human::TurnRejected)) => self.st.human_events += 1,
            Some(
                Name::Human(
                    Human::HeadAccept
                    | Human::AbsentSession
                    | Human::AbsentSet
                    | Human::AbsentStay
                    | Human::AbsentRelease
                    | Human::AbsentRefused,
                )
                | Name::Flow(Flow::Begun)
                | Name::Spaces(Spaces::ProjectInit)
                | Name::Hooks(_)
                | Name::Duties(_)
                | Name::Checks(_)
                | Name::Sync(_)
                | Name::RuleFiles(_),
            ) => {}
            None if kind.starts_with("absent.") => {}
            Some(
                Name::Human(Human::MessageUsed)
                | Name::Flow(_)
                | Name::Verify(_)
                | Name::Spaces(_)
                | Name::OldRun(_)
                | Name::Past(_),
            )
            | None => self.st.work_events += 1,
        }
    }

    fn human(&mut self, name: Human, ev: &Value) {
        let of_turn = ev["turn"].as_u64().and_then(|t| self.turn_ix.get(&t));
        let of_turn = of_turn.copied();
        let st = &mut self.st;
        match name {
            Human::Turn => self.message(ev),
            // The newer word about the absence stays: a moved line does not change what the lines set that a sync put
            // before it. Its message is used all the same.
            Human::AbsentSet | Human::AbsentStay | Human::AbsentRelease
                if st.absence_set_in(&st.unknown_for(ev)) =>
            {
                if let Some(i) = of_turn {
                    st.turns[i].used = true;
                }
            }
            Human::AbsentSession | Human::AbsentSet | Human::AbsentStay | Human::AbsentRelease => {
                let (seq, at) = place_of(ev);
                super::absent::replay(st, &self.turn_ix, ev, seq, at);
                if st.absent_moves.contains_key(&seq) {
                    let second = of_turn.map(|i| st.turns[i].said_at);
                    let second = second.or_else(|| super::said_when::second_of(ev));
                    st.settings.push(Setting {
                        of_flag: true,
                        second: second.unwrap_or(0),
                    });
                }
            }
            // A decision of the registry, a tie or a move marked the message used in its own log.
            Human::MessageUsed => {
                if let Some(i) = of_turn {
                    let sv = |k: &str| ev[k].as_str().unwrap_or("").to_string();
                    if !st.turns[i].used {
                        st.marked_first
                            .insert(st.turns[i].seq, (sv("decision"), sv("thing"), sv("hash")));
                    }
                    st.turns[i].used = true;
                }
            }
            // The one without a message says of its own log that it was taken, and the message lies elsewhere.
            Human::HeadAccept if ev["turn"].is_null() => {}
            Human::HeadAccept => {
                let tseq = ev["turn"].as_u64().unwrap_or(0);
                let quote = ev["quote"].as_str().unwrap_or("");
                let (seq, _) = place_of(ev);
                let ix = &self.turn_ix;
                if decision_turn_ok("head.accept", st, ix, tseq, 0, seq, quote, Decide::Approve) {
                    st.turns[ix[&tseq]].used = true;
                }
            }
            Human::TurnRejected | Human::AbsentRefused => {}
        }
    }

    fn message(&mut self, ev: &Value) {
        let (seq, at) = place_of(ev);
        let st = &mut self.st;
        let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.turn_ix.insert(seq, st.turns.len());
        let hides = super::flow::put_before(ev);
        if !hides.is_empty() {
            st.unknown_to.insert(seq, hides);
        }
        // A turn recorded with a wrapper that marks text written by a program or another session
        // (an older build recorded some) can never decide anything.
        let machine = crate::words::host::recorded_text_is_host(&sv("text"));
        // One prompt that two hooks delivered is one message: the second line decides nothing.
        let again = st.prompts.is_again(ev);
        let (text, sent) = crate::words::done::words_of(ev);
        st.turns.push(Turn {
            seq,
            text,
            at: at.to_string(),
            used: machine || again,
            transcript: sv("transcript"),
            session: sv("session"),
            prompt: sv("prompt_id"),
            space: sv("space"),
            intent: sv("intent"),
            count: ev["count"].as_u64().unwrap_or(0),
            mark: ev["mark"].as_bool().unwrap_or(false),
            notice: ev["notice"].as_bool().unwrap_or(false),
            after_notice: ev["after_notice"].as_bool().unwrap_or(false),
            no_id: sv("session").is_empty() && ev.get("notice").is_some_and(|n| n.is_boolean()),
            conductor: ev["conductor"].as_bool().unwrap_or(false),
            unsealed: ev[UNSEALED] == true,
            asked: crate::words::host::question_of(ev),
            picked: ev["picked"].is_array(),
            sent,
            comment: match &ev[FROM_THREAD]["comment"] {
                Value::String(id) => id.clone(),
                _ => String::new(),
            },
            said_at: super::said_when::second_of(ev).unwrap_or(0),
            came_at: super::said_when::came_at(ev).unwrap_or(0),
            sent_from: super::said_when::sent_from(ev),
            by_meaning: ev[BY_MEANING] == true,
            carried: ev[CARRIED_FROM].is_u64(),
        });
        // Two machines can read one press, and a word can name either line. It counts as on the first.
        if let (true, Some((copy, before))) = (again, st.turns.split_last()) {
            if let Some(first) = before.iter().position(|t| t.is_same_press(copy)) {
                self.turn_ix.insert(seq, first);
            }
        }
        super::absent::replay_turn(st, seq);
    }

    fn flow(&mut self, name: Flow, ev: &Value) {
        match name {
            Flow::PagePublished => {
                let (name, url) = (ev["name"].as_str(), ev["url"].as_str());
                let (name, url) = (name.unwrap_or(""), url.unwrap_or(""));
                if !name.is_empty() && !url.is_empty() {
                    let linked = (url.to_string(), place_of(ev).1.to_string());
                    self.st.pages.insert(name.to_string(), linked);
                }
            }
            Flow::WordRecorded => self.word(ev),
            Flow::ModeSet => self.st.settings.push(Setting {
                of_flag: false,
                second: super::said_when::second_of(ev).unwrap_or(u64::MAX),
            }),
            // Where the gates stand say `flow_positions`, and the rest is read by `decode`.
            Flow::Begun
            | Flow::GateOpened
            | Flow::ListShown
            | Flow::ChangeFiled
            | Flow::ReminderGiven
            | Flow::DecisionAdded
            | Flow::EntryRedone
            | Flow::PolicyNoticed
            | Flow::VerdictAsked
            | Flow::VerdictGiven
            | Flow::VerdictRefused
            | Flow::CleanupAdded
            | Flow::CleanupRemoved
            | Flow::CleanupStays => {}
        }
    }

    fn word(&mut self, ev: &Value) {
        let (seq, at) = place_of(ev);
        let st = &mut self.st;
        let sv = |k: &str| ev.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        // One human turn, with every act it carried. The command stored the position the turn must
        // lie after (the page of the gate, or the opening of the list it answers); a line with none
        // counts for nothing.
        let tseq = ev["turn"].as_u64().unwrap_or(0);
        // The log itself says where the page was linked and the list was shown: a line that names
        // an earlier position counts no more than one that names the right one.
        let acts = super::flow::acts_in(ev);
        let unknown = st.unknown_for(ev);
        // An act that comes too late is passed over alone, as the deciding function does.
        let mut in_time = acts.clone();
        in_time.retain(|a| !st.too_late(a, tseq, &unknown));
        let after = ev["after"]
            .as_u64()
            .unwrap_or(u64::MAX)
            .max(st.flow_positions.after_hiding(&in_time, &unknown));
        let some_left = acts.is_empty() || !in_time.is_empty();
        let (quote, judged) = (sv("quote"), sv("judged"));
        let by_id = super::flow::are_by_id(&acts);
        if some_left
            && decision_turn_ok(
                "word.recorded",
                st,
                &self.turn_ix,
                tseq,
                after,
                seq,
                judged_part(&quote, &judged, by_id),
                super::flow::decide_of(&acts),
            )
        {
            let turn = &mut st.turns[self.turn_ix[&tseq]];
            turn.used = true;
            let (session, second) = (turn.session.clone(), turn.said_at);
            let is_press = turn.is_from_thread();
            st.human_words.insert(seq);
            st.flow_positions.counted(tseq, &in_time, &unknown);
            // "Absent" and "back" in a word move the one flag the typed command moves.
            if let Some(on) = super::flow::absent_of(ev) {
                let moves = |a: &crate::flow::decide::Act| {
                    matches!(a, crate::flow::decide::Act::SetAbsent { .. })
                };
                // Of a press the times were asked already, and a sync can put older settings before it.
                let is_late = !is_press && st.absence_set_in(&unknown);
                if in_time.iter().any(moves) && !is_late {
                    super::absent::by_word(st, on, session, seq, at);
                }
                st.absent_words.insert(seq);
                st.settings.push(Setting {
                    of_flag: true,
                    second,
                });
            }
        } else {
            st.ignored.push(strings::t(
                "flowcmd.word.ignored",
                &[("seq", &seq.to_string())],
            ));
        }
    }
}

/// The position of a line and its time.
fn place_of(ev: &Value) -> (u64, &str) {
    let seq = ev["seq"].as_u64().unwrap_or(0);
    (seq, ev["at"].as_str().unwrap_or(""))
}

pub fn replay_log_with(log: &Log, words: &Words) -> State {
    let mut f = Fold::new(words);
    f.st.chain_ok = log.chain_ok;
    f.st.chain_error = log.chain_error.clone();
    f.st.head_error = log.head_error.clone();
    f.extend(&log.events);
    f.into_state()
}

/// Refuse when the log's hash chain is broken.
pub fn require_chain(p: &Project) -> R<State> {
    let st = replay(p)?;
    require_sound(&st)?;
    Ok(st)
}

/// The refusal of `require_chain` for a state already folded (asked of a command's context).
pub fn require_sound(st: &State) -> R<()> {
    refuse_unsound(
        Place::Intent,
        st.chain_ok,
        st.chain_error.as_deref(),
        st.head_error.as_deref(),
    )
}

/// The recheck of a decision's message under the log's lock, just before the decision's event is
/// written: a decision of the log judged the message free before it took the lock, and a `message.used`
/// mark of a registry decision (a creation, a switch) may have been written since, which would leave
/// the event ignored on replay while the command prints it done. The events
/// of the registry's own decisions name their log and are exempt: their mark and their event are one
/// step under the lock they hold.
pub(crate) fn refuse_used_message(log: &Log, items: &[(String, Value)]) -> R<()> {
    let mut replayed: Option<State> = None;
    for (kind, data) in items {
        if !judges_turn(kind) || data.get("log").is_some() {
            continue;
        }
        let Some(turn) = data["turn"].as_u64() else {
            continue;
        };
        // A decision of this log that already used the turn is found by the replay of the log as loaded
        // under the lock: the check and the append are one step.
        let st = replayed.get_or_insert_with(|| replay_log(log));
        if st.turns.iter().any(|t| t.seq == turn && t.used) {
            return Err(crate::refusal::from_key("decisions.quote_used", &[]));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::seal::event_hash;
    use serde_json::json;

    fn ev(seq: u64, prev: &str, kind: &str, extra: Value) -> Value {
        let mut m = extra.as_object().cloned().unwrap_or_default();
        m.insert("seq".into(), json!(seq));
        m.insert("at".into(), json!("2026-01-01T00:00:00Z"));
        m.insert("kind".into(), json!(kind));
        m.insert("prev".into(), json!(prev));
        let h = event_hash("k", prev, &m);
        m.insert("h".into(), json!(h));
        Value::Object(m)
    }

    fn log_of(items: &[(&str, Value)]) -> Log {
        let mut events = Vec::new();
        let mut prev = String::new();
        for (i, (k, d)) in items.iter().enumerate() {
            let e = ev(i as u64 + 1, &prev, k, d.clone());
            prev = e["h"].as_str().unwrap().to_string();
            events.push(e);
        }
        Log {
            events,
            chain_ok: true,
            chain_error: None,
            head_error: None,
            last_hash: prev,
            valid_len: 0,
            file_len: 0,
        }
    }

    fn replay_log(log: &Log) -> State {
        let h = crate::store::HumanPol::default();
        replay_log_with(log, &h.words())
    }

    /// A line of the one flow's word: a turn, its quote, the position it must lie after, one approval.
    fn word_line(turn: u64, quote: &str, after: u64, gate: &str) -> (&'static str, Value) {
        let act = json!({"act": "approve_gate", "gate": gate, "except": []});
        (
            "word.recorded",
            json!({"turn": turn, "quote": quote, "after": after, "acts": [act]}),
        )
    }

    #[test]
    fn a_word_counts_only_from_a_later_unused_turn_that_holds_the_quote() {
        let log = log_of(&[
            ("human.turn", json!({"text":"I approve it early"})),
            (
                "gate.opened",
                json!({"gate":"plan","gate_kind":"design","snapshot":[],"shown":[]}),
            ),
            ("page.published", json!({"name":"gate-plan","url":"u"})),
            // From before the page, then words that are not in the message, then a turn that is none.
            word_line(1, "I approve it early", 2, "plan"),
            ("human.turn", json!({"text":"I approve the plan."})),
            word_line(5, "I approve everything", 2, "plan"),
            word_line(2, "I approve the plan", 0, "plan"),
            word_line(99, "I approve the plan", 0, "plan"),
            word_line(5, "I approve the plan", 2, "plan"),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.human_words.iter().copied().collect::<Vec<_>>(), [9]);
        assert_eq!(st.ignored.len(), 4, "{:?}", st.ignored);
        assert!(!st.turns[0].used && st.turns[1].used);
    }

    #[test]
    fn a_turn_makes_one_word_and_no_second() {
        let opened = |gate: &str| {
            let line = json!({"gate":gate,"gate_kind":"design","snapshot":[],"shown":[]});
            ("gate.opened", line)
        };
        let log = log_of(&[
            opened("a"),
            ("page.published", json!({"name":"gate-a","url":"u"})),
            opened("b"),
            ("page.published", json!({"name":"gate-b","url":"u"})),
            ("human.turn", json!({"text":"I approve it"})),
            word_line(5, "I approve it", 0, "a"),
            word_line(5, "I approve it", 0, "b"),
        ]);
        let st = replay_log(&log);
        assert_eq!(st.human_words.iter().copied().collect::<Vec<_>>(), [6]);
        assert_eq!(st.ignored.len(), 1);
    }

    #[test]
    fn a_simulated_word_counts_for_nothing_with_or_without_a_run() {
        let simulated = |turn: Option<u64>| {
            let act = json!({"act": "approve_gate", "gate": "plan", "except": []});
            let mut line =
                json!({"simulated": true, "run": "run-1", "quote": "", "after": 0, "acts": [act]});
            if let Some(turn) = turn {
                line["turn"] = json!(turn);
            }
            ("word.recorded", line)
        };
        let log = log_of(&[
            ("human.turn", json!({"text":"Tell me about the plan"})),
            (
                "testmode.grant",
                json!({"run":"run-1","turn":1,"quote":"Tell me about the plan"}),
            ),
            ("run.start", json!({"run":"run-1"})),
            simulated(None),
            simulated(Some(1)),
        ]);
        let st = replay_log(&log);
        assert!(st.human_words.is_empty(), "{:?}", st.human_words);
        assert!(st.ignored.len() >= 2, "{:?}", st.ignored);
    }
}
