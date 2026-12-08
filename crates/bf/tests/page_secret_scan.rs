//! C-32, TH-12, TH-13: no sample and no page data that `bf view` prints holds a role token's shape, a token of the run,
//! a path into the engine's state folder or a home folder path, and no committed sample holds a `claude.ai` link
//! other than the made-up ones under `https://claude.ai/design/example`.
//!
//! A page kind whose module still refuses to build is skipped by name; the checkpoint suite runs this over every kind.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/samples")
}

/// A role token is 24 lower-case hex digits standing on their own.
fn token_shapes(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if hex(b[i]) && (i == 0 || !word(b[i - 1])) {
            let mut j = i;
            while j < b.len() && hex(b[j]) {
                j += 1;
            }
            if j - i == 24 && (j == b.len() || !word(b[j])) {
                out.push(text[i..j].to_string());
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// A home folder path or a path into a state folder, as text.
fn path_leaks(text: &str, extra: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for pat in [
        "/Users/",
        "/home/",
        "/root/",
        "C:\\Users\\",
        "~/",
        "/.bf/",
        ".local/state/blackfactory",
        "Library/Application Support/blackfactory",
        "/.local/state",
        "tokens.json",
    ] {
        if text.contains(pat) {
            out.push(pat.to_string());
        }
    }
    for e in extra {
        if !e.is_empty() && text.contains(e.as_str()) {
            out.push(e.clone());
        }
    }
    out
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut es: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            files_under(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every `claude.ai` link in `text` that is not under the made-up design example.
fn real_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("claude.ai") {
        let tail = &rest[i..];
        let link: String = tail
            .chars()
            .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')' | '>' | '<' | '\\'))
            .collect();
        let head = &rest[..i];
        let scheme_ok =
            head.ends_with("https://") || head.ends_with("http://") || head.ends_with("//");
        let allowed = scheme_ok
            && (link == "claude.ai/design/example"
                || link.starts_with("claude.ai/design/example/"));
        if !allowed {
            out.push(link);
        }
        rest = &tail["claude.ai".len()..];
    }
    out
}

fn home_values() -> Vec<String> {
    ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .filter(|h| h.len() > 3 && h != "/root")
        .collect()
}

#[test]
fn no_sample_holds_a_token_shape_a_state_folder_path_or_a_home_path() {
    let mut bad = Vec::new();
    let mut n = 0;
    for p in fs::read_dir(samples_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
    {
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        n += 1;
        let t = fs::read_to_string(&p).unwrap();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        for s in token_shapes(&t) {
            bad.push(format!("{name}: token shape {s}"));
        }
        for s in path_leaks(&t, &home_values()) {
            bad.push(format!("{name}: path {s}"));
        }
    }
    assert!(n >= 10, "the samples are found");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn no_committed_sample_links_to_a_real_claude_page() {
    let mut files = Vec::new();
    files_under(&samples_dir(), &mut files);
    let mut bad = Vec::new();
    for p in files {
        if let Ok(t) = fs::read_to_string(&p) {
            for l in real_links(&t) {
                bad.push(format!(
                    "{}: {l}",
                    p.strip_prefix(samples_dir()).unwrap().display()
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_scans_find_what_they_look_for() {
    assert_eq!(
        token_shapes("a 0123456789abcdef01234567 b"),
        vec!["0123456789abcdef01234567"]
    );
    assert!(token_shapes("0123456789abcdef012345678").is_empty());
    assert!(token_shapes("x0123456789abcdef01234567").is_empty());
    assert!(!path_leaks("see /Users/someone/x", &[]).is_empty());
    assert!(!path_leaks("at /tmp/state/abc", &["/tmp/state".to_string()]).is_empty());
    assert!(real_links("https://claude.ai/design/example/one").is_empty());
    assert_eq!(
        real_links("https://claude.ai/design/p/abc"),
        vec!["claude.ai/design/p/abc"]
    );
    assert_eq!(
        real_links("https://claude.ai/design/examples"),
        vec!["claude.ai/design/examples"]
    );
}

/// Every page kind with the arguments that name something on the fixture.
const KINDS: &[(&str, &[&str])] = &[
    ("index", &[]),
    ("gate", &["plan"]),
    ("questions", &["idea"]),
    ("ledger", &[]),
    ("plan", &[]),
    ("run", &[]),
    ("checkpoint", &["K-1"]),
    ("coverage", &[]),
    ("amendment", &["A-1"]),
    ("map", &[]),
    ("workspace", &[]),
    ("space", &[]),
    ("rules", &[]),
];

/// Kinds whose module still refuses to build, skipped by name until their unit lands.
/// When one starts to build, the test fails until it is removed from this list.
const WAITING: &[&str] = &[];

#[test]
fn no_page_data_of_a_started_run_holds_a_token_or_a_state_or_home_path() {
    let fx = Fx::tiny_run();
    fx.set_policy("tokens = false", "tokens = true");
    fx.must(&["amend", "open", "R-2", "--json"]);
    let next = fx.must(&["next", "--json"]).json();
    let mut live: Vec<String> = Vec::new();
    for d in next["directives"].as_array().cloned().unwrap_or_default() {
        if let Some(t) = d["token"].as_str() {
            live.push(t.to_string());
        }
    }
    let file = fs::read_to_string(fx.project().tokens_path()).unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&file) {
        for (_, t) in v.as_object().cloned().unwrap_or_default() {
            if let Some(t) = t.as_str() {
                live.push(t.to_string());
            }
        }
    }
    assert!(
        !live.is_empty(),
        "the fixture holds live role tokens: {next}"
    );
    let mut extra = home_values();
    extra.push(fx.state_base.to_string_lossy().to_string());
    extra.push(fx.state_dir().to_string_lossy().to_string());

    let (mut bad, mut skipped, mut scanned) = (Vec::new(), Vec::new(), 0);
    for (kind, args) in KINDS {
        let mut a = vec!["view", kind];
        a.extend_from_slice(args);
        a.push("--json");
        let o = fx.bf(&a);
        let all = o.all();
        let waiting = WAITING.contains(kind);
        if o.code != 0 {
            if waiting
                && (all.contains("is not built in this version") || all.contains("not a page kind"))
            {
                skipped.push(*kind);
                continue;
            }
            panic!("bf view {kind} failed: {all}");
        }
        assert!(
            !waiting,
            "{kind} now builds: remove it from WAITING so it is scanned"
        );
        scanned += 1;
        for t in &live {
            if o.stdout.contains(t.as_str()) {
                bad.push(format!("{kind}: a live token of the run"));
            }
        }
        for s in token_shapes(&o.stdout) {
            bad.push(format!("{kind}: token shape {s}"));
        }
        for s in path_leaks(&o.stdout, &extra) {
            bad.push(format!("{kind}: path {s}"));
        }
    }
    eprintln!("page kinds scanned: {scanned}; skipped until their unit lands: {skipped:?}");
    assert_eq!(
        scanned,
        KINDS.len() - WAITING.len(),
        "every kind not waiting is scanned"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
