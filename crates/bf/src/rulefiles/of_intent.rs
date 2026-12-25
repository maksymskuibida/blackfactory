//! The rules of one intent that bind its lead, as its records hold them: items of kind `rule`. The command that writes
//! one is in `around::intent_rules`.

use crate::facts::gather::read_records;
use crate::flow::fingerprint::fingerprint;
use crate::flow::page::{self, Item, Page};
use crate::store::Project;
use crate::util;

/// The kind of an item that is such a rule.
pub(crate) const KIND: &str = "rule";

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

pub(crate) fn part<'a>(item: &'a Item, name: &str) -> Option<&'a str> {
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
