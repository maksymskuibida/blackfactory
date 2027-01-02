//! The sections of the page of the final gate that the engine writes itself.

use super::gate::placed;
use super::gather::{parse_refusal, Gathered};
use super::pagedata::{row_id, Entry, Folded, Section};
use super::{openlist, snapshot};
use crate::flow::decide::{abandoned_entry, ChangeKind, Ev, Open, OpenChange, Standing};
use crate::refusal::R;
use crate::standing::cleanup::{self, Presence};
use crate::standing::{own, sizes};
use crate::state::flow::EntryText;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::verify::checks::wishes_not_met;
use crate::verify::kept;
use crate::verify::summary::{
    caution, first_seen_line, name, of, proof_line, result_word, short, Summary,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The verification section of the final gate: who verified on what, then one row for each promise. A
/// promise stands on the page itself under its own id, so its row has an id of the verification.
pub fn verification_entries(s: &Summary) -> Vec<Entry> {
    let mut facts: Vec<String> = s
        .content
        .iter()
        .map(|(repo, commit, files)| {
            t(
                "verify.final.content_line",
                &[
                    ("repo", repo),
                    ("commit", short(commit)),
                    ("files", short(files)),
                ],
            )
        })
        .collect();
    facts.push(first_seen_line(s));
    let state = t(
        if s.current {
            "verify.final.current"
        } else {
            "verify.final.stale"
        },
        &[],
    );
    let who = t(
        match s.of_nothing {
            true => "verify.final.who_nothing",
            false => "verify.final.who",
        },
        &[("holder", &s.holder), ("asker", &s.asker)],
    );
    let sentence = match s.of_nothing {
        true => "verify.final.checked_nothing",
        false => "verify.final.checked",
    };
    let mut out = vec![Entry {
        id: name(s),
        kind: t("verify.final.kind", &[]),
        sentence: t(sentence, &[]),
        parts: vec![
            ("more".into(), facts.join("\n")),
            ("who".into(), who),
            ("state".into(), state),
        ],
    }];
    for r in &s.results {
        let what = match r.passed {
            None => t("verify.final.unchecked", &[]),
            Some(_) => r.said.clone(),
        };
        let mut proof: Vec<String> = r.proof.iter().map(proof_line).collect();
        if !r.steps.trim().is_empty() {
            proof.push(t("verify.final.steps", &[("steps", &r.steps)]));
        }
        let mut parts = vec![("more".to_string(), proof.join("\n"))];
        if r.passed == Some(true) && !r.proven {
            parts.push(("state".into(), t("verify.final.unproven", &[])));
        }
        out.push(Entry {
            id: row_id(&name(s), &r.id),
            kind: result_word(r),
            sentence: t("verify.final.row", &[("id", &r.id), ("said", &what)]),
            parts,
        });
    }
    if !s.failed_runs.is_empty() {
        let runs = s.failed_runs.iter().map(|(id, name, command)| {
            let values = [("id", id.as_str()), ("name", name), ("command", command)];
            t("verify.final.failed_run", &values)
        });
        let runs: Vec<String> = runs.collect();
        let n = runs.len().to_string();
        out.push(Entry {
            id: row_id(&name(s), "failed"),
            kind: t("verify.final.failed_kind", &[]),
            sentence: t("verify.final.failed_all", &[("n", &n)]),
            parts: vec![("more".into(), runs.join("\n"))],
        });
    }
    out
}

/// What stood on the list for the human and has its answer: each decision the human kept, or asked to redo
/// and then kept, and each change the human approved, with both texts. What still waits stands on the open
/// list of the page, and a note was never in front of the human. `unsealed` are the covered lines that
/// carry no seal.
pub fn answers(
    g: &Gathered,
    standing: &Standing,
    unsealed: &[(String, EntryText)],
) -> R<Vec<Entry>> {
    let mut important: BTreeSet<String> = BTreeSet::new();
    let mut redone: BTreeSet<&str> = BTreeSet::new();
    for e in &g.log.events {
        match e {
            Ev::Decision {
                id,
                important: true,
            }
            | Ev::PolicyEdited { id } => {
                important.insert(id.clone());
            }
            Ev::VerifyAbandoned { n, .. } => {
                important.insert(abandoned_entry(*n));
            }
            Ev::Redone { entry } => {
                redone.insert(entry);
            }
            _ => {}
        }
    }
    let waits = |id: &str| {
        standing
            .open_list
            .iter()
            .any(|o| matches!(o, Open::Entry(e) | Open::Redo(e) if e == id))
    };
    let answered = |mut e: Entry, key: &str| {
        e.id = row_id("answer", &e.id);
        e.parts.retain(|(name, _)| name != "state");
        e.parts.push(("state".into(), t(key, &[])));
        e
    };
    let mut out: Vec<Entry> = important
        .iter()
        .filter(|id| !waits(id))
        .map(|id| {
            let key = if redone.contains(id.as_str()) {
                "verify.final.redone"
            } else {
                "verify.final.kept"
            };
            let mut e = openlist::filed_entry(id, g.log.entries.get(id), false);
            // The line on what "keep" leaves is for an entry that still waits.
            if e.kind == "policy" {
                e.sentence = e.sentence.lines().next().unwrap_or("").to_string();
            }
            answered(e, key)
        })
        .collect();
    out.extend(unsealed.iter().map(|(id, text)| {
        answered(
            openlist::filed_entry(id, Some(text), false),
            "verify.final.kept",
        )
    }));
    let now = snapshot::take(&g.pages).map_err(|e| parse_refusal(&e))?;
    for c in &standing.kept_changes {
        let (kind, key) = match (&c.from, &c.to) {
            (_, None) => (ChangeKind::Removed, "verify.final.change.removed"),
            (None, _) => (ChangeKind::Added, "verify.final.change.added"),
            _ => (ChangeKind::Edited, "verify.final.change.edited"),
        };
        let mut e = openlist::change_entry(
            g,
            &now,
            &OpenChange {
                id: c.id.clone(),
                kind,
                approved: c.from.clone(),
                now: c.to.clone(),
                listed: true,
                redo: false,
            },
        );
        e.id = c.id.clone();
        e.sentence = t(key, &[("id", &c.id)]);
        out.push(answered(e, "verify.final.approved"));
    }
    Ok(out)
}

fn plain(v: &Value) -> String {
    crate::util::without_controls(v.as_str().unwrap_or(""))
}

/// The parts of a ledger row in a form that the page takes: each name once, but for those that a page shows several of.
fn ledger_parts(parts: &[Value], from: &Path, to: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in parts {
        let (name, text) = (part[0].as_str().unwrap_or(""), plain(&part[1]));
        let text = text.as_str();
        if text.is_empty() {
            continue;
        }
        let (name, text) = match name {
            "" => ("more", text.to_string()),
            // The engine's own words for a kept text and for the id of a row.
            "old" | "id" => ("more", format!("{name}: {text}")),
            // One that is not there stays as it was written, and the page shows it as text.
            "picture"
                if from
                    .join(text.split('|').next().unwrap_or("").trim())
                    .is_file() =>
            {
                (name, placed(text, from, to))
            }
            _ => (name, text.to_string()),
        };
        let many = ["link", "picture", "code"].contains(&name);
        match out.iter_mut().find(|(n, _)| n == name && !many) {
            Some((_, before)) => {
                before.push('\n');
                before.push_str(&text);
            }
            None => out.push((name.to_string(), text)),
        }
    }
    out
}

/// What was built, from Claude's own ledger as `bf ledger` reads it. A ledger that is no text stops
/// nothing: the section says so and shows the last version that read.
fn built_section(p: &Project) -> Section {
    let ledger = crate::standing::ledger::read_ledger(p);
    // The page is built from the data folder, and a picture is named from the folder of the ledger.
    let (from, to) = (p.layout.intent_git(), super::gather::data_dir(p));
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let entries = ledger
        .view
        .iter()
        .flat_map(|v| list(v, "sections"))
        .flat_map(|s| list(&s, "groups"))
        .flat_map(|g| list(&g, "items"))
        .map(|i| Entry {
            // A plain sentence and a line that is no item have neither an id nor a kind.
            id: match plain(&i["id"]).as_str() {
                "" => row_id("ledger", &format!("line-{}", i["line"])),
                id => row_id("ledger", id),
            },
            kind: match plain(&i["kind"]).as_str() {
                "" => t("around.ledger.plain", &[]),
                kind => kind.to_string(),
            },
            // A line with nothing in it that can be read stands as a bare `-` does.
            sentence: Some(plain(&i["sentence"]))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".into()),
            parts: ledger_parts(&list(&i, "parts"), &from, &to),
        })
        .collect();
    let mut out = section(
        "verify.final.built_title",
        "verify.final.built_none",
        entries,
    );
    out.as_written = true;
    if let Some(fault) = ledger.fault {
        out.note = fault;
    }
    out
}

/// What to add to the ledger when a final page has nothing to say of what was built.
pub(super) fn built_warning(p: &Project, sections: &[Section]) -> Option<String> {
    let title = t("verify.final.built_title", &[]);
    let built = sections.iter().find(|s| s.name == title)?;
    let path = crate::remote::shown_dir(&p.layout.intent_git().join(crate::standing::ledger::FILE));
    let warning = || t("verify.final.built_warn", &[("path", &path)]);
    built.entries.is_empty().then(warning)
}

fn section(title: &str, none: &str, entries: Vec<Entry>) -> Section {
    Section {
        answered: false,
        as_written: false,
        name: t(title, &[]),
        note: if entries.is_empty() {
            t(none, &[])
        } else {
            String::new()
        },
        entries,
    }
}

/// The sections of the final gate that the engine writes itself, besides the open list: the answered lines
/// of the list for the human, the verification with the proof of each promise, what was built, and the
/// cleanup list with its sizes. Before them stands the caution for the top of the page.
pub fn final_parts(
    cx: &mut Cx,
    g: &Gathered,
    standing: &Standing,
) -> R<(String, Vec<Folded>, Vec<Section>)> {
    let raw = cx.log_lines()?;
    let unsealed = own::covered_decisions(cx)?;
    cx.renew()?;
    let receipts = cx.receipts()?;
    let summary = of(g, standing, &raw, &receipts);
    let mut caution: Vec<String> = summary.as_ref().map(caution).into_iter().collect();
    if g.promises.is_empty() {
        caution.insert(0, t("verify.final.nothing", &[]));
    }
    let kept = kept::look(cx.project(), &raw, &receipts).page_lines();
    caution.extend(kept.iter().map(|(_, full)| full.clone()));
    let records = |(words, full)| Folded {
        words,
        full,
        of: "records",
    };
    let folded = kept.into_iter().map(records).collect();
    caution.retain(|said| !said.is_empty());
    let caution = caution.join("\n");
    let mut verification = summary
        .as_ref()
        .map(verification_entries)
        .unwrap_or_default();
    let checks = crate::state::checks::fold(&raw);
    verification.extend(wishes_not_met(cx.project(), &checks));
    let answered = Section {
        answered: true,
        ..section(
            "verify.final.list_title",
            "verify.final.list_none",
            answers(g, standing, &unsealed)?,
        )
    };
    let sections = vec![
        answered,
        section("verify.final.title", "verify.final.none", verification),
        built_section(cx.project()),
        section(
            "verify.final.cleanup_title",
            "verify.final.cleanup_none",
            cleanup_entries(cx.project(), &raw),
        ),
    ];
    Ok((caution, folded, sections))
}

/// The time one path on the cleanup list may take to measure.
const MEASURE_CAP: Duration = Duration::from_secs(3);

const MEASURE_THREADS: usize = 4;

/// What is on the cleanup list, each line with its size where the path is on this machine. An entry that
/// was taken off and is gone is not on the list any more. After them stand the worktrees that no entry names.
fn cleanup_entries(p: &Project, raw: &[Value]) -> Vec<Entry> {
    let list = own::whole_cleanup(p, raw);
    // A thing on another machine has no path to look at.
    let path_of = |e: &cleanup::Entry| -> Option<PathBuf> {
        let here = !own::elsewhere(p, &list, e);
        (cleanup::names_a_path(&e.kind) && here).then(|| PathBuf::from(&e.target))
    };
    let paths: Vec<PathBuf> = list
        .entries
        .iter()
        .filter_map(path_of)
        .filter(|x| x.exists())
        .collect();
    let mut measured =
        paths
            .iter()
            .cloned()
            .zip(sizes::measure_all(&paths, MEASURE_THREADS, MEASURE_CAP));
    let sizes: BTreeMap<PathBuf, sizes::Size> = measured
        .by_ref()
        .filter_map(|(k, s)| Some((k, s?)))
        .collect();
    // As for the checklist: what is kept of this intent's paths is brought up to date before it is read.
    crate::standing::cleanup_kept::keep_targets(p, &list);
    let named = crate::standing::cleanup_kept::named(p, &list);
    let nobodys = crate::standing::cleanup_kept::nobodys(p, &named);
    let nobodys = nobodys.iter().map(|x| Entry {
        id: row_id("worktree", &x.path),
        kind: "worktree".to_string(),
        sentence: cleanup::nobody_line(&x.path, &x.runs, x.old),
        parts: Vec::new(),
    });
    list.entries
        .iter()
        .filter_map(|e| {
            let path = path_of(e);
            let presence = match &path {
                None => Presence::NoPath,
                Some(x) if x.exists() => Presence::Still,
                Some(_) => Presence::Gone,
            };
            if e.state == cleanup::State::Done && presence != Presence::Still {
                return None;
            }
            let size = path.and_then(|x| sizes.get(&x));
            Some(Entry {
                id: row_id("cleanup", &e.key),
                kind: e.kind.clone(),
                sentence: own::row_words(p, &list, e, cleanup::line(e, size, presence)),
                parts: Vec::new(),
            })
        })
        .chain(nobodys)
        .collect()
}
