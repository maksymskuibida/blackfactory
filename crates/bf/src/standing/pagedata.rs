//! The page data of a gate: the records as given, and the engine's own section with the open list.
//!
//! The page is built from this file with the template of the pages, so the page and the snapshot of the
//! gate say the same. The engine writes it again whenever a gate is opened; a session never edits it.
//! The words of the section come from the strings, none from here.

use crate::flow::page::{Item, Page};
use crate::strings::t;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// One line of the open list or of the notes: an entry with its facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// `change`, `decision`, `policy`, `fix` or `note`: free for the template, a mark of how to read it.
    pub kind: String,
    pub sentence: String,
    /// Parts in order: `was`, `now`, `why`, `who`, `undo`, `cost` and the like. Empty text is left out.
    pub parts: Vec<(String, String)>,
}

/// The longest id of an item, as the records and the page template take it.
const ID_MAX: usize = 80;

/// The id of a row the engine makes: the id of what the row is about, behind the name of its list, so that
/// it never meets the id of the thing itself. An id that gets too long, or that holds a sign an id may not
/// hold, ends in a short hash of what it stands for.
pub fn row_id(list: &str, id: &str) -> String {
    let whole = format!("{list}.{id}");
    if crate::flow::page::id_ok(&whole) {
        return whole;
    }
    let hash = &crate::util::sha256_hex(whole.as_bytes())[..8];
    let head: String = whole
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || "_-.:@+".contains(c) {
                true => c,
                false => '-',
            },
        )
        .take(ID_MAX - 9)
        .collect();
    format!("{head}~{hash}")
}

/// An id as the page builds an address from it: ids that differ only in signs are one address.
pub fn slug(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out
}

/// The name of the page that is built for a gate, which is its folder too: small letters, digits and dashes, at most 60. The
/// runs of a project build into one folder and may have gates of one name, so each run has a page of its own. The names are
/// cut, and stand there for the reader: the end tells the pages apart.
pub fn built_name(space: &str, intent: &str, gate: &str) -> String {
    let short = |name: &str, most: usize| {
        let name: String = slug(&name.to_ascii_lowercase())
            .chars()
            .take(most)
            .collect();
        name.trim_matches('-').to_string()
    };
    let whole = crate::util::sha256_hex(format!("{space}/{intent}/{gate}").as_bytes());
    format!(
        "gate-{}-{}-{}",
        short(gate, 22),
        short(intent, 23),
        &whole[..8]
    )
}

/// Give a row of `rows` whose id is in `used` already an id of its own, and note every id as used. The page
/// takes an address once, and a record may hold an item with the id of an entry. `used` holds addresses
/// ([`slug`]). A row that gets another id shows its own as a fact: that is the id `bf word` takes.
pub fn set_apart(used: &mut BTreeSet<String>, list: &str, rows: &mut [Entry]) {
    for e in rows {
        let own = e.id.clone();
        let mut n = 1;
        while !used.insert(slug(&e.id)) {
            e.id = match n {
                1 => row_id(list, &own),
                _ => row_id(list, &format!("{own}.{n}")),
            };
            n += 1;
        }
        if e.id != own {
            e.parts.insert(0, ("id".into(), own));
        }
    }
}

/// What the page data of a gate holds.
pub struct GateData<'a> {
    pub name: &'a str,
    /// The name of the page that is built from it ([`built_name`]).
    pub page: &'a str,
    pub kind: &'a str,
    pub round: u64,
    /// What the human must see before they approve, at the top of the page; empty when there is nothing.
    pub caution: &'a str,
    /// The records as given: (file name, text).
    pub records: &'a [(String, String)],
    pub open: &'a [Entry],
    /// What stands under the name of the open list while something is on it: what a yes closes of it.
    pub open_note: &'a str,
    pub notes: &'a [Entry],
    /// The ids of the promises in the snapshot of the gate: what an approval covers.
    pub promises: &'a BTreeSet<String>,
    /// Sections the engine writes itself, after the open list and before the records (the final gate's).
    pub extra: &'a [Section],
    /// Sections the engine writes itself before the open list, and the labels of their facts: both of a run that was moved
    /// ([`super::moved`]).
    pub first: &'a [Section],
    pub labels: &'a [(String, String)],
    /// Long texts that parts named `old` point at, each a name and its lines. The page holds each of them once.
    pub texts: &'a [(String, Vec<String>)],
}

/// A section of the page that the engine writes itself.
pub struct Section {
    pub name: String,
    pub note: String,
    pub entries: Vec<Entry>,
    /// It stands closed: its name has to say what is in it.
    pub folded: bool,
    /// A line under the name that is seen while the section is closed, or nothing.
    pub face: String,
}

