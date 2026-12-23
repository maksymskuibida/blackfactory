//! The facts of a run of the old flow, read from its log and nothing else.
//!
//! The old log is JSON lines. This reader folds the few things a migration needs: what the human
//! approved last for each id (the copy in the log, never the record file, which an open amendment edits
//! in place), what the judge changed after that, the decisions with their quotes, the answers, the rules, the
//! human's findings with what became of each, the steps that wait for the human, and which units landed. It is
//! self-contained on purpose: it does not use the fold of the old engine, so the old engine's code can be deleted. It writes nothing, and a line it cannot read is counted and
//! skipped, never a failure.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::BufRead;

/// How the old log marks an act of the judge.
const JUDGE: &str = "judge";

/// An approval that was the human's.
const HUMAN: &str = "human";

/// The hash of a record that did not exist when it was approved.
const MISSING: &str = "missing";

/// The id the old engine approved the file of the idea under. The log holds its hash and its title, no text.
pub const IDEA_FILE: &str = "idea.md";

/// The gate of one checkpoint's step, the only one that does not show its whole stage.
const STEP_GATE: &str = "checkpoint-step";

/// The state of a finding of the human that a fix took and no review has judged since.
pub const ANSWERED: &str = "answered";

/// The state of a finding of the human that only the judge accepted.
pub const SETTLED_BY_JUDGE: &str = "settled by judge";

/// The last event of the log.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Head {
    pub seq: u64,
    pub at: String,
    pub hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LogInfo {
    pub events: u64,
    pub unreadable_lines: u64,
    pub first_kind: String,
    pub head: Head,
    pub kinds: BTreeMap<String, u64>,
}

/// One text of an id as it was approved, or that it was taken away.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Text {
    /// `gate:<round>` or `amend:<id>`.
    pub source: String,
    /// `human` or `judge`.
    pub by: String,
    pub seq: u64,
    pub at: String,
    pub hash: String,
    /// The approval left the id out or removed its record, so there is no text from here on.
    pub removed: bool,
    pub record: Option<Value>,
}

impl Text {
    fn of(entry: &Approved, by: &str) -> Text {
        Text {
            source: entry.source.clone(),
            by: by.into(),
            seq: entry.seq,
            at: entry.at.clone(),
            hash: entry.hash.clone(),
            removed: entry.hash == MISSING,
            record: entry.record.clone(),
        }
    }

    /// Whether both say the same. The hash depends on the order of the fields, so equal records are enough.
    fn same(&self, other: &Text) -> bool {
        self.removed == other.removed
            && (self.removed
                || (!self.hash.is_empty() && self.hash == other.hash)
                || (self.record.is_some() && self.record == other.record))
    }
}

/// An approval of the human that left the text as it was.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Confirmed {
    pub source: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub turn: Option<u64>,
}

/// What the human last approved for one id. `source`, `seq`, `at`, `quote` and `turn` are those of the approval
/// that last changed the text the human approved. An amendment approves every record it was read with, also those
/// it left as they were, so a later approval alone says nothing of a newer text.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Approved {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// `gate:<round>` or `amend:<id>`.
    pub source: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub turn: Option<u64>,
    pub hash: String,
    /// The record as the human approved it, from the log. Absent for an entry that is only a file hash.
    pub record: Option<Value>,
    /// The last approval of the human since then that left the text as it was.
    pub confirmed_by: Option<Confirmed>,
    /// The id this checkpoint had before an amendment gave it another number. They are one checkpoint.
    pub renumbered_from: String,
    /// Every approved text of the id, oldest first, those of the judge too.
    pub texts: Vec<Text>,
}

/// A change the judge approved while the human was away, to an id after the human last approved it, or to an
/// id the human never approved. It is no word of the human, so it stands beside their entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct JudgedChange {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub amend: String,
    /// Always `judge`.
    pub by: String,
    pub seq: u64,
    pub at: String,
    /// The amendment took the record away.
    pub removed: bool,
    /// The human said later that they saw it. Seen is not approved.
    pub seen: bool,
    pub record: Option<Value>,
    /// As in [`Approved`].
    pub renumbered_from: String,
    /// Every approved text of the id, oldest first.
    pub texts: Vec<Text>,
}

/// An approved id that a later approval of the human left out: a later round of the same stage, or an amendment
/// that removed it. One that only the judge had approved is here too, and `approved_by` names that amendment.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Dropped {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub approved_by: String,
    /// The gate round, or `amend:<id>`.
    pub left_out_by: String,
    pub seq: u64,
    /// The id under which this checkpoint goes on, when an amendment only gave it another number.
    pub renumbered_to: String,
    /// Every approved text of the id, oldest first. The last one says that it was taken away.
    pub texts: Vec<Text>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateFact {
    pub gate: String,
    pub stage: String,
    pub round: u64,
    /// `opened`, `approved`, `rejected`, `skipped`, or `simulated`: an approval of a test run, which no human
    /// gave and which approves nothing here.
    pub event: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub items: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Edit {
    pub id: String,
    pub how: String,
    pub record: Value,
    pub was: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Amendment {
    pub amend: String,
    pub title: String,
    /// `open`, `approved` or `withdrawn`.
    pub state: String,
    pub opened_at: String,
    pub last_at: String,
    pub ids: Vec<String>,
    /// Every id its approval covered, also those it left as they were.
    pub covers: Vec<String>,
    /// The edits an open amendment has already put into the record files and the human has not approved.
    pub pending: Vec<Edit>,
}

/// An event that carries the human's words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Decision {
    /// `intent` or `workspace`: the log it was read from.
    pub log: String,
    pub kind: String,
    pub seq: u64,
    pub at: String,
    pub quote: String,
    pub turn: Option<u64>,
    /// The whole message of the human that held the quote, when its turn is in the same log.
    pub words: String,
    /// The ids and names the event is about.
    pub about: Map<String, Value>,
}

/// An answered question. The log holds the message the human typed, which is often one word; what they
/// picked stands in the question's own record file, and is read from there.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Answer {
    pub question: String,
    pub seq: u64,
    pub at: String,
    pub turn: Option<u64>,
    pub words: String,
    /// The question as it was asked.
    pub title: String,
    /// What was told with the question.
    pub context: String,
    /// The key or keys of the options picked, as the record holds them.
    pub choice: String,
    /// The text of each option picked.
    pub chosen: Vec<String>,
    /// What the human wrote beside or instead of the options.
    pub other: String,
    /// The note kept with the answer.
    pub note: String,
    /// The question's record file is gone or cannot be read, so what was asked and picked is not known here.
    pub record_missing: bool,
}

/// A rule the human accepted, declined or retired, or one that was proposed and never decided.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Rule {
    pub id: String,
    pub space: String,
    /// `accepted`, `declined`, `retired` or `proposed`. A proposal with a quote is a correction of the human.
    pub how: String,
    pub text: String,
    pub layer: String,
    pub quote: String,
    /// The whole message of the human that held the quote.
    pub words: String,
    /// What the human said that the rule was proposed from, and the whole message. Empty when a review's
    /// findings led to it, and for a rule nobody decided, whose `quote` and `words` say it.
    pub from_quote: String,
    pub from_words: String,
    pub at: String,
}

/// A message of the human for this run that never reached its log. The old engine kept it in its spool, and
/// the new engine writes nothing to an old log, so this is the only place that has it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unrecorded {
    #[serde(skip)]
    pub spool: String,
    pub at: String,
    pub words: String,
    /// Whether the engine's seal on the message holds. Without it the words may not be the human's.
    pub sealed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Finding {
    pub checkpoint: String,
    pub round: u64,
    pub index: u64,
    /// `r<round>.<index>`, as the old engine names it.
    pub id: String,
    pub wording: String,
    pub severity: String,
    pub quote: String,
    pub turn: Option<u64>,
    /// `open`, `resolved`, `settled`, `settled by judge`, `answered` or `fixed`. The rule is in `finding_state`.
    pub state: String,
    pub state_seq: Option<u64>,
    /// `accepted` or `declined`, where the finding was settled.
    pub fate: String,
    /// Why it was settled or resolved, as the log has it.
    pub reason: String,
    /// Whether it still has to be dealt with: it is `open`, `answered` or `settled by judge`.
    pub still_work: bool,
}

