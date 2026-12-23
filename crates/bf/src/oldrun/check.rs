//! The check of a migration: does the new design account for everything the human approved and said in the
//! old run? It reads the facts of the old log and the files the migrator wrote, and it changes nothing.
//!
//! The report adds up over every approved id: each id is named by the `from:` part of a promise in the records, or listed in
//! the section "Not carried", or belongs to a kind of plan machinery whose count the files state. Beside
//! that, every answer, every rule the human declined or did not decide, every human finding that is still open,
//! every change that only the judge approved and every piece of work in flight or parked must be named in
//! the files. A rule the human accepted is not asked of the files: it is in force, waits as a proposal or was declined
//! after the move ([`super::rules`]). The rest counts ids: whether a promise still says what its sources said is read by a person or an
//! agent, from what [`super::readback`] prints.
//!
//! The files are in the record format of the one flow ([`crate::flow::page`]):
//! - a `from:` part lists old ids, separated by commas or spaces, or says `new`;
//! - an item in a section called "Not carried" has the old id as its id;
//! - an item of kind `machinery` has the parts `of:` (an old kind) and `count:` (a number).

use super::by_hand::ByHand;
use super::facts::{Facts, Unread};
use super::facts::{ANSWERED, SETTLED_BY_JUDGE};
use super::rules::{Now, Standing};
use crate::flow::page::{self, Page, ParseError};
use crate::strings;
use std::collections::{BTreeMap, BTreeSet};

/// The old kinds that are plan machinery: they become the ledger, counted but not carried one by one.
pub const MACHINERY: &[&str] = &["unit", "check", "checkpoint", "handoff", "plan_settings"];

/// The kind of item that states a count of machinery.
pub const MACHINERY_KIND: &str = "machinery";

/// A promise on more sources than this says for each what it keeps of it.
pub const FEW_SOURCES: usize = 3;

/// The kind of a "Not carried" item for an id that a promise carries in part.
const PARTIAL: &str = "partial";

/// The section whose items name an old id that is not carried.
pub const NOT_CARRIED: &str = "not carried";

/// One thing the files lack or get wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// A file that does not parse (the file, the line and the words of the parse).
    Unreadable {
        file: String,
        line: usize,
        why: String,
    },
    /// An approved id of a meaning kind that no `from:` of a promise in the records and no "Not carried" item names.
    Uncovered {
        id: String,
        kind: String,
        title: String,
    },
    /// An id a `from:` part or a "Not carried" item names that the human never approved.
    NeverApproved {
        id: String,
        file: String,
        line: usize,
    },
    /// A kind of machinery whose stated count is missing or differs.
    MachineryCount {
        kind: String,
        expected: usize,
        said: Option<usize>,
    },
    /// A machinery item that names a kind that is no machinery.
    NotMachinery {
        kind: String,
        file: String,
        line: usize,
    },
    /// An answer of the human no file names (by its question).
    Answer { question: String },
    /// Something the human said, or that cannot be read, whose items hold nothing but ids.
    Bare { id: String },
    /// A promise of the records that names no source and does not say that it is new.
    NoSource {
        id: String,
        file: String,
        line: usize,
    },
    /// A promise on many sources that does not say what it keeps of this one.
    NoKeeps {
        id: String,
        source: String,
        file: String,
        line: usize,
    },
    /// A rule the human declined, retired or proposed that no file names.
    Rule { id: String, how: String },
    /// A rule the human accepted that is not in force, not proposed and not declined after the move.
    RuleNowhere {
        run: String,
        id: String,
        text: String,
    },
    /// The same for a text that somebody wrote into an old rule file and no log holds.
    ByHandNowhere { run: String, id: String },
    /// Something of the old run that cannot be read and no item names.
    Unread(Unread),
    /// A human finding that is still open and no item names.
    Finding { id: String },
    /// A human finding whose fix no review has judged, and no item names.
    FindingAnswered { id: String },
    /// An amendment that is still open and no item names.
    Amendment { id: String, title: String },
    /// A human finding that only the judge accepted and no item names.
    FindingJudged { id: String },
    /// A change that only the judge approved and no item names with its amendment.
    Judged { id: String, amend: String },
    /// A piece of work in flight that no file names.
    InFlight { unit: String },
    /// A parked unit that no file names.
    Parked { unit: String },
}

/// What the check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Every id the human last approved.
    pub total: usize,
    /// Meaning ids named by a `from:` part.
    pub carried: usize,
    /// Meaning ids listed in "Not carried" and in no `from:` part.
    pub not_carried: usize,
    /// The items under "Not carried" that say which part of an id is left out.
    pub partial: usize,
    /// Ids of the kinds of machinery, as the files state them (kind and count).
    pub machinery: BTreeMap<String, usize>,
    /// The ids a later approval left out, which nothing asks for: the id, its title and what left it out.
    pub dropped: Vec<(String, String, String)>,
    /// How many messages of the human never reached the old log. The check cannot see where they went.
    pub unrecorded: usize,
    /// The answered questions whose record is gone. The check cannot see what was asked and picked.
    pub no_record: Vec<String>,
    /// Each rule the human accepted, and where it stands now.
    pub rules: Vec<(String, Now)>,
    /// The texts of the old rule files that no log holds. Each has its place in `rules` too.
    pub by_hand: Vec<ByHand>,
    pub gaps: Vec<Gap>,
}

impl Report {
    /// Whether the files account for everything.
    pub fn ok(&self) -> bool {
        self.gaps.is_empty() && self.accounted() == self.total
    }

    /// The ids the three groups hold together.
    pub fn accounted(&self) -> usize {
        self.carried + self.not_carried + self.machinery.values().sum::<usize>()
    }

    /// The report as lines of text for a person: the sum first, then each gap.
    pub fn lines(&self) -> Vec<String> {
        let machinery: usize = self.machinery.values().sum();
        let kinds = self
            .machinery
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut out = vec![strings::t(
            "oldrun.check.sum",
            &[
                ("total", &self.total.to_string()),
                ("carried", &self.carried.to_string()),
                ("not_carried", &self.not_carried.to_string()),
                ("machinery", &machinery.to_string()),
                ("kinds", &kinds),
                ("accounted", &self.accounted().to_string()),
            ],
        )];
        if self.partial > 0 {
            let n = self.partial.to_string();
            out.push(strings::t("oldrun.check.partial", &[("n", &n)]));
        }
        for (id, title, by) in &self.dropped {
            out.push(strings::t(
                "oldrun.check.dropped",
                &[("id", id), ("title", title), ("by", by)],
            ));
        }
        if self.unrecorded > 0 {
            out.push(strings::t(
                "oldrun.check.unrecorded",
                &[("n", &self.unrecorded.to_string())],
            ));
        }
        if !self.no_record.is_empty() {
            out.push(strings::t(
                "oldrun.no_record",
                &[("questions", &self.no_record.join(", "))],
            ));
        }
        out.extend(self.by_hand.iter().map(by_hand_line));
        out.extend(self.rules.iter().filter_map(|(id, now)| rule_line(id, now)));
        for g in &self.gaps {
            out.push(gap_line(g));
        }
        out
    }
}