/// The text of a record from its first section or item on: its title and head lines are the page's own.
pub fn body(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.starts_with("## ") || l.starts_with("### ") || is_item_line(l))
        .unwrap_or(lines.len());
    lines[start..].join("\n")
}

fn is_item_line(line: &str) -> bool {
    line.strip_prefix("- ")
        .is_some_and(|r| r.splitn(3, '|').count() == 3)
}

/// The kinds the head line `approve:` of a record names.
fn approve_kinds(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with("## ") || is_item_line(line) {
            break;
        }
        if let Some(rest) = line.strip_prefix("approve:") {
            out.extend(
                rest.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
    }
    out
}

/// A session id as the harness gives it: 8, 4, 4, 4 and 12 hex digits.
fn is_session_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(n, c)| match n {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// The session id that a word of a `who` text names, the agent behind it and the signs that close it.
fn named_session(word: &str) -> Option<(&str, &str, &str)> {
    let end = word.trim_end_matches([',', '.', ':', ';', ')']).len();
    let (name, after) = word.split_at(end);
    let (id, agent) = name.split_once('/').unwrap_or((name, ""));
    is_session_id(id).then_some((id, agent, after))
}

/// The session ids that one page names, so that each is shown short and no two of them alike.
struct Sessions(BTreeSet<String>);

impl Sessions {
    /// Whether the sentence of an entry says who: the one of the final verification.
    fn in_sentence(e: &Entry) -> bool {
        e.kind == t("verify.final.kind", &[])
    }

    fn of(g: &GateData) -> Sessions {
        let sections = g.first.iter().chain(g.extra).flat_map(|s| &s.entries);
        let mut ids = BTreeSet::new();
        for e in g.open.iter().chain(g.notes).chain(sections) {
            let parts = e.parts.iter().filter(|(name, _)| name == "who");
            let sentence = Sessions::in_sentence(e).then_some(&e.sentence);
            for text in parts.map(|(_, text)| text).chain(sentence) {
                let found = text.split([' ', '\n']).filter_map(named_session);
                ids.extend(found.map(|(id, ..)| id.to_string()));
            }
        }
        Sessions(ids)
    }

    /// The first 8 signs of an id, and more of them while another id of the page begins the same way.
    fn short<'a>(&self, id: &'a str) -> &'a str {
        let alike = |n: usize| {
            self.0
                .iter()
                .any(|other| other != id && other.starts_with(&id[..n]))
        };
        let mut n = 8;
        while n < id.len() && (id[..n].ends_with('-') || alike(n)) {
            n += 1;
        }
        &id[..n]
    }

    /// A text that says who, as a person reads it: a session id is cut short and named as one, and the agent
    /// that the identity names behind it stands before it. Any other name stays as it is.
    fn said(&self, text: &str) -> String {
        let word = |word: &str| {
            let Some((id, agent, after)) = named_session(word) else {
                return word.to_string();
            };
            let session = self.short(id);
            let said = match agent {
                "" => t("around.setters.by.session", &[("session", session)]),
                agent => t(
                    "around.setters.by.agent",
                    &[("session", session), ("agent", agent)],
                ),
            };
            said + after
        };
        let line = |line: &str| line.split(' ').map(word).collect::<Vec<_>>().join(" ");
        text.split('\n').map(line).collect::<Vec<_>>().join("\n")
    }

    /// The entry as the page shows it.
    fn shown(&self, e: &Entry) -> Entry {
        let mut e = e.clone();
        if Sessions::in_sentence(&e) {
            e.sentence = self.said(&e.sentence);
        }
        for (name, text) in &mut e.parts {
            if name == "who" {
                *text = self.said(text);
            }
        }
        e
    }
}

fn entry(out: &mut String, e: &Entry) {
    let sentence = e.sentence.replace('\n', "\n  ");
    out.push_str(&format!("- {} | {} | {sentence}\n", e.id, e.kind));
    for (name, text) in &e.parts {
        if text.trim().is_empty() {
            continue;
        }
        let mut lines = text.split('\n');
        out.push_str(&format!("  {name}: {}\n", lines.next().unwrap_or("")));
        for more in lines {
            out.push_str(&format!("    {more}\n"));
        }
    }
}

/// The facts of the engine's own entries, each with the key of its label.
const FACTS: [(&str, &str); 10] = [
    ("id", "flowcmd.page.fact.id"),
    ("was", "flowcmd.page.fact.was"),
    ("was-part", "flowcmd.page.fact.was_part"),
    ("before", "flowcmd.page.fact.before"),
    ("now", "flowcmd.page.fact.now"),
    ("now-part", "flowcmd.page.fact.now_part"),
    ("why", "flowcmd.page.fact.why"),
    ("who", "flowcmd.page.fact.who"),
    ("cost", "flowcmd.page.fact.cost"),
    ("waits", "flowcmd.page.fact.waits"),
];

