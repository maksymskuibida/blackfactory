//! C-66, D-227: no function below the command loads the log, state, plan, records or receipts on its own,
//! and no lock below the command is taken without the command's context or a guard.
//!
//! The scan reads every `.rs` file under `crates/bf/src` with comments and string literals taken out,
//! tracks the enclosing function by its braces, and fails naming file and line on:
//!
//! 1. a call of a raw loader (`bf::statecache::RAW_LOADERS`) outside `statecache/`, the bodies of the raw
//!    loaders and the workspace log's own files;
//! 2. a `Cx::new` or `Cx::uncached` outside `statecache/`, the arms of `cli::dispatch` and the thin forms
//!    named in the pending lists;
//! 3. a call of a deciding lock of `lock.rs` (`rotation`, `engine`, `workspace`, `intent_log`) or of a leaf
//!    or repository lock (`state_leaf`, `main_note_file`, `tokens`, `unit_report`, `turn`, `repo`) that
//!    passes neither the command's context nor a guard (a plain `lock::<name>` call takes `&Project`, so
//!    its first argument must be a name bound as the context or a guard; a call of `lock::guards::<name>`
//!    takes `&mut Cx`, which the compiler proves, so it needs no annotation);
//! 4. a copy (`.clone()`, `.to_owned()`, `.to_vec()`) of the result of an ask of the context, in a
//!    function that takes a lock after that copy;
//! 5. a call of a function of `lock::raw` outside `events/` and `statecache/`, but the two functions the
//!    append section reaches with no context: `session::marks::mark_conductor` and
//!    `Project::write_guard`;
//! 6. a source file other than `lock.rs` that names `engine.lock` in a call that opens or takes a lock;
//! 8. a call of one of the three pass-throughs to a raw loader that live in `statecache/loaded.rs`
//!    (`replay_of_intent`, `plan_for_replay`, `log_whole`) outside the functions that are their real call
//!    sites, each named in `WRAPPER_SITES` with its reason.
//!
//! The files not yet converted are named in `tests/loader_pending/<unit>.txt`, one file per conversion unit
//! of K-24, so each unit shortens only its own list. A line is a path under `crates/bf/src` (the whole
//! file is not yet converted) or `path::function` (a thin form of one function). `#` starts a comment.
//! The scan also fails when a pending entry names a file or form that no longer exists, or a file that two
//! lists name.

#[path = "support/rs_lex.rs"]
mod rs_lex;

use bf::statecache::RAW_LOADERS;
use rs_lex::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The deciding locks of `lock.rs`.
const DECIDING: [&str; 4] = ["rotation", "engine", "workspace", "intent_log"];
/// The leaf and repository locks.
const LEAVES: [&str; 6] = [
    "state_leaf",
    "main_note_file",
    "tokens",
    "unit_report",
    "turn",
    "repo",
];
/// The asks of the context (and of a guard).
const ASKS: [&str; 9] = [
    "state",
    "plan",
    "records",
    "receipts",
    "registry",
    "facts",
    "summary",
    "workspace_state",
    "turns",
];
/// The bodies of the raw loaders themselves: (file under `src`, function).
const LOADER_BODIES: [(&str, &str); 8] = [
    ("state/fold.rs", "replay"),
    ("state/fold.rs", "require_chain"),
    ("log/load.rs", "load_log"),
    ("log/load.rs", "load_workspace_log"),
    ("log/load.rs", "load_log_at"),
    ("state/receipts.rs", "load_receipts"),
    ("state/registry.rs", "load"),
    ("standing/summary.rs", "read_stored"),
];
/// The functions that read a log which may not verify as it lies on the disk now: they take one as it stands, or say what
/// is wrong with it. They are let off rule 1 alone.
const DISK_READERS: [(&str, &str); 3] = [
    ("upkeep/take.rs", "accept_head"),
    ("upkeep/take.rs", "words_that_take"),
    ("upkeep/take.rs", "workspace_problem"),
];
/// Files whose whole body is a raw loader's (the workspace log's memo, C-48).
const LOADER_FILES: [&str; 2] = ["state/memo.rs", "state/workspace.rs"];
/// The functions of `cli.rs` that hold the arms of the dispatch.
const DISPATCH_FNS: [&str; 2] = ["dispatch", "dispatch_stamped"];
/// The functions outside `events/` and `statecache/` that call `lock::raw`, as (file, function): two that the append
/// section reaches with no context, the acts on the hook table, which hold it without one, the making of the state folder, before
/// which there is none, and the locks of a log and of
/// its head where the head is written.
const RAW_CALLERS: [(&str, &str); 13] = [
    ("upkeep/rebuild.rs", "take"),
    ("upkeep/rebuild.rs", "finish_the_taking"),
    ("upkeep/rebuild.rs", "seal_the_refused"),
    ("upkeep/rebuild.rs", "finish_a_stopped_one"),
    ("upkeep/rebuild.rs", "held"),
    ("context/hook_table.rs", "hold"),
    ("context/hook_table.rs", "end"),
    ("session/marks.rs", "mark_conductor"),
    ("guardtable.rs", "write_guard"),
    ("project/head.rs", "lock"),
    ("project/head.rs", "lock_shared"),
    ("project/head.rs", "lock_repos"),
    ("project/head.rs", "write_note_with"),
];
/// The pass-throughs to a raw loader in `statecache/loaded.rs`, which rule 1 lets off as the fill and cold
/// paths, so a call of one from anywhere else would be a raw load the scan cannot see: (name, file under
/// `src`, function). Each pair is a real call site, with its reason.
const WRAPPER_SITES: [(&str, &str, &str); 6] = [
    // another intent's log, for the summary built from it (`summary::read_stored` is the raw loader, `build` its body)
    ("replay_of_intent", "standing/summary.rs", "build"),
    // the cap's totals of an intent the command is not placed at
    ("replay_of_intent", "standing/summary.rs", "totals"),
    // the count of other intents that wait, which reads each other intent's own state
    ("replay_of_intent", "decisions.rs", "same_waiting"),
    // the intent a message belongs to, found by reading every other intent's log
    ("replay_of_intent", "decisions.rs", "intent_of_message"),
    // part of `replay`'s own body (the pass over the state it folded), which has no context to ask
    ("plan_for_replay", "events.rs", "mark_unconfirming"),
    // `bf init` upgrade path: opens a project before any context exists
    ("log_whole", "cli/init.rs", "ensure_head"),
];
/// Calls that open or take a lock file when an argument names `engine.lock`.
const LOCK_OPENERS: [&str; 9] = [
    "engine_lock_file",
    "take_at",
    "take",
    "open_lock_file",
    "join",
    "open",
    "ordered",
    "ordered_ex",
    "intent_state_file",
];

#[derive(Default, Debug)]
struct Pending {
    files: BTreeSet<String>,
    forms: BTreeSet<(String, String)>,
}

impl Pending {
    fn file(&self, rel: &str) -> bool {
        self.files.contains(rel)
    }
    fn form(&self, rel: &str, f: &str) -> bool {
        self.forms.contains(&(rel.to_string(), f.to_string()))
    }
}

fn line_of(text: &str, pos: usize) -> usize {
    text[..pos.min(text.len())]
        .bytes()
        .filter(|b| *b == b'\n')
        .count()
        + 1
}

/// Whether the word before `pos` (skipping white space) is `w`.
fn word_before(m: &str, pos: usize) -> &str {
    let b = m.as_bytes();
    let mut i = pos;
    while i > 0 && b[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let end = i;
    while i > 0 && is_ident(b[i - 1]) {
        i -= 1;
    }
    &m[i..end]
}

/// Whether a `(` follows `end` (ignoring white space); its offset.
fn open_after(m: &str, end: usize) -> Option<usize> {
    let i = skip_ws(m, end);
    (i < m.len() && m.as_bytes()[i] == b'(').then_some(i)
}

/// Whether an identifier is the command's context by name.
fn cx_name(w: &str) -> bool {
    w == "cx" || w.starts_with("cx_") || w.ends_with("_cx")
}

/// The types a function parameter or a `let` may carry for the name to be the command's context or a
/// guard (U-213's `guards.rs`): `Cx`, and the guards `Locked`, `Held`, `HeldIn`, `LeafIn` and any `Guard..`.
const CTX_TYPES: [&str; 5] = ["Cx", "Locked", "Held", "HeldIn", "LeafIn"];

/// The last path segment of a written type, behind `&`, `&mut` and a lifetime.
fn ty_head(ty: &str) -> &str {
    let mut s = ty.trim();
    loop {
        let t = s.trim_start();
        if let Some(r) = t.strip_prefix('&') {
            s = r;
        } else if let Some(r) = t.strip_prefix("mut ") {
            s = r;
        } else if t.starts_with('\'') {
            let end = t.find(char::is_whitespace).unwrap_or(t.len());
            s = &t[end..];
        } else {
            s = t;
            break;
        }
    }
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .unwrap_or(s.len());
    s[..end].rsplit("::").next().unwrap_or("")
}

/// Whether a written type is the context or a guard, behind `&`, `&mut` and a lifetime.
fn ctx_name_type(last: &str) -> bool {
    CTX_TYPES.contains(&last) || last.starts_with("Guard")
}

/// Whether a written type is the context or a guard in the file `f`: by its name, unless the file renames
/// that name (`type Cx = Project;`, `use other::Thing as Cx;`). A type named by another alias (`type C = Cx;`,
/// `use .. Cx as C;`) is no context either: the alias is refused unless it names `Cx` itself.
fn ctx_type_in(f: &File, ty: &str) -> bool {
    let last = ty_head(ty);
    ctx_name_type(last) && !f.renamed.contains(last)
}

/// The context type names this file binds to something else: `type N = ..;` whose target is not `N`, and
/// `use .. as N;` of another name, for each `N` that would pass for a context or a guard.
fn renamed_ctx_types(m: &str, spans: &[(usize, usize)], uses: &Uses) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (local, segs) in uses {
        if ctx_name_type(local) && segs.last().is_some_and(|l| l != local) {
            out.insert(local.clone());
        }
    }
    for p in find_word(m, "type") {
        if spans.iter().any(|(a, z)| p > *a && p < *z) {
            continue;
        }
        let rest = m[p + 4..].trim_start();
        let n: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !ctx_name_type(&n) {
            continue;
        }
        let Some(eq) = rest.find('=') else { continue };
        if rest[..eq].contains(';') {
            continue;
        }
        let rhs = &rest[eq + 1..];
        let rhs = &rhs[..rhs.find(';').unwrap_or(rhs.len())];
        if ty_head(rhs) != n {
            out.insert(n);
        }
    }
    out
}

