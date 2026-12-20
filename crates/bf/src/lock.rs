//! The project-wide engine lock. Commands that change a checkpoint's working copy (landing, closing,
//! syncing, starting a unit) hold it for their whole git work, so two of them never run together.
//! A second one waits its turn, up to a set time, and is refused cleanly only when that time passes.

use crate::refusal::{err, R};
use crate::store::Project;
use crate::strings;
use std::fs;

pub mod guards;
pub mod raw;

/// The rank of a lock in the one order of D-50: the step locks, the intent's engine lock, the repository locks by
/// name, the workspace lock, the intent's log lock. A command takes the locks it needs in this order
/// and never the other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// The step locks (D-244): `rotation`, `turn` and `unit_report`, taken bare at the start of a step,
    /// before the engine lock. A thread holds at most one of them.
    Step = 0,
    Engine = 1,
    Repo = 2,
    Workspace = 3,
    Log = 4,
}

type HeldList = std::cell::RefCell<Vec<(Rank, String, usize, bool)>>;

thread_local! {
    /// The locks this thread holds, with how many times each was taken: a lock taken again by the
    /// thread that holds it is the same hold (no second file lock, which would wait for itself).
    static HELD: HeldList = const { std::cell::RefCell::new(Vec::new()) };
}

/// What a lock file holds about its holder, as data (TH-11): the process, the command, the space and
/// the intent. It is printed in no line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holder {
    pub pid: u32,
    pub command: String,
    pub space: String,
    pub intent: String,
}

/// A lock as it stands now: whether it is held, the stored holder, and whether a living process
/// of that pid is there (a held lock whose file names no living process is held by no engine command).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldLock {
    pub path: std::path::PathBuf,
    pub held: bool,
    pub holder: Option<Holder>,
    pub engine_command: bool,
}

/// Held until dropped; the operating system frees it if the process dies. A lock with a holder
/// empties the holder when it is let go.
pub struct EngineLock {
    _file: Option<fs::File>,
    rank: Option<(Rank, String)>,
    wrote_holder: bool,
}

impl EngineLock {
    fn bare(file: fs::File) -> EngineLock {
        EngineLock {
            _file: Some(file),
            rank: None,
            wrote_holder: false,
        }
    }
}

impl Drop for EngineLock {
    fn drop(&mut self) {
        if self.wrote_holder {
            if let Some(f) = &self._file {
                let _ = f.set_len(0);
            }
        }
        if let Some((r, name)) = self.rank.take() {
            HELD.with(|h| {
                let mut h = h.borrow_mut();
                if let Some(i) = h.iter().rposition(|(rr, n, _, _)| *rr == r && *n == name) {
                    if h[i].2 > 1 {
                        h[i].2 -= 1;
                    } else {
                        h.remove(i);
                    }
                }
            });
        }
    }
}

/// How long a command waits for the lock before it is refused, in milliseconds. The default is
/// three minutes; `BF_LOCK_WAIT_MS` shortens or lengthens it (the tests use it).
fn wait_ms() -> u64 {
    let asked = std::env::var("BF_LOCK_WAIT_MS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(180_000);
    match *WAIT_END.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(end) => asked.min(
            end.saturating_duration_since(std::time::Instant::now())
                .as_millis() as u64,
        ),
        None => asked,
    }
}

/// The end of the time every lock wait of this process shares, while a cap is held.
static WAIT_END: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A cap on the lock waits of this process while it lives. A hook runs under a time limit of its own
/// (5 s for the prompt hook), and a wait of three minutes would have the harness kill it with its work
/// undone, so a hook takes the cap first: all the locks it takes, whichever module takes them and on
/// whichever thread, wait together at most `ms` from now, and a wait that finds the time spent is refused
/// as any wait is. A cap taken under another keeps the earlier of the two ends.
pub struct WaitCap(Option<std::time::Instant>);

pub fn cap_wait(ms: u64) -> WaitCap {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut held = WAIT_END.lock().unwrap_or_else(|e| e.into_inner());
    let before = *held;
    *held = Some(before.map_or(end, |b| b.min(end)));
    WaitCap(before)
}

impl Drop for WaitCap {
    fn drop(&mut self) {
        *WAIT_END.lock().unwrap_or_else(|e| e.into_inner()) = self.0;
    }
}

/// The wait of a hook for all its locks together, in milliseconds: a part of the prompt hook's limit, which
/// comes from one place (`turn_spool::PROMPT_HOOK_TIMEOUT_S`). The message is written before any lock is
/// waited for; the steps after it wait within this.
pub const HOOK_WAIT_MS: u64 = crate::turn_spool::HOOK_WAIT_MS;

