//! R-120 acceptances 4 and 5, C-60: every budget timing reads processor time and raises no limit.
//!
//! The scan judges the measured argument of each `budget(what, measured, limit)` call. It follows the
//! value back through the `let` bindings, the assignments and pushes before the call, the parameters of the
//! helper it sits in (by the calls of that helper) and the local functions it calls, and accepts it only when
//! it comes from a reader of `tests/support/cpu_time.rs` (`child_cpu`, `output_cpu`, `measure`, `thread_cpu`),
//! or, in `page_glance_timing.rs` alone, from the field `thread_cpu_ms` of the browser tool's JSON, or, in
//! `account_home.rs` alone, from the field `lookup_ns`, the processor time the engine reads around its own
//! account lookup (`src/session/home.rs`, test seam build). A value
//! fed by `Instant`, `elapsed`, `SystemTime`, `performance.now()` or any other source fails it. A wall-clock
//! value that is only printed, never reaching a `budget` argument, passes.
//!
//! The limits are compared with a table of the limits at 9d9d763 written below: a limit that is raised, a
//! budget call the table does not hold and a table row with no call fail. The wall-time limits of the named
//! wait tests are held by the text of the limit in their file.

#[path = "support/rs_lex.rs"]
mod rs_lex;

use rs_lex::*;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const READERS: [&str; 4] = ["child_cpu", "output_cpu", "measure", "thread_cpu"];
/// The readers that give a pair: the child's output or the closure's own result first, the processor time
/// second. Only the second place is a reading.
const PAIR_READERS: [&str; 3] = ["child_cpu", "output_cpu", "measure"];
const WALL: [&str; 3] = ["Instant", "elapsed", "SystemTime"];

/// Which part of a value a trace follows: the value itself, or one place of the pair it is.
#[derive(Clone, Copy, PartialEq)]
enum Sel {
    Any,
    Pos(usize),
}

impl Sel {
    fn code(self) -> usize {
        match self {
            Sel::Any => 0,
            Sel::Pos(k) => k + 1,
        }
    }
}

type Seen = HashSet<(usize, usize, usize, usize)>;

/// `.0` or `.1` right after `at` (a projection of a pair).
fn proj_after(m: &str, at: usize) -> Option<usize> {
    let b = m.as_bytes();
    if b.get(at) == Some(&b'.')
        && matches!(b.get(at + 1), Some(b'0') | Some(b'1'))
        && !b.get(at + 2).is_some_and(|c| is_ident(*c))
    {
        return Some((b[at + 1] - b'0') as usize);
    }
    None
}

/// The two parts of a two-part tuple pattern, with its type annotation, if any, dropped.
fn parts_of(pat: &str) -> Option<[&str; 2]> {
    let b = pat.as_bytes();
    let mut cut = pat.len();
    for k in 0..b.len() {
        if b[k] == b':' && b.get(k + 1) != Some(&b':') && (k == 0 || b[k - 1] != b':') {
            cut = k;
            break;
        }
    }
    let t = pat[..cut].trim();
    let inner = t.strip_prefix('(')?.strip_suffix(')')?;
    let parts: Vec<&str> = split_top(inner, 0, inner.len())
        .into_iter()
        .map(|(a, z)| inner[a..z].trim())
        .filter(|p| !p.is_empty())
        .collect();
    (parts.len() == 2).then(|| [parts[0], parts[1]])
}

/// The place (0 or 1) of `name` in a two-part tuple pattern.
fn place_in(pat: &str, name: &str) -> Option<usize> {
    parts_of(pat)?
        .iter()
        .position(|p| !find_word(p, name).is_empty())
}

/// When the pair reader at `off` of `ex` is the right-hand side of a `let` inside `ex` (a block, as a
/// closure's body is): the pattern of that `let`, and where the rest of the block starts.
fn inner_let(ex: &str, off: usize) -> Option<(&str, usize)> {
    let mut before = ex[..off].trim_end();
    while let Some(r) = before.strip_suffix("::") {
        let r = r.trim_end();
        let n = r.bytes().rev().take_while(|b| is_ident(*b)).count();
        before = r[..r.len() - n].trim_end();
    }
    let head = before.strip_suffix('=')?;
    if head.ends_with(['=', '!', '<', '>']) {
        return None;
    }
    let l = *find_word(head, "let").last()?;
    Some((
        head[l + 3..].trim(),
        (clause_end(ex, off) + 1).min(ex.len()),
    ))
}

/// Judge a pair reader that sits in a `let` inside the expression (a block, as a closure's body is). The
/// block is followed by position: what it returns (its tail and each `return`) must come from the second
/// place, and the first place, or the whole pair with no `.1`, is refused where the block returns it. A name
/// let-bound afterwards from a place counts as that place.
fn judge_inner(pat: &str, rest: &str, name: &str, s: &Src, shown: &str, v: &mut Verdict) {
    let words = |t: &str| -> Vec<String> {
        idents(t)
            .into_iter()
            .map(|(_, w)| w.to_string())
            .filter(|w| !["mut", "ref", "_"].contains(&w.as_str()))
            .collect()
    };
    let (mut first, mut second, whole) = match parts_of(pat) {
        Some([a, b]) => (words(a), words(b), None),
        None => (Vec::new(), Vec::new(), words(pat).into_iter().next()),
    };
    // Whole pair used with no `.1`, or a name of the first place.
    let uses_first = |t: &str, first: &[String]| {
        first.iter().any(|n| !find_word(t, n).is_empty())
            || whole.as_ref().is_some_and(|r| {
                find_word(t, r)
                    .iter()
                    .any(|p| proj_after(t, p + r.len()) != Some(1))
            })
    };
    let uses_second = |t: &str, second: &[String]| {
        second.iter().any(|n| !find_word(t, n).is_empty())
            || whole.as_ref().is_some_and(|r| {
                find_word(t, r)
                    .iter()
                    .any(|p| proj_after(t, p + r.len()) == Some(1))
            })
    };
    // Names bound afterwards from a place carry that place.
    for p in find_word(rest, "let") {
        let end = clause_end(rest, p);
        let Some(eqo) = rest[p..end].find('=') else {
            continue;
        };
        let eq = p + eqo;
        let lhs = words(&rest[p + 3..eq]);
        let rhs = &rest[eq + 1..end];
        if uses_first(rhs, &first) {
            first.extend(lhs);
        } else if uses_second(rhs, &second) {
            second.extend(lhs);
        }
    }
    // A name pushed to or assigned from a place carries that place.
    for (off, w) in idents(rest) {
        let after = rest[off + w.len()..].trim_start();
        let arg = if let Some(r) = after.strip_prefix(".push(") {
            let open = rest.len() - r.len() - 1;
            close_of(rest, open).map(|c| &rest[open + 1..c])
        } else if after.starts_with('=') && !after.starts_with("==") {
            let st = rest.len() - after.len() + 1;
            Some(&rest[st..clause_end(rest, st)])
        } else {
            None
        };
        let Some(arg) = arg else { continue };
        let before = rest[..off].trim_end();
        if before.ends_with('.') || before.ends_with("let") || before.ends_with("mut") {
            continue;
        }
        if uses_first(arg, &first) {
            first.push(w.to_string());
        } else if uses_second(arg, &second) {
            second.push(w.to_string());
        }
    }
    // What the block returns: its tail and each `return`.
    let body = rest.trim_end();
    let body = body.strip_suffix('}').unwrap_or(body);
    let framed = format!("{{{body}");
    let mut rets: Vec<String> = tail_of(&framed, (0, framed.len()))
        .into_iter()
        .map(|(a, z)| framed[a..z].to_string())
        .collect();
    for (a, z) in returns_of(body, 0, body.len()) {
        rets.push(body[a..z].to_string());
    }
    // All-of: every tail and every `return` must come from the second place. One that uses the first
    // place, or a name no place is known for (bound by a match arm, a loop or a closure parameter), is
    // refused, so it cannot ride on another return that is the second place.
    let refused = rets
        .iter()
        .any(|r| uses_first(r, &first) || !uses_second(r, &second));
    let accepted = !rets.is_empty();
    if refused {
        v.bad.push(format!(
            "{}: the budget value is the closure's result of `{name}` (or the child's output), not its processor time: {shown}",
            s.path
        ));
    } else if accepted {
        v.ok = true;
    }
}

/// The expressions a block ends with: what follows its last `;` or closed block at its own level. When that
/// is itself a block, an if/else or a match, the tail of each of its arms is followed in turn.
fn tail_of(m: &str, body: (usize, usize)) -> Vec<(usize, usize)> {
    tails_in(m, body.0 + 1, body.1)
}

