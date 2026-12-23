//! Which item of the engine uses which item, read from the sources without the compiler.
//!
//! A use is counted for the item where it is defined, whatever path it is written with: every `use`, alias,
//! glob and re-export on the way is followed. So a re-export hides nobody behind it. A re-export (`pub use`) is
//! no use itself. Any other `use` is counted at the places that name it, or once by itself when nothing does
//! (a trait that is imported for its methods).
//!
//! One use is one pair of items: the item at the top level of a file (all `impl`s of one type count as that
//! type) and the item it names. Test code is not read. A path that cannot be followed is given back as a problem,
//! so it fails. Not seen: a call of a method whose type stands in a higher box and is handed in by code that is
//! counted already.
//!
//! The file that includes this one also includes `rs_lex.rs` and `rs_tree.rs` under these names.

use super::rs_lex::*;
use super::rs_tree::*;
use std::collections::{BTreeMap, BTreeSet};

/// An item of a file: (path of the file, name at the top level of it).
pub type Place = (String, String);

/// An `impl` that stands in another box than its type and its trait.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ForeignImpl {
    pub file: String,
    pub of: String,
    /// The file that defines the type.
    pub home: String,
    pub place: String,
}

#[derive(Default, Debug)]
pub struct Uses {
    /// Each (user, used) in two files, with the first place it is written.
    pub items: BTreeMap<(Place, Place), String>,
    /// Each re-export: (file, name) and the place it leads to.
    pub reexports: Vec<(Place, Place, String)>,
    pub foreign: Vec<ForeignImpl>,
    /// What cannot be counted: the place and what is written there.
    pub unread: Vec<(String, String)>,
    /// Each path in the code of a file with its place, its imports followed: `std::fs::write` for another crate,
    /// `util.rs atomic_write` for the engine's own.
    pub paths: BTreeMap<String, Vec<(String, usize)>>,
    /// The code of each file: masked, without tests and attributes.
    pub code: BTreeMap<String, String>,
    /// What each item uses, its own file included, and the paths of other crates in it.
    pub near: BTreeMap<Place, BTreeSet<Place>>,
    pub outer: BTreeMap<Place, BTreeSet<String>>,
}

struct File<'a> {
    rel: &'a str,
    text: &'a str,
    code: String,
    items: Vec<Item>,
}

impl File<'_> {
    fn place(&self, at: usize) -> String {
        format!("src/{}:{}", self.rel, line_of(self.text, at))
    }

    /// The item at the top level that holds `at`.
    fn item_at(&self, at: usize) -> &str {
        let holds = |i: &&Item| at >= i.span.0 && at <= i.span.1;
        self.items
            .iter()
            .find(holds)
            .map_or("", |i| i.name.as_str())
    }
}

/// Adds the module of `span` and the inline modules in it.
fn add_module(tree: &mut Tree, f: usize, file: &File, top: Option<&str>, span: Span, me: usize) {
    let mut inner = Vec::new();
    for item in items_in(&file.code, span) {
        match item.module {
            Some(body) => inner.push((item.name, (body.0 + 1, body.1))),
            None => {
                if let Some(path) = item.alias {
                    tree.modules[me].aliases.insert(item.name.clone(), path);
                }
                tree.modules[me].items.insert(item.name);
            }
        }
    }
    for (name, body) in inner {
        let id = tree.modules.len();
        let outermost = top.unwrap_or(&name).to_string();
        tree.modules.push(Module {
            parent: Some(me),
            file: f,
            top: Some(outermost.clone()),
            span: (body.0 - 1, body.1),
            children: BTreeMap::new(),
            items: BTreeSet::new(),
            aliases: BTreeMap::new(),
            imports: Vec::new(),
            is_generated: file.text[body.0..body.1].contains(GENERATED),
        });
        tree.modules[me].children.insert(name, id);
        add_module(tree, f, file, Some(&outermost), body, id);
    }
}

/// The innermost module of file `f` that holds `at`.
fn module_at(tree: &Tree, f: usize, at: usize) -> usize {
    (0..tree.modules.len())
        .filter(|&i| {
            let m = &tree.modules[i];
            m.file == f && at >= m.span.0 && at <= m.span.1
        })
        .min_by_key(|&i| tree.modules[i].span.1 - tree.modules[i].span.0)
        .expect("a file has a module")
}