fn take(p: &Project, name: &str, what: &str, ms: u64) -> R<EngineLock> {
    take_at(p.engine_lock_file(name), what, ms)
}

fn open_lock_file(path: &std::path::Path) -> R<fs::File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    Ok(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?)
}

fn take_at(path: std::path::PathBuf, what: &str, ms: u64) -> R<EngineLock> {
    let file = open_lock_file(&path)?;
    wait_for(&file, false, what, ms)?;
    Ok(EngineLock::bare(file))
}

fn waited_out(what: &str) -> crate::refusal::Fail {
    crate::refusal::refuse_owned(
        what.to_string(),
        crate::strings::t("lock.wait.because", &[]),
        vec![crate::strings::t("lock.wait.do_this.1", &[])],
        crate::strings::t("lock.wait.worked_when", &[]),
    )
}

/// Wait for the file lock up to `ms`, then refuse with today's refusal (no line about the holder).
fn wait_for(file: &fs::File, shared: bool, what: &str, ms: u64) -> R<()> {
    let start = std::time::Instant::now();
    loop {
        let r = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match r {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed().as_millis() as u64 >= ms {
                    return Err(waited_out(what));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(err(crate::strings::t(
                    "lock.wait.error",
                    &[("e", &e.to_string())],
                )));
            }
        }
    }
}

/// The command of this process as data for a lock file: the first words that are no flag.
fn command_words() -> String {
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_holder(file: &fs::File, p: &Project) {
    use std::io::{Seek, Write};
    let v = serde_json::json!({
        "pid": std::process::id(),
        "command": command_words(),
        "space": p.space(),
        "intent": p.intent(),
    });
    let mut f = file;
    let _ = file.set_len(0);
    let _ = f.seek(std::io::SeekFrom::Start(0));
    let _ = f.write_all(v.to_string().as_bytes());
}

/// The one function that reads a lock file's holder: `None` for an empty or unreadable file.
pub fn read_holder(path: &std::path::Path) -> Option<Holder> {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    Some(Holder {
        pid: v["pid"].as_u64()? as u32,
        command: v["command"].as_str().unwrap_or("").to_string(),
        space: v["space"].as_str().unwrap_or("").to_string(),
        intent: v["intent"].as_str().unwrap_or("").to_string(),
    })
}

fn process_lives(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // Signal 0 only asks whether the process is there.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// One try, no wait: whether a lock file is held now, by whom it says, and whether that process lives.
pub fn inspect(path: &std::path::Path) -> HeldLock {
    let held = match fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(f) => match f.try_lock() {
            Ok(()) => {
                let _ = f.unlock();
                false
            }
            Err(fs::TryLockError::WouldBlock) => true,
            Err(_) => false,
        },
        Err(_) => false,
    };
    let holder = if held { read_holder(path) } else { None };
    let engine_command = holder
        .as_ref()
        .map(|h| process_lives(h.pid))
        .unwrap_or(false);
    HeldLock {
        path: path.to_path_buf(),
        held,
        holder,
        engine_command,
    }
}

/// The leaf locks of the state folder.
const STATE_LEAVES: [&str; 2] = ["sessions.lock", "marked.lock"];

/// Every lock of the workspace that exists as a file, each with its holder (D-50, TH-11): the
/// engine and log lock of every intent, the repository locks and the workspace lock. Given as data
/// to `bf doctor --json`; no line of the terminal names a holder.
pub fn held(p: &Project) -> Vec<HeldLock> {
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if let Ok(q) = p.clone().with_intent(&space, &intent) {
            paths.push(q.engine_lock_file("engine.lock"));
            paths.push(q.engine_lock_file("log.lock"));
        }
    }
    paths.push(p.workspace_lock_path("locks/workspace.lock"));
    for f in STATE_LEAVES {
        paths.push(p.state_dir().join(f));
    }
    if let Ok(d) = fs::read_dir(p.workspace_lock_path("locks")) {
        for e in d.flatten() {
            let path = e.path();
            if path.extension().map(|x| x == "lock").unwrap_or(false) && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
        .into_iter()
        .filter(|x| x.is_file())
        .map(|x| inspect(&x))
        .collect()
}

/// Take a lock of the one order. A lock this thread holds is taken again as the same hold; a lock
/// that ranks below one held is refused, because a command never takes the locks the other way.
fn ordered(
    p: &Project,
    rank: Rank,
    path: std::path::PathBuf,
    what: &str,
    shared: bool,
) -> R<EngineLock> {
    ordered_ex(p, rank, path, what, shared, false)?.ok_or_else(|| waited_out(what))
}

/// The one body of `ordered`. With `nowait` a lock held by another process is `None` at once, with
/// nothing registered; otherwise it waits the set time and is refused when the time passes.
fn ordered_ex(
    p: &Project,
    rank: Rank,
    path: std::path::PathBuf,
    what: &str,
    shared: bool,
    nowait: bool,
) -> R<Option<EngineLock>> {
    let name = path.to_string_lossy().to_string();
    let again = HELD.with(|h| {
        let mut h = h.borrow_mut();
        if let Some(e) = h.iter_mut().find(|(r, n, _, _)| *r == rank && *n == name) {
            if e.3 && !shared {
                // A shared hold is no exclusive one: the thread cannot raise it by taking it again.
                return Err(crate::refusal::from_key(
                    "lock.upgrade",
                    &[("taken", &format!("{rank:?}"))],
                ));
            }
            e.2 += 1;
            return Ok(true);
        }
        if let Some((r, n, _, _)) = h.iter().max_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1))) {
            // Repository locks go by name; the other ranks are one lock each of the intent in hand.
            let by_name = *r == Rank::Repo && rank == Rank::Repo && n.as_str() > name.as_str();
            // A second step lock of another name is refused whatever is held after the first.
            let second_step = rank == Rank::Step && h.iter().any(|(r, _, _, _)| *r == Rank::Step);
            if *r > rank || by_name || second_step {
                // A second step lock names the step lock held, not the highest rank held after it.
                let held = if second_step { Rank::Step } else { *r };
                return Err(crate::refusal::from_key(
                    "lock.order",
                    &[
                        ("taken", &format!("{rank:?}")),
                        ("held", &format!("{held:?}")),
                    ],
                ));
            }
        }
        Ok(false)
    })?;
    if again {
        return Ok(Some(EngineLock {
            _file: None,
            rank: Some((rank, name)),
            wrote_holder: false,
        }));
    }
    // A read makes no lock file: where none exists yet, no append has ever run there.
    if shared && !path.exists() {
        return Ok(Some(EngineLock {
            _file: None,
            rank: None,
            wrote_holder: false,
        }));
    }
    let file = open_lock_file(&path)?;
    if nowait {
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(e)) => {
                return Err(err(crate::strings::t(
                    "land_merge.lock.error",
                    &[("e", &e.to_string())],
                )));
            }
        }
    } else {
        wait_for(&file, shared, what, wait_ms())?;
    }
    if !shared {
        write_holder(&file, p);
    }
    HELD.with(|h| h.borrow_mut().push((rank, name.clone(), 1, shared)));
    Ok(Some(EngineLock {
        _file: Some(file),
        rank: Some((rank, name)),
        wrote_holder: !shared,
    }))
}

