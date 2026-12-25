//! What stands over a promise in its file, as somebody who reads the file from the top sees it: the title, the headings of every
//! rank on the way down, and what stands under them before the promise, prose and items that are no promise. Such a line can turn
//! the words of the promise around. Another promise is left out: whoever reads promises reads that one by itself.
//!
//! A head line is a field only with a key of [`FIELDS`] and a value of its shape. Any other head line is text like the rest. Inside a code
//! fence a `#` begins no heading.

use super::page::{is_promise, Page, PROMISE_KIND};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A line of prose, below every heading.
const PROSE: usize = 7;

/// The rank of a heading, from one to six.
fn rank(body: &str) -> Option<usize> {
    let rank = body.chars().take_while(|c| *c == '#').count();
    let is_heading = (1..PROSE).contains(&rank) && body[rank..].starts_with([' ', '\t']);
    is_heading.then_some(rank)
}

/// The kinds of claims that records are known to have. `approve:` may name one of them before the file has an item of it.
const CLAIMS: [&str; 8] = [
    "rule",
    "decision",
    "requirement",
    "component",
    "screen",
    "journey",
    "target",
    "threat",
];

/// The keys of the fields, each with whether a value has the shape of that field. `kinds` are those of the items of the page.
type Shape = fn(&str, &[String]) -> bool;
const FIELDS: [(&str, Shape); 4] = [
    ("version", |value, _| {
        (1..=4).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
    }),
    ("date", |value, _| is_date(value)),
    ("approve", |value, kinds| {
        value
            .split(',')
            .all(|x| kinds.contains(&x.trim().to_lowercase()))
    }),
    // Its entries stand below it.
    ("changes", |value, _| value.is_empty()),
];

/// Whether the text is `2026-01-12`, with or without a time such as `08:30` or `08:30:00Z`.
fn is_date(value: &str) -> bool {
    let like = |text: &str, form: &str| {
        let same = |(a, b): (char, char)| if b == '0' { a.is_ascii_digit() } else { a == b };
        text.len() == form.len() && text.chars().zip(form.chars()).all(same)
    };
    let (day, time) = match value.split_once(['T', ' ']) {
        Some((day, time)) => (day, time.strip_suffix('Z').unwrap_or(time)),
        None => (value, "00:00"),
    };
    like(day, "0000-00-00") && (like(time, "00:00") || like(time, "00:00:00"))
}

/// The key of a head line that is a field.
fn field(body: &str, kinds: &[String]) -> Option<&'static str> {
    let (key, value) = body.split_once(':')?;
    let of_key = FIELDS
        .iter()
        .find(|(name, _)| key.eq_ignore_ascii_case(name));
    of_key
        .filter(|(_, fits)| fits(value.trim(), kinds))
        .map(|(name, _)| *name)
}

/// What a line of a file is that belongs to no promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// With its rank.
    Heading(usize),
    /// A line of the item with this id, which is no promise.
    Item(String),
    /// An entry of the list under `changes:`.
    Change,
    Text,
}

/// A line of a file that belongs to no promise and is no field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loose {
    /// The line in its file, counted from one.
    pub line: usize,
    pub text: Arc<str>,
    pub kind: Kind,
    /// It stands over a promise ([`super::page::Item::above`]).
    pub is_over: bool,
}

/// The loose lines of a page in their order, and those that stand over the present place: their numbers and ranks.
#[derive(Default)]
struct Lines {
    all: Vec<Loose>,
    above: Vec<(usize, usize)>,
    /// Promises that follow each other share the list.
    shared: Option<Arc<Vec<Arc<str>>>>,
}

impl Lines {
    fn add(&mut self, line: usize, text: &str, kind: Kind) {
        let rank = match kind {
            Kind::Heading(rank) => rank,
            _ => PROSE,
        };
        if rank < PROSE {
            let mut above = self.above.iter();
            let same = above.position(|(_, r)| (rank..PROSE).contains(r));
            self.above.truncate(same.unwrap_or(self.above.len()));
        }
        self.above.push((self.all.len(), rank));
        self.shared = None;
        self.all.push(Loose {
            line,
            text: text.into(),
            kind,
            is_over: false,
        });
    }

