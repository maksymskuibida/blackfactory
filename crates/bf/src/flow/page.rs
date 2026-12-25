//! The parser of the record format. One text format serves the records, the page data and the ledger of an
//! intent: a title, head lines (`key: value`), `## section`, `### group`, and items written as
//! `- ID | kind | One sentence.` with indented parts (`name: text`) under them. The page template reads the
//! same files, so a record can be shown as a page as it is.
//!
//! The parser is lenient on purpose, because the shape of a record is Claude's to choose:
//! - Sections, groups, kinds and part names are free, and a part it does not know is kept as text.
//! - A line under an item that is not `name: text` is kept as a part with no name, so no word of an item
//!   is lost and the fingerprint still covers it.
//! - Prose lines outside items are ignored.
//!
//! It stops only where silence would hide a promise or words of one:
//! - a tab in the indentation;
//! - a line that looks like an item (`- ` or two bars) but lacks its dash, an id, a kind or a sentence; before
//!   the first section, where a plain bullet is prose, only a `- ` line that holds a bar or a line with two bars
//!   that is no head line;
//! - an indented `- ID | kind | ...`, outside the parts whose text is copied from elsewhere
//!   ([`COPIED_PARTS`]);
//! - an item's words that stand outside it: a line at the left edge right under the item's lines, and an
//!   indented `name: text` below a line at the left edge, whose item is missing;
//! - an id the page cannot be marked by.
//!
//! The lines under the head line `changes:` are text and never stop it.
//!
//! The stop is an input error that names the file and the line; it is not a rule of the flow.
//!
//! A promise is an item of kind `promise`, or of a kind that the head line `approve:` names. Its id is
//! unique across the records of an intent ([`promise_set`]).

use super::above::Loose;
use super::fingerprint::{self, Promise};
use std::collections::HashMap;
use std::sync::Arc;

/// The longest id, and what an id may hold: a mark is stored in a document named after the item.
pub const ID_MAX: usize = 80;

/// The kind of item that is a promise without being named by `approve:`.
pub const PROMISE_KIND: &str = "promise";

/// The parts whose further lines are copied text and may hold anything, a line that looks like an item too.
const COPIED_PARTS: [&str; 4] = ["code", "quote", "more", "steps"];

/// One item: `- ID | kind | Sentence.` and what is indented under it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub sentence: String,
    /// The parts under the item in file order: lower-case name and text. A line that is no `name: text` is a
    /// part with the name `""`. Lines indented deeper than a part continue it, joined by a line break.
    pub parts: Vec<(String, String)>,
    /// The text of each `code` part with its line breaks and indentation, in order. The part of that name holds
    /// the same words trimmed, which is what the fingerprint covers.
    pub code: Vec<String>,
    /// The line of the item in its file, counted from one.
    pub line: usize,
    /// The `##` section and the `###` group the item stands in, as written (empty before the first).
    pub section: String,
    pub group: String,
    /// For a promise, everything that a reader of the file sees standing over it, as written ([`super::above`]). No fingerprint
    /// covers it.
    pub above: Arc<Vec<Arc<str>>>,
    /// For a promise, the lines of the items that are no promise and stand after it, before the next one.
    pub beside: Vec<Loose>,
}

/// A `##` section or a `###` group of a file: its heading as written and its note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heading {
    pub name: String,
    pub note: String,
    /// The line of the heading in its file, counted from one.
    pub line: usize,
    /// The groups of a section, in order. A group holds none.
    pub groups: Vec<Heading>,
}

/// One parsed file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub file: String,
    pub title: String,
    /// The head lines in file order, keys in lower case; what follows `string.` stays as written.
    pub head: Vec<(String, String)>,
    /// The lines under `changes:`, in order.
    pub changes: Vec<String>,
    /// The sections in file order, also one that holds no item.
    pub sections: Vec<Heading>,
    pub items: Vec<Item>,
    /// Every line that belongs to no promise and is no field, in order.
    pub loose: Vec<Loose>,
}

/// What stopped a command. The commands turn it into words (the strings files); this module holds none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A tab in the indentation of a line.
    TabIndent,
    /// A line that looks like an item but lacks an id, a kind or a sentence.
    BadItemLine { text: String },
    /// An indented line that looks like an item. It would be read as text of the item above it.
    IndentedItem { text: String },
    /// A line that belongs to an item but stands outside it: the end of a sentence at the left edge, or an
    /// indented part below such a line.
    CutOff { text: String },
    /// An id the page cannot be marked by.
    BadId { id: String },
    /// An id that is used twice (the second place is the error, the first is named).
    DuplicateId {
        id: String,
        first_file: String,
        first_line: usize,
    },
}

