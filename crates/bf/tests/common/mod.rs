#![allow(dead_code)]
//! Shared helpers for the integration tests: a temporary git project and the real `bf` binary.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| {
            panic!(
                "stdout is not JSON ({e}): {}\nstderr: {}",
                self.stdout, self.stderr
            )
        })
    }
    /// The data form of a list: the list under `items` of the object with the two context fields.
    /// An output that is not so wrapped fails the test.
    pub fn items(&self) -> serde_json::Value {
        let v = self.json();
        assert!(
            v.get("space").is_some() && v.get("intent").is_some() && v["items"].is_array(),
            "not a wrapped list: {}",
            self.stdout
        );
        v["items"].clone()
    }
    pub fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

pub struct Fx {
    _tmp: TempDir,
    scratch: TempDir,
    pub root: PathBuf,
    /// Base of the per-project state folders (the sealing key and the log head live below it).
    pub state_base: PathBuf,
    /// A copied lifecycle state's own transcript folder, inside the state's shared transcript root
    /// (see `Fx::state_copy`); None for every other fixture, whose transcripts lie beside the project.
    tr: Option<TempDir>,
    /// The place of a kept start (see `kept_start`), held until the folders above are removed. Last, since the
    /// fields are dropped in this order.
    slot: Option<std::sync::Arc<Flock>>,
}

/// An environment value that `Fx::bf_env` reads as "remove this variable from the call".
pub const UNSET_VARIABLE: &str = "\u{0}unset";

pub fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_bf")
}

/// A command of the engine's binary that does not depend on whether the test runs inside a live harness
/// session: the session's id is neither read from the harness's files (the account's home is an empty
/// fixture folder, by the one test seam) nor from the variables, as `Fx::bf_env` does. A test that wants
/// a session sets its variable after this call.
pub fn hermetic(mut c: Command) -> Command {
    let empty = std::env::temp_dir().join("bf-test-empty-account-home");
    let moved = std::env::temp_dir().join("bf-test-moved-home");
    fs::create_dir_all(&empty).unwrap();
    fs::create_dir_all(&moved).unwrap();
    c.env("BF_TEST_ACCOUNT_HOME", &empty)
        .env("HOME", &moved)
        .env("CLAUDE_CONFIG_DIR", &moved)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .env_remove(bf::key::VARIABLE);
    c
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// The fixture's sandbox switch: `All` writes `sandbox = true` into the fixture's policy, `Off` writes
/// `sandbox = false`. The plain constructors take it from `BF_TEST_SANDBOX` (see `sandbox_switch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    All,
    Off,
}

/// The switch the environment gives: `All` when `BF_TEST_SANDBOX` is `all`, `Off` otherwise. The one
/// place the variable is read.
pub fn sandbox_switch() -> Switch {
    if std::env::var("BF_TEST_SANDBOX").as_deref() == Ok("all") {
        Switch::All
    } else {
        Switch::Off
    }
}

/// Does `sandbox-exec` run here, from this test process? The same probe the engine runs, so an engine
/// started by the test sees the same answer. False on a system without it, and on macOS inside a
/// sandbox where a nested one does not start (a check the engine runs).
pub fn sandbox_probe() -> bool {
    cfg!(target_os = "macos")
        && Path::new("/usr/bin/sandbox-exec").exists()
        && Command::new("/usr/bin/sandbox-exec")
            .args([
                "-p",
                "(version 1)(allow default)(deny network*)",
                "/usr/bin/true",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
}

/// Run one passing command in the fixture as a verifier's receipt and give the receipt's `sandbox` value
/// (`sandbox-exec` or `none`). It runs in the project folder; in a workspace, whose main folder holds no
/// code, in its first repository.
pub fn receipt_sandbox(fx: &Fx) -> String {
    let p = fx.project();
    let dir = match p.repos.first() {
        Some(r) if fx.root.join("factory/workspace.toml").exists() => r.path.clone(),
        _ => fx.root.clone(),
    };
    let rc = free_run(&p, "sandbox-probe", &["true"], &dir);
    assert!(rc.passes(), "{}", rc.v);
    rc.v["sandbox"]
        .as_str()
        .unwrap_or_else(|| panic!("the receipt names no sandbox: {}", rc.v))
        .to_string()
}

/// The receipt of a command the engine runs under a free name, as it does for a verifier.
pub fn free_run(
    p: &bf::store::Project,
    name: &str,
    argv: &[&str],
    dir: &Path,
) -> bf::evidence::Receipt {
    let argv: Vec<String> = argv.iter().map(|x| x.to_string()).collect();
    let ask = bf::evidence::free::FreeRun {
        name,
        intent: "sandbox",
        verification: "V-1",
        repo: "main",
        argv: &argv,
        dir,
        made: None,
        by: "",
    };
    let v = bf::evidence::free::run(&mut bf::statecache::Cx::uncached(p), &ask).unwrap();
    bf::evidence::load_receipts(p)
        .unwrap()
        .into_iter()
        .find(|r| Some(r.id()) == v["id"].as_str())
        .unwrap_or_else(|| panic!("no receipt {}", v["id"]))
}

/// A check as the main session registered it, written straight into the log: what the engine refuses to register is for
/// the tests of `named_checks`. Nothing is written for one that stands with the same command already.
pub fn registered(p: &bf::store::Project, name: &str, argv: &[&str]) {
    let book = bf::state::checks::fold(&bf::events::load_log(p).unwrap().events);
    let repo = &p.repos[0].name;
    if book
        .standing()
        .any(|c| c.name == name && c.argv == argv && c.repo == *repo)
    {
        return;
    }
    let line = serde_json::json!({
        "name": name, "repo": repo, "argv": argv, "why": "A test runs it.", "by": "the-main-session", "files": {},
    });
    bf::context::record::append(p, "check.added", line).unwrap();
}

/// The same for a duty: gives the name of the check, which is made of the words of its command.
pub fn check_of(p: &bf::store::Project, command: &str) -> String {
    let argv: Vec<&str> = command.split(' ').collect();
    let plain = |w: &&str| w.chars().any(|c| c.is_ascii_alphanumeric());
    let name: Vec<&str> = argv
        .iter()
        .filter(|w| plain(w))
        .map(|w| w.trim_matches('-'))
        .collect();
    let name = name.join("-").to_lowercase();
    registered(p, &name, &argv);
    name
}

/// On macOS with `BF_TEST_SANDBOX_REQUIRE=1`, fail (never skip) unless the environment's switch is
/// `all`, the probe succeeds, and a check's receipt on `fx` says `sandbox-exec`. Without the variable,
/// or on another system, it asserts nothing.
pub fn require_sandbox_from_env(fx: &Fx) {
    if !cfg!(target_os = "macos") || std::env::var("BF_TEST_SANDBOX_REQUIRE").as_deref() != Ok("1")
    {
        return;
    }
    assert_eq!(
        sandbox_switch(),
        Switch::All,
        "BF_TEST_SANDBOX_REQUIRE=1 needs BF_TEST_SANDBOX=all"
    );
    assert!(
        sandbox_probe(),
        "BF_TEST_SANDBOX_REQUIRE=1: sandbox-exec does not start here, so the sandbox is not met"
    );
    let s = receipt_sandbox(fx);
    assert_eq!(
        s, "sandbox-exec",
        "BF_TEST_SANDBOX_REQUIRE=1: the check ran without the sandbox"
    );
}

// ---------------------------------------------------------------------------------------------------
// The template store: `Fx::new`, `Fx::with_checks`, `Fx::workspace` and their forms copy a
// project built once per key by a real `git init` and `bf init`, instead of running them every time.

/// The text of this file, hashed from memory into every template key.
const COMMON_TEXT: &str = include_str!("mod.rs");

/// The stand-in for the transcript root in the policy text a key is taken from: the real root names
/// the build folder, which differs for every build.
const TR_PLACEHOLDER: &str = "@TRANSCRIPT_ROOT@";

fn sha_hex(parts: &[&[u8]]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The `bf` binary's identity: its path, size, modification time and inode, read with one `stat`.
/// The binary itself is never read.
pub fn binary_identity() -> String {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(bin()).expect("stat the bf binary");
    format!(
        "{}|{}|{}.{}|{}",
        bin(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ino()
    )
}

/// What a template is made by: the constructor's kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `Fx::new`.
    New,
    /// `Fx::with_checks`: the same project under its own key.
    WithChecks,
    /// `Fx::workspace`: a workspace pointing at these sibling repositories.
    Workspace(Vec<String>),
}

impl Kind {
    fn name(&self) -> String {
        match self {
            Kind::New => "new".into(),
            Kind::WithChecks => "with_checks".into(),
            Kind::Workspace(r) => format!("workspace:{}", r.join(",")),
        }
    }
    fn top(&self) -> &'static str {
        match self {
            Kind::Workspace(_) => "ws",
            _ => "proj",
        }
    }
    /// The real build: today's `git init`, `bf init` and the constructor's own steps.
    fn build_real(&self, sw: Switch) -> Fx {
        let sandbox = sw == Switch::All;
        match self {
            Kind::New | Kind::WithChecks => Fx::build_with(&[], sandbox),
            Kind::Workspace(r) => {
                let repos: Vec<&str> = r.iter().map(|s| s.as_str()).collect();
                Fx::build_with(&repos, sandbox)
            }
        }
    }
}

/// An open lock file held with `flock`; dropping it releases the lock.
pub struct Flock(fs::File);

impl Flock {
    /// The lock held exclusive, or None when another holds it.
    fn take_free(path: &Path) -> Option<Flock> {
        use std::os::unix::io::AsRawFd;
        let mut open = fs::OpenOptions::new();
        let f = open
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path);
        let f = f.unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
        // SAFETY: the descriptor is open for the life of `f`.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Some(Flock(f));
        }
        let e = std::io::Error::last_os_error();
        assert_eq!(
            e.kind(),
            std::io::ErrorKind::WouldBlock,
            "flock {}: {e}",
            path.display()
        );
        None
    }

    fn take(path: &Path, exclusive: bool) -> Flock {
        use std::os::unix::io::AsRawFd;
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
        let op = if exclusive {
            libc::LOCK_EX
        } else {
            libc::LOCK_SH
        };
        loop {
            // SAFETY: the descriptor is open for the life of `f`.
            if unsafe { libc::flock(f.as_raw_fd(), op) } == 0 {
                break;
            }
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::Interrupted {
                panic!("flock {}: {e}", path.display());
            }
        }
        Flock(f)
    }
}

