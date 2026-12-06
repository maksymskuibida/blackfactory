//! The sweep of the engine outside the command layer (T-8, D-37, U-42): every text the engine shows a
//! human comes from a key of a strings file. The test reads the engine's source in this unit's
//! folders and files and fails on a string literal that reaches a print, a refusal or a view label,
//! or reads as a sentence, outside `strings.rs`. `cli/` is swept by the command layer's own unit and
//! `view/` by the unit that writes `view/workspace.rs`.
//!
//! What the test does not count as a text shown to a human, by form:
//! - a key (`cli.state.line`) and the name of a place (`("path", ..)`);
//! - a literal that is compared, searched for, matched against, or named to a program: it sits after
//!   `==`, `.contains(`, `.starts_with(`, `.replace(` and the like, in a match arm's pattern, in
//!   `.expect(`, `panic!(`, `assert!(`, `Command::new(` or `.arg(`;
//! - a command line (`bf status`, `cargo fmt`) and a sandbox profile (`(deny network*)`), which are
//!   programs and not wording;
//! - one word of a data name (`"title"`), unless it is the argument of a print or a refusal itself.
//!
//! Everything else that is listed here, with its reason, is in `EXCEPTIONS`.

use bf::strings;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The folders of the sweep, under `src/`.
const DIRS: &[&str] = &[
    "run",
    "scope",
    "checks",
    "roles",
    "store",
    "events",
    "session",
    "spacefiles",
    "ckfix",
];

/// The files of the sweep, under `src/`.
const FILES: &[&str] = &[
    "amend",
    "checks",
    "ckfix",
    "ckreview",
    "doctor",
    "enforce",
    "events",
    "evidence",
    "gates",
    "gitx",
    "guard",
    "ledger",
    "legal",
    "lib",
    "lock",
    "main",
    "plan",
    "preset",
    "programs",
    "refusal",
    "roles",
    "run",
    "sandbox",
    "scan",
    "schema",
    "scope",
    "shellparse",
    "statusline",
    "store",
    "strings",
    "uiux",
    "util",
    "view",
    "wavecheck",
    "session",
    "adapter",
    "spaces",
    "intents",
    "decisions",
    "guardtable",
    "policy",
    "cost",
    "waits",
    "summary",
    "spacefiles",
    "knowledge",
    "rules",
];

/// The reviewed list of literals that are no text shown to a human although they read as one: the
/// file under `src/`, the literal as it reads, and the reason. A literal that is not in the source any
/// more fails the test, so the list cannot hold a dead entry.
const EXCEPTIONS: &[(&str, &str, &str)] = &[
    (
        "gates.rs",
        "The app was quit while you were working. Please continue from where you left off.",
        "the sentence the host writes when the app was quit, matched against a prompt",
    ),
    (
        "policy.rs",
        "go ahead",
        "a word of the approval vocabulary that the human's words are matched against",
    ),
    (
        "policy.rs",
        "merge it",
        "a word of the approval vocabulary that the human's words are matched against",
    ),
    (
        "scope.rs",
        "instruction file",
        "a mark kept in a record of the scope, compared and not shown as a sentence",
    ),
    (
        "scope.rs",
        "new source file",
        "a mark kept in a record of the scope, compared and not shown as a sentence",
    ),
    (
        "scope.rs",
        "source file after three",
        "a mark kept in a record of the scope, compared and not shown as a sentence",
    ),
    (
        "scope/fmtproof.rs",
        "format only",
        "the mark of a format-only change, a value of a record field",
    ),
    (
        "uiux.rs",
        "WCAG 2.2 level AA",
        "the default accessibility standard, a value of a record field",
    ),
    (
        "uiux.rs",
        "accessibility standard",
        "the title that the decision record is looked up by",
    ),
    (
        "ckreview.rs",
        "built and run",
        "a word of the report vocabulary for how an area was probed, a value of a record field",
    ),
    (
        "ckreview.rs",
        "probed with a test of its own",
        "a word of the report vocabulary for how an area was probed, a value of a record field",
    ),
    (
        "gitx.rs",
        "user.name=Black Factory",
        "the git configuration the engine passes to git",
    ),
    (
        "scan.rs",
        "go install github.com/google/go-licenses@latest",
        "the command that installs a licence tool, shown as a command",
    ),
    (
        "sandbox.rs",
        "probe {}",
        "a line of the test seam's probe file, read by tests and never shown",
    ),
    (
        "run/land.rs",
        "Land ",
        "the start of the engine's own merge subject, written and parsed back by one constant (F-1151)",
    ),
    (
        "scan.rs",
        " OR ",
        "the operator that joins licence names in an SPDX expression, data and not wording",
    ),
    (
        "ckreview.rs",
        "{k}\n{result}\nreviewer\n{}\n{}",
        "the input of a digest of a review round, hashed and never shown",
    ),
    (
        "summary.rs",
        "summary\n{body}",
        "the input of a digest of a summary, hashed and never shown",
    ),
    (
        "scope.rs",
        "{f}diff\n{}\n{f}\n",
        "the input of a digest of a diff, hashed and never shown",
    ),
    (
        "policy.rs",
        "# Black Factory policy…",
        "the default policy file, a template the engine parses back, kept in code (F-1151)",
    ),
];

/// The most exceptions the list may hold. A new text moves into a key; it is not added here.
const MAX_EXCEPTIONS: usize = 20;

/// A string literal of the source: where it starts and ends (the quotes and a `r`/`b` prefix included)
/// and what is between the quotes.
struct Lit {
    start: usize,
    end: usize,
    raw: String,
    is_raw: bool,
}