/// A parse stopped: the file and the line it stopped at, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub file: String,
    pub line: usize,
    pub fault: Fault,
}

/// Whether an id is one a mark can be stored under: one to 80 characters, starting with a letter or a
/// digit, then letters, digits and `_ - . ~ : @ +`.
pub fn id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    id.len() <= ID_MAX
        && first.is_ascii_alphanumeric()
        && chars.all(|c| c.is_ascii_alphanumeric() || "_-.~:@+".contains(c))
}

/// The name of a part line (`quote: ...`): a lower-case letter, then letters, digits and dashes, at most
/// 20 characters, then a colon. Returns the name and the text after the colon.
fn part_of(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once(':')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    let ok = first.is_ascii_lowercase()
        && name.len() <= 20
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then_some((name, rest.trim()))
}

/// The start of a head line that sets a word of the page. The keys after it are written in both cases.
const STRING_KEY: &str = "string.";

/// The part whose lines keep their indentation.
const CODE: &str = "code";

/// The key of a head line (`approve: rule`): a letter, then letters, digits, dots and dashes.
fn head_of(text: &str) -> Option<(String, &str)> {
    let (key, rest) = text.split_once(':')?;
    let mut chars = key.chars();
    let first = chars.next()?;
    let ok = first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then(|| {
        let mut low = key.to_ascii_lowercase();
        if low.starts_with(STRING_KEY) {
            low = [STRING_KEY, &key[STRING_KEY.len()..]].concat();
        }
        (low, rest.trim())
    })
}

/// Adds a note to the ones a heading holds.
fn add_note(to: &mut String, note: &str) {
    if !to.is_empty() {
        to.push(' ');
    }
    to.push_str(note);
}

/// Parse one file. `file` is only a name for the errors.
pub fn parse(file: &str, text: &str) -> Result<Page, ParseError> {
    let mut reader = Reader {
        page: Page {
            file: file.to_string(),
            ..Page::default()
        },
        ..Reader::default()
    };
    for (i, raw) in text.split('\n').enumerate() {
        let line = i + 1;
        reader
            .line(line, raw.trim_end())
            .map_err(|fault| ParseError {
                file: file.to_string(),
                line,
                fault,
            })?;
    }
    Ok(super::above::note(reader.page, text))
}

/// The page as far as it was read, and where in it the next line stands.
#[derive(Default)]
struct Reader {
    page: Page,
    in_section: bool,
    in_changes: bool,
    section: String,
    group: String,
    /// The item that indented lines belong to.
    current: Option<usize>,
    /// The part that deeper lines continue, and the indentation of that part's line.
    open_part: Option<usize>,
    open_indent: usize,
    /// Inside a `code` part: the indentation of its first deeper line, and the empty lines since the last one.
    code_base: Option<usize>,
    blanks: usize,
    /// The line above belongs to an item, so a left-edge line right under it goes on with the item's words.
    touches_item: bool,
    /// A line of prose stands at the left edge since the last heading or item: an indented `name: text` below it
    /// is a part whose item is missing.
    under_prose: bool,
}

impl Reader {
    /// Read one line, without the blanks at its end.
    fn line(&mut self, n: usize, line: &str) -> Result<(), Fault> {
        if line.trim().is_empty() {
            self.in_changes = false;
            self.blanks += 1;
            self.touches_item = false;
            return Ok(());
        }
        let gap = std::mem::take(&mut self.blanks);
        let under_item = std::mem::take(&mut self.touches_item);
        let indent = line.len() - line.trim_start_matches(' ').len();
        let body = line.trim();
        if line[indent..].starts_with('\t') {
            return Err(Fault::TabIndent);
        }
        if indent > 0 {
            return self.indented(line, indent, gap);
        }
        if self.heading(n, body) {
            return Ok(());
        }
        match body.strip_prefix("- ") {
            Some(rest) => self.bullet(n, body, rest),
            None => self.prose(body, under_item),
        }
    }

    /// No item and no prose stands above any more.
    fn starts_anew(&mut self) {
        self.current = None;
        self.open_part = None;
        self.under_prose = false;
    }

