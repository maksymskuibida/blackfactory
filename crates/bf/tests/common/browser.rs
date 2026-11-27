//! C-32, H-4: the page test runner. One call draws a sample through the joined page in a local headless Chrome at
//! 1280 by 800 or 390 by 844, in light or dark, runs a test script in the page and returns the script errors, the
//! blocked outside requests, the scroll positions and the focused element. It fails naming why when no Chrome is found.
//! `views/dev/browser.js` drives Chrome (D-67); every request that leaves the page is blocked (TH-9).

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// The Chrome to run: `BF_CHROME` when set, else the usual places and names. Err names why none was found.
pub fn find_chrome() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("BF_CHROME").filter(|p| !p.is_empty()) {
        let p = PathBuf::from(p);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(format!(
                "BF_CHROME names {}, which is not a file",
                p.display()
            ))
        };
    }
    let fixed = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/snap/bin/chromium",
    ];
    for f in fixed {
        if Path::new(f).is_file() {
            return Ok(PathBuf::from(f));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for n in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "chrome",
            ] {
                let p = dir.join(n);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    Err("no Chrome was found: set BF_CHROME to the path of a Chrome or Chromium program".into())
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
    let chrome =
        find_chrome().unwrap_or_else(|why| panic!("the page test runner cannot run: {why}"));
    let tmp = tempfile::TempDir::new().unwrap();
    let out = tmp.path().join("built");
    let b = Command::new("python3")
        .arg(views().join("dev/build.py"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("python3 is needed to join the page");
    assert!(
        b.status.success(),
        "the page build step failed: {}{}",
        String::from_utf8_lossy(&b.stdout),
        String::from_utf8_lossy(&b.stderr)
    );
    let text =
        std::fs::read_to_string(sample).unwrap_or_else(|e| panic!("{}: {e}", sample.display()));
    let data: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", sample.display()));
    let html = bf::view::render(&data, &out.join("page.html"))
        .unwrap_or_else(|e| panic!("{} did not render: {e:?}", sample.display()));
    let page = tmp.path().join("sample.html");
    std::fs::write(&page, html).unwrap();
    let script_file = tmp.path().join("test.js");
    std::fs::write(&script_file, script).unwrap();
    let init_file = tmp.path().join("init.js");
    std::fs::write(&init_file, init).unwrap();
    let (w, h) = size.px();
    let o = Command::new("node")
        .arg(views().join("dev/browser.js"))
        .arg("--chrome")
        .arg(&chrome)
        .arg("--page")
        .arg(&page)
        .args(["--width", &w.to_string(), "--height", &h.to_string()])
        .args(["--scheme", scheme.name()])
        .args(["--hash", hash])
        .args(["--motion", if reduce { "reduce" } else { "no-preference" }])
        .arg("--script")
        .arg(&script_file)
        .arg("--init")
        .arg(&init_file)
        .output()
        .expect("node is needed to drive Chrome");
    assert!(
        o.status.success(),
        "the page run of {} failed: {}",
        sample.display(),
        String::from_utf8_lossy(&o.stderr)
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
        panic!(
            "the page run printed no JSON ({e}): {}",
            String::from_utf8_lossy(&o.stdout)
        )
    });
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
    }
}