/// Whether a finding of the human in this state still has to be dealt with.
pub fn still_work(state: &str) -> bool {
    matches!(state, "open" | ANSWERED | SETTLED_BY_JUDGE)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Unit {
    pub unit: String,
    pub checkpoint: String,
    pub repo: String,
    pub branch: String,
    pub path: String,
    pub merge: String,
    /// The folder of `path` is not on this machine, so there is nothing of it to take away.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub path_gone: bool,
    /// The commit its landing ended at.
    pub tip: String,
    /// Whether a main branch holds that commit: `yes`, `no` or `unknown`, and empty for a unit that has not
    /// landed. To land is to be merged into the branch of a checkpoint, which may never have been merged itself.
    /// A `no` can be wrong for work that was squashed or picked onto the main branch as another commit.
    pub on_main: String,
    /// What says so: the main branches that hold it, `git` when none does, or `log` when the old engine
    /// recorded the merge and git does not know the commit here.
    pub on_main_by: String,
    /// Why it was parked, while it is.
    pub reason: String,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Units {
    pub landed: Vec<Unit>,
    pub started_not_landed: Vec<Unit>,
    pub parked: Vec<Unit>,
    pub approved_never_started: Vec<String>,
    pub started_not_approved: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Checkpoints {
    pub closed: Vec<String>,
    pub open: Vec<String>,
    pub not_started: Vec<String>,
    /// Those the old engine merged into the main branch.
    pub merged: Vec<String>,
    /// What the checkpoints the human approved ask of them. A step that only the judge approved is in no such
    /// record: it stands under `changed_by_judge`.
    pub human_steps: Vec<HumanStep>,
}

/// A checkpoint at which the run stops for the human.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HumanStep {
    pub checkpoint: String,
    pub title: String,
    /// `closed`, `open` or `not_started`: the state of the checkpoint.
    pub state: String,
    /// What the human does there. Empty for a stop that names no step.
    pub step: String,
    /// Why the run stops there.
    pub why: String,
    /// The gate of this step, when the human approved its latest round and the step is still the one it showed.
    /// Empty while a later round waits or was turned down.
    pub approved_by: String,
}

impl HumanStep {
    /// Whether it still waits for the human.
    pub fn waits(&self) -> bool {
        self.approved_by.is_empty() && self.state != "closed"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    pub name: String,
    pub url: String,
    pub at: String,
}

/// A verdict of the judge, made while the human was away.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Judged {
    /// The kind of the event: `amend.judge`, `finding.judge` or `release.judge`.
    pub kind: String,
    /// What it judged: an amendment, a unit or a checkpoint.
    pub subject: String,
    pub verdict: String,
    pub reasons: Vec<String>,
    /// Whether the human said later that they saw it.
    pub seen: bool,
    pub seq: u64,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Facts {
    pub run: String,
    pub log: LogInfo,
    pub approved: Vec<Approved>,
    pub changed_by_judge: Vec<JudgedChange>,
    /// The approvals of test runs that were left out, because no human gave them.
    pub simulated_approvals: u64,
    pub dropped: Vec<Dropped>,
    pub gates: Vec<GateFact>,
    pub amendments: Vec<Amendment>,
    pub decisions: Vec<Decision>,
    pub answers: Vec<Answer>,
    pub rules: Vec<Rule>,
    /// What stands in the old rule files and in no log.
    pub by_hand: Vec<super::by_hand::ByHand>,
    /// Names for the lines of both logs that cannot be read, and for the texts of rule files that cannot be had here.
    /// What they held is not in these facts.
    pub unread: Vec<Unread>,
    pub findings: Vec<Finding>,
    pub units: Units,
    pub checkpoints: Checkpoints,
    pub pages: Vec<Page>,
    pub judged: Vec<Judged>,
    /// The last event about the absent flag: `set`, `released` or empty.
    pub absent: String,
    /// The messages of the human that never reached the log.
    pub unrecorded: Vec<Unrecorded>,
    /// The spool ids of the messages the logs hold: such a message is no unrecorded one.
    #[serde(skip)]
    pub held: BTreeSet<String>,
    /// The whole record of each answered question, by its id ([`super::questions`]).
    #[serde(skip)]
    pub questions: BTreeMap<String, Value>,
}

/// Something of the old run that cannot be read. An item of the new files that names it says that somebody looked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unread {
    pub id: String,
    /// `line` of a log, `file` for a rule file, `gone` for one that is not there, or `put_back` for a text the engine put back.
    pub what: String,
    /// The log, or the rule file.
    pub place: String,
    /// The number of the line in the file of the log, or of the event that says what was put back.
    pub line: u64,
}

impl Unread {
    fn line(log: &str, line: u64) -> Unread {
        Unread {
            id: format!("{log}-log-line-{line}"),
            what: "line".into(),
            place: log.into(),
            line,
        }
    }

    pub fn source(x: &super::by_hand::Source) -> Unread {
        let layer = x.file.trim_start_matches("rules/").trim_end_matches(".md");
        match x.put_back {
            Some(n) => Unread {
                id: format!("put-back-{n}"),
                what: "put_back".into(),
                place: x.file.clone(),
                line: n,
            },
            None => Unread {
                id: format!("rule-file-{layer}"),
                what: if x.gone { "gone" } else { "file" }.into(),
                place: x.file.clone(),
                line: 0,
            },
        }
    }
}

/// Hand each line of a log to `each`, or `None` for a line that is not text. A log is read to its end: one
/// bad byte must not hide what the human said after it.
fn each_line(log: impl BufRead, mut each: impl FnMut(Option<&str>)) {
    for line in log.split(b'\n').map_while(Result::ok) {
        each(std::str::from_utf8(&line).ok());
    }
}

/// Read a log from lines. `workspace` is the workspace log, read only for the decisions that name this
/// intent or none.
pub fn read(
    run: &str,
    intent_log: impl BufRead,
    workspace_log: Option<impl BufRead>,
    intent: &str,
) -> Facts {
    let mut f = Folder::new(run);
    let mut at = 0;
    each_line(intent_log, |line| {
        at += 1;
        let before = f.facts.log.unreadable_lines;
        match line {
            Some(line) => f.line(line),
            None => f.facts.log.unreadable_lines += 1,
        }
        if f.facts.log.unreadable_lines > before {
            f.facts.unread.push(Unread::line("intent", at));
        }
    });
    if let Some(w) = workspace_log {
        let mut at = 0;
        each_line(w, |line| {
            at += 1;
            let read = line.is_some_and(|line| f.workspace_line(line, intent));
            if !read {
                f.facts.unread.push(Unread::line("workspace", at));
            }
        });
    }
    f.finish()
}

struct Opened {
    stage: String,
    round: u64,
    /// The event that opened it. What it shows is what was there then.
    seq: u64,
    /// The checkpoint, for the gate of its step.
    about: String,
    snapshot: Vec<(String, String, Option<Value>, String)>, // id, hash, record, title
}

/// The latest gate of a checkpoint's step, and the checkpoint as it showed it.
struct StepGate {
    gate: String,
    approved: bool,
    hash: String,
    record: Option<Value>,
}

struct HumanFinding {
    checkpoint: String,
    round: u64,
    index: u64,
    wording: String,
    severity: String,
    quote: String,
    turn: Option<u64>,
}

/// The fix that is at work: its checkpoint and the findings it takes (round, index). The old engine had one
/// at a time.
struct Fix {
    checkpoint: String,
    ids: Vec<(u64, u64)>,
    /// The next review has to say whether the fix met them.
    confirm: bool,
}

/// The event that settled or resolved a finding.
#[derive(Clone)]
struct Settled {
    seq: u64,
    fate: String,
    reason: String,
}

struct Folder {
    facts: Facts,
    turns: HashMap<u64, String>,
    workspace_turns: HashMap<u64, String>,
    // (space, id) -> a rule as it was proposed
    proposed: BTreeMap<(String, String), Rule>,
    opened: BTreeMap<String, Opened>,
    // id -> what the human approved last
    approved: BTreeMap<String, Approved>,
    // id -> every text approved for it, oldest first
    texts: BTreeMap<String, Vec<Text>>,
    // id -> the last event that says that its record was there
    there: BTreeMap<String, u64>,
    // checkpoint -> the latest gate of its step
    steps: BTreeMap<String, StepGate>,
    // the number of a checkpoint that is there -> the one it had before
    number_before: BTreeMap<String, String>,
    // the number of a checkpoint that is gone -> the one it goes on under
    number_after: BTreeMap<String, String>,
    // id -> what the judge approved after that
    judged_changes: BTreeMap<String, JudgedChange>,
    // ids an amendment approved before their record was written, with that approval and, when it was the judge's,
    // its amendment
    promised: BTreeMap<String, (Approved, Option<String>)>,
    // the hash of a record -> the record, from every place of the log that has both
    known: HashMap<String, Value>,
    // stage -> ids shown in any opened round of it
    shown: BTreeMap<String, BTreeSet<String>>,
    amends: BTreeMap<String, Amendment>,
    human: Vec<HumanFinding>,
    resolved: HashMap<(String, u64, u64), Settled>,
    settled: HashMap<(String, u64, u64), Settled>,
    settled_by_judge: HashMap<(String, u64, u64), Settled>,
    fix: Option<Fix>,
    // a finding a fix took -> what became of it, and the event that says so
    fixed: HashMap<(String, u64, u64), (&'static str, u64)>,
    unit_last: BTreeMap<String, Unit>,
    unit_state: BTreeMap<String, &'static str>,
    ck_seen: BTreeSet<String>,
    ck_closed: BTreeSet<String>,
    ck_merged: BTreeSet<String>,
    pages: BTreeMap<String, Page>,
}

fn s(ev: &Value, k: &str) -> String {
    ev.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn n(ev: &Value, k: &str) -> Option<u64> {
    match ev.get(k) {
        Some(Value::Number(x)) => x.as_u64(),
        Some(Value::String(t)) => t.trim().parse().ok(),
        _ => None,
    }
}

/// The ids of a number-ordered name, so `U-9` sorts before `U-10`.
fn natural(id: &str) -> (String, u64, String) {
    match id.rsplit_once('-') {
        Some((p, num)) => match num.parse::<u64>() {
            Ok(v) => (p.to_string(), v, String::new()),
            Err(_) => (id.to_string(), 0, String::new()),
        },
        None => (id.to_string(), 0, String::new()),
    }
}

impl Folder {
    fn new(run: &str) -> Folder {
        Folder {
            facts: Facts {
                run: run.to_string(),
                ..Facts::default()
            },
            turns: HashMap::new(),
            workspace_turns: HashMap::new(),
            proposed: BTreeMap::new(),
            opened: BTreeMap::new(),
            approved: BTreeMap::new(),
            texts: BTreeMap::new(),
            there: BTreeMap::new(),
            steps: BTreeMap::new(),
            number_before: BTreeMap::new(),
            number_after: BTreeMap::new(),
            judged_changes: BTreeMap::new(),
            promised: BTreeMap::new(),
            known: HashMap::new(),
            shown: BTreeMap::new(),
            amends: BTreeMap::new(),
            human: Vec::new(),
            resolved: HashMap::new(),
            settled: HashMap::new(),
            settled_by_judge: HashMap::new(),
            fix: None,
            fixed: HashMap::new(),
            unit_last: BTreeMap::new(),
            unit_state: BTreeMap::new(),
            ck_seen: BTreeSet::new(),
            ck_closed: BTreeSet::new(),
            ck_merged: BTreeSet::new(),
            pages: BTreeMap::new(),
        }
    }

    fn line(&mut self, line: &str) {
        if line.trim().is_empty() {
            return;
        }
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            self.facts.log.unreadable_lines += 1;
            return;
        };
        if !ev.is_object() {
            self.facts.log.unreadable_lines += 1;
            return;
        }
        self.event(&ev);
    }

    /// Take a line of the workspace log in, and say whether it could be read.
    fn workspace_line(&mut self, line: &str, intent: &str) -> bool {
        if line.trim().is_empty() {
            return true;
        }
        let Some(ev) = serde_json::from_str::<Value>(line)
            .ok()
            .filter(Value::is_object)
        else {
            return false;
        };
        let kind = s(&ev, "kind");
        let seq = n(&ev, "seq").unwrap_or(0);
        self.rule(&ev, &kind);
        if kind == "human.turn" {
            self.facts.held.insert(s(&ev, "spool"));
            self.workspace_turns.insert(seq, s(&ev, "text"));
            return true;
        }
        let quote = s(&ev, "quote");
        let who = s(&ev, "intent");
        // A rule is a fact of its own.
        if quote.is_empty() || kind.starts_with("rule.") || (!who.is_empty() && who != intent) {
            return true;
        }
        let d = self.decision("workspace", &ev, &kind, &quote);
        self.facts.decisions.push(d);
        true
    }

    /// Follow a rule from its proposal to what the human said of it; the last word counts.
    fn rule(&mut self, ev: &Value, kind: &str) {
        let Some(how) = kind.strip_prefix("rule.") else {
            return;
        };
        let id = match s(ev, "rule") {
            id if id.is_empty() => s(ev, "id"),
            id => id,
        };
        // Rules are numbered within a space, and those of another space are not this run's.
        let space = s(ev, "space");
        let own = self.facts.run.split('/').next().unwrap_or("");
        if !space.is_empty() && space != own {
            return;
        }
        let key = (space.clone(), id.clone());
        if !matches!(how, "proposed" | "accepted" | "declined" | "retired") {
            return;
        }
        let proposal = self.proposed.get(&key).filter(|_| how != "proposed");
        let rule = Rule {
            text: proposal.map_or_else(|| s(ev, "text"), |p| p.text.clone()),
            from_quote: proposal.map(|p| p.quote.clone()).unwrap_or_default(),
            from_words: proposal.map(|p| p.words.clone()).unwrap_or_default(),
            id,
            space,
            how: how.to_string(),
            layer: s(ev, "layer"),
            quote: s(ev, "quote"),
            words: self.words_of(ev, &self.log_of_rule(ev, how)),
            at: s(ev, "at"),
        };
        if how == "proposed" {
            self.proposed.insert(key, rule);
            return;
        }
        let rules = &mut self.facts.rules;
        rules.retain(|r| (&r.space, &r.id) != (&rule.space, &rule.id));
        rules.push(rule);
    }

    /// The log that the turn of a rule's event is counted in. A proposal made from the human's words names the
    /// intent they were typed in, and its turn is one of that intent's log.
    fn log_of_rule(&self, ev: &Value, how: &str) -> String {
        let intent = s(ev, "intent");
        if how != "proposed" || intent.is_empty() {
            return "workspace".into();
        }
        let own = self.facts.run.split('/').next().unwrap_or("");
        let space = Some(s(ev, "space")).filter(|x| !x.is_empty());
        [space.as_deref().unwrap_or(own), &intent].join("/")
    }

    /// The human's whole message behind an event of `log`: the copy the event carries, else the turn it names.
    /// The numbers of turns are those of one log, so an event that names its log is looked up there, and one
    /// that names a log not read here gets no words instead of the words of another message.
    fn words_of(&self, ev: &Value, log: &str) -> String {
        let own = s(ev, "message");
        if !own.is_empty() {
            return own;
        }
        let named = s(ev, "log");
        let turns = match if named.is_empty() { log } else { &named } {
            "workspace" => &self.workspace_turns,
            x if x == "intent" || x == self.facts.run => &self.turns,
            _ => return String::new(),
        };
        n(ev, "turn")
            .and_then(|t| turns.get(&t).cloned())
            .unwrap_or_default()
    }

    fn decision(&self, log: &str, ev: &Value, kind: &str, quote: &str) -> Decision {
        let turn = n(ev, "turn");
        let words = self.words_of(ev, log);
        let mut about = Map::new();
        for k in [
            "gate",
            "amend",
            "checkpoint",
            "unit",
            "id",
            "ids",
            "rule",
            "subject",
            "scope",
            "value",
            "fate",
            "reason",
            "intent",
            "record",
            "check",
            "checks",
            "units",
        ] {
            if let Some(v) = ev.get(k) {
                about.insert(k.to_string(), v.clone());
            }
        }
        Decision {
            log: log.to_string(),
            kind: kind.to_string(),
            seq: n(ev, "seq").unwrap_or(0),
            at: s(ev, "at"),
            quote: quote.to_string(),
            turn,
            words,
            about,
        }
    }

    fn event(&mut self, ev: &Value) {
        let kind = s(ev, "kind");
        let seq = n(ev, "seq").unwrap_or(0);
        let log = &mut self.facts.log;
        log.events += 1;
        if log.first_kind.is_empty() {
            log.first_kind = kind.clone();
        }
        *log.kinds.entry(kind.clone()).or_insert(0) += 1;
        log.head = Head {
            seq,
            at: s(ev, "at"),
            hash: s(ev, "h"),
        };
        if let Some(ck) = ev.get("checkpoint").and_then(Value::as_str) {
            self.ck_seen.insert(ck.to_string());
        }
        let quote = s(ev, "quote");
        // Approvals of gates and amendments are facts of their own; every other quote is a decision.
        let own = matches!(
            kind.as_str(),
            "gate.approve" | "gate.reject" | "gate.skip" | "amend.approve"
        );
        if !quote.is_empty() && !own {
            let d = self.decision("intent", ev, &kind, &quote);
            self.facts.decisions.push(d);
        }
        self.rule(ev, &kind);
        match kind.as_str() {
            "human.turn" => {
                self.facts.held.insert(s(ev, "spool"));
                self.turns.insert(seq, s(ev, "text"));
            }
            "gate.open" => self.gate_open(ev, seq),
            "gate.approve" | "gate.reject" | "gate.skip" => self.gate_close(ev, &kind, seq),
            "amend.open" | "amend.revise" | "amend.narrow" | "amend.title" | "amend.approve"
            | "amend.withdraw" | "amend.split" => self.amend(ev, &kind),
            "amend.bind" => self.bind(ev),
            "question.answered" => {
                let turn = n(ev, "turn");
                self.facts.answers.push(Answer {
                    question: s(ev, "question"),
                    seq,
                    at: s(ev, "at"),
                    turn,
                    words: turn
                        .and_then(|t| self.turns.get(&t).cloned())
                        .unwrap_or_default(),
                    ..Answer::default()
                });
            }
            "checkpoint.finding.human" => self.human_finding(ev),
            "checkpoint.finding.edit" => {
                let key = (s(ev, "checkpoint"), n(ev, "round"), n(ev, "index"));
                if let (c, Some(r), Some(i)) = key {
                    let wording = {
                        let w = s(ev, "wording");
                        if w.is_empty() {
                            s(ev, "text")
                        } else {
                            w
                        }
                    };
                    let severity = s(ev, "severity");
                    let mut human = self.human.iter_mut();
                    let same =
                        |h: &&mut HumanFinding| (&h.checkpoint, h.round, h.index) == (&c, r, i);
                    if let Some(h) = human.find(same) {
                        if !wording.is_empty() {
                            h.wording = wording;
                        }
                        if !severity.is_empty() {
                            h.severity = severity;
                        }
                    }
                }
            }
            "checkpoint.finding.resolve" => {
                for (r, i) in keys_of(ev) {
                    let key = (s(ev, "checkpoint"), r, i);
                    self.resolved.insert(key, settled(ev, seq));
                }
            }
            // `checkpoint.fix.finding.settle` settles a finding of the fix's own review, which has numbers of
            // its own, so it says nothing of the human's.
            "checkpoint.finding.settle" => {
                let map = if s(ev, "by") == JUDGE {
                    &mut self.settled_by_judge
                } else {
                    &mut self.settled
                };
                for (r, i) in keys_of(ev) {
                    map.insert((s(ev, "checkpoint"), r, i), settled(ev, seq));
                }
            }
            "checkpoint.fix.open" => {
                self.fix = Some(Fix {
                    checkpoint: s(ev, "checkpoint"),
                    ids: pairs(ev, "finding_ids"),
                    confirm: ev.get("confirm").and_then(Value::as_bool) == Some(true),
                });
            }
            "checkpoint.fix.add" => {
                let ck = s(ev, "checkpoint");
                if let Some(fix) = self.fix.as_mut().filter(|f| f.checkpoint == ck) {
                    fix.ids.extend(pairs(ev, "finding_ids"));
                }
            }
            "checkpoint.fix.abort" => {
                let ck = s(ev, "checkpoint");
                self.fix.take_if(|f| f.checkpoint == ck);
            }
            "checkpoint.fix.done" => {
                let ck = s(ev, "checkpoint");
                // A fix whose every item was marked for a change of the design answers no finding.
                let answers = ev.get("design_marked").and_then(Value::as_bool) != Some(true);
                if let Some(fix) = self.fix.take_if(|f| f.checkpoint == ck) {
                    let state = if fix.confirm { ANSWERED } else { "fixed" };
                    for (r, i) in fix.ids.into_iter().filter(|_| answers) {
                        self.fixed.insert((ck.clone(), r, i), (state, seq));
                    }
                }
            }
            "checkpoint.review.done" if matches!(&*s(ev, "result"), "clean" | "findings") => {
                self.reviewed(ev, seq);
            }
            "checkpoint.close" => {
                let ck = s(ev, "checkpoint");
                if ev.get("merged").and_then(Value::as_bool) == Some(true) {
                    // The merge took what had landed by then. A unit that lands later is not in it.
                    for (unit, u) in &mut self.unit_last {
                        if u.checkpoint == ck && self.unit_state.get(unit) == Some(&"landed") {
                            u.on_main = "yes".into();
                            u.on_main_by = "log".into();
                        }
                    }
                    self.ck_merged.insert(ck.clone());
                }
                self.ck_closed.insert(ck);
            }
            "unit.start" | "unit.land" | "unit.park" | "unit.release" => self.unit(ev, &kind),
            "page.published" => {
                let name = s(ev, "name");
                self.pages.insert(
                    name.clone(),
                    Page {
                        name,
                        url: s(ev, "url"),
                        at: s(ev, "at"),
                    },
                );
            }
            "absent.set" => self.facts.absent = "set".into(),
            "absent.release" => self.facts.absent = "released".into(),
            k if k.ends_with(".judge") => self.facts.judged.push(judged(ev, k, seq)),
            k if k.ends_with(".judge.seen") => {
                let of = k.trim_end_matches(".seen");
                let mut named = strs(ev, "amends");
                named.extend(strs(ev, "subjects"));
                named.extend([s(ev, "amend"), s(ev, "subject")]);
                for j in &mut self.facts.judged {
                    if j.kind == of && !j.subject.is_empty() && named.contains(&j.subject) {
                        j.seen = true;
                    }
                }
                for c in self.judged_changes.values_mut() {
                    c.seen |= of == "amend.judge" && named.contains(&c.amend);
                }
            }
            _ => {}
        }
    }

    /// A review says of each finding that a fix or an amendment answered whether it is met: `confirmed`, or
    /// `still_open`, which opens it again. The old engine took no other finding there.
    fn reviewed(&mut self, ev: &Value, seq: u64) {
        let ck = s(ev, "checkpoint");
        let of = |id: &str| -> Option<(String, u64, u64)> {
            let (r, i) = id.strip_prefix('r')?.split_once('.')?;
            Some((ck.clone(), r.parse().ok()?, i.parse().ok()?))
        };
        let still = ev.get("still_open").and_then(Value::as_array);
        let still = still.into_iter().flatten().map(|x| s(x, "id"));
        let said = strs(ev, "confirmed")
            .into_iter()
            .map(|id| (id, "fixed"))
            .chain(still.map(|id| (id, "open")));
        for (id, state) in said {
            if let Some(key) = of(&id) {
                self.fixed.insert(key, (state, seq));
            }
        }
    }

    fn gate_open(&mut self, ev: &Value, seq: u64) {
        let gate = s(ev, "gate");
        let stage = s(ev, "gate_kind");
        let mut snapshot = Vec::new();
        if let Some(m) = ev.get("snapshot").and_then(Value::as_object) {
            for (id, e) in m {
                let rec = e.get("rec").cloned();
                self.know(&s(e, "h"), &rec);
                let title = rec
                    .as_ref()
                    .map(|r| s(r, "title"))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| s(e, "title"));
                snapshot.push((id_of(id, rec.is_none(), &stage), s(e, "h"), rec, title));
            }
        }
        self.shown
            .entry(stage.clone())
            .or_default()
            .extend(snapshot.iter().map(|x| x.0.clone()));
        self.facts.gates.push(GateFact {
            gate: gate.clone(),
            stage: stage.clone(),
            round: n(ev, "round").unwrap_or(0),
            event: "opened".into(),
            seq,
            at: s(ev, "at"),
            quote: String::new(),
            items: snapshot.len(),
        });
        let about = s(ev, "ref");
        if stage == STEP_GATE && !about.is_empty() {
            let shown = snapshot.iter().find(|x| x.0 == about);
            let step = StepGate {
                gate: gate.clone(),
                approved: false,
                hash: shown.map(|x| x.1.clone()).unwrap_or_default(),
                record: shown.and_then(|x| x.2.clone()),
            };
            self.steps.insert(about.clone(), step);
        }
        self.opened.insert(
            gate,
            Opened {
                stage,
                round: n(ev, "round").unwrap_or(0),
                seq,
                about,
                snapshot,
            },
        );
    }

    fn gate_close(&mut self, ev: &Value, kind: &str, seq: u64) {
        let gate = s(ev, "gate");
        let simulated = ev.get("simulated").and_then(Value::as_bool) == Some(true);
        let event = match kind {
            "gate.approve" if simulated => "simulated",
            "gate.approve" => "approved",
            "gate.reject" => "rejected",
            _ => "skipped",
        };
        let (stage, round, items) = match self.opened.get(&gate) {
            Some(o) => (o.stage.clone(), o.round, o.snapshot.len()),
            None => (s(ev, "gate_kind"), 0, 0),
        };
        self.facts.gates.push(GateFact {
            gate: gate.clone(),
            stage: stage.clone(),
            round,
            event: event.into(),
            seq,
            at: s(ev, "at"),
            quote: s(ev, "quote"),
            items,
        });
        if kind != "gate.approve" {
            return;
        }
        if simulated {
            self.facts.simulated_approvals += 1;
            return;
        }
        let Some((snapshot, about, opened)) = self
            .opened
            .get(&gate)
            .map(|o| (o.snapshot.clone(), o.about.clone(), o.seq))
        else {
            return;
        };
        if let Some(step) = self.steps.get_mut(&about).filter(|step| step.gate == gate) {
            step.approved = true;
        }
        let quote = s(ev, "quote");
        let turn = n(ev, "turn");
        let at = s(ev, "at");
        let in_round: BTreeSet<&String> = snapshot.iter().map(|x| &x.0).collect();
        // A round shows every record of the kinds of its stage, so an approved one of such a kind that this round
        // leaves out was gone, and this approval drops it. One of another kind was only shown beside them, as the
        // gate of the screens shows some decisions. An older engine did not show every kind yet: a kind that no
        // round of the stage showed before and that this one does not show either says nothing.
        let own = kinds_of_stage(&stage);
        let kind = |id: &str| match self.approved.get(id) {
            Some(a) if !a.kind.is_empty() => a.kind.clone(),
            _ => kind_of_prefix(id).to_string(),
        };
        let shown = self.shown.get(&stage);
        let here: BTreeSet<String> = in_round.iter().map(|id| kind(id)).collect();
        // A record that was approved after the round was opened came too late to be shown in it.
        let late = |id: &str| self.there.get(id).is_some_and(|at| *at > opened);
        let gone: BTreeSet<String> = self
            .approved
            .keys()
            .chain(self.judged_changes.keys())
            .filter(|id| !in_round.contains(id) && !late(id))
            .filter(|id| own.contains(&&*kind(id)))
            .filter(|id| shown.is_some_and(|x| x.contains(*id)) || here.contains(&kind(id)))
            .cloned()
            .collect();
        for id in gone {
            let source = format!("gate:{gate}");
            let entry = approved_entry(&id, MISSING, None, "", source, seq, &at, &quote, turn);
            self.let_go(&entry, &gate);
        }
        for (id, h, rec, title) in &snapshot {
            self.approve(approved_entry(
                id,
                h,
                rec.clone(),
                title,
                format!("gate:{gate}"),
                seq,
                &at,
                &quote,
                turn,
            ));
        }
    }

    /// The human approved that an id is there no more, or was not there yet. An approved one is dropped by it,
    /// also one that only the judge had approved.
    fn let_go(&mut self, entry: &Approved, left_out_by: &str) {
        self.number_before.remove(&entry.id);
        let judged = self.judged_changes.remove(&entry.id);
        let known = self.approved.remove(&entry.id);
        let known = known.or(judged.map(|c| Approved {
            id: c.id,
            kind: c.kind,
            title: c.title,
            source: format!("amend:{}", c.amend),
            ..Approved::default()
        }));
        let texts = texts_known(&mut self.texts, &self.known, &entry.id);
        let theirs = texts.iter().rev().find(|t| t.by == HUMAN);
        let unchanged =
            texts.last().is_some_and(|t| t.removed) && theirs.is_some_and(|t| t.removed);
        if texts.is_empty() || unchanged {
            return;
        }
        texts.push(Text::of(entry, HUMAN));
        let before = self.facts.dropped.iter_mut().find(|d| d.id == entry.id);
        match (before, known) {
            (Some(d), _) => {
                d.left_out_by = left_out_by.to_string();
                d.seq = entry.seq;
            }
            (None, Some(a)) => {
                let d = dropped(a, left_out_by.to_string(), entry.seq);
                self.facts.dropped.push(d);
            }
            (None, None) => {}
        }
    }

    fn was_there(&mut self, entry: &Approved) {
        let at = self.there.entry(entry.id.clone()).or_default();
        *at = entry.seq.max(*at);
        // When it is taken away later, that is no renumbering of before.
        self.number_after.remove(&entry.id);
    }

    /// The human approved this content: it is their last word on the id, over an earlier removal and over
    /// what the judge changed before it.
    fn approve(&mut self, entry: Approved) {
        self.promised.remove(&entry.id);
        if entry.hash == MISSING {
            // The record did not exist: it was let go, or it was still to be written. One that is written after
            // this is what was approved, but a unit that was once there never comes back so.
            self.let_go(&entry, &entry.source);
            let texts = self.texts.get(&entry.id);
            let was_there = texts.is_some_and(|x| x.iter().any(|t| !t.removed));
            if !(was_there && kind_of_prefix(&entry.id) == "unit") {
                self.promised.insert(entry.id.clone(), (entry, None));
            }
            return;
        }
        self.judged_changes.remove(&entry.id);
        self.was_there(&entry);
        let text = Text::of(&entry, HUMAN);
        let texts = texts_known(&mut self.texts, &self.known, &entry.id);
        // The text stays as it was when it is the one in force and the one the human approved last. One that the
        // judge wrote is new to the human, and so is their own after the judge had put another in its place.
        let in_force = texts.last().is_some_and(|t| t.same(&text));
        let theirs = texts.iter().rev().find(|t| t.by == HUMAN);
        let unchanged = in_force && theirs.is_some_and(|t| t.same(&text));
        self.facts.dropped.retain(|d| d.id != entry.id);
        if let Some(a) = self.approved.get_mut(&entry.id).filter(|_| unchanged) {
            a.confirmed_by = Some(Confirmed {
                source: entry.source,
                seq: entry.seq,
                at: entry.at,
                quote: entry.quote,
                turn: entry.turn,
            });
            return;
        }
        texts.push(text);
        self.approved.insert(entry.id.clone(), entry);
    }

    /// A record that was approved before it was written is written now. The log holds its hash only.
    fn bind(&mut self, ev: &Value) {
        if let Some((mut entry, judged)) = self.promised.remove(&s(ev, "id")) {
            entry.hash = s(ev, "content_h");
            let written = n(ev, "seq").unwrap_or(0);
            self.there.insert(entry.id.clone(), written);
            match judged {
                Some(amend) => self.judge_changed(entry, &amend),
                None => self.approve(entry),
            }
        }
    }

    /// Keep a record under its hash: an approval of the same text may have the hash only.
    fn know(&mut self, hash: &str, record: &Option<Value>) {
        if let Some(r) = record.as_ref().filter(|_| !hash.is_empty()) {
            if !self.known.contains_key(hash) {
                self.known.insert(hash.to_string(), r.clone());
            }
        }
    }

    fn amend(&mut self, ev: &Value, kind: &str) {
        // A split names the amendment it split in `amendment`, every other event in `amend`.
        let mut id = s(ev, "amend");
        if id.is_empty() {
            id = s(ev, "amendment");
        }
        if id.is_empty() {
            return;
        }
        let seq = n(ev, "seq").unwrap_or(0);
        let at = s(ev, "at");
        let a = self.amends.entry(id.clone()).or_insert_with(|| Amendment {
            amend: id.clone(),
            title: String::new(),
            state: "open".into(),
            opened_at: at.clone(),
            last_at: at.clone(),
            ids: Vec::new(),
            covers: Vec::new(),
            pending: Vec::new(),
        });
        a.last_at = at.clone();
        if let Some(t) = ev.get("title").and_then(Value::as_str) {
            a.title = t.to_string();
        }
        if let Some(ids) = ev.get("ids").and_then(Value::as_array) {
            a.ids = ids
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
        }
        match kind {
            "amend.narrow" => {
                for x in ev
                    .get("changes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    for r in ["record", "was"].iter().filter_map(|k| x.get(k)) {
                        // The old engine made the hash of a record from this text.
                        if r.is_object() {
                            let hash = crate::util::sha256_hex(r.to_string().as_bytes());
                            self.known.entry(hash).or_insert_with(|| r.clone());
                        }
                    }
                }
                a.pending = ev
                    .get("changes")
                    .and_then(Value::as_array)
                    .map(|c| {
                        c.iter()
                            .map(|x| Edit {
                                id: s(x, "id"),
                                how: s(x, "how"),
                                record: x.get("record").cloned().unwrap_or(Value::Null),
                                was: x.get("was").cloned().unwrap_or(Value::Null),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "amend.withdraw" => {
                a.state = "withdrawn".into();
                a.pending.clear();
            }
            "amend.approve" => {
                a.state = "approved".into();
                a.pending.clear();
                let quote = s(ev, "quote");
                let turn = n(ev, "turn");
                let source = format!("amend:{id}");
                let judged = s(ev, "by") == JUDGE;
                let content = ev.get("content").and_then(Value::as_object);
                a.covers = content
                    .into_iter()
                    .flatten()
                    .map(|(x, _)| x.clone())
                    .collect();
                self.renumber(ev);
                for (rid, e) in content.into_iter().flatten() {
                    let rec = e.get("rec").cloned();
                    self.know(&s(e, "h"), &rec);
                    let title = rec
                        .as_ref()
                        .map(|r| s(r, "title"))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| s(e, "title"));
                    let entry = approved_entry(
                        &id_of(rid, rec.is_none(), ""),
                        &s(e, "h"),
                        rec,
                        &title,
                        source.clone(),
                        seq,
                        &at,
                        &quote,
                        turn,
                    );
                    if judged {
                        self.judge_changed(entry, &id);
                    } else {
                        self.approve(entry);
                    }
                }
                // What the amendment opened again is work under way, whatever landed or closed before.
                for unit in strs(ev, "reopen_units") {
                    if let Some(state) = self.unit_state.get_mut(&unit) {
                        if *state == "landed" {
                            *state = "started";
                        }
                    }
                }
                for k in strs(ev, "reopen_checkpoints") {
                    self.ck_closed.remove(&k);
                    self.ck_merged.remove(&k);
                }
            }
            "amend.split" => {}
            _ => {
                // A revision or a new narrowing reopens it.
                a.state = "open".into();
            }
        }
    }

    /// The judge approved this content. The human's entry stays as it is.
    fn judge_changed(&mut self, entry: Approved, amend: &str) {
        if entry.hash != MISSING {
            self.was_there(&entry);
        } else if let Some((_, None)) = self.promised.get(&entry.id) {
            // By the human's word it is not there yet, and what is written next is what they approved. The judge
            // says nothing new, and does not take that over.
            return;
        }
        let known = self.approved.get(&entry.id);
        let text = Text::of(&entry, JUDGE);
        let removed = text.removed;
        let texts = texts_known(&mut self.texts, &self.known, &entry.id);
        self.promised.remove(&entry.id);
        if removed && !(kind_of_prefix(&entry.id) == "unit" && texts.iter().any(|t| !t.removed)) {
            let promise = (entry.clone(), Some(amend.to_string()));
            self.promised.insert(entry.id.clone(), promise);
        }
        if removed && known.is_none() && !self.judged_changes.contains_key(&entry.id) {
            return;
        }
        let theirs = texts.iter().rev().find(|t| t.by == HUMAN);
        let as_the_human_left_it = known.is_some() && theirs.is_some_and(|t| t.same(&text));
        let in_force = texts.last().is_some_and(|t| t.same(&text));
        if !in_force {
            texts.push(text);
        }
        // An amendment covers records it left as they were: those changed nothing.
        if as_the_human_left_it {
            self.judged_changes.remove(&entry.id);
            return;
        }
        if in_force && self.judged_changes.contains_key(&entry.id) {
            return;
        }
        let or = |x: String, y: Option<&String>| match y {
            Some(y) if x.is_empty() => y.clone(),
            _ => x,
        };
        let change = JudgedChange {
            kind: or(entry.kind, known.map(|a| &a.kind)),
            title: or(entry.title, known.map(|a| &a.title)),
            amend: amend.to_string(),
            by: JUDGE.to_string(),
            seq: entry.seq,
            at: entry.at,
            removed,
            seen: false,
            record: entry.record,
            id: entry.id.clone(),
            ..JudgedChange::default()
        };
        self.judged_changes.insert(entry.id, change);
    }

    fn human_finding(&mut self, ev: &Value) {
        let checkpoint = s(ev, "checkpoint");
        let round = n(ev, "round").unwrap_or(0);
        let quotes: Vec<String> = ev
            .get("quotes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(list) = ev.get("findings").and_then(Value::as_array) {
            for (i, f) in list.iter().enumerate() {
                let wording = {
                    let a = s(f, "action");
                    if a.is_empty() {
                        s(f, "title")
                    } else {
                        a
                    }
                };
                self.human.push(HumanFinding {
                    checkpoint: checkpoint.clone(),
                    round,
                    index: i as u64 + 1,
                    wording,
                    severity: s(f, "severity"),
                    quote: quotes
                        .get(i)
                        .or(quotes.first())
                        .cloned()
                        .unwrap_or_default(),
                    turn: n(f, "turn").or_else(|| n(ev, "turn")),
                });
            }
        }
    }

    fn unit(&mut self, ev: &Value, kind: &str) {
        let unit = s(ev, "unit");
        let prev = self.unit_last.get(&unit).cloned();
        let mut u = prev.unwrap_or(Unit {
            unit: unit.clone(),
            ..Unit::default()
        });
        let keep = |new: String, old: &str| if new.is_empty() { old.to_string() } else { new };
        u.checkpoint = keep(s(ev, "checkpoint"), &u.checkpoint);
        u.repo = keep(s(ev, "repo"), &u.repo);
        u.branch = keep(s(ev, "branch"), &u.branch);
        u.path = keep(s(ev, "path"), &u.path);
        u.at = s(ev, "at");
        u.reason = match kind {
            "unit.park" => s(ev, "reason"),
            _ => String::new(),
        };
        if matches!(kind, "unit.start" | "unit.land") {
            u.tip = s(ev, "tip");
            u.on_main.clear();
            u.on_main_by.clear();
        }
        match kind {
            "unit.start" => {
                u.merge.clear();
                self.unit_state.insert(unit.clone(), "started");
            }
            "unit.land" => {
                u.merge = keep(s(ev, "merge"), &u.merge);
                self.unit_state.insert(unit.clone(), "landed");
            }
            // A release puts a parked unit back to work. It says nothing of one that is not parked.
            "unit.release" => {
                if let Some(state) = self.unit_state.get_mut(&unit) {
                    if *state == "parked" {
                        *state = "started";
                    }
                }
            }
            _ => {
                self.unit_state.insert(unit.clone(), "parked");
            }
        }
        self.unit_last.insert(unit, u);
    }

    fn finish(mut self) -> Facts {
        // An entry that is only a hash has no kind, no title and no text. Another entry of the log may have the
        // record with that hash; else the kind follows from the prefix of the id, or from the others with it.
        for t in self.texts.values_mut().flatten() {
            if t.record.is_none() && !t.removed {
                t.record = self.known.get(&t.hash).cloned();
            }
        }
        let kinds: BTreeMap<String, String> = self
            .approved
            .values()
            .filter(|a| !a.kind.is_empty())
            .map(|a| (natural(&a.id).0, a.kind.clone()))
            .collect();
        let texts = &self.texts;
        let fill = |id: &str, kind: &mut String, title: &mut String, list: &mut Vec<Text>| {
            *list = texts.get(id).cloned().unwrap_or_default();
            let record = list.iter().rev().find_map(|t| t.record.as_ref());
            if title.is_empty() {
                *title = record.map(|r| s(r, "title")).unwrap_or_default();
            }
            if kind.is_empty() {
                *kind = record.map(|r| s(r, "kind")).unwrap_or_default();
            }
            if kind.is_empty() {
                *kind = kind_of_prefix(id).to_string();
            }
            if kind.is_empty() {
                *kind = kinds.get(&natural(id).0).cloned().unwrap_or_default();
            }
        };
        let before = |id: &str| self.number_before.get(id).cloned().unwrap_or_default();
        let mut approved: Vec<Approved> = self.approved.values().cloned().collect();
        for a in &mut approved {
            fill(&a.id, &mut a.kind, &mut a.title, &mut a.texts);
            a.renumbered_from = before(&a.id);
            if a.record.is_none() {
                a.record = self.known.get(&a.hash).cloned();
            }
        }
        for d in &mut self.facts.dropped {
            fill(&d.id, &mut d.kind, &mut d.title, &mut d.texts);
            let after = self.number_after.get(&d.id);
            d.renumbered_to = after.cloned().unwrap_or_default();
        }
        let mut changed: Vec<JudgedChange> = self.judged_changes.values().cloned().collect();
        for c in &mut changed {
            fill(&c.id, &mut c.kind, &mut c.title, &mut c.texts);
            c.renumbered_from = before(&c.id);
            if c.record.is_none() && !c.removed {
                c.record = c.texts.last().and_then(|t| t.record.clone());
            }
        }
        approved.sort_by_key(|a| natural(&a.id));
        let approved_units: BTreeSet<String> = approved
            .iter()
            .filter(|a| a.kind == "unit")
            .map(|a| a.id.clone())
            .collect();
        let approved_cks: BTreeSet<String> = approved
            .iter()
            .filter(|a| a.kind == "checkpoint")
            .map(|a| a.id.clone())
            .collect();

        let mut units = Units::default();
        for (id, state) in &self.unit_state {
            let mut u = self.unit_last[id].clone();
            if *state != "landed" {
                u.on_main.clear();
                u.on_main_by.clear();
            } else if u.on_main.is_empty() {
                u.on_main = "unknown".into();
            }
            match *state {
                "landed" => units.landed.push(u),
                "started" => units.started_not_landed.push(u),
                _ => units.parked.push(u),
            }
        }
        units.landed.sort_by_key(|u| natural(&u.unit));
        units.started_not_landed.sort_by_key(|u| natural(&u.unit));
        units.parked.sort_by_key(|u| natural(&u.unit));
        units.approved_never_started = approved_units
            .iter()
            .filter(|u| !self.unit_state.contains_key(*u))
            .cloned()
            .collect();
        units.approved_never_started.sort_by_key(|u| natural(u));
        units.started_not_approved = self
            .unit_state
            .keys()
            .filter(|u| !approved_units.contains(*u))
            .cloned()
            .collect();
        units.started_not_approved.sort_by_key(|u| natural(u));

        let mut cks = Checkpoints::default();
        let all: BTreeSet<String> = approved_cks
            .iter()
            .chain(self.ck_seen.iter())
            .cloned()
            .collect();
        for k in all {
            if self.ck_closed.contains(&k) {
                cks.closed.push(k);
            } else if self.ck_seen.contains(&k) {
                cks.open.push(k);
            } else {
                cks.not_started.push(k);
            }
        }
        cks.closed.sort_by_key(|k| natural(k));
        cks.open.sort_by_key(|k| natural(k));
        cks.not_started.sort_by_key(|k| natural(k));
        cks.merged = self.ck_merged.iter().cloned().collect();
        cks.merged.sort_by_key(|k| natural(k));
        cks.human_steps = approved
            .iter()
            .filter(|a| a.kind == "checkpoint")
            .filter_map(|a| self.human_step(a))
            .collect();

        let findings: Vec<Finding> = self
            .human
            .iter()
            .map(|h| {
                let (state, at) = self.finding_state(h);
                let settled = self.settled_of(h);
                Finding {
                    checkpoint: h.checkpoint.clone(),
                    round: h.round,
                    index: h.index,
                    id: format!("r{}.{}", h.round, h.index),
                    wording: h.wording.clone(),
                    severity: h.severity.clone(),
                    quote: h.quote.clone(),
                    turn: h.turn,
                    state: state.into(),
                    state_seq: at,
                    fate: settled.map(|x| x.fate.clone()).unwrap_or_default(),
                    reason: settled.map(|x| x.reason.clone()).unwrap_or_default(),
                    still_work: still_work(state),
                }
            })
            .collect();

        let mut amendments: Vec<Amendment> = self.amends.values().cloned().collect();
        amendments.sort_by_key(|a| natural(&a.amend));
        let rules = &mut self.facts.rules;
        for ((space, id), rule) in std::mem::take(&mut self.proposed) {
            if !rules.iter().any(|r| r.space == space && r.id == id) {
                rules.push(rule);
            }
        }
        changed.sort_by_key(|c| natural(&c.id));
        self.facts.changed_by_judge = changed;
        self.facts.approved = approved;
        self.facts.amendments = amendments;
        self.facts.findings = findings;
        self.facts.units = units;
        self.facts.checkpoints = cks;
        self.facts.pages = self.pages.values().cloned().collect();
        self.facts
            .decisions
            .sort_by_key(|d| (d.log != "intent", d.seq));
        self.facts
    }

    /// An amendment gave checkpoints other numbers, all at once. A number that one of them left is free: a
    /// checkpoint that has it from here on is another one, unless it was given this number by the same amendment.
    fn renumber(&mut self, ev: &Value) {
        let list = ev.get("renamed").and_then(Value::as_array);
        let pairs: Vec<(String, String)> = list
            .into_iter()
            .flatten()
            .filter_map(|pair| {
                let id = |i: usize| pair.get(i).and_then(Value::as_str).map(str::to_string);
                Some((id(0)?, id(1)?))
            })
            .collect();
        for (old, _) in &pairs {
            self.number_before.remove(old);
        }
        for (old, new) in pairs {
            self.number_after.insert(old.clone(), new.clone());
            self.number_before.insert(new, old);
        }
    }

    /// What a checkpoint asks of the human, or nothing when the run does not stop there. The old engine stopped
    /// at a checkpoint that says so and at one that has a step for the human.
    fn human_step(&self, a: &Approved) -> Option<HumanStep> {
        let rec = a.record.as_ref()?;
        let step = s(rec, "human_step");
        let stops = rec.get("stop").and_then(Value::as_bool) == Some(true);
        if !stops && step.is_empty() && s(rec, "on_human_step").is_empty() {
            return None;
        }
        let state = if self.ck_closed.contains(&a.id) {
            "closed"
        } else if self.ck_seen.contains(&a.id) {
            "open"
        } else {
            "not_started"
        };
        Some(HumanStep {
            checkpoint: a.id.clone(),
            title: a.title.clone(),
            state: state.into(),
            step,
            why: s(rec, "stop_why"),
            approved_by: match self.steps.get(&a.id) {
                Some(g) if g.approved && self.shows_step_of(g, a) => format!("gate:{}", g.gate),
                _ => String::new(),
            },
        })
    }

    /// Whether a gate showed the step that the checkpoint has now. An amendment may have changed it since.
    fn shows_step_of(&self, gate: &StepGate, a: &Approved) -> bool {
        if !gate.hash.is_empty() && gate.hash == a.hash {
            return true;
        }
        let shown = gate.record.as_ref().or_else(|| self.known.get(&gate.hash));
        let (Some(shown), Some(now)) = (shown, a.record.as_ref()) else {
            return false;
        };
        ["human_step", "stop_why"]
            .iter()
            .all(|field| s(shown, field) == s(now, field))
    }

    /// The event behind a state that says that the finding was settled or resolved.
    fn settled_of(&self, h: &HumanFinding) -> Option<&Settled> {
        let key = (h.checkpoint.clone(), h.round, h.index);
        match self.finding_state(h).0 {
            "resolved" => self.resolved.get(&key),
            "settled" => self.settled.get(&key),
            SETTLED_BY_JUDGE => self.settled_by_judge.get(&key),
            _ => None,
        }
    }

    /// The state of a human finding, by one stated rule. `resolved`: a resolve event names it.
    /// `settled`: a settle event of the human names it. `fixed`: a fix that took it was done, was neither
    /// aborted nor sent back to the design, and no review had to confirm it, or one did. `answered`: such a fix
    /// that no review judged yet. `settled by judge`: only the judge accepted it, while the human was away. Else
    /// `open`, also when a review after the fix named it still open. A fix may not have met the finding's meaning, so the migrator and the
    /// reader of a sample check this state.
    fn finding_state(&self, h: &HumanFinding) -> (&'static str, Option<u64>) {
        let key = (h.checkpoint.clone(), h.round, h.index);
        if let Some(x) = self.resolved.get(&key) {
            return ("resolved", Some(x.seq));
        }
        if let Some(x) = self.settled.get(&key) {
            return ("settled", Some(x.seq));
        }
        let judged = self.settled_by_judge.get(&key);
        match (self.fixed.get(&key), judged) {
            (Some(("fixed", seq)), _) => ("fixed", Some(*seq)),
            (_, Some(x)) => (SETTLED_BY_JUDGE, Some(x.seq)),
            (Some((state, seq)), None) => (state, Some(*seq)),
            (None, None) => ("open", None),
        }
    }
}

fn settled(ev: &Value, seq: u64) -> Settled {
    Settled {
        seq,
        fate: s(ev, "fate"),
        reason: s(ev, "reason"),
    }
}

/// An id the human approved and that this approval left out.
fn dropped(a: Approved, left_out_by: String, seq: u64) -> Dropped {
    Dropped {
        id: a.id,
        kind: a.kind,
        title: a.title,
        approved_by: a.source,
        left_out_by,
        seq,
        ..Dropped::default()
    }
}

/// The texts of an id so far. One that was only a hash gets its record as soon as the log holds it.
fn texts_known<'a>(
    texts: &'a mut BTreeMap<String, Vec<Text>>,
    known: &HashMap<String, Value>,
    id: &str,
) -> &'a mut Vec<Text> {
    let list = texts.entry(id.to_string()).or_default();
    for t in list.iter_mut().filter(|t| t.record.is_none() && !t.removed) {
        t.record = known.get(&t.hash).cloned();
    }
    list
}

/// The kind of a record by the prefix of its id, as the old engine named them, or empty for another prefix.
fn kind_of_prefix(id: &str) -> &'static str {
    if id == IDEA_FILE {
        return "idea";
    }
    match natural(id).0.as_str() {
        "R" => "requirement",
        "C" => "component",
        "S" => "screen",
        "J" => "journey",
        "T" => "target",
        "TH" => "threat",
        "D" => "decision",
        "I" => "idea",
        "U" => "unit",
        "H" => "handoff",
        "K" => "checkpoint",
        "X" => "check",
        "PL" => "plan_settings",
        "F" => "finding",
        "M" => "markets",
        "L" => "legal",
        "Q" => "question",
        _ => "",
    }
}

/// The kinds of which the gate of a stage shows every record.
fn kinds_of_stage(stage: &str) -> &'static [&'static str] {
    match stage {
        "idea" => &["idea"],
        "requirements" => &["requirement"],
        "ui" => &["screen", "journey"],
        "architecture" => &["component", "decision", "target", "threat", "markets"],
        "plan" => &["unit", "handoff", "checkpoint", "check", "plan_settings"],
        _ => &[],
    }
}

/// The id of an entry of an approval. The file of the idea is no record, and an entry of its stage that has
/// neither an id nor a record is that file.
fn id_of(id: &str, no_record: bool, stage: &str) -> String {
    let is_idea = id.trim().is_empty() && no_record && stage == "idea";
    if is_idea { IDEA_FILE } else { id }.to_string()
}

/// The strings of a list field.
fn strs(ev: &Value, k: &str) -> Vec<String> {
    ev.get(k)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect()
}

/// The findings a list field names, as (round, index).
fn pairs(ev: &Value, k: &str) -> Vec<(u64, u64)> {
    ev.get(k)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| Some((n(x, "round")?, n(x, "index")?)))
        .collect()
}