    /// Whether the line is the title of the page or the heading of a section or a group.
    fn heading(&mut self, n: usize, body: &str) -> bool {
        if let Some(t) = body.strip_prefix("# ") {
            let is_title = self.page.title.is_empty() && !self.in_section;
            if is_title {
                self.page.title = t.trim().to_string();
            }
            return is_title;
        }
        let of = |name: &str| Heading {
            name: name.trim().to_string(),
            line: n,
            ..Heading::default()
        };
        if let Some(g) = body.strip_prefix("### ") {
            self.group = g.trim().to_string();
            if let Some(s) = self.page.sections.last_mut() {
                s.groups.push(of(g));
            }
        } else if let Some(sec) = body.strip_prefix("## ") {
            self.in_section = true;
            self.section = sec.trim().to_string();
            self.page.sections.push(of(sec));
            self.group.clear();
            self.in_changes = false;
        } else {
            return false;
        }
        self.starts_anew();
        true
    }

    /// A line at the left edge with a dash: an item, or a line of the changes.
    fn bullet(&mut self, n: usize, body: &str, rest: &str) -> Result<(), Fault> {
        if !self.in_section && self.in_changes {
            self.page.changes.push(rest.trim().to_string());
            return Ok(());
        }
        let cells: Vec<&str> = rest.splitn(3, '|').map(str::trim).collect();
        if cells.len() == 3 && cells.iter().all(|c| !c.is_empty()) {
            if !id_ok(cells[0]) {
                let id = cells[0].to_string();
                return Err(Fault::BadId { id });
            }
            self.page.items.push(Item {
                id: cells[0].to_string(),
                kind: cells[1].to_string(),
                sentence: cells[2].to_string(),
                line: n,
                section: self.section.clone(),
                group: self.group.clone(),
                ..Item::default()
            });
            self.starts_anew();
            self.current = Some(self.page.items.len() - 1);
            self.touches_item = true;
            return Ok(());
        }
        // Before the first section a plain bullet is prose, and one with a bar is an item cut short.
        if self.in_section || rest.contains('|') {
            return Err(Fault::BadItemLine { text: clip(body) });
        }
        Ok(())
    }

    /// Any other line at the left edge: a line of the head, a note under a heading, or prose.
    fn prose(&mut self, body: &str, under_item: bool) -> Result<(), Fault> {
        let no_head = !self.in_changes && head_of(body).is_none();
        if body.matches('|').count() >= 2 && (self.in_section || no_head) {
            // An item whose dash was forgotten would drop out of the promise set without a word.
            return Err(Fault::BadItemLine { text: clip(body) });
        }
        if !self.in_section {
            if let Some((key, val)) = head_of(body) {
                self.in_changes = key == "changes";
                if !(self.in_changes && val.is_empty()) {
                    self.page.head.push((key, val.to_string()));
                }
            }
        }
        if under_item {
            return Err(Fault::CutOff { text: clip(body) });
        }
        // A note right under a heading belongs to the heading.
        let note = body.strip_prefix("note:");
        if let Some(note) = note.filter(|_| self.current.is_none()) {
            if let Some(s) = self.page.sections.last_mut() {
                let to = match s.groups.last_mut() {
                    Some(g) => &mut g.note,
                    None => &mut s.note,
                };
                add_note(to, note.trim());
            }
        }
        // Anything else at the left edge is prose of the record and belongs to no item.
        self.starts_anew();
        self.under_prose = self.in_section || !self.page.items.is_empty();
        Ok(())
    }

    /// An indented line: a part of the item above, or more text for the part above.
    fn indented(&mut self, line: &str, indent: usize, gap: usize) -> Result<(), Fault> {
        let body = line.trim();
        let deeper = self.open_part.filter(|_| indent > self.open_indent);
        let copied = deeper.is_some_and(|p| {
            let item = self.current.map(|c| &self.page.items[c]);
            item.is_some_and(|i| COPIED_PARTS.contains(&i.parts[p].0.as_str()))
        });
        let change_line = self.in_changes && !self.in_section;
        if !copied && !change_line && body.starts_with("- ") && body.matches('|').count() >= 2 {
            return Err(Fault::IndentedItem { text: clip(body) });
        }
        let Some(item) = self.current.map(|c| &mut self.page.items[c]) else {
            if self.under_prose && part_of(body).is_some() {
                return Err(Fault::CutOff { text: clip(body) });
            }
            return Ok(());
        };
        self.touches_item = true;
        if let Some(p) = deeper {
            let (name, text) = &mut item.parts[p];
            text.push('\n');
            text.push_str(body);
            if name == CODE {
                let from = *self.code_base.get_or_insert(indent);
                if let Some(code) = item.code.last_mut() {
                    if !code.is_empty() {
                        code.push_str(&"\n".repeat(gap + 1));
                    }
                    code.push_str(&line[from.min(indent)..]);
                }
            }
            return Ok(());
        }
        match part_of(body) {
            Some((name, val)) => {
                if name == CODE {
                    item.code.push(val.to_string());
                    self.code_base = None;
                }
                item.parts.push((name.to_string(), val.to_string()));
            }
            None => item.parts.push((String::new(), body.to_string())),
        }
        self.open_part = Some(item.parts.len() - 1);
        self.open_indent = indent;
        Ok(())
    }
}

