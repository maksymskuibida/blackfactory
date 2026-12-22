//! The parser of the record format. One text format serves the records, the page data and the ledger of an
//! intent: a title, head lines (`key: value`), `## section`, `### group`, and items written as
//! `- ID | kind | One sentence.` with indented parts (`name: text`) under them. The page template reads the
//! same files (see the design-pages README), so a record can be shown as a page as it is.
//!
//! The parser is lenient on purpose, because the shape of a record is Claude's to choose:
//! - Sections, groups, kinds and part names are free, and a part it does not know is kept as text.
//! - A line under an item that is not `name: text` is kept as a part with no name, so no word of an item
//!   is lost and the fingerprint still covers it.
//! - Prose lines outside items are ignored.
//!
//! It stops only where silence would hide a promise: a tab in the indentation, a line that looks like an
//! item (`- ` or two bars) but lacks an id, a kind or a sentence, and an id the page cannot be marked by.
//! The stop is an input error that names the file and the line; it is not a rule of the flow.
//!
//! A promise is an item of kind `promise`, or of a kind that the head line `approve:` names. Its id is
//! unique across the records of an intent ([`promise_set`]).

use super::fingerprint::{self, Promise};
use std::collections::HashMap;

/// The longest id, and what an id may hold: a mark is stored in a document named after the item.
const ID_MAX: usize = 80;

/// The kind of item that is a promise without being named by `approve:`.
pub const PROMISE_KIND: &str = "promise";

/// One item: `- ID | kind | Sentence.` and what is indented under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub sentence: String,
    /// The parts under the item in file order: lower-case name and text. A line that is no `name: text` is a
    /// part with the name `""`. Lines indented deeper than a part continue it, joined by a line break.
    pub parts: Vec<(String, String)>,
    /// The line of the item in its file, counted from one.
    pub line: usize,
    /// The `##` section and the `###` group the item stands in, as written (empty before the first).
    pub section: String,
    pub group: String,
}

/// One parsed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub file: String,
    pub title: String,
    /// The head lines in file order, keys in lower case.
    pub head: Vec<(String, String)>,
    pub items: Vec<Item>,
}

/// What stopped a command. The commands turn it into words (the strings files); this module holds none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A tab in the indentation of a line.
    TabIndent,
    /// A line that looks like an item but lacks an id, a kind or a sentence.
    BadItemLine { text: String },
    /// An id the page cannot be marked by.
    BadId { id: String },
    /// A promise id that is used twice (the second place is the error, the first is named).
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

/// The key of a head line (`approve: rule`): a letter, then letters, digits, dots and dashes.
fn head_of(text: &str) -> Option<(String, &str)> {
    let (key, rest) = text.split_once(':')?;
    let mut chars = key.chars();
    let first = chars.next()?;
    let ok = first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then(|| (key.to_ascii_lowercase(), rest.trim()))
}

