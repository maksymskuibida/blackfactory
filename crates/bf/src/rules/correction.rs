//! The correction form of a rule proposal (C-46, D-214, R-102): the conductor files a correction or an
//! overrule of the human at once, as `bf rules propose --human --file <f> --quote "<their words>"`. The
//! proposal is tied to the human's words, takes no token and needs no open round, and waits for the
//! human's own accept or decline like any proposal.
//!
//! The steps run in this order, so nothing that can still refuse comes after the turn is marked:
//! the checks of every proposal, the judge on the words, the mark on the turn, then the write.

use super::{item_rest, item_text, ledger, of_space, MAX_PER_ROUND};
use crate::decisions::{self, Kind};
use crate::events::{self, Place};
use crate::intents;
use crate::refusal::{from_key, R};
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The `source` a correction carries in its `rule.proposed` event.
pub const SOURCE: &str = "human";
/// The decision a correction's mark on the human's turn names.
const DECISION: &str = "rules.correction";

/// File the proposals of one file as corrections tied to the human's words.
pub fn file(p: &Project, data: &Value, quote: &str) -> R<Value> {
    let quote = quote.trim();
    if quote.is_empty() {
        return Err(from_key("decisions.quote_missing", &[]));
    }
    let items: Vec<Value> = match data {
        Value::Array(a) => a.clone(),
        v => v
            .get("proposals")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default(),
    };
    if items.is_empty() {
        return Err(from_key("cli.refusal.rules.none_given", &[]));
    }
    if items.len() > MAX_PER_ROUND {
        return Err(from_key(
            "cli.refusal.rules.too_many",
            &[
                ("max", &MAX_PER_ROUND.to_string()),
                ("have", "0"),
                ("given", &items.len().to_string()),
            ],
        ));
    }
    let space = p.space().to_string();
    let intent = p.intent().to_string();

    // 1. The checks of the proposer's form, and the note on what each touches. A refusal here leaves the
    //    human's words unused.
    let mut seen: BTreeSet<String> = of_space(&ledger(p)?, &space)
        .iter()
        .map(|r| super::normal(&r.text))
        .collect();
    let mut checked: Vec<(String, String, String)> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let n = i + 1;
        let text = item_text(n, it)?;
        let (touches, layer) = item_rest(n, it, &text, &mut seen)?;
        checked.push((text, touches, layer));
    }

    // 2. The judge on the words, as a decision of a space with nothing listed and no turn to wait after.
    let st = events::require_chain(p)?;
    let (turn, _) = decisions::decide_turn(p, &st, 0, events::Decide::Approve, Kind::Rules, quote)?;

    // 3. The mark on the turn, in the intent's log, where the replay reads it. It takes the locks it
    //    needs itself, so it comes before the workspace lock of the write.
    let joined: String = checked
        .iter()
        .map(|(text, _, _)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    intents::mark_used(
        p,
        &format!("{space}/{intent}"),
        turn,
        DECISION,
        &space,
        &util::sha256_hex(joined.as_bytes()),
    )?;

    // 4. The proposals, with no round and no findings, and the source, the quote and the turn in their
    //    place, in the workspace log.
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    let mut next = of_space(&ledger(p)?, &space)
        .iter()
        .filter_map(|r| r.id.strip_prefix("P-").and_then(|n| n.parse::<u64>().ok()))
        .max()
        .unwrap_or(0);
    let mut out = Vec::new();
    for (text, touches, layer) in checked {
        next += 1;
        out.push((
            "rule.proposed".to_string(),
            json!({"space": space, "intent": intent, "id": format!("P-{next}"),
                "rule": format!("P-{next}"), "hash": util::sha256_hex(text.as_bytes()),
                "text": text, "layer": layer, "findings": [], "touches": touches,
                "source": SOURCE, "quote": quote, "turn": turn}),
        ));
    }
    let ids: Vec<Value> = out.iter().map(|(_, d)| d["id"].clone()).collect();
    events::append_many_at(p, Place::Workspace, out)?;
    Ok(
        json!({"proposed": ids, "round": 0, "space": space, "source": SOURCE,
        "quote": quote, "turn": turn}),
    )
}
