//! The command's context (C-49, D-227): what a command loads of the log, the records, the receipts and
//! the other intents, loaded once and handed down as a parameter.
//!
//! `Cx` holds the project and one cell for each of: the workspace state, the folded state of the intent's
//! log, the plan, the records by file, the receipts by file, the file facts, the content-hash memo and
//! each other intent's summary. A cell is filled the first time a function asks for it, once: from the
//! sealed parts of the state cache when they hold and the log extends their head (the tail folded in,
//! the changed files read alone, the plan rebuilt from the cached records), otherwise from the files by
//! one cold path. Every later ask answers from the cell. The cache is never the truth: a part that does
//! not hold is thrown away and the cell is filled from the files, with the same answer.
//!
//! `renew` brings every filled cell forward from the two heads and the two counters, and an append made
//! through the context folds its own events in. `cold` is the form for the steps that sign a decision: it
//! empties every cell, takes the whole check of the logs and reads every file, and hands out a `ColdCx`
//! that only it (and `Cx::cold_from_files`) can make.

/// A test build's hook between a summary's read and the stamps taken after it.
#[cfg(feature = "test_seam")]
pub mod seam {
    use std::cell::RefCell;

    type Hook = Box<dyn Fn()>;
    thread_local! {
        static AFTER_SUMMARY_READ: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// Set the hook (or none) that runs on this thread right after `Cx::summary` read a summary.
    pub fn set_after_summary_read(f: Option<Hook>) {
        AFTER_SUMMARY_READ.with(|h| *h.borrow_mut() = f);
    }

    pub(super) fn after_summary_read() {
        AFTER_SUMMARY_READ.with(|h| {
            if let Some(f) = h.borrow().as_ref() {
                f();
            }
        });
    }
}

use super::key::{self, Facts, Origin};
use super::parts::{self, Identity, Part};
use crate::events::{
    self, Appended, CachedHead, Fold, Item, Place, State, Tail, Words, WorkspaceState,
};
use crate::evidence::{self, Receipt};
use crate::inputsgen;
use crate::intents::Registry;
use crate::plan::{self, NewMarks, Plan};
use crate::refusal::{from_key, R};
use crate::schema::{self, Kind};
use crate::store::{Project, Scanned};
use crate::summary::{self, Summary};
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

/// The stat facts of the intent's record and receipt files, as the last walk saw them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFacts {
    pub records: Facts,
    pub receipts: Facts,
    /// The intent's other files (outside the records, receipts, evidence and log), as the walk of the
    /// workspace file facts saw them (R-111: one walk per context).
    #[serde(default)]
    pub workspace: Facts,
}

/// The folders of the intent's folder the walk of the workspace file facts leaves out: the records, the
/// receipts, the evidence and the log have cells of their own, and the other spaces' and intents' folders
/// are not this intent's files.
const WORKSPACE_SKIP: &[&str] = &[
    "records", "receipts", "evidence", "log", "spaces", "intents",
];

/// What the part `log.json` keeps beside the folded state: the policy words the state was read with
/// and what a tail of events extends besides the fold.
#[derive(Serialize, Deserialize)]
struct LogBody {
    /// The seal of the state part this one was written with: a log part paired with a state part another
    /// writer folded (with other words, say) is refused.
    state_tag: String,
    words: String,
    marks: NewMarks,
    used: BTreeSet<(String, u64)>,
}

/// One record file as read: the record, or why it could not be read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RecEntry {
    value: Option<Value>,
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct RecordsBody {
    files: BTreeMap<String, RecEntry>,
}

#[derive(Serialize, Deserialize)]
struct ReceiptsBody {
    files: BTreeMap<String, Value>,
}

/// What a content hash of a working copy was taken at: a digest of the stat of every file it counts. A
/// hash is reused only while the digest holds and no file is as new as the margin of the same-tick rule.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct MemoEntry {
    stamp: String,
    hash: String,
}

/// The part `files.json`: the facts of the three walks, the hashes of the workspace files, the memo of
/// content hashes, and the seals of the records part and the receipts part these facts describe. A set of
/// the three parts in which the seals differ is not one writer's set and is refused.
#[derive(Serialize, Deserialize)]
struct FilesBody {
    records_tag: String,
    receipts_tag: String,
    facts: FileFacts,
    #[serde(default)]
    workspace: BTreeMap<String, String>,
    #[serde(default)]
    memo: BTreeMap<String, MemoEntry>,
}

struct WsCell {
    st: WorkspaceState,
    /// The count and last hash of the workspace log's head file when the state was taken.
    head: (u64, String),
    /// Where the state stands in the workspace log, when the log is sound: what the short section appends
    /// from.
    at: Option<CachedHead>,
}

struct StCell {
    fold: Fold,
    marks: NewMarks,
    used: BTreeSet<(String, u64)>,
    /// Where the fold stands in the log; none when the log does not check (nothing extends it).
    head: Option<CachedHead>,
}

struct Files {
    records: BTreeMap<String, RecEntry>,
    receipts: BTreeMap<String, Value>,
    facts: FileFacts,
    /// The record generation and the receipt generation read before the walk that filled these.
    gens: (u64, u64),
    /// The seals of the records part and the receipts part this was read from or written as.
    tags: (String, String),
    /// The content hash of each workspace file, by path in the intent's folder.
    ws_hashes: BTreeMap<String, String>,
    /// Whether the workspace file facts were walked by this context.
    ws_walked: bool,
    /// The memo of content hashes of working copies, as `files.json` keeps it.
    memo: BTreeMap<String, MemoEntry>,
}

impl Files {
    fn empty(gens: (u64, u64)) -> Files {
        Files {
            records: BTreeMap::new(),
            receipts: BTreeMap::new(),
            facts: FileFacts::default(),
            gens,
            tags: (String::new(), String::new()),
            ws_hashes: BTreeMap::new(),
            ws_walked: false,
            memo: BTreeMap::new(),
        }
    }
}

/// The command's context. See the module's words.
pub struct Cx {
    p: Project,
    /// Whether parts are read and written. A context made by `Cx::cold_from_files` has none.
    cache: bool,
    ws: Option<WsCell>,
    st: Option<StCell>,
    /// The fold's state with `human_elsewhere` derived.
    base: Option<State>,
    /// The state of `replay`: the base with the marks that need the plan.
    derived: Option<State>,
    plan: Option<Plan>,
    files: Option<Files>,
    built: Option<Vec<Receipt>>,
    registry: Option<Registry>,
    hashes: HashMap<(PathBuf, bool), String>,
    summaries: RefCell<HashMap<(String, String), HeldSummary>>,
    /// The workspace files this context read in full, one by one.
    ws_reads: u64,
}

/// Another intent's summary a context read, and what shows a later write of it. The stat key of its file is
/// taken before the read and again after it (F-881): a write by another process between the two leaves the
/// content newer than the key, so such a summary is `settled: false` and the next renewal reads it again;
/// the read's own write (a summary built and stored) is settled, its key taken after the store. A summary
/// with no file (the flat first intent keeps none) is shown by the head of that intent's log and its
/// `inputs.gen` (F-880, R-112 acceptance 8): a renewal keeps a held summary while all three are as they
/// were.
struct HeldSummary {
    summary: Summary,
    stamp: Option<(u64, i64, i64, u64)>,
    gen: u64,
    settled: bool,
}

fn words_of(p: &Project) -> Words {
    Words {
        approve: p.policy.human.approval_words.clone(),
        refuse: p.policy.human.refusal_words.clone(),
    }
}

