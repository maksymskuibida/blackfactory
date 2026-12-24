//! What is known about the newest verification, for `bf verify show`, for the ledger and status views, and for
//! the page of the final gate. It reads what the log and the receipts say and what the deciding function
//! says; it decides nothing.

use crate::around::cleanup::{self, Presence};
use crate::around::sizes;
use crate::evidence::Receipt;
use crate::flow::decide::{abandoned_entry, decide, ChangeKind, Ev, Open, OpenChange, Standing};
use crate::flowcmd::events::EntryText;
use crate::flowcmd::events::VERIFY_STARTED;
use crate::flowcmd::gate::placed;
use crate::flowcmd::gather::{gather, gather_any, parse_refusal, Gathered, Want};
use crate::flowcmd::pagedata::{row_id, Entry, Section};
use crate::flowcmd::{openlist, snapshot};
use crate::reader::own;
use crate::refusal::{err, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util::rfc3339;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::Duration;

/// One named receipt as the page tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub id: String,
    pub name: String,
    pub command: String,
    pub exit: Option<i64>,
    pub sealed: bool,
    /// The runs under the same name in the same verification that failed.
    pub failed: Vec<String>,
}

/// One promise in the newest verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result_ {
    pub id: String,
    /// `None` when the verification says nothing about this promise.
    pub passed: Option<bool>,
    pub proven: bool,
    pub said: String,
    pub steps: String,
    pub proof: Vec<Proof>,
}

/// The newest verification that counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub n: u64,
    pub asker: String,
    pub holder: String,
    pub current: bool,
    pub passing: bool,
    /// When the holder's session first met the engine here; `None` when that is not known.
    pub first_seen: Option<u64>,
    /// (repository, commit, hash of files).
    pub content: Vec<(String, String, String)>,
    pub results: Vec<Result_>,
    /// What the checks could not see because it was not on the machine, in words.
    pub gaps: Vec<String>,
    /// What was missing at the start in a repository that no receipt of the record is about.
    pub gaps_at_start: Vec<String>,
}

fn proof_of(id: &str, receipts: &[Receipt]) -> Proof {
    let found = receipts.iter().find(|r| r.id() == id);
    let text = |k: &str| {
        found
            .and_then(|r| r.v.get(k))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                other => other.to_string(),
            })
            .unwrap_or_default()
    };
    let failed_beside = |r: &Receipt| {
        let same = |k: &str| found.is_some_and(|f| f.v.get(k) == r.v.get(k));
        r.seal_ok
            && r.id() != id
            && r.v["exit"].as_i64() != Some(0)
            && ["check", "verification", "intent", "repo"]
                .into_iter()
                .all(same)
    };
    Proof {
        id: id.to_string(),
        name: text("check"),
        command: text("command"),
        exit: found.and_then(|r| r.v.get("exit")).and_then(|v| v.as_i64()),
        sealed: found.is_some_and(|r| r.seal_ok),
        failed: receipts
            .iter()
            .filter(|r| failed_beside(r))
            .map(|r| r.id().to_string())
            .collect(),
    }
}

