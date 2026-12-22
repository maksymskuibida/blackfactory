//! What waits for the human, as typed entries. The checklist is Claude's list; this is the human's: same facts,
//! only what the human can act on. An item of the ledger with the part `waits: you` is one of them.

use crate::flow::decide::{Open, Standing};
use crate::flow::page::Page;
use crate::strings::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A gate whose page is linked waits for the human's word.
    Gate(String),
    /// A gate whose page has no recorded link yet.
    GateNoLink(String),
    /// A change: keep it or redo it.
    Change(String),
    /// An entry of the open list.
    Entry(String),
    /// An item of Claude's ledger that says it waits for the human.
    Ledger { id: String, sentence: String },
    /// An old run is set aside and waits for the human's word.
    OldRun,
}

/// Whether an item of the ledger says it waits for the human: the part `waits` reads `you`.
pub fn waits_for_you(parts: &[(String, String)]) -> bool {
    parts
        .iter()
        .any(|(k, v)| k == "waits" && v.trim().eq_ignore_ascii_case("you"))
}

/// The ledger items that wait for the human, in file order.
pub fn ledger_waits(ledger: &Page) -> Vec<Wait> {
    ledger
        .items
        .iter()
        .filter(|i| waits_for_you(&i.parts))
        .map(|i| Wait::Ledger {
            id: i.id.clone(),
            sentence: i.sentence.clone(),
        })
        .collect()
}

/// Gates, then changes, then entries of the open list, then the ledger items, then the old run. A redo asked
/// waits for Claude and is not listed.
pub fn waiting(s: &Standing, ledger: Option<&Page>, old_run_aside: bool) -> Vec<Wait> {
    let mut out = Vec::new();
    for g in &s.gates {
        if g.approved {
            continue;
        }
        out.push(if g.page_linked {
            Wait::Gate(g.name.clone())
        } else {
            Wait::GateNoLink(g.name.clone())
        });
    }
    for o in &s.open_list {
        match o {
            Open::Change(id) => out.push(Wait::Change(id.clone())),
            Open::Entry(id) => out.push(Wait::Entry(id.clone())),
            Open::Redo(_) => {}
        }
    }
    if let Some(l) = ledger {
        out.extend(ledger_waits(l));
    }
    if old_run_aside {
        out.push(Wait::OldRun);
    }
    out
}

/// One sentence for an entry.
pub fn sentence(w: &Wait) -> String {
    match w {
        Wait::Gate(g) => t("around.wait.gate", &[("gate", g)]),
        Wait::GateNoLink(g) => t("around.wait.gate.nolink", &[("gate", g)]),
        Wait::Change(id) => t("around.wait.change", &[("id", id)]),
        Wait::Entry(id) => t("around.wait.entry", &[("id", id)]),
        Wait::Ledger { id, sentence } => {
            t("around.wait.ledger", &[("id", id), ("sentence", sentence)])
        }
        Wait::OldRun => t("around.wait.oldrun", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::{decide, Content, Ev, GateKind, Input, JudgeMode, RepoContent};
    use crate::flow::page::parse;

    fn stand(events: &[Ev]) -> Standing {
        let content = Content {
            repos: vec![RepoContent {
                repo: "r".into(),
                commit: "c".into(),
                files_hash: "h".into(),
            }],
            clean: true,
        };
        decide(&Input {
            events,
            promises: &[],
            content: &content,
            mode: JudgeMode::Normal,
        })
    }

    const LEDGER: &str = "# Ledger\n\n## Work\n\n- L-1 | task | Pick the colour.\n  waits: you\n- L-2 | task | Write the test.\n  waits: claude\n- L-3 | task | Confirm the name.\n  waits:  You \n";

    #[test]
    fn a_ledger_item_with_waits_you_is_listed() {
        let page = parse("ledger.md", LEDGER).unwrap();
        let w = ledger_waits(&page);
        let ids: Vec<&str> = w
            .iter()
            .map(|x| match x {
                Wait::Ledger { id, .. } => id.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(ids, ["L-1", "L-3"]);
        assert_eq!(sentence(&w[0]), "L-1: Pick the colour.");
    }

    #[test]
    fn nothing_waits_on_an_empty_standing() {
        assert!(waiting(&stand(&[]), None, false).is_empty());
    }

    #[test]
    fn open_gates_ledger_items_and_a_set_aside_run_wait_in_that_order() {
        let events = [
            Ev::GateOpened {
                gate: "design".into(),
                kind: GateKind::Design,
                snapshot: vec![],
                shown: vec![],
            },
            Ev::Decision {
                id: "D-1".into(),
                important: true,
            },
        ];
        let page = parse("ledger.md", LEDGER).unwrap();
        let w = waiting(&stand(&events), Some(&page), true);
        assert_eq!(w[0], Wait::GateNoLink("design".into()));
        assert_eq!(w[1], Wait::Entry("D-1".into()));
        assert!(matches!(w[2], Wait::Ledger { .. }));
        assert_eq!(*w.last().unwrap(), Wait::OldRun);
    }

    #[test]
    fn every_entry_has_a_sentence_from_the_strings() {
        for w in [
            Wait::Gate("g".into()),
            Wait::GateNoLink("g".into()),
            Wait::Change("P".into()),
            Wait::Entry("E".into()),
            Wait::OldRun,
        ] {
            let s = sentence(&w);
            assert!(!s.is_empty() && !s.contains('{'), "{w:?}: {s}");
        }
    }
}
