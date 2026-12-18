//! R-121 acceptance 1, C-60: no default-suite test is decided by a clock but a hang guard of at least 20 s.
//!
//! The default suite is every test but those the timing rule selects (every test of `timing.rs`, every test
//! whose name begins with `timing_`, and the sandbox cost test of `controls.rs`). A test is decided by a clock
//! when a condition it reaches (an `assert` macro, an `if` or a `while`) reads `Instant`, `elapsed`,
//! `SystemTime` or a value made from them. The condition is a hang guard when every duration it is bounded by
//! is at least 20 s, a `Duration` or an `as_secs`/`as_millis` comparison, followed through constants, the
//! parameters of the helper and the values the test took from a clock. A clock that is only printed, only
//! sets a file's age, or only gates a branch the default tests never switch on (a `bool` parameter every
//! call of the default suite gives `false`) decides nothing. The functions a test reaches are those of its
//! own file and of `tests/common/`; in `src/` only the functions of a `#[cfg(test)]` module.
//!
//! The page scripts of the browser test files wait through `until(cond, ms)`: outside the `timing_` tests,
//! every `until` with a literal limit gives at least 20 s.

#[path = "support/rs_lex.rs"]
mod rs_lex;

use rs_lex::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const GUARD_MS: u64 = 20_000;
/// The words that read a clock, and the calls that wait for a given `Duration` and answer by whether it ran
/// out: a bound given to such a call is a time claim as much as a comparison with `elapsed` is.
const CLOCK_WORDS: [&str; 12] = [
    "elapsed",
    "Instant",
    "SystemTime",
    "duration_since",
    "recv_timeout",
    "wait_timeout",
    "wait_timeout_while",
    "park_timeout",
    "set_read_timeout",
    "set_write_timeout",
    "recv_deadline",
    "wait_with_timeout",
];
const NOT_CONSTS: [&str; 5] = ["ZERO", "MAX", "UNIX_EPOCH", "EPOCH", "MIN"];

#[derive(PartialEq, Clone, Copy, Debug)]
enum Kind {
    TestFile,
    Pool,
    SrcFile,
}

struct Src {
    path: String,
    text: String,
    m: String,
    fns: Vec<FnDef>,
    kind: Kind,
}

impl Src {
    fn new(path: &str, text: &str, kind: Kind) -> Src {
        let m = mask(text);
        let fns = fns(&m);
        Src {
            path: path.to_string(),
            text: text.to_string(),
            m,
            fns,
            kind,
        }
    }
    fn eligible(&self, f: &FnDef) -> bool {
        self.kind != Kind::SrcFile || f.in_cfg_test
    }
    fn stem(&self) -> &str {
        Path::new(&self.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
    }
}

type FnId = (usize, usize);

struct Site {
    caller: FnId,
    file: usize,
    args: Vec<(usize, usize)>,
}

fn is_timing(s: &Src, f: &FnDef) -> bool {
    s.kind == Kind::TestFile && s.stem() == "timing"
        || f.name.starts_with("timing_")
        || (s.stem() == "controls"
            && f.name == "the_sandbox_costs_a_little_and_the_policy_can_switch_it_off")
}

fn prev_word(m: &str, pos: usize) -> &str {
    let t = m[..pos].trim_end();
    let b = t.as_bytes();
    let mut s = b.len();
    while s > 0 && is_ident(b[s - 1]) {
        s -= 1;
    }
    &t[s..]
}

struct World<'a> {
    srcs: &'a [Src],
    sites: HashMap<FnId, Vec<Site>>,
    /// The names that stand for `Instant` or `SystemTime` (`use .. Instant as X`, `type X = ..Instant;`).
    aliases: HashSet<String>,
}