/// A verdict of the judge as its event has it. A verdict on findings has one verdict and reason for each.
fn judged(ev: &Value, kind: &str, seq: u64) -> Judged {
    let mut reasons = strs(ev, "reasons");
    reasons.extend(Some(s(ev, "reason")).filter(|r| !r.is_empty()));
    let mut verdicts = vec![s(ev, "verdict")];
    let each = ev.get("findings").and_then(Value::as_array);
    for f in each.into_iter().flatten() {
        verdicts.push(s(f, "verdict"));
        reasons.push(format!("{}: {}", s(f, "id"), s(f, "reason")));
    }
    verdicts.retain(|v| !v.is_empty());
    verdicts.dedup();
    Judged {
        kind: kind.to_string(),
        subject: Some(s(ev, "amend"))
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| s(ev, "subject")),
        verdict: verdicts.join(", "),
        reasons,
        seen: false,
        seq,
        at: s(ev, "at"),
    }
}

fn keys_of(ev: &Value) -> Vec<(u64, u64)> {
    let mut v = pairs(ev, "ids");
    if v.is_empty() {
        if let (Some(r), Some(i)) = (n(ev, "round"), n(ev, "index")) {
            v.push((r, i));
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn approved_entry(
    id: &str,
    hash: &str,
    rec: Option<Value>,
    title: &str,
    source: String,
    seq: u64,
    at: &str,
    quote: &str,
    turn: Option<u64>,
) -> Approved {
    let kind = match &rec {
        Some(r) => s(r, "kind"),
        None if id == IDEA_FILE => "idea".into(),
        None => String::new(),
    };
    Approved {
        id: id.to_string(),
        kind,
        title: title.to_string(),
        source,
        seq,
        at: at.to_string(),
        quote: quote.to_string(),
        turn,
        hash: hash.to_string(),
        record: rec,
        ..Approved::default()
    }
}

/// The questions whose record is gone or cannot be read, each once.
pub fn questions_without_record(f: &Facts) -> Vec<String> {
    let missing = f.answers.iter().filter(|a| a.record_missing);
    let ids: BTreeSet<&String> = missing.map(|a| &a.question).collect();
    ids.into_iter().cloned().collect()
}

/// The facts as JSON, in the order the fields are declared.
pub fn to_json(f: &Facts) -> Value {
    json!(f)
}

#[cfg(test)]
mod tests {
    use super::super::answers::answers_from_records;
    use super::*;
    use std::io::Cursor;

    fn log(events: &[Value]) -> Cursor<Vec<u8>> {
        let mut out = String::new();
        for (i, e) in events.iter().enumerate() {
            let mut e = e.clone();
            e["seq"] = json!(i as u64 + 1);
            e["at"] = json!(format!("2026-12-01T00:00:{:02}Z", i % 60));
            e["h"] = json!(format!("h{}", i + 1));
            out.push_str(&e.to_string());
            out.push('\n');
        }
        Cursor::new(out.into_bytes())
    }

    fn rec(id: &str, kind: &str, title: &str) -> Value {
        json!({"id": id, "kind": kind, "title": title, "text": format!("text of {id}")})
    }

    fn snap(items: &[(&str, &str)]) -> Value {
        let mut m = Map::new();
        for (id, kind) in items {
            m.insert(
                id.to_string(),
                json!({"h": format!("hash-{id}"), "rec": rec(id, kind, &format!("title {id}"))}),
            );
        }
        Value::Object(m)
    }

    fn none() -> Option<Cursor<Vec<u8>>> {
        None
    }

    #[test]
    fn the_last_approved_copy_wins_and_amendments_replace() {
        let events = [
            json!({"kind": "project.init"}),
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea"), ("D-1", "decision")])}),
            json!({"kind": "human.turn", "text": "approve it"}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "approve", "turn": 3}),
            json!({"kind": "amend.open", "amend": "A-1", "ids": ["D-1"], "title": "change D-1"}),
            json!({"kind": "amend.approve", "amend": "A-1", "quote": "yes a-1", "turn": 3,
                   "content": {"D-1": {"h": "new", "rec": {"id": "D-1", "kind": "decision",
                   "title": "D-1 changed", "text": "changed"}}}}),
        ];
        let f = read("default/first", log(&events), none(), "first");
        assert_eq!(f.log.first_kind, "project.init");
        assert_eq!(f.log.events, 6);
        assert_eq!(f.log.head.seq, 6);
        let d1 = f.approved.iter().find(|a| a.id == "D-1").unwrap();
        assert_eq!(d1.title, "D-1 changed");
        assert_eq!(d1.source, "amend:A-1");
        assert_eq!(d1.quote, "yes a-1");
        let i1 = f.approved.iter().find(|a| a.id == "I-1").unwrap();
        assert_eq!(i1.source, "gate:idea-r1");
        assert_eq!(i1.record.as_ref().unwrap()["text"], "text of I-1");
        assert_eq!(f.amendments[0].state, "approved");
    }

    #[test]
    fn a_rejected_round_approves_nothing() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea")])}),
            json!({"kind": "gate.reject", "gate": "idea-r1", "quote": "no"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        let ev: Vec<&str> = f.gates.iter().map(|g| g.event.as_str()).collect();
        assert_eq!(ev, ["opened", "rejected"]);
        assert_eq!(f.gates[1].quote, "no");
    }

    #[test]
    fn an_id_left_out_of_the_approved_round_is_dropped_by_approval() {
        // U-2 was approved by an amendment, shown in round 1 of the plan, and left out of round 2.
        let events = [
            json!({"kind": "amend.approve", "amend": "A-1", "quote": "ok", "turn": 0,
                   "content": {"U-2": {"h": "x", "rec": rec("U-2", "unit", "late unit")}}}),
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit"), ("U-2", "unit")])}),
            json!({"kind": "gate.reject", "gate": "plan-r1", "quote": "rebuild"}),
            json!({"kind": "gate.open", "gate": "plan-r2", "gate_kind": "plan", "round": 2,
                   "snapshot": snap(&[("U-1", "unit"), ("U-3", "unit")])}),
            json!({"kind": "gate.approve", "gate": "plan-r2", "quote": "approve plan", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let ids: Vec<&str> = f.approved.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["U-1", "U-3"]);
        assert_eq!(f.dropped.len(), 1);
        assert_eq!(f.dropped[0].id, "U-2");
        assert_eq!(f.dropped[0].left_out_by, "plan-r2");
        assert_eq!(f.dropped[0].approved_by, "amend:A-1");
    }

    #[test]
    fn an_approved_id_of_another_stage_is_not_dropped() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[("I-1", "idea")])}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "a", "turn": 0}),
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit")])}),
            json!({"kind": "gate.approve", "gate": "plan-r1", "quote": "b", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved.len(), 2);
        assert!(f.dropped.is_empty());
    }

    #[test]
    fn an_open_amendment_keeps_its_pending_edits_and_is_not_approved() {
        let events = [
            json!({"kind": "amend.open", "amend": "A-2", "title": "checks run plain", "ids": ["X-1"]}),
            json!({"kind": "amend.narrow", "amend": "A-2", "changes": [
                {"how": "changed", "id": "X-1", "record": {"command": "new"}, "was": {"command": "old"}}]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        let a = &f.amendments[0];
        assert_eq!(a.state, "open");
        assert_eq!(a.pending.len(), 1);
        assert_eq!(a.pending[0].was["command"], "old");
        assert_eq!(a.title, "checks run plain");
    }

    #[test]
    fn a_withdrawn_amendment_has_no_pending_edits() {
        let events = [
            json!({"kind": "amend.open", "amend": "A-3", "ids": ["X-1"]}),
            json!({"kind": "amend.narrow", "amend": "A-3", "changes": [{"how": "new", "id": "X-9", "record": {}}]}),
            json!({"kind": "amend.withdraw", "amend": "A-3", "reason": "too big"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.amendments[0].state, "withdrawn");
        assert!(f.amendments[0].pending.is_empty());
    }

    #[test]
    fn decisions_carry_the_quote_and_the_whole_message() {
        let events = [
            json!({"kind": "human.turn", "text": "I accept the risk, go on"}),
            json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-1", "fate": "accepted",
                   "ids": [{"index": 1, "round": 2}], "quote": "I accept the risk", "turn": 1}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "x", "turn": 1}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(
            f.decisions.len(),
            1,
            "the approval of a gate is not listed twice"
        );
        assert_eq!(f.decisions[0].words, "I accept the risk, go on");
        assert_eq!(f.decisions[0].about["checkpoint"], "K-1");
        assert_eq!(f.decisions[0].about["fate"], "accepted");
    }

    #[test]
    fn workspace_decisions_of_this_intent_or_none_are_read() {
        let events = [json!({"kind": "project.init"})];
        let ws = log(&[
            json!({"kind": "human.turn", "text": "P-5 goes to project, decline the rest"}),
            json!({"kind": "head.accept", "id": "P-5", "quote": "P-5 goes to project", "turn": 1}),
            json!({"kind": "session.switched", "id": "P-1", "quote": "decline P-1", "turn": 1, "intent": "other"}),
            json!({"kind": "session.switched", "id": "P-2", "quote": "decline P-2", "turn": 1, "intent": "y"}),
        ]);
        let f = read("x/y", log(&events), Some(ws), "y");
        let ids: Vec<String> = f
            .decisions
            .iter()
            .map(|d| d.about["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, ["P-5", "P-2"]);
        assert_eq!(f.decisions[0].log, "workspace");
        assert!(f.decisions[0].words.contains("decline the rest"));
    }

    #[test]
    fn answers_carry_the_humans_words() {
        let events = [
            json!({"kind": "question.asked", "question": "Q-1"}),
            json!({"kind": "human.turn", "text": "Everything on the tenant API"}),
            json!({"kind": "question.answered", "question": "Q-1", "turn": 2}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.answers.len(), 1);
        assert_eq!(f.answers[0].question, "Q-1");
        assert_eq!(f.answers[0].words, "Everything on the tenant API");
    }

    fn human(round: u64, text: &str) -> Value {
        let mut finding = json!({"severity": "high"});
        finding["action"] = json!(text);
        json!({"kind": "checkpoint.finding.human", "checkpoint": "K-5", "round": round, "turn": 1,
               "findings": [finding], "quotes": [text]})
    }

    #[test]
    fn a_human_finding_is_open_resolved_settled_or_fixed_by_the_stated_rule() {
        let events = [
            human(5, "first"),
            human(6, "second"),
            human(7, "third"),
            human(8, "fourth"),
            json!({"kind": "checkpoint.finding.resolve", "checkpoint": "K-5", "id": "r5.1",
                   "ids": [{"index": 1, "round": 5}], "quote": "resolve r5.1"}),
            json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-5", "fate": "accepted",
                   "ids": [{"index": 1, "round": 6}], "quote": "accept"}),
            json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5",
                   "finding_ids": [{"index": 1, "round": 7}]}),
            json!({"kind": "checkpoint.fix.done", "checkpoint": "K-5"}),
            json!({"kind": "checkpoint.finding.edit", "checkpoint": "K-5", "round": 8, "index": 1,
                   "wording": "fourth, reworded"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let st: Vec<(&str, &str)> = f
            .findings
            .iter()
            .map(|x| (x.id.as_str(), x.state.as_str()))
            .collect();
        assert_eq!(
            st,
            [
                ("r5.1", "resolved"),
                ("r6.1", "settled"),
                ("r7.1", "fixed"),
                ("r8.1", "open")
            ]
        );
        assert_eq!(f.findings[3].wording, "fourth, reworded");
    }

    #[test]
    fn a_fix_that_is_not_done_does_not_fix_a_finding() {
        let events = [
            human(5, "first"),
            json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5",
                   "finding_ids": [{"index": 1, "round": 5}]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.findings[0].state, "open");
    }

    #[test]
    fn units_and_checkpoints_are_told_apart() {
        let events = [
            json!({"kind": "gate.open", "gate": "plan-r1", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit"), ("U-2", "unit"), ("U-3", "unit"),
                                      ("K-1", "checkpoint"), ("K-2", "checkpoint"), ("K-3", "checkpoint")])}),
            json!({"kind": "gate.approve", "gate": "plan-r1", "quote": "ok", "turn": 0}),
            json!({"kind": "unit.start", "unit": "U-1", "checkpoint": "K-1", "repo": "api",
                   "branch": "bf/U-1", "path": "/w/U-1"}),
            json!({"kind": "unit.land", "unit": "U-1", "checkpoint": "K-1", "merge": "abc1234"}),
            json!({"kind": "unit.start", "unit": "U-2", "checkpoint": "K-2", "repo": "api", "branch": "bf/U-2"}),
            json!({"kind": "checkpoint.close", "checkpoint": "K-1", "merged": false}),
            json!({"kind": "unit.start", "unit": "U-9", "checkpoint": "K-2"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.units.landed.len(), 1);
        assert_eq!(f.units.landed[0].branch, "bf/U-1");
        assert_eq!(f.units.landed[0].merge, "abc1234");
        let running: Vec<&str> = f
            .units
            .started_not_landed
            .iter()
            .map(|u| u.unit.as_str())
            .collect();
        assert_eq!(running, ["U-2", "U-9"]);
        assert_eq!(f.units.approved_never_started, ["U-3"]);
        assert_eq!(f.units.started_not_approved, ["U-9"]);
        assert_eq!(f.checkpoints.closed, ["K-1"]);
        assert_eq!(f.checkpoints.open, ["K-2"]);
        assert_eq!(f.checkpoints.not_started, ["K-3"]);
    }

    #[test]
    fn a_unit_started_again_after_landing_is_running() {
        let events = [
            json!({"kind": "unit.start", "unit": "U-1"}),
            json!({"kind": "unit.land", "unit": "U-1", "merge": "m1"}),
            json!({"kind": "unit.start", "unit": "U-1"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.units.landed.is_empty());
        assert_eq!(f.units.started_not_landed.len(), 1);
        assert!(f.units.started_not_landed[0].merge.is_empty());
    }

    #[test]
    fn ids_sort_by_number_not_by_text() {
        let events = [
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-10", "unit"), ("U-9", "unit"), ("D-2", "decision")])}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "ok", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let ids: Vec<&str> = f.approved.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["D-2", "U-9", "U-10"]);
    }

    #[test]
    fn a_bad_line_is_counted_and_skipped() {
        let mut text = String::from("{\"kind\":\"project.init\",\"seq\":1}\nnot json\n[1,2]\n\n");
        text.push_str(
            "{\"kind\":\"absent.set\",\"seq\":2}\n{\"kind\":\"absent.release\",\"seq\":3}\n",
        );
        let f = read("x/y", Cursor::new(text.into_bytes()), none(), "y");
        assert_eq!(f.log.events, 3);
        assert_eq!(f.log.unreadable_lines, 2);
        assert_eq!(f.absent, "released");
    }

    #[test]
    fn judge_verdicts_and_their_seen_marks_are_listed() {
        let events = [
            json!({"kind": "finding.judge"}),
            json!({"kind": "release.judge"}),
            json!({"kind": "finding.judge.seen", "subject": ""}),
            json!({"kind": "finding.judge.token"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.judged.len(), 2);
    }

    #[test]
    fn the_file_hash_entry_of_an_idea_has_no_record() {
        let events = [
            json!({"kind": "gate.open", "gate": "idea-r1", "gate_kind": "idea", "round": 1,
                   "snapshot": {"idea.md": {"h": "filehash", "title": "Idea: x"}}}),
            json!({"kind": "gate.approve", "gate": "idea-r1", "quote": "approve", "turn": 0}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved.len(), 1);
        assert!(f.approved[0].record.is_none());
        assert_eq!(f.approved[0].hash, "filehash");
        assert_eq!(f.approved[0].title, "Idea: x");
    }

    #[test]
    fn it_changes_nothing_and_reads_the_same_twice() {
        let events = [
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "plan", "round": 1,
                   "snapshot": snap(&[("U-1", "unit")])}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "ok", "turn": 0}),
        ];
        let a = read("x/y", log(&events), none(), "y");
        let b = read("x/y", log(&events), none(), "y");
        assert_eq!(a, b);
        assert_eq!(to_json(&a)["approved"][0]["id"], "U-1");
    }

    #[test]
    fn an_answer_says_what_was_picked_and_a_rule_what_was_said_of_it() {
        let events = [
            json!({"kind": "project.init"}),
            json!({"kind": "human.turn", "text": "done"}),
            json!({"kind": "question.answered", "question": "Q-1", "turn": 2}),
            json!({"kind": "rule.proposed", "space": "default", "rule": "P-1", "text": "Ask first"}),
            json!({"kind": "rule.proposed", "space": "default", "rule": "P-2", "text": "Never ask"}),
            json!({"kind": "rule.accepted", "space": "default", "rule": "P-1", "quote": "accept P-1"}),
            json!({"kind": "rule.declined", "space": "default", "rule": "P-2", "quote": "decline P-2"}),
        ];
        let mut f = read("default/first", log(&events), none(), "first");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Q-1.toml"),
            "title = \"Which host?\"\n[answer]\nchoice = \"b\"\nother = \"the small one\"\n\
             [[options]]\nkey = \"a\"\ntext = \"Own machine\"\n[[options]]\nkey = \"b\"\ntext = \"A service\"\n",
        )
        .unwrap();
        answers_from_records(&mut f, dir.path());
        let a = &f.answers[0];
        assert_eq!(
            (a.title.as_str(), a.words.as_str(), a.other.as_str()),
            ("Which host?", "done", "the small one")
        );
        assert_eq!(a.chosen, ["A service"]);
        let said: Vec<_> = f
            .rules
            .iter()
            .map(|r| (&*r.id, &*r.how, &*r.text))
            .collect();
        assert_eq!(
            said,
            [
                ("P-1", "accepted", "Ask first"),
                ("P-2", "declined", "Never ask")
            ]
        );
    }

    fn states(f: &Facts) -> Vec<(&str, &str)> {
        f.findings
            .iter()
            .map(|x| (x.id.as_str(), x.state.as_str()))
            .collect()
    }

    fn fix_open(round: u64) -> Value {
        json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5",
               "finding_ids": [{"index": 1, "round": round}]})
    }

    #[test]
    fn a_fix_that_was_aborted_or_sent_to_the_design_leaves_the_finding_open() {
        let events = [
            human(5, "aborted"),
            human(6, "design"),
            human(7, "added"),
            fix_open(5),
            json!({"kind": "checkpoint.fix.abort", "checkpoint": "K-5"}),
            fix_open(6),
            json!({"kind": "checkpoint.fix.done", "checkpoint": "K-5", "design_marked": true}),
            json!({"kind": "checkpoint.fix.open", "checkpoint": "K-5", "finding_ids": []}),
            json!({"kind": "checkpoint.fix.add", "checkpoint": "K-5",
                   "finding_ids": [{"index": 1, "round": 7}]}),
            json!({"kind": "checkpoint.fix.done", "checkpoint": "K-9"}),
            json!({"kind": "checkpoint.fix.done", "checkpoint": "K-5"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(
            states(&f),
            [("r5.1", "open"), ("r6.1", "open"), ("r7.1", "fixed")]
        );
    }

    #[test]
    fn a_review_after_the_fix_confirms_a_finding_or_opens_it_again() {
        // The events as the old engine wrote them: a fix that must be confirmed, and the review's answer.
        let open = |round: u64| {
            let mut e = fix_open(round);
            e["confirm"] = json!(true);
            e
        };
        let done = json!({"kind": "checkpoint.fix.done", "checkpoint": "K-5"});
        let review = |result: &str, confirmed: Value, still: Value| {
            json!({"kind": "checkpoint.review.done", "checkpoint": "K-5", "round": 9, "result": result,
                   "confirmed": confirmed, "still_open": still})
        };
        let still = json!([{"id": "r5.1", "why": "not at night"}]);
        let mut events = vec![human(5, "first"), open(5), done.clone()];
        let state = |events: &[Value]| {
            let f = read("x/y", log(events), none(), "y");
            f.findings[0].state.clone()
        };
        assert_eq!(state(&events), "answered");
        // A review that was stopped judges nothing.
        events.push(review("aborted", json!(["r5.1"]), json!([])));
        assert_eq!(state(&events), "answered");
        events.push(review("findings", json!([]), still));
        assert_eq!(state(&events), "open");
        // An amendment can answer a finding too: the review's word is enough, with no fix.
        let amended = [
            human(5, "first"),
            review("clean", json!(["r5.1"]), json!([])),
        ];
        assert_eq!(state(&amended), "fixed");
        // A second fix, confirmed this time.
        events.extend([open(5), done]);
        assert_eq!(state(&events), "answered");
        events.push(review("clean", json!(["r5.1"]), json!([])));
        assert_eq!(state(&events), "fixed");
    }

    #[test]
    fn a_proposal_nobody_decided_is_still_in_the_facts() {
        let ws = log(&[
            json!({"kind": "rule.proposed", "space": "x", "rule": "P-1", "text": "Ask first"}),
            json!({"kind": "rule.proposed", "space": "x", "rule": "P-2", "text": "Never ask",
                   "source": "human", "quote": "never ask me that"}),
            json!({"kind": "rule.accepted", "space": "x", "rule": "P-1", "quote": "yes"}),
        ]);
        let f = read(
            "x/y",
            log(&[json!({"kind": "project.init"})]),
            Some(ws),
            "y",
        );
        let r: Vec<_> = f
            .rules
            .iter()
            .map(|r| (&*r.id, &*r.how, &*r.quote))
            .collect();
        assert_eq!(
            r,
            [
                ("P-1", "accepted", "yes"),
                ("P-2", "proposed", "never ask me that")
            ]
        );
    }

    #[test]
    fn a_decided_rule_keeps_the_message_it_was_proposed_from() {
        // The turn of a proposal is one of the log of the intent it names, though the line lies in the
        // workspace log.
        let own = log(&[
            json!({"kind": "project.init"}),
            json!({"kind": "human.turn", "text": "Never ask me that. Look it up yourself."}),
        ]);
        let from = |id: &str, intent: &str| {
            json!({"kind": "rule.proposed", "space": "x", "intent": intent, "rule": id, "text": "Look it up",
                   "source": "human", "quote": "Never ask me that", "turn": 2})
        };
        let ws = log(&[
            json!({"kind": "human.turn", "text": "the first message of the workspace"}),
            json!({"kind": "human.turn", "text": "a message about something else"}),
            from("P-1", "y"),
            from("P-2", "other"),
            from("P-3", "y"),
            json!({"kind": "rule.accepted", "space": "x", "rule": "P-1", "quote": "yes"}),
            json!({"kind": "rule.declined", "space": "x", "rule": "P-2", "quote": "no"}),
        ]);
        let f = read("x/y", own, Some(ws), "y");
        let of = |id: &str| f.rules.iter().find(|r| r.id == id).unwrap();
        let whole = "Never ask me that. Look it up yourself.";
        assert_eq!((&*of("P-1").quote, &*of("P-1").text), ("yes", "Look it up"));
        assert_eq!(of("P-1").from_quote, "Never ask me that");
        assert_eq!(of("P-1").from_words, whole);
        // The log of another intent is not read, so its words are not known and no others stand in for them.
        assert_eq!(of("P-2").from_quote, "Never ask me that");
        assert_eq!(of("P-2").from_words, "");
        // One that nobody decided has them as its own.
        assert_eq!((&*of("P-3").words, &*of("P-3").from_words), (whole, ""));
    }

    #[test]
    fn neither_the_review_of_a_fix_nor_the_judge_settles_a_finding_for_the_human() {
        let ids = json!([{"index": 1, "round": 5}]);
        let events = [
            human(5, "first"),
            human(6, "second"),
            json!({"kind": "checkpoint.fix.finding.settle", "checkpoint": "K-5", "ids": ids}),
            json!({"kind": "checkpoint.finding.settle", "checkpoint": "K-5", "fate": "accepted",
                   "by": "judge", "ids": [{"index": 1, "round": 6}]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(states(&f), [("r5.1", "open"), ("r6.1", "settled by judge")]);
    }

    #[test]
    fn a_step_gate_leaves_the_ids_of_another_step_approved() {
        let step = |gate: &str, id: &str| {
            [
                json!({"kind": "gate.open", "gate": gate, "gate_kind": "checkpoint-step", "round": 1,
                       "ref": id, "snapshot": snap(&[(id, "checkpoint")])}),
                json!({"kind": "gate.approve", "gate": gate, "quote": "ok", "turn": 0}),
            ]
        };
        let events = [
            step("K-1-r1", "K-1"),
            step("K-1-r2", "K-1"),
            step("K-2-r1", "K-2"),
        ]
        .concat();
        let f = read("x/y", log(&events), none(), "y");
        let ids: Vec<&str> = f.approved.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["K-1", "K-2"]);
        assert!(f.dropped.is_empty());
    }

    fn gate(id: &str, kind: &str) -> [Value; 2] {
        [
            json!({"kind": "gate.open", "gate": "g", "gate_kind": "idea", "round": 1,
                   "snapshot": snap(&[(id, kind)])}),
            json!({"kind": "gate.approve", "gate": "g", "quote": "ok", "turn": 0}),
        ]
    }

    fn amended(amend: &str, by: Value, content: Value) -> Value {
        json!({"kind": "amend.approve", "amend": amend, "by": by, "quote": "", "content": content})
    }

    #[test]
    fn what_the_judge_approved_stands_beside_the_humans_entry() {
        let changed = json!({"D-1": {"h": "new", "rec": rec("D-1", "decision", "judged")},
                             "D-2": {"h": "x", "rec": rec("D-2", "decision", "only judged")}});
        let mut events = gate("D-1", "decision").to_vec();
        events.push(amended("A-1", json!("judge"), changed));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved.len(), 1);
        assert_eq!(f.approved[0].title, "title D-1");
        let c: Vec<_> = f
            .changed_by_judge
            .iter()
            .map(|c| (&*c.id, &*c.title, &*c.by, c.seen))
            .collect();
        assert_eq!(
            c,
            [
                ("D-1", "judged", "judge", false),
                ("D-2", "only judged", "judge", false)
            ]
        );
        // The human saw it, which approves nothing; then the human approved it, which does.
        events.push(json!({"kind": "amend.judge.seen", "amend": "A-1", "amends": ["A-1", "A-2"]}));
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.changed_by_judge.iter().all(|c| c.seen));
        assert_eq!(f.approved.len(), 1);
        events.push(amended(
            "A-3",
            Value::Null,
            json!({"D-1": {"h": "new", "rec": rec("D-1", "decision", "judged")}}),
        ));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.approved[0].title, "judged");
        assert_eq!(f.changed_by_judge.len(), 1);
    }

    #[test]
    fn a_record_the_judge_left_as_it_was_or_never_knew_is_no_change() {
        let mut events = gate("D-1", "decision").to_vec();
        events.push(amended(
            "A-1",
            json!("judge"),
            json!({"D-1": {"h": "hash-D-1"}, "D-9": {"h": "missing"}}),
        ));
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.changed_by_judge.is_empty());
        events.push(amended(
            "A-2",
            json!("judge"),
            json!({"D-1": {"h": "missing"}}),
        ));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(
            f.approved.len(),
            1,
            "the judge takes nothing the human approved"
        );
        assert!(f.changed_by_judge[0].removed);
        assert_eq!(f.changed_by_judge[0].title, "title D-1");
    }

    #[test]
    fn an_amendment_that_removes_a_record_drops_it_and_names_itself() {
        let gone = json!({"D-1": {"h": "missing"}});
        let mut events = gate("D-1", "decision").to_vec();
        events.push(amended("A-1", Value::Null, gone));
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        assert_eq!(f.dropped[0].left_out_by, "amend:A-1");
        assert_eq!(f.dropped[0].title, "title D-1");
        // Approved again, it is dropped no more.
        events.extend(gate("D-1", "decision"));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!((f.approved.len(), f.dropped.len()), (1, 0));
    }

    #[test]
    fn a_record_approved_before_it_was_written_counts_once_it_is() {
        let mut events = gate("U-1", "unit").to_vec();
        events.push(amended(
            "A-1",
            Value::Null,
            json!({"U-2": {"h": "missing"}}),
        ));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!((f.approved.len(), f.dropped.len()), (1, 0));
        events.push(json!({"kind": "amend.bind", "id": "U-2", "content_h": "now"}));
        let f = read("x/y", log(&events), none(), "y");
        let u2 = &f.approved[1];
        assert_eq!(
            (&*u2.id, &*u2.kind, &*u2.hash, &*u2.source),
            ("U-2", "unit", "now", "amend:A-1")
        );
    }

    /// The texts of an id as `by source words`, and `gone` for one that was taken away.
    fn texts(list: &[Text]) -> Vec<String> {
        let words = |t: &Text| match &t.record {
            Some(r) => s(r, "text"),
            None if t.removed => "gone".into(),
            None => "no text".into(),
        };
        list.iter()
            .map(|t| format!("{} {} {}", t.by, t.source, words(t)))
            .collect()
    }

    fn worded(words: &str) -> Value {
        json!({"D-1": {"h": format!("h {words}"),
                       "rec": {"id": "D-1", "kind": "decision", "title": "T", "text": words}}})
    }

    #[test]
    fn a_text_the_judge_put_back_is_no_newer_text_of_the_human() {
        let mut events = vec![
            amended("A-1", Value::Null, worded("one")),
            amended("A-2", json!("judge"), worded("two")),
            amended("A-3", json!("judge"), worded("one")),
            amended("A-4", Value::Null, worded("one")),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let d = &f.approved[0];
        assert_eq!((&*d.source, d.seq), ("amend:A-1", 1));
        assert_eq!(d.confirmed_by.as_ref().unwrap().source, "amend:A-4");
        assert!(f.changed_by_judge.is_empty());
        assert_eq!(
            texts(&d.texts),
            [
                "human amend:A-1 one",
                "judge amend:A-2 two",
                "judge amend:A-3 one"
            ]
        );
        // The human put their own text back over the judge's: from then on it is in force again.
        events.push(amended("A-5", json!("judge"), worded("three")));
        events.push(amended("A-6", Value::Null, worded("one")));
        let f = read("x/y", log(&events), none(), "y");
        let d = &f.approved[0];
        assert_eq!(d.source, "amend:A-6");
        assert!(d.confirmed_by.is_none());
        assert_eq!(texts(&d.texts).last().unwrap(), "human amend:A-6 one");
    }

    #[test]
    fn a_second_verdict_on_the_same_text_leaves_the_change_with_the_first_amendment() {
        let mut events = gate("D-1", "decision").to_vec();
        events.push(amended("A-1", json!("judge"), worded("two")));
        events.push(json!({"kind": "amend.judge.seen", "amend": "A-1"}));
        events.push(amended("A-2", json!("judge"), worded("two")));
        let f = read("x/y", log(&events), none(), "y");
        let c = &f.changed_by_judge[0];
        assert_eq!((&*c.amend, c.seen, c.texts.len()), ("A-1", true, 2));
        // Another text is a change of its own, which nobody saw yet.
        events.push(amended("A-3", json!("judge"), worded("three")));
        let f = read("x/y", log(&events), none(), "y");
        let c = &f.changed_by_judge[0];
        assert_eq!((&*c.amend, c.seen, c.texts.len()), ("A-3", false, 3));
    }

    #[test]
    fn what_was_left_out_and_approved_again_has_a_new_source_and_its_whole_history() {
        let plan = |gate: &str, items: &[(&str, &str)]| {
            [
                json!({"kind": "gate.open", "gate": gate, "gate_kind": "plan", "snapshot": snap(items)}),
                json!({"kind": "gate.approve", "gate": gate, "quote": "ok"}),
            ]
        };
        let both = [("U-1", "unit"), ("U-2", "unit")];
        let events = [plan("r1", &both), plan("r2", &both[..1]), plan("r3", &both)].concat();
        let f = read("x/y", log(&events[..4]), none(), "y");
        assert_eq!(f.dropped[0].kind, "unit");
        assert_eq!(texts(&f.dropped[0].texts)[1], "human gate:r2 gone");
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.dropped.is_empty());
        let sources: Vec<&str> = f.approved.iter().map(|a| &*a.source).collect();
        assert_eq!(sources, ["gate:r1", "gate:r3"]);
        assert_eq!(f.approved[1].texts.len(), 3);
    }

    #[test]
    fn a_removal_approved_twice_keeps_the_first_and_the_id_is_not_lost() {
        let gone = json!({"D-1": {"h": "missing"}});
        let mut events = gate("D-1", "decision").to_vec();
        events.push(amended("A-1", Value::Null, gone.clone()));
        events.push(amended("A-2", Value::Null, gone));
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.dropped.len(), 1);
        assert_eq!(f.dropped[0].left_out_by, "amend:A-1");
        assert_eq!(f.dropped[0].texts.len(), 2);
    }

    #[test]
    fn a_hash_gets_its_record_from_a_later_approval_and_the_order_of_fields_is_no_change() {
        let bound = json!({"kind": "amend.bind", "id": "D-1", "content_h": "h one"});
        let other_order = r#"{"text": "one", "title": "T", "kind": "decision", "id": "D-1"}"#;
        let other_order: Value = serde_json::from_str(other_order).unwrap();
        let events = [
            amended("A-1", Value::Null, json!({"D-1": {"h": "missing"}})),
            bound,
            amended("A-2", Value::Null, worded("one")),
            amended(
                "A-3",
                Value::Null,
                json!({"D-1": {"h": "x", "rec": other_order}}),
            ),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let d = &f.approved[0];
        assert_eq!(
            (&*d.source, &*d.kind, &*d.title),
            ("amend:A-1", "decision", "T")
        );
        assert_eq!(d.confirmed_by.as_ref().unwrap().source, "amend:A-3");
        assert_eq!(texts(&d.texts), ["human amend:A-1 one"]);
    }

    #[test]
    fn the_log_says_of_a_merge_only_what_had_landed_by_then() {
        let land = |unit: &str| json!({"kind": "unit.land", "unit": unit, "checkpoint": "K-1", "tip": "t"});
        let close = json!({"kind": "checkpoint.close", "checkpoint": "K-1", "merged": true});
        let mut events = vec![land("U-1"), close, land("U-2")];
        let on = |events: &[Value]| -> Vec<String> {
            let f = read("x/y", log(events), none(), "y");
            f.units.landed.iter().map(|u| u.on_main.clone()).collect()
        };
        assert_eq!(on(&events), ["yes", "unknown"]);
        events.push(land("U-1"));
        assert_eq!(on(&events), ["unknown", "unknown"], "landed anew since");
        let mut f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.checkpoints.merged, ["K-1"]);
        events.push(
            json!({"kind": "amend.approve", "amend": "A-1", "content": {},
                           "reopen_checkpoints": ["K-1"]}),
        );
        f = read("x/y", log(&events), none(), "y");
        assert!(f.checkpoints.merged.is_empty());
    }

    #[test]
    fn a_simulated_approval_is_counted_and_approves_nothing() {
        let mut events = gate("D-1", "decision").to_vec();
        events[1]["simulated"] = json!(true);
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.approved.is_empty());
        assert_eq!(f.simulated_approvals, 1);
        assert_eq!(f.gates[1].event, "simulated");
    }

    #[test]
    fn a_rule_carries_its_own_words_and_those_of_another_space_are_left_out() {
        // The shape the old engine wrote: the message in the event, and the log its turn lies in.
        let said = |kind: &str, space: &str, id: &str| {
            json!({"kind": kind, "space": space, "rule": id, "id": id, "log": "x/y", "turn": 1,
                   "quote": format!("{id} yes"), "message": format!("{id} yes, for all")})
        };
        let ws = log(&[
            json!({"kind": "human.turn", "text": "a message about something else"}),
            json!({"kind": "rule.proposed", "space": "x", "rule": "P-1", "text": "Ask first"}),
            json!({"kind": "rule.proposed", "space": "z", "rule": "P-1", "text": "Never ask"}),
            said("rule.accepted", "x", "P-1"),
            said("rule.accepted", "z", "P-1"),
        ]);
        let f = read(
            "x/y",
            log(&[json!({"kind": "project.init"})]),
            Some(ws),
            "y",
        );
        assert_eq!(f.rules.len(), 1);
        assert_eq!(f.rules[0].text, "Ask first");
        assert_eq!(f.rules[0].words, "P-1 yes, for all");
        assert!(f.decisions.is_empty(), "a rule is listed once");
    }

    #[test]
    fn a_turn_of_a_log_not_read_gives_no_words_of_another_message() {
        let ws = log(&[
            json!({"kind": "human.turn", "text": "in the workspace"}),
            json!({"kind": "head.accept", "quote": "a", "turn": 1, "log": "workspace"}),
            json!({"kind": "head.accept", "quote": "b", "turn": 1, "log": "x/y"}),
            json!({"kind": "head.accept", "quote": "c", "turn": 1, "log": "x/other"}),
        ]);
        let own = log(&[json!({"kind": "human.turn", "text": "in the run"})]);
        let f = read("x/y", own, Some(ws), "y");
        let words: Vec<&str> = f.decisions.iter().map(|d| d.words.as_str()).collect();
        assert_eq!(words, ["in the workspace", "in the run", ""]);
    }

    #[test]
    fn a_parked_unit_keeps_its_place_and_reason_until_it_is_released_and_an_amendment_reopens_a_landed_one(
    ) {
        let mut events = vec![
            json!({"kind": "unit.start", "unit": "U-1", "branch": "b1"}),
            json!({"kind": "unit.park", "unit": "U-1", "reason": "three rounds"}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        assert_eq!(f.units.parked[0].branch, "b1");
        assert_eq!(f.units.parked[0].reason, "three rounds");
        events.push(json!({"kind": "unit.release", "unit": "U-1", "to": "fixing"}));
        events.push(json!({"kind": "unit.start", "unit": "U-2"}));
        events.push(json!({"kind": "unit.land", "unit": "U-2", "checkpoint": "K-1"}));
        events.push(json!({"kind": "checkpoint.close", "checkpoint": "K-1"}));
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.units.parked.is_empty());
        assert_eq!(f.units.started_not_landed[0].unit, "U-1");
        assert_eq!((f.units.landed.len(), f.checkpoints.closed.len()), (1, 1));
        events.push(
            json!({"kind": "amend.approve", "amend": "A-1", "content": {},
                           "reopen_units": ["U-2"], "reopen_checkpoints": ["K-1"]}),
        );
        let f = read("x/y", log(&events), none(), "y");
        assert!(f.units.landed.is_empty());
        assert_eq!(f.units.started_not_landed.len(), 2);
        assert_eq!(f.checkpoints.open, ["K-1"]);
    }

    #[test]
    fn a_verdict_says_what_it_judged_and_why_and_whether_the_human_saw_it() {
        let events = [
            json!({"kind": "amend.judge", "amend": "A-1", "verdict": "go", "reasons": ["same meaning"]}),
            json!({"kind": "finding.judge", "subject": "K-1", "findings": [
                {"id": "r1.1", "verdict": "accept", "reason": "small"},
                {"id": "r1.2", "verdict": "fix", "reason": "breaks a promise"}]}),
            json!({"kind": "release.judge", "subject": "U-1", "verdict": "release", "reason": "one more try"}),
            json!({"kind": "finding.judge.seen", "subject": "K-1", "subjects": ["K-1"]}),
        ];
        let f = read("x/y", log(&events), none(), "y");
        let j: Vec<_> = f
            .judged
            .iter()
            .map(|j| (&*j.subject, &*j.verdict, j.reasons.join("; "), j.seen))
            .collect();
        assert_eq!(
            j,
            [
                ("A-1", "go", "same meaning".to_string(), false),
                (
                    "K-1",
                    "accept, fix",
                    "r1.1: small; r1.2: breaks a promise".to_string(),
                    true
                ),
                ("U-1", "release", "one more try".to_string(), false),
            ]
        );
    }

    #[test]
    fn a_line_that_is_no_text_hides_nothing_after_it_and_a_long_message_is_whole() {
        let long = "word ".repeat(2000);
        let mut bytes = b"{\"kind\":\"project.init\"}\n{\"kind\":\"\xff\"}\n".to_vec();
        let turn = json!({"kind": "human.turn", "seq": 3, "text": long});
        let decided = json!({"kind": "head.accept", "seq": 4, "quote": "word", "turn": 3});
        bytes.extend(format!("{turn}\n{decided}\n").into_bytes());
        let f = read("x/y", Cursor::new(bytes), none(), "y");
        assert_eq!((f.log.events, f.log.unreadable_lines), (3, 1));
        assert_eq!(f.decisions[0].words, long);
    }

    #[test]
    fn every_shape_of_an_answer_is_read_from_its_record() {
        let ids = ["Q-1", "Q-2", "Q-3", "Q-4", "Q-5", "../Q-6"];
        let events: Vec<Value> = ids
            .iter()
            .map(|q| json!({"kind": "question.answered", "question": q, "turn": 1}))
            .collect();
        let mut f = read("x/y", log(&events), none(), "y");
        let dir = tempfile::tempdir().unwrap();
        let options = "[[options]]\nkey = \"a\"\ntext = \"One, with a comma\"\n[[options]]\nkey = \"b\"\ntext = \"Two\"\n";
        let write = |q: &str, head: &str| {
            let text = format!("title = \"T\"\n{head}\n{options}");
            std::fs::write(dir.path().join(format!("{q}.toml")), text).unwrap();
        };
        write(
            "Q-1",
            "answer = {choices = [\"a\", \"b\"], note = \"both\"}",
        );
        write("Q-2", "answer = \"plain words\"");
        write("Q-3", "answer = {text = \"a shape of its own\"}");
        write("Q-4", "answer = {choice = \"other\", other = \"neither\"}");
        answers_from_records(&mut f, dir.path());
        let a = &f.answers;
        assert_eq!(a[0].choice, "a, b");
        assert_eq!(a[0].chosen, ["One, with a comma", "Two"]);
        assert_eq!(a[0].note, "both");
        assert_eq!(a[1].other, "plain words");
        assert!(a[2].other.contains("a shape of its own"));
        assert_eq!((&*a[3].choice, &*a[3].other), ("other", "neither"));
        assert_eq!(
            (&*a[4].title, &*a[5].title),
            ("", ""),
            "no record, no title"
        );
    }
}
