//! What each id stands for: its kind and its title, so that no page and no sentence shows the human an id alone. The
//! form is `glossary/1`, and the page tool reads the same one. It decides nothing.

use super::ledger::peek_ledger;
use super::openlist::{kept_text, Lists, CHANGE_PREFIX};
use super::own;
use super::pagedata::{group_of, row_id, Entry};
use crate::events::hooklog;
use crate::facts::gather::Gathered;
use crate::facts::security::{passes, Pass};
use crate::flow::decide::{Ev, GateKind, Standing};
use crate::flow::page::{id_ok, Page};
use crate::refusal::R;
use crate::rulefiles::{list as rules, of_intent};
use crate::state::flow::{gate_kind_name, EntryText};
use crate::state::hooks::{self, Action};
use crate::state::own_words::{self, with_capital};
use crate::state::receipts::Receipt;
use crate::state::rulefiles::is_proposal;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util::without_controls;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const CONTRACT: &str = "glossary/1";

/// The most characters of a title. What is longer ends in three dots.
const TITLE_MAX: usize = 120;

/// One thing that an id stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub kind: String,
    pub label: String,
    pub title: String,
}

impl Term {
    fn json(&self) -> Value {
        json!({"kind": self.kind, "label": self.label, "title": self.title})
    }
}

/// Every id with what it stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glossary {
    ids: BTreeMap<String, Term>,
    /// The engine's own entries, apart: a promise can have the same id, and neither gets the title of the other.
    own: BTreeMap<String, Term>,
}

/// A title on one line, cut at a word.
fn short(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= TITLE_MAX {
        return line;
    }
    let cut: String = line.chars().take(TITLE_MAX - 3).collect();
    let end = cut.rfind(' ').filter(|n| *n > 0).unwrap_or(cut.len());
    format!("{}...", cut[..end].trim_end_matches([',', '.', ':', ';']))
}

/// The kind of a thing of the engine's own, in the words of the strings.
fn own_label(kind: &str) -> String {
    let own = t(&["glossary.kind", kind].join("."), &[]);
    match own.is_empty() {
        true => with_capital(kind),
        false => own,
    }
}

impl Glossary {
    /// Say what an id of the engine stands for. One that is known already keeps its meaning.
    pub fn add(&mut self, id: &str, kind: &str, title: &str) {
        self.put(id, kind, own_label(kind), title);
    }

    /// The same for an item of a record or of the ledger. Its kind is shown as it was written, with a capital: the record may
    /// mean something else by a word that the engine uses too.
    fn add_item(&mut self, id: &str, kind: &str, title: &str) {
        self.put(id, kind, with_capital(kind), title);
    }

    fn put(&mut self, id: &str, kind: &str, label: String, title: &str) {
        if let Some(term) = term(id, kind, label, title) {
            self.ids.entry(id.to_string()).or_insert(term);
        }
    }

    /// Say what an entry of the engine's own stands for. The last word on it counts.
    fn add_own(&mut self, id: &str, kind: &str, title: &str) {
        if let Some(term) = term(id, kind, own_label(kind), title) {
            self.own.insert(id.to_string(), term);
        }
    }

    /// Give the own entries a place among the ids. One whose id a record uses too stands under the id that it has on a page
    /// beside that record.
    fn place_own(&mut self) {
        for (id, term) in &self.own {
            let id = match self.ids.contains_key(id) {
                true => row_id("list", id),
                false => id.clone(),
            };
            self.ids.entry(id).or_insert_with(|| term.clone());
        }
    }

    fn add_gate(&mut self, name: &str, kind: GateKind) {
        let key = ["glossary.gate", gate_kind_name(kind)].join(".");
        self.add(name, "gate", &t(&key, &[]));
    }

    /// Take in what another glossary says of every id that this one does not know.
    pub fn fill(&mut self, other: Glossary) {
        for (id, term) in other.ids {
            self.ids.entry(id).or_insert(term);
        }
        for (id, term) in other.own {
            self.own.entry(id).or_insert(term);
        }
    }