/// The lines under the title: what the gate is, and the caution when there is one, each on a line of its own.
fn intro(g: &GateData, vals: &[(&str, &str)]) -> String {
    [t("flowcmd.page.intro", vals), g.caution.to_string()]
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The sections that the engine writes itself, as text of the record format.
fn sections_text(out: &mut String, sections: &[Section], who: &Sessions) {
    for s in sections {
        out.push_str(&format!("\n## {}\n", s.name));
        for note in [&s.face, &s.note].into_iter().filter(|x| !x.is_empty()) {
            out.push_str(&format!("note: {}\n", note));
        }
        out.push('\n');
        for e in &s.entries {
            entry(out, &who.shown(e));
        }
    }
}

/// The page data of a gate as text of the record format.
pub fn render(g: &GateData) -> String {
    let round = g.round.to_string();
    let vals = [
        ("name", g.name),
        ("kind", g.kind),
        ("round", round.as_str()),
    ];
    let mut out = format!("# {}\n\n", t("flowcmd.page.title", &vals));
    out.push_str(&format!("version: {}\n", g.round));
    out.push_str(&format!("name: {}\n", g.page));
    let kinds: BTreeSet<String> = g
        .records
        .iter()
        .flat_map(|(_, text)| approve_kinds(text))
        .collect();
    if !kinds.is_empty() {
        out.push_str(&format!(
            "approve: {}\n",
            kinds.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    // A head line of the record format is one line.
    out.push_str(&format!("intro: {}\n", intro(g, &vals).replace('\n', " ")));
    out.push_str(&format!(
        "gate-question: {}\n",
        t("flowcmd.page.question", &vals)
    ));
    for (f, key) in FACTS {
        out.push_str(&format!("fact.{f}: {}\n", t(key, &[])));
    }
    for (f, label) in g.labels {
        out.push_str(&format!("fact.{f}: {}\n", label));
    }
    let who = Sessions::of(g);
    sections_text(&mut out, g.first, &who);
    out.push_str(&format!("\n## {}\n", t("flowcmd.page.open.title", &[])));
    let note = if g.open.is_empty() {
        t("flowcmd.page.open.none", &[])
    } else {
        g.open_note.to_string()
    };
    out.push_str(&format!("note: {note}\n\n"));
    for e in g.open {
        entry(&mut out, &who.shown(e));
    }
    sections_text(&mut out, g.extra, &who);
    for (_, text) in g.records {
        let b = body(text);
        if b.trim().is_empty() {
            continue;
        }
        out.push('\n');
        // Items that stand before the first section of a record would fall into the open list, so they
        // get a section of their own.
        if !b.starts_with("## ") {
            out.push_str(&format!("## {}\n\n", t("flowcmd.page.records.title", &[])));
        }
        out.push_str(b.trim_end());
        out.push('\n');
    }
    if !g.notes.is_empty() {
        out.push_str(&format!("\n## {}\n", t("flowcmd.page.notes.title", &[])));
        out.push_str(&format!("note: {}\n\n", t("flowcmd.page.notes.note", &[])));
        for e in g.notes {
            entry(&mut out, &who.shown(e));
        }
    }
    // The texts that the parts named `old` point at.
    if !g.texts.is_empty() {
        out.push_str(&format!("\n## {}\n\n", t("flowcmd.page.texts.title", &[])));
    }
    for (name, lines) in g.texts {
        let e = Entry {
            id: row_id("text", name),
            kind: "text".into(),
            sentence: name.clone(),
            parts: vec![("more".into(), lines.join("\n"))],
        };
        entry(&mut out, &e);
    }
    out
}

/// The parts of an item the page template shows as one text; `code`, `picture`, `link` and `fold` are lists, and every
/// other part is a fact.
const FIELDS: [&str; 6] = ["quote", "more", "problem", "options", "undo", "state"];

/// The text of a promise as a snapshot keeps it, cut into its sentence and its parts, each on one line.
fn promise_lines(text: &str) -> (String, Vec<String>) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let sentence = match first.strip_prefix("- ").map(|r| r.splitn(3, '|')) {
        Some(mut cells) => cells.nth(2).unwrap_or(first).trim().to_string(),
        None => first.trim().to_string(),
    };
    let mut parts: Vec<String> = Vec::new();
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let deeper = line.starts_with("    ");
        match parts.last_mut().filter(|_| deeper) {
            Some(last) => {
                last.push(' ');
                last.push_str(line.trim());
            }
            None => parts.push(line.trim().to_string()),
        }
    }
    (sentence, parts)
}

/// One item as the template's JSON form holds it: its id, kind and sentence, the parts the template knows
/// by name, and the rest as facts. A line that is no `name: text` part joins the detail.
fn item_json(id: &str, kind: &str, sentence: &str, parts: &[(String, String)]) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(id));
    o.insert("kind".into(), json!(kind));
    o.insert("text".into(), json!(sentence));
    let mut facts: Vec<Value> = Vec::new();
    for (name, text) in parts {
        if text.trim().is_empty() {
            continue;
        }
        let field = if name.is_empty() {
            "more"
        } else {
            name.as_str()
        };
        match field {
            // A page may show several of each, so they are lists.
            "link" | "picture" | "code" | "fold" => {
                let one = match field {
                    "code" | "fold" => text.clone(),
                    _ => text.replace('\n', " "),
                };
                if let Some(list) = o.entry(field).or_insert_with(|| json!([])).as_array_mut() {
                    list.push(json!(one));
                }
            }
            // A fold whose text the page holds once: its name, the name of the text, the lines to mark and
            // those to show, and `open` for one that stands beside the sentence without a fold.
            "old" => {
                let mut line = text.lines().chain(std::iter::repeat(""));
                let mut next = || line.next().unwrap_or("");
                let mut one =
                    json!({"name": next(), "of": next(), "marks": next(), "shown": next()});
                if next() == "open" {
                    one["open"] = json!(true);
                }
                let list = o.entry("fold").or_insert_with(|| json!([]));
                if let Some(list) = list.as_array_mut() {
                    list.push(one);
                }
            }
            _ if FIELDS.contains(&field) => {
                let between = if field == "options" { " | " } else { "\n" };
                let text = text.replace('\n', between);
                let joined = match o.get(field).and_then(|v| v.as_str()) {
                    Some(old) => [old, text.as_str()].join(between),
                    None => text,
                };
                o.insert(field.into(), json!(joined));
            }
            // Both texts of a change: the sentence, then each part of the promise on a line of its own.
            "was" | "now" if kind == "change" => {
                let (first, rest) = promise_lines(text);
                facts.push(json!({"k": field, "value": first}));
                let part = [field, "part"].join("-");
                facts.extend(rest.iter().map(|l| json!({"k": part, "value": l})));
            }
            _ => facts.push(json!({"k": name, "value": text})),
        }
    }
    if !facts.is_empty() {
        o.insert("facts".into(), Value::Array(facts));
    }
    Value::Object(o)
}

