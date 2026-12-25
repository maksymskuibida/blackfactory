//! Variables and positional parameters of a line, and the values they can have.

use super::budget::spend;
use super::programs::is_flag;
use std::collections::HashMap;

/// The paths a write target stands for when `$0`, `$1`, `$@` and `$*` are bound to `args`
/// (`$0` is `args[0]`, `$1` is `args[1]`). A parameter with no word is replaced by a plain word.
pub(super) fn bind_positional(t: &str, args: &[String]) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    let all = |out: &mut Vec<String>| {
        let mut o = Vec::new();
        for a in args.iter().skip(1) {
            o.push(a.clone());
        }
        if o.is_empty() {
            o.push("_".to_string());
        }
        *out = o;
    };
    let mut variants: Vec<String> = vec![String::new()];
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$'
            && i + 1 < c.len()
            && (c[i + 1].is_ascii_digit() || matches!(c[i + 1], '@' | '*'))
        {
            let vals: Vec<String> = if c[i + 1].is_ascii_digit() {
                let n = c[i + 1].to_digit(10).unwrap_or(0) as usize;
                vec![args.get(n).cloned().unwrap_or_else(|| "_".to_string())]
            } else {
                let mut v = Vec::new();
                all(&mut v);
                v
            };
            let mut next = Vec::new();
            for base in &variants {
                for v in &vals {
                    next.push(format!("{base}{v}"));
                }
            }
            variants = next;
            i += 2;
        } else {
            for v in variants.iter_mut() {
                v.push(c[i]);
            }
            i += 1;
        }
    }
    variants
}