/// The literals of a source and its skeleton: the same bytes, with the inside of every literal, char
/// and comment made `x` or blank, so that brackets can be matched without reading a text.
fn lex(src: &str) -> (Vec<Lit>, Vec<u8>) {
    let b = src.as_bytes();
    let n = b.len();
    let mut sk = b.to_vec();
    let mut lits = Vec::new();
    let mut i = 0;
    while i < n {
        let c = b[i];
        if b[i..].starts_with(b"//") {
            let j = src[i..].find('\n').map(|k| i + k).unwrap_or(n);
            for k in i..j {
                sk[k] = b' ';
            }
            i = j;
            continue;
        }
        if b[i..].starts_with(b"/*") {
            let j = src[i..].find("*/").map(|k| i + k + 2).unwrap_or(n);
            for k in i..j {
                if b[k] != b'\n' {
                    sk[k] = b' ';
                }
            }
            i = j;
            continue;
        }
        let prev_ident = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if (c == b'r' || (c == b'b' && b.get(i + 1) == Some(&b'r'))) && !prev_ident {
            let mut j = i + if c == b'b' { 2 } else { 1 };
            let mut hashes = 0;
            while b.get(j) == Some(&b'#') {
                hashes += 1;
                j += 1;
            }
            if b.get(j) == Some(&b'"') {
                let st = j + 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let end = src[st..].find(&close).map(|k| st + k).unwrap_or(n);
                let e2 = (end + close.len()).min(n);
                lits.push(Lit {
                    start: i,
                    end: e2,
                    raw: src[st..end].to_string(),
                    is_raw: true,
                });
                for k in i + 1..e2.saturating_sub(1) {
                    if b[k] != b'\n' {
                        sk[k] = b'x';
                    }
                }
                i = e2;
                continue;
            }
        }
        if c == b'"' {
            let mut j = i + 1;
            while j < n && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            lits.push(Lit {
                start: i,
                end: j + 1,
                raw: src[i + 1..j].to_string(),
                is_raw: false,
            });
            for k in i + 1..j {
                if b[k] != b'\n' {
                    sk[k] = b'x';
                }
            }
            i = j + 1;
            continue;
        }
        if c == b'\'' {
            // A char literal, not a lifetime.
            let rest = &src[i + 1..];
            let mut it = rest.chars();
            let first = it.next();
            let len = match first {
                Some('\\') => rest[..rest.len().min(12)].find('\'').map(|k| k + 1),
                Some(ch) if ch != '\'' && rest[ch.len_utf8()..].starts_with('\'') => {
                    Some(ch.len_utf8())
                }
                _ => None,
            };
            if let Some(len) = len {
                for k in i + 1..i + 1 + len {
                    sk[k] = b'x';
                }
                i += len + 2;
                continue;
            }
        }
        i += 1;
    }
    (lits, sk)
}

/// What a literal says: the escapes of a plain literal resolved.
fn decode(l: &Lit) -> String {
    if l.is_raw {
        return l.raw.clone();
    }
    let mut out = String::new();
    let cs: Vec<char> = l.raw.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] != '\\' {
            out.push(cs[i]);
            i += 1;
            continue;
        }
        match cs.get(i + 1).copied().unwrap_or('\\') {
            'n' => {
                out.push('\n');
                i += 2;
            }
            't' => {
                out.push('\t');
                i += 2;
            }
            'r' => {
                out.push('\r');
                i += 2;
            }
            '0' => {
                out.push('\0');
                i += 2;
            }
            'u' => {
                let close = cs[i..]
                    .iter()
                    .position(|c| *c == '}')
                    .map(|k| i + k)
                    .unwrap_or(cs.len() - 1);
                let hex: String = cs[i + 3..close].iter().collect();
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                }
                i = close + 1;
            }
            'x' => {
                let hex: String = cs[i + 2..(i + 4).min(cs.len())].iter().collect();
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                }
                i += 4;
            }
            '\n' => {
                i += 2;
                while i < cs.len() && cs[i].is_whitespace() {
                    i += 1;
                }
            }
            d => {
                out.push(d);
                i += 2;
            }
        }
    }
    out
}

