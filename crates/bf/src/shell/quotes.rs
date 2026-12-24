//! Quotes, expansions and what stands between two brackets: where each ends, and the text it stands for.

/// What `printf FORMAT ARGS...` writes, for the conversions `%s`, `%b`, `%q`, `%c`, `%d`, `%i`, `%u`
/// and `%%` and the escapes `\n`, `\t`, `\\`; the format is used again while arguments are left.
/// `None` for anything else.
pub(super) fn printf_text(fmt: &str, args: &[String]) -> Option<String> {
    let f: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut next = 0usize;
    loop {
        let mut used = false;
        let mut k = 0;
        while k < f.len() {
            match f[k] {
                '\\' if k + 1 < f.len() => {
                    out.push(match f[k + 1] {
                        'n' => '\n',
                        't' => '\t',
                        '\\' => '\\',
                        _ => return None,
                    });
                    k += 2;
                }
                '%' => {
                    let mut j = k + 1;
                    while j < f.len() && "-+ #0123456789.".contains(f[j]) {
                        j += 1;
                    }
                    match f.get(j) {
                        Some('%') => out.push('%'),
                        Some('s' | 'b' | 'q' | 'c' | 'd' | 'i' | 'u') => {
                            let a = args.get(next).map(|s| s.as_str()).unwrap_or("");
                            next += 1;
                            used = true;
                            if f[j] == 'c' {
                                out.extend(a.chars().take(1));
                            } else {
                                out.push_str(a);
                            }
                        }
                        _ => return None,
                    }
                    k = j + 1;
                }
                c => {
                    out.push(c);
                    k += 1;
                }
            }
        }
        if !used || next >= args.len() {
            return Some(out);
        }
    }
}

/// The text of a `$'...'` quote that starts at `b[i]` (after the opening quote), whether it holds an
/// escape that is not decoded here, and the index of the closing quote (or the end).
pub(super) fn ansi_c(b: &[char], mut i: usize) -> (String, bool, usize) {
    let mut text = String::new();
    let mut unknown = false;
    let n = b.len();
    let digits = |i: usize, max: usize, radix: u32| -> (u32, usize) {
        let mut v = 0u32;
        let mut k = 0;
        while k < max && i + k < n {
            match b[i + k].to_digit(radix) {
                Some(d) => v = v * radix + d,
                None => break,
            }
            k += 1;
        }
        (v, k)
    };
    while i < n && b[i] != '\'' {
        if b[i] == '\\' && i + 1 < n {
            let e = b[i + 1];
            i += 2;
            let simple = match e {
                'a' => Some('\u{7}'),
                'b' => Some('\u{8}'),
                'e' | 'E' => Some('\u{1b}'),
                'f' => Some('\u{c}'),
                'n' => Some('\n'),
                'r' => Some('\r'),
                't' => Some('\t'),
                'v' => Some('\u{b}'),
                '\\' | '\'' | '"' | '?' => Some(e),
                _ => None,
            };
            if let Some(c) = simple {
                text.push(c);
                continue;
            }
            let (v, k) = match e {
                'x' => digits(i, 2, 16),
                'u' => digits(i, 4, 16),
                'U' => digits(i, 8, 16),
                '0'..='7' => {
                    i -= 1;
                    digits(i, 3, 8)
                }
                _ => (0, 0),
            };
            match char::from_u32(v) {
                Some(c) if k > 0 => {
                    text.push(c);
                    i += k;
                }
                _ => {
                    unknown = true;
                    text.push(e);
                }
            }
            continue;
        }
        text.push(b[i]);
        i += 1;
    }
    (text, unknown, i)
}

/// Is `w` the `{name}` of a redirect that puts a new descriptor in a variable (`{fd}>file`)?
pub(super) fn is_fd_var(w: &str) -> bool {
    w.strip_prefix('{')
        .and_then(|r| r.strip_suffix('}'))
        .is_some_and(|v| {
            !v.is_empty()
                && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !v.starts_with(|c: char| c.is_ascii_digit())
        })
}