    /// What belongs to the project and not to one intent: the proposed rules, also those that were answered, and the entries
    /// of the hook table.
    pub fn add_of_project(&mut self, p: &Project) {
        for (id, title) in rules::titles(p) {
            self.add(&id, "proposal", &title);
        }
        let entries = match crate::reader::is_reader(p) {
            true => hooklog::on_reader(&p.root).entries,
            false => hooks::entries(&p.state_dir()),
        };
        for e in entries {
            let title = match &e.action {
                Action::Reminder { text } | Action::Notice { text } | Action::Refuse { text } => {
                    text
                }
                Action::Engine { name } => name,
                Action::Command { argv } => argv,
            };
            self.add(&e.id, "hook", title);
        }
    }

    /// Whether an entry of the engine's own has the id of a promise too, one that is gone among them.
    pub fn is_shared(&self, id: &str) -> bool {
        let own = self.own.get(id);
        own.is_some() && self.ids.get(id) != own
    }

    /// Say what a row of the page stands for. One about a rule is told by the rule, whatever the row says around it.
    pub fn add_row(&mut self, e: &Entry) {
        // A row that kept the id of its entry shares it with nothing on the page.
        if let Some(own) = self.own.get(&e.id) {
            self.ids.insert(e.id.clone(), own.clone());
            return;
        }
        let own = e.id.split_once('.').and_then(|(_, id)| self.get(id));
        let own = own.filter(|x| matches!(x.kind.as_str(), "proposal" | "intent_rule" | "rules"));
        let title = own.map_or(&e.sentence, |x| &x.title).clone();
        self.add(&e.id, &e.kind, &title);
    }

    /// The security passes: one that found something is a finding, told by what was found.
    pub fn add_passes(&mut self, passes: &[Pass]) {
        for pass in passes {
            let kind = match pass.is_finding() {
                true => "security_finding",
                false => "security_pass",
            };
            self.add(&pass.id, kind, &pass.saw);
        }
    }

    /// The runs of the checks: the name of the check and the command.
    pub fn add_runs(&mut self, receipts: &[Receipt]) {
        for r in receipts.iter().filter(|r| r.is_run()) {
            let command = r.v["command"].as_str().unwrap_or("");
            let title = [r.check(), command].join(" ");
            self.add(r.id(), "run", title.trim());
        }
    }

    /// The items and the groups of these records, each by what it says now.
    pub fn add_pages(&mut self, pages: &[Page]) {
        for page in pages {
            for group in page.sections.iter().flat_map(|s| &s.groups) {
                let (id, name) = group_of(&group.name);
                self.add(&id, "group", &name);
            }
            for i in &page.items {
                self.add_item(&i.id, &i.kind, &i.sentence);
            }
        }
    }

    /// Leave out what this text does not name, so that a page does not carry the titles of everything the intent holds.
    pub fn used_in(mut self, text: &str) -> Glossary {
        self.ids.retain(|id, _| text.contains(id.as_str()));
        self
    }

    /// What the id stands for now.
    pub fn get(&self, id: &str) -> Option<&Term> {
        self.ids.get(id)
    }

    /// The id of a promise with its title behind it, for the middle of a sentence. An id that is not known, or known only as
    /// an entry of the engine's own, stands alone.
    pub fn named(&self, id: &str) -> String {
        let of_promise = |term: &&Term| self.own.get(id) != Some(*term);
        match self.get(id).filter(of_promise) {
            Some(term) => with_title(id, term),
            None => id.to_string(),
        }
    }

    /// An entry of the engine's own in words, with its title behind it.
    pub fn named_entry(&self, id: &str) -> String {
        let said = own_words::entry(id);
        // The words for an edit of the policy say all that its title says.
        match self.own.get(id).filter(|term| term.kind != "policy") {
            Some(term) => with_title(&said, term),
            None => said,
        }
    }

