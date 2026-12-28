//! The page of a gate that shows a run moved from the old flow. What the human has to look at stands first, in sections
//! that the engine writes, and the texts they approved long ago stand folded under what keeps them. Whoever knows the old run
//! puts the records in this order ([`Arrange`]); this module lays them out for the page and knows no old run.

use super::pagedata::{Entry, Section};
use super::snapshot::render_item;
use crate::flow::page::{Item, Page};
use crate::strings::t;

/// The records of a moved run, in the order of their page.
#[derive(Default)]
pub struct Moved {
    /// The sections before the open list.
    pub first: Vec<Section>,
    /// The sections after the open list, most of them closed.
    pub last: Vec<Section>,
    /// The approved texts that the folds show ([`super::pagedata::GateData::texts`]).
    pub texts: Vec<(String, Vec<String>)>,
    /// The records without the items that stand in those sections.
    pub pages: Vec<Page>,
    /// What the human must know before they approve; empty when there is nothing.
    pub caution: String,
    /// The labels of the facts in these sections: the name of the part and its words.
    pub labels: Vec<(String, String)>,
}

/// Puts the records of a gate in the order of a moved run.
pub type Arrange<'a> = &'a dyn Fn(&[Page]) -> Moved;

/// The proposed rules, taken out of the open list into a section of their own. A yes to the gate leaves
/// them on the list, so they are answered first.
pub fn proposed_rules(open: &mut Vec<Entry>) -> Option<Section> {
    let is_one = |e: &Entry| crate::rulefiles::list::is_proposal(&e.id);
    let (mut rules, rest): (Vec<Entry>, Vec<Entry>) = open.drain(..).partition(is_one);
    *open = rest;
    rules.iter_mut().for_each(super::yes::mark_waiting);
    (!rules.is_empty()).then(|| Section {
        name: t("flowcmd.page.rules.title", &[]),
        note: t("flowcmd.page.rules.note", &[]),
        entries: rules,
        folded: false,
        face: String::new(),
    })
}

/// The records written out again, each as its name and its text.
pub fn texts_of(pages: &[Page]) -> Vec<(String, String)> {
    let texts = pages.iter().map(|p| (p.file.clone(), text_of(p)));
    texts.collect()
}

/// A record written out again from what was parsed, for the text form of the page data.
fn text_of(page: &Page) -> String {
    let mut out = format!("# {}\n\n", page.title);
    for (key, value) in &page.head {
        out.push_str(&head(key, value));
    }
    let items = |out: &mut String, section: &str, group: &str| {
        let here = |i: &&Item| i.section == section && i.group == group;
        page.items
            .iter()
            .filter(here)
            .for_each(|i| out.push_str(&with_code(i)));
    };
    let heading = |out: &mut String, sign: &str, name: &str, note: &str| {
        out.push_str(&format!("\n{sign} {name}\n"));
        if !note.is_empty() {
            out.push_str(&head("note", note));
        }
        out.push('\n');
    };
    items(&mut out, "", "");
    let mut written: Vec<&str> = Vec::new();
    for s in &page.sections {
        // Items name their section, so two sections of one name are written as one.
        if written.contains(&s.name.as_str()) {
            continue;
        }
        written.push(&s.name);
        heading(&mut out, "##", &s.name, &s.note);
        items(&mut out, &s.name, "");
        let mut groups: Vec<&str> = Vec::new();
        let same = page.sections.iter().filter(|x| x.name == s.name);
        for g in same.flat_map(|x| &x.groups) {
            if !groups.contains(&g.name.as_str()) {
                groups.push(&g.name);
                heading(&mut out, "###", &g.name, &g.note);
                items(&mut out, &s.name, &g.name);
            }
        }
    }
    out
}

/// A line that a record begins with its key.
fn head(key: &str, value: &str) -> String {
    format!("{key}: {value}\n")
}

/// The item as a record writes it, its code with the indentation that a part does not keep.
fn with_code(item: &Item) -> String {
    let mut item = item.clone();
    let mut code = item.code.iter();
    for (_, text) in item.parts.iter_mut().filter(|(name, _)| name == "code") {
        if let Some(whole) = code.next() {
            *text = match text.starts_with('\n') {
                true => format!("\n{whole}"),
                false => whole.clone(),
            };
        }
    }
    render_item(&item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::parse;

    #[test]
    fn a_record_written_out_again_reads_as_the_same_items() {
        let text = "# T\n\napprove: rule\n\n- N-0 | note | Loose.\n\n## A\nnote: Of A.\n\n- N-1 | promise | One.\n  code:\n    if a:\n        b\n  more: x\n    y\n### J-1 G\n- N-2 | rule | Two.\n\n## B\n\n## A\n\n- N-3 | rule | Three.\n";
        let page = parse("a.md", text).unwrap();
        let again = parse("a.md", &text_of(&page)).unwrap();
        let mut was = page.items.clone();
        let mut now = again.items.clone();
        for list in [&mut was, &mut now] {
            // Two sections of one name become one, so an item can stand at another place, under another note.
            for i in list.iter_mut() {
                i.line = 0;
                i.above = Default::default();
                i.beside = Default::default();
            }
            list.sort_by(|a, b| a.id.cmp(&b.id));
        }
        assert_eq!(was, now);
        assert_eq!(again.head, page.head);
        assert_eq!(again.sections[0].note, "Of A.");
    }
}