/// A path with each positional parameter (`$1`, `$@`, `$*`) replaced by a plain word.
pub(super) fn neutral_positional(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$'
            && i + 1 < c.len()
            && (c[i + 1].is_ascii_digit() || matches!(c[i + 1], '@' | '*'))
        {
            out.push('_');
            i += 2;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// A word with the variables that the same command line assigned replaced by their values.
pub(super) fn subst_vars(t: &str, vars: &HashMap<String, String>) -> String {
    if !t.contains('$') {
        return t.to_string();
    }
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$' && i + 1 < c.len() {
            let mut default: Option<String> = None;
            let (name, next) = if c[i + 1] == '{' {
                match c[i + 2..].iter().position(|x| *x == '}') {
                    Some(e) => {
                        let inner: String = c[i + 2..i + 2 + e].iter().collect();
                        // `${NAME:-value}`, `${NAME-value}`, `${NAME:=value}`, `${NAME=value}`: the
                        // value stands in when the name is not set.
                        let n = inner
                            .chars()
                            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                            .count();
                        let (nm, rest) = inner.split_at(n);
                        for op in [":-", ":=", "-", "="] {
                            if n > 0 {
                                if let Some(d) = rest.strip_prefix(op) {
                                    default = Some(d.to_string());
                                    break;
                                }
                            }
                        }
                        let name = if default.is_some() {
                            nm.to_string()
                        } else {
                            inner
                        };
                        (name, i + 3 + e)
                    }
                    None => (String::new(), i + 1),
                }
            } else {
                let mut j = i + 1;
                while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '_') {
                    j += 1;
                }
                (c[i + 1..j].iter().collect::<String>(), j)
            };
            if let Some(v) = vars.get(&name) {
                out.push_str(v);
                i = next;
                continue;
            }
            if let Some(d) = default {
                out.push_str(&d);
                i = next;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

fn is_assign_word(w: &str) -> bool {
    match w.split_once('=') {
        Some((k, _)) => {
            !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !k.chars().next().unwrap().is_ascii_digit()
        }
        None => false,
    }
}

/// The names a `read` command sets.
fn read_names(rest: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut it = rest[1..].iter();
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "-p" | "-n" | "-N" | "-t" | "-u" | "-d") {
            it.next();
        } else if a == "-a" {
            names.extend(it.next().cloned());
        } else if !is_flag(a) {
            names.push(a.clone());
        }
    }
    if names.is_empty() {
        names.push("REPLY".to_string());
    }
    names
}

/// The variables a command line assigns (`D=factory`, `export D=factory`), every value of each, in order.
pub(super) fn assigned_vars(parsed: &[crate::shell::Parsed]) -> HashMap<String, Vec<String>> {
    let mut vars: HashMap<String, Vec<String>> = HashMap::new();
    const LEAD: &[&str] = &[
        "do", "then", "else", "elif", "if", "while", "until", "{", "!", "time",
    ];
    for p in parsed {
        let lead = p
            .words
            .iter()
            .take_while(|w| LEAD.contains(&w.as_str()))
            .count();
        let rest = &p.words[lead..];
        // `for d in a b c`: the variable takes each word in turn.
        if rest.first().map(|w| w.as_str()) == Some("for")
            && rest.get(2).map(|w| w.as_str()) == Some("in")
        {
            if let Some(name) = rest.get(1).filter(|n| is_assign_word(&format!("{n}="))) {
                for v in &rest[3..] {
                    vars.entry(name.to_string()).or_default().push(v.clone());
                }
            }
        }
        // `read d`: the variable takes the words of each line the command is given.
        if rest.first().map(|w| w.as_str()) == Some("read") {
            let names = read_names(rest);
            if let Some(text) = &p.input {
                for line in text.lines() {
                    let mut toks = line.split_whitespace();
                    for (n, name) in names.iter().enumerate() {
                        let v = if n + 1 == names.len() {
                            toks.by_ref().collect::<Vec<_>>().join(" ")
                        } else {
                            toks.next().unwrap_or("").to_string()
                        };
                        vars.entry(name.to_string()).or_default().push(v);
                    }
                }
            }
        }
        // `${D:=value}` and `${D=value}` assign D for the commands that follow.
        for w in &p.words {
            let mut from = 0;
            while let Some(o) = w[from..].find("${") {
                let start = from + o + 2;
                let Some(e) = w[start..].find('}') else { break };
                let inner = &w[start..start + e];
                let n = inner
                    .chars()
                    .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                    .count();
                let (nm, rest2) = inner.split_at(n);
                if n > 0 {
                    if let Some(v) = rest2.strip_prefix(":=").or_else(|| rest2.strip_prefix('=')) {
                        vars.entry(nm.to_string()).or_default().push(v.to_string());
                    }
                }
                from = start + e;
            }
        }
        let mut declared = false;
        for (k, w) in p.words.iter().enumerate() {
            if matches!(
                w.as_str(),
                "export" | "declare" | "typeset" | "readonly" | "local" | "set" | "env"
            ) {
                declared = true;
                continue;
            }
            if is_assign_word(w) && (declared || p.words[..k].iter().all(|x| is_assign_word(x))) {
                if let Some((n, v)) = w.split_once('=') {
                    vars.entry(n.to_string()).or_default().push(v.to_string());
                }
            } else if !declared {
                break;
            }
        }
    }
    vars
}

/// The readings of the line's variables a target is judged under: the last value of each, each
/// position of the assignments for all names together, and each value of one name with the others at
/// their last. A name assigned again later cannot hide an earlier value.
pub(super) fn var_readings(vars: &HashMap<String, Vec<String>>) -> Vec<HashMap<String, String>> {
    let last: HashMap<String, String> = vars
        .iter()
        .filter_map(|(k, v)| v.last().map(|x| (k.clone(), x.clone())))
        .collect();
    // Each reading is a copy of every name, so their memory grows with the square of the assignments: a
    // line with more than a few hundred is not judged, and the call is refused (the budget is spent).
    let total: usize = vars.values().map(|v| v.len()).sum();
    if total > 256 {
        spend(usize::MAX);
        return vec![last];
    }
    let mut out = vec![last.clone()];
    let longest = vars.values().map(|v| v.len()).max().unwrap_or(0);
    for i in 0..longest {
        out.push(
            vars.iter()
                .filter_map(|(k, v)| v.get(i.min(v.len() - 1)).map(|x| (k.clone(), x.clone())))
                .collect(),
        );
    }
    for (k, v) in vars {
        for x in v {
            // Each reading is a copy of every name: the work grows with the square of the names.
            if !spend(last.len() + 1) {
                return out;
            }
            let mut m = last.clone();
            m.insert(k.clone(), x.clone());
            out.push(m);
        }
    }
    out
}