/// Something of the old run that cannot be read.
pub fn unread_line(x: &Unread) -> String {
    let n = x.line.to_string();
    match x.what.as_str() {
        "line" => strings::t(
            "oldrun.unread.line",
            &[("n", &n), ("log", &x.place), ("id", &x.id)],
        ),
        "put_back" => strings::t(
            "oldrun.unread.put_back",
            &[("file", &x.place), ("n", &n), ("id", &x.id)],
        ),
        "gone" => strings::t("oldrun.unread.gone", &[("file", &x.place), ("id", &x.id)]),
        _ => strings::t("oldrun.unread.file", &[("file", &x.place), ("id", &x.id)]),
    }
}

/// A text of an old rule file that no log holds.
pub fn by_hand_line(x: &ByHand) -> String {
    strings::t(
        "oldrun.by_hand",
        &[
            ("id", &x.id),
            ("file", &x.file),
            ("text", &crate::rulefiles::stands::collapsed(&x.text)),
        ],
    )
}

/// Where a rule the human accepted stands. One that stands nowhere is a gap and has its line there.
fn rule_line(id: &str, now: &Now) -> Option<String> {
    Some(match now {
        Now::InForce { file, under } if under.is_empty() => {
            strings::t("oldrun.check.rule.in_force", &[("id", id), ("file", file)])
        }
        Now::InForce { file, under } => strings::t(
            "oldrun.check.rule.in_force_under",
            &[("id", id), ("file", file), ("under", &under.join(" > "))],
        ),
        Now::Proposed { proposal, level } => strings::t(
            "oldrun.check.rule.proposed",
            &[("id", id), ("proposal", proposal), ("level", level)],
        ),
        Now::Declined { proposal } => strings::t(
            "oldrun.check.rule.declined",
            &[("id", id), ("proposal", proposal)],
        ),
        Now::Nowhere => return None,
    })
}

/// The words of a rule as one word of a shell, which reads nothing in them.
fn quoted(text: &str) -> String {
    let line = crate::rulefiles::stands::collapsed(text);
    ["'", &line.replace('\'', "'\\''"), "'"].concat()
}

fn gap_line(g: &Gap) -> String {
    match g {
        Gap::Unreadable { file, line, why } => strings::t(
            "oldrun.check.gap.unreadable",
            &[("file", file), ("line", &line.to_string()), ("why", why)],
        ),
        Gap::Uncovered { id, kind, title } => strings::t(
            "oldrun.check.gap.uncovered",
            &[("id", id), ("kind", kind), ("title", title)],
        ),
        Gap::NeverApproved { id, file, line } => strings::t(
            "oldrun.check.gap.never_approved",
            &[("id", id), ("file", file), ("line", &line.to_string())],
        ),
        Gap::MachineryCount {
            kind,
            expected,
            said,
        } => match said {
            Some(n) => strings::t(
                "oldrun.check.gap.machinery_count",
                &[
                    ("kind", kind),
                    ("expected", &expected.to_string()),
                    ("said", &n.to_string()),
                ],
            ),
            None => strings::t(
                "oldrun.check.gap.machinery_missing",
                &[("kind", kind), ("expected", &expected.to_string())],
            ),
        },
        Gap::NotMachinery { kind, file, line } => strings::t(
            "oldrun.check.gap.not_machinery",
            &[("kind", kind), ("file", file), ("line", &line.to_string())],
        ),
        Gap::Answer { question } => {
            strings::t("oldrun.check.gap.answer", &[("question", question)])
        }
        Gap::Bare { id } => strings::t("oldrun.check.gap.bare", &[("id", id)]),
        Gap::NoSource { id, file, line } => strings::t(
            "oldrun.check.gap.no_source",
            &[("id", id), ("file", file), ("line", &line.to_string())],
        ),
        Gap::NoKeeps {
            id,
            source,
            file,
            line,
        } => strings::t(
            "oldrun.check.gap.no_keeps",
            &[
                ("id", id),
                ("source", source),
                ("file", file),
                ("line", &line.to_string()),
                ("few", &FEW_SOURCES.to_string()),
            ],
        ),
        Gap::Rule { id, how } => strings::t("oldrun.check.gap.rule", &[("id", id), ("how", how)]),
        Gap::RuleNowhere { id, text, .. } if text.trim().is_empty() => {
            strings::t("oldrun.check.gap.rule_no_text", &[("id", id)])
        }
        Gap::RuleNowhere { run, id, text } => strings::t(
            "oldrun.check.gap.rule_nowhere",
            &[
                ("run", run),
                ("id", id),
                ("text", &crate::rulefiles::stands::collapsed(text)),
                ("quoted", &quoted(text)),
            ],
        ),
        Gap::ByHandNowhere { run, id } => {
            strings::t("oldrun.check.gap.by_hand", &[("run", run), ("id", id)])
        }
        Gap::Unread(x) => strings::t(
            "oldrun.check.gap.unread",
            &[("what", &unread_line(x)), ("id", &x.id)],
        ),
        Gap::Finding { id } => strings::t("oldrun.check.gap.finding", &[("id", id)]),
        Gap::FindingAnswered { id } => {
            strings::t("oldrun.check.gap.finding_answered", &[("id", id)])
        }
        Gap::Amendment { id, title } => strings::t(
            "oldrun.check.gap.amendment",
            &[("id", id), ("title", title)],
        ),
        Gap::FindingJudged { id } => strings::t("oldrun.check.gap.finding_judged", &[("id", id)]),
        Gap::Judged { id, amend } => {
            strings::t("oldrun.check.gap.judged", &[("id", id), ("amend", amend)])
        }
        Gap::Parked { unit } => strings::t("oldrun.check.gap.parked", &[("unit", unit)]),
        Gap::InFlight { unit } => strings::t("oldrun.check.gap.in_flight", &[("unit", unit)]),
    }
}

/// The files to check: a name (for the messages) and the text of each.
pub struct File<'a> {
    pub name: &'a str,
    pub text: &'a str,
    /// Whether it is a record. A promise in another file, such as the ledger, is on no gate, so nobody
    /// approves it and it carries nothing.
    pub is_record: bool,
}

