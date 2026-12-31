//! What the data of a final page says as facts and not as rows of words, for an article that shows it: the lines of its top, what
//! was seen of each promise, what changed in each since the design was approved, and the result of each check.
//!
//! The page tool writes from these (`harness/claude/page/final.py`) and reads no sentence to find them out. Nothing here is new: each
//! fact stands on the engine's own page too.

use super::gather::{parse_refusal, Gathered};
use super::pagedata::{promise_lines, Entry, Section};
use super::snapshot::{take, Snap};
use crate::evidence::Receipt;
use crate::flow::decide::Standing;
use crate::refusal::R;
use crate::standing::openlist::kept_text;
use crate::state::checks::{fold, Book, Check};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::verify::checks::{said, wishes_not_met};
use crate::verify::summary::{self, Result_};
use serde_json::{json, Value};

/// The field of the page data that holds them.
pub const FINAL: &str = "final";
/// Their form. The page tool names it in the manifest of an article that it checked as a final page.
pub const FORM: &str = "final/1";

/// The facts of a final page. `top`: the lines of its top. `extra`: the sections that the engine wrote, with the ids that the page
/// shows.
pub fn of(
    cx: &mut Cx,
    g: &Gathered,
    standing: &Standing,
    top: &[String],
    extra: &[Section],
) -> R<Value> {
    let raw = cx.log_lines()?;
    let receipts = cx.receipts()?;
    let summary = summary::of(g, standing, &raw, &receipts);
    let results = summary.as_ref().map_or(&[][..], |s| &s.results);
    let n = summary.as_ref().map(|s| s.n);
    // In the order of the records, as the page has them.
    let items = g.pages.iter().flat_map(|page| &page.items);
    let is_promise = |id: &str| g.promises.iter().any(|p| p.id == id);
    let promises: Vec<Value> = items
        .filter(|i| is_promise(&i.id))
        .map(|i| seen(&i.id, results.iter().find(|r| r.id == i.id)))
        .collect();
    let book = fold(&raw);
    Ok(json!({
        "form": FORM,
        "lines": top,
        "promises": promises,
        "edits": edits(g, standing)?,
        "checks": checks(cx.project(), &book, &receipts, n, extra),
    }))
}

/// What was seen of one promise.
fn seen(id: &str, found: Option<&Result_>) -> Value {
    let result = match found.map(|r| (r.passed, r.proven)) {
        None | Some((None, _)) => "unchecked",
        Some((Some(true), true)) => "pass",
        Some((Some(true), false)) => "unproven",
        Some((Some(false), _)) => "fail",
    };
    let text = |of: fn(&Result_) -> &String| found.map_or("", |r| of(r).trim());
    json!({"id": id, "result": result, "seen": text(|r| &r.said), "steps": text(|r| &r.steps)})
}

/// What became of each promise since the design was approved first: one edit for each, from that text to the one of the records
/// now, whatever stood there in between and whatever the judge said of a step. One that is back at its first text is none.
fn edits(g: &Gathered, standing: &Standing) -> R<Vec<Value>> {
    let now = take(&g.pages).map_err(|e| parse_refusal(&e))?;
    let first = &standing.approved_first;
    let lines = |text: &str| -> Vec<String> {
        let (sentence, parts) = promise_lines(text);
        std::iter::once(sentence).chain(parts).collect()
    };
    let one = |id: &str, was: Option<&String>, now: Option<&Snap>| {
        let held = was.map(|fp| kept_text(&g.log, id, fp));
        let what = match (was, now) {
            (None, _) => "added",
            (_, None) => "removed",
            _ => "edited",
        };
        json!({
            "id": id, "what": what, "was_known": held != Some(None),
            "was": held.flatten().map_or(Vec::new(), |text| lines(&text)),
            "now": now.map_or(Vec::new(), |s| lines(&s.text)),
        })
    };
    let changed = now.iter().filter(|s| first.get(&s.id) != Some(&s.fp));
    let changed = changed.map(|s| one(&s.id, first.get(&s.id), Some(s)));
    let gone = first
        .iter()
        .filter(|(id, _)| !now.iter().any(|s| s.id == **id));
    Ok(changed
        .chain(gone.map(|(id, fp)| one(id, Some(fp), None)))
        .collect())
}

/// How a check that stands did in the verification `n`: by its newest sealed run there.
fn result_of(c: &Check, book: &Book, receipts: &[Receipt], n: Option<u64>) -> &'static str {
    if book.contested().contains(&c.name.as_str()) {
        return "contested";
    }
    let verification = n.map(|n| ["V", &n.to_string()].join("-"));
    let is_of_it = |r: &&Receipt| {
        let of = r.v["verification"].as_str();
        r.seal_ok
            && r.is_run()
            && of.is_some()
            && of == verification.as_deref()
            && book.of_receipt(r).is_ok_and(|x| x.seal == c.seal)
    };
    // They come in the order of their numbers.
    let runs: Vec<&Receipt> = receipts.iter().filter(is_of_it).collect();
    let ended_well = |r: &Receipt| r.v["exit"].as_i64() == Some(0);
    match runs.split_last() {
        None => "none",
        Some((last, _)) if !ended_well(last) => "failed",
        Some((_, before)) if before.iter().all(|r| ended_well(r)) => "passed",
        Some(_) => "passed_later",
    }
}

fn part<'a>(e: &'a Entry, name: &str) -> &'a str {
    let found = e.parts.iter().find(|(k, _)| k == name);
    found.map_or("", |(_, text)| text)
}

/// The checks that stand, those that were taken off since the page approved last, and what a verifier asked for and did not get:
/// what each proves, its result, and apart from these its name, its command and what became of it.
fn checks(
    p: &Project,
    book: &Book,
    receipts: &[Receipt],
    n: Option<u64>,
    extra: &[Section],
) -> Vec<Value> {
    let title = t("checks.title", &[]);
    let rows = extra.iter().find(|s| s.name == title);
    let rows = rows.map_or(&[][..], |s| &s.entries);
    let fact = |proves: &str, result: &str, e: &Entry| json!({"proves": proves, "result": result, "said": e.sentence, "state": part(e, "state")});
    let standing: Vec<&Check> = book.standing().collect();
    let (now, off) = rows.split_at(standing.len().min(rows.len()));
    let mut out: Vec<Value> = standing
        .iter()
        .zip(now)
        .map(|(c, e)| fact(&c.why, result_of(c, book, receipts, n), e))
        .collect();
    for e in off {
        let is_it = |c: &&Check| said(p, c) == e.sentence;
        let was = book.all.iter().rev().map(|(c, _)| c).find(is_it);
        out.push(fact(was.map_or("", |c| &c.why), "off", e));
    }
    let asked = wishes_not_met(p, book);
    out.extend(asked.iter().map(|e| fact(part(e, "why"), "asked", e)));
    out
}
