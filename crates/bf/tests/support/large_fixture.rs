#![allow(dead_code)]
//! The large fixture (C-61, R-111): a workspace the size of the first intent of the workspace that
//! builds `bf`, written directly as files under a temporary folder, each event sealed with the
//! fixture's key by the engine's own `events::event_hash`, so no engine command builds it.
//!
//! What it holds (the sizes are the owner's answer A to Q-16):
//! - the first intent: 14,118 events and about 27.8 MB of log, 2,000 records, 2,718 receipt files,
//!   snapshots of real size inside `gate.open`, `amend.narrow` and `amend.approve` events;
//! - a workspace log of 20,000 events and about 6 MiB (under the 8 MiB at which D-237 flags a log);
//! - four forms: `Form::Moved` (default), the first intent in `factory/spaces/default/intents/first/`;
//!   `Form::Large`, the same content as an ordinary intent named `large` in
//!   `factory/spaces/default/intents/large/`, a name every engine accepts, with the human-absent flag
//!   on; `Form::Flat`, the flat form of 9d9d763 (`factory/records`, `factory/log`); `Form::Twenty`,
//!   the moved form with nineteen more small intents;
//! - the first intent's log ends, in every form, with the events by which the engine takes the plan
//!   gate as passed, a run as started and unit U-1 as started (and in `Large` the human-absent flag as
//!   on), in place of filler events, so the counts and the size stay those of C-61.
//!
//! The shapes are the engine's: a gate a round with its own id, snapshots objects and `changes`
//! arrays of `{check, off}`, receipts sealed with the key by `evidence::seal`. The gates stay open
//! and the amendments stay unreplayed to a decision, because a decision needs a human turn whose
//! words match its quote; the counts and the sizes the budget measures do not depend on that.
//!
//! Nothing here is copied from a live workspace: every text is made by a fixed pseudo-random
//! generator, so two builds are the same bytes.
//!
//! Included by `#[path = "support/large_fixture.rs"] mod large_fixture_support;`, so
//! `tests/common/mod.rs` does not change. `write_to` is public so a tool can write the fixture to a
//! folder it names. `copy_to` and `temp` copy a template built once per test run under
//! `target/tmp/bf-large-fixture` (D-225).

use serde_json::{json, Map, Value};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// The project id the fixture's config names; its state folder is `<state base>/<PROJECT_ID>`.
pub const PROJECT_ID: &str = "1a2b3c4d5e6f7081";
/// The fixture's sealing key.
pub const KEY: &str = "7f3a9c1e5b2d48860f1e3c5a7b9d2e4f6a8c0b1d3e5f7a9c2b4d6e8f0a1c3e5b";

/// The fixture's policy, accepted on the machine.
const POLICY: &str = "[limits]\nmax_rounds = 3\nidle_minutes = 60\nmax_attempts = 10\n";

/// Events of the first intent's log.
pub const FIRST_EVENTS: usize = 14_118;
/// Bytes the first intent's log is built to (the live first intent's 27,802,619).
pub const FIRST_LOG_BYTES: usize = 27_802_619;
/// Records of the first intent.
pub const FIRST_RECORDS: usize = 2_000;
/// Files in the first intent's receipts folder: receipts and the outputs they keep.
pub const FIRST_RECEIPT_FILES: usize = 2_718;
/// Of those, the receipt files (`rc-*.toml`).
pub const FIRST_RECEIPTS: usize = 2_678;
/// Events of the workspace log.
pub const WORKSPACE_EVENTS: usize = 20_000;
/// Bytes the workspace log is built to: 6 MiB.
pub const WORKSPACE_LOG_BYTES: usize = 6 * 1024 * 1024;
/// The size at which D-237 flags a log for rotation.
pub const ROTATE_AT: usize = 8 * 1024 * 1024;
/// The name of the extra intents of `Form::Twenty` is `topic-01` to `topic-19`.
pub const EXTRA_INTENTS: usize = 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Form {
    /// The first intent moved into its intent folder (the form every budget count runs on).
    #[default]
    Moved,
    /// The first intent's content as the ordinary intent `large`, with the human-absent flag on.
    Large,
    /// The flat form of 9d9d763, for the tests of the move.
    Flat,
    /// The moved form and nineteen more intents, twenty in all.
    Twenty,
}