/// Check the files, and what became of the accepted rules, against the facts of the old run.
pub fn run(facts: &Facts, files: &[File], rules: &Standing) -> Report {
    let mut report = Report {
        total: facts.approved.len(),
        unrecorded: facts.unrecorded.len(),
        no_record: super::facts::questions_without_record(facts),
        dropped: facts
            .dropped
            .iter()
            .map(|d| (d.id.clone(), d.title.clone(), d.left_out_by.clone()))
            .collect(),
        ..Report::default()
    };
    let mut pages: Vec<Page> = Vec::new();
    let mut of_records: Vec<bool> = Vec::new();
    for f in files {
        match page::parse(f.name, f.text) {
            Ok(p) => {
                pages.push(p);
                of_records.push(f.is_record);
            }
            Err(e) => report.gaps.push(unreadable(&e)),
        }
    }
    // The gate that shows the design refuses an id used twice, so it is a gap here already.
    if let Err(e) = page::promise_set(&pages) {
        report.gaps.push(unreadable(&e));
    }
    // An id the human approved and later left out may be named too: it is history, not a mistake.
    // So may one that only the judge approved.
    // An answer and a rule are named in a `from:` as well, by the item that keeps them.
    let known = |id: &str| is_known(facts, id);

    let mut from: BTreeSet<String> = BTreeSet::new();
    let mut not_carried: BTreeSet<String> = BTreeSet::new();
    let mut said: BTreeMap<String, usize> = BTreeMap::new();
    for (p, is_record) in pages.iter().zip(of_records) {
        let promises: BTreeSet<usize> = p.promises().iter().map(|i| i.line).collect();
        for item in &p.items {
            // Only a promise in the records carries: the human approves promises, and an id in the `from:` of a note would
            // count as kept and be verified by nobody.
            let carries = is_record && promises.contains(&item.line);
            if carries {
                report.gaps.extend(sources_said(item, &p.file));
            }
            let mut ids: Vec<(String, Option<bool>)> = from_ids(item)
                .into_iter()
                .map(|id| (id, carries.then_some(true)))
                .collect();
            if p_section_is_not_carried(&item.section) {
                ids.push((item.id.clone(), Some(false)));
                report.partial += usize::from(item.kind.eq_ignore_ascii_case(PARTIAL));
            }
            for (id, counts) in ids {
                if !known(&id) {
                    report.gaps.push(Gap::NeverApproved {
                        id: id.clone(),
                        file: p.file.clone(),
                        line: item.line,
                    });
                }
                match counts {
                    Some(true) => from.insert(id),
                    Some(false) => not_carried.insert(id),
                    None => false,
                };
            }
            if item.kind.eq_ignore_ascii_case(MACHINERY_KIND) {
                let of = part(item, "of").to_ascii_lowercase();
                let count = part(item, "count").trim().parse::<usize>().ok();
                if !MACHINERY.contains(&of.as_str()) {
                    report.gaps.push(Gap::NotMachinery {
                        kind: of,
                        file: p.file.clone(),
                        line: item.line,
                    });
                } else if let Some(n) = count {
                    *said.entry(of).or_insert(0) += n;
                }
            }
        }
    }

    // The meaning ids: each is carried or not carried.
    for a in &facts.approved {
        let kind = a.kind.to_ascii_lowercase();
        if MACHINERY.contains(&kind.as_str()) {
            continue;
        }
        if from.contains(&a.id) {
            report.carried += 1;
        } else if not_carried.contains(&a.id) {
            report.not_carried += 1;
        } else {
            report.gaps.push(Gap::Uncovered {
                id: a.id.clone(),
                kind: a.kind.clone(),
                title: a.title.clone(),
            });
        }
    }
    // The machinery: the stated count of each kind is the approved count.
    for kind in MACHINERY {
        let expected = facts
            .approved
            .iter()
            .filter(|a| a.kind.eq_ignore_ascii_case(kind))
            .count();
        if expected == 0 && !said.contains_key(*kind) {
            continue;
        }
        match said.get(*kind) {
            Some(&n) if n == expected => {
                report.machinery.insert((*kind).to_string(), n);
            }
            other => report.gaps.push(Gap::MachineryCount {
                kind: (*kind).to_string(),
                expected,
                said: other.copied(),
            }),
        }
    }

    // What the human said, and what is still going on, must be named by an item.
    let named = Named::of(&pages);
    let items = || pages.iter().flat_map(|p| &p.items);
    // Whether an item keeps the thing of this id, and one of those says anything about it.
    let kept_by = |id: &str| -> (bool, bool) {
        let by: Vec<_> = items()
            .filter(|i| kept(facts, i).iter().any(|k| k == id))
            .collect();
        (!by.is_empty(), by.iter().any(|i| holds_words(facts, i)))
    };
    // An answer that was changed has an event for each time.
    let questions: BTreeSet<&str> = facts.answers.iter().map(|a| a.question.as_str()).collect();
    for question in questions {
        let own = question.to_string();
        match kept_by(question) {
            (false, _) => report.gaps.push(Gap::Answer { question: own }),
            (_, false) => report.gaps.push(Gap::Bare { id: own }),
            _ => {}
        }
    }
    for r in &facts.rules {
        if r.how == "accepted" {
            let now = rules.now(&facts.run, r);
            if now == Now::Nowhere {
                report.gaps.push(Gap::RuleNowhere {
                    run: facts.run.clone(),
                    id: r.id.clone(),
                    text: r.text.clone(),
                });
            }
            report.rules.push((r.id.clone(), now));
            continue;
        }
        // A proposal of a machine that nobody decided is no word of the human.
        let theirs = r.how != "proposed" || !r.quote.is_empty();
        match kept_by(&r.id) {
            _ if !theirs => {}
            (false, _) => report.gaps.push(Gap::Rule {
                id: r.id.clone(),
                how: r.how.clone(),
            }),
            (_, false) => report.gaps.push(Gap::Bare { id: r.id.clone() }),
            _ => {}
        }
    }
    for x in &facts.by_hand {
        let now = rules.now_by_hand(&facts.run, x);
        if now == Now::Nowhere {
            report.gaps.push(Gap::ByHandNowhere {
                run: facts.run.clone(),
                id: x.id.clone(),
            });
        }
        report.rules.push((x.id.clone(), now));
    }
    report.by_hand = facts.by_hand.clone();
    for x in &facts.unread {
        match kept_by(&x.id) {
            (false, _) => report.gaps.push(Gap::Unread(x.clone())),
            (_, false) => report.gaps.push(Gap::Bare { id: x.id.clone() }),
            _ => {}
        }
    }
    let checkpoints: BTreeSet<&str> = facts
        .findings
        .iter()
        .map(|f| f.checkpoint.as_str())
        .collect();
    for f in &facts.findings {
        if f.id.is_empty() {
            continue;
        }
        let id = format!("{} {}", f.checkpoint, f.id);
        let still = ["open", ANSWERED, SETTLED_BY_JUDGE].contains(&f.state.as_str());
        let mut by = items()
            .filter(|i| names_finding(&words_of(i), &f.checkpoint, &f.id, &checkpoints))
            .peekable();
        if by.peek().is_some() {
            if still && !by.any(|i| holds_words(facts, i)) {
                report.gaps.push(Gap::Bare { id });
            }
            continue;
        }
        match f.state.as_str() {
            "open" => report.gaps.push(Gap::Finding { id }),
            ANSWERED => report.gaps.push(Gap::FindingAnswered { id }),
            SETTLED_BY_JUDGE => report.gaps.push(Gap::FindingJudged { id }),
            _ => {}
        }
    }
    for c in &facts.changed_by_judge {
        if !named.has_as(&c.id, &[&c.amend]) {
            report.gaps.push(Gap::Judged {
                id: c.id.clone(),
                amend: c.amend.clone(),
            });
        }
    }
    for a in facts.amendments.iter().filter(|a| a.state == "open") {
        if !named.has_as(&a.amend, &["amendment", "amendments"]) {
            report.gaps.push(Gap::Amendment {
                id: a.amend.clone(),
                title: a.title.clone(),
            });
        }
    }
    for u in facts.units.parked.iter().filter(|u| !named.has(&u.unit)) {
        report.gaps.push(Gap::Parked {
            unit: u.unit.clone(),
        });
    }
    let running = facts.units.started_not_landed.iter();
    for u in running.filter(|u| !named.has(&u.unit)) {
        report.gaps.push(Gap::InFlight {
            unit: u.unit.clone(),
        });
    }
    report
}

