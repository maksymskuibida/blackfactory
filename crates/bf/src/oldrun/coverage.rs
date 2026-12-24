//! Whether the new records name every unit of the approved texts ([`super::units`]): each one in a promise that keeps it, or under
//! "Not carried" with a reason. A text of a kind that claims nothing may be kept by a plain item as well. The engine
//! sees that a unit is named, and not whether the words beside it still say the same: that is for a reader.

use super::check::{from_ids, mentions, p_section_is_not_carried, says_new, MACHINERY};
use super::facts::{Approved, Facts, IDEA_FILE};
use super::keeping::bears;
use super::pairs::{self, Contradiction, Said};
use super::plan_fields::{self, is_of_plan, Sum};
use super::sentences::collapsed;
use super::units::{lines_of, pin, pins, units, Unit, Which, PINS, SEE, TITLE};
use crate::flow::fingerprint::LEFT_OUT;
use crate::flow::page::{Item, Page};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// The old kinds whose texts are claims, which become promises.
const CLAIMS: &[&str] = &[
    "requirement",
    "component",
    "screen",
    "journey",
    "target",
    "threat",
    "decision",
];

/// What an item gets wrong, or what of an approved text no item names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Brackets at the end of a line that name no units.
    Bracket(String),
    /// Units of an id that has no approved text to name.
    NoText(String),
    /// Units or a field that the text of this id does not have.
    NoUnit(String),
    /// The pin of this id is missing, or another one than the one given.
    Pin { of: String, now: String },
    /// A pin of an id that no line names, a second one of the same id, or an entry that is no pin.
    IdlePin(String),
    /// A condition that names no units, in a promise that does not say it is new.
    NoUnits(String),
    /// A promise says that it comes from this text, and no line says which units of it.
    FromOnly(String),
    /// An entry under "Not carried" that names units of another id.
    OtherId(String),
    /// Units that are not carried, and no word says why.
    NoReason,
    /// The whole text of a claim is not carried, and no later approved text is named that replaced it.
    WholeClaim,
    /// The text that is said to have replaced this one is not approved, or was approved earlier.
    NotLater(String),
    /// These units go because the human picked the other text, or because an entry says that it is the later one, and the entry of that contradiction does not quote them.
    NotPicked(String),
    /// `[by ID]` stands outside "Not carried".
    ByInPromise,
    /// An item that is no promise keeps units of a claim.
    ClaimInPlainItem(String),
    /// These units are kept by an item and stand under "Not carried" as well.
    Both(String),
    /// These units stand nowhere.
    Missing(String),
    /// The words that an entry under "Not carried" gives as the human's stand in no message of theirs that answers it.
    NotSaid(String),
    /// A promise that keeps units says something in a part of this name, where it names none.
    NamedPart(String),
    /// A `see:` part names no other item of the records.
    See(String),
    /// The words of a promise name another new record.
    IdInWords(String),
    /// The words of a promise name something of the old run.
    OldIdInWords(String),
}

/// A fault and its place. One of an approved text that no item names has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub id: String,
    pub place: Option<(String, usize)>,
    pub what: What,
}

impl Fault {
    pub fn words(&self) -> String {
        let (key, more, now) = match &self.what {
            What::Bracket(x) => ("bracket", x.as_str(), ""),
            What::NoText(x) => ("no_text", x.as_str(), ""),
            What::NoUnit(x) => ("no_unit", x.as_str(), ""),
            What::Pin { of, now } => ("pin", of.as_str(), now.as_str()),
            What::IdlePin(x) => ("idle_pin", x.as_str(), ""),
            What::NoUnits(x) => ("no_units", x.as_str(), ""),
            What::FromOnly(x) => ("from_only", x.as_str(), ""),
            What::OtherId(x) => ("other_id", x.as_str(), ""),
            What::NoReason => ("no_reason", "", ""),
            What::WholeClaim => ("whole_claim", "", ""),
            What::NotLater(x) => ("not_later", x.as_str(), ""),
            What::NotPicked(x) => ("not_picked", x.as_str(), ""),
            What::ByInPromise => ("by_in_promise", "", ""),
            What::ClaimInPlainItem(x) => ("claim_in_plain_item", x.as_str(), ""),
            What::Both(x) => ("both", x.as_str(), ""),
            What::Missing(x) => ("missing", x.as_str(), ""),
            What::NotSaid(x) => ("not_said", x.as_str(), ""),
            What::NamedPart(x) => ("named_part", x.as_str(), ""),
            What::OldIdInWords(x) => ("old_id_in_words", x.as_str(), ""),
            What::See(x) => ("see", x.as_str(), ""),
            What::IdInWords(x) => ("id_in_words", x.as_str(), ""),
        };
        let what = t(
            &["oldrun.coverage", key].join("."),
            &[("id", &self.id), ("more", more), ("now", now)],
        );
        match &self.place {
            Some((file, line)) => {
                let of = [
                    ("file", file.as_str()),
                    ("line", &line.to_string()),
                    ("what", &what),
                ];
                t("oldrun.coverage.at", &of)
            }
            None => what,
        }
    }
}

/// Units that go although no later approved text took their place, because the human said so. Such an entry rests on one
/// message, so the gate shows it apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayOut {
    /// The old id, and the units of it that go.
    pub id: String,
    pub units: BTreeSet<usize>,
    pub why: Why,
    /// The message of the human that it rests on.
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// In the entry of a contradiction the human picked the other text.
    Pick { entry: String, by: String },
    /// These words of the human, which the entry quotes in its `said:` part.
    Word(String),
}

/// How the approved texts stand in the new records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// The ids whose units are all named, and at least one of them is kept.
    pub carried: usize,
    /// The ids whose units all stand under "Not carried".
    pub not_carried: usize,
    /// The ids that are carried and have units under "Not carried" too.
    pub partial: usize,
    /// The ids that no item names at all.
    pub untouched: Vec<String>,
    /// What no item names and only served the plan of the old flow, one sum for each field.
    pub plan_fields: Vec<Sum>,
    /// What goes by a word of the human and not by a later text.
    pub ways_out: Vec<WayOut>,
    pub faults: Vec<Fault>,
}

/// An approved text and what the items name of it.
struct Text<'a> {
    old: &'a Approved,
    units: Vec<Unit>,
    pin: String,
    kept: BTreeSet<usize>,
    left_out: BTreeSet<usize>,
    /// An id without a text stands under "Not carried".
    listed: bool,
}

