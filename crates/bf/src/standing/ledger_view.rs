//! The ledger as the JSON `bf ledger --json` prints for Claude's own ledger file: the items that wait for the
//! human first, then every section as the file has it. The file is Claude's, in the page-data format; its
//! parsing is the record parser's. This view only arranges what was parsed.

use crate::flow::page::{Item, Page};
use crate::standing::waiting::waits_for_you;
use serde::Serialize;

pub const CONTRACT: &str = "ledger/1";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ItemView {
    pub id: String,
    pub kind: String,
    pub sentence: String,
    /// Whether the part `waits` reads `you`.
    pub waits_for_you: bool,
    /// The parts in file order: name and text.
    pub parts: Vec<(String, String)>,
    pub line: usize,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GroupView {
    pub name: String,
    pub items: Vec<ItemView>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SectionView {
    pub name: String,
    pub groups: Vec<GroupView>,
}

/// The fields are in the order they are printed: the items waiting for the human come before the sections.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LedgerView {
    pub contract: &'static str,
    pub title: String,
    pub waiting_for_you: Vec<ItemView>,
    pub sections: Vec<SectionView>,
}

fn view(i: &Item) -> ItemView {
    ItemView {
        id: i.id.clone(),
        kind: i.kind.clone(),
        sentence: i.sentence.clone(),
        waits_for_you: waits_for_you(&i.parts),
        parts: i.parts.clone(),
        line: i.line,
    }
}

pub fn ledger_view(page: &Page) -> LedgerView {
    let mut sections: Vec<SectionView> = Vec::new();
    for item in &page.items {
        if sections.last().map(|s| &s.name) != Some(&item.section) {
            sections.push(SectionView {
                name: item.section.clone(),
                groups: Vec::new(),
            });
        }
        let sec = sections.last_mut().unwrap();
        if sec.groups.last().map(|g| &g.name) != Some(&item.group) {
            sec.groups.push(GroupView {
                name: item.group.clone(),
                items: Vec::new(),
            });
        }
        sec.groups.last_mut().unwrap().items.push(view(item));
    }
    LedgerView {
        contract: CONTRACT,
        title: page.title.clone(),
        waiting_for_you: page
            .items
            .iter()
            .filter(|i| waits_for_you(&i.parts))
            .map(view)
            .collect(),
        sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;

    const TEXT: &str = "# Ledger\n\n## Work\n\n### Build\n\n- L-1 | task | One.\n  waits: claude\n- L-2 | task | Two.\n  waits: you\n\n### Test\n\n- L-3 | task | Three.\n\n## Later\n\n- L-4 | idea | Four.\n";

    #[test]
    fn items_waiting_for_the_human_come_first_in_the_json() {
        let v = ledger_view(&parse("ledger.md", TEXT).unwrap());
        assert_eq!(v.waiting_for_you.len(), 1);
        assert_eq!(v.waiting_for_you[0].id, "L-2");
        let json = serde_json::to_string(&v).unwrap();
        let top = json.find("waiting_for_you").unwrap();
        assert!(top < json.find("sections").unwrap());
        assert!(json.starts_with("{\"contract\":\"ledger/1\""));
    }

    #[test]
    fn the_sections_and_groups_keep_the_order_of_the_file() {
        let v = ledger_view(&parse("ledger.md", TEXT).unwrap());
        let names: Vec<(&str, Vec<&str>)> = v
            .sections
            .iter()
            .map(|s| {
                (
                    s.name.as_str(),
                    s.groups.iter().map(|g| g.name.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            names,
            vec![("Work", vec!["Build", "Test"]), ("Later", vec![""])]
        );
        assert!(v.sections[0].groups[0].items[1].waits_for_you);
        assert!(!v.sections[0].groups[0].items[0].waits_for_you);
        assert_eq!(v.sections[0].groups[0].items[0].parts[0].0, "waits");
    }

    #[test]
    fn a_ledger_with_nothing_in_it_is_empty_not_wrong() {
        let v = ledger_view(&parse("ledger.md", "# Ledger\n").unwrap());
        assert!(v.waiting_for_you.is_empty() && v.sections.is_empty());
    }
}
