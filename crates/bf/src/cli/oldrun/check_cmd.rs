//! `bf oldrun check`: whether the new files account for everything the human approved and said.

use super::super::{out, Args};
use super::files::{is_record, new_files};
use super::outside::not_looked;
use super::{facts_of, reading_cmd, run_of};
use crate::flow::fingerprint::LEFT_OUT;
use crate::flow::page::Page;
use crate::oldrun::reading::Readings;
use crate::oldrun::{check, facts, idea, kept, pairs, readback, rules};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The space of the intent whose records lie in `dir`, or nothing for a folder that belongs to no intent.
fn space_of_records(p: &Project, dir: &str) -> Option<String> {
    let real = |x: &Path| fs::canonicalize(x).ok();
    let (dir, factory) = (real(Path::new(dir))?, real(&p.factory())?);
    let below = dir.strip_prefix(factory).ok()?;
    let parts: Vec<String> = below
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["spaces", space, "intents", _, ..] => Some(space.to_string()),
        ["records", ..] => Some(crate::store::layout::DEFAULT_SPACE.to_string()),
        _ => None,
    }
}

/// What the check finds in these files, and how their readings stand.
pub(super) struct Looked {
    pub report: check::Report,
    pub readings: Readings,
    /// The contradictions between approved texts, with what is wrong with an entry.
    pub pairs: pairs::Found,
    /// The items of the records with a part `state:`. No approval covers what stands there.
    pub states: Vec<String>,
    /// The entries of what is not carried that stand outside the records, where no gate shows them.
    pub in_ledger: Vec<String>,
    /// How many lines of the promises are the approved words themselves.
    pub lines: kept::Counts,
}

impl Looked {
    /// How many gaps the files have.
    pub fn gaps(&self) -> usize {
        self.report.gaps.len() + self.pairs.faults.len() + self.states.len() + self.in_ledger.len()
    }

    /// Whether the files account for everything.
    pub fn ok(&self) -> bool {
        self.gaps() == 0 && self.report.ok()
    }

    /// The report as lines for a person, the gaps last.
    pub fn lines(&self) -> Vec<String> {
        let mut out = self.report.lines();
        out.extend(self.lines.said());
        out.extend(self.pairs.faults.iter().map(pairs::Fault::words));
        let state = |id: &String| strings::t("oldrun.check.gap.state", &[("id", id)]);
        out.extend(self.states.iter().map(state));
        let ledger = |id: &String| strings::t("oldrun.check.gap.ledger", &[("id", id)]);
        out.extend(self.in_ledger.iter().map(ledger));
        out
    }
}

/// The contradictions in these files.
fn pairs_of(
    f: &facts::Facts,
    dir: &str,
    texts: &[(String, String)],
    said: pairs::Said,
) -> pairs::Found {
    let Ok((pages, _)) = crate::flowcmd::gather::parse_records(texts) else {
        return pairs::Found::default();
    };
    let approved = pairs::approved_texts(f);
    let against = pairs::Against {
        texts: &approved,
        said,
    };
    let dir = Path::new(dir);
    let pages: Vec<_> = pages.iter().map(|p| (p, is_record(dir, &p.file))).collect();
    pairs::look(&against, &pages)
}

/// The items of the records that say something in a part that no fingerprint covers.
fn with_state(dir: &str, pages: &[Page]) -> Vec<String> {
    let records = pages.iter().filter(|p| is_record(Path::new(dir), &p.file));
    let items = records.flat_map(|p| &p.items);
    let items = items.filter(|i| i.parts.iter().any(|(name, _)| name == LEFT_OUT));
    items.map(|i| i.id.clone()).collect()
}

/// The entries under "Not carried" that stand in no record. A contradiction there is a fault of [`pairs::look`].
fn in_ledger(dir: &Path, pages: &[Page]) -> Vec<String> {
    let others = pages.iter().filter(|p| !is_record(dir, &p.file));
    let items = others.flat_map(|p| &p.items);
    let entries = items.filter(|i| check::p_section_is_not_carried(&i.section));
    entries
        .filter(|i| !pairs::is_contradiction(i))
        .map(|i| i.id.clone())
        .collect()
}

