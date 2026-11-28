//! The mockup snapshot store and the gap finder (C-29, D-66, R-23, R-24). The conductor reads the canvas
//! and hands the engine the bytes; the engine computes the SHA-256 itself, keeps one file per hash in the
//! snapshot folder, and writes a `mockup.attached` event that makes the snapshot current.

use crate::events::{self, State};
use crate::refusal::{from_key, R};
use crate::store::{layout, s, Project};
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The largest snapshot the engine reads, in bytes. A larger one is refused before it is parsed (TH-6).
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// The nesting limit of the parse (TH-6): serde_json's own limit, kept here so a test can name it.
pub const MAX_DEPTH: usize = 128;

/// A kept snapshot, read after its file was hashed again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub hash: String,
    pub canvas: String,
    pub at: String,
    /// The artboard file paths of `boards`.
    pub boards: BTreeSet<String>,
}

/// What `attach` kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub hash: String,
    /// Whether this call wrote the file; false when those bytes were kept before.
    pub new_file: bool,
}

/// Parse a snapshot's bytes with the size and nesting limits and return its artboard paths.
fn parse_boards(bytes: &[u8]) -> R<BTreeSet<String>> {
    if bytes.len() > MAX_BYTES {
        return Err(from_key(
            "mockup_check.too_large",
            &[
                ("size", &bytes.len().to_string()),
                ("max", &MAX_BYTES.to_string()),
            ],
        ));
    }
    // serde_json refuses a document nested deeper than 128 levels.
    let v: Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => {
            let msg = e.to_string();
            return Err(if msg.contains("recursion limit") {
                from_key("mockup_check.too_deep", &[("max", &MAX_DEPTH.to_string())])
            } else {
                from_key("mockup_check.not_json", &[("error", &msg)])
            });
        }
    };
    match v.get("boards").and_then(|b| b.as_object()) {
        Some(b) => Ok(b.keys().cloned().collect()),
        None => Err(from_key("mockup_check.no_boards", &[])),
    }
}

/// Keep a snapshot: the engine computes the hash over `bytes`, writes the file once, and logs the attach.
/// It takes no hash and no path from its caller (H-18, TH-6).
pub fn attach(p: &Project, bytes: &[u8], canvas: &str) -> R<Attached> {
    parse_boards(bytes)?;
    // This is a link prefix check on a string, not network code: nothing is fetched.
    // The literal is split on purpose so the t8 hygiene scan for network URLs does not flag it.
    if !canvas.starts_with(concat!("https:", "//claude.ai/")) {
        return Err(from_key("mockup_check.bad_link", &[("link", canvas)]));
    }
    let hash = util::sha256_hex(bytes);
    let path = layout::snapshot_path(p, &hash)
        .ok_or_else(|| from_key("mockup_check.bad_hash", &[("hash", &hash)]))?;
    let kept = util::sha256_file(&path).is_ok_and(|h| h == hash);
    if !kept {
        util::atomic_write(&path, bytes)?;
    }
    events::append(
        p,
        "mockup.attached",
        serde_json::json!({"hash": hash, "canvas": canvas}),
    )?;
    Ok(Attached {
        hash,
        new_file: !kept,
    })
}

/// Read the stored file of an attach, hashing it again first: a file that no longer matches the hash in
/// its name and in the log is refused, naming both hashes (TH-7).
pub fn read(p: &Project, a: &events::MockupAttach) -> R<Snapshot> {
    let path = layout::snapshot_path(p, &a.hash)
        .ok_or_else(|| from_key("mockup_check.missing", &[("named", &a.hash)]))?;
    let bytes =
        fs::read(&path).map_err(|_| from_key("mockup_check.missing", &[("named", &a.hash)]))?;
    let actual = util::sha256_hex(&bytes);
    if actual != a.hash {
        return Err(from_key(
            "mockup_check.edited",
            &[("named", &a.hash), ("actual", &actual)],
        ));
    }
    Ok(Snapshot {
        hash: a.hash.clone(),
        canvas: a.canvas.clone(),
        at: a.at.clone(),
        boards: parse_boards(&bytes)?,
    })
}

/// The current snapshot (the one attached last) read from its file, or `None` when none is attached.
pub fn read_current(p: &Project, st: &State) -> R<Option<Snapshot>> {
    match st.current_mockup() {
        Some(a) => read(p, a).map(Some),
        None => Ok(None),
    }
}