impl Drop for Flock {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        // SAFETY: the descriptor is still open.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

type Pause = Option<Box<dyn Fn()>>;

thread_local! {
    static COPY_PAUSE: std::cell::RefCell<Pause> = const { std::cell::RefCell::new(None) };
    static BUILD_PAUSE: std::cell::RefCell<Pause> = const { std::cell::RefCell::new(None) };
}

/// Test only: a pause this thread runs inside each copy out of the store, while the copy holds the
/// store lock.
pub fn set_copy_pause(p: Pause) {
    COPY_PAUSE.with(|c| *c.borrow_mut() = p);
}

/// Test only: a pause this thread runs inside each template build, after the real build and before
/// the template is put into the store.
pub fn set_build_pause(p: Pause) {
    BUILD_PAUSE.with(|c| *c.borrow_mut() = p);
}

fn run_pause(which: &'static std::thread::LocalKey<std::cell::RefCell<Pause>>) {
    which.with(|c| {
        if let Some(f) = c.borrow().as_ref() {
            f()
        }
    });
}

/// Copy a folder tree, keeping modes and links.
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap_or_else(|e| panic!("create {}: {e}", to.display()));
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let ft = e.file_type().unwrap();
        let dst = to.join(e.file_name());
        if ft.is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(e.path()).unwrap(), &dst).unwrap();
        } else if ft.is_dir() {
            copy_tree(&e.path(), &dst);
        } else if let Err(err) = fs::copy(e.path(), &dst) {
            // A lock file git removed while the tree was read is not part of the project.
            if err.kind() != std::io::ErrorKind::NotFound {
                panic!("copy {}: {err}", e.path().display());
            }
        }
    }
    fs::set_permissions(to, fs::metadata(from).unwrap().permissions()).unwrap();
}

/// A store of templates: a folder and the binary identity its keys are made for.
pub struct TemplateStore {
    pub dir: PathBuf,
    pub ident: String,
}

impl TemplateStore {
    /// The store every fixture uses: `target/tmp/bf-fixture-templates`, for the current binary.
    pub fn shared() -> TemplateStore {
        TemplateStore {
            dir: Path::new(env!("CARGO_TARGET_TMPDIR")).join("bf-fixture-templates"),
            ident: binary_identity(),
        }
    }

    /// A store in another folder, for a given binary identity (the store's own tests).
    pub fn at(dir: &Path, ident: &str) -> TemplateStore {
        TemplateStore {
            dir: dir.to_path_buf(),
            ident: ident.to_string(),
        }
    }

    fn ident_prefix(&self) -> String {
        sha_hex(&[self.ident.as_bytes()])[..12].to_string()
    }

    /// The key of a template: the binary identity, the text of this file, the constructor's kind and
    /// its policy text (the sandbox setting included). The name starts with the identity's own part.
    pub fn key(&self, kind: &Kind, sw: Switch) -> String {
        self.key_named(&kind.name(), sw)
    }

    /// The key of a template made by the named builder: a constructor's kind, or a lifecycle state's
    /// build function (`state:<name>`).
    pub fn key_named(&self, name: &str, sw: Switch) -> String {
        let pol = fixture_policy(sw == Switch::All, TR_PLACEHOLDER);
        let k = sha_hex(&[
            self.ident.as_bytes(),
            COMMON_TEXT.as_bytes(),
            name.as_bytes(),
            pol.as_bytes(),
        ]);
        format!("{}-{}", self.ident_prefix(), &k[..24])
    }

    fn lock_path(&self) -> PathBuf {
        self.dir.join("store.lock")
    }

    /// Copy the template of the key out of the store into a new temporary folder, holding the store
    /// lock shared. None when the store does not hold the key.
    fn try_copy(&self, key: &str) -> Option<TempDir> {
        let _l = Flock::take(&self.lock_path(), false);
        let tpl = self.dir.join(key);
        if !tpl.is_dir() {
            return None;
        }
        let tmp = TempDir::new().unwrap();
        let dst = fs::canonicalize(tmp.path()).unwrap();
        for e in fs::read_dir(&tpl).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                copy_tree(&p, &dst.join(e.file_name()));
            } else {
                fs::copy(&p, dst.join(e.file_name())).unwrap();
            }
        }
        run_pause(&COPY_PAUSE);
        Some(tmp)
    }

    /// Build the key's template with `make`; the caller holds the key's build lock. The build folder
    /// is removed once the template is taken, unless `keep` (a test-only form) leaves it on disk.
    fn build(&self, key: &str, make: &dyn Fn() -> Fx, keep: bool) {
        // A temporary folder left by a builder that died.
        let partial_prefix = format!("{key}.partial-");
        for e in fs::read_dir(&self.dir).unwrap().flatten() {
            if e.file_name().to_string_lossy().starts_with(&partial_prefix) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        let fx = make();
        run_pause(&BUILD_PAUSE);
        let Fx {
            _tmp, scratch, tr, ..
        } = fx;
        let build_dir = fs::canonicalize(_tmp.path()).unwrap();
        let partial = self
            .dir
            .join(format!("{partial_prefix}{}", std::process::id()));
        copy_tree(&build_dir, &partial);
        drop(tr);
        if keep {
            drop(scratch);
            let _ = _tmp.keep();
            self.put_in_place(key, &partial);
            return;
        }
        _tmp.close().unwrap();
        drop(scratch);
        assert!(!build_dir.exists(), "the build folder is still there");
        self.put_in_place(key, &partial);
    }

    /// Move a finished template into place, holding the store lock exclusive for the rename only, and
    /// remove the templates of another binary.
    fn put_in_place(&self, key: &str, partial: &Path) {
        {
            let _x = Flock::take(&self.lock_path(), true);
            fs::rename(partial, self.dir.join(key)).unwrap();
        }
        self.remove_other_binaries();
    }

    /// Remove the templates of another binary identity, each with the store lock held exclusive.
    fn remove_other_binaries(&self) {
        let mine = format!("{}-", self.ident_prefix());
        for e in fs::read_dir(&self.dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.contains(".partial-")
                || name.ends_with(".lock")
                || name.starts_with(&mine)
                || !e.file_type().map(|t| t.is_dir()).unwrap_or(false)
            {
                continue;
            }
            let _x = Flock::take(&self.lock_path(), true);
            let _ = fs::remove_dir_all(e.path());
        }
    }

    /// A copy of the key's template in a new temporary folder, built first by `make` if the store does
    /// not hold it: one builder per key under the key's own build lock, outside the store lock.
    fn copy_out(&self, key: &str, make: &dyn Fn() -> Fx, keep: bool) -> TempDir {
        fs::create_dir_all(&self.dir).unwrap();
        loop {
            if let Some(t) = self.try_copy(key) {
                return t;
            }
            let _b = Flock::take(&self.dir.join(format!("{key}.build.lock")), true);
            if self.dir.join(key).is_dir() {
                continue;
            }
            self.build(key, make, keep);
        }
    }

    /// A fixture copied from the key's template, built first if the store does not hold it. Also
    /// gives the build folder the template was made in (it no longer exists).
    pub fn fixture(&self, kind: &Kind, sw: Switch) -> (Fx, PathBuf) {
        let key = self.key(kind, sw);
        let tmp = self.copy_out(&key, &|| kind.build_real(sw), false);
        let base = fs::canonicalize(tmp.path()).unwrap();
        let fx = Fx {
            _tmp: tmp,
            scratch: TempDir::new().unwrap(),
            root: base.join(kind.top()),
            state_base: base.join("state"),
            tr: None,
            slot: None,
        };
        let old = fx.adopt_copy();
        (fx, old)
    }
}

impl Fx {
    /// The one step a copy needs: its policy names the build folder's transcript root, so the policy
    /// is changed to this copy's and accepted through the engine with the human's words, and the
    /// last commit (`bf init`, or the tiny project's records) takes it. Returns the build folder.
    fn adopt_copy(&self) -> PathBuf {
        self.retarget_transcripts(&self.transcript_root())
    }