/// The step lock of a log's rotation (D-237, C-57): `rotate.lock` in the folder of the log's state, an
/// operating system file lock the system lets go when its holder dies, with the bounded wait, the
/// refusal and the holder note of every engine lock, ranked before the engine lock.
pub fn rotation(p: &Project, place: crate::events::Place, what: &str) -> R<EngineLock> {
    ordered(p, Rank::Step, rotation_path(p, place), what, false)
}

fn rotation_path(p: &Project, place: crate::events::Place) -> std::path::PathBuf {
    // A flat first intent keeps its state in the workspace's own folder, so the workspace log's lock
    // has a name of its own there.
    let name = match place {
        crate::events::Place::Intent => "rotate.lock",
        crate::events::Place::Workspace => "workspace.rotate.lock",
    };
    place.head_path(p).with_file_name(name)
}

/// Take the intent's engine lock, waiting for it up to the set time; refuse cleanly when the time
/// passes. The operating system frees the lock if its holder dies, so waiting cannot hang on a crash.
///
/// This form stays only until U-238 removes the thin forms; a new caller takes the guards of
/// `lock::guards`, which renew the context under the lock (D-244, F-724).
pub fn engine(p: &Project, what: &str) -> R<EngineLock> {
    ordered(
        p,
        Rank::Engine,
        p.engine_lock_file("engine.lock"),
        what,
        false,
    )
}

/// The lock of one code repository's git writes: a working copy added or removed, a branch made or
/// deleted, a merge onto the main branch and the note of the main branch. Held for one step only.
pub fn repo(p: &Project, repo: &str, what: &str) -> R<EngineLock> {
    ordered(p, Rank::Repo, p.repo_lock_path(repo), what, false)
}