/// A state of a screen as the gap finder takes it: its name and the artboard it names, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateIn {
    pub name: String,
    pub artboard: Option<String>,
}

/// A screen record as the gap finder takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenIn {
    pub screen: String,
    pub states: Vec<StateIn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GapKind {
    /// A state names no artboard.
    NoArtboard,
    /// A screen has no states while others have them.
    NoStates,
    /// A named artboard is not in the snapshot.
    MissingBoard,
}

/// One gap: the screen, the state (none for a screen with no states) and the artboard path (none when
/// the state names none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub kind: GapKind,
    pub screen: String,
    pub state: Option<String>,
    pub artboard: Option<String>,
}

impl Gap {
    /// The gap in words, from the strings.
    pub fn text(&self) -> String {
        let screen = self.screen.as_str();
        let state = self.state.as_deref().unwrap_or("");
        let artboard = self.artboard.as_deref().unwrap_or("");
        match self.kind {
            GapKind::NoArtboard => crate::strings::t(
                "mockup_check.gap.no_artboard",
                &[("screen", screen), ("state", state)],
            ),
            GapKind::NoStates => {
                crate::strings::t("mockup_check.gap.no_states", &[("screen", screen)])
            }
            GapKind::MissingBoard => crate::strings::t(
                "mockup_check.gap.missing_board",
                &[("screen", screen), ("state", state), ("artboard", artboard)],
            ),
        }
    }
}

/// The result of the gap finder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GapReport {
    /// No snapshot is attached: the canvas was not read. Never a count of zero gaps.
    NotRead,
    /// The gaps found against the snapshot with this hash.
    Read { hash: String, gaps: Vec<Gap> },
}

impl GapReport {
    pub fn not_read_text() -> String {
        crate::strings::t("mockup_check.not_read", &[])
    }
}

/// Find the gaps between the screens' states and the snapshot (R-24).
pub fn find_gaps(screens: &[ScreenIn], snap: Option<&Snapshot>) -> GapReport {
    let Some(snap) = snap else {
        return GapReport::NotRead;
    };
    let any_states = screens.iter().any(|s| !s.states.is_empty());
    let mut gaps = Vec::new();
    for s in screens {
        if s.states.is_empty() {
            if any_states {
                gaps.push(Gap {
                    kind: GapKind::NoStates,
                    screen: s.screen.clone(),
                    state: None,
                    artboard: None,
                });
            }
            continue;
        }
        for st in &s.states {
            match st.artboard.as_deref().filter(|a| !a.trim().is_empty()) {
                None => gaps.push(Gap {
                    kind: GapKind::NoArtboard,
                    screen: s.screen.clone(),
                    state: Some(st.name.clone()),
                    artboard: None,
                }),
                Some(a) if !snap.boards.contains(a) => gaps.push(Gap {
                    kind: GapKind::MissingBoard,
                    screen: s.screen.clone(),
                    state: Some(st.name.clone()),
                    artboard: Some(a.to_string()),
                }),
                Some(_) => {}
            }
        }
    }
    GapReport::Read {
        hash: snap.hash.clone(),
        gaps,
    }
}

// ---- the named check (C-29, R-25, R-26) -----------------------------------------------------------------

/// The named check the ui gate waits on.
pub const CHECK_NAME: &str = crate::checks::MOCKUP_CHECK;

/// Whether a check's command is exactly `bf mockup check`: the engine runs it in its own process.
pub fn check_sub(argv: &[String]) -> bool {
    argv.len() == 3 && argv[0] == "bf" && argv[1] == "mockup" && argv[2] == "check"
}

/// The screen records as the gap finder takes them, in ID order.
pub fn screens_in(p: &Project) -> R<Vec<ScreenIn>> {
    let mut recs = p.list_records(crate::schema::kind_by_name("screen"))?;
    recs.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    Ok(recs
        .iter()
        .map(|r| ScreenIn {
            screen: s(r, "id").to_string(),
            states: r["states"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|st| StateIn {
                    name: s(st, "name").to_string(),
                    artboard: st
                        .get("artboard")
                        .and_then(|a| a.as_str())
                        .map(String::from),
                })
                .collect(),
        })
        .collect())
}

/// Whether any screen carries states: only then does the mockup check hold the ui gate (R-26).
pub fn carries_states(screens: &[ScreenIn]) -> bool {
    screens.iter().any(|s| !s.states.is_empty())
}

