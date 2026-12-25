//! Wildcards of a path, part by part.

/// One character of a path segment that may stand for more than itself.
pub(super) enum Tok {
    Lit(char),
    /// `*`, `?`, `[...]`: a glob.
    Glob(bool),
    /// A command substitution, a variable or a brace group: unknown text without a slash.
    Dyn,
}

pub(super) fn seg_tokens(seg: &str) -> Vec<Tok> {
    let c: Vec<char> = seg.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '*' => out.push(Tok::Glob(true)),
            '?' => out.push(Tok::Glob(false)),
            '[' => {
                while i < c.len() && c[i] != ']' {
                    i += 1;
                }
                out.push(Tok::Glob(false));
            }
            '$' => {
                if i + 1 < c.len() && c[i + 1] == '(' {
                    // `$(..)`
                    i += 4;
                } else if i + 1 < c.len() && c[i + 1] == '{' {
                    while i < c.len() && c[i] != '}' {
                        i += 1;
                    }
                } else {
                    while i + 1 < c.len() && (c[i + 1].is_ascii_alphanumeric() || c[i + 1] == '_') {
                        i += 1;
                    }
                }
                out.push(Tok::Dyn);
            }
            '`' => {
                // "`..`"
                i += 3;
                out.push(Tok::Dyn);
            }
            ch => out.push(Tok::Lit(ch)),
        }
        i += 1;
    }
    out
}

/// Whether the tokens can stand for the whole of `s`, in any case: on a disk that ignores case `FACTORY/log/*`
/// names what `factory/log/*` names, as it does for a path with no wildcard. One row of a table for each token, so the work is
/// the product of the two lengths whatever the stars (a word of many stars is not a way to stall).
fn tok_match(toks: &[Tok], s: &[char]) -> bool {
    let mut cur = vec![false; s.len() + 1];
    cur[0] = true;
    for t in toks {
        let mut next = vec![false; s.len() + 1];
        match t {
            Tok::Lit(c) => {
                for j in 0..s.len() {
                    next[j + 1] =
                        cur[j] && (s[j] == *c || s[j].to_lowercase().eq(c.to_lowercase()));
                }
            }
            Tok::Glob(false) => {
                next[1..(s.len() + 1)].copy_from_slice(&cur[..s.len()]);
            }
            _ => {
                let mut seen = false;
                for j in 0..=s.len() {
                    seen |= cur[j];
                    next[j] = seen;
                }
            }
        }
        cur = next;
    }
    cur[s.len()]
}

pub(super) fn seg_matches(pat: &str, lit: &str) -> bool {
    let chars: Vec<char> = lit.chars().collect();
    tok_match(&seg_tokens(pat), &chars)
}

/// What a segment would be if every wildcard were an `x`.
pub(super) fn literalize(seg: &str) -> String {
    seg_tokens(seg)
        .iter()
        .map(|k| match k {
            Tok::Lit(c) => *c,
            _ => 'x',
        })
        .collect()
}

/// The segments of an absolute pattern, with the `.` and `..` that are written out folded away.
pub(super) fn pattern_segments(p: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s.to_string()),
        }
    }
    out
}