impl World<'_> {
    fn lookup(&self, name: &str, file: usize) -> Vec<FnId> {
        let mut out = Vec::new();
        for (si, s) in self.srcs.iter().enumerate() {
            let ok = si == file || (s.kind == Kind::Pool && self.srcs[file].kind != Kind::SrcFile);
            if !ok {
                continue;
            }
            for (fi, f) in s.fns.iter().enumerate() {
                if f.name == name && s.eligible(f) && !f.is_test {
                    out.push((si, fi));
                }
            }
        }
        out
    }

    fn const_rhs(&self, file: usize, name: &str) -> Option<(usize, String)> {
        for (si, s) in self.srcs.iter().enumerate() {
            if si != file && s.kind != Kind::Pool {
                continue;
            }
            for p in find_word(&s.m, name) {
                if prev_word(&s.m, p) == "const" {
                    let eq = s.m[p..].find('=')? + p;
                    let semi = s.m[eq..].find(';')? + eq;
                    return Some((si, s.m[eq + 1..semi].to_string()));
                }
            }
        }
        None
    }

    /// The parameters of a function: (name, type, index among the non-self ones).
    fn params(&self, id: FnId) -> Vec<(String, String, usize)> {
        let s = &self.srcs[id.0];
        let f = &s.fns[id.1];
        let mut out = Vec::new();
        let mut k = 0;
        for (a, z) in split_top(&s.m, f.params.0, f.params.1) {
            let t = &s.m[a..z];
            if t.contains("self") && !t.contains(':') || t.trim().ends_with("self") {
                continue;
            }
            let (pat, ty) = t.split_once(':').unwrap_or((t, ""));
            let name = pat.replace("mut ", "").trim().to_string();
            out.push((name, ty.trim().to_string(), k));
            k += 1;
        }
        out
    }

    /// A number a piece of text stands for: a literal, a product, a constant, a parameter.
    fn value_of(&self, text: &str, id: FnId, depth: usize) -> Vec<Option<u64>> {
        let t = text.trim().trim_start_matches(['*', '&']).trim();
        if t.is_empty() {
            return vec![None];
        }
        if t.contains('*') {
            let mut acc = vec![Some(1u64)];
            for part in t.split('*') {
                let v = self.value_of(part, id, depth);
                let mut next = Vec::new();
                for a in &acc {
                    for b in &v {
                        next.push(match (a, b) {
                            (Some(a), Some(b)) => Some(a * b),
                            _ => None,
                        });
                    }
                }
                acc = next;
            }
            return acc;
        }
        let t = t.trim_start_matches('(').trim_end_matches(')').trim();
        let digits: String = t.chars().filter(|c| *c != '_').collect();
        if let Ok(v) = digits.parse::<u64>() {
            return vec![Some(v)];
        }
        if t.bytes().all(is_ident) && depth > 0 {
            if let Some((_, _, idx)) = self.params(id).into_iter().find(|(n, _, _)| n == t) {
                return self.at_sites(id, idx, depth, |w, text, caller| {
                    w.value_of(text, caller, depth - 1)
                });
            }
            if let Some((si, rhs)) = self.const_rhs(id.0, t) {
                return self.value_of(&rhs, (si, 0), depth - 1);
            }
        }
        vec![None]
    }

    fn at_sites(
        &self,
        id: FnId,
        idx: usize,
        _depth: usize,
        f: impl Fn(&World, &str, FnId) -> Vec<Option<u64>>,
    ) -> Vec<Option<u64>> {
        let Some(sites) = self.sites.get(&id) else {
            return vec![None];
        };
        let mut out = Vec::new();
        for site in sites {
            match site.args.get(idx) {
                Some((a, z)) => out.extend(f(self, &self.srcs[site.file].m[*a..*z], site.caller)),
                None => out.push(None),
            }
        }
        if out.is_empty() {
            out.push(None);
        }
        out
    }

    /// The durations in milliseconds that bound a condition's text.
    fn bounds_in(
        &self,
        text: &str,
        id: FnId,
        tainted: &HashMap<String, Vec<Option<u64>>>,
        depth: usize,
    ) -> Vec<Option<u64>> {
        let mut out: Vec<Option<u64>> = Vec::new();
        for (unit, word) in [(1000u64, "from_secs"), (1, "from_millis")] {
            for p in find_word(text, word) {
                let open = p + word.len();
                if text.as_bytes().get(open) != Some(&b'(') {
                    continue;
                }
                for (a, z) in call_args(text, open) {
                    out.extend(
                        self.value_of(&text[a..z], id, depth)
                            .into_iter()
                            .map(|v| v.map(|v| v * unit)),
                    );
                }
            }
        }
        for (unit, call) in [(1000u64, ".as_secs()"), (1, ".as_millis()")] {
            let mut from = 0;
            while let Some(p) = text[from..].find(call) {
                let mut rest = text[from + p + call.len()..].trim_start();
                for cast in ["as u64", "as u128", "as f64"] {
                    if let Some(r) = rest.strip_prefix(cast) {
                        rest = r.trim_start();
                    }
                }
                let after_op = rest.trim_start_matches(['<', '>', '=']).trim_start();
                if after_op.len() != rest.len() {
                    let num: String = after_op
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '_')
                        .collect();
                    if let Ok(v) = num.replace('_', "").parse::<u64>() {
                        out.push(Some(v * unit));
                    }
                }
                from += p + call.len();
            }
        }
        let params = self.params(id);
        for (pos, w) in idents(text) {
            let before = text[..pos].trim_end();
            if before.ends_with('.') || before.ends_with("::") {
                continue;
            }
            if let Some(b) = tainted.get(w) {
                out.extend(b.iter().cloned());
            } else if w.len() > 1
                && w.bytes()
                    .all(|c| c.is_ascii_uppercase() || c == b'_' || c.is_ascii_digit())
                && !NOT_CONSTS.contains(&w)
            {
                match self.const_rhs(id.0, w) {
                    Some((si, rhs)) if depth > 0 => {
                        out.extend(self.bounds_in(&rhs, (si, 0), &HashMap::new(), depth - 1))
                    }
                    _ => {}
                }
            } else if let Some((_, _, idx)) = params
                .iter()
                .find(|(n, ty, _)| n == w && ty.contains("Duration"))
            {
                if depth > 0 {
                    out.extend(self.at_sites(id, *idx, depth, |wd, t, caller| {
                        wd.bounds_in(t, caller, &HashMap::new(), depth - 1)
                    }));
                } else {
                    out.push(None);
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

#[allow(clippy::needless_range_loop)]
fn clause_end(m: &str, from: usize) -> usize {
    let b = m.as_bytes();
    let mut d = 0i32;
    for k in from..b.len() {
        match b[k] {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' | b'}' => {
                d -= 1;
                if d < 0 {
                    return k;
                }
            }
            b';' if d == 0 => return k,
            _ => {}
        }
    }
    b.len()
}

/// The `{` that opens the block of an `if` or `while` whose condition starts at `from`.
#[allow(clippy::needless_range_loop)]
fn cond_end(m: &str, from: usize) -> usize {
    let b = m.as_bytes();
    let mut d = 0i32;
    for k in from..b.len() {
        match b[k] {
            b'(' | b'[' => d += 1,
            b')' | b']' => d -= 1,
            b'{' if d == 0 => return k,
            _ => {}
        }
    }
    b.len()
}

fn has_clock(
    text: &str,
    tainted: &HashMap<String, Vec<Option<u64>>>,
    aliases: &HashSet<String>,
) -> bool {
    CLOCK_WORDS.iter().any(|w| !find_word(text, w).is_empty())
        || idents(text)
            .iter()
            .any(|(_, w)| tainted.contains_key(*w) || aliases.contains(*w))
}

/// Every name that stands for `Instant` or `SystemTime` in the sources: `X` of `Instant as X` (a plain use,
/// a use group or a use inside a function) and of `type X = ..Instant;`, and the aliases of those aliases,
/// repeated until nothing new is found.
fn clock_aliases(srcs: &[Src]) -> HashSet<String> {
    let mut found: HashSet<String> = HashSet::new();
    loop {
        let before = found.len();
        for s in srcs {
            let m = &s.m;
            let is_clock = |w: &str, found: &HashSet<String>| {
                w == "Instant" || w == "SystemTime" || found.contains(w)
            };
            for (pos, w) in idents(m) {
                if !is_clock(w, &found) {
                    continue;
                }
                let at = skip_ws(m, pos + w.len());
                if m[at..].starts_with("as")
                    && !m[at..].as_bytes().get(2).is_some_and(|b| is_ident(*b))
                {
                    let name_at = skip_ws(m, at + 2);
                    let name: String = m[name_at..]
                        .bytes()
                        .take_while(|b| is_ident(*b))
                        .map(|b| b as char)
                        .collect();
                    if !name.is_empty() && name != "_" {
                        found.insert(name);
                    }
                }
            }
            for p in find_word(m, "type") {
                let end = clause_end(m, p);
                let Some(eqo) = m[p..end].find('=') else {
                    continue;
                };
                let name: String = m[p + 4..p + eqo]
                    .trim()
                    .chars()
                    .take_while(|c| is_ident(*c as u8))
                    .collect();
                let rhs = &m[p + eqo + 1..end];
                if !name.is_empty() && idents(rhs).iter().any(|(_, w)| is_clock(w, &found)) {
                    found.insert(name);
                }
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// The expression a `bool` function ends with: what follows its last `;` or closed block at its own level.
fn tail_of(m: &str, body: (usize, usize)) -> Option<(usize, usize)> {
    let b = m.as_bytes();
    let mut d = 0i32;
    let mut start = body.0 + 1;
    for k in body.0 + 1..body.1 {
        match b[k] {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' => d -= 1,
            b'}' => {
                d -= 1;
                if d == 0 {
                    start = k + 1;
                }
            }
            b';' if d == 0 => start = k + 1,
            _ => {}
        }
    }
    (!m[start..body.1].trim().is_empty()).then_some((start, body.1))
}

/// A function that gives a `bool`.
fn returns_bool(m: &str, f: &FnDef) -> bool {
    let head = m[f.params.1..f.body.0].trim_start_matches(')').trim();
    head.strip_prefix("->")
        .is_some_and(|t| t.split("where").next().unwrap_or("").trim() == "bool")
}

enum Ev {
    Taint {
        lhs: (usize, usize),
        rhs: (usize, usize),
    },
    Check {
        cond: (usize, usize),
    },
}

fn analyse(w: &World, id: FnId, out: &mut Vec<String>) {
    let s = &w.srcs[id.0];
    let f = &s.fns[id.1];
    let m = &s.m;
    let (b0, b1) = f.body;
    // Blocks of `if <bool parameter>` that no call of the default suite switches on.
    let mut skip: Vec<(usize, usize)> = Vec::new();
    for (name, ty, idx) in w.params(id) {
        if ty != "bool" {
            continue;
        }
        let all_false = w.sites.get(&id).is_some_and(|sites| {
            !sites.is_empty()
                && sites.iter().all(|st| {
                    st.args
                        .get(idx)
                        .is_some_and(|(a, z)| w.srcs[st.file].m[*a..*z].trim() == "false")
                })
        });
        if !all_false {
            continue;
        }
        for p in find_word(&m[b0..b1], &name) {
            let p = b0 + p;
            if prev_word(m, p) == "if" {
                let at = skip_ws(m, p + name.len());
                if m.as_bytes().get(at) == Some(&b'{') {
                    if let Some(c) = close_of(m, at) {
                        skip.push((at, c));
                    }
                }
            }
        }
    }
    let mut evs: Vec<(usize, Ev)> = Vec::new();
    for p in find_word(&m[b0..b1], "let") {
        let p = b0 + p;
        let pw = prev_word(m, p);
        if pw == "if" || pw == "while" {
            continue;
        }
        let end = clause_end(m, p);
        let Some(eqo) = m[p..end].find('=') else {
            continue;
        };
        let eq = p + eqo;
        evs.push((
            p,
            Ev::Taint {
                lhs: (p + 3, eq),
                rhs: (eq + 1, end),
            },
        ));
    }
    // `x = expr;` and `x.push(expr);` at the start of a statement.
    let bytes = m.as_bytes();
    for k in b0..b1 {
        if bytes[k] == b'='
            && bytes.get(k + 1) != Some(&b'=')
            && bytes.get(k + 1) != Some(&b'>')
            && k > 0
            && !b"=!<>+-*/%&|^".contains(&bytes[k - 1])
        {
            let lead = m[..k]
                .rfind([';', '{', '}'])
                .map(|x| x + 1)
                .unwrap_or(0)
                .max(b0);
            let lhs = m[lead..k].trim();
            if !lhs.is_empty()
                && lhs.bytes().all(|c| is_ident(c) || c == b'.' || c == b'*')
                && lhs != "let"
            {
                evs.push((
                    k,
                    Ev::Taint {
                        lhs: (lead, k),
                        rhs: (k + 1, clause_end(m, k)),
                    },
                ));
            }
        }
    }
    for p in find_word(&m[b0..b1], "push") {
        let p = b0 + p;
        if m[..p].ends_with('.') && m.as_bytes().get(p + 4) == Some(&b'(') {
            let recv = {
                let t = &m[..p - 1];
                let mut e = t.len();
                while e > 0 && is_ident(t.as_bytes()[e - 1]) {
                    e -= 1;
                }
                (e, t.len())
            };
            if let Some(c) = close_of(m, p + 4) {
                evs.push((
                    p,
                    Ev::Taint {
                        lhs: recv,
                        rhs: (p + 5, c),
                    },
                ));
            }
        }
    }
    for kw in ["if", "while"] {
        for p in find_word(&m[b0..b1], kw) {
            let p = b0 + p;
            let end = cond_end(m, p + kw.len());
            evs.push((
                p,
                Ev::Check {
                    cond: (p + kw.len(), end),
                },
            ));
        }
    }
    // The scrutinee of a `match` and the receiver of `.then(` and `.then_some(` are conditions too.
    for p in find_word(&m[b0..b1], "match") {
        let p = b0 + p;
        evs.push((
            p,
            Ev::Check {
                cond: (p + 5, cond_end(m, p + 5)),
            },
        ));
    }
    for call in ["then", "then_some"] {
        for p in find_word(&m[b0..b1], call) {
            let p = b0 + p;
            if !m[..p].ends_with('.') || m.as_bytes().get(skip_ws(m, p + call.len())) != Some(&b'(')
            {
                continue;
            }
            let dot = p - 1;
            let lead = m[..dot]
                .rfind([';', '{', '}'])
                .map(|x| x + 1)
                .unwrap_or(0)
                .max(b0);
            evs.push((p, Ev::Check { cond: (lead, dot) }));
        }
    }
    // A function that gives a `bool` is a condition by what it returns: its tail and every `return`.
    if returns_bool(m, f) {
        if let Some((a, z)) = tail_of(m, f.body) {
            let t = m[a..z].trim_start();
            let branch = ["if", "match", "while", "loop", "for"].iter().any(|kw| {
                t.starts_with(kw) && !t.as_bytes().get(kw.len()).is_some_and(|c| is_ident(*c))
            });
            if !branch {
                evs.push((a, Ev::Check { cond: (a, z) }));
            }
        }
        for p in find_word(&m[b0..b1], "return") {
            let p = b0 + p;
            evs.push((
                p,
                Ev::Check {
                    cond: (p + 6, clause_end(m, p + 6)),
                },
            ));
        }
    }
    for mac in [
        "assert",
        "assert_eq",
        "assert_ne",
        "debug_assert",
        "debug_assert_eq",
    ] {
        for p in find_word(&m[b0..b1], mac) {
            let p = b0 + p;
            let at = p + mac.len();
            if m.as_bytes().get(at) != Some(&b'!') {
                continue;
            }
            let open = skip_ws(m, at + 1);
            if m.as_bytes().get(open) != Some(&b'(') {
                continue;
            }
            let args = call_args(m, open);
            let n = if mac.ends_with("eq") || mac.ends_with("ne") {
                2
            } else {
                1
            };
            if let (Some(a), Some(z)) = (args.first(), args.get(n - 1)) {
                evs.push((p, Ev::Check { cond: (a.0, z.1) }));
            }
        }
    }
    evs.sort_by_key(|e| e.0);
    let mut tainted: HashMap<String, Vec<Option<u64>>> = HashMap::new();
    for (pos, ev) in evs {
        if skip.iter().any(|(a, z)| pos > *a && pos < *z) {
            continue;
        }
        match ev {
            Ev::Taint { lhs, rhs } => {
                let r = &m[rhs.0..rhs.1.min(m.len())];
                // A closure is not a reading: what it returns is judged where it is called.
                let closure =
                    r.trim_start().starts_with('|') || r.trim_start().starts_with("move |");
                if !closure && has_clock(r, &tainted, &w.aliases) {
                    let b = w.bounds_in(r, id, &tainted, 4);
                    for (_, name) in idents(&m[lhs.0..lhs.1]) {
                        if !["mut", "ref", "_"].contains(&name) {
                            tainted
                                .entry(name.to_string())
                                .or_default()
                                .extend(b.clone());
                        }
                    }
                }
            }
            Ev::Check { cond } => {
                let c = &m[cond.0..cond.1.min(m.len())];
                if !has_clock(c, &tainted, &w.aliases) {
                    continue;
                }
                let b = w.bounds_in(c, id, &tainted, 4);
                let ok = !b.is_empty() && b.iter().all(|v| v.is_some_and(|v| v >= GUARD_MS));
                if !ok {
                    out.push(format!(
                        "{}: fn {}: `{}` is decided by a clock with bounds {:?} ms, and a hang guard gives at least {} ms",
                        s.path,
                        f.name,
                        squash(c).chars().take(100).collect::<String>(),
                        b,
                        GUARD_MS
                    ));
                }
            }
        }
    }
}

/// The problems of a set of sources: every function a default-suite test reaches that a clock decides.
fn clock_problems(srcs: &[Src]) -> Vec<String> {
    let mut w = World {
        srcs,
        sites: HashMap::new(),
        aliases: clock_aliases(srcs),
    };
    let mut queue: Vec<FnId> = Vec::new();
    let mut seen: HashSet<FnId> = HashSet::new();
    for (si, s) in srcs.iter().enumerate() {
        if s.kind == Kind::Pool {
            continue;
        }
        for (fi, f) in s.fns.iter().enumerate() {
            if f.is_test && s.eligible(f) && !is_timing(s, f) && seen.insert((si, fi)) {
                queue.push((si, fi));
            }
        }
    }
    let mut order = Vec::new();
    while let Some(id) = queue.pop() {
        order.push(id);
        let s = &srcs[id.0];
        let f = &s.fns[id.1];
        let m = &s.m;
        for (off, name) in idents(&m[f.body.0 + 1..f.body.1]) {
            let pos = f.body.0 + 1 + off;
            let at = pos + name.len();
            if m.as_bytes().get(at) != Some(&b'(') {
                continue;
            }
            for callee in w.lookup(name, id.0) {
                let args = call_args(m, at);
                w.sites.entry(callee).or_default().push(Site {
                    caller: id,
                    file: id.0,
                    args,
                });
                if seen.insert(callee) {
                    queue.push(callee);
                }
            }
        }
    }
    let mut out = Vec::new();
    for id in order {
        analyse(&w, id, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// The `until(cond, ms, ..)` calls of a browser test file's page scripts outside the `timing_` tests whose
/// literal limit is under 20 s.
fn until_problems(path: &str, text: &str) -> Vec<String> {
    let m = mask(text);
    let fs_ = fns(&m);
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = text[from..].find("until(") {
        let at = from + p;
        from = at + 6;
        if at > 0 && is_ident(b[at - 1]) {
            continue;
        }
        if enclosing(&fs_, at).is_some_and(|f| f.name.starts_with("timing_")) {
            continue;
        }
        let mut k = from;
        let stop = (from + 400).min(b.len());
        while k < stop {
            if b[k] == b',' {
                let mut j = k + 1;
                while j < stop && b[j] == b' ' {
                    j += 1;
                }
                let ds = j;
                while j < stop && (b[j].is_ascii_digit() || b[j] == b'_') {
                    j += 1;
                }
                let mut e = j;
                while e < stop && b[e] == b' ' {
                    e += 1;
                }
                if j > ds && e < stop && (b[e] == b',' || b[e] == b')') {
                    let v: u64 = text[ds..j].replace('_', "").parse().unwrap_or(0);
                    if v < GUARD_MS {
                        out.push(format!(
                            "{path}: until(.., {v}, ..) waits less than {GUARD_MS} ms"
                        ));
                    }
                    break;
                }
            }
            if b[k] == b';' {
                break;
            }
            k += 1;
        }
    }
    out
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

fn load_all() -> Vec<Src> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut srcs = Vec::new();
    for entry in fs::read_dir(root.join("tests")).unwrap().flatten() {
        let p = entry.path();
        if p.is_file() && p.extension().is_some_and(|e| e == "rs") {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            if stem == "clock_scan" || stem == "cpu_scan" {
                continue;
            }
            let t = fs::read_to_string(&p).unwrap();
            srcs.push(Src::new(&format!("tests/{stem}.rs"), &t, Kind::TestFile));
        }
    }
    let mut common = Vec::new();
    rs_files(&root.join("tests/common"), &mut common);
    rs_files(&root.join("tests/support"), &mut common);
    for p in common {
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
        let t = fs::read_to_string(&p).unwrap();
        srcs.push(Src::new(&rel, &t, Kind::Pool));
    }
    let mut files = Vec::new();
    rs_files(&root.join("src"), &mut files);
    for p in files {
        let t = fs::read_to_string(&p).unwrap();
        if !t.contains("#[test]") {
            continue;
        }
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
        srcs.push(Src::new(&rel, &t, Kind::SrcFile));
    }
    srcs.sort_by(|a, b| a.path.cmp(&b.path));
    srcs
}

#[test]
fn no_default_suite_test_is_decided_by_a_clock_but_a_hang_guard_of_twenty_seconds() {
    let srcs = load_all();
    assert!(
        srcs.iter().any(|s| s.stem() == "timing"),
        "the scan read no test sources"
    );
    let problems = clock_problems(&srcs);
    assert!(
        problems.is_empty(),
        "a clock decides a default-suite test:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_page_scripts_wait_at_least_twenty_seconds_outside_the_timing_tests() {
    let srcs = load_all();
    let mut seen = 0;
    let mut problems = Vec::new();
    for s in &srcs {
        if s.kind == Kind::TestFile && s.stem().starts_with("page_") {
            seen += s.text.matches("until(").count();
            problems.extend(until_problems(&s.path, &s.text));
        }
    }
    assert!(seen > 20, "the scan read no page scripts");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn planted(body: &str) -> Vec<Src> {
    vec![Src::new("tests/planted.rs", body, Kind::TestFile)]
}

#[test]
fn a_planted_wall_time_limit_in_a_default_test_fails_the_scan() {
    let p = clock_problems(&planted(
        "use std::time::{Duration, Instant};\n#[test]\nfn it_is_quick() {\n    let t = Instant::now();\n    work();\n    assert!(t.elapsed() < Duration::from_millis(500), \"slow\");\n}\n",
    ));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("it_is_quick"), "{p:?}");
}

#[test]
fn a_planted_value_taken_from_a_clock_and_asserted_fails_the_scan() {
    let p = clock_problems(&planted(
        "#[test]\nfn it_is_quick() {\n    let t = std::time::Instant::now();\n    work();\n    let took = t.elapsed();\n    assert!(took.as_secs() < 5);\n}\n",
    ));
    assert_eq!(p.len(), 1, "{p:?}");
}

#[test]
fn a_planted_hang_guard_of_twenty_seconds_and_a_printed_clock_pass() {
    let p = clock_problems(&planted(
        "use std::time::{Duration, Instant};\n#[test]\nfn it_ends() {\n    let t = Instant::now();\n    work();\n    println!(\"{:?}\", t.elapsed());\n    assert!(t.elapsed() < Duration::from_secs(20), \"hung\");\n}\n",
    ));
    assert!(p.is_empty(), "{p:?}");
}

#[test]
fn a_planted_hang_guard_under_twenty_seconds_fails_and_a_timing_test_is_left_alone() {
    let p = clock_problems(&planted(
        "use std::time::{Duration, Instant};\n#[test]\nfn it_ends() {\n    let end = Instant::now() + Duration::from_secs(10);\n    while Instant::now() < end {}\n}\n#[test]\nfn timing_it_is_quick() {\n    let t = Instant::now();\n    assert!(t.elapsed() < Duration::from_millis(5));\n}\n",
    ));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("it_ends"), "{p:?}");
}

#[test]
fn a_planted_clock_branch_only_a_timing_call_switches_on_is_left_alone_and_a_default_call_is_not() {
    let helper = "fn check(took: std::time::Duration, timed: bool) {\n    if timed {\n        assert!(took < std::time::Duration::from_millis(250));\n    }\n}\n";
    let ok = format!(
        "{helper}#[test]\nfn it_runs() {{\n    check(std::time::Duration::ZERO, false);\n}}\n"
    );
    // The clock reading only enters through `took`, which is a parameter: the gate is what decides.
    let src = ok
        .replace("took: std::time::Duration", "took: std::time::Instant")
        .replace(
            "took < std::time::Duration::from_millis(250)",
            "took.elapsed() < std::time::Duration::from_millis(250)",
        );
    assert!(clock_problems(&planted(&src)).is_empty());
    let on = src.replace("Duration::ZERO, false", "Duration::ZERO, true");
    assert_eq!(clock_problems(&planted(&on)).len(), 1);
}

#[test]
fn a_planted_bound_given_to_a_timed_wait_fails_unless_it_is_a_hang_guard_of_twenty_seconds() {
    let short = clock_problems(&planted(
        "use std::time::Duration;\n#[test]\nfn it_answers() {\n    let (tx, rx) = std::sync::mpsc::channel::<u8>();\n    go(tx);\n    assert!(rx.recv_timeout(Duration::from_millis(500)).is_ok());\n}\n",
    ));
    assert_eq!(short.len(), 1, "{short:?}");
    let via_let = clock_problems(&planted(
        "use std::time::Duration;\n#[test]\nfn it_answers() {\n    let got = rx.recv_timeout(Duration::from_secs(2));\n    assert!(got.is_ok());\n}\n",
    ));
    assert_eq!(via_let.len(), 1, "{via_let:?}");
    let guard = clock_problems(&planted(
        "use std::time::Duration;\n#[test]\nfn it_answers() {\n    assert!(rx.recv_timeout(Duration::from_secs(20)).is_ok());\n}\n",
    ));
    assert!(guard.is_empty(), "{guard:?}");
}

#[test]
fn a_planted_page_script_wait_under_twenty_seconds_fails() {
    let bad = "fn the_page() {\n    run(\"await until(() => ok(), 2000, 'it is ok');\");\n}\n";
    let good = "fn the_page() {\n    run(\"await until(() => ok(), 20000, 'it is ok');\");\n}\nfn timing_the_page() {\n    run(\"await until(() => ok(), 2000, 'it is ok');\");\n}\n";
    assert_eq!(until_problems("planted", bad).len(), 1);
    assert!(until_problems("planted", good).is_empty());
}

/// Two readings through an alias of `Instant`, their difference asserted under `ms` milliseconds.
fn aliased(uses: &str, ms: &str) -> Vec<String> {
    clock_problems(&planted(&format!(
        "{uses}\n#[test]\nfn it_is_quick() {{\n    let a = Clock::now();\n    work();\n    assert!(Clock::now() - a < {ms});\n}}\n"
    )))
}

#[test]
fn a_planted_alias_of_instant_through_a_plain_use_or_a_use_group_is_a_clock() {
    for uses in [
        "use std::time::Duration;\nuse std::time::Instant as Clock;",
        "use std::time::{Duration, Instant as Clock};",
        "use std::time::Duration;\ntype Clock = std::time::Instant;",
        "use std::time::Duration;\nuse std::time::SystemTime as Wall;\nuse std::time::Instant as Mid;\ntype Clock = Mid;",
    ] {
        let p = aliased(uses, "Duration::from_millis(5)");
        assert_eq!(p.len(), 1, "{uses}: {p:?}");
        assert!(p[0].contains("it_is_quick"), "{p:?}");
        let ok = aliased(uses, "Duration::from_secs(20)");
        assert!(ok.is_empty(), "{uses}: {ok:?}");
    }
}

#[test]
fn a_planted_alias_made_in_another_file_or_inside_a_function_is_followed() {
    let p = clock_problems(&[
        Src::new(
            "tests/common/mod.rs",
            "pub type Clock = std::time::Instant;\n",
            Kind::Pool,
        ),
        Src::new(
            "tests/planted.rs",
            "#[test]\nfn it_is_quick() {\n    use std::time::Duration;\n    let a = Clock::now();\n    assert!(a.elapsed().as_millis() < 5);\n}\n",
            Kind::TestFile,
        ),
    ]);
    assert_eq!(p.len(), 1, "{p:?}");
    let inner = clock_problems(&planted(
        "#[test]\nfn it_is_quick() {\n    use std::time::Instant as Clock;\n    let a = Clock::now();\n    assert!(a.elapsed().as_millis() < 5);\n}\n",
    ));
    assert_eq!(inner.len(), 1, "{inner:?}");
}

#[test]
fn a_planted_match_on_a_clock_fails_and_a_hang_guard_passes() {
    let case = |d: &str| {
        clock_problems(&planted(&format!(
            "use std::time::{{Duration, Instant}};\n#[test]\nfn it_is_quick() {{\n    let t = Instant::now();\n    work();\n    match t.elapsed() < Duration::{d} {{\n        true => {{}}\n        false => panic!(\"slow\"),\n    }}\n}}\n"
        )))
    };
    let p = case("from_millis(5)");
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("it_is_quick"), "{p:?}");
    assert!(case("from_secs(20)").is_empty());
}

#[test]
fn a_planted_then_on_a_clock_fails_and_a_hang_guard_passes() {
    for call in [
        "(t.elapsed() > Duration::from_millis(5)).then(|| panic!(\"slow\"))",
        "(t.elapsed() > Duration::from_millis(5)).then_some(()).expect(\"fast\")",
    ] {
        let src = |c: &str| {
            format!(
                "use std::time::{{Duration, Instant}};\n#[test]\nfn it_is_quick() {{\n    let t = Instant::now();\n    work();\n    {c};\n}}\n"
            )
        };
        let p = clock_problems(&planted(&src(call)));
        assert_eq!(p.len(), 1, "{call}: {p:?}");
        assert!(p[0].contains("it_is_quick"), "{p:?}");
        let ok = clock_problems(&planted(&src(
            &call.replace("from_millis(5)", "from_secs(20)")
        )));
        assert!(ok.is_empty(), "{call}: {ok:?}");
    }
}

#[test]
fn a_planted_bool_helper_that_reads_a_clock_fails_when_a_test_asserts_it() {
    let case = |d: &str, ret: bool| {
        let tail = if ret {
            format!("    return t.elapsed() < Duration::{d};\n")
        } else {
            format!("    t.elapsed() < Duration::{d}\n")
        };
        clock_problems(&planted(&format!(
            "use std::time::{{Duration, Instant}};\nfn quick() -> bool {{\n    let t = Instant::now();\n    work();\n{tail}}}\n#[test]\nfn it_is_quick() {{\n    assert!(quick());\n}}\n"
        )))
    };
    for ret in [false, true] {
        let p = case("from_millis(5)", ret);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("fn quick"), "{p:?}");
        assert!(case("from_secs(20)", ret).is_empty());
    }
    // A function that gives no `bool` and a printed clock decide nothing.
    let p = clock_problems(&planted(
        "use std::time::Instant;\nfn took() -> u64 {\n    let t = Instant::now();\n    t.elapsed().as_millis() as u64\n}\n#[test]\nfn it_runs() {\n    let n = took();\n    println!(\"{n}\");\n}\n",
    ));
    assert!(p.is_empty(), "{p:?}");
}

/// The review's probe p1, kept whole as text (stored in the intent's evidence, K-22-review-1): two default
/// tests decided by a wall clock under 20 s, one through an alias of `Instant`, one through a `match`. As a
/// file of `tests/` the real scan would name them, so the scan reads the text as a planted case instead.
const PROBE_P1: &str = r####"//! Probe of the clock scan (K-22 review): two default-suite tests whose pass is decided by a wall clock
//! under 20 s, written so that no clock word stands in the condition the scan reads.

use std::time::{Duration, Instant as Clock};

/// The clock read through an alias of `Instant`: the condition holds no clock word.
#[test]
fn probe_an_aliased_clock_decides_a_default_test() {
    let t = Clock::now();
    let x: u64 = (0..1000u64).sum();
    assert!(x > 0);
    assert!(Clock::now() - t < Duration::from_millis(500), "slow");
}

/// The clock read in a `match`, which the scan does not take for a condition.
#[test]
fn probe_a_match_on_elapsed_decides_a_default_test() {
    let t = std::time::Instant::now();
    match t.elapsed() < Duration::from_millis(500) {
        true => {}
        false => panic!("slow"),
    }
}
"####;

#[test]
fn the_stored_probe_p1_is_named_by_the_scan_for_both_of_its_tests() {
    let p = clock_problems(&[Src::new(
        "tests/probe_clock_scan.rs",
        PROBE_P1,
        Kind::TestFile,
    )]);
    assert_eq!(p.len(), 2, "{p:?}");
    for f in [
        "probe_an_aliased_clock_decides_a_default_test",
        "probe_a_match_on_elapsed_decides_a_default_test",
    ] {
        assert!(p.iter().any(|l| l.contains(f)), "{f}: {p:?}");
    }
    assert!(
        p.iter().all(|l| l.contains("tests/probe_clock_scan.rs")),
        "{p:?}"
    );
}
