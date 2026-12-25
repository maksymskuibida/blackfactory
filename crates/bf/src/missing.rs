//! What one guard call learned is not there.
//!
//! A line may name many paths below a folder that does not exist, and each is looked up several times. A
//! lookup can be slow (a folder served by an automounter), so within one call a path that had no entry is
//! remembered, and it and everything below it is taken as missing without another lookup. Only "not found"
//! from a lookup that follows no link is remembered: an error of another kind says nothing, and a link
//! that leads nowhere is there all the same. Off outside a guard call, where every lookup is the disk's.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

thread_local! {
    static MISSING: RefCell<Option<HashSet<PathBuf>>> = const { RefCell::new(None) };
}

/// Every lookup that reached the disk, for the unit tests.
#[cfg(test)]
pub(crate) static LOOKED_UP: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Remember what is missing on this thread, from now on.
pub(crate) fn start() {
    MISSING.with(|m| *m.borrow_mut() = Some(HashSet::new()));
}

/// Forget it, before the thread writes anything.
pub(crate) fn stop() {
    MISSING.with(|m| *m.borrow_mut() = None);
}

/// Whether the path or a folder above it is remembered. The folders above are looked up one by one, so the cost
/// does not grow with the number of paths a line names.
fn known(p: &Path) -> bool {
    let known = MISSING.with(|m| {
        m.borrow()
            .as_ref()
            .is_some_and(|m| p.ancestors().any(|at| m.contains(at)))
    });
    #[cfg(test)]
    if !known {
        if let Ok(mut l) = LOOKED_UP.lock() {
            l.push(p.to_path_buf());
        }
    }
    known
}

fn not_found<T>() -> io::Result<T> {
    Err(io::ErrorKind::NotFound.into())
}

pub(crate) fn symlink_metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    let p = p.as_ref();
    if known(p) {
        return not_found();
    }
    let r = fs::symlink_metadata(p);
    if r.as_ref()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        MISSING.with(|m| {
            if let Some(m) = m.borrow_mut().as_mut() {
                m.insert(p.to_path_buf());
            }
        });
    }
    r
}

pub(crate) fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    let p = p.as_ref();
    if known(p) {
        return not_found();
    }
    fs::canonicalize(p)
}

pub(crate) fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> {
    let p = p.as_ref();
    if known(p) {
        return not_found();
    }
    fs::read_to_string(p)
}

pub(crate) fn is_file(p: impl AsRef<Path>) -> bool {
    let p = p.as_ref();
    !known(p) && p.is_file()
}

pub(crate) fn is_dir(p: impl AsRef<Path>) -> bool {
    let p = p.as_ref();
    !known(p) && p.is_dir()
}

pub(crate) fn exists(p: impl AsRef<Path>) -> bool {
    let p = p.as_ref();
    !known(p) && p.exists()
}