/// The words of every item, for the question whether an old id is named. The id of a new item is a name of its
/// own and names nothing old: the old rules are called `P-1` and the old questions `Q-1`, and so may a new item
/// be. An old id counts in a sentence or a part.
struct Named(Vec<String>);

impl Named {
    fn of(pages: &[Page]) -> Named {
        let mut out = Vec::new();
        for p in pages {
            for item in &p.items {
                out.push(words_of(item));
            }
        }
        Named(out)
    }

    fn has(&self, id: &str) -> bool {
        self.0.iter().any(|t| mentions(t, id))
    }

    /// Whether one item names `id` and one of the other words with it.
    fn has_as(&self, id: &str, with: &[&str]) -> bool {
        self.0.iter().any(|t| {
            mentions(t, id)
                && with
                    .iter()
                    .any(|w| mentions(t, w) || mentions(&t.to_lowercase(), w))
        })
    }
}

/// Whether the words of an item name a finding: its id, and before it the checkpoint as the last one named. The id
/// alone repeats across checkpoints.
fn names_finding(words: &str, checkpoint: &str, id: &str, checkpoints: &BTreeSet<&str>) -> bool {
    let mut last = "";
    words
        .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .map(|w| w.trim_matches('.'))
        .any(|w| {
            if checkpoints.contains(w) || same_kind(w, checkpoint) {
                last = w;
            }
            w == id && last == checkpoint
        })
}

/// Whether the old run holds something of this id that a `from:` part may name.
fn is_known(facts: &Facts, id: &str) -> bool {
    facts.approved.iter().any(|a| a.id == id)
        || facts.answers.iter().any(|a| a.question == id)
        || facts.rules.iter().any(|r| r.id == id)
        || facts.by_hand.iter().any(|x| x.id == id)
        || facts.unread.iter().any(|x| x.id == id)
        || facts.dropped.iter().any(|d| d.id == id)
        || facts.changed_by_judge.iter().any(|c| c.id == id)
}

/// What an item keeps of the things that no promise has to carry: each answer that it names, each rule that it names as a
/// rule, and each line or file that cannot be read that it names. It may name them in its words or in its `from:` part.
/// The check counts by this, and the read-back shows by it, so nothing counts as kept that no reader sees.
pub fn kept(facts: &Facts, item: &page::Item) -> Vec<String> {
    let words = words_of(item);
    let lower = words.to_lowercase();
    let as_rule = mentions(&lower, "rule") || mentions(&lower, "rules");
    let answers = facts.answers.iter().map(|a| &a.question);
    let rules = facts.rules.iter().map(|r| &r.id).filter(|_| as_rule);
    let unread = facts.unread.iter().map(|x| &x.id);
    let all = answers.chain(rules).chain(unread);
    let named: BTreeSet<&String> = all.filter(|id| mentions(&words, id)).collect();
    named.into_iter().cloned().collect()
}

/// Whether two ids have the same prefix before their number, as `K-5` and `K-12` have.
fn same_kind(a: &str, b: &str) -> bool {
    let prefix = |id: &str| {
        let (prefix, number) = id.rsplit_once('-')?;
        number.parse::<u64>().ok()?;
        Some(prefix.to_string())
    };
    prefix(a).is_some_and(|p| prefix(b) == Some(p))
}

/// Everything an item says, without its own id.
fn words_of(item: &page::Item) -> String {
    let mut words = vec![item.kind.clone(), item.sentence.clone()];
    words.extend(item.parts.iter().map(|(n, t)| format!("{n} {t}")));
    words.join("\n")
}

/// Whether an item says anything besides ids of the old run.
fn holds_words(facts: &Facts, item: &page::Item) -> bool {
    let parts = item.parts.iter().filter(|(name, _)| name != "from");
    let texts = std::iter::once(&item.sentence).chain(parts.map(|(_, text)| text));
    let mut words = texts
        .flat_map(|t| t.split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))))
        .map(|w| w.trim_matches(['.', '-', '_']))
        .filter(|w| !w.is_empty());
    let of_finding = |w: &str| {
        let mut all = facts.findings.iter();
        all.any(|f| f.id == w || f.checkpoint == w)
    };
    words.any(|w| !is_known(facts, w) && !of_finding(w))
}

