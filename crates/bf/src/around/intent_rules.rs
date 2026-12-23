//! The rules of one intent that bind its lead: items of kind `rule` in the records. The lead writes one, and it holds
//! from then on. No judge and no word of the human is needed for it. It shows on the list for the human, whose word
//! changes it or takes it out.
//!
//! The same file counts what was proposed or set in an intent, for the line of the checklist at the final gate.

use crate::around::hooktable::Entry;
use crate::events::{
    Place, DUTY_ADDED, HOOK_ADDED, INTENT_BEGUN, RULEFILE_ACCEPTED, RULEFILE_PROPOSED,
};
use crate::flow::fingerprint::fingerprint;
use crate::flow::page::{self, Item, Page};
use crate::flowcmd::gather::{parse_records, parse_refusal, read_records, record_files};
use crate::refusal::{from_key, R};
use crate::rulefiles::{propose::ACT, rule, stands::collapsed};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::Value;

/// The kind of an item that is such a rule.
const KIND: &str = "rule";
/// The part that says which record of an earlier run an item comes from. An item with it is history and binds nobody.
const FROM: &str = "from";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentRule {
    /// The id of its entry on the list. It is made from the words of the rule, so a changed rule is another entry.
    pub entry: String,
    /// The id of the item.
    pub id: String,
    pub sentence: String,
    pub why: String,
    /// The record it stands in.
    pub file: String,
}

fn part<'a>(item: &'a Item, name: &str) -> Option<&'a str> {
    let mut parts = item.parts.iter();
    parts
        .find(|(n, _)| n == name)
        .map(|(_, text)| text.as_str())
}

/// The items of a record that are such rules. Where the record asks for the approval of its rules they are promises,
/// and the gates and the judge look after them.
pub fn items_of(page: &Page) -> Vec<&Item> {
    let promises = page.promises();
    let is_promise = |i: &Item| promises.iter().any(|p| p.id == i.id);
    let rules = page.items.iter().filter(|i| i.kind == KIND);
    rules
        .filter(|i| part(i, FROM).is_none() && !is_promise(i))
        .collect()
}

/// The start of the id of such an entry.
pub const START: &str = "RI-";

/// Every such rule of the intent in hand. A record that does not read is named by the command that needs it.
pub fn all(p: &Project) -> Vec<IntentRule> {
    if !p.layout.has_intent() {
        return Vec::new();
    }
    let intent = [p.space(), p.intent()].join("/");
    let records = read_records(p, None).unwrap_or_default();
    let mut out = Vec::new();
    for (name, text) in &records {
        let Ok(page) = page::parse(name, text) else {
            continue;
        };
        for item in items_of(&page) {
            let of = [intent.as_str(), &fingerprint(item)].join("\n");
            out.push(IntentRule {
                entry: format!("{START}{}", &util::sha256_hex(of.as_bytes())[..8]),
                id: item.id.clone(),
                sentence: item.sentence.clone(),
                why: part(item, "why").unwrap_or("").to_string(),
                file: name.clone(),
            });
        }
    }
    out
}

/// The record that the command writes such rules into.
const FILE: &str = "rules.md";
/// The start of the ids that the command gives.
const ID: &str = "R-";

/// What the command did for one rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub rule: IntentRule,
    /// The intent had this rule already, and nothing was written.
    pub known: bool,
}

/// Write one more such rule into the records of the intent in hand. It holds from then on.
pub fn set(p: &Project, words: &str, why: &str) -> R<Set> {
    let _lock = match crate::reader::is_reader(p) {
        true => None,
        false => Some(Place::Intent.lock(p)?),
    };
    let sentence = rule::one_line(words);
    let dir = p.records_dir();
    let records = match record_files(&dir)?.is_empty() {
        true => Vec::new(),
        false => read_records(p, None)?,
    };
    let (pages, _) = parse_records(&records)?;
    let same = |r: &IntentRule| collapsed(&r.sentence) == sentence;
    if let Some(rule) = all(p).into_iter().find(same) {
        return Ok(Set { rule, known: true });
    }
    let ledger = std::fs::read_to_string(p.layout.intent_git().join("ledger.md"));
    let ledger = ledger.ok().and_then(|text| page::parse("", &text).ok());
    let id = [
        ID.to_string(),
        next_number(pages.iter().chain(&ledger)).to_string(),
    ]
    .concat();
    let old = records.iter().find(|(name, _)| name == FILE);
    let old = old.map_or("", |(_, text)| text.as_str());
    let new = with_item(old, &id, &sentence, &collapsed(why))?;
    util::atomic_write(&dir.join(FILE), new.as_bytes())?;
    let written = all(p).into_iter().find(|r| r.id == id);
    let rule = written.ok_or_else(|| from_key("rules.propose.intent_approved", &[]))?;
    Ok(Set { rule, known: false })
}

/// The number after the highest one that an id of this form has.
fn next_number<'a>(pages: impl Iterator<Item = &'a Page>) -> u64 {
    let ids = pages.flat_map(|page| page.items.iter().filter_map(|i| i.id.strip_prefix(ID)));
    let numbers = ids.filter_map(|n| n.parse::<u64>().ok());
    numbers.max().unwrap_or(0).saturating_add(1)
}

