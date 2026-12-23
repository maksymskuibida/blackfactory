//! The modules, items and imports of the engine, and where a path leads, read without the compiler.
//! `rs_uses.rs` counts the uses with it.
//!
//! The file that includes this one also includes `rs_lex.rs` as `rs_lex`.

use super::rs_lex::*;
use std::collections::{BTreeMap, BTreeSet};

/// (path under `src`, text), sorted by path.
pub type Sources = Vec<(String, String)>;

pub type Span = (usize, usize);

pub fn line_of(text: &str, pos: usize) -> usize {
    text[..pos].bytes().filter(|b| *b == b'\n').count() + 1
}

/// The top-level module of a file, or none for the crate's roots.
pub fn module_of(rel: &str) -> Option<&str> {
    let first = rel.split('/').next().unwrap();
    let name = first.strip_suffix(".rs").unwrap_or(first);
    (name != "lib" && name != "main").then_some(name)
}

/// The names of a file's module from the crate's root: `a/b.rs` and `a/b/mod.rs` are `[a, b]`.
pub fn module_path(rel: &str) -> Vec<&str> {
    let mut out: Vec<&str> = rel.strip_suffix(".rs").unwrap_or(rel).split('/').collect();
    if matches!(out.last(), Some(&"mod" | &"lib" | &"main")) {
        out.pop();
    }
    out
}

/// The spans of everything under `#[cfg(test)]`: a module, a function, a `use`, a statement. A span that
/// is cut short only counts more, so an item ends at the first brace, `;` or (outside a declaration) `,`.
pub fn test_items(m: &str) -> Vec<Span> {
    pub const DECLARATIONS: [&str; 12] = [
        "fn", "mod", "impl", "struct", "enum", "trait", "use", "const", "static", "type", "unsafe",
        "async",
    ];
    let b = m.as_bytes();
    let mut out = Vec::new();
    for (at, _) in m.match_indices("cfg(test)") {
        let Some(item) = after_cfg_test(m, at) else {
            continue;
        };
        let declaration = DECLARATIONS.contains(&word_at(m, skip_vis(m, item)).0);
        let mut depth = 0i32;
        let mut end = item;
        while end < b.len() {
            match b[end] {
                b'{' if depth == 0 => {
                    end = close_of(m, end).expect("a brace closes");
                    break;
                }
                b'(' | b'[' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => break,
                b')' | b']' => depth -= 1,
                b';' if depth == 0 => break,
                b',' if depth == 0 && !declaration => break,
                _ => {}
            }
            end += 1;
        }
        out.push((item, end));
    }
    out
}

pub fn inside(spans: &[Span], pos: usize) -> bool {
    spans.iter().any(|(a, z)| pos >= *a && pos <= *z)
}

/// The modules that a `#[cfg(test)] mod name;` declares. Their files, and the files below, are test code.
pub fn test_modules(files: &Sources) -> Vec<Vec<String>> {
    let mut out = BTreeSet::new();
    let mut real = BTreeSet::new();
    for (rel, text) in files {
        let m = mask(text);
        let tests = test_items(&m);
        for kw in find_word(&m, "mod") {
            let (name, next) = name_at(&m, skip_ws(&m, kw + 3));
            if m[next..].starts_with(';') {
                let mut path: Vec<String> =
                    module_path(rel).iter().map(|s| s.to_string()).collect();
                path.push(name.to_string());
                match inside(&tests, kw) {
                    true => out.insert(path),
                    false => real.insert(path),
                };
            }
        }
    }
    // Declared both ways, the file is read as code.
    out.difference(&real).cloned().collect()
}

/// `text` masked, with its test code and its attributes blanked. Every offset stays.
pub fn code_of(text: &str) -> String {
    let masked = mask(text);
    let mut spans = test_items(&masked);
    for (at, _) in masked.match_indices('#') {
        let open = at + 1 + usize::from(masked[at + 1..].starts_with('!'));
        if masked[open..].starts_with('[') {
            spans.push((at, close_of(&masked, open).expect("an attribute closes")));
        }
    }
    let mut b = masked.into_bytes();
    for (a, z) in spans {
        let z = z.min(b.len() - 1);
        for x in &mut b[a..=z] {
            if *x != b'\n' {
                *x = b' ';
            }
        }
    }
    String::from_utf8(b).expect("blanking keeps whole characters")
}

