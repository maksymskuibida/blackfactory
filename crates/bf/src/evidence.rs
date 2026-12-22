//! Receipts. The engine runs a check's command itself and seals the result.
//!
//! A receipt is sealed with a key kept in the project's state folder, outside the project tree,
//! which is never committed and which the guard keeps agents away from. The seal covers every field that
//! matters, including the content hash the command ran on. A receipt written by
//! hand has no valid seal and is ignored everywhere.

pub mod free;

use crate::events;
use crate::refusal::{err, refuse, R};
use crate::statecache::Cx;
use crate::store::{s, str_list, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone)]
pub struct Receipt {
    pub v: Value,
    pub seal_ok: bool,
    /// The check record is no longer the one the receipt was made for (its command or fields changed).
    pub stale: bool,
    /// How the check is proven: command, agent or human.
    pub how: String,
}

/// The hash of a record as the engine sees it. Receipts and gate snapshots both use it.
pub fn record_hash(rec: &Value) -> String {
    util::sha256_hex(serde_json::to_string(rec).unwrap_or_default().as_bytes())
}

impl Receipt {
    pub fn id(&self) -> &str {
        s(&self.v, "id")
    }
    pub fn check(&self) -> &str {
        s(&self.v, "check")
    }
    pub fn content(&self) -> &str {
        s(&self.v, "content_hash")
    }
    pub fn is_run(&self) -> bool {
        s(&self.v, "type") == "run"
    }
    /// A sealed receipt that records success: exit 0 for a run, any attachment.
    pub fn passes(&self) -> bool {
        match s(&self.v, "type") {
            "run" => self.seal_ok && !self.stale && self.v["exit"].as_i64() == Some(0),
            // A file proves only a check that an agent does; a human check is settled by the human's gate.
            // A met outcome with the sentence that says what was looked at; a bare file is supporting
            // material and settles nothing.
            "attach" => {
                self.seal_ok
                    && !self.stale
                    && self.how == "agent"
                    && !s(&self.v, "reason").is_empty()
            }
            // `fail` and `unreachable` outcomes are records, never proof.
            _ => false,
        }
    }
    /// A sealed verifier outcome: the check failed, or could not be run.
    pub fn outcome(&self) -> Option<&str> {
        match s(&self.v, "type") {
            t @ ("fail" | "unreachable") if self.seal_ok => Some(t),
            _ => None,
        }
    }
}

fn seal_input(v: &Value) -> String {
    let f = |k: &str| match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    };
    [
        "bf-receipt-v1",
        "id",
        "type",
        "check",
        "unit",
        "command",
        "exit",
        "content_hash",
        "output_hash",
        "file_hash",
        "at",
        "bytes",
        "reason",
        "check_hash",
        "program",
        "sandbox",
    ]
    .iter()
    .map(|k| {
        if *k == "bf-receipt-v1" {
            k.to_string()
        } else {
            format!("{k}={}", f(k))
        }
    })
    .collect::<Vec<_>>()
    .join("\x1f")
        // The screens a design-stage judgment looked at; sealed only when present, so older
        // receipts keep their seals.
        + &match f("screens_hash") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fscreens_hash={h}"),
        }
        // The snapshot and the states a mockup check ran on; sealed only when present (R-25).
        + &["snapshot_hash", "states_hash"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A deliberate repeat's attempt number and a judgement are sealed only when present.
        + &match f("attempt") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fattempt={h}"),
        }
        + &match f("judgement") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fjudgement={h}"),
        }
        // A UI/UX journey step (or screen state) receipt seals what it is about and what was seen.
        + &["journey", "step", "step_outcome"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A design review receipt seals the kind of review, the amendment it is for and the hash of
        // the records it judged, each only when present.
        + &["review_kind", "review_amendment", "records_hash", "review_round"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // R-32: what makes two runs the same run, and the receipt a counted one stands for.
        + &["repos", "folder", "counted_from", "load", "cores", "folders", "runs"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A verifier's receipt names the intent, the verification and the repository it was made for;
        // sealed only when present, so older receipts keep their seals and a receipt cannot be moved.
        + &["intent", "verification", "repo"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
}

/// A hash of the screen records as they are now: what a design-stage UI/UX judgment looked at.
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn screens_hash(p: &Project) -> R<String> {
    screens_hash_cx(&mut Cx::uncached(p))
}

/// `screens_hash`, asking the command's context for the records.
pub fn screens_hash_cx(cx: &mut Cx) -> R<String> {
    let mut recs = cx.records(crate::schema::kind_by_name("screen"))?;
    recs.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    let mut text: Vec<String> = recs
        .iter()
        .map(|r| format!("{}:{}", s(r, "id"), record_hash(r)))
        .collect();
    // The journeys too: a changed journey makes a design-stage UI/UX judgment stale.
    let mut js = cx.records(crate::schema::kind_by_name("journey"))?;
    js.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    text.extend(
        js.iter()
            .map(|j| format!("{}:{}", s(j, "id"), record_hash(j))),
    );
    Ok(util::sha256_hex(text.join("\n").as_bytes()))
}

pub fn read_key(p: &Project) -> Option<String> {
    p.read_key()
}

pub fn seal(key: &str, v: &Value) -> String {
    util::sha256_hex(format!("{key}\x1e{}", seal_input(v)).as_bytes())
}

/// The number of the newest receipt on file (0 when there is none).
pub fn highest_receipt_number(p: &Project) -> u64 {
    fs::read_dir(p.receipts_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| receipt_number(&e.path().file_stem()?.to_string_lossy()))
        .max()
        .unwrap_or(0)
}

fn receipt_number(id: &str) -> Option<u64> {
    id.strip_prefix("rc-")?.parse().ok()
}

/// The amendment that put the receipt out of count, when an approved amendment did (its ID); an empty
/// text when a re-opening that is not an amendment (a sync) did; `None` when the receipt is not out of count.
pub fn put_out_by(st: &crate::events::State, r: &Receipt) -> Option<String> {
    let floor = st.reopen_floor.get(r.check())?;
    if receipt_number(r.id()).unwrap_or(0) > *floor {
        return None;
    }
    Some(st.reopen_by.get(r.check()).cloned().unwrap_or_default())
}

fn put_out_line(cid: &str, by: &str, unit: &str, command: &str, wt: &Path) -> String {
    let key = if by.is_empty() {
        "cli.evidence.put_out.line_other"
    } else {
        "cli.evidence.put_out.line"
    };
    crate::strings::t(
        key,
        &[
            ("check", cid),
            ("amend", by),
            ("unit", unit),
            ("command", command),
            ("wt", &wt.display().to_string()),
        ],
    )
}

pub fn load_receipts(p: &Project) -> R<Vec<Receipt>> {
    crate::loadstats::bump(crate::loadstats::Kind::ReceiptScans, 1);
    let st = crate::events::replay(p).ok();
    let rd = match fs::read_dir(p.receipts_dir()) {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()),
    };
    let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    let mut files = Vec::new();
    for path in paths {
        if let Some(v) = read_receipt_file(&path)? {
            files.push(v);
        }
    }
    Ok(receipts_from(p, files, st.as_ref(), |id| {
        p.get_record(id).ok().flatten()
    }))
}

/// One receipt file as a value: none when it is no `.toml` file, does not parse, or is a copy under
/// another name (a receipt's id is its file name: a copy is not a second receipt).
pub fn read_receipt_file(path: &Path) -> R<Option<Value>> {
    if path.extension().and_then(|e| e.to_str()) != Some("toml") {
        return Ok(None);
    }
    crate::loadstats::bump(crate::loadstats::Kind::ReceiptFilesRead, 1);
    let text = fs::read_to_string(path)?;
    let Ok(v) = toml::from_str::<Value>(&text) else {
        return Ok(None);
    };
    if path.file_stem().and_then(|f| f.to_str()) != v.get("id").and_then(|x| x.as_str()) {
        return Ok(None);
    }
    Ok(Some(v))
}

/// The receipts of receipt files already read, in the order given: each one's seal checked, and whether
/// it is out of count (`stale`) judged from the state's floors and the check record `record_of` gives. A
/// command's context calls it again over the cached files when the state or a record moved, and
/// replaces one entry alone when one receipt file was written.
pub fn receipts_from(
    p: &Project,
    files: Vec<Value>,
    st: Option<&crate::events::State>,
    mut record_of: impl FnMut(&str) -> Option<Value>,
) -> Vec<Receipt> {
    let key = read_key(p);
    // Receipts that an approved amendment put out of count: for a re-opened check, those up to the
    // newest one on file when the amendment was approved.
    let floors = st.map(|st| st.reopen_floor.clone()).unwrap_or_default();
    // The human's request that a check run again puts its receipts at that content out of count, up to the
    // newest one on file when the request was made.
    let mut rerun_floors: std::collections::HashMap<(String, String), u64> =
        std::collections::HashMap::new();
    for r in st.iter().flat_map(|st| st.ck_reruns.iter()) {
        for c in &r.checks {
            let e = rerun_floors
                .entry((c.clone(), r.content.clone()))
                .or_insert(0);
            *e = (*e).max(r.receipt_floor);
        }
    }
    let mut out = Vec::new();
    let mut checks: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    for v in files {
        let want = v.get("seal").and_then(|x| x.as_str()).unwrap_or("");
        let seal_ok = match &key {
            Some(k) => !want.is_empty() && seal(k, &v) == want,
            None => false,
        };
        let cid = s(&v, "check").to_string();
        let attached = cid.starts_with(crate::checks::ATTACHED_PREFIX);
        let (hash, how) = checks
            .entry(cid.clone())
            .or_insert_with(|| match record_of(&cid) {
                Some(rec) => (record_hash(&rec), s(&rec, "how").to_string()),
                _ if attached => ("attached".to_string(), "command".to_string()),
                _ => (String::new(), String::new()),
            })
            .clone();
        // A verifier's receipt has no check record on purpose: its name is free and its sealed
        // verification and content say what it counts for.
        let free = !s(&v, "verification").is_empty();
        let stale = !free
            && (hash.is_empty()
            || (!attached && s(&v, "check_hash") != hash)
            || floors
                .get(&cid)
                .map(|f| receipt_number(s(&v, "id")).unwrap_or(0) <= *f)
                .unwrap_or(false)
            // A UI/UX step record is the coverage the new round reads, not a result of the check: it stays.
            || (s(&v, "type") != "step"
                && rerun_floors
                    .get(&(cid.clone(), s(&v, "content_hash").to_string()))
                    .map(|f| receipt_number(s(&v, "id")).unwrap_or(0) <= *f)
                    .unwrap_or(false)));
        out.push(Receipt {
            v,
            seal_ok,
            stale,
            how,
        });
    }
    out
}

fn next_receipt_id(p: &Project) -> String {
    let mut max = 0u32;
    if let Ok(rd) = fs::read_dir(p.receipts_dir()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(num) = n
                .strip_prefix("rc-")
                .and_then(|r| r.split('.').next())
                .and_then(|r| r.parse::<u32>().ok())
            {
                max = max.max(num);
            }
        }
    }
    format!("rc-{:05}", max + 1)
}

pub fn write_receipt(p: &Project, mut v: Value) -> R<Value> {
    let key = read_key(p).ok_or_else(|| {
        refuse(
            strings::t("sweep_core.evidence.write_receipt.1", &[]),
            strings::t("sweep_core.evidence.write_receipt.2", &[]),
            &[&strings::t("sweep_core.evidence.write_receipt.3", &[])],
            strings::t("sweep_core.evidence.write_receipt.4", &[]),
        )
    })?;
    fs::create_dir_all(p.receipts_dir())?;
    // A check the engine attached to a unit has no record; the receipt's sealed command says what ran.
    // A verifier's receipt has a free name, not a record's: no record is looked up for it.
    if !s(&v, "check").starts_with(crate::checks::ATTACHED_PREFIX)
        && s(&v, "verification").is_empty()
    {
        if let Some(rec) = p.get_record(s(&v, "check"))? {
            v["check_hash"] = json!(record_hash(&rec));
        }
    }
    loop {
        let id = next_receipt_id(p);
        v["id"] = json!(id);
        let sl = seal(&key, &v);
        v["seal"] = json!(sl);
        let path = p.receipts_dir().join(format!("{id}.toml"));
        let text = toml::to_string_pretty(&crate::store::strip_nulls(v.clone()))?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                drop(f);
                crate::inputsgen::move_or_leave_due(&crate::inputsgen::receipts_path(p));
                return Ok(v);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

pub fn command_words(check: &Value) -> Vec<String> {
    match check.get("command") {
        Some(Value::String(c)) => c.split_whitespace().map(|x| x.to_string()).collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect(),
        _ => vec![],
    }
}

/// The first word of a command that is a shell operator or redirection (`&&`, `||`, `;`, `|`, `&`, `>`,
/// `>>`, `<`, `<<`, `2>`, `2>&1`, `&>`, `>|`, a word that ends in `;` or begins with `|`, `<` or `>`).
/// A command written as one string (`one_string`) is split on spaces, so a quote, a backtick, a backslash
/// or `$(` in it would reach the program as it is: such a word is found too. The list form keeps an
/// argument with a space.
pub fn shell_operator_word(words: &[String], one_string: bool) -> Option<String> {
    const OPS: [&str; 13] = [
        "&&", "||", ";", "|", "&", ">", ">>", "<", "<<", "2>", "2>&1", "&>", ">|",
    ];
    words
        .iter()
        .find(|w| {
            OPS.contains(&w.as_str())
                || w.ends_with(';')
                || w.starts_with(['|', '<', '>'])
                || (one_string
                    && (w.contains(['\'', '"', '`', '\\', '&', '|', ';', '<', '>'])
                        || w.contains("$(")))
        })
        .cloned()
}

/// The first word of an override's text (words as the shell would split them, quotes keeping a word whole)
/// that holds, outside quotes, an operator or redirection character (`&`, `|`, `;`, `<`, `>`), a backtick
/// or `$(`, whether it stands alone or is joined to a word (`a&&b`, `2>/dev/null`). A quoted argument
/// such as `sh -c 'a && b'` is one word and passes.
pub fn unquoted_operator_word(text: &str) -> Option<String> {
    let mut cur = String::new();
    let mut bad = false;
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q {
                    quote = None;
                } else if q == '"' && c == '\\' {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                    }
                }
            }
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                cur.push(c);
            }
            None if c == '\\' => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            None if c.is_whitespace() => {
                if bad {
                    return Some(cur);
                }
                cur.clear();
            }
            None => {
                if matches!(c, '&' | '|' | ';' | '<' | '>' | '`') || (c == '(' && prev == '$') {
                    bad = true;
                }
                cur.push(c);
            }
        }
        prev = c;
    }
    bad.then_some(cur)
}