/// The tails of the contents of a block, between `a` and `z` (the braces excluded).
#[allow(clippy::needless_range_loop)]
fn tails_in(m: &str, a: usize, z: usize) -> Vec<(usize, usize)> {
    let b = m.as_bytes();
    let mut d = 0i32;
    let mut start = a;
    for k in a..z.min(b.len()) {
        match b[k] {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' => d -= 1,
            b'}' => {
                d -= 1;
                if d == 0 {
                    let next = skip_ws(m, k + 1).min(z);
                    // A block that ends the contents is the tail itself, so it is not cut off.
                    let continues = next >= z
                        || b[next] == b'.'
                        || b[next] == b'?'
                        || (m[next..z].starts_with("else")
                            && !b.get(next + 4).is_some_and(|c| is_ident(*c)));
                    if !continues {
                        start = k + 1;
                    }
                }
            }
            b';' if d == 0 => start = k + 1,
            _ => {}
        }
    }
    expr_tails(m, start, z)
}

/// The tails of one expression: itself, unless it is a block, an if/else chain or a match, which give the
/// tails of their arms.
fn expr_tails(m: &str, a: usize, z: usize) -> Vec<(usize, usize)> {
    let t = m[a..z].trim();
    if t.is_empty() {
        return Vec::new();
    }
    let ts = a + (m[a..z].len() - m[a..z].trim_start().len());
    let te = ts + t.len();
    let b = m.as_bytes();
    if b[ts] == b'{' {
        if close_of(m, ts) == Some(te - 1) {
            return tails_in(m, ts + 1, te - 1);
        }
        return vec![(ts, te)];
    }
    let word = |w: &str| t.starts_with(w) && !b.get(ts + w.len()).is_some_and(|c| is_ident(*c));
    let is_if = word("if");
    let is_match = word("match");
    if (is_if || is_match || word("unsafe")) && b[te - 1] == b'}' {
        // The blocks of the item at its own level.
        let mut blocks = Vec::new();
        let mut k = ts;
        while k < te {
            match b[k] {
                b'(' | b'[' => k = close_of(m, k).unwrap_or(te) + 1,
                b'{' => {
                    let c = close_of(m, k).unwrap_or(te - 1);
                    blocks.push((k, c));
                    k = c + 1;
                }
                _ => k += 1,
            }
        }
        if blocks.last().map(|x| x.1) == Some(te - 1) {
            let mut out = Vec::new();
            if is_match {
                let (o, c) = blocks[blocks.len() - 1];
                out.extend(arm_tails(m, o + 1, c));
            } else {
                for (o, c) in blocks {
                    out.extend(tails_in(m, o + 1, c));
                }
            }
            return out;
        }
    }
    vec![(ts, te)]
}

/// The tails of the arms of a match, between its braces.
#[allow(clippy::needless_range_loop)]
fn arm_tails(m: &str, a: usize, z: usize) -> Vec<(usize, usize)> {
    let b = m.as_bytes();
    let mut out = Vec::new();
    let mut k = a;
    while k < z {
        // The arrow of this arm, outside every bracket.
        let mut d = 0i32;
        let mut arrow = None;
        while k < z {
            match b[k] {
                b'(' | b'[' | b'{' => d += 1,
                b')' | b']' | b'}' => d -= 1,
                b'=' if d == 0 && b.get(k + 1) == Some(&b'>') => {
                    arrow = Some(k + 2);
                    break;
                }
                _ => {}
            }
            k += 1;
        }
        let Some(from) = arrow else { break };
        // The arm's expression ends at a comma, or at a closed block that nothing continues.
        let mut d = 0i32;
        let mut end = z;
        for j in from..z {
            match b[j] {
                b'(' | b'[' | b'{' => d += 1,
                b')' | b']' => d -= 1,
                b'}' => {
                    d -= 1;
                    if d == 0 {
                        let next = skip_ws(m, j + 1).min(z);
                        let else_next = m[next..z].starts_with("else")
                            && !b.get(next + 4).is_some_and(|c| is_ident(*c));
                        if next >= z || !(matches!(b[next], b'.' | b'?') || else_next) {
                            end = j + 1;
                            break;
                        }
                    }
                }
                b',' if d == 0 => {
                    end = j;
                    break;
                }
                _ => {}
            }
        }
        out.extend(expr_tails(m, from, end));
        k = end;
        while k < z && (b[k] == b',' || b[k].is_ascii_whitespace()) {
            k += 1;
        }
    }
    out
}

/// The clauses of the `return`s between `a` and `z` that belong to this block: a `return` inside a nested
/// closure returns from that closure and is left out.
fn returns_of(m: &str, a: usize, z: usize) -> Vec<(usize, usize)> {
    let nested = closure_ranges(m, a, z);
    find_word(&m[a..z], "return")
        .into_iter()
        .map(|p| a + p)
        .filter(|p| !nested.iter().any(|(s, e)| p >= s && p < e))
        .map(|p| (p + 6, clause_end(m, p + 6).min(z)))
        .collect()
}

/// The bodies of the closures written between `a` and `z`.
#[allow(clippy::needless_range_loop)]
fn closure_ranges(m: &str, a: usize, z: usize) -> Vec<(usize, usize)> {
    let b = m.as_bytes();
    let mut out = Vec::new();
    let mut k = a;
    while k < z {
        if b[k] != b'|' {
            k += 1;
            continue;
        }
        let before = m[a..k].trim_end();
        let opens = before.is_empty()
            || before.ends_with(['(', ',', '=', '{', ';', '[', ':'])
            || before.ends_with("move")
            || before.ends_with("return");
        if !opens {
            k += if b.get(k + 1) == Some(&b'|') { 2 } else { 1 };
            continue;
        }
        let mut from = if b.get(k + 1) == Some(&b'|') {
            k + 2
        } else {
            match m[k + 1..z].find('|') {
                Some(j) => k + 1 + j + 1,
                None => break,
            }
        };
        from = skip_ws(m, from).min(z);
        if m[from..z].starts_with("->") {
            from = m[from..z].find('{').map_or(z, |j| from + j);
        }
        let end = if from < z && b[from] == b'{' {
            close_of(m, from).map_or(z, |c| c + 1)
        } else {
            let mut d = 0i32;
            let mut e = z;
            for j in from..z {
                match b[j] {
                    b'(' | b'[' | b'{' => d += 1,
                    b')' | b']' | b'}' => {
                        d -= 1;
                        if d < 0 {
                            e = j;
                            break;
                        }
                    }
                    b',' | b';' if d == 0 => {
                        e = j;
                        break;
                    }
                    _ => {}
                }
            }
            e
        };
        out.push((from, end));
        k = from.max(k + 1);
    }
    out
}

pub(crate) struct Src {
    path: String,
    stem: String,
    text: String,
    m: String,
    fns: Vec<FnDef>,
    pool: bool,
}

impl Src {
    pub(crate) fn new(path: &str, text: &str, pool: bool) -> Src {
        let m = mask(text);
        let fns = fns(&m);
        let stem = Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Src {
            path: path.to_string(),
            stem,
            text: text.to_string(),
            m,
            fns,
            pool,
        }
    }
}

struct Call {
    file: usize,
    pos: usize,
    args: Vec<(usize, usize)>,
}

fn budget_calls(srcs: &[Src]) -> Vec<Call> {
    let mut out = Vec::new();
    for (si, s) in srcs.iter().enumerate() {
        if s.pool {
            continue;
        }
        for p in find_word(&s.m, "budget") {
            let at = p + 6;
            if s.m.as_bytes().get(at) != Some(&b'(') || s.m[..p].trim_end().ends_with("fn") {
                continue;
            }
            if s.m[..p].ends_with('.') {
                continue;
            }
            let args = call_args(&s.m, at);
            if args.len() == 3 {
                out.push(Call {
                    file: si,
                    pos: p,
                    args,
                });
            }
        }
    }
    out
}

fn has_reader(m: &str) -> bool {
    READERS.iter().any(|r| {
        find_word(m, r)
            .iter()
            .any(|p| m.as_bytes().get(p + r.len()) == Some(&b'('))
    })
}

