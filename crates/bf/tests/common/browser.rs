//! C-32, H-4: the page test runner. One call draws a sample through the joined page in a local headless Chrome at
//! 1280 by 800 or 390 by 844, in light or dark, runs a test script in the page and returns the script errors, the
//! blocked outside requests, the scroll positions and the focused element. It fails naming why when no Chrome is found.
//! `views/dev/browser.js` drives Chrome (D-67); every request that leaves the page is blocked (TH-9).
//! The runs go to the one shared broker of the checkout (D-72), which this file reaches or starts under a lock; when the
//! system refuses the socket, each run goes through `browser.js --page` in a private Chrome.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// 1280 by 800.
    Desktop,
    /// 390 by 844.
    Phone,
}

impl Size {
    pub fn px(self) -> (u32, u32) {
        match self {
            Size::Desktop => (1280, 800),
            Size::Phone => (390, 844),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

impl Scheme {
    pub fn name(self) -> &'static str {
        match self {
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }
}

/// What one page run found.
#[derive(Debug, Clone)]
pub struct PageRun {
    /// Script errors and error messages of the page, and of the test script.
    pub errors: Vec<String>,
    /// Each outside address the page asked for; every one was blocked.
    pub blocked: Vec<String>,
    /// `innerWidth`, `innerHeight`, `clientWidth`, `scrollWidth`, `scrollHeight`, `scrollX`, `scrollY`.
    pub scroll: Value,
    /// The focused element (`tag`, `id`, `class`, `text`, `label`), or null when none holds focus.
    pub focused: Value,
    /// What the test script returned, or null.
    pub result: Value,
    /// The browser that drew the page: `headless-shell` or `chrome`.
    pub browser_kind: String,
}

impl PageRun {
    /// The page is wider than the view: the page itself scrolls sideways.
    pub fn scrolls_sideways(&self) -> bool {
        let n = |k: &str| self.scroll[k].as_f64().unwrap_or(0.0);
        n("scrollWidth") > n("clientWidth").max(n("innerWidth")) + 0.5
    }
}

fn views() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views")
}

// ---- the browser (D-67) ----

/// `browser.js --which`, once per process: the program and its kind, or why none was found.
fn which() -> &'static Result<(PathBuf, String), String> {
    static WHICH: OnceLock<Result<(PathBuf, String), String>> = OnceLock::new();
    WHICH.get_or_init(|| {
        let o = Command::new("node")
            .arg(views().join("dev/browser.js"))
            .arg("--which")
            .output()
            .map_err(|e| format!("node is needed to find the browser: {e}"))?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
        }
        let v: Value = serde_json::from_slice(&o.stdout).map_err(|e| {
            format!(
                "browser.js --which printed no JSON ({e}): {}",
                String::from_utf8_lossy(&o.stdout)
            )
        })?;
        let p = v["path"]
            .as_str()
            .ok_or("browser.js --which named no path")?;
        let k = v["kind"].as_str().unwrap_or("").to_string();
        Ok((PathBuf::from(p), k))
    })
}

/// The browser to run, as `browser.js --which` finds it. Err names why none was found (with the install command on
/// macOS).
pub fn find_chrome() -> Result<PathBuf, String> {
    which().clone().map(|(p, _)| p)
}

// ---- flock ----

/// An open lock file held with `flock`; dropping it releases the lock.
struct Lock(fs::File);

fn lock(path: &Path) -> Lock {
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    loop {
        // SAFETY: the descriptor is open for the life of `f`.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } == 0 {
            break;
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            panic!("flock {}: {e}", path.display());
        }
    }
    Lock(f)
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: the descriptor is still open.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

// ---- the joined page ----