    /// Point the policy's transcript root at `root`, the human's way, and amend the last commit with
    /// it (see `adopt_copy`). Returns the folder the old root lay in.
    fn retarget_transcripts(&self, root: &Path) -> PathBuf {
        let pol = fs::read_to_string(self.root.join("factory/policy.toml")).unwrap();
        let old_line = pol
            .lines()
            .find(|l| l.starts_with("transcript_root = "))
            .expect("the template's policy names no transcript root")
            .to_string();
        let old_tr: String = toml::from_str::<toml::Table>(&old_line).unwrap()["transcript_root"]
            .as_str()
            .unwrap()
            .to_string();
        let build_dir = Path::new(&old_tr).parent().unwrap().to_path_buf();
        let new_line = format!("transcript_root = {:?}", root.to_string_lossy());
        // The files the acceptance changes that were clean in the template (the policy, and the log
        // where the template had committed it) join the commit of `bf init`, so the copy's tree is
        // as clean or as changed as a real init's.
        let before = dirty_paths(&self.root);
        self.set_policy(&old_line, &new_line);
        let mut add: Vec<String> = vec!["factory/policy.toml".into()];
        add.extend(
            dirty_paths(&self.root)
                .into_iter()
                .filter(|p| !before.contains(p) && p != "factory/policy.toml"),
        );
        let mut args: Vec<&str> = vec!["add", "--"];
        args.extend(add.iter().map(|s| s.as_str()));
        git(&self.root, &args);
        git(&self.root, &["commit", "-q", "--amend", "--no-edit"]);
        build_dir
    }
}

// ---------------------------------------------------------------------------------------------------
// Lifecycle states: `Fx::state_copy` builds a state of a run (units started, built,
// landed) once per test binary and key by a build function of the test file, and copies it per test.
// The copies live in a store of their own, keyed by the test program's identity as well, since the
// build functions live there.

/// The identity of this test program, read with one `stat`, like the `bf` binary's.
pub fn test_identity() -> String {
    use std::os::unix::fs::MetadataExt;
    let exe = std::env::current_exe().expect("the test program's path");
    let m = fs::metadata(&exe).expect("stat the test program");
    format!(
        "{}|{}|{}.{}|{}",
        exe.display(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ino()
    )
}

/// How a state is copied. The plain forms use `StateOpts::default()`: repair, canary, build folder
/// removed. The others are for the copy's own tests.
#[derive(Clone, Copy, Debug)]
pub struct StateOpts {
    /// Run `git worktree repair` after the copy.
    pub repair: bool,
    /// Run the path and order canary after the copy, and fail the test on any finding.
    pub canary: bool,
    /// Keep the build folder on disk (test only; it is built under a key of its own).
    pub keep_build: bool,
}

impl Default for StateOpts {
    fn default() -> StateOpts {
        StateOpts {
            repair: true,
            canary: true,
            keep_build: false,
        }
    }
}

/// A build function of a lifecycle state.
pub type Build = fn(&Fx);

/// The file of a stored state that names its build folder; the copy reads it and removes it.
const BUILD_PATH_FILE: &str = "build.path";

impl TemplateStore {
    /// The store every lifecycle state uses: `target/tmp/bf-fixture-states`, for the current `bf`
    /// binary and the current test program.
    pub fn states() -> TemplateStore {
        TemplateStore {
            dir: Path::new(env!("CARGO_TARGET_TMPDIR")).join("bf-fixture-states"),
            ident: format!("{}|{}", binary_identity(), test_identity()),
        }
    }
}

/// Copy every file of one folder into another (one level).
fn copy_files(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Kept starts: the long way to the state that many tests begin in is gone once for each place, and the
// next test that takes the place gets every file back at the same path.

/// A kept start older than this is built again, so that no test begins in an old state.
const START_LIVES: std::time::Duration = std::time::Duration::from_secs(300);

/// A copy of a tree with the times of its files and folders.
fn copy_with_times(from: &Path, to: &Path) {
    let same_time = |at: &Path| {
        let time = fs::metadata(from).unwrap().modified().unwrap();
        fs::File::open(at).unwrap().set_modified(time).unwrap();
    };
    let kind = fs::symlink_metadata(from).unwrap().file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from).unwrap(), to).unwrap();
    } else if kind.is_dir() {
        if !to.exists() {
            fs::create_dir(to).unwrap();
        }
        for e in fs::read_dir(from).unwrap() {
            let name = e.unwrap().file_name();
            copy_with_times(&from.join(&name), &to.join(&name));
        }
        fs::set_permissions(to, fs::metadata(from).unwrap().permissions()).unwrap();
        same_time(to);
    } else {
        fs::copy(from, to).unwrap();
        same_time(to);
    }
}

/// Refresh the index of every repository down to this depth below `dir`. Its entries do not change.
fn note_the_files_again(dir: &Path, depth: usize) {
    for e in fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        if !e.file_type().unwrap().is_dir() || e.file_name() == ".git" {
            continue;
        }
        if e.path().join(".git/index").exists() {
            // It exits with 1 when a file differs from the index, which a start may well hold.
            let refresh = ["update-index", "-q", "--refresh"];
            Command::new("git")
                .arg("-C")
                .arg(e.path())
                .args(refresh)
                .output()
                .unwrap();
        }
        if depth > 1 {
            note_the_files_again(&e.path(), depth - 1);
        }
    }
}

/// A new temporary folder at exactly this path. What a killed test left there goes: the caller holds its place.
fn temp_folder_at(path: &Path) -> TempDir {
    if path.exists() {
        fs::remove_dir_all(path).unwrap();
    }
    let name = path.file_name().unwrap();
    let mut b = tempfile::Builder::new();
    b.prefix(name)
        .rand_bytes(0)
        .tempdir_in(path.parent().unwrap())
        .unwrap()
}

/// What a start is made of: the fixture, and the folder beside it that holds the remote and the clones, if any.
pub type Start = (Fx, Option<TempDir>);

/// The state that `build` makes, built through the real calls once for each place and then put back: the same
/// files with the same times at the same paths, so nothing in it is rewritten. `name` names the build function in
/// its test file. A place belongs to one fixture at a time, and two fixtures that live together have two places.
/// Whoever holds the second folder apart from the fixture holds `Fx::place` beside it, to be dropped after it.
pub fn kept_start(name: &str, build: &dyn Fn() -> Start) -> Start {
    kept_start_in(&TemplateStore::states(), name, START_LIVES, build)
}

/// The same in another store and with another age, for the tests of the kept starts.
pub fn kept_start_in(
    store: &TemplateStore,
    name: &str,
    lives: std::time::Duration,
    build: &dyn Fn() -> Start,
) -> Start {
    fs::create_dir_all(&store.dir).unwrap();
    let key = store.key_named(&format!("start:{name}"), sandbox_switch());
    let (slot, kept) = (0..)
        .find_map(|n| {
            let kept = store.dir.join(format!("{key}.start-{n}"));
            Flock::take_free(&kept.with_extension(format!("start-{n}.lock"))).map(|l| (l, kept))
        })
        .unwrap();
    let slot = Some(std::sync::Arc::new(slot));
    let put_back = || -> Option<Start> {
        let _l = Flock::take(&store.lock_path(), false);
        let text = fs::read_to_string(kept.join("paths.json")).ok()?;
        let age = fs::metadata(kept.join("paths.json"))
            .ok()?
            .modified()
            .ok()?
            .elapsed();
        if age.map_or(true, |a| a > lives) {
            return None;
        }
        let paths: Vec<Option<PathBuf>> = serde_json::from_str(&text).unwrap();
        let folder = |n: usize| {
            let t = temp_folder_at(paths[n].as_ref()?);
            copy_with_times(&kept.join(n.to_string()), t.path());
            Some(t)
        };
        let fx = Fx {
            _tmp: folder(0).unwrap(),
            scratch: TempDir::new().unwrap(),
            root: paths[2].clone().unwrap(),
            state_base: paths[3].clone().unwrap(),
            tr: None,
            slot: slot.clone(),
        };
        // git compares the files with what its index noted of them, also what no copy can keep: note it again.
        let beside = folder(1);
        note_the_files_again(fx._tmp.path(), 2);
        if let Some(b) = &beside {
            note_the_files_again(b.path(), 2);
        }
        Some((fx, beside))
    };
    if let Some(start) = put_back() {
        return start;
    }
    let (mut fx, beside) = build();
    assert!(
        fx.tr.is_none() && fx.slot.is_none(),
        "a kept start is built on a plain fixture"
    );
    assert_eq!(
        fs::read_dir(fx.scratch.path()).unwrap().count(),
        0,
        "a kept start keeps no scratch folder"
    );
    let partial = store
        .dir
        .join(format!("{key}.partial-start-{}", std::process::id()));
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir(&partial).unwrap();
    copy_with_times(fx._tmp.path(), &partial.join("0"));
    if let Some(b) = &beside {
        copy_with_times(b.path(), &partial.join("1"));
    }
    let paths = [
        Some(fx._tmp.path()),
        beside.as_ref().map(|b| b.path()),
        Some(&fx.root),
        Some(&fx.state_base),
    ];
    fs::write(
        partial.join("paths.json"),
        serde_json::to_string(&paths).unwrap(),
    )
    .unwrap();
    {
        let _x = Flock::take(&store.lock_path(), true);
        if kept.exists() {
            fs::remove_dir_all(&kept).unwrap();
        }
        fs::rename(&partial, &kept).unwrap();
    }
    store.remove_other_binaries();
    fx.slot = slot;
    (fx, beside)
}