/// The operator word of a check record's command, if it holds one.
pub fn record_operator_word(check: &Value) -> Option<String> {
    let one = matches!(check.get("command"), Some(Value::String(_)));
    shell_operator_word(&command_words(check), one)
}

/// The refusal text for a command with an operator word: the check, the word and the two ways out.
pub fn operator_message(check: &str, word: &str) -> String {
    strings::t(
        "sweep_core.evidence.operator_message.1",
        &[("check", check), ("word", word)],
    )
}

/// The command the list gives for the attached check `check_id` of `unit`, before the unit's named tests take
/// the suite's place: the unit's own list, then its checkpoint's, the run's, the project's (the order of
/// `checks::attached_for_unit`).
pub(crate) fn listed_command(
    p: &Project,
    pl: &crate::plan::Plan,
    st: &crate::events::State,
    unit: &str,
    check_id: &str,
) -> Option<Vec<String>> {
    let name = check_id.strip_prefix(crate::checks::ATTACHED_PREFIX)?;
    let u = pl.unit(unit)?;
    let from_value = |v: &Value| -> Vec<(String, String)> {
        v.as_array()
            .into_iter()
            .flatten()
            .map(|x| (s(x, "name").trim().to_string(), s(x, "command").to_string()))
            .collect()
    };
    let list: Vec<(String, String)> = if let Some(v) = u.get("own_checks") {
        from_value(v)
    } else if let Some(v) = pl
        .checkpoint(s(u, "checkpoint"))
        .and_then(|k| k.get("unit_checks"))
    {
        from_value(v)
    } else {
        match st.runs.last().and_then(|r| r.unit_checks.as_ref()) {
            Some(c) if c["mode"] == "override" => from_value(&c["checks"]),
            Some(c) if c["mode"] == "none" => vec![],
            _ => p
                .policy
                .unit_checks
                .list
                .iter()
                .map(|d| (d.name.trim().to_string(), d.command.clone()))
                .collect(),
        }
    };
    list.into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, c)| crate::checks::shell_words(&c))
}

/// Set while a landing turn runs the run's checks in this process: only then is the list's own suite command
/// accepted for the attached suite check of a unit that names its tests (R-62 holds for a unit's own runs).
static LANDING_RUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn landing_run(on: bool) {
    LANDING_RUN.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// `bf evidence run <check> [--unit U] -- <command...>`
pub fn run(p: &Project, check_id: &str, unit: Option<&str>, argv: &[String]) -> R<Value> {
    run_at(p, check_id, unit, argv, &p.top.clone())
}

/// The same, in the working copy (or folder of working copies) `top`.
pub fn run_at(
    p: &Project,
    check_id: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
) -> R<Value> {
    run_with(p, check_id, unit, argv, top, None)
}

/// The check the engine attached to a unit (R-76), as a record-shaped value: it has no record file, the
/// list that applies to the unit says what it is.
fn attached_record(cx: &mut Cx, check_id: &str, unit: Option<&str>) -> R<Value> {
    let Some(u) = unit else {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.attached_record.1",
                &[("check_id", check_id)],
            ),
            strings::t("sweep_core.evidence.attached_record.2", &[]),
            &[&strings::t("sweep_core.evidence.attached_record.3", &[])],
            strings::t("sweep_core.evidence.attached_record.4", &[]),
        ));
    };
    let p = &cx.project().clone();
    let st = cx.state()?.clone();
    let pl = cx.plan()?;
    match crate::checks::attached_by_id(p, pl, &st, u, check_id) {
        Some(a) => Ok(json!({"id": check_id, "kind": "check", "how": "command",
            "command": a.command, "heavy": a.heavy, "scope": "unit"})),
        None => Err(refuse(
            strings::t(
                "sweep_core.evidence.attached_record.1",
                &[("check_id", check_id)],
            ),
            strings::t("sweep_core.evidence.attached_record.5", &[("u", u)]),
            &[&strings::t("sweep_core.evidence.attached_record.6", &[])],
            strings::t("sweep_core.evidence.attached_record.7", &[]),
        )),
    }
}

/// A deliberate repeat: the number of the attempt and the reason for it.
pub type Repeat<'a> = Option<(u64, &'a str)>;

/// The sealed run receipts of a check for one command at one content: the runs already recorded.
fn earlier_runs<'a>(
    receipts: &'a [Receipt],
    check_id: &str,
    command: &str,
    content: &str,
) -> Vec<&'a Receipt> {
    receipts
        .iter()
        .filter(|r| {
            r.is_run()
                && r.seal_ok
                && r.check() == check_id
                && r.content() == content
                && s(&r.v, "command") == command
        })
        .collect()
}

/// The receipts as they stand now: the context is brought forward first, since another run may have
/// written one since it was asked, and the repeat and order rules read the receipts as they lie.
fn fresh_receipts(cx: &mut Cx) -> R<&[Receipt]> {
    cx.renew()?;
    cx.receipts()
}

/// True when the command already ran for the check on the content now in `top` and passed: the engine
/// need not run it again (R-32).
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn passed_on_content(p: &Project, check_id: &str, argv: &[String], top: &Path) -> R<bool> {
    passed_on_content_cx(&mut Cx::uncached(p), check_id, argv, top)
}

/// `passed_on_content`, asking the command's context for the receipts.
pub fn passed_on_content_cx(cx: &mut Cx, check_id: &str, argv: &[String], top: &Path) -> R<bool> {
    let content = cx.project().content_hash(top)?;
    let receipts = fresh_receipts(cx)?;
    Ok(earlier_runs(receipts, check_id, &argv.join(" "), &content)
        .iter()
        .any(|r| r.passes()))
}

/// The number the next run of this command has on the content now in `top`: the runs recorded plus one.
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn next_attempt(p: &Project, check_id: &str, argv: &[String], top: &Path) -> R<u64> {
    next_attempt_cx(&mut Cx::uncached(p), check_id, argv, top)
}

/// `next_attempt`, asking the command's context for the receipts.
pub fn next_attempt_cx(cx: &mut Cx, check_id: &str, argv: &[String], top: &Path) -> R<u64> {
    let content = cx.project().content_hash(top)?;
    let receipts = fresh_receipts(cx)?;
    Ok(earlier_runs(receipts, check_id, &argv.join(" "), &content).len() as u64 + 1)
}

/// R-57: the same command on the same content as a recorded run is refused, unless it is stated as
/// a deliberate repeat with the number of the attempt (one more than the runs recorded) and a reason.
fn refuse_repeat(
    cx: &mut Cx,
    check_id: &str,
    argv: &[String],
    content: &str,
    repeat: Repeat,
    unit: Option<&str>,
) -> R<()> {
    let receipts = fresh_receipts(cx)?;
    let command = argv.join(" ");
    let n = earlier_runs(receipts, check_id, &command, content).len() as u64;
    let unit_flag = unit
        .map(|u| strings::t("sweep_core.evidence.refuse_repeat.11", &[("u", u)]))
        .unwrap_or_default();
    let how = strings::t(
        "sweep_core.evidence.refuse_repeat.how",
        &[
            ("check_id", check_id),
            ("unit_flag", &unit_flag.to_string()),
            ("attempt", &(n + 1).to_string()),
            ("command", &command.to_string()),
        ],
    );
    match repeat {
        None if n == 0 => Ok(()),
        None => Err(refuse(
            strings::t(
                "sweep_core.evidence.refuse_repeat.1",
                &[("command", &command.to_string()), ("check_id", check_id)],
            ),
            strings::t(
                "sweep_core.evidence.refuse_repeat.2",
                &[("n", &n.to_string())],
            ),
            &[
                &strings::t("sweep_core.evidence.refuse_repeat.3", &[]),
                &strings::t(
                    "sweep_core.evidence.refuse_repeat.4",
                    &[("how", &how.to_string())],
                ),
            ],
            strings::t("sweep_core.evidence.refuse_repeat.5", &[]),
        )),
        Some((a, reason)) => {
            if a != n + 1 {
                return Err(refuse(
                    strings::t(
                        "sweep_core.evidence.refuse_repeat.6",
                        &[
                            ("command", &command.to_string()),
                            ("check_id", check_id),
                            ("a", &a.to_string()),
                        ],
                    ),
                    strings::t(
                        "sweep_core.evidence.refuse_repeat.7",
                        &[("n", &n.to_string()), ("v2", &(n + 1).to_string())],
                    ),
                    &[&strings::t(
                        "sweep_core.evidence.refuse_repeat.8",
                        &[("how", &how.to_string())],
                    )],
                    strings::t("sweep_core.evidence.refuse_repeat.5", &[]),
                ));
            }
            if n > 0 && reason.trim().is_empty() {
                return Err(refuse(
                    strings::t(
                        "sweep_core.evidence.refuse_repeat.9",
                        &[("command", &command.to_string()), ("check_id", check_id)],
                    ),
                    strings::t("sweep_core.evidence.refuse_repeat.10", &[]),
                    &[&strings::t(
                        "sweep_core.evidence.refuse_repeat.8",
                        &[("how", &how.to_string())],
                    )],
                    strings::t("sweep_core.evidence.refuse_repeat.5", &[]),
                ));
            }
            Ok(())
        }
    }
}

/// The thin form of C-66: it builds a context with no cache for its one call, until the callers of it
/// take the command's context.
pub fn run_with(
    p: &Project,
    check_id: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
    repeat: Repeat,
) -> R<Value> {
    run_with_cx(&mut Cx::uncached(p), check_id, unit, argv, top, repeat)
}

/// `run_with`, asking the command's context: it holds no engine lock of its own, and each read of the
/// receipts brings the context forward first.
pub fn run_with_cx(
    cx: &mut Cx,
    check_id: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
    repeat: Repeat,
) -> R<Value> {
    run_in(cx, check_id, unit, argv, top, repeat, false)
}