/// The written type of the parameter `name` in a parameter list: up to the next comma outside `<>`, `()`
/// and `[]`.
fn param_type<'a>(params: &'a str, name: &str) -> Option<&'a str> {
    for p in find_word(params, name) {
        if params[..p].trim_end().ends_with('.') {
            continue;
        }
        let rest = &params[p + name.len()..];
        let rest_t = rest.trim_start();
        let Some(ty) = rest_t.strip_prefix(':') else {
            continue;
        };
        if ty.starts_with(':') {
            continue;
        }
        let mut d = 0i32;
        let mut end = ty.len();
        for (i, c) in ty.char_indices() {
            match c {
                '<' | '(' | '[' => d += 1,
                '>' | ')' | ']' => d -= 1,
                ',' if d <= 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        return Some(&ty[..end]);
    }
    None
}

/// The nearest `let` (also `if let`, `while let`) of `name` before `pos` inside `body_from..pos`: the
/// offset of the name, its written type if any, and the text of its initialiser.
fn let_of<'a>(
    m: &'a str,
    body_from: usize,
    pos: usize,
    name: &str,
) -> Option<(usize, &'a str, &'a str)> {
    let mut best = None;
    for p in find_word(&m[..pos], name) {
        if p <= body_from {
            continue;
        }
        let s0 = m[..p].rfind([';', '{', '}']).map(|i| i + 1).unwrap_or(0);
        let seg = &m[s0..p];
        if !seg.split_whitespace().any(|w| w == "let") || seg.contains('=') {
            continue;
        }
        let b = m.as_bytes();
        let mut i = p + name.len();
        let mut d = 0i32;
        let mut eq = None;
        while i < b.len() {
            match b[i] {
                b'(' | b'[' | b'<' => d += 1,
                b')' | b']' | b'>' if b[i - 1] != b'-' && b[i - 1] != b'=' => d -= 1,
                b'=' if d <= 0 && b.get(i + 1) != Some(&b'=') && b.get(i + 1) != Some(&b'>') => {
                    eq = Some(i);
                    break;
                }
                b';' | b'{' => break,
                _ => {}
            }
            i += 1;
        }
        let Some(eq) = eq else {
            continue;
        };
        let cond = seg.split_whitespace().any(|w| w == "if" || w == "while");
        let mut d = 0i32;
        let mut end = b.len();
        for (j, c) in b.iter().enumerate().skip(eq + 1) {
            match c {
                b'{' if d == 0 && cond => {
                    end = j;
                    break;
                }
                b'(' | b'[' | b'{' => d += 1,
                b')' | b']' | b'}' => {
                    d -= 1;
                    if d < 0 {
                        end = j;
                        break;
                    }
                }
                b';' if d == 0 => {
                    end = j;
                    break;
                }
                _ => {}
            }
        }
        if pos <= end {
            // the call stands inside this `let`'s own initialiser: the name is not bound yet there
            continue;
        }
        let between = m[p + name.len()..eq].trim();
        let ty = between.strip_prefix(':').unwrap_or("");
        best = Some((p, ty, m[eq + 1..end].trim()));
    }
    best
}

/// Whether the initialiser of a `let` is a context constructor or a take of a lock of the guards module.
fn init_is_ctx(init: &str) -> bool {
    let i = init.trim_end_matches('?').trim_end();
    if i.ends_with(".p()") || i.ends_with(".project()") {
        return false;
    }
    if i.contains("Cx::new(") {
        return true;
    }
    let takes = DECIDING.iter().chain(LEAVES.iter());
    if i.contains("lock::") || i.contains("guards::") {
        return takes.clone().any(|n| {
            find_word(i, n)
                .into_iter()
                .any(|p| open_after(i, p + n.len()).is_some())
        });
    }
    takes.into_iter().any(|n| i.contains(&format!(".{n}(")))
}

/// The end of an expression that starts at `from`: the `;` or `,` at its own depth, or the bracket that
/// closes the enclosing one.
fn expr_end(m: &str, from: usize) -> usize {
    let b = m.as_bytes();
    let mut d = 0i32;
    for (j, c) in b.iter().enumerate().skip(from) {
        match c {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' | b'}' => {
                d -= 1;
                if d < 0 {
                    return j;
                }
            }
            b';' | b',' if d == 0 => return j,
            _ => {}
        }
    }
    b.len()
}

/// The end of a body that starts at `from`: the block's closing brace if it is one, else the expression's end.
fn body_end(m: &str, from: usize) -> usize {
    let k = skip_ws(m, from);
    if m.as_bytes().get(k) == Some(&b'{') {
        close_of(m, k).unwrap_or(m.len())
    } else {
        expr_end(m, k)
    }
}

/// The bindings of `name` before `pos` that a `let` does not make and whose scope holds `pos`: a closure
/// parameter (trusted by its written type; an untyped one is not), the pattern of a `for` loop and the
/// pattern of a match arm (trusted only when the `match` scrutinee is a context constructor or a take of a
/// lock of the guards module). Each as (offset of the binding, whether it is the context).
fn pattern_bindings(f: &File, body_from: usize, pos: usize, name: &str) -> Vec<(usize, bool)> {
    let m = &f.m;
    let b = m.as_bytes();
    let mut out = Vec::new();
    // closure parameters: `|a, cx: &T|` after `(`, `,`, `=`, `{`, `;`, `=>`, `move` or `return`
    for i in body_from..pos.min(b.len()) {
        if b[i] != b'|' || b.get(i + 1) == Some(&b'|') || (i > 0 && b[i - 1] == b'|') {
            continue;
        }
        let prev = m[..i].trim_end();
        let opens = prev.ends_with(['(', ',', '=', '{', ';'])
            || word_before(m, i) == "move"
            || word_before(m, i) == "return";
        if !opens {
            continue;
        }
        let Some(j) = m[i + 1..].find('|').map(|x| x + i + 1) else {
            continue;
        };
        let params = &m[i + 1..j];
        if find_word(params, name).is_empty() {
            continue;
        }
        let mut k = skip_ws(m, j + 1);
        if m[k..].starts_with("->") {
            k = m[k..].find('{').map_or(m.len(), |x| x + k);
        }
        if pos <= k || pos > body_end(m, k) {
            continue;
        }
        out.push((
            i,
            param_type(params, name).is_some_and(|t| ctx_type_in(f, t)),
        ));
    }
    // `for PATTERN in ITER { .. }`: an element of an iterator is never the context
    for p in find_word(&m[..pos], "for") {
        if p <= body_from {
            continue;
        }
        let Some(inn) = find_word(&m[p..pos], "in").first().map(|x| x + p) else {
            continue;
        };
        if find_word(&m[p + 3..inn], name).is_empty() {
            continue;
        }
        let Some(open) = m[inn..].find('{').map(|x| x + inn) else {
            continue;
        };
        if pos > open && close_of(m, open).is_none_or(|c| pos <= c) {
            out.push((p, false));
        }
    }
    // match arms: `PATTERN => body` (`if let` and `while let` patterns are `let`s, read by `let_of`)
    for q in m[body_from..pos]
        .match_indices("=>")
        .map(|(x, _)| x + body_from)
    {
        let mut d = 0i32;
        let mut start = body_from;
        for k in (body_from..q).rev() {
            match b[k] {
                b')' | b']' => d += 1,
                b'(' | b'[' => d -= 1,
                b'}' if d == 0 => {
                    start = k + 1;
                    break;
                }
                b'{' | b',' | b';' if d == 0 => {
                    start = k + 1;
                    break;
                }
                _ => {}
            }
        }
        let mut pat = &m[start..q];
        if let Some(g) = find_word(pat, "if").first() {
            pat = &pat[..*g];
        }
        let bound = find_word(pat, name).into_iter().any(|x| {
            let after = pat[x + name.len()..].trim_start();
            let before = pat[..x].trim_end();
            !after.starts_with(['(', ':', '.']) && !before.ends_with([':', '.'])
        });
        if !bound {
            continue;
        }
        let end = body_end(m, q + 2);
        if pos <= q + 2 || pos > end {
            continue;
        }
        // the scrutinee of the `match` that holds the arm
        let mut d = 0i32;
        let mut brace = None;
        for k in (body_from..start).rev() {
            match b[k] {
                b'}' | b')' | b']' => d += 1,
                b'{' | b'(' | b'[' if d == 0 => {
                    brace = Some(k);
                    break;
                }
                b'{' | b'(' | b'[' => d -= 1,
                _ => {}
            }
        }
        let scrut = brace.and_then(|k| {
            let s0 = m[..k].rfind([';', '{', '}']).map_or(0, |i| i + 1);
            let seg = &m[s0..k];
            find_word(seg, "match").first().map(|x| &seg[x + 5..])
        });
        out.push((q, scrut.is_some_and(init_is_ctx)));
    }
    out
}

/// Used for the plain `lock::<name>` calls only (they take `&Project`); a `lock::guards::<name>` call takes
/// `&mut Cx`, so the compiler proves its first argument and the scan asks nothing of it.
/// Whether `name` is, by its binding in the function at `pos`, the command's context or a guard: the
/// nearest binding before `pos` that is in scope there decides. A parameter typed `Cx`, `Locked`, `Held`,
/// `HeldIn`, `LeafIn` or `Guard..` (behind `&`, `&mut`), a closure parameter by its written type, or a
/// `let` whose initialiser is a context constructor or a take of a lock of the guards module (or a plain
/// reborrow or move of such a name) is one. A name bound as `Project` or `&Project`, by `let cx = p;` or
/// `cx.p()`, by an untyped closure parameter, a `for` pattern or a match arm (unless the `match` scrutinee
/// is a take), or not bound in the function at all, is no context. A type name the file renames
/// (`type Cx = Project;`, `use .. as Cx;`) is no context type, and an alias of `Cx` under another name is
/// refused too. Limit: a `let` is trusted from its own place to the end of the function whatever blocks it
/// stands in, and a closure parameter list is told from a bit-or by the token before the `|` only.
fn bound_ctx(f: &File, pos: usize, name: &str, depth: u32) -> bool {
    let Some(fd) = f.fn_at(pos) else {
        return false;
    };
    let let_b = let_of(&f.m, fd.body.0, pos, name);
    let pat_b = pattern_bindings(f, fd.body.0, pos, name)
        .into_iter()
        .max_by_key(|(at, _)| *at);
    if let Some((pat_at, ok)) = pat_b {
        if let_b.is_none_or(|(at, _, _)| pat_at > at) {
            return ok;
        }
    }
    if let Some((at, ty, init)) = let_b {
        if !ty.is_empty() {
            return ctx_type_in(f, ty);
        }
        if init_is_ctx(init) {
            return true;
        }
        let mut s = init.trim();
        while let Some(t) = s
            .strip_prefix("&mut ")
            .or_else(|| s.strip_prefix('&'))
            .or_else(|| s.strip_prefix('*'))
        {
            s = t.trim_start();
        }
        return depth < 4
            && !s.is_empty()
            && s.bytes().all(is_ident)
            && bound_ctx(f, at, s, depth + 1);
    }
    let params = &f.m[fd.params.0..fd.params.1.min(f.m.len())];
    param_type(params, name).is_some_and(|t| ctx_type_in(f, t))
}

/// Whether the first argument of a lock call is the context or a guard itself: an identifier, with
/// `&`, `&mut` and `*` in front, and nothing after it (no field, method, call or path).
fn arg_is_ctx(f: &File, pos: usize, arg: &str) -> bool {
    let mut s = arg.trim();
    while let Some(t) = s
        .strip_prefix("&mut ")
        .or_else(|| s.strip_prefix('&'))
        .or_else(|| s.strip_prefix('*'))
        .map(str::trim_start)
    {
        s = t;
    }
    if s.is_empty() || !s.bytes().all(is_ident) {
        return false;
    }
    bound_ctx(f, pos, s, 0)
}

/// Whether an identifier looks like the command's context or a guard (the loose test of rule 4).
fn ctxish(w: &str) -> bool {
    cx_name(w) || w.contains("guard") || matches!(w, "g" | "locked" | "held")
}

type Uses = BTreeMap<String, Vec<String>>;

fn split_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut d = 0i32;
    let mut from = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => d += 1,
            '}' => d -= 1,
            ',' if d == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// One `use` tree under `prefix`, into the map of local name to full path.