/// One name that a `use` brings in. `alias` is none for `*`.
#[derive(Clone, Debug)]
pub struct Import {
    pub path: Vec<String>,
    pub alias: Option<String>,
    pub at: usize,
    /// The block or module the `use` stands in.
    pub scope: Span,
    pub is_public: bool,
}

/// Every leaf of the `use` tree between `from` and `to`: its path, its name here, its place.
pub fn use_tree(m: &str, from: usize, to: usize, prefix: &[String], out: &mut Vec<Leaf>) {
    let mut path = prefix.to_vec();
    let mut i = skip_ws(m, from);
    // `::name` names another crate.
    if m[i..to].starts_with("::") {
        path.push(String::new());
        i = skip_ws(m, i + 2);
    }
    let mut at = i;
    while i < to {
        if m[i..].starts_with('{') {
            let close = close_of(m, i).expect("a use group closes");
            for (a, z) in split_top(m, i + 1, close) {
                use_tree(m, a, z, &path, out);
            }
            return;
        }
        at = i;
        if m[i..].starts_with('*') {
            out.push((path, None, at));
            return;
        }
        let (word, next) = name_at(m, i);
        if word.is_empty() {
            break;
        }
        // A `self` at the end of a group names the module before it.
        if word != "self" || path.is_empty() {
            path.push(word.to_string());
        }
        i = next;
        if !m[i..to].starts_with("::") {
            break;
        }
        i = skip_ws(m, i + 2);
    }
    let (word, next) = word_at(m, i.min(to));
    let alias = match word {
        "as" => Some(name_at(m, next).0.to_string()),
        _ => path.last().cloned(),
    };
    if !path.is_empty() {
        out.push((path, alias, at));
    }
}

pub type Leaf = (Vec<String>, Option<String>, usize);

/// The name at `i` without its `r#`, and the offset of what follows.
pub fn name_at(m: &str, i: usize) -> (&str, usize) {
    word_at(m, if m[i..].starts_with("r#") { i + 2 } else { i })
}

#[derive(Debug)]
pub struct Item {
    pub name: String,
    pub span: Span,
    /// The body of an inline module.
    pub module: Option<Span>,
    /// What a `type` stands for: the first path after its `=`.
    pub alias: Option<Vec<String>>,
}