/// Look at the files: what they lack, how they are read and what contradicts itself.
pub(super) fn look(cx: &Cx, f: &facts::Facts, dir: &str, texts: &[(String, String)]) -> R<Looked> {
    let p = cx.project();
    let files: Vec<check::File> = texts
        .iter()
        .map(|(name, text)| check::File {
            name,
            text,
            is_record: is_record(Path::new(dir), name),
        })
        .collect();
    // A folder outside every intent says nothing, but the start of the move names the intent.
    let moves_to = || crate::oldrun::moves_to(p, &f.run);
    let to_space =
        space_of_records(p, dir).or_else(|| Some(moves_to()?.split('/').next()?.to_string()));
    let theirs = reading_cmd::theirs(cx, &f.run)?;
    let said = |words: &str, ids: &[&str]| theirs.as_ref()?.answers(words, ids);
    let standing = rules::Standing::of(p, to_space.as_deref())?;
    let report = check::run(f, &files, &standing, &said);
    // Files that cannot be parsed are gaps already, and nobody can read them before that is mended.
    let pages = crate::flowcmd::gather::parse_records(texts);
    let states = pages.as_ref().ok().map(|(pages, _)| with_state(dir, pages));
    let states = states.unwrap_or_default();
    let ledger = pages.as_ref().ok();
    let ledger = ledger.map(|(pages, _)| in_ledger(Path::new(dir), pages));
    let pages = pages.ok().map(|(pages, _)| pages);
    let items = pages
        .as_ref()
        .map(|p| readback::items_told(f, p, &[], &said));
    let mut items = items.unwrap_or_default();
    let mut lines = kept::Counts::default();
    for item in items.iter().filter(|i| i.promise) {
        lines.add(
            item.conditions
                .iter()
                .map(|c| (c.kept, !c.units.is_empty())),
        );
    }
    let readings = reading_cmd::stand_and_left(cx, &f.run, &mut items, pages.as_deref())?;
    Ok(Looked {
        report,
        readings,
        pairs: pairs_of(f, dir, texts, &said),
        states,
        in_ledger: ledger.unwrap_or_default(),
        lines,
    })
}

pub(super) fn cmd_check(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let (run, space, intent, log) = run_of(args, p)?;
    let (dir, texts) = new_files(args, &run)?;
    let f = facts_of(cx, &run, &space, &intent, &log)?;
    let looked = look(cx, &f, &dir, &texts)?;
    let (report, readings) = (&looked.report, &looked.readings);
    let ids_only = strings::t(
        "oldrun.check.ids_only",
        &[
            ("run", &run),
            ("dir", &crate::remote::shown_dir(dir.as_ref())),
        ],
    );
    let mut lines = looked.lines();
    let idea_lost = idea::lost(&f, &log);
    lines.extend(idea_lost.clone());
    lines.extend(readings.lines());
    lines.push(ids_only.clone());
    let (outside, where_to_look) = not_looked(&run);
    lines.push(where_to_look);
    let rules: Vec<Value> = report
        .rules
        .iter()
        .map(|(id, now)| json!({"rule": id, "now": now}))
        .collect();
    let v = json!({"run": run, "ok": looked.ok() && readings.complete() && readings.left.is_empty(), "total": report.total, "accounted": report.accounted(), "gaps": looked.gaps(), "unrecorded": report.unrecorded, "no_record": report.no_record, "rules": rules, "partial": report.partial, "plan_fields": report.plan_fields, "lines": looked.lines, "readings": readings.json(), "outside_git": outside, "idea_lost": idea_lost, "note": ids_only});
    out(args, &v, || lines.join("\n"));
    if !looked.ok() {
        return Err(from_key(
            "oldrun.check.open",
            &[("gaps", &looked.gaps().to_string())],
        ));
    }
    // First what the migrator has to mend, because the "no" for what is unread says that its part is done.
    reading_cmd::none_left("oldrun.check", &run, readings)?;
    match readings.complete() {
        true => Ok(()),
        false => Err(reading_cmd::open("oldrun.check", &run, readings)),
    }
}