/// The text of the record with the rule as its last item. Where the record has sections the rule gets one of its own,
/// because the heading of another may turn it around. A record that asks for the approval of its rules takes none: the
/// rule would be a promise that the human has to approve, and hold no sooner.
fn with_item(old: &str, id: &str, sentence: &str, why: &str) -> R<String> {
    let page = page::parse(FILE, old).map_err(|e| parse_refusal(&e))?;
    let own = t("rules.heading", &[]);
    let before = match old.trim_end() {
        "" => format!("# {}", t("rules.intent.title", &[])),
        text => text.to_string(),
    };
    let last = page.sections.last();
    let heading = match last.is_some_and(|s| s.name != own || !s.groups.is_empty()) {
        true => format!("\n\n## {own}"),
        false => String::new(),
    };
    let after_item = heading.is_empty() && page.items.last().is_some_and(|i| i.id.starts_with(ID));
    let gap = if after_item { "\n" } else { "\n\n" };
    let item = [id, KIND, sentence].join(" | ");
    let new = [&before, &heading, gap, "- ", &item, "\n  why: ", why, "\n"].concat();
    let page = page::parse(FILE, &new).map_err(|e| parse_refusal(&e))?;
    match items_of(&page).last().is_some_and(|i| i.id == id) {
        true => Ok(new),
        false => Err(from_key("rules.propose.intent_approved", &[])),
    }
}

/// How many rules were proposed or set in the intent in hand: the proposals made in it, the changes of rule files that
/// its human asked for, its duties, its limits, and the rules of its records. A proposal that came into force is one.
pub(crate) fn proposed_or_set(cx: &mut Cx) -> usize {
    let p = cx.project().clone();
    let own = cx.log_lines().unwrap_or_default();
    let workspace = cx.workspace_lines().unwrap_or_default();
    let name = [p.space(), p.intent()].join("/");
    let here = Place::Intent.show(&p);
    let begun = own.iter().find(|l| l["kind"] == INTENT_BEGUN);
    let begun = begun.and_then(|l| l["at"].as_str()).unwrap_or("");
    let mut n = own.iter().filter(|l| l["kind"] == DUTY_ADDED).count();
    let unsealed = crate::reader::own::read(&p).lines.into_iter();
    let unsealed: Vec<Value> = unsealed.filter(|l| l.act == ACT).map(|l| l.data).collect();
    let sealed = workspace
        .iter()
        .filter(|l| l["kind"] == RULEFILE_PROPOSED && l["intent"] == name.as_str());
    let proposed: Vec<&Value> = sealed.chain(&unsealed).collect();
    n += proposed.len();
    for l in &workspace {
        let asked = l["kind"] == RULEFILE_ACCEPTED
            && matches!(l["from"].as_str(), Some("verdict" | "human"))
            && l["message_log"] == here.as_str();
        let text = l["text"].as_str().unwrap_or("");
        let was_proposed = |x: &&Value| {
            let brought = rule::Step::of(x).is_done_in(text);
            x["path"] == l["path"] && (brought || x["new_sha256"] == l["sha256"])
        };
        // A limit that names no intent belongs to the project. It counts where it was set.
        let limit = l["kind"] == HOOK_ADDED
            && serde_json::from_value::<Entry>(l["entry"].clone()).is_ok_and(|e| {
                let since = e.intent.is_empty() && !begun.is_empty() && e.at.as_str() >= begun;
                e.is_refusal() && (e.intent == name || since)
            });
        n += usize::from(limit || asked && !proposed.iter().any(was_proposed));
    }
    n + all(&p).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_goes_to_the_end_of_the_record_under_no_heading_of_another_kind() {
        let with = |old: &str| with_item(old, "R-7", "Ask first.", "It pays.");
        let item = "- R-7 | rule | Ask first.\n  why: It pays.\n";
        for (old, new) in [
            (
                "# Mine\n\n- R-1 | rule | One.\n",
                "# Mine\n\n- R-1 | rule | One.\n",
            ),
            ("# Mine\n\nA word.", "# Mine\n\nA word.\n\n"),
            (
                "# Mine\n\n## Dropped\n\n- R-1 | rule | One.\n",
                "# Mine\n\n## Dropped\n\n- R-1 | rule | One.\n\n## Added rules\n\n",
            ),
            (
                "## Added rules\n\n- R-1 | rule | One.\n",
                "## Added rules\n\n- R-1 | rule | One.\n",
            ),
        ] {
            assert_eq!(with(old).unwrap(), format!("{new}{item}"));
        }
        assert!(with("").unwrap().ends_with(item));
        assert!(with("# Mine\n\napprove: rule\n").is_err());
        let ids = |text: &str| next_number(std::iter::once(&page::parse("a.md", text).unwrap()));
        assert_eq!(ids("# A\n"), 1);
        assert_eq!(
            ids("- R-2 | note | x\n- R-9b | rule | y\n- N-12 | promise | z\n"),
            3
        );
    }

    #[test]
    fn a_rule_of_an_earlier_run_and_one_that_is_a_promise_are_none() {
        let ids = |text: &str| -> Vec<String> {
            let page = page::parse("a.md", text).unwrap();
            items_of(&page).iter().map(|i| i.id.clone()).collect()
        };
        let text =
            "# A\n\n- R-1 | rule | One.\n- R-2 | rule | Two.\n  from: P-1\n- N-1 | note | x\n";
        assert_eq!(ids(text), ["R-1"]);
        assert!(ids("# A\n\napprove: rule\n\n- R-1 | rule | One.\n").is_empty());
    }
}