impl Text<'_> {
    /// The numbers of the units that an item has to name: all but those that only served the plan.
    fn claims(&self) -> BTreeSet<usize> {
        let units = self.units.iter().filter(|u| !is_of_plan(u));
        units.map(|u| u.n).collect()
    }
}

pub fn is_machinery(kind: &str) -> bool {
    MACHINERY.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

fn is_claim(kind: &str) -> bool {
    CLAIMS.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

/// Read the records and hold them against the approved texts. `pages` are the records only: a promise in another file, such
/// as the ledger, is on no gate, so nobody approves it.
pub fn look(facts: &Facts, pages: &[&Page], said: Said) -> Coverage {
    let mut out = Coverage::default();
    let human = Human {
        entries: pairs::entries(pages, said),
        texts: pairs::approved_texts(facts),
        said,
    };
    let carried = facts.approved.iter().filter(|a| !is_machinery(&a.kind));
    let mut texts: BTreeMap<&str, Text> = BTreeMap::new();
    for old in carried {
        let units = units(old);
        let text = Text {
            pin: pin(&units),
            old,
            units,
            kept: BTreeSet::new(),
            left_out: BTreeSet::new(),
            listed: false,
        };
        texts.insert(old.id.as_str(), text);
    }
    let not_carried = |i: &Item| p_section_is_not_carried(&i.section);
    let items = || {
        pages
            .iter()
            .flat_map(|p| p.items.iter().map(move |i| (*p, i)))
    };
    let new_ids: BTreeSet<&str> = items()
        .filter(|(_, i)| !not_carried(i))
        .map(|(_, i)| i.id.as_str())
        .collect();
    let old_ids = old_ids(facts);
    for page in pages {
        let promises: BTreeSet<usize> = page.promises().iter().map(|i| i.line).collect();
        for item in &page.items {
            let of = match (not_carried(item), promises.contains(&item.line)) {
                (true, _) => Of::NotCarried,
                (false, true) => Of::Promise,
                (false, false) => Of::Plain,
            };
            let mut found = named_by(item, &of, &mut texts, &human, &mut out.ways_out);
            if of == Of::Promise {
                found.extend(on_its_own(item, &human.texts, &new_ids, &old_ids));
                found.extend(from_only(facts, item, &texts));
            }
            let place = Some((page.file.clone(), item.line));
            out.faults.extend(found.into_iter().map(|what| Fault {
                id: item.id.clone(),
                place: place.clone(),
                what,
            }));
        }
    }
    let of_plan = texts.iter().flat_map(|(id, text)| {
        let unnamed = |u: &&Unit| !text.kept.contains(&u.n) && !text.left_out.contains(&u.n);
        text.units.iter().filter(unnamed).map(move |u| (*id, u))
    });
    out.plan_fields = plan_fields::sums(facts, of_plan);
    for (id, text) in texts {
        let all: BTreeSet<usize> = text.claims();
        let named: BTreeSet<usize> = text.kept.union(&text.left_out).copied().collect();
        if named.is_empty() && !text.listed {
            out.untouched.push(id.to_string());
            continue;
        }
        let missing: BTreeSet<usize> = all.difference(&named).copied().collect();
        let both: BTreeSet<usize> = text.kept.intersection(&text.left_out).copied().collect();
        let mut fault = |numbers: &BTreeSet<usize>, what: fn(String) -> What| {
            if !numbers.is_empty() {
                out.faults.push(Fault {
                    id: id.to_string(),
                    place: None,
                    what: what(ranges(numbers)),
                });
            }
        };
        fault(&missing, What::Missing);
        fault(&both, What::Both);
        if missing.is_empty() {
            let kept = !text.kept.is_empty();
            out.carried += usize::from(kept);
            out.not_carried += usize::from(!kept);
            out.partial += usize::from(kept && !text.left_out.is_empty());
        }
    }
    out
}

#[derive(PartialEq, Eq)]
enum Of {
    Promise,
    Plain,
    NotCarried,
}

/// What the human said of the old texts since the move began.
struct Human<'a> {
    /// The entries of the contradictions, with their picks.
    entries: Vec<Contradiction>,
    texts: pairs::Texts,
    said: Said<'a>,
}

impl Human<'_> {
    /// Where the human let the text `by` stand against the text `id`, each with the units of `id` that they saw quoted there.
    /// A pick says nothing of the others.
    fn picked(&self, id: &str, by: &str) -> Vec<WayOut> {
        let won = self
            .entries
            .iter()
            .filter(|c| c.outcome() == Some((by, id)));
        let way = |c: &Contradiction| {
            let side = c.lost()?;
            Some(WayOut {
                id: id.to_string(),
                units: pairs::quoted(&self.texts, side),
                why: Why::Pick {
                    entry: c.id.clone(),
                    by: by.to_string(),
                },
                message: c.message.clone()?,
            })
        };
        won.filter_map(way).collect()
    }

    /// The units of `id` that an entry quotes against `by`, where the age of the sentences decides for `by` and the human picked
    /// nothing else. The approval of the whole record may be younger, because another sentence of it was amended.
    fn settled(&self, id: &str, by: &str) -> BTreeSet<usize> {
        let of_time = |c: &&Contradiction| {
            c.picked.is_empty() && c.proposed() == by && c.is_by_time(&self.texts)
        };
        let entries = self.entries.iter().filter(of_time);
        let older = entries.flat_map(Contradiction::sides);
        let older = older.filter(|side| side.id == id && id != by);
        older
            .flat_map(|side| pairs::quoted(&self.texts, side))
            .collect()
    }

    /// What stands behind the texts that a line of `id` says took its place. `is_later` says of an approved text whether the
    /// whole record is the later one, and nothing of another id.
    fn behind(&self, id: &str, by: &[String], is_later: &dyn Fn(&str) -> Option<bool>) -> Behind {
        let mut out = Behind::default();
        for by in by {
            let ways = self.picked(id, by);
            let settled = self.settled(id, by);
            match is_later(by) {
                Some(true) => out.later = true,
                Some(false) if !ways.is_empty() => out.picks.extend(ways),
                Some(false) if !settled.is_empty() => out.settled.extend(settled),
                _ => out.not_later.push(by.clone()),
            }
        }
        out
    }

    /// The message that holds these words and names the old id, or a contradiction that it stands in.
    fn message(&self, id: &str, words: &str) -> Option<String> {
        let of = self
            .entries
            .iter()
            .filter(|c| c.sides().iter().any(|s| s.id == id));
        let ids: Vec<&str> = of.map(|c| c.id.as_str()).chain([id]).collect();
        (self.said)(words, &ids)
    }
}