fn build(files: &[File], uses: &mut Uses) -> Tree {
    let new = |parent, file, len| Module {
        parent,
        file,
        top: None,
        span: (0, len),
        children: BTreeMap::new(),
        items: BTreeSet::new(),
        aliases: BTreeMap::new(),
        imports: Vec::new(),
        is_generated: false,
    };
    let mut tree = Tree {
        modules: vec![new(None, usize::MAX, 0)],
    };
    // The files, with the parents before what is in them.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&f| module_path(files[f].rel).len());
    for f in order {
        let mut here = 0;
        for name in module_path(files[f].rel) {
            let known = tree.modules[here].children.get(name).copied();
            here = known.unwrap_or_else(|| {
                let id = tree.modules.len();
                tree.modules.push(new(Some(here), usize::MAX, 0));
                tree.modules[here].children.insert(name.to_string(), id);
                id
            });
        }
        let len = files[f].code.len();
        tree.modules[here].file = f;
        tree.modules[here].span = (0, len);
        tree.modules[here].is_generated = files[f].text.contains(GENERATED);
        add_module(&mut tree, f, &files[f], None, (0, len), here);
        for at in find_word(&files[f].code, "include") {
            let line = files[f].text[at..].lines().next().unwrap_or("");
            if !line.starts_with(GENERATED) {
                let what = "a file is included as text".to_string();
                uses.unread.push((files[f].place(at), what));
            }
        }
    }
    for (f, file) in files.iter().enumerate() {
        for (_, imports) in imports_of(&file.code) {
            for u in imports {
                let m = module_at(&tree, f, u.at);
                tree.modules[m].imports.push(u);
            }
        }
    }
    tree
}

/// The attributes that make a path which nobody can count.
fn attribute_problems(file: &File, uses: &mut Uses) {
    let m = mask(file.text);
    let tests = test_items(&m);
    for (at, _) in m.match_indices("#[") {
        let end = close_of(&m, at + 1).expect("an attribute closes");
        let (word, _) = word_at(&m, skip_ws(&m, at + 2));
        let text = &file.text[at..end];
        let is_path = ["\"crate::", "\"super::", "\"self::"]
            .iter()
            .any(|p| text.contains(p));
        // A proof is read by the proof tool alone.
        let is_proof = file.text[..at].trim_end().ends_with("#[cfg(kani)]");
        let what = match word {
            "path" if !is_proof => "a module is read from another file",
            "cfg_attr"
                if ["path =", "path=", "macro_use", "macro_export"]
                    .iter()
                    .any(|w| text.contains(w)) =>
            {
                "an attribute under a condition changes what a path means"
            }
            "macro_use" | "macro_export" => "a macro is handed on without a path",
            _ if is_path => "a path stands in a string",
            _ => continue,
        };
        if !inside(&tests, at) {
            uses.unread.push((file.place(at), what.to_string()));
        }
    }
}

/// A macro is seen by the modules below its file with no path that names it. When one of them is in another box, what
/// the macro uses would count for the wrong one.
fn macro_problems(files: &[File], f: usize, box_of: &dyn Fn(&str) -> String, uses: &mut Uses) {
    let file = &files[f];
    let here = module_path(file.rel);
    // A file without a box fails by itself, and says nothing here.
    let other = files.iter().any(|o| {
        let its = box_of(o.rel);
        module_path(o.rel).starts_with(&here) && !its.is_empty() && its != box_of(file.rel)
    });
    for at in find_word(&file.code, "macro_rules")
        .into_iter()
        .filter(|_| other)
    {
        let open = at
            + file.code[at..]
                .find(['{', '(', '['])
                .expect("a macro has a body");
        let body = &file.code[open..close_of(&file.code, open).expect("a macro closes")];
        if ["crate", "super", "self"]
            .iter()
            .any(|w| !find_word(body, w).is_empty())
        {
            let what = "a macro with a path in it reaches modules of another box".to_string();
            uses.unread.push((file.place(at), what));
        }
    }
}

/// Reads all files. `box_of` gives the box of a file.
pub fn uses_of(sources: &Sources, box_of: &dyn Fn(&str) -> String) -> Uses {
    let mut uses = Uses::default();
    let tests = test_modules(sources);
    let is_test = |rel: &str| {
        let path: Vec<String> = module_path(rel).iter().map(|s| s.to_string()).collect();
        tests.iter().any(|t| path.starts_with(t))
    };
    // The program's own file is another crate, above all boxes.
    let files: Vec<File> = sources
        .iter()
        .filter(|(rel, _)| rel != "main.rs" && !is_test(rel))
        .map(|(rel, text)| {
            let code = code_of(text);
            let items = items_in(&code, (0, code.len()));
            File {
                rel,
                text,
                code,
                items,
            }
        })
        .collect();
    let tree = build(&files, &mut uses);
    let methods = foreign_impls(&files, &tree, box_of, &mut uses);
    for f in 0..files.len() {
        attribute_problems(&files[f], &mut uses);
        macro_problems(&files, f, box_of, &mut uses);
        read_file(&files, f, &tree, box_of, &methods, &mut uses);
    }
    uses.code = files
        .into_iter()
        .map(|f| (f.rel.to_string(), f.code))
        .collect();
    uses.unread.sort();
    uses.unread.dedup();
    uses
}

