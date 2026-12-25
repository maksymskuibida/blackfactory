//! The one step that a proposal makes in the rules of its file, held against a text.

use super::layer;
use super::stands::{self, Stuck};
use crate::project::own_files::{space_of, space_of_rules};
use crate::store::accepted::{stands_for_other, Carried, Quick, Step};
use crate::strings::t;
use serde_json::Value;

/// The step that a line proposes.
pub fn step_of(line: &Value) -> Step {
    let of = |k: &str| line[k].as_str().map(str::to_string);
    Step {
        rule: of("rule"),
        replaces: of("replaces"),
        // A line without a seal can hold any words there. An older engine wrote none of a carried rule.
        layer: match of("layer") {
            Some(layer) => Some(layer::name_of(&layer)),
            None => (line["carried"].is_object() && line["rule"].is_string())
                .then(|| layer::UNKNOWN.to_string()),
        },
    }
}

/// The rule of an earlier run that a line carries over.
pub fn carried_of(line: &Value) -> Option<Carried> {
    serde_json::from_value(line["carried"].clone()).ok()
}

/// The text with the step made in it.
pub fn made_in(step: &Step, text: Option<&str>) -> Result<String, Stuck> {
    match (&step.replaces, &step.rule) {
        (Some(old), new) => stands::swapped(text.unwrap_or(""), old, new.as_deref()),
        (None, Some(rule)) => Ok(with_carried(text, rule, step.layer.as_deref())),
        (None, None) => Ok(text.unwrap_or("").to_string()),
    }
}

/// Whether the rule that the step changes or takes out went another way when `text` replaced `before`.
pub fn is_overtaken(step: &Step, before: &str, text: &str) -> bool {
    let Some(old) = &step.replaces else {
        return false;
    };
    let made = match &step.rule {
        Some(new) => stands::has_piece(text, new),
        None => stands::only_less(text, before),
    };
    stands::has_piece(before, old) && !stands::has_piece(text, old) && !made
}

/// Whether a step that was overtaken still is in this text: its old rule is not back, and its new one is not there.
pub fn stays_overtaken(step: &Step, text: &str) -> bool {
    let there = |rule: &Option<String>| {
        let rule = rule.as_deref();
        rule.is_some_and(|r| stands::has_piece(text, r))
    };
    !there(&step.replaces) && !there(&step.rule)
}

/// Whether this text leaves the step nothing to do: it holds the new rule, or no longer the one to change.
pub fn is_done_in(step: &Step, text: &str) -> bool {
    match (&step.replaces, &step.rule) {
        (Some(old), _) => !stands::has_piece(text, old),
        (None, Some(rule)) => holds(text, rule),
        (None, None) => false,
    }
}

/// Whether the step has nothing left to do for the file at `path`.
pub fn is_done(q: &Quick, path: &str, step: &Step) -> bool {
    match (&step.replaces, &step.rule) {
        (Some(_), _) => q
            .files
            .get(path)
            .is_some_and(|h| is_done_in(step, h.text.as_deref().unwrap_or(""))),
        (None, Some(rule)) => in_force(q, path, rule).is_some(),
        (None, None) => false,
    }
}

/// Whether the file at `path` holds the rules of a space that is archived. They reach nobody, and nothing is proposed
/// there until the space is back.
pub fn is_archived(q: &Quick, path: &str) -> bool {
    space_of_rules(&format!("{}factory", q.prefix), path).is_some_and(|s| q.archived.contains(s))
}

/// The words of a rule on one line, with no list mark before them.
pub fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    let bare = line.strip_prefix("- ").or(line.strip_prefix("* "));
    bare.unwrap_or(&line).to_string()
}

/// Whether the text holds the rule as a rule of its own, however its lines are broken: see [`stands`].
pub fn holds(text: &str, rule: &str) -> bool {
    stands::find_in(&one_line(rule), text).is_some()
}

/// The rule file in force that holds the rule in the same words, when one does, for a rule that is meant for the file at
/// `path`. What a space holds says nothing of another space and nothing of the whole factory, so it counts only for that
/// space.
pub fn in_force(q: &Quick, path: &str, rule: &str) -> Option<String> {
    let factory = format!("{}factory", q.prefix);
    let mine = space_of(&factory, path);
    let mut files = q
        .files
        .iter()
        .filter(|(there, _)| space_of(&factory, there).is_none_or(|s| Some(s) == mine));
    files
        .find(|(_, h)| {
            let text = h.text.as_deref().filter(|t| !stands_for_other(Some(t)));
            text.is_some_and(|t| holds(t, rule))
        })
        .map(|(path, _)| path.clone())
}

/// The heading of a line, as the number of its signs and its words.
fn heading_of(line: &str) -> Option<(usize, &str)> {
    let words = line.trim_start_matches('#');
    let n = line.len() - words.len();
    (n > 0 && words.starts_with(' ')).then(|| (n, words.trim()))
}

/// The text of a file with the rule as one item more, under a heading of its own at the end. What the file says last may
/// turn a list around, such as "Never do these:", so the rule never goes on with it. The heading is of the highest rank
/// in the file, so it stands below no other one. Later rules go under the same heading.
pub fn with_rule(text: Option<&str>, rule: &str) -> String {
    let text = text.unwrap_or("");
    if holds(text, rule) {
        return text.to_string();
    }
    let own = t("rules.heading", &[]);
    let before = text.trim_end();
    let last = before
        .lines()
        .enumerate()
        .filter(|(_, l)| heading_of(l).is_some())
        .last();
    let goes_on = last.is_some_and(|(at, _)| {
        let mut below = before.lines().skip(at);
        let ours = below
            .next()
            .and_then(heading_of)
            .is_some_and(|(_, w)| w == own);
        let is_item = |l: &str| l.trim().is_empty() || l.starts_with("- ") || l.starts_with("  ");
        ours && below.all(is_item)
    });
    if goes_on {
        let bare = last.is_some_and(|(at, _)| at + 1 == before.lines().count());
        let gap = if bare { "\n\n" } else { "\n" };
        return format!("{before}{gap}- {rule}\n");
    }
    let rank = before.lines().filter_map(heading_of).map(|(n, _)| n).min();
    let signs = "#".repeat(rank.unwrap_or(1));
    let gap = if before.is_empty() { "" } else { "\n\n" };
    format!("{before}{gap}{signs} {own}\n\n- {rule}\n")
}

/// The same for a rule of an earlier run, with the engine's own line on its layer under it.
fn with_carried(text: Option<&str>, rule: &str, layer: Option<&str>) -> String {
    let out = with_rule(text, rule);
    match layer {
        // A rule that stands there already stays as it is. A new one is the last line.
        Some(layer) if Some(&*out) != text => format!("{out}  {}\n", layer::sentence(layer)),
        _ => out,
    }
}

/// The text that a proposal is to bring: for one step the accepted text of now with the step made, and else the text
/// that was written down. A step that can no longer be made leaves the accepted text.
pub fn text_now(q: &Quick, path: &str, step: &Step, written: Option<String>) -> Option<String> {
    if !step.is_one() {
        return written;
    }
    let now = q.accepted(path);
    match made_in(step, now.as_deref()) {
        Ok(text) => Some(text),
        Err(_) => now,
    }
}