impl Fx {
    /// A kept start that is a fixture alone.
    pub fn kept(name: &str, build: fn() -> Fx) -> Fx {
        kept_start(name, &|| (build(), None)).0
    }

    /// The place of a kept start, to hold beside its second folder.
    pub fn place(&self) -> Option<std::sync::Arc<Flock>> {
        self.slot.clone()
    }
}

/// Every file of a tree, never following links, never entering a folder named in `skip`.
fn files_under(dir: &Path, skip: &[&str], out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            if !skip.iter().any(|s| e.file_name() == *s) {
                files_under(&p, skip, out);
            }
        } else if ft.is_file() {
            out.push(p);
        }
    }
}

/// The working copies (git worktrees) of a copied state: every `.git` file under the main checkout.
fn worktree_paths(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    files_under(root, &[".git"], &mut files);
    let mut wts: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| p.file_name().map(|n| n == ".git").unwrap_or(false))
        .map(|p| p.parent().unwrap().to_path_buf())
        .collect();
    wts.sort();
    wts
}

/// The path a `.git` file or a `gitdir` file names, made absolute against the folder it lies in.
fn named_path(file: &Path) -> PathBuf {
    let t = fs::read_to_string(file).unwrap_or_default();
    let t = t.trim();
    let t = t.strip_prefix("gitdir: ").unwrap_or(t);
    let p = Path::new(t);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        file.parent().unwrap().join(p)
    }
}

/// The path and order canary of a copied state: what it finds, one line each; empty when the copy is
/// sound. `git worktree list` names only paths inside the copy; every `.git` file of a working copy
/// and every `gitdir` file under `.git/worktrees` points inside it; `bf log --verify` passes; and no
/// file holds the build folder's path, except the sealed log, its head and the receipts, which keep
/// it as history.
pub fn state_canary(fx: &Fx, build_dir: &Path) -> Vec<String> {
    let base = fs::canonicalize(fx.root.parent().unwrap()).unwrap();
    let mut found = Vec::new();
    let o = Command::new("git")
        .arg("-C")
        .arg(&fx.root)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .unwrap();
    if !o.status.success() {
        found.push(format!(
            "worktree: git worktree list failed: {}",
            String::from_utf8_lossy(&o.stderr)
        ));
    }
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some(p) = l.strip_prefix("worktree ") {
            if !Path::new(p).starts_with(&base) {
                found.push(format!("worktree: git worktree list names {p}"));
            }
        }
    }
    for wt in worktree_paths(&fx.root) {
        let g = named_path(&wt.join(".git"));
        if !g.starts_with(&base) {
            found.push(format!(
                "worktree: {} points at {}",
                wt.join(".git").display(),
                g.display()
            ));
        }
    }
    for e in fs::read_dir(fx.root.join(".git/worktrees"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let f = e.path().join("gitdir");
        let g = named_path(&f);
        if !g.starts_with(&base) {
            found.push(format!(
                "worktree: {} points at {}",
                f.display(),
                g.display()
            ));
        }
    }
    let v = fx.bf(&["log", "--verify"]);
    if v.code != 0 {
        found.push(format!("log: bf log --verify failed: {}", v.all()));
    }
    // The sealed log and the receipts as each working copy checks them out from a commit are the same
    // history.
    let p = fx.project();
    let mut history = vec![p.log_path(), p.head_path()];
    let mut receipts = vec![p.receipts_dir()];
    for wt in worktree_paths(&fx.root) {
        history.push(wt.join("factory/log/events.jsonl"));
        receipts.push(wt.join("factory/receipts"));
    }
    let mut needles = vec![build_dir.to_string_lossy().to_string()];
    if let Ok(short) = build_dir.strip_prefix("/private") {
        needles.push(Path::new("/").join(short).to_string_lossy().to_string());
    }
    let mut files = Vec::new();
    files_under(&base, &[], &mut files);
    for f in files {
        if history.contains(&f) || receipts.iter().any(|r| f.starts_with(r)) {
            continue;
        }
        let Ok(bytes) = fs::read(&f) else { continue };
        if needles
            .iter()
            .any(|n| bytes.windows(n.len()).any(|w| w == n.as_bytes()))
        {
            found.push(format!(
                "path: {} holds the build folder's path",
                f.display()
            ));
        }
    }
    found
}

impl Fx {
    /// A lifecycle state built once per test program and key by `build` on `Fx::new()`, copied for this
    /// test, repaired and checked by the canary (`state_canary`). `name` names the build function and is
    /// part of the key; the sandbox follows `BF_TEST_SANDBOX`, like `Fx::new()`.
    pub fn state_copy(name: &str, build: fn(&Fx)) -> Fx {
        Fx::state_copy_with(name, sandbox_switch(), build)
    }

    /// `state_copy` with the sandbox switch given for this state (part of its key).
    pub fn state_copy_with(name: &str, sw: Switch, build: fn(&Fx)) -> Fx {
        Fx::state_copy_in(
            &TemplateStore::states(),
            name,
            sw,
            build,
            StateOpts::default(),
        )
        .0
    }

    /// The general form: a state of `store`, copied as `opts` says. Also gives the build folder.
    ///
    /// The build starts from `Fx::new_with(sw)` and first points the policy's transcript root at a
    /// folder of the store that outlives the build (`<key>.transcripts`), since the root is in the
    /// policy every working copy checks out; each copy then writes its transcript in a folder of its
    /// own below it. The build folder is copied into the store and removed, so every absolute path a
    /// copy still holds names a folder that no longer exists. After the copy, `git worktree repair`
    /// runs with every working copy's path, `bf init` writes the signed guard table again (it touches
    /// nothing else in an initialised project), and the canary runs.
    pub fn state_copy_in(
        store: &TemplateStore,
        name: &str,
        sw: Switch,
        build: fn(&Fx),
        opts: StateOpts,
    ) -> (Fx, PathBuf) {
        let kept = if opts.keep_build { ":kept" } else { "" };
        let key = store.key_named(&format!("state:{name}{kept}"), sw);
        let tr_root = store.dir.join(format!("{key}.transcripts"));
        fs::create_dir_all(&tr_root).unwrap();
        let tr_root = fs::canonicalize(&tr_root).unwrap();
        let make = || {
            let mut fx = Fx::new_with(sw);
            fx.tr = Some(TempDir::new_in(&tr_root).unwrap());
            fx.retarget_transcripts(&tr_root);
            build(&fx);
            let base = fs::canonicalize(fx.root.parent().unwrap()).unwrap();
            copy_files(&fx.transcript_root(), &base.join("transcripts"));
            fs::write(
                base.join(BUILD_PATH_FILE),
                base.to_string_lossy().as_bytes(),
            )
            .unwrap();
            fx
        };
        let tmp = store.copy_out(&key, &make, opts.keep_build);
        let base = fs::canonicalize(tmp.path()).unwrap();
        let build_dir = PathBuf::from(fs::read_to_string(base.join(BUILD_PATH_FILE)).unwrap());
        fs::remove_file(base.join(BUILD_PATH_FILE)).unwrap();
        let tr = TempDir::new_in(&tr_root).unwrap();
        copy_files(&base.join("transcripts"), tr.path());
        let fx = Fx {
            _tmp: tmp,
            scratch: TempDir::new().unwrap(),
            root: base.join("proj"),
            state_base: base.join("state"),
            tr: Some(tr),
            slot: None,
        };
        // The state cache holds what the sealed log says, among it the working folder of the last human
        // turn, so a copy of a state built elsewhere would carry the build folder's path in it. The cache is
        // never the truth and costs one slow command to make again, so the copy starts without it.
        for e in fs::read_dir(&fx.state_base).into_iter().flatten().flatten() {
            let _ = fs::remove_dir_all(e.path().join("cache"));
        }
        if opts.repair {
            fx.repair_worktrees();
        }
        fx.must(&["init"]);
        fx.rewrite_unit_briefs(&build_dir);
        if opts.canary {
            let found = state_canary(&fx, &build_dir);
            assert!(
                found.is_empty(),
                "the copy of state `{name}` fails the canary:\n{}",
                found.join("\n")
            );
        }
        (fx, build_dir)
    }