/// The names that the `impl`s outside the box of their type give it: name, then the place of each.
type Methods = BTreeMap<String, BTreeSet<Place>>;

fn foreign_impls(
    files: &[File],
    tree: &Tree,
    box_of: &dyn Fn(&str) -> String,
    uses: &mut Uses,
) -> Methods {
    let mut methods = Methods::new();
    for (f, file) in files.iter().enumerate() {
        let m = &file.code;
        let here = box_of(file.rel);
        for kw in find_word(m, "impl") {
            // In a type (`x: impl Fn()`) it follows something else than the end of an item.
            let before = m[..kw].trim_end();
            if !(before.is_empty()
                || before.ends_with([';', '{', '}'])
                || before.ends_with("unsafe"))
            {
                continue;
            }
            let from = skip_ws(m, kw + 4);
            let open = from + m[from..].find('{').unwrap_or(0);
            if m[from..open].contains('$') {
                uses.unread
                    .push((file.place(kw), "a macro makes an `impl`".to_string()));
                continue;
            }
            let head = impl_head(m, from, open);
            let module = module_at(tree, f, kw);
            let home = |path: &[String]| match tree.resolve(module, path, Some(kw), None, 32) {
                Found::Item { module, name } => Some((files[tree.modules[module].file].rel, name)),
                _ => None,
            };
            let of = home(&head.of);
            let is_here = |home: &Option<(&str, String)>| {
                home.as_ref().is_some_and(|(rel, _)| box_of(rel) == here)
            };
            let is_ours = match &head.of_trait {
                None => of.is_none() || is_here(&of),
                Some(_) => head.all.iter().any(|p| is_here(&home(p))),
            };
            if is_ours {
                continue;
            }
            let written = head.of.last().cloned().unwrap_or_default();
            let (of, name) = of.unwrap_or(("another crate", written));
            uses.foreign.push(ForeignImpl {
                file: file.rel.to_string(),
                of: name.clone(),
                home: of.to_string(),
                place: file.place(kw),
            });
            let close = close_of(m, open).expect("an impl closes");
            for word in ["fn", "const", "type"] {
                for at in find_word(&m[open..close], word) {
                    let at = open + at;
                    let lead = m[..at].rfind([';', '{', '}']).map_or(0, |p| p + 1);
                    if head.of_trait.is_some() || !find_word(&m[lead..at], "pub").is_empty() {
                        let method = word_at(m, skip_ws(m, at + word.len())).0.to_string();
                        let place = (file.rel.to_string(), name.clone());
                        methods.entry(method).or_default().insert(place);
                    }
                }
            }
        }
    }
    methods
}

