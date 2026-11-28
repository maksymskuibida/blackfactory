//! C-32, R-11, T-8: no template part and not the shell holds an English phrase. A phrase is any text between tags, or
//! any value of a `title`, `alt`, `placeholder` or `aria-label` attribute, that holds a letter. Script and style code
//! and comments are left out: the words of the page come from the strings file and the page data.

use std::fs;
use std::path::{Path, PathBuf};

fn templates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../views/templates")
}

/// The shell and every part, by file name.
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

/// `text` with every `<open ...>...</close>` block (and every comment) taken out.
fn cut(text: &str, open: &str, close: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find(open) {
        out.push_str(&text[at..at + i]);
        let from = at + i + open.len();
        match lower[from..].find(close) {
            Some(j) => at = from + j + close.len(),
            None => {
                at = text.len();
                break;
            }
        }
    }
    out.push_str(&text[at..]);
    out
}

fn without_code(text: &str) -> String {
    // the two join markers of the shell are marks for the build step, not words
    let text = text.replace("/*PARTS*/", "").replace("/*BF_DATA*/", "");
    let t = cut(&text, "<!--", "-->");
    let t = cut(&t, "<script", "</script>");
    cut(&t, "<style", "</style>")
}

fn has_letter(s: &str) -> bool {
    // an entity such as `&nbsp;` or `&#8201;` is a mark, not a word
    let mut plain = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        plain.push_str(&rest[..i]);
        match rest[i..].find(';') {
            Some(j) if j <= 10 => rest = &rest[i + j + 1..],
            _ => {
                plain.push('&');
                rest = &rest[i + 1..];
            }
        }
    }
    plain.push_str(rest);
    plain.chars().any(|c| c.is_alphabetic())
}

/// Every phrase found in the markup of `html`: text between tags and the values of the four attributes.
fn phrases(html: &str) -> Vec<String> {
    let t = without_code(html);
    let b: Vec<char> = t.chars().collect();
    let mut found = Vec::new();
    let (mut i, mut text) = (0, String::new());
    while i < b.len() {
        if b[i] == '<' && b.get(i + 1).map_or(false, |c| c.is_alphabetic() || *c == '/') {
            if has_letter(&text) {
                found.push(format!("text: {}", text.trim()));
            }
            text.clear();
            let mut j = i + 1;
            let mut quote: Option<char> = None;
            let mut tag = String::new();
            while j < b.len() {
                match quote {
                    Some(q) => {
                        if b[j] == q {
                            quote = None;
                        }
                    }
                    None => {
                        if b[j] == '>' {
                            break;
                        }
                        if b[j] == '"' || b[j] == '\'' {
                            quote = Some(b[j]);
                        }
                    }
                }
                tag.push(b[j]);
                j += 1;
            }
            for attr in ["title", "alt", "placeholder", "aria-label"] {
                let mut from = 0;
                while let Some(k) = tag[from..].find(attr) {
                    let at = from + k;
                    from = at + attr.len();
                    let before_ok = tag[..at]
                        .chars()
                        .last()
                        .map_or(true, |c| c.is_whitespace() || c == '"' || c == '\'');
                    let rest = tag[from..].trim_start();
                    if before_ok && rest.starts_with('=') {
                        let v = rest[1..].trim_start();
                        let val: String = match v.chars().next() {
                            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or("").to_string(),
                            _ => v.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_string(),
                        };
                        if has_letter(&val) {
                            found.push(format!("{attr}: {val}"));
                        }
                    }
                }
            }
            i = j + 1;
        } else {
            text.push(b[i]);
            i += 1;
        }
    }
    if has_letter(&text) {
        found.push(format!("text: {}", text.trim()));
    }
    found
}

#[test]
fn no_part_and_not_the_shell_holds_a_phrase() {
    let mut bad = Vec::new();
    for (name, src) in sources() {
        for p in phrases(&src) {
            bad.push(format!("{name}: {p}"));
        }
    }
    assert!(
        bad.is_empty(),
        "English copy in the template (it belongs in views/contract/strings or the page data):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scan_finds_text_and_the_four_attributes_and_leaves_code_out() {
    let html = "<p>Hello</p><img alt=\"a pic\"><input placeholder='Find'><b title=\"T\" aria-label=\"x\"></b>\
                <script>var a = '<p>code</p>';</script><style>.a::after{content:\"x\"}</style><!-- <p>note</p> -->\
                <i>&nbsp;&#8201;</i><u>12 / 3</u><span title=\"\"></span>";
    let f = phrases(html);
    assert_eq!(
        f,
        vec![
            "text: Hello",
            "alt: a pic",
            "placeholder: Find",
            "title: T",
            "aria-label: x"
        ]
    );
}

#[test]
fn the_shell_and_the_parts_are_read() {
    let names: Vec<String> = sources().into_iter().map(|s| s.0).collect();
    assert!(names.contains(&"shell.html".to_string()));
    assert!(names.iter().filter(|n| n.starts_with("parts/")).count() >= 10);
}