/// What lets a line go for other texts.
#[derive(Default)]
struct Behind {
    /// The human picked one of them.
    picks: Vec<WayOut>,
    /// The units for which the age of the sentences decides.
    settled: BTreeSet<usize>,
    /// Those that nothing sets above it.
    not_later: Vec<String>,
    /// One of them was approved later as a whole.
    later: bool,
}

/// Take in the units that an item names, and say what is wrong with how it names them.
fn named_by(
    item: &Item,
    of: &Of,
    texts: &mut BTreeMap<&str, Text>,
    human: &Human,
    ways_out: &mut Vec<WayOut>,
) -> Vec<What> {
    let mut wrong = Vec::new();
    let mut pinned: BTreeSet<String> = BTreeSet::new();
    let is_pinned = pins(item);
    // What an entry under "Not carried" leaves out, and what of it goes with no other text named that stands instead.
    let (mut of_entry, mut alone) = (BTreeSet::<usize>::new(), BTreeSet::<usize>::new());
    // What goes by a pick, and what a line lets go by one that does not speak of it.
    let (mut picked, mut unpicked) = (Vec::<WayOut>::new(), BTreeSet::<usize>::new());
    // What goes by an entry that time decides.
    let mut by_time = BTreeSet::<usize>::new();
    let seq = |texts: &BTreeMap<&str, Text>, id: &str| texts.get(id).map(|x| x.old.seq);
    let own = seq(texts, &item.id);
    let lines = lines_of(item);
    let new = says_new(item);
    if let Some(text) = texts
        .get_mut(item.id.as_str())
        .filter(|_| *of == Of::NotCarried)
    {
        text.listed = text.units.is_empty();
    }
    for (at, line) in lines.iter().enumerate() {
        wrong.extend(line.unread.iter().cloned().map(What::Bracket));
        // The first line is the sentence, and the conditions below it may name all of it.
        if at > 0 && line.named.is_empty() && line.unread.is_empty() && *of == Of::Promise && !new {
            wrong.push(What::NoUnits(line.words.clone()));
        }
        if !line.by.is_empty() && *of != Of::NotCarried {
            wrong.push(What::ByInPromise);
        }
        let theirs = |id: &str| seq(texts, id).map(|theirs| Some(theirs) > own);
        let Behind {
            picks,
            settled,
            not_later,
            later,
        } = human.behind(&item.id, &line.by, &theirs);
        let replaced = !line.by.is_empty() && not_later.is_empty();
        let mut of_line = BTreeSet::<usize>::new();
        if *of == Of::NotCarried {
            wrong.extend(not_later.into_iter().map(What::NotLater));
            if !line.named.is_empty() && !line.words.contains(char::is_alphabetic) {
                wrong.push(What::NoReason);
            }
        }
        for named in &line.named {
            if *of == Of::NotCarried && named.id != item.id {
                wrong.push(What::OtherId(named.id.clone()));
                continue;
            }
            let text = texts.get_mut(named.id.as_str());
            let Some(text) = text.filter(|x| !x.units.is_empty()) else {
                wrong.push(What::NoText(named.id.clone()));
                continue;
            };
            let id = text.old.id.as_str();
            let mine = is_pinned.iter().find(|(of, _)| of == id);
            if pinned.insert(id.to_string()) && mine.is_none_or(|(_, pin)| *pin != text.pin) {
                wrong.push(What::Pin {
                    of: id.to_string(),
                    now: text.pin.clone(),
                });
            }
            let Some(numbers) = named.numbers(&text.units) else {
                wrong.push(What::NoUnit(shown(named)));
                continue;
            };
            match of {
                Of::NotCarried => {
                    of_line.extend(&numbers);
                    text.left_out.extend(numbers);
                }
                Of::Plain if is_claim(&text.old.kind) => {
                    wrong.push(What::ClaimInPlainItem(id.to_string()))
                }
                _ => text.kept.extend(numbers),
            }
        }
        if !later && replaced {
            let quoted = picks.iter().flat_map(|w| w.units.clone());
            let quoted: BTreeSet<usize> = quoted.chain(settled.iter().copied()).collect();
            unpicked.extend(of_line.difference(&quoted));
        }
        by_time.extend(settled.intersection(&of_line));
        for mut way in picks {
            way.units.retain(|n| of_line.contains(n));
            match picked.iter_mut().find(|w| w.why == way.why) {
                Some(same) => same.units.extend(way.units),
                None => picked.push(way),
            }
        }
        alone.extend(of_line.iter().filter(|_| !replaced));
        of_entry.extend(of_line);
    }
    // What only served the plan needs nothing to stand for it, and is left out of the question whether all of a text goes.
    let text = texts.get(item.id.as_str());
    let claims = text.map(Text::claims).unwrap_or_default();
    alone.retain(|n| claims.contains(n));
    unpicked.retain(|n| claims.contains(n));
    let whole = !of_entry.is_empty() && claims.is_subset(&of_entry);
    // A title is no sentence that a contradiction quotes. It goes with the last of its text.
    let title = text.filter(|_| whole);
    let title = title
        .and_then(|x| x.units.first())
        .filter(|u| u.field == TITLE);
    if let (Some(title), Some(way)) = (title, picked.last_mut()) {
        if unpicked.remove(&title.n) {
            way.units.insert(title.n);
        }
    }
    if let Some(title) = title.filter(|_| !by_time.is_empty()) {
        unpicked.remove(&title.n);
    }
    ways_out.extend(picked.into_iter().filter(|w| !w.units.is_empty()));
    // The human's own word lets go what no text took the place of.
    let words = collapsed(&pairs::part(item, "said"));
    if !of_entry.is_empty() && !words.is_empty() {
        match human.message(&item.id, &words) {
            None => wrong.push(What::NotSaid(words)),
            Some(_) if alone.is_empty() && unpicked.is_empty() => {}
            Some(message) => {
                let mut units = std::mem::take(&mut alone);
                units.append(&mut unpicked);
                ways_out.push(WayOut {
                    id: item.id.clone(),
                    units,
                    why: Why::Word(words),
                    message,
                })
            }
        }
    }
    if !unpicked.is_empty() {
        wrong.push(What::NotPicked(ranges(&unpicked)));
    }
    // However many lines it is cut into: a claim goes whole only when other texts, or the human's word, stand for
    // all of it.
    let whole = whole && text.is_some_and(|x| is_claim(&x.old.kind));
    if whole && !alone.is_empty() {
        wrong.push(What::WholeClaim);
    }
    wrong.extend(idle_pins(is_pinned, pinned));
    wrong
}