/// The index of the bracket that closes the one at `i`.
fn match_close(sk: &[u8], i: usize) -> usize {
    let mut d = 0i32;
    for (j, c) in sk.iter().enumerate().skip(i) {
        match c {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' | b'}' => {
                d -= 1;
                if d == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    sk.len()
}

/// The calls whose arguments a human reads: the print macros, a refusal and an error.
/// The writers of a brief, a page or a report (`write!`, `push_str`) are sinks too, and so is the
/// fallback of a lookup (`unwrap_or`), whose word is shown when the lookup finds nothing.
const SINKS: &[&str] = &[
    "println!",
    "eprintln!",
    "print!",
    "eprint!",
    "writeln!",
    "write!",
    "refuse(",
    "refuse_owned(",
    "Fail::Error(",
    ".push_str(",
    ".unwrap_or(",
];

/// A sink whose one-word argument is most often a data name, never a sentence: it is flagged only
/// when it reads as text (a capital, a space, a mark).
const WEAK_SINKS: &[&str] = &[".unwrap_or("];

/// The brackets of every call of a sink.
fn sink_spans(sk: &[u8]) -> Vec<(usize, usize, bool)> {
    let text = String::from_utf8_lossy(sk).to_string();
    let mut spans = Vec::new();
    for name in SINKS {
        let mut from = 0;
        while let Some(k) = text[from..].find(name) {
            let at = from + k;
            from = at + name.len();
            let prev = text[..at].chars().next_back();
            let ident_before = prev.is_some_and(|c| c.is_alphanumeric() || c == '_');
            if name.starts_with(|c: char| c.is_alphabetic())
                && ident_before
                && !name.starts_with("Fail")
            {
                continue;
            }
            if text[..at].ends_with("fn ") {
                continue;
            }
            let open = if name.ends_with('(') {
                from - 1
            } else {
                let rest = &text[from..];
                let skip = rest.len() - rest.trim_start().len();
                if !rest.trim_start().starts_with('(') {
                    continue;
                }
                from + skip
            };
            spans.push((open, match_close(sk, open), WEAK_SINKS.contains(name)));
        }
    }
    spans
}

/// The innermost call a literal is an argument of: the source up to and with its opening bracket.
fn innermost_open(sk: &[u8], at: usize) -> String {
    let mut d = 0i32;
    let mut j = at;
    while j > 0 {
        j -= 1;
        match sk[j] {
            b')' | b']' | b'}' => d += 1,
            b'(' | b'[' | b'{' => {
                if d == 0 {
                    return String::from_utf8_lossy(&sk[..=j]).to_string();
                }
                d -= 1;
            }
            _ => {}
        }
    }
    String::new()
}

/// Whether the literal is an argument of a print or a refusal itself, not of a call inside one.
fn direct_sink(sk: &[u8], at: usize) -> bool {
    let head = innermost_open(sk, at);
    let head = head.trim_end();
    SINKS.iter().any(|s| {
        let s = s.trim_end_matches('(');
        head.ends_with(&format!("{s}("))
    })
}

fn is_key(t: &str) -> bool {
    let mut parts = t.split('.');
    let word = |w: &str| {
        !w.is_empty()
            && w.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '{' || c == '}'
            })
    };
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    !first.contains(['{', '}']) && word(first) && !rest.is_empty() && rest.iter().all(|w| word(w))
}

/// The source before a literal ends in one of the forms that compare, search or name a thing.
fn is_logic(sk: &[u8], start: usize, end: usize) -> bool {
    let text = String::from_utf8_lossy(sk).to_string();
    let before = text[..start].trim_end();
    let tail_from = before.len().saturating_sub(90);
    let tail = &before[floor_boundary(before, tail_from)..];
    const ENDS: &[&str] = &[
        "==",
        "!=",
        ".contains(",
        ".starts_with(",
        ".ends_with(",
        ".strip_prefix(",
        ".strip_suffix(",
        ".find(",
        ".rfind(",
        ".split(",
        ".trim_start_matches(",
        ".trim_end_matches(",
        ".trim_matches(",
        ".replace(",
        ".replacen(",
        ".get(",
        ".insert(",
        ".remove(",
        "contains_key(",
        ".eq(",
        ".expect(",
        "panic!(",
        "unreachable!(",
        "todo!(",
        "unimplemented!(",
        ".entry(",
        "Command::new(",
        ".arg(",
        ".args([",
        "env::var(",
        ".env(",
    ];
    if ENDS.iter().any(|e| tail.ends_with(e)) {
        return true;
    }
    // `.splitn(<n>,`, `matches!(<x>,` and the assertions: the literal is the second argument.
    for (open, forbid) in [
        (".splitn(", ",()"),
        ("matches!(", ",()"),
        ("assert!(", ";"),
        ("assert_eq!(", ";"),
        ("debug_assert!(", ";"),
    ] {
        if let Some(k) = tail.rfind(open) {
            let mid = &tail[k + open.len()..];
            if let Some(mid) = mid.strip_suffix(',') {
                if !mid.contains(|c| forbid.contains(c)) {
                    return true;
                }
            }
        }
    }
    let after = text[end..(end + 40).min(text.len())].trim_start();
    let after_ok = after.starts_with("=>")
        || after.starts_with("if ")
        || (after.starts_with('|') && after[1..].trim_start().starts_with(['"', '_']));
    if after_ok && !before.ends_with("=>") {
        return true;
    }
    before.ends_with('|') && (after.starts_with("=>") || after.starts_with('|'))
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The text with its markup left out: a fence's language (` ```diff `) and a tag (`<details>`).
fn strip_markup(t: &str) -> String {
    let t = t.replace("```diff", "");
    let mut out = String::new();
    let mut in_tag = false;
    for c in t.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => out.push(c),
        }
    }
    out
}

fn has_letters(t: &str) -> bool {
    strip_places(&strip_markup(t), "")
        .chars()
        .any(|c| c.is_ascii_alphabetic())
}

/// A token of a program or a data form, with no word of wording: a git ref or option (`HEAD`,
/// `--stat`), a path (`{root}/factory`), an id built from places (`r{r}.{i}`), a name of two words
/// joined by `_` or `-` (`no-run`), a glob of an ignore file.
fn is_token(t: &str) -> bool {
    if t.is_empty() || t.contains(|c: char| c.is_whitespace() && c != '\n') {
        return false;
    }
    // A glob of an ignore file, one pattern to a line.
    if t.contains('*') {
        return true;
    }
    if t.contains('\n') {
        return false;
    }
    t.starts_with("--")
        || t.contains('/')
        || t.chars().all(|c| c.is_ascii_uppercase())
        || (t.contains('{') && t.contains('.'))
        || (is_ident_word_dashed(t) && t.contains(['_', '-']))
}