/// Does the `$` at `b[i]` start an expansion other than a plain one? Plain are `$name`, `${name}`, a
/// positional or special parameter (`$1`, `$@`, `$?`) and a command substitution `$( )`. Every other
/// form may evaluate text as code or turn it into other words: arithmetic (`$((`, `$[`), a subscript
/// (`${a[V]}`, zsh's `$x[V]`), an operator (`${x:V}`, `${V@P}`, `${V:-w}`), a zsh flag or modifier
/// (`${(e)V}`, `$~V`, `$=V`, `$^V`). Read as plain text when the `$` stands alone.
pub(super) fn evaluates_at(b: &[char], i: usize) -> bool {
    if b.get(i) != Some(&'$') {
        return false;
    }
    let name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match b.get(i + 1) {
        Some('(') => b.get(i + 2) == Some(&'('),
        Some('{') => {
            // `${name}` with nothing after the name and no subscript after the brace.
            let mut j = i + 2;
            while j < b.len() && name(b[j]) {
                j += 1;
            }
            !(j > i + 2 && b.get(j) == Some(&'}') && b.get(j + 1) != Some(&'['))
        }
        Some(c) if name(*c) => {
            let mut j = i + 1;
            while j < b.len() && name(b[j]) {
                j += 1;
            }
            b.get(j) == Some(&'[')
        }
        Some('@' | '*' | '?' | '!' | '$' | '-') => false,
        Some('#') => b.get(i + 2).is_some_and(|c| name(*c) || *c == '{'),
        // zsh's `$~V`, `$=V`, `$^V`, `$+V`, and arithmetic `$[ ]`; any other character leaves the `$`
        // as text.
        Some(c) => matches!(c, '~' | '=' | '^' | '+' | '['),
        None => false,
    }
}