/// `run_with_cx`; `inner` is one folder's run of a check that runs in several repository copies of a
/// checkpoint, whose order (R-33) was judged once for the checkpoint's folder.
fn run_in(
    cx: &mut Cx,
    check_id: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
    repeat: Repeat,
    inner: bool,
) -> R<Value> {
    let p = &cx.project().clone();
    if argv.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.evidence.run_with.1", &[]),
            strings::t("sweep_core.evidence.run_with.2", &[]),
            &[&strings::t("sweep_core.evidence.run_with.3", &[])],
            strings::t("sweep_core.evidence.run_with.4", &[]),
        ));
    }
    let chk = if check_id.starts_with(crate::checks::ATTACHED_PREFIX) {
        attached_record(cx, check_id, unit)?
    } else {
        p.require_record(check_id)?
    };
    if s(&chk, "kind") != "check" {
        return Err(refuse(
            strings::t("sweep_core.evidence.run_with.5", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.run_with.6", &[]),
            &[&strings::t("sweep_core.evidence.run_with.7", &[])],
            strings::t("sweep_core.evidence.run_with.8", &[]),
        ));
    }
    if s(&chk, "how") != "command" {
        return Err(refuse(
            strings::t("sweep_core.evidence.run_with.9", &[("check_id", check_id)]),
            strings::t(
                "sweep_core.evidence.run_with.10",
                &[("v1", (s(&chk, "how")))],
            ),
            &[&strings::t("sweep_core.evidence.run_with.12", &[])],
            strings::t("sweep_core.evidence.run_with.13", &[]),
        ));
    }
    let want = command_words(&chk);
    // R-62: a unit that names its tests has them in the suite's place. The landing runs the list's own suite
    // command for a unit of its turn, so that command is accepted for that unit's attached suite check too.
    let full_suite = LANDING_RUN.load(std::sync::atomic::Ordering::SeqCst)
        && check_id.starts_with(crate::checks::ATTACHED_PREFIX)
        && unit.is_some_and(|u| {
            let Ok(st) = cx.state().cloned() else {
                return false;
            };
            let Ok(pl) = cx.plan() else {
                return false;
            };
            crate::checks::attached_by_id(p, pl, &st, u, check_id)
                .is_some_and(|a| a.kind == "suite")
                && listed_command(p, pl, &st, u, check_id).as_deref() == Some(argv)
        });
    // Under the landing acceptance the command that runs is the list's, so that is the one tested.
    let operator = if full_suite {
        shell_operator_word(argv, false)
    } else {
        record_operator_word(&chk)
    };
    if let Some(w) = operator {
        return Err(refuse(
            strings::t("sweep_core.evidence.run_with.5", &[("check_id", check_id)]),
            operator_message(check_id, &w),
            &[
                &strings::t("sweep_core.evidence.run_with.14", &[]),
                &strings::t("sweep_core.evidence.run_with.15", &[]),
            ],
            strings::t("sweep_core.evidence.run_with.16", &[]),
        ));
    }
    {
        let st = cx.state()?;
        let mut drafts = vec![chk.clone()];
        if let Some(u) = unit {
            drafts.extend(p.get_record(u)?);
        }
        for d in &drafts {
            if let Some(a) = crate::gates::unapproved_change(st, d) {
                return Err(crate::gates::draft_refusal(
                    st,
                    &crate::strings::t("cli.amend.draft_what.run_evidence", &[("check", check_id)]),
                    s(d, "id"),
                    &a,
                ));
            }
        }
    }
    if want != argv && !full_suite {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.run_with.17",
                &[("v1", &argv.join(" ").to_string()), ("check_id", check_id)],
            ),
            strings::t(
                "sweep_core.evidence.run_with.18",
                &[("v1", &want.join(" ").to_string())],
            ),
            &[
                &strings::t("sweep_core.evidence.run_with.19", &[]),
                &strings::t("sweep_core.evidence.run_with.15", &[]),
            ],
            strings::t("sweep_core.evidence.run_with.20", &[]),
        ));
    }
    if let Some(u) = unit {
        if p.get_record(u)?.is_none() {
            return Err(refuse(
                strings::t("sweep_core.evidence.run_with.21", &[("u", u)]),
                strings::t("sweep_core.evidence.run_with.22", &[]),
                &[&strings::t("sweep_core.evidence.run_with.23", &[])],
                strings::t("sweep_core.evidence.run_with.24", &[]),
            ));
        }
    }
    let top = top.to_path_buf();
    let before = p.content_hash(&top)?;
    if !inner {
        refuse_out_of_order(cx, &chk, check_id, unit, &before)?;
    }
    // The mockup check runs in the engine's own process and is not a repeat: it runs again on a new
    // snapshot or new states with the content unchanged, and its receipt says what it ran on (R-25).
    if crate::mockup::check_sub(argv) {
        let v = crate::mockup::run_as_check(p, check_id, unit, argv, &top)?;
        if v["exit"].as_i64() != Some(0) {
            if let Some(u) = unit {
                crate::run::park_if_looping(p, u)?;
            }
        }
        return Ok(v);
    }
    refuse_repeat(cx, check_id, argv, &before, repeat, unit)?;
    // A command check whose command is exactly a scan runs in the engine's process: the sandbox keeps
    // the sealing key from the command a worker passes, so the scan could not write its own receipt there.
    if let Some(sub) = crate::scan::scan_sub(argv) {
        let v = crate::scan::run_as_check(p, sub, check_id, unit, argv, &top)?;
        if v["exit"].as_i64() != Some(0) {
            if let Some(u) = unit {
                crate::run::park_if_looping(p, u)?;
            }
        }
        return Ok(v);
    }
    // A check record run in the folder of a checkpoint of several repositories runs in the folders its
    // `repos` names, each with its own receipt, and one receipt for the checkpoint's folder says whether
    // every run passed.
    if !inner && !check_id.starts_with(crate::checks::ATTACHED_PREFIX) {
        let dirs = {
            let pl = cx.plan()?;
            match crate::checkrepos::checkpoint_of_folder(p, pl, &top) {
                Some(k) => Some(crate::checkrepos::folders(p, pl, &k, &chk)?),
                None => None,
            }
        };
        if let Some(dirs) = dirs {
            if dirs != [top.clone()] {
                return run_folders(cx, check_id, unit, argv, &top, &before, &dirs, repeat);
            }
        }
    }
    // R-32: one command runs once on one content. A run of the same command in the same repositories,
    // folder and sandbox, for any check of this intent, counts here too, a failing one as well.
    // R-76: a unit check in its own copy may have a compile cache server. It starts before the key is
    // made, so the key names the cache only when the run will use it; a server that fails to start gives
    // a run without the cache, which an earlier run of the same command finds.
    let limit = (chk["heavy"].as_bool() == Some(true)).then(|| heavy_time_limit(p));
    let heavy = chk["heavy"].as_bool() == Some(true);
    let (mut server, mut cache_note) = cache_server(p, s(&chk, "scope"), unit, &top, limit);
    let mut key = run_key_with(p, argv, &before, &top, server.is_some());
    if repeat.is_none() {
        let receipts = fresh_receipts(cx)?;
        if let Some(src) = find_run(receipts, &key) {
            let src = src.v.clone();
            drop(server);
            return counted_receipt(p, check_id, unit, &src, &key);
        }
    }
    // A heavy check may wait for its place a long time, longer than a server's idle timeout, so the
    // server goes now and a fresh one starts once the place is taken.
    if heavy {
        drop(server.take());
    }
    let tail_bytes = p.policy.evidence.tail_bytes;
    let program_note = crate::programs::verify(p, check_id, &argv[0])?;
    if let Some(n) = &program_note {
        eprintln!(
            "{}",
            strings::t("sweep_core.evidence.run_with.25", &[("n", &n.to_string())])
        );
    }
    // R-63: a heavy check takes a place first and waits its turn; the wait is no attempt.
    let _place = if heavy {
        take_place_cx(cx, check_id, unit)?
    } else {
        None
    };
    if heavy {
        let (fresh, note) = cache_server(p, s(&chk, "scope"), unit, &top, limit);
        // The key and the receipt agree: a server that did not come up again gives a run without the cache
        // (and one that came up where the first did not gives a run with it), which an earlier run of the
        // same command may count.
        if fresh.is_some() != key.sandbox.ends_with("compile-cache") {
            key = run_key_with(p, argv, &before, &top, fresh.is_some());
            if repeat.is_none() {
                let receipts = fresh_receipts(cx)?;
                if let Some(src) = find_run(receipts, &key) {
                    let src = src.v.clone();
                    drop(fresh);
                    return counted_receipt(p, check_id, unit, &src, &key);
                }
            }
        }
        server = fresh;
        cache_note = note;
    }
    // D-110: the machine's load at the start of the run is written into the receipt; a busy machine
    // is a warning only, and the check runs all the same.
    let (load, cores) = machine_load();
    if load_is_high(load, cores) {
        eprintln!(
            "{}",
            crate::strings::t(
                "cli.evidence.load_warning",
                &[
                    ("load", &format!("{load:.2}")),
                    ("cores", &cores.to_string()),
                    ("check", check_id),
                ]
            )
        );
    }
    let started = std::time::Instant::now();
    // TH-11: a heavy check runs under the time limit of a check; its place is freed when it ends.
    fs::create_dir_all(p.receipts_dir())?;
    // R-31: the ignore file exists before the pending output does, so an interrupted run leaves nothing
    // that a `git add -A` would commit.
    write_output_ignore(p);
    let pending = p
        .receipts_dir()
        .join(format!(".output-{}.txt", std::process::id()));
    let ran = exec_capture_cache(
        p,
        &top,
        argv,
        tail_bytes,
        Some(&pending),
        limit,
        server.as_ref(),
    );
    // The server ends and its folder goes however the run ended.
    let used_cache = server.is_some();
    drop(server);
    let (exit, tail, out_hash, total, sandboxed) = ran?;
    drop(_place);
    let after = p.content_hash(&top)?;
    if before != after {
        let _ = fs::remove_file(&pending);
        return Err(refuse(
            strings::t("sweep_core.evidence.run_with.26", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.run_with.27", &[]),
            &[
                &strings::t("sweep_core.evidence.run_with.28", &[]),
                &strings::t("sweep_core.evidence.run_with.29", &[]),
                &strings::t("sweep_core.evidence.run_with.30", &[]),
            ],
            strings::t("sweep_core.evidence.run_with.31", &[]),
        ));
    }
    // R-31: a failed run keeps its whole output and names every failing test.
    let (mut failing, mut output_file) = (Vec::new(), String::new());
    if exit != 0 {
        let whole = fs::read(&pending).unwrap_or_default();
        failing = failing_tests(&String::from_utf8_lossy(&whole));
        let name = format!("output-{out_hash}.txt");
        let kept = p.receipts_dir().join(&name);
        if fs::rename(&pending, &kept).is_ok() {
            // Stored relative to the project root, so a committed receipt names no home folder.
            output_file = p.layout.root_relative(&kept);
            keep_outputs_bounded(p);
        }
    } else {
        let _ = fs::remove_file(&pending);
    }
    let (attempt, repeat_reason) = match repeat {
        Some((a, r)) => (json!(a), r.trim().to_string()),
        None => (Value::Null, String::new()),
    };
    let v = json!({
        "type": "run",
        "check": check_id,
        "unit": unit,
        "attempt": attempt,
        "reason": repeat_reason,
        "command": argv.join(" "),
        "program": CHECK_SHELL,
        "sandbox": sandbox_name(sandboxed, used_cache && sandboxed),
        "program_note": program_note.clone().unwrap_or_default(),
        "compile_cache_note": cache_note,
        "exit": exit,
        "content_hash": before,
        "output_hash": out_hash,
        "bytes": total,
        "output_tail": tail,
        "output_file": output_file,
        "failing_tests": failing.iter().map(|(n, h)| json!({"name": n, "head": h})).collect::<Vec<_>>(),
        "at": util::now(),
        "seconds": started.elapsed().as_secs_f64(),
        "load": (load * 100.0).round() / 100.0,
        "cores": cores,
        "working_copy": key.folder,
        "repos": key.repos,
        "folder": key.folder,
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.run",
        json!({"receipt": v["id"], "check": check_id, "unit": unit, "exit": exit}),
    )?;
    if exit != 0 {
        print_failure(p, check_id, &v);
        if let Some(u) = unit {
            crate::run::park_if_looping(p, u)?;
        }
    }
    Ok(v)
}

/// A check run in each of `dirs`, the repository copies of a checkpoint whose folder is `top`: one receipt
/// per folder, with the folder recorded and the folder's own content, then one receipt at the content of
/// `top` that names those runs and passes only when every one of them passed. A folder whose command
/// already ran on its content for this check runs again as a stated repeat.
#[allow(clippy::too_many_arguments)]
fn run_folders(
    cx: &mut Cx,
    check_id: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
    before: &str,
    dirs: &[std::path::PathBuf],
    repeat: Repeat,
) -> R<Value> {
    let p = &cx.project().clone();
    let started = std::time::Instant::now();
    let default_reason = strings::t("check_repos.folders.reason", &[]);
    let reason = match repeat {
        Some((_, r)) if !r.trim().is_empty() => r.to_string(),
        _ => default_reason,
    };
    let mut runs: Vec<Value> = Vec::new();
    for d in dirs {
        let n = next_attempt_cx(cx, check_id, argv, d)?;
        let rep = (n > 1).then_some((n, reason.as_str()));
        runs.push(run_in(cx, check_id, unit, argv, d, rep, true)?);
    }
    let failed = runs.iter().find(|r| r["exit"].as_i64() != Some(0));
    let exit = failed.map(|r| r["exit"].clone()).unwrap_or(json!(0));
    let rel = |d: &Path| {
        d.strip_prefix(&p.root)
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let folders: Vec<String> = dirs.iter().map(|d| rel(d)).collect();
    let key = run_key(p, argv, before, top);
    let (attempt, repeat_reason) = match repeat {
        Some((a, r)) => (json!(a), r.trim().to_string()),
        None => (Value::Null, String::new()),
    };
    let pick = |f: &str| failed.map(|r| r[f].clone()).unwrap_or(Value::Null);
    let v = json!({
        "type": "run",
        "check": check_id,
        "unit": unit,
        "attempt": attempt,
        "reason": repeat_reason,
        "command": argv.join(" "),
        "program": CHECK_SHELL,
        "sandbox": key.sandbox,
        "program_note": "",
        "exit": exit,
        "content_hash": before,
        "output_hash": pick("output_hash"),
        "bytes": pick("bytes"),
        "output_tail": pick("output_tail"),
        "output_file": pick("output_file"),
        "failing_tests": failed.map(|r| r["failing_tests"].clone()).unwrap_or(json!([])),
        "at": util::now(),
        "seconds": started.elapsed().as_secs_f64(),
        "working_copy": key.folder,
        "repos": key.repos,
        "folder": key.folder,
        "folders": folders,
        "runs": runs.iter().map(|r| r["id"].clone()).collect::<Vec<_>>(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.run",
        json!({"receipt": v["id"], "check": check_id, "unit": unit, "exit": v["exit"],
               "runs": v["runs"]}),
    )?;
    eprintln!(
        "{}",
        strings::t(
            "check_repos.folders.ran",
            &[
                ("check", check_id),
                ("count", &dirs.len().to_string()),
                ("folders", &folders.join(", ")),
            ],
        )
    );
    Ok(v)
}

/// The compile cache's server for a check, and the note a receipt carries: a server only for a unit
/// check in its own copy with the cache usable and the server ready; else none, and why (empty when the
/// setting is off or the run is not one that could use it).
fn cache_server(
    p: &Project,
    scope: &str,
    unit: Option<&str>,
    top: &Path,
    limit: Option<std::time::Duration>,
) -> (
    Option<crate::sandbox::compile_cache::server::Server>,
    String,
) {
    use crate::sandbox::compile_cache as cc;
    if p.policy.exec.compile_cache.is_empty() || !cc::own_copy(p, scope, unit, top) {
        return (None, String::new());
    }
    let paths = match cc::tier(p, scope, unit, top) {
        cc::Use::Units(paths) => paths,
        cc::Use::Off(why) => return (None, why),
    };
    let s = |x: &Path| x.to_string_lossy().to_string();
    // The profile names the run's folder, which `start` makes, so it is built from the folder then.
    let profile_for = |run: &cc::server::RunDir| {
        let base = base_profile(p, top, false);
        crate::sandbox::cache_server_profile(&base, &s(top), &s(&paths.folder), &s(&run.dir))
    };
    let path = if p.policy.exec.path.is_empty() {
        "/usr/bin:/bin:/usr/sbin:/sbin".to_string()
    } else {
        p.policy.exec.path.clone()
    };
    let idle = limit.map_or(3600, |l| l.as_secs() + 60);
    match cc::server::start(
        &paths,
        &cc::server::Start {
            program: &p.policy.exec.compile_cache,
            profile: Some(&profile_for),
            path: &path,
            idle_seconds: idle,
        },
    ) {
        Ok(srv) => (Some(srv), String::new()),
        Err(why) => (None, why),
    }
}

/// D-110: a run warns when the one-minute load is at or above this share of the cores (one half).
/// There is no policy key and no refusal for load.
const LOAD_WARN_NUMERATOR: f64 = 1.0;
const LOAD_WARN_DENOMINATOR: f64 = 2.0;

/// The one-minute load average and the number of cores. A test build reads the load from
/// `BF_TEST_LOAD` when it is set (C-3).
pub(crate) fn machine_load() -> (f64, u64) {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1);
    #[cfg(feature = "test_seam")]
    if let Some(l) = std::env::var("BF_TEST_LOAD")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        return (l, cores);
    }
    let mut avg = [0f64; 1];
    // SAFETY: the call writes at most one value into the array it is given.
    let n = unsafe { libc::getloadavg(avg.as_mut_ptr(), 1) };
    (if n >= 1 { avg[0] } else { 0.0 }, cores)
}

/// Whether the load is at or above half the cores.
fn load_is_high(load: f64, cores: u64) -> bool {
    load * LOAD_WARN_DENOMINATOR >= cores as f64 * LOAD_WARN_NUMERATOR
}

/// The line `verify` and a printed receipt show for the load of a run; empty for a receipt without one.
pub fn load_line(v: &Value) -> String {
    match (v["load"].as_f64(), v["cores"].as_u64()) {
        (Some(l), Some(c)) => crate::strings::t(
            "cli.evidence.load_line",
            &[("load", &format!("{l:.2}")), ("cores", &c.to_string())],
        ),
        _ => String::new(),
    }
}

/// What makes two runs the same run (TH-13): the command text, the content, the repositories, the
/// folder the command ran in and whether it ran in the sandbox.
#[derive(Clone, Debug, PartialEq)]
pub struct RunKey {
    pub command: String,
    pub content: String,
    pub repos: String,
    pub folder: String,
    pub sandbox: String,
}

/// The key a run of `argv` in `top` at `content` has now.
pub fn run_key(p: &Project, argv: &[String], content: &str, top: &Path) -> RunKey {
    run_key_with(p, argv, content, top, false)
}

/// The same, for a run that uses the compile cache when `cache` is set: its sandbox is
/// `sandbox-exec+compile-cache`, another run than the one without (TH-13).
pub fn run_key_with(
    p: &Project,
    argv: &[String],
    content: &str,
    top: &Path,
    cache: bool,
) -> RunKey {
    let sandboxed = p.policy.exec.sandbox && crate::sandbox::available();
    RunKey {
        command: argv.join(" "),
        content: content.to_string(),
        repos: p
            .repos
            .iter()
            .map(|r| match r.path.strip_prefix(&p.root) {
                Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
                Ok(rel) => rel.to_string_lossy().to_string(),
                // A repository outside the project root is named, never given by its absolute path.
                Err(_) => r.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(","),
        folder: top
            .strip_prefix(&p.root)
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_default(),
        sandbox: sandbox_name(sandboxed, cache).to_string(),
    }
}

/// The sandbox's name in a run key and a receipt.
fn sandbox_name(sandboxed: bool, cache: bool) -> &'static str {
    match (sandboxed, cache) {
        (true, true) => "sandbox-exec+compile-cache",
        (true, false) => "sandbox-exec",
        _ => "none",
    }
}

/// H-15: the newest sealed run receipt of a command on a content in the same repositories, folder and
/// sandbox, passing or failing, whatever check it was written under.
pub fn find_run<'a>(receipts: &'a [Receipt], key: &RunKey) -> Option<&'a Receipt> {
    receipts.iter().rev().find(|r| {
        r.is_run()
            && r.seal_ok
            && !r.stale
            && r.v.get("repos").is_some()
            && r.v.get("runs").is_none()
            && r.content() == key.content
            && s(&r.v, "command") == key.command
            && s(&r.v, "repos") == key.repos
            && s(&r.v, "folder") == key.folder
            && s(&r.v, "sandbox") == key.sandbox
    })
}

/// A receipt for a check that stands for the run of another check with the same command on the same
/// content: no command runs, and no attempt is counted.
fn counted_receipt(
    p: &Project,
    check_id: &str,
    unit: Option<&str>,
    src: &Value,
    key: &RunKey,
) -> R<Value> {
    let v = json!({
        "type": "run",
        "check": check_id,
        "unit": unit,
        "command": key.command,
        "program": CHECK_SHELL,
        "sandbox": key.sandbox,
        "program_note": "",
        "exit": src["exit"],
        "content_hash": key.content,
        "output_hash": src["output_hash"],
        "bytes": src["bytes"],
        "output_tail": src["output_tail"],
        "output_file": src["output_file"],
        "failing_tests": src["failing_tests"],
        "at": util::now(),
        "seconds": 0.0,
        "working_copy": key.folder,
        "repos": key.repos,
        "folder": key.folder,
        "counted_from": src["id"],
        "load": src["load"],
        "cores": src["cores"],
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.counted",
        json!({"receipt": v["id"], "check": check_id, "unit": unit, "from": src["id"], "exit": src["exit"]}),
    )?;
    eprintln!(
        "{}",
        crate::strings::t(
            "cli.evidence.counted",
            &[
                ("check", check_id),
                ("from", s(src, "id")),
                ("source", s(src, "check")),
            ]
        )
    );
    if v["exit"].as_i64() != Some(0) {
        print_failure(p, check_id, &v);
    }
    Ok(v)
}

/// R-33: a check every unit must pass is refused while one before it in the list has no passing
/// receipt on the content; a check that `needs` others is refused while one of them has none.
fn refuse_out_of_order(
    cx: &mut Cx,
    chk: &Value,
    check_id: &str,
    unit: Option<&str>,
    content: &str,
) -> R<()> {
    let needs = crate::checks::check_needs(chk);
    let attached = check_id.starts_with(crate::checks::ATTACHED_PREFIX);
    if needs.is_empty() && !attached {
        return Ok(());
    }
    let p = &cx.project().clone();
    let receipts = fresh_receipts(cx)?.to_vec();
    let earlier: Option<String> = if attached {
        match unit {
            Some(u) => {
                let st = cx.state()?.clone();
                let pl = cx.plan()?;
                if LANDING_RUN.load(std::sync::atomic::Ordering::SeqCst) {
                    // A landing run puts the list's own suite command where a unit's named tests stand.
                    let list = crate::checks::attached_for_unit(p, pl, &st, u).0;
                    let at = list.iter().position(|a| a.id() == check_id);
                    at.and_then(|at| {
                        list.iter().take(at).find(|a| {
                            let want = listed_command(p, pl, &st, u, &a.id())
                                .unwrap_or_else(|| a.command.clone())
                                .join(" ");
                            !receipts.iter().any(|r| {
                                r.check() == a.id()
                                    && r.content() == content
                                    && r.passes()
                                    && s(&r.v, "command") == want
                            })
                        })
                    })
                    .map(|a| a.id())
                } else {
                    crate::checks::earlier_unpassed(p, pl, &st, &receipts, u, check_id, content)
                        .map(|a| a.id())
                }
            }
            None => None,
        }
    } else {
        None
    };
    let earlier = earlier.or_else(|| {
        needs
            .into_iter()
            .find(|n| satisfied_unit_at(&receipts, n, content).is_none())
    });
    match earlier {
        None => Ok(()),
        Some(e) => Err(crate::refusal::from_key(
            "cli.evidence.order",
            &[("check", check_id), ("earlier", &e)],
        )),
    }
}

/// The failing tests in the whole output of a run, each with the first lines of its own output. Reads
/// the output of `cargo nextest`, `cargo test`, XCTest and Swift Testing (see `failing`).
pub fn failing_tests(output: &str) -> Vec<(String, String)> {
    crate::failing::failing_tests(output)
}

/// The time limit of a heavy check: the idle limit of the policy, so a hung run frees its place. The
/// seconds in `BF_HEAVY_LIMIT_SECONDS` can only shorten it (for a test), never lengthen or lift it.
fn heavy_time_limit(p: &Project) -> std::time::Duration {
    let policy = p.policy.limits.idle_minutes.max(1) * 60;
    let env = std::env::var("BF_HEAVY_LIMIT_SECONDS").ok();
    std::time::Duration::from_secs(shortened_limit(policy, env.as_deref()))
}

/// The policy's limit, or the shorter one a test asked for; a longer or unusable value changes nothing.
fn shortened_limit(policy: u64, asked: Option<&str>) -> u64 {
    asked
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n >= 1)
        .map_or(policy, |n| n.min(policy))
}

/// How many whole-output files of failed runs stay in the receipts folder.
const KEPT_OUTPUTS: usize = 40;

/// The whole outputs are local files, not part of a commit: the folder ignores them.
fn write_output_ignore(p: &Project) {
    let ignore = p.receipts_dir().join(".gitignore");
    if !ignore.exists() {
        let _ = fs::write(&ignore, "output-*.txt\n.output-*.txt\n");
    }
}

/// Only the newest whole outputs stay.
fn keep_outputs_bounded(p: &Project) {
    let dir = p.receipts_dir();
    write_output_ignore(p);
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("output-") && n.ends_with(".txt")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(KEPT_OUTPUTS);
    for (_, f) in files.into_iter().take(extra) {
        let _ = fs::remove_file(f);
    }
}

/// What a failed run prints: every failing test with the first lines of its output, and the path of the
/// whole output (R-31).
fn print_failure(p: &Project, check_id: &str, v: &Value) {
    let tests = v["failing_tests"].as_array().cloned().unwrap_or_default();
    if !tests.is_empty() {
        eprintln!(
            "{}",
            crate::strings::t(
                "cli.evidence.failed.tests",
                &[("check", check_id), ("count", &tests.len().to_string())]
            )
        );
        for t in &tests {
            eprintln!(
                "{}",
                crate::strings::t("cli.evidence.failed.test", &[("name", s(t, "name"))])
            );
            for l in s(t, "head").lines() {
                eprintln!("      {l}");
            }
        }
    }
    let file = s(v, "output_file");
    if !file.is_empty() {
        eprintln!(
            "{}",
            crate::strings::t(
                "cli.evidence.failed.output",
                &[("path", &p.root.join(file).to_string_lossy())]
            )
        );
    }
}

// R-63, D-59: the places of heavy checks.

/// A place held by this process for a heavy check; freed when dropped, or when the process dies.
pub struct Place {
    _file: fs::File,
    path: std::path::PathBuf,
}

// The place file is not unlinked when the place is freed: unlocking frees it. A path unlinked while
// another process under the gate has opened it would let that process lock a file nobody counts.
impl Place {
    /// The file that names the holder.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// The folder of the places, counted for the whole workspace on the machine: next to the state folders
/// of every project.
pub fn places_dir(p: &Project) -> std::path::PathBuf {
    p.state_dir()
        .parent()
        .map(|d| d.join("places"))
        .unwrap_or_else(|| p.state_dir().join("places"))
}

fn holder_line(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    // A file of an older engine names the project in `intent` and holds no space.
    let intent = match (s(&v, "space"), s(&v, "intent")) {
        ("", i) => i.to_string(),
        (sp, i) => format!("{sp}/{i}"),
    };
    crate::strings::t(
        "cli.evidence.heavy.holder",
        &[
            ("pid", &v["pid"].to_string()),
            ("intent", &intent),
            ("check", s(&v, "check")),
        ],
    )
}

/// What a place file names of its holder (TH-11): the process, the space and the intent in hand, the
/// project, the check. The line of a place names the space and the intent, since every intent of a
/// workspace shares the project id.
pub fn holder_fields(p: &Project, check_id: &str) -> Value {
    json!({
        "pid": std::process::id(),
        "project": p.config.project_id,
        "space": p.space(),
        "intent": p.intent(),
        "check": check_id,
    })
}

fn held(path: &Path) -> bool {
    match fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(f) => matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)),
        Err(_) => false,
    }
}