fn read_file(
    files: &[File],
    f: usize,
    tree: &Tree,
    box_of: &dyn Fn(&str) -> String,
    methods: &Methods,
    uses: &mut Uses,
) {
    let file = &files[f];
    let m = &file.code;
    let statements = imports_of(m);
    let spans: Vec<Span> = statements.iter().map(|(s, _)| *s).collect();
    let rel = file.rel.to_string();
    let place_of = |module: usize, name: &str| {
        let home = &tree.modules[module];
        let file = files.get(home.file).map_or("", |f| f.rel).to_string();
        (file, home.top.clone().unwrap_or_else(|| name.to_string()))
    };
    // The imports that code names, by their place.
    let mut named: BTreeSet<usize> = BTreeSet::new();
    let mut seen: Vec<(String, usize)> = Vec::new();
    let add = |uses: &mut Uses, from: &str, to: Place, at: usize| {
        let near = uses
            .near
            .entry((rel.clone(), from.to_string()))
            .or_default();
        near.insert(to.clone());
        if to.0 != rel {
            let user = (rel.clone(), from.to_string());
            uses.items
                .entry((user, to))
                .or_insert_with(|| file.place(at));
        }
    };

    for p in paths_in(m, 0, m.len()) {
        if inside(&spans, p.at) {
            continue;
        }
        let before = m[..p.at].trim_end();
        let first = p.segs[0].as_str();
        let is_root = matches!(first, "crate" | "super");
        // `pub(crate)`, `pub(super)`, `pub(in crate::x)`.
        let lead = before.strip_suffix("in").map_or(before, str::trim_end);
        if lead.ends_with("pub(") {
            continue;
        }
        if first == "extern" && p.segs.len() == 1 {
            let (word, next) = word_at(m, skip_ws(m, p.end));
            if word == "crate" && word_at(m, next).0 == "self" {
                uses.unread.push((file.place(p.at), ROOT_NAMED.to_string()));
            }
            continue;
        }
        if first == "crate" && p.segs.len() == 1 && word_before_is(before, "extern") {
            continue;
        }
        let is_plain_root = is_root && p.segs.iter().all(|s| s == "crate" || s == "super");
        if is_plain_root || (p.is_open && (is_root || first == "self")) {
            let what = "a path is put together from parts".to_string();
            uses.unread.push((file.place(p.at), what));
            continue;
        }
        // After `<Type>::` the first name is one of the type's own.
        for name in &p.segs[usize::from(!p.is_outer)..] {
            for to in methods.get(name).into_iter().flatten() {
                add(uses, file.item_at(p.at), to.clone(), p.at);
            }
        }
        // The name of a macro, a field with its value, a parameter with its type.
        let next = &m.as_bytes()[skip_ws(m, p.end)..];
        let is_label = next.first() == Some(&b':') && next.get(1) != Some(&b':');
        let is_macro = next.first() == Some(&b'!') && next.get(1) != Some(&b'=');
        if p.is_outer || (p.segs.len() == 1 && (is_label || is_macro)) {
            continue;
        }
        let module = module_at(tree, f, p.at);
        let import = tree.import_at(module, first, Some(p.at));
        match tree.resolve(module, &p.segs, Some(p.at), None, 32) {
            Found::Item { module: home, name } => {
                named.extend(import.map(|i| tree.modules[module].imports[i].at));
                let to = place_of(home, &name);
                seen.push((format!("{} {name}", to.0), p.at));
                add(uses, file.item_at(p.at), to, p.at);
            }
            Found::Unknown { module: home, name } => {
                if !tree.modules[home].is_generated {
                    uses.unread.push((
                        file.place(p.at),
                        format!("nothing is known by the name `{name}`"),
                    ));
                }
                add(uses, file.item_at(p.at), place_of(home, &name), p.at);
            }
            // A lone module name may be a variable. A longer path is one that a macro goes on with.
            Found::Module(home) if p.segs.len() > 1 => {
                add(uses, file.item_at(p.at), place_of(home, ""), p.at);
            }
            Found::Module(_) => {}
            Found::Outside(path) => seen.push((path, p.at)),
        }
    }

    // Calls of a method that an `impl` outside the box of its type adds.
    for (name, to) in methods {
        for at in find_word(m, name) {
            let before = m[..at].trim_end();
            if before.ends_with('.') && !before.ends_with("..") {
                for to in to {
                    add(uses, file.item_at(at), to.clone(), at);
                }
            }
        }
    }

    for u in statements.iter().flat_map(|(_, u)| u) {
        let module = module_at(tree, f, u.at);
        let to = tree.resolve(module, &u.path, None, Some(u.at), 32);
        let is_scoped = u.scope != tree.modules[module].span;
        match &to {
            Found::Module(0) => uses.unread.push((file.place(u.at), ROOT_NAMED.to_string())),
            Found::Outside(path) => {
                let all = if u.alias.is_none() { "::*" } else { "" };
                seen.push((format!("{path}{all}"), u.at));
            }
            Found::Module(home) if u.alias.is_none() => {
                let home = files.get(tree.modules[*home].file).map_or("", |f| f.rel);
                if box_of(home) != box_of(&rel) {
                    let what = format!("`*` brings in all of `{home}`, which is in another box");
                    uses.unread.push((file.place(u.at), what));
                }
            }
            Found::Unknown { module: home, name } if !tree.modules[*home].is_generated => {
                uses.unread.push((
                    file.place(u.at),
                    format!("nothing is known by the name `{name}`"),
                ));
            }
            _ => {}
        }
        let to = match to {
            Found::Module(home) => place_of(home, ""),
            Found::Item { module, name } | Found::Unknown { module, name } => {
                place_of(module, &name)
            }
            Found::Outside(_) => continue,
        };
        if u.is_public && !is_scoped {
            let name = u.alias.clone().unwrap_or_else(|| "*".to_string());
            uses.reexports
                .push(((rel.clone(), name), to, file.place(u.at)));
        } else if !named.contains(&u.at) && !to.0.is_empty() {
            add(uses, "use", to, u.at);
        }
    }
    for (path, at) in &seen {
        if !path.contains(' ') {
            let user = (rel.clone(), file.item_at(*at).to_string());
            uses.outer.entry(user).or_default().insert(path.clone());
        }
    }
    uses.paths.insert(rel.clone(), seen);
}

/// The problem of a second name for the crate's root.
pub const ROOT_NAMED: &str = "the crate's root gets another name or is brought in with `*`";

fn word_before_is(before: &str, word: &str) -> bool {
    before.ends_with(word)
        && !before[..before.len() - word.len()].ends_with(|c: char| c == '_' || c.is_alphanumeric())
}
