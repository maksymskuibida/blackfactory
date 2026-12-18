//! The cost ledger and budget (component C-9, D-58, R-17, R-66): the cost of each piece of work is read
//! from the harness's own transcripts on the machine, as token counts by model and class and no other
//! text, turned into money only with the space's price table, summed for an intent and a space with the
//! unknown part apart, and a space whose known sum reaches its cap is stopped. No network connection
//! is ever opened here: files only.

use crate::events::{self, Event, Scope};
use crate::refusal::R;
use crate::session::files::{self, SessionFile};
use crate::store::layout::DEFAULT_SPACE;
use crate::store::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The classes of tokens a transcript counts, in the order of a `Usage` row.
pub const CLASSES: [&str; 4] = ["input", "output", "cache_write", "cache_read"];

/// Token counts by model, then by class (input, output, cache write, cache read).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage(pub BTreeMap<String, [u64; 4]>);

impl Usage {
    pub fn add(&mut self, o: &Usage) {
        for (m, a) in &o.0 {
            let e = self.0.entry(m.clone()).or_default();
            for i in 0..4 {
                e[i] += a[i];
            }
        }
    }

    pub fn total(&self) -> u64 {
        self.0.values().flat_map(|a| a.iter()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    pub fn to_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (model, a) in &self.0 {
            let mut row = serde_json::Map::new();
            for (i, c) in CLASSES.iter().enumerate() {
                row.insert((*c).to_string(), json!(a[i]));
            }
            m.insert(model.clone(), Value::Object(row));
        }
        Value::Object(m)
    }
}

/// The cost of tokens in the unit of the space's cap: a count of tokens for the unit `tokens`, else
/// money by the price table (the price of a million tokens of each class). A model or a class with no
/// price, and no tokens at all, give no cost: unknown is never zero (T-10).
pub fn value_of(u: &Usage, b: &crate::policy::Budget) -> Option<f64> {
    if u.is_empty() {
        return None;
    }
    if b.unit.eq_ignore_ascii_case("tokens") {
        return Some(u.total() as f64);
    }
    let mut sum = 0.0;
    for (model, a) in &u.0 {
        if a.iter().all(|n| *n == 0) {
            continue;
        }
        let prices = b.prices.get(model)?;
        for (i, c) in CLASSES.iter().enumerate() {
            if a[i] > 0 {
                sum += a[i] as f64 * prices.get(*c)? / 1_000_000.0;
            }
        }
    }
    Some(sum)
}

// ---- reading a transcript ------------------------------------------------------------------------

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    message: Option<Msg>,
}

#[derive(Deserialize)]
struct Msg {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    usage: Option<Us>,
}

#[derive(Deserialize)]
struct Us {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
}

/// The model's name when it is made of letters, digits, dots and dashes only.
fn model_name(m: &str) -> Option<&str> {
    (!m.is_empty()
        && m.len() <= 128
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    .then_some(m)
}

/// The model bucket of a name that fails the check: it has no price, so its cost is unknown.
const BAD_MODEL: &str = "unnamed";

fn take_line(buf: &[u8], into: &mut Usage) {
    if !buf.windows(7).any(|w| w == b"\"usage\"") {
        return;
    }
    let Ok(l) = serde_json::from_slice::<Line>(buf) else {
        return;
    };
    let Some(m) = l.message else { return };
    let Some(u) = m.usage else { return };
    let row = [
        u.input_tokens.unwrap_or(0),
        u.output_tokens.unwrap_or(0),
        u.cache_creation_input_tokens.unwrap_or(0),
        u.cache_read_input_tokens.unwrap_or(0),
    ];
    if row.iter().all(|n| *n == 0) {
        return;
    }
    let name = m
        .model
        .as_deref()
        .and_then(model_name)
        .unwrap_or(BAD_MODEL)
        .to_string();
    let e = into.0.entry(name).or_default();
    for i in 0..4 {
        e[i] += row[i];
    }
}

/// What one pass over the lines after `from` found.
enum Pass {
    Read {
        usage: Usage,
        end: u64,
    },
    /// The file is shorter than the bytes already read.
    Lower {
        len: u64,
    },
    Unreadable,
}

/// One pass over a transcript from the byte `from`: the token counts of the complete lines after it,
/// and no other text, kept nowhere.
fn read_from(path: &Path, from: u64) -> Pass {
    let Ok(mut f) = fs::File::open(path) else {
        return Pass::Unreadable;
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return Pass::Unreadable;
    };
    if len < from {
        return Pass::Lower { len };
    }
    if len == from {
        return Pass::Read {
            usage: Usage::default(),
            end: from,
        };
    }
    if f.seek(SeekFrom::Start(from)).is_err() {
        return Pass::Unreadable;
    }
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    let mut usage = Usage::default();
    let mut end = from;
    loop {
        buf.clear();
        let Ok(n) = r.read_until(b'\n', &mut buf) else {
            return Pass::Unreadable;
        };
        if n == 0 {
            break;
        }
        if buf.last() != Some(&b'\n') {
            // A last line with no newline counts when it is whole.
            if serde_json::from_slice::<serde::de::IgnoredAny>(&buf).is_ok() {
                take_line(&buf, &mut usage);
                end += n as u64;
            }
            break;
        }
        end += n as u64;
        take_line(&buf, &mut usage);
    }
    Pass::Read { usage, end }
}

fn push_text(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| push_text(x, out)),
        Value::Object(o) => {
            if let Some(t) = o.get("text") {
                push_text(t, out);
            }
        }
        _ => {}
    }
}

/// The first message of the human or of the parent in a transcript: `None` while the file holds none,
/// else the first of `tokens` the message holds (an empty text for none). The text is never kept.
fn classify(path: &Path, tokens: &[String]) -> Option<String> {
    // Callers pass only a real path that was checked to lie under the root; nothing else is opened.
    let f = fs::File::open(path).ok()?;
    let mut r = BufReader::new(f.take(8 << 20));
    let mut buf = Vec::new();
    for _ in 0..400 {
        buf.clear();
        if r.read_until(b'\n', &mut buf).ok()? == 0 {
            return None;
        }
        if !buf.windows(6).any(|w| w == b"\"user\"") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            continue;
        };
        if v["type"] != "user" && v["message"]["role"] != "user" {
            continue;
        }
        let mut text = String::new();
        push_text(&v["message"]["content"], &mut text);
        return Some(
            tokens
                .iter()
                .find(|t| !t.is_empty() && text.contains(t.as_str()))
                .cloned()
                .unwrap_or_default(),
        );
    }
    None
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let path = e.path();
        if ft.is_dir() {
            if depth < 8 {
                walk(&path, depth + 1, out);
            }
        } else if path.extension().and_then(|x| x.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
}