/// The key of the joined page: the sha256 of every file `views/dev/build.py` reads, that is the script itself,
/// `tokens/tokens.json`, `templates/shell.html`, `templates/page-parts.json`, every `templates/parts/*.html` and every `contract/strings/*.json`
/// (each under `views`, the parts and strings in name order), each with its relative name.
pub fn joined_key(views: &Path) -> String {
    let mut files: Vec<PathBuf> = vec![
        PathBuf::from("dev/build.py"),
        PathBuf::from("tokens/tokens.json"),
        PathBuf::from("templates/shell.html"),
        PathBuf::from("templates/page-parts.json"),
    ];
    for (dir, ext) in [("templates/parts", "html"), ("contract/strings", "json")] {
        let mut v: Vec<PathBuf> = fs::read_dir(views.join(dir))
            .unwrap_or_else(|e| panic!("{}: {e}", views.join(dir).display()))
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some(ext))
            .map(|p| Path::new(dir).join(p.file_name().unwrap()))
            .collect();
        v.sort();
        files.extend(v);
    }
    let mut h = Sha256::new();
    for f in files {
        let bytes = fs::read(views.join(&f))
            .unwrap_or_else(|e| panic!("{}: {e}", views.join(&f).display()));
        h.update(f.to_string_lossy().as_bytes());
        h.update([0]);
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    hex(&h.finalize())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The joined page, built once per content into `$CARGO_TARGET_TMPDIR/bf-joined/<key>/page.html`: built by
/// `build.py --out` under the key's lock into a temporary folder and renamed into place; read without a lock when present.
pub fn joined_page() -> PathBuf {
    static KEY: OnceLock<String> = OnceLock::new();
    let key = KEY.get_or_init(|| joined_key(&views()));
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bf-joined");
    let page = base.join(key).join("page.html");
    if page.is_file() {
        return page;
    }
    fs::create_dir_all(&base).unwrap();
    let _l = lock(&base.join(format!("{key}.lock")));
    if page.is_file() {
        return page;
    }
    let tmp = base.join(format!("{key}.tmp{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let b = Command::new("python3")
        .arg(views().join("dev/build.py"))
        .arg("--out")
        .arg(&tmp)
        .output()
        .expect("python3 is needed to join the page");
    assert!(
        b.status.success(),
        "the page build step failed: {}{}",
        String::from_utf8_lossy(&b.stdout),
        String::from_utf8_lossy(&b.stderr)
    );
    fs::rename(&tmp, base.join(key)).unwrap_or_else(|e| panic!("the joined page: {e}"));
    page
}

// ---- the broker (D-72) ----

/// Check a broker folder, creating it with mode 0700 when it is missing. Err names the folder and why.
fn check_dir(d: &Path) -> Result<(), String> {
    match fs::symlink_metadata(d) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(d)
            .map_err(|e| format!("the broker folder {} cannot be made: {e}", d.display())),
        Err(e) => Err(format!(
            "the broker folder {} cannot be read: {e}",
            d.display()
        )),
        Ok(m) => {
            if !m.is_dir() {
                return Err(format!("the broker folder {} is not a folder", d.display()));
            }
            // SAFETY: geteuid has no arguments and cannot fail.
            if m.uid() != unsafe { libc::geteuid() } {
                return Err(format!(
                    "the broker folder {} belongs to another user; use a folder of your own with mode 0700",
                    d.display()
                ));
            }
            let mode = m.permissions().mode() & 0o777;
            if mode & 0o077 != 0 {
                return Err(format!(
                    "the broker folder {} has mode {mode:o}; it must be 0700 (chmod 700 it)",
                    d.display()
                ));
            }
            Ok(())
        }
    }
}

/// The name of the shared broker folder (D-72): 16 hex of the sha256 over the checkout root, the sha256 of
/// `views/dev/browser.js` and the browser path from `--which`, so a changed `browser.js` or browser gets a new broker.
pub fn broker_key(root: &Path, browser_js: &Path, browser: &Path) -> String {
    let js = fs::read(browser_js).unwrap_or_else(|e| panic!("{}: {e}", browser_js.display()));
    let mut h = Sha256::new();
    h.update(root.to_string_lossy().as_bytes());
    h.update([0]);
    h.update(hex(&Sha256::digest(&js)).as_bytes());
    h.update([0]);
    h.update(browser.to_string_lossy().as_bytes());
    hex(&h.finalize())[..16].to_string()
}

/// The broker folder: `BF_PAGES_DIR` when set, else `/tmp/bf-pages-<uid>/<broker_key>`. The parent is `/tmp` and not
/// the temporary folder of the user because a socket path over 100 bytes is refused (macOS temporary folders are
/// long). It is checked (a folder of this user with mode 0700) and made when missing.
pub fn broker_dir() -> Result<PathBuf, String> {
    if let Some(d) = std::env::var_os("BF_PAGES_DIR").filter(|d| !d.is_empty()) {
        let d = PathBuf::from(d);
        check_dir(&d)?;
        return Ok(d);
    }
    // SAFETY: geteuid has no arguments and cannot fail.
    let uid = unsafe { libc::geteuid() };
    let parent = PathBuf::from(format!("/tmp/bf-pages-{uid}"));
    check_dir(&parent)?;
    let browser = find_chrome()?;
    let root = views().join("..");
    let root = root.canonicalize().unwrap_or(root);
    let d = parent.join(broker_key(&root, &views().join("dev/browser.js"), &browser));
    check_dir(&d)?;
    Ok(d)
}

enum Fail {
    /// The system refused the socket (EPERM, EACCES) or its path is too long: use the fallback.
    Refused(String),
    Other(String),
}

fn denied(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::EPERM) | Some(libc::EACCES))
}