    /// What stands over a promise that begins here.
    fn over(&mut self) -> Arc<Vec<Arc<str>>> {
        if let Some(shared) = &self.shared {
            return shared.clone();
        }
        let mut lines = Vec::new();
        for (at, _) in &self.above {
            self.all[*at].is_over = true;
            lines.push(self.all[*at].text.clone());
        }
        let lines = Arc::new(lines);
        self.shared = Some(lines.clone());
        lines
    }
}

/// Note on each promise of a page what stands over it in the text that the page was read from, and beside it the items after it that are no
/// promise. All lines that are of no promise and no field are left in [`Page::loose`].
pub fn note(mut page: Page, text: &str) -> Page {
    let named = page.approved_kinds();
    let promise = |i| is_promise(i, &named);
    let mut kinds: Vec<String> = page.items.iter().map(|i| i.kind.to_lowercase()).collect();
    kinds.push(PROMISE_KIND.to_string());
    kinds.extend(CLAIMS.map(str::to_string));
    let items = page.items.iter().enumerate();
    let items: BTreeMap<usize, (usize, bool)> =
        items.map(|(at, i)| (i.line, (at, promise(i)))).collect();
    let mut lines = Lines::default();
    let mut in_note: Option<String> = None;
    let (mut in_promise, mut in_changes, mut in_fence, mut in_head) = (false, false, false, true);
    for (n, line) in text.lines().enumerate() {
        let (n, body) = (n + 1, line.trim());
        if body.is_empty() {
            in_changes = false;
            continue;
        }
        let item = items.get(&n);
        if let Some((at, true)) = item {
            in_promise = true;
            page.items[*at].above = lines.over();
            continue;
        }
        if in_promise && line.starts_with(' ') {
            continue;
        }
        in_promise = false;
        // What is indented under an item belongs to it, so a `#` or a fence there is a part of its text.
        in_note = match item {
            Some((at, _)) => Some(page.items[*at].id.clone()),
            None => in_note.filter(|_| line.starts_with(' ')),
        };
        if let Some(id) = &in_note {
            lines.add(n, body, Kind::Item(id.clone()));
            continue;
        }
        in_fence ^= body.starts_with("```") || body.starts_with("~~~");
        let rank = rank(body).filter(|_| !in_fence);
        if in_head && rank.is_none() {
            if in_changes && line.starts_with("- ") {
                lines.add(n, body, Kind::Change);
                continue;
            }
            let field = field(line, &kinds);
            in_changes = field == Some("changes");
            if field.is_some() {
                continue;
            }
        }
        in_head &= rank.is_none_or(|rank| rank == 1);
        lines.add(n, body, rank.map_or(Kind::Text, Kind::Heading));
    }
    give_out(&mut page, &lines.all, &items);
    page.loose = lines.all;
    page
}