/// The hash of the words the state was read with: a changed policy throws the part away.
fn words_hash(p: &Project) -> String {
    let h = &p.policy.human;
    util::sha256_hex(
        serde_json::to_string(&(&h.approval_words, &h.refusal_words))
            .unwrap_or_default()
            .as_bytes(),
    )
}

fn head_pair(p: &Project, place: Place) -> (u64, String) {
    events::read_head_at(p, place)
        .map(|h| (h.count, h.last_hash))
        .unwrap_or((0, String::new()))
}

fn same_head(now: &(u64, String), h: &CachedHead) -> bool {
    if h.count == 0 {
        return now.0 == 0;
    }
    now.0 == h.count && now.1 == h.last_hash
}

/// The sequence the open part of the intent's log begins at.
fn open_first_seq(p: &Project) -> u64 {
    use std::io::{BufRead, BufReader};
    let Ok(f) = fs::File::open(p.log_path()) else {
        return 1;
    };
    let mut line = String::new();
    let _ = BufReader::new(f).read_line(&mut line);
    events::parts::first_seq_of(line.as_bytes()).unwrap_or(1)
}

fn refused(what_key: &str) -> crate::refusal::Fail {
    from_key(
        "events.tail.refused",
        &[("what", &crate::strings::t(what_key, &[]))],
    )
}

fn plain_name(name: &str) -> bool {
    !name.contains('/') && name.ends_with(".toml")
}

impl Cx {
    /// A context for the command in hand. It reads nothing until a function asks.
    pub fn new(p: &Project) -> Cx {
        Cx {
            p: p.clone(),
            cache: true,
            ws: None,
            st: None,
            base: None,
            derived: None,
            plan: None,
            files: None,
            built: None,
            registry: None,
            hashes: HashMap::new(),
            summaries: RefCell::new(HashMap::new()),
            ws_reads: 0,
        }
    }

    /// A context that reads and writes no cache part and reads nothing until a function asks: the form the
    /// thin forms of C-66's `PENDING` build for their one call, so they never act on a cache part.
    pub fn uncached(p: &Project) -> Cx {
        let mut cx = Cx::new(p);
        cx.cache = false;
        cx
    }

