//! The ledger and the state files of the jobs as data: the JSON of `bf ledger --json`. They are notes of a session, so
//! the reader is soft. It knows the record format and never stops: a line that has no form it knows stands as it was
//! written, in its place. The strict parser of [`crate::flow::page`] is for the records, where a line that dropped out
//! would hide a promise.

use crate::flow::page::id_ok;
use crate::standing::waiting::waits_for_you;
use serde::Serialize;

pub const CONTRACT: &str = "ledger/1";

/// The parts whose further lines are copied text, so that nothing in them is an item.
const COPIED_PARTS: [&str; 4] = ["code", "quote", "more", "steps"];

/// How many blanks a tab stands for in an indentation.
const TAB: usize = 4;

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct ItemView {
    /// Empty for an item that was written as a plain sentence.
    pub id: String,
    pub kind: String,
    pub sentence: String,
    /// Whether the part `waits` reads `you`.
    pub waits_for_you: bool,
    /// The parts in file order: name and text. A line under the item that is no `name: text` has no name.
    pub parts: Vec<(String, String)>,
    pub line: usize,
    /// The line is no item. It is the sentence here, as it was written.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub as_written: bool,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct GroupView {
    pub name: String,
    pub items: Vec<ItemView>,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct SectionView {
    pub name: String,
    /// How the section asks to be drawn, in the writer's word.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub draw: String,
    pub groups: Vec<GroupView>,
}

/// The fields are in the order they are printed: the items waiting for the human come before the sections.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LedgerView {
    pub contract: &'static str,
    pub title: String,
    /// The head lines in file order, keys in lower case.
    pub head: Vec<(String, String)>,
    pub waiting_for_you: Vec<ItemView>,
    pub sections: Vec<SectionView>,
}

/// The name and the value of a `name: value` line. An address is none.
fn pair(text: &str, longest: usize, more: &str) -> Option<(String, String)> {
    let (name, value) = text.split_once(':')?;
    let ok = name.len() <= longest
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
        && !value.starts_with("//");
    ok.then(|| (name.to_ascii_lowercase(), value.trim().to_string()))
}

/// The id, the kind and the sentence of a whole item line.
fn cells(rest: &str) -> Option<[&str; 3]> {
    let mut cells = rest.splitn(3, '|').map(str::trim);
    let all = [cells.next()?, cells.next()?, cells.next()?];
    (all.iter().all(|c| !c.is_empty()) && id_ok(all[0])).then_some(all)
}

fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| if c == '\t' { TAB } else { 1 })
        .sum()
}

#[derive(Default)]
struct Reader {
    title: String,
    head: Vec<(String, String)>,
    sections: Vec<SectionView>,
    /// Where the item stands that indented lines belong to: its section, group and place.
    current: Option<(usize, usize, usize)>,
    /// The indentation of the last part, which deeper lines go on with.
    open_part: Option<usize>,
    /// The line above belongs to an item.
    touches: bool,
}

impl Reader {
    fn place(&mut self, item: ItemView) -> (usize, usize, usize) {
        if self.sections.is_empty() {
            self.sections.push(SectionView::default());
        }
        let s = self.sections.len() - 1;
        let groups = &mut self.sections[s].groups;
        if groups.is_empty() {
            groups.push(GroupView::default());
        }
        let g = groups.len() - 1;
        groups[g].items.push(item);
        (s, g, groups[g].items.len() - 1)
    }

    fn item(&mut self, n: usize, rest: &str) {
        let [id, kind, sentence] = cells(rest).unwrap_or(["", "", rest.trim()]);
        let item = ItemView {
            id: id.to_string(),
            kind: kind.to_string(),
            sentence: sentence.to_string(),
            line: n,
            ..ItemView::default()
        };
        self.current = Some(self.place(item));
        self.open_part = None;
        self.touches = true;
    }

    /// A line that stands as it was written.
    fn loose(&mut self, n: usize, line: &str) {
        self.place(ItemView {
            sentence: line.to_string(),
            line: n,
            as_written: true,
            ..ItemView::default()
        });
    }

    fn line(&mut self, n: usize, line: &str) {
        let body = line.trim();
        let under_item = std::mem::take(&mut self.touches);
        if body.is_empty() {
            return;
        }
        match indent_of(line) {
            0 => self.at_the_edge(n, line, under_item),
            indent => self.indented(n, line, body, indent),
        }
    }