fn reader_like(srcs: &[Src], si: usize, name: &str, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    for (i, s) in srcs.iter().enumerate() {
        if i != si && !s.pool {
            continue;
        }
        for f in s.fns.iter().filter(|f| f.name == name) {
            let body = &s.m[f.body.0..=f.body.1];
            if has_reader(body) {
                return true;
            }
            for (off, w) in idents(body) {
                if body.as_bytes().get(off + w.len()) == Some(&b'(')
                    && w != name
                    && reader_like(srcs, i, w, depth - 1)
                {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Default)]
struct Verdict {
    ok: bool,
    bad: Vec<String>,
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

/// The text of an expression with the arguments of the reader calls and the contents of index brackets
/// blanked: what is left is what the value is made of besides the readings.
fn residue(srcs: &[Src], si: usize, a: usize, z: usize) -> String {
    let s = &srcs[si];
    let ex = &s.m[a..z];
    let mut b = ex.as_bytes().to_vec();
    for (off, name) in idents(ex) {
        let open = off + name.len();
        if b.get(open) == Some(&b'(')
            && !ex[..off].trim_end().ends_with('.')
            && (READERS.contains(&name)
                || reader_like(srcs, si, name, 3)
                || closure_bound(s, a + off, name))
        {
            if let Some(c) = close_of(ex, open) {
                for x in &mut b[open + 1..c] {
                    *x = b' ';
                }
            }
        }
    }
    let mut t = String::from_utf8_lossy(&b).to_string();
    let mut i = 0;
    while i < t.len() {
        let tb = t.as_bytes();
        if tb[i] == b'[' && i > 0 && (is_ident(tb[i - 1]) || tb[i - 1] == b')' || tb[i - 1] == b']')
        {
            if let Some(c) = close_of(&t, i) {
                let blank = " ".repeat(c - i - 1);
                t.replace_range(i + 1..c, &blank);
            }
        }
        i += 1;
    }
    t
}

const OK_METHODS: [&str; 10] = [
    "saturating_sub",
    "as_secs_f64",
    "as_millis",
    "as_micros",
    "as_nanos",
    "as_f64",
    "unwrap",
    "expect",
    "clone",
    "len",
];
const OK_CALLS: [&str; 8] = [
    "ms",
    "stats",
    "new",
    "from",
    "child_cpu",
    "output_cpu",
    "measure",
    "thread_cpu",
];
const BANNED: [&str; 3] = [".min(", ".clamp(", ".checked_sub("];

/// The `let` clauses of a function that bind `name`: the span of each right-hand side.
fn bindings_of(s: &Src, at: usize, name: &str) -> Vec<(usize, usize)> {
    let Some(f) = enclosing(&s.fns, at) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in find_word(&s.m[f.body.0..f.body.1], "let") {
        let p = f.body.0 + p;
        let end = clause_end(&s.m, p);
        if let Some(e) = s.m[p..end].find('=') {
            if !find_word(&s.m[p + 3..p + e], name).is_empty() {
                out.push((p + e + 1, end));
            }
        }
    }
    out
}

/// Whether `name`, used at `at`, is a closure that holds a reader, bound by a `let` of the enclosing function.
fn closure_bound(s: &Src, at: usize, name: &str) -> bool {
    bindings_of(s, at, name).iter().any(|(a, z)| {
        let rhs = s.m[*a..*z].trim_start();
        (rhs.starts_with('|') || rhs.starts_with("move |")) && has_reader(&s.m[*a..*z])
    })
}

/// What a value is made of besides the readings that a budget must not take: a call that is no reader and
/// no plain conversion, and arithmetic that lowers the reading (`min`, a subtraction of a constant).
fn refusals(srcs: &[Src], si: usize, a: usize, z: usize) -> Vec<String> {
    let s = &srcs[si];
    let t = residue(srcs, si, a, z);
    let mut out = Vec::new();
    let shown = squash(&s.text[a..z]);
    let squashed = squash(&t);
    for b in BANNED {
        if squashed.contains(b) {
            out.push(format!(
                "{}: `{shown}` lowers the reading with `{}`",
                s.path,
                &b[1..b.len() - 1]
            ));
        }
    }
    // The difference of two readings is a reading; a reading less anything else is not.
    for sub in [".saturating_sub(", ".sub("] {
        for (at, _) in squashed.match_indices(sub) {
            if !READERS
                .iter()
                .any(|r| squashed[..at].contains(&format!("{r}(")))
            {
                out.push(format!(
                    "{}: `{shown}` lowers the reading with `{}`",
                    s.path,
                    &sub[1..sub.len() - 1]
                ));
            }
        }
    }
    let tb = t.as_bytes();
    for i in 0..tb.len() {
        if tb[i] == b'-' && tb.get(i + 1) != Some(&b'>') && tb.get(i + 1) != Some(&b'=') {
            let prev = t[..i].trim_end().as_bytes().last().copied();
            if prev.is_some_and(|c| is_ident(c) || c == b')' || c == b']') {
                let rest = t[i + 1..].trim_start();
                if rest.as_bytes().first().is_some_and(|c| c.is_ascii_digit()) {
                    out.push(format!(
                        "{}: `{shown}` lowers the reading by a constant",
                        s.path
                    ));
                }
            }
        }
    }
    // Scaling that lowers the reading: a division by anything but a unit constant, a product with a fraction.
    for i in 0..tb.len() {
        if (tb[i] == b'/' || tb[i] == b'*') && tb.get(i + 1) != Some(&b'=') {
            let rest = t[i + 1..].trim_start();
            let tok: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
                .collect();
            let lit = tok
                .replace('_', "")
                .parse::<f64>()
                .ok()
                .filter(|_| tok.as_bytes().first().is_some_and(|c| c.is_ascii_digit()));
            let lowers = match (tb[i], lit) {
                (b'/', Some(v)) => v < 1000.0,
                (b'/', None) => !tok.is_empty(),
                (_, Some(v)) => v < 1.0,
                _ => false,
            };
            if lowers {
                out.push(format!("{}: `{shown}` scales the reading down", s.path));
            }
        }
    }
    // A closure is a helper of the test: the values it returns are traced where it is called.
    let is_closure = t.trim_start().starts_with('|') || t.trim_start().starts_with("move |");
    for (off, name) in idents(&t) {
        if is_closure || t.as_bytes().get(off + name.len()) != Some(&b'(') {
            continue;
        }
        if name.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
            || ["if", "while", "match", "for", "return", "in", "as", "move"].contains(&name)
        {
            continue;
        }
        let method = t[..off].trim_end().ends_with('.');
        let known = if method {
            OK_METHODS.contains(&name)
        } else {
            OK_CALLS.contains(&name)
                || reader_like(srcs, si, name, 3)
                || !bindings_of(s, a + off, name).is_empty()
        };
        if !known {
            out.push(format!(
                "{}: `{shown}` takes a value from `{name}(`, which is no reader of the helper",
                s.path
            ));
        }
    }
    out
}

/// Judge the readers an expression holds. A processor-time reader (`thread_cpu`) is a reading as it is. A
/// pair reader (`child_cpu`, `output_cpu`, `measure`) gives (the child's output or the closure's own result,
/// the processor time): only its second place is a reading, by a `.1`, or by the second place of the pair the
/// trace was asked for. Its first place, or the whole pair, is refused.
fn judge_readers(s: &Src, a: usize, z: usize, sel: Sel, v: &mut Verdict) {
    let m = &s.m;
    let ex = &m[a..z];
    let mut skip_to = 0;
    for (off, name) in idents(ex) {
        let open = off + name.len();
        if off < skip_to
            || ex.as_bytes().get(open) != Some(&b'(')
            || ex[..off].trim_end().ends_with('.')
            || !READERS.contains(&name)
        {
            continue;
        }
        let Some(c) = close_of(ex, open) else {
            continue;
        };
        skip_to = c;
        if !PAIR_READERS.contains(&name) {
            v.ok = true;
            continue;
        }
        if let Some((pat, end)) = inner_let(ex, off) {
            judge_inner(pat, &ex[end..], name, s, &squash(&s.text[a..z]), v);
            continue;
        }
        // The `?`, `.unwrap()` and `.expect(..)` that take the pair out of its `Result`.
        let mut j = c + 1;
        loop {
            let rest = ex[j..].trim_start();
            let at = ex.len() - rest.len();
            if rest.starts_with('?') {
                j = at + 1;
            } else if rest.starts_with(".unwrap()") {
                j = at + ".unwrap()".len();
            } else if rest.starts_with(".expect(") {
                match close_of(ex, at + ".expect".len()) {
                    Some(e) => j = e + 1,
                    None => break,
                }
            } else {
                break;
            }
        }
        let place = match proj_after(ex, j) {
            Some(k) => Some(k),
            None => match sel {
                Sel::Pos(k) => Some(k),
                Sel::Any => None,
            },
        };
        match place {
            Some(1) => v.ok = true,
            Some(_) => v.bad.push(format!(
                "{}: the budget value is the closure's result of `{name}` (or the child's output), not its processor time: {}",
                s.path,
                squash(&s.text[a..z])
            )),
            None => v.bad.push(format!(
                "{}: the budget value is the whole pair of `{name}`, not the processor time of its second place: {}",
                s.path,
                squash(&s.text[a..z])
            )),
        }
    }
}

/// What a local helper returns, its tail and each `return`, traced in its own body. When the caller takes a
/// place of the pair, the same place of a returned tuple is followed.
fn follow_returns(
    srcs: &[Src],
    si: usize,
    name: &str,
    sel: Sel,
    depth: usize,
    seen: &mut Seen,
    v: &mut Verdict,
) {
    for (i, s) in srcs.iter().enumerate() {
        if i != si && !s.pool {
            continue;
        }
        for f in s.fns.iter().filter(|f| f.name == name) {
            let mut rets: Vec<(usize, usize)> = tail_of(&s.m, f.body);
            rets.extend(returns_of(&s.m, f.body.0, f.body.1));
            for (a, z) in rets {
                let t = s.m[a..z].trim();
                let lead = a + (s.m[a..z].len() - s.m[a..z].trim_start().len());
                if let (Sel::Pos(k), true) = (sel, t.starts_with('(')) {
                    if let Some(c) = close_of(&s.m, lead) {
                        if c + 1 == lead + t.len() {
                            let parts = split_top(&s.m, lead + 1, c);
                            if parts.len() == 2 {
                                let (pa, pz) = parts[k.min(1)];
                                trace(srcs, i, pa, pz, Sel::Any, depth, seen, v);
                                continue;
                            }
                        }
                    }
                }
                trace(srcs, i, a, z, sel, depth, seen, v);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn trace(
    srcs: &[Src],
    si: usize,
    a: usize,
    z: usize,
    sel: Sel,
    depth: usize,
    seen: &mut Seen,
    v: &mut Verdict,
) {
    if depth == 0 || !seen.insert((si, a, z, sel.code())) {
        return;
    }
    let s = &srcs[si];
    let ex = &s.m[a..z];
    let orig = &s.text[a..z];
    for w in WALL {
        if !find_word(ex, w).is_empty() {
            v.bad.push(format!(
                "{}: a budget value is fed by `{w}`: {}",
                s.path,
                squash(orig)
            ));
        }
    }
    if orig.contains("performance.now") {
        v.bad.push(format!(
            "{}: a budget value is fed by performance.now(): {}",
            s.path,
            squash(orig)
        ));
    }
    v.bad.extend(refusals(srcs, si, a, z));
    if has_reader(ex) {
        judge_readers(s, a, z, sel, v);
        return;
    }
    if s.stem == "page_glance_timing" && orig.contains("\"thread_cpu_ms\"") {
        v.ok = true;
        return;
    }
    // The engine's own reading of the processor time of its account lookup (`src/session/home.rs`).
    if s.stem == "account_home" && !find_word(ex, "lookup_ns").is_empty() {
        v.ok = true;
        return;
    }
    let rest = residue(srcs, si, a, z);
    for (off, name) in idents(&rest) {
        let abs = a + off;
        let before = s.m[..abs].trim_end();
        if before.ends_with('.') || before.ends_with("::") {
            continue;
        }
        if name.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
            || [
                "mut", "as", "f64", "u64", "if", "else", "let", "ref", "self",
            ]
            .contains(&name)
        {
            continue;
        }
        // The use of a name may project its pair (`r.1`); else what is asked of the whole value stays.
        let use_sel = match proj_after(&s.m, abs + name.len()) {
            Some(k) => Sel::Pos(k),
            None => sel,
        };
        if s.m.as_bytes().get(abs + name.len()) == Some(&b'(') && reader_like(srcs, si, name, 3) {
            // A local helper is not accepted by its name: follow what it returns.
            let open = abs + name.len();
            let after = close_of(&s.m, open).map(|c| c + 1).unwrap_or(open);
            let hsel = proj_after(&s.m, after).map(Sel::Pos).unwrap_or(sel);
            follow_returns(srcs, si, name, hsel, depth - 1, seen, v);
            continue;
        }
        let Some(f) = enclosing(&s.fns, abs) else {
            continue;
        };
        let body = (f.body.0, f.body.1);
        let mut bound = false;
        for p in find_word(&s.m[body.0..body.1], "let") {
            let p = body.0 + p;
            if p >= a {
                continue;
            }
            let end = clause_end(&s.m, p);
            let Some(eqo) = s.m[p..end].find('=') else {
                continue;
            };
            let eq = p + eqo;
            if !find_word(&s.m[p + 3..eq], name).is_empty() {
                bound = true;
                let bsel = place_in(&s.m[p + 3..eq], name)
                    .map(Sel::Pos)
                    .unwrap_or(use_sel);
                trace(srcs, si, eq + 1, end, bsel, depth - 1, seen, v);
            }
        }
        for q in find_word(&s.m[body.0..body.1], name) {
            let q = body.0 + q;
            if q >= a {
                continue;
            }
            let rest = &s.m[q + name.len()..];
            let t = rest.trim_start();
            if let Some(r) = t.strip_prefix('=') {
                if !r.starts_with('=') {
                    let start = q + name.len() + (rest.len() - t.len()) + 1;
                    bound = true;
                    let e = clause_end(&s.m, start);
                    trace(srcs, si, start, e, use_sel, depth - 1, seen, v);
                }
            } else if t.starts_with(".push(") {
                let open = q + name.len() + (rest.len() - t.len()) + 5;
                if let Some(c) = close_of(&s.m, open) {
                    bound = true;
                    trace(srcs, si, open + 1, c, Sel::Any, depth - 1, seen, v);
                }
            }
        }
        if bound {
            continue;
        }
        // A parameter of the helper: follow the calls of the helper in this file.
        let mut idx = None;
        for (k, (pa, pz)) in split_top(&s.m, f.params.0, f.params.1)
            .into_iter()
            .filter(|(pa, pz)| !s.m[*pa..*pz].contains("self"))
            .enumerate()
        {
            let pat = s.m[pa..pz].split(':').next().unwrap_or("");
            if !find_word(pat, name).is_empty() {
                idx = Some(k);
            }
        }
        if let Some(k) = idx {
            for p in find_word(&s.m, &f.name) {
                let at = p + f.name.len();
                if s.m.as_bytes().get(at) != Some(&b'(') || s.m[..p].trim_end().ends_with("fn") {
                    continue;
                }
                if let Some((aa, az)) = call_args(&s.m, at).get(k) {
                    trace(srcs, si, *aa, *az, use_sel, depth - 1, seen, v);
                }
            }
        }
    }
}

/// The calls of `budget` whose measured argument does not come from a processor-time reader.
pub(crate) fn reader_problems(srcs: &[Src]) -> Vec<String> {
    let mut out = Vec::new();
    for c in budget_calls(srcs) {
        let s = &srcs[c.file];
        let (a, z) = c.args[1];
        let mut v = Verdict::default();
        trace(
            srcs,
            c.file,
            a,
            z,
            Sel::Any,
            10,
            &mut HashSet::new(),
            &mut v,
        );
        let line = s.text[..c.pos].matches('\n').count() + 1;
        let arg = squash(&s.text[a..z]);
        if !v.bad.is_empty() {
            out.push(format!(
                "{}:{line}: `{arg}` reads a wall clock: {}",
                s.path,
                v.bad.join("; ")
            ));
        } else if !v.ok {
            out.push(format!(
                "{}:{line}: `{arg}` does not come from child_cpu, output_cpu, measure or thread_cpu",
                s.path
            ));
        }
    }
    out
}

/// The limits at 9d9d763 of the budget calls: file, the label argument with its white space removed, the
/// limit argument with its white space removed.
const LIMITS: [(&str, &str, &str); 48] = [
    ("cost.rs", r#""costreadingof50MB""#, "10_000.0"),
    (
        "account_home.rs",
        r#"&format!("{name}:lookupmedian")"#,
        "3.0",
    ),
    ("account_home.rs", r#"&format!("{name}:lookupp99")"#, "20.0"),
    ("controls.rs", r#""bfevidencerunwiththesandbox""#, "5000.0"),
    (
        "controls.rs",
        r#""bfevidencerunwithoutthesandbox""#,
        "5000.0",
    ),
    ("harness_panel.rs", r#""theframesrun""#, "30_000.0"),
    ("intent_summaries.rs", r#""rebuildof20summaries""#, "5000.0"),
    (
        "intent_summaries.rs",
        r#"&format!("{args:?}median")"#,
        "250.0",
    ),
    (
        "intent_summaries.rs",
        r#"&format!("{args:?}p99")"#,
        "1000.0",
    ),
    ("intent_summaries.rs", r#""appendmedian""#, "250.0"),
    ("intent_summaries.rs", r#""appendp99""#, "1000.0"),
    ("intent_summaries.rs", r#""buildingintentsmedian""#, "50.0"),
    ("intent_summaries.rs", r#""buildingintentsp99""#, "200.0"),
    (
        "page_glance_timing.rs",
        r#"&format!("thepage,load{i}")"#,
        "1000.0",
    ),
    ("reports_repeat.rs", r#""T-9report:median""#, "750.0"),
    ("reports_repeat.rs", r#""T-9report:p99""#, "2500.0"),
    (
        "session_context.rs",
        r#"&format!("thewalkandthescan,against{t0:?}foraversion")"#,
        "cpu_time::ms(t0)+1500.0",
    ),
    ("space_edit.rs", r#"&format!("{what}:median")"#, "150.0"),
    (
        "space_edit.rs",
        r#"&format!("{what}:99thpercentile")"#,
        "500.0",
    ),
    ("space_edit.rs", r#""readings:addedmedian""#, "5.0"),
    ("timing.rs", r#"&format!("{name}:median")"#, "250.0"),
    ("timing.rs", r#"&format!("{name}:p99")"#, "1000.0"),
    ("timing.rs", r#""recordput:median""#, "750.0"),
    ("timing.rs", r#""recordput:p99""#, "2500.0"),
    ("timing.rs", r#""human-turn:median""#, "750.0"),
    ("timing.rs", r#""human-turn:p99""#, "2500.0"),
    ("timing.rs", r#""gateopen""#, "2500.0"),
    ("timing.rs", r#"&format!("gate{gate}")"#, "1000.0"),
    ("timing.rs", r#""guardmedian(target30)""#, "100.0"),
    ("timing.rs", r#""guardp99(target100)""#, "400.0"),
    ("timing.rs", r#""guardmedianwith20intents""#, "100.0"),
    ("timing.rs", r#""guardp99with20intents""#, "400.0"),
    ("timing.rs", r#""guardmedianonalongcommand""#, "100.0"),
    ("timing.rs", r#""guardp99onalongcommand""#, "400.0"),
    (
        "timing.rs",
        r#"&format!("{agent:?}root={with_root}:alineof200KBofbracegroups")"#,
        "1000.0",
    ),
    (
        "timing.rs",
        r#"&format!("{agent:?}root={with_root}absent={absent}:alineof{}bytes",line.len())"#,
        "4500.0",
    ),
    ("timing.rs", r#""status""#, "1500.0"),
    ("timing.rs", r#""next""#, "1500.0"),
    (
        "timing.rs",
        r#"&format!("{name}:guardmedianwith20intents")"#,
        "100.0",
    ),
    (
        "timing.rs",
        r#"&format!("{name}:guardp99with20intents")"#,
        "400.0",
    ),
    ("timing.rs", r#""mapstale""#, "100.0"),
    ("timing.rs", r#""mapstaleafteranappend""#, "150.0"),
    ("timing.rs", r#""thisbuild""#, "limit"),
    (
        "waits_list.rs",
        r#"&format!("twentyintentsagainstoneintentat{base:.0}ms")"#,
        "base*1.5+100.0",
    ),
    // The two timings below were added after 9d9d763 and are taken into the table with the limits they came
    // with: a put of 30 files costs at most a fifth of the processor time of 30 single puts (T-15), and a
    // guard call of a bound agent costs at most 1.25 times the median of today's type, 30 ms of median and
    // 100 ms of 99th percentile (T-16).
    (
        "timing.rs",
        r#""aputof30files,fivetimesover,against30singleputs""#,
        "single",
    ),
    (
        "timing_kind_bind.rs",
        r#"&format!("{what}:theboundmedianagainst{RELATIVE}timesthemedianoftoday'stype")"#,
        "pm*RELATIVE",
    ),
    (
        "timing_kind_bind.rs",
        r#"&format!("{what}:theboundmedian")"#,
        "30.0",
    ),
    (
        "timing_kind_bind.rs",
        r#"&format!("{what}:thebound99thpercentile")"#,
        "100.0",
    ),
];

/// The wall-time limits of the named wait tests at 9d9d763: the file and the text of the limit, which must
/// stay in the file.
const WALL_LIMITS: [(&str, &str); 10] = [
    ("readers_writers.rs", "Duration::from_secs(30)"),
    ("readers_writers.rs", r#"("stop",30)"#),
    ("readers_writers.rs", r#"("ask-answer",10)"#),
    ("wave_check.rs", "Duration::from_secs(2)"),
    ("concurrency.rs", "as_secs()<6"),
    ("concurrency.rs", "as_secs()<120"),
    (
        "human_turn_record_first.rs",
        "PROMPT_HOOK_TIMEOUT_S*1_000/2",
    ),
    ("ckfix_r2.rs", "from_millis(250)"),
    ("runner_one_run.rs", "as_secs()<60"),
    ("timing.rs", "from_millis(2500)"),
];

/// The tests the timing rule selects that assert no processor-time budget and need none: the seven wait
/// tests (wall time by design), the five new `timing_` tests of R-121 and the two that assert no time
/// (R-120 acceptance 4, appendix A of the idea).
const NO_BUDGET: [&str; 14] = [
    "k11_the_prompt_hook_under_a_held_lock_returns_within_its_wait_cap",
    "timing_two_intents_commands_in_a_loop_leave_both_logs_verified",
    "timing_the_hook_on_a_large_workspace_stays_well_under_its_limit",
    "timing_a_writer_gets_the_log_while_readers_loop",
    "timing_every_hook_answers_within_its_limit_on_a_large_log_and_with_the_log_held",
    "timing_runner_one_run_a_heavy_check_over_its_limit_is_stopped_and_frees_its_place",
    "timing_the_next_command_is_not_held_by_a_running_wave_check",
    "timing_a_stop_past_its_deadline_returns_before_next_ends",
    "timing_the_message_is_written_while_a_reader_holds_the_log_within_the_hook_limit",
    "timing_r2_6_the_sessions_lock_refuses_only_after_its_wait_limit",
    "timing_two_copies_run_at_once_and_end_under_20_s",
    "timing_a_write_after_the_close_waits_its_limit_before_it_is_refused",
    "t12_the_guard_needs_only_stdin_and_one_file",
    "timing_a_heavy_run_over_its_limit_ends_the_server_and_removes_its_folder",
];
const WALL_CLOCK_WORDS: [&str; 8] = [
    "Instant",
    "elapsed",
    "SystemTime",
    "duration_since",
    "recv_timeout",
    "wait_timeout",
    "set_read_timeout",
    "park_timeout",
];

fn is_timing_test(s: &Src, f: &FnDef) -> bool {
    let eligible = !s.path.starts_with("src") || f.in_cfg_test;
    !s.pool
        && f.is_test
        && eligible
        && (s.stem == "timing"
            || f.name.starts_with("timing_")
            || (s.stem == "controls"
                && f.name == "the_sandbox_costs_a_little_and_the_policy_can_switch_it_off"))
}

/// The functions a test reaches: its own and the helpers of its file and of `tests/common` it calls.
fn reachable(srcs: &[Src], si: usize, fi: usize) -> Vec<(usize, usize)> {
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut queue = vec![(si, fi)];
    seen.insert((si, fi));
    let mut out = Vec::new();
    while let Some((i, j)) = queue.pop() {
        out.push((i, j));
        let s = &srcs[i];
        let f = &s.fns[j];
        let body = &s.m[f.body.0..=f.body.1];
        for (off, name) in idents(body) {
            if body.as_bytes().get(off + name.len()) != Some(&b'(') {
                continue;
            }
            for (k, t) in srcs.iter().enumerate() {
                if k != i && !(t.pool && !s.path.starts_with("src")) {
                    continue;
                }
                for (m, g) in t.fns.iter().enumerate() {
                    if g.name == name && !g.is_test && seen.insert((k, m)) {
                        queue.push((k, m));
                    }
                }
            }
        }
    }
    out
}

/// Whether an `assert`, `if` or `while` condition of these functions reads a wall clock, directly or through
/// a value taken from one.
fn wall_decision(srcs: &[Src], fns_: &[(usize, usize)]) -> bool {
    for (i, j) in fns_ {
        let s = &srcs[*i];
        let g = &s.fns[*j];
        let m = &s.m;
        let (b0, b1) = g.body;
        let mut tainted: HashSet<String> = HashSet::new();
        for p in find_word(&m[b0..b1], "let") {
            let p = b0 + p;
            let end = clause_end(m, p);
            let Some(e) = m[p..end].find('=') else {
                continue;
            };
            let rhs = &m[p + e + 1..end];
            let wall = WALL_CLOCK_WORDS
                .iter()
                .any(|w| !find_word(rhs, w).is_empty())
                || idents(rhs).iter().any(|(_, w)| tainted.contains(*w));
            if wall && !rhs.trim_start().starts_with('|') {
                for (_, n) in idents(&m[p + 3..p + e]) {
                    tainted.insert(n.to_string());
                }
            }
        }
        let mut conds: Vec<(usize, usize)> = Vec::new();
        for kw in ["if", "while"] {
            for p in find_word(&m[b0..b1], kw) {
                let p = b0 + p + kw.len();
                let mut d = 0i32;
                let mut end = p;
                for (k, c) in m.bytes().enumerate().skip(p) {
                    match c {
                        b'(' | b'[' => d += 1,
                        b')' | b']' => d -= 1,
                        b'{' if d == 0 => {
                            end = k;
                            break;
                        }
                        _ => {}
                    }
                }
                conds.push((p, end));
            }
        }
        for mac in ["assert", "assert_eq", "assert_ne"] {
            for p in find_word(&m[b0..b1], mac) {
                let at = b0 + p + mac.len();
                if m.as_bytes().get(at) != Some(&b'!') {
                    continue;
                }
                let open = skip_ws(m, at + 1);
                if m.as_bytes().get(open) != Some(&b'(') {
                    continue;
                }
                let args = call_args(m, open);
                let n = if mac == "assert" { 1 } else { 2 };
                if let (Some(a), Some(z)) = (args.first(), args.get(n - 1)) {
                    conds.push((a.0, z.1));
                }
            }
        }
        for (a, z) in conds {
            let c = &m[a..z.min(m.len())];
            if WALL_CLOCK_WORDS.iter().any(|w| !find_word(c, w).is_empty())
                || idents(c).iter().any(|(_, w)| tainted.contains(*w))
            {
                return true;
            }
        }
    }
    false
}

/// The tests of the timing profile that make a wall-clock claim with no `budget` call and are not on the
/// list of the wait tests and the tests that assert no time.
fn timing_claim_problems(srcs: &[Src]) -> Vec<String> {
    let mut out = Vec::new();
    for (si, s) in srcs.iter().enumerate() {
        for (fi, f) in s.fns.iter().enumerate() {
            if !is_timing_test(s, f) || NO_BUDGET.contains(&f.name.as_str()) {
                continue;
            }
            let reach = reachable(srcs, si, fi);
            let budgets = reach.iter().any(|(i, j)| {
                let g = &srcs[*i].fns[*j];
                let body = &srcs[*i].m[g.body.0..=g.body.1];
                find_word(body, "budget")
                    .iter()
                    .any(|p| body.as_bytes().get(p + 6) == Some(&b'('))
            });
            if budgets {
                // A budget beside a wall-clock assertion of the test or its own helpers is still a wall claim.
                let own: Vec<(usize, usize)> =
                    reach.iter().copied().filter(|(i, _)| *i == si).collect();
                if wall_decision(srcs, &own) {
                    out.push(format!(
                        "{}: {} calls `budget` and also asserts on a wall clock; it is no named wait test",
                        s.path, f.name
                    ));
                }
                continue;
            }
            let wall: Vec<&str> = WALL_CLOCK_WORDS
                .iter()
                .copied()
                .filter(|w| {
                    reach.iter().any(|(i, j)| {
                        let g = &srcs[*i].fns[*j];
                        !find_word(&srcs[*i].m[g.body.0..=g.body.1], w).is_empty()
                    })
                })
                .collect();
            if !wall.is_empty() {
                out.push(format!(
                    "{}: {} is selected by the timing rule, calls no `budget` and reads a wall clock ({}); it is no named wait test",
                    s.path,
                    f.name,
                    wall.join(", ")
                ));
            }
        }
    }
    out
}

fn num(t: &str) -> Option<f64> {
    t.replace('_', "").parse::<f64>().ok()
}

fn const_value(s: &Src, name: &str) -> Option<String> {
    for p in find_word(&s.m, name) {
        if s.m[..p].trim_end().ends_with("const") {
            let eq = s.m[p..].find('=')? + p;
            let semi = s.m[eq..].find(';')? + eq;
            return Some(squash(&s.text[eq + 1..semi]));
        }
    }
    None
}

fn limit_problems(srcs: &[Src]) -> Vec<String> {
    let mut out = Vec::new();
    let mut hit = vec![false; LIMITS.len()];
    for c in budget_calls(srcs) {
        let s = &srcs[c.file];
        let file = Path::new(&s.path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let label = squash(&s.text[c.args[0].0..c.args[0].1]);
        let mut limit = squash(&s.text[c.args[2].0..c.args[2].1]);
        if limit
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            if let Some(v) = const_value(s, &limit) {
                limit = v;
            }
        }
        let rows: Vec<usize> = (0..LIMITS.len())
            .filter(|i| LIMITS[*i].0 == file && LIMITS[*i].1 == label)
            .collect();
        if rows.is_empty() {
            out.push(format!(
                "{}: the budget {label} is not in the table of limits",
                s.path
            ));
            continue;
        }
        let mut ok = false;
        for i in rows {
            hit[i] = true;
            let was = LIMITS[i].2;
            ok |= match (num(&limit), num(was)) {
                (Some(now), Some(was)) => now <= was,
                _ => limit == was,
            };
        }
        if !ok {
            out.push(format!(
                "{}: the limit {limit} of {label} is not the limit of 9d9d763",
                s.path
            ));
        }
    }
    for (i, h) in hit.iter().enumerate() {
        if !h {
            out.push(format!(
                "{}: no budget call of {} is left",
                LIMITS[i].0, LIMITS[i].1
            ));
        }
    }
    for (file, snippet) in WALL_LIMITS {
        let found = srcs
            .iter()
            .any(|s| s.path.ends_with(file) && squash(&s.text).contains(snippet));
        if !found {
            out.push(format!(
                "{file}: the wall-time limit `{snippet}` of 9d9d763 is gone or raised"
            ));
        }
    }
    out
}

fn load_all() -> Vec<Src> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut srcs = Vec::new();
    let read = |dir: &Path, pool: bool, deep: bool, srcs: &mut Vec<Src>| {
        fn walk(d: &Path, deep: bool, out: &mut Vec<std::path::PathBuf>) {
            if let Ok(rd) = fs::read_dir(d) {
                let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
                v.sort();
                for p in v {
                    if p.is_dir() {
                        if deep {
                            walk(&p, deep, out);
                        }
                    } else if p.extension().is_some_and(|e| e == "rs") {
                        out.push(p);
                    }
                }
            }
        }
        let mut files = Vec::new();
        walk(dir, deep, &mut files);
        for p in files {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            if !pool && (stem == "cpu_scan" || stem == "clock_scan") {
                continue;
            }
            let t = fs::read_to_string(&p).unwrap();
            let named = WALL_LIMITS.iter().any(|(f, _)| *f == format!("{stem}.rs"));
            if !pool && !named && !t.contains("budget(") && !t.contains("#[test]") {
                continue;
            }
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
            srcs.push(Src::new(&rel, &t, pool));
        }
    };
    read(&root.join("tests"), false, false, &mut srcs);
    read(&root.join("tests/common"), true, true, &mut srcs);
    read(&root.join("tests/support"), true, true, &mut srcs);
    read(&root.join("src"), false, true, &mut srcs);
    srcs
}

#[test]
fn every_budget_timing_reads_processor_time_from_the_helper() {
    let srcs = load_all();
    let calls = budget_calls(&srcs);
    assert!(
        calls.len() >= 40,
        "the scan found only {} budget calls",
        calls.len()
    );
    let p = reader_problems(&srcs);
    assert!(
        p.is_empty(),
        "a budget value is not processor time:\n{}",
        p.join("\n")
    );
}

#[test]
fn no_timing_test_decided_by_a_wall_clock_lacks_a_budget_but_the_named_waits() {
    let srcs = load_all();
    let tests = srcs
        .iter()
        .flat_map(|s| s.fns.iter().filter(|f| is_timing_test(s, f)))
        .count();
    assert!(tests >= 30, "the scan found only {tests} timing tests");
    let p = timing_claim_problems(&srcs);
    assert!(p.is_empty(), "{}", p.join("\n"));
}

#[test]
fn no_limit_of_a_budget_timing_is_raised_against_9d9d763() {
    let p = limit_problems(&load_all());
    assert!(p.is_empty(), "{}", p.join("\n"));
}

/// The shape of `page_glance_timing.rs`, with row 24's ready time taken in the page by `performance.now()`.
fn row24(budget_arg: &str, print: &str) -> Vec<Src> {
    let text = format!(
        r#"fn load(page: &str) -> serde_json::Value {{ run(page) }}
const INIT: &str = "requestAnimationFrame(() => done(performance.now()));";
#[test]
fn timing_architecture_page_of_b_is_ready_within_1_second() {{
    for i in 1..=5 {{
        let v = load(&page);
        let cpu = v["thread_cpu_ms"].as_f64().expect("thread_cpu_ms");
        let ready = v["result"]["ms"].as_f64().unwrap();
        {print}
        cpu_time::budget(&format!("the page, load {{i}}"), {budget_arg}, 1000.0);
    }}
}}
"#
    );
    vec![Src::new("tests/page_glance_timing.rs", &text, false)]
}

#[test]
fn planted_the_ready_time_passed_to_budget_in_place_of_thread_cpu_ms_fails_the_scan() {
    let p = reader_problems(&row24("ready", ""));
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("page_glance_timing.rs"), "{p:?}");
}

#[test]
fn planted_the_ready_time_only_printed_passes_the_scan() {
    let p = reader_problems(&row24("cpu", "println!(\"ready after {ready:.1} ms\");"));
    assert!(p.is_empty(), "{p:?}");
}

#[test]
fn planted_a_budget_fed_by_an_instant_fails_and_one_fed_by_a_reader_passes() {
    let bad = Src::new(
        "tests/planted.rs",
        "#[test]\nfn timing_a() {\n    let t = std::time::Instant::now();\n    work();\n    let took = t.elapsed().as_secs_f64() * 1000.0;\n    cpu_time::budget(\"a\", took, 10.0);\n}\n",
        false,
    );
    assert_eq!(reader_problems(&[bad]).len(), 1);
    let good = Src::new(
        "tests/planted.rs",
        "#[test]\nfn timing_a() {\n    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", cpu_time::ms(d), 10.0);\n}\n",
        false,
    );
    assert!(reader_problems(&[good]).is_empty());
}

#[test]
fn planted_thread_cpu_ms_is_accepted_in_page_glance_timing_alone() {
    let body = "#[test]\nfn timing_a() {\n    let cpu = v[\"thread_cpu_ms\"].as_f64().unwrap();\n    cpu_time::budget(\"a\", cpu, 10.0);\n}\n";
    assert!(reader_problems(&[Src::new("tests/page_glance_timing.rs", body, false)]).is_empty());
    assert_eq!(
        reader_problems(&[Src::new("tests/other.rs", body, false)]).len(),
        1
    );
}

#[test]
fn planted_a_raised_limit_fails_the_table() {
    let at = |limit: &str| {
        Src::new(
            "tests/reports_repeat.rs",
            &format!("#[test]\nfn timing_a() {{\n    cpu_time::budget(\"T-9 report: median\", cpu_time::ms(measure(f).1), {limit});\n}}\n"),
            false,
        )
    };
    let same = limit_problems(&[at("750.0")]);
    assert!(
        same.iter().all(|p| !p.contains("is not the limit")),
        "{same:?}"
    );
    let lowered = limit_problems(&[at("700.0")]);
    assert!(
        lowered.iter().all(|p| !p.contains("is not the limit")),
        "{lowered:?}"
    );
    let raised = limit_problems(&[at("800.0")]);
    assert!(
        raised
            .iter()
            .any(|p| p.contains("is not the limit of 9d9d763")),
        "{raised:?}"
    );
}

#[test]
fn planted_a_mixed_argument_that_lowers_or_takes_an_unknown_source_fails() {
    let at = |arg: &str| {
        reader_problems(&[Src::new(
            "tests/planted.rs",
            &format!("#[test]\nfn timing_a() {{\n    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", {arg}, 10.0);\n}}\n"),
            false,
        )])
    };
    assert!(at("cpu_time::ms(d)").is_empty());
    assert!(at("cpu_time::ms(d) * 1000.0 / 1e6").is_empty());
    let mixed = at("cpu_time::ms(d).min(other()) - 400.0");
    assert_eq!(mixed.len(), 1, "{mixed:?}");
    assert!(
        mixed[0].contains("lowers the reading") && mixed[0].contains("other("),
        "{mixed:?}"
    );
    assert_eq!(at("cpu_time::ms(d) - 400.0").len(), 1);
    assert_eq!(at("cpu_time::ms(d) + other()").len(), 1);
}

#[test]
fn planted_a_timing_test_with_a_wall_clock_claim_and_no_budget_fails_unless_it_is_a_named_wait() {
    let body = |name: &str| {
        vec![Src::new(
            "tests/planted.rs",
            &format!("#[test]\nfn {name}() {{\n    let t = std::time::Instant::now();\n    work();\n    assert!(t.elapsed() < std::time::Duration::from_millis(100));\n}}\n"),
            false,
        )]
    };
    assert_eq!(timing_claim_problems(&body("timing_it_is_quick")).len(), 1);
    assert!(
        timing_claim_problems(&body("timing_a_writer_gets_the_log_while_readers_loop")).is_empty()
    );
    assert!(timing_claim_problems(&body("it_is_a_default_test")).is_empty());
    let with_budget = vec![Src::new(
        "tests/planted.rs",
        "#[test]\nfn timing_a() {\n    let t = std::time::Instant::now();\n    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", cpu_time::ms(d), 10.0);\n    println!(\"{:?}\", t.elapsed());\n}\n",
        false,
    )];
    assert!(timing_claim_problems(&with_budget).is_empty());
}

#[test]
fn planted_lookup_ns_is_accepted_in_account_home_alone() {
    let body = "#[test]\nfn timing_a() {\n    let ns = st.lookup_ns / 1e6;\n    cpu_time::budget(\"a\", ns, 10.0);\n}\n";
    assert!(reader_problems(&[Src::new("tests/account_home.rs", body, false)]).is_empty());
    let p = reader_problems(&[Src::new("tests/planted_other.rs", body, false)]);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("planted_other.rs"), "{p:?}");
}

#[test]
fn planted_thread_cpu_ms_outside_page_glance_timing_fails_naming_the_file() {
    let body = "#[test]\nfn timing_a() {\n    let cpu = v[\"thread_cpu_ms\"].as_f64().unwrap();\n    cpu_time::budget(\"a\", cpu, 10.0);\n}\n";
    let p = reader_problems(&[Src::new("tests/planted_other.rs", body, false)]);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].contains("planted_other.rs"), "{p:?}");
}

#[test]
fn planted_scaling_the_reading_down_fails_and_a_unit_conversion_passes() {
    let at = |arg: &str| {
        reader_problems(&[Src::new(
            "tests/planted.rs",
            &format!("#[test]\nfn timing_a() {{\n    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", {arg}, 10.0);\n}}\n"),
            false,
        )])
    };
    assert_eq!(at("cpu_time::ms(d) / 4.0").len(), 1);
    assert_eq!(at("cpu_time::ms(d) * 0.25").len(), 1);
    assert_eq!(at("cpu_time::ms(d) / k").len(), 1);
    assert!(at("cpu_time::ms(d) * 1000.0 / 1e6").is_empty());
}

#[test]
fn planted_a_budget_beside_a_wall_clock_assertion_fails() {
    let body = |assertion: &str| {
        vec![Src::new(
            "tests/planted.rs",
            &format!("#[test]\nfn timing_a() {{\n    let t = std::time::Instant::now();\n    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", cpu_time::ms(d), 10.0);\n    {assertion}\n}}\n"),
            false,
        )]
    };
    assert_eq!(
        timing_claim_problems(&body(
            "assert!(t.elapsed() < std::time::Duration::from_millis(100));"
        ))
        .len(),
        1
    );
    assert_eq!(
        timing_claim_problems(&body(
            "let took = t.elapsed(); assert!(took.as_secs() < 1);"
        ))
        .len(),
        1
    );
    assert!(timing_claim_problems(&body("println!(\"{:?}\", t.elapsed());")).is_empty());
}

fn planted_fn(helpers: &str, body: &str) -> Vec<String> {
    reader_problems(&[Src::new(
        "tests/planted.rs",
        &format!("{helpers}\n#[test]\nfn timing_a() {{\n{body}\n}}\n"),
        false,
    )])
}

#[test]
fn planted_the_first_place_of_a_measure_pair_fails_and_the_second_passes() {
    // The first place is filled by a helper that reads a wall clock: no wall word is in the expression.
    let helper = "fn wall_of(f: impl FnOnce()) -> std::time::Duration {\n    let t = std::time::Instant::now();\n    f();\n    t.elapsed()\n}";
    let first = planted_fn(
        helper,
        "    let (wall, _cpu) = cpu_time::measure(|| wall_of(|| work()));\n    cpu_time::budget(\"a\", cpu_time::ms(wall), 10.0);",
    );
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(
        first[0].contains("closure's result of `measure`"),
        "{first:?}"
    );
    let second = planted_fn(
        helper,
        "    let (_wall, cpu) = cpu_time::measure(|| wall_of(|| work()));\n    cpu_time::budget(\"a\", cpu_time::ms(cpu), 10.0);",
    );
    assert!(second.is_empty(), "{second:?}");
    // The same with the type of the pair written out, and with the output pair readers.
    let typed = planted_fn(
        "",
        "    let (o, d): (String, std::time::Duration) = cpu_time::measure(|| work());\n    cpu_time::budget(\"a\", cpu_time::ms(d), 10.0);",
    );
    assert!(typed.is_empty(), "{typed:?}");
    let out = planted_fn(
        "",
        "    let (o, d) = cpu_time::output_cpu(&mut cmd(), \"\").unwrap();\n    cpu_time::budget(\"a\", o.len() as f64, 10.0);",
    );
    assert_eq!(out.len(), 1, "{out:?}");
}

#[test]
fn planted_dot_zero_of_a_measure_fails_and_dot_one_passes() {
    let at = |arg: &str| planted_fn("", &format!("    cpu_time::budget(\"a\", {arg}, 10.0);"));
    let zero = at("cpu_time::ms(cpu_time::measure(|| work()).0)");
    assert_eq!(zero.len(), 1, "{zero:?}");
    assert!(zero[0].contains("not its processor time"), "{zero:?}");
    assert!(at("cpu_time::ms(cpu_time::measure(|| work()).1)").is_empty());
    let out = at("cpu_time::ms(cpu_time::output_cpu(&mut cmd(), \"\").unwrap().1)");
    assert!(out.is_empty(), "{out:?}");
    let first = at("cpu_time::ms(cpu_time::output_cpu(&mut cmd(), \"\").unwrap().0)");
    assert_eq!(first.len(), 1, "{first:?}");
}

#[test]
fn planted_a_whole_pair_name_passes_by_dot_one_and_fails_by_dot_zero_or_unprojected() {
    let at = |arg: &str| {
        planted_fn(
            "",
            &format!(
                "    let r = cpu_time::measure(|| work());\n    cpu_time::budget(\"a\", {arg}, 10.0);"
            ),
        )
    };
    assert!(at("cpu_time::ms(r.1)").is_empty());
    let zero = at("cpu_time::ms(r.0)");
    assert_eq!(zero.len(), 1, "{zero:?}");
    let whole = at("cpu_time::ms(r)");
    assert_eq!(whole.len(), 1, "{whole:?}");
    assert!(whole[0].contains("whole pair"), "{whole:?}");
}

#[test]
fn planted_a_helper_that_returns_a_pair_passes_by_its_second_place_and_fails_by_its_first() {
    let helper = "fn cpu_ms<T>(f: impl FnOnce() -> T) -> (T, f64) {\n    let (v, d) = cpu_time::measure(f);\n    (v, cpu_time::ms(d))\n}";
    let at = |bind: &str, arg: &str| {
        planted_fn(
            helper,
            &format!("    {bind} = cpu_ms(|| work());\n    cpu_time::budget(\"a\", {arg}, 10.0);"),
        )
    };
    assert!(at("let (o, t)", "t").is_empty());
    let first = at("let (o, t)", "o");
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(at("let r", "r.1").is_empty());
    assert_eq!(at("let r", "r.0").len(), 1);
    // A helper that returns the closure's result as its value is no reading either.
    let by_name = planted_fn(
        "fn took() -> f64 {\n    let (v, d) = cpu_time::measure(|| work());\n    v\n}",
        "    cpu_time::budget(\"a\", took(), 10.0);",
    );
    assert_eq!(by_name.len(), 1, "{by_name:?}");
}

#[test]
fn planted_a_pair_read_inside_a_closure_counts_only_by_its_second_place() {
    let at = |ms_of: &str| {
        planted_fn(
            "",
            &format!(
                "    let with = |n: usize| {{\n        let (o, took) = cpu_time::measure(|| work());\n        assert_eq!(o, 0);\n        cpu_time::ms({ms_of})\n    }};\n    cpu_time::budget(\"a\", with(3), 10.0);"
            ),
        )
    };
    assert!(at("took").is_empty());
    let first = at("o");
    assert_eq!(first.len(), 1, "{first:?}");
}

#[test]
fn planted_a_closure_whose_tail_returns_the_first_place_fails_even_when_the_second_is_used() {
    let at = |tail: &str| {
        planted_fn(
            "fn wall_of(f: impl FnOnce()) -> std::time::Duration {\n    let t = std::time::Instant::now();\n    f();\n    t.elapsed()\n}",
            &format!(
                "    let with = || {{\n        let (o, took) = cpu_time::measure(|| wall_of(|| work()));\n        let _keep = took;\n        {tail}\n    }};\n    cpu_time::budget(\"a\", with(), 10.0);"
            ),
        )
    };
    let first = at("o.as_secs_f64() * 1000.0");
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("closure's result of `measure`"), "{first:?}");
    assert!(at("_keep.as_secs_f64() * 1000.0").is_empty());
    // The first place carried through a name, or a whole pair with no `.1`, is refused too.
    let carried = at("{ let w = o; w.as_secs_f64() }");
    assert_eq!(carried.len(), 1, "{carried:?}");
    assert!(carried[0].contains("closure's result of `measure`"), "{carried:?}");
    let whole = planted_fn(
        "",
        "    let with = || {\n        let r = cpu_time::measure(|| work());\n        let _keep = r.1;\n        cpu_time::ms(r.0)\n    };\n    cpu_time::budget(\"a\", with(), 10.0);",
    );
    assert_eq!(whole.len(), 1, "{whole:?}");
}

#[test]
fn planted_a_closure_that_ends_in_a_block_an_if_or_a_match_is_followed_into_each_arm() {
    let at = |body: &str| {
        planted_fn(
            "fn wall_of(f: impl FnOnce()) -> std::time::Duration {\n    let t = std::time::Instant::now();\n    f();\n    t.elapsed()\n}",
            &format!(
                "    let with = || {{\n        let (o, took) = cpu_time::measure(|| wall_of(|| work()));\n        {body}\n    }};\n    cpu_time::budget(\"a\", with(), 10.0);"
            ),
        )
    };
    let refused = |body: &str| {
        let v = at(body);
        assert_eq!(v.len(), 1, "{body}: {v:?}");
        assert!(v[0].contains("closure's result of `measure`"), "{body}: {v:?}");
    };
    // A return of the second place, then a closed block that returns the first place.
    refused(
        "if took.is_zero() { return took.as_secs_f64() * 1000.0; } { o.as_secs_f64() * 1000.0 }",
    );
    // An if/else and a match whose arms end in the first place, also when the other arm is the second.
    refused("if took.is_zero() { took.as_secs_f64() } else { o.as_secs_f64() }");
    refused("match 1 { 0 => took.as_secs_f64(), _ => { o.as_secs_f64() } }");
    refused("if took.is_zero() { 1.0 } else if o.is_zero() { o.as_secs_f64() } else { 2.0 }");
    // The same shapes that return only the second place pass.
    assert!(at("{ took.as_secs_f64() * 1000.0 }").is_empty());
    assert!(at("if o.is_zero() { took.as_secs_f64() } else { took.as_secs_f64() * 2.0 }").is_empty());
    assert!(at("match 1 { 0 => took.as_secs_f64(), _ => { took.as_secs_f64() } }").is_empty());
    // A `return` inside a nested closure returns from that closure, not from this block.
    assert!(
        at("let _f = || { return o.as_secs_f64(); }; took.as_secs_f64()").is_empty(),
        "a return inside a nested closure is not a return of the block"
    );
    refused("let _f = || { return took.as_secs_f64(); }; o.as_secs_f64()");
    // An if/else written as a match arm: its else is part of the arm, not of the next arm's pattern.
    refused(
        "match 1 { 0 => if took.is_zero() { took.as_secs_f64() } else { o.as_secs_f64() }, _ => took.as_secs_f64() }",
    );
    assert!(
        at("match 1 { 0 => if o.is_zero() { took.as_secs_f64() } else { took.as_secs_f64() * 2.0 }, _ => took.as_secs_f64() }")
            .is_empty()
    );
    // A name bound by a match arm pattern from the first place, with a return of the second place before.
    refused(
        "if took.is_zero() { return took.as_secs_f64() * 1000.0; } match o { v => v.as_secs_f64() * 1000.0 }",
    );
    // A loop variable filled from the first place.
    refused(
        "if took.is_zero() { return took.as_secs_f64(); } let mut r = 0.0; for v in [o] { r = v.as_secs_f64(); } r",
    );
}
