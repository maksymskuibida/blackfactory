//! C-32, R-11, T-1, T-2: every page data file at the top of `views/samples/` (never its folders) is drawn through the
//! joined page in a headless Chrome at 1280 by 800 and 390 by 844, in light and in dark. A run fails on a script error,
//! on the page scrolling sideways, or on a blocked request other than the two font hosts of D-70.

mod common;
use common::browser::*;
use std::fs;
use std::path::{Path, PathBuf};

fn samples() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/samples");
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("json"))
        .collect();
    v.sort();
    v
}

const FONT_HOSTS: [&str; 2] = ["fonts.googleapis.com", "fonts.gstatic.com"];

fn font_request(url: &str) -> bool {
    FONT_HOSTS
        .iter()
        .any(|h| url.starts_with(&format!("https://{h}/")))
}

#[test]
fn every_sample_renders_at_both_sizes_in_both_schemes_without_error_or_sideways_scroll() {
    let all = samples();
    assert!(all.len() >= 10, "the samples are found: {all:?}");
    let mut bad = Vec::new();
    let views = [
        (Size::Desktop, Scheme::Light),
        (Size::Desktop, Scheme::Dark),
        (Size::Phone, Scheme::Light),
        (Size::Phone, Scheme::Dark),
    ];
    for s in &all {
        let name = s.file_name().unwrap().to_string_lossy().to_string();
        // the four views of a sample are drawn at once, and reported in the order size, scheme
        let runs: Vec<PageRun> = std::thread::scope(|scope| {
            let handles: Vec<_> = views
                .iter()
                .map(|&(size, scheme)| scope.spawn(move || run_sample(s, size, scheme, "return null;")))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (&(size, scheme), r) in views.iter().zip(&runs) {
            let at = format!("{name} at {:?} in {}", size.px(), scheme.name());
            for e in &r.errors {
                bad.push(format!("{at}: script error: {e}"));
            }
            if r.scrolls_sideways() {
                bad.push(format!("{at}: the page scrolls sideways: {}", r.scroll));
            }
            for u in r.blocked.iter().filter(|u| !font_request(u)) {
                bad.push(format!("{at}: blocked request {u}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_runner_reports_errors_blocked_requests_scroll_and_focus() {
    let sample = samples().into_iter().next().unwrap();
    let script = "
        window.setTimeout(() => { throw new Error('late boom'); }, 0);
        const i = document.createElement('input'); i.id = 'probe'; document.body.appendChild(i); i.focus();
        const w = document.createElement('div'); w.style.width = '5000px'; w.style.height = '1px'; document.body.appendChild(w);
        try { await fetch('https://outside.example/x'); } catch (e) {}
        const raf = () => new Promise(r => requestAnimationFrame(() => r()));
        const until = async (cond, ms) => {
            const end = performance.now() + ms;
            while (!cond()) { if (performance.now() > end) return false; await raf(); }
            return true;
        };
        let seen = false;
        const l = document.createElement('img');
        l.addEventListener('error', () => { seen = true; });
        l.src = 'https://outside.example/pic.png'; document.body.appendChild(l);
        await until(() => seen, 10000);
        return 7;";
    let r = run_sample(&sample, Size::Phone, Scheme::Dark, script);
    assert!(r.errors.iter().any(|e| e.contains("late boom")), "{:?}", r.errors);
    assert!(r.blocked.iter().any(|u| u.contains("outside.example/x")), "{:?}", r.blocked);
    assert!(r.blocked.iter().any(|u| u.contains("outside.example/pic.png")), "{:?}", r.blocked);
    assert!(r.scrolls_sideways(), "{}", r.scroll);
    assert_eq!(r.scroll["innerWidth"], 390);
    assert_eq!(r.focused["id"], "probe");
    assert_eq!(r.result, 7);
}

#[test]
fn the_colour_scheme_is_the_one_asked_for() {
    let sample = samples().into_iter().next().unwrap();
    let script = "return window.matchMedia('(prefers-color-scheme: dark)').matches;";
    assert_eq!(run_sample(&sample, Size::Desktop, Scheme::Dark, script).result, true);
    assert_eq!(run_sample(&sample, Size::Desktop, Scheme::Light, script).result, false);
}