fn write_holder(file: &mut fs::File, p: &Project, check_id: &str, extra: Value) {
    use std::io::{Seek, Write};
    let mut v = holder_fields(p, check_id);
    if let Value::Object(m) = extra {
        for (k, x) in m {
            v[k] = x;
        }
    }
    let _ = file.set_len(0);
    let _ = file.rewind();
    let _ = file.write_all(v.to_string().as_bytes());
}

fn epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Take a place for a heavy check, waiting in turn when the plan's limit is reached. None when the plan
/// states no limit. A waiting check is served before one that came later.
///
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn take_place(p: &Project, check_id: &str, unit: Option<&str>) -> R<Option<Place>> {
    take_place_cx(&mut Cx::uncached(p), check_id, unit)
}

/// `take_place`, asking the command's context for the plan.
pub fn take_place_cx(cx: &mut Cx, check_id: &str, unit: Option<&str>) -> R<Option<Place>> {
    let p = &cx.project().clone();
    let Some(limit) = cx.plan()?.heavy_limit() else {
        return Ok(None);
    };
    let dir = places_dir(p);
    fs::create_dir_all(&dir)?;
    let gate_path = dir.join(".gate");
    // Our turn: a ticket named by the time we came, held until we are served.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let ticket_name = format!("wait-{nanos:030}-{}", std::process::id());
    let ticket_path = dir.join(&ticket_name);
    let mut ticket = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&ticket_path)?;
    let _ = ticket.try_lock();
    write_holder(&mut ticket, p, check_id, json!({"since": epoch()}));
    let mut told = false;
    let mut told_long = false;
    let began = std::time::Instant::now();
    // The time spent waiting is no idle time: a waiting event now and then is a sign of life of the unit.
    let beat = std::time::Duration::from_secs((p.policy.limits.idle_minutes * 60 / 4).max(1));
    let mut last_beat: Option<std::time::Instant> = None;
    loop {
        // A short lock around the count and the take.
        let gate = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&gate_path)?;
        while !matches!(gate.try_lock(), Ok(())) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut places: Vec<std::path::PathBuf> = vec![];
        let mut tickets: Vec<std::path::PathBuf> = vec![];
        for e in fs::read_dir(&dir)?.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("place-") {
                places.push(e.path());
            } else if n.starts_with("wait-") && n < ticket_name {
                tickets.push(e.path());
            }
        }
        let busy: Vec<&std::path::PathBuf> = places.iter().filter(|x| held(x)).collect();
        let earlier_waiting = tickets.iter().any(|t| held(t));
        if (busy.len() as u64) < limit && !earlier_waiting {
            let mut i = 1;
            loop {
                let path = dir.join(format!("place-{i}"));
                let mut f = fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .read(true)
                    .write(true)
                    .open(&path)?;
                if f.try_lock().is_ok() {
                    write_holder(&mut f, p, check_id, json!({"since": epoch()}));
                    drop(gate);
                    drop(ticket);
                    let _ = fs::remove_file(&ticket_path);
                    return Ok(Some(Place { _file: f, path }));
                }
                i += 1;
            }
        }
        let holder = busy.first().map(|h| holder_line(h)).unwrap_or_else(|| {
            tickets
                .iter()
                .find(|t| held(t))
                .map(|t| holder_line(t))
                .unwrap_or_default()
        });
        drop(gate);
        if !told {
            eprintln!(
                "{}",
                crate::strings::t(
                    "cli.evidence.heavy.waits",
                    &[
                        ("check", check_id),
                        ("limit", &limit.to_string()),
                        ("holder", &holder)
                    ]
                )
            );
            told = true;
        }
        if !told_long && began.elapsed().as_secs() >= LONG_WAIT_SECONDS {
            eprintln!(
                "{}",
                crate::strings::info(&crate::strings::t(
                    "cli.evidence.heavy.waits_long",
                    &[("check", check_id), ("holder", &holder)]
                ))
            );
            told_long = true;
        }
        if let Some(u) = unit {
            if last_beat.is_none_or(|t| t.elapsed() >= beat) {
                events::append(
                    p,
                    "evidence.wait",
                    json!({"unit": u, "check": check_id, "limit": limit}),
                )?;
                last_beat = Some(std::time::Instant::now());
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A heavy check that has waited this long is told as an information line (D-59).
pub const LONG_WAIT_SECONDS: u64 = 600;

/// The information lines for the heavy checks that have waited longer than ten minutes, read live from
/// the ticket files, with the holder named. Given as data for `bf status`, `bf waiting` and `bf doctor`.
pub fn long_waits(p: &Project) -> Vec<String> {
    long_wait_rows(p)
        .iter()
        .map(|w| {
            crate::strings::info(&crate::strings::t(
                "cli.evidence.heavy.waits_long",
                &[("check", &w.check), ("holder", &w.holder_text())],
            ))
        })
        .collect()
}

/// A holder of a place of the heavy checks: its process, its space and intent, its check.
#[derive(Clone, Debug)]
pub struct HeavyHolder {
    pub pid: u64,
    pub space: String,
    pub intent: String,
    pub check: String,
}

/// A check that has waited longer than the limit for a place of the heavy checks: information, no step
/// of the human (D-59, TH-11).
#[derive(Clone, Debug)]
pub struct HeavyWait {
    pub space: String,
    pub intent: String,
    pub check: String,
    pub waited_seconds: u64,
    pub limit_seconds: u64,
    pub holders: Vec<HeavyHolder>,
}

impl HeavyWait {
    /// The holders by their intent, check and process, as one text.
    pub fn holder_text(&self) -> String {
        self.holders
            .iter()
            .map(|h| {
                let intent = if h.space.is_empty() {
                    h.intent.clone()
                } else {
                    format!("{}/{}", h.space, h.intent)
                };
                crate::strings::t(
                    "cli.evidence.heavy.holder",
                    &[
                        ("pid", &h.pid.to_string()),
                        ("intent", &intent),
                        ("check", &h.check),
                    ],
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "space": self.space, "intent": self.intent, "check": self.check,
            "waited_seconds": self.waited_seconds, "limit_seconds": self.limit_seconds,
            "holders": self.holders.iter().map(|h| json!({
                "pid": h.pid, "space": h.space, "intent": h.intent, "check": h.check,
            })).collect::<Vec<_>>(),
        })
    }
}

/// The checks of this workspace that have waited longer than ten minutes for a place of the heavy
/// checks, read live from the ticket files, each with its space, its intent and the holders of the
/// places. A ticket of another project of the machine is not listed.
pub fn long_wait_rows(p: &Project) -> Vec<HeavyWait> {
    let dir = places_dir(p);
    let now = epoch();
    let mut holders: Vec<HeavyHolder> = vec![];
    let mut waiting: Vec<(Value, u64)> = vec![];
    for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if !held(&e.path()) {
            continue;
        }
        let v: Value = serde_json::from_str(&fs::read_to_string(e.path()).unwrap_or_default())
            .unwrap_or(Value::Null);
        if n.starts_with("place-") {
            holders.push(HeavyHolder {
                pid: v["pid"].as_u64().unwrap_or(0),
                space: s(&v, "space").to_string(),
                intent: s(&v, "intent").to_string(),
                check: s(&v, "check").to_string(),
            });
        } else if n.starts_with("wait-") {
            let since = v["since"].as_u64().unwrap_or(now);
            waiting.push((v, since));
        }
    }
    waiting
        .into_iter()
        .filter(|(v, _)| s(v, "project").is_empty() || s(v, "project") == p.config.project_id)
        .filter(|(_, since)| now.saturating_sub(*since) >= LONG_WAIT_SECONDS)
        .map(|(v, since)| HeavyWait {
            space: s(&v, "space").to_string(),
            intent: s(&v, "intent").to_string(),
            check: s(&v, "check").to_string(),
            waited_seconds: now.saturating_sub(since),
            limit_seconds: LONG_WAIT_SECONDS,
            holders: holders.clone(),
        })
        .collect()
}

/// Run a command with stdout and stderr merged. Keep a bounded tail and hash all of it.
fn shell_quote(a: &str) -> String {
    format!("'{}'", a.replace('\'', "'\\''"))
}

/// The environment a check runs in: nothing of the caller's except a short list, and the PATH from the
/// policy. A caller cannot put a fake `sh` or `cargo` first on the path, or point git elsewhere.
pub const CHECK_ENV: &[&str] = &[
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TMPDIR",
    "TZ",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_BUILD_JOBS",
];
pub const CHECK_SHELL: &str = "/bin/sh";

/// A name a check never gets from the caller or the policy's `env` list: a compile cache wrapper or an
/// sccache setting (R-76). The engine sets the two wrapper variables itself.
pub(crate) fn wrapper_name(k: &str) -> bool {
    matches!(
        k,
        "CARGO_BUILD_RUSTC_WRAPPER"
            | "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
    ) || k.starts_with("SCCACHE_")
}

pub(crate) fn exec_capture(
    p: &Project,
    dir: &Path,
    argv: &[String],
    tail_bytes: usize,
) -> R<(i64, String, String, u64, bool)> {
    exec_capture_keep(p, dir, argv, tail_bytes, None, None)
}

/// The same, and the whole output is also written to `keep` when one is given (R-31).
pub(crate) fn exec_capture_keep(
    p: &Project,
    dir: &Path,
    argv: &[String],
    tail_bytes: usize,
    keep: Option<&Path>,
    limit: Option<std::time::Duration>,
) -> R<(i64, String, String, u64, bool)> {
    exec_capture_cache(p, dir, argv, tail_bytes, keep, limit, None)
}

/// The check profile of a command in `dir`, with the network as the policy says or denied.
fn base_profile(p: &Project, dir: &Path, network: bool) -> String {
    let repo_paths = p
        .repos
        .iter()
        .map(|r| r.path.to_string_lossy().to_string())
        .collect::<Vec<_>>();
    let mut profile = crate::sandbox::check_profile(
        &p.state_dir_resolved(),
        &p.root.to_string_lossy(),
        &dir.to_string_lossy(),
        network,
        &p.transcript_root(),
        &repo_paths,
    );
    if crate::sandbox::is_review_copy(&p.work_dir(), &crate::store::layout::as_in_main(dir)) {
        profile = crate::sandbox::review_profile(&profile, &repo_paths);
    }
    profile
}

/// Keep at most the last `keep` bytes of `tail`, cut on a character boundary: a character that the cut
/// would split is dropped whole, so the kept text never starts inside a multi-byte character.
pub(crate) fn keep_last_bytes(tail: &mut Vec<u8>, keep: usize) {
    if tail.len() <= keep {
        return;
    }
    let mut cut = tail.len() - keep;
    // A continuation byte (10xxxxxx) belongs to a character that began before the cut.
    // A character has at most three continuation bytes; more means the output is not text, so skip no more.
    let limit = (cut + 3).min(tail.len());
    while cut < limit && (tail[cut] & 0xC0) == 0x80 {
        cut += 1;
    }
    tail.drain(..cut);
}

/// The same, with the server of the compile cache when the run has one (R-76): the check's profile gets
/// the one connect to its socket and the run's `tmp/`, and the check gets the client's variables.
#[allow(clippy::too_many_arguments)]
pub(crate) fn exec_capture_cache(
    p: &Project,
    dir: &Path,
    argv: &[String],
    tail_bytes: usize,
    keep: Option<&Path>,
    limit: Option<std::time::Duration>,
    cache: Option<&crate::sandbox::compile_cache::server::Server>,
) -> R<(i64, String, String, u64, bool)> {
    let mut keep_file = match keep {
        Some(k) => Some(fs::File::create(k)?),
        None => None,
    };
    let (mut reader, writer) = std::io::pipe().map_err(|e| {
        err(strings::t(
            "sweep_core.evidence.exec_capture_cache.5",
            &[("e", &e.to_string())],
        ))
    })?;
    let w2 = writer.try_clone().map_err(|e| {
        err(strings::t(
            "sweep_core.evidence.exec_capture_cache.5",
            &[("e", &e.to_string())],
        ))
    })?;
    let path = if p.policy.exec.path.is_empty() {
        "/usr/bin:/bin:/usr/sbin:/sbin".to_string()
    } else {
        p.policy.exec.path.clone()
    };
    let line = argv
        .iter()
        .map(|a| shell_quote(a))
        .collect::<Vec<_>>()
        .join(" ");
    // Under the sandbox where there is one. The profile is a deny list: it keeps the check out of the
    // named folders (the state folder, the compile cache) and the network, and it does not confine
    // writes to the working copy.
    let sandboxed = p.policy.exec.sandbox && crate::sandbox::available();
    let mut cmd = if sandboxed {
        let mut profile = base_profile(p, dir, p.policy.exec.network);
        // R-76: with the setting on, the cache folder is denied after every other rule.
        profile.push_str(&crate::sandbox::compile_cache::profile_denial(p));
        if let Some(c) = cache {
            let s = |x: &Path| x.to_string_lossy().to_string();
            // `t/` lies in `<top>/<project id>/<intent hash>/`: the cache folder of the denial is `<top>`.
            let top = c.run.runs.ancestors().nth(3).map(s).unwrap_or_default();
            profile.push_str(&crate::sandbox::cache_client_rule(&s(c.socket())));
            profile.push_str(&crate::sandbox::cache_tmp_rules(&top, &s(c.tmp())));
        }
        crate::sandbox::command(&profile, CHECK_SHELL)
    } else {
        Command::new(CHECK_SHELL)
    };
    if limit.is_some() {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.arg("-c")
        .arg(&line)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(w2)
        .stderr(writer)
        .env_clear()
        .env("PATH", &path)
        .env("BF_EVIDENCE", "1");
    for k in CHECK_ENV
        .iter()
        .copied()
        .chain(p.policy.exec.env.iter().map(|s| s.as_str()))
    {
        if wrapper_name(k) {
            continue;
        }
        if let Some(v) = std::env::var_os(k) {
            cmd.env(k, v);
        }
    }
    // R-76: no caller's wrapper and no cargo config bring a compile cache into a run; both wrapper
    // variables are empty, which makes cargo ignore a wrapper that a `.cargo/config.toml` names.
    cmd.env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "");
    if let Some(c) = cache {
        cmd.env("RUSTC_WRAPPER", &c.program)
            .env("SCCACHE_SERVER_UDS", c.socket())
            .env("SCCACHE_CONF", "/dev/null")
            .env("SCCACHE_CACHED_CONF", "/dev/null")
            .env("SCCACHE_IGNORE_SERVER_IO_ERROR", "1")
            .env("TMPDIR", c.tmp());
    }
    // After the loop, so whatever the policy lists, the account's home is what the check sees.
    crate::session::home::set_env(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        refuse(
            strings::t(
                "sweep_core.evidence.exec_capture_cache.1",
                &[("v1", &argv.join(" ").to_string())],
            ),
            strings::t(
                "sweep_core.evidence.exec_capture_cache.2",
                &[("e", &e.to_string())],
            ),
            &[&strings::t("sweep_core.evidence.exec_capture_cache.3", &[])],
            strings::t("sweep_core.evidence.exec_capture_cache.4", &[]),
        )
    })?;
    drop(cmd);
    // The limit: a watcher stops the whole process group of the command when the time is up.
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let timed_out = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = limit.map(|lim| {
        let (done, timed_out, pid) = (done.clone(), timed_out.clone(), child.id());
        std::thread::spawn(move || {
            let began = std::time::Instant::now();
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                if began.elapsed() >= lim {
                    timed_out.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = Command::new("/bin/kill")
                        .args(["-KILL", "--", &format!("-{pid}")])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        })
    });
    let mut hasher = sha2::Sha256::default();
    use sha2::Digest;
    let mut tail: Vec<u8> = Vec::new();
    let mut buf = [0u8; 32_768];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        if let Some(f) = keep_file.as_mut() {
            use std::io::Write;
            f.write_all(&buf[..n])?;
        }
        total += n as u64;
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > tail_bytes * 2 {
            keep_last_bytes(&mut tail, tail_bytes);
        }
    }
    let status = child.wait()?;
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(w) = watcher {
        let _ = w.join();
    }
    if timed_out.load(std::sync::atomic::Ordering::SeqCst) {
        let note = crate::strings::t(
            "cli.evidence.heavy.timeout",
            &[(
                "seconds",
                &limit
                    .map(|l| l.as_secs_f64().ceil() as u64)
                    .unwrap_or(0)
                    .to_string(),
            )],
        );
        tail.extend_from_slice(format!("\n{note}\n").as_bytes());
    }
    keep_last_bytes(&mut tail, tail_bytes);
    let exit = if timed_out.load(std::sync::atomic::Ordering::SeqCst) {
        124
    } else {
        status.code().map(|c| c as i64).unwrap_or(-1)
    };
    Ok((
        exit,
        String::from_utf8_lossy(&tail).to_string(),
        util::hex(&hasher.finalize()),
        total,
        sandboxed,
    ))
}

/// What is worth knowing about the folders on the check PATH, for `bf doctor`: ones inside the project
/// and ones in the user's home folder. Information only; nothing is refused for it.
pub fn path_notes(p: &Project) -> Vec<String> {
    let root = p.root.clone();
    let mut out = Vec::new();
    for dir in p.policy.exec.path.split(':').filter(|d| !d.is_empty()) {
        let Ok(canon) = fs::canonicalize(dir) else {
            continue;
        };
        if canon.starts_with(&root) {
            out.push(strings::t(
                "sweep_core.evidence.path_notes.1",
                &[("dir", dir)],
            ));
            continue;
        }
        let standard = ["/bin", "/usr/bin", "/sbin", "/usr/sbin"];
        if standard.iter().any(|s| canon == Path::new(s)) {
            continue;
        }
        let home = crate::session::home::account_home()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_default();
        if !home.is_empty() && canon.starts_with(&home) {
            out.push(strings::t(
                "sweep_core.evidence.path_notes.2",
                &[("dir", dir)],
            ));
        }
    }
    out
}

/// `bf evidence attach <check> <file>`
/// What a file attached to a check says: `None` keeps it as supporting material; `met`, `failed` and
/// `unreachable` are a judgment, with the sentence that says what was looked at.
pub struct Judgment<'a> {
    pub outcome: Option<&'a str>,
    pub says: &'a str,
    pub token: Option<&'a str>,
    /// The amendment and the kind of review an outcome on a design review is for, when no token says.
    pub amendment: Option<&'a str>,
    pub kind: Option<&'a str>,
}