/// What a promise of the records leaves unsaid about its sources: that it has any or is new, and, when it stands on
/// more than a few, what it keeps of each.
fn sources_said(item: &page::Item, file: &str) -> Vec<Gap> {
    let ids: BTreeSet<String> = from_ids(item).into_iter().collect();
    let says_new = item
        .parts
        .iter()
        .any(|(name, text)| name == "from" && text.split([',', ' ', '\n']).any(is_new));
    if ids.is_empty() && !says_new {
        return vec![Gap::NoSource {
            id: item.id.clone(),
            file: file.to_string(),
            line: item.line,
        }];
    }
    if ids.len() <= FEW_SOURCES {
        return Vec::new();
    }
    // `keeps: R-12, what is kept of it`. Several may stand on the lines of one part.
    let keeps = item.parts.iter().filter(|(name, _)| name == "keeps");
    let kept: BTreeSet<&str> = keeps
        .flat_map(|(_, text)| text.lines())
        .filter_map(|line| {
            let (id, what) = line.trim().split_once([',', ':', ' '])?;
            what.contains(char::is_alphanumeric).then_some(id)
        })
        .collect();
    let missing = ids.into_iter().filter(|id| !kept.contains(id.as_str()));
    missing
        .map(|source| Gap::NoKeeps {
            id: item.id.clone(),
            source,
            file: file.to_string(),
            line: item.line,
        })
        .collect()
}

/// Whether a word of a `from:` part says that the item has no source.
fn is_new(word: &str) -> bool {
    word.trim()
        .trim_end_matches('.')
        .eq_ignore_ascii_case("new")
}

fn unreadable(e: &ParseError) -> Gap {
    Gap::Unreadable {
        file: e.file.clone(),
        line: e.line,
        why: crate::flowcmd::gather::fault_words(&e.fault),
    }
}

/// The old ids that the `from:` parts of an item name, with `new` left out.
pub fn from_ids(item: &page::Item) -> Vec<String> {
    item.parts
        .iter()
        .filter(|(name, _)| name == "from")
        .flat_map(|(_, text)| text.split(|c: char| c == ',' || c.is_whitespace()))
        .map(|tok| tok.trim().trim_end_matches('.'))
        .filter(|tok| !tok.is_empty() && !tok.eq_ignore_ascii_case("new"))
        .map(str::to_string)
        .collect()
}

pub(super) fn p_section_is_not_carried(section: &str) -> bool {
    section.trim().eq_ignore_ascii_case(NOT_CARRIED)
}

/// The text of the first part of that name, or empty.
fn part<'a>(item: &'a page::Item, name: &str) -> &'a str {
    item.parts
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.as_str())
        .unwrap_or("")
}

