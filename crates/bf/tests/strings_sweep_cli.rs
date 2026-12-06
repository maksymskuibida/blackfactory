//! U-37 (D-37, T-8): no text of the command layer (`src/cli.rs` and `src/cli/`) is written in the
//! code. The test reads the source of those files and fails on a string literal that reaches a
//! print, a refusal or an error, or that holds words of its own, outside the strings files. The
//! short list of exceptions is below, each with its reason.

use bf::strings;
use std::path::{Path, PathBuf};

/// Literals of the command layer that are not copy. Each is matched by its exact text.
const EXCEPTIONS: &[(&str, &str)] = &[
    (
        "required model:",
        "the head of a message that a hook payload carries is data matched, never shown",
    ),
    (
        "required model ",
        "the head of a message that a hook payload carries is data matched, never shown",
    ),
    (
        "not an answer",
        "a line of the test seam that stands for a judge's garbled answer; the guard reads it as data and no human sees it",
    ),
    (
        "{cfg}project_id = \"{project_id}\"\n",
        "a line of the project's config data file that carries a field name, not copy",
    ),
    (
        "{zone_id}:uiux-verifier",
        "the key of a role's token, an identifier and not copy",
    ),
    (
        "\n[[repo]]\nname = {}\npath = {}\nmain_branch = {}\n",
        "the lines of a repository table in the workspace data file: field names of a data form",
    ),
    (
        "{kind}-review",
        "the name of a check of a design stage, an identifier and not copy",
    ),
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Punct(char),
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\n') => {
                // A line continuation drops the new line and the indentation after it.
                let rest: String = it.clone().collect();
                let skip = rest.len() - rest.trim_start().len();
                for _ in 0..rest[..skip].chars().count() {
                    it.next();
                }
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn tokens(src: &str) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < c.len() {
        let ch = c[i];
        if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if ch == 'r' && matches!(c.get(i + 1), Some('"') | Some('#')) && {
            let mut j = i + 1;
            while c.get(j) == Some(&'#') {
                j += 1;
            }
            c.get(j) == Some(&'"')
        } {
            let mut j = i + 1;
            let mut hashes = 0;
            while c[j] == '#' {
                hashes += 1;
                j += 1;
            }
            j += 1;
            let start = j;
            loop {
                if c[j] == '"' && (0..hashes).all(|k| c.get(j + 1 + k) == Some(&'#')) {
                    break;
                }
                j += 1;
            }
            out.push(Tok::Str(c[start..j].iter().collect()));
            i = j + 1 + hashes;
        } else if ch == '"' {
            let mut j = i + 1;
            while c[j] != '"' {
                if c[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let raw: String = c[i + 1..j].iter().collect();
            out.push(Tok::Str(unescape(&raw)));
            i = j + 1;
        } else if ch == '\'' {
            if c.get(i + 1) == Some(&'\\') {
                let mut j = i + 2;
                while c[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
            } else if c.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else if ch.is_alphabetic() || ch == '_' {
            let mut j = i;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            out.push(Tok::Ident(c[i..j].iter().collect()));
            i = j;
        } else if ch.is_whitespace() {
            i += 1;
        } else {
            out.push(Tok::Punct(ch));
            i += 1;
        }
    }
    out
}

/// The tokens without a `#[cfg(test)]` item.
fn without_tests(toks: Vec<Tok>) -> Vec<Tok> {
    let marker: Vec<Tok> = ["#", "[", "cfg", "(", "test", ")", "]"]
        .iter()
        .map(|s| {
            if s.chars().all(|c| c.is_alphabetic()) {
                Tok::Ident(s.to_string())
            } else {
                Tok::Punct(s.chars().next().unwrap())
            }
        })
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if toks[i..].starts_with(&marker) {
            i += marker.len();
            while i < toks.len() && toks[i] != Tok::Punct('{') && toks[i] != Tok::Punct(';') {
                i += 1;
            }
            if toks.get(i) == Some(&Tok::Punct('{')) {
                let mut depth = 0;
                while i < toks.len() {
                    match toks[i] {
                        Tok::Punct('{') => depth += 1,
                        Tok::Punct('}') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            i += 1;
        } else {
            out.push(toks[i].clone());
            i += 1;
        }
    }
    out
}

/// The text with its named places and doubled braces taken out.
fn bare(s: &str) -> String {
    let s = s.replace("{{", "").replace("}}", "");
    let mut out = String::new();
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '{' => inside = true,
            '}' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

fn is_key(s: &str) -> bool {
    s.contains('.')
        && s.split('.').all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

const SINKS: &[&str] = &[
    "println",
    "print",
    "eprintln",
    "eprint",
    "write",
    "writeln",
    "format",
    "panic",
    "err",
    "refuse",
    "refuse_owned",
];
/// Calls whose string argument names a field of a record, which is data.
const ACCESSORS: &[&str] = &["s", "get", "get_mut", "contains_key"];
const LOOKUPS: &[&str] = &["t", "from_key", "raw"];

#[derive(Clone, PartialEq)]
enum Paren {
    Plain(String),
    Sink(String),
    Lookup,
    /// A data form (`json!`, `env!`): its field names are data, not words.
    Data,
}

/// The literals of a source text that are words of the command layer, outside the exceptions.
fn found(src: &str) -> Vec<String> {
    let toks = without_tests(tokens(src));
    let mut stack: Vec<Paren> = Vec::new();
    let mut hits = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Punct('(') => {
                let mut k = i;
                if k > 0 && toks[k - 1] == Tok::Punct('!') {
                    k -= 1;
                }
                let kind = match k.checked_sub(1).map(|k| &toks[k]) {
                    Some(Tok::Ident(n)) if LOOKUPS.contains(&n.as_str()) => Paren::Lookup,
                    Some(Tok::Ident(n)) if matches!(n.as_str(), "json" | "env") => Paren::Data,
                    Some(Tok::Ident(n)) if SINKS.contains(&n.as_str()) => Paren::Sink(n.clone()),
                    Some(Tok::Ident(n)) => Paren::Plain(n.clone()),
                    _ => Paren::Plain(String::new()),
                };
                stack.push(kind);
            }
            Tok::Punct(')') => {
                stack.pop();
            }
            Tok::Str(s) => {
                if stack.contains(&Paren::Lookup) || is_key(s) {
                    continue;
                }
                let prev = i.checked_sub(1).map(|k| &toks[k]);
                let text = bare(s);
                let has_letters = text.chars().any(|c| c.is_alphabetic());
                let words = text
                    .split_whitespace()
                    .filter(|w| w.chars().any(|c| c.is_alphabetic()))
                    .count();
                // A field name: an index `r["day"]` or the key of an accessor call `s(r, "id")`.
                let indexed =
                    prev == Some(&Tok::Punct('[')) && toks.get(i + 1) == Some(&Tok::Punct(']'));
                let accessed = matches!(stack.last(), Some(Paren::Plain(n)) if ACCESSORS.contains(&n.as_str()));
                if indexed || accessed {
                    continue;
                }
                // A literal with letters at any depth of a print, format, write or refusal call,
                // also inside an if/else or match that feeds it, is a word.
                let in_sink = stack
                    .iter()
                    .rev()
                    .find(|p| matches!(p, Paren::Sink(_) | Paren::Data))
                    .is_some_and(|p| matches!(p, Paren::Sink(_)));
                if (in_sink && has_letters) || words >= 2 {
                    if EXCEPTIONS.iter().any(|(e, _)| e == s) {
                        continue;
                    }
                    hits.push(s.clone());
                }
            }
            _ => {}
        }
    }
    hits
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn command_layer() -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut v = vec![src.join("cli.rs")];
    files(&src.join("cli"), &mut v);
    v.sort();
    v
}

#[test]
fn no_text_of_the_command_layer_is_written_in_code() {
    let mut bad = Vec::new();
    for f in command_layer() {
        let src = std::fs::read_to_string(&f).unwrap();
        for lit in found(&src) {
            bad.push(format!("{}: {:?}", f.display(), lit));
        }
    }
    assert!(
        bad.is_empty(),
        "{} literal(s) hold words outside the strings files:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn a_planted_print_is_found() {
    assert_eq!(
        found("fn f() { println!(\"Done\"); }"),
        vec!["Done".to_string()]
    );
    assert_eq!(
        found("fn f() { eprintln!(\"note: {n}\"); }"),
        vec!["note: {n}".to_string()]
    );
    assert_eq!(
        found("fn f() -> R<()> { Err(err(format!(\"cannot find {x}\"))) }"),
        vec!["cannot find {x}".to_string()]
    );
    assert_eq!(
        found("fn f() { println!(\"{}\", \"Finished\"); }"),
        vec!["Finished".to_string()]
    );
    assert_eq!(
        found("fn f() { format!(\"{}: {}\", x, if c { \"ok\" } else { \"PROBLEM\" }); }"),
        vec!["ok".to_string(), "PROBLEM".to_string()]
    );
    assert_eq!(
        found("fn f() { let m = \"no gates yet\"; }"),
        vec!["no gates yet".to_string()]
    );
}

#[test]
fn keys_places_and_tests_are_not_found() {
    assert!(found(
        "fn f() { println!(\"{}\", strings::t(\"cli.log.whole_hint\", &[(\"space\", s)])); }"
    )
    .is_empty());
    assert!(found("fn f() { println!(\"{{}}\"); println!(\"{ctx}\"); }").is_empty());
    assert!(found("// println!(\"Done\")\nfn f() {}").is_empty());
    assert!(
        found("#[cfg(test)]\nmod tests { fn f() { println!(\"Done\"); } }\nfn g() {}").is_empty()
    );
    assert!(found("fn f() { x.eq_ignore_ascii_case(\"required model:\"); }").is_empty());
}

#[test]
fn the_exceptions_are_few_and_each_has_a_reason() {
    assert!(EXCEPTIONS.len() <= 8);
    assert!(EXCEPTIONS.iter().all(|(_, why)| why.len() > 10));
}

#[test]
fn the_new_keys_have_text() {
    let new = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("strings/en/sweep_cli.toml"),
    )
    .unwrap();
    let table: toml::Table = new.parse().unwrap();
    assert!(!table.is_empty());
    for k in table.keys() {
        assert!(k.starts_with("cli."), "{k}");
        assert!(strings::raw(k).is_some(), "{k}");
    }
}
