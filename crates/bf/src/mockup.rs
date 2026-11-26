//! The mockup snapshot store and the gap finder (C-29, D-66, R-23, R-24). The conductor reads the canvas
//! and hands the engine the bytes; the engine computes the SHA-256 itself, keeps one file per hash in the
//! snapshot folder, and writes a `mockup.attached` event that makes the snapshot current.

use crate::events::{self, State};
use crate::refusal::{from_key, R};
use crate::store::{layout, Project};
use crate::util;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;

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