    fn at_the_edge(&mut self, n: usize, line: &str, under_item: bool) {
        let is_head = self.sections.is_empty();
        if let Some(name) = line.strip_prefix("# ") {
            if is_head && self.title.is_empty() {
                self.title = name.trim().to_string();
                return;
            }
        }
        if let Some(name) = line.strip_prefix("## ") {
            self.sections.push(SectionView {
                name: name.trim().to_string(),
                ..SectionView::default()
            });
            self.current = None;
            return;
        }
        if let Some(name) = line.strip_prefix("### ") {
            if self.sections.is_empty() {
                self.sections.push(SectionView::default());
            }
            let section = self.sections.last_mut();
            section.into_iter().for_each(|s| {
                s.groups.push(GroupView {
                    name: name.trim().to_string(),
                    ..GroupView::default()
                })
            });
            self.current = None;
            return;
        }
        if let Some(rest) = line.strip_prefix("- ") {
            return self.item(n, rest);
        }
        let pair = pair(line, usize::MAX, ".-");
        match (pair, self.sections.last_mut()) {
            (Some(pair), None) => return self.head.push(pair),
            // The first line of a section may say how it is drawn.
            (Some((key, how)), Some(s))
                if key == "draw" && s.groups.is_empty() && s.draw.is_empty() && !how.is_empty() =>
            {
                s.draw = how;
                return;
            }
            _ => {}
        }
        self.loose(n, line);
        // The sentence of the item went on at the left edge, and the parts below are still its own.
        if !under_item {
            self.current = None;
        }
    }

    fn indented(&mut self, n: usize, line: &str, body: &str, indent: usize) {
        let Some((s, g, i)) = self.current else {
            return match body.strip_prefix("- ") {
                Some(rest) => self.item(n, rest),
                None => self.loose(n, line),
            };
        };
        let parts = &mut self.sections[s].groups[g].items[i].parts;
        let last = parts.last_mut();
        let goes_on = last.filter(|_| self.open_part.is_some_and(|open| indent > open));
        let copied = goes_on
            .as_ref()
            .is_some_and(|(name, _)| COPIED_PARTS.contains(&name.as_str()));
        if let Some(rest) = body.strip_prefix("- ") {
            if !copied && cells(rest).is_some() {
                return self.item(n, rest);
            }
        }
        self.touches = true;
        if let Some((_, text)) = goes_on {
            text.push('\n');
            text.push_str(body);
            return;
        }
        let named = pair(body, 20, "-");
        parts.push(named.unwrap_or_else(|| (String::new(), body.to_string())));
        self.open_part = Some(indent);
    }
}