impl Form {
    /// The name of the first intent's content in the form.
    pub fn first_name(self) -> &'static str {
        match self {
            Form::Large => "large",
            _ => "first",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Form::Moved => "moved",
            Form::Large => "large",
            Form::Flat => "flat",
            Form::Twenty => "twenty",
        }
    }
}

/// Where a written fixture lies.
#[derive(Clone, Debug)]
pub struct Written {
    /// The workspace folder.
    pub root: PathBuf,
    /// The base of the state folders (`BF_STATE_HOME`).
    pub state_base: PathBuf,
}

impl Written {
    pub fn of(dir: &Path) -> Written {
        Written {
            root: dir.join("workspace"),
            state_base: dir.join("state"),
        }
    }
    /// The project's state folder: the key and the heads.
    pub fn state_dir(&self) -> PathBuf {
        self.state_base.join(PROJECT_ID)
    }
    /// The folder of the intent `name` of the default space, in the moved forms.
    pub fn intent_dir(&self, name: &str) -> PathBuf {
        self.root.join("factory/spaces/default/intents").join(name)
    }
    /// The folder of the first intent in the form: its own folder, or `factory/` itself when flat.
    pub fn first_dir(&self, form: Form) -> PathBuf {
        match form {
            Form::Flat => self.root.join("factory"),
            _ => self.intent_dir(form.first_name()),
        }
    }
    pub fn first_log(&self, form: Form) -> PathBuf {
        self.first_dir(form).join("log/events.jsonl")
    }
    pub fn first_head(&self, form: Form) -> PathBuf {
        match form {
            Form::Flat => self.state_dir().join("head.json"),
            _ => self
                .state_dir()
                .join(format!("intents/default/{}/head.json", form.first_name())),
        }
    }
    pub fn workspace_log(&self) -> PathBuf {
        self.root.join("factory/spaces/log/events.jsonl")
    }
    pub fn workspace_head(&self) -> PathBuf {
        self.state_dir().join("workspace.head.json")
    }
}

// ---- the public entry points ----

/// Write the fixture of `form` into `dir` (`dir/workspace` and `dir/state`), building every file.
pub fn write_to(dir: &Path, form: Form) -> Written {
    let w = Written::of(dir);
    let factory = w.root.join("factory");
    let state = w.state_dir();
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(factory.join("spaces/log")).unwrap();
    fs::create_dir_all(factory.join("spaces/default/intents")).unwrap();
    fs::write(state.join("key"), format!("{KEY}\n")).unwrap();
    fs::write(
        factory.join("config.toml"),
        format!(
            "project = \"large-fixture\"\nproject_id = \"{PROJECT_ID}\"\nmain_branch = \"main\"\n\
             branch_prefix = \"bf/\"\n\n[[repo]]\nname = \"code\"\npath = \".\"\nmain_branch = \"main\"\n"
        ),
    )
    .unwrap();
    fs::write(
        factory.join("workspace.toml"),
        "[[repo]]\nname = \"code\"\npath = \".\"\nmain_branch = \"main\"\n",
    )
    .unwrap();
    fs::write(factory.join("policy.toml"), POLICY).unwrap();
    // The policy is accepted: the copy in the state folder, its hash in every head.
    fs::write(state.join("policy.accepted.toml"), POLICY).unwrap();

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // The first intent.
    let first_dir = w.first_dir(form);
    let seal = (form != Form::Flat).then(|| format!("default/{}", form.first_name()));
    let mut plan = first_plan(&mut rng);
    take_tail(&mut plan, tail_events(form == Form::Large));
    write_intent(
        &first_dir,
        &w.first_head(form),
        seal,
        &plan,
        Some(form == Form::Large),
        FIRST_RECORDS,
        FIRST_RECEIPTS,
        40,
        &mut rng,
    );
    // The other intents of the twenty form: small ones.
    let mut names = vec![form.first_name().to_string()];
    if form == Form::Twenty {
        for i in 1..=EXTRA_INTENTS {
            let name = format!("topic-{i:02}");
            let plan = small_plan(&mut rng);
            write_intent(
                &w.intent_dir(&name),
                &state.join(format!("intents/default/{name}/head.json")),
                Some(format!("default/{name}")),
                &plan,
                None,
                30,
                40,
                2,
                &mut rng,
            );
            names.push(name);
        }
    }
    write_workspace_log(&w, &names, &mut rng);
    w
}

