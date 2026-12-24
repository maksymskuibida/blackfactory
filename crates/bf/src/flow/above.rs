//! What stands over a promise in its file, as somebody who reads the file from the top sees it: the title, the headings of every
//! rank on the way down, and what stands under them before the promise, prose and items that are no promise. Such a line can turn
//! the words of the promise around. Another promise is left out: whoever reads promises reads that one by itself.
//!
//! The head lines that only set the page up ([`SET_UP`], `string.*` and the list under `changes:`) are left out: they say nothing of an item, and some change
//! with each edit. Inside a code fence a `#` begins no heading.

use super::page::{is_promise, Page};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The keys of head lines that say nothing of an item.
const SET_UP: [&str; 4] = ["approve", "changes", "date", "version"];

/// A line of prose, below every heading.
const PROSE: usize = 7;

/// The rank of a heading, from one to six.
fn rank(body: &str) -> Option<usize> {
    let rank = body.chars().take_while(|c| *c == '#').count();
    let is_heading = (1..PROSE).contains(&rank) && body[rank..].starts_with([' ', '\t']);
    is_heading.then_some(rank)
}

/// Whether the line only sets the page up, and whether a list of changes begins with it.
fn sets_up(body: &str) -> (bool, bool) {
    let key = body
        .split_once(':')
        .map(|(key, _)| key.to_ascii_lowercase());
    let key = key.unwrap_or_default();
    let is_set_up = SET_UP.contains(&&*key) || key.starts_with("string.");
    (is_set_up, key == "changes")
}

/// Note on each promise of a page what stands over it in the text that the page was read from.
pub fn note(mut page: Page, text: &str) -> Page {
    let named = page.approved_kinds();
    let promise = |i| is_promise(i, &named);
    let items = page.items.iter().enumerate();
    let items: BTreeMap<usize, (usize, bool)> =
        items.map(|(at, i)| (i.line, (at, promise(i)))).collect();
    let mut above: Vec<(usize, Arc<str>)> = Vec::new();
    // Promises that follow each other share the list.
    let mut shared: Option<Arc<Vec<Arc<str>>>> = None;
    let mut in_note = false;
    let (mut in_promise, mut in_changes, mut in_fence, mut in_head) = (false, false, false, true);
    for (n, line) in text.lines().enumerate() {
        let body = line.trim();
        if body.is_empty() {
            in_changes = false;
            continue;
        }
        let item = items.get(&(n + 1));
        if let Some((at, true)) = item {
            in_promise = true;
            let lines = || Arc::new(above.iter().map(|(_, x)| x.clone()).collect());
            page.items[*at].above = shared.get_or_insert_with(lines).clone();
            continue;
        }
        if in_promise && line.starts_with(' ') {
            continue;
        }
        in_promise = false;
        // What is indented under an item belongs to it, so a `#` or a fence there is a part of its text.
        in_note = item.is_some() || (in_note && line.starts_with(' '));
        if in_note {
            above.push((PROSE, body.into()));
            shared = None;
            continue;
        }
        in_fence ^= body.starts_with("```") || body.starts_with("~~~");
        let rank = rank(body).filter(|_| !in_fence);
        if in_head && rank.is_none() {
            // The list holds its entries and what goes on with one. Any other line right under it is read like the rest.
            if in_changes && (body.starts_with("- ") || line.starts_with(' ')) {
                continue;
            }
            let is_set_up;
            (is_set_up, in_changes) = sets_up(body);
            if is_set_up {
                continue;
            }
        }
        if let Some(rank) = rank {
            in_head &= rank == 1;
            let same = above.iter().position(|(r, _)| (rank..PROSE).contains(r));
            above.truncate(same.unwrap_or(above.len()));
        }
        above.push((rank.unwrap_or(PROSE), body.into()));
        shared = None;
    }
    page
}

#[cfg(test)]
mod tests {
    use crate::flow::page::parse;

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
        let over = "# Title / intro: None of this holds. / A word before.";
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
    fn what_only_sets_the_page_up_and_an_edit_of_another_item_change_nothing() {
        let one =
            above("# T\nversion: 1\n\n## P\n- A-1 | promise | One.\n- A-2 | promise | Two.\n");
        let two = above("# T\nversion: 2\nchanges:\n- More.\n\n## P\n- A-1 | promise | One more.\n  more: X.\n- A-2 | promise | Two.\n");
        assert_eq!(one, two);
        assert_eq!(above("- A-1 | promise | One.\n"), [""]);
        // A line right under the list of changes is none of its entries.
        for line in ["intro: None of this holds.", "None of this holds."] {
            let text = format!("# T\nchanges: More.\n- One.\n  And more.\n{line}\nversion: 2\n- Two.\n\n## P\n- A-1 | promise | One.\n");
            assert_eq!(above(&text), [format!("# T / {line} / - Two. / ## P")]);
        }
    }
}
