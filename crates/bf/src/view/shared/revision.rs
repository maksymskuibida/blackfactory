//! The revision change list (C-17): for each revision of a record, the exact words and the non-text fields
//! that changed, worked out from the earlier versions of the record that the run log keeps in the gate
//! snapshots. The page only draws what this gives (R-8, D-65).
//!
//! A change is a JSON object on the row's `changes` list:
//! - a word of a text field: `{field, kind: "added" | "removed", revision, index, word}`; `index` counts the
//!   words of the field's plain text as it stands now. An added word is at its place in that text. A removed
//!   word is no longer in the text, so its index is the place it stood at: the word that now has this index
//!   follows it.
//! - a field that is not text: `{field, kind: "changed", revision}`.
//!
//! Words of an earlier revision keep their revision number when a later revision leaves them as they are.

use crate::events::State;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Fields that hold links, files or other lists of references and not text: a change is marked on the field.
const NON_TEXT: &[&str] = &[
    "links",
    "depends_on",
    "files",
    "delivers",
    "proves",
    "checks",
    "units",
    "covers",
    "refs",
];

fn is_rule(line: &str) -> bool {
    let l = line.trim();
    !l.is_empty() && l.contains('-') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '+'))
}

/// The plain words of a markdown source: list bullets, heading and quote marks, table bars, table rules,
/// code fences, emphasis marks, link brackets and link targets are taken out, so no word holds a marker.
/// The contents of inline code stay as they are, and a mark that opens nothing or is escaped is a letter of
/// the word, as the renderer shows it.
pub fn plain_words(md: &str) -> Vec<String> {
    let mut words = Vec::new();
    let lines: Vec<&str> = md.lines().collect();
    for (ix, raw) in lines.iter().enumerate() {
        let mut line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            continue;
        }
        if is_rule(line) {
            continue;
        }
        let table = line.starts_with('|')
            || line.ends_with('|')
            || (ix > 0 && is_rule(lines[ix - 1]))
            || lines.get(ix + 1).map(|l| is_rule(l)).unwrap_or(false);
        loop {
            let before = line;
            if let Some(r) = line.strip_prefix('>') {
                line = r.trim_start();
            }
            let hashes = line.chars().take_while(|c| *c == '#').count();
            if hashes > 0 && line[hashes..].starts_with(' ') {
                line = line[hashes..].trim_start();
            }
            for b in ["- ", "* ", "+ "] {
                if let Some(r) = line.strip_prefix(b) {
                    line = r.trim_start();
                }
            }
            let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && digits < line.len() {
                let rest = &line[digits..];
                if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
                    line = r.trim_start();
                }
            }
            for b in ["[ ] ", "[x] ", "[X] "] {
                if let Some(r) = line.strip_prefix(b) {
                    line = r.trim_start();
                }
            }
            if line == before {
                break;
            }
        }
        for w in inline_text(line, table).split_whitespace() {
            words.push(w.to_string());
        }
    }
    words
}