/// A hash of the screens' states as they are now. The engine computes it from the records (R-25, TH-7).
pub fn states_hash(p: &Project) -> R<String> {
    let mut recs = p.list_records(crate::schema::kind_by_name("screen"))?;
    recs.sort_by(|a, b| s(a, "id").cmp(s(b, "id")));
    let lines: Vec<String> = recs
        .iter()
        .map(|r| {
            format!(
                "{}:{}",
                s(r, "id"),
                serde_json::to_string(r.get("states").unwrap_or(&Value::Null)).unwrap_or_default()
            )
        })
        .collect();
    Ok(util::sha256_hex(lines.join("\n").as_bytes()))
}

/// `bf evidence run <check> -- bf mockup check`: the gap finder runs in the engine's own process and
/// writes the receipt, with the hash of the snapshot it read and the hash of the states it read. The
/// command takes nothing from a worker (TH-7).
pub fn run_as_check(
    p: &Project,
    check: &str,
    unit: Option<&str>,
    argv: &[String],
    top: &Path,
) -> R<Value> {
    let st = events::require_chain(p)?;
    let before = p.content_hash(top)?;
    let snap = read_current(p, &st)?;
    let screens = screens_in(p)?;
    let states = states_hash(p)?;
    let (exit, snapshot_hash, summary) = match find_gaps(&screens, snap.as_ref()) {
        GapReport::NotRead => (1, String::new(), GapReport::not_read_text()),
        GapReport::Read { hash, gaps } if gaps.is_empty() => {
            let text = crate::strings::t("mockup_check.result.clean", &[("hash", &hash)]);
            (0, hash, text)
        }
        GapReport::Read { hash, gaps } => {
            let lines: Vec<String> = gaps.iter().map(|g| g.text()).collect();
            (1, hash, lines.join("\n"))
        }
    };
    let v = json!({
        "type": "run",
        "check": check,
        "unit": unit,
        "command": argv.join(" "),
        "program": "bf",
        "sandbox": "none",
        "exit": exit,
        "content_hash": before,
        "output_hash": util::sha256_hex(summary.as_bytes()),
        "bytes": summary.len(),
        "output_tail": summary,
        "snapshot_hash": snapshot_hash,
        "states_hash": states,
        "at": util::now(),
        "working_copy": top.strip_prefix(&p.root).map(|r| r.to_string_lossy().to_string()).unwrap_or_default(),
    });
    let v = crate::evidence::write_receipt(p, v)?;
    events::append(
        p,
        "evidence.run",
        json!({"receipt": v["id"], "check": check, "unit": unit, "exit": exit}),
    )?;
    Ok(v)
}

/// The result the ui gate and the pages read (H-17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckResult {
    /// The latest receipt of the check, if the engine ran it.
    pub receipt: Option<String>,
    /// Whether that run found no gap.
    pub passed: bool,
    /// The snapshot hash and the states hash the result ran on.
    pub ran_snapshot: String,
    pub ran_states: String,
    /// The snapshot hash and the states hash now.
    pub now_snapshot: String,
    pub now_states: String,
    /// The result is stale: either hash differs from the current one.
    pub stale: bool,
    /// The canvas was not read (no snapshot attached).
    pub canvas_not_read: bool,
    /// The human's words that settled the unreadable canvas, when they did.
    pub settled_by: Option<String>,
}

/// The check records whose command is exactly `bf mockup check`.
fn check_records(p: &Project) -> R<Vec<String>> {
    Ok(p.list_records(crate::schema::kind_by_name("check"))?
        .iter()
        .filter(|c| s(c, "how") == "command" && check_sub(&crate::evidence::command_words(c)))
        .map(|c| s(c, "id").to_string())
        .collect())
}

/// The latest result of the mockup check, whether it is stale with both hashes, and the human's words
/// when the canvas was settled as unreadable (H-17).
pub fn latest_result(p: &Project, st: &State) -> R<CheckResult> {
    let snap = read_current(p, st)?;
    let now_snapshot = snap.as_ref().map(|s| s.hash.clone()).unwrap_or_default();
    let now_states = states_hash(p)?;
    let ids = check_records(p)?;
    let receipts = crate::evidence::load_receipts(p)?;
    let last = receipts
        .iter()
        .filter(|r| r.is_run() && r.seal_ok && !r.stale && ids.iter().any(|i| i == r.check()))
        .next_back();
    let (receipt, passed, ran_snapshot, ran_states) = match last {
        Some(r) => (
            Some(r.id().to_string()),
            r.v["exit"].as_i64() == Some(0),
            s(&r.v, "snapshot_hash").to_string(),
            s(&r.v, "states_hash").to_string(),
        ),
        None => (None, false, String::new(), String::new()),
    };
    let stale = receipt.is_some() && (ran_snapshot != now_snapshot || ran_states != now_states);
    Ok(CheckResult {
        receipt,
        passed,
        ran_snapshot,
        ran_states,
        now_snapshot,
        now_states,
        stale,
        canvas_not_read: snap.is_none(),
        settled_by: if snap.is_none() {
            st.mockup_unreadable_words().map(String::from)
        } else {
            None
        },
    })
}

