//! `bf legal`: the markets statement and the legal audit with its legal findings. This file belongs
//! to this command group alone; the command line calls its entry point.
//!
//! A legal finding is the record `L-<n>` (the fields the record kind has) plus a detail file in
//! `factory/legal/L-<n>.json` that holds what the record kind has no place for: the markets in free
//! words, the kind of risk in free words, whether research was done, the sources with their grades
//! and the lawyer mark. The engine only validates what it is given (D-18): the lawyer agent does the
//! research with the harness's tools.
//!
//! A finding that carries the lawyer mark becomes a question of the closing stage (`bf legal
//! questions`). It is acknowledged only by that question being answered `A` after a human message
//! that came after the question was asked (D-22, TH-7).

use crate::events;
use crate::refusal::{err, refuse, R};
use crate::schema;
use crate::store::{s, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

/// The reliability grades of a source.
pub const GRADES: &[&str] = &["official", "reliable", "uncertain", "unreliable"];
/// The stage the acknowledgement questions are tagged with.
pub const CLOSE_STAGE: &str = "close";
/// The answer key that acknowledges a finding.
pub const ACK_KEY: &str = "A";

fn detail_dir(p: &Project) -> PathBuf {
    p.layout.intent_git().join("legal")
}

fn detail_path(p: &Project, id: &str) -> PathBuf {
    detail_dir(p).join(format!("{id}.json"))
}

fn read_detail(p: &Project, id: &str) -> Option<Value> {
    fs::read_to_string(detail_path(p, id))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

fn write_detail(p: &Project, id: &str, v: &Value) -> R<()> {
    fs::create_dir_all(detail_dir(p))?;
    util::atomic_write(
        &detail_path(p, id),
        serde_json::to_string_pretty(v)?.as_bytes(),
    )?;
    Ok(())
}

fn text_of(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn bad(because: impl Into<String>) -> crate::refusal::Fail {
    refuse(
        &strings::t("sweep_core.legal.bad.1", &[]),
        because,
        &[
            &strings::t("sweep_core.legal.bad.2", &[]),
            &strings::t("sweep_core.legal.bad.3", &[]),
            &strings::t("sweep_core.legal.bad.4", &[]),
        ],
        &strings::t("sweep_core.legal.bad.5", &[]),
    )
}

fn valid_date(d: &str) -> bool {
    let b: Vec<&str> = d.split('-').collect();
    if b.len() != 3 || b[0].len() != 4 || b[1].len() != 2 || b[2].len() != 2 {
        return false;
    }
    let n: Vec<Option<u32>> = b.iter().map(|x| x.parse::<u32>().ok()).collect();
    match (n[0], n[1], n[2]) {
        (Some(_), Some(m), Some(day)) => (1..=12).contains(&m) && (1..=31).contains(&day),
        _ => false,
    }
}

/// Validate the sources of a finding. Returns what is wrong, one line each.
fn source_problems(sources: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        let n = i + 1;
        let url = text_of(src, "url");
        let linked = url.split_once(':').is_some_and(|(scheme, rest)| {
            matches!(scheme, "http" | "https") && rest.starts_with("//") && rest.len() > 2
        });
        if !linked || url.contains(' ') {
            out.push(strings::t(
                "sweep_core.legal.source_problems.1",
                &[("n", &n.to_string())],
            ));
        }
        if text_of(src, "title").is_empty() {
            out.push(strings::t(
                "sweep_core.legal.source_problems.2",
                &[("n", &n.to_string())],
            ));
        }
        if !valid_date(&text_of(src, "read_on")) {
            out.push(strings::t(
                "sweep_core.legal.source_problems.3",
                &[("n", &n.to_string())],
            ));
        }
        let g = text_of(src, "grade");
        if !GRADES.contains(&g.as_str()) {
            out.push(strings::t(
                "sweep_core.legal.source_problems.4",
                &[
                    ("n", &n.to_string()),
                    ("v2", &GRADES.join(", ").to_string()),
                ],
            ));
        }
        if text_of(src, "why").is_empty() {
            out.push(strings::t(
                "sweep_core.legal.source_problems.5",
                &[("n", &n.to_string())],
            ));
        }
    }
    out
}

/// Validate a legal finding as given. The markets and the kind of risk are free words: any market and
/// any kind of risk is accepted, as long as they are named.
pub fn validate_finding(f: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if text_of(f, "title").is_empty() {
        out.push(strings::t("sweep_core.legal.validate_finding.1", &[]).into());
    }
    match f.get("markets").and_then(|m| m.as_array()) {
        Some(a)
            if !a.is_empty()
                && a.iter()
                    .all(|x| x.as_str().is_some_and(|t| !t.trim().is_empty())) => {}
        _ => out.push(strings::t("sweep_core.legal.validate_finding.2", &[]).into()),
    }
    if text_of(f, "risk").is_empty() {
        out.push(strings::t("sweep_core.legal.validate_finding.3", &[]).into());
    }
    if f.get("lawyer_check").and_then(|v| v.as_bool()).is_none() {
        out.push(strings::t("sweep_core.legal.validate_finding.4", &[]).into());
    }
    let sources: Vec<Value> = match f.get("sources") {
        None => vec![],
        Some(Value::Array(a)) => a.clone(),
        Some(_) => {
            out.push(strings::t("sweep_core.legal.validate_finding.5", &[]).into());
            vec![]
        }
    };
    match f.get("researched").and_then(|v| v.as_bool()) {
        None => out.push(strings::t("sweep_core.legal.validate_finding.6", &[]).into()),
        Some(true) => {
            if sources.is_empty() {
                out.push(strings::t("sweep_core.legal.validate_finding.7", &[]).into());
            }
        }
        Some(false) => {
            if !sources.is_empty() {
                out.push(strings::t("sweep_core.legal.validate_finding.8", &[]).into());
            }
        }
    }
    out.extend(source_problems(&sources));
    if matches!(text_of(f, "outcome").as_str(), "accepted") {
        out.push(strings::t("sweep_core.legal.validate_finding.9", &[]).into());
    }
    if !matches!(
        text_of(f, "outcome").as_str(),
        "" | "open" | "fixed" | "accepted"
    ) {
        out.push(strings::t("sweep_core.legal.validate_finding.10", &[]).into());
    }
    if !matches!(
        text_of(f, "severity").as_str(),
        "" | "critical" | "high" | "medium" | "low"
    ) {
        out.push(strings::t("sweep_core.legal.validate_finding.11", &[]).into());
    }
    out
}

/// A hash of what the human reads in a finding: the record's title, text, severity, where, action,
/// market and links, and the detail's risk, markets, research mark and sources. The closing question
/// is bound to it when it is asked, so a finding changed afterwards (by any put) is no longer the one
/// the human acknowledged. The outcome is left out: it moves without changing what was read.
fn content_hash(f: &Value, d: &Value) -> String {
    let mut v = serde_json::Map::new();
    for k in [
        "title", "text", "severity", "where", "action", "market", "links",
    ] {
        v.insert(k.to_string(), f.get(k).cloned().unwrap_or(Value::Null));
    }
    for k in ["risk", "markets", "researched", "sources"] {
        v.insert(format!("d_{k}"), d.get(k).cloned().unwrap_or(Value::Null));
    }
    let v = Value::Object(v);
    util::sha256_hex(v.to_string().as_bytes())
}

fn is_marked(d: &Value) -> bool {
    d.get("lawyer_check").and_then(|v| v.as_bool()) == Some(true)
}

/// The sequence number of the event that asked the question, if any.
fn asked_seq(log: &events::Log, q: &str) -> Option<u64> {
    log.events
        .iter()
        .find(|e| e["kind"] == "question.asked" && e["question"] == q)
        .and_then(|e| e["seq"].as_u64())
}

/// Whether the question holds a real acknowledgement: answered with the acknowledging key, through
/// the answer command (an answered event in the log), after a human message that came after the
/// question was asked.
fn question_acknowledges(p: &Project, log: &events::Log, st: &events::State, qid: &str) -> R<bool> {
    let Some(q) = p.get_record(qid)? else {
        return Ok(false);
    };
    if s(&q, "kind") != "question" || s(&q, "stage") != CLOSE_STAGE {
        return Ok(false);
    }
    let Some(asked) = asked_seq(log, qid) else {
        return Ok(false);
    };
    let key = q
        .get("answer")
        .and_then(|a| a.get("choice"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    if key != ACK_KEY {
        return Ok(false);
    }
    let turn = q.get("answered_turn").and_then(|v| v.as_u64()).unwrap_or(0);
    let logged = log.events.iter().any(|e| {
        e["kind"] == "question.answered" && e["question"] == qid && e["turn"].as_u64() == Some(turn)
    });
    let human = st.turns.iter().any(|t| t.seq == turn);
    Ok(logged && human && turn > asked)
}

/// Whether a question is still waiting, or was answered with an acknowledgement.
fn question_is_current(p: &Project, log: &events::Log, st: &events::State, qid: &str) -> R<bool> {
    let Some(q) = p.get_record(qid)? else {
        return Ok(false);
    };
    if s(&q, "kind") != "question" {
        return Ok(false);
    }
    // Answered: it counts only as a real acknowledgement. Any other answer, forged or not, means the
    // finding needs asking again.
    if q.get("answer").is_some() {
        return question_acknowledges(p, log, st, qid);
    }
    Ok(true)
}

/// Handoff H-3: the legal findings that are marked and not yet acknowledged, one line each. The close
/// of a checkpoint and of the run asks for them and refuses while there is one. The engine's
/// enforcement part calls it.
pub fn unacknowledged(p: &Project) -> R<Vec<String>> {
    let mut out = Vec::new();
    let findings = p.list_records(schema::kind_by_name("legal"))?;
    let mut ctx: Option<(events::Log, events::State)> = None;
    for f in &findings {
        let id = s(f, "id").to_string();
        let Some(d) = read_detail(p, &id) else {
            continue;
        };
        if !is_marked(&d) {
            continue;
        }
        let title = s(f, "title");
        let qid = text_of(&d, "question");
        if qid.is_empty() {
            out.push(strings::t(
                "sweep_core.legal.unacknowledged.1",
                &[("id", &id.to_string()), ("title", &title.to_string())],
            ));
            continue;
        }
        if text_of(&d, "asked_hash") != content_hash(f, &d) {
            out.push(strings::t(
                "sweep_core.legal.unacknowledged.2",
                &[("id", &id.to_string()), ("title", &title.to_string())],
            ));
            continue;
        }
        if ctx.is_none() {
            ctx = Some((events::load_log(p)?, events::replay(p)?));
        }
        let (log, st) = ctx.as_ref().unwrap();
        if !question_acknowledges(p, log, st, &qid)? {
            out.push(strings::t(
                "sweep_core.legal.unacknowledged.3",
                &[
                    ("id", &id.to_string()),
                    ("title", &title.to_string()),
                    ("qid", &qid.to_string()),
                ],
            ));
        }
    }
    Ok(out)
}

fn read_file(p: &Project, path: &str) -> R<Value> {
    let safe = p.safe_input(std::path::Path::new(path))?;
    let text = fs::read_to_string(&safe).map_err(|e| {
        refuse(
            strings::t(
                "sweep_core.legal.read_file.1",
                &[("path", &path.to_string())],
            ),
            strings::t("sweep_core.legal.read_file.2", &[("e", &e.to_string())]),
            &[&strings::t("sweep_core.legal.read_file.3", &[])],
            &strings::t("sweep_core.legal.read_file.4", &[]),
        )
    })?;
    let parsed: Result<Value, String> = if path.ends_with(".json") {
        serde_json::from_str(&text).map_err(|e| e.to_string())
    } else {
        toml::from_str(&text).map_err(|e| e.to_string())
    };
    parsed.map_err(|e| {
        refuse(
            strings::t(
                "sweep_core.legal.read_file.1",
                &[("path", &path.to_string())],
            ),
            strings::t(
                "sweep_core.legal.read_file.5",
                &[("v1", &e.replace('\n', " ").to_string())],
            ),
            &[&strings::t("sweep_core.legal.read_file.6", &[])],
            &strings::t("sweep_core.legal.read_file.4", &[]),
        )
    })
}

/// File a legal finding: validate it, write the record and its detail. A finding put again by its ID
/// is replaced, and its closing question is dropped: what the human acknowledged is no longer it.
pub fn file_finding(p: &Project, f: &Value) -> R<Value> {
    let problems = validate_finding(f);
    if !problems.is_empty() {
        return Err(bad(problems.join("; ")));
    }
    let kind = schema::kind_by_name("legal")
        .ok_or_else(|| err(&strings::t("sweep_core.legal.file_finding.1", &[])))?;
    let markets: Vec<String> = f["markets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|x| x.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut rec = json!({
        "kind": "legal",
        "title": text_of(f, "title"),
        "market": markets.join(", "),
        "outcome": if text_of(f, "outcome").is_empty() { "open".to_string() } else { text_of(f, "outcome") },
    });
    for k in ["text", "severity", "where", "action"] {
        let v = text_of(f, k);
        if !v.is_empty() {
            rec[k] = json!(v);
        }
    }
    if let Some(l) = f.get("links") {
        rec["links"] = l.clone();
    }
    let given = text_of(f, "id");
    let id = if given.is_empty() {
        let mut probe = rec.clone();
        probe["id"] = json!("L-0");
        schema::validate_or_refuse(kind, &probe)?;
        p.write_numbered(kind, &mut rec)?
    } else {
        match schema::parse_id(&given) {
            Some((pre, _)) if pre == kind.prefix => {}
            _ => {
                return Err(bad(strings::t(
                    "sweep_core.legal.file_finding.2",
                    &[("given", &given.to_string())],
                )))
            }
        }
        if let Some(old) = p.get_record(&given)? {
            if s(&old, "outcome") == "accepted" {
                return Err(bad(strings::t(
                    "sweep_core.legal.file_finding.3",
                    &[("given", &given.to_string())],
                )));
            }
        }
        if f.get("lawyer_check").and_then(|v| v.as_bool()) == Some(false)
            && read_detail(p, &given).is_some_and(|d| is_marked(&d))
        {
            return Err(bad(strings::t(
                "sweep_core.legal.file_finding.4",
                &[("given", &given.to_string())],
            )));
        }
        rec["id"] = json!(given);
        schema::validate_or_refuse(kind, &rec)?;
        p.write_record(&rec)?;
        given.clone()
    };
    let sources = f.get("sources").cloned().unwrap_or_else(|| json!([]));
    let detail = json!({
        "id": id,
        "markets": markets,
        "risk": text_of(f, "risk"),
        "researched": f["researched"],
        "sources": sources,
        "lawyer_check": f["lawyer_check"],
        "filed_at": util::now(),
    });
    write_detail(p, &id, &detail)?;
    p.write_guard()?;
    Ok(
        json!({"ok": true, "id": id, "researched": detail["researched"], "lawyer_check": detail["lawyer_check"]}),
    )
}

fn question_for(p: &Project, f: &Value, d: &Value) -> Value {
    let id = s(f, "id");
    let markets = d["markets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let mut ctx = strings::t(
        "sweep_core.legal.question_for.1",
        &[
            ("id", &id.to_string()),
            ("v2", &s(f, "title").to_string()),
            ("markets", &markets.to_string()),
            ("v4", &text_of(d, "risk").to_string()),
        ],
    );
    let _ = p;
    for k in ["severity", "text", "action", "where"] {
        if !s(f, k).is_empty() {
            ctx.push_str(&format!("{k}: {}\n", s(f, k)));
        }
    }
    if d["researched"] == json!(true) {
        ctx.push_str(&strings::t("sweep_core.legal.question_for.sources", &[]));
        if let Some(a) = d["sources"].as_array() {
            for src in a {
                ctx.push_str(&strings::t(
                    "sweep_core.legal.question_for.8",
                    &[
                        ("v1", &text_of(src, "title").to_string()),
                        ("v2", &text_of(src, "url").to_string()),
                        ("v3", &text_of(src, "read_on").to_string()),
                        ("v4", &text_of(src, "grade").to_string()),
                        ("v5", &text_of(src, "why").to_string()),
                    ],
                ));
            }
        }
    } else {
        ctx.push_str(&strings::t("sweep_core.legal.question_for.2", &[]));
    }
    json!({
        "kind": "question",
        "title": strings::t("sweep_core.legal.question_for.3", &[("id", &id.to_string())]),
        "context": ctx,
        "answer_kind": "single",
        "stage": CLOSE_STAGE,
        "other": false,
        "options": [
            {"key": ACK_KEY, "text": &strings::t("sweep_core.legal.question_for.4", &[]), "proposed": false, "why": &strings::t("sweep_core.legal.question_for.5", &[])},
            {"key": "B", "text": &strings::t("sweep_core.legal.question_for.6", &[]), "proposed": false, "why": &strings::t("sweep_core.legal.question_for.7", &[])}
        ],
    })
}

/// Ask the closing question of each marked finding that has none that is current. Returns the new
/// question IDs by finding.
pub fn ask_questions(p: &Project) -> R<Value> {
    let qkind = schema::kind_by_name("question")
        .ok_or_else(|| err(&strings::t("sweep_core.legal.ask_questions.1", &[])))?;
    let findings = p.list_records(schema::kind_by_name("legal"))?;
    let mut made = Vec::new();
    let mut ctx: Option<(events::Log, events::State)> = None;
    for f in &findings {
        let id = s(f, "id").to_string();
        let Some(mut d) = read_detail(p, &id) else {
            continue;
        };
        if !is_marked(&d) {
            continue;
        }
        let cur = text_of(&d, "question");
        if !cur.is_empty() {
            if ctx.is_none() {
                ctx = Some((events::load_log(p)?, events::replay(p)?));
            }
            let (log, st) = ctx.as_ref().unwrap();
            if text_of(&d, "asked_hash") == content_hash(f, &d)
                && question_is_current(p, log, st, &cur)?
            {
                continue;
            }
        }
        let mut q = question_for(p, f, &d);
        schema::validate_or_refuse(qkind, &{
            let mut t = q.clone();
            t["id"] = json!("Q-0");
            t
        })?;
        let qid = p.write_numbered(qkind, &mut q)?;
        events::append(p, "question.asked", json!({"question": qid}))?;
        d["question"] = json!(qid);
        d["asked_hash"] = json!(content_hash(f, &d));
        write_detail(p, &id, &d)?;
        made.push(json!({"finding": id, "question": qid}));
    }
    p.write_guard()?;
    Ok(json!({"ok": true, "asked": made}))
}

/// Every legal finding with its mark and whether it is acknowledged.
pub fn list(p: &Project) -> R<Value> {
    let open: Vec<String> = unacknowledged(p)?;
    let mut rows = Vec::new();
    for f in p.list_records(schema::kind_by_name("legal"))? {
        let id = s(&f, "id").to_string();
        let d = read_detail(p, &id).unwrap_or_else(|| json!({}));
        let marked = is_marked(&d);
        let pending = open.iter().any(|l| l.starts_with(&format!("{id} ")));
        rows.push(json!({
            "id": id,
            "title": s(&f, "title"),
            "markets": d.get("markets").cloned().unwrap_or(json!([])),
            "risk": d.get("risk").cloned().unwrap_or(Value::Null),
            "researched": d.get("researched").cloned().unwrap_or(Value::Null),
            "sources": d.get("sources").cloned().unwrap_or(json!([])),
            "lawyer_check": marked,
            "question": d.get("question").cloned().unwrap_or(Value::Null),
            "acknowledged": marked && !pending,
        }));
    }
    Ok(json!({"findings": rows, "unacknowledged": open}))
}

fn project_here() -> R<Project> {
    let raw: Vec<String> = std::env::args().collect();
    let dir = match raw.iter().position(|a| a == "-C") {
        Some(i) if i + 1 < raw.len() => PathBuf::from(&raw[i + 1]),
        _ => std::env::current_dir()?,
    };
    Project::discover(&dir)
}

/// The refusal of `bf legal finding` from a checkpoint's working copy: the audit round's report is named (D-164).
fn refuse_from_checkpoint(p: &Project, k: &str) -> crate::refusal::Fail {
    crate::refusal::from_key(
        "ck_audit_records.refuse.legal_finding",
        &[
            ("k", k),
            (
                "check",
                &crate::ckaudit::checks_of_role(p, k, "legal-auditor"),
            ),
        ],
    )
}

/// Entry point of `bf legal <sub> ...`: `finding <file>`, `questions`, `list`.
pub fn run(sub: &str, rest: &[String]) -> R<Value> {
    run_in(&project_here()?, sub, rest)
}

/// The same on the project the command opened, so the flags that name the intent are honoured.
pub fn run_in(p: &Project, sub: &str, rest: &[String]) -> R<Value> {
    match sub {
        "finding" => {
            let Some(path) = rest.first() else {
                return Err(bad(&strings::t("sweep_core.legal.run_in.5", &[])));
            };
            if let Some((_, zone_id)) = crate::cli::real_zone(p).filter(|(z, _)| *z == "checkpoint")
            {
                return Err(refuse_from_checkpoint(p, &zone_id));
            }
            let f = read_file(p, path)?;
            file_finding(p, &f)
        }
        "questions" => ask_questions(p),
        "list" => list(p),
        _ => Err(refuse(
            strings::t("sweep_core.legal.run_in.1", &[("sub", &sub.to_string())]),
            &strings::t("sweep_core.legal.run_in.2", &[]),
            &[&strings::t("sweep_core.legal.run_in.3", &[])],
            &strings::t("sweep_core.legal.run_in.4", &[]),
        )),
    }
}
