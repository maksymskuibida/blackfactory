//! A small reader of Rust sources for the two scans of the timing work (`clock_scan.rs`, `cpu_scan.rs`, C-60).
//!
//! It is not a parser: `mask` blanks comments and the inside of string and character literals (keeping every
//! byte offset), and the rest finds matching brackets, top-level arguments, function definitions and words in
//! the masked text. The scans read the original text only where a literal matters.
//!
//! A test file includes it by path: `#[path = "support/rs_lex.rs"] mod rs_lex;`
#![allow(dead_code)]

pub fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `src` with comments and the inside of string and character literals blanked, byte for byte.
pub fn mask(src: &str) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut o = b.to_vec();
    fn blank(o: &mut [u8], a: usize, z: usize) {
        for x in &mut o[a..z] {
            if *x != b'\n' {
                *x = b' ';
            }
        }
    }
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            let mut j = i;
            while j < n && b[j] != b'\n' {
                j += 1;
            }
            blank(&mut o, i, j);
            i = j;
        } else if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
            let mut j = i + 2;
            let mut depth = 1;
            while j < n && depth > 0 {
                if b[j] == b'/' && j + 1 < n && b[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if b[j] == b'*' && j + 1 < n && b[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            blank(&mut o, i, j);
            i = j;
        } else if c == b'r'
            && (i == 0
                || !is_ident(b[i - 1])
                || (b[i - 1] == b'b' && (i < 2 || !is_ident(b[i - 2]))))
            && {
                let mut j = i + 1;
                while j < n && b[j] == b'#' {
                    j += 1;
                }
                j < n && b[j] == b'"'
            }
        {
            let mut j = i + 1;
            let mut hashes = 0;
            while b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            let start = j + 1;
            let mut k = start;
            loop {
                if k >= n {
                    break;
                }
                if b[k] == b'"' && (0..hashes).all(|h| k + 1 + h < n && b[k + 1 + h] == b'#') {
                    break;
                }
                k += 1;
            }
            blank(&mut o, start, k.min(n));
            i = (k + 1 + hashes).min(n);
        } else if c == b'"' {
            let mut j = i + 1;
            while j < n && b[j] != b'"' {
                if b[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = j.min(n);
            blank(&mut o, i + 1, end);
            i = (j + 1).min(n);
        } else if c == b'\'' {
            if i + 1 < n && b[i + 1] == b'\\' {
                // Past the escaped character, which may itself be a quote.
                let mut j = i + 3;
                while j < n && b[j] != b'\'' {
                    j += 1;
                }
                blank(&mut o, i + 1, j.min(n));
                i = (j + 1).min(n);
            } else if let Some(ch) = src[i + 1..].chars().next() {
                let l = ch.len_utf8();
                if i + 1 + l < n && b[i + 1 + l] == b'\'' && ch != '\'' {
                    blank(&mut o, i + 1, i + 1 + l);
                    i += l + 2;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    String::from_utf8(o).expect("masking keeps whole characters")
}

/// The offset of the bracket that closes the one at `open`, in masked text.
pub fn close_of(m: &str, open: usize) -> Option<usize> {
    let b = m.as_bytes();
    let mut depth = 0i32;
    for (k, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// The top-level pieces between `from` and `to` (exclusive), split at commas outside every bracket.
#[allow(clippy::needless_range_loop)]
pub fn split_top(m: &str, from: usize, to: usize) -> Vec<(usize, usize)> {
    let b = m.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = from;
    for k in from..to {
        match b[k] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push((start, k));
                start = k + 1;
            }
            _ => {}
        }
    }
    if !m[start..to].trim().is_empty() {
        out.push((start, to));
    }
    out
}

/// The arguments of the call or macro whose `(` is at `open`.
pub fn call_args(m: &str, open: usize) -> Vec<(usize, usize)> {
    match close_of(m, open) {
        Some(c) => split_top(m, open + 1, c),
        None => Vec::new(),
    }
}

/// Every whole word `w` in `m`.
pub fn find_word(m: &str, w: &str) -> Vec<usize> {
    let b = m.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = m[from..].find(w) {
        let at = from + p;
        let end = at + w.len();
        let before = at == 0 || !is_ident(b[at - 1]);
        let after = end >= b.len() || !is_ident(b[end]);
        if before && after {
            out.push(at);
        }
        from = at + w.len().max(1);
    }
    out
}

/// The identifiers of `s` with their offsets: words that do not start with a digit.
pub fn idents(s: &str) -> Vec<(usize, &str)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if is_ident(b[i]) {
            let st = i;
            while i < b.len() && is_ident(b[i]) {
                i += 1;
            }
            if !b[st].is_ascii_digit() && (st == 0 || b[st - 1] != b'.' || true) {
                out.push((st, &s[st..i]));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// The first non-space byte offset at or after `i`.
pub fn skip_ws(m: &str, mut i: usize) -> usize {
    let b = m.as_bytes();
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

#[derive(Clone, Debug)]
pub struct FnDef {
    pub name: String,
    /// The offset of the word `fn`.
    pub kw: usize,
    /// The parameter list, without its parentheses.
    pub params: (usize, usize),
    /// The body, from `{` to `}` inclusive.
    pub body: (usize, usize),
    pub is_test: bool,
    /// The function sits inside a `#[cfg(test)]` module.
    pub in_cfg_test: bool,
}

/// Where the item starts that follows the attribute holding the `cfg(test)` at `at`: past the closing `]`
/// and every further attribute. None when that `cfg(test)` is not a whole attribute.
pub fn after_cfg_test(m: &str, at: usize) -> Option<usize> {
    if !m[..at].trim_end().ends_with("#[") {
        return None;
    }
    let mut i = skip_ws(m, at + "cfg(test)".len());
    if !m[i..].starts_with(']') {
        return None;
    }
    i = skip_ws(m, i + 1);
    while m[i..].starts_with("#[") {
        i = skip_ws(m, close_of(m, i + 1)? + 1);
    }
    Some(i)
}

/// The word at `i` and the offset of what follows it, or an empty word.
pub fn word_at(m: &str, i: usize) -> (&str, usize) {
    let b = m.as_bytes();
    let mut j = i;
    while j < b.len() && is_ident(b[j]) {
        j += 1;
    }
    (&m[i..j], skip_ws(m, j))
}

/// Past `pub` or `pub(...)` at `i`.
pub fn skip_vis(m: &str, i: usize) -> usize {
    let (word, mut next) = word_at(m, i);
    if word != "pub" {
        return i;
    }
    if m[next..].starts_with('(') {
        next = close_of(m, next).map_or(next, |c| skip_ws(m, c + 1));
    }
    next
}

/// The spans of the `#[cfg(test)] mod name { ... }` blocks: `mod` comes right after the attribute.
pub fn cfg_test_spans(m: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (at, _) in m.match_indices("cfg(test)") {
        let Some(item) = after_cfg_test(m, at) else {
            continue;
        };
        let (word, name) = word_at(m, skip_vis(m, item));
        if word != "mod" {
            continue;
        }
        let (_, open) = word_at(m, name);
        if !m[open..].starts_with('{') {
            continue;
        }
        if let Some(c) = close_of(m, open) {
            out.push((open, c));
        }
    }
    out
}

pub fn fns(m: &str) -> Vec<FnDef> {
    let b = m.as_bytes();
    let spans = cfg_test_spans(m);
    let mut out = Vec::new();
    for kw in find_word(m, "fn") {
        let mut i = skip_ws(m, kw + 2);
        // A raw name (`r#type`) is kept without its `r#`.
        if m[i..].starts_with("r#") {
            i += 2;
        }
        let ns = i;
        while i < b.len() && is_ident(b[i]) {
            i += 1;
        }
        if i == ns {
            continue;
        }
        let name = m[ns..i].to_string();
        i = skip_ws(m, i);
        if i < b.len() && b[i] == b'<' {
            let mut d = 0;
            while i < b.len() {
                match b[i] {
                    b'<' => d += 1,
                    b'>' if i == 0 || b[i - 1] != b'-' => {
                        d -= 1;
                        if d == 0 {
                            i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            i = skip_ws(m, i);
        }
        if i >= b.len() || b[i] != b'(' {
            continue;
        }
        let Some(pc) = close_of(m, i) else { continue };
        let params = (i + 1, pc);
        let mut j = pc + 1;
        let mut depth = 0i32;
        let mut body = None;
        while j < b.len() {
            match b[j] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b';' if depth == 0 => break,
                b'{' if depth == 0 => {
                    body = close_of(m, j).map(|c| (j, c));
                    break;
                }
                _ => {}
            }
            j += 1;
        }
        let Some(body) = body else { continue };
        let lead_start = m[..kw].rfind([';', '{', '}']).map(|p| p + 1).unwrap_or(0);
        let is_test = m[lead_start..kw].contains("#[test]");
        let in_cfg_test = spans.iter().any(|(a, z)| kw > *a && kw < *z);
        out.push(FnDef {
            name,
            kw,
            params,
            body,
            is_test,
            in_cfg_test,
        });
    }
    out
}

/// The innermost function whose body holds `pos`.
pub fn enclosing(fs: &[FnDef], pos: usize) -> Option<&FnDef> {
    fs.iter()
        .filter(|f| pos > f.body.0 && pos < f.body.1)
        .min_by_key(|f| f.body.1 - f.body.0)
}

/// Collapse every run of white space to nothing, for comparing the text of two expressions.
pub fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