/// Read a ledger or a state file. Every line of it is somewhere in the answer.
pub fn read(text: &str) -> LedgerView {
    let mut reader = Reader::default();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, line) in text.lines().enumerate() {
        reader.line(i + 1, line.trim_end());
    }
    let mut waiting_for_you = Vec::new();
    for item in reader
        .sections
        .iter_mut()
        .flat_map(|s| &mut s.groups)
        .flat_map(|g| &mut g.items)
    {
        item.waits_for_you = waits_for_you(&item.parts);
        if item.waits_for_you {
            waiting_for_you.push(ItemView {
                id: item.id.clone(),
                kind: item.kind.clone(),
                sentence: item.sentence.clone(),
                parts: item.parts.clone(),
                ..*item
            });
        }
    }
    LedgerView {
        contract: CONTRACT,
        title: reader.title,
        head: reader.head,
        waiting_for_you,
        sections: reader.sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Ledger\n\n## Work\n\n### Build\n\n- L-1 | task | One.\n  waits: claude\n- L-2 | task | Two.\n  waits: you\n\n### Test\n\n- L-3 | task | Three.\n\n## Later\n\n- L-4 | idea | Four.\n";

    fn items(v: &LedgerView) -> Vec<&ItemView> {
        let groups = v.sections.iter().flat_map(|s| &s.groups);
        groups.flat_map(|g| &g.items).collect()
    }

    fn sentences(v: &LedgerView) -> Vec<(&str, bool)> {
        let items = items(v).into_iter();
        items.map(|i| (i.sentence.as_str(), i.as_written)).collect()
    }

    #[test]
    fn items_waiting_for_the_human_come_first_in_the_json() {
        let v = read(TEXT);
        assert_eq!(v.waiting_for_you.len(), 1);
        assert_eq!(v.waiting_for_you[0].id, "L-2");
        let json = serde_json::to_string(&v).unwrap();
        let top = json.find("waiting_for_you").unwrap();
        assert!(top < json.find("sections").unwrap());
        assert!(json.starts_with("{\"contract\":\"ledger/1\""));
    }

    #[test]
    fn the_sections_and_groups_keep_the_order_of_the_file() {
        let v = read(TEXT);
        let of = |s: &SectionView| s.groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
        let names: Vec<(&str, Vec<String>)> = v
            .sections
            .iter()
            .map(|s| (s.name.as_str(), of(s)))
            .collect();
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            names,
            [("Work", words(&["Build", "Test"])), ("Later", words(&[""]))]
        );
        assert!(v.sections[0].groups[0].items[1].waits_for_you);
        assert!(!v.sections[0].groups[0].items[0].waits_for_you);
        assert_eq!(v.sections[0].groups[0].items[0].parts[0].0, "waits");
    }

    #[test]
    fn a_ledger_with_nothing_in_it_is_empty_not_wrong() {
        let v = read("# Ledger\n");
        assert!(v.waiting_for_you.is_empty() && v.sections.is_empty());
    }

    #[test]
    fn the_head_lines_and_how_a_section_is_drawn_are_given() {
        let v = read("# T\nNow: Reading.\nprogress: 3 of 7\n\n## Done\ndraw: folded\n- One.\n");
        let pair = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(
            v.head,
            [pair("now", "Reading."), pair("progress", "3 of 7")]
        );
        assert_eq!(v.sections[0].draw, "folded");
        assert_eq!(sentences(&v), [("One.", false)]);
    }

    #[test]
    fn a_line_without_a_known_form_stands_as_written_in_its_place() {
        let v = read(
            "# T\n\nThree evenings a week.\n\n## Questions\n- Q-1 | question | One?\n- Q-2 | Two?\nA-3 | x | Three?\n\
             \tstate: open\n- Four?\nand more\n  state: late\n-\nftp://example.org/a\n",
        );
        assert_eq!(
            sentences(&v),
            [
                ("Three evenings a week.", true),
                ("One?", false),
                ("Q-2 | Two?", false),
                ("A-3 | x | Three?", true),
                ("Four?", false),
                ("and more", true),
                ("-", true),
                ("ftp://example.org/a", true),
            ]
        );
        // The part below a sentence that went on at the left edge is still the item's.
        assert_eq!(items(&v)[4].parts[0].1, "late");
        assert_eq!(items(&v)[2].parts[0].1, "open");
    }

    #[test]
    fn an_indented_item_is_an_item_and_copied_text_is_not() {
        let v = read("## S\n- A-1 | t | One.\n  quote: Said:\n    - B-1 | t | Not one.\n  - A-2 | t | Two.\n");
        assert_eq!(sentences(&v), [("One.", false), ("Two.", false)]);
        assert!(items(&v)[0].parts[0].1.contains("Not one."));
    }

    /// No word of a file is lost, whatever stands beside what.
    #[test]
    fn every_word_of_a_file_is_in_the_answer() {
        let shapes = [
            "# {}",
            "## {}",
            "### {}",
            "- {}",
            "- A-1 | t | {}",
            "- | {}",
            "A-1 | t | {}",
            "{}",
            "now: {}",
            "draw: {}",
            "  state: {}",
            "  {}",
            "\t{}",
            "    - {}",
            "  - A-1 | t | {}",
            "  code: {}",
            "",
        ];
        let words = ["first", "second", "third", "fourth"];
        for n in 0..shapes.len().pow(4) {
            let shape = |i: usize| shapes[n / shapes.len().pow(i as u32) % shapes.len()];
            let line = |(i, word): (usize, &&str)| shape(i).replace("{}", word);
            let text: Vec<String> = words.iter().enumerate().map(line).collect();
            let v = read(&text.join("\n"));
            let mut said = vec![v.title.clone()];
            said.extend(v.head.iter().map(|(_, value)| value.clone()));
            for s in &v.sections {
                said.extend([s.name.clone(), s.draw.clone()]);
                said.extend(s.groups.iter().map(|g| g.name.clone()));
            }
            for i in items(&v) {
                said.push(i.sentence.clone());
                said.extend(i.parts.iter().map(|(_, text)| text.clone()));
            }
            let said = said.join("\n");
            for (i, word) in words.iter().enumerate() {
                assert!(
                    shape(i).is_empty() || said.contains(word),
                    "{text:?} lost {word}: {said}"
                );
            }
        }
    }
}
