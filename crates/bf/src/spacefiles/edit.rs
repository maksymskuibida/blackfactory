//! The edit copy and the look at the files in force (C-13, D-65, TH-1): `bf space edit` makes a copy of a
//! space's rules, templates and documents, `diff` lists the change with its hash, `accept` writes exactly
//! the bytes it hashed on the human's words, `drop` ends the wait, and the look puts back every write the
//! engine did not make, keeping the text it found outside the project.

use super::{
    accepted, accepted_in, accepted_text, accepted_text_of, check_limit_in, space_dir, Accepted,
    Change, MAX_BYTES, MAX_FILES,
};
use crate::events::{self, Event, Scope};
use crate::lock::guards;
use crate::refusal::{from_key, Refusal, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

mod look;
mod read;
mod stamps;

pub use look::{
    look, look_cx, look_quiet, look_state, put_back, put_back_rows, put_back_rows_cx,
    put_back_texts, removed_by_word, row_line, Looked, PutBack,
};
pub use read::invisible;
use read::{
    bad_char, code_of, escape_text, hash_of_change, line_diff, odd_code, read_nofollow, rel_of,
    walk_entries, Delta, Found, NOT_WALKED,
};

/// The folders the edit copy holds: the code knowledge is the engine's own and never changed by hand.
pub const EDIT_FOLDERS: [&str; 3] = ["rules", "templates", "documents"];

/// The most bytes of one text found that the state folder keeps (D-48). A longer one stays where it was found.
pub const KEPT_TEXT_MAX: usize = 1024 * 1024;
/// The most bytes of texts found that the state folder keeps for one space (D-48). One that no longer fits stays where it was
/// found, and none is given up for it.
pub const KEPT_SPACE_MAX: u64 = 100 * 1024 * 1024;

/// The most a file is read, so a file grown by a hidden write costs a bounded read.
const READ_CAP: u64 = 2 * MAX_BYTES;

/// Whether an agent is given the text of the file: a rule or a template always, a document by its kind.
pub fn doc_read(rel: &str) -> bool {
    if !rel.starts_with("documents/") {
        return true;
    }
    super::layers::is_text_name(rel)
}

// ---- places ----

fn layout_of(p: &Project, space: &str) -> crate::store::layout::Layout {
    let mut l = p.layout.clone();
    l.space = space.to_string();
    l
}

/// The folder of a space's one edit copy.
pub fn edit_dir(p: &Project, space: &str) -> PathBuf {
    layout_of(p, space).space_bf().join("edit")
}

fn state_of(p: &Project, space: &str) -> PathBuf {
    layout_of(p, space).space_state(&p.state_dir())
}

fn base_file(p: &Project, space: &str) -> PathBuf {
    state_of(p, space).join("edit-base.json")
}

fn found_dir(p: &Project, space: &str) -> PathBuf {
    state_of(p, space).join("found")
}

fn lock(cx: &mut Cx) -> R<guards::Workspace<'_>> {
    guards::workspace(cx, &t("lock.step.write_workspace_log", &[]))
}

fn in_scope(rel: &str) -> bool {
    rel.split('/')
        .next()
        .is_some_and(|f| EDIT_FOLDERS.contains(&f))
        && super::path_ok(rel)
}

// ---- the edit copy ----

pub(crate) fn read_base(p: &Project, space: &str) -> Option<(String, BTreeMap<String, String>)> {
    let v: Value = serde_json::from_slice(&std::fs::read(base_file(p, space)).ok()?).ok()?;
    let files = v["files"]
        .as_object()?
        .iter()
        .filter_map(|(k, h)| h.as_str().map(|h| (k.clone(), h.to_string())))
        .collect();
    Some((v["made"].as_str().unwrap_or("").to_string(), files))
}

pub(crate) fn has_copy(p: &Project, space: &str) -> bool {
    std::fs::symlink_metadata(edit_dir(p, space)).is_ok()
}

fn remove_copy(p: &Project, space: &str) {
    let dir = edit_dir(p, space);
    if let Ok(m) = std::fs::symlink_metadata(&dir) {
        if m.is_dir() {
            let _ = std::fs::remove_dir_all(&dir);
        } else {
            let _ = std::fs::remove_file(&dir);
        }
    }
    let _ = std::fs::remove_file(base_file(p, space));
}

