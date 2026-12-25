//! Which entries were put in front of the human, and before which of their messages.

use super::list::joins;
use crate::flow::decide::in_ranges;
use crate::state::flow::{put_before, GATE_OPENED, LIST_SHOWN, PAGE_PUBLISHED};
use serde_json::Value;
use std::collections::BTreeMap;

/// Where the lines without a seal and the entries about rule files were put in front of the human, and what a moved
/// message did not know of it.
#[derive(Default)]
pub struct Seen {
    /// The places of the lines that showed each id: a list, or the page of a gate, which shows it once the page has a
    /// link.
    at: BTreeMap<String, Vec<u64>>,
    /// The lines that a sync put before a message, by the place of the message.
    unknown: BTreeMap<u64, Vec<(u64, u64)>>,
}

impl Seen {
    pub fn of(log: &[Value]) -> Seen {
        let mut out = Seen::default();
        // The place of the newest opening of each gate, with what its page shows.
        let mut on_page: BTreeMap<String, (u64, Value)> = BTreeMap::new();
        let text = |e: &Value, k: &str| e[k].as_str().unwrap_or("").to_string();
        for e in log {
            let at = e["seq"].as_u64().unwrap_or(u64::MAX);
            let ids = match e["kind"].as_str() {
                Some("human.turn") => {
                    let unknown = put_before(e);
                    if !unknown.is_empty() {
                        out.unknown.insert(at, unknown);
                    }
                    continue;
                }
                Some(GATE_OPENED) => {
                    let page = ["gate", &text(e, "gate")].join("-");
                    on_page.insert(page, (at, e["shown"].clone()));
                    continue;
                }
                Some(PAGE_PUBLISHED) => {
                    let name = text(e, "name");
                    // The page of an opening that the line did not know is another one.
                    let hides = put_before(e);
                    if on_page
                        .get(&name)
                        .is_some_and(|(at, _)| in_ranges(&hides, *at))
                    {
                        continue;
                    }
                    // A page that is linked again still shows what it showed.
                    on_page.get(&name).cloned().unwrap_or_default().1
                }
                Some(LIST_SHOWN) => e["unsealed"].clone(),
                _ => continue,
            };
            for id in ids.as_array().into_iter().flatten() {
                if let Some(id) = id.as_str().filter(|i| joins(i)) {
                    out.at.entry(id.to_string()).or_default().push(at);
                }
            }
        }
        out
    }

    /// Whether any line showed the id.
    pub fn ever(&self, id: &str) -> bool {
        self.at.contains_key(id)
    }

    /// Whether the id was shown before the message at `turn` where the human could see it. `also` are the lines that
    /// the word did not know.
    pub fn before(&self, id: &str, turn: u64, also: &[(u64, u64)]) -> bool {
        self.last_before(id, turn, also).is_some()
    }

    /// The last line that showed the id before the message at `turn`, as [`Self::before`] counts them.
    pub fn last_before(&self, id: &str, turn: u64, also: &[(u64, u64)]) -> Option<u64> {
        let unknown = self.unknown.get(&turn).map_or(&[][..], Vec::as_slice);
        let places = self.at.get(id)?.iter().copied();
        let known =
            places.filter(|at| *at < turn && !in_ranges(unknown, *at) && !in_ranges(also, *at));
        known.max()
    }
}