/// The items that stand directly in `span`, in order. An `impl` has the name of its type.
pub fn items_in(m: &str, span: Span) -> Vec<Item> {
    pub const BEFORE: [&str; 6] = ["unsafe", "async", "default", "extern", "safe", "auto"];
    let b = m.as_bytes();
    let mut out: Vec<Item> = Vec::new();
    let mut i = skip_ws(m, span.0);
    while i < span.1 {
        let start = i;
        i = skip_vis(m, i);
        let (mut kw, mut next) = word_at(m, i);
        loop {
            let (after, past) = word_at(m, next);
            let is_const_fn = kw == "const" && ["fn", "unsafe", "async", "extern"].contains(&after);
            if !is_const_fn && !BEFORE.contains(&kw) {
                break;
            }
            // The name of the ABI is a string, masked to its quotes.
            if m[next..].starts_with('"') {
                let end = m[next + 1..].find('"').map_or(m.len(), |n| next + 2 + n);
                next = skip_ws(m, end);
                (kw, next) = match m[next..].starts_with('{') {
                    true => ("extern", next),
                    false => word_at(m, next),
                };
                if kw == "extern" {
                    break;
                }
                continue;
            }
            (kw, next) = (after, past);
        }
        let to_brace = matches!(
            kw,
            "fn" | "mod" | "impl" | "struct" | "enum" | "union" | "trait" | "extern"
        );
        let is_macro = !kw.is_empty() && m[next..].starts_with('!');
        let mut depth = 0i32;
        let mut end = next.max(i);
        let mut body = None;
        while end < span.1 {
            match b[end] {
                b'{' if depth == 0 && (to_brace || is_macro) => {
                    let close = close_of(m, end).expect("a brace closes");
                    body = Some((end, close));
                    end = close;
                    break;
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                b';' if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        let whole = (start, end.min(span.1));
        let equals = m[whole.0..whole.1].find('=').filter(|_| kw == "type");
        let alias = equals.and_then(|n| {
            let paths = paths_in(m, whole.0 + n + 1, whole.1);
            paths.into_iter().next().map(|p| p.segs)
        });
        let mut push = |name: &str, module: Option<Span>| {
            out.push(Item {
                name: name.to_string(),
                span: whole,
                module,
                alias: alias.clone(),
            })
        };
        match kw {
            "impl" => {
                let head = impl_head(m, next, body.map_or(end, |x| x.0));
                push(head.of.last().map_or("?", String::as_str), None);
            }
            "mod" if body.is_none() => {}
            "mod" => push(name_at(m, next).0, body),
            "use" => push("use", None),
            "static" if word_at(m, next).0 == "mut" => push(word_at(m, word_at(m, next).1).0, None),
            _ if is_macro => {
                push(name_at(m, skip_ws(m, next + 1)).0, None);
                // The statics of `thread_local!` and the like.
                let body = body.unwrap_or(whole);
                for at in find_word(&m[body.0..body.1], "static") {
                    push(word_at(m, skip_ws(m, body.0 + at + 6)).0, None);
                }
            }
            "extern" => {
                let body = body.unwrap_or(whole);
                for word in ["fn", "static"] {
                    for at in find_word(&m[body.0..body.1], word) {
                        push(word_at(m, skip_ws(m, body.0 + at + word.len())).0, None);
                    }
                }
            }
            _ => push(name_at(m, next).0, None),
        }
        i = skip_ws(m, end + 1);
    }
    out
}

/// What an `impl` says before its body: the path of the trait, the path of the type, and every path in it.
#[derive(Default, Debug)]
pub struct ImplHead {
    pub of_trait: Option<Vec<String>>,
    pub of: Vec<String>,
    pub all: Vec<Vec<String>>,
}

/// Past the `<...>` at `i`, if there is one.
pub fn past_generics(m: &str, i: usize) -> usize {
    let b = m.as_bytes();
    if !m[i..].starts_with('<') {
        return i;
    }
    let mut depth = 0;
    for k in i..b.len() {
        match b[k] {
            b'<' => depth += 1,
            b'>' if b[k - 1] != b'-' => {
                depth -= 1;
                if depth == 0 {
                    return skip_ws(m, k + 1);
                }
            }
            _ => {}
        }
    }
    b.len()
}

pub fn impl_head(m: &str, from: usize, to: usize) -> ImplHead {
    let from = past_generics(m, from);
    let to = find_word(&m[from..to], "where")
        .first()
        .map_or(to, |w| from + w);
    // `for<'a>` binds lifetimes; the other `for` stands between the trait and the type.
    let split = find_word(&m[from..to], "for")
        .into_iter()
        .map(|w| from + w)
        .find(|w| !m[skip_ws(m, w + 3)..].starts_with('<'));
    let paths = |a: usize, z: usize| -> Vec<Vec<String>> {
        paths_in(m, a, z)
            .into_iter()
            .map(|p| p.segs)
            .filter(|p| p.len() > 1 || !["dyn", "mut", "const"].contains(&p[0].as_str()))
            .collect()
    };
    let of = paths(split.map_or(from, |s| s + 3), to);
    ImplHead {
        of_trait: split.and_then(|s| paths(from, s).first().cloned()),
        of: of.first().cloned().unwrap_or_default(),
        all: paths(from, to),
    }
}

/// A path as written: its segments, its first byte, the byte after it.
#[derive(Debug)]
pub struct Written {
    pub segs: Vec<String>,
    pub at: usize,
    pub end: usize,
    /// It starts with `::`, or goes on where no name can be read.
    pub is_outer: bool,
    pub is_open: bool,
}

/// Every path between `from` and `to`. A name after a single `.` is a field or a method and not a path.
pub fn paths_in(m: &str, from: usize, to: usize) -> Vec<Written> {
    let b = m.as_bytes();
    let mut out = Vec::new();
    let mut i = from;
    while i < to {
        if !is_ident(b[i]) {
            i += 1;
            continue;
        }
        let at = i;
        let before = m[..at].trim_end();
        let (mut word, mut next) = name_at(m, i);
        let end_of = |from: usize, word: &str| {
            from + 2 * usize::from(m[from..].starts_with("r#")) + word.len()
        };
        let mut end = end_of(i, word);
        let is_member = before.ends_with('.') && !before.ends_with("..");
        let is_lifetime = m[..at].ends_with('\'');
        if b[at].is_ascii_digit() || is_lifetime || is_member {
            i = end;
            continue;
        }
        let mut segs = vec![word.to_string()];
        let mut is_open = false;
        while m[next..].starts_with("::") {
            let seg = skip_ws(m, next + 2);
            if m[seg..].starts_with('<') {
                break;
            }
            (word, next) = name_at(m, seg);
            if word.is_empty() {
                is_open = true;
                break;
            }
            end = end_of(seg, word);
            segs.push(word.to_string());
        }
        i = end.max(at + 1);
        out.push(Written {
            segs,
            at,
            end,
            is_outer: before.ends_with("::"),
            is_open,
        });
    }
    out
}

pub struct Module {
    pub parent: Option<usize>,
    pub file: usize,
    /// Of an inline module, the name of the outermost one it is in.
    pub top: Option<String>,
    pub span: Span,
    pub children: BTreeMap<String, usize>,
    pub items: BTreeSet<String>,
    /// What the `type` items stand for.
    pub aliases: BTreeMap<String, Vec<String>>,
    pub imports: Vec<Import>,
    /// A part of it is written by the build, so a name may be unknown here.
    pub is_generated: bool,
}

/// Where a path leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Module(usize),
    Item {
        module: usize,
        name: String,
    },
    Unknown {
        module: usize,
        name: String,
    },
    /// Another crate, a local name, a type parameter: the path with every import on the way followed.
    Outside(String),
}

/// The one way in which a source file takes in a text that the build writes.
pub const GENERATED: &str = "include!(concat!(env!(\"OUT_DIR\")";

pub struct Tree {
    pub modules: Vec<Module>,
}

impl Tree {
    /// The import that brings `name` in at `at`: the innermost one, the module's own last.
    pub fn import_at(&self, module: usize, name: &str, at: Option<usize>) -> Option<usize> {
        let me = &self.modules[module];
        let mut found: Option<(usize, usize)> = None;
        for (i, u) in me.imports.iter().enumerate() {
            let size = u.scope.1 - u.scope.0;
            let holds = match at {
                Some(at) => at >= u.scope.0 && at <= u.scope.1,
                None => u.scope == me.span,
            };
            if holds && u.alias.as_deref() == Some(name) && found.is_none_or(|(s, _)| size < s) {
                found = Some((size, i));
            }
        }
        found.map(|(_, i)| i)
    }

    /// The path below a module. `names` is not empty.
    pub fn below(&self, module: usize, names: &[String], left: u32) -> Found {
        let Some((name, rest)) = names.split_first() else {
            return Found::Module(module);
        };
        let unknown = Found::Unknown {
            module,
            name: name.clone(),
        };
        if left == 0 {
            return unknown;
        }
        let me = &self.modules[module];
        let child = me.children.get(name).copied();
        let item = me.items.contains(name).then(|| Found::Item {
            module,
            name: name.clone(),
        });
        let import = || {
            let u = &me.imports[self.import_at(module, name, None)?];
            Some(self.resolve(
                module,
                &[&u.path, rest].concat(),
                None,
                Some(u.at),
                left - 1,
            ))
        };
        // A module and a function may have one name: what follows tells which is meant.
        if let (false, Some(child)) = (rest.is_empty(), child) {
            return self.below(child, rest, left - 1);
        }
        // Another name for a type of another file is that type, as with a re-export.
        if let Some(path) = me.aliases.get(name) {
            let found = self.resolve(module, path, None, None, left - 1);
            if matches!(&found, Found::Item { module: m, .. } if self.modules[*m].file != me.file) {
                return found;
            }
        }
        if let Some(found) = item.or_else(import) {
            return found;
        }
        if let Some(child) = child {
            return Found::Module(child);
        }
        for g in me
            .imports
            .iter()
            .filter(|u| u.alias.is_none() && u.scope == me.span)
        {
            let from = self.resolve(module, &g.path, None, Some(g.at), left - 1);
            if let Found::Module(from) = from {
                let found = self.below(from, names, left - 1);
                if from != module && !matches!(found, Found::Unknown { .. }) {
                    return found;
                }
            }
        }
        unknown
    }

    /// The path as written in `module`. `at` is the place of a path in code, `import` the place of a `use`.
    pub fn resolve(
        &self,
        module: usize,
        names: &[String],
        at: Option<usize>,
        import: Option<usize>,
        left: u32,
    ) -> Found {
        if left == 0 {
            return Found::Outside(names.join("::"));
        }
        let mut here = module;
        let mut rest = names;
        let mut is_rooted = false;
        while let Some((first, more)) = rest.split_first() {
            match (first.as_str(), is_rooted) {
                ("crate", false) => here = 0,
                ("self", _) => {}
                ("super", _) => here = self.modules[here].parent.unwrap_or(here),
                _ => break,
            }
            is_rooted = true;
            rest = more;
        }
        if is_rooted {
            return self.below(here, rest, left - 1);
        }
        let Some((first, more)) = rest.split_first() else {
            return Found::Outside(names.join("::"));
        };
        if first.is_empty() {
            return Found::Outside(names.join("::"));
        }
        let me = &self.modules[module];
        if let Some(i) = self.import_at(module, first, at.or(import)) {
            let u = &me.imports[i];
            if Some(u.at) != import {
                return self.resolve(
                    module,
                    &[&u.path, more].concat(),
                    None,
                    Some(u.at),
                    left - 1,
                );
            }
        }
        if me.children.contains_key(first) || me.items.contains(first) {
            return self.below(module, rest, left - 1);
        }
        match self.below(module, rest, left - 1) {
            Found::Unknown { module: m, .. } if m == module => Found::Outside(names.join("::")),
            found => found,
        }
    }
}

/// The span of the innermost block that holds `at`, or the whole file.
pub fn block_of(code: &str, at: usize) -> Span {
    let mut open = Vec::new();
    for (i, c) in code.bytes().enumerate().take(at) {
        match c {
            b'{' => open.push(i),
            b'}' => {
                open.pop();
            }
            _ => {}
        }
    }
    match open.last() {
        Some(&i) => (i, close_of(code, i).expect("a brace closes")),
        None => (0, code.len()),
    }
}

/// The `use` statements of a file: the span of each, and the names it brings in.
pub fn imports_of(code: &str) -> Vec<(Span, Vec<Import>)> {
    let mut out = Vec::new();
    for kw in find_word(code, "use") {
        let from = skip_ws(code, kw + 3);
        // `use<'a>` in a type names lifetimes.
        if code[from..].starts_with('<') {
            continue;
        }
        let Some(to) = code[from..].find(';').map(|n| from + n) else {
            continue;
        };
        let lead = code[..kw].rfind([';', '{', '}']).map_or(0, |p| p + 1);
        let is_public = !find_word(&code[lead..kw], "pub").is_empty();
        let scope = block_of(code, kw);
        let mut leaves = Vec::new();
        use_tree(code, from, to, &[], &mut leaves);
        let imports = leaves
            .into_iter()
            .map(|(path, alias, at)| Import {
                path,
                alias,
                at,
                scope,
                is_public,
            })
            .collect();
        out.push(((kw, to), imports));
    }
    out
}
