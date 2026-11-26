//! C-32, TH-10, D-70: the shell and the parts name no outside address in a `src`, an `href`, an `@import`, a `url(`, an
//! `import` or a `fetch`, except the one stylesheet link to `fonts.googleapis.com` in the shell. The scan reads the
//! whole text of each file, code and style included, with comments left out.

use std::fs;
use std::path::{Path, PathBuf};

fn templates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/templates")
}

fn sources() -> Vec<(String, String)> {
    let mut v = vec![(
        "shell.html".to_string(),
        fs::read_to_string(templates().join("shell.html")).unwrap(),
    )];
    let mut parts: Vec<PathBuf> = fs::read_dir(templates().join("parts"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("html"))
        .collect();
    parts.sort();
    for p in parts {
        let name = format!("parts/{}", p.file_name().unwrap().to_string_lossy());
        v.push((name, fs::read_to_string(&p).unwrap()));
    }
    v
}

fn strip_html_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        match rest[i..].find("-->") {
            Some(j) => rest = &rest[i + j + 3..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Each outside address in `text`: a scheme address (`http:`, `https:`, `ws:`, `wss:`, `ftp:`) or a protocol-relative
/// address (`//host.name` right after a quote, a bracket or `=`). Returns the address up to its end.
fn addresses(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let b = text.as_bytes();
    let end_of = |from: usize| -> usize {
        let mut j = from;
        while j < b.len() && !matches!(b[j], b'"' | b'\'' | b'`' | b')' | b'>' | b' ' | b'\n' | b'\t' | b'<') {
            j += 1;
        }
        j
    };
    let mut i = 0;
    while i < b.len() {
        let rest = &b[i..];
        let scheme = ["https://", "http://", "wss://", "ws://", "ftp://"]
            .iter()
            .find(|s| rest.starts_with(s.as_bytes()) && (i == 0 || !b[i - 1].is_ascii_alphanumeric()));
        if let Some(s) = scheme {
            let j = end_of(i + s.len());
            found.push(text[i..j].to_string());
            i = j.max(i + 1);
            continue;
        }
        if rest.starts_with(b"//")
            && i > 0
            && matches!(b[i - 1], b'"' | b'\'' | b'`' | b'(' | b'=')
            && b.get(i + 2).map_or(false, |c| c.is_ascii_alphanumeric())
        {
            let j = end_of(i + 2);
            found.push(text[i..j].to_string());
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    found
}

/// Outside addresses of a file that are not allowed.
fn outside(name: &str, text: &str) -> Vec<String> {
    let t = strip_html_comments(text);
    addresses(&t)
        .into_iter()
        .filter(|a| {
            let font_link = name == "shell.html" && a.starts_with("https://fonts.googleapis.com/css2?");
            // a namespace name is an identifier, not a request
            let namespace = a == "http://www.w3.org/2000/svg" || a == "http://www.w3.org/1999/xlink";
            !font_link && !namespace
        })
        .collect()
}

#[test]
fn no_part_and_not_the_shell_names_an_outside_address() {
    let mut bad = Vec::new();
    for (name, src) in sources() {
        for a in outside(&name, &src) {
            bad.push(format!("{name}: {a}"));
        }
    }
    assert!(bad.is_empty(), "outside addresses:\n{}", bad.join("\n"));
}

#[test]
fn the_shell_holds_exactly_one_font_stylesheet_link_and_it_is_the_only_one() {
    let shell = fs::read_to_string(templates().join("shell.html")).unwrap();
    let t = strip_html_comments(&shell);
    let all = addresses(&t);
    let fonts: Vec<&String> = all
        .iter()
        .filter(|a| a.starts_with("https://fonts.googleapis.com/css2?"))
        .collect();
    assert_eq!(fonts.len(), 1, "{all:?}");
    assert!(
        t.contains("rel=\"stylesheet\"") && t.contains("href=\"https://fonts.googleapis.com/css2?"),
        "the font link is a stylesheet link"
    );
}

#[test]
fn the_scan_finds_each_kind_of_outside_address() {
    for bad in [
        "<img src=\"https://x.example/a.png\">",
        "<a href='http://x.example'>",
        "@import url(//x.example/a.css);",
        "background: url(https://x.example/a.png)",
        "import('https://x.example/m.js')",
        "fetch(\"//x.example/api\")",
        "new WebSocket('wss://x.example')",
    ] {
        assert_eq!(outside("parts/a.html", bad).len(), 1, "{bad}");
    }
    assert!(outside("parts/a.html", "<!-- https://x.example -->").is_empty());
    assert!(outside("parts/a.html", "fetch('/relative'); // a comment").is_empty());
    let link = "<link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family=A\">";
    assert!(outside("shell.html", link).is_empty());
    assert_eq!(outside("parts/a.html", link).len(), 1, "only the shell may carry it");
}