    /// A unit's brief names its working copy's absolute path: each one that names the build folder is
    /// written again with `bf brief`, the engine command that writes it and nothing else.
    fn rewrite_unit_briefs(&self, build_dir: &Path) {
        let old = build_dir.to_string_lossy().to_string();
        for e in fs::read_dir(self.root.join(".bf/briefs"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(stem) = name.strip_suffix(".md") else {
                continue;
            };
            let Some((unit, role)) = stem.rsplit_once('-') else {
                continue;
            };
            if !unit.starts_with("U-")
                || !fs::read_to_string(e.path())
                    .unwrap_or_default()
                    .contains(&old)
            {
                continue;
            }
            self.must(&["brief", unit, "--role", role]);
        }
    }

    /// `git worktree repair` in the main checkout with the path of every working copy.
    pub fn repair_worktrees(&self) {
        let wts = worktree_paths(&self.root);
        if wts.is_empty() {
            return;
        }
        let paths: Vec<String> = wts
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let mut args: Vec<&str> = vec!["worktree", "repair"];
        args.extend(paths.iter().map(|s| s.as_str()));
        git(&self.root, &args);
    }
}

/// Switch off git's automatic maintenance in a fixture repository, so no detached `git gc` writes in
/// a build folder while its template is copied or after it is removed.
pub fn no_auto_maintenance(dir: &Path) {
    git(dir, &["config", "gc.auto", "0"]);
    git(dir, &["config", "maintenance.auto", "false"]);
}

/// The paths `git status` names as changed or new in a checkout.
fn dirty_paths(dir: &Path) -> Vec<String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain", "--untracked-files=all"])
        .output()
        .unwrap();
    assert!(o.status.success(), "git status failed");
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|l| l.len() > 3)
        .map(|l| l[3..].to_string())
        .collect()
}

/// The fixture's policy: a fixed PATH, the sandbox as the switch says, and the given transcript root.
fn fixture_policy(sandbox: bool, tr_root: &str) -> String {
    let git_bin = [
        "/opt/homebrew/bin/git",
        "/usr/local/bin/git",
        "/usr/bin/git",
    ]
    .iter()
    .find(|g| Path::new(g).exists())
    .unwrap_or(&"/usr/bin/git");
    bf::store::default_policy_text("/usr/bin:/bin:/usr/sbin:/sbin", git_bin)
        .replace(
            "sandbox = true",
            if sandbox {
                "sandbox = true"
            } else {
                "sandbox = false"
            },
        )
        .replace(
            "transcript_root = \"~/.claude/projects\"",
            &format!("transcript_root = {tr_root:?}"),
        )
}

impl Fx {
    /// A fresh git repository with one commit and `bf init` done, copied from a template.
    /// Every named check is switched off for the project: these fixtures exercise the engine's other
    /// rules. `with_checks` keeps the defaults. The sandbox follows `BF_TEST_SANDBOX` (off unless `all`).
    pub fn new() -> Fx {
        Fx::new_with(sandbox_switch())
    }

    /// The same as `new`, with the sandbox switch given for this fixture instead of the environment's.
    pub fn new_with(sw: Switch) -> Fx {
        TemplateStore::shared().fixture(&Kind::New, sw).0
    }

    /// The same as `new`, made by a real `git init` and `bf init` in this test: for the tests about
    /// init, project ids, the key, the policy's acceptance and the first events of the log.
    pub fn new_real() -> Fx {
        Fx::new_real_with(sandbox_switch())
    }

    /// `new_real` with the sandbox switch given for this fixture.
    pub fn new_real_with(sw: Switch) -> Fx {
        Kind::New.build_real(sw)
    }

    /// `with_checks` made by a real `bf init` in this test.
    pub fn with_checks_real() -> Fx {
        Kind::WithChecks.build_real(sandbox_switch())
    }

    /// `with_checks_real` with the sandbox switch given for this fixture.
    pub fn with_checks_real_with(sw: Switch) -> Fx {
        Kind::WithChecks.build_real(sw)
    }

    /// `workspace` made by a real `bf init --workspace` in this test.
    pub fn workspace_real(repos: &[&str]) -> Fx {
        Fx::workspace_real_with(repos, sandbox_switch())
    }

    /// `workspace_real` with the sandbox switch given for this fixture.
    pub fn workspace_real_with(repos: &[&str], sw: Switch) -> Fx {
        Kind::Workspace(repos.iter().map(|s| s.to_string()).collect()).build_real(sw)
    }

    /// The same as `new`, with the sandbox always on: for the tests that exercise it.
    pub fn sandboxed() -> Fx {
        Fx::new_with(Switch::All)
    }

    /// The same as `new`, with the catalogue's defaults: every named check required, and nothing
    /// decided by the human yet (`checks_decided_as_default` decides it).
    pub fn with_checks() -> Fx {
        Fx::with_checks_with(sandbox_switch())
    }

    /// `with_checks` with the sandbox switch given for this fixture.
    pub fn with_checks_with(sw: Switch) -> Fx {
        TemplateStore::shared().fixture(&Kind::WithChecks, sw).0
    }

    /// `with_checks` with the sandbox always on.
    pub fn with_checks_sandboxed() -> Fx {
        Fx::with_checks_with(Switch::All)
    }

    /// The same, with the shipped policy as it is: role tokens on and the sandbox on. Only the PATH,
    /// the git program and the transcript folder (which must live inside the temporary folder) differ.
    pub fn shipped() -> Fx {
        Fx::build_with(&[], true)
    }

    /// A workspace (its own git repository, with `bf init --workspace` done) that points at the named
    /// code repositories, each a sibling folder with one commit and a README.
    pub fn workspace(repos: &[&str]) -> Fx {
        Fx::workspace_with(repos, sandbox_switch())
    }

    /// `workspace` with the sandbox switch given for this fixture.
    pub fn workspace_with(repos: &[&str], sw: Switch) -> Fx {
        let kind = Kind::Workspace(repos.iter().map(|s| s.to_string()).collect());
        TemplateStore::shared().fixture(&kind, sw).0
    }

    /// `workspace` with the sandbox always on.
    pub fn workspace_sandboxed(repos: &[&str]) -> Fx {
        Fx::workspace_with(repos, Switch::All)
    }

    /// The main checkout of a code repository made by `workspace`.
    pub fn repo_dir(&self, name: &str) -> PathBuf {
        self.root.parent().unwrap().join(name)
    }

    fn build_with(repos: &[&str], sandbox: bool) -> Fx {
        let workspace = !repos.is_empty();
        let tmp = TempDir::new().unwrap();
        let root =
            fs::canonicalize(tmp.path())
                .unwrap()
                .join(if workspace { "ws" } else { "proj" });
        fs::create_dir_all(&root).unwrap();
        if workspace {
            for r in repos {
                let d = root.parent().unwrap().join(r);
                fs::create_dir_all(&d).unwrap();
                git(&d, &["init", "-q", "-b", "main"]);
                no_auto_maintenance(&d);
                fs::write(d.join("README.md"), format!("# {r}\n")).unwrap();
                git(&d, &["add", "-A"]);
                git(&d, &["commit", "-q", "-m", "init"]);
            }
        } else {
            git(&root, &["init", "-q", "-b", "main"]);
            no_auto_maintenance(&root);
            fs::write(root.join("README.md"), "# toy\n").unwrap();
            git(&root, &["add", "-A"]);
            git(&root, &["commit", "-q", "-m", "init"]);
        }
        let state_base = root.parent().unwrap().join("state");
        let tr_root = root.parent().unwrap().join("transcripts");
        fs::create_dir_all(&tr_root).unwrap();
        // A transcript root inside the temporary folder. The policy is written after `bf init`: one that is there before
        // it comes from elsewhere, and its programs do not count.
        let pol = fixture_policy(sandbox, &tr_root.to_string_lossy());
        let fx = Fx {
            _tmp: tmp,
            scratch: TempDir::new().unwrap(),
            root,
            state_base,
            tr: None,
            slot: None,
        };
        let o = if workspace {
            fx.bf(&["init", "--workspace", "--name", "ws"])
        } else {
            fx.bf(&["init", "--name", "toy"])
        };
        assert_eq!(o.code, 0, "{}", o.all());
        fs::write(fx.root.join("factory/policy.toml"), pol).unwrap();
        fx.first_intent();
        for r in repos {
            let o = fx.bf(&["repo", "add", r, &format!("../{r}")]);
            assert_eq!(o.code, 0, "{}", o.all());
        }
        git(&fx.root, &["add", "-A"]);
        git(&fx.root, &["commit", "-q", "-m", "bf init"]);
        fx
    }

    /// `bf init` makes no intent, so the fixture gives the project the flat first intent an earlier engine
    /// made with it: its folders, `bf init` once more, which puts its head right and takes the policy, and
    /// the first line of its log.
    fn first_intent(&self) {
        for d in bf::store::layout::init_folders(&self.root) {
            fs::create_dir_all(d).unwrap();
        }
        let o = self.bf(&["init"]);
        assert_eq!(o.code, 0, "{}", o.all());
        let p = self.project();
        let line = serde_json::json!({"project": p.config.project});
        bf::context::record::append(&p, "project.init", line).unwrap();
    }

    pub fn bf_in(&self, dir: &Path, args: &[&str]) -> Out {
        self.bf_stdin(dir, args, "")
    }

    pub fn bf(&self, args: &[&str]) -> Out {
        self.bf_in(&self.root, args)
    }

    pub fn bf_stdin(&self, dir: &Path, args: &[&str], stdin: &str) -> Out {
        self.bf_env(dir, args, stdin, &[])
    }