fn scoped(acc: &BTreeMap<String, Accepted>) -> BTreeMap<String, Accepted> {
    acc.iter()
        .filter(|(k, _)| in_scope(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// `bf space edit`: make the space's one edit copy from the files in force when none exists.
pub fn make_copy(cx: &mut Cx, space: &str) -> R<Value> {
    let p = &cx.project().clone();
    let mut held = lock(cx)?;
    if has_copy(p, space) {
        let at = read_base(p, space).map(|b| b.0).unwrap_or_default();
        let st = crate::state::workspace::replay_workspace(p)?;
        return Ok(json!({"made": false, "at": at, "listed": st.waiting.contains_key(space)}));
    }
    let stuck: Vec<Value> = look_quiet(held.cx()).iter().map(Refusal::to_json).collect();
    let acc = scoped(&accepted(p, space)?);
    let dir = edit_dir(p, space);
    std::fs::create_dir_all(&dir)?;
    let mut files = serde_json::Map::new();
    for (path, a) in &acc {
        if let Some(bytes) = accepted_text(p, space, path) {
            util::atomic_write(&dir.join(path), &bytes)?;
            files.insert(path.clone(), json!(a.hash));
        }
    }
    let now = util::now();
    if let Some(d) = base_file(p, space).parent() {
        std::fs::create_dir_all(d)?;
    }
    util::atomic_write(
        &base_file(p, space),
        json!({"made": now, "files": files}).to_string().as_bytes(),
    )?;
    Ok(json!({"made": true, "at": now, "count": files.len(),
        "path": p.layout.root_relative(&dir), "not_put_back": stuck}))
}

/// What one scan of the edit copy found: the sizes of its regular files, what is not regular, and the
/// files that lie outside the three folders. Its files are read once, later, by `read_files`.
struct CopyScan {
    sizes: BTreeMap<String, u64>,
    odd: Vec<(String, &'static str)>,
    stray: Vec<String>,
    files: BTreeMap<String, Vec<u8>>,
}

fn scan_copy(p: &Project, space: &str) -> R<CopyScan> {
    let dir = edit_dir(p, space);
    let m = std::fs::symlink_metadata(&dir)
        .map_err(|_| from_key("cli.refusal.space_edit.no_copy", &[]))?;
    let mut s = CopyScan {
        sizes: BTreeMap::new(),
        odd: Vec::new(),
        stray: Vec::new(),
        files: BTreeMap::new(),
    };
    if !m.is_dir() {
        s.odd.push((".".to_string(), odd_code(&dir, &m)));
        return Ok(s);
    }
    let mut entries = Vec::new();
    walk_entries(&dir, &dir, 0, &mut entries);
    for (rel, f) in entries {
        // The walk names what lies in the copy, and the copy itself has no name there.
        let rel = match rel.is_empty() {
            true => p.layout.root_relative(&dir),
            false => rel,
        };
        match f {
            Found::File(n) if in_scope(&rel) => {
                s.sizes.insert(rel, n);
            }
            Found::File(_) => s.stray.push(rel),
            Found::Odd { code, .. } => s.odd.push((rel, code)),
        }
    }
    Ok(s)
}

fn read_files(p: &Project, space: &str, s: &mut CopyScan) -> R<()> {
    let dir = edit_dir(p, space);
    let paths: Vec<String> = s.sizes.keys().cloned().collect();
    for rel in paths {
        match read_nofollow(&dir.join(&rel)) {
            Ok(b) => {
                s.files.insert(rel, b);
            }
            Err(_) => s.odd.push((rel, "other")),
        }
    }
    Ok(())
}

/// Refuse a copy with a folder that the walk did not go into: what lies there would go with the copy, and nobody had seen it.
fn refuse_not_walked(s: &CopyScan) -> R<()> {
    let Some((path, code)) = s.odd.iter().find(|(_, code)| NOT_WALKED.contains(code)) else {
        return Ok(());
    };
    let why = t(&format!("cli.put_back.found.{code}"), &[]);
    let places = [("path", path.as_str()), ("why", &why)];
    Err(from_key("cli.refusal.space_edit.not_walked", &places))
}

fn refuse_odd(s: &CopyScan) -> R<()> {
    refuse_not_walked(s)?;
    if !s.odd.is_empty() {
        let list: Vec<String> = s
            .odd
            .iter()
            .map(|(path, code)| {
                format!("{path} ({})", t(&format!("cli.put_back.found.{code}"), &[]))
            })
            .collect();
        return Err(from_key(
            "cli.refusal.space_edit.not_regular",
            &[("paths", &list.join(", "))],
        ));
    }
    if let Some(path) = s.stray.first() {
        return Err(from_key(
            "cli.refusal.space_edit.bad_path",
            &[("path", path)],
        ));
    }
    Ok(())
}

fn limit_refusal(files: usize, bytes: u64, since: bool) -> crate::refusal::Fail {
    from_key(
        "cli.refusal.space_edit.too_large",
        &[
            ("files", &files.to_string()),
            ("bytes", &bytes.to_string()),
            ("max_files", &MAX_FILES.to_string()),
            ("max_bytes", &MAX_BYTES.to_string()),
            (
                "since",
                &if since {
                    t("cli.refusal.space_edit.too_large.since", &[])
                } else {
                    String::new()
                },
            ),
        ],
    )
}

/// The limit against the sizes of the copy as the disk gave them, before any file is read.
fn precheck_sizes(acc: &BTreeMap<String, Accepted>, s: &CopyScan) -> R<()> {
    let mut files = 0usize;
    let mut bytes = 0u64;
    for (k, a) in acc {
        if !in_scope(k) {
            files += 1;
            bytes += a.size;
        }
    }
    files += s.sizes.len();
    bytes += s.sizes.values().sum::<u64>();
    if files > MAX_FILES || bytes > MAX_BYTES {
        return Err(limit_refusal(files, bytes, false));
    }
    Ok(())
}

fn deltas_of(
    p: &Project,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    s: &CopyScan,
) -> Vec<Delta> {
    let mut out = Vec::new();
    for (path, bytes) in &s.files {
        match acc.get(path) {
            None => out.push(Delta {
                path: path.clone(),
                word: "new",
                old: None,
                new: Some(bytes.clone()),
                old_size: 0,
                new_size: bytes.len() as u64,
            }),
            Some(a) if a.hash != util::sha256_hex(bytes) => out.push(Delta {
                path: path.clone(),
                word: "changed",
                old: accepted_text(p, space, path),
                new: Some(bytes.clone()),
                old_size: a.size,
                new_size: bytes.len() as u64,
            }),
            _ => {}
        }
    }
    for (path, a) in acc {
        if in_scope(path) && !s.files.contains_key(path) {
            out.push(Delta {
                path: path.clone(),
                word: "deleted",
                old: accepted_text(p, space, path),
                new: None,
                old_size: a.size,
                new_size: 0,
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn text_of(b: &Option<Vec<u8>>) -> String {
    b.as_ref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn check_rule_blocks(deltas: &[Delta]) -> R<()> {
    for d in deltas {
        if !(d.path.starts_with("rules/") && d.path.ends_with(".md")) {
            continue;
        }
        let (old, new) = (text_of(&d.old), text_of(&d.new));
        let mut ids: BTreeSet<String> = super::rules::ids(&old).into_iter().collect();
        ids.extend(super::rules::ids(&new));
        for id in ids {
            let block = |text: &str| {
                super::rules::find(text, &id)
                    .ok()
                    .flatten()
                    .map(|(a, b)| text[a..b].to_string())
            };
            if block(&old) != block(&new) {
                return Err(from_key(
                    "cli.refusal.space_edit.rule_block",
                    &[("file", &d.path), ("id", &id)],
                ));
            }
        }
    }
    Ok(())
}

fn check_characters(deltas: &[Delta]) -> R<()> {
    for d in deltas {
        if d.new.is_none() || !doc_read(&d.path) {
            continue;
        }
        if let Some((line, c)) = bad_char(&text_of(&d.new)) {
            return Err(from_key(
                "cli.refusal.space_edit.invisible",
                &[
                    ("file", &d.path),
                    ("line", &line.to_string()),
                    ("code", &format!("U+{}", code_of(c))),
                ],
            ));
        }
    }
    Ok(())
}

fn check_base(
    p: &Project,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    deltas: &[Delta],
) -> R<()> {
    let base = read_base(p, space).map(|b| b.1).unwrap_or_default();
    for d in deltas {
        if base.get(&d.path) != acc.get(&d.path).map(|a| &a.hash) {
            return Err(from_key(
                "cli.refusal.space_edit.base_moved",
                &[("file", &d.path)],
            ));
        }
    }
    Ok(())
}

fn changes_of(deltas: &[Delta]) -> Vec<Change> {
    deltas
        .iter()
        .map(|d| match &d.new {
            Some(b) => Change::put(&d.path, b.clone()),
            None => Change::remove(&d.path),
        })
        .collect()
}

/// The intents of the space that build.
pub fn building_intents(cx: &mut Cx, space: &str) -> Vec<String> {
    let Ok(reg) = cx.registry_now().cloned() else {
        return Vec::new();
    };
    reg.of_space(space)
        .into_iter()
        .filter(|(_, i)| !i.archived)
        .filter(|(n, _)| {
            crate::standing::stage::derive(cx, space, n)
                .is_ok_and(|d| d.state == crate::standing::stage::State::Building)
        })
        .map(|(n, _)| n)
        .collect()
}

fn listed_event(cx: &Cx, space: &str) -> R<Option<(u64, String)>> {
    let log = cx.workspace_log()?;
    Ok(log
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == "space.edit.listed" && e["space"] == space)
        .map(|e| {
            (
                e["seq"].as_u64().unwrap_or(0),
                e["change"].as_str().unwrap_or("").to_string(),
            )
        }))
}

/// `bf space edit diff`: the whole difference of the edit copy, listed with its hash.
pub fn diff(cx: &mut Cx, space: &str) -> R<Value> {
    let p = &cx.project().clone();
    let mut held = lock(cx)?;
    let stuck: Vec<Value> = look_quiet(held.cx()).iter().map(Refusal::to_json).collect();
    let mut s = scan_copy(p, space)?;
    refuse_odd(&s)?;
    let acc = accepted(p, space)?;
    precheck_sizes(&acc, &s)?;
    read_files(p, space, &mut s)?;
    refuse_odd(&s)?;
    let deltas = deltas_of(p, space, &acc, &s);
    let rows = put_back_rows_cx(held.cx(), space);
    let building = building_intents(held.cx(), space);
    if deltas.is_empty() {
        return Ok(
            json!({"none": true, "files": [], "building": building, "put_back": rows,
            "not_put_back": stuck}),
        );
    }
    check_characters(&deltas)?;
    check_rule_blocks(&deltas)?;
    check_base(p, space, &acc, &deltas)?;
    let changes = changes_of(&deltas);
    if let Err(crate::refusal::Fail::Refused(_)) = check_limit_in(&acc, &changes) {
        let (files, bytes) = super::totals_after(&acc, &changes);
        return Err(limit_refusal(files, bytes, false));
    }
    let change = hash_of_change(&deltas);
    let st = crate::state::workspace::replay_workspace(p)?;
    let waiting = st.waiting.get(space).cloned();
    let files: Vec<Value> = deltas
        .iter()
        .map(|d| {
            let read = doc_read(&d.path);
            let lines: Vec<Value> = if read {
                line_diff(&text_of(&d.old), &text_of(&d.new))
                    .into_iter()
                    .map(|(sign, text)| json!({"sign": sign.to_string(), "text": text}))
                    .collect()
            } else {
                Vec::new()
            };
            json!({"path": d.path, "word": d.word, "read": read,
                "old_size": d.old_size, "new_size": d.new_size, "lines": lines})
        })
        .collect();
    if let Some(w) = waiting.as_ref().filter(|w| w.change == change) {
        return Ok(
            json!({"none": false, "files": files, "change": change, "still_listed": true,
            "at": w.at, "relisted": false, "building": building, "put_back": rows,
            "not_put_back": stuck}),
        );
    }
    let map: BTreeMap<&str, &str> = deltas.iter().map(|d| (d.path.as_str(), d.word)).collect();
    let paths: Vec<&str> = deltas.iter().map(|d| d.path.as_str()).collect();
    let ev = crate::context::record::append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "space.edit.listed",
            json!({"space": space, "change": change, "paths": paths, "files": map}),
        ),
    )?;
    Ok(
        json!({"none": false, "files": files, "change": change, "still_listed": false,
        "at": ev["at"], "relisted": waiting.is_some(), "building": building, "put_back": rows,
        "not_put_back": stuck}),
    )
}

/// `bf space edit accept`: write exactly the bytes the listing hashed, on the human's own words.
pub fn accept(cx: &mut Cx, ctx: &crate::session::Ctx, space: &str, quote: &str) -> R<Value> {
    let p = &cx.project().clone();
    let mut held = lock(cx)?;
    look_quiet(held.cx());
    let mut s = scan_copy(p, space)?;
    refuse_odd(&s)?;
    let st = crate::state::workspace::replay_workspace(p)?;
    let Some(waiting) = st.waiting.get(space).cloned() else {
        return Err(from_key("cli.refusal.space_edit.not_listed", &[]));
    };
    let acc = accepted_in(&st, space);
    precheck_sizes(&acc, &s)?;
    // Each file is read once; the bytes hashed here are the bytes written below.
    read_files(p, space, &mut s)?;
    refuse_odd(&s)?;
    let deltas = deltas_of(p, space, &acc, &s);
    if deltas.is_empty() || hash_of_change(&deltas) != waiting.change {
        return Err(from_key("cli.refusal.space_edit.changed_since", &[]));
    }
    check_base(p, space, &acc, &deltas)?;
    let changes = changes_of(&deltas);
    if let Err(crate::refusal::Fail::Refused(_)) = check_limit_in(&acc, &changes) {
        let (files, bytes) = super::totals_after(&acc, &changes);
        return Err(limit_refusal(files, bytes, true));
    }
    // Before the human's words are used up. The look above left in its place what it could not keep.
    super::check_places(p, space, &acc, &changes)?;
    let (seq, _) = listed_event(held.cx(), space)?.unwrap_or((0, String::new()));
    let said = crate::decisions::message::decide_listed(
        held.cx(),
        ctx,
        crate::decisions::Kind::SpaceFiles,
        quote,
        space,
        None,
        true,
        false,
        Some(&waiting.change),
        seq,
    )
    .map_err(elsewhere)?;
    let building = building_intents(held.cx(), space);
    let map: BTreeMap<&str, &str> = deltas.iter().map(|d| (d.path.as_str(), d.word)).collect();
    let fields = json!({"change": waiting.change, "log": said.log, "turn": said.seq,
        "quote": said.quote, "files": map});
    let w = super::write(
        p,
        held.lock(),
        space,
        &changes,
        "space.edit.accepted",
        fields,
    )?;
    remove_copy(p, space);
    said.release();
    let files: Vec<Value> = deltas
        .iter()
        .map(|d| json!({"path": d.path, "word": d.word, "hash": w.hashes.get(&d.path)}))
        .collect();
    Ok(
        json!({"accepted": true, "space": space, "change": waiting.change, "files": files,
        "building": building, "quote": said.quote, "message": said.text, "turn": said.seq}),
    )
}

/// A message of another session or of an intent's log is told as that, and any other refusal stays.
fn elsewhere(f: crate::refusal::Fail) -> crate::refusal::Fail {
    if let crate::refusal::Fail::Refused(r) = &f {
        for stem in [
            "decisions.turn.not_this_session",
            "decisions.turn.space_files_place",
        ] {
            if r.because == t(&format!("{stem}.because"), &[]) {
                return from_key("cli.refusal.space_edit.message_elsewhere", &[]);
            }
        }
    }
    f
}

/// `bf space edit drop`: remove the edit copy and end the wait, with no words, because nothing in force changes.
pub fn drop_copy(cx: &mut Cx, space: &str) -> R<Value> {
    let p = &cx.project().clone();
    let _held = lock(cx)?;
    if !has_copy(p, space) {
        return Ok(json!({"dropped": false}));
    }
    events::require_writable(p, events::Place::Workspace)?;
    let st = crate::state::workspace::replay_workspace(p)?;
    let change = st
        .waiting
        .get(space)
        .map(|w| w.change.clone())
        .unwrap_or_default();
    remove_copy(p, space);
    crate::context::record::append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "space.edit.dropped",
            json!({"space": space, "change": change}),
        ),
    )?;
    Ok(json!({"dropped": true, "change": change}))
}