/// Is `s` a zsh number range glob at its start (`<->`, `<1-9>`), and how long is it?
pub(super) fn number_range(b: &[char], i: usize) -> Option<usize> {
    if b.get(i) != Some(&'<') {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    if b.get(j) != Some(&'-') {
        return None;
    }
    j += 1;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    (b.get(j) == Some(&'>')).then_some(j + 1 - i)
}

/// Text with its shell quotes and backslashes removed, read as one word: no comment, no operator.
pub(super) fn unquote(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            '\\' if i + 1 < b.len() => {
                out.push(b[i + 1]);
                i += 2;
                continue;
            }
            q @ ('\'' | '"') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if q == '"' && b[i] == '\\' && i + 1 < b.len() {
                        i += 1;
                    }
                    out.push(b[i]);
                    i += 1;
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// Text with its quoted parts and escaped characters left out: what the shell reads as special.
pub(super) fn unquoted_only(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            '\\' => i += 2,
            q @ ('\'' | '"') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The shell code of the zsh `e` glob qualifiers in the text of a `( )` group (`e:'cmd':`, `e{cmd}`,
/// `#qe:cmd:`), with quotes removed. The text is read loosely and fails closed: any `e` followed by
/// any character counts, that character taken as the delimiter, and a `#` is never a comment here.
pub(super) fn qualifier_code(group: &str, _depth: usize) -> Vec<String> {
    let plain: Vec<char> = unquote(group).chars().collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k + 1 < plain.len() {
        let d = plain[k + 1];
        if plain[k] == 'e' && !d.is_whitespace() && d != ')' {
            let close = match d {
                '(' => ')',
                '[' => ']',
                '{' => '}',
                '<' => '>',
                x => x,
            };
            let mut j = k + 2;
            let mut code = String::new();
            while j < plain.len() && plain[j] != close {
                code.push(plain[j]);
                j += 1;
            }
            // Every `e` is a candidate, so a false one hides no later qualifier.
            if !code.trim().is_empty() {
                out.push(code);
            }
        }
        k += 1;
    }
    out
}

/// The text of the `$( )` and backtick substitutions in a body.
pub(super) fn substitutions(body: &str) -> Vec<(String, &'static str)> {
    let b: Vec<char> = body.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' {
            i += 2;
            continue;
        }
        if b[i] == '$' && i + 1 < b.len() && b[i + 1] == '(' {
            let (inner, next) = balanced(&b, i + 2);
            out.push((inner, "$("));
            i = next;
            continue;
        }
        // bash 5.3's `${ cmd; }`.
        if b[i] == '$'
            && b.get(i + 1) == Some(&'{')
            && matches!(b.get(i + 2), Some(' ' | '\t' | '\n' | '|'))
        {
            let (inner, next) = braced(&b, i + 2);
            out.push((inner.strip_prefix('|').unwrap_or(&inner).to_string(), "$("));
            i = next;
            continue;
        }
        if b[i] == '`' {
            let (inner, j) = backtick(&b, i);
            out.push((inner, "`"));
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

/// The command inside the backticks that open at `b[i]`, and the index of the closing backtick (or the
/// end). Inside, `` \` ``, `\\` and `\$` stand for the character itself, so `` `echo \`bf x\`` `` holds
/// the nested substitution `` `bf x` ``.
pub(super) fn backtick(b: &[char], i: usize) -> (String, usize) {
    let mut j = i + 1;
    let mut inner = String::new();
    while j < b.len() && b[j] != '`' {
        if b[j] == '\\' && j + 1 < b.len() {
            if matches!(b[j + 1], '`' | '\\' | '$') {
                inner.push(b[j + 1]);
            } else {
                inner.push('\\');
                inner.push(b[j + 1]);
            }
            j += 2;
            continue;
        }
        inner.push(b[j]);
        j += 1;
    }
    (inner, j)
}

/// The text up to the `}` that closes a `${ `, and the index after it. Quotes and escapes are skipped.
pub(super) fn braced(b: &[char], start: usize) -> (String, usize) {
    let mut depth = 1;
    let mut i = start;
    let mut s = String::new();
    while i < b.len() {
        match b[i] {
            '\\' if i + 1 < b.len() => {
                s.push('\\');
                s.push(b[i + 1]);
                i += 1;
            }
            q @ ('\'' | '"') => {
                s.push(q);
                i += 1;
                while i < b.len() && b[i] != q {
                    s.push(b[i]);
                    i += 1;
                }
                if i < b.len() {
                    s.push(q);
                }
            }
            '{' => {
                depth += 1;
                s.push('{');
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (s, i + 1);
                }
                s.push('}');
            }
            c => s.push(c),
        }
        i += 1;
    }
    (s, i)
}

/// The text up to the `)` that closes a `$(`, and the index after it. Quotes are skipped.
pub(super) fn balanced(b: &[char], start: usize) -> (String, usize) {
    let mut depth = 1;
    let mut i = start;
    let mut s = String::new();
    while i < b.len() {
        match b[i] {
            // An escaped character closes nothing and opens nothing (`\)`, `\'`).
            '\\' if i + 1 < b.len() => {
                s.push('\\');
                s.push(b[i + 1]);
                i += 1;
            }
            '\'' => {
                s.push('\'');
                i += 1;
                while i < b.len() && b[i] != '\'' {
                    s.push(b[i]);
                    i += 1;
                }
                if i < b.len() {
                    s.push('\'');
                }
            }
            '"' => {
                s.push('"');
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' && i + 1 < b.len() {
                        s.push(b[i]);
                        i += 1;
                    }
                    s.push(b[i]);
                    i += 1;
                }
                if i < b.len() {
                    s.push('"');
                }
            }
            '(' => {
                depth += 1;
                s.push('(');
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (s, i + 1);
                }
                s.push(')');
            }
            c => s.push(c),
        }
        i += 1;
    }
    (s, i)
}
