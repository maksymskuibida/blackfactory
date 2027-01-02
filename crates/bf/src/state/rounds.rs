//! The rounds of the gates as the log tells them: what was linked last in each, and the yes that came in it.
//!
//! A round begins with an opening of its gate. Several links within it are one round, and the last article of it is what stood there.

use super::flow::{put_before, LastYes, MANIFEST, PAGE_HASH, SHOWS};
use crate::flow::decide::{in_ranges, GateKind};
use serde_json::Value;

/// One round of a gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Round {
    pub gate: String,
    pub kind: GateKind,
    /// The position of its opening in the log.
    seq: u64,
    page_data_hash: String,
    /// What was shown in it. None while nothing was linked.
    pub shown: Option<Shown>,
    /// The hash of the manifest of each article that was linked in it, the last one too.
    pub linked: Vec<String>,
    /// What the last yes of the round was about.
    pub yes: Option<LastYes>,
}

/// What a round showed last. An article counts before the gate's own page and the chat, as it does for a yes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// When it was linked, in UTC.
    pub at: String,
    pub is_article: bool,
    /// The hash of the manifest of the article. An engine from before wrote none.
    pub manifest: Option<String>,
}

impl Round {
    pub fn new(seq: u64, gate: &str, kind: GateKind, page_data_hash: &str) -> Round {
        Round {
            gate: gate.to_string(),
            kind,
            seq,
            page_data_hash: page_data_hash.to_string(),
            shown: None,
            linked: Vec::new(),
            yes: None,
        }
    }

    pub fn is_final(&self) -> bool {
        self.kind == GateKind::Final
    }
}

/// Take in the line of a link. It belongs to the round whose data it shows, also when a sync put a later opening before it. A line
/// that names no data belongs to the newest opening that its machine knew.
pub fn link(rounds: &mut [Round], gate: &str, line: &Value) {
    let text = |field: &str| line[field].as_str().filter(|x| !x.is_empty());
    let hidden = put_before(line);
    let shows = text(SHOWS);
    let is_it = |r: &&mut Round| match shows {
        Some(hash) => r.page_data_hash == hash,
        None => !in_ranges(&hidden, r.seq),
    };
    let mut of_gate = rounds.iter_mut().rev().filter(|r| r.gate == gate);
    let Some(round) = of_gate.find(is_it) else {
        return;
    };
    let is_article = text(PAGE_HASH).is_some();
    let manifest = text(MANIFEST).filter(|_| is_article).map(String::from);
    round.linked.extend(manifest.clone());
    if !is_article && round.shown.as_ref().is_some_and(|s| s.is_article) {
        return;
    }
    round.shown = Some(Shown {
        at: text("at").unwrap_or("").to_string(),
        is_article,
        manifest,
    });
}

/// Take in a yes to the newest round of a gate.
pub fn yes(rounds: &mut [Round], gate: &str, about: &LastYes) {
    if let Some(round) = rounds.iter_mut().rev().find(|r| r.gate == gate) {
        round.yes = Some(about.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rounds() -> Vec<Round> {
        let of = |(seq, data)| Round::new(seq, "plan", GateKind::Design, data);
        [(1, "one"), (5, "two")].map(of).to_vec()
    }

    fn manifests(rounds: &[Round]) -> Vec<Option<&str>> {
        let of = |r: &Round| r.shown.clone()?.manifest;
        let all: Vec<_> = rounds.iter().map(of).collect();
        let at = |m: &Option<String>| ["a", "b"].into_iter().find(|x| m.as_deref() == Some(*x));
        all.iter().map(at).collect()
    }

    #[test]
    fn a_link_belongs_to_the_round_whose_data_it_shows() {
        let article = |shows: &str, manifest: &str| json!({"at": "t", "shows": shows, "page_hash": "p", "manifest": manifest});
        let mut all = rounds();
        link(&mut all, "plan", &article("two", "b"));
        // A sync put the second opening before this one.
        link(&mut all, "plan", &article("one", "a"));
        link(&mut all, "plan", &article("none of them", "c"));
        link(&mut all, "other", &article("one", "c"));
        assert_eq!(manifests(&all), [Some("a"), Some("b")]);
        // The own page and the chat do not take the place of an article.
        link(&mut all, "plan", &json!({"at": "t", "url": "a link"}));
        link(
            &mut all,
            "plan",
            &json!({"at": "t", "url": "chat", "shows": "two"}),
        );
        assert_eq!(manifests(&all), [Some("a"), Some("b")]);
    }

    #[test]
    fn a_link_that_names_no_data_belongs_to_the_opening_that_its_machine_knew() {
        let mut all = rounds();
        let moved = json!({"at": "t", "url": "a link", "put_before": [{"from": 5, "to": 6}]});
        link(&mut all, "plan", &moved);
        assert!(all[0].shown.is_some() && all[1].shown.is_none());
        link(&mut all, "plan", &json!({"at": "t", "url": "a link"}));
        assert!(all[1].shown.as_ref().is_some_and(|s| !s.is_article));
    }

    #[test]
    fn an_article_of_an_engine_from_before_has_no_manifest() {
        let mut all = rounds();
        link(
            &mut all,
            "plan",
            &json!({"at": "t", "shows": "one", "page_hash": "p"}),
        );
        let shown = all[0].shown.as_ref().unwrap();
        assert!(shown.is_article && shown.manifest.is_none());
    }
}