fn use_tree(prefix: &[String], s: &str, out: &mut Uses) {
    let s = s.trim();
    if s.is_empty() {
        return;
    }
    if let Some(b) = s.find('{') {
        let mut pre = prefix.to_vec();
        pre.extend(
            s[..b]
                .split("::")
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty()),
        );
        let end = s.rfind('}').unwrap_or(s.len());
        for part in split_commas(&s[b + 1..end]) {
            use_tree(&pre, part, out);
        }
        return;
    }
    let toks: Vec<&str> = s.split_whitespace().collect();
    let (path, alias) = if toks.len() >= 3 && toks[toks.len() - 2] == "as" {
        (
            toks[..toks.len() - 2].join(""),
            Some(toks[toks.len() - 1].to_string()),
        )
    } else {
        (toks.join(""), None)
    };
    let mut segs = prefix.to_vec();
    segs.extend(
        path.split("::")
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty()),
    );
    if segs.last().map(String::as_str) == Some("*") {
        // a glob import: kept under a key no local name can have, `*` and the module path
        segs.pop();
        out.insert(format!("*{}", segs.join("::")), segs);
        return;
    }
    if segs.last().map(String::as_str) == Some("self") {
        segs.pop();
    }
    let Some(last) = segs.last().cloned() else {
        return;
    };
    let local = alias.unwrap_or(last);
    if local != "_" {
        out.insert(local, segs);
    }
}

/// The `use` items of a file (outside its test modules): local name to full path, with braces, `as`
/// renames and `self` resolved.
fn parse_uses(m: &str, spans: &[(usize, usize)]) -> Uses {
    let mut out = Uses::new();
    for p in find_word(m, "use") {
        let before = m[..p].trim_end();
        let ok = before.is_empty()
            || before.ends_with([';', '{', '}', ']', ')'])
            || before.ends_with("pub");
        if !ok || spans.iter().any(|(a, z)| p > *a && p < *z) {
            continue;
        }
        let Some(end) = m[p..].find(';') else {
            continue;
        };
        use_tree(&[], &m[p + 3..p + end], &mut out);
    }
    out
}

/// A call: `start` is the first segment of its path, `at` its name, `segs` the path with the first
/// segment resolved through the file's `use` items, `method` a call after a dot.
struct Call {
    start: usize,
    at: usize,
    segs: Vec<String>,
    method: bool,
    open: usize,
}

/// Whether `g` ends with the path `tail`.
fn ends(g: &[String], tail: &[&str]) -> bool {
    g.len() >= tail.len()
        && g[g.len() - tail.len()..]
            .iter()
            .zip(tail)
            .all(|(a, b)| a == b)
}

/// The names a glob import of the module `g` brings that rules 1, 2, 3 and 5 look for (only the
/// modules of the rules: `lock`, `lock::guards`, `lock::raw`, `plan`, `events`, `evidence`, `summary`,
/// `intents`, `state::fold`, `state::registry`, `store` and `statecache`: every module that owns a name of `RAW_LOADERS`).
fn glob_names(g: &[String]) -> Vec<String> {
    let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let locks: Vec<String> = DECIDING
        .iter()
        .chain(LEAVES.iter())
        .map(|s| s.to_string())
        .collect();
    if ends(g, &["lock", "raw"]) {
        let mut v = locks;
        v.extend(strs(&["workspace_shared", "intent_log_shared"]));
        v
    } else if ends(g, &["lock", "guards"]) {
        locks
    } else if ends(g, &["lock"]) {
        let mut v = locks;
        v.extend(strs(&["raw", "guards"]));
        v
    } else if ends(g, &["statecache"]) {
        strs(&["Cx"])
    } else if ends(g, &["intents"]) || ends(g, &["state", "registry"]) {
        // `intents::Registry::load`: the glob brings the type
        strs(&["Registry"])
    } else if ends(g, &["store"]) {
        // `Project::list_records`, `Project::scan_records`: the glob brings the type
        strs(&["Project"])
    } else {
        // the functions of this module that are raw loaders
        let split = RAW_LOADERS.iter().filter_map(|l| l.rsplit_once("::"));
        let is_here = |module: &str| {
            let path: Vec<&str> = module.split("::").collect();
            let last = path[path.len() - 1];
            // `Registry` is a type, which nothing is brought from by a glob.
            !last.starts_with(char::is_uppercase)
                && (ends(g, &path) || ends(g, &["super", last]) || ends(g, &["self", last]))
        };
        let here = split.filter(|(module, _)| is_here(module));
        here.map(|(_, name)| name.to_string()).collect()
    }
}

fn collect_calls(m: &str, uses: &Uses, defined: &BTreeSet<String>) -> Vec<Call> {
    let globs: Vec<&Vec<String>> = uses
        .iter()
        .filter(|(k, _)| k.starts_with('*'))
        .map(|(_, v)| v)
        .collect();
    let mut out = Vec::new();
    for (s, w) in idents(m) {
        let Some(open) = open_after(m, s + w.len()) else {
            continue;
        };
        if word_before(m, s) == "fn" {
            continue;
        }
        let before = m[..s].trim_end();
        let method = before.ends_with('.') && !before.ends_with("..");
        let mut segs = vec![w.to_string()];
        let mut start = s;
        if !method {
            while let Some(t) = m[..start].trim_end().strip_suffix("::") {
                let t = t.trim_end();
                let b = t.as_bytes();
                let mut i = t.len();
                while i > 0 && is_ident(b[i - 1]) {
                    i -= 1;
                }
                if i == t.len() {
                    break;
                }
                segs.insert(0, t[i..].to_string());
                start = i;
            }
            if let Some(full) = uses.get(&segs[0]) {
                let mut r = full.clone();
                r.extend(segs[1..].iter().cloned());
                segs = r;
            } else if !(segs.len() == 1 && defined.contains(&segs[0])) {
                // a glob import (`use crate::lock::*;`) of one of the modules of the rules
                if let Some(g) = globs
                    .iter()
                    .find(|g| glob_names(g).iter().any(|n| *n == segs[0]))
                {
                    let mut r = (*g).clone();
                    r.extend(segs.iter().cloned());
                    segs = r;
                }
            }
        }
        out.push(Call {
            start,
            at: s,
            segs,
            method,
            open,
        });
    }
    out
}

impl Call {
    fn name(&self) -> &str {
        self.segs.last().map(String::as_str).unwrap_or("")
    }
    /// The segment before the name.
    fn qual(&self) -> &str {
        if self.method || self.segs.len() < 2 {
            ""
        } else {
            &self.segs[self.segs.len() - 2]
        }
    }
}

struct File<'a> {
    rel: &'a str,
    text: &'a str,
    m: String,
    fns: Vec<FnDef>,
    spans: Vec<(usize, usize)>,
    calls: Vec<Call>,
    renamed: BTreeSet<String>,
}

impl<'a> File<'a> {
    fn new(rel: &'a str, text: &'a str) -> File<'a> {
        let m = mask(text);
        let fns = fns(&m);
        let spans = cfg_test_spans(&m);
        let defined: BTreeSet<String> = fns.iter().map(|f| f.name.clone()).collect();
        let uses = parse_uses(&m, &spans);
        let calls = collect_calls(&m, &uses, &defined);
        let renamed = renamed_ctx_types(&m, &spans, &uses);
        File {
            rel,
            text,
            m,
            fns,
            spans,
            calls,
            renamed,
        }
    }
    fn in_tests(&self, pos: usize) -> bool {
        self.spans.iter().any(|(a, z)| pos > *a && pos < *z)
    }
    fn fn_at(&self, pos: usize) -> Option<&FnDef> {
        enclosing(&self.fns, pos)
    }
    fn fn_name_at(&self, pos: usize) -> &str {
        self.fn_at(pos).map(|f| f.name.as_str()).unwrap_or("")
    }
    fn defines(&self, name: &str) -> bool {
        self.fns.iter().any(|f| f.name == name)
    }
    fn at(&self, pos: usize, what: &str) -> String {
        format!("{}:{}: {}", self.rel, line_of(self.text, pos), what)
    }
}

fn under(rel: &str, dir: &str) -> bool {
    rel.starts_with(dir)
}

/// Rule 1.
fn raw_loader_calls(f: &File, pend: &Pending, out: &mut Vec<String>) {
    if under(f.rel, "statecache/") || LOADER_FILES.contains(&f.rel) || pend.file(f.rel) {
        return;
    }
    // A loader that stands in the list under two paths is one problem at one call.
    let mut said = BTreeSet::new();
    for full in RAW_LOADERS {
        let segs: Vec<&str> = full.split("::").collect();
        let l = segs[segs.len() - 1];
        let q = segs[segs.len() - 2];
        let generic = matches!(l, "load" | "read");
        for c in f.calls.iter().filter(|c| c.name() == l) {
            let p = c.at;
            if f.in_tests(p) {
                continue;
            }
            let qualified = c.qual() == q;
            if generic && !qualified {
                continue;
            }
            if !qualified && f.defines(l) {
                // the file's own function of that name (a fold step), not the raw loader
                continue;
            }
            let name = f.fn_name_at(p);
            if LOADER_BODIES.contains(&(f.rel, name))
                || DISK_READERS.contains(&(f.rel, name))
                || pend.form(f.rel, name) || !said.insert(p) {
                continue;
            }
            out.push(f.at(
                p,
                &format!(
                    "raw loader `{full}` called below the command (fn `{name}`): ask the context"
                ),
            ));
        }
    }
}

/// Rule 8: a call of a pass-through to a raw loader outside its real call sites.
fn wrapper_calls(f: &File, out: &mut Vec<String>) {
    if under(f.rel, "statecache/") {
        return;
    }
    for c in &f.calls {
        let n = c.name();
        if !WRAPPER_SITES.iter().any(|(w, _, _)| *w == n) || f.in_tests(c.at) {
            continue;
        }
        let name = f.fn_name_at(c.at);
        if WRAPPER_SITES.contains(&(n, f.rel, name)) {
            continue;
        }
        out.push(f.at(
            c.at,
            &format!(
                "`{n}` (a pass-through to a raw loader) called outside its real call sites (fn `{name}`): ask the context"
            ),
        ));
    }
}

/// Rule 2.
fn cx_new_calls(f: &File, pend: &Pending, out: &mut Vec<String>) {
    if under(f.rel, "statecache/") || pend.file(f.rel) {
        return;
    }
    for c in &f.calls {
        let p = c.start;
        if !matches!(c.name(), "new" | "uncached") || c.qual() != "Cx" || f.in_tests(p) {
            continue;
        }
        let name = f.fn_name_at(p);
        if (f.rel == "cli.rs" && DISPATCH_FNS.contains(&name)) || pend.form(f.rel, name) {
            continue;
        }
        out.push(f.at(
            p,
            &format!(
                "`Cx::{}` outside the arms of `cli::dispatch` and the thin forms (fn `{name}`)",
                c.name()
            ),
        ));
    }
}

/// The calls of a lock function, by the path the file's `use` items resolve: (offset of the name, name,
/// offset of `(`). The name stands after `lock::` or `lock::guards::`.
fn lock_calls(f: &File) -> Vec<(usize, &'static str, usize, bool)> {
    let mut out = Vec::new();
    for c in &f.calls {
        if !matches!(c.qual(), "lock" | "guards") {
            continue;
        }
        if let Some(n) = DECIDING
            .iter()
            .chain(LEAVES.iter())
            .find(|n| **n == c.name())
        {
            out.push((c.at, *n, c.open, c.qual() == "guards"));
        }
    }
    out.sort();
    out
}