    /// The form that the page tool and the panel read.
    pub fn json(&self) -> Value {
        let ids = self.ids.iter().map(|(id, term)| (id.clone(), term.json()));
        let ids: Map<String, Value> = ids.collect();
        json!({"contract": CONTRACT, "ids": ids})
    }
}

fn term(id: &str, kind: &str, label: String, title: &str) -> Option<Term> {
    let title = short(&without_controls(title));
    let [kind, label] = [kind, &label].map(without_controls);
    let is_known = !title.is_empty() && !kind.is_empty() && id_ok(id);
    is_known.then_some(Term { kind, label, title })
}

fn with_title(id: &str, term: &Term) -> String {
    let title = match term.title.ends_with("...") {
        true => &term.title,
        false => term.title.trim_end_matches('.'),
    };
    t("glossary.named", &[("id", id), ("title", title)])
}

/// The kind of an entry that was filed without the human. The changes of rule files share one kind on the list.
fn kind_of(id: &str, e: &EntryText) -> &'static str {
    match e.kind.as_str() {
        "policy" => "policy",
        // Of these entries only a proposal can come from a line without a seal.
        "rules" if is_proposal(id) || id.starts_with(own::PREFIX) => "proposal",
        "rules" if id.starts_with(of_intent::START) => "intent_rule",
        "rules" => "rules",
        _ => "decision",
    }
}

/// The kind and the sentence of a promise that a gate or a word of the human kept as text.
fn of_text(text: &str) -> Option<(&str, &str)> {
    let mut cells = text.lines().next()?.strip_prefix("- ")?.splitn(3, '|');
    let (_, kind, sentence) = (cells.next()?, cells.next()?, cells.next()?);
    Some((kind.trim(), sentence.trim()))
}

/// What the records, the log, the lists and the ledger give an id to. An id that two of them use means what the first of
/// these says: a gate, an item of the records, a promise that is gone, an entry of the log, an item of the ledger.
///
/// A promise is told by the text that the human approved, also where the records say something else by now: a list must not
/// bring the new text before them by the way, because their next yes would then stand beside words that no list counted.
pub fn of(g: &Gathered, st: &Standing, lists: &Lists, ledger: Option<&Value>) -> Glossary {
    let mut out = Glossary::default();
    for o in g.log.opened.iter().rev() {
        out.add_gate(&o.gate, o.kind);
    }
    for e in &g.log.events {
        let (n, state) = match e {
            Ev::VerifyStarted { n, .. } => (n, "glossary.verification.started"),
            Ev::VerifyRecorded { n, .. } => (n, "glossary.verification.recorded"),
            Ev::VerifyAbandoned { n, .. } => (n, "glossary.verification.abandoned"),
            _ => continue,
        };
        let id = crate::flow::decide::abandoned_entry(*n);
        out.add_own(&id, "verification", &t(state, &[]));
    }
    for (id, e) in &g.log.entries {
        let title = match e.kind.as_str() {
            "policy" => t("glossary.policy", &[]),
            _ if !e.title.is_empty() => e.title.clone(),
            _ => e.what.clone(),
        };
        if !out.own.contains_key(id) {
            out.add_own(id, kind_of(id, e), &title);
        }
    }
    for i in g.pages.iter().flat_map(|p| &p.items) {
        let approved = st.approved.get(&i.id);
        let kept = approved.and_then(|fp| kept_text(&g.log, &i.id, fp));
        if let Some((_, sentence)) = kept.as_deref().and_then(of_text) {
            out.add_item(&i.id, &i.kind, sentence);
        }
    }
    out.add_pages(&g.pages);
    let opened = g.log.opened.iter().rev().flat_map(|o| &o.snapshot);
    for s in opened.chain(g.log.approved_texts.iter().rev()) {
        if let Some((kind, sentence)) = of_text(&s.text) {
            out.add_item(&s.id, kind, sentence);
        }
    }
    out.place_own();
    for e in lists.open.iter().chain(&lists.notes) {
        // A change and a fix have the id of their promise in their own, and are told by what it says.
        let of = match e.kind.as_str() {
            "change" => e.id.strip_prefix(CHANGE_PREFIX),
            "fix" => (e.id.strip_prefix("fix-")).and_then(|x| Some(x.rsplit_once('-')?.0)),
            _ => None,
        };
        let title = of.and_then(|id| out.get(id)).map(|x| x.title.clone());
        out.add(&e.id, &e.kind, title.as_ref().unwrap_or(&e.sentence));
    }
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let sections = ledger.map(|l| list(l, "sections")).unwrap_or_default();
    let groups = sections.iter().flat_map(|s| list(s, "groups"));
    for i in groups.flat_map(|g| list(&g, "items")) {
        let text = |key: &str| i[key].as_str().unwrap_or("");
        out.add_item(text("id"), text("kind"), text("sentence"));
    }
    out
}