/// The first pin of an id that a line names has its use, and any other one says nothing.
fn idle_pins(pins: Vec<(String, String)>, mut named: BTreeSet<String>) -> Vec<What> {
    let idle = pins.into_iter().filter(|(id, _)| !named.remove(id));
    idle.map(|(id, pin)| What::IdlePin([id, pin].join(" ")))
        .collect()
}

/// The texts that the `from:` part of a promise names and its lines do not. An id that is something else of the old run too,
/// such as an answer to a question, is that in a `from:` part.
fn from_only(facts: &Facts, item: &Item, texts: &BTreeMap<&str, Text>) -> Vec<What> {
    let lines = lines_of(item);
    let is_named = |id: &str| lines.iter().flat_map(|l| &l.named).any(|n| n.id == id);
    let has_units = |id: &str| texts.get(id).is_some_and(|x| !x.units.is_empty());
    let ids: BTreeSet<String> = from_ids(item).into_iter().collect();
    let only = ids
        .into_iter()
        .filter(|id| has_units(id) && !is_named(id) && !bears(facts, id));
    only.map(What::FromOnly).collect()
}

/// The ids that the old run gave. The idea file has the same name in every intent, so it is no such id.
fn old_ids(facts: &Facts) -> BTreeSet<&str> {
    let approved = facts.approved.iter().map(|a| a.id.as_str());
    let answers = facts.answers.iter().map(|a| a.question.as_str());
    let rules = facts.rules.iter().map(|r| r.id.as_str());
    let by_hand = facts.by_hand.iter().map(|x| x.id.as_str());
    let dropped = facts.dropped.iter().map(|d| d.id.as_str());
    let judged = facts.changed_by_judge.iter().map(|c| c.id.as_str());
    let all = approved
        .chain(answers)
        .chain(rules)
        .chain(by_hand)
        .chain(dropped)
        .chain(judged);
    all.filter(|id| *id != IDEA_FILE && !id.is_empty())
        .collect()
}

/// What a promise leans on besides its own words: another record that its words name, or a `see:` that names none.
fn on_its_own(
    item: &Item,
    texts: &pairs::Texts,
    new_ids: &BTreeSet<&str>,
    old_ids: &BTreeSet<&str>,
) -> Vec<What> {
    let mut wrong = Vec::new();
    let see = item.parts.iter().filter(|(name, _)| name == SEE);
    let ids = see.flat_map(|(_, text)| text.split(|c: char| c == ',' || c.is_whitespace()));
    for id in ids.filter(|id| !id.is_empty()) {
        if id == item.id || !new_ids.contains(id) {
            wrong.push(What::See(id.to_string()));
        }
    }
    // The human's own words, copied into `said:`, are not the promise's.
    let beside = [SEE, PINS, "from", "said"];
    if lines_of(item).iter().any(|l| !l.named.is_empty()) {
        let names: BTreeSet<&str> = item.parts.iter().map(|(name, _)| name.as_str()).collect();
        let shown = ["", "picture", LEFT_OUT];
        let says = names
            .iter()
            .filter(|n| !beside.contains(n) && !shown.contains(n));
        wrong.extend(says.map(|n| What::NamedPart(n.to_string())));
    }
    let parts = item.parts.iter();
    let parts = parts.filter(|(name, _)| !name.is_empty() && !beside.contains(&name.as_str()));
    // The approved words themselves may name what they named.
    let lines = super::kept::lines(item, texts).into_iter();
    let mut words: Vec<String> = lines.filter(|l| !l.kept).map(|l| l.words).collect();
    words.extend(parts.map(|(_, text)| text.clone()));
    let words = words.join("\n");
    let others = new_ids.iter().filter(|id| **id != item.id);
    let there = others.filter(|id| mentions(&words, id));
    wrong.extend(there.map(|id| What::IdInWords(id.to_string())));
    let old = old_ids
        .iter()
        .filter(|id| **id != item.id && !new_ids.contains(*id));
    let there = old.filter(|id| mentions(&words, id));
    wrong.extend(there.map(|id| What::OldIdInWords(id.to_string())));
    wrong
}

fn shown(named: &super::units::Named) -> String {
    let which = match &named.which {
        Which::Numbers(n) => ranges(n),
        Which::Field(name) => ["field", name].join(" "),
        Which::All => "all".to_string(),
    };
    [named.id.as_str(), &which].join(" ")
}

/// Numbers as an item names them: `1, 3-5`.
pub fn ranges(numbers: &BTreeSet<usize>) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for n in numbers {
        match runs.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => runs.push((*n, *n)),
        }
    }
    let one = |(from, to): (usize, usize)| match from == to {
        true => from.to_string(),
        false => [from.to_string(), to.to_string()].join("-"),
    };
    runs.into_iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Whether an item says where it comes from: units, an id in its `from:` part that `bears` it, such as an answer, or that it is