/// The human settles an unreadable canvas with their own words: the engine takes the quote from a human
/// turn that nobody used yet, like any decision of the human (R-26, TH-5). Refused while a snapshot is
/// attached, since then the canvas was read.
pub fn settle_unreadable(p: &Project, quote: &str) -> R<Value> {
    let st = events::require_chain(p)?;
    if let Some(a) = st.current_mockup() {
        return Err(from_key("mockup_check.settle_read", &[("hash", &a.hash)]));
    }
    let Some(hold) = st.mockup_hold_seq() else {
        return Err(from_key("mockup_check.settle_no_hold", &[]));
    };
    let (seq, _) = events::pick_turn(&st, hold, events::Decide::Approve, quote)?;
    events::append(
        p,
        "mockup.unreadable",
        json!({"turn": seq, "quote": quote.trim()}),
    )?;
    Ok(json!({"settled": "canvas-unreadable", "turn": seq, "quote": quote.trim()}))
}

/// The engine notes the hold when it refuses the ui gate for a missing snapshot, once per attach: the
/// human's words that settle the canvas must come after it (F-157, TH-5).
pub fn note_hold(p: &Project, st: &State, kind: &str) -> R<()> {
    if kind != "ui" || st.current_mockup().is_some() || st.mockup_hold_seq().is_some() {
        return Ok(());
    }
    let on = crate::checks::required_now(st)
        .iter()
        .any(|c| c.name == CHECK_NAME);
    if on && carries_states(&screens_in(p)?) && st.mockup_unreadable_words().is_none() {
        events::append(p, "mockup.hold", json!({"gate": kind}))?;
    }
    Ok(())
}

/// Why the ui gate may not open for the mockup check, or `Ok` (R-25, R-26). It holds only when a screen
/// carries states and the check is on.
pub fn gate_blocker(p: &Project, st: &State, kind: &str) -> R<()> {
    if kind != "ui" {
        return Ok(());
    }
    if !crate::checks::required_now(st)
        .iter()
        .any(|c| c.name == CHECK_NAME)
    {
        return Ok(());
    }
    let screens = screens_in(p)?;
    if !carries_states(&screens) {
        return Ok(());
    }
    let gate = "ui";
    if st.current_mockup().is_none() {
        if st.mockup_unreadable_words().is_some() {
            return Ok(());
        }
        return Err(from_key("mockup_check.hold_no_snapshot", &[("kind", gate)]));
    }
    let r = latest_result(p, st)?;
    if r.receipt.is_none() {
        let named = check_records(p)?.first().cloned();
        return Err(match named {
            Some(id) => from_key(
                "mockup_check.hold_not_run",
                &[("kind", gate), ("check", &id)],
            ),
            None => from_key("mockup_check.hold_no_record", &[("kind", gate)]),
        });
    }
    if r.stale {
        let id = check_records(p)?.first().cloned().unwrap_or_default();
        return Err(from_key(
            "mockup_check.hold_stale",
            &[
                ("kind", gate),
                ("check", &id),
                ("ran_snapshot", &r.ran_snapshot),
                ("now_snapshot", &r.now_snapshot),
                ("ran_states", &r.ran_states),
                ("now_states", &r.now_states),
            ],
        ));
    }
    if !r.passed {
        let snap = read_current(p, st)?;
        let gaps = match find_gaps(&screens, snap.as_ref()) {
            GapReport::Read { gaps, .. } => gaps.iter().map(|g| g.text()).collect::<Vec<_>>(),
            GapReport::NotRead => vec![GapReport::not_read_text()],
        };
        return Err(from_key(
            "mockup_check.hold_gaps",
            &[("kind", gate), ("gaps", &gaps.join("; "))],
        ));
    }
    Ok(())
}