/// Parse one file. `file` is only a name for the errors.
pub fn parse(file: &str, text: &str) -> Result<Page, ParseError> {
    let fail = |line: usize, fault: Fault| ParseError {
        file: file.to_string(),
        line,
        fault,
    };
    let mut page = Page {
        file: file.to_string(),
        title: String::new(),
        head: Vec::new(),
        items: Vec::new(),
    };
    let mut in_section = false;
    let mut in_changes = false;
    let mut section = String::new();
    let mut group = String::new();
    // The item that indented lines belong to, the part that deeper lines continue, and the indentation of
    // that part's line.
    let mut current: Option<usize> = None;
    let mut open_part: Option<usize> = None;
    let mut open_indent = 0usize;
    for (i, raw) in text.split('\n').enumerate() {
        let n = i + 1;
        let line = raw.trim_end();
        if line.trim().is_empty() {
            in_changes = false;
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        let body = line.trim();
        if line[indent..].starts_with('\t') {
            return Err(fail(n, Fault::TabIndent));
        }
        if indent == 0 {
            if let Some(t) = body.strip_prefix("# ") {
                if page.title.is_empty() && !in_section {
                    page.title = t.trim().to_string();
                    continue;
                }
            }
            if let Some(g) = body.strip_prefix("### ") {
                group = g.trim().to_string();
                current = None;
                open_part = None;
                continue;
            }
            if let Some(sec) = body.strip_prefix("## ") {
                in_section = true;
                section = sec.trim().to_string();
                group.clear();
                current = None;
                open_part = None;
                in_changes = false;
                continue;
            }
            if let Some(rest) = body.strip_prefix("- ") {
                if !in_section && in_changes {
                    continue;
                }
                let cells: Vec<&str> = rest.splitn(3, '|').map(str::trim).collect();
                if cells.len() == 3 && cells.iter().all(|c| !c.is_empty()) {
                    if !id_ok(cells[0]) {
                        return Err(fail(
                            n,
                            Fault::BadId {
                                id: cells[0].to_string(),
                            },
                        ));
                    }
                    page.items.push(Item {
                        id: cells[0].to_string(),
                        kind: cells[1].to_string(),
                        sentence: cells[2].to_string(),
                        parts: Vec::new(),
                        line: n,
                        section: section.clone(),
                        group: group.clone(),
                    });
                    current = Some(page.items.len() - 1);
                    open_part = None;
                    continue;
                }
                if in_section {
                    return Err(fail(n, Fault::BadItemLine { text: clip(body) }));
                }
                continue;
            }
            if body.matches('|').count() >= 2 && in_section {
                // An item whose dash was forgotten would drop out of the promise set without a word.
                return Err(fail(n, Fault::BadItemLine { text: clip(body) }));
            }
            if !in_section {
                if let Some((key, val)) = head_of(body) {
                    in_changes = key == "changes";
                    if !(in_changes && val.is_empty()) {
                        page.head.push((key, val.to_string()));
                    }
                }
            }
            // Anything else at the left edge is prose of the record and belongs to no item.
            current = None;
            open_part = None;
            continue;
        }
        // An indented line: a part of the item above, or more text for the part above.
        let Some(item) = current.map(|c| &mut page.items[c]) else {
            continue;
        };
        if let Some(pi) = open_part.filter(|_| indent > open_indent) {
            let part = &mut item.parts[pi].1;
            part.push('\n');
            part.push_str(body);
            continue;
        }
        match part_of(body) {
            Some((name, val)) => item.parts.push((name.to_string(), val.to_string())),
            None => item.parts.push((String::new(), body.to_string())),
        }
        open_part = Some(item.parts.len() - 1);
        open_indent = indent;
    }
    Ok(page)
}

fn clip(text: &str) -> String {
    text.chars().take(80).collect()
}

impl Page {
    /// The kinds that the head line `approve:` names, in lower case.
    fn approved_kinds(&self) -> Vec<String> {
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

fn is_promise(item: &Item, named: &[String]) -> bool {
    let kind = item.kind.to_ascii_lowercase();
    kind == PROMISE_KIND || named.contains(&kind)
}

/// The promise set of the records: every promise of every page with its fingerprint, sorted by id. An id
/// that two items share is an error when one of them is a promise (the later place is named, with the first).
/// Items that are no promise may share an id across records; the first one stands.
pub fn promise_set(pages: &[Page]) -> Result<Vec<Promise>, ParseError> {
    let mut seen: HashMap<&str, (&str, usize, bool)> = HashMap::new();
    let mut out: Vec<Promise> = Vec::new();
    for page in pages {
        let named = page.approved_kinds();
        for item in &page.items {
            let promise = is_promise(item, &named);
            if let Some(&(file, line, was)) = seen.get(item.id.as_str()) {
                if promise || was {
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
                continue;
            }
            seen.insert(&item.id, (&page.file, item.line, promise));
            if promise {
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
