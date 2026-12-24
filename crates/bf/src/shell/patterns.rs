//! Patterns with `*`, `?` and classes, matched against a whole text.

/// `glob_match` on text.
pub(crate) fn pattern_matches(p: &str, s: &str) -> bool {
    let p: Vec<char> = p.chars().collect();
    let s: Vec<char> = s.chars().collect();
    glob_match(&p, &s)
}

/// Does the pattern match the whole text? `*` is any run of characters (a slash too), `?` is one
/// character, `[...]` is a class, a backslash quotes the next character.
pub(crate) fn glob_match(p: &[char], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|k| glob_match(rest, &s[k..])),
        Some(('?', rest)) => !s.is_empty() && glob_match(rest, &s[1..]),
        Some(('\\', rest)) if !rest.is_empty() => {
            s.first() == Some(&rest[0]) && glob_match(&rest[1..], &s[1..])
        }
        Some(('[', rest)) => match rest.iter().skip(1).position(|c| *c == ']') {
            Some(e) => {
                let class = &rest[..e + 1];
                let Some(c) = s.first() else { return false };
                let (neg, class) = match class.first() {
                    Some('!') | Some('^') => (true, &class[1..]),
                    _ => (false, class),
                };
                let mut hit = false;
                let mut k = 0;
                while k < class.len() {
                    if k + 2 < class.len() && class[k + 1] == '-' {
                        hit |= class[k] <= *c && *c <= class[k + 2];
                        k += 3;
                    } else {
                        hit |= class[k] == *c;
                        k += 1;
                    }
                }
                hit != neg && glob_match(&rest[e + 2..], &s[1..])
            }
            None => s.first() == Some(&'[') && glob_match(rest, &s[1..]),
        },
        Some((c, rest)) => s.first() == Some(c) && glob_match(rest, &s[1..]),
    }
}