/// Rule 3.
fn bare_lock_calls(f: &File, pend: &Pending, out: &mut Vec<String>) {
    if under(f.rel, "lock/") || f.rel == "lock.rs" || pend.file(f.rel) {
        return;
    }
    for (p, n, open, guarded) in lock_calls(f) {
        if f.in_tests(p) {
            continue;
        }
        let name = f.fn_name_at(p);
        if pend.form(f.rel, name) {
            continue;
        }
        let args = call_args(&f.m, open);
        // every function of `lock::guards` takes `&mut Cx` and nothing derefs to `Project`, so the
        // compiler already proves its first argument is the context: no annotation is needed
        let ok = guarded
            || args
                .first()
                .map(|(a, z)| arg_is_ctx(f, p, &f.m[*a..*z]))
                .unwrap_or(false);
        if !ok {
            out.push(f.at(
                p,
                &format!(
                    "lock call `{n}` passes neither the context nor a guard bound as one, and `lock::{n}` takes `&Project`; a `lock::guards::{n}` call needs no annotation (fn `{name}`)"
                ),
            ));
        }
    }
}

/// The offsets of the lock takes of a function body: the lock functions and the takes through a guard.
fn takes_in(f: &File, body: (usize, usize)) -> Vec<usize> {
    let mut v: Vec<usize> = lock_calls(f)
        .into_iter()
        .map(|(p, _, _, _)| p)
        .filter(|p| *p > body.0 && *p < body.1)
        .collect();
    for n in DECIDING
        .iter()
        .chain(["tokens", "state_leaf", "main_note_file"].iter())
    {
        for p in find_word(&f.m[..body.1], n) {
            if p > body.0
                && f.m[..p].trim_end().ends_with('.')
                && open_after(&f.m, p + n.len()).is_some()
            {
                v.push(p);
            }
        }
    }
    v.sort();
    v
}

/// The end of the statement that holds `from`.
fn statement_end(m: &str, from: usize) -> usize {
    let b = m.as_bytes();
    let mut d = 0i32;
    let mut i = from;
    while i < b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => d += 1,
            b')' | b']' | b'}' => {
                d -= 1;
                if d < 0 {
                    return i;
                }
            }
            b';' if d == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

const COPIES: [&str; 3] = [".clone()", ".to_owned()", ".to_vec()"];

fn copy_in(s: &str) -> Option<usize> {
    COPIES.iter().filter_map(|c| s.find(c)).min()
}

/// The identifiers of the receiver that ends at the dot at `dot`: names, dots, `?` and balanced
/// argument lists, read backwards.
fn receiver_segments(m: &str, dot: usize) -> Vec<String> {
    let b = m.as_bytes();
    let mut i = dot;
    loop {
        while i > 0 && (is_ident(b[i - 1]) || b[i - 1] == b'.' || b[i - 1] == b'?') {
            i -= 1;
        }
        if i > 0 && b[i - 1] == b')' {
            let mut d = 0i32;
            let mut j = i;
            while j > 0 {
                j -= 1;
                match b[j] {
                    b')' => d += 1,
                    b'(' => {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if d != 0 {
                break;
            }
            i = j;
            continue;
        }
        break;
    }
    idents(&m[i..dot])
        .into_iter()
        .map(|(_, w)| w.to_string())
        .collect()
}

/// Rule 4.
fn copies_before_lock(f: &File, pend: &Pending, out: &mut Vec<String>) {
    if under(f.rel, "statecache/") || pend.file(f.rel) {
        return;
    }
    for fd in &f.fns {
        if fd.in_cfg_test || fd.is_test || pend.form(f.rel, &fd.name) {
            continue;
        }
        let takes = takes_in(f, fd.body);
        if takes.is_empty() {
            continue;
        }
        let last_take = *takes.last().unwrap();
        for a in ASKS {
            for p in find_word(&f.m[..fd.body.1], a) {
                if p <= fd.body.0 || !f.m[..p].trim_end().ends_with('.') {
                    continue;
                }
                let Some(open) = open_after(&f.m, p + a.len()) else {
                    continue;
                };
                // every segment of the receiver path, through fields, calls and chains
                let dot = f.m[..p].trim_end().len() - 1;
                if !receiver_segments(&f.m, dot).iter().any(|w| ctxish(w)) {
                    continue;
                }
                let close = close_of(&f.m, open).unwrap_or(open);
                let end = statement_end(&f.m, close + 1);
                // a copy in the same statement
                let mut copies = Vec::new();
                if let Some(c) = copy_in(&f.m[close + 1..end]) {
                    copies.push(close + 1 + c);
                }
                // a copy of the variable the statement binds
                let st = f.m[..p].rfind([';', '{', '}']).map(|x| x + 1).unwrap_or(0);
                let head = f.m[st..p].trim_start();
                if let Some(rest) = head.strip_prefix("let ") {
                    let rest = rest.trim_start().trim_start_matches("mut ").trim_start();
                    let var: String = rest
                        .bytes()
                        .take_while(|c| is_ident(*c))
                        .map(|c| c as char)
                        .collect();
                    if !var.is_empty() {
                        for q in find_word(&f.m[..fd.body.1], &var) {
                            if q <= end {
                                continue;
                            }
                            let tail = &f.m[q + var.len()..];
                            if COPIES.iter().any(|c| tail.starts_with(c)) {
                                copies.push(q);
                            }
                        }
                    }
                }
                for c in copies {
                    if last_take > c {
                        out.push(f.at(
                            c,
                            &format!(
                                "copy of the result of `{a}` in fn `{}`, which takes a lock after it",
                                fd.name
                            ),
                        ));
                    }
                }
            }
        }
    }
}

/// Rule 5.
fn raw_lock_calls(f: &File, out: &mut Vec<String>) {
    if under(f.rel, "events/")
        || under(f.rel, "statecache/")
        || under(f.rel, "lock/")
        || f.rel == "lock.rs"
    {
        return;
    }
    for c in &f.calls {
        if c.qual() != "raw" || f.in_tests(c.start) {
            continue;
        }
        let p = c.start;
        let name = c.name();
        let fname = f.fn_name_at(p);
        if RAW_CALLERS.contains(&(f.rel, fname)) {
            continue;
        }
        out.push(f.at(
            p,
            &format!(
                "`lock::raw::{name}` called outside `events/` and `statecache/` (fn `{fname}`)"
            ),
        ));
    }
}

/// Rule 6.
fn engine_lock_named(f: &File, out: &mut Vec<String>) {
    if under(f.rel, "lock/") || f.rel == "lock.rs" {
        return;
    }
    let mut from = 0;
    while let Some(i) = f.text[from..].find("engine.lock") {
        let at = from + i;
        from = at + 11;
        // the mask blanks string literals, so text still there is code (a field or method path named
        // `engine.lock`), not the file name: skip it
        if f.m.get(at..at + 11) == Some("engine.lock") || f.in_tests(at) {
            continue;
        }
        // a `const`, `static` or `let` that holds the literal itself, to be passed on later
        if at > 0 && f.text.as_bytes()[at - 1] == b'"' && f.text.get(at + 11..at + 12) == Some("\"")
        {
            let head = f.m[..at - 1].trim_end();
            if let Some(head) = head.strip_suffix('=') {
                let st = head.rfind([';', '{', '}']).map(|x| x + 1).unwrap_or(0);
                let words: Vec<&str> = head[st..].split_whitespace().collect();
                if words
                    .iter()
                    .any(|w| matches!(*w, "const" | "static" | "let"))
                {
                    out.push(f.at(
                        at,
                        "`engine.lock` held in a const, static or let outside `lock.rs`",
                    ));
                    continue;
                }
            }
        }
        // the innermost unclosed `(` before it
        let b = f.m.as_bytes();
        let mut d = 0i32;
        let mut i = at;
        let mut open = None;
        while i > 0 {
            i -= 1;
            match b[i] {
                b')' | b']' | b'}' => d += 1,
                b'(' => {
                    if d == 0 {
                        open = Some(i);
                        break;
                    }
                    d -= 1;
                }
                b'[' | b'{' => {
                    if d == 0 {
                        break;
                    }
                    d -= 1;
                }
                b';' if d == 0 => break,
                _ => {}
            }
        }
        let Some(open) = open else { continue };
        let callee = word_before(&f.m, open);
        if LOCK_OPENERS.contains(&callee) {
            out.push(f.at(
                at,
                &format!("`engine.lock` named in a call of `{callee}` outside `lock.rs`"),
            ));
        }
    }
}

/// Whether a path named by a `use` is a lock function, a function of `lock::raw`, a raw loader or the
/// context itself: the things the rules follow by name, which a re-export would carry under a name the
/// scan of another file cannot resolve.
fn guarded_path(segs: &[String]) -> bool {
    let last = segs.last().map(String::as_str).unwrap_or("");
    let in_lock = segs.iter().any(|s| s == "lock");
    if in_lock
        && (DECIDING.contains(&last)
            || LEAVES.contains(&last)
            || matches!(
                last,
                "raw" | "guards" | "workspace_shared" | "intent_log_shared"
            )
            || segs.iter().any(|s| s == "raw"))
    {
        return true;
    }
    if last == "Cx"
        || WRAPPER_SITES.iter().any(|(w, _, _)| *w == last)
        || !glob_names(segs).is_empty() {
        return true;
    }
    is_raw_loader(segs)
}

/// The path of a file as a module: `state/fold.rs` is `state::fold`.
fn module_path(rel: &str) -> String {
    rel.trim_end_matches(".rs").replace('/', "::")
}

fn is_raw_loader(segs: &[String]) -> bool {
    RAW_LOADERS.iter().any(|l| {
        let s: Vec<&str> = l.split("::").collect();
        segs.len() >= 2
            && segs[segs.len() - 1] == s[s.len() - 1]
            && segs[segs.len() - 2] == s[s.len() - 2]
    })
}

/// Rule 7: a `pub use` of a lock function, a raw loader or the context outside `lock.rs`, `lock/`,
/// `events/` and `statecache/` (a call through the re-export from another file would not be resolved). The file of a
/// loader's old path may hand it on under its own name, because the list of the loaders holds that path too.
fn reexports(f: &File, out: &mut Vec<String>) {
    if under(f.rel, "lock/")
        || under(f.rel, "events/")
        || under(f.rel, "statecache/")
        || matches!(f.rel, "lock.rs" | "statecache.rs")
    {
        return;
    }
    for p in find_word(&f.m, "use") {
        let before = f.m[..p].trim_end();
        let public = before.ends_with("pub")
            || (before.ends_with(')')
                && before
                    .rfind("pub(")
                    .is_some_and(|i| !before[i..].contains([';', '{', '}'])));
        if !public || f.in_tests(p) {
            continue;
        }
        let Some(end) = f.m[p..].find(';') else {
            continue;
        };
        let mut uses = Uses::new();
        use_tree(&[], &f.m[p + 3..p + end], &mut uses);
        for (local, segs) in uses {
            let old_path = format!("{}::{local}", module_path(f.rel));
            let is_door = segs.last() == Some(&local)
                && is_raw_loader(&segs)
                && RAW_LOADERS.contains(&old_path.as_str());
            if guarded_path(&segs) && !is_door {
                out.push(f.at(
                    p,
                    &format!(
                        "`pub use` of `{}` outside `lock.rs`, `events/` and `statecache/`: a call through the re-export is not seen by the scan",
                        segs.join("::")
                    ),
                ));
            }
        }
    }
}

fn check_file(rel: &str, text: &str, pend: &Pending) -> Vec<String> {
    let f = File::new(rel, text);
    let mut out = Vec::new();
    raw_loader_calls(&f, pend, &mut out);
    cx_new_calls(&f, pend, &mut out);
    wrapper_calls(&f, &mut out);
    bare_lock_calls(&f, pend, &mut out);
    copies_before_lock(&f, pend, &mut out);
    raw_lock_calls(&f, &mut out);
    engine_lock_named(&f, &mut out);
    reexports(&f, &mut out);
    out
}

fn src_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut ents: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    ents.sort();
    for p in ents {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

fn rel_of(p: &Path) -> String {
    p.strip_prefix(src_root())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// The lists of `tests/loader_pending/`, with the list of each file named by the file's name.
fn read_lists() -> (Pending, BTreeMap<String, String>, Vec<String>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/loader_pending");
    let mut ents: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    ents.sort();
    let lists: Vec<(String, String)> = ents
        .iter()
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().to_string(),
                fs::read_to_string(p).unwrap(),
            )
        })
        .collect();
    parse_lists(&lists, &src_root())
}

/// The check of the lists, on (file name, text) pairs and a source folder: a refusal for a list not named
/// `U-<n>.txt`, a file that is gone, a function that is gone and a file named in two lists.
fn parse_lists(
    lists: &[(String, String)],
    src: &Path,
) -> (Pending, BTreeMap<String, String>, Vec<String>) {
    let mut pend = Pending::default();
    let mut owner: BTreeMap<String, String> = BTreeMap::new();
    let mut problems = Vec::new();
    for (name, text) in lists {
        let unit = name.strip_suffix(".txt").unwrap_or("");
        let ok_name = unit
            .strip_prefix("U-")
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));
        if !ok_name {
            problems.push(format!(
                "loader_pending/{name}: a list is named `U-<n>.txt` by its unit"
            ));
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let (file, form) = match line.split_once("::") {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (line, None),
            };
            let where_ = format!("loader_pending/{name}:{}", i + 1);
            let path = src.join(file);
            if !path.is_file() {
                problems.push(format!(
                    "{where_}: `{file}` no longer exists under crates/bf/src"
                ));
                continue;
            }
            match form {
                None => {
                    if let Some(o) = owner.get(file) {
                        problems.push(format!("{where_}: `{file}` is also named in {o}"));
                    }
                    owner.insert(file.to_string(), name.clone());
                    pend.files.insert(file.to_string());
                }
                Some(fname) => {
                    let text = fs::read_to_string(&path).unwrap();
                    if !fns(&mask(&text)).iter().any(|f| f.name == fname) {
                        problems.push(format!(
                            "{where_}: `{file}` has no function `{fname}` any more"
                        ));
                        continue;
                    }
                    pend.forms.insert((file.to_string(), fname.to_string()));
                }
            }
        }
    }
    (pend, owner, problems)
}

#[test]
fn no_raw_loader_bare_lock_or_stale_copy_below_the_command() {
    let (pend, _, mut problems) = read_lists();
    let mut files = Vec::new();
    walk(&src_root(), &mut files);
    for p in files {
        let rel = rel_of(&p);
        let text = fs::read_to_string(&p).unwrap();
        problems.extend(check_file(&rel, &text, &pend));
    }
    assert!(
        problems.is_empty(),
        "{} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn every_pending_entry_names_a_file_or_form_that_exists() {
    let (_, _, problems) = read_lists();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_file_is_named_in_one_list_only() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/loader_pending");
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut twice = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        for line in fs::read_to_string(&p).unwrap().lines() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() || line.contains("::") {
                continue;
            }
            if let Some(o) = seen.insert(line.to_string(), name.clone()) {
                twice.push(format!("{line} in {o} and {name}"));
            }
        }
    }
    assert!(twice.is_empty(), "{}", twice.join("\n"));
}