/// What the page of a gate can name: its own items by what they say on it, then everything else of the intent.
pub fn of_gate(
    cx: &mut Cx,
    g: &Gathered,
    st: &Standing,
    lists: &Lists,
    (gate, kind): (&str, GateKind),
    pages: &[Page],
) -> R<Glossary> {
    let p = cx.project().clone();
    let log = cx.log_lines()?;
    let mut out = Glossary::default();
    out.add_gate(gate, kind);
    out.add_pages(pages);
    out.add_of_project(&p);
    out.fill(of(g, st, lists, peek_ledger(&p).view.as_ref()));
    for e in own::all_cleanup(&p, &log) {
        out.add(&e.key, "cleanup", &[e.kind, e.target].join(" "));
    }
    out.add_passes(&passes(&p, &log));
    out.add_runs(&cx.receipts()?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_one_short_line_and_an_id_without_one_stands_alone() {
        let mut g = Glossary::default();
        g.add("D-1", "decision", "The  history\tis kept.\nMore.");
        g.add("D-2", "decision", &"word ".repeat(60));
        g.add_item("N-1", "house rule", "One.");
        g.add_item("N-2", "policy", "Two.");
        assert_eq!(g.get("N-2").unwrap().label, "Policy");
        assert_eq!(g.get("D-1").unwrap().title, "The history is kept.");
        assert_eq!(g.get("D-1").unwrap().label, "Decision");
        assert_eq!(g.get("N-1").unwrap().label, "House rule");
        let long = &g.get("D-2").unwrap().title;
        assert!(long.chars().count() <= TITLE_MAX && long.ends_with("word..."));
        assert_eq!(g.named("D-1"), "D-1 (The history is kept)");
        assert_eq!(g.named("D-9"), "D-9");
    }

    #[test]
    fn what_no_page_could_hold_as_an_id_is_left_out() {
        let mut g = Glossary::default();
        for id in ["", "a b1", "-1", "x/y"] {
            g.add(id, "promise", "One.");
        }
        assert_eq!(g, Glossary::default());
    }

    #[test]
    fn an_id_keeps_the_meaning_it_had_first() {
        let mut g = Glossary::default();
        g.add("R-1", "decision", "The first.");
        g.add_item("R-1", "task", "A line of the ledger.");
        let v = g.json();
        assert_eq!(v["contract"], CONTRACT);
        let one = json!({"kind": "decision", "label": "Decision", "title": "The first."});
        assert_eq!(v["ids"], json!({"R-1": one}));
    }

    #[test]
    fn the_text_a_gate_kept_gives_its_kind_and_sentence() {
        let text = "- N-1 | promise | A | B.\n  more: x";
        assert_eq!(of_text(text), Some(("promise", "A | B.")));
        assert_eq!(of_text("no item"), None);
    }
}