fn connect(sock: &Path) -> Result<UnixStream, std::io::Error> {
    UnixStream::connect(sock)
}

/// A connection to the broker of `d`, starting the broker under the lock `d/start.lock` when none answers.
fn reach(d: &Path) -> Result<UnixStream, Fail> {
    let sock = d.join("sock");
    if sock.as_os_str().len() > 100 {
        return Err(Fail::Refused(format!(
            "the socket path {} is over 100 bytes",
            sock.display()
        )));
    }
    match connect(&sock) {
        Ok(s) => return Ok(s),
        Err(e) if denied(&e) => return Err(Fail::Refused(format!("{}: {e}", sock.display()))),
        Err(_) => {}
    }
    let _l = lock(&d.join("start.lock"));
    match connect(&sock) {
        Ok(s) => return Ok(s),
        Err(e) if denied(&e) => return Err(Fail::Refused(format!("{}: {e}", sock.display()))),
        Err(_) => {}
    }
    // a socket that refuses has no broker behind it
    let _ = fs::remove_file(&sock);
    // the broker's standard error is appended to its own log, which it removes when it stops cleanly
    let logfile = d.join("broker.log");
    let err = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&logfile)
            .map_err(|e| Fail::Other(format!("{}: {e}", logfile.display())))?
    };
    let mut cmd = Command::new("node");
    cmd.arg(views().join("dev/browser.js"))
        .arg("--serve")
        .arg(d)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(err)
        .process_group(0);
    if let Some(v) = std::env::var_os("BF_PAGES_DIR").filter(|v| !v.is_empty()) {
        cmd.env("BF_PAGES_DIR", v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| Fail::Other(format!("the broker could not start: {e}")))?;
    let began = Instant::now();
    loop {
        match connect(&sock) {
            Ok(s) => {
                // reap the broker when it exits, so it never stays a zombie of this process
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(s);
            }
            Err(e) if denied(&e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Fail::Refused(format!("{}: {e}", sock.display())));
            }
            Err(_) => {}
        }
        if let Ok(Some(st)) = child.try_wait() {
            let text = log_tail(d);
            if text.contains("EPERM") || text.contains("EACCES") {
                return Err(Fail::Refused(text));
            }
            return Err(Fail::Other(format!(
                "the broker stopped at its start ({st}); the last lines of its log: {text}"
            )));
        }
        if began.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fail::Other(format!(
                "the broker did not listen within 120 seconds (load average {}); the last lines of its log: {}",
                load_average(),
                log_tail(d)
            )));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The last 10 lines of the broker's log, or a note that there is none.