/// A fresh source folder for a fixture, holding `a.rs` with one function `present`.
fn fixture_src(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("loader_call_sites_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.rs"), "fn present() {}\n").unwrap();
    fs::write(dir.join("b.rs"), "fn other() {}\n").unwrap();
    dir
}

fn list(name: &str, text: &str) -> (String, String) {
    (name.to_string(), text.to_string())
}

#[test]
fn a_pending_file_that_is_gone_fails_the_list_check() {
    let src = fixture_src("gone_file");
    let (_, _, problems) = parse_lists(&[list("U-1.txt", "# c\na.rs\ngone.rs\n")], &src);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("loader_pending/U-1.txt:3:"),
        "{problems:?}"
    );
    assert!(
        problems[0].contains("`gone.rs` no longer exists"),
        "{problems:?}"
    );
}

#[test]
fn a_pending_function_that_is_gone_fails_the_list_check() {
    let src = fixture_src("gone_fn");
    let (pend, _, problems) =
        parse_lists(&[list("U-2.txt", "a.rs::present\na.rs::vanished\n")], &src);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("loader_pending/U-2.txt:2:"),
        "{problems:?}"
    );
    assert!(
        problems[0].contains("no function `vanished`"),
        "{problems:?}"
    );
    assert!(pend.form("a.rs", "present") && !pend.form("a.rs", "vanished"));
}

#[test]
fn a_file_named_in_two_lists_fails_the_list_check() {
    let src = fixture_src("twice");
    let (_, _, problems) = parse_lists(
        &[list("U-1.txt", "a.rs\nb.rs\n"), list("U-2.txt", "b.rs\n")],
        &src,
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("loader_pending/U-2.txt:1:"),
        "{problems:?}"
    );
    assert!(
        problems[0].contains("`b.rs` is also named in U-1.txt"),
        "{problems:?}"
    );
}

#[test]
fn a_list_not_named_by_its_unit_fails_the_list_check() {
    let src = fixture_src("name");
    let (_, _, problems) = parse_lists(&[list("notes.txt", "a.rs\n")], &src);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("named `U-<n>.txt`"), "{problems:?}");
}

#[test]
fn good_lists_pass_the_list_check() {
    let src = fixture_src("good");
    let (pend, _, problems) = parse_lists(
        &[
            list("U-1.txt", "a.rs # c\n"),
            list("U-2.txt", "b.rs::other\n"),
        ],
        &src,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert!(pend.file("a.rs") && pend.form("b.rs", "other"));
}

fn pend_file(f: &str) -> Pending {
    let mut p = Pending::default();
    p.files.insert(f.to_string());
    p
}

fn pend_form(f: &str, n: &str) -> Pending {
    let mut p = Pending::default();
    p.forms.insert((f.to_string(), n.to_string()));
    p
}

fn bad(rel: &str, src: &str, pend: &Pending) -> Vec<String> {
    check_file(rel, src, pend)
}

#[test]
fn a_raw_loader_below_the_command_is_refused_with_file_and_line() {
    let src = "fn f(p: &Project) {\n    let s = events::replay(p);\n}\n";
    let r = bad("x.rs", src, &Pending::default());
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].starts_with("x.rs:2:"), "{r:?}");
    for call in [
        "evidence::load_receipts(p)",
        "Registry::load(p)",
        "summary::read_stored(p, a, b)",
        "events::load_log(p)",
        "load_workspace_log(p)",
    ] {
        let src = format!("fn f(p: &Project) {{\n    let s = {call};\n}}\n");
        assert_eq!(bad("x.rs", &src, &Pending::default()).len(), 1, "{call}");
    }
}

#[test]
fn a_raw_loader_is_allowed_in_its_own_places() {
    let src = "fn f(p: &Project) {\n    let s = events::replay(p);\n}\n";
    assert!(bad("statecache/loaded.rs", src, &Pending::default()).is_empty());
    assert!(bad("state/memo.rs", src, &Pending::default()).is_empty());
    assert!(bad("x.rs", src, &pend_file("x.rs")).is_empty());
    assert!(bad("x.rs", src, &pend_form("x.rs", "f")).is_empty());
    assert!(bad("x.rs", src, &pend_form("x.rs", "g")).len() == 1);
    let body = "pub fn replay(p: &Project) {\n    let s = load_log(p);\n}\n";
    assert!(bad("state/fold.rs", body, &Pending::default()).is_empty());
    let in_comment = "fn f() {\n    // events::replay(p)\n    let s = \"evidence::load_receipts(p)\";\n}\n";
    assert!(bad("x.rs", in_comment, &Pending::default()).is_empty());
    let test_mod = "#[cfg(test)]\nmod t {\n    fn f(p: &Project) { events::replay(p); }\n}\n";
    assert!(bad("x.rs", test_mod, &Pending::default()).is_empty());
}

#[test]
fn a_files_own_fold_step_of_a_loaders_name_is_not_the_loader() {
    let src = "fn replay(st: &mut S, e: &E) {}\nfn run(st: &mut S) {\n    replay(st, e);\n}\n";
    assert!(bad("scope/order.rs", src, &Pending::default()).is_empty());
    let qualified = "fn replay(st: &mut S) {}\nfn run(p: &Project) {\n    events::replay(p);\n}\n";
    assert_eq!(
        bad("scope/order.rs", qualified, &Pending::default()).len(),
        1
    );
}

#[test]
fn a_reader_of_a_log_as_it_lies_there_is_let_off_the_raw_read_alone() {
    let none = Pending::default();
    let (file, name) = DISK_READERS[0];
    let with = |line: &str| format!("fn {name}(p: &Project) {{\n    {line}\n}}\n");
    assert!(bad(file, &with("let l = load_log(p);"), &none).is_empty());
    for line in ["let c = Cx::new(p);", "let _l = lock::engine(p, \"x\");", "let _l = lock::raw::workspace(p, \"x\");"] {
        assert_eq!(bad(file, &with(line), &none).len(), 1, "{line}");
    }
    for (file, name) in DISK_READERS {
        let text = fs::read_to_string(src_root().join(file)).unwrap();
        assert!(fns(&mask(&text)).iter().any(|f| f.name == name), "{file} has no `{name}`");
    }
}

#[test]
fn a_cx_new_outside_the_dispatch_and_the_thin_forms_is_refused() {
    let src = "fn f(p: &Project) {\n    let mut cx = Cx::new(p);\n}\n";
    assert_eq!(bad("x.rs", src, &Pending::default()).len(), 1);
    assert!(bad("x.rs", src, &pend_form("x.rs", "f")).is_empty());
    let disp = "fn dispatch(a: &Args) {\n    let mut cx = Cx::new(p);\n}\n";
    assert!(bad("cli.rs", disp, &Pending::default()).is_empty());
    assert_eq!(bad("other.rs", disp, &Pending::default()).len(), 1);
    assert!(bad("statecache/loaded.rs", src, &Pending::default()).is_empty());
}

#[test]
fn a_cx_uncached_outside_the_thin_forms_is_refused() {
    let src = "fn f(p: &Project) {\n    let mut cx = Cx::uncached(p);\n}\n";
    let r = bad("x.rs", src, &Pending::default());
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].contains("Cx::uncached"), "{r:?}");
    assert!(bad("x.rs", src, &pend_form("x.rs", "f")).is_empty());
    assert_eq!(bad("x.rs", src, &pend_form("x.rs", "g")).len(), 1);
    assert!(bad("x.rs", src, &pend_file("x.rs")).is_empty());
    assert!(bad("statecache/loaded.rs", src, &Pending::default()).is_empty());
    let disp = "fn dispatch(a: &Args) {\n    let mut cx = Cx::uncached(p);\n}\n";
    assert!(bad("cli.rs", disp, &Pending::default()).is_empty());
    assert_eq!(bad("other.rs", disp, &Pending::default()).len(), 1);
}