/// Whether this thread holds the lock of some repository already. A caller that holds one has
/// serialised itself against the other intents for the repositories it named, and may not ask for
/// a repository that ranks before it (the order goes by name).
pub fn repo_held() -> bool {
    HELD.with(|h| h.borrow().iter().any(|(r, _, _, _)| *r == Rank::Repo))
}

/// The lock of the one file of the note of the main branch (D-55). It is a leaf: nothing else is taken
/// while it is held, so it never breaks the order of the other locks, and it serves a write of the
/// whole file from any intent, whichever repositories' locks the caller holds.
pub fn main_note_file(p: &Project, what: &str) -> R<EngineLock> {
    take_at(
        p.workspace_lock_path("locks/main-note.lock"),
        what,
        wait_ms(),
    )
}

/// A leaf lock of the state folder (the lock of the session files, the lock of the conductor list): it
/// waits as long as every other lock and is refused the same way, and it writes its holder like them.
/// The lock of the session files has no rank and the order is not checked for it: a decision that moves a
/// session already holds the workspace lock and the lock of the session's log (its `Said` holds them until
/// the move is written) when it takes it, and its body appends to the logs under the locks it takes
/// again; a tie with no decision takes it first. The conductor list's lock is taken inside the log's
/// lock and takes nothing after it.
pub fn state_leaf(p: &Project, file: &str, what: &str) -> R<EngineLock> {
    let dir = p.state_dir();
    fs::create_dir_all(&dir)?;
    let f = open_lock_file(&dir.join(file))?;
    wait_for(&f, false, what, wait_ms())?;
    write_holder(&f, p);
    Ok(EngineLock {
        _file: Some(f),
        rank: None,
        wrote_holder: true,
    })
}

/// The workspace lock: the workspace log and its head, the guard table, a session's choice, the
/// files of a space the engine writes, the registry. Held for one step only, never while a check runs.
///
/// This form stays only until U-238 removes the thin forms; a new caller takes the guards of
/// `lock::guards`, which renew the context under the lock (D-244, F-724).
pub fn workspace(p: &Project, what: &str) -> R<EngineLock> {
    ordered(
        p,
        Rank::Workspace,
        p.workspace_lock_path("locks/workspace.lock"),
        what,
        false,
    )
}

/// The lock of the intent's log, for an append and the change of its head.
///
/// This form stays only until U-238 removes the thin forms; a new caller takes the guards of
/// `lock::guards`, which renew the context under the lock (D-244, F-724).
pub fn intent_log(p: &Project, what: &str) -> R<EngineLock> {
    ordered(p, Rank::Log, p.engine_lock_file("log.lock"), what, false)
}

/// A short lock around a read and write of the role-token file, so two writers cannot lose each
/// other's change.
pub fn tokens(p: &Project) -> R<EngineLock> {
    take(
        p,
        "tokens.lock",
        &strings::t("sweep_core.lock.tokens.1", &[]),
        wait_ms().max(10_000),
    )
}

/// A lock around the whole report on one unit, from the taken check to the last write, so two identical
/// reports sent at once never run together (R-34). A second one waits its turn and then finds the first taken.
///
/// This form stays only until U-238 removes the thin forms; a new caller takes the guards of
/// `lock::guards`, which renew the context under the lock (D-244, F-724).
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

/// Remove the mark of `branch` once its working copy exists.
pub fn branch_mark_clear(p: &Project, branch: &str) {
    let _ = fs::remove_file(branch_mark_path(p, branch));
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
    let path = p.engine_lock_file(&format!("land-{}.lock", turn_stem(k)));
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    Ok(fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?)
}

/// Take the lock that holds a checkpoint's landing turn, without waiting: `None` when a turn of that
/// checkpoint is running. The operating system frees it if the process dies.
///
/// This form stays only until U-238 removes the thin forms; a new caller takes the guards of
/// `lock::guards`, which renew the context under the lock (D-244, F-724).
pub fn turn(p: &Project, k: &str) -> R<Option<EngineLock>> {
    let file = turn_file(p, k)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(EngineLock::bare(file))),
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
    p.engine_lock_file(&format!("land-{}.mark", turn_stem(k)))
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
                _lock: EngineLock::bare(file),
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

/// The path of the lock of a unit's report, for the rank-typed form.
fn unit_report_path(p: &Project, unit: &str) -> std::path::PathBuf {
    p.intent_lock_path(&format!("unit-report-{}.lock", turn_stem(unit)))
}

/// The path of the lock of a checkpoint's landing turn, for the rank-typed form.
fn turn_path(p: &Project, k: &str) -> std::path::PathBuf {
    p.engine_lock_file(&format!("land-{}.lock", turn_stem(k)))
}