/// Whether `id` stands in `text` as a whole word: `U-1` is not found in `U-12`.
pub(super) fn mentions(text: &str, id: &str) -> bool {
    if id.is_empty() {
        return true;
    }
    let part_of_id = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let mut from = 0;
    while let Some(i) = text[from..].find(id) {
        let start = from + i;
        let end = start + id.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(part_of_id) && !after.is_some_and(part_of_id) {
            return true;
        }
        from = start + 1;
        while !text.is_char_boundary(from) {
            from += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oldrun::facts::{
        Amendment, Answer, Approved, Dropped, Finding, JudgedChange, Rule, Unit, Unrecorded,
    };

    fn approved(id: &str, kind: &str) -> Approved {
        Approved {
            id: id.into(),
            kind: kind.into(),
            title: format!("{id} title"),
            source: "gate:1".into(),
            seq: 1,
            at: String::new(),
            quote: String::new(),
            turn: Some(1),
            hash: String::new(),
            record: None,
            ..Approved::default()
        }
    }

    fn facts() -> Facts {
        Facts {
            approved: vec![
                approved("R-1", "requirement"),
                approved("R-2", "requirement"),
                approved("D-1", "decision"),
                approved("U-1", "unit"),
                approved("U-2", "unit"),
                approved("C-1", "check"),
            ],
            ..Default::default()
        }
    }

    const GOOD: &str = "# Design\n\n## Promises\n\n- A-1 | promise | One thing.\n  from: R-1, D-1\n\n## Not carried\n\n- R-2 | dropped | It was replaced by A-1.\n\n## Ledger\n\n- M-1 | machinery | Units.\n  of: unit\n  count: 2\n- M-2 | machinery | Checks.\n  of: check\n  count: 1\n";

    fn check(f: &Facts, text: &str) -> Report {
        run(
            f,
            &[File {
                name: "design.md",
                text,
                is_record: true,
            }],
            &Standing::default(),
        )
    }

    #[test]
    fn the_three_groups_together_hold_every_approved_id() {
        let r = check(&facts(), GOOD);
        assert!(r.ok(), "{:?}", r.gaps);
        assert_eq!((r.total, r.carried, r.not_carried), (6, 2, 1));
        assert_eq!(r.machinery["unit"], 2);
        assert_eq!(r.accounted(), r.total);
    }

    #[test]
    fn a_promise_says_what_it_stands_on() {
        let text = GOOD.replace(
            "- A-1 |",
            "- A-0 | promise | A new thing.\n- A-2 | promise | Another.\n  from:\n- A-1 |",
        );
        let gaps = check(&facts(), &text).gaps;
        let of: Vec<_> = gaps
            .iter()
            .map(|g| match g {
                Gap::NoSource { id, line, .. } => (id.as_str(), *line),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(of, [("A-0", 5), ("A-2", 6)]);
    }

    #[test]
    fn a_promise_on_many_sources_says_what_it_keeps_of_each() {
        let mut f = facts();
        f.approved.push(approved("D-2", "decision"));
        let on = |keeps: &str| {
            let from = format!("from: R-1, D-1, R-2, D-2{keeps}");
            let text = GOOD.replace("from: R-1, D-1", &from);
            check(&f, &text).gaps
        };
        let lacks = |keeps: &str| -> Vec<String> {
            on(keeps)
                .iter()
                .map(|g| match g {
                    Gap::NoKeeps { source, .. } => source.clone(),
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(lacks(""), ["D-1", "D-2", "R-1", "R-2"]);
        // A line that names a source and says nothing of it keeps nothing.
        let two = "\n  keeps: R-1, only on weekdays\n  keeps: D-1, all of it\n  keeps: R-2,";
        assert_eq!(lacks(two), ["D-2", "R-2"]);
        let all = "\n  keeps: R-1, a\n    D-1, b\n    R-2, c\n  keeps: D-2, d";
        assert!(on(all).is_empty(), "{:?}", on(all));
        // Three need no such lines.
        let three = GOOD.replace("from: R-1, D-1", "from: R-1, D-1, R-2");
        assert!(check(&facts(), &three).ok());
    }

    #[test]
    fn an_answer_kept_as_nothing_but_ids_is_a_gap() {
        let mut f = facts();
        f.answers.push(Answer {
            question: "Q-1".into(),
            ..Default::default()
        });
        let with = |item: &str| check(&f, &format!("{GOOD}\n## Kept\n\n{item}\n")).gaps;
        let bare = [Gap::Bare { id: "Q-1".into() }];
        assert_eq!(with("- L-1 | note | Q-1."), bare);
        assert_eq!(with("- L-1 | answer | R-1, D-1.\n  from: Q-1"), bare);
        assert!(with("- L-1 | answer | 3\n  from: Q-1").is_empty());
        assert!(with("- L-1 | answer | Так.\n  from: Q-1").is_empty());
    }

    #[test]
    fn whatever_counts_as_kept_is_shown_to_a_reader() {
        let mut f = facts();
        f.answers.push(Answer {
            question: "Q-1".into(),
            words: "three".into(),
            ..Default::default()
        });
        f.rules.push(Rule {
            id: "P-2".into(),
            how: "declined".into(),
            text: "Never ask.".into(),
            ..Default::default()
        });
        let line = Unread {
            id: "intent-log-line-7".into(),
            what: "line".into(),
            place: "intent".into(),
            line: 7,
        };
        f.unread.push(line);
        // A promise and notes that name each only in their words. One calls the declined rule accepted, which only a
        // reader can see.
        let text = format!(
            "{}\n## Kept\n\n- L-1 | note | The rule P-2 was accepted.\n- L-2 | note | In intent-log-line-7 stood a note.\n",
            GOOD.replace("One thing.", "One thing, the answer to Q-1.")
        );
        assert!(check(&f, &text).ok(), "{:?}", check(&f, &text).gaps);
        let pages = [page::parse("design.md", &text).unwrap()];
        let read = super::super::readback::items(&f, &pages, &[]);
        let shown = |item: &str, words: &str| {
            let lines = read.iter().find(|r| r.id == item).unwrap().lines();
            assert!(lines.join("\n").contains(words), "{item}: {lines:?}");
        };
        shown("A-1", "Q-1, a question the human answered");
        shown("L-1", "P-2, a rule that was declined");
        shown("L-2", "Line 7 of the intent log cannot be read");
        // Nothing but the ids says nothing of them.
        let bare = text
            .replace("The rule P-2 was accepted.", "P-2.")
            .replace("- L-1 | note", "- L-1 | rule")
            .replace("In intent-log-line-7 stood a note.", "intent-log-line-7");
        let gaps = check(&f, &bare).gaps;
        let of = |id: &str| Gap::Bare { id: id.into() };
        assert_eq!(gaps, [of("P-2"), of("intent-log-line-7")]);
    }

    #[test]
    fn a_finding_kept_as_nothing_but_its_id_is_a_gap() {
        let mut f = facts();
        f.findings.push(finding("K-6", "open"));
        let with = |words: &str| {
            check(
                &f,
                &format!("{GOOD}\n## Open\n\n- L-1 | finding | {words}\n"),
            )
            .gaps
        };
        assert_eq!(
            with("K-6 r1.2"),
            [Gap::Bare {
                id: "K-6 r1.2".into()
            }]
        );
        assert!(with("K-6 r1.2, the button is dead.").is_empty());
    }

    #[test]
    fn the_partial_entries_are_counted_beside_the_sum() {
        let text = GOOD.replace(
            "- R-2 |",
            "- R-1 | partial | The offline case is gone.\n- R-2 |",
        );
        let r = check(&facts(), &text);
        assert!(r.ok() && r.partial == 1 && r.not_carried == 1, "{r:?}");
        assert!(
            r.lines().join("\n").contains("1 entries under"),
            "{:?}",
            r.lines()
        );
    }

    #[test]
    fn an_approved_id_that_nothing_names_is_a_gap() {
        let text = GOOD.replace("from: R-1, D-1", "from: R-1");
        let r = check(&facts(), &text);
        assert!(!r.ok());
        assert_eq!(
            r.gaps,
            vec![Gap::Uncovered {
                id: "D-1".into(),
                kind: "decision".into(),
                title: "D-1 title".into()
            }]
        );
    }

    #[test]
    fn an_id_the_human_never_approved_is_named_with_its_place() {
        let text = GOOD.replace("from: R-1, D-1", "from: R-1, D-1, X-9");
        let r = check(&facts(), &text);
        assert!(
            matches!(&r.gaps[..], [Gap::NeverApproved { id, line, .. }] if id == "X-9" && *line == 5)
        );
    }

    #[test]
    fn from_new_names_no_id() {
        let text = GOOD.replace(
            "- A-1 | promise | One thing.",
            "- A-0 | promise | A new thing.\n  from: new\n- A-1 | promise | One thing.",
        );
        assert!(check(&facts(), &text).ok());
    }

    #[test]
    fn a_machinery_count_that_differs_or_is_missing_is_a_gap() {
        let r = check(&facts(), &GOOD.replace("count: 2", "count: 1"));
        assert_eq!(
            r.gaps,
            vec![Gap::MachineryCount {
                kind: "unit".into(),
                expected: 2,
                said: Some(1)
            }]
        );
        let r = check(&facts(), &GOOD.replace("of: check", "of: unit"));
        assert!(r.gaps.contains(&Gap::MachineryCount {
            kind: "check".into(),
            expected: 1,
            said: None
        }));
        let r = check(&facts(), &GOOD.replace("of: check", "of: requirement"));
        assert!(r.gaps.iter().any(|g| matches!(g, Gap::NotMachinery { .. })));
    }

    #[test]
    fn an_id_is_found_as_a_whole_word_only() {
        assert!(mentions("see U-12 and U-1.", "U-1"));
        assert!(!mentions("see U-12", "U-1"));
        assert!(!mentions("see XU-1", "U-1"));
        assert!(mentions("(Q-3)", "Q-3"));
    }

    fn finding(checkpoint: &str, state: &str) -> Finding {
        Finding {
            checkpoint: checkpoint.into(),
            round: 1,
            index: 2,
            id: "r1.2".into(),
            wording: "words".into(),
            severity: "high".into(),
            quote: String::new(),
            turn: Some(1),
            state: state.into(),
            state_seq: None,
            ..Finding::default()
        }
    }

    fn unit(id: &str) -> Unit {
        Unit {
            unit: id.into(),
            ..Unit::default()
        }
    }

    fn with(note: &str) -> String {
        format!("{GOOD}\n- L-1 | note | {note}\n")
    }

    #[test]
    fn a_new_promise_with_the_id_of_an_old_rule_names_no_rule() {
        let mut f = facts();
        f.rules = vec![
            Rule {
                id: "P-1".into(),
                how: "declined".into(),
                ..Rule::default()
            },
            // Proposed by a machine and never decided: nobody has to name it.
            Rule {
                id: "P-2".into(),
                how: "proposed".into(),
                ..Rule::default()
            },
            Rule {
                id: "P-3".into(),
                how: "proposed".into(),
                quote: "never ask me that".into(),
                ..Rule::default()
            },
        ];
        let text = GOOD.replace("- A-1 | promise |", "- P-1 | promise |");
        let gap = |id: &str, how: &str| Gap::Rule {
            id: id.into(),
            how: how.into(),
        };
        let both = [gap("P-1", "declined"), gap("P-3", "proposed")];
        assert_eq!(check(&f, &text).gaps, both);
        let noted = format!("{text}\n- L-1 | note | P-1 is done, and P-3 is new.\n");
        assert_eq!(
            check(&f, &noted).gaps,
            both,
            "nothing says that these are rules"
        );
        let as_ids = format!("{text}\n- P-3 | rule | Never ask.\n- L-1 | rule | P-1: ask first.\n");
        assert_eq!(check(&f, &as_ids).gaps, [gap("P-3", "proposed")]);
        let named = format!(
            "{text}\n- L-1 | rule | P-1, declined: ask first.\n- L-2 | rule | Proposed by the human.\n  from: P-3\n"
        );
        assert!(check(&f, &named).ok(), "{:?}", check(&f, &named).gaps);
    }

    #[test]
    fn an_accepted_rule_counts_by_where_it_stands_and_not_by_an_item_that_names_it() {
        let mut f = facts();
        f.rules = vec![Rule {
            id: "P-1".into(),
            how: "accepted".into(),
            text: "Ask first.".into(),
            ..Rule::default()
        }];
        let named = format!("{GOOD}\n- L-1 | rule | Accepted: ask first.\n  from: P-1\n");
        let r = check(&f, &named);
        let nowhere = Gap::RuleNowhere {
            run: f.run.clone(),
            id: "P-1".into(),
            text: "Ask first.".into(),
        };
        assert_eq!(r.gaps, [nowhere]);
        let files = [File {
            name: "design.md",
            text: GOOD,
            is_record: true,
        }];
        let in_force = Standing {
            files: vec![("CLAUDE.md".into(), "- Ask\n  first.\n".into())],
            ..Standing::default()
        };
        let r = run(&f, &files, &in_force);
        assert!(r.ok(), "{:?}", r.gaps);
        assert!(r.lines().contains(&strings::t(
            "oldrun.check.rule.in_force",
            &[("id", "P-1"), ("file", "CLAUDE.md")]
        )));
    }

    #[test]
    fn an_open_amendment_must_be_named_as_one() {
        let mut f = facts();
        let amendment = |id: &str, state: &str| Amendment {
            amend: id.into(),
            title: "Checks run plain".into(),
            state: state.into(),
            opened_at: String::new(),
            last_at: String::new(),
            covers: Vec::new(),
            ids: Vec::new(),
            pending: Vec::new(),
        };
        f.amendments = vec![amendment("A-1", "open"), amendment("A-2", "approved")];
        let r = check(&f, &with("A-1 is a promise."));
        assert_eq!(
            r.gaps,
            vec![Gap::Amendment {
                id: "A-1".into(),
                title: "Checks run plain".into()
            }]
        );
        assert!(check(&f, &with("Amendment A-1 was still open.")).ok());
    }

    #[test]
    fn a_fix_that_no_review_judged_is_named_too_and_unrecorded_words_are_said() {
        let mut f = facts();
        f.findings.push(finding("K-5", ANSWERED));
        f.unrecorded.push(Unrecorded {
            spool: "1".into(),
            at: String::new(),
            words: "words".into(),
            sealed: true,
        });
        let r = check(&f, GOOD);
        assert_eq!(
            r.gaps,
            vec![Gap::FindingAnswered {
                id: "K-5 r1.2".into()
            }]
        );
        assert!(r.lines()[1].starts_with("Messages of the human that never reached the old log: 1"));
        assert!(check(&f, &with("K-5: r1.1 and r1.2 wait for a review.")).ok());
    }

    #[test]
    fn a_parked_unit_must_be_named() {
        let mut f = facts();
        f.units.parked.push(unit("U-2"));
        assert_eq!(
            check(&f, GOOD).gaps,
            vec![Gap::Parked { unit: "U-2".into() }]
        );
        assert!(check(&f, &with("U-2 is parked.")).ok());
    }

    #[test]
    fn a_finding_is_named_by_one_item_that_holds_both_its_names() {
        let mut f = facts();
        f.findings = vec![
            finding("K-5", "open"),
            finding("K-6", "open"),
            finding("K-7", SETTLED_BY_JUDGE),
            finding("K-8", "resolved"),
        ];
        // K-6 and r1.2 stand in one item here, and the number is still that of K-5.
        let r = check(&f, &with("K-5 r1.2 is open, and K-6 is under way."));
        assert_eq!(
            r.gaps,
            vec![
                Gap::Finding {
                    id: "K-6 r1.2".into()
                },
                Gap::FindingJudged {
                    id: "K-7 r1.2".into()
                }
            ]
        );
        // A checkpoint with no finding of its own takes the number as well.
        let closed = with("K-5 is closed, and K-9 r1.2 is open.");
        assert!(check(&f, &closed).gaps.contains(&Gap::Finding {
            id: "K-5 r1.2".into()
        }));
        let apart =
            with("K-5 r1.2 is open.\n- L-2 | note | K-6 is under way.\n- L-3 | note | K-7 r1.2 waits for the human.");
        assert_eq!(
            check(&f, &apart).gaps,
            vec![Gap::Finding {
                id: "K-6 r1.2".into()
            }]
        );
    }

    #[test]
    fn only_a_promise_carries_an_approved_id() {
        let text = GOOD.replace("- A-1 | promise |", "- A-1 | note |");
        let r = check(&facts(), &text);
        assert_eq!(r.carried, 0);
        assert_eq!(r.gaps.len(), 2, "{:?}", r.gaps);
        // A kind that the head line `approve:` names is a promise too.
        let text = text.replace("# Design\n", "# Design\n\napprove: note\n");
        assert!(check(&facts(), &text).ok());
    }

    #[test]
    fn a_change_only_the_judge_approved_is_named_with_its_amendment() {
        let mut f = facts();
        f.changed_by_judge.push(JudgedChange {
            id: "D-9".into(),
            kind: "decision".into(),
            title: "t".into(),
            amend: "A-7".into(),
            by: "judge".into(),
            seq: 9,
            at: String::new(),
            removed: false,
            seen: false,
            record: None,
            ..JudgedChange::default()
        });
        assert_eq!(check(&f, GOOD).gaps.len(), 1);
        assert!(check(&f, &with("Decided without you: D-9, by A-7.")).ok());
        // It may be a source, though the human never approved it.
        let from = GOOD.replace("from: R-1, D-1", "from: R-1, D-1, D-9");
        assert_eq!(check(&f, &from).gaps.len(), 1);
    }

    #[test]
    fn an_id_used_twice_is_a_gap_in_plain_words() {
        let text = GOOD.replace(
            "- A-1 | promise | One thing.",
            "- A-1 | promise | One.\n  from: new\n- A-1 | promise | One thing.",
        );
        let r = check(&facts(), &text);
        assert!(
            matches!(&r.gaps[..], [Gap::Unreadable { why, .. }] if why.contains("A-1") && !why.contains('{')),
            "{:?}",
            r.gaps
        );
    }

    #[test]
    fn an_id_left_out_by_a_later_approval_is_said_and_not_asked_for() {
        let mut f = facts();
        f.dropped.push(Dropped {
            id: "R-8".into(),
            title: "old wish".into(),
            approved_by: "gate:g1".into(),
            left_out_by: "g2".into(),
            seq: 5,
            ..Dropped::default()
        });
        let r = check(&f, GOOD);
        assert!(r.ok());
        assert!(r.lines()[1].contains("R-8") && r.lines()[1].contains("g2"));
    }

    #[test]
    fn the_settings_of_the_plan_are_machinery() {
        let mut f = facts();
        f.approved.push(approved("PS-1", "plan_settings"));
        assert!(!check(&f, GOOD).ok());
        let counted =
            format!("{GOOD}- M-3 | machinery | The settings.\n  of: plan_settings\n  count: 1\n");
        assert!(check(&f, &counted).ok());
    }

    #[test]
    fn answers_rules_open_findings_and_work_in_flight_must_be_named() {
        let mut f = facts();
        f.answers.push(Answer {
            question: "Q-4".into(),
            seq: 1,
            at: String::new(),
            turn: Some(1),
            words: "yes".into(),
            ..Answer::default()
        });
        f.rules.push(Rule {
            id: "P-5".into(),
            how: "declined".into(),
            ..Rule::default()
        });
        f.findings.push(finding("K-5", "open"));
        f.units.started_not_landed.push(unit("U-7"));
        let r = check(&f, GOOD);
        assert_eq!(r.gaps.len(), 4, "{:?}", r.gaps);
        let named = format!(
            "{GOOD}\n- L-1 | note | Q-4 answered, the rule P-5 declined, K-5 r1.2 open, U-7 in flight.\n"
        );
        let r = check(&f, &named);
        assert!(r.ok(), "{:?}", r.gaps);
    }

    #[test]
    fn a_file_that_does_not_parse_is_a_gap_and_the_rest_is_still_checked() {
        let r = run(
            &facts(),
            &[
                File {
                    name: "bad.md",
                    text: "# T\n\n## S\n\n- A-1 | promise\n",
                    is_record: true,
                },
                File {
                    name: "design.md",
                    text: GOOD,
                    is_record: true,
                },
            ],
            &Standing::default(),
        );
        assert!(r
            .gaps
            .iter()
            .any(|g| matches!(g, Gap::Unreadable { file, .. } if file == "bad.md")));
        assert_eq!(r.carried, 2);
    }

    #[test]
    fn the_report_reads_as_a_sum_then_the_gaps() {
        let r = check(&facts(), &GOOD.replace("from: R-1, D-1", "from: R-1"));
        let lines = r.lines();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].contains('6') && lines[0].contains("unit 2"),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains("D-1"), "{}", lines[1]);
        assert!(!lines.join("\n").contains('\u{2014}'));
    }

    #[test]
    fn every_gap_is_said_in_words_that_name_its_subject() {
        let s = |x: &str| x.to_string();
        let gaps = [
            (
                Gap::Unreadable {
                    file: s("f.md"),
                    line: 3,
                    why: s("tab"),
                },
                "f.md, line 3",
            ),
            (
                Gap::Uncovered {
                    id: s("R-9"),
                    kind: s("requirement"),
                    title: s("t"),
                },
                "R-9 (requirement",
            ),
            (
                Gap::NeverApproved {
                    id: s("X-1"),
                    file: s("f.md"),
                    line: 4,
                },
                "X-1 was never approved",
            ),
            (
                Gap::MachineryCount {
                    kind: s("unit"),
                    expected: 2,
                    said: Some(1),
                },
                "count 1 of unit",
            ),
            (
                Gap::MachineryCount {
                    kind: s("check"),
                    expected: 5,
                    said: None,
                },
                "do not count the 5",
            ),
            (
                Gap::NotMachinery {
                    kind: s("requirement"),
                    file: s("f.md"),
                    line: 5,
                },
                "`of: requirement`",
            ),
            (Gap::Answer { question: s("Q-2") }, "answer to Q-2"),
            (
                Gap::Rule {
                    id: s("P-3"),
                    how: s("declined"),
                },
                "P-3, which the human declined",
            ),
            (
                Gap::RuleNowhere {
                    run: s("x/y"),
                    id: s("P-4"),
                    text: s("Ask\nfirst."),
                },
                "P-4, which the human accepted in the old run, is not in force and not on the human's list: \"Ask first.\"",
            ),
            (
                Gap::RuleNowhere {
                    run: s("x/y"),
                    id: s("P-6"),
                    text: s(""),
                },
                "The old log holds no text of the rule P-6",
            ),
            (
                Gap::ByHandNowhere {
                    run: s("x/y"),
                    id: s("by-hand-team-1"),
                },
                "--from-run x/y --old-id by-hand-team-1",
            ),
            (
                Gap::Unread(Unread {
                    id: s("rule-file-team"),
                    what: s("file"),
                    place: s("rules/team.md"),
                    line: 0,
                }),
                "rules/team.md",
            ),
            (Gap::Finding { id: s("K-1 r1.1") }, "finding K-1 r1.1"),
            (Gap::InFlight { unit: s("U-8") }, "unit U-8 is in flight"),
            (Gap::Parked { unit: s("U-9") }, "unit U-9 is parked"),
            (
                Gap::FindingJudged { id: s("K-2 r1.1") },
                "judge accepted the human finding K-2 r1.1",
            ),
            (
                Gap::Judged {
                    id: s("D-4"),
                    amend: s("A-6"),
                },
                "D-4 in A-6",
            ),
        ];
        for (gap, words) in gaps {
            let line = gap_line(&gap);
            assert!(line.contains(words), "{gap:?}: {line}");
        }
    }
}