/// An item of a record as the page gets it: the code with its indentation, and a mark on what an approval covers.
fn record_item(it: &Item, promises: &BTreeSet<String>) -> Value {
    let mut v = item_json(&it.id, &it.kind, &it.sentence, &it.parts);
    let code: Vec<&String> = it.code.iter().filter(|c| !c.trim().is_empty()).collect();
    if !code.is_empty() {
        v["code"] = json!(code);
    }
    if promises.contains(&it.id) {
        v["approve"] = json!(true);
    }
    v
}

/// A heading of the page while it is put together: its note, and its groups or its items.
#[derive(Default)]
struct Part {
    name: String,
    note: String,
    groups: Vec<Part>,
    items: Vec<Value>,
}

/// The part of that name, made at the end when there is none. The sections of several records that carry one
/// name are one section of the page.
fn part_named<'a>(parts: &'a mut Vec<Part>, name: &str) -> &'a mut Part {
    let at = parts.iter().position(|p| p.name == name);
    let at = at.unwrap_or_else(|| {
        parts.push(Part {
            name: name.to_string(),
            ..Part::default()
        });
        parts.len() - 1
    });
    &mut parts[at]
}

fn add_note(to: &mut String, note: &str) {
    if note.is_empty() || to.as_str() == note {
        return;
    }
    if !to.is_empty() {
        to.push(' ');
    }
    to.push_str(note);
}

/// The sections of the records in the order they first appear, with their notes, groups and items.
fn record_sections(pages: &[Page], promises: &BTreeSet<String>) -> Vec<Value> {
    let mut order: Vec<Part> = Vec::new();
    for page in pages {
        // Items before the first section stand in a section of their own, which comes first.
        let loose = t("flowcmd.page.records.title", &[]);
        if page.items.iter().any(|i| i.section.is_empty()) {
            part_named(&mut order, &loose);
        }
        for h in &page.sections {
            let s = part_named(&mut order, &h.name);
            add_note(&mut s.note, &h.note);
            for g in &h.groups {
                add_note(&mut part_named(&mut s.groups, &g.name).note, &g.note);
            }
        }
        for it in &page.items {
            let name = if it.section.is_empty() {
                &loose
            } else {
                &it.section
            };
            let s = part_named(&mut order, name);
            part_named(&mut s.groups, &it.group)
                .items
                .push(record_item(it, promises));
        }
    }
    order
        .into_iter()
        .map(|mut s| {
            // Items that stand in no group come before the groups.
            s.groups.sort_by_key(|g| !g.name.is_empty());
            let groups: Vec<Value> = s
                .groups
                .into_iter()
                .map(|g| {
                    let (id, name) = group_of(&g.name);
                    json!({"id": id, "name": name, "note": g.note, "items": g.items})
                })
                .collect();
            json!({"name": s.name, "note": s.note, "groups": groups})
        })
        .collect()
}