fn clip(text: &str) -> String {
    text.chars().take(80).collect()
}

impl Page {
    /// The kinds that the head line `approve:` names, in lower case.
    pub(super) fn approved_kinds(&self) -> Vec<String> {
        self.head
            .iter()
            .filter(|(k, _)| k == "approve")
            .flat_map(|(_, v)| v.split(',').map(|s| s.trim().to_ascii_lowercase()))
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// The items that are promises: kind `promise`, or a kind that `approve:` names.
    pub fn promises(&self) -> Vec<&Item> {
        let named = self.approved_kinds();
        self.items
            .iter()
            .filter(|it| is_promise(it, &named))
            .collect()
    }
}

pub(super) fn is_promise(item: &Item, named: &[String]) -> bool {
    let kind = item.kind.to_ascii_lowercase();
    kind == PROMISE_KIND || named.contains(&kind)
}

/// The promise set of the records: every promise of every page with its fingerprint, sorted by id. An id is
/// unique in the intent, whatever the kind of its item: one that stands twice is an error (the later place is
/// named, with the first). A mark and a page name an item by its id alone.
pub fn promise_set(pages: &[Page]) -> Result<Vec<Promise>, ParseError> {
    let mut seen: HashMap<&str, (&str, usize)> = HashMap::new();
    let mut out: Vec<Promise> = Vec::new();
    for page in pages {
        let named = page.approved_kinds();
        for item in &page.items {
            if let Some(&(file, line)) = seen.get(item.id.as_str()) {
                return Err(ParseError {
                    file: page.file.clone(),
                    line: item.line,
                    fault: Fault::DuplicateId {
                        id: item.id.clone(),
                        first_file: file.to_string(),
                        first_line: line,
                    },
                });
            }
            seen.insert(&item.id, (&page.file, item.line));
            if is_promise(item, &named) {
                out.push(Promise {
                    id: item.id.clone(),
                    fp: fingerprint::fingerprint(item),
                    text: item.sentence.clone(),
                    file: page.file.clone(),
                    line: item.line,
                });
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Title\n\nversion: 2\napprove: rule, Behaviour\nchanges:\n- N-9 | promise | A change line, not an item.\n\n## 1. First\nnote: A note.\n\nSome prose that belongs to no item.\n\n### J-1 Group\n\n- N-1 | promise | One.\n  quote: the words\n    that go on\n  more: detail\n  free text with no name\n- N-2 | rule | Two.\n- N-3 | behaviour | Three, named by approve.\n- N-4 | context | Four.\n\n## 2. Second\n- N-5 | promise | Five | with a bar.\n";

    #[test]
    fn notes_change_lines_and_the_indentation_of_code_are_kept() {
        let p = parse("a.md", SAMPLE).unwrap();
        assert_eq!(p.changes, ["N-9 | promise | A change line, not an item."]);
        assert_eq!(p.sections[0].note, "A note.");
        assert_eq!(p.sections[0].groups[0].name, "J-1 Group");
        let text = "# T\nstring.whyAsk: Why?\n\n## S\n### G\nnote: Of the group.\n- N-1 | promise | One.\n  code:\n    if a:\n        b\n\n    c\n  link: a | A\n  link: b | B\n\n## Empty\nnote: Nothing yet.\n";
        let p = parse("a.md", text).unwrap();
        assert_eq!(p.head, [("string.whyAsk".to_string(), "Why?".to_string())]);
        assert_eq!(p.sections[0].groups[0].note, "Of the group.");
        assert_eq!(p.sections[1].name, "Empty");
        assert_eq!(p.items[0].code, ["if a:\n    b\n\nc"]);
        assert_eq!(p.items[0].parts[0].1, "\nif a:\nb\nc");
    }

    #[test]
    fn a_page_is_read_into_head_items_and_parts() {
        let p = parse("a.md", SAMPLE).unwrap();
        assert_eq!(p.title, "Title");
        assert_eq!(
            p.head,
            vec![
                ("version".into(), "2".into()),
                ("approve".into(), "rule, Behaviour".into())
            ]
        );
        let ids: Vec<&str> = p.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["N-1", "N-2", "N-3", "N-4", "N-5"]);
        let n1 = &p.items[0];
        assert_eq!(
            (n1.section.as_str(), n1.group.as_str(), n1.line),
            ("1. First", "J-1 Group", 15)
        );
        assert_eq!(
            n1.parts[0],
            ("quote".to_string(), "the words\nthat go on".to_string())
        );
        assert_eq!(n1.parts[1], ("more".to_string(), "detail".to_string()));
        assert_eq!(
            n1.parts[2],
            (String::new(), "free text with no name".to_string())
        );
        assert_eq!(p.items[4].sentence, "Five | with a bar.");
        assert_eq!(p.items[4].section, "2. Second");
    }

    #[test]
    fn promises_are_the_kind_promise_and_the_kinds_approve_names() {
        let p = parse("a.md", SAMPLE).unwrap();
        let ids: Vec<&str> = p.promises().iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["N-1", "N-2", "N-3", "N-5"]);
    }

    #[test]
    fn a_line_that_looks_like_an_item_but_lacks_a_part_stops_the_parse() {
        let e = parse("r.md", "## S\n- N-1 | promise\n").unwrap_err();
        assert_eq!((e.file.as_str(), e.line), ("r.md", 2));
        assert!(matches!(e.fault, Fault::BadItemLine { .. }));
        let e = parse("r.md", "## S\n- N-1 | promise |  \n").unwrap_err();
        assert!(matches!(e.fault, Fault::BadItemLine { .. }));
        // A forgotten dash would drop a promise without a word, so it stops too.
        let e = parse("r.md", "## S\n\nN-1 | promise | The dash is missing.\n").unwrap_err();
        assert_eq!(e.line, 3);
        assert!(matches!(e.fault, Fault::BadItemLine { .. }));
        // Before the first section a plain bullet is only prose.
        assert!(parse("r.md", "# T\n- a bullet\n## S\n").is_ok());
    }

    #[test]
    fn a_tab_and_a_bad_id_stop_the_parse() {
        let e = parse("r.md", "## S\n- N-1 | promise | x\n\tquote: y\n").unwrap_err();
        assert_eq!((e.line, e.fault), (3, Fault::TabIndent));
        for bad in ["-N", "a b", "x/y", &"a".repeat(81)] {
            let e = parse("r.md", &format!("## S\n- {bad} | promise | x\n")).unwrap_err();
            assert!(matches!(e.fault, Fault::BadId { .. }), "{bad}");
        }
        for good in ["N-1", "J-1.2", "a:b@c+d~e_f", &"a".repeat(80)] {
            assert!(
                parse("r.md", &format!("## S\n- {good} | promise | x\n")).is_ok(),
                "{good}"
            );
        }
    }

    #[test]
    fn indented_lines_under_no_item_are_ignored_and_a_heading_ends_an_item() {
        let p = parse(
            "r.md",
            "## S\n  stray\n- A | promise | x\n### G\n  late line\n- B | promise | y\n",
        )
        .unwrap();
        assert!(p.items[0].parts.is_empty());
        assert!(p.items[1].parts.is_empty());
    }

    /// The line a text stops at, with the fault.
    fn stops(text: &str) -> (usize, Fault) {
        let e = parse("r.md", text).expect_err(text);
        (e.line, e.fault)
    }

    #[test]
    fn an_indented_item_stops_the_parse_outside_copied_text() {
        let item = "- N-2 | promise | Two.";
        for text in [
            format!("## S\n- N-1 | promise | One.\n  {item}\n"),
            format!("## S\n- N-1 | promise | One.\n  when: Friday\n    {item}\n"),
            format!("## S\n- N-1 | promise | One.\n  quote: words\n  {item}\n"),
            format!("## S\n### G\n  {item}\n"),
            format!("# T\n  {item}\n## S\n"),
        ] {
            let (_, fault) = stops(&text);
            assert!(matches!(fault, Fault::IndentedItem { .. }), "{text}");
        }
        for part in COPIED_PARTS {
            let text = format!("## S\n- N-1 | promise | One.\n  {part}: x\n    {item}\n");
            let p = parse("r.md", &text).expect(part);
            assert_eq!(p.items[0].parts[0].1, format!("x\n{item}"));
        }
        // A bullet with fewer bars is text of the item.
        assert!(parse("r.md", "## S\n- N-1 | promise | One.\n  - a | b\n").is_ok());
    }

    #[test]
    fn words_of_an_item_at_the_left_edge_stop_the_parse() {
        // The end of the sentence, and the end of a part.
        let (line, fault) = stops("## S\n- N-1 | promise | One that\ngoes on.\n  quote: q\n");
        assert_eq!(line, 3);
        assert!(matches!(fault, Fault::CutOff { .. }));
        let (line, _) = stops("## S\n- N-1 | promise | One.\n  more: a\nb\n");
        assert_eq!(line, 4);
        // A part below a paragraph that ended the item. Other indented words belong to the paragraph.
        let (line, fault) = stops("## S\n- N-1 | promise | One.\n\nProse.\n  quote: q\n");
        assert_eq!(line, 5);
        assert!(matches!(fault, Fault::CutOff { .. }));
        let list = "## S\n- N-1 | promise | One.\n\nThese hold:\n  - a list\n  - of prose\n";
        assert!(parse("r.md", list).unwrap().items[0].parts.is_empty());
        // A part below prose with no item at all: its item is missing.
        assert_eq!(stops("## S\nN-1 One.\n  quote: q\n").0, 3);
        // Prose after an empty line, and prose with its own indented words, stay prose.
        assert!(parse("r.md", "## S\n- N-1 | promise | One.\n\nProse.\n").is_ok());
        assert!(parse("r.md", "## S\nProse.\n  more words\n").is_ok());
        // A heading or an item starts over.
        assert!(parse(
            "r.md",
            "## S\nProse.\n\n- N-1 | promise | One.\n  quote: q\n"
        )
        .is_ok());
    }

    #[test]
    fn an_item_cut_short_before_the_first_section_stops_the_parse() {
        let (line, fault) = stops("# T\n- N-3 | promise\n## S\n");
        assert_eq!(line, 2);
        assert!(matches!(fault, Fault::BadItemLine { .. }));
        // A forgotten dash, with parts below it or without.
        for text in [
            "# T\nN-1 | promise | One.\n",
            "N-1 | promise | One: two.\n  quote: q\n## S\n",
        ] {
            assert!(matches!(stops(text).1, Fault::BadItemLine { .. }), "{text}");
        }
        // A head line may hold bars, and in the list of changes every line is text.
        for text in [
            "# T\noptions: a | b | c\n## S\n",
            "# T\nchanges:\n- N-3 | reworded\n  - N-4 | promise | gone\nN-5 | promise | moved\n\n## S\n",
        ] {
            assert!(parse("r.md", text).is_ok(), "{text}");
        }
    }

    #[test]
    fn an_id_that_stands_twice_is_an_error_for_every_kind() {
        let a = parse("a.md", "## S\n- C-1 | context | x\n").unwrap();
        let b = parse("b.md", "## S\n\n- C-1 | note | y\n").unwrap();
        let e = promise_set(&[a.clone(), b]).unwrap_err();
        assert_eq!((e.file.as_str(), e.line), ("b.md", 3));
        assert!(matches!(e.fault, Fault::DuplicateId { first_line: 2, .. }));
        let twice = parse("a.md", "## S\n- C-1 | context | x\n- C-1 | context | x\n").unwrap();
        assert_eq!(promise_set(&[twice]).unwrap_err().line, 3);
        assert!(promise_set(&[a]).unwrap().is_empty());
    }

    #[test]
    fn a_file_with_no_items_is_a_page() {
        let p = parse("r.md", "").unwrap();
        assert!(p.items.is_empty() && p.title.is_empty());
        let p = parse("r.md", "just words\nmore words\n").unwrap();
        assert!(p.items.is_empty());
    }

    #[test]
    fn crlf_and_trailing_spaces_are_read_as_text_ends() {
        let p = parse("r.md", "## S\r\n- A | promise | x  \r\n  quote: y\r\n").unwrap();
        assert_eq!(p.items[0].sentence, "x");
        assert_eq!(p.items[0].parts[0].1, "y");
    }
}
