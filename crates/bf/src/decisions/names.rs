//! How a name is held (D-52): the one rule every decision applies to a name in the human's words.
//!
//! A message holds a name when the name stands in it as a whole word: the same letters, digits and
//! dashes with upper and lower case not told apart, with no letter or digit of any script, no combining
//! mark, no dash, no underscore, no slash and no backslash right before or after it and no dot right
//! before it. A dot right after it counts against it only when a letter, a digit, a dash, an underscore,
//! a slash or a backslash follows that dot. A space's name counts only with the word `space` right
//! beside it, quotes or backticks around the name allowed.

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// A combining mark of the ranges that matter in practice (accents, Indic and Hebrew points, joiners
/// of emoji, variation selectors).
fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
        | 0x05C4..=0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
        | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957 | 0x0962..=0x0963
        | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x200D | 0x20D0..=0x20FF | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F)
}

fn is_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// A character that, right beside a name, makes the name a part of something longer.
fn glues(c: char) -> bool {
    c.is_alphanumeric() || is_mark(c) || is_dash(c) || matches!(c, '_' | '/' | '\\')
}

fn quote_like(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '`'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201C}'
            | '\u{201D}'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '<'
            | '>'
    )
}

/// Where in `text` (as chars) the whole-word occurrences of `name` begin and end.
fn occurrences(text: &[char], name: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if name.is_empty() || text.len() < name.len() {
        return out;
    }
    for i in 0..=(text.len() - name.len()) {
        if !(0..name.len()).all(|j| lower(text[i + j]) == name[j]) {
            continue;
        }
        let end = i + name.len();
        if i > 0 {
            let b = text[i - 1];
            if glues(b) || b == '.' {
                continue;
            }
        }
        if end < text.len() {
            let a = text[end];
            if glues(a) {
                continue;
            }
            if a == '.' {
                if let Some(&n) = text.get(end + 1) {
                    if glues(n) {
                        continue;
                    }
                }
            }
        }
        out.push((i, end));
    }
    out
}

fn chars_lower(s: &str) -> Vec<char> {
    s.chars().map(lower).collect()
}

/// Does the message hold `name` as a whole word of its own?
pub fn holds_name(text: &str, name: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    !occurrences(&t, &chars_lower(name.trim())).is_empty()
}

fn space_before(t: &[char], start: usize) -> bool {
    let mut i = start;
    while i > 0 && quote_like(t[i - 1]) {
        i -= 1;
    }
    let ws = i;
    while i > 0 && t[i - 1].is_whitespace() {
        i -= 1;
    }
    if i == ws || i < 5 {
        return false;
    }
    let w: String = t[i - 5..i].iter().map(|c| lower(*c)).collect();
    w == "space" && (i == 5 || !(t[i - 6].is_alphanumeric() || is_mark(t[i - 6])))
}

fn space_after(t: &[char], end: usize) -> bool {
    let mut i = end;
    while i < t.len() && quote_like(t[i]) {
        i += 1;
    }
    let ws = i;
    while i < t.len() && t[i].is_whitespace() {
        i += 1;
    }
    if i == ws || i + 5 > t.len() {
        return false;
    }
    let w: String = t[i..i + 5].iter().map(|c| lower(*c)).collect();
    w == "space" && (i + 5 == t.len() || !(t[i + 5].is_alphanumeric() || is_mark(t[i + 5])))
}

/// Does the message hold the space `name`: the name as a whole word with the word `space` right
/// before or right after it?
pub fn holds_space(text: &str, name: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    occurrences(&t, &chars_lower(name.trim()))
        .into_iter()
        .any(|(s, e)| space_before(&t, s) || space_after(&t, e))
}

/// The looser check that a message names a space other than the one decided: a name other than
/// `default` counts with or without the word `space`; `default`, a word of ordinary speech, counts
/// only with it.
pub fn names_space_loosely(text: &str, name: &str) -> bool {
    if name.trim().eq_ignore_ascii_case("default") {
        holds_space(text, name)
    } else {
        holds_name(text, name)
    }
}