/// The group heading `J-1 Name` as an id and a name; a heading with no id has the empty id.
pub fn group_of(heading: &str) -> (String, String) {
    let mut words = heading.splitn(2, ' ');
    let first = words.next().unwrap_or("");
    let rest = words.next().unwrap_or("");
    let is_id = first.split_once('-').is_some_and(|(a, b)| {
        (1..=6).contains(&a.len())
            && a.chars().all(|c| c.is_ascii_alphabetic())
            && b.chars().next().is_some_and(|c| c.is_ascii_digit())
            && b.chars().all(|c| c.is_ascii_digit() || c == '.')
    });
    if is_id && !rest.is_empty() {
        (first.to_string(), rest.to_string())
    } else {
        (String::new(), heading.to_string())
    }
}

/// The head lines of a record that have a place of their own on the page, or say something to the engine only.
const HEAD: [&str; 12] = [
    "version",
    "name",
    "intro",
    "gate-question",
    "approve",
    "date",
    "author",
    "source",
    "crumbs",
    "reasons",
    "rules",
    "title",
];

/// The page data of a gate as the engine read it, in the JSON form the page template takes: the open list
/// first, then the sections of the records as parsed, then the notes. The text form and this one hold the
/// same items, so the page and the snapshot of the gate say the same.
pub fn render_json(g: &GateData, pages: &[Page]) -> Value {
    let round = g.round.to_string();
    let vals = [
        ("name", g.name),
        ("kind", g.kind),
        ("round", round.as_str()),
    ];
    let mut labels = Map::new();
    let mut strings = Map::new();
    let mut facts: Vec<Value> = Vec::new();
    for (key, val) in pages.iter().flat_map(|p| p.head.iter()) {
        if let Some(word) = key.strip_prefix("fact.") {
            labels.entry(word).or_insert_with(|| json!(val));
        } else if let Some(word) = key.strip_prefix("string.") {
            strings.entry(word).or_insert_with(|| json!(val));
        } else if !HEAD.contains(&key.as_str()) && !val.is_empty() {
            let fact = json!({"label": key, "value": val});
            if !facts.contains(&fact) {
                facts.push(fact);
            }
        }
    }
    // The engine's own words for the facts of its own entries.
    for (f, key) in FACTS {
        labels.insert(f.into(), json!(t(key, &[])));
    }
    for (f, label) in g.labels {
        labels.insert(f.clone(), json!(label));
    }
    let who = Sessions::of(g);
    let entries = |list: &[Entry]| -> Vec<Value> {
        list.iter()
            .map(|e| who.shown(e))
            .map(|e| item_json(&e.id, &e.kind, &e.sentence, &e.parts))
            .collect()
    };
    let own = |s: &Section| {
        let groups = if s.entries.is_empty() {
            json!([])
        } else {
            let mut items = entries(&s.entries);
            // A promise can stand in a section of the engine, and an approval covers it there too.
            for (item, e) in items.iter_mut().zip(&s.entries) {
                if g.promises.contains(&e.id) {
                    item["approve"] = json!(true);
                }
            }
            json!([{"id": "", "name": "", "items": items}])
        };
        let mut out = json!({"name": s.name, "note": s.note, "groups": groups});
        if s.folded {
            out["folded"] = json!(true);
        }
        if !s.face.is_empty() {
            out["face"] = json!(s.face);
        }
        out
    };
    let mut sections: Vec<Value> = g.first.iter().map(own).collect();
    let open_note = if g.open.is_empty() {
        t("flowcmd.page.open.none", &[])
    } else {
        g.open_note.to_string()
    };
    let groups = if g.open.is_empty() {
        json!([])
    } else {
        json!([{"id": "", "name": "", "items": entries(g.open)}])
    };
    sections.push(json!({
        "name": t("flowcmd.page.open.title", &[]),
        "note": open_note,
        "groups": groups,
    }));
    sections.extend(g.extra.iter().map(own));
    sections.extend(record_sections(pages, g.promises));
    if !g.notes.is_empty() {
        sections.push(json!({
            "name": t("flowcmd.page.notes.title", &[]),
            "note": t("flowcmd.page.notes.note", &[]),
            "folded": true,
            "groups": [{"id": "", "name": "", "items": entries(g.notes)}],
        }));
    }
    let mut out = Map::new();
    out.insert("title".into(), json!(t("flowcmd.page.title", &vals)));
    out.insert("version".into(), json!(g.round));
    out.insert("name".into(), json!(g.page));
    out.insert("intro".into(), json!(intro(g, &vals)));
    out.insert("gate".into(), json!(t("flowcmd.page.question", &vals)));
    out.insert("fact_labels".into(), Value::Object(labels));
    // Which items an approval covers is said on each of them, never by kind: a kind that one record names in its
    // `approve:` line can stand in another record that does not.
    out.insert("approve".into(), json!([]));
    let changes: Vec<&String> = pages.iter().flat_map(|p| p.changes.iter()).collect();
    if !changes.is_empty() {
        out.insert("changes".into(), json!(changes));
    }
    if !strings.is_empty() {
        out.insert("strings".into(), Value::Object(strings));
    }
    if !facts.is_empty() {
        out.insert("facts".into(), Value::Array(facts));
    }
    for key in ["date", "author", "source", "crumbs", "reasons"] {
        let found = pages.iter().find_map(|p| {
            p.head
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        });
        if let Some(v) = found {
            out.insert(key.into(), json!(v));
        }
    }
    if !g.texts.is_empty() {
        let texts = g
            .texts
            .iter()
            .map(|(name, lines)| (name.clone(), json!(lines)));
        out.insert("texts".into(), Value::Object(texts.collect()));
    }
    out.insert("sections".into(), Value::Array(sections));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::page::{parse, promise_set};

    #[test]
    fn a_session_id_under_who_is_read_by_a_person_in_both_forms() {
        let ids = [
            "1a2b3c4d-aaaa-bbbb-cccc-1234567890ab",
            "1a2b3c4d-dddd-eeee-ffff-1234567890ab",
            "1f0c9a2e-aaaa-bbbb-cccc-1234567890ab",
        ];
        let entry = |n: usize, who: String| Entry {
            id: format!("D-{n}"),
            kind: "decision".into(),
            sentence: "One.".into(),
            parts: vec![("who".into(), who)],
        };
        let open = [
            entry(1, ids[0].to_string()),
            entry(2, format!("{}/judge-1", ids[1])),
            entry(3, format!("Sam in {}", ids[2])),
            entry(4, "main/judge-1".to_string()),
            // The final gate says who verified in the sentence.
            Entry {
                id: "V-1".into(),
                kind: t("verify.final.kind", &[]),
                sentence: format!("Verified by {}/ver-1, asked for by {}.", ids[2], ids[2]),
                parts: vec![],
            },
        ];
        let recs = records();
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 2,
            records: &recs,
            open: &open,
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let both = [render(&g), render_json(&g, &[]).to_string()];
        for said in both {
            for shown in [
                "session 1a2b3c4d-a",
                "agent judge-1 of session 1a2b3c4d-d",
                "Sam in session 1f0c9a2e",
                "main/judge-1",
                "Verified by agent ver-1 of session 1f0c9a2e, asked for by session 1f0c9a2e.",
            ] {
                assert!(said.contains(shown), "{shown}: {said}");
            }
            for id in ids {
                assert!(!said.contains(id), "{said}");
            }
            assert!(!said.contains("1f0c9a2e-"), "{said}");
        }
    }

    const REC: &str = "# Design\n\nversion: 3\napprove: rule\n\n## Requirements\nnote: What it must do.\n\n- N-1 | promise | One.\n  more: detail\n- N-2 | rule | Two.\n";
    const REC2: &str = "# More\n\n- N-5 | promise | Five.\n";

    fn records() -> Vec<(String, String)> {
        vec![
            ("design.md".into(), REC.into()),
            ("more.md".into(), REC2.into()),
        ]
    }

    fn promises() -> BTreeSet<String> {
        ["N-1", "N-2", "N-5"].map(String::from).into()
    }

    fn change() -> Entry {
        Entry {
            id: "chg-N-1".into(),
            kind: "change".into(),
            sentence: "N-1 now says something else.".into(),
            parts: vec![
                ("was".into(), "One.\nmore: detail".into()),
                ("now".into(), "One, differently.".into()),
                ("undo".into(), "".into()),
                ("cost".into(), "an hour".into()),
            ],
        }
    }

    #[test]
    fn a_row_whose_id_is_taken_gets_its_own_and_an_id_is_never_too_long() {
        let long = "N-".to_string() + &"9".repeat(78);
        let row = |id: &str| Entry {
            id: id.into(),
            ..change()
        };
        let mut used: BTreeSet<String> = ["D-1".to_string(), long.clone()].into();
        let mut rows = vec![row("D-1"), row("D-2"), row("D-1"), row(&long), row(&long)];
        set_apart(&mut used, "list", &mut rows);
        let ids: BTreeSet<&str> = rows.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.len(), 5, "{ids:?}");
        assert!(ids.contains("list.D-1") && ids.contains("D-2") && ids.contains("list.D-1.2"));
        assert!(ids.iter().all(|i| crate::flow::page::id_ok(i)), "{ids:?}");
        let (one, two) = (row_id("cleanup", "old copy"), row_id("cleanup", "old/copy"));
        assert!(
            crate::flow::page::id_ok(&one) && one.starts_with("cleanup.old-copy~"),
            "{one}"
        );
        assert_ne!(one, two);
    }

    #[test]
    fn the_name_of_a_built_page_belongs_to_one_gate_of_one_run() {
        let long = (
            "a-long-name-of-an-intent-of-forty-letters",
            "Final_".repeat(10),
        );
        let all = [
            built_name("default", "one", "final"),
            built_name("default", "two", "final"),
            built_name("other", "one", "final"),
            built_name("default", "one", "plan"),
            built_name("default", "b-c", "a"),
            built_name("default", "c", "a-b"),
            built_name("default", "one", "___"),
            built_name("default", long.0, &long.1),
        ];
        assert!(all[0].starts_with("gate-final-one-"), "{}", all[0]);
        assert_eq!(
            all.iter().collect::<BTreeSet<_>>().len(),
            all.len(),
            "{all:?}"
        );
        // What the page tool takes.
        let sign = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(
            all.iter().all(|n| n.len() <= 60 && n.chars().all(sign)),
            "{all:?}"
        );
    }

    #[test]
    fn the_page_data_parses_and_holds_the_same_promises_as_the_records() {
        let recs = records();
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 2,
            records: &recs,
            open: &[change()],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let text = render(&g);
        let page = parse("gate-d1.md", &text).unwrap();
        let from_page = promise_set(std::slice::from_ref(&page)).unwrap();
        let from_records =
            promise_set(&[parse("a", REC).unwrap(), parse("b", REC2).unwrap()]).unwrap();
        let ids = |s: &[crate::flow::fingerprint::Promise]| {
            s.iter()
                .map(|p| (p.id.clone(), p.fp.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&from_page), ids(&from_records));
        assert_eq!(page.title, "Gate d1");
        assert!(page.head.contains(&("version".into(), "2".into())));
        assert!(page.head.contains(&("approve".into(), "rule".into())));
    }

    #[test]
    fn the_open_list_is_a_section_with_each_entry_and_its_facts() {
        let recs = records();
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 1,
            records: &recs,
            open: &[change()],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let page = parse("g.md", &render(&g)).unwrap();
        let e = page.items.iter().find(|i| i.id == "chg-N-1").unwrap();
        assert_eq!(e.section, "Open list");
        assert_eq!(e.kind, "change");
        let part = |n: &str| e.parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        assert_eq!(part("was").unwrap(), "One.\nmore: detail");
        assert_eq!(part("cost").unwrap(), "an hour");
        assert_eq!(part("undo"), None, "an empty part is left out");
    }

    #[test]
    fn an_empty_open_list_says_so_and_the_notes_come_behind_it() {
        let recs = records();
        let note = Entry {
            id: "fix-N-2".into(),
            kind: "fix".into(),
            sentence: "A clearer sentence.".into(),
            parts: vec![],
        };
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "look",
            round: 1,
            records: &recs,
            open: &[],
            open_note: "",
            notes: &[note],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let text = render(&g);
        assert!(text.contains("note: Nothing waits for your word."));
        let page = parse("g.md", &text).unwrap();
        let n = page.items.iter().find(|i| i.id == "fix-N-2").unwrap();
        assert_eq!(n.section, "Notes");
    }

    #[test]
    fn a_record_gives_its_sections_and_not_its_title_or_head() {
        let b = body(REC);
        assert!(b.starts_with("## Requirements"));
        assert!(!b.contains("# Design"));
        assert_eq!(body(REC2), "- N-5 | promise | Five.");
    }
    #[test]
    fn the_open_list_stands_before_the_sections_of_the_records_in_both_forms() {
        let recs = records();
        let pages = vec![parse("a", REC).unwrap(), parse("b", REC2).unwrap()];
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 1,
            records: &recs,
            open: &[change()],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let text = render(&g);
        let at = |needle: &str| text.find(needle).unwrap();
        assert!(at("## Open list") < at("## Requirements"));
        assert!(at("## Open list") < at("- N-5"));
        // The items of a record that has no section do not fall into the open list.
        let page = parse("g.md", &text).unwrap();
        let five = page.items.iter().find(|i| i.id == "N-5").unwrap();
        assert_eq!(five.section, "Records");
        let json = render_json(&g, &pages);
        let names: Vec<&str> = json["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Open list", "Requirements", "Records"]);
    }

    #[test]
    fn the_json_form_holds_every_item_with_its_parts_and_facts() {
        let recs = records();
        let pages = vec![parse("a", REC).unwrap(), parse("b", REC2).unwrap()];
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 2,
            records: &recs,
            open: &[change()],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let j = render_json(&g, &pages);
        assert_eq!(j["version"], 2);
        assert_eq!(j["name"], "gate-d1-first-0");
        assert_eq!(j["approve"], json!([]), "the items say it, not the kinds");
        assert_eq!(j["fact_labels"]["was"], "Approved text");
        let items: Vec<&Value> = j["sections"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|s| s["groups"].as_array().unwrap())
            .flat_map(|g| g["items"].as_array().unwrap())
            .collect();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["chg-N-1", "N-1", "N-2", "N-5"]);
        let chg = items[0];
        assert_eq!(chg["kind"], "change");
        let facts = chg["facts"].as_array().unwrap();
        assert!(facts.contains(&json!({"k": "was", "value": "One."})));
        assert!(facts.contains(&json!({"k": "was-part", "value": "more: detail"})));
        assert!(facts.iter().any(|f| f["k"] == "cost"));
        assert!(chg.get("undo").is_none(), "an empty part is left out");
        assert_eq!(
            items[1]["more"], "detail",
            "a named part of the template stays a field"
        );
        assert!(items[1..].iter().all(|i| i["approve"] == true));
        assert!(chg.get("approve").is_none());
    }

    #[test]
    fn the_json_form_loses_nothing_of_a_record() {
        const FULL: &str = "# Full\n\ndate: 2026-01-12\nowner: the team\nfact.when: Due\nstring.whyAsk: Why?\nchanges:\n- A line.\n\n## One\nnote: Of the section.\n\n### J-1 Group\nnote: Of the group.\n\n- N-1 | promise | One.\n  code:\n    if a:\n        b\n  link: a.example | A\n  link: b.example | B\n  options: a) first\n    b) second\n  when: Friday\n- N-9 | context | Nine.\n\n## Two\nnote: Nothing yet.\n";
        let recs = vec![("full.md".to_string(), FULL.to_string())];
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "design",
            round: 1,
            records: &recs,
            open: &[],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let j = render_json(&g, &[parse("full.md", FULL).unwrap()]);
        let one = &j["sections"][1];
        assert_eq!(one["note"], "Of the section.");
        assert_eq!(one["groups"][0]["note"], "Of the group.");
        assert_eq!(j["sections"][2]["note"], "Nothing yet.");
        let items = &one["groups"][0]["items"];
        assert_eq!(items[0]["code"], json!(["if a:\n    b"]));
        assert_eq!(items[0]["link"], json!(["a.example | A", "b.example | B"]));
        assert_eq!(items[0]["options"], "a) first | b) second");
        assert_eq!(items[0]["facts"], json!([{"k": "when", "value": "Friday"}]));
        assert_eq!(items[0]["approve"], true);
        assert!(items[1].get("approve").is_none());
        assert_eq!(j["changes"], json!(["A line."]));
        assert_eq!(j["strings"]["whyAsk"], "Why?");
        assert_eq!(j["fact_labels"]["when"], "Due");
        assert_eq!(j["facts"], json!([{"label": "owner", "value": "the team"}]));
    }

    #[test]
    fn a_row_whose_address_is_taken_gets_another_id_and_shows_its_own() {
        let mut used: BTreeSet<String> = [slug("chg.N.1")].into();
        let mut rows = [change()];
        set_apart(&mut used, "list", &mut rows);
        assert_eq!(rows[0].id, "list.chg-N-1");
        assert_eq!(rows[0].parts[0], ("id".to_string(), "chg-N-1".to_string()));
        let mut free = [Entry {
            id: "D-1".into(),
            ..change()
        }];
        set_apart(&mut used, "list", &mut free);
        assert_eq!(free[0].id, "D-1");
    }

    #[test]
    fn an_empty_open_list_is_a_section_with_a_note_and_no_group_in_the_json_form() {
        let recs = records();
        let pages = vec![parse("a", REC).unwrap()];
        let g = GateData {
            caution: "",
            name: "d1",
            page: "gate-d1-first-0",
            kind: "look",
            round: 1,
            records: &recs,
            open: &[],
            open_note: "",
            notes: &[],
            extra: &[],
            first: &[],
            labels: &[],
            texts: &[],
            promises: &promises(),
        };
        let j = render_json(&g, &pages);
        let open = &j["sections"][0];
        assert_eq!(open["name"], "Open list");
        assert_eq!(open["note"], "Nothing waits for your word.");
        assert_eq!(open["groups"], json!([]));
    }

    #[test]
    fn a_group_heading_with_an_id_is_split_and_one_without_is_kept() {
        assert_eq!(group_of("J-1 Rules"), ("J-1".into(), "Rules".into()));
        assert_eq!(
            group_of("Plain group"),
            (String::new(), "Plain group".into())
        );
        assert_eq!(group_of("J-1"), (String::new(), "J-1".into()));
    }
}