#[test]
fn a_pass_through_to_a_raw_loader_is_refused_outside_its_real_call_sites() {
    let none = Pending::default();
    for (name, arg) in [
        ("replay_of_intent", "q"),
        ("plan_for_replay", "p"),
        ("log_whole", "p"),
    ] {
        let call = format!("crate::statecache::loaded::{name}({arg})");
        let src = format!("fn stray(p: &Project) {{\n    let s = {call};\n}}\n");
        // an unlisted function, in a listed file or not, is refused
        for rel in ["x.rs", "summary.rs", "events.rs", "events/head.rs", "decisions.rs"] {
            let r = bad(rel, &src, &none);
            assert_eq!(r.len(), 1, "{name} in {rel}: {r:?}");
            assert!(r[0].contains(name), "{r:?}");
        }
        // a pending file or form is no exemption for it
        assert_eq!(bad("x.rs", &src, &pend_file("x.rs")).len(), 1, "{name}");
        // a bare call after a `use` is the same call
        let used = format!("use crate::statecache::loaded::{name};\nfn stray(p: &Project) {{\n    let s = {name}({arg});\n}}\n");
        assert_eq!(bad("x.rs", &used, &none).len(), 1, "{name}: bare");
        // statecache/ holds the definitions and is left alone
        assert!(bad("statecache/loaded.rs", &src, &none).is_empty());
        // the real call sites are accepted
        for (w, rel, func) in WRAPPER_SITES {
            let ok = format!("fn {func}(p: &Project) {{\n    let s = {call};\n}}\n");
            assert_eq!(
                bad(rel, &ok, &none).is_empty(),
                w == name,
                "{name} in {rel}::{func}"
            );
        }
    }
    // a `pub use` of one is refused like the loaders'
    let r = bad("x.rs", "pub use crate::statecache::loaded::log_whole;\n", &none);
    assert_eq!(r.len(), 1, "{r:?}");
}

#[test]
fn a_lock_call_that_passes_no_context_or_guard_is_refused() {
    for n in [
        "rotation",
        "engine",
        "workspace",
        "intent_log",
        "state_leaf",
        "main_note_file",
        "tokens",
        "unit_report",
        "turn",
        "repo",
    ] {
        let bare = format!("fn f(p: &Project) {{\n    let _l = lock::{n}(p, \"x\");\n}}\n");
        let r = bad("x.rs", &bare, &Pending::default());
        assert_eq!(r.len(), 1, "{n}: {r:?}");
        assert!(r[0].starts_with("x.rs:2:"), "{r:?}");
        let ok = format!("fn f(cx: &mut Cx) {{\n    let _l = lock::guards::{n}(cx, \"x\");\n}}\n");
        assert!(bad("x.rs", &ok, &Pending::default()).is_empty(), "{n}");
        let ok2 = format!("fn f(cx: &mut Cx) {{\n    let _l = lock::{n}(&mut cx, \"x\");\n}}\n");
        assert!(bad("x.rs", &ok2, &Pending::default()).is_empty(), "{n}");
    }
    let bare = "fn f(p: &Project) {\n    let _l = lock::engine(p, \"x\");\n}\n";
    assert!(bad("x.rs", bare, &pend_file("x.rs")).is_empty());
    assert!(bad("x.rs", bare, &pend_form("x.rs", "f")).is_empty());
    assert!(bad("lock.rs", bare, &Pending::default()).is_empty());
    assert!(bad("lock/guards.rs", bare, &Pending::default()).is_empty());
}

#[test]
fn a_copy_of_an_ask_in_a_function_that_locks_after_it_is_refused() {
    let same = "fn f(cx: &mut Cx) {\n    let s = cx.state()?.clone();\n    let _l = lock::engine(cx, \"x\");\n}\n";
    let r = bad("x.rs", same, &Pending::default());
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].starts_with("x.rs:2:"), "{r:?}");
    let var = "fn f(cx: &mut Cx) {\n    let recs = cx.records(None)?;\n    let keep = recs.to_vec();\n    let _l = lock::workspace(cx, \"x\");\n}\n";
    assert_eq!(bad("x.rs", var, &Pending::default()).len(), 1);
    let via_guard = "fn f(cx: &mut Cx) {\n    let mut g = lock::engine(cx, \"x\")?;\n    let s = g.state()?.clone();\n    let _w = g.workspace(\"y\")?;\n}\n";
    assert_eq!(bad("x.rs", via_guard, &Pending::default()).len(), 1);
    // a copy in a function that takes no lock, or before no lock, is harmless
    let none = "fn f(cx: &mut Cx) {\n    let s = cx.state()?.clone();\n}\n";
    assert!(bad("x.rs", none, &Pending::default()).is_empty());
    let after = "fn f(cx: &mut Cx) {\n    let _l = lock::engine(cx, \"x\");\n    let s = cx.state()?.clone();\n}\n";
    assert!(bad("x.rs", after, &Pending::default()).is_empty());
    // an ask with no copy
    let plain = "fn f(cx: &mut Cx) {\n    let s = cx.state()?;\n    let n = s.len();\n    let _l = lock::engine(cx, \"x\");\n}\n";
    assert!(bad("x.rs", plain, &Pending::default()).is_empty());
    assert!(bad("statecache/loaded.rs", same, &Pending::default()).is_empty());
    assert!(bad("x.rs", same, &pend_file("x.rs")).is_empty());
}

#[test]
fn a_lock_raw_call_outside_events_and_statecache_is_refused() {
    let src = "fn f(p: &Project) {\n    let _l = lock::raw::workspace(p, \"x\");\n}\n";
    assert_eq!(bad("x.rs", src, &Pending::default()).len(), 1);
    assert_eq!(bad("x.rs", src, &pend_file("x.rs")).len(), 1);
    assert!(bad("events/head.rs", src, &Pending::default()).is_empty());
    assert!(bad("statecache/loaded.rs", src, &Pending::default()).is_empty());
    let mc =
        "pub fn mark_conductor(p: &Project) {\n    let _l = raw::main_note_file(p, \"x\");\n}\n";
    assert!(bad("session/marks.rs", mc, &Pending::default()).is_empty());
    assert_eq!(bad("session.rs", mc, &Pending::default()).len(), 1);
    let wg = "pub fn write_guard(&self) {\n    let _l = lock::raw::workspace(p, \"x\");\n}\n";
    assert!(bad("guardtable.rs", wg, &Pending::default()).is_empty());
}

#[test]
fn engine_lock_named_in_a_lock_call_outside_lock_rs_is_refused() {
    let src =
        "fn f(p: &Project) {\n    let _l = take_at(p.dir().join(\"engine.lock\"), \"x\", 1);\n}\n";
    let r = bad("x.rs", src, &Pending::default());
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(r[0].starts_with("x.rs:2:"), "{r:?}");
    assert!(bad("lock.rs", src, &Pending::default()).is_empty());
    let msg = "fn f() {\n    let m = t(\"refusal: engine.lock is held\");\n}\n";
    assert!(bad("x.rs", msg, &Pending::default()).is_empty());
    let list = "const L: [&str; 1] = [\"engine.lock\"];\n";
    assert!(bad("guard.rs", list, &Pending::default()).is_empty());
    let comment = "fn f() {\n    // take_at(\"engine.lock\")\n}\n";
    assert!(bad("x.rs", comment, &Pending::default()).is_empty());
}

#[test]
fn a_lock_call_whose_first_argument_only_mentions_the_context_is_refused() {
    for arg in [
        "cx.p()",
        "g.project()",
        "&mut cx.inner",
        "guardian",
        "guard_table",
        "my_guards",
        "foo(cx)",
        "cx_table.p()",
        "p",
        "&cx.project",
    ] {
        for n in ["engine", "workspace", "intent_log", "turn"] {
            let src = format!(
                "fn f(cx: &mut Cx, g: &mut Locked) {{\n    let _l = lock::{n}({arg}, \"x\");\n}}\n"
            );
            assert_eq!(
                bad("x.rs", &src, &Pending::default()).len(),
                1,
                "{n}({arg})"
            );
        }
    }
    for arg in [
        "cx",
        "&mut cx",
        "&mut *cx",
        "&cx",
        "g",
        "&mut g",
        "&mut **g",
        "guard",
        "turn_guard",
    ] {
        // (the source text carries the bindings of `guard` and `turn_guard`: a name counts by its binding)
        let src = format!(
            "fn f(cx: &mut Cx, g: &mut Locked, guard: &mut Locked, turn_guard: &mut Locked<'_, Step>) {{\n    let _l = lock::engine({arg}, \"x\");\n}}\n"
        );
        assert!(bad("x.rs", &src, &Pending::default()).is_empty(), "{arg}");
    }
    // a guard bound by a lock call, or a parameter typed as a guard, is a guard itself
    let bound = "fn f(cx: &mut Cx) {\n    let mut gd = lock::engine(&mut cx, \"x\")?;\n    let _w = lock::workspace(&mut gd, \"y\");\n}\n";
    assert!(bad("x.rs", bound, &Pending::default()).is_empty());
    let param = "fn f(held_lock: &mut Locked<Engine>) {\n    let _w = lock::workspace(held_lock, \"y\");\n}\n";
    assert!(bad("x.rs", param, &Pending::default()).is_empty());
    let unbound = "fn f(p: &Project) {\n    let gd = p.thing();\n    let _w = lock::workspace(gd, \"y\");\n}\n";
    assert_eq!(bad("x.rs", unbound, &Pending::default()).len(), 1);
}

#[test]
fn a_guards_call_needs_no_annotation_but_a_plain_lock_call_does() {
    let none = Pending::default();
    let shapes = [
        "fn f(p: &Project) {\n    run(p, |cx| CALL);\n}\n",
        "fn f(o: Option<&mut Cx>) {\n    if let Some(cx) = o {\n        CALL;\n    }\n}\n",
        "fn f(s: &mut S) {\n    CALL;\n}\n",
        "fn f(s: &mut S) {\n    let cx = &mut s.cx;\n    CALL;\n}\n",
    ];
    for shape in shapes {
        let arg =
            if shape.contains("&mut s.cx;") || shape.contains("Some(cx)") || shape.contains("|cx|")
            {
                "cx"
            } else {
                "&mut s.cx"
            };
        let g = shape.replace("CALL", &format!("lock::guards::engine({arg}, \"x\")"));
        let r = bad("x.rs", &g, &none);
        assert!(r.is_empty(), "{g}: {r:?}");
        let imp = format!(
            "use crate::lock::guards::*;\n{}",
            shape.replace("CALL", &format!("engine({arg}, \"x\")"))
        );
        assert!(bad("x.rs", &imp, &none).is_empty(), "{imp}");
        let plain = shape.replace("CALL", &format!("lock::engine({arg}, \"x\")"));
        assert_eq!(bad("x.rs", &plain, &none).len(), 1, "{plain}");
    }
    // a guards call is accepted whatever the first argument is written as; the plain call is not
    let any = "fn f(p: &Project) {\n    let _l = lock::guards::engine(p, \"x\");\n}\n";
    assert!(bad("x.rs", any, &none).is_empty());
}