    /// A context with no cache, filled whole from the files, which reads and writes no part: the form the
    /// thin forms of C-66's `PENDING` use, and the one the same-output proof compares the cache against.
    pub fn cold_from_files(p: &Project) -> R<ColdCx<'static>> {
        let mut cx = Cx::new(p);
        cx.cache = false;
        cx.fill_cold()?;
        Ok(ColdCx {
            cx: CxRef::Own(Box::new(cx)),
        })
    }

    pub fn project(&self) -> &Project {
        &self.p
    }

    // ---- the workspace state ----

    fn ensure_ws(&mut self) -> R<()> {
        if self.ws.is_none() {
            // The head is read before the state: a log that grows between the two reads leaves the
            // cell behind its head, which the next renewal sees.
            let head = head_pair(&self.p, Place::Workspace);
            let (st, at) = events::workspace::replay_workspace_at(&self.p)?;
            self.ws = Some(WsCell { st, head, at });
        }
        Ok(())
    }

    /// Whether the workspace cell is filled. The guard of the intent's log lock needs it filled before
    /// that lock is taken, since the order allows no read of the workspace log under it.
    pub fn workspace_loaded(&self) -> bool {
        self.ws.is_some()
    }

    /// The workspace state of C-48: registry, turns, `message.used` marks and kept decisions.
    pub fn workspace(&mut self) -> R<&WorkspaceState> {
        self.ensure_ws()?;
        self.ws
            .as_ref()
            .map(|w| &w.st)
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// The origin of the intent's items (D-228), from the marker and the workspace state held.
    pub fn origin(&mut self) -> Origin {
        let moved = match self.ensure_ws() {
            Ok(()) => self.ws.as_ref().and_then(|w| w.st.moved_first),
            Err(_) => None,
        };
        key::origin_with(&self.p, moved)
    }

    // ---- the folded state ----

    fn ensure_state(&mut self) -> R<()> {
        if self.st.is_some() {
            return Ok(());
        }
        let origin = self.origin();
        if self.cache && origin != Origin::Moving {
            let id = Identity::of(&self.p, origin);
            if let Some((cell, grew)) = self.warm_state(&id)? {
                self.st = Some(cell);
                if grew {
                    self.write_state_parts(&id);
                }
                return Ok(());
            }
        }
        self.cold_state()
    }

    /// The state from the parts when they hold and the log extends their head: the tail checked and
    /// folded in. None when a part is missing or does not hold, or the log does not extend the head.
    fn warm_state(&self, id: &Identity) -> R<Option<(StCell, bool)>> {
        let p = &self.p;
        let (Some(lp), Some(sp)) = (
            parts::read(p, Part::Log, id),
            parts::read(p, Part::State, id),
        ) else {
            return Ok(None);
        };
        if lp.head != sp.head {
            return Ok(None);
        }
        let Ok(lb) = serde_json::from_value::<LogBody>(lp.body) else {
            return Ok(None);
        };
        // The two parts are one writer's: the log part names the seal of the state part it went with.
        if lb.state_tag != sp.tag || lb.words != words_hash(p) {
            return Ok(None);
        }
        let Ok(mut fold) = serde_json::from_value::<Fold>(sp.body) else {
            return Ok(None);
        };
        let Tail::Extends(t) = events::load_tail(p, Place::Intent, &sp.head)? else {
            return Ok(None);
        };
        let LogBody {
            mut marks,
            mut used,
            ..
        } = lb;
        let grew = !t.events.is_empty();
        if grew {
            if fold.extend(&t.events).is_err() {
                return Ok(None);
            }
            marks.extend(&t.events);
            for ev in &t.events {
                used.extend(crate::intents::used_mark(ev));
            }
        }
        Ok(Some((
            StCell {
                fold,
                marks,
                used,
                head: Some(t.head),
            },
            grew,
        )))
    }

    /// The cold path of the state: the whole check of the log, folded from its first event.
    fn cold_state(&mut self) -> R<()> {
        crate::loadstats::bump(crate::loadstats::Kind::Replays, 1);
        let log = events::load_whole(&self.p, Place::Intent)?;
        let mut fold = Fold::new(&words_of(&self.p));
        fold.st.chain_ok = log.chain_ok;
        fold.st.chain_error = log.chain_error.clone();
        fold.st.head_error = log.head_error.clone();
        fold.extend(&log.events)
            .map_err(|e| from_key("events.tail.refused", &[("what", &e)]))?;
        let marks = NewMarks::of(&log.events);
        let used = log
            .events
            .iter()
            .filter_map(crate::intents::used_mark)
            .collect();
        let sound = log.chain_ok && log.head_error.is_none();
        let head = sound.then(|| CachedHead {
            count: log.events.len() as u64,
            len: log.valid_len as u64,
            last_hash: log.last_hash.clone(),
            first_seq: open_first_seq(&self.p),
        });
        self.st = Some(StCell {
            fold,
            marks,
            used,
            head,
        });
        self.base = None;
        self.drop_derived();
        if sound && self.cache {
            let origin = self.origin();
            let id = Identity::of(&self.p, origin);
            self.write_state_parts(&id);
        }
        Ok(())
    }

    /// Write the parts of the state, after the state they carry was applied.
    fn write_state_parts(&self, id: &Identity) {
        if !self.cache {
            return;
        }
        let Some(cell) = &self.st else {
            return;
        };
        let Some(head) = &cell.head else {
            return;
        };
        let Ok(state) = serde_json::to_value(&cell.fold) else {
            return;
        };
        let Ok(mut log) = serde_json::to_value(LogBody {
            state_tag: String::new(),
            words: words_hash(&self.p),
            marks: cell.marks.clone(),
            used: cell.used.clone(),
        }) else {
            return;
        };
        let Some(tag) = parts::write_tagged(&self.p, Part::State, id, head, state) else {
            return;
        };
        log["state_tag"] = Value::String(tag);
        parts::write(&self.p, Part::Log, id, head, log);
    }

    fn drop_derived(&mut self) {
        self.derived = None;
        self.plan = None;
        self.built = None;
    }

    fn ensure_base(&mut self) -> R<()> {
        self.ensure_ws()?;
        self.ensure_state()?;
        if self.base.is_none() {
            if let (Some(cell), Some(ws)) = (&self.st, &self.ws) {
                let mut b = cell.fold.state();
                events::derive_human_with(&self.p, &mut b, &ws.st);
                self.base = Some(b);
            }
        }
        Ok(())
    }

    fn ensure_derived(&mut self) -> R<()> {
        self.ensure_base()?;
        if self.derived.is_some() {
            return Ok(());
        }
        let Some(base) = self.base.clone() else {
            return Ok(());
        };
        if events::marks_need_plan(&base) {
            // The marks read the plan, and the plan reads the state: the plan of the first read has the
            // unmarked state, as the replay's own plan load does, and the plan asked for has the marked one.
            self.ensure_files()?;
            let first = self.build_plan(&base);
            let mut marked = base;
            events::mark_unconfirming_with(&mut marked, &first);
            self.plan = Some(self.build_plan(&marked));
            self.derived = Some(marked);
        } else {
            self.derived = Some(base);
        }
        Ok(())
    }

    fn build_plan(&self, st: &State) -> Plan {
        let (recs, bad) = self.scanned_of(None);
        let marks = self.st.as_ref().map(|c| &c.marks);
        let none = NewMarks::default();
        plan::load_from(&self.p, recs, bad, Some(st), marks.unwrap_or(&none))
    }

    /// The folded state of the intent's log, as `events::replay` gives it: the fold, `human_elsewhere`
    /// from the workspace state, and the marks that need the plan.
    pub fn state(&mut self) -> R<&State> {
        self.ensure_derived()?;
        self.derived
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// The plan, as `plan::load` gives it, built from the cached records.
    pub fn plan(&mut self) -> R<&Plan> {
        self.ensure_files()?;
        self.ensure_derived()?;
        if self.plan.is_none() {
            let st = self.derived.clone().unwrap_or_default();
            self.plan = Some(self.build_plan(&st));
        }
        self.plan
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    // ---- the records, the receipts and the file facts ----

    fn ensure_files(&mut self) -> R<()> {
        if self.files.is_some() {
            return Ok(());
        }
        let origin = self.origin();
        let gens = (inputsgen::inputs(&self.p), inputsgen::receipts(&self.p));
        let mut f = None;
        let mut id = None;
        if self.cache && origin != Origin::Moving {
            let i = Identity::of(&self.p, origin);
            f = self.read_file_parts(&i);
            id = Some(i);
        }
        let warm = f.is_some();
        let mut files = f.unwrap_or_else(|| Files::empty(gens));
        files.gens = gens;
        let (rc, cc) = refresh(
            &self.p,
            &mut files,
            true,
            true,
            self.cache,
            Mode::Incremental,
        )?;
        settle_gens(&self.p, &mut files, gens, rc && self.cache);
        self.files = Some(files);
        self.built = None;
        if let Some(i) = id {
            if !warm || rc || cc {
                self.write_file_parts(&i, !warm || rc, !warm || cc);
            }
        }
        Ok(())
    }

    /// The three parts of the files, when they are one writer's set: the files part names the seals of
    /// the records part and the receipts part its facts describe, and a set that differs is thrown away
    /// whole (the next fill rebuilds it from the files).
    fn read_file_parts(&self, id: &Identity) -> Option<Files> {
        let p = &self.p;
        let facts = parts::read(p, Part::Files, id)?;
        let recs = parts::read(p, Part::Records, id)?;
        let rcpts = parts::read(p, Part::Receipts, id)?;
        let fb: FilesBody = serde_json::from_value(facts.body).ok()?;
        if fb.records_tag != recs.tag || fb.receipts_tag != rcpts.tag {
            let _ = parts::discard(p, Part::Files, id.origin);
            return None;
        }
        let recs: RecordsBody = serde_json::from_value(recs.body).ok()?;
        let rcpts: ReceiptsBody = serde_json::from_value(rcpts.body).ok()?;
        Some(Files {
            records: recs.files,
            receipts: rcpts.files,
            facts: fb.facts,
            gens: (0, 0),
            tags: (fb.records_tag, fb.receipts_tag),
            ws_hashes: fb.workspace,
            ws_walked: false,
            memo: fb.memo,
        })
    }

    /// Write the parts of the files, the records part and the receipts part when they changed and the
    /// files part always, last, naming the seals of the other two.
    fn write_file_parts(&mut self, id: &Identity, rec: bool, rcp: bool) {
        // The parts of the files are tied to no event; they carry the head the log had when they were
        // taken, or none known.
        let head = self
            .st
            .as_ref()
            .and_then(|c| c.head.clone())
            .unwrap_or(CachedHead {
                count: 0,
                len: 0,
                last_hash: String::new(),
                first_seq: 1,
            });
        let p = self.p.clone();
        let Some(f) = self.files.as_mut() else {
            return;
        };
        let unknown = f.tags.0.is_empty() || f.tags.1.is_empty();
        if rec || unknown {
            let Ok(b) = serde_json::to_value(RecordsBody {
                files: f.records.clone(),
            }) else {
                return;
            };
            let Some(t) = parts::write_tagged(&p, Part::Records, id, &head, b) else {
                return;
            };
            f.tags.0 = t;
        }
        if rcp || unknown {
            let Ok(c) = serde_json::to_value(ReceiptsBody {
                files: f.receipts.clone(),
            }) else {
                return;
            };
            let Some(t) = parts::write_tagged(&p, Part::Receipts, id, &head, c) else {
                return;
            };
            f.tags.1 = t;
        }
        let Ok(a) = serde_json::to_value(FilesBody {
            records_tag: f.tags.0.clone(),
            receipts_tag: f.tags.1.clone(),
            facts: f.facts.clone(),
            workspace: f.ws_hashes.clone(),
            memo: f.memo.clone(),
        }) else {
            return;
        };
        parts::write(&p, Part::Files, id, &head, a);
    }

    /// Write the files part alone after the workspace facts or the content-hash memo changed.
    fn save_files_part(&mut self) {
        if !self.cache {
            return;
        }
        let origin = self.origin();
        if origin == Origin::Moving {
            return;
        }
        let id = Identity::of(&self.p, origin);
        self.write_file_parts(&id, false, false);
    }

    // ---- the workspace file facts ----

    fn ensure_wfiles(&mut self) -> R<()> {
        self.ensure_files()?;
        if self.files.as_ref().is_none_or(|f| f.ws_walked) {
            return Ok(());
        }
        let dir = self.p.records_dir();
        let dir = dir.parent().map(|d| d.to_path_buf()).unwrap_or(dir);
        crate::loadstats::bump(crate::loadstats::Kind::FileFactWalks, 1);
        let mut reads = 0u64;
        let mut changed = false;
        if let Some(f) = self.files.as_mut() {
            let cached = (f.facts.workspace.at != 0).then(|| f.facts.workspace.clone());
            if cached.is_none() {
                f.ws_hashes.clear();
            }
            let w = key::stat_dir(&dir, cached.as_ref(), key::now_ns(), WORKSPACE_SKIP);
            changed = w.moved();
            for name in &w.removed {
                f.ws_hashes.remove(name);
            }
            for name in w.to_read() {
                match fs::read(dir.join(name)) {
                    Ok(b) => {
                        reads += 1;
                        f.ws_hashes.insert(name.clone(), util::sha256_hex(&b));
                    }
                    Err(_) => {
                        f.ws_hashes.remove(name);
                    }
                }
            }
            f.facts.workspace = w.facts;
            f.ws_walked = true;
        }
        self.ws_reads += reads;
        if changed {
            self.save_files_part();
        }
        Ok(())
    }

    /// The content hash of each of the intent's other files (outside the records, receipts, evidence and
    /// log), by path in the intent's folder. The walk of their facts is made once by a context and reads
    /// in full only the files found changed or added.
    pub fn workspace_files(&mut self) -> R<&BTreeMap<String, String>> {
        self.ensure_wfiles()?;
        self.files
            .as_ref()
            .map(|f| &f.ws_hashes)
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// How many workspace files this context has read in full.
    pub fn workspace_files_read(&self) -> u64 {
        self.ws_reads
    }

    fn scanned_of(&self, kind: Option<&Kind>) -> Scanned {
        let mut out: Vec<(String, u32, Value)> = Vec::new();
        let mut bad: Vec<(String, String)> = Vec::new();
        let Some(f) = &self.files else {
            return (vec![], vec![]);
        };
        for (name, e) in &f.records {
            let Some((prefix, n)) = name.strip_suffix(".toml").and_then(schema::parse_id) else {
                continue;
            };
            if kind.is_some_and(|k| k.prefix != prefix) {
                continue;
            }
            match (&e.value, &e.error) {
                (Some(v), _) => out.push((prefix.to_string(), n, v.clone())),
                (None, Some(err)) => bad.push((name.clone(), err.clone())),
                _ => {}
            }
        }
        out.sort_by(|a, b| (a.0.as_str(), a.1).cmp(&(b.0.as_str(), b.1)));
        bad.sort();
        (out.into_iter().map(|x| x.2).collect(), bad)
    }

    /// The records (optionally of one kind), sorted by kind then number, as `list_records` gives them.
    pub fn records(&mut self, kind: Option<&Kind>) -> R<Vec<Value>> {
        self.ensure_files()?;
        Ok(self.scanned_of(kind).0)
    }

    /// The records and the files that cannot be read, as `scan_records` gives them.
    pub fn scanned(&mut self, kind: Option<&Kind>) -> R<Scanned> {
        self.ensure_files()?;
        Ok(self.scanned_of(kind))
    }

    /// The receipts, as `evidence::load_receipts` gives them, built from the cached files and the state.
    pub fn receipts(&mut self) -> R<&[Receipt]> {
        self.ensure_files()?;
        // A state that cannot be had leaves no floors, as `load_receipts` does.
        let _ = self.ensure_derived();
        if self.built.is_none() {
            self.built = Some(self.build_receipts());
        }
        Ok(self.built.as_deref().unwrap_or(&[]))
    }

    fn build_receipts(&self) -> Vec<Receipt> {
        let Some(f) = &self.files else {
            return Vec::new();
        };
        let values: Vec<Value> = f.receipts.values().cloned().collect();
        evidence::receipts_from(&self.p, values, self.derived.as_ref(), |id| {
            f.records
                .get(&format!("{id}.toml"))
                .and_then(|e| e.value.clone())
        })
    }

    /// The facts of the record, receipt and workspace files as the walks saw them: the workspace's walk is
    /// made here, once, when it was not made yet.
    pub fn facts(&mut self) -> R<&FileFacts> {
        self.ensure_wfiles()?;
        self.files
            .as_ref()
            .map(|f| &f.facts)
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    // ---- the registry, the summaries, the hashes and the turns ----

    /// The spaces and intents that exist, from the workspace state held.
    pub fn registry(&mut self) -> R<&Registry> {
        self.ensure_ws()?;
        if self.registry.is_none() {
            let ws = self.ws.as_ref().map(|w| &w.st);
            if let Some(ws) = ws {
                self.registry = Some(Registry::from_state(&self.p, ws)?);
            }
        }
        self.registry
            .as_ref()
            .ok_or_else(|| refused("events.tail.unsound"))
    }

    /// The sealed summary of another intent, read at most once by this context.
    pub fn summary(&self, space: &str, name: &str) -> R<Summary> {
        let key = (space.to_string(), name.to_string());
        if let Some(h) = self.summaries.borrow().get(&key) {
            return Ok(h.summary.clone());
        }
        // The key is taken before the read and again after it. When the two differ and the read did not
        // write the file itself, another process wrote it in between and the content may be newer than the
        // key: the held summary is not settled and the next renewal reads it again. A read that stored its
        // own summary changed the key itself; the key after it is the one to keep.
        // The other intent's `inputs.gen` is taken with that first stamp, before the read, as the file
        // stamp is: a record written after it is a change the held summary may not show, and the next
        // renewal sees the counter move and reads the summary again.
        let before = summary::file_stamp(&self.p, space, name);
        let gen = summary::inputs_gen_of(&self.p, space, name).unwrap_or(0);
        let (s, stored) = summary::read_stored(&self.p, space, name)?;
        #[cfg(feature = "test_seam")]
        seam::after_summary_read();
        let after = summary::file_stamp(&self.p, space, name);
        self.summaries.borrow_mut().insert(
            key,
            HeldSummary {
                summary: s.clone(),
                stamp: after,
                gen,
                settled: stored || before == after,
            },
        );
        Ok(s)
    }

    /// The content hash of a working copy, taken once by a context: from the memo of `files.json` when the
    /// stat digest of the files it counts is the one the hash was taken at (and none of them is as new as
    /// the margin of the same-tick rule), else taken anew and kept in the memo.
    pub fn content_hash(&mut self, dir: &std::path::Path, exclude_factory: bool) -> R<String> {
        let key = (dir.to_path_buf(), exclude_factory);
        if let Some(h) = self.hashes.get(&key) {
            return Ok(h.clone());
        }
        let stamp = work_stamp(dir);
        let mkey = format!("{}|{}", dir.display(), exclude_factory);
        if stamp.is_some() {
            self.ensure_files()?;
        }
        if let (Some(st), Some(f)) = (&stamp, &self.files) {
            if let Some(m) = f.memo.get(&mkey).filter(|m| &m.stamp == st) {
                let h = m.hash.clone();
                self.hashes.insert(key, h.clone());
                return Ok(h);
            }
        }
        let h = crate::gitx::workdir_hash_memo(dir, exclude_factory)?;
        if let Some(st) = stamp {
            if let Some(f) = self.files.as_mut() {
                f.memo.insert(
                    mkey,
                    MemoEntry {
                        stamp: st,
                        hash: h.clone(),
                    },
                );
                self.save_files_part();
            }
        }
        self.hashes.insert(key, h.clone());
        Ok(h)
    }

    /// The state of the log the human's words lie in, and its name: the context's own intent's log (its
    /// turns folded with the policy's words), or the workspace log when the context has no intent, with
    /// the messages that decisions used marked (`intents::turns_of`).
    pub fn turns(&mut self) -> R<(String, State)> {
        self.turns_resend(None)
    }

    /// The same, with the mark of a resend freed.
    pub fn turns_resend(&mut self, resend: Option<(&str, &str, &str)>) -> R<(String, State)> {
        self.ensure_ws()?;
        if !self.p.intent().is_empty() {
            self.ensure_state()?;
        }
        self.turns_filled(resend)
    }

    fn turns_filled(&self, resend: Option<(&str, &str, &str)>) -> R<(String, State)> {
        let Some(ws) = &self.ws else {
            return Err(refused("events.tail.unsound"));
        };
        let mut used = ws.st.used.clone();
        let (name, st) = match (&self.st, self.p.intent().is_empty()) {
            (Some(cell), false) => {
                used.extend(cell.used.iter().cloned());
                (
                    format!("{}/{}", self.p.space(), self.p.intent()),
                    cell.fold.state(),
                )
            }
            _ => {
                let mut st = State::default();
                st.turns = ws
                    .st
                    .turns
                    .iter()
                    .map(|t| events::Turn {
                        seq: t.seq,
                        text: t.text.clone(),
                        at: t.at.clone(),
                        used: t.used,
                        transcript: t.transcript.clone(),
                        session: t.session.clone(),
                        space: t.space.clone(),
                        intent: t.intent.clone(),
                        count: t.count,
                        mark: t.mark,
                        notice: t.notice,
                        after_notice: t.after_notice,
                        no_id: t.no_id,
                        conductor: t.conductor,
                    })
                    .collect();
                st.marked_first = ws.st.marked_first.clone();
                ("workspace".to_string(), st)
            }
        };
        let st = crate::intents::mark_used_turns(st, &name, &used, resend);
        Ok((name, st))
    }

    // ---- renewal ----

    /// Bring every filled cell forward with no whole read: read the two heads and, when one moved, the
    /// tail after it; read the two counters and, when one moved, walk the files again and read only the
    /// ones found changed or added. An empty cell stays empty. A log that does not extend the head the
    /// context holds (rotated or rewritten since) is taken whole, once.
    pub fn renew(&mut self) -> R<()> {
        self.renew_scoped(true)
    }

    /// `renew`, with the workspace cell left alone when `workspace` is false: under the intent's log lock
    /// the order allows no read of the workspace log, and the guard of that rank offers no ask of it.
    pub fn renew_scoped(&mut self, workspace: bool) -> R<()> {
        let mut moved = false;
        if let Some(ws) = self.ws.as_ref().filter(|_| workspace) {
            if head_pair(&self.p, Place::Workspace) != ws.head {
                moved = true;
                self.ws = None;
                self.ensure_ws()?;
                self.registry = None;
                self.base = None;
                self.drop_derived();
            }
        }
        if let Some(cell) = &self.st {
            match cell.head.clone() {
                None => {
                    // A log that did not check is looked at again when asked.
                    self.st = None;
                    self.base = None;
                    self.drop_derived();
                }
                Some(h) => {
                    if !same_head(&head_pair(&self.p, Place::Intent), &h) {
                        moved = true;
                        self.extend_from(&h)?;
                    }
                }
            }
        }
        if let Some(f) = &self.files {
            let gens = (inputsgen::inputs(&self.p), inputsgen::receipts(&self.p));
            let (rec, rcp) = (gens.0 != f.gens.0, gens.1 != f.gens.1);
            if rec || rcp {
                moved = true;
                let mut written = (false, false);
                if let Some(f) = self.files.as_mut() {
                    // One walk lists both folders, whichever counter moved.
                    written = refresh(&self.p, f, true, true, self.cache, Mode::Incremental)?;
                    settle_gens(&self.p, f, gens, written.0 && self.cache);
                }
                self.drop_derived();
                if written.0 || written.1 {
                    if let Some(i) = self.cache_identity() {
                        self.write_file_parts(&i, written.0, written.1);
                    }
                }
            }
        }
        // Another intent's summary is written after an append to that intent's own log, which moves none
        // of the heads or counters above, so each held summary is checked by one stat of its file and
        // dropped when the key changed (F-724, F-877). A summary held with no key (no file: the flat first
        // intent keeps none, and its own log is a third file no head here watches) is dropped on every
        // renewal, since nothing shows a later write of it (F-880). One whose key held is kept.
        {
            let p = &self.p;
            self.summaries.borrow_mut().retain(|(space, name), h| {
                h.settled
                    && summary::file_stamp(p, space, name) == h.stamp
                    && summary::head_of_intent(p, space, name)
                        == Some((h.summary.head_count, h.summary.head_hash.clone()))
                    && summary::inputs_gen_of(p, space, name) == Some(h.gen)
            });
        }
        if moved {
            // Something was written meanwhile. What no counter watches (the workspace files' facts, the
            // content hashes) is read again when next asked, and so is every summary; a decision under a
            // lock sees what was written while it waited (F-724). With nothing written meanwhile a
            // renewal reads two heads and two counters and keeps every summary whose file, log head and
            // record generation are as they were.
            self.summaries.borrow_mut().clear();
            self.hashes.clear();
            if let Some(f) = self.files.as_mut() {
                f.ws_walked = false;
            }
        }
        Ok(())
    }

    /// The identity parts are written under, none when the context has no cache or the origin is `moving`.
    fn cache_identity(&mut self) -> Option<Identity> {
        if !self.cache {
            return None;
        }
        let origin = self.origin();
        (origin != Origin::Moving).then(|| Identity::of(&self.p, origin))
    }

    /// Fold what the log holds after `from` into the state cell, or take the log whole when it does not
    /// extend `from`.
    fn extend_from(&mut self, from: &CachedHead) -> R<()> {
        match events::load_tail(&self.p, Place::Intent, from)? {
            Tail::Extends(t) => {
                if let Some(cell) = self.st.as_mut() {
                    if cell.fold.extend(&t.events).is_err() {
                        return self.cold_state();
                    }
                    cell.marks.extend(&t.events);
                    for ev in &t.events {
                        cell.used.extend(crate::intents::used_mark(ev));
                    }
                    cell.head = Some(t.head);
                }
                self.base = None;
                self.drop_derived();
                Ok(())
            }
            Tail::NotExtending => self.cold_state(),
        }
    }

    // ---- writes through the context ----

    /// Append events to the intent's log through the context: the short section of C-48 from the head the
    /// context holds, with the events folded in. When the section answers `NotExtending` the context takes
    /// the log whole once, outside the lock, and calls the section again, refusing on a second miss.
    pub fn append(&mut self, items: Vec<Item>) -> R<Vec<Value>> {
        self.append_through_impl(items, |p, items, head| {
            events::append_items_at(p, Place::Intent, items, head)
        })
    }

    /// `append` with the section given, for the test build alone (D-243).
    #[cfg(feature = "test_seam")]
    pub fn append_through(
        &mut self,
        items: Vec<Item>,
        section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.append_through_impl(items, section)
    }

    /// `append` with the short section given: the one place a test makes the section miss twice in a row,
    /// which a real log does only when another process rotates it twice meanwhile.
    fn append_through_impl(
        &mut self,
        items: Vec<Item>,
        mut section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.ensure_state()?;
        for attempt in 0..2 {
            let head = self.st.as_ref().and_then(|c| c.head.clone());
            let Some(head) = head else {
                // The log does not check: the whole check says why, and nothing is written after it.
                events::require_chain(&self.p)?;
                return Err(refused("events.tail.unsound"));
            };
            match section(&self.p, items.clone(), &head)? {
                Appended::Done(evs) => {
                    self.fold_own(&head, &evs)?;
                    self.hand_state();
                    return Ok(evs);
                }
                Appended::NotExtending => {
                    if attempt == 1 {
                        return Err(refused("events.tail.moved_twice"));
                    }
                    self.cold_state()?;
                }
            }
        }
        Err(refused("events.tail.moved_twice"))
    }

    /// Hand the folded state of the intent's log, and the head it stands at, to the after-append work the
    /// append left due: the end of the command writes the summary from it and reads no log (C-48).
    fn hand_state(&self) {
        if let Some(cell) = &self.st {
            if let Some(head) = &cell.head {
                events::hand_state(&self.p, cell.fold.state(), head);
            }
        }
    }

    /// Append events to the workspace log through its short section, from the head the workspace cell
    /// holds (the memo's), with the written events folded into the cell. A miss takes the log whole once
    /// and the section is called again, refusing on a second miss; the registry and the cells built from
    /// the workspace state are dropped, since they are built again from it.
    pub fn append_workspace(&mut self, items: Vec<(String, Value)>) -> R<Vec<Value>> {
        self.append_workspace_impl(items, |p, items, head| {
            events::append_items_at(p, Place::Workspace, items, head)
        })
    }

    /// `append_workspace` with the section given, for the test build alone (D-243).
    #[cfg(feature = "test_seam")]
    pub fn append_workspace_through(
        &mut self,
        items: Vec<(String, Value)>,
        section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.append_workspace_impl(items, section)
    }

    fn append_workspace_impl(
        &mut self,
        items: Vec<(String, Value)>,
        mut section: impl FnMut(&Project, Vec<Item>, &CachedHead) -> R<Appended>,
    ) -> R<Vec<Value>> {
        self.ensure_ws()?;
        let items: Vec<Item> = items
            .into_iter()
            .map(|(kind, data)| Item::new(&kind, data))
            .collect();
        for attempt in 0..2 {
            let head = self.ws.as_ref().and_then(|w| w.at.clone());
            let Some(head) = head else {
                // The log does not check: the whole check says why, and nothing is written after it.
                events::require_whole_workspace(&self.p)?;
                return Err(refused("events.tail.unsound"));
            };
            match section(&self.p, items.clone(), &head)? {
                Appended::Done(evs) => {
                    self.fold_own_workspace(&head, &evs)?;
                    return Ok(evs);
                }
                Appended::NotExtending => {
                    if attempt == 1 {
                        return Err(refused("events.tail.moved_twice"));
                    }
                    self.ws = None;
                    self.ensure_ws()?;
                }
            }
        }
        Err(refused("events.tail.moved_twice"))
    }

    /// Fold events this context wrote to the workspace log into the workspace cell when they follow its
    /// head one after the other and the file ends where they end; otherwise the cell is taken again, by
    /// the warm path that reads the tail after the memo's head.
    fn fold_own_workspace(&mut self, old: &CachedHead, evs: &[Value]) -> R<()> {
        let contiguous = !evs.is_empty()
            && evs
                .iter()
                .enumerate()
                .all(|(i, e)| e["seq"].as_u64() == Some(old.count + 1 + i as u64));
        let added: u64 = evs
            .iter()
            .map(|e| {
                serde_json::to_string(e)
                    .map(|s| s.len() as u64 + 1)
                    .unwrap_or(0)
            })
            .sum();
        let len = old.len + added;
        let on_disk = fs::metadata(Place::Workspace.log_path(&self.p))
            .map(|m| m.len())
            .ok();
        let words = words_of(&self.p);
        let mut folded = false;
        if contiguous && on_disk == Some(len) {
            let head = CachedHead {
                count: old.count + evs.len() as u64,
                len,
                last_hash: evs
                    .last()
                    .and_then(|e| e["h"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                first_seq: old.first_seq,
            };
            if let Some(w) = self.ws.as_mut() {
                events::workspace::fold_events(&mut w.st, evs, head.count, &words);
                w.head = (head.count, head.last_hash.clone());
                w.at = Some(head);
                folded = true;
            }
        }
        if !folded {
            self.ws = None;
            self.ensure_ws()?;
        }
        self.registry = None;
        self.base = None;
        self.drop_derived();
        Ok(())
    }

    /// Fold events this context wrote into the state cell. When the head they bring the log to is not
    /// known exactly (another writer was in between, or the log began with spooled messages), the tail
    /// after the old head is read instead.
    fn fold_own(&mut self, old: &CachedHead, evs: &[Value]) -> R<()> {
        let contiguous = !evs.is_empty()
            && evs
                .iter()
                .enumerate()
                .all(|(i, e)| e["seq"].as_u64() == Some(old.count + 1 + i as u64));
        if contiguous {
            let added: u64 = evs
                .iter()
                .map(|e| {
                    serde_json::to_string(e)
                        .map(|s| s.len() as u64 + 1)
                        .unwrap_or(0)
                })
                .sum();
            let len = old.len + added;
            let on_disk = fs::metadata(self.p.log_path()).map(|m| m.len()).ok();
            if on_disk == Some(len) {
                let head = CachedHead {
                    count: old.count + evs.len() as u64,
                    len,
                    last_hash: evs
                        .last()
                        .and_then(|e| e["h"].as_str())
                        .unwrap_or_default()
                        .to_string(),
                    first_seq: old.first_seq,
                };
                if let Some(cell) = self.st.as_mut() {
                    if cell.fold.extend(evs).is_ok() {
                        cell.marks.extend(evs);
                        for ev in evs {
                            cell.used.extend(crate::intents::used_mark(ev));
                        }
                        cell.head = Some(head);
                        self.base = None;
                        self.drop_derived();
                        return Ok(());
                    }
                }
            }
        }
        self.extend_from(old)
    }

    /// Put a record through the context: the file is written (and the record generation moved after it),
    /// and the entry of the records is replaced alone, with no read of the file.
    pub fn write_record(&mut self, rec: &Value) -> R<()> {
        self.ensure_files()?;
        let before = inputsgen::inputs(&self.p);
        self.p.write_record(rec)?;
        let id = rec["id"].as_str().unwrap_or_default().to_string();
        let name = format!("{id}.toml");
        let text = toml::to_string_pretty(&crate::store::strip_nulls(rec.clone()))?;
        let entry = toml::from_str::<Value>(&text)
            .map(|v| RecEntry {
                value: Some(v),
                error: None,
            })
            .unwrap_or_else(|e| RecEntry {
                value: None,
                error: Some(e.to_string().replace('\n', " ")),
            });
        let path = self.p.records_dir().join(&name);
        let after = inputsgen::inputs(&self.p);
        if let Some(f) = self.files.as_mut() {
            f.records.insert(name.clone(), entry);
            note_file(&mut f.facts.records, &name, &path, text.as_bytes());
            if f.gens.0 == before && after == before + 1 {
                f.gens.0 = after;
            }
        }
        self.drop_derived();
        Ok(())
    }

    /// Seal a receipt through the context: the file is written (and the receipt generation moved after
    /// it), and the entry of the receipts is added alone, with no read of the file.
    pub fn write_receipt(&mut self, v: Value) -> R<Value> {
        self.ensure_files()?;
        let before = inputsgen::receipts(&self.p);
        let sealed = evidence::write_receipt(&self.p, v)?;
        let name = format!("{}.toml", sealed["id"].as_str().unwrap_or_default());
        let text = toml::to_string_pretty(&crate::store::strip_nulls(sealed.clone()))?;
        let path = self.p.receipts_dir().join(&name);
        let after = inputsgen::receipts(&self.p);
        if let Some(f) = self.files.as_mut() {
            if let Ok(parsed) = toml::from_str::<Value>(&text) {
                f.receipts.insert(name.clone(), parsed);
            }
            note_file(&mut f.facts.receipts, &name, &path, text.as_bytes());
            if f.gens.1 == before && after == before + 1 {
                f.gens.1 = after;
            }
        }
        self.drop_derived();
        Ok(sealed)
    }

    // ---- the cold path ----

    fn clear(&mut self) {
        self.ws = None;
        self.st = None;
        self.base = None;
        self.derived = None;
        self.plan = None;
        self.files = None;
        self.built = None;
        self.registry = None;
        self.hashes.clear();
        self.summaries.borrow_mut().clear();
    }

    /// Fill every cell from the files: the whole check of the workspace log and the intent's log, every
    /// record and receipt read from its file. What the context held of the files' facts is kept to compare
    /// with, so the guard input counter moves only when a file differs (D-232), and what the parts hold
    /// when the context held none.
    fn fill_cold(&mut self) -> R<()> {
        let mut prev = self.files.take();
        self.clear();
        let head = head_pair(&self.p, Place::Workspace);
        let wlog = events::load_whole(&self.p, Place::Workspace)?;
        let st = events::workspace::replay_log_words(&wlog, &words_of(&self.p));
        let at = (st.chain_ok && st.head_error.is_none())
            .then(|| events::workspace::head_of_whole(&self.p, &wlog));
        self.ws = Some(WsCell { st, head, at });
        // The origin is asked once the workspace cell is filled by the whole read above, so it reads
        // nothing again.
        if prev.is_none() && self.cache {
            let origin = self.origin();
            if origin != Origin::Moving {
                prev = self.read_file_parts(&Identity::of(&self.p, origin));
            }
        }
        self.cold_state()?;
        let gens = (inputsgen::inputs(&self.p), inputsgen::receipts(&self.p));
        let mut files = Files::empty(gens);
        if let Some(old) = prev {
            files.records = old.records;
            files.receipts = old.receipts;
            files.facts.records = old.facts.records;
            files.facts.receipts = old.facts.receipts;
            files.memo = old.memo;
        }
        let (rc, _) = refresh(&self.p, &mut files, true, true, self.cache, Mode::Full)?;
        settle_gens(&self.p, &mut files, gens, rc && self.cache);
        self.files = Some(files);
        self.ensure_derived()?;
        let _ = self.plan()?;
        let _ = self.receipts()?;
        let _ = self.registry();
        self.ensure_wfiles()?;
        if let Some(id) = self.cache_identity() {
            self.write_file_parts(&id, true, true);
        }
        Ok(())
    }

    /// The cold form, for the steps that sign a decision: every cell emptied and filled again from the
    /// whole check of both logs and a read of every file, with the parts written after that. The
    /// `ColdCx` borrows the context, so it cannot outlive the lock the decision is taken under.
    pub fn cold(&mut self) -> R<ColdCx<'_>> {
        self.fill_cold()?;
        Ok(ColdCx {
            cx: CxRef::Borrowed(self),
        })
    }
}

/// The folded state of another intent's log, for the summary built from it (`summary::read` builds the
/// summary of an intent the command is not placed at, so no ask of the command's context can give it).
pub fn replay_of_intent(q: &Project) -> crate::refusal::R<crate::events::State> {
    crate::events::replay(q)
}

/// The plan, for the pass `replay` runs over the state it folded (`events::mark_unconfirming`): the
/// replay is a raw loader and this is part of its own body, which has no context to ask.
pub fn plan_for_replay(p: &Project) -> crate::refusal::R<crate::plan::Plan> {
    crate::plan::load(p)
}

/// The intent's log read whole and checked, for `events::ensure_head`, which opens a project before any
/// context exists.
pub fn log_whole(p: &Project) -> crate::refusal::R<crate::events::Log> {
    crate::events::load_log(p)
}

/// Keep the facts of a file this context wrote itself, as a walk would have found them.
fn note_file(facts: &mut Facts, name: &str, path: &std::path::Path, bytes: &[u8]) {
    let Some(key) = key::file_key(path) else {
        return;
    };
    let at = facts.at.max(key::now_ns());
    let hash = key::racy(key.ctime, at).then(|| util::sha256_hex(bytes));
    facts
        .files
        .insert(name.to_string(), key::Entry { key, hash });
}

/// After a walk, the generations the files stand at: the ones read before it, unless the walk itself
/// moved the record generation by exactly one (its own move), which it now holds.
fn settle_gens(p: &Project, f: &mut Files, read: (u64, u64), walk_moved: bool) {
    f.gens = read;
    if walk_moved && inputsgen::inputs(p) == read.0.saturating_add(1) {
        f.gens.0 = read.0 + 1;
    }
}

/// How `refresh` looks at the folders.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Walk the folders against the facts held and read only the files found changed or added; with no
    /// facts held it is a full read.
    Incremental,
    /// Read every file in full (the cold path), comparing with the facts and entries held, if any.
    Full,
}

/// One refresh of the files. A full read of a folder counts one scan of it, a walk against held facts counts
/// one stat walk, and a walk that lists both folders counts one (R-111, R-112 acceptance 6). Returns whether
/// the records and whether the receipts differ from what was held (everything differs when nothing was).
/// A record found changed, added or removed moves the guard input counter, when the context has a cache.
fn refresh(
    p: &Project,
    f: &mut Files,
    records: bool,
    receipts: bool,
    cache: bool,
    mode: Mode,
) -> R<(bool, bool)> {
    let at = key::now_ns();
    let (mut rec_changed, mut rcp_changed) = (false, false);
    let mut walked = false;
    if records {
        let cached = (f.facts.records.at != 0).then(|| f.facts.records.clone());
        let full = mode == Mode::Full || cached.is_none();
        let w = key::stat_dir(&p.records_dir(), cached.as_ref(), at, &[]);
        rec_changed = w.moved();
        if full {
            crate::loadstats::bump(crate::loadstats::Kind::RecordScans, 1);
            let old = std::mem::take(&mut f.records);
            for name in w.facts.files.keys() {
                read_record(p, f, name);
            }
            rec_changed |= old != f.records;
        } else {
            walked = true;
            for name in &w.removed {
                f.records.remove(name);
            }
            for name in w.to_read() {
                read_record(p, f, name);
            }
        }
        if rec_changed && cache {
            crate::inputsgen::move_inputs(p)?;
        }
        f.facts.records = w.facts;
    }
    if receipts {
        let cached = (f.facts.receipts.at != 0).then(|| f.facts.receipts.clone());
        let full = mode == Mode::Full || cached.is_none();
        let w = key::stat_dir(&p.receipts_dir(), cached.as_ref(), at, &[]);
        rcp_changed = w.moved();
        if full {
            crate::loadstats::bump(crate::loadstats::Kind::ReceiptScans, 1);
            let old = std::mem::take(&mut f.receipts);
            for name in w.facts.files.keys() {
                read_receipt(p, f, name)?;
            }
            rcp_changed |= old != f.receipts;
        } else {
            walked = true;
            for name in &w.removed {
                f.receipts.remove(name);
            }
            for name in w.to_read() {
                read_receipt(p, f, name)?;
            }
        }
        f.facts.receipts = w.facts;
    }
    if walked {
        crate::loadstats::bump(crate::loadstats::Kind::StatWalks, 1);
    }
    Ok((rec_changed, rcp_changed))
}

/// A digest of the stat of every file of a working copy that its content hash counts (tracked, or
/// untracked and not ignored), none when it cannot be taken or when some file is as new as the margin of the
/// same-tick rule: a hash taken then is not kept. A folder of several repositories digests each.
fn work_stamp(dir: &std::path::Path) -> Option<String> {
    let mut repos: Vec<PathBuf> = if dir.join(".git").exists() {
        vec![dir.to_path_buf()]
    } else {
        fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|d| d.join(".git").exists())
            .collect()
    };
    repos.sort();
    if repos.is_empty() {
        return None;
    }
    let now = key::now_ns();
    let mut text = String::new();
    for r in repos {
        crate::loadstats::bump(crate::loadstats::Kind::GitCalls, 1);
        let out = crate::gitx::run(
            &r,
            &["ls-files", "-z", "-c", "-o", "--exclude-standard"],
            &[],
        )
        .ok()?;
        if !out.ok {
            return None;
        }
        let mut names: Vec<&str> = out.stdout.split('\0').filter(|n| !n.is_empty()).collect();
        names.sort();
        text.push_str(&format!("{}\n", r.display()));
        for n in names {
            match fs::symlink_metadata(r.join(n)) {
                Ok(m) => {
                    let k = key::file_key_of(&m);
                    if key::racy(k.ctime, now) {
                        return None;
                    }
                    text.push_str(&format!("{n} {} {} {}\n", k.size, k.ctime, k.ino));
                }
                Err(_) => text.push_str(&format!("{n} -\n")),
            }
        }
    }
    Some(util::sha256_hex(text.as_bytes()))
}

fn read_record(p: &Project, f: &mut Files, name: &str) {
    let Some(stem) = name.strip_suffix(".toml").filter(|_| plain_name(name)) else {
        f.records.remove(name);
        return;
    };
    if schema::parse_id(stem).is_none() {
        f.records.remove(name);
        return;
    }
    crate::loadstats::bump(crate::loadstats::Kind::RecordFilesRead, 1);
    match fs::read_to_string(p.records_dir().join(name)) {
        Ok(s) => {
            let entry = match toml::from_str::<Value>(&s) {
                Ok(v) => RecEntry {
                    value: Some(v),
                    error: None,
                },
                Err(e) => RecEntry {
                    value: None,
                    error: Some(e.to_string().replace('\n', " ")),
                },
            };
            f.records.insert(name.to_string(), entry);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            f.records.remove(name);
        }
        Err(e) => {
            f.records.insert(
                name.to_string(),
                RecEntry {
                    value: None,
                    error: Some(e.to_string()),
                },
            );
        }
    }
}

fn read_receipt(p: &Project, f: &mut Files, name: &str) -> R<()> {
    if !plain_name(name) {
        f.receipts.remove(name);
        return Ok(());
    }
    match evidence::read_receipt_file(&p.receipts_dir().join(name)) {
        Ok(Some(v)) => {
            f.receipts.insert(name.to_string(), v);
        }
        Ok(None) => {
            f.receipts.remove(name);
        }
        Err(e) => {
            // A file that vanished between the walk and the read is not a receipt.
            if p.receipts_dir().join(name).exists() {
                return Err(e);
            }
            f.receipts.remove(name);
        }
    }
    Ok(())
}

enum CxRef<'a> {
    Own(Box<Cx>),
    Borrowed(&'a Cx),
}

/// A context filled whole from the files by the cold path. Only `Cx::cold` and `Cx::cold_from_files`
/// make one, and the functions that decide a signed step take it by reference, so no warm state can reach
/// their decision. Made by `cold`, it borrows the context, which the lock of the decision holds.
pub struct ColdCx<'a> {
    cx: CxRef<'a>,
}

impl ColdCx<'_> {
    fn cx(&self) -> &Cx {
        match &self.cx {
            CxRef::Own(c) => c,
            CxRef::Borrowed(c) => c,
        }
    }

    pub fn project(&self) -> &Project {
        &self.cx().p
    }

    pub fn workspace(&self) -> &WorkspaceState {
        self.cx()
            .ws
            .as_ref()
            .map(|w| &w.st)
            .expect("a cold context holds the workspace state")
    }

    pub fn state(&self) -> &State {
        self.cx()
            .derived
            .as_ref()
            .expect("a cold context holds the state")
    }

    pub fn plan(&self) -> &Plan {
        self.cx()
            .plan
            .as_ref()
            .expect("a cold context holds the plan")
    }

    pub fn records(&self, kind: Option<&Kind>) -> Vec<Value> {
        self.cx().scanned_of(kind).0
    }

    pub fn scanned(&self, kind: Option<&Kind>) -> Scanned {
        self.cx().scanned_of(kind)
    }

    pub fn receipts(&self) -> &[Receipt] {
        self.cx().built.as_deref().unwrap_or(&[])
    }

    pub fn registry(&self) -> R<Registry> {
        Registry::from_state(&self.cx().p, self.workspace())
    }

    pub fn facts(&self) -> &FileFacts {
        self.cx()
            .files
            .as_ref()
            .map(|f| &f.facts)
            .expect("a cold context holds the file facts")
    }

    pub fn summary(&self, space: &str, name: &str) -> R<Summary> {
        self.cx().summary(space, name)
    }

    /// The content hash of a working copy, taken anew: a signed step decides on no memo.
    pub fn content_hash(&self, dir: &std::path::Path, exclude_factory: bool) -> R<String> {
        crate::gitx::workdir_hash_memo(dir, exclude_factory)
    }

    /// The content hash of each of the intent's other files, as the cold fill read them.
    pub fn workspace_files(&self) -> &BTreeMap<String, String> {
        &self
            .cx()
            .files
            .as_ref()
            .expect("a cold context holds the file facts")
            .ws_hashes
    }

    pub fn turns(&self) -> R<(String, State)> {
        self.cx().turns_filled(None)
    }
}

/// The asks of a context, the same on a warm `Cx` and on a `ColdCx`, so a function that only reads can take
/// either.
pub trait Asks {
    fn ask_state(&mut self) -> R<State>;
    fn ask_plan(&mut self) -> R<&Plan>;
    fn ask_records(&mut self, kind: Option<&Kind>) -> R<Vec<Value>>;
    fn ask_scanned(&mut self, kind: Option<&Kind>) -> R<Scanned>;
    fn ask_receipts(&mut self) -> R<&[Receipt]>;
    fn ask_registry(&mut self) -> R<Registry>;
    fn ask_facts(&mut self) -> R<FileFacts>;
    fn ask_turns(&mut self) -> R<(String, State)>;
}

impl Asks for Cx {
    fn ask_state(&mut self) -> R<State> {
        self.state().cloned()
    }
    fn ask_plan(&mut self) -> R<&Plan> {
        self.plan()
    }
    fn ask_records(&mut self, kind: Option<&Kind>) -> R<Vec<Value>> {
        self.records(kind)
    }
    fn ask_scanned(&mut self, kind: Option<&Kind>) -> R<Scanned> {
        self.scanned(kind)
    }
    fn ask_receipts(&mut self) -> R<&[Receipt]> {
        self.receipts()
    }
    fn ask_registry(&mut self) -> R<Registry> {
        self.registry().cloned()
    }
    fn ask_facts(&mut self) -> R<FileFacts> {
        self.facts().cloned()
    }
    fn ask_turns(&mut self) -> R<(String, State)> {
        self.turns()
    }
}

impl Asks for ColdCx<'_> {
    fn ask_state(&mut self) -> R<State> {
        Ok(self.state().clone())
    }
    fn ask_plan(&mut self) -> R<&Plan> {
        Ok(ColdCx::plan(self))
    }
    fn ask_records(&mut self, kind: Option<&Kind>) -> R<Vec<Value>> {
        Ok(ColdCx::records(self, kind))
    }
    fn ask_scanned(&mut self, kind: Option<&Kind>) -> R<Scanned> {
        Ok(ColdCx::scanned(self, kind))
    }
    fn ask_receipts(&mut self) -> R<&[Receipt]> {
        Ok(ColdCx::receipts(self))
    }
    fn ask_registry(&mut self) -> R<Registry> {
        ColdCx::registry(self)
    }
    fn ask_facts(&mut self) -> R<FileFacts> {
        Ok(ColdCx::facts(self).clone())
    }
    fn ask_turns(&mut self) -> R<(String, State)> {
        ColdCx::turns(self)
    }
}