fn log_tail(d: &Path) -> String {
    let t = fs::read_to_string(d.join("broker.log")).unwrap_or_default();
    let lines: Vec<&str> = t.lines().collect();
    if lines.is_empty() {
        return "none".into();
    }
    lines[lines.len().saturating_sub(10)..].join(" | ")
}

fn load_average() -> String {
    let mut l = [0f64; 3];
    // SAFETY: the buffer holds the 3 numbers asked for.
    let n = unsafe { libc::getloadavg(l.as_mut_ptr(), 3) };
    if n < 1 {
        return "unknown".into();
    }
    l[..n as usize]
        .iter()
        .map(|x| format!("{x:.2}"))
        .collect::<Vec<_>>()
        .join(" ")
}

enum Talk {
    /// The broker sent no `queued` line: it was going away.
    NoQueued,
    Fail(Fail),
}

/// Send one request line and read the `queued` line and the answer.
fn talk(mut s: UnixStream, d: &Path, req: &Value) -> Result<Value, Talk> {
    let other = |m: String| Talk::Fail(Fail::Other(m));
    s.set_read_timeout(Some(Duration::from_secs(300))).ok();
    let line = format!("{req}\n");
    if s.write_all(line.as_bytes()).is_err() {
        return Err(Talk::NoQueued);
    }
    // the broker allows a half-closed socket after the request line
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut r = BufReader::new(s);
    let mut first = String::new();
    match r.read_line(&mut first) {
        Ok(n) if n > 0 => {}
        _ => return Err(Talk::NoQueued),
    }
    let v: Value = serde_json::from_str(first.trim())
        .map_err(|e| other(format!("the broker sent no JSON ({e}): {first}")))?;
    if let Some(e) = v.get("error") {
        return Err(other(format!("the broker refused the run: {e}")));
    }
    if v["queued"] != true {
        return Err(other(format!("the broker sent no queued line: {first}")));
    }
    let mut second = String::new();
    match r.read_line(&mut second) {
        Ok(n) if n > 0 => {}
        Ok(_) => {
            return Err(other(format!(
                "the broker closed the socket before it answered (load average {}); the last lines of its log: {}",
                load_average(),
                log_tail(d)
            )))
        }
        Err(e) => return Err(other(format!("the broker's answer was not read: {e}"))),
    }
    let v: Value = serde_json::from_str(second.trim())
        .map_err(|e| other(format!("the broker's answer is no JSON ({e}): {second}")))?;
    if let Some(e) = v.get("error") {
        return Err(other(format!("the page run failed: {e}")));
    }
    Ok(v)
}