/// The thin form of C-66: it builds a context with no cache for its one call, until the callers of it
/// take the command's context.
pub fn attach(
    p: &Project,
    check_id: &str,
    file: &Path,
    unit: Option<&str>,
    j: &Judgment,
) -> R<Value> {
    attach_cx(&mut Cx::uncached(p), check_id, file, unit, j)
}

/// `attach`, asking the command's context for the state and the plan.
pub fn attach_cx(
    cx: &mut Cx,
    check_id: &str,
    file: &Path,
    unit: Option<&str>,
    j: &Judgment,
) -> R<Value> {
    let p = &cx.project().clone();
    // Resolved again now: a link that leads into the state folder is refused.
    let resolved = p.safe_input(file)?;
    let file = resolved.as_path();
    let chk = p.require_record(check_id)?;
    if s(&chk, "kind") != "check" {
        return Err(refuse(
            strings::t("sweep_core.evidence.attach.1", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.attach.2", &[]),
            &[&strings::t("sweep_core.evidence.attach.3", &[])],
            strings::t("sweep_core.evidence.attach.4", &[]),
        ));
    }
    if s(&chk, "how") == "command" {
        return Err(refuse(
            strings::t("sweep_core.evidence.attach.5", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.attach.6", &[]),
            &[&strings::t("sweep_core.evidence.attach.7", &[])],
            strings::t("sweep_core.evidence.attach.8", &[]),
        ));
    }
    let meta = fs::metadata(file).map_err(|e| {
        refuse(
            strings::t(
                "sweep_core.evidence.attach.9",
                &[("display", &file.display().to_string())],
            ),
            strings::t("sweep_core.evidence.attach.10", &[("e", &e.to_string())]),
            &[&strings::t("sweep_core.evidence.attach.11", &[])],
            strings::t("sweep_core.evidence.attach.12", &[]),
        )
    })?;
    if meta.len() > p.policy.evidence.max_attach_bytes {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.attach.9",
                &[("display", &file.display().to_string())],
            ),
            strings::t(
                "sweep_core.evidence.attach.13",
                &[
                    ("len", &meta.len().to_string()),
                    (
                        "max_attach_bytes",
                        &p.policy.evidence.max_attach_bytes.to_string(),
                    ),
                ],
            ),
            &[&strings::t("sweep_core.evidence.attach.14", &[])],
            strings::t("sweep_core.evidence.attach.12", &[]),
        ));
    }
    let says = j.says.trim();
    let mut review: Option<crate::checks::review::Attach> = None;
    let kind = match j.outcome {
        None => "support",
        Some("met") => "attach",
        Some("failed") => "fail",
        Some("unreachable") => "unreachable",
        Some(o) => {
            return Err(refuse(
                strings::t("sweep_core.evidence.attach.15", &[("o", o)]),
                strings::t("sweep_core.evidence.attach.16", &[]),
                &[&strings::t("sweep_core.evidence.attach.17", &[])],
                strings::t("sweep_core.evidence.attach.12", &[]),
            ));
        }
    };
    if j.outcome.is_some() {
        refuse_review_check(&chk, &strings::t("sweep_core.evidence.attach.28", &[]))?;
        // An audit is settled by the engine from its auditor's report; no worker marks it (R-77). A step of
        // a UI/UX verification and `unreachable` are taken as before.
        let is_step = s(&chk, "named") == "built-uiux-verification"
            && crate::uiux::parse_step(says).is_some();
        if matches!(j.outcome, Some("met") | Some("failed")) && !is_step {
            refuse_audit_mark(cx, &chk, &strings::t("sweep_core.evidence.attach.28", &[]))?;
        }
        if s(&chk, "how") != "agent" {
            return Err(refuse(
                strings::t("sweep_core.evidence.attach.18", &[("check_id", check_id)]),
                strings::t("sweep_core.evidence.attach.19", &[]),
                &[&strings::t("sweep_core.evidence.attach.20", &[])],
                strings::t("sweep_core.evidence.attach.21", &[]),
            ));
        }
        if says.is_empty() || says.contains('\n') || says.chars().count() > 400 {
            return Err(refuse(
                strings::t("sweep_core.evidence.attach.18", &[("check_id", check_id)]),
                strings::t("sweep_core.evidence.attach.22", &[]),
                &[&strings::t("sweep_core.evidence.attach.23", &[])],
                strings::t("sweep_core.evidence.attach.12", &[]),
            ));
        }
        let named = crate::checks::by_name(s(&chk, "named"));
        let design_stage = named
            .map(|c| c.stage == crate::checks::Stage::Design)
            .unwrap_or(false);
        // A design review has its own rules for the token, the hold of open findings and the park.
        let st = cx.state()?.clone();
        review = crate::checks::review::on_attach(
            p,
            &st,
            &chk,
            j.outcome.unwrap_or(""),
            j.token,
            j.amendment,
            j.kind,
        )?;
        if p.policy.roles.tokens && review.is_none() {
            // A design-stage named check is settled with the token of a design-stage role of its
            // family (`design:<role>`), issued by `bf roles token design <role>`. Any other check:
            // the verifier's token for a checkpoint check; the reviewer's for a unit's own check; the
            // token of a built-stage role of the check's family on that checkpoint or unit. A builder
            // holds none of them, so it cannot settle a check for its own unit.
            let pl = cx.plan()?;
            let family_roles = |design: bool| -> Vec<&'static str> {
                crate::roles::ROLES
                    .iter()
                    .filter(|r| {
                        named.map(|c| c.family.name() == r.family).unwrap_or(false)
                            && if design {
                                r.at_design()
                            } else {
                                r.stage == "built"
                            }
                    })
                    .map(|r| r.name)
                    .collect()
            };
            let mut keys: Vec<String> = Vec::new();
            if design_stage {
                for r in family_roles(true) {
                    keys.push(format!("{}:{r}", crate::roles::DESIGN));
                }
            } else {
                for k in pl
                    .checkpoints
                    .iter()
                    .filter(|k| str_list(k, "checks").iter().any(|c| c == check_id))
                {
                    keys.push(format!("{}:verifier", s(k, "id")));
                    if crate::ckaudit::is_source(pl, s(k, "id"), check_id) {
                        keys.push(crate::ckaudit::token_key(s(k, "id"), check_id));
                    }
                    for r in family_roles(false) {
                        keys.push(format!("{}:{r}", s(k, "id")));
                    }
                }
                if !s(&chk, "unit").is_empty() {
                    keys.push(format!("{}:reviewer", s(&chk, "unit")));
                    for r in family_roles(false) {
                        keys.push(format!("{}:{r}", s(&chk, "unit")));
                    }
                }
            }
            if !keys.iter().any(|k| crate::run::holds_token(p, k, j.token)) {
                return Err(refuse(
                    strings::t("sweep_core.evidence.attach.18", &[("check_id", check_id)]),
                    strings::t("sweep_core.evidence.attach.24", &[]),
                    &[
                        &strings::t("sweep_core.evidence.attach.25", &[]),
                        &strings::t("sweep_core.evidence.attach.26", &[]),
                    ],
                    strings::t("sweep_core.evidence.attach.27", &[]),
                ));
            }
        }
    }
    // A UI/UX verification takes its evidence step by step: a sentence that names a journey step (or a
    // screen state) makes a step receipt; any other `met` is the verification's own and needs every
    // step covered first.
    let uiux_name = matches!(
        s(&chk, "named"),
        "design-uiux-verification" | "built-uiux-verification"
    );
    let mut step_fields: Option<(String, String)> = None;
    // TH-6: no outcome of the built-result verification rests on a file from the built result.
    if s(&chk, "named") == "built-uiux-verification" && j.outcome.is_some() {
        crate::uiux::refuse_evidence_from_built_result(p, file)?;
    }
    if j.outcome == Some("unreachable") {
        crate::uiux::refuse_unreachable_at_design(
            &chk,
            &crate::strings::t("sweep_core.join.attach_unreachable", &[]),
        )?;
    }
    if let (true, Some(o)) = (uiux_name, j.outcome) {
        if let Some((subject, n, _)) = crate::uiux::parse_step(says) {
            crate::uiux::require_step_exists(p, &subject, &n)?;
            step_fields = Some((subject, n));
        } else if o == "met" {
            crate::uiux::require_covered(p, check_id, s(&chk, "named"))?;
        }
    }
    let h = util::sha256_file(file)?;
    fs::create_dir_all(p.evidence_dir())?;
    let dest = p.evidence_dir().join(&h);
    if !dest.exists() {
        fs::copy(file, &dest)?;
    }
    let content = p.content_hash(&p.top)?;
    let screens = if j.outcome.is_some() && s(&chk, "named") == "design-uiux-verification" {
        crate::uiux::design_hash(p)?
    } else {
        String::new()
    };
    let kind = if step_fields.is_some() { "step" } else { kind };
    let (step_journey, step_n, step_outcome) = match (&step_fields, j.outcome) {
        (Some((a, b)), Some(o)) => (a.as_str(), b.as_str(), o),
        _ => ("", "", ""),
    };
    let v = json!({
        "journey": step_journey,
        "step": step_n,
        "step_outcome": step_outcome,
        "type": kind,
        "check": check_id,
        "unit": unit,
        "screens_hash": screens,
        "reason": says,
        "file_hash": h,
        "file_name": file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        "bytes": meta.len(),
        "content_hash": content,
        "at": util::now(),
    });
    let mut v = v;
    if let Some(a) = &review {
        for (k, x) in a.fields().as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
    }
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.attach",
        json!({"receipt": v["id"], "check": check_id, "unit": unit}),
    )?;
    if let Some(a) = review.as_ref().filter(|a| a.park) {
        events::append(
            p,
            crate::checks::review::PARK_EVENT,
            json!({"subject": a.subject, "round": a.round}),
        )?;
    }
    Ok(v)
}