/// new.
pub fn has_source(item: &Item, bears: &dyn Fn(&str) -> bool) -> bool {
    let names = lines_of(item).iter().any(|l| !l.named.is_empty());
    names || says_new(item) || from_ids(item).iter().any(|id| bears(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;
    use crate::oldrun::facts::{Answer, JudgedChange};
    use serde_json::json;

    fn approved(id: &str, kind: &str, seq: u64) -> Approved {
        Approved {
            id: id.into(),
            kind: kind.into(),
            seq,
            record: Some(json!({"title": "T", "text": "One. Two.", "why": ["Three.", "Four."]})),
            ..Approved::default()
        }
    }

    fn facts() -> Facts {
        Facts {
            approved: vec![
                approved("R-1", "requirement", 1),
                approved("D-3", "decision", 5),
                approved("Q-2", "question", 2),
                approved("U-1", "unit", 1),
            ],
            ..Facts::default()
        }
    }

    /// The human said nothing.
    fn nobody(_: &str, _: &[&str]) -> Option<String> {
        None
    }

    const GOOD: &str = "# D\n\n## P\n\n- N-1 | promise | One. [R-1 1]\n  1. Two. [R-1 2] [D-3 1-3]\n  pins: R-1 PIN, D-3 PIN\n  see: N-2\n- N-2 | promise | New.\n  1. Of today.\n  from: new\n- B-1 | note | Asked. [Q-2 1-3]\n  pins: Q-2 PIN\n\n## Not carried\n\n- R-1 | partial | Parts.\n  1. A reason binds nothing. [R-1 field why]\n  2. Replaced. [R-1 3] [by D-3]\n  pins: R-1 PIN\n- D-3 | partial | A reason binds nothing. [D-3 4-5]\n  pins: D-3 PIN\n- Q-2 | partial | Nobody asks. [Q-2 field why]\n  pins: Q-2 PIN\n";

    fn seen(text: &str) -> Coverage {
        let f = facts();
        // The three texts are the same, and so is their pin.
        let text = text.replace("PIN", &pin(&units(&f.approved[0])));
        look(&f, &[&parse("d.md", &text).unwrap()], &nobody)
    }

    fn only(text: &str) -> What {
        let mut faults = seen(text).faults;
        assert_eq!(faults.len(), 1, "{faults:?}");
        faults.remove(0).what
    }

    #[test]
    fn records_that_name_every_unit_cover_the_texts() {
        let c = seen(GOOD);
        assert_eq!(c.faults, []);
        assert_eq!((c.carried, c.not_carried, c.partial), (3, 0, 3));
        assert!(c.untouched.is_empty());
    }

    #[test]
    fn a_unit_that_no_line_names_is_missing_whichever_it_is() {
        for (from, to, id, what) in [
            (" [R-1 1]", "", "R-1", "1"),
            ("[R-1 2] ", "", "R-1", "2"),
            ("[D-3 1-3]", "[D-3 1-2]", "D-3", "3"),
            ("[D-3 4-5]", "[D-3 5]", "D-3", "4"),
            ("  2. Replaced. [R-1 3] [by D-3]\n", "", "R-1", "3"),
            ("[Q-2 1-3]", "[Q-2 1, 3]", "Q-2", "2"),
        ] {
            let c = seen(&GOOD.replace(from, to));
            let expected = Fault {
                id: id.into(),
                place: None,
                what: What::Missing(what.into()),
            };
            assert_eq!(c.faults, [expected], "{from}");
            assert_eq!(c.carried, 2);
        }
        // A mention is no naming, and an id that nothing names is told apart.
        let gone = GOOD
            .replace(" [Q-2 1-3]", "")
            .replace(" [Q-2 field why]", " Q-2")
            .replace("\n  pins: Q-2 PIN", "");
        let c = seen(&gone);
        assert!(c.faults.is_empty() && c.untouched == ["Q-2"], "{c:?}");
    }

    #[test]
    fn what_is_kept_is_not_left_out_too() {
        let both = GOOD.replace("[D-3 4-5]", "[D-3 3-5]");
        assert_eq!(only(&both), What::Both("3".into()));
    }

    #[test]
    fn a_whole_claim_is_left_out_only_for_a_later_text() {
        let left = |end: &str| {
            let text = GOOD
                .replace(" [R-1 1]\n", "\n")
                .replace("[R-1 2] ", "")
                .replace("R-1 PIN, ", "");
            let at = text.find("- R-1 | partial").unwrap();
            let to = text.find("- D-3 | partial").unwrap();
            format!(
                "{}- R-1 | dropped | Gone. {end}\n  pins: R-1 PIN\n{}",
                &text[..at],
                &text[to..]
            )
        };
        for end in [
            "[R-1 all] [by D-3]",
            "[R-1 1-3] [by D-3]\n  1. Nor this. [R-1 4-5] [by D-3]",
        ] {
            assert_eq!(seen(&left(end)).faults, [], "{end}");
        }
        for end in [
            "[R-1 all]",
            "[R-1 1-5]",
            "[R-1 1-3] [R-1 field why]",
            "[R-1 1-3]\n  1. Nor this. [R-1 4-5]",
            "[R-1 1-3]\n  1. Nor this. [R-1 4-5] [by D-3]",
            "[R-1 1-3] [by D-3]\n  1. Nor this. [R-1 4-5]",
        ] {
            assert_eq!(only(&left(end)), What::WholeClaim, "{end}");
        }
        for by in ["Q-9", "R-1"] {
            let faults = seen(&left(&format!("[R-1 all] [by {by}]"))).faults;
            assert!(
                faults.iter().any(|f| f.what == What::NotLater(by.into())),
                "{faults:?}"
            );
        }
        // D-3 is the later one, so R-1 did not replace it.
        let turned = GOOD.replace("[D-3 4-5]", "[D-3 4-5] [by R-1]");
        assert_eq!(only(&turned), What::NotLater("R-1".into()));
        // Neither did one that came with the same approval.
        let mut f = facts();
        f.approved[0].seq = 5;
        let text = GOOD.replace("PIN", &pin(&units(&f.approved[0])));
        let same = look(&f, &[&parse("d.md", &text).unwrap()], &nobody).faults;
        assert!(
            same.len() == 1 && same[0].what == What::NotLater("D-3".into()),
            "{same:?}"
        );
        // Background may go whole.
        let asked = GOOD.replace("- B-1 | note | Asked. [Q-2 1-3]\n  pins: Q-2 PIN\n", "");
        assert_eq!(
            seen(&asked.replace("[Q-2 field why]", "[Q-2 all]")).faults,
            []
        );
    }

    #[test]
    fn each_way_to_name_units_wrongly_is_said() {
        for (from, to, what) in [
            ("[R-1 1]", "[R-1 one]", What::Bracket("R-1 one".into())),
            (
                "One. [R-1 1]",
                "One. [R-1 1] [X-9 1]",
                What::NoText("X-9".into()),
            ),
            (
                "One. [R-1 1]",
                "One. [R-1 1] [U-1 1]",
                What::NoText("U-1".into()),
            ),
            (
                "One. [R-1 1]",
                "One. [R-1 1] [R-1 9]",
                What::NoUnit("R-1 9".into()),
            ),
            (
                "One. [R-1 1]",
                "One. [R-1 1] [R-1 field x]",
                What::NoUnit("R-1 field x".into()),
            ),
            (
                "  see: N-2\n",
                "  2. And more.\n",
                What::NoUnits("2. And more.".into()),
            ),
            (
                "  2. Replaced. [R-1 3]",
                "  2. Replaced. [R-1 3] [D-3 4]",
                What::OtherId("D-3".into()),
            ),
            ("  2. Replaced. [", "  2. [", What::NoReason),
            ("One. [R-1 1]", "One. [R-1 1] [by D-3]", What::ByInPromise),
            ("[by D-3]", "[by D-3] [by ]", What::Bracket("by ".into())),
            (
                "One. [R-1 1]\n",
                "One. [R-1 1]\n  2. Two more. [D-3 1].\n",
                What::NoUnits("2. Two more. [D-3 1].".into()),
            ),
            (
                "Asked. [",
                "Asked. [R-1 1] [",
                What::ClaimInPlainItem("R-1".into()),
            ),
            ("see: N-2", "see: N-7", What::See("N-7".into())),
            ("see: N-2", "see: N-1", What::See("N-1".into())),
            ("see: N-2", "see: R-1", What::See("R-1".into())),
            (
                "One. [",
                "One, as N-2 says. [",
                What::IdInWords("N-2".into()),
            ),
            (
                "  see: N-2\n",
                "  more: See B-1.\n",
                What::IdInWords("B-1".into()),
            ),
        ] {
            let text = GOOD.replacen(from, to, 1);
            assert_ne!(text, GOOD, "{from}");
            assert!(
                seen(&text).faults.iter().any(|f| f.what == what),
                "{to}: {:?}",
                seen(&text).faults
            );
        }
        // The human's words may name anything.
        assert_eq!(
            seen(&GOOD.replace("  see: N-2\n", "  said: like N-2\n")).faults,
            []
        );
    }

    #[test]
    fn a_promise_that_comes_from_a_text_says_which_units_it_keeps() {
        let from = |id: &str| GOOD.replacen("  see: N-2", &format!("  from: {id}\n  see: N-2"), 1);
        assert_eq!(only(&from("Q-2")), What::FromOnly("Q-2".into()));
        assert_eq!(only(&from("Q-2, new")), What::FromOnly("Q-2".into()));
        // Units of it are named, or it has none to name.
        for id in ["R-1, D-3", "U-1", "new"] {
            assert_eq!(seen(&from(id)).faults, [], "{id}");
        }
        // The answer to a question has the id of the question.
        let mut f = facts();
        f.answers.push(Answer {
            question: "Q-2".into(),
            ..Answer::default()
        });
        let text = from("Q-2").replace("PIN", &pin(&units(&f.approved[0])));
        assert_eq!(
            look(&f, &[&parse("d.md", &text).unwrap()], &nobody).faults,
            []
        );
        // A change of the judge is no text to rest a promise on.
        f.answers.clear();
        let judged = JudgedChange {
            id: "Q-2".into(),
            ..JudgedChange::default()
        };
        f.changed_by_judge.push(judged);
        let faults = look(&f, &[&parse("d.md", &text).unwrap()], &nobody).faults;
        assert!(
            faults.len() == 1 && faults[0].what == What::FromOnly("Q-2".into()),
            "{faults:?}"
        );
    }

    /// R-1 goes whole, with these words at its end, and `more` stands before the section.
    fn dropped(end: &str, more: &str) -> String {
        let text = GOOD
            .replace("R-1 PIN, ", "")
            .replace("[R-1 2] ", "")
            .replace(" [R-1 1]\n", "\n");
        let (from, to) = (
            text.find("- R-1 | partial").unwrap(),
            text.find("- D-3 | partial").unwrap(),
        );
        let head = text[..from].replace("## Not carried", &format!("{more}\n## Not carried"));
        format!(
            "{head}- R-1 | dropped | Gone. {end}\n  pins: R-1 PIN\n{}",
            &text[to..]
        )
    }

    /// The same with an answer of the human, and an R-1 that is the last of the texts.
    fn with_word(text: &str) -> Coverage {
        let mut f = facts();
        f.approved[0].seq = 9;
        let text = text.replace("PIN", &pin(&units(&f.approved[0])));
        let said = |words: &str, ids: &[&str]| {
            // It answers both entries.
            let message = "X-1: as in D-3, please.";
            (!words.is_empty()
                && message.contains(words)
                && ids.iter().any(|id| id.starts_with("X-")))
            .then(|| message.to_string())
        };
        look(&f, &[&parse("d.md", &text).unwrap()], &said)
    }

    const ENTRY: &str = "- X-1 | contradiction | Which?\n  one: R-1, 2026-01-01\n    One.\n  other: D-3, 2026-01-01\n    Two.\n  proposal: R-1.\n  picked: D-3\n  said: as in D-3\n";

    #[test]
    fn a_pick_lets_go_only_what_the_human_saw_quoted() {
        let one = ENTRY.replace("    One.\n", "    One. Two.\n");
        let c = with_word(&dropped("[R-1 all] [by D-3]", &one));
        let what: Vec<&What> = c.faults.iter().map(|f| &f.what).collect();
        assert_eq!(what, [&What::NotPicked("4-5".into())]);
        // The title goes with the rest, and a second entry or the human's own words cover the others.
        assert_eq!(c.ways_out[0].units, (1..=3).collect());
        let why = ENTRY
            .replace("X-1 |", "X-2 |")
            .replace("    One.\n", "    Three. 2. Four.\n");
        let c = with_word(&dropped(
            "[R-1 all] [by D-3]",
            &[one.as_str(), &why].concat(),
        ));
        assert!(c.faults.is_empty() && c.ways_out.len() == 2, "{c:?}");
        let c = with_word(&dropped(
            "[R-1 all] [by D-3]\n  said: as in D-3, please",
            &one,
        ));
        assert!(c.faults.is_empty(), "{c:?}");
        assert_eq!(c.ways_out[1].units, [4, 5].into());
        // The title does not go alone while something of the claim is kept.
        let kept = GOOD
            .replace("[R-1 1]\n", "[R-1 1, 3]\n")
            .replace("[R-1 3] [by D-3]", "[R-1 2] [by D-3]");
        let kept = kept
            .replace("[R-1 2] [D-3 1-3]", "[D-3 1-3]")
            .replace("## Not carried", &format!("{ENTRY}\n## Not carried"));
        assert_eq!(with_word(&kept).faults, []);
        let kept = kept
            .replace("[R-1 1, 3]", "[R-1 3]")
            .replace("[R-1 2] [by D-3]", "[R-1 1-2] [by D-3]");
        let c = with_word(&kept);
        assert!(
            c.faults.len() == 1 && c.faults[0].what == What::NotPicked("1".into()),
            "{c:?}"
        );
    }

    #[test]
    fn an_entry_that_time_decides_lets_go_exactly_the_units_it_quotes() {
        // R-1 was amended last, and only in its reasons. D-3 stands between, so it is the later one against the text of R-1.
        let mut f = facts();
        let day = |n: u32| format!("2026-01-0{n}T08:00:00Z");
        let mut first = f.approved[0].record.clone().unwrap();
        first["why"] = json!("Another reason.");
        let text = |at: String, record: serde_json::Value| super::super::facts::Text {
            by: "human".into(),
            at,
            record: Some(record),
            ..Default::default()
        };
        let now = f.approved[0].record.clone().unwrap();
        f.approved[0].texts = vec![text(day(1), first), text(day(9), now)];
        (f.approved[0].seq, f.approved[0].at) = (9, day(9));
        f.approved[1].at = day(5);
        let look = |text: &str| {
            let text = text.replace("PIN", &pin(&units(&f.approved[0])));
            look(&f, &[&parse("d.md", &text).unwrap()], &nobody)
        };
        let entry = ENTRY
            .replace("  picked: D-3\n  said: as in D-3\n", "")
            .replace("proposal: R-1.", "proposal: D-3 holds, the later one.")
            .replace(
                "R-1, 2026-01-01\n    One.\n",
                "R-1, 2026-01-09\n    One. Two.\n",
            );
        let what = |text: &str| -> Vec<What> {
            let faults = look(text).faults.into_iter();
            faults.map(|f| f.what).collect()
        };
        let part = "[R-1 1-3] [by D-3]\n  1. The reasons bind nothing. [R-1 4-5]\n  said: x";
        let gone = dropped(&part.replace("\n  said: x", ""), &entry);
        // The title goes with the rest. The reasons do not: nothing quotes them, and the claim would go whole.
        assert_eq!(what(&gone), [What::WholeClaim]);
        let all = dropped("[R-1 all] [by D-3]", &entry);
        assert_eq!(what(&all), [What::NotPicked("4-5".into())]);
        assert!(look(&all).ways_out.is_empty());
        // Without the entry, against its proposal or with another pick of the human, the approval of the record counts.
        for other in [
            dropped("[R-1 all] [by D-3]", ""),
            all.replace("proposal: D-3 holds, the later one.", "proposal: R-1."),
            all.replace(
                "the later one.\n",
                "the later one.\n  picked: R-1\n  said: no\n",
            ),
        ] {
            assert_eq!(
                what(&other),
                [What::NotLater("D-3".into()), What::WholeClaim]
            );
        }
        // Part of a claim goes the same way, while the rest of it is kept.
        let kept = GOOD.replace("## Not carried", &format!("{entry}\n## Not carried"));
        assert_eq!(what(&kept), []);
    }

    #[test]
    fn a_claim_goes_for_an_earlier_text_only_when_the_human_picked_that_one() {
        let entry = ENTRY.replace("    One.\n", "    One. Two. 1. Three. 2. Four.\n");
        let text = dropped("[R-1 all] [by D-3]", &entry);
        let c = with_word(&text);
        assert_eq!(c.faults, []);
        let way = WayOut {
            id: "R-1".into(),
            units: (1..=5).collect(),
            why: Why::Pick {
                entry: "X-1".into(),
                by: "D-3".into(),
            },
            message: "X-1: as in D-3, please.".into(),
        };
        assert_eq!(c.ways_out, [way]);
        for (from, to) in [
            ("picked: D-3", "picked: R-1"),
            ("picked: D-3", "picked: both"),
            ("said: as in D-3", "said: as in D-4"),
            ("  picked: D-3\n  said: as in D-3\n", ""),
            ("one: R-1", "one: Q-2"),
        ] {
            let other = text.replace(from, to);
            assert_ne!(other, text);
            let c = with_word(&other);
            let what: Vec<&What> = c.faults.iter().map(|f| &f.what).collect();
            assert_eq!(
                what,
                [&What::NotLater("D-3".into()), &What::WholeClaim],
                "{to}"
            );
            assert_eq!(c.ways_out, [], "{to}");
        }
        // A later text needs no pick, and is shown as no way out.
        assert_eq!(seen(&text).ways_out, []);
    }

    #[test]
    fn a_claim_goes_by_the_words_of_the_human_when_a_message_holds_them() {
        let entry = ENTRY.replace("picked: D-3", "picked: neither");
        let text = dropped(
            "[R-1 1-4]\n  1. Nor this. [R-1 5]\n  said: as in D-3, please",
            &entry,
        );
        let c = with_word(&text);
        assert_eq!(c.faults, []);
        assert_eq!(c.ways_out.len(), 1);
        assert_eq!(c.ways_out[0].why, Why::Word("as in D-3, please".into()));
        assert_eq!(c.ways_out[0].units, (1..=5).collect());
        let what = |text: &str| {
            with_word(text)
                .faults
                .into_iter()
                .map(|f| f.what)
                .collect::<Vec<_>>()
        };
        let not_said = What::NotSaid("as you like, please".into());
        let other = text.replace("said: as in D-3, please", "said: as you like, please");
        assert_eq!(what(&other), [not_said, What::WholeClaim]);
        // The message answers a contradiction that R-1 does not stand in.
        let other = text.replace("one: R-1", "one: Q-2");
        assert_eq!(
            what(&other),
            [What::NotSaid("as in D-3, please".into()), What::WholeClaim]
        );
    }

    #[test]
    fn a_moved_promise_has_no_words_beside_its_lines_and_names_nothing_of_the_old_run() {
        let with = |more: &str| GOOD.replacen("  see: N-2", &format!("  {more}\n  see: N-2"), 1);
        for name in ["more", "quote", "code", "steps", "note"] {
            assert_eq!(
                only(&with(&format!("{name}: Soon."))),
                What::NamedPart(name.into())
            );
        }
        for part in [
            "said: Soon, as R-1 has it.",
            "picture: a.png | The page",
            "from: D-3",
        ] {
            assert_eq!(seen(&with(part)).faults, [], "{part}");
        }
        // One that is new keeps nothing.
        assert_eq!(
            seen(&GOOD.replace("from: new", "from: new\n  more: Soon.")).faults,
            []
        );
        for (from, id) in [("Of today", "R-1"), ("Of today", "U-1"), ("| New", "D-3")] {
            let text = GOOD.replacen(from, &format!("{from}, as {id} says"), 1);
            assert_eq!(only(&text), What::OldIdInWords(id.into()));
        }
        // The approved words themselves may, also with a bracket at their end.
        let mut f = facts();
        f.approved[1].record =
            Some(json!({"title": "As R-1 says", "text": "It is as U-1 has it [draft 3]."}));
        let of_text = pin(&units(&f.approved[1]));
        let of = |words: &str| {
            let text = format!("# D\n\n## P\n\n- N-1 | promise | As R-1 says. [D-3 1]\n  1. {words} [D-3 2]\n  pins: D-3 {of_text}\n");
            let faults = look(&f, &[&parse("d.md", &text).unwrap()], &nobody).faults;
            let own = faults.into_iter().filter(|x| x.id == "N-1");
            own.map(|x| x.what).collect::<Vec<_>>()
        };
        assert_eq!(of("It is as U-1 has it [draft 3]."), []);
        assert_eq!(
            of("It is like U-1 has it."),
            [What::OldIdInWords("U-1".into())]
        );
    }

    #[test]
    fn numbers_count_only_with_the_pin_of_the_text_as_it_is_cut_now() {
        let now = pin(&units(&facts().approved[0]));
        let of = |of: &str| What::Pin {
            of: of.into(),
            now: now.clone(),
        };
        assert_eq!(
            only(&GOOD.replacen("D-3 PIN", "D-3 00000000", 1)),
            of("D-3")
        );
        assert_eq!(only(&GOOD.replacen("R-1 PIN, ", "", 1)), of("R-1"));
        for (more, idle) in [
            ("R-1 PIN", format!("R-1 {now}")),
            ("Q-2 PIN", format!("Q-2 {now}")),
            ("what", "what ".into()),
        ] {
            let text = GOOD.replacen("D-3 PIN", &format!("D-3 PIN, {more}"), 1);
            assert_eq!(only(&text), What::IdlePin(idle));
        }
    }

    #[test]
    fn an_id_without_a_text_is_listed_as_not_carried() {
        let mut f = facts();
        f.approved.truncate(1);
        f.approved[0].record = None;
        f.approved[0].title.clear();
        let of = |text: &str| look(&f, &[&parse("d.md", text).unwrap()], &nobody);
        assert_eq!(of("# D\n").untouched, ["R-1"]);
        let listed = of("# D\n\n## Not carried\n\n- R-1 | dropped | Its text is lost.\n");
        assert!(
            listed.faults.is_empty() && listed.not_carried == 1,
            "{listed:?}"
        );
    }

    /// R-1 has fields of the old plan, which are its units 1 to 4 below the title, and a layer.
    fn with_plan(text: &str) -> Coverage {
        let mut f = facts();
        f.approved.truncate(2);
        f.approved[0].record = Some(
            json!({"title": "T", "label": "high", "layer": "engine", "links": ["D-3", "D-3"], "text": "One. Two."}),
        );
        let pins =
            |text: String, a: &Approved| text.replace(&format!("@{}", a.id), &pin(&units(a)));
        let text = f.approved.iter().fold(text.to_string(), pins);
        look(&f, &[&parse("d.md", &text).unwrap()], &nobody)
    }

    const PLAN: &str = "# D\n\n## P\n\n- N-1 | promise | One. [R-1 field title] [R-1 field layer]\n  1. Two. [R-1 field text]\n  pins: R-1 @R-1\n- N-2 | promise | Three. [D-3 all]\n  pins: D-3 @D-3\n";

    #[test]
    fn a_field_that_only_served_the_plan_needs_no_entry_and_is_counted() {
        let sums = |c: &Coverage| -> Vec<(String, usize)> {
            c.plan_fields
                .iter()
                .map(|s| (s.field.clone(), s.units))
                .collect()
        };
        let c = with_plan(PLAN);
        assert_eq!(c.faults, []);
        assert_eq!((c.carried, c.partial), (2, 0));
        assert_eq!(sums(&c), [("links".into(), 2), ("label".into(), 1)]);
        // A layer can say where a claim holds.
        let c = with_plan(&PLAN.replace(" [R-1 field layer]", ""));
        assert!(
            c.faults.len() == 1 && matches!(c.faults[0].what, What::Missing(_)),
            "{c:?}"
        );
        // Records from before this list name each field, and one entry may name nothing else.
        let entry = "\n## Not carried\n\n- R-1 | partial | Links bind nothing. [R-1 field links] [R-1 field label]\n  pins: R-1 @R-1\n";
        let c = with_plan(&[PLAN, entry].concat());
        assert_eq!(
            (c.faults.len(), c.partial, c.plan_fields.len()),
            (0, 1, 0),
            "{c:?}"
        );
        // A promise may name one, and only the others are counted.
        let c =
            with_plan(&PLAN.replace("[R-1 field layer]", "[R-1 field layer] [R-1 field label]"));
        assert_eq!((c.faults.len(), sums(&c)), (0, vec![("links".into(), 2)]));
    }

    #[test]
    fn a_claim_does_not_go_whole_by_leaving_its_links_unnamed() {
        let dropped = |units: &str| {
            let at = PLAN.find("- N-2").unwrap();
            format!("# D\n\n## P\n\n{}\n## Not carried\n\n- R-1 | dropped | Gone. {units}\n  pins: R-1 @R-1\n", &PLAN[at..])
        };
        for units in [
            "[R-1 all]",
            "[R-1 field title] [R-1 field layer] [R-1 field text]",
        ] {
            let c = with_plan(&dropped(units));
            assert!(
                c.faults.len() == 1 && c.faults[0].what == What::WholeClaim,
                "{units}: {c:?}"
            );
        }
        // The links need no later text of their own.
        let units = "[R-1 field title] [R-1 field layer] [R-1 field text] [by D-3]\n  1. Links. [R-1 field links]";
        assert_eq!(with_plan(&dropped(units)).faults, []);
    }

    #[test]
    fn every_fault_has_words() {
        let x = || "X-1".to_string();
        let pin = What::Pin { of: x(), now: x() };
        for what in [
            What::Bracket(x()),
            What::NoText(x()),
            What::NoUnit(x()),
            pin,
            What::NoUnits(x()),
            What::FromOnly(x()),
            What::OtherId(x()),
            What::NoReason,
            What::WholeClaim,
            What::IdlePin(x()),
            What::NotLater(x()),
            What::ByInPromise,
            What::ClaimInPlainItem(x()),
            What::Both(x()),
            What::Missing(x()),
            What::See(x()),
            What::IdInWords(x()),
            What::OldIdInWords(x()),
            What::NotSaid(x()),
            What::NotPicked(x()),
            What::NamedPart(x()),
        ] {
            let place = Some(("d.md".to_string(), 7));
            let words = Fault {
                id: "N-8".into(),
                place,
                what,
            }
            .words();
            assert!(
                words.starts_with("d.md, line 7: ")
                    && words.contains("N-8")
                    && !words.contains('{'),
                "{words}"
            );
        }
    }
}