    /// STAND-IN for a tie on the human's words. A session that speaks through the hook with no
    /// file is tied to the intent in hand before its message, so the tests that judge words in that
    /// intent's log keep doing so. The engine ties nothing with no words, so this writes the session's
    /// file and renews the guard table's row directly, the way a tie on words leaves them, with no
    /// `session.switched` event (the words of the tie are not in a log here). A test that needs the
    /// real untied path (the notice, the workspace log, the answer, the tie by
    /// `bf intent use --quote`) passes `BF_TEST_UNTIED`.
    fn tie_speaker(&self, stdin: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(stdin) else {
            return;
        };
        let Some(id) = v["session_id"].as_str().filter(|s| !s.trim().is_empty()) else {
            return;
        };
        // The fixture's own state folder, never the account's real one (`Project::discover` alone would
        // look in the real state folder).
        let Ok(mut p) = bf::store::Project::discover(&self.root) else {
            return;
        };
        p.state_base = Some(self.state_base.clone());
        let Some(intent) = p.layout.intent.clone() else {
            return;
        };
        if bf::session::files::read(&p, id).ok().flatten().is_some() {
            return;
        }
        let f = bf::session::files::SessionFile {
            space: Some(p.space().to_string()),
            intent: Some(intent),
            ..Default::default()
        };
        let _ = bf::session::files::write(&p, id, &f);
        let _ = p.write_guard();
    }

    /// STAND-IN for the human's words that made the flat first intent the workspace's current one:
    /// the engine makes no intent current on its own, and no project made by today's engine has
    /// one, so a fixture of these tests that acts with no session id on its flat first intent is given
    /// the record such words leave, once, before its first command. A test of the old project itself, or
    /// of a workspace with none current, passes `BF_TEST_NO_CURRENT` to leave it out.
    fn stand_in_current(&self, args: &[&str], env: &[(&str, &str)]) {
        if args.first() == Some(&"init") || env.iter().any(|(k, _)| *k == "BF_TEST_NO_CURRENT") {
            return;
        }
        let Ok(text) = fs::read_to_string(self.root.join("factory/config.toml")) else {
            return;
        };
        let Some(id) = toml::from_str::<toml::Table>(&text).ok().and_then(|t| {
            t.get("project_id")
                .and_then(|v| v.as_str().map(str::to_string))
        }) else {
            return;
        };
        let dir = self.state_base.join(id);
        let file = dir.join("current.json");
        if dir.is_dir() && !file.exists() && bf::store::layout::detect_flat(&self.root) {
            let _ = fs::write(&file, "{\"space\":\"default\",\"intent\":\"first\"}");
        }
    }

    /// The row that Claude Code writes for a message the human typed, after the prompt hook ran. Without it the words decide
    /// nothing. A payload with a `prompt_id` gets none: its test writes the rows itself.
    fn row_after_hook(&self, stdin: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(stdin) else {
            return;
        };
        // A payload without a session is one that no Claude Code sends. Its row lies under the empty name.
        let id = v["session_id"].as_str().unwrap_or("");
        let Some(text) = v["prompt"].as_str() else {
            return;
        };
        let is_name = !id.contains('/');
        if v["hook_event_name"] != "UserPromptSubmit" || !v["prompt_id"].is_null() || !is_name {
            return;
        }
        self.writes_typed(id, text);
    }

    /// A row of the transcript of a session for words that the human typed.
    pub fn writes_typed(&self, session: &str, text: &str) {
        // On a machine that came to the project later the policy's folder does not count, and the default one does.
        let home = self.state_base.parent().unwrap().join("account-home");
        for root in [self.transcript_root(), home.join(".claude/projects")] {
            typed_row(&root, session, text);
        }
    }

