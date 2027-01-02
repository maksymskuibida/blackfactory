//! T-6 (every refusal has four parts), T-8 (no network code) and a few input-handling checks.

use std::fs;
use std::path::Path;

/// The same scan as t8 makes in `src`, for every file in the subfolders below `dir`.
fn scan_dir_for_banned(dir: &Path, banned: &[&str]) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            scan_dir_for_banned(&e.path(), banned);
            continue;
        }
        let t = fs::read_to_string(e.path()).unwrap();
        for b in banned {
            let hits: Vec<&str> = t
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .filter(|l| l.contains(b))
                .collect();
            assert!(
                hits.is_empty(),
                "{} contains `{b}`: {hits:?}",
                e.path().display()
            );
        }
    }
}

#[test]
fn t8_the_engine_has_no_network_code() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let banned = [
        "std::net",
        "TcpStream",
        "UdpSocket",
        "reqwest",
        "hyper",
        "ureq",
        "tokio",
        "async fn",
        "http://",
        "https://",
    ];
    for e in fs::read_dir(&src).unwrap().flatten() {
        if e.path().is_dir() {
            scan_dir_for_banned(&e.path(), &banned);
            continue;
        }
        let t = fs::read_to_string(e.path()).unwrap();
        for b in banned {
            // The test module of this very check and doc comments are allowed to mention nothing: scan code only.
            let hits: Vec<&str> = t
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .filter(|l| l.contains(b))
                .collect();
            assert!(
                hits.is_empty(),
                "{} contains `{b}`: {hits:?}",
                e.path().display()
            );
        }
    }
    let lock =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock")).unwrap();
    for c in [
        "reqwest",
        "hyper",
        "ureq",
        "tokio",
        "curl",
        "isahc",
        "openssl",
        "rustls",
        "async-std",
        "mio",
    ] {
        assert!(
            !lock.contains(&format!("name = \"{c}\"")),
            "dependency {c} found"
        );
    }
}


/// Ids that fixtures use and that no commit has. A new one goes here only when it is made up.
const MADE_UP_IDS: &[&str] = &[
    "00aa00aa00aa00aa", "00bb00bb00bb00bb", "00cc00cc00cc00cc", "00dd00dd00dd00dd", "00ee00ee00ee00ee",
    "0a1b2c3d", "0123456789ab", "0123456789abcdef", "0123456789abcdef0123456789abcdef",
    "0123456789abcdef0123456789abcdef01234567", "0123abcd", "1a2b3c4d", "1f0c9a2e", "3f9c1a7e5b2d4c60",
    "5e6f7a8b", "77ab01cd", "abc1234", "abc123def4567890", "abcd0123", "abcdef012345", "abcdef0123456789",
    "ba9876543210", "ffff0000",
];

/// Real ids that the code or a measurement record holds as data, each in its one file.
const DATA_IDS: &[(&str, &str)] = &[
    ("tools/light-verify/harness/knowledge-check.sh", "0eabdb72"),
    ("tools/light-verify/harness/old-hooks-check.sh", "0eabdb72"),
    ("tools/light-verify/record/released-engines.txt", "0dc99919"),
    ("tools/light-verify/record/released-engines.txt", "cabc7dea"),
    ("tools/light-verify/record/released-engines.txt", "d8128539"),
    ("tools/light-verify/record/released-engines.txt", "620f42e8"),
    ("tools/light-verify/record/released-engines.txt", "579f8521"),
    ("tools/measures/git-spawn-spike.toml", "1f7d8f6"),
    ("tools/measures/suite-baseline.toml", "26ebeda79"),
    ("tools/measures/suite-baseline.toml", "36509eca8cadebae5342e31ebbf570185cbb2a29"),
    ("tools/measures/suite-baseline.toml", "5f94df478"),
];

/// The ids a line names: 7 to 40 hex digits that stand as a word of their own with both a digit and a letter in
/// it, or that follow the word `commit`, whatever they are made of. Session ids (8-4-4-4-12) are not ids of this kind.
fn ids_of(line: &str) -> Vec<String> {
    let mut text = line.replace("\\n", " ").replace("\\t", " ");
    let uuid_at = |b: &[u8], i: usize| {
        b.len() >= i + 36
            && b[i..i + 36].iter().enumerate().all(|(n, c)| match n {
                8 | 13 | 18 | 23 => *c == b'-',
                _ => c.is_ascii_hexdigit(),
            })
    };
    let mut i = 0;
    while i < text.len() {
        if uuid_at(text.as_bytes(), i) {
            text.replace_range(i..i + 36, " ");
        }
        i += 1;
    }
    let mut out = Vec::new();
    let mut last = String::new();
    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if word.is_empty() {
            continue;
        }
        let hex = (7..=40).contains(&word.len()) && word.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        let mixed = word.bytes().any(|c| c.is_ascii_digit()) && word.bytes().any(|c| c.is_ascii_alphabetic());
        if hex && (mixed || last.eq_ignore_ascii_case("commit")) {
            out.push(word.to_string());
        }
        last = word.to_string();
    }
    out
}

/// No comment, string or document names a commit of this repository: an id means nothing to a reader once the
/// history it points into is rewritten or squashed. Every tracked text file under the four folders is read whole,
/// but for the recorded projects in `crates/bf/tests/fixtures`, whose logs are made of ids, and this file.
#[test]
fn no_text_names_a_commit_id() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z", "--", "crates", "tools", "docs", "harness"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let names = String::from_utf8(o.stdout).unwrap();
    let mut hits = Vec::new();
    let mut read = 0;
    for name in names.split('\0').filter(|n| !n.is_empty()) {
        if name.starts_with("crates/bf/tests/fixtures/") || name == "crates/bf/tests/hygiene.rs" {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join(name)) else {
            continue;
        };
        read += 1;
        for (n, line) in text.lines().enumerate() {
            for id in ids_of(line) {
                if !MADE_UP_IDS.contains(&id.as_str()) && !DATA_IDS.contains(&(name, id.as_str())) {
                    hits.push(format!("{name}:{}: {id}", n + 1));
                }
            }
        }
    }
    assert!(read > 500, "read only {read} files");
    assert!(hits.is_empty(), "an id that reads as a commit's, say what it was instead:\n{}", hits.join("\n"));
}
