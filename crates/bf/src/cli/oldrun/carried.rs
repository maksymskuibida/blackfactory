//! What an old run says of a rule that `bf rule propose --from-run` carries over from it.

use super::facts_of;
use crate::oldrun::by_hand::{layers_with, sources};
use crate::oldrun::facts::Rule;
use crate::refusal::{from_key, R};
use crate::rulefiles::layer;
use crate::rulefiles::rule::{one_line, Carried, Found};
use crate::statecache::Cx;
use crate::store::Project;
use serde_json::Value;
use std::fs;

/// What an old run says of a rule that is carried over from it. A "no" when it holds no such rule in these words, and
/// nothing where this machine does not have the run.
pub(crate) fn found(cx: &Cx, from: &Carried, words: &str) -> R<Option<(Found, String)>> {
    let p = cx.project();
    let mut runs = crate::oldrun::old_runs(&p.root).into_iter();
    let Some((run, log)) = runs.find(|(run, _)| *run == from.run) else {
        return Ok(None);
    };
    let (space, intent) = run.split_once('/').unwrap_or(("", &run));
    let f = facts_of(cx, &run, space, intent, &log)?;
    let same = |text: &str| one_line(text) == one_line(words);
    // The same words may have stood in more than one layer, accepted or written by hand.
    let layers = || -> R<String> {
        let of_id = |r: &&Rule| r.id == from.rule || same(&r.text);
        let accepted = f.rules.iter().filter(|r| r.how == "accepted");
        let logged = accepted.filter(of_id).map(|r| r.layer.clone());
        let by_hand = layers_with(&sources(cx, space, &f.rules)?, &f.rules, words);
        Ok(layer::of_all(logged.chain(by_hand)))
    };
    let by_hand = f
        .by_hand
        .iter()
        .find(|x| x.id == from.rule && same(&x.text));
    if let Some(x) = by_hand {
        let accepted = accepted_by_hand(p, space, &x.file);
        let found = match accepted {
            true => Found::ByHandAccepted,
            false => Found::ByHand,
        };
        return Ok(Some((found, layers()?)));
    }
    let mut rules = f.rules.iter();
    let rule = rules.find(|r| r.id == from.rule && r.how == "accepted");
    match rule {
        Some(r) if r.text.trim().is_empty() => Ok(Some((Found::NoWords, layers()?))),
        Some(r) if same(&r.text) => Ok(Some((Found::Accepted, layers()?))),
        _ => {
            let places = [("run", run.as_str()), ("id", &from.rule)];
            Err(from_key("rules.propose.not_there", &places))
        }
    }
}

/// Whether the human accepted an edit by hand of this file of a space, with `bf space edit accept`.
fn accepted_by_hand(p: &Project, space: &str, file: &str) -> bool {
    let log = fs::read_to_string(p.workspace_log_path()).unwrap_or_default();
    let mut lines = log
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    lines.any(|l| {
        l["kind"] == "space.edit.accepted" && l["space"] == space && !l["files"][file].is_null()
    })
}