/// The text a line of markdown shows: marks that open and close code, emphasis, strike or a link are dropped,
/// every other character stays.
fn inline_text(line: &str, table: bool) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum K {
        Plain,
        Drop,
        Space,
        Keep,
    }
    let c: Vec<char> = line.chars().collect();
    let n = c.len();
    let mut k = vec![K::Plain; n];
    // Escapes and code spans first: what they hold is not markup.
    let mut i = 0;
    while i < n {
        if c[i] == '\\' && i + 1 < n && c[i + 1].is_ascii_punctuation() {
            k[i] = K::Drop;
            k[i + 1] = K::Keep;
            i += 2;
            continue;
        }
        if c[i] == '`' {
            let mut l = 0;
            while i + l < n && c[i + l] == '`' {
                l += 1;
            }
            let mut j = i + l;
            let mut close = None;
            while j < n {
                if c[j] == '`' {
                    let mut m = 0;
                    while j + m < n && c[j + m] == '`' {
                        m += 1;
                    }
                    if m == l {
                        close = Some(j);
                        break;
                    }
                    j += m;
                } else {
                    j += 1;
                }
            }
            match close {
                Some(j) => {
                    k[i..i + l].fill(K::Drop);
                    k[i + l..j].fill(K::Keep);
                    k[j..j + l].fill(K::Drop);
                    i = j + l;
                }
                None => {
                    k[i..i + l].fill(K::Keep);
                    i += l;
                }
            }
            continue;
        }
        i += 1;
    }
    // Links and images: `[text](target)`; a bracket that opens no link is a letter.
    for i in 0..n {
        if c[i] != '[' || k[i] != K::Plain {
            continue;
        }
        let mut depth = 0;
        let mut close = None;
        for j in i..n {
            if k[j] != K::Plain {
                continue;
            }
            if c[j] == '[' {
                depth += 1;
            } else if c[j] == ']' {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
        }
        let Some(j) = close else { continue };
        if j + 1 >= n || c[j + 1] != '(' || k[j + 1] != K::Plain {
            continue;
        }
        let mut pd = 0;
        let mut end = None;
        for e in j + 1..n {
            if k[e] != K::Plain {
                continue;
            }
            if c[e] == '(' {
                pd += 1;
            } else if c[e] == ')' {
                pd -= 1;
                if pd == 0 {
                    end = Some(e);
                    break;
                }
            }
        }
        let Some(e) = end else { continue };
        k[i] = K::Drop;
        k[j..=e].fill(K::Drop);
        if i > 0 && c[i - 1] == '!' && k[i - 1] == K::Plain {
            k[i - 1] = K::Drop;
        }
    }
    // Emphasis and strike: a run of marks opens only when a run of the same mark and length closes it.
    let mut runs: Vec<(usize, usize, char)> = Vec::new();
    let mut i = 0;
    while i < n {
        if matches!(c[i], '*' | '_' | '~') && k[i] == K::Plain {
            let mut l = 1;
            while i + l < n && c[i + l] == c[i] && k[i + l] == K::Plain {
                l += 1;
            }
            runs.push((i, l, c[i]));
            i += l;
        } else {
            i += 1;
        }
    }
    let word = |x: char| x.is_alphanumeric();
    let mut used = vec![false; runs.len()];
    for a in 0..runs.len() {
        if used[a] {
            continue;
        }
        let (s, l, m) = runs[a];
        let ok_len = if m == '~' { l <= 2 } else { l <= 3 };
        let next = c.get(s + l).copied();
        if !ok_len || next.map(|x| x.is_whitespace()).unwrap_or(true) {
            continue;
        }
        if m == '_' && s > 0 && word(c[s - 1]) {
            continue;
        }
        for b in a + 1..runs.len() {
            let (s2, l2, m2) = runs[b];
            if used[b] || m2 != m || l2 != l {
                continue;
            }
            if c[s2 - 1].is_whitespace() || s2 == s + l {
                continue;
            }
            if m == '_' && c.get(s2 + l2).map(|x| word(*x)).unwrap_or(false) {
                continue;
            }
            used[a] = true;
            used[b] = true;
            k[s..s + l].fill(K::Drop);
            k[s2..s2 + l2].fill(K::Drop);
            break;
        }
    }
    if table {
        for i in 0..n {
            if c[i] == '|' && k[i] == K::Plain {
                k[i] = K::Space;
            }
        }
    }
    let mut out = String::new();
    for i in 0..n {
        match k[i] {
            K::Drop => {}
            K::Space => out.push(' '),
            _ => out.push(c[i]),
        }
    }
    out
}

/// One step of the difference between two word lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Keep,
    /// A word of the earlier text that is gone.
    Del,
    /// A word of the later text that is new.
    Add,
}

/// The difference of two word lists by a longest common subsequence: the steps in order, each with the index of
/// its word in the earlier list (Keep, Del) or the later list (Keep, Add).
fn lcs_ops(old: &[String], new: &[String]) -> Vec<Op> {
    let (n, m) = (old.len(), new.len());
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if old[i] == new[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut ops = Vec::new();
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            ops.push(Op::Keep);
            i += 1;
            j += 1;
        } else if i < n && (j == m || t[i + 1][j] >= t[i][j + 1]) {
            ops.push(Op::Del);
            i += 1;
        } else {
            ops.push(Op::Add);
            j += 1;
        }
    }
    ops
}

/// The words that differ between two plain texts, as `(kind, index, word)`: an added word with its index in the
/// later list, a removed word with the index in the later list it stood before.
pub fn diff_words(old: &[String], new: &[String]) -> Vec<(&'static str, usize, String)> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    for op in lcs_ops(old, new) {
        match op {
            Op::Keep => {
                i += 1;
                j += 1;
            }
            Op::Del => {
                out.push(("removed", j, old[i].clone()));
                i += 1;
            }
            Op::Add => {
                out.push(("added", j, new[j].clone()));
                j += 1;
            }
        }
    }
    out
}