/// The newest verification that counts, with what its record says of each promise. `raw` is the log as
/// written, for the words and receipts that the typed events do not carry.
pub fn of(
    g: &Gathered,
    standing: &Standing,
    raw: &[Value],
    receipts: &[Receipt],
) -> Option<Summary> {
    let v = standing.verification.as_ref()?;
    let n = v.n;
    let (content, items) = g.log.events.iter().rev().find_map(|e| match e {
        Ev::VerifyRecorded {
            n: m,
            content,
            items,
            ..
        } if *m == n => Some((content, items)),
        _ => None,
    })?;
    let line = raw
        .iter()
        .rev()
        .find(|e| e["kind"] == "verify.recorded" && e["n"].as_u64() == Some(n));
    let written = |id: &str| -> Option<&Value> {
        line?
            .get("items")?
            .as_array()?
            .iter()
            .find(|i| i["id"].as_str() == Some(id))
    };
    let results = g
        .promises
        .iter()
        .map(|p| {
            let item = items.iter().find(|i| i.id == p.id);
            let w = written(&p.id);
            let text = |k: &str| {
                w.and_then(|w| w[k].as_str())
                    .unwrap_or_default()
                    .to_string()
            };
            Result_ {
                id: p.id.clone(),
                passed: item.map(|i| i.pass),
                proven: item.is_some_and(|i| i.receipts_ok),
                said: text("said"),
                steps: text("steps"),
                proof: w
                    .and_then(|w| w["receipts"].as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .map(|id| proof_of(id, receipts))
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect();
    // Each receipt says it for its run. The start says it for a repository that nothing was run in.
    let named: HashSet<&str> = line
        .and_then(|l| l["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|i| i["receipts"].as_array())
        .flatten()
        .filter_map(|x| x.as_str())
        .collect();
    let named = |r: &&Receipt| r.seal_ok && named.contains(r.id());
    let runs: Vec<&Receipt> = receipts.iter().filter(named).collect();
    let gaps = runs.iter().filter_map(|r| r.v["gaps"].as_str());
    let gaps: BTreeSet<&str> = gaps.flat_map(|x| x.split("; ")).collect();
    let started = raw
        .iter()
        .find(|e| e["kind"] == VERIFY_STARTED && e["n"].as_u64() == Some(n));
    let at_start = started.and_then(|e| e["gaps"].as_array());
    let not_run = |of: &&Value| runs.iter().all(|r| r.v["repo"] != of["repo"]);
    let at_start = at_start.into_iter().flatten().filter(not_run);
    let at_start = at_start.filter_map(|of| of["gaps"].as_array()).flatten();
    let at_start = at_start.filter_map(|x| x.as_str());
    Some(Summary {
        n,
        asker: v.asker.clone(),
        holder: v.holder.clone(),
        current: v.current,
        passing: v.passing,
        first_seen: line.and_then(|l| l["first_seen"].as_u64()),
        content: content
            .repos
            .iter()
            .map(|r| (r.repo.clone(), r.commit.clone(), r.files_hash.clone()))
            .collect(),
        results,
        gaps: gaps
            .into_iter()
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect(),
        gaps_at_start: at_start.map(str::to_string).collect(),
    })
}

/// Gather the facts as they are now and give the newest verification that counts.
pub fn current(cx: &mut Cx) -> R<Option<Summary>> {
    let g = gather_any(cx, Want { content: true })?;
    summed(cx, &g)
}

fn summed(cx: &mut Cx, g: &Gathered) -> R<Option<Summary>> {
    let standing = decide(&g.input());
    let raw = cx.log_lines()?;
    cx.renew()?;
    let receipts = cx.receipts()?;
    Ok(of(g, &standing, &raw, &receipts))
}

/// The number in the name of a verification: `V-3` or `3`.
pub fn number(asked: &str) -> Option<u64> {
    asked.strip_prefix("V-").unwrap_or(asked).parse().ok()
}

/// The verification named `V-n`, whether or not a newer one counts: the deciding function is asked with the
/// records of the other verifications left out.
pub fn numbered(cx: &mut Cx, asked: &str) -> R<Summary> {
    let n = number(asked);
    let mut g = gather(cx, None, Want { content: true })?;
    let started = |e: &Ev| matches!(e, Ev::VerifyStarted { n: m, .. } if Some(*m) == n);
    let is_started = g.log.events.iter().any(started);
    let recorded = |e: &Ev| matches!(e, Ev::VerifyRecorded { n: m, .. } if Some(*m) == n);
    let gone = |e: &Ev| matches!(e, Ev::VerifyAbandoned { n: m, .. } if Some(*m) == n);
    let is_abandoned = g.log.events.iter().any(gone);
    let is_recorded = g.log.events.iter().any(recorded);
    g.log
        .events
        .retain(|e| !matches!(e, Ev::VerifyRecorded { .. }) || recorded(e));
    let why = match (is_started, is_recorded) {
        (false, _) => "verify.show.not_started",
        (true, false) if is_abandoned => "verify.show.abandoned",
        (true, false) => "verify.show.not_recorded",
        (true, true) => match summed(cx, &g)? {
            Some(found) => return Ok(found),
            None => "verify.show.not_counted",
        },
    };
    Err(err(t(why, &[("asked", asked)])))
}

/// The name of a verification.
pub fn name(s: &Summary) -> String {
    name_of(s.n)
}

fn name_of(n: u64) -> String {
    ["V", &n.to_string()].join("-")
}

/// What the checks could not see, as one sentence for the top of the page; empty when nothing was missing.
fn caution(s: &Summary) -> String {
    let said = |key: &str, gaps: &[String]| match gaps.is_empty() {
        true => None,
        false => Some(t(key, &[("gaps", &gaps.join("; "))])),
    };
    let ran = said("verify.final.gaps", &s.gaps);
    let all = ran
        .into_iter()
        .chain(said("verify.final.gaps_at_start", &s.gaps_at_start));
    all.collect::<Vec<_>>().join(" ")
}

/// The words of `bf verify show`.
pub fn text(s: Option<&Summary>) -> String {
    let Some(s) = s else {
        return t("verify.show.none", &[]);
    };
    let state = t(
        if s.current {
            "verify.final.current"
        } else {
            "verify.final.stale"
        },
        &[],
    );
    let verdict = t(
        if s.passing {
            "verify.show.passing"
        } else {
            "verify.show.not_passing"
        },
        &[],
    );
    let mut lines = vec![t(
        "verify.show.line",
        &[
            ("n", &s.n.to_string()),
            ("state", &state),
            ("verdict", &verdict),
            ("holder", &s.holder),
            ("asker", &s.asker),
        ],
    )];
    for r in &s.results {
        lines.push(t(
            "verify.show.item",
            &[
                ("id", &r.id),
                ("result", &result_word(r)),
                ("said", &r.said),
            ],
        ));
    }
    lines.push(first_seen_line(s));
    lines.join("\n")
}

/// The summary as the views read it.
pub fn json(s: Option<&Summary>) -> Value {
    let Some(s) = s else {
        return json!({"verification": null});
    };
    json!({
        "verification": format!("V-{}", s.n),
        "asker": s.asker,
        "holder": s.holder,
        "current": s.current,
        "passing": s.passing,
        "first_seen": s.first_seen,
        "gaps": s.gaps,
        "gaps_at_start": s.gaps_at_start,
        "content": s.content.iter().map(|(repo, commit, files)| json!({
            "repo": repo, "commit": commit, "files_hash": files,
        })).collect::<Vec<_>>(),
        "results": s.results.iter().map(|r| json!({
            "id": r.id, "passed": r.passed, "proven": r.proven, "said": r.said, "steps": r.steps,
            "receipts": r.proof.iter().map(|p| json!({
                "id": p.id, "name": p.name, "command": p.command, "exit": p.exit, "sealed": p.sealed, "failed_runs": p.failed,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn first_seen_line(s: &Summary) -> String {
    match s.first_seen {
        Some(secs) => t("verify.final.first_seen", &[("when", &rfc3339(secs))]),
        None => t("verify.final.first_seen_unknown", &[]),
    }
}

fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

fn proof_line(p: &Proof) -> String {
    let exit = p.exit.map_or_else(|| "?".to_string(), |e| e.to_string());
    let sealed = t(
        if p.sealed {
            "verify.final.sealed"
        } else {
            "verify.final.not_sealed"
        },
        &[],
    );
    let mut line = t(
        "verify.final.proof",
        &[
            ("id", &p.id),
            ("name", &p.name),
            ("command", &p.command),
            ("exit", &exit),
            ("sealed", &sealed),
        ],
    );
    if !p.failed.is_empty() {
        let failed = [("name", p.name.as_str()), ("ids", &p.failed.join(", "))];
        line.push(' ');
        line.push_str(&t("verify.final.failed_runs", &failed));
    }
    line
}

/// The word for the result of one promise.
fn result_word(r: &Result_) -> String {
    t(
        match (r.passed, r.proven) {
            (None, _) => "verify.show.unchecked",
            (Some(true), true) => "verify.show.pass",
            (Some(true), false) => "verify.show.unproven",
            (Some(false), _) => "verify.show.fail",
        },
        &[],
    )
}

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
    let mut out = vec![Entry {
        id: name(s),
        kind: t("verify.final.kind", &[]),
        sentence: t(
            "verify.final.who",
            &[("holder", &s.holder), ("asker", &s.asker)],
        ),
        parts: vec![("more".into(), facts.join("\n")), ("state".into(), state)],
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

/// What was built, from Claude's own ledger as `bf ledger` reads it. A ledger that does not read stops
/// nothing: the section says where it fails and shows the last version that read.
fn built_section(p: &Project) -> Section {
    let ledger = crate::cli::ledger_cmd::read_ledger(p);
    // The page is built from the data folder, and a picture is named from the folder of the ledger.
    let (from, to) = (p.layout.intent_git(), crate::flowcmd::gather::data_dir(p));
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let entries = ledger
        .view
        .iter()
        .flat_map(|v| list(v, "sections"))
        .flat_map(|s| list(&s, "groups"))
        .flat_map(|g| list(&g, "items"))
        .map(|i| Entry {
            id: row_id("ledger", &text(&i["id"])),
            kind: text(&i["kind"]),
            sentence: text(&i["sentence"]),
            parts: list(&i, "parts")
                .iter()
                .map(|part| match text(&part[0]).as_str() {
                    "" => ("more".to_string(), text(&part[1])),
                    "picture" => ("picture".to_string(), placed(&text(&part[1]), &from, &to)),
                    name => (name.to_string(), text(&part[1])),
                })
                .collect(),
        })
        .collect();
    let mut out = section(
        "verify.final.built_title",
        "verify.final.built_none",
        entries,
    );
    if let Some(fault) = ledger.fault {
        out.note = fault;
    }
    out
}

fn section(title: &str, none: &str, entries: Vec<Entry>) -> Section {
    Section {
        folded: false,
        face: String::new(),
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
pub fn final_parts(cx: &mut Cx, g: &Gathered, standing: &Standing) -> R<(String, Vec<Section>)> {
    let raw = cx.log_lines()?;
    let unsealed = own::covered_decisions(cx)?;
    cx.renew()?;
    let receipts = cx.receipts()?;
    let summary = of(g, standing, &raw, &receipts);
    let caution = summary.as_ref().map(caution).unwrap_or_default();
    let verification = summary
        .as_ref()
        .map(verification_entries)
        .unwrap_or_default();
    let sections = vec![
        section(
            "verify.final.list_title",
            "verify.final.list_none",
            answers(g, standing, &unsealed)?,
        ),
        section("verify.final.title", "verify.final.none", verification),
        built_section(cx.project()),
        section(
            "verify.final.cleanup_title",
            "verify.final.cleanup_none",
            cleanup_entries(cx.project(), &raw),
        ),
    ];
    Ok((caution, sections))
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
    crate::cli::cleanup_cmd::keep_targets(p, &list);
    let named = crate::cli::cleanup_cmd::named(p, &list);
    let nobodys = crate::cli::cleanup_cmd::nobodys(p, &named);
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