/// A fresh copy of the fixture of `form` in `dir`, taken from the template this test run builds
/// once. The copy and everything a test does to it lie under `dir`.
pub fn copy_to(dir: &Path, form: Form) -> Written {
    let tpl = template(form);
    copy_tree(&tpl, dir);
    Written::of(dir)
}

/// A temporary folder holding a copy of the fixture of `form`; the folder goes when it is dropped.
pub fn temp(form: Form) -> (tempfile::TempDir, Written) {
    let tmp = tempfile::TempDir::new().unwrap();
    let w = copy_to(tmp.path(), form);
    (tmp, w)
}

/// The folder that holds the templates, under `target/tmp`.
pub fn template_store() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("bf-large-fixture")
}

/// The template of `form`: built under an exclusive lock the first time a run asks for it, the key
/// being the text of this file, so a changed builder builds again and removes the old one.
pub fn template(form: Form) -> PathBuf {
    let base = template_store();
    fs::create_dir_all(&base).unwrap();
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join("build.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    include_str!("large_fixture.rs").hash(&mut h);
    let key = format!("{:016x}-{}", h.finish(), form.name());
    let dir = base.join(&key);
    if !dir.is_dir() {
        let suffix = format!("-{}", form.name());
        for e in fs::read_dir(&base).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && (n.contains(".partial-") || n.ends_with(&suffix)) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        let partial = base.join(format!("{key}.partial-{}", std::process::id()));
        write_to(&partial, form);
        fs::rename(&partial, &dir).unwrap();
    }
    drop(lock);
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dst);
        } else {
            fs::copy(e.path(), &dst).unwrap();
        }
    }
}

// ---- the plans: which events, how big ----

/// One event to write: its kind, the field that carries the filler, and its line length.
struct Ev {
    kind: &'static str,
    pad: &'static str,
    len: usize,
}

/// `count` events of one kind that together come to `total` bytes.
fn even(out: &mut Vec<Ev>, kind: &'static str, pad: &'static str, count: usize, total: usize) {
    for i in 0..count {
        let len = total / count + usize::from(i < total % count);
        out.push(Ev { kind, pad, len });
    }
}