/// What the revisions so far say about one field of one record.
#[derive(Default)]
struct FieldTrack {
    words: Vec<String>,
    /// The revision that added each word of `words`, if one did.
    marks: Vec<Option<u32>>,
    /// Words taken out: revision, the index they stood before, the word.
    removed: Vec<(u32, usize, String)>,
    /// Revisions that changed the field, for a field that is not text.
    changed: Vec<u32>,
}

#[derive(Default)]
struct RecordTrack {
    order: Vec<String>,
    fields: BTreeMap<String, FieldTrack>,
}

/// The value of a text field as one markdown source: a string, or the items of a list of strings one per line.
fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::Null => Some(String::new()),
        Value::String(x) => Some(x.clone()),
        Value::Array(a) if a.iter().all(|x| x.is_string()) => Some(
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

fn is_text(name: &str, a: &Value, b: &Value) -> bool {
    !NON_TEXT.contains(&name) && text_of(a).is_some() && text_of(b).is_some()
}

impl RecordTrack {
    fn start(rec: &Value) -> RecordTrack {
        let mut t = RecordTrack::default();
        if let Some(o) = rec.as_object() {
            for (k, v) in o {
                if k == "id" {
                    continue;
                }
                let mut f = FieldTrack::default();
                if !NON_TEXT.contains(&k.as_str()) {
                    if let Some(x) = text_of(v) {
                        f.words = plain_words(&x);
                        f.marks = vec![None; f.words.len()];
                    }
                }
                t.order.push(k.clone());
                t.fields.insert(k.clone(), f);
            }
        }
        t
    }

    /// Move to the next version of the record, as revision `rev`.
    fn step(&mut self, old: &Value, new: &Value, rev: u32) {
        let empty = Map::new();
        let (o, n) = (
            old.as_object().unwrap_or(&empty),
            new.as_object().unwrap_or(&empty),
        );
        let mut names: Vec<String> = self.order.clone();
        for k in n.keys() {
            if k != "id" && !names.contains(k) {
                names.push(k.clone());
            }
        }
        for name in &names {
            let (a, b) = (
                o.get(name).unwrap_or(&Value::Null),
                n.get(name).unwrap_or(&Value::Null),
            );
            if a == b {
                continue;
            }
            let f = self.fields.entry(name.clone()).or_default();
            if !is_text(name, a, b) {
                f.changed.push(rev);
                continue;
            }
            let new_words = plain_words(&text_of(b).unwrap_or_default());
            let ops = lcs_ops(&f.words, &new_words);
            // Where each boundary between words of the earlier text lands in the later text.
            let mut bound = vec![0usize; f.words.len() + 1];
            let mut marks = Vec::with_capacity(new_words.len());
            let (mut i, mut j) = (0, 0);
            let mut removed = Vec::new();
            for op in ops {
                bound[i] = j;
                match op {
                    Op::Keep => {
                        marks.push(f.marks[i]);
                        i += 1;
                        j += 1;
                    }
                    Op::Del => {
                        removed.push((rev, j, f.words[i].clone()));
                        i += 1;
                    }
                    Op::Add => {
                        marks.push(Some(rev));
                        j += 1;
                    }
                }
            }
            bound[i] = j;
            for r in f.removed.iter_mut() {
                r.1 = bound[r.1.min(bound.len() - 1)];
            }
            f.removed.extend(removed);
            f.words = new_words;
            f.marks = marks;
        }
        // Words and boundaries of fields that did not change keep their places.
    }

    fn changes(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for name in &self.order {
            let Some(f) = self.fields.get(name) else {
                continue;
            };
            for rev in &f.changed {
                out.push(json!({"field": name, "kind": "changed", "revision": rev}));
            }
            let mut items: Vec<(usize, u8, Value)> = Vec::new();
            for (idx, m) in f.marks.iter().enumerate() {
                if let Some(rev) = m {
                    items.push((idx, 1, json!({"field": name, "kind": "added", "revision": rev, "index": idx, "word": f.words[idx]})));
                }
            }
            for (rev, idx, w) in &f.removed {
                items.push((*idx, 0, json!({"field": name, "kind": "removed", "revision": rev, "index": idx, "word": w})));
            }
            items.sort_by_key(|(i, k, _)| (*i, *k));
            out.extend(items.into_iter().map(|x| x.2));
        }
        // Fields a later revision brought in come after the ones the record began with.
        for (name, f) in &self.fields {
            if self.order.contains(name) {
                continue;
            }
            for rev in &f.changed {
                out.push(json!({"field": name, "kind": "changed", "revision": rev}));
            }
            for (idx, m) in f.marks.iter().enumerate() {
                if let Some(rev) = m {
                    out.push(json!({"field": name, "kind": "added", "revision": rev, "index": idx, "word": f.words[idx]}));
                }
            }
            for (rev, idx, w) in &f.removed {
                out.push(json!({"field": name, "kind": "removed", "revision": rev, "index": idx, "word": w}));
            }
        }
        out
    }
}

/// The change list of each record over the revisions given in order, each as its number and its snapshot
/// (`{id: {rec, ..}}`, as the gates keep them). A record new in a revision has no changes from it; a record
/// with none returns an empty list. Entries of a snapshot with no `rec` are left out.
pub fn revision_changes(revs: &[(u32, &Value)]) -> BTreeMap<String, Vec<Value>> {
    let mut tracks: BTreeMap<String, (RecordTrack, Value)> = BTreeMap::new();
    for (rev, snap) in revs {
        let Some(map) = snap.as_object() else {
            continue;
        };
        for (id, e) in map {
            let Some(rec) = e.get("rec").filter(|r| r.is_object()) else {
                continue;
            };
            match tracks.get_mut(id) {
                None => {
                    tracks.insert(id.clone(), (RecordTrack::start(rec), rec.clone()));
                }
                Some((t, prev)) => {
                    if prev != rec {
                        t.step(prev, rec, *rev);
                        *prev = rec.clone();
                    }
                }
            }
        }
    }
    tracks
        .into_iter()
        .map(|(id, (t, _))| (id, t.changes()))
        .collect()
}

/// The change lists of the records of a gate kind (and reference), read from the snapshots of the gate's rounds
/// in the log, the revision being the round number of the gate whose snapshot first held the new version.
pub fn gate_revisions(st: &State, kind: &str, refr: Option<&str>) -> BTreeMap<String, Vec<Value>> {
    gate_revisions_with(st, kind, refr, None, None)
}

/// Like `gate_revisions`, but only the rounds up to `max_round`, and with the records as they stand now
/// (`live`, a snapshot) as one revision after them, for a page whose records no gate holds yet.
pub fn gate_revisions_with(
    st: &State,
    kind: &str,
    refr: Option<&str>,
    max_round: Option<u32>,
    live: Option<&Value>,
) -> BTreeMap<String, Vec<Value>> {
    let mut gates: Vec<&crate::events::Gate> = st
        .gates
        .iter()
        .filter(|g| g.kind == kind && g.refr.as_deref() == refr)
        .filter(|g| max_round.map(|m| g.round <= m).unwrap_or(true))
        .collect();
    gates.sort_by_key(|g| (g.round, g.open_seq));
    let mut revs: Vec<(u32, &Value)> = gates.iter().map(|g| (g.round, &g.snapshot)).collect();
    if let Some(l) = live {
        let n = revs.last().map(|r| r.0 + 1).unwrap_or(1);
        revs.push((n, l));
    }
    revision_changes(&revs)
}

/// The revisions of a gate's document, oldest first, up to `upto` (the one on the page): each as `{n}`, with
/// `note` when the round before was sent back with a note, since that note is what this revision answers. The
/// numbers are the ones the change lists carry, so the page can match a change to its revision.
pub fn revision_list(st: &State, kind: &str, refr: Option<&str>, upto: u32) -> Vec<Value> {
    let gates: Vec<&crate::events::Gate> = st
        .gates
        .iter()
        .filter(|g| g.kind == kind && g.refr.as_deref() == refr)
        .collect();
    let mut rounds: Vec<u32> = gates
        .iter()
        .map(|g| g.round)
        .filter(|r| *r <= upto)
        .collect();
    rounds.push(upto.max(1));
    rounds.sort_unstable();
    rounds.dedup();
    rounds
        .into_iter()
        .map(|n| {
            let asked = gates
                .iter()
                .filter(|g| g.round + 1 == n && g.status == "rejected" && !g.note.trim().is_empty())
                .max_by_key(|g| g.open_seq)
                .map(|g| g.note.trim().to_string());
            match asked {
                Some(note) => json!({"n": n, "note": note}),
                None => json!({"n": n}),
            }
        })
        .collect()
}
