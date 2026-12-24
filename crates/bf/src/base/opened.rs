//! The files that a hook opens. The test build notes each, so that a test can count them.

use std::path::Path;
#[cfg(feature = "test_seam")]
use std::path::PathBuf;

#[cfg(feature = "test_seam")]
static OPENED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// A text file read by the hook. In the test build every file that was opened is noted, so a test can
/// count them (T-2).
pub fn read_counted(path: &Path) -> std::io::Result<String> {
    let r = crate::missing::read_to_string(path);
    if r.is_ok() {
        note_opened(path);
    }
    r
}

#[cfg(feature = "test_seam")]
pub(crate) fn note_opened(path: &Path) {
    if let Ok(mut o) = OPENED.lock() {
        o.push(path.to_path_buf());
    }
}

#[cfg(not(feature = "test_seam"))]
pub(crate) fn note_opened(_: &Path) {}

/// The files the hook has read so far in this process (test seam build only).
#[cfg(feature = "test_seam")]
pub fn opened_files() -> Vec<PathBuf> {
    OPENED.lock().map(|o| o.clone()).unwrap_or_default()
}