/// `bf evidence fail|unreachable <check> --reason ...`: the verifier records that a check ran and
/// does not match (`fail`) or could not be run (`unreachable`). A sealed record bound to the content,
/// never a pass.
///
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn outcome(
    p: &Project,
    check_id: &str,
    kind: &str,
    reason: &str,
    unit: Option<&str>,
) -> R<Value> {
    outcome_cx(&mut Cx::uncached(p), check_id, kind, reason, unit)
}

/// `outcome`, asking the command's context for the plan of an audit's refusal.
pub fn outcome_cx(
    cx: &mut Cx,
    check_id: &str,
    kind: &str,
    reason: &str,
    unit: Option<&str>,
) -> R<Value> {
    let p = &cx.project().clone();
    let chk = p.require_record(check_id)?;
    if s(&chk, "kind") != "check" {
        return Err(refuse(
            strings::t("sweep_core.evidence.outcome.1", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.outcome.2", &[]),
            &[&strings::t("sweep_core.evidence.outcome.3", &[])],
            strings::t("sweep_core.evidence.outcome.4", &[]),
        ));
    }
    refuse_review_check(
        &chk,
        &strings::t("sweep_core.evidence.outcome.9", &[("kind", kind)]),
    )?;
    if kind == "unreachable" {
        crate::uiux::refuse_unreachable_at_design(
            &chk,
            &strings::t("sweep_core.evidence.outcome.9", &[("kind", kind)]),
        )?;
    }
    if kind == "fail" {
        refuse_audit_mark(cx, &chk, &strings::t("sweep_core.evidence.outcome.10", &[]))?;
    }
    if reason.trim().is_empty() {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.outcome.5",
                &[("check_id", check_id), ("kind", kind)],
            ),
            strings::t("sweep_core.evidence.outcome.6", &[]),
            &[&strings::t("sweep_core.evidence.outcome.7", &[])],
            strings::t("sweep_core.evidence.outcome.8", &[]),
        ));
    }
    let content = p.content_hash(&p.top)?;
    let v = json!({
        "type": kind,
        "check": check_id,
        "unit": unit,
        "reason": reason,
        "content_hash": content,
        "at": util::now(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.outcome",
        json!({"receipt": v["id"], "check": check_id, "outcome": kind, "unit": unit}),
    )?;
    Ok(v)
}

/// The verifier's standing outcome for a check at this content: `fail` or `unreachable`, unless a
/// later sealed passing receipt for the same content supersedes it.
pub fn standing_outcome<'a>(
    receipts: &'a [Receipt],
    check_id: &str,
    content: &str,
) -> Option<&'a Receipt> {
    let mut cur: Option<&Receipt> = None;
    for r in receipts
        .iter()
        .filter(|r| r.check() == check_id && r.content() == content)
    {
        if r.passes() || (s(&r.v, "flag") == "flaky" && s(&r.v, "by") == "human") {
            // A pass, or the human's call that the failure was flaky, ends the mark.
            cur = None;
        } else if r.outcome().is_some() {
            cur = Some(r);
        }
    }
    cur
}