fn is_ident_word_dashed(t: &str) -> bool {
    t.starts_with(|c: char| c.is_ascii_lowercase())
        && t.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// The text with each `{place}` replaced.
fn strip_places(t: &str, with: &str) -> String {
    let mut out = String::new();
    let mut depth = false;
    for c in t.chars() {
        match c {
            '{' if !depth => {
                depth = true;
                out.push_str(with);
            }
            '}' if depth => depth = false,
            _ if depth => {}
            _ => out.push(c),
        }
    }
    out
}

/// A piece of a sentence that is spliced into another: letters with a space at one end (`" not"`).
fn is_fragment(t: &str) -> bool {
    let body = t.trim();
    (t.starts_with(' ') || t.ends_with(' '))
        && body.len() >= 2
        && body.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
}

/// Two words with a space or a line break between them, the first one letter or more (the one of
/// one letter only when it is `a`, `A` or `I`): a sentence.
fn reads_as_prose(t: &str) -> bool {
    let t = strip_places(t, "xx");
    let cs: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() {
            let st = i;
            while i < cs.len() && cs[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i - st >= 2 || (i - st == 1 && matches!(cs[st], 'a' | 'A' | 'I')) {
                let mut j = i;
                if matches!(cs.get(j), Some(',' | '.' | ':' | ';')) {
                    j += 1;
                }
                // a line break parts two words as a space does
                if matches!(cs.get(j), Some(' ' | '\n')) {
                    let from = j + 1 + usize::from(cs.get(j + 1) == Some(&'.'));
                    let second = cs[from..]
                        .iter()
                        .take_while(|c| c.is_ascii_alphabetic() || matches!(c, '`' | '\''))
                        .count();
                    if second >= 2 {
                        return true;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// A command line of the engine or its tools, shown as a command and not as wording: the program,
/// at most three plain words (the subcommand), then only flags, places, quotes and paths. A line
/// with sentence words after the subcommand ("bf next gives the directive") is wording.
fn is_command(t: &str) -> bool {
    ["bf ", "cargo ", "npm ", "pipx ", "brew "].iter().any(|p| {
        let Some(r) = t.strip_prefix(p) else {
            return false;
        };
        if !r.starts_with(|c: char| c.is_ascii_lowercase()) || t.contains(':') {
            return false;
        }
        let plain = r
            .split_whitespace()
            .filter(|w| {
                w.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !w.starts_with('-')
            })
            .count();
        plain <= 3 && !r.trim_end().ends_with('.')
    })
}

/// A sandbox profile: a program of the sandbox tool.
fn is_profile(t: &str) -> bool {
    t.starts_with('(') && t.trim_end().ends_with(')')
}

fn is_ident_word(t: &str) -> bool {
    t.starts_with(|c: char| c.is_ascii_lowercase())
        && t.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The literals of a source (its test part left out) that a human may read, as (line, text).
fn flagged(src: &str) -> Vec<(usize, String)> {
    let src = match src.find("#[cfg(test)]\nmod ") {
        Some(k) => &src[..k],
        None => src,
    };
    let (lits, sk) = lex(src);
    let spans = sink_spans(&sk);
    let skeleton = String::from_utf8_lossy(&sk).to_string();
    let mut out = Vec::new();
    for l in &lits {
        let text = decode(l);
        if is_key(&text) {
            continue;
        }
        let before = skeleton[..l.start].trim_end();
        // The name of a place of a key's text: `("name", value)`.
        if before.ends_with('(') && is_ident_word(&text) {
            let pre = before[..before.len() - 1].trim_end();
            if pre.ends_with('[') || pre.ends_with(',') {
                continue;
            }
        }
        // The key argument of a lookup.
        if before.ends_with("t(") || before.ends_with("from_key(") || before.ends_with("raw(") {
            continue;
        }
        if is_logic(&sk, l.start, l.end) {
            continue;
        }
        let around: Vec<&(usize, usize, bool)> = spans
            .iter()
            .filter(|(a, b, _)| *a < l.start && l.start < *b)
            .collect();
        let in_sink = !around.is_empty();
        let weak_only = in_sink && around.iter().all(|(_, _, w)| *w);
        if is_token(&text) {
            continue;
        }
        let two_letters = strip_places(&strip_markup(&text), "")
            .chars()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_alphabetic());
        if in_sink {
            if !has_letters(&text) || is_profile(&text) {
                continue;
            }
            if is_ident_word(&text) && (weak_only || !direct_sink(&sk, l.start)) {
                continue;
            }
        } else if !(reads_as_prose(&text.replace(['<', '>'], "")) || is_fragment(&text))
            || !two_letters
            || is_command(&text)
            || is_profile(&text)
        {
            continue;
        }
        let attr = skeleton[l.start.saturating_sub(80)..l.start]
            .rfind("#[")
            .is_some_and(|k| !skeleton[l.start.saturating_sub(80) + k..l.start].contains(']'));
        if attr {
            continue;
        }
        out.push((src[..l.start].matches('\n').count() + 1, text));
    }
    out
}

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The files of the sweep: (the path relative to `src/`, its source).
fn swept() -> Vec<(String, String)> {
    let src = src_dir();
    let mut paths: Vec<PathBuf> = FILES.iter().map(|f| src.join(format!("{f}.rs"))).collect();
    for d in DIRS {
        rs_files(&src.join(d), &mut paths);
    }
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(&src).ok()?.to_string_lossy().into_owned();
            fs::read_to_string(&p).ok().map(|t| (rel, t))
        })
        .collect()
}

/// Whether an exception names the literal. An exception that ends in `…` names the literals that
/// start with what comes before it (a long template).
fn names(exception: &str, text: &str) -> bool {
    match exception.strip_suffix('…') {
        Some(head) => text.starts_with(head),
        None => exception == text,
    }
}

fn excepted(file: &str, text: &str) -> bool {
    EXCEPTIONS
        .iter()
        .any(|(f, t, _)| *f == file && names(t, text))
}

#[test]
fn no_literal_that_a_human_reads_stands_outside_strings() {
    let files = swept();
    assert!(files.len() > 60, "the sweep reads the engine's files");
    let mut found = Vec::new();
    for (rel, src) in &files {
        if rel == "strings.rs" {
            continue;
        }
        for (line, text) in flagged(src) {
            if !excepted(rel, &text) {
                found.push(format!("{rel}:{line}: {text:?}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "text of the engine outside the strings ({}), each to move into a key of strings/en/sweep_core.toml:\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn an_exception_names_a_literal_that_is_still_there_and_gives_its_reason() {
    assert!(
        EXCEPTIONS.len() <= MAX_EXCEPTIONS,
        "the list of exceptions only gets shorter"
    );
    let files = swept();
    for (file, text, reason) in EXCEPTIONS {
        assert!(reason.len() > 20, "{file}: {text:?} has no reason");
        let src = &files
            .iter()
            .find(|(rel, _)| rel == file)
            .unwrap_or_else(|| panic!("{file} is not swept"))
            .1;
        assert!(
            flagged(src).iter().any(|(_, t)| names(text, t)),
            "{file}: the exception {text:?} is no longer a literal that the test would flag"
        );
    }
    let distinct: BTreeSet<(&str, &str)> = EXCEPTIONS.iter().map(|(f, t, _)| (*f, *t)).collect();
    assert_eq!(
        distinct.len(),
        EXCEPTIONS.len(),
        "an exception stands twice"
    );
}

#[test]
fn a_planted_print_in_run_is_found() {
    let planted = "pub fn go() {\n    println!(\"Done\");\n}\n";
    let f = flagged(planted);
    assert_eq!(f, vec![(2, "Done".to_string())]);
    let eprinted = "fn go() { eprintln!(\"{}\", x); eprint!(\"failed\"); }";
    assert_eq!(flagged(eprinted), vec![(1, "failed".to_string())]);
}

#[test]
fn a_planted_refusal_and_a_planted_sentence_are_found() {
    let refusal =
        "fn r() -> Fail {\n    refuse(\"do it\", &strings::t(\"a.b\", &[]), &[], \"x y\")\n}\n";
    let texts: Vec<String> = flagged(refusal).into_iter().map(|(_, t)| t).collect();
    assert_eq!(texts, vec!["do it".to_string(), "x y".to_string()]);
    let sentence =
        "fn s() -> String {\n    let line = \"the unit was not found\";\n    line.to_string()\n}\n";
    assert_eq!(flagged(sentence).len(), 1);
    let owned = "fn s(x: &str) -> String { format!(\"the {x} was not found\") }";
    assert_eq!(flagged(owned).len(), 1);
}

#[test]
fn a_key_a_name_a_comparison_and_a_command_are_not_text() {
    let ok = r#"
fn f(x: &str) -> String {
    if x == "it was not found" { return String::new(); }
    match x {
        "not found here" => {}
        _ => {}
    }
    let y = s(rec, "title");
    let z = x.contains("some words here");
    println!("{}", strings::t("cli.not.there", &[("path", &y)]));
    let c = "bf status --unit U-1";
    // a comment that says the unit was not found
    let _ = (y, z, c);
    strings::t("run.thing.line", &[("who", "me")])
}
"#;
    assert_eq!(flagged(ok), vec![]);
}

#[test]
fn the_planted_short_and_multi_line_texts_are_found() {
    let planted: &[(&str, &str)] = &[
        (
            "writeln!(out, \"nothing was found here\");",
            "nothing was found here",
        ),
        ("md.push_str(\"## Rules\\n\\n\");", "## Rules\n\n"),
        ("md.push_str(\"None.\\n\");", "None.\n"),
        ("writeln!(out, \"Done\");", "Done"),
        ("let w = x.unwrap_or(\"a checkpoint\");", "a checkpoint"),
        (
            "let s = \"bf next gives the directive\";",
            "bf next gives the directive",
        ),
        ("let v = if n { \"\" } else { \" not\" };", " not"),
        ("let s = \"Before:\\nAfter:\";", "Before:\nAfter:"),
        ("md.push_str(\"- nothing\");", "- nothing"),
        ("md.push_str(\"Write:\");", "Write:"),
        ("let s = \"a link\";", "a link"),
    ];
    for (code, text) in planted {
        let src = format!("fn f() {{\n    {code}\n}}\n");
        let texts: Vec<String> = flagged(&src).into_iter().map(|(_, t)| t).collect();
        assert_eq!(texts, vec![text.to_string()], "not found: {code}");
    }
    // A command line and a data name stay quiet.
    let quiet = "fn f() {\n    let c = \"bf next --unit U-1\";\n    let w = x.unwrap_or(\"main\");\n    md.push_str(\"\\n```\\n\");\n    write!(out, \"{}\", y);\n}\n";
    assert_eq!(flagged(quiet), vec![]);
}

/// The keys whose values are blocks of lines (a diff, an output tail, a diff stat), with the file
/// that asks for each (F-1150).
const BLOCK_KEYS: &[(&str, &str, &str)] = &[
    ("ckfix.rs", "sweep_core.ckfix.limited.1", "v1"),
    ("ckfix.rs", "sweep_core.ckfix.brief.6", "v4"),
    ("ckfix.rs", "sweep_core.ckfix.brief.15", "v3"),
    ("ckfix.rs", "sweep_core.ckfix.brief.16", "v2"),
    ("run/sync.rs", "sweep_core.run_sync.brief_sync.3", "v1"),
    ("run/sync.rs", "sweep_core.run_sync.brief_sync.11", "v4"),
    ("ckreview.rs", "sweep_core.ckreview.brief.32", "v2"),
    ("ckreview.rs", "sweep_core.ckreview.brief.17", "stat"),
    ("ckfix/design.rs", "fix_design.designer.failed", "tail"),
    (
        "roles/design.rs",
        "sweep_core.roles_design.brief_kind.before_after",
        "before",
    ),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.9", "note"),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.34", "v3"),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.35", "v5"),
    (
        "run/roles.rs",
        "sweep_core.run_roles.brief_checkpoint.14",
        "v1",
    ),
    ("ckfix.rs", "sweep_core.ckfix.brief.17", "v4"),
    ("ckfix.rs", "sweep_core.ckfix.brief.14", "v5"),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.10", "said"),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.32", "v4"),
    ("run/brief.rs", "sweep_core.run_brief.brief_file.33", "v4"),
    ("run/sync.rs", "sweep_core.run_sync.brief_sync.19", "v3"),
    ("ckreview.rs", "sweep_core.ckreview.brief.33", "v6"),
    ("ckfix.rs", "fix_sources.item", "action"),
    ("ckfix.rs", "human_fix.brief.item", "action"),
    ("run/brief.rs", "briefs_roles.findings.item", "action"),
    ("ckreview.rs", "sweep_core.ckreview.report_lines.1", "v3"),
    ("ckreview.rs", "sweep_core.ckreview.report_lines.2", "v2"),
];

/// Whether the nearest call of `t(` or `t_raw(` before `before` is the raw one. The key's quote may
/// stand on the next line (rustfmt lays long calls out that way). None when there is no such call.
fn nearest_call_is_raw(before: &str) -> Option<bool> {
    let mut best: Option<(usize, bool)> = None;
    for (pat, raw) in [("t_raw(", true), ("t(", false)] {
        let mut end = before.len();
        while let Some(i) = before[..end].rfind(pat) {
            let lone = before[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            if lone && before[i + pat.len()..].trim_start().starts_with('"') {
                if best.is_none_or(|(at, _)| i > at) {
                    best = Some((i, raw));
                }
                break;
            }
            end = i;
        }
    }
    best.map(|(_, raw)| raw)
}

/// The values built with a line break in `src` that are filled through the sentence helper.
fn line_break_values_filled_through_t(src: &str) -> Vec<String> {
    let mut found = Vec::new();
    {
        let mut names = Vec::new();
        for (at, _) in src.match_indices("let ") {
            let head: String = src[at + 4..].chars().take(200).collect();
            let name: String = head
                .trim_start_matches("mut ")
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let stmt = head.split(';').next().unwrap_or("");
            if !name.is_empty() && stmt.contains("format!(") && stmt.contains("\\n") {
                names.push((name, at));
            }
        }
        for (name, start) in names {
            let needle = format!("&{name}");
            // The name lives until the next function begins.
            let end = ["\nfn ", "\npub fn ", "\n    fn ", "\n    pub fn "]
                .iter()
                .filter_map(|m| src[start..].find(m))
                .min()
                .map_or(src.len(), |e| start + e);
            for (off, _) in src[start..end].match_indices(&needle) {
                let at = start + off;
                let after = src[at + needle.len()..].chars().next().unwrap_or(' ');
                if after.is_alphanumeric() || after == '_' {
                    continue;
                }
                let before = &src[..at];
                // Only a value of a key counts: `("place", &name`.
                let lead = before.trim_end();
                if !lead.ends_with(',') || !lead.trim_end_matches(',').ends_with('"') {
                    continue;
                }
                match nearest_call_is_raw(before) {
                    Some(true) => {}
                    Some(false) => found.push(format!(
                        "{name} holds a line break and is filled through strings::t"
                    )),
                    None => found.push(format!(
                        "{name} holds a line break and no sentence call was found for it"
                    )),
                }
            }
        }
    }
    found
}

#[test]
fn a_value_built_with_a_line_break_is_never_filled_through_the_sentence_helper() {
    // `let x = format!(".. \n ..")` then `&x` as a value of a `t(` call would turn the break into a
    // space (F-1172).
    for (rel, src) in swept() {
        let found = line_break_values_filled_through_t(&src);
        assert!(found.is_empty(), "{rel}: {found:?}");
    }
}

#[test]
fn the_line_break_guard_sees_a_call_whose_key_stands_on_the_next_line() {
    let planted = "fn f() {\n    let note = format!(\"{}\\n{}\", 1, 2);\n    md.push_str(&strings::t(\n        \"k.b\",\n        &[(\"v\", &note)],\n    ));\n}\n";
    assert_eq!(line_break_values_filled_through_t(planted).len(), 1);
    let raw = planted.replace("strings::t(", "strings::t_raw(");
    assert!(line_break_values_filled_through_t(&raw).is_empty());
    let no_call = "fn f() {\n    let note = format!(\"{}\\n{}\", 1, 2);\n    other(&[(\"v\", &note)]);\n}\n";
    assert_eq!(line_break_values_filled_through_t(no_call).len(), 1);
}

#[test]
fn the_rules_of_a_brief_stand_on_their_own_lines() {
    let text = strings::t(
        "sweep_core.run_brief.brief_file.29",
        &[
            ("v1", "/work/U-1"),
            ("rule_list", "The list of files is a recommendation."),
            ("unit", "U-1"),
        ],
    );
    assert!(text.contains("\n- The list of files is a recommendation.\n- A file you changed by mistake"));
}

#[test]
fn a_probe_and_a_fate_keep_their_lines_in_a_review_brief() {
    let probe = strings::t_raw(
        "sweep_core.ckreview.report_lines.1",
        &[
            ("v1", "a"),
            ("v2", "m"),
            ("v3", "first\nsecond"),
            ("v4", "p"),
        ],
    );
    assert!(probe.contains("first\nsecond"));
    let fate = strings::t_raw(
        "sweep_core.ckreview.fate_text.4",
        &[("why", "one\ntwo")],
    );
    assert!(fate.contains("one\ntwo"));
}

#[test]
fn the_earlier_rounds_of_a_review_brief_fill_the_fate_from_the_raw_form() {
    // Rendering needs a whole checkpoint state (rounds, settled findings, a human's answer), so
    // this reads the source: `fate_text_raw` goes in as a function pointer, which BLOCK_KEYS and
    // the raw-call guards never see (F-1180).
    let src = swept()
        .into_iter()
        .find(|(rel, _)| rel == "ckreview.rs")
        .map(|(_, src)| src)
        .expect("ckreview.rs is swept");
    let key = src
        .find("\"sweep_core.ckreview.brief.33\"")
        .expect("the earlier-rounds finding line");
    let opener = &src[..key];
    assert!(
        opener.trim_end().ends_with("strings::t_raw("),
        "brief.33 must be filled through strings::t_raw"
    );
    let call = &src[key..];
    let call = &call[..call.find("));").expect("the call ends")];
    let v7 = &call[call.find("(\"v7\"").expect("brief.33 fills v7")..];
    assert!(
        v7.contains("&fate_text_raw("),
        "v7 of brief.33 must come from fate_text_raw, which keeps the human's lines"
    );
    assert!(src.contains("fate_text_with(st, k, round, index, f, strings::t_raw)"));
}

/// The names bound to a `t_raw` result in `src` that are filled again through the sentence helper.
fn raw_results_filled_through_t(src: &str) -> Vec<String> {
    let mut found = Vec::new();
    {
        let mut raw_names = Vec::new();
        for (at, _) in src.match_indices("let ") {
            let head: String = src[at + 4..].chars().take(160).collect();
            let name: String = head
                .trim_start_matches("mut ")
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let stmt = head.split(';').next().unwrap_or("");
            if !name.is_empty() && stmt.contains("t_raw(") {
                raw_names.push(name);
            }
        }
        for name in raw_names {
            let needle = format!("&{name}");
            for (at, _) in src.match_indices(&needle) {
                let after = src[at + needle.len()..].chars().next().unwrap_or(' ');
                if after.is_alphanumeric() || after == '_' {
                    continue;
                }
                let before = &src[..at];
                // Only a value of a call counts: `("place", &name`.
                let lead = before.trim_end();
                if !lead.ends_with(',') || !lead.trim_end_matches(',').ends_with('"') {
                    continue;
                }
                match nearest_call_is_raw(before) {
                    Some(true) => {}
                    Some(false) => found.push(format!(
                        "{name} holds a raw block and is filled again through strings::t"
                    )),
                    None => found.push(format!(
                        "{name} holds a raw block and no sentence call was found for it"
                    )),
                }
            }
        }
    }
    found
}

#[test]
fn a_raw_result_is_never_filled_again_through_the_sentence_helper() {
    // `let x = ... t_raw(...)` then `&x` as a value of a `t(` call would clean the lines away again.
    for (rel, src) in swept() {
        let found = raw_results_filled_through_t(&src);
        assert!(found.is_empty(), "{rel}: {found:?}");
    }
}

#[test]
fn the_raw_guard_sees_a_call_whose_key_stands_on_the_next_line() {
    let planted = "fn f() {\n    let block = strings::t_raw(\"k.a\", &[]);\n    md.push_str(&strings::t(\n        \"k.b\",\n        &[(\"v\", &block)],\n    ));\n}\n";
    assert_eq!(raw_results_filled_through_t(planted).len(), 1);
    let fine = planted.replace("strings::t(", "strings::t_raw(");
    assert!(raw_results_filled_through_t(&fine).is_empty());
    let no_call = "fn f() {\n    let block = strings::t_raw(key, &[]);\n    other(&[(\"v\", &block)]);\n}\n";
    assert_eq!(raw_results_filled_through_t(no_call).len(), 1);
}

#[test]
fn the_note_of_a_blocked_report_keeps_its_lines_in_the_look_again_section() {
    let note = strings::t_raw(
        "sweep_core.run_brief.brief_file.9",
        &[("note", "first line\nsecond line")],
    );
    let section = strings::t_raw(
        "sweep_core.run_brief.brief_file.10",
        &[("said", &note), ("list", "files"), ("unit", "U-1")],
    );
    assert!(section.contains("first line\nsecond line"));
    // The sentence helper would join them: the call in the code must not use it.
    let once_more = strings::t(
        "sweep_core.run_brief.brief_file.10",
        &[("said", &note), ("list", "files"), ("unit", "U-1")],
    );
    assert!(!once_more.contains("first line\nsecond line"));
}

#[test]
fn every_raw_call_in_the_swept_code_is_a_listed_block_key() {
    // Every `t_raw("key", ...)` call is found in the source, so a new one cannot go unchecked, and
    // the terminal has none: a raw value goes only into a file.
    let listed: BTreeSet<&str> = BLOCK_KEYS.iter().map(|(_, k, _)| *k).collect();
    let mut found = BTreeSet::new();
    for (rel, src) in swept() {
        for (at, m) in src.match_indices("t_raw(") {
            let rest = src[at + m.len()..].trim_start();
            if let Some(body) = rest.strip_prefix('"') {
                let key = body.split('"').next().unwrap_or("").to_string();
                assert!(
                    listed.contains(key.as_str()),
                    "{rel}: {key} is filled through t_raw but is not in BLOCK_KEYS"
                );
                found.insert(key);
            }
        }
    }
    for k in &listed {
        assert!(
            found.contains(*k),
            "{k} is listed but no code uses t_raw for it"
        );
    }
}

#[test]
fn a_two_line_value_keeps_its_words_apart_on_the_terminal() {
    assert_eq!(
        strings::clean("one\ntwo\r\nthree\tfour"),
        "one two  three four"
    );
    assert_eq!(strings::clean("a\u{1b}[31mb"), "a[31mb");
    // Every other control character is dropped, C1 included.
    assert_eq!(strings::clean("a\u{9b}b\u{7}c\u{7f}d\u{85}e"), "abcde");
    // A newline, a carriage return and a tab are one space each; CRLF is therefore two spaces.
    assert_eq!(strings::clean("a\nb"), "a b");
    assert_eq!(strings::clean("a\rb"), "a b");
    assert_eq!(strings::clean("a\tb"), "a b");
    assert_eq!(strings::clean("a\r\nb"), "a  b");
    let raw = strings::t_raw("fix_design.designer.failed", &[("tail", "x\ny")]);
    assert!(raw.contains("x\ny"));
}

#[test]
fn a_block_of_lines_keeps_its_line_breaks_in_a_brief() {
    let diff = "diff --git a/x b/x\n-old\n+new\n";
    // The helper keeps the lines; a sentence's own helper strips them.
    for (_, key, name) in BLOCK_KEYS {
        let kept = strings::t_raw(key, &[(name, diff)]);
        assert!(kept.contains(diff), "{key}: the lines are not kept");
        let stripped = strings::t(key, &[(name, diff)]);
        assert!(
            !stripped.contains(diff),
            "{key}: the sentence helper kept them"
        );
    }
    // The code asks for each of these keys through the raw helper, at every call.
    let files = swept();
    for (file, key, _) in BLOCK_KEYS {
        let src = &files
            .iter()
            .find(|(rel, _)| rel == file)
            .unwrap_or_else(|| panic!("{file} is not swept"))
            .1;
        let quoted = format!("\"{key}\"");
        let calls: Vec<usize> = src.match_indices(&quoted).map(|(at, _)| at).collect();
        assert!(!calls.is_empty(), "{file} does not ask for {key}");
        for at in calls {
            let head = &src[at.saturating_sub(60)..at];
            assert!(
                head.trim_end().ends_with("t_raw("),
                "{file}: {key} is filled with a value of many lines and must use strings::t_raw"
            );
        }
    }
}

#[test]
fn what_the_engine_parses_back_stays_in_code() {
    let files = swept();
    let src = |f: &str| &files.iter().find(|(rel, _)| rel == f).unwrap().1;
    // The landing commit subject: the writer and the reader share one prefix.
    let land = src("run/land.rs");
    assert!(land.contains("const LAND_PREFIX"));
    assert!(land.contains("{LAND_PREFIX}"));
    assert!(land.contains("strip_prefix(LAND_PREFIX)"));
    // The finding id is built in code, as the code that compares ids builds it.
    assert!(src("ckreview.rs").contains("format!(\"r{r}.{i}\")"));
    // The default policy is a template of code: the file holds no key for it.
    assert!(!strings::keys().any(|k| k.contains("default_policy_text")));
    let parsed: Result<toml::Value, _> =
        toml::from_str(&bf::policy::default_policy_text("/bin", "git"));
    assert!(parsed.is_ok(), "the default policy parses");
}

#[test]
fn the_tail_of_tests_in_a_source_is_not_read() {
    let src = "fn f() {}\n#[cfg(test)]\nmod tests {\n    fn t() { println!(\"Done\"); }\n}\n";
    assert_eq!(flagged(src), vec![]);
}

/// Every key the swept code asks for with a literal name.
fn keys_asked(src: &str) -> Vec<String> {
    let (lits, _) = lex(src);
    lits.iter()
        .map(decode)
        .zip(lits.iter())
        .filter(|(t, _)| t.starts_with("sweep_core.") && is_key(t))
        .map(|(t, _)| t)
        .collect()
}

#[test]
fn every_key_the_code_asks_for_has_a_text_and_every_new_key_is_asked_for() {
    let files = swept();
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for (_, src) in &files {
        asked.extend(keys_asked(src));
    }
    let missing: Vec<&String> = asked.iter().filter(|k| strings::raw(k).is_none()).collect();
    assert!(missing.is_empty(), "keys with no text: {missing:?}");
    let unused: Vec<&str> = strings::keys()
        .filter(|k| k.starts_with("sweep_core.") && !asked.contains(*k))
        .collect();
    assert!(
        unused.is_empty(),
        "keys of the sweep that no code asks for: {unused:?}"
    );
    assert!(asked.len() > 1000, "the sweep moved its texts into keys");
}

#[test]
fn the_moved_texts_keep_their_wording() {
    assert_eq!(
        strings::t("sweep_core.ledger.refuse_if_gaps.1", &[]),
        "close the ledger"
    );
    assert_eq!(
        strings::t("sweep_core.amend.refuse_if_uncovered.1", &[("aid", "A-7")]),
        "approve A-7"
    );
    assert_eq!(
        strings::t("sweep_core.store.record_path.3", &[]),
        "Use an ID made of a kind prefix, a dash and a number, for example R-1 or TH-2."
    );
    assert_eq!(strings::t("sweep_core.view.label.1", &[]), "Decisions");
}

#[test]
fn a_key_with_no_text_hides_its_element() {
    assert_eq!(strings::t("sweep_core.no.such.key", &[("a", "b")]), "");
}