    pub fn bf_env(&self, dir: &Path, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Out {
        let out = self.bf_env_unrecorded(dir, args, stdin, env);
        if stdin.contains("UserPromptSubmit") {
            self.row_after_hook(stdin);
        }
        out
    }

    /// The same without the row that Claude Code writes in its transcript for a typed message.
    pub fn bf_env_unrecorded(
        &self,
        dir: &Path,
        args: &[&str],
        stdin: &str,
        env: &[(&str, &str)],
    ) -> Out {
        self.stand_in_current(args, env);
        // The hook records the message of a session tied to nothing in the workspace log and ties
        // nothing itself. A session of these tests that speaks through the hook is, unless the
        // test says `BF_TEST_UNTIED`, one the human's words tied to the intent in hand before the
        // message, so the rest of the suite keeps judging words in that intent's log. The tests of the
        // notice and of the untied session ask for the session as the engine leaves it.
        if matches!(args.first(), Some(&"human-turn") | Some(&"guard"))
            && !env.iter().any(|(k, _)| *k == "BF_TEST_UNTIED")
        {
            self.tie_speaker(stdin);
        }
        let mut c = Command::new(bin());
        c.env("BF_STATE_HOME", &self.state_base);
        // The commands of these tests run as a child of the real harness when a developer runs them in
        // one: the session's id is neither read from the harness's files nor from its variables, unless
        // a test says so. The one seam of the resolver does it: the account's home is an empty
        // fixture folder, so the walk runs and finds no file of a live process.
        // A test that set the seam itself, for its own home, keeps it. The guard never walks the
        // process ancestry, and its tests judge writes into the real account's folders, so it keeps
        // the real answer of the account lookup.
        if std::env::var_os("BF_TEST_ACCOUNT_HOME").is_none() && args.first() != Some(&"guard") {
            let empty_home = self.state_base.parent().unwrap().join("account-home");
            let moved = self.state_base.parent().unwrap().join("moved-home");
            fs::create_dir_all(&empty_home).unwrap();
            fs::create_dir_all(&moved).unwrap();
            c.env("BF_TEST_ACCOUNT_HOME", &empty_home)
                .env("HOME", &moved)
                .env("CLAUDE_CONFIG_DIR", &moved);
        }
        c.env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("BF_SESSION")
            .env_remove(bf::key::VARIABLE);
        // The checkouts that the engine makes for a verification lie in the fixture and go with it.
        if args.contains(&"verify") {
            let temp = self.state_base.parent().unwrap().join("temp");
            fs::create_dir_all(&temp).unwrap();
            c.env("TMPDIR", &temp);
        }
        c.args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in env {
            // The value `UNSET_VARIABLE` takes the variable out of the call's environment.
            if *v == UNSET_VARIABLE {
                c.env_remove(k);
            } else {
                c.env(k, v);
            }
        }
        let mut child = c.spawn().unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).ok();
        let o = child.wait_with_output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            stderr: String::from_utf8_lossy(&o.stderr).to_string(),
        }
    }

    /// Runs a command as the harness does in the main session, or for the agent named `agent`: the guard sees the
    /// call first and names who makes it, and the hook after the tool runs when the call is over.
    pub fn in_harness(&self, agent: &str, args: &[&str]) -> Out {
        let mut call = self.call_under_way(agent, args, "");
        let out = self.bf(args);
        call["hook_event_name"] = serde_json::json!("PostToolUse");
        let after = self.bf_stdin(&self.root, &["hook", "post-tool"], &call.to_string());
        assert_eq!(after.code, 0, "{}", after.all());
        out
    }

    /// The guard sees a call of the engine, with `more` after it on the line, and the call goes on.
    pub fn call_under_way(&self, agent: &str, args: &[&str], more: &str) -> serde_json::Value {
        let words: Vec<String> = args
            .iter()
            .map(|a| format!("'{}'", a.replace('\'', "'\\''")))
            .collect();
        let mut call = serde_json::json!({
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab", "cwd": self.root.to_string_lossy(),
            "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_use_id": "t-1",
            "tool_input": {"command": format!("bf {}{more}", words.join(" "))},
        });
        if !agent.is_empty() {
            call["agent_id"] = serde_json::json!(agent);
            call["agent_type"] = serde_json::json!("reviewer");
        }
        let root = self.root.to_string_lossy().to_string();
        let said = self.bf_stdin(&self.root, &["guard", "--root", &root], &call.to_string());
        assert_eq!(said.code, 0, "{}", said.all());
        assert!(!said.stdout.contains("\"deny\""), "{}", said.all());
        call
    }

    /// A list that the main session prints, so that it counts as shown to the human.
    pub fn shows(&self, args: &[&str]) -> Out {
        let out = self.in_harness("", args);
        assert_eq!(out.code, 0, "{args:?}: {}", out.all());
        out
    }

    /// Record the human's typed message the way Claude Code's `UserPromptSubmit` hook delivers it: the
    /// payload carries the session, the transcript path, the working directory and the prompt, and the
    /// transcript does not hold the prompt yet (the harness writes it after the hook ran). It holds the
    /// previous message, or nothing before the first one. The prompt is appended afterwards.
    pub fn human(&self, text: &str) -> Out {
        let tr = self.transcript_root().join("transcript.jsonl");
        let line = |t: &str| {
            format!(
                "{}\n",
                serde_json::json!({"type": "user", "message": {"role": "user", "content": t}})
            )
        };
        let payload = serde_json::json!({
            "session_id": "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab",
            "transcript_path": tr.to_string_lossy(),
            "cwd": self.root.to_string_lossy(),
            "permission_mode": "default",
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        let o = self.bf_stdin(&self.root, &["human-turn"], &payload.to_string());
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&tr)
            .unwrap();
        f.write_all(line(text).as_bytes()).unwrap();
        o
    }

    /// Note the human's yes to the first push of this factory to `main` of the remote at `url`, for a test about what comes
    /// after it.
    pub fn may_go_to(&self, url: &str) {
        bf::remote::notice::note_yes(&self.project(), url, "main").unwrap();
    }

    /// Where the fixture's policy says the harness keeps transcripts.
    pub fn transcript_root(&self) -> PathBuf {
        match &self.tr {
            Some(t) => fs::canonicalize(t.path()).unwrap(),
            None => self.state_base.parent().unwrap().join("transcripts"),
        }
    }

    /// Change the policy: the file is read as it stands.
    pub fn set_policy(&self, from: &str, to: &str) {
        let pol = self.root.join("factory/policy.toml");
        let t = fs::read_to_string(&pol).unwrap();
        assert!(t.contains(from), "policy has no `{from}`");
        fs::write(&pol, t.replace(from, to)).unwrap();
    }

    /// The per-project state folder (key, log head, role tokens).
    pub fn state_dir(&self) -> PathBuf {
        let cfg =
            std::fs::read_to_string(self.root.join("factory/config.toml")).unwrap_or_default();
        let id = cfg
            .lines()
            .find_map(|l| l.strip_prefix("project_id = "))
            .map(|v| v.trim().trim_matches('"').to_string())
            .unwrap_or_default();
        self.state_base.join(id)
    }

    /// A fixture whose intent is of the one flow: the old flow is off for its calls, the intent's log
    /// was emptied (the fixture's own start is the old flow's), and the first command that appends has
    /// written the log's first line, `intent.begun`. The human's typed message is that first command.
    pub fn light_intent() -> Fx {
        let fx = Fx::new().light();
        let o = fx.human("a first word");
        assert_eq!(o.code, 0, "{}", o.all());
        fx
    }

    /// The same fixture turned into one of the one flow, with nothing appended yet: the old flow is off
    /// for its calls and the current intent's log is empty, so whatever appends first writes the first
    /// line, `intent.begun`.
    pub fn light(self) -> Fx {
        let fx = self;
        let project = fx.project();
        // The folder stays with an empty log: it is what makes the intent one of the workspace's.
        if let Some(dir) = project.log_path().parent() {
            fs::remove_dir_all(dir).unwrap();
            fs::create_dir_all(dir).unwrap();
            fs::write(project.log_path(), "").unwrap();
        }
        // The head keeps what the human accepted (the policy); only the log's own count and hash go.
        if let Some(mut head) = bf::events::read_head(&project) {
            head.count = 0;
            head.last_hash = String::new();
            head.input_seq = None;
            head.input_hash = None;
            bf::events::write_head(&project, &head).unwrap();
        }
        fx.forget_copies();
        fx
    }

    /// The copies of the log that the fixture just replaced go with it: nobody lost those lines.
    fn forget_copies(&self) {
        for copy in bf::log::open_copy::all(&self.project()) {
            fs::remove_file(copy.file).unwrap();
        }
    }

    /// The same fixture with its intent turned into a run of the old flow with some work in it: its log holds
    /// sealed lines the engine of before wrote, and the head stands on the last.
    pub fn old_run(self) -> Fx {
        let started = serde_json::json!({"unit": "U-1", "repo": "main", "branch": "bf/U-1"});
        self.old_log(&[
            ("project.init", serde_json::json!({})),
            ("unit.start", started),
        ])
    }

    /// A run of the old flow that was made and never used: the one line the engine of before started it with.
    pub fn old_run_unused(self) -> Fx {
        self.old_log(&[("project.init", serde_json::json!({}))])
    }

    fn old_log(self, lines: &[(&str, serde_json::Value)]) -> Fx {
        let p = self.project();
        let key = p.read_key().unwrap();
        let mut text = String::new();
        let mut last = String::new();
        for (i, (kind, fields)) in lines.iter().enumerate() {
            let mut line = fields.as_object().cloned().unwrap();
            line.insert("seq".into(), (i + 1).into());
            line.insert("at".into(), "2026-01-01T00:00:00Z".into());
            line.insert("kind".into(), (*kind).into());
            line.insert("prev".into(), last.clone().into());
            last = bf::events::event_hash(&key, &last, &line);
            line.insert("h".into(), last.clone().into());
            text.push_str(&format!("{}\n", serde_json::Value::Object(line)));
        }
        fs::write(p.log_path(), text).unwrap();
        let mut head = bf::events::read_head(&p).unwrap_or_default();
        head.count = lines.len() as u64;
        head.last_hash = last;
        head.input_seq = None;
        head.input_hash = None;
        bf::events::write_head(&p, &head).unwrap();
        self.forget_copies();
        self
    }

    /// The event lines of the fixture's current intent log, as written.
    pub fn intent_log_lines(&self) -> Vec<serde_json::Value> {
        let p = self.project();
        let text = fs::read_to_string(p.log_path()).unwrap_or_default();
        text.lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// A project handle for tests that call the library directly.
    pub fn project(&self) -> bf::store::Project {
        let mut p = bf::store::Project::discover(&self.root).unwrap();
        p.state_base = Some(self.state_base.clone());
        p.reload_policy().unwrap();
        p
    }

    pub fn must(&self, args: &[&str]) -> Out {
        let o = self.bf(args);
        assert_eq!(o.code, 0, "bf {:?} failed:\n{}", args, o.all());
        o
    }

    pub fn must_in(&self, dir: &Path, args: &[&str]) -> Out {
        let o = self.bf_in(dir, args);
        assert_eq!(
            o.code,
            0,
            "bf {:?} in {} failed:\n{}",
            args,
            dir.display(),
            o.all()
        );
        o
    }

    pub fn refused(&self, args: &[&str]) -> Out {
        let o = self.bf(args);
        assert_eq!(o.code, 2, "bf {:?} should be refused:\n{}", args, o.all());
        assert_four_parts(&o.stderr);
        o
    }

    pub fn commit_all(&self, msg: &str) {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-q", "-m", msg]);
    }

    /// A commit of everything, pushed by hand: a sync sends no product file.
    pub fn push_all(&self, msg: &str) {
        self.commit_all(msg);
        git(&self.root, &["push", "-q", "origin", "HEAD:main"]);
    }
}

/// A row as Claude Code writes it for words that the human typed, in a transcript below the folder of them all.
pub fn typed_row(root: &Path, session: &str, text: &str) {
    let row = serde_json::json!({"type": "user", "promptId": "typed", "origin": {"kind": "human"},
        "promptSource": "typed", "turnOrigin": "human", "message": {"role": "user", "content": text}});
    let folder = root.join("typed");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{session}.jsonl"));
    let mut open = fs::OpenOptions::new();
    let mut file = open.create(true).append(true).open(file).unwrap();
    file.write_all(format!("{row}\n").as_bytes()).unwrap();
}

pub fn assert_four_parts(text: &str) {
    for part in [
        "refused: ",
        "because: ",
        "do this:",
        "  1. ",
        "it worked when: ",
    ] {
        assert!(text.contains(part), "refusal lacks `{part}`:\n{text}");
    }
}

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

impl Fx {
    /// The same as `new`, with the project made under `/tmp`, as on the Linux runner (on macOS the
    /// temporary folder lies under `/var/folders`, and `/tmp` is a link to `/private/tmp`, where the
    /// project is then found). The folder of `TempDir` is read from `TMPDIR` when the fixture is made:
    /// a test that calls this runs in a process of its own and sets it for that process only.
    pub fn new_in_tmp() -> Fx {
        std::env::set_var("TMPDIR", "/tmp");
        let fx = Fx::new();
        assert!(
            fx.root.starts_with("/tmp") || fx.root.starts_with("/private/tmp"),
            "the project is not under /tmp: {}",
            fx.root.display()
        );
        fx
    }
}

/// A project with two intents in the intents layout (`alpha` and `beta` of the space `default`), made
/// from `Fx::light_intent`: each intent holds the same log and the same head, and both build in the one code
/// repository. The flat folders are gone.
pub struct TwoIntents {
    _fx: Fx,
    pub root: PathBuf,
    pub state_base: PathBuf,
}

fn copy_intent_tree(from: &Path, to: &Path) {
    if from.is_dir() {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().flatten() {
            copy_intent_tree(&e.path(), &to.join(e.file_name()));
        }
    } else if from.is_file() {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::copy(from, to).unwrap();
    }
}

/// Seal the log copied into `default/<intent>` again with the intent's name inside every line, and
/// move that intent's head to the end of the new chain.
fn reseal_for_intent(fx: &Fx, root: &Path, state: &Path, intent: &str) {
    let key = fx.project().read_key().unwrap();
    let log = root
        .join("factory/spaces/default/intents")
        .join(intent)
        .join("log/events.jsonl");
    let Ok(text) = fs::read_to_string(&log) else {
        return;
    };
    let mut prev = String::new();
    let mut out = String::new();
    let mut n = 0u64;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut m: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line).unwrap();
        m.insert("_in".into(), format!("default/{intent}").into());
        m.insert("prev".into(), prev.clone().into());
        let h = bf::events::event_hash(&key, &prev, &m);
        m.insert("h".into(), h.clone().into());
        prev = h;
        n += 1;
        out.push_str(&serde_json::to_string(&m).unwrap());
        out.push('\n');
    }
    fs::write(&log, out).unwrap();
    let head = state.join("intents/default").join(intent).join("head.json");
    if let Ok(t) = fs::read_to_string(&head) {
        let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
        v["count"] = n.into();
        v["last_hash"] = prev.into();
        fs::write(&head, v.to_string()).unwrap();
    }
}

