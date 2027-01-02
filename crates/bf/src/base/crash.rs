//! Named points at which a test ends the engine as a kill does: nothing after the point runs, no lock is let go in order
//! and no file is tidied. What was written stays with the system, so a loss of power is not what this shows.
//!
//! A test build that finds `BF_CRASH_AT=<what>.<step>` names the point on standard error and kills its own process
//! there. Any other build holds neither the variable nor a stop: `at` is empty and `write` is a plain write.
//!
//! - `log.before`, `log.half`, `log.written`, `log.tidied`: the lines of an append, up to the move of the head.
//! - `heal.kept`: a torn last line is copied away and not yet cut off.
//! - `seal.half`, `seal.ready`, `seal.moved`: the head of a log, which says how long the log is.
//! - `receipt.ran`, `receipt.half`, `receipt.ready`, `receipt.placed`, `receipt.written`: the receipt of a run.
//! - `line.half`: a line that is added to a file of lines other than a log.
//! - `<what>.half`, `<what>.ready`, `<what>.moved` of any file that `util::atomic_write_of` names.

use std::fs::File;
use std::io::{self, Write};

/// Ends the process here when the test named this point.
#[inline(always)]
pub fn at(_what: &str, _step: &str) {
    #[cfg(feature = "test_seam")]
    if is_named(_what, _step) {
        stop(_what, _step);
    }
}

/// Writes all `bytes`. At the point `<what>.half` only the first half reaches the file.
#[inline(always)]
pub fn write(f: &mut File, bytes: &[u8], _what: &str) -> io::Result<()> {
    #[cfg(feature = "test_seam")]
    if is_named(_what, "half") {
        f.write_all(&bytes[..bytes.len() / 2])?;
        stop(_what, "half");
    }
    f.write_all(bytes)
}

#[cfg(feature = "test_seam")]
fn is_named(what: &str, step: &str) -> bool {
    let named = std::env::var("BF_CRASH_AT").unwrap_or_default();
    named.split_once('.') == Some((what, step))
}

/// A signal that no handler sees, so no code of the engine runs after it.
#[cfg(feature = "test_seam")]
fn stop(what: &str, step: &str) -> ! {
    eprintln!("{what}.{step}");
    // SAFETY: both calls take plain numbers and touch no memory of this process.
    unsafe {
        libc::kill(libc::getpid(), libc::SIGKILL);
        libc::_exit(137)
    }
}
