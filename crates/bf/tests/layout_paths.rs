//! U-8 (C-1, R-11, D-48, D-54, TH-10): the one door for every path of the engine.

use std::fs;
use std::path::PathBuf;

use bf::store::layout::{self, check_intent, check_space};

fn src_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn layout_paths_no_join_of_factory_or_dot_bf_outside_the_store() {
    let mut files = vec![];
    rs_files(&src_dir(), &mut files);
    let mut bad = vec![];
    for f in files {
        let rel = f
            .strip_prefix(src_dir())
            .unwrap()
            .to_string_lossy()
            .to_string();
        if rel == "store.rs" || rel.starts_with("store/") {
            continue;
        }
        let text = fs::read_to_string(&f).unwrap();
        for (n, l) in text.lines().enumerate() {
            let code = l.trim_start();
            if code.starts_with("//") {
                continue;
            }
            let builds = code.contains("join(")
                || code.contains("format!(")
                || code.contains("PathBuf::from(");
            let names_folder = ["\"factory\"", "\"factory/", "\".bf\"", "\".bf/"]
                .iter()
                .any(|w| code.contains(w));
            // A file of an intent reached through the workspace's flat folder names the wrong folder.
            let flat_join = [
                "idea.md",
                "checks.json",
                "wave.json",
                "records",
                "receipts",
                "evidence",
            ]
            .iter()
            .any(|f| {
                code.contains(&format!("factory().join(\"{f}\")"))
                    || code.contains(&format!("\"factory/{f}"))
            });
            if flat_join
                && !code.contains("rel ==")
                && !code.contains("`factory/")
            {
                bad.push(format!("{rel}:{}: {}", n + 1, l.trim()));
            }
            if builds && names_folder {
                bad.push(format!("{rel}:{}: {}", n + 1, l.trim()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "joins outside the store:\n{}",
        bad.join("\n")
    );
}

#[test]
fn layout_paths_reserved_names_are_refused() {
    assert!(check_space("log").is_err());
    assert!(check_space("seen").is_err());
    assert!(check_intent("default", "first").is_err());
    assert!(check_intent("other", "first").is_ok());
    assert_eq!(layout::RESERVED_SPACES, ["log", "seen"]);
    assert_eq!(layout::RESERVED_DEFAULT_INTENTS, ["first"]);
}

#[test]
fn layout_paths_names_with_dots_slash_or_length_are_refused() {
    for bad in [
        "..",
        "a/b",
        "../x",
        &"a".repeat(41),
        "",
        "Upper",
        "1abc",
        "a-1",
        "ab-9x",
        "x y",
    ] {
        assert!(check_space(bad).is_err(), "space {bad}");
        assert!(check_intent("docs", bad).is_err(), "intent {bad}");
    }
    for ok in ["docs", "new-site", "abc-1", &"a".repeat(40)] {
        assert!(check_space(ok).is_ok(), "{ok}");
        assert!(check_intent("docs", ok).is_ok(), "{ok}");
    }
}