impl TwoIntents {
    pub fn new() -> TwoIntents {
        let fx = Fx::light_intent();
        let root = fx.root.clone();
        let state_base = fx.state_base.clone();
        let state = fx.project().state_dir();
        for i in ["alpha", "beta"] {
            let d = root.join("factory/spaces/default/intents").join(i);
            for sub in ["records", "receipts", "evidence", "log"] {
                copy_intent_tree(&root.join("factory").join(sub), &d.join(sub));
            }
            let sd = state.join("intents/default").join(i);
            for f in ["head.json", "tokens.json", "check-programs.json"] {
                if state.join(f).is_file() {
                    fs::create_dir_all(&sd).unwrap();
                    fs::copy(state.join(f), sd.join(f)).unwrap();
                }
            }
        }
        // The copied log of each intent is sealed again with its own name: an unnamed line
        // verifies only in the flat place, which is gone.
        for i in ["alpha", "beta"] {
            reseal_for_intent(&fx, &root, &state, i);
        }
        let checks = root.join("factory/checks.json");
        if checks.is_file() {
            fs::create_dir_all(root.join("factory/spaces/default")).unwrap();
            fs::copy(&checks, root.join("factory/spaces/default/checks.json")).unwrap();
            fs::remove_file(&checks).unwrap();
        }
        for sub in ["records", "receipts", "evidence", "log"] {
            let _ = fs::remove_dir_all(root.join("factory").join(sub));
        }
        for f in ["head.json", "tokens.json", "check-programs.json"] {
            let _ = fs::remove_file(state.join(f));
        }
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "two intents"]);
        TwoIntents {
            _fx: fx,
            root,
            state_base,
        }
    }

    /// Run the `bf` binary in the workspace with extra environment variables.
    pub fn bf_env(&self, args: &[&str], env: &[(&str, &str)]) -> Out {
        self._fx.bf_env(&self.root, args, "", env)
    }

    /// Run the `bf` binary in the workspace with a text on its standard input.
    pub fn bf_stdin(&self, args: &[&str], stdin: &str) -> Out {
        self._fx.bf_env(&self.root, args, stdin, &[])
    }

    /// Run the `bf` binary from another folder of the workspace (a working copy, say).
    pub fn bf_in(&self, dir: &Path, args: &[&str]) -> Out {
        self._fx.bf_env(dir, args, "", &[])
    }

    /// A text on the standard input and extra environment variables.
    pub fn bf_env_stdin(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Out {
        self._fx.bf_env(&self.root, args, stdin, env)
    }

    /// The same with extra environment variables.
    pub fn bf_env_in(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Out {
        self._fx.bf_env(dir, args, "", env)
    }

    /// The project with the intent `space`/`intent` in hand.
    pub fn project(&self, space: &str, intent: &str) -> bf::store::Project {
        let mut p = bf::store::Project::discover_in(&self.root, space, intent).unwrap();
        p.state_base = Some(self.state_base.clone());
        p.reload_policy().unwrap();
        p
    }
}

/// The lines of a log that fills every field of the state, in the shape the engine writes them, for a log that
/// already holds `held` lines: typed messages of two sessions with the ids of their prompts, a rejected one, a
/// gate that was approved and one that waits, a counted word and a forged one, a message a decision used, an
/// entry of the list, and the human-absent flag set, released, set again, kept and answered.
pub fn lines_that_fill_the_state(held: u64) -> Vec<(String, serde_json::Value)> {
    use bf::flow::decide::Act;
    use bf::flowcmd::events::{decision_added, word_recorded};
    use serde_json::json;
    let at = |n: u64| held + n;
    let turn = |text: &str, session: &str, prompt: &str| {
        json!({"text": text, "session": session, "prompt_id": prompt, "space": "default",
            "intent": "first", "count": 1, "transcript": "match", "conductor": true})
    };
    let approve = Act::ApproveGate {
        gate: "plan".into(),
        except: Vec::new(),
    };
    let absent = "/factory:human-absent";
    let rows = vec![
        ("human.turn", turn("please build the parser", "s1", "p-1")),
        (
            "gate.opened",
            json!({"gate": "plan", "gate_kind": "design"}),
        ),
        (
            "page.published",
            json!({"name": "gate-plan", "url": "https://example.com/pages/plan"}),
        ),
        ("human.turn", turn("I approve the plan.", "s1", "p-2")),
        (
            "word.recorded",
            word_recorded(
                at(4),
                "I approve the plan",
                at(3),
                std::slice::from_ref(&approve),
            ),
        ),
        (
            "gate.opened",
            json!({"gate": "second", "gate_kind": "design"}),
        ),
        ("human.turn", turn("use the intent beta", "s2", "p-3")),
        (
            "message.used",
            json!({"turn": at(7), "decision": "intent.use", "thing": "beta", "hash": "h1"}),
        ),
        (
            "human.turn.rejected",
            json!({"why": "no transcript", "session": "s2"}),
        ),
        (
            "decision.added",
            decision_added(
                "D-1",
                true,
                "One table.",
                "Less code.",
                "Split it.",
                "An hour.",
                "s1",
            ),
        ),
        (
            "word.recorded",
            word_recorded(at(1), "words nobody wrote", at(6), &[approve]),
        ),
        ("absent.session", json!({"session": "s9", "nested": true})),
        ("human.turn", turn(absent, "s1", "p-4")),
        ("absent.set", json!({"session": "s1", "turn": at(13)})),
        ("human.turn", turn("I'm here", "s1", "p-5")),
        (
            "absent.release",
            json!({"session": "s1", "by": "message", "turn": at(15)}),
        ),
        ("human.turn", turn(absent, "s1", "p-6")),
        ("absent.set", json!({"session": "s1", "turn": at(17)})),
        ("human.turn", turn(absent, "s1", "p-7")),
        (
            "absent.stay",
            json!({"session": "s1", "by": "message", "turn": at(19)}),
        ),
        ("human.turn", turn("how is it going?", "s2", "p-8")),
        // A message that a sync put behind the line before it, and a word that keeps the flag as it is.
        ("human.turn", {
            let mut moved = turn("I am away still", "s1", "p-9");
            moved["put_before"] = json!([{"from": at(21), "to": at(21)}]);
            moved
        }),
        (
            "word.recorded",
            word_recorded(at(22), "I am away still", 0, &[Act::SetAbsent { on: true }]),
        ),
        ("mode.set", json!({"mode": "strict"})),
        (
            "page.published",
            json!({"name": "gate-second", "url": "https://example.com/pages/second"}),
        ),
        (
            "human.turn",
            turn("Yes, but rename the button.", "s1", "p-10"),
        ),
        ("word.recorded", {
            let gate = "second".to_string();
            let why = bf::flow::decide::NoWhy::Change;
            let no = [Act::TurnDown { gate, why }];
            word_recorded(at(26), "Yes, but rename the button.", at(25), &no)
        }),
    ];
    rows.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// The fields of a state (as JSON) that hold nothing: a list, a map or a text with nothing in it, a number of
/// zero, a flag that is off, and nothing at all. The fields of the flag are looked at one by one.
pub fn empty_fields(state: &serde_json::Value) -> Vec<String> {
    use serde_json::Value;
    let empty = |v: &Value| match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    };
    let mut out = Vec::new();
    for (k, v) in state.as_object().unwrap() {
        if empty(v) {
            out.push(k.clone());
        }
        for (inner, x) in v.as_object().into_iter().flatten() {
            if matches!(k.as_str(), "absent" | "flow_positions") && empty(x) {
                out.push(format!("{k}.{inner}"));
            }
        }
    }
    out.sort();
    out
}

/// The human's answer that every file of the harness changed by hand below this `.claude` is replaced, as the installer
/// takes it. A text that a test makes up is of no release.
pub fn replacing(claude: &std::path::Path) -> Vec<String> {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../harness/claude/released.py"
    );
    let o = Command::new("python3")
        .args(["-B", script, "--judge"])
        .arg(claude)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success());
    let said = String::from_utf8(o.stdout).unwrap();
    let by_hand = said.lines().filter_map(|l| l.strip_prefix("hand "));
    let paths = by_hand.map(|l| l.split_once(' ').unwrap().1.to_string());
    let paths = paths.chain(["settings.json".to_string()]);
    paths.flat_map(|p| ["--replace".into(), p]).collect()
}

/// The installer's list in `claude` as an earlier install would have left it: it says the factory wrote these.
pub fn list_as_written(claude: &std::path::Path, paths: &[String]) {
    let files: Vec<serde_json::Value> = paths
        .iter()
        .map(|p| serde_json::json!({"path": p, "sha256": "0"}))
        .collect();
    std::fs::create_dir_all(claude).unwrap();
    let list = serde_json::json!({"version": "0", "files": files});
    std::fs::write(claude.join(".bf-harness"), list.to_string()).unwrap();
}