/// The events of the live first intent by kind (counts and bytes read from its log), in a fixed
/// pseudo-random order, the `project.init` first.
fn first_plan(rng: &mut Rng) -> Vec<Ev> {
    let mut v = Vec::new();
    // Snapshots of real size: the first gate events were small, the later ones large.
    let gates = [
        10_144, 128_867, 250_000, 280_000, 300_000, 340_000, 400_000, 623_653,
    ];
    for len in gates {
        v.push(Ev {
            kind: "gate.open",
            pad: "snapshot",
            len,
        });
    }
    even(&mut v, "amend.narrow", "changes", 75, 8_041_981);
    even(&mut v, "amend.approve", "snapshot", 45, 4_052_191);
    even(&mut v, "human.turn.rejected", "text", 2_683, 7_443_126);
    even(&mut v, "design.made", "text", 4_293, 1_377_037);
    even(&mut v, "evidence.run", "output", 1_968, 537_624);
    even(&mut v, "unit.report", "note", 867, 496_385);
    even(&mut v, "amend.revise", "changes", 116, 439_642);
    even(&mut v, "amend.withdraw", "changes", 11, 430_269);
    even(&mut v, "human.turn", "text", 746, 355_315);
    even(&mut v, "checkpoint.fix.open", "note", 43, 249_189);
    even(&mut v, "unit.scope.grant", "note", 42, 235_461);
    // The rest, to the count and the size of the live log (the `project.init` line is about 150).
    let so_far: usize = v.iter().map(|e| e.len).sum::<usize>() + 150;
    let left_count = FIRST_EVENTS - v.len() - 1;
    let left_bytes = FIRST_LOG_BYTES - so_far;
    let each = [
        ("record.put", left_count / 2),
        ("unit.started", left_count / 3),
        (
            "finding.filed",
            left_count - left_count / 2 - left_count / 3,
        ),
    ];
    for (kind, n) in each {
        even(&mut v, kind, "note", n, left_bytes * n / left_count);
    }
    shuffle(&mut v, rng);
    v.insert(
        0,
        Ev {
            kind: "project.init",
            pad: "note",
            len: 150,
        },
    );
    v
}

fn small_plan(rng: &mut Rng) -> Vec<Ev> {
    let mut v = Vec::new();
    even(&mut v, "design.made", "text", 30, 9_000);
    even(&mut v, "evidence.run", "output", 20, 5_000);
    even(&mut v, "unit.report", "note", 10, 5_000);
    shuffle(&mut v, rng);
    v
}

fn shuffle<T>(v: &mut [T], rng: &mut Rng) {
    for i in (1..v.len()).rev() {
        v.swap(i, rng.below(i + 1));
    }
}

// ---- a deterministic source of text ----

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// Lowercase words of two to nine letters, exactly `n` bytes long, with no character a JSON or
    /// TOML string would escape.
    fn text(&mut self, n: usize) -> String {
        let mut s = String::with_capacity(n + 10);
        while s.len() < n {
            let w = 2 + self.below(8);
            for _ in 0..w {
                s.push((b'a' + self.below(26) as u8) as char);
            }
            s.push(' ');
        }
        s.truncate(n);
        s
    }
    fn hex(&mut self, n: usize) -> String {
        (0..n)
            .map(|_| char::from_digit(self.below(16) as u32, 16).unwrap())
            .collect()
    }
}

