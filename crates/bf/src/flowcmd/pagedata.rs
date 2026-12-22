//! The page data of a gate: the records as given, and the engine's own section with the open list.
//!
//! The page is built from this file with the template of the pages, so the page and the snapshot of the
//! gate say the same. The engine writes it again whenever a gate is opened; a session never edits it.
//! The words of the section come from the strings, none from here.

use crate::strings::t;
use std::collections::BTreeSet;

/// One line of the open list or of the notes: an entry with its facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// `change`, `decision`, `policy`, `fix` or `note`: free for the template, a mark of how to read it.
    pub kind: String,
    pub sentence: String,
    /// Parts in order: `was`, `now`, `why`, `who`, `undo`, `cost` and the like. Empty text is left out.
    pub parts: Vec<(String, String)>,
}

/// What the page data of a gate holds.
pub struct GateData<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub round: u64,
    /// The records as given: (file name, text).
    pub records: &'a [(String, String)],
    pub open: &'a [Entry],
    pub notes: &'a [Entry],
}

/// The text of a record from its first section or item on: its title and head lines are the page's own.
pub fn body(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.starts_with("## ") || l.starts_with("### ") || is_item_line(l))
        .unwrap_or(lines.len());
    lines[start..].join("\n")
}

fn is_item_line(line: &str) -> bool {
    line.strip_prefix("- ")
        .is_some_and(|r| r.splitn(3, '|').count() == 3)
}

/// The kinds the head line `approve:` of a record names.
fn approve_kinds(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with("## ") || is_item_line(line) {
            break;
        }
        if let Some(rest) = line.strip_prefix("approve:") {
            out.extend(
                rest.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
    }
    out
}

fn entry(out: &mut String, e: &Entry) {
    out.push_str(&format!("- {} | {} | {}\n", e.id, e.kind, e.sentence));
    for (name, text) in &e.parts {
        if text.trim().is_empty() {
            continue;
        }
        let mut lines = text.split('\n');
        out.push_str(&format!("  {name}: {}\n", lines.next().unwrap_or("")));
        for more in lines {
            out.push_str(&format!("    {more}\n"));
        }
    }
}

/// The page data of a gate as text of the record format.
pub fn render(g: &GateData) -> String {
    let round = g.round.to_string();
    let vals = [
        ("name", g.name),
        ("kind", g.kind),
        ("round", round.as_str()),
    ];
    let mut out = format!("# {}\n\n", t("flowcmd.page.title", &vals));
    out.push_str(&format!("version: {}\n", g.round));
    out.push_str(&format!("name: gate-{}\n", g.name));
    let kinds: BTreeSet<String> = g
        .records
        .iter()
        .flat_map(|(_, text)| approve_kinds(text))
        .collect();
    if !kinds.is_empty() {
        out.push_str(&format!(
            "approve: {}\n",
            kinds.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    out.push_str(&format!("intro: {}\n", t("flowcmd.page.intro", &vals)));
    out.push_str(&format!(
        "gate-question: {}\n",
        t("flowcmd.page.question", &vals)
    ));
    for f in ["was", "now", "why", "who", "cost"] {
        out.push_str(&format!(
            "fact.{f}: {}\n",
            t(&format!("flowcmd.page.fact.{f}"), &[])
        ));
    }
    for (_, text) in g.records {
        let b = body(text);
        if !b.trim().is_empty() {
            out.push('\n');
            out.push_str(b.trim_end());
            out.push('\n');
        }
    }
    out.push_str(&format!("\n## {}\n", t("flowcmd.page.open.title", &[])));
    let note = if g.open.is_empty() {
        t("flowcmd.page.open.none", &[])
    } else {
        t("flowcmd.page.open.note", &[])
    };
    out.push_str(&format!("note: {note}\n\n"));
    for e in g.open {
        entry(&mut out, e);
    }
    if !g.notes.is_empty() {
        out.push_str(&format!("\n## {}\n", t("flowcmd.page.notes.title", &[])));
        out.push_str(&format!("note: {}\n\n", t("flowcmd.page.notes.note", &[])));
        for e in g.notes {
            entry(&mut out, e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::{parse, promise_set};

    const REC: &str = "# Design\n\nversion: 3\napprove: rule\n\n## Requirements\nnote: What it must do.\n\n- N-1 | promise | One.\n  more: detail\n- N-2 | rule | Two.\n";
    const REC2: &str = "# More\n\n- N-5 | promise | Five.\n";

    fn records() -> Vec<(String, String)> {
        vec![
            ("design.md".into(), REC.into()),
            ("more.md".into(), REC2.into()),
        ]
    }

    fn change() -> Entry {
        Entry {
            id: "chg-N-1".into(),
            kind: "change".into(),
            sentence: "N-1 now says something else.".into(),
            parts: vec![
                ("was".into(), "One.\nmore: detail".into()),
                ("now".into(), "One, differently.".into()),
                ("undo".into(), "".into()),
                ("cost".into(), "an hour".into()),
            ],
        }
    }

    #[test]
    fn the_page_data_parses_and_holds_the_same_promises_as_the_records() {
        let recs = records();
        let g = GateData {
            name: "d1",
            kind: "design",
            round: 2,
            records: &recs,
            open: &[change()],
            notes: &[],
        };
        let text = render(&g);
        let page = parse("gate-d1.md", &text).unwrap();
        let from_page = promise_set(std::slice::from_ref(&page)).unwrap();
        let from_records =
            promise_set(&[parse("a", REC).unwrap(), parse("b", REC2).unwrap()]).unwrap();
        let ids = |s: &[crate::flow::fingerprint::Promise]| {
            s.iter()
                .map(|p| (p.id.clone(), p.fp.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&from_page), ids(&from_records));
        assert_eq!(page.title, "Gate d1");
        assert!(page.head.contains(&("version".into(), "2".into())));
        assert!(page.head.contains(&("approve".into(), "rule".into())));
    }

    #[test]
    fn the_open_list_is_a_section_with_each_entry_and_its_facts() {
        let recs = records();
        let g = GateData {
            name: "d1",
            kind: "design",
            round: 1,
            records: &recs,
            open: &[change()],
            notes: &[],
        };
        let page = parse("g.md", &render(&g)).unwrap();
        let e = page.items.iter().find(|i| i.id == "chg-N-1").unwrap();
        assert_eq!(e.section, "Open list");
        assert_eq!(e.kind, "change");
        let part = |n: &str| e.parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        assert_eq!(part("was").unwrap(), "One.\nmore: detail");
        assert_eq!(part("cost").unwrap(), "an hour");
        assert_eq!(part("undo"), None, "an empty part is left out");
    }

    #[test]
    fn an_empty_open_list_says_so_and_the_notes_come_behind_it() {
        let recs = records();
        let note = Entry {
            id: "fix-N-2".into(),
            kind: "fix".into(),
            sentence: "A clearer sentence.".into(),
            parts: vec![],
        };
        let g = GateData {
            name: "d1",
            kind: "look",
            round: 1,
            records: &recs,
            open: &[],
            notes: &[note],
        };
        let text = render(&g);
        assert!(text.contains("note: Nothing waits for your word."));
        let page = parse("g.md", &text).unwrap();
        let n = page.items.iter().find(|i| i.id == "fix-N-2").unwrap();
        assert_eq!(n.section, "Notes");
    }

    #[test]
    fn a_record_gives_its_sections_and_not_its_title_or_head() {
        let b = body(REC);
        assert!(b.starts_with("## Requirements"));
        assert!(!b.contains("# Design"));
        assert_eq!(body(REC2), "- N-5 | promise | Five.");
    }
}