fn via_broker(req: &Value) -> Result<Value, Fail> {
    let d = broker_dir().map_err(Fail::Other)?;
    for attempt in 0..2 {
        match talk(reach(&d)?, &d, req) {
            Ok(v) => return Ok(v),
            Err(Talk::Fail(f)) => return Err(f),
            // the one new start: the broker was going away, so the next reach starts a new one
            Err(Talk::NoQueued) => {
                if attempt == 1 {
                    return Err(Fail::Other("the broker sent no queued line twice".into()));
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
    unreachable!()
}

/// One run in a private Chrome through `browser.js --page`.
fn via_page(req: &Value, tmp: &Path) -> Value {
    let s = |k: &str| req[k].as_str().unwrap_or("").to_string();
    let script_file = tmp.join("test.js");
    fs::write(&script_file, s("script")).unwrap();
    let init_file = tmp.join("init.js");
    fs::write(&init_file, s("init")).unwrap();
    let o = Command::new("node")
        .arg(views().join("dev/browser.js"))
        .arg("--page")
        .arg(s("page"))
        .args(["--width", &req["width"].to_string()])
        .args(["--height", &req["height"].to_string()])
        .args(["--scheme", &s("scheme")])
        .args(["--hash", &s("hash")])
        .args(["--motion", &s("motion")])
        .args(if req["touch"] == true {
            &["--touch"][..]
        } else {
            &[][..]
        })
        .arg("--script")
        .arg(&script_file)
        .arg("--init")
        .arg(&init_file)
        .output()
        .expect("node is needed to drive Chrome");
    assert!(
        o.status.success(),
        "the page run of {} failed: {}",
        s("page"),
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
        panic!(
            "the page run printed no JSON ({e}): {}",
            String::from_utf8_lossy(&o.stdout)
        )
    })
}

/// Draw `sample` (a page data file) through the joined page at `size` in `scheme`, run `script` (the body of an
/// async function in the page) and return what was found. Panics, naming the reason, when no Chrome is found or the
/// run could not be made.
pub fn run_sample(sample: &Path, size: Size, scheme: Scheme, script: &str) -> PageRun {
    run_sample_motion(sample, size, scheme, false, script)
}

/// As `run_sample`, with the page opened at `hash` (such as `#C-2`, or empty for none).
pub fn run_sample_at(
    sample: &Path,
    size: Size,
    scheme: Scheme,
    hash: &str,
    script: &str,
) -> PageRun {
    run_sample_full(sample, size, scheme, hash, false, script)
}

/// As `run_sample`, with `prefers-reduced-motion: reduce` emulated when `reduce` is set. The script may press real
/// keys with `await window.bfKey('Enter')`.
pub fn run_sample_motion(
    sample: &Path,
    size: Size,
    scheme: Scheme,
    reduce: bool,
    script: &str,
) -> PageRun {
    run_sample_full(sample, size, scheme, "", reduce, script)
}

/// The one runner: page opened at `hash`, with reduced motion emulated when `reduce` is set.
pub fn run_sample_full(
    sample: &Path,
    size: Size,
    scheme: Scheme,
    hash: &str,
    reduce: bool,
    script: &str,
) -> PageRun {
    run_sample_init(sample, size, scheme, hash, reduce, "", script)
}

/// As `run_sample_full`, with `init` (script text, may be empty) run in the page before any script of its own.
pub fn run_sample_init(
    sample: &Path,
    size: Size,
    scheme: Scheme,
    hash: &str,
    reduce: bool,
    init: &str,
    script: &str,
) -> PageRun {
    run_core(sample, size, scheme, hash, reduce, init, false, script)
}

/// What the publish skeleton puts before every page: the doctype (standards mode) and the viewport tag, so a touch
/// phone lays the page out at its own width as the published page is.
const VIEWPORT: &str = "<!doctype html>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1,viewport-fit=cover\">\n";

/// As `run_sample` at phone size, with the page emulated as a touch phone and opened as the publish skeleton opens it.
/// The script may swipe one finger through the compositor with `await window.bfSwipe(x1, y1, x2, y2)`.
pub fn run_sample_touch(sample: &Path, script: &str) -> PageRun {
    run_core(
        sample,
        Size::Phone,
        Scheme::Light,
        "",
        false,
        "",
        true,
        script,
    )
}

/// As `run_sample`, with the page drawn from every part of the template, the way a page was drawn before it was cut down to
/// the parts of its kind. Tests compare the two.
pub fn run_sample_whole(sample: &Path, size: Size, scheme: Scheme, script: &str) -> PageRun {
    run_core_with(true, sample, size, scheme, "", false, "", false, script)
}

#[allow(clippy::too_many_arguments)]
fn run_core(
    sample: &Path,
    size: Size,
    scheme: Scheme,
    hash: &str,
    reduce: bool,
    init: &str,
    touch: bool,
    script: &str,
) -> PageRun {
    run_core_with(
        false, sample, size, scheme, hash, reduce, init, touch, script,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_core_with(
    whole: bool,
    sample: &Path,
    size: Size,
    scheme: Scheme,
    hash: &str,
    reduce: bool,
    init: &str,
    touch: bool,
    script: &str,
) -> PageRun {
    if let Err(why) = find_chrome() {
        panic!("the page test runner cannot run: {why}");
    }
    let page_html = joined_page();
    let text = fs::read_to_string(sample).unwrap_or_else(|e| panic!("{}: {e}", sample.display()));
    let data: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", sample.display()));
    let html = if whole {
        bf::view::render_whole(&data, &page_html)
    } else {
        bf::view::render(&data, &page_html)
    }
    .unwrap_or_else(|e| panic!("{} did not render: {e:?}", sample.display()));
    let tmp = tempfile::TempDir::new().unwrap();
    let page = tmp.path().join("sample.html");
    fs::write(
        &page,
        if touch {
            format!("{VIEWPORT}{html}")
        } else {
            html
        },
    )
    .unwrap();
    let (w, h) = size.px();
    let req = serde_json::json!({
        "page": page.to_string_lossy(),
        "width": w,
        "height": h,
        "scheme": scheme.name(),
        "motion": if reduce { "reduce" } else { "no-preference" },
        "hash": hash,
        "script": script,
        "init": init,
        "touch": touch,
        "timeout_ms": 180000,
    });
    static FALLBACK: AtomicBool = AtomicBool::new(false);
    static SAID: AtomicBool = AtomicBool::new(false);
    let v = if FALLBACK.load(Ordering::SeqCst) {
        via_page(&req, tmp.path())
    } else {
        match via_broker(&req) {
            Ok(v) => v,
            Err(Fail::Other(why)) => {
                panic!("the page run of {} failed: {why}", sample.display())
            }
            Err(Fail::Refused(why)) => {
                FALLBACK.store(true, Ordering::SeqCst);
                if !SAID.swap(true, Ordering::SeqCst) {
                    println!(
                        "page runner: the system refused the broker socket ({why}); each run now starts its own Chrome"
                    );
                }
                via_page(&req, tmp.path())
            }
        }
    };
    let list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .map(|a| {
                a.iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    PageRun {
        errors: list("errors"),
        blocked: list("blocked"),
        scroll: v["scroll"].clone(),
        focused: v["focused"].clone(),
        result: v["result"].clone(),
        browser_kind: v["browser_kind"].as_str().unwrap_or("").to_string(),
    }
}

/// A script helper for tests of a section head's counts: `countPieces(box)` gives the text of each run of text in the box, in
/// order, so a test reads the counts with a separator between them and not only as one string.
pub const COUNT_PIECES: &str = "
    const countPieces = box => {
      const out = [], w = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
      while (w.nextNode()) { const t = w.currentNode.nodeValue.trim(); if (t) out.push(t); }
      return out;
    };
";

/// Fails when the counts of a section head run together in the page's text (`4 threats2 threats`), when one piece holds two
/// counts, when a count is drawn twice, or when the text is not its pieces with one space between them. `text` is the box's
/// whole text and `pieces` is what `countPieces` gave.
pub fn assert_counts_not_glued(what: &str, text: &str, pieces: &[String]) {
    fn runs_together(s: &str) -> bool {
        let c: Vec<char> = s.chars().collect();
        c.windows(2)
            .any(|w| w[0].is_alphabetic() && w[1].is_ascii_digit())
    }
    assert!(
        !runs_together(text),
        "{what}: the counts run together in the page text: {text:?}"
    );
    assert!(
        pieces.len() >= 2,
        "{what}: expected at least two counts, read {pieces:?}"
    );
    let mut seen: Vec<&String> = Vec::new();
    for p in pieces {
        let numbers = p
            .split(|c: char| !c.is_ascii_digit())
            .filter(|g| !g.is_empty())
            .count();
        assert!(
            numbers <= 1,
            "{what}: one piece holds two counts: {p:?} in {pieces:?}"
        );
        assert!(
            !runs_together(p),
            "{what}: a piece runs together: {p:?} in {pieces:?}"
        );
        assert!(
            !seen.contains(&p),
            "{what}: {p:?} is drawn twice in {pieces:?}"
        );
        seen.push(p);
    }
    assert_eq!(
        text,
        pieces.join(" "),
        "{what}: the text is not its pieces with one space between them"
    );
}