/// The human's skip of a check of checkpoint `k`, if one stands: it holds at any content and ends when the human
/// later asks for the check to run again.
pub fn skip_of<'a>(
    st: &'a crate::events::State,
    k: &str,
    check_id: &str,
) -> Option<&'a crate::events::CheckAccept> {
    st.check_accepts
        .get(&(k.to_string(), check_id.to_string()))
        .filter(|a| a.skipped)
        .filter(|a| {
            !st.ck_reruns.iter().any(|r| {
                r.checkpoint == k && r.seq > a.seq && r.checks.iter().any(|c| c == check_id)
            })
        })
}

/// The human's accept of a check of checkpoint `k` for exactly this content, if there is one (D-110), or the
/// human's skip of it, which holds at any content.
pub fn accepted_at<'a>(
    st: &'a crate::events::State,
    k: &str,
    check_id: &str,
    content: &str,
) -> Option<&'a crate::events::CheckAccept> {
    if let Some(a) = skip_of(st, k, check_id) {
        return Some(a);
    }
    st.check_accepts
        .get(&(k.to_string(), check_id.to_string()))
        .filter(|a| !a.skipped && a.content == content)
        // The human's later request that the check run again ends the accept.
        .filter(|a| crate::events::rerun_of(st, k, check_id, content).is_none_or(|r| r.seq < a.seq))
}

/// The standing mark of a check of checkpoint `k`, unless the human accepted it for this content.
pub fn standing_unaccepted<'a>(
    st: &crate::events::State,
    receipts: &'a [Receipt],
    k: &str,
    check_id: &str,
    content: &str,
) -> Option<&'a Receipt> {
    if accepted_at(st, k, check_id, content).is_some() {
        return None;
    }
    standing_outcome(receipts, check_id, content)
}

/// A check is satisfied at `content` when a sealed, passing receipt for it carries that content hash.
///
/// R-58: a pass that follows a failing run at the same content counts only after the checkpoint
/// reviewer recorded a judgement of acceptable flakiness or another cause; a judgement that the
/// failure stands, or none at all, leaves the check unproven.
pub fn satisfied_at<'a>(
    receipts: &'a [Receipt],
    check_id: &str,
    content: &str,
) -> Option<&'a Receipt> {
    let here = || {
        receipts
            .iter()
            .filter(|r| r.check() == check_id && r.content() == content)
    };
    let pass = here().rev().find(|r| r.passes())?;
    let pass_n = receipt_number(pass.id()).unwrap_or(0);
    // The judgement must come after the latest failing run that precedes the pass that counts.
    let failed_first = here()
        .filter(|r| r.is_run() && r.seal_ok && r.v["exit"].as_i64() != Some(0))
        .map(|r| receipt_number(r.id()).unwrap_or(0))
        .filter(|n| *n < pass_n)
        .max();
    let last_judgement = here().rfind(|r| r.seal_ok && !s(&r.v, "judgement").is_empty());
    if let Some(j) = last_judgement {
        if s(&j.v, "judgement") == "failure" {
            return None;
        }
    }
    if let Some(f) = failed_first {
        let judged = last_judgement
            .map(|j| receipt_number(j.id()).unwrap_or(0) > f)
            .unwrap_or(false);
        if !judged {
            return None;
        }
    }
    Some(pass)
}

/// A unit's check is satisfied at `content` by a sealed passing receipt at that content. The judgement
/// rule of R-58 belongs to the checkpoint's checks, where a reviewer can record it, so it is not asked
/// here: a unit check that failed and then passed on a deliberate repeat counts.
pub fn satisfied_unit_at<'a>(
    receipts: &'a [Receipt],
    check_id: &str,
    content: &str,
) -> Option<&'a Receipt> {
    receipts
        .iter()
        .rev()
        .find(|r| r.check() == check_id && r.content() == content && r.passes())
}

/// Whether the check has a pass at this content that waits for the reviewer's judgement of an earlier
/// failure: the one case where a passing receipt does not count yet.
pub fn awaits_judgement(receipts: &[Receipt], check_id: &str, content: &str) -> bool {
    satisfied_at(receipts, check_id, content).is_none()
        && receipts
            .iter()
            .any(|r| r.check() == check_id && r.content() == content && r.passes())
        && !receipts.iter().any(|r| {
            r.check() == check_id && r.content() == content && s(&r.v, "judgement") == "failure"
        })
}

/// The judgements the checkpoint reviewer can record (R-58).
pub const JUDGEMENTS: [&str; 3] = ["flaky", "failure", "other"];

/// `bf evidence run <check> --judge flaky|failure|other --reason ...`: the checkpoint reviewer judges a
/// check that failed and then passed on a deliberate repeat at the same content. Flaky and other count
/// the pass (flaky is flagged on the receipt); a failure stands as a `fail` receipt, so the check goes
/// to the checkpoint fix.
///
/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn judge(p: &Project, check_id: &str, judgement: &str, reason: &str, top: &Path) -> R<Value> {
    judge_cx(&mut Cx::uncached(p), check_id, judgement, reason, top)
}