/// The real path of a transcript when it lies under the transcript root of the accepted policy.
fn under_root(root: &str, f: &Path) -> Option<PathBuf> {
    if root.is_empty() {
        return None;
    }
    let c = fs::canonicalize(f).ok()?;
    c.starts_with(Path::new(root)).then_some(c)
}

fn mtime(p: &Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---- the journal of the pieces of work ------------------------------------------------------------

/// What the report of a piece of work said of its cost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Hand {
    /// The report made no cost event.
    NoEvent,
    /// The report carried no cost: counted as unknown until the engine reads one.
    Unknown,
    /// The report carried this cost by hand.
    Given(f64),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FileSt {
    offset: u64,
    usage: Usage,
    lower_len: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Piece {
    key: String,
    unit: String,
    role: String,
    issued: u64,
    #[serde(default)]
    reported: Option<Hand>,
    #[serde(default)]
    files: BTreeMap<String, FileSt>,
    #[serde(default)]
    rec_tokens: u64,
    #[serde(default)]
    rec_value: Option<f64>,
    #[serde(default)]
    applied: bool,
    /// The checkpoint of the piece's own unit closed: no new transcript is searched for it any more
    /// (the files it already has are still read).
    #[serde(default)]
    settled: bool,
    /// When the search for new transcripts of the piece began: the first reading after its report.
    /// Zero until then. The 24 hours of the search count from here, so an idle night between the note
    /// of a token and the first `bf next` does not end the search before it began.
    #[serde(default)]
    walk_from: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Journal {
    #[serde(default)]
    pieces: BTreeMap<String, Piece>,
    #[serde(default)]
    classes: BTreeMap<String, String>,
}

fn journal_path(p: &Project) -> PathBuf {
    p.intent_state_file("cost-work.json")
}

fn load_journal_at(path: &Path) -> Journal {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_journal(p: &Project, j: &Journal) -> R<()> {
    let path = journal_path(p);
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    crate::util::atomic_write(&path, serde_json::to_string(j)?.as_bytes())?;
    Ok(())
}

/// Every role token the engine issued, of every intent (a transcript that holds one is a piece of
/// work, and one that holds none is the session's own).
fn all_tokens(p: &Project) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Ok(reg) = crate::intents::Registry::load(p) else {
        return journal_tokens(p);
    };
    for (space, name) in reg.intents.keys() {
        if let Ok(q) = p.clone().with_intent(space, name) {
            out.extend(journal_tokens(&q));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The tokens of the journal and the tokens handed out now and not noted yet.
fn journal_tokens(p: &Project) -> Vec<String> {
    if !p.layout.has_intent() {
        return Vec::new();
    }
    let mut v: Vec<String> = load_journal_at(&journal_path(p))
        .pieces
        .into_keys()
        .collect();
    if let Ok(t) = fs::read_to_string(p.tokens_path()) {
        if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&t) {
            v.extend(o.values().filter_map(|x| x.as_str().map(str::to_string)));
        }
    }
    v
}

/// Add every token of the tokens file that the journal does not know yet.
fn note_into(p: &Project, j: &mut Journal) {
    let Ok(t) = fs::read_to_string(p.tokens_path()) else {
        return;
    };
    let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&t) else {
        return;
    };
    for (key, tok) in o {
        let Some(tok) = tok.as_str() else { continue };
        if j.pieces.contains_key(tok) {
            continue;
        }
        let (unit, role) = key.split_once(':').unwrap_or((key.as_str(), ""));
        j.pieces.insert(
            tok.to_string(),
            Piece {
                key: key.clone(),
                unit: unit.to_string(),
                role: role.to_string(),
                issued: crate::util::now_secs(),
                ..Piece::default()
            },
        );
    }
}

fn with_journal(p: &Project, body: impl FnOnce(&mut Journal)) {
    if !p.layout.has_intent() {
        return;
    }
    let Ok(_l) = crate::lock::state_leaf(
        p,
        "cost.lock",
        &crate::strings::t("cli.cost.lock.note", &[]),
    ) else {
        return;
    };
    let mut j = load_journal_at(&journal_path(p));
    body(&mut j);
    let _ = save_journal(p, &j);
}

/// Remember the tokens just handed out, so the work behind each is found by its token later.
pub fn note_tokens(p: &Project) {
    // Nothing is written when every token is known already.
    let mut probe = load_journal_at(&journal_path(p));
    let before = probe.pieces.len();
    note_into(p, &mut probe);
    if probe.pieces.len() == before {
        return;
    }
    with_journal(p, |j| note_into(p, j));
}

/// Remember that the work of `token` was reported, and what the report said of its cost.
/// `event` is whether the report made a cost event; `cost` is the cost passed by hand, if any.
pub fn mark_reported(p: &Project, token: Option<&str>, event: bool, cost: Option<f64>) {
    let Some(token) = token else { return };
    // Work of a checkpoint makes no unit event: with no cost passed it is counted unknown here, in a
    // cost event, until the engine reads a cost from its transcript (R-66, TH-12).
    let mut unknown_event: Option<(Scope, Value)> = None;
    let budget = p.policy.budget.clone();
    with_journal(p, |j| {
        note_into(p, j);
        if let Some(piece) = j.pieces.get_mut(token.trim()) {
            let counted =
                matches!(piece.reported, Some(Hand::Unknown | Hand::Given(_))) || piece.applied;
            // The work of a space (the writer of a note) makes no unit event either: its cost is recorded
            // here, against the space, with the cost passed by hand or counted unknown.
            let checkpoint_work =
                !event && (piece.unit.starts_with("K-") || is_space_work(&piece.role));
            // The engine takes a repeat of a report as the same report (its id leaves the cost out), so a
            // piece already recorded with a counted hand keeps what its first report recorded.
            if matches!(piece.reported, Some(Hand::Unknown | Hand::Given(_))) {
                return;
            }
            piece.reported = Some(match (event || checkpoint_work, cost) {
                (false, _) => Hand::NoEvent,
                (true, Some(c)) => Hand::Given(c),
                (true, None) => Hand::Unknown,
            });
            if checkpoint_work && !counted {
                let scope = if is_space_work(&piece.role) {
                    Scope::Workspace
                } else {
                    Scope::Intent {
                        space: p.space().to_string(),
                        intent: p.intent().to_string(),
                    }
                };
                // A cost passed by hand is that work's cost (the transcript reading later replaces it);
                // with none passed the work counts unknown.
                let given = cost.unwrap_or(0.0);
                let known = cost.is_some();
                unknown_event = Some((
                    scope,
                    json!({"what": "work", "piece": format!("{}#{}", piece.key, &token.trim()[..token.trim().len().min(8)]),
                        "unit": piece.unit, "role": piece.role, "space": p.space(),
                        "cost_unit": budget.unit, "lower": false, "unknown": !known,
                        "counts_unknown": !known, "delta": given, "hand": 0.0,
                        "value": Value::Null,
                        "was_unknown": false}),
                ));
            }
        }
    });
    if let Some((scope, d)) = unknown_event {
        let _ = append(p, &scope, d);
    }
}

// ---- recording --------------------------------------------------------------------------------------

fn append(p: &Project, scope: &Scope, data: Value) -> R<()> {
    match events::append_to(p, scope, Event::new("cost.recorded", data.clone())) {
        Ok(_) => Ok(()),
        Err(e) => {
            if matches!(scope, Scope::Intent { .. }) {
                events::append_to(p, &Scope::Workspace, Event::new("cost.recorded", data))?;
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

/// The budget of a space as its accepted policy holds it.
pub fn budget_of(p: &Project, space: &str) -> crate::policy::Budget {
    if p.space() == space {
        return p.policy.budget.clone();
    }
    if let Ok(reg) = crate::intents::Registry::load(p) {
        for ((s, name), info) in &reg.intents {
            if s == space && !info.archived {
                if let Ok(mut q) = p.clone().with_intent(s, name) {
                    if q.reload_policy().is_ok() {
                        return q.policy.budget;
                    }
                }
            }
        }
    }
    p.policy.budget.clone()
}

fn is_space_work(role: &str) -> bool {
    matches!(
        role,
        "knowledge-writer" | "knowledge_writer" | "rule-proposer" | "rule_proposer"
    )
}

/// Read the cost of every piece of work reported, and of every session, and record what is new. It
/// never fails a command: a cost that cannot be read stays unknown.
pub fn take(p: &Project) {
    let _ = take_pieces(p, None);
    take_sessions(p);
}

/// The same reading at the close of a checkpoint: afterwards no new transcript is searched for the work
/// reported so far (the bound of the search, T-15).
/// Only the pieces of the units of the closing checkpoint (`units`) are settled.
pub fn take_at_close(p: &Project, units: &[String]) {
    let _ = take_pieces(p, Some(units));
    take_sessions(p);
}

/// Read every session of the state folder (the reading a report, `bf status` and a start make before a
/// cap is checked, D-58).
pub fn take_for_sessions(p: &Project) {
    take_sessions(p);
}

/// The longest a reported piece of work is searched for new transcripts when no checkpoint closes.
const SEARCH_SECONDS: u64 = 24 * 3600;

/// Whether new transcript files are still searched for a piece of work. The bound of the search (T-15)
/// covers only the walk of the folder and the look at each new file: a piece is searched from its
/// first reading after its report until the close of its own checkpoint, or at most `SEARCH_SECONDS`.
/// The files a piece already has are read at every take whatever this says.
fn searching(x: &Piece, now: u64) -> bool {
    x.reported.is_some()
        && !x.settled
        && (x.walk_from == 0 || now < x.walk_from.saturating_add(SEARCH_SECONDS))
}

/// What a piece remembers once its event is written.
struct Commit {
    token: String,
    tokens: u64,
    rec_value: Option<f64>,
}

/// The transcripts a piece of work may lie in: the folder of each session whose own transcript the
/// message hook noted (its subagents' transcripts), not the whole tree of the harness.
fn piece_candidates(p: &Project, since: u64) -> Vec<(PathBuf, u64)> {
    let mut v = Vec::new();
    for t in files::noted_transcripts(p) {
        walk(&PathBuf::from(&t).with_extension(""), 0, &mut v);
    }
    v.sort();
    v.dedup();
    v.into_iter()
        .map(|c| {
            let t = mtime(&c);
            (c, t)
        })
        .filter(|(_, t)| t + 120 >= since)
        .collect()
}

/// Write the events of a take, one write for each log they belong to; an event of an intent that
/// cannot be written there goes to the workspace log. Says for each event whether it was written.
fn append_batch(p: &Project, items: &[(Scope, Value, Option<Commit>)]) -> Vec<bool> {
    let mut ok = vec![false; items.len()];
    let mut scopes: Vec<&Scope> = Vec::new();
    for (s, _, _) in items {
        if !scopes.contains(&s) {
            scopes.push(s);
        }
    }
    for scope in scopes {
        let idx: Vec<usize> = (0..items.len()).filter(|i| &items[*i].0 == scope).collect();
        let evs = || {
            idx.iter()
                .map(|i| Event::new("cost.recorded", items[*i].1.clone()))
                .collect::<Vec<_>>()
        };
        let done = match events::append_many_to(p, scope, evs()) {
            Ok(_) => true,
            Err(_) if matches!(scope, Scope::Intent { .. }) => {
                events::append_many_to(p, &Scope::Workspace, evs()).is_ok()
            }
            Err(_) => false,
        };
        for i in idx {
            ok[i] = done;
        }
    }
    ok
}

fn take_pieces(p: &Project, close: Option<&[String]>) -> R<()> {
    if !p.layout.has_intent() {
        return Ok(());
    }
    let now = crate::util::now_secs();
    // Nothing is touched while no reported work is waiting to be searched or read.
    if !load_journal_at(&journal_path(p))
        .pieces
        .values()
        .any(|x| x.reported.is_some() && (searching(x, now) || !x.files.is_empty()))
    {
        return Ok(());
    }
    let _l = crate::lock::state_leaf(
        p,
        "cost.lock",
        &crate::strings::t("cli.cost.lock.read", &[]),
    )?;
    let mut j = load_journal_at(&journal_path(p));
    for x in j.pieces.values_mut() {
        if x.reported.is_some() && x.walk_from == 0 {
            x.walk_from = now;
        }
    }
    let root = p.transcript_root();
    let usable = !root.is_empty();
    let tokens: Vec<String> = journal_tokens(p);
    let budget = p.policy.budget.clone();
    // The candidates are listed once for the call: only the folders of the sessions the engine noted
    // are looked into, and only the files touched since the earliest issue of a piece still searched
    // are kept.
    let earliest = j
        .pieces
        .values()
        .filter(|x| searching(x, now))
        .map(|x| x.issued)
        .min();
    let cands: Vec<(PathBuf, u64)> = match (usable, earliest) {
        (true, Some(m)) => piece_candidates(p, m),
        _ => Vec::new(),
    };
    // The events of the whole take, written together after the loop.
    let mut batch: Vec<(Scope, Value, Option<Commit>)> = Vec::new();
    // The real path of each candidate, found at most once, and only a path under the root is ever opened.
    let mut canon_of: Vec<Option<Option<PathBuf>>> = vec![None; cands.len()];
    let Journal { pieces, classes } = &mut j;
    for (tok, piece) in pieces.iter_mut() {
        if !usable {
            continue;
        }
        // The walk and `classify` are bounded; the reading of the files already found is not.
        let walk = searching(piece, now);
        for (i, (c, t)) in cands.iter().enumerate() {
            if !walk || t + 120 < piece.issued {
                continue;
            }
            let Some(canon) = canon_of[i]
                .get_or_insert_with(|| under_root(&root, c))
                .clone()
            else {
                continue;
            };
            let key = canon.to_string_lossy().to_string();
            if piece.files.contains_key(&key) {
                continue;
            }
            let class = match classes.get(&key) {
                Some(x) => x.clone(),
                None => match classify(&canon, &tokens) {
                    Some(m) => {
                        classes.insert(key.clone(), m.clone());
                        m
                    }
                    None => continue,
                },
            };
            if class == *tok {
                piece.files.entry(key).or_default();
            }
        }
        let mut lowers = Vec::new();
        let mut total = Usage::default();
        for (path, st) in piece.files.iter_mut() {
            match read_from(Path::new(path), st.offset) {
                Pass::Read { usage, end } => {
                    st.usage.add(&usage);
                    st.offset = end;
                }
                Pass::Lower { len } => {
                    if st.lower_len != len {
                        st.lower_len = len;
                        lowers.push((len, st.offset));
                    }
                }
                Pass::Unreadable => {}
            }
            total.add(&st.usage);
        }
        let space_work = is_space_work(&piece.role);
        let scope = if space_work {
            Scope::Workspace
        } else {
            Scope::Intent {
                space: p.space().to_string(),
                intent: p.intent().to_string(),
            }
        };
        let base = |lower: bool| {
            json!({"what": "work", "piece": format!("{}#{}", piece.key, &tok[..tok.len().min(8)]),
                "unit": piece.unit, "role": piece.role, "space": p.space(),
                "cost_unit": budget.unit, "lower": lower})
        };
        for (len, kept) in lowers {
            let mut d = base(true);
            d["reading"] = json!(len);
            d["kept"] = json!(kept);
            batch.push((scope.clone(), d, None));
        }
        let total_tokens = total.total();
        if total_tokens == 0 || total_tokens <= piece.rec_tokens {
            continue;
        }
        let value = value_of(&total, &budget);
        let mut d = base(false);
        d["tokens"] = total.to_json();
        let mut rec_value = None;
        match value {
            Some(v) => {
                let prev = piece.rec_value.unwrap_or(0.0);
                let delta = (v - prev).max(0.0);
                d["value"] = json!(v);
                d["delta"] = json!(delta);
                d["unknown"] = json!(false);
                let (mut hand, mut was) = (0.0, false);
                if !piece.applied {
                    match &piece.reported {
                        Some(Hand::Given(c)) => hand = *c,
                        Some(Hand::Unknown) => was = true,
                        _ => {}
                    }
                }
                d["hand"] = json!(hand);
                d["was_unknown"] = json!(was);
                rec_value = Some(v.max(prev));
            }
            None => {
                d["value"] = Value::Null;
                d["delta"] = json!(0.0);
                d["unknown"] = json!(true);
                d["hand"] = json!(0.0);
                d["was_unknown"] = json!(false);
            }
        }
        // What the piece remembers changes only once its event is written.
        batch.push((
            scope,
            d,
            Some(Commit {
                token: tok.clone(),
                tokens: total_tokens,
                rec_value,
            }),
        ));
    }
    let written = append_batch(p, &batch);
    for ((_, _, commit), ok) in batch.iter().zip(written) {
        let (Some(c), true) = (commit, ok) else {
            continue;
        };
        if let Some(piece) = j.pieces.get_mut(&c.token) {
            piece.rec_tokens = c.tokens;
            if let Some(v) = c.rec_value {
                piece.applied = true;
                piece.rec_value = Some(v);
            }
        }
    }
    if let Some(units) = close {
        // Only the pieces of this checkpoint's own units are settled.
        for piece in j
            .pieces
            .values_mut()
            .filter(|x| x.reported.is_some() && units.contains(&x.unit))
        {
            piece.settled = true;
        }
    }
    save_journal(p, &j)
}

// ---- the session's own work -------------------------------------------------------------------------

fn place_of(p: &Project, f: &SessionFile) -> (Scope, String, &'static str) {
    match f.place() {
        Some(pl) => match pl.intent {
            Some(i) => (
                Scope::Intent {
                    space: pl.space.clone(),
                    intent: i,
                },
                pl.space,
                "intent",
            ),
            None => (Scope::Workspace, pl.space, "space"),
        },
        None => {
            let _ = p;
            (Scope::Workspace, DEFAULT_SPACE.to_string(), "none")
        }
    }
}

/// The key in a session's transcript notes that says where its unknown cost was counted.
const UNKNOWN_AT: &str = "unknown_at";

/// The key in a session's transcript notes that holds what its transcripts looked like when they were
/// last read to the end with nothing left to settle.
const SEEN: &str = "seen";

/// What the session's transcripts look like now: the length of the noted transcript and of every
/// transcript in its folder. Equal to the stamp kept at the last clean reading, nothing was added.
fn stamp_of(found: &[PathBuf]) -> String {
    let mut text = String::new();
    for f in found {
        let len = fs::metadata(f)
            .map(|m| m.len().to_string())
            .unwrap_or_default();
        text.push_str(&format!("{}\t{len}\n", f.to_string_lossy()));
    }
    crate::util::sha256_hex(text.as_bytes())
}

/// The noted transcript of a session and the transcripts in its folder.
fn session_found(own: &Path) -> Vec<PathBuf> {
    let mut found = vec![own.to_path_buf()];
    walk(&own.with_extension(""), 0, &mut found);
    found.dedup();
    found
}

/// Whether a session's transcripts are as they were at its last clean reading: nothing to read, so
/// no lock is taken and no file opened for it.
fn session_unchanged(p: &Project, id: &str) -> bool {
    let Ok(Some(f)) = files::read(p, id) else {
        return false;
    };
    let Some(seen) = f.transcripts.get(SEEN).and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(tr) = files::pending_transcript(p, id) else {
        return false;
    };
    stamp_of(&session_found(Path::new(&tr))) == seen
}

/// Read the transcripts of one session from where each stopped, and record what is new for the place
/// the session's file names now: the intent, the space, or the default space for a session tied to
/// nothing. A transcript never recorded, or one that cannot be read, is one piece of unknown cost.
pub fn read_session(p: &Project, id: &str, f: &mut SessionFile) -> R<()> {
    let (scope, space, word) = place_of(p, f);
    // Loaded when a line is first written or priced: a session with nothing new never loads it.
    let budget_cell = std::cell::OnceCell::new();
    let budget = || budget_cell.get_or_init(|| budget_of(p, &space));
    let root = p.transcript_root();
    let base = |lower: bool| {
        let mut d = json!({"what": "session", "session": id, "role": "conductor", "unit": "",
            "space": space, "place": word, "cost_unit": budget().unit, "lower": lower});
        if let Scope::Intent { intent, .. } = &scope {
            d["intent"] = json!(intent);
        }
        d
    };
    let unknown_once = |f: &mut SessionFile| {
        if !f.unknown_counted {
            f.unknown_counted = true;
            // Where it was counted, so a later known reading settles it in the same log.
            f.transcripts.insert(
                UNKNOWN_AT.into(),
                json!({"space": space, "intent": match &scope {
                    Scope::Intent { intent, .. } => Value::String(intent.clone()),
                    _ => Value::Null,
                }}),
            );
            let mut d = base(false);
            if let Some(o) = d.as_object_mut() {
                o.insert("unknown".into(), json!(true));
                o.insert("counts_unknown".into(), json!(true));
                o.insert("delta".into(), json!(0.0));
                o.insert("value".into(), Value::Null);
            }
            let _ = append(p, &scope, d);
        }
    };
    // The message hook noted where the session's own transcript lies (C-9, D-58).
    let Some(tr) = files::pending_transcript(p, id) else {
        unknown_once(f);
        return Ok(());
    };
    let own = PathBuf::from(&tr);
    let found = session_found(&own);
    // Taken before the reading, so a file that grows meanwhile is read once more, never missed.
    let stamp = stamp_of(&found);
    if f.transcripts.get(SEEN).and_then(|v| v.as_str()) == Some(stamp.as_str()) {
        return Ok(());
    }
    let mut clean = true;
    // The tokens of every intent are listed only when a transcript besides the session's own is met.
    let mut tokens: Option<Vec<String>> = None;
    let mut delta = Usage::default();
    let mut own_ok = false;
    for path in &found {
        let Some(canon) = under_root(&root, path) else {
            // A transcript that exists and cannot be placed under the root is looked at again.
            if *path == own || path.exists() {
                clean = false;
            }
            continue;
        };
        let key = canon.to_string_lossy().to_string();
        let mut st = f
            .transcripts
            .get(&key)
            .cloned()
            .unwrap_or_else(|| json!({"offset": 0}));
        if *path != own {
            let class = match st["class"].as_str() {
                Some(c) => c.to_string(),
                None => match classify(&canon, tokens.get_or_insert_with(|| all_tokens(p))) {
                    Some(m) => {
                        st["class"] = json!(m);
                        m
                    }
                    None => {
                        // Not classified yet (no message in it, or it could not be read): looked at again.
                        clean = false;
                        continue;
                    }
                },
            };
            if !class.is_empty() {
                f.transcripts.insert(key, st);
                continue;
            }
        }
        let from = st["offset"].as_u64().unwrap_or(0);
        match read_from(&canon, from) {
            Pass::Read { usage, end } => {
                delta.add(&usage);
                st["offset"] = json!(end);
                if *path == own {
                    own_ok = true;
                }
            }
            Pass::Lower { len } => {
                if *path == own {
                    own_ok = true;
                }
                if st["lower_len"].as_u64() != Some(len) {
                    st["lower_len"] = json!(len);
                    let mut d = base(true);
                    d["reading"] = json!(len);
                    d["kept"] = json!(from);
                    let _ = append(p, &scope, d);
                }
            }
            Pass::Unreadable => clean = false,
        }
        f.transcripts.insert(key, st);
    }
    if !own_ok {
        unknown_once(f);
    } else if f.unknown_counted && (delta.is_empty() || value_of(&delta, budget()).is_some()) {
        // The transcript became readable: the unknown it was counted for ends, in the log that counted it.
        if let Some(at) = f.transcripts.remove(UNKNOWN_AT) {
            let sp = at["space"].as_str().unwrap_or(&space).to_string();
            let scope_at = match at["intent"].as_str() {
                Some(i) => Scope::Intent {
                    space: sp.clone(),
                    intent: i.to_string(),
                },
                None => Scope::Workspace,
            };
            let mut d = base(false);
            d["space"] = json!(sp);
            if let Some(i) = at["intent"].as_str() {
                d["intent"] = json!(i);
            }
            d["unknown"] = json!(false);
            d["was_unknown"] = json!(true);
            d["delta"] = json!(0.0);
            d["value"] = Value::Null;
            if append(p, &scope_at, d).is_ok() {
                f.unknown_counted = false;
            } else {
                f.transcripts.insert(UNKNOWN_AT.into(), at);
            }
        }
    }
    if !delta.is_empty() {
        let mut d = base(false);
        d["tokens"] = delta.to_json();
        match value_of(&delta, budget()) {
            Some(v) => {
                d["value"] = json!(v);
                d["delta"] = json!(v);
                d["unknown"] = json!(false);
            }
            None => {
                d["value"] = Value::Null;
                d["delta"] = json!(0.0);
                d["unknown"] = json!(true);
                if !f.unknown_counted {
                    f.unknown_counted = true;
                    d["counts_unknown"] = json!(true);
                }
            }
        }
        append(p, &scope, d)?;
    }
    if clean && own_ok && !f.unknown_counted {
        f.transcripts.insert(SEEN.into(), json!(stamp));
    } else {
        f.transcripts.remove(SEEN);
    }
    Ok(())
}

/// Read every session of the state folder from where it stopped: a session of an intent counts for
/// that intent, one of a space with no intent for the space, one tied to nothing for the default space.
fn take_sessions(p: &Project) {
    for id in files::ids(p) {
        if session_unchanged(p, &id) {
            continue;
        }
        let _ = files::update(p, &id, |f| read_session(p, &id, f));
    }
}

/// Record the transcript path the message hook was given for a session.
pub fn note_transcript(p: &Project, session: &str, payload: &Value) {
    if session.is_empty() {
        return;
    }
    if let Some(tp) = payload.get("transcript_path").and_then(|v| v.as_str()) {
        if !tp.is_empty() {
            let _ = files::note_transcript(p, session, tp);
        }
    }
}

// ---- sums ---------------------------------------------------------------------------------------------

/// The spend and the pieces of unknown cost that the workspace log holds for a space: the work of the
/// space itself, sessions outside any intent and sessions tied to nothing (the default space's).
pub fn workspace_totals(p: &Project, space: &str) -> (f64, u64) {
    let Ok(log) = events::load_workspace_log(p) else {
        return (0.0, 0);
    };
    let (mut spend, mut unknown) = (0.0, 0i64);
    for e in &log.events {
        if e["kind"] != "cost.recorded" || e["space"] != space {
            continue;
        }
        spend += e["delta"].as_f64().unwrap_or(0.0) - e["hand"].as_f64().unwrap_or(0.0);
        if e["counts_unknown"] == true {
            unknown += 1;
        }
        if e["was_unknown"] == true {
            unknown -= 1;
        }
    }
    (spend, unknown.max(0) as u64)
}

fn fmt_amount(v: f64, unit: &str) -> String {
    if unit.eq_ignore_ascii_case("tokens") {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

#[derive(Default)]
struct Row {
    cost: f64,
    unknown: i64,
    lower: Vec<(u64, u64)>,
}

/// `bf cost status`: the data and the text of S-16.
pub fn status(p: &Project) -> R<Value> {
    take(p);
    let st = events::replay(p)?;
    let b = &p.policy.budget;
    let unit = b.unit.clone();
    let space = p.space().to_string();
    // The intent: a row for each unit and for each role.
    let mut units: BTreeMap<String, Row> = BTreeMap::new();
    let mut roles: BTreeMap<String, Row> = BTreeMap::new();
    if p.layout.has_intent() {
        if let Ok(log) = events::load_log(p) {
            for e in &log.events {
                let kind = e["kind"].as_str().unwrap_or("");
                let u = e["unit"].as_str().unwrap_or("").to_string();
                let r = e["role"].as_str().unwrap_or("").to_string();
                let mut apply = |c: f64, unk: i64, lower: Option<(u64, u64)>| {
                    for row in [
                        units.entry(u.clone()).or_default(),
                        roles.entry(r.clone()).or_default(),
                    ] {
                        row.cost += c;
                        row.unknown += unk;
                        if let Some(l) = lower {
                            row.lower.push(l);
                        }
                    }
                };
                match kind {
                    "unit.report" | "unit.role-report" => match e["cost"].as_f64() {
                        Some(c) => apply(c, 0, None),
                        None => apply(0.0, 1, None),
                    },
                    "cost.recorded" => {
                        if e["lower"] == true {
                            apply(
                                0.0,
                                0,
                                Some((
                                    e["reading"].as_u64().unwrap_or(0),
                                    e["kept"].as_u64().unwrap_or(0),
                                )),
                            );
                        } else {
                            let unk = i64::from(e["counts_unknown"] == true)
                                - i64::from(e["was_unknown"] == true);
                            apply(
                                e["delta"].as_f64().unwrap_or(0.0)
                                    - e["hand"].as_f64().unwrap_or(0.0),
                                unk,
                                None,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    units.remove("");
    roles.remove("");
    // The space: the intents, the work of the space and the sessions outside any intent.
    let mut intents: Vec<(String, f64)> = Vec::new();
    let mut spend = 0.0;
    let mut unknown = 0u64;
    if let Ok(reg) = crate::intents::Registry::load(p) {
        for (s, name) in reg.intents.keys() {
            if *s != space {
                continue;
            }
            let (c, un) = if name == p.intent() {
                (st.cost, st.unknown_costs)
            } else {
                crate::summary::totals(p, s, name).unwrap_or((0.0, 0))
            };
            spend += c;
            unknown += un;
            intents.push((name.clone(), c));
        }
    } else {
        spend = st.cost;
        unknown = st.unknown_costs;
    }
    let (wc, wu) = workspace_totals(p, &space);
    spend += wc;
    unknown += wu;
    let mut sess = (0.0f64, 0i64);
    let mut work: BTreeMap<String, f64> = BTreeMap::new();
    if let Ok(log) = events::load_workspace_log(p) {
        for e in &log.events {
            if e["kind"] != "cost.recorded" || e["space"] != space {
                continue;
            }
            if e["what"] == "session" {
                sess.0 += e["delta"].as_f64().unwrap_or(0.0);
                sess.1 +=
                    i64::from(e["counts_unknown"] == true) - i64::from(e["was_unknown"] == true);
            } else {
                *work
                    .entry(e["role"].as_str().unwrap_or("").to_string())
                    .or_default() += e["delta"].as_f64().unwrap_or(0.0);
            }
        }
    }
    let cap = b.cap;
    let stop = crate::waits::cap_rule(cap, b.unknown_limit as u64, &unit, spend, unknown);
    let lowers: usize = roles.values().map(|r| r.lower.len()).sum();
    let unit_rows: Vec<Value> = units
        .iter()
        .map(|(k, r)| json!({"unit": k, "cost": r.cost, "unknown": r.unknown.max(0),
            "lower": r.lower.iter().map(|(a, k)| json!({"reading": a, "kept": k})).collect::<Vec<_>>()}))
        .collect();
    let role_rows: Vec<Value> = roles
        .iter()
        .map(|(k, r)| json!({"role": k, "cost": r.cost, "unknown": r.unknown.max(0)}))
        .collect();
    let intent_unknown: i64 = roles.values().map(|r| r.unknown.max(0)).sum();
    let rounds: BTreeMap<&String, u32> = st.units.iter().map(|(k, v)| (k, v.rounds)).collect();
    Ok(json!({
        "space": space, "intent": p.intent(),
        "spent": spend, "cap": cap, "unit": unit,
        "left": if cap > 0.0 { json!(cap - spend) } else { Value::Null },
        "intent_spent": st.cost,
        "unknown": unknown, "unknown_limit": b.unknown_limit,
        "intents": intents.iter().map(|(n, c)| json!({"intent": n, "spent": c})).collect::<Vec<_>>(),
        "work_of_space": work.iter().map(|(r, c)| json!({"role": r, "spent": c})).collect::<Vec<_>>(),
        "no_intent_sessions": {"spent": sess.0, "unknown": sess.1.max(0)},
        "units": unit_rows, "roles": role_rows, "intent_unknown": intent_unknown,
        "lower_readings": lowers,
        "run_summary": run_summary_line(st.cost, &unit, st.unknown_costs),
        "stopped": stop.as_ref().map(|s| s.variant),
        "tiers": {"builder": p.policy.tiers.builder, "reviewer": p.policy.tiers.reviewer, "verifier": p.policy.tiers.verifier},
        "per_unit": st.units.iter().map(|(k, v)| json!({"unit": k, "cost": v.cost, "rounds": rounds.get(k).copied().unwrap_or(0)})).collect::<Vec<_>>(),
    }))
}

/// The text of `bf cost status` (S-16, every label a key under `cli.cost.`).
pub fn status_text(v: &Value) -> String {
    use crate::strings::{group, groups, t};
    let unit = v["unit"].as_str().unwrap_or("");
    let amt = |x: &Value| fmt_amount(x.as_f64().unwrap_or(0.0), unit);
    let unknown_word = t("cli.cost.unknown", &[]);
    let cell = |c: &Value, unk: u64| -> String {
        let known = c.as_f64().unwrap_or(0.0);
        match (known > 0.0, unk > 0) {
            (_, false) => format!("{} {unit}", fmt_amount(known, unit)),
            (false, true) => unknown_word.clone(),
            (true, true) => t(
                "cli.cost.partial",
                &[
                    ("cost", &format!("{} {unit}", fmt_amount(known, unit))),
                    ("unknown", &unknown_word),
                ],
            ),
        }
    };
    let cap = v["cap"].as_f64().unwrap_or(0.0);
    let mut rows: Vec<Vec<String>> = vec![
        vec![
            t("cli.cost.label.cap", &[]),
            if cap > 0.0 {
                format!("{} {unit}", fmt_amount(cap, unit))
            } else {
                t("cli.cost.no_cap", &[])
            },
        ],
        vec![
            t("cli.cost.label.spend", &[]),
            format!("{} {unit}", amt(&v["spent"])),
        ],
    ];
    for i in v["intents"].as_array().into_iter().flatten() {
        rows.push(vec![
            i["intent"].as_str().unwrap_or("").to_string(),
            format!("{} {unit}", amt(&i["spent"])),
        ]);
    }
    for w in v["work_of_space"].as_array().into_iter().flatten() {
        rows.push(vec![
            w["role"].as_str().unwrap_or("").to_string(),
            format!("{} {unit}", amt(&w["spent"])),
        ]);
    }
    let ns = &v["no_intent_sessions"];
    let nu = ns["unknown"].as_u64().unwrap_or(0);
    if ns["spent"].as_f64().unwrap_or(0.0) > 0.0 || nu > 0 {
        let known = format!("{} {unit}", amt(&ns["spent"]));
        let val = if nu > 0 {
            t(
                "cli.cost.space.no_intent_unknown",
                &[
                    ("spend", &known),
                    ("unknown", &unknown_word),
                    ("count", &nu.to_string()),
                ],
            )
        } else {
            known
        };
        rows.push(vec![t("cli.cost.space.no_intent_sessions", &[]), val]);
    }
    let g1 = group(
        &t(
            "cli.cost.space.heading",
            &[("space", v["space"].as_str().unwrap_or(""))],
        ),
        &rows,
    );
    let mut rows2: Vec<Vec<String>> = Vec::new();
    for u in v["units"].as_array().into_iter().flatten() {
        let mut r = vec![
            u["unit"].as_str().unwrap_or("").to_string(),
            cell(&u["cost"], u["unknown"].as_u64().unwrap_or(0)),
        ];
        for l in u["lower"].as_array().into_iter().flatten() {
            r.push(t(
                "cli.cost.lower_reading",
                &[
                    ("reading", &l["reading"].to_string()),
                    ("kept", &l["kept"].to_string()),
                ],
            ));
        }
        rows2.push(r);
    }
    for r in v["roles"].as_array().into_iter().flatten() {
        rows2.push(vec![
            t(
                "cli.cost.role_label",
                &[("role", r["role"].as_str().unwrap_or(""))],
            ),
            cell(&r["cost"], r["unknown"].as_u64().unwrap_or(0)),
        ]);
    }
    let g2 = if rows2.is_empty() {
        format!(
            "{}\n{}\n",
            t(
                "cli.cost.intent.heading",
                &[("intent", v["intent"].as_str().unwrap_or(""))]
            ),
            t("cli.cost.none_recorded", &[])
        )
    } else {
        group(
            &t(
                "cli.cost.intent.heading",
                &[("intent", v["intent"].as_str().unwrap_or(""))],
            ),
            &rows2,
        )
    };
    let mut lines = vec![t(
        "cli.cost.unknown_count",
        &[("count", &v["unknown"].to_string())],
    )];
    if cap > 0.0 {
        lines.push(t(
            "cli.cost.unknown_limit",
            &[("limit", &v["unknown_limit"].to_string())],
        ));
    }
    let lows = v["lower_readings"].as_u64().unwrap_or(0);
    if lows > 0 {
        lines.push(t(
            "cli.cost.lower_reading_count",
            &[("count", &lows.to_string())],
        ));
    }
    match v["stopped"].as_str() {
        Some("") => lines.push(t(
            "cli.cost.stopped",
            &[
                ("spend", &amt(&v["spent"])),
                ("cap", &fmt_amount(cap, unit)),
                ("unit", unit),
            ],
        )),
        Some(_) => lines.push(t(
            "cli.cost.held_unknown",
            &[
                ("unknown", &v["unknown"].to_string()),
                ("limit", &v["unknown_limit"].to_string()),
            ],
        )),
        None => {}
    }
    format!("{}\n{}", groups(&[g1, g2]), lines.join("\n"))
}

/// The one line the summary at the end of a run gives for the recorded cost of the intent.
pub fn run_summary_line(spent: f64, unit: &str, unknown: u64) -> String {
    let word = crate::strings::t("cli.cost.unknown", &[]);
    crate::strings::t(
        "cli.cost.run_summary",
        &[
            ("spend", &fmt_amount(spent, unit)),
            ("unit", unit),
            ("unknown", &unknown.to_string()),
            ("word", &word),
        ],
    )
}

#[cfg(test)]
#[path = "../tests/support/cpu_time.rs"]
mod cpu_time;

#[cfg(test)]
mod tests {
    use super::*;

    fn line(model: &str, i: u64, o: u64) -> String {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"model\":\"{model}\",\"usage\":{{\"input_tokens\":{i},\"output_tokens\":{o},\"cache_creation_input_tokens\":3,\"cache_read_input_tokens\":4}}}}}}\n"
        )
    }

    #[test]
    fn a_pass_sums_tokens_by_model_and_class_and_resumes() {
        let d = std::env::temp_dir().join(format!("bf-cost-unit-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("t.jsonl");
        let text = format!("{}{}junk\n", line("m-1", 10, 20), line("m-1", 1, 2));
        fs::write(&f, &text).unwrap();
        let Pass::Read { usage, end } = read_from(&f, 0) else {
            panic!()
        };
        assert_eq!(usage.0["m-1"], [11, 22, 6, 8]);
        assert_eq!(end, text.len() as u64);
        let more = format!("{text}{}", line("m-2", 5, 5));
        fs::write(&f, &more).unwrap();
        let Pass::Read { usage, .. } = read_from(&f, end) else {
            panic!()
        };
        assert_eq!(usage.0.len(), 1);
        assert_eq!(usage.0["m-2"][0], 5);
        assert!(matches!(read_from(&f, 10_000), Pass::Lower { .. }));
        fs::remove_dir_all(&d).ok();
    }

    /// T-10: a transcript of 50 MB is read in one pass, with no line kept.
    #[test]
    fn timing_cost_reading() {
        let d = std::env::temp_dir().join(format!("bf-cost-timing-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("big.jsonl");
        let filler = format!(
            "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"{}\"}}}}\n",
            "x".repeat(900)
        );
        let one = line("m-1", 1, 1);
        let mut text = String::new();
        let mut n = 0u64;
        while text.len() < 50 * 1024 * 1024 {
            text.push_str(&filler);
            text.push_str(&one);
            n += 1;
        }
        fs::write(&f, &text).unwrap();
        let t = super::cpu_time::thread_cpu();
        let Pass::Read { usage, end } = read_from(&f, 0) else {
            panic!()
        };
        let took = super::cpu_time::thread_cpu().saturating_sub(t);
        assert_eq!(end, text.len() as u64);
        assert_eq!(usage.0["m-1"], [n, n, 3 * n, 4 * n]);
        super::cpu_time::budget("cost reading of 50 MB", super::cpu_time::ms(took), 10_000.0);
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_bad_model_name_is_kept_apart_and_has_no_price() {
        let mut u = Usage::default();
        take_line(line("bad name<>", 1, 1).as_bytes(), &mut u);
        assert!(u.0.contains_key(BAD_MODEL));
        let b = crate::policy::Budget::default();
        assert_eq!(value_of(&u, &b), None);
    }

    #[test]
    fn tokens_unit_needs_no_price_and_money_needs_every_price() {
        let mut u = Usage::default();
        take_line(line("m-1", 1_000_000, 0).as_bytes(), &mut u);
        let mut b = crate::policy::Budget::default();
        assert_eq!(value_of(&u, &b), None);
        b.prices.insert(
            "m-1".into(),
            [("input", 3.0), ("cache_write", 0.0), ("cache_read", 0.0)]
                .iter()
                .map(|(k, v)| (k.to_string(), *v))
                .collect(),
        );
        assert!((value_of(&u, &b).unwrap() - 3.0).abs() < 1e-9);
        b.unit = "tokens".into();
        assert_eq!(value_of(&u, &b), Some(1_000_007.0));
    }
}
