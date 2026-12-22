//! The generation counters of C-49 (D-232): `inputs.gen` of an intent's and of the workspace's state
//! folder, and the intent's `receipts.gen`. Each holds one number. A writer of an input moves the
//! counter after its own write, never before, so a kill between the two leaves the counter behind the
//! files and never ahead of them; a reader that sees the counter unchanged knows no input was written
//! since it last looked.

use crate::store::Project;
use crate::util;
use std::io;
use std::path::{Path, PathBuf};

/// The file of the record generation of the intent in hand.
pub fn inputs_path(p: &Project) -> PathBuf {
    p.intent_state_file("inputs.gen")
}

/// The file of the record generation of the workspace.
pub fn workspace_inputs_path(p: &Project) -> PathBuf {
    p.state_dir().join("inputs.gen")
}

/// The file of the receipt generation of the intent in hand.
pub fn receipts_path(p: &Project) -> PathBuf {
    p.intent_state_file("receipts.gen")
}

/// The number a counter file holds; a file missing or unreadable holds 0.
pub fn read_at(path: &Path) -> u64 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// Write the number plus one, by rename. Call it only after the input's own write. The read and the
/// rename are one step under an OS file lock on a sibling file, which the system lets go when its
/// holder dies, so two writers never set the counter back to a number a reader has already seen.
pub fn move_at(path: &Path) -> io::Result<u64> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("gen.lock"))?;
    lock.lock()?;
    let next = read_at(path).saturating_add(1);
    util::atomic_write(path, next.to_string().as_bytes())?;
    Ok(next)
}

pub fn inputs(p: &Project) -> u64 {
    read_at(&inputs_path(p))
}

pub fn workspace_inputs(p: &Project) -> u64 {
    read_at(&workspace_inputs_path(p))
}

pub fn receipts(p: &Project) -> u64 {
    read_at(&receipts_path(p))
}

pub fn move_inputs(p: &Project) -> io::Result<u64> {
    move_at(&inputs_path(p))
}

pub fn move_workspace_inputs(p: &Project) -> io::Result<u64> {
    move_at(&workspace_inputs_path(p))
}

pub fn move_receipts(p: &Project) -> io::Result<u64> {
    move_at(&receipts_path(p))
}

/// The counters whose move failed after the write they follow: the file is in place and the counter is
/// behind it, which no reader takes for a change it missed, so the write is no failure. The end of the
/// command tries each again (`events::after_command`).
static DUE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Move the counter at `path` after a write that is already durable. A move that fails keeps the path in
/// the due list and is reported apart from the write, by `settle_due`.
pub fn move_or_leave_due(path: &Path) {
    if move_at(path).is_err() {
        let mut due = DUE.lock().unwrap_or_else(|e| e.into_inner());
        if !due.iter().any(|d| d == path) {
            due.push(path.to_path_buf());
        }
    }
}

/// Try every due move again. A move that works leaves the list; one that fails stays, and the first
/// error is returned.
pub fn settle_due() -> io::Result<()> {
    let due: Vec<PathBuf> = std::mem::take(&mut *DUE.lock().unwrap_or_else(|e| e.into_inner()));
    let mut first: io::Result<()> = Ok(());
    let mut left = Vec::new();
    for path in due {
        if let Err(e) = move_at(&path) {
            if first.is_ok() {
                first = Err(e);
            }
            left.push(path);
        }
    }
    if !left.is_empty() {
        let mut due = DUE.lock().unwrap_or_else(|e| e.into_inner());
        for path in left {
            if !due.contains(&path) {
                due.push(path);
            }
        }
    }
    first
}