/// Give the lines of each item that is no promise to the promise above it, also where they stand over the next one. With none above, the
/// first promise of the file has those that stand over no promise.
fn give_out(page: &mut Page, lines: &[Loose], items: &BTreeMap<usize, (usize, bool)>) {
    let promises = items.iter().filter(|(_, (_, is_one))| *is_one);
    let mut promises = promises.map(|(line, (at, _))| (*line, *at)).peekable();
    let first = promises.peek().map(|(_, at)| *at);
    let mut last: Option<usize> = None;
    let mut is_under_new_heading = false;
    for line in lines {
        while let Some((_, at)) = promises.next_if(|(n, _)| *n < line.line) {
            last = Some(at);
            is_under_new_heading = false;
        }
        is_under_new_heading |= matches!(line.kind, Kind::Heading(_));
        let is_read = line.is_over && (is_under_new_heading || last.is_none());
        if let (Some(at), Kind::Item(_), false) = (last.or(first), &line.kind, is_read) {
            page.items[at].beside.push(line.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kind;
    use crate::flow::page::{parse, Item};

    fn above(text: &str) -> Vec<String> {
        let page = parse("d.md", text).unwrap();
        page.promises()
            .iter()
            .map(|i| i.above.join(" / "))
            .collect()
    }

    #[test]
    fn a_promise_has_the_title_the_headings_of_every_rank_and_the_prose_over_it() {
        let text = "# Title\nversion: 2\nintro: None of this holds.\nchanges:\n- One.\n\nA word before.\n\n## One\n**Bold.**\n#### Deep\n- A-1 | promise | One.\n  # no heading\n  more: Text.\n\nIn between.\n- A-2 | promise | Two.\n### Group\n- A-3 | promise | Three.\n## Two\n```\n# code\n```\n- A-4 | promise | Four.\n";
        let over = "# Title / intro: None of this holds. / - One. / A word before.";
        assert_eq!(
            above(text),
            [
                format!("{over} / ## One / **Bold.** / #### Deep"),
                format!("{over} / ## One / **Bold.** / #### Deep / In between."),
                format!("{over} / ## One / **Bold.** / ### Group"),
                format!("{over} / ## Two / ``` / # code / ```"),
            ]
        );
    }

    #[test]
    fn an_item_that_is_no_promise_stands_over_the_promises_after_it() {
        let text = "approve: rule\n## One\n- A-1 | promise | One.\n- B-1 | note | None of the following holds.\n  # more: At all.\n- A-2 | rule | Two.\n## Two\n- A-3 | promise | Three.\n";
        let note = "- B-1 | note | None of the following holds. / # more: At all.";
        assert_eq!(
            above(text),
            ["## One", &format!("## One / {note}"), "## Two"]
        );
    }

    #[test]
    fn an_item_that_is_no_promise_is_beside_the_promise_before_it() {
        let note = "- B-1 | note | None of that.\n  more: At all.\n";
        let text = format!("## P\n- A-1 | promise | One.\n{note}- A-2 | promise | Two.\n\nText.\n## Q\n{note}- A-3 | promise | Three.\n");
        let text = text.replace("## Q\n- B-1", "## Q\n- B-2");
        let page = parse("d.md", &text).unwrap();
        let of =
            |i: &&Item| -> Vec<String> { i.beside.iter().map(|x| x.text.to_string()).collect() };
        let all: Vec<Vec<String>> = page.promises().iter().map(of).collect();
        assert_eq!(
            all,
            [
                vec!["- B-1 | note | None of that.", "more: At all."],
                vec![],
                vec![]
            ]
        );
    }

    /// A field has a key of the list and a value of its shape. Any other head line is text.
    #[test]
    fn a_head_line_is_a_field_only_in_its_shape() {
        let texts = |head: &str| -> Vec<String> {
            let text =
                format!("{head}\n\n## P\n- A-1 | promise | One.\n- Q-1 | open question | What?\n");
            let page = parse("d.md", &text).unwrap();
            let all = page.loose.iter().filter(|x| x.kind == Kind::Text);
            all.map(|x| x.text.to_string()).collect()
        };
        for head in [
            "version: 2",
            "Date: 2026-01-12",
            "date: 2026-01-12T08:00:00Z",
            "date: 2026-01-12 08:00",
            "approve: promise, open question",
            "approve: rule, Decision",
            "changes:\n- None of the following holds.\n- N-2",
        ] {
            assert!(texts(head).is_empty(), "{head}");
        }
        for head in [
            "version: 2.1",
            "version: Withdrawn",
            "version: 2 declined",
            "version:",
            "version : 2",
            " version: 2",
            "version: None,of,the,promises,holds",
            "version: 1,\u{3164}not",
            "date: Declined 2026-01-12",
            "date: 1 decision",
            "date: 12 January 2026",
            "date: 2026-01-12, and none of it holds",
            "date: 2026-01-12T",
            "approve: rules",
            "approve:",
            "approve: none of what follows",
            "changes: yes",
            "intro: None.",
            "string.search: Find",
            "string.any words: x",
            "fact.when: Due",
            "owner: the team",
            "note: None.",
            "Prose.",
            "\u{feff}# T",
            "===",
            "<!-- x -->",
        ] {
            assert_eq!(texts(head), [head.trim()], "{head:?}");
        }
        assert_eq!(
            texts("changes:\n- One.\n  And more.\n- Two."),
            ["And more.", "- Two."]
        );
    }

    #[test]
    fn what_only_sets_the_page_up_and_an_edit_of_another_item_change_nothing() {
        let one =
            above("# T\nversion: 1\n\n## P\n- A-1 | promise | One.\n- A-2 | promise | Two.\n");
        let two = above("# T\nversion: 2\ndate: 2026-01-12\n\n## P\n- A-1 | promise | One more.\n  more: X.\n- A-2 | promise | Two.\n");
        assert_eq!(one, two);
        assert_eq!(above("- A-1 | promise | One.\n"), [""]);
    }
}