#[test]
fn a_name_counts_as_the_context_or_a_guard_only_by_its_binding() {
    let none = Pending::default();
    // a context or guard name that is a Project, or not bound at all, is a bare lock
    for src in [
        "fn f(cx: &Project) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: Project) {\n    let _l = lock::engine(&cx, \"x\");\n}\n",
        "fn f(cx: &mut Project) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let cx = p;\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let cx = &p;\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let cx = cx.p();\n    let _l = lock::workspace(&cx, \"x\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let cx = cx.p();\n    let _l = lock::workspace(cx, \"x\");\n}\n",
        "fn f(g: &mut Locked<Engine>) {\n    let g = g.project();\n    let _l = lock::workspace(g, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let guard = p.project();\n    let _l = lock::workspace(guard, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let _l = lock::engine(held, \"x\");\n}\n",
        "fn f(p: &Project, cx: &Project) {\n    let _l = lock::turn(cx, \"x\");\n}\n",
        "fn f(p: &Project) {\n    let tail_guard = Project::at(p);\n    let _l = lock::engine(tail_guard, \"x\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let cx: &Project = other();\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: &Project) {\n    let cx = lock::engine(cx, \"x\")?;\n}\n",
        "fn f(p: &Project) {\n    if let Some(g) = other(p) {\n        let _l = lock::engine(g, \"x\");\n    }\n}\n",
    ] {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
    }
    // a context or guard bound the way the engine's code binds it
    for src in [
        "fn f(cx: &mut Cx) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: &Cx) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: Cx) {\n    let _l = lock::engine(&mut cx, \"x\");\n}\n",
        "fn f(p: &Project, cx: &mut crate::statecache::Cx) {\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(g: &mut Locked<'_, Engine>) {\n    let _l = lock::workspace(g, \"x\");\n}\n",
        "fn f(a: u8, g: &mut Locked<'a, Engine>, b: u8) {\n    let _l = lock::workspace(g, \"x\");\n}\n",
        "fn f(g: &mut guards::Locked<Engine>) {\n    let _l = lock::workspace(g, \"x\");\n}\n",
        "fn f(held: &mut Held<'_>) {\n    let _l = lock::state_leaf(held, \"a\", \"x\");\n}\n",
        "fn f(h: &mut HeldIn<'_, Engine>) {\n    let _l = lock::tokens(h);\n}\n",
        "fn f(h: &mut LeafIn<'_, Engine>) {\n    let _l = lock::tokens(h);\n}\n",
        "fn f(guard: &mut GuardOf<Engine>) {\n    let _l = lock::workspace(guard, \"x\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let cx = &mut *cx;\n    let _l = lock::engine(cx, \"x\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let mut g = lock::engine(cx, \"x\")?;\n    let mut g = &mut g;\n    let _l = lock::workspace(g, \"y\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let mut g = lock::guards::engine(cx, \"x\")?;\n    let _l = lock::workspace(&mut g, \"y\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let mut g = lock::turn(cx, \"k\")?;\n    let mut w = g.workspace(\"y\")?;\n    let _l = lock::intent_log(&mut w, \"y\");\n}\n",
        "fn f(cx: &mut Cx) {\n    let Some(mut t) = lock::turn(cx, \"k\")? else { return };\n    let _l = lock::engine(&mut t, \"y\");\n}\n",
        "fn f(cx: &mut Cx) {\n    if let Some(mut t) = lock::turn(cx, \"k\")? {\n        let _l = lock::engine(&mut t, \"y\");\n    }\n}\n",
        "fn f(cx: &mut Cx) {\n    let mut x: Locked<Engine> = other()?;\n    let _l = lock::workspace(&mut x, \"y\");\n}\n",
    ] {
        let r = bad("x.rs", src, &none);
        assert!(r.is_empty(), "{src}: {r:?}");
    }
    // a context built by `Cx::new` in the arm of the dispatch, bound by a `let`
    let arm = "fn dispatch(p: &Project) {\n    let mut cx = Cx::new(p);\n    let _l = lock::engine(&mut cx, \"x\");\n}\n";
    assert!(bad("cli.rs", arm, &none).is_empty());
    let arm_p = "fn dispatch(p: &Project) {\n    let mut cx = Cx::new(p).p();\n    let _l = lock::engine(&mut cx, \"x\");\n}\n";
    assert_eq!(bad("cli.rs", arm_p, &none).len(), 1);
    // the nearest binding counts: a shadow by a Project takes the context away
    let shadow = "fn f(cx: &mut Cx, p: &Project) {\n    let cx = p;\n    let _l = lock::engine(cx, \"x\");\n}\n";
    assert_eq!(bad("x.rs", shadow, &none).len(), 1);
    let before = "fn f(cx: &mut Cx, p: &Project) {\n    let _l = lock::engine(cx, \"x\");\n    let cx = p;\n}\n";
    assert!(bad("x.rs", before, &none).is_empty());
    // the binding of another function does not count
    let other =
        "fn g(cx: &mut Cx) {}\nfn f(p: &Project) {\n    let _l = lock::engine(cx, \"x\");\n}\n";
    assert_eq!(bad("x.rs", other, &none).len(), 1);
}

#[test]
fn a_glob_import_of_a_module_of_the_rules_counts_its_names_as_imported() {
    let none = Pending::default();
    let cases = [
        "use crate::lock::*;\nfn f(p: &Project) {\n    let _l = engine(p, \"x\");\n}\n",
        "use crate::lock::*;\nfn f(p: &Project) {\n    let _l = workspace(p, \"x\");\n}\n",
        "use crate::lock::*;\nfn f(p: &Project) {\n    let _l = raw::workspace(p, \"x\");\n}\n",
        "use crate::lock::*;\nfn f(p: &Project) {\n    let _l = rotation(p, \"x\");\n}\n",
        "use crate::lock::*;\nfn f(p: &Project) {\n    let _l = tokens(p, \"x\");\n}\n",
        "use crate::lock::raw::*;\nfn f(p: &Project) {\n    let _l = workspace(p, \"x\");\n}\n",
        "use crate::lock::raw::*;\nfn f(p: &Project) {\n    let _l = intent_log_shared(p, \"x\");\n}\n",
        "use crate::evidence::*;\nfn f(p: &Project) {\n    let _s = load_receipts(p);\n}\n",
        "use crate::events::*;\nfn f(p: &Project) {\n    let _s = replay(p);\n}\n",
        "use crate::events::*;\nfn f(p: &Project) {\n    let _s = require_chain(p);\n}\n",
        "use crate::statecache::*;\nfn f(p: &Project) {\n    let _c = Cx::new(p);\n}\n",
        "use crate::lock::{*, raw as r};\nfn f(p: &Project) {\n    let _l = engine(p, \"x\");\n}\n",
    ];
    for src in cases {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
        assert!(r[0].starts_with("x.rs:3:"), "{r:?}");
    }
    // the same names are allowed where the qualified calls are
    let imp = "use crate::evidence::*;\nfn f(p: &Project) {\n    let _s = load_receipts(p);\n}\n";
    assert!(bad("statecache/loaded.rs", imp, &none).is_empty());
    assert!(bad("x.rs", imp, &pend_file("x.rs")).is_empty());
    assert!(bad("x.rs", imp, &pend_form("x.rs", "f")).is_empty());
    // a glob that brings the context is fine, and a glob of another module or a local function of the
    // same name is left alone
    let ok = "use crate::lock::*;\nfn f(cx: &mut Cx) {\n    let _l = engine(cx, \"x\");\n}\n";
    assert!(bad("x.rs", ok, &none).is_empty());
    let other = "use crate::other::*;\nfn f(p: &Project) {\n    engine(p, \"x\");\n    let _s = load(p);\n}\n";
    assert!(bad("x.rs", other, &none).is_empty());
    let own =
        "use crate::evidence::*;\nfn load_receipts(p: &Project) {}\nfn f(p: &Project) {\n    load_receipts(p);\n}\n";
    assert!(bad("x.rs", own, &none).is_empty());
    let own_lock =
        "use crate::lock::*;\nfn engine(p: &Project) {}\nfn f(p: &Project) {\n    engine(p);\n}\n";
    assert!(bad("x.rs", own_lock, &none).is_empty());
}

#[test]
fn a_pub_use_of_a_lock_function_a_raw_loader_or_the_context_is_refused_outside_its_places() {
    let none = Pending::default();
    for src in [
        "pub use crate::lock::engine as take;\n",
        "pub use crate::lock::{workspace, Holder};\n",
        "pub(crate) use crate::lock::raw::workspace;\n",
        "pub use crate::lock::raw::*;\n",
        "pub use crate::lock::*;\n",
        "pub use crate::lock::guards::engine;\n",
        "pub use crate::evidence::load_receipts;\n",
        "pub use crate::evidence::*;\n",
        "pub use crate::events::{replay, Event};\n",
        "pub use crate::events::replay as rp;\n",
        "pub use crate::statecache::Cx as C;\n",
        "pub use crate::statecache::*;\n",
    ] {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
        assert!(r[0].starts_with("x.rs:1:"), "{r:?}");
        // the places of the lock, the log and the cache
        assert!(bad("lock.rs", src, &none).is_empty(), "{src}");
        assert!(bad("lock/guards.rs", src, &none).is_empty(), "{src}");
        assert!(bad("statecache/loaded.rs", src, &none).is_empty(), "{src}");
        assert!(bad("events/head.rs", src, &none).is_empty(), "{src}");
    }
    // a private use, and a re-export of something else, is left alone
    for src in [
        "use crate::lock::engine;\n",
        "pub use crate::checks::{kind_records, REVIEW_KINDS};\n",
        "pub use head::{update_head_by, accept_head};\n",
        "pub use crate::lock::Holder;\n",
    ] {
        assert!(bad("x.rs", src, &none).is_empty(), "{src}");
    }
}

#[test]
fn imported_and_renamed_names_are_caught_like_qualified_ones() {
    let none = Pending::default();
    let cases = [
        // rule 3: an imported lock function
        "use crate::lock::engine;\nfn f(p: &Project) {\n    let _l = engine(p, \"x\");\n}\n",
        "use crate::lock::{self, workspace as ws};\nfn f(p: &Project) {\n    let _l = ws(p, \"x\");\n}\n",
        "use crate::lock as l;\nfn f(p: &Project) {\n    let _l = l::intent_log(p, \"x\");\n}\n",
        // rule 5: an imported lock::raw function
        "use crate::lock::raw::workspace;\nfn f(p: &Project) {\n    let _l = workspace(p, \"x\");\n}\n",
        "use crate::lock::raw as r;\nfn f(p: &Project) {\n    let _l = r::workspace(p, \"x\");\n}\n",
        "use crate::lock::{raw, engine};\nfn f(p: &Project) {\n    let _l = raw::engine(p, \"x\");\n}\n",
        // rule 1: imported or renamed raw loaders
        "use crate::evidence::{self, load_receipts};\nfn f(p: &Project) {\n    let _s = load_receipts(p);\n}\n",
        "use crate::evidence as pl;\nfn f(p: &Project) {\n    let _s = pl::load_receipts(p);\n}\n",
        "use crate::events::replay as rp;\nfn f(p: &Project) {\n    let _s = rp(p);\n}\n",
        "use crate::events::{replay, Event};\nfn f(p: &Project) {\n    let _s = replay(p);\n}\n",
        "use crate::standing::summary::{self as sm};\nfn f(p: &Project) {\n    let _s = sm::read_stored(p, a, b);\n}\n",
        "use crate::intents::Registry as Reg;\nfn f(p: &Project) {\n    let _s = Reg::load(p);\n}\n",
        "use crate::evidence::load_receipts as lr;\nfn f(p: &Project) {\n    let _s = lr(p);\n}\n",
        // rule 2: a renamed context
        "use crate::statecache::Cx as C;\nfn f(p: &Project) {\n    let _c = C::new(p);\n}\n",
        "use crate::statecache::{Cx as C2};\nfn f(p: &Project) {\n    let _c = C2::new(p);\n}\n",
    ];
    for src in cases {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
        assert!(r[0].contains(":3:") || r[0].contains(":2:"), "{r:?}");
    }
    // a public import is the same call, and its re-export is refused as well (rule 7): two lines
    let public = "pub(crate) use crate::evidence::load_receipts as lr;\nfn f(p: &Project) {\n    let _s = lr(p);\n}\n";
    assert_eq!(bad("x.rs", public, &none).len(), 2);
    // the same imports are allowed in the places the plain calls are allowed
    let imp = "use crate::evidence::load_receipts;\nfn f(p: &Project) {\n    let _s = load_receipts(p);\n}\n";
    assert!(bad("statecache/loaded.rs", imp, &none).is_empty());
    assert!(bad("x.rs", imp, &pend_file("x.rs")).is_empty());
    assert!(bad("x.rs", imp, &pend_form("x.rs", "f")).is_empty());
    // an import that is no loader, no lock and no context is left alone
    let fine = "use std::fs::read;\nuse crate::other::engine;\nfn f(p: &Project) {\n    let _s = read(p);\n    engine(p);\n}\n";
    assert!(bad("x.rs", fine, &none).is_empty());
    // an imported lock function that takes the context is fine
    let ok =
        "use crate::lock::engine;\nfn f(cx: &mut Cx) {\n    let _l = engine(&mut cx, \"x\");\n}\n";
    assert!(bad("x.rs", ok, &none).is_empty());
}