/// The time of an event, `2026-11-17T01:47:35Z` and on.
fn at(secs_after_start: u64) -> String {
    let t = 1_794_873_600 + secs_after_start;
    let days = (t / 86_400) as i64;
    let rem = t % 86_400;
    // Civil date from days since the epoch.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

/// The value of the filler field: the shape the engine reads (a `snapshot` is an object, `changes` an
/// array of `{check, off}` objects) with the filler text inside, other fields a plain string.
fn shaped(pad: &str, text: &str) -> Value {
    match pad {
        "snapshot" => json!({"records": {"R-1": text}, "checks": {}}),
        "changes" => json!([{"check": "X-1", "off": text}]),
        _ => json!(text),
    }
}

// ---- a sealed log ----

/// A log being written: every line sealed with the key, chained to the one before.
struct Chain {
    out: BufWriter<fs::File>,
    prev: String,
    seq: u64,
    secs: u64,
    seal: Option<String>,
    bytes: usize,
}

impl Chain {
    fn create(path: &Path, seal: Option<String>) -> Chain {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        Chain {
            out: BufWriter::with_capacity(1 << 20, fs::File::create(path).unwrap()),
            prev: String::new(),
            seq: 0,
            secs: 0,
            seal,
            bytes: 0,
        }
    }

    /// One event whose line is `len` bytes long when `len` allows (a line is never shorter than its
    /// own fields), the filler in the field `pad`.
    fn push(&mut self, kind: &str, fields: Value, pad: &str, len: usize, rng: &mut Rng) {
        let mut m = match fields {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        self.seq += 1;
        self.secs += 1 + rng.below(40) as u64;
        m.insert("seq".into(), json!(self.seq));
        m.insert("at".into(), json!(at(self.secs)));
        m.insert("kind".into(), json!(kind));
        m.insert("prev".into(), json!(self.prev));
        if let Some(s) = &self.seal {
            m.insert("_in".into(), json!(s));
        }
        m.insert(pad.into(), shaped(pad, ""));
        let mut probe = m.clone();
        probe.insert("h".into(), json!("0".repeat(64)));
        let base = serde_json::to_string(&Value::Object(probe)).unwrap().len() + 1;
        let extra = len.saturating_sub(base);
        if extra > 0 {
            m.insert(pad.into(), shaped(pad, &rng.text(extra)));
        } else {
            m.remove(pad);
        }
        let h = bf::events::event_hash(KEY, &self.prev, &m);
        m.insert("h".into(), json!(h));
        let line = serde_json::to_string(&Value::Object(m)).unwrap();
        self.out.write_all(line.as_bytes()).unwrap();
        self.out.write_all(b"\n").unwrap();
        self.bytes += line.len() + 1;
        self.prev = h;
    }

    /// Flush the log and write its head, the count and the last hash, to `head`.
    fn finish(mut self, head: &Path) -> usize {
        self.out.flush().unwrap();
        fs::create_dir_all(head.parent().unwrap()).unwrap();
        let v = json!({"count": self.seq, "last_hash": self.prev, "repos": {},
            "policy_hash": bf::util::sha256_hex(POLICY.as_bytes()),
            "policy_at": 1_794_873_600u64});
        fs::write(head, serde_json::to_string(&v).unwrap()).unwrap();
        self.bytes
    }
}

// ---- an intent ----

#[allow(clippy::too_many_arguments)]
fn write_intent(
    dir: &Path,
    head: &Path,
    seal: Option<String>,
    plan: &[Ev],
    tail: Option<bool>,
    records: usize,
    receipts: usize,
    outputs: usize,
    rng: &mut Rng,
) {
    fs::create_dir_all(dir.join("evidence")).unwrap();
    let mut log = Chain::create(&dir.join("log/events.jsonl"), seal);
    let mut gate_round = 0;
    for e in plan {
        let fields = match e.kind {
            "project.init" => json!({"project": "large-fixture"}),
            "human.turn" | "human.turn.rejected" => {
                json!({"cwd": "/work/large-fixture", "session": format!("s-{}", rng.hex(12))})
            }
            "evidence.run" => json!({"check": format!("X-{}", 1 + rng.below(255)), "exit": 0}),
            "unit.report" | "unit.started" | "unit.scope.grant" => {
                json!({"unit": format!("U-{}", 1 + rng.below(138))})
            }
            "gate.open" => {
                // One gate a round, each with its own id, as a live intent opens them.
                gate_round += 1;
                json!({"gate": format!("requirements-r{gate_round}"), "gate_kind": "design",
                    "round": gate_round, "ref": "r"})
            }
            k if k.starts_with("amend.") => json!({"amend": format!("A-{}", 1 + rng.below(75))}),
            _ => json!({}),
        };
        log.push(e.kind, fields, e.pad, e.len, rng);
    }
    if let Some(absent) = tail {
        write_tail(&mut log, absent, rng);
    }
    log.finish(head);
    fs::write(
        dir.join("idea.md"),
        format!("# Idea\n\n{}\n", rng.text(2_000)),
    )
    .unwrap();
    write_records(&dir.join("records"), records, tail.is_some(), rng);
    write_receipts(&dir.join("receipts"), receipts, outputs, rng);
}

fn write_records(dir: &Path, n: usize, started: bool, rng: &mut Rng) {
    fs::create_dir_all(dir).unwrap();
    // The mix of the live intent, scaled to `n`.
    let kinds = [
        ("R", "requirement", 3),
        ("D", "decision", 5),
        ("C", "component", 1),
        ("U", "unit", 2),
        ("X", "check", 4),
        ("F", "finding", 5),
    ];
    let weight: usize = kinds.iter().map(|k| k.2).sum();
    let mut made = 0;
    let mut last_id = String::new();
    for (i, (p, kind, w)) in kinds.iter().enumerate() {
        let count = if i + 1 == kinds.len() {
            n - made
        } else {
            n * w / weight
        };
        for k in 1..=count {
            let id = format!("{p}-{k}");
            last_id.clone_from(&id);
            let body = format!(
                "id = \"{id}\"\nkind = \"{kind}\"\ntitle = \"{}\"\nlinks = [\"R-1\", \"D-1\"]\ntext = \"\"\"\n{}\n\"\"\"\n",
                rng.text(60),
                rng.text(1_700)
            );
            fs::write(dir.join(format!("{id}.toml")), body).unwrap();
        }
        made += count;
    }
    if started {
        // The unit U-1 and its checkpoint K-1 take the place of two filler records, so the count of
        // records stays `n`: `bf brief U-1` reads them.
        fs::remove_file(dir.join(format!("{last_id}.toml"))).unwrap();
        fs::write(
            dir.join("X-1.toml"),
            "command = \"cargo nextest run\"\nhow = \"command\"\nid = \"X-1\"\nkind = \"check\"\n\
             proves = [\"C-1\"]\ntitle = \"The unit's own tests pass.\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("U-1.toml"),
            "checkpoint = \"K-1\"\ndelivers = [\"C-1\"]\nfiles = [\"src/lib.rs\"]\nid = \"U-1\"\n\
             kind = \"unit\"\ntext = \"Builds the part the fixture's first unit names.\"\n\
             title = \"Build the first part.\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("K-1.toml"),
            "after = [\"U-1\"]\nchecks = [\"X-1\"]\nid = \"K-1\"\nkind = \"checkpoint\"\n\
             proves = [\"C-1\"]\nstop = false\ntext = \"The first checkpoint.\"\n\
             title = \"The first part works.\"\n",
        )
        .unwrap();
    }
}

fn write_receipts(dir: &Path, receipts: usize, outputs: usize, rng: &mut Rng) {
    fs::create_dir_all(dir).unwrap();
    for i in 1..=receipts {
        let mut v = toml::map::Map::new();
        let mut put = |k: &str, x: toml::Value| {
            v.insert(k.to_string(), x);
        };
        put("at", at(i as u64 * 17).into());
        put("bytes", (rng.below(100_000) as i64).into());
        put("check", format!("X-{}", 1 + rng.below(255)).into());
        put("check_hash", rng.hex(64).into());
        put("content_hash", rng.hex(40).into());
        put("file_hash", rng.hex(64).into());
        put("id", format!("rc-{i:05}").into());
        put("records_hash", rng.hex(64).into());
        put("type", "command".into());
        put("command", "cargo nextest run".into());
        put("exit", 0.into());
        put("reason", rng.text(2_500).into());
        let v = toml::Value::Table(v);
        let json_v: Value = serde_json::to_value(&v).unwrap();
        let sealed = bf::evidence::seal(KEY, &json_v);
        let mut t = v.as_table().unwrap().clone();
        t.insert("seal".into(), sealed.into());
        let body = toml::to_string(&toml::Value::Table(t)).unwrap();
        fs::write(dir.join(format!("rc-{i:05}.toml")), body).unwrap();
    }
    for _ in 0..outputs {
        let name = format!("output-{}.txt", rng.hex(64));
        fs::write(dir.join(name), rng.text(161_000)).unwrap();
    }
}

// ---- the workspace log ----

fn write_workspace_log(w: &Written, intents: &[String], rng: &mut Rng) {
    let mut log = Chain::create(&w.workspace_log(), Some("workspace".to_string()));
    log.push(
        "space.created",
        json!({"space": "default", "hashes": {}, "sizes": {}}),
        "note",
        400,
        rng,
    );
    for name in intents {
        log.push(
            "intent.created",
            json!({"space": "default", "intent": name}),
            "note",
            650,
            rng,
        );
    }
    // Decisions with their quotes, and the human's turns of sessions tied to no intent: most of
    // the log, so a whole read of it shows (review finding F-715).
    let used = log.bytes;
    let decisions = 4_000;
    let turns = WORKSPACE_EVENTS - log.seq as usize - decisions;
    let decision_len = 340;
    let turn_len = (WORKSPACE_LOG_BYTES - used - decisions * decision_len) / turns;
    let mut order: Vec<bool> = (0..decisions + turns).map(|i| i < decisions).collect();
    shuffle(&mut order, rng);
    for is_decision in order {
        if is_decision {
            log.push(
                "decision.made",
                json!({"decision": format!("D-{}", 1 + rng.below(500)), "turn": 1 + rng.below(800)}),
                "quote",
                decision_len,
                rng,
            );
        } else {
            log.push(
                "human.turn",
                json!({"cwd": "/work/large-fixture", "intent": "", "space": "",
                    "session": format!("s-{}", rng.hex(12)), "notice": true}),
                "text",
                turn_len,
                rng,
            );
        }
    }
    log.finish(&w.workspace_head());
}

// ---- the end of the first intent's log ----

/// How many filler events the end of the log takes the place of: the plan gate opened, the human's
/// words, the gate approved, the run started and unit U-1 started; with the flag on, also the
/// human's command, the session's mark and the flag set.
fn tail_events(absent: bool) -> usize {
    if absent {
        8
    } else {
        5
    }
}

/// Remove the last `k` filler events (never a gate or an amendment, whose counts the proof holds).
fn take_tail(plan: &mut Vec<Ev>, k: usize) {
    let mut left = k;
    let mut i = plan.len();
    while left > 0 && i > 1 {
        i -= 1;
        if matches!(
            plan[i].kind,
            "record.put" | "unit.started" | "finding.filed" | "design.made"
        ) {
            plan.remove(i);
            left -= 1;
        }
    }
    assert_eq!(left, 0);
}

/// The events by which the engine takes the plan gate as passed, a run as started and unit U-1 as
/// started for a builder, and, when `absent`, the human-absent flag as on (the `absent.set` of that
/// engine), with the human turns whose words the gate's quote and the command need.
fn write_tail(log: &mut Chain, absent: bool, rng: &mut Rng) {
    let session = "s-conductor0001";
    let quote = "approve the plan";
    log.push(
        "gate.open",
        json!({"gate": "plan-r1", "gate_kind": "plan", "round": 1, "ref": "r", "tests_rule": true,
            "snapshot": {"records": {}, "checks": {}}}),
        "filler",
        0,
        rng,
    );
    let turn = log.seq + 1;
    log.push(
        "human.turn",
        json!({"text": quote, "session": session, "cwd": "/work/large-fixture"}),
        "filler",
        0,
        rng,
    );
    log.push(
        "gate.approve",
        json!({"gate": "plan-r1", "turn": turn, "quote": quote, "note": "the plan"}),
        "filler",
        0,
        rng,
    );
    log.push("run.start", json!({"run": "run-1"}), "filler", 0, rng);
    log.push(
        "unit.start",
        json!({"unit": "U-1", "checkpoint": "K-1", "run": "run-1"}),
        "filler",
        0,
        rng,
    );
    if absent {
        let command = bf::adapter::DATA.absent_commands[0];
        let turn = log.seq + 1;
        log.push(
            "human.turn",
            json!({"text": command, "session": session, "cwd": "/work/large-fixture"}),
            "filler",
            0,
            rng,
        );
        log.push(
            "absent.session",
            json!({"session": session, "nested": false}),
            "filler",
            0,
            rng,
        );
        log.push(
            "absent.set",
            json!({"session": session, "turn": turn}),
            "filler",
            0,
            rng,
        );
    }
}