/// `judge`, asking the command's context for the receipts.
pub fn judge_cx(
    cx: &mut Cx,
    check_id: &str,
    judgement: &str,
    reason: &str,
    top: &Path,
) -> R<Value> {
    let p = &cx.project().clone();
    if !JUDGEMENTS.contains(&judgement) {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.judge.1",
                &[("check_id", check_id), ("judgement", judgement)],
            ),
            strings::t("sweep_core.evidence.judge.2", &[]),
            &[&strings::t("sweep_core.evidence.judge.3", &[])],
            strings::t("sweep_core.evidence.judge.4", &[]),
        ));
    }
    if reason.trim().is_empty() {
        return Err(refuse(
            strings::t("sweep_core.evidence.judge.5", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.judge.6", &[]),
            &[&strings::t("sweep_core.evidence.judge.7", &[])],
            strings::t("sweep_core.evidence.judge.4", &[]),
        ));
    }
    let chk = p.require_record(check_id)?;
    if s(&chk, "kind") != "check" || s(&chk, "how") != "command" {
        return Err(refuse(
            strings::t("sweep_core.evidence.judge.5", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.judge.8", &[]),
            &[&strings::t("sweep_core.evidence.judge.9", &[])],
            strings::t("sweep_core.evidence.judge.4", &[]),
        ));
    }
    let content = p.content_hash(top)?;
    let receipts = fresh_receipts(cx)?;
    let here: Vec<&Receipt> = receipts
        .iter()
        .filter(|r| r.check() == check_id && r.content() == content)
        .collect();
    let failed = here
        .iter()
        .any(|r| r.is_run() && r.seal_ok && r.v["exit"].as_i64() != Some(0));
    let passed = here.iter().any(|r| r.passes());
    if !(failed && passed) {
        return Err(refuse(
            strings::t("sweep_core.evidence.judge.5", &[("check_id", check_id)]),
            strings::t("sweep_core.evidence.judge.10", &[]),
            &[&strings::t("sweep_core.evidence.judge.11", &[])],
            strings::t("sweep_core.evidence.judge.4", &[]),
        ));
    }
    let (kind, flag) = match judgement {
        "failure" => ("fail", ""),
        "flaky" => ("judge", "flaky"),
        _ => ("judge", ""),
    };
    let v = json!({
        "type": kind,
        "check": check_id,
        "judgement": judgement,
        "flag": flag,
        "reason": format!("{judgement}: {}", reason.trim()),
        "content_hash": content,
        "at": util::now(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.judged",
        json!({"receipt": v["id"], "check": check_id, "judgement": judgement}),
    )?;
    Ok(v)
}

/// `bf evidence run --probe <K> -- <command...>`: a command the checkpoint reviewer runs in its own copy
/// that is not one of the checkpoint's checks, such as a probe test. It is recorded with the command, the
/// content it ran on, the exit code and the end of its output, and it settles nothing: no check, gate or
/// close counts it as proof.
pub fn probe(p: &Project, checkpoint: &str, argv: &[String], top: &Path) -> R<Value> {
    if argv.is_empty() {
        return Err(refuse(
            strings::t("sweep_core.evidence.probe.1", &[]),
            strings::t("sweep_core.evidence.probe.2", &[]),
            &[&strings::t("sweep_core.evidence.probe.3", &[])],
            strings::t("sweep_core.evidence.probe.4", &[]),
        ));
    }
    let content = p.content_hash(top)?;
    let (exit, tail, out_hash, total, sandboxed) =
        exec_capture(p, top, argv, p.policy.evidence.tail_bytes)?;
    let after = p.content_hash(top)?;
    let v = json!({
        "type": "probe",
        "check": checkpoint,
        "command": argv.join(" "),
        "program": CHECK_SHELL,
        "sandbox": if sandboxed { "sandbox-exec" } else { "none" },
        "exit": exit,
        "content_hash": content,
        "content_after": after,
        "output_hash": out_hash,
        "bytes": total,
        "output_tail": tail,
        "at": util::now(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.probe",
        json!({"receipt": v["id"], "checkpoint": checkpoint, "exit": exit}),
    )?;
    Ok(v)
}

/// A run of a sync check: the engine runs one of the checks every unit of the checkpoint is held to on the
/// joined content, as part of the sync `sync` (the newest receipt number when the sync started). It is
/// recorded with its command, exit and content, and settles nothing: no unit's check and no checkpoint's
/// check counts it. The receipt's `reason` is the label of the sync check, sealed with the rest.
pub fn sync_run(
    p: &Project,
    checkpoint: &str,
    label: &str,
    argv: &[String],
    top: &Path,
    sync: u64,
) -> R<Value> {
    let content = p.content_hash(top)?;
    let (exit, tail, out_hash, total, sandboxed) =
        exec_capture(p, top, argv, p.policy.evidence.tail_bytes)?;
    let after = p.content_hash(top)?;
    let v = json!({
        "type": "sync",
        "check": checkpoint,
        "reason": label,
        "sync": sync,
        "command": argv.join(" "),
        "program": CHECK_SHELL,
        "sandbox": if sandboxed { "sandbox-exec" } else { "none" },
        "exit": exit,
        "content_hash": content,
        "content_after": after,
        "output_hash": out_hash,
        "bytes": total,
        "output_tail": tail,
        "at": util::now(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.sync",
        json!({"receipt": v["id"], "checkpoint": checkpoint, "check": label, "exit": exit}),
    )?;
    Ok(v)
}

/// The engine's own receipt for the checkpoint review, written when the reviewer reports a clean review:
/// the review settles the check that names it, at the content it judged.
pub fn review_receipt(p: &Project, check_id: &str, content: &str, says: &str) -> R<Value> {
    let v = json!({
        "type": "attach",
        "check": check_id,
        "reason": says,
        "content_hash": content,
        "at": util::now(),
    });
    let v = write_receipt(p, v)?;
    events::append(
        p,
        "evidence.attach",
        json!({"receipt": v["id"], "check": check_id, "unit": null}),
    )?;
    Ok(v)
}

/// An audit source of a checkpoint takes no met or failed mark from a worker: the engine writes its receipt
/// from the auditor's report (R-77). A check that is no audit source is not touched.
fn refuse_audit_mark(cx: &mut Cx, chk: &Value, what: &str) -> R<()> {
    let pl = cx.plan()?;
    let id = s(chk, "id");
    if !crate::ckaudit::is_source_anywhere(pl, id) {
        return Ok(());
    }
    let k = pl
        .checkpoints
        .iter()
        .map(|k| s(k, "id"))
        .find(|k| crate::ckaudit::is_source(pl, k, id))
        .unwrap_or("");
    let role = crate::ckaudit::role_of(pl, id);
    let sub = [("what", what), ("check", id), ("k", k), ("role", role)];
    Err(crate::refusal::refuse_owned(
        crate::strings::t("ck_audit_order.refuse.mark.what", &sub),
        crate::strings::t("ck_audit_order.refuse.mark.why", &sub),
        vec![crate::strings::t("ck_audit_order.refuse.mark.step", &sub)],
        crate::strings::t("ck_audit_order.refuse.mark.check", &sub),
    ))
}

fn refuse_review_check(chk: &Value, what: &str) -> R<()> {
    if s(chk, "named") == crate::checks::CHECKPOINT_REVIEW {
        return Err(refuse(
            strings::t(
                "sweep_core.evidence.refuse_review_check.1",
                &[("what", what), ("v2", (s(chk, "id")))],
            ),
            strings::t("sweep_core.evidence.refuse_review_check.3", &[]),
            &[&strings::t(
                "sweep_core.evidence.refuse_review_check.4",
                &[],
            )],
            strings::t("sweep_core.evidence.refuse_review_check.5", &[]),
        ));
    }
    Ok(())
}

/// One check a unit's landing requires: its own check records and the checks every unit must pass.
pub struct UnitNeed<'a> {
    pub id: String,
    /// One of the checks every unit must pass, not a check record of the unit.
    pub attached: bool,
    /// The passing receipt at the content asked for, when there is one.
    pub met: Option<&'a Receipt>,
    /// The line landing prints when the check is not met.
    pub line: String,
}

/// Every check the landing of `unit` requires at `content`, each with whether it is met: the unit's own
/// check records, then the checks every unit must pass (R-76). Landing and `bf evidence verify --unit`
/// both take their list from here.
pub fn unit_landing_needs<'a>(
    p: &Project,
    pl: &crate::plan::Plan,
    st: &crate::events::State,
    receipts: &'a [Receipt],
    unit: &str,
    content: &str,
) -> Vec<UnitNeed<'a>> {
    let wt = p.copy_dir(unit);
    let mut out = Vec::new();
    // A unit or a check changed by an amendment the human has not approved is a draft: landing waits.
    for d in pl.unit(unit).into_iter().chain(pl.unit_checks(unit)) {
        if let Some(a) = crate::gates::unapproved_change(st, d) {
            out.push(UnitNeed {
                id: s(d, "id").to_string(),
                attached: false,
                met: None,
                line: crate::gates::draft_line(st, s(d, "id"), &a),
            });
        }
    }
    // A check of the approved plan that belonged to this unit and that a draft moved away, changed or
    // deleted still holds the landing: the plan in force is what the human approved, not the draft.
    for (cid, a) in crate::gates::drafts_off_unit(st, &pl.checks, unit) {
        if out
            .iter()
            .any(|n| n.id == cid && !n.attached && n.met.is_none())
        {
            continue;
        }
        out.push(UnitNeed {
            id: cid.clone(),
            attached: false,
            met: None,
            line: crate::gates::draft_line(st, &cid, &a),
        });
    }
    for c in pl.unit_checks(unit) {
        let cid = s(c, "id");
        let met = satisfied_unit_at(receipts, cid, content);
        let stale = receipts.iter().any(|r| r.check() == cid && r.passes());
        let out_by = receipts
            .iter()
            .filter(|r| r.check() == cid && r.content() == content && r.seal_ok)
            .filter(|r| r.v["exit"].as_i64() == Some(0))
            .find_map(|r| put_out_by(st, r));
        if let (None, Some(by)) = (met, &out_by) {
            out.push(UnitNeed {
                id: cid.to_string(),
                attached: false,
                met,
                line: put_out_line(cid, by, unit, s(c, "command"), &wt),
            });
            continue;
        }
        out.push(UnitNeed {
            id: cid.to_string(),
            attached: false,
            met,
            line: strings::t(
                "sweep_core.evidence.unit_landing_needs.1",
                &[
                    ("cid", cid),
                    (
                        "v2",
                        &(if stale {
                            strings::t("sweep_core.evidence.unit_landing_needs.2", &[])
                        } else {
                            strings::t("sweep_core.evidence.unit_landing_needs.3", &[])
                        })
                        .to_string(),
                    ),
                    ("unit", unit),
                    ("display", &wt.display().to_string()),
                ],
            ),
        });
    }
    for a in crate::checks::attached_for_unit(p, pl, st, unit).0 {
        let met = crate::checks::attached_receipt(receipts, &a, content);
        let stale = receipts.iter().any(|r| r.check() == a.id() && r.passes());
        let out_by = receipts
            .iter()
            .filter(|r| r.check() == a.id() && r.content() == content && r.seal_ok)
            .filter(|r| r.v["exit"].as_i64() == Some(0))
            .find_map(|r| put_out_by(st, r));
        if let (None, Some(by)) = (met, &out_by) {
            out.push(UnitNeed {
                id: a.id(),
                attached: true,
                met,
                line: put_out_line(&a.id(), by, unit, &a.command_line(), &wt),
            });
            continue;
        }
        out.push(UnitNeed {
            id: a.id(),
            attached: true,
            met,
            line: strings::t(
                "sweep_core.evidence.unit_landing_needs.4",
                &[
                    ("id", &a.id().to_string()),
                    (
                        "v2",
                        &(if stale {
                            strings::t("sweep_core.evidence.unit_landing_needs.5", &[])
                        } else {
                            strings::t("sweep_core.evidence.unit_landing_needs.3", &[])
                        })
                        .to_string(),
                    ),
                    ("id_2", &a.id().to_string()),
                    ("unit", unit),
                    ("command_line", &a.command_line().to_string()),
                    ("display", &wt.display().to_string()),
                ],
            ),
        });
    }
    out
}

/// A check in scope whose counting pass followed a failing run of the same check at the same content.
pub struct PassAfterFailure {
    pub check: String,
    pub failing: String,
    pub passing: String,
}

/// The mark for a check met by `pass`: the latest sealed failing run at that content numbered before it.
fn pass_after_failure(
    receipts: &[Receipt],
    check: &str,
    pass: &Receipt,
) -> Option<PassAfterFailure> {
    let pass_n = receipt_number(pass.id())?;
    receipts
        .iter()
        .filter(|r| {
            r.check() == check
                && r.content() == pass.content()
                && r.is_run()
                && r.seal_ok
                && r.v["exit"].as_i64() != Some(0)
        })
        .filter_map(|r| Some((receipt_number(r.id())?, r)))
        .filter(|(n, _)| *n < pass_n)
        .max_by_key(|(n, _)| *n)
        .map(|(_, r)| PassAfterFailure {
            check: check.to_string(),
            failing: r.id().to_string(),
            passing: pass.id().to_string(),
        })
}

/// What `verify` found beyond the rows.
pub struct Verified {
    pub rows: Vec<VerifyRow>,
    pub ok: bool,
    /// With `--unit`: the checks whose pass followed a failure at the same content.
    pub pass_after_failure: Vec<PassAfterFailure>,
    /// With `--unit`: the lines of the checks landing would refuse.
    pub unmet: Vec<(String, String)>,
}

pub struct VerifyRow {
    pub receipt: String,
    pub check: String,
    pub seal_ok: bool,
    pub content_ok: Option<bool>,
    pub exit: Option<i64>,
    /// The amendment that put this receipt out of count (empty text when a re-opening that is no
    /// amendment did); `None` when the receipt counts or is out of count for another reason.
    pub put_out: Option<String>,
    /// The load line of the receipt; empty for one written before the load was kept.
    pub load: String,
}

/// `bf evidence verify [--unit U] [--checkpoint K]`
pub fn verify(
    p: &Project,
    unit: Option<&str>,
    checkpoint: Option<&str>,
) -> R<(Vec<VerifyRow>, bool)> {
    let v = verify_full(p, unit, checkpoint)?;
    Ok((v.rows, v.ok))
}

/// The thin form of C-66: it builds a context with no cache for its one call.
pub fn verify_full(p: &Project, unit: Option<&str>, checkpoint: Option<&str>) -> R<Verified> {
    verify_full_cx(&mut Cx::uncached(p), unit, checkpoint)
}

/// `verify_full`, asking the command's context for the receipts, the state and the plan.
pub fn verify_full_cx(cx: &mut Cx, unit: Option<&str>, checkpoint: Option<&str>) -> R<Verified> {
    let p = &cx.project().clone();
    // A checkpoint's scope wins when both are given.
    let unit = if checkpoint.is_some() { None } else { unit };
    let receipts = cx.receipts()?.to_vec();
    let floors_st = cx.state().cloned().unwrap_or_default();
    let mut current: Option<(String, Vec<String>)> = None; // content hash and the checks in scope
    let mut pass_marks: Vec<PassAfterFailure> = Vec::new();
    let mut unmet: Vec<(String, String)> = Vec::new();
    if let Some(u) = unit {
        let dir = p.copy_dir(u);
        let st = cx.state()?.clone();
        // A landed unit's working copy is removed: its content is what its `unit.land` event recorded.
        let landed = st
            .units
            .get(u)
            .filter(|x| x.state == "landed" && !x.landed_hash.is_empty() && !dir.is_dir())
            .map(|x| x.landed_hash.clone());
        let content = match landed {
            Some(h) => h,
            None => {
                let top = if dir.is_dir() { dir } else { p.top.clone() };
                p.content_hash(&top)?
            }
        };
        let pl = cx.plan()?;
        let needs = unit_landing_needs(p, pl, &st, &receipts, u, &content);
        for n in &needs {
            match n.met {
                Some(pass) => pass_marks.extend(pass_after_failure(&receipts, &n.id, pass)),
                None => unmet.push((n.id.clone(), n.line.clone())),
            }
        }
        current = Some((content, needs.iter().map(|n| n.id.clone()).collect()));
    }
    if let Some(k) = checkpoint {
        let rec = p.require_record(k)?;
        let dir = p.copy_dir(k);
        let top = if dir.is_dir() { dir } else { p.top.clone() };
        current = Some((
            p.content_hash(&top)?,
            crate::store::str_list(&rec, "checks"),
        ));
    }
    let mut rows = Vec::new();
    let mut all_ok = true;
    for r in &receipts {
        // A probe run settles nothing; it is in the evidence, never in a verification.
        // A sync run settles nothing either; it is listed apart, below.
        if matches!(s(&r.v, "type"), "probe" | "judge" | "sync") {
            continue;
        }
        if let Some((_, ids)) = &current {
            if !ids.iter().any(|i| i == r.check()) {
                continue;
            }
        }
        let content_ok = current.as_ref().map(|(h, _)| h == r.content());
        // Scoped: an older receipt for other content is shown (OTHER) but only a bad seal fails it;
        // what counts is that every check in scope has a passing receipt at the current content (below).
        // Unscoped: every receipt must be sealed and passing.
        let ok = if current.is_some() {
            r.seal_ok
        } else {
            r.seal_ok && r.passes()
        };
        if !ok {
            all_ok = false;
        }
        rows.push(VerifyRow {
            receipt: r.id().to_string(),
            check: r.check().to_string(),
            seal_ok: r.seal_ok,
            content_ok,
            exit: r.v["exit"].as_i64(),
            put_out: put_out_by(&floors_st, r),
            load: load_line(&r.v),
        });
    }
    // The sync's runs of this checkpoint, apart from its own receipts: each row's check reads
    // `sync:<the sync check>`. They are shown, never counted: only a bad seal fails the verification.
    if let (Some(k), Some((h, _))) = (checkpoint, &current) {
        for r in receipts
            .iter()
            .filter(|r| s(&r.v, "type") == "sync" && r.check() == k)
        {
            if !r.seal_ok {
                all_ok = false;
            }
            rows.push(VerifyRow {
                receipt: r.id().to_string(),
                check: format!("sync:{}", s(&r.v, "reason")),
                seal_ok: r.seal_ok,
                content_ok: Some(h == r.content()),
                exit: r.v["exit"].as_i64(),
                put_out: None,
                load: load_line(&r.v),
            });
        }
    }
    // With a scope, every check in scope must have at least one passing receipt at the current content.
    if unit.is_some() {
        // Landing's own list: a check it would refuse fails the verification too.
        if !unmet.is_empty() {
            all_ok = false;
        }
    } else if let Some((h, ids)) = &current {
        for id in ids {
            // A checkpoint's checks also need the judgement of a pass that followed a failure.
            if satisfied_at(&receipts, id, h).is_none() {
                all_ok = false;
            }
        }
    }
    Ok(Verified {
        rows,
        ok: all_ok,
        pass_after_failure: pass_marks,
        unmet,
    })
}

#[cfg(test)]
mod heavy_limit_tests {
    use super::{keep_last_bytes, shortened_limit};

    #[test]
    fn an_output_tail_is_cut_on_a_character_boundary() {
        // Two-, three- and four-byte characters, cut at every offset.
        let text = "aé€😀b".as_bytes().to_vec();
        for keep in 0..=text.len() + 1 {
            let mut t = text.clone();
            keep_last_bytes(&mut t, keep);
            assert!(t.len() <= keep, "keep {keep}");
            let s = String::from_utf8(t).expect("valid text");
            assert!(!s.contains('\u{FFFD}'));
            assert!("aé€😀b".ends_with(&s));
        }
        // Bytes that are not text lose at most three bytes at the cut.
        let mut t = vec![0x80u8; 10];
        keep_last_bytes(&mut t, 5);
        assert_eq!(t.len(), 2);
        let mut t = "€€€".as_bytes().to_vec();
        keep_last_bytes(&mut t, 4);
        assert_eq!(String::from_utf8(t).unwrap(), "€");
    }

    #[test]
    fn the_variable_only_shortens_the_limit() {
        assert_eq!(shortened_limit(3600, None), 3600);
        assert_eq!(shortened_limit(3600, Some("5")), 5);
        assert_eq!(shortened_limit(3600, Some("999999")), 3600);
        assert_eq!(shortened_limit(3600, Some("0")), 3600);
        assert_eq!(shortened_limit(3600, Some("x")), 3600);
    }
}
