//! Braces of the shell, written out.

/// The most alternatives a word's brace groups are expanded to.
const BRACE_CAP: usize = 64;

/// The alternatives inside one brace group: a comma list, or a numeric or single-letter range
/// (`j..l`, `1..3`). A range is cut at one more than the cap. `None` for text (`{}`, `{x}`).
fn brace_alts(inner: &str) -> Option<Vec<String>> {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut d = 0;
    for ch in inner.chars() {
        match ch {
            '{' => {
                d += 1;
                cur.push(ch);
            }
            '}' => {
                d -= 1;
                cur.push(ch);
            }
            ',' if d == 0 => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    if parts.len() >= 2 {
        return Some(parts);
    }
    range_alts(inner)
}

/// A numeric or single-letter range, with or without a step (`j..l`, `1..9..2`, `a..e..2`), as its
/// words, cut at one more than the cap. A step of 0 counts as 1, as in bash; a step that is no number
/// leaves the group as text.
fn range_alts(inner: &str) -> Option<Vec<String>> {
    let mut it = inner.splitn(3, "..");
    let (a, b) = (it.next()?, it.next()?);
    let step = match it.next() {
        None => 1,
        Some(s) => s.parse::<i64>().ok()?.unsigned_abs().max(1),
    };
    let cap = BRACE_CAP as u64 + 1;
    if let (Ok(x), Ok(y)) = (a.parse::<i64>(), b.parse::<i64>()) {
        let n = (x.abs_diff(y) / step).saturating_add(1).min(cap);
        let sign = if y >= x { 1i128 } else { -1 };
        return Some(
            (0..n as i128)
                .map(|k| (x as i128 + sign * k * step as i128).to_string())
                .collect(),
        );
    }
    let (mut ca, mut cb) = (a.chars(), b.chars());
    if let (Some(x), Some(y), None, None) = (ca.next(), cb.next(), ca.next(), cb.next()) {
        if x.is_ascii_alphabetic() && y.is_ascii_alphabetic() {
            let (x, y) = (x as i64, y as i64);
            let n = ((x.abs_diff(y)) / step).saturating_add(1).min(cap);
            let sign = if y >= x { 1i64 } else { -1 };
            return Some(
                (0..n as i64)
                    .map(|k| ((x + sign * k * step as i64) as u8 as char).to_string())
                    .collect(),
            );
        }
    }
    None
}

/// The first top-level brace group of a word that has alternatives: what comes before it, the
/// alternatives, and what follows.
fn first_group(t: &str) -> Option<(String, Vec<String>, String)> {
    let c: Vec<char> = t.chars().collect();
    let mut depth = 0;
    let mut start = 0;
    for (i, ch) in c.iter().enumerate() {
        match ch {
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner: String = c[start + 1..i].iter().collect();
                    if let Some(alts) = brace_alts(&inner) {
                        return Some((
                            c[..start].iter().collect(),
                            alts,
                            c[i + 1..].iter().collect(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// How many words a word's brace groups make, counted without making them (saturating at one more
/// than the cap).
/// One pass, no recursion: the work and the stack grow with the length of the word and no faster.
/// Gives the words made and the groups with alternatives that make them.
fn brace_shape(t: &str) -> (usize, usize, bool) {
    struct Frame {
        start: usize,
        seq: usize,
        sum: usize,
        groups: usize,
        comma: bool,
        nested: bool,
    }
    let cap = BRACE_CAP + 1;
    let new = |start| Frame {
        start,
        seq: 1,
        sum: 0,
        groups: 0,
        comma: false,
        nested: false,
    };
    let mut stack = vec![new(0)];
    for (i, b) in t.bytes().enumerate() {
        match b {
            b'{' => stack.push(new(i)),
            b',' if stack.len() > 1 => {
                let f = stack.last_mut().unwrap();
                f.sum = f.sum.saturating_add(f.seq).min(cap);
                f.seq = 1;
                f.comma = true;
            }
            b'}' if stack.len() > 1 => {
                let f = stack.pop().unwrap();
                let inner = &t[f.start + 1..i];
                // The same rule as `brace_alts`: a group that expands is a group that is counted.
                let range = if !f.comma && !f.nested {
                    range_alts(inner)
                } else {
                    None
                };
                let (factor, eff) = match range {
                    _ if f.comma => (f.sum.saturating_add(f.seq).min(cap), 1),
                    Some(r) => (r.len(), 1),
                    None => (f.seq, 0),
                };
                let p = stack.last_mut().unwrap();
                p.seq = p.seq.saturating_mul(factor).min(cap);
                p.groups = p.groups.saturating_add(f.groups + eff).min(cap);
                p.nested = true;
            }
            _ => {}
        }
    }
    // A brace that never closed is text to the shell, and it may hide a group after it from a reader
    // that stops at it: such a word is not judged by its spellings (see `brace_expand_bounded`).
    let unmatched = stack.len() > 1;
    while stack.len() > 1 {
        let f = stack.pop().unwrap();
        let p = stack.last_mut().unwrap();
        p.seq = p
            .seq
            .saturating_mul(f.sum.saturating_add(f.seq).min(cap))
            .min(cap);
        p.groups = p.groups.saturating_add(f.groups).min(cap);
    }
    let base = &stack[0];
    (base.seq, base.groups, unmatched)
}

/// The most groups with alternatives, and the longest word, that are expanded.
const BRACE_GROUPS: usize = 8;

const BRACE_LONGEST: usize = 4096;

/// The words a word's brace groups make (`{a,b}/x` gives `a/x` and `b/x`; `{j..l}` gives `j`, `k`, `l`),
/// or `None` when they are more than the cap, or the word is long, or has many groups: the work is
/// counted first in one pass, so it stays small whatever the word.
fn brace_expand_bounded(t: &str) -> Option<Vec<String>> {
    if t.len() > BRACE_LONGEST {
        return None;
    }
    let (n, groups, unmatched) = brace_shape(t);
    if unmatched || n > BRACE_CAP || groups > BRACE_GROUPS {
        return None;
    }
    Some(expand_counted(t))
}

fn expand_counted(t: &str) -> Vec<String> {
    match first_group(t) {
        None => vec![t.to_string()],
        Some((pre, alts, post)) => alts
            .into_iter()
            .flat_map(|a| expand_counted(&format!("{pre}{a}{post}")))
            .collect(),
    }
}

/// `brace_expand_bounded`, with a word over the cap read as a wildcard in place of each group.
pub(super) fn brace_expand(t: &str) -> Vec<String> {
    brace_expand_bounded(t).unwrap_or_else(|| vec![braces_to_star(t)])
}

/// A word with every brace group read as a wildcard.
fn braces_to_star(t: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for ch in t.chars() {
        match ch {
            '{' => {
                if depth == 0 {
                    out.push('*');
                }
                depth += 1;
            }
            '}' if depth > 0 => depth -= 1,
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}
