//! What of a move still waits for the human, which `bf oldrun done` asks: the rules of the old run that were proposed on
//! their list, and the entries under "Not carried", which say what of their approved texts goes, and of contradictions, whose
//! proposal their yes takes. An entry is answered by
//! their yes to a gate whose page showed it as it stands now. The promises need an approved design gate and the human's word on
//! each as it stands now: the approvals of the old run are not inherited.

use super::files::is_record;
use crate::flow::decide::{decide, GateKind, Open};
use crate::flow::fingerprint::fingerprint;
use crate::flow::page::Item;
use crate::flowcmd::events::{CLEARED, DECISION_ADDED, GATE_OPENED};
use crate::flowcmd::gather;
use crate::flowcmd::snapshot::{also_from_json, Also};
use crate::oldrun::check::p_section_is_not_carried;
use crate::oldrun::pairs::is_contradiction;
use crate::oldrun::rules::{Now, Standing};
use crate::refusal::{refuse_owned, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeSet;

/// What waits, each as the ids a person knows it by.
#[derive(Default)]
struct Waits {
    rules: Vec<String>,
    /// Entries that no approved gate showed as they stand now: what is not carried, and the contradictions.
    unseen: Vec<String>,
    /// Entries in the ledger, which no gate ever shows.
    in_ledger: Vec<String>,
    /// No design gate of the new intent is approved.
    no_design: Vec<String>,
    /// Promises that no word of the human covers as they stand now, or that are gone since their word.
    promises: Vec<String>,
    /// The clearings of readings that they have not answered.
    cleared: Vec<String>,
}

/// What the human's word does not cover of the design.
struct Design {
    /// Whether a design gate is approved.
    approved: bool,
    /// The promises that are open.
    open: Vec<String>,
    /// The clearings of readings of the run that the human has not answered.
    cleared: Vec<String>,
}

fn design(cx: &Cx, q: &Project, run: &str) -> R<Design> {
    let mut there = cx.at(q);
    let g = gather::gather_any(&mut there, gather::Want { content: false })?;
    let lines = there.log_lines()?;
    let standing = decide(&g.input());
    let mut gates = standing.gates.iter();
    let approved = gates.any(|gate| gate.kind == GateKind::Design && gate.approved);
    // An edit that no judge has seen may be a change as well, and it is on another list until then.
    let open = standing.open_changes.iter().map(|c| c.id.clone());
    let open: BTreeSet<String> = open.chain(standing.needs_verdict).collect();
    let clears = |id: &str| {
        let mut all = lines.iter().filter(|l| l["kind"] == DECISION_ADDED);
        all.any(|l| l["id"] == id && l[CLEARED]["run"] == run)
    };
    let waiting = standing.open_list.into_iter().filter_map(|x| match x {
        Open::Entry(id) | Open::Redo(id) => Some(id),
        Open::Change(_) => None,
    });
    Ok(Design {
        approved,
        open: open.into_iter().collect(),
        cleared: waiting.filter(|id| clears(id)).collect(),
    })
}

/// The entries under "Not carried" and of contradictions that the human has not approved, as those of the records and those of the ledger.
fn entries(cx: &Cx, q: &Project, texts: &[(String, String)]) -> R<(Vec<String>, Vec<String>)> {
    let (pages, _) = gather::parse_records(texts)?;
    let mut there = cx.at(q);
    let g = gather::gather_log(&mut there)?;
    let lines = there.log_lines()?;
    let standing = decide(&g.input());
    // An approval is one of the gate as it was opened last.
    let approved = standing.gates.iter().filter(|gate| gate.approved);
    let openings = approved.filter_map(|gate| {
        let mut newest = lines.iter().rev();
        newest.find(|l| l["kind"] == GATE_OPENED && l["gate"] == gate.name.as_str())
    });
    let shown: Vec<Also> = openings.flat_map(|o| also_from_json(&o["also"])).collect();
    let answered = |item: &Item| {
        let fp = fingerprint(item);
        let on_page = |a: &Also| {
            a.id == item.id
                && a.fp == fp
                && (is_contradiction(item) || p_section_is_not_carried(&a.section))
        };
        // An entry of a kind that the records approve is a promise, and the human may have left it out of their yes.
        shown.iter().any(on_page) || standing.approved.get(&item.id) == Some(&fp)
    };
    let records = q.records_dir();
    let (mut unseen, mut in_ledger) = (Vec::new(), Vec::new());
    for page in &pages {
        let all = page.items.iter();
        for item in all.filter(|i| is_contradiction(i) || p_section_is_not_carried(&i.section)) {
            if !is_record(&records, &page.file) {
                in_ledger.push(item.id.clone());
            } else if !answered(item) {
                unseen.push(item.id.clone());
            }
        }
    }
    Ok((unseen, in_ledger))
}

/// Refuse while something of the move of `run` to `q` waits for the human, and say all of it at once. `rules` is what
/// the check found of each rule, and `texts` are the files of the new intent.
pub(super) fn nothing_waits(
    cx: &Cx,
    q: &Project,
    run: &str,
    rules: &[(String, Now)],
    texts: &[(String, String)],
) -> R<()> {
    let (unseen, in_ledger) = entries(cx, q, texts)?;
    let design = design(cx, q, run)?;
    let proposed = Standing::of(cx.project(), Some(q.space()))?.waiting(run, rules);
    let named = proposed.iter().map(|(proposal, old)| {
        let of = [("proposal", proposal.as_str()), ("old", old)];
        t("oldrun.done.waits.rule", &of)
    });
    let waits = Waits {
        rules: named.collect(),
        unseen,
        in_ledger,
        no_design: Vec::from_iter((!design.approved).then(|| q.intent().to_string())),
        promises: Vec::from_iter(design.open.into_iter().filter(|_| design.approved)),
        cleared: design.cleared,
    };
    let (mut because, mut steps) = (Vec::new(), Vec::new());
    for (what, ids) in [
        ("rules", &waits.rules),
        ("ledger", &waits.in_ledger),
        ("design", &waits.no_design),
        ("promises", &waits.promises),
        ("cleared", &waits.cleared),
        ("entries", &waits.unseen),
    ] {
        if ids.is_empty() {
            continue;
        }
        let of = [("ids", ids.join(", ")), ("intent", q.intent().to_string())];
        let of = of.each_ref().map(|(name, text)| (*name, text.as_str()));
        because.push(t(&format!("oldrun.done.waits.{what}.because"), &of));
        steps.push(t(&format!("oldrun.done.waits.{what}.step"), &of));
    }
    if because.is_empty() {
        return Ok(());
    }
    Err(refuse_owned(
        t("oldrun.done.waits.refused", &[("run", run)]),
        because.join("; "),
        steps,
        t("oldrun.done.waits.worked_when", &[]),
    ))
}
