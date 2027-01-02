//! What waits for the human, as typed entries. The checklist is Claude's list; this is the human's: same facts,
//! only what the human can act on. An item of the ledger with the part `waits: you` is one of them.

use super::glossary::Glossary;
use crate::flow::decide::{Open, Standing};
use crate::state::own_words::with_capital;
use crate::strings::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A gate whose page is linked waits for the human's word.
    Gate(String),
    /// A gate whose page has no recorded link yet.
    GateNoLink(String),
    /// The build of an approved design waits for the human's word.
    Build(String),
    /// A change: keep it or redo it.
    Change(String),
    /// An entry of the open list.
    Entry(String),
    /// An item of Claude's ledger that says it waits for the human. A plain sentence has no id.
    Ledger { id: String, sentence: String },
}

/// Whether an item of the ledger says it waits for the human: the part `waits` reads `you`.
pub fn waits_for_you(parts: &[(String, String)]) -> bool {
    parts
        .iter()
        .any(|(k, v)| k == "waits" && v.trim().eq_ignore_ascii_case("you"))
}

/// Gates, then builds that wait for the human's word, then changes, then entries of the open list, then the ledger items. A redo asked waits for Claude
/// and is not listed. A run set aside is one of the entries.
pub fn waiting(s: &Standing, ledger: Vec<Wait>) -> Vec<Wait> {
    let mut out = Vec::new();
    for g in &s.gates {
        // A gate that has the human's word and does not count waits for Claude, who opens it again.
        // One whose opening counts no more is Claude's to open again.
        // One whose page the human asked to change waits for the change.
        // One whose promises the human approved on a later page waits for nothing.
        // While the move of an old run is half done the engine takes no approval.
        if !s.half_moved.is_empty() || !g.is_open() || g.turned_down.is_some() || g.answered_later {
            continue;
        }
        out.push(if g.page_linked {
            Wait::Gate(g.name.clone())
        } else {
            Wait::GateNoLink(g.name.clone())
        });
    }
    let builds = s.builds_waiting().into_iter();
    out.extend(builds.map(|gate| Wait::Build(gate.to_string())));
    for o in &s.open_list {
        match o {
            // A redo that was asked for waits for Claude.
            Open::Change(id) if s.open_changes.iter().any(|c| c.redo && c.id == *id) => {}
            Open::Change(id) => out.push(Wait::Change(id.clone())),
            Open::Entry(id) => out.push(Wait::Entry(id.clone())),
            Open::Redo(_) => {}
        }
    }
    out.extend(ledger);
    out
}

/// One sentence for an entry. An id in it stands with its title.
pub fn sentence(w: &Wait, names: &Glossary) -> String {
    match w {
        Wait::Gate(g) => t("around.wait.gate", &[("gate", g)]),
        Wait::GateNoLink(g) => t("around.wait.gate.nolink", &[("gate", g)]),
        Wait::Build(g) => t("around.wait.build", &[("gate", g)]),
        Wait::Change(id) => t("around.wait.change", &[("id", &names.named(id))]),
        Wait::Entry(id) => {
            let entry = with_capital(&names.named_entry(id));
            t("around.wait.entry", &[("id", &entry)])
        }
        Wait::Ledger { id, sentence } if id.is_empty() => sentence.clone(),
        Wait::Ledger { id, sentence } => {
            t("around.wait.ledger", &[("id", id), ("sentence", sentence)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::{decide, Content, Ev, GateKind, Input, JudgeMode, RepoContent};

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
        let view = crate::standing::ledger_view::read(LEDGER);
        let mine = view.waiting_for_you.iter().map(|i| i.id.as_str());
        assert_eq!(mine.collect::<Vec<_>>(), ["L-1", "L-3"]);
        let item = Wait::Ledger {
            id: "L-1".into(),
            sentence: "Pick the colour.".into(),
        };
        assert_eq!(
            sentence(&item, &Glossary::default()),
            "L-1: Pick the colour."
        );
        let plain = Wait::Ledger {
            id: String::new(),
            sentence: "Pick the colour.".into(),
        };
        assert_eq!(sentence(&plain, &Glossary::default()), "Pick the colour.");
    }

    #[test]
    fn nothing_waits_on_an_empty_standing() {
        assert!(waiting(&stand(&[]), Vec::new()).is_empty());
    }

    #[test]
    fn open_gates_entries_and_ledger_items_wait_in_that_order() {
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
        let item = Wait::Ledger {
            id: "L-1".into(),
            sentence: "Pick the colour.".into(),
        };
        let w = waiting(&stand(&events), vec![item]);
        assert_eq!(w[0], Wait::GateNoLink("design".into()));
        assert_eq!(w[1], Wait::Entry("D-1".into()));
        assert!(matches!(w[2], Wait::Ledger { .. }));
    }

    #[test]
    fn every_entry_has_a_sentence_from_the_strings() {
        for w in [
            Wait::Gate("g".into()),
            Wait::GateNoLink("g".into()),
            Wait::Change("P".into()),
            Wait::Entry("E".into()),
        ] {
            let s = sentence(&w, &Glossary::default());
            assert!(!s.is_empty() && !s.contains('{'), "{w:?}: {s}");
        }
    }
}
