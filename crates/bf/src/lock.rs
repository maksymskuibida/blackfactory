//! The project-wide engine lock. Commands that change a checkpoint's working copy (landing, closing,
//! syncing, starting a unit) hold it for their whole git work, so two of them never run together.
//! A second one waits its turn, up to a set time, and is refused cleanly only when that time passes.

use crate::refusal::{err, refuse, R};
use crate::store::Project;
use std::fs;

/// Held until dropped; the operating system frees it if the process dies.
pub struct EngineLock {
    _file: fs::File,
}

/// How long a command waits for the lock before it is refused, in milliseconds. The default is
/// three minutes; `BF_LOCK_WAIT_MS` shortens or lengthens it (the tests use it).
fn wait_ms() -> u64 {
    std::env::var("BF_LOCK_WAIT_MS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(180_000)
}

fn take(p: &Project, name: &str, what: &str, ms: u64) -> R<EngineLock> {
    take_at(p.dot_bf().join(name), what, ms)
}

fn take_at(path: std::path::PathBuf, what: &str, ms: u64) -> R<EngineLock> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    let start = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(EngineLock { _file: file }),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed().as_millis() as u64 >= ms {
                    return Err(refuse(
                        what.to_string(),
                        "another engine command is running and did not finish in time",
                        &["Wait for it to finish, then run this command again."],
                        "The command runs on its own.",
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(err(format!("cannot lock the engine: {e}")));
            }
        }
    }
}

/// Take the lock, waiting for it up to the set time; refuse cleanly when the time passes. The
/// operating system frees the lock if its holder dies, so waiting cannot hang on a crash.
pub fn engine(p: &Project, what: &str) -> R<EngineLock> {
    take(p, "engine.lock", what, wait_ms())
}

/// A short lock around a read and write of the role-token file, so two writers cannot lose each
/// other's change.
pub fn tokens(p: &Project) -> R<EngineLock> {
    take(
        p,
        "tokens.lock",
        "change the role tokens",
        wait_ms().max(10_000),
    )
}

/// A lock around the whole report on one unit, from the taken check to the last write, so two identical
/// reports sent at once never run together (R-34). A second one waits its turn and then finds the first taken.
pub fn unit_report(p: &Project, unit: &str) -> R<EngineLock> {
    take_at(
        p.intent_lock_path(&format!("unit-report-{}.lock", turn_stem(unit))),
        &crate::strings::t("report.lock.subject_unit", &[("unit", unit)]),
        wait_ms(),
    )
}

/// The mark the engine writes in the intent's folder before it makes a checkpoint branch, naming the
/// branch, so a start cut between the branch and its working copy still knows the branch is its own.
fn branch_mark_path(p: &Project, branch: &str) -> std::path::PathBuf {
    p.intent_lock_path(&format!("branch-made-{}.mark", turn_stem(branch)))
}

/// Record that the engine of this intent is about to make `branch`.
pub fn branch_made(p: &Project, branch: &str) -> R<()> {
    let path = branch_mark_path(p, branch);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, branch)?;
    Ok(())
}

/// Whether this intent's engine recorded that it made `branch`.
pub fn branch_is_made(p: &Project, branch: &str) -> bool {
    fs::read_to_string(branch_mark_path(p, branch))
        .map(|t| t.trim() == branch)
        .unwrap_or(false)
}

/// The file name of a checkpoint's turn lock and mark: the checkpoint's ID with every character that is
/// no letter, digit, `-` or `_` made a `_`.
fn turn_stem(k: &str) -> String {
    k.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Open the lock of a checkpoint's landing turn for a test or a take, creating the file.
fn turn_file(p: &Project, k: &str) -> R<fs::File> {
    fs::create_dir_all(p.dot_bf())?;
    Ok(fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(p.dot_bf().join(format!("land-{}.lock", turn_stem(k))))?)
}

/// Take the lock that holds a checkpoint's landing turn, without waiting: `None` when a turn of that
/// checkpoint is running. The operating system frees it if the process dies.
pub fn turn(p: &Project, k: &str) -> R<Option<EngineLock>> {
    let file = turn_file(p, k)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(EngineLock { _file: file })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(err(crate::strings::t(
            "land_merge.lock.error",
            &[("e", &e.to_string())],
        ))),
    }
}

/// Whether a landing turn of the checkpoint is running now: one test of its lock.
pub fn turn_open(p: &Project, k: &str) -> bool {
    match turn_file(p, k) {
        Ok(file) => matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)),
        Err(_) => false,
    }
}

/// The mark a turn writes beside its lock file before its first merge: the commit each repository's
/// checkpoint branch stands on and the units of the turn.
pub fn turn_mark(p: &Project, k: &str) -> std::path::PathBuf {
    p.dot_bf().join(format!("land-{}.mark", turn_stem(k)))
}

/// Held while a report runs checks (R-34): `bf status` and `bf next` read it to say the report is being
/// taken. The operating system frees the lock if the process dies, and the check's name goes with it.
pub struct Taking {
    _lock: EngineLock,
    note: std::path::PathBuf,
}

/// Set while this process holds a `Taking` guard: the note is written only then.
static TAKING_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Drop for Taking {
    fn drop(&mut self) {
        TAKING_HELD.store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = fs::remove_file(&self.note);
    }
}

fn taking_lock_path(p: &Project, id: &str) -> std::path::PathBuf {
    p.intent_lock_path(&format!("report-{}.lock", turn_stem(id)))
}

fn taking_note_path(p: &Project, id: &str) -> std::path::PathBuf {
    p.intent_lock_path(&format!("report-{}.check", turn_stem(id)))
}

/// Mark the report of `id` as being taken; `None` when another report of it already is.
pub fn taking(p: &Project, id: &str) -> R<Option<Taking>> {
    let lock_path = taking_lock_path(p, id);
    if let Some(dir) = lock_path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path)?;
    match file.try_lock() {
        Ok(()) => {
            TAKING_HELD.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(Some(Taking {
                _lock: EngineLock { _file: file },
                note: taking_note_path(p, id),
            }))
        }
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(err(crate::strings::t(
            "report.lock.cannot",
            &[("e", &e.to_string())],
        ))),
    }
}

/// Say which check the report of `id` runs now. Does nothing unless this process holds the report's mark.
pub fn taking_check(p: &Project, id: &str, check: &str) {
    if TAKING_HELD.load(std::sync::atomic::Ordering::SeqCst) && taking_lock_path(p, id).exists() {
        let _ = fs::write(taking_note_path(p, id), check);
    }
}

/// The check the report of `id` runs now, when a report of it is being taken: one test of its lock.
pub fn taking_open(p: &Project, id: &str) -> Option<String> {
    let file = fs::OpenOptions::new()
        .write(true)
        .open(taking_lock_path(p, id))
        .ok()?;
    match file.try_lock() {
        Err(fs::TryLockError::WouldBlock) => {
            Some(fs::read_to_string(taking_note_path(p, id)).unwrap_or_default())
        }
        _ => None,
    }
}