#[test]
fn a_copy_of_an_ask_reached_through_a_field_or_a_chain_is_refused() {
    for ask in [
        "self.cx.state()?.clone()",
        "self.guard.state()?.clone()",
        "self.inner.cx.plan()?.to_vec()",
        "self.cx().state()?.clone()",
        "ctx.cx.registry()?.to_owned()",
    ] {
        let src = format!("fn f(&mut self, cx: &mut Cx) {{\n    let s = {ask};\n    let _l = lock::engine(cx, \"x\");\n}}\n");
        assert_eq!(bad("x.rs", &src, &Pending::default()).len(), 1, "{ask}");
    }
    let var = "fn f(&mut self, cx: &mut Cx) {\n    let s = self.cx.state()?;\n    let k = s.clone();\n    let _l = lock::engine(cx, \"x\");\n}\n";
    assert_eq!(bad("x.rs", var, &Pending::default()).len(), 1);
    // an ask of something that is not a context is no ask of the context
    let other = "fn f(&mut self, cx: &mut Cx) {\n    let s = self.table.state()?.clone();\n    let _l = lock::engine(cx, \"x\");\n}\n";
    assert!(bad("x.rs", other, &Pending::default()).is_empty());
}

#[test]
fn a_const_or_let_holding_engine_lock_is_refused_outside_lock_rs() {
    for src in [
        "const NAME: &str = \"engine.lock\";\n",
        "static NAME: &str = \"engine.lock\";\n",
        "pub(crate) const NAME: &str = \"engine.lock\";\n",
        "fn f() {\n    let n = \"engine.lock\";\n}\n",
    ] {
        assert_eq!(bad("x.rs", src, &Pending::default()).len(), 1, "{src}");
        assert!(bad("lock.rs", src, &Pending::default()).is_empty());
    }
    // a refusal text and a list of names are no holder
    let msg = "fn f() {\n    let m = t(\"engine.lock is held\");\n}\n";
    assert!(bad("x.rs", msg, &Pending::default()).is_empty());
    let list = "const L: [&str; 2] = [\"engine.lock\", \"x\"];\n";
    assert!(bad("x.rs", list, &Pending::default()).is_empty());
}

#[test]
fn a_raw_loader_is_known_at_the_path_where_it_lies_too() {
    let none = Pending::default();
    for l in RAW_LOADERS.iter().filter(|l| l.split("::").count() > 2 && !l.contains("Registry")) {
        let (module, name) = l.rsplit_once("::").unwrap();
        let last = module.rsplit("::").next().unwrap();
        let own = format!("fn {name}(st: &mut S) {{}}\n");
        for src in [
            // a plain path, also in a file with a function of that name, an import, a new name and a glob
            format!("fn f(p: &Project) {{\n    let s = crate::{l}(p);\n}}\n"),
            format!("{own}fn f(p: &Project) {{\n    let s = crate::{l}(p);\n}}\n"),
            format!("use crate::{module};\nfn f(p: &Project) {{\n    let s = {}::{name}(p);\n}}\n", last),
            format!("use crate::{l} as r;\nfn f(p: &Project) {{\n    let s = r(p);\n}}\n"),
            format!("use crate::{module}::*;\nfn f(p: &Project) {{\n    let s = {name}(p);\n}}\n"),
            format!("use super::{}::*;\nfn f(p: &Project) {{\n    let s = {name}(p);\n}}\n", last),
            // handed on
            format!("pub use crate::{l};\n"),
            format!("pub use crate::{l} as r;\n"),
            format!("pub(crate) use crate::{module}::{{{name}, Fold}};\n"),
            format!("pub use crate::{module}::*;\n"),
        ] {
            let r = bad("x.rs", &src, &none);
            assert_eq!(r.len(), 1, "{src}: {r:?}");
        }
        // The file of its old path hands it on, under its own name and by name.
        let is_old = |o: &&&str| **o != *l && o.ends_with(&format!("::{name}"));
        let Some(old) = RAW_LOADERS.iter().find(is_old) else {
            continue;
        };
        let door = format!("{}.rs", old.split("::").next().unwrap());
        assert!(bad(&door, &format!("pub use crate::{l};\n"), &none).is_empty());
        assert_eq!(bad(&door, &format!("pub use crate::{l} as r;\n"), &none).len(), 1);
        assert_eq!(bad(&door, &format!("pub use crate::{module}::*;\n"), &none).len(), 1);
    }
    assert_eq!(bad("x.rs", "pub use crate::state::registry::*;\n", &none).len(), 1);
}

/// A loader that moved out of the file of its old path stands in the list where it lies now, too.
#[test]
fn every_raw_loader_is_listed_where_it_lies() {
    for (home, name) in LOADER_BODIES.iter() {
        let text = fs::read_to_string(src_root().join(home)).unwrap();
        assert!(fns(&mask(&text)).iter().any(|f| f.name == *name), "{home} has no `{name}`");
        // `Registry::load` is known by its type, wherever that lies.
        let here = match *home {
            "state/registry.rs" => "intents::Registry::load".to_string(),
            _ => format!("{}::{name}", module_path(home)),
        };
        assert!(RAW_LOADERS.contains(&here.as_str()), "`{name}` lies in {home}: add `{here}` to the list");
    }
    for l in RAW_LOADERS {
        let name = l.rsplit("::").next().unwrap();
        assert!(LOADER_BODIES.iter().any(|(_, n)| *n == name), "{l} names no body");
    }
}

#[test]
fn a_glob_import_of_every_module_that_owns_a_raw_loader_counts_its_names() {
    let none = Pending::default();
    // one fixture for each module of `RAW_LOADERS` that a glob can bring bare names or the type from
    let cases = [
        "use crate::standing::summary::*;\nfn f(p: &Project) {\n    let _s = read_stored(p, \"a\", \"b\");\n}\n",
        "use crate::evidence::*;\nfn f(p: &Project) {\n    let _s = load_receipts(p);\n}\n",
        "use crate::intents::*;\nfn f(p: &Project) {\n    let _s = Registry::load(p);\n}\n",
    ];
    for src in cases {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
        assert!(r[0].starts_with("x.rs:3:"), "{r:?}");
        assert!(bad("statecache/loaded.rs", src, &none).is_empty(), "{src}");
    }
    // a file's own `read_stored` is not the loader, and a glob of a module that owns no loader is left alone
    let own =
        "use crate::standing::summary::*;\nfn read_stored(p: &Project) {}\nfn f(p: &Project) {\n    read_stored(p);\n}\n";
    assert!(bad("x.rs", own, &none).is_empty());
    let other = "use crate::mockup::*;\nfn f(p: &Project, a: &A) {\n    let _s = read(p, a);\n}\n";
    assert!(bad("x.rs", other, &none).is_empty());
    // the re-export of such a glob is refused as well (rule 7)
    for src in [
        "pub use crate::standing::summary::*;\n",
        "pub use crate::evidence::*;\n",
        "pub use crate::intents::*;\n",
    ] {
        let r = bad("x.rs", src, &none);
        assert_eq!(r.len(), 1, "{src}: {r:?}");
        assert!(bad("statecache/loaded.rs", src, &none).is_empty(), "{src}");
    }
}

#[test]
fn a_rebinding_of_the_context_name_by_a_closure_loop_or_arm_is_no_context() {
    let none = Pending::default();
    let call = "lock::engine(cx, \"x\")";
    let refused = [
        // a typed closure parameter, an untyped one, a tuple one
        format!("fn f(cx: &mut Cx) {{\n    let c = |cx: &Project| {call};\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    let c = |cx| {call};\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    xs.iter().for_each(|(a, cx)| {{\n        {call};\n    }});\n}}\n"),
        // a `for` loop pattern
        format!("fn f(cx: &mut Cx) {{\n    for cx in ps {{\n        {call};\n    }}\n}}\n"),
        // match arms and `if let`
        format!("fn f(cx: &mut Cx) {{\n    match o {{\n        Some(cx) => {{\n            {call};\n        }}\n        None => {{}}\n    }}\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    match o {{\n        Some(cx) => {call},\n        None => {{}}\n    }}\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    if let Some(cx) = o {{\n        {call};\n    }}\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    while let Some(cx) = it.next() {{\n        {call};\n    }}\n}}\n"),
        // a local alias that makes the name `Cx` a project, and a rename by `use`
        format!("type Cx = Project;\nfn f(cx: &mut Cx) {{\n    {call};\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    type Cx = Project;\n    {call};\n}}\n"),
        format!("use crate::store::Project as Cx;\nfn f(cx: &mut Cx) {{\n    {call};\n}}\n"),
        format!("type Cx<'a> = &'a Project;\nfn f(cx: Cx) {{\n    {call};\n}}\n"),
        // an alias of the context under another name is refused too
        format!("type C = Cx;\nfn f(cx: &mut C) {{\n    {call};\n}}\n"),
        format!("use crate::statecache::Cx as C;\nfn f(cx: &mut C) {{\n    {call};\n}}\n"),
        // a match arm whose scrutinee is no take
        format!("fn f(cx: &mut Cx) {{\n    match opt(cx) {{\n        Some(cx) => {call},\n        None => {{}}\n    }}\n}}\n"),
    ];
    for src in &refused {
        assert_eq!(bad("x.rs", src, &none).len(), 1, "{src}");
    }
    let ok = [
        // the closure parameter typed as the context, in a function with no `cx` of its own
        format!("fn f(p: &Project) {{\n    let c = |cx: &mut Cx| {call};\n}}\n"),
        format!("fn f(p: &Project) {{\n    xs.iter().for_each(|cx: &mut Cx| {{\n        {call};\n    }});\n}}\n"),
        format!("fn f(p: &Project) {{\n    let c = |a: u8, cx: &Locked| -> R {{\n        {call}\n    }};\n}}\n"),
        // a rebinding that is out of scope at the call
        format!("fn f(cx: &mut Cx) {{\n    let c = |cx: &Project| 1;\n    {call};\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    for cx in ps {{\n        a();\n    }}\n    {call};\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    match o {{\n        Some(cx) => 1,\n        None => 2,\n    }};\n    {call};\n}}\n"),
        // an arm that binds another name, and an arm bound by a take
        format!("fn f(cx: &mut Cx) {{\n    match o {{\n        Some(x) => {call},\n        None => {{}}\n    }}\n}}\n"),
        format!("fn f(cx: &mut Cx) {{\n    match lock::guards::engine(cx, \"y\") {{\n        Ok(cx) => {call},\n        Err(_) => {{}}\n    }}\n}}\n"),
        // an import by the same name
        format!("use crate::statecache::Cx as Cx;\nfn f(cx: &mut Cx) {{\n    {call};\n}}\n"),
    ];
    for src in &ok {
        let r = bad("x.rs", src, &none);
        assert!(r.is_empty(), "{src}: {r:?}");
    }
}
