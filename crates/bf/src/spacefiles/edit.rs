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
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

mod stamps;

/// The folders the edit copy holds: the code knowledge is the engine's own and never changed by hand.
pub const EDIT_FOLDERS: [&str; 3] = ["rules", "templates", "documents"];

/// The most bytes of one text found that the state folder keeps (D-48).
pub const KEPT_TEXT_MAX: usize = 1024 * 1024;
/// The most bytes of texts found that the state folder keeps for one space (D-48).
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

// ---- reading without following a link ----

/// What a walk found at a path: a regular file with its size, or anything else with its kind code.
#[derive(Clone, Debug)]
enum Found {
    File(u64),
    Odd {
        code: &'static str,
        target: Option<String>,
    },
}

fn odd_code(path: &Path, m: &std::fs::Metadata) -> &'static str {
    let ft = m.file_type();
    if ft.is_symlink() {
        match std::fs::metadata(path) {
            Ok(t) if t.is_dir() => "link_folder",
            Ok(_) => "link_file",
            Err(_) => "link_none",
        }
    } else if ft.is_fifo() {
        "fifo"
    } else if ft.is_socket() {
        "socket"
    } else if ft.is_block_device() || ft.is_char_device() {
        "device"
    } else {
        "other"
    }
}

fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

fn walk_entries(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, Found)>) {
    if depth > 64 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        let Ok(m) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let rel = rel_of(root, &path);
        let ft = m.file_type();
        if ft.is_dir() {
            walk_entries(root, &path, depth + 1, out);
        } else if ft.is_file() {
            out.push((rel, Found::File(m.len())));
        } else {
            let target = if ft.is_symlink() {
                std::fs::read_link(&path)
                    .ok()
                    .map(|t| t.to_string_lossy().into_owned())
            } else {
                None
            };
            out.push((
                rel,
                Found::Odd {
                    code: odd_code(&path, &m),
                    target,
                },
            ));
        }
    }
}

/// Read one regular file once, never following a link, up to the cap.
fn read_nofollow(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other(strings::t(
            "sweep_core.spacefiles_edit.read_nofollow.1",
            &[],
        )));
    }
    let mut v = Vec::new();
    f.take(READ_CAP).read_to_end(&mut v)?;
    Ok(v)
}

// ---- characters ----

/// Whether a character cannot be seen in a difference. One list for the edit copy, the rules and the notes.
pub fn invisible(c: char) -> bool {
    // The format category (Cf), the line and paragraph separators, the zero-width fillers and the
    // variation selectors: every character a human cannot see in a difference.
    matches!(c,
        '\u{00AD}'
        | '\u{034F}'
        | '\u{0600}'..='\u{0605}'
        | '\u{061C}'
        | '\u{06DD}'
        | '\u{070F}'
        | '\u{0890}'..='\u{0891}'
        | '\u{08E2}'
        | '\u{115F}'..='\u{1160}'
        | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}'
        | '\u{FFA0}'
        | '\u{FFF9}'..='\u{FFFB}'
        | '\u{110BD}'
        | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}'
        | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E007F}'
        | '\u{E0100}'..='\u{E01EF}')
}

fn code_of(c: char) -> String {
    format!("{:04X}", c as u32)
}

/// The first character of a text that a human cannot see in a difference: a control character other than
/// a tab and a line end, or a zero-width or direction-changing character, with its line.
fn bad_char(text: &str) -> Option<(usize, char)> {
    for (i, line) in text.split('\n').enumerate() {
        let l = line.strip_suffix('\r').unwrap_or(line);
        for c in l.chars() {
            if (c.is_control() && c != '\t') || invisible(c) {
                return Some((i + 1, c));
            }
        }
    }
    None
}

/// A text with every character a human could not see printed as its code, a tab and a line end as they are.
fn escape_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == '\t' || c == '\n' {
                c.to_string()
            } else if c.is_control() || invisible(c) {
                t("cli.put_back.show.char_code", &[("code", &code_of(c))])
            } else {
                c.to_string()
            }
        })
        .collect()
}

// ---- the difference ----

/// The lines that differ between two texts: removed lines with `-` and added lines with `+`, in order.
fn line_diff(old: &str, new: &str) -> Vec<(char, String)> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf]
    {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];
    let mut out = Vec::new();
    if am.len().saturating_mul(bm.len()) > 4_000_000 {
        out.extend(am.iter().map(|l| ('-', l.to_string())));
        out.extend(bm.iter().map(|l| ('+', l.to_string())));
        return out;
    }
    let (n, m) = (am.len(), bm.len());
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if am[i] == bm[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && am[i] == bm[j] {
            i += 1;
            j += 1;
        } else if j >= m || (i < n && lcs[i + 1][j] >= lcs[i][j + 1]) {
            out.push(('-', am[i].to_string()));
            i += 1;
        } else {
            out.push(('+', bm[j].to_string()));
            j += 1;
        }
    }
    out
}

/// One file of a change.
#[derive(Clone, Debug)]
struct Delta {
    path: String,
    word: &'static str,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    old_size: u64,
    new_size: u64,
}

fn hash_of_change(deltas: &[Delta]) -> String {
    let mut s = String::new();
    for d in deltas {
        let h = d
            .new
            .as_ref()
            .map(|b| util::sha256_hex(b))
            .unwrap_or_default();
        s.push_str(&format!("{}\t{}\t{}\n", d.word, d.path, h));
    }
    util::sha256_hex(s.as_bytes())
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
        let st = events::workspace::replay_workspace(p)?;
        return Ok(json!({"made": false, "at": at, "listed": st.waiting.contains_key(space)}));
    }
    look_quiet(held.cx());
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
        "path": p.layout.root_relative(&dir)}))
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

fn refuse_odd(s: &CopyScan) -> R<()> {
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
            crate::intents::derive(cx, space, n)
                .is_ok_and(|d| d.state == crate::intents::State::Building)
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
    look_quiet(held.cx());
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
        return Ok(json!({"none": true, "files": [], "building": building, "put_back": rows}));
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
    let st = events::workspace::replay_workspace(p)?;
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
            "at": w.at, "relisted": false, "building": building, "put_back": rows}),
        );
    }
    let map: BTreeMap<&str, &str> = deltas.iter().map(|d| (d.path.as_str(), d.word)).collect();
    let paths: Vec<&str> = deltas.iter().map(|d| d.path.as_str()).collect();
    let ev = events::append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "space.edit.listed",
            json!({"space": space, "change": change, "paths": paths, "files": map}),
        ),
    )?;
    Ok(
        json!({"none": false, "files": files, "change": change, "still_listed": false,
        "at": ev["at"], "relisted": waiting.is_some(), "building": building, "put_back": rows}),
    )
}

/// The one-use pass the guard filed for this session's call of the acceptance, taken once and never
/// looked for under another id than the one read from the harness's session file (D-51, D-53).
fn take_pass(p: &Project, ctx: &crate::session::Ctx) -> R<()> {
    let none = || from_key("cli.refusal.space_edit.no_pass", &[]);
    let sid = ctx.session_id.as_deref().ok_or_else(none)?;
    if !crate::session::id::valid_id(sid) {
        return Err(from_key("cli.refusal.session_id_form", &[]));
    }
    let dir = p.state_dir().join(crate::guard::SPACE_EDIT_PASS_DIR);
    let file = dir.join(format!("{sid}.json"));
    // Taking it is one rename, so a pass is used by one command only.
    let mine = dir.join(format!("{sid}.taken{}", std::process::id()));
    std::fs::rename(&file, &mine).map_err(|_| none())?;
    let text = std::fs::read_to_string(&mine);
    let _ = std::fs::remove_file(&mine);
    let mut v: Value = serde_json::from_str(&text.map_err(|_| none())?).map_err(|_| none())?;
    let sig = v
        .as_object_mut()
        .and_then(|o| o.remove("sig"))
        .and_then(|x| x.as_str().map(str::to_string))
        .unwrap_or_default();
    let key = p.read_key().ok_or_else(none)?;
    let want = util::hmac_sha256_hex(key.trim().as_bytes(), v.to_string().as_bytes());
    if sig.is_empty() || sig != want {
        return Err(none());
    }
    if v["kind"] != "space-edit-accept" || v["session"] != sid {
        return Err(none());
    }
    let at = v["at"].as_u64().unwrap_or(0);
    let now = util::now_secs();
    if at > now + 5 {
        return Err(none());
    }
    if now.saturating_sub(at) > 60 {
        return Err(from_key("cli.refusal.space_edit.pass_expired", &[]));
    }
    Ok(())
}

/// `bf space edit accept`: write exactly the bytes the listing hashed, on the human's own words.
pub fn accept(cx: &mut Cx, ctx: &crate::session::Ctx, space: &str, quote: &str) -> R<Value> {
    let p = &cx.project().clone();
    // Before the pass is spent.
    events::require_writable(p, events::Place::Workspace)?;
    take_pass(p, ctx)?;
    let mut held = lock(cx)?;
    look_quiet(held.cx());
    let mut s = scan_copy(p, space)?;
    refuse_odd(&s)?;
    let st = events::workspace::replay_workspace(p)?;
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
    let (seq, _) = listed_event(held.cx(), space)?.unwrap_or((0, String::new()));
    let said = crate::intents::decide_listed(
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
    let st = events::workspace::replay_workspace(p)?;
    let change = st
        .waiting
        .get(space)
        .map(|w| w.change.clone())
        .unwrap_or_default();
    remove_copy(p, space);
    events::append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "space.edit.dropped",
            json!({"space": space, "change": change}),
        ),
    )?;
    Ok(json!({"dropped": true, "change": change}))
}

// ---- the look at the files in force ----

/// One write found at a look.
struct Find {
    path: String,
    word: &'static str,
    found: &'static str,
    accepted: String,
    hash: String,
    size: u64,
    kept: Option<Vec<u8>>,
    /// The path to remove, when the write is a file or a link to take away.
    remove: Option<PathBuf>,
    /// Whether the accepted text of the path is written back.
    restore: Option<String>,
    /// Whether the write is logged (a file restored under a link already removed is not).
    log: bool,
}

fn hash_text(b: &[u8]) -> String {
    util::sha256_hex(b)
}

/// The finds of a space's files in force. With `only`, a regular file is read and hashed only when its
/// path is in the set: the look under the lock asks again about what the first look found.
fn scan_in_force(
    p: &Project,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    only: Option<&BTreeSet<String>>,
    look: Option<&stamps::Look>,
) -> Vec<Find> {
    let mut finds: Vec<Find> = Vec::new();
    let root = space_dir(p, space);
    // The way from the workspace down to the space's folder: a link there is a write.
    let mut blocked = false;
    let mut cur = p.root.clone();
    if let Ok(rel) = root.strip_prefix(&p.root) {
        for comp in rel.components() {
            cur.push(comp);
            match std::fs::symlink_metadata(&cur) {
                Err(_) => break,
                Ok(m) if m.is_dir() => {}
                Ok(m) => {
                    let code = odd_code(&cur, &m);
                    finds.push(odd_find(&cur, &rel_of(&p.root, &cur), code, true));
                    blocked = true;
                    break;
                }
            }
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut under_link: Vec<String> = Vec::new();
    if !blocked {
        for f in EDIT_FOLDERS {
            let folder = root.join(f);
            match std::fs::symlink_metadata(&folder) {
                Err(_) => {}
                Ok(m) if m.is_dir() => {
                    let mut entries = Vec::new();
                    walk_entries(&root, &folder, 0, &mut entries);
                    // The files are read and hashed on several threads, in the order they were found.
                    let mut checked = check_files(&root, &entries, acc, only, look).into_iter();
                    for (rel, found) in entries {
                        match found {
                            Found::File(_) => {
                                seen.insert(rel.clone());
                                if let Some((fd, entry)) = checked.next() {
                                    if let (Some(l), Some(e)) = (look, entry) {
                                        l.keep(&rel, e);
                                    }
                                    if let Some(fd) = fd {
                                        finds.push(fd);
                                    }
                                }
                            }
                            Found::Odd { code, target } => {
                                let mut fd = odd_find(&root.join(&rel), &rel, code, false);
                                fd.kept = Some(odd_text(code, target.as_deref()));
                                fd.hash = hash_text(fd.kept.as_deref().unwrap_or_default());
                                if acc.contains_key(&rel) {
                                    fd.accepted = acc[&rel].hash.clone();
                                    fd.restore = Some(rel.clone());
                                }
                                seen.insert(rel);
                                finds.push(fd);
                            }
                        }
                    }
                }
                Ok(m) => {
                    let code = odd_code(&folder, &m);
                    let target = std::fs::read_link(&folder)
                        .ok()
                        .map(|t| t.to_string_lossy().into_owned());
                    let mut fd = odd_find(&folder, f, code, false);
                    fd.kept = Some(odd_text(code, target.as_deref()));
                    fd.hash = hash_text(fd.kept.as_deref().unwrap_or_default());
                    finds.push(fd);
                    under_link.push(format!("{f}/"));
                }
            }
        }
    } else {
        under_link.push(String::new());
    }
    for (path, a) in acc {
        if !EDIT_FOLDERS.contains(&path.split('/').next().unwrap_or("")) || seen.contains(path) {
            continue;
        }
        let silent = under_link.iter().any(|u| path.starts_with(u.as_str()));
        finds.push(Find {
            path: path.clone(),
            word: "deleted",
            found: "",
            accepted: a.hash.clone(),
            hash: String::new(),
            size: 0,
            kept: None,
            remove: None,
            restore: Some(path.clone()),
            log: !silent,
        });
    }
    finds
}

fn odd_text(code: &str, target: Option<&str>) -> Vec<u8> {
    format!("{code}\n{}", target.unwrap_or("")).into_bytes()
}

fn odd_find(full: &Path, rel: &str, code: &'static str, above: bool) -> Find {
    let link = code.starts_with("link");
    let target = if link {
        std::fs::read_link(full)
            .ok()
            .map(|t| t.to_string_lossy().into_owned())
    } else {
        None
    };
    let desc = odd_text(code, target.as_deref());
    let _ = above;
    Find {
        path: rel.to_string(),
        word: if link { "link" } else { "not_regular" },
        found: code,
        accepted: String::new(),
        hash: hash_text(&desc),
        size: desc.len() as u64,
        kept: Some(desc),
        remove: Some(full.to_path_buf()),
        restore: None,
        log: true,
    }
}

/// What a file's check gives: its find, and the memo entry for a file found equal.
type Checked = (Option<Find>, Option<stamps::Entry>);

/// The finds of the regular files among the entries, one slot for each file in the order of the entries.
fn check_files(
    root: &Path,
    entries: &[(String, Found)],
    acc: &BTreeMap<String, Accepted>,
    only: Option<&BTreeSet<String>>,
    look: Option<&stamps::Look>,
) -> Vec<Checked> {
    // A file left out of `only` keeps its slot and gives no find.
    let files: Vec<(&str, u64)> = entries
        .iter()
        .filter_map(|(rel, f)| match f {
            Found::File(size) => Some((rel.as_str(), *size)),
            Found::Odd { .. } => None,
        })
        .collect();
    let wanted = |rel: &str| only.is_none_or(|o| o.contains(rel));
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8);
    if files.len() < 64 || threads < 2 {
        return files
            .iter()
            .map(|(rel, size)| {
                if wanted(rel) {
                    file_find(root, rel, *size, acc, look)
                } else {
                    (None, None)
                }
            })
            .collect();
    }
    let per = files.len().div_ceil(threads);
    std::thread::scope(|s| {
        let handles: Vec<_> = files
            .chunks(per)
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|(rel, size)| {
                            if wanted(rel) {
                                file_find(root, rel, *size, acc, look)
                            } else {
                                (None, None)
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

fn file_find(
    root: &Path,
    rel: &str,
    size: u64,
    acc: &BTreeMap<String, Accepted>,
    look: Option<&stamps::Look>,
) -> Checked {
    let full = root.join(rel);
    match acc.get(rel) {
        None => {
            let bytes = read_nofollow(&full).unwrap_or_default();
            (
                Some(Find {
                    path: rel.to_string(),
                    word: "new",
                    found: "",
                    accepted: String::new(),
                    hash: hash_text(&bytes),
                    size: bytes.len() as u64,
                    kept: Some(bytes),
                    remove: Some(full),
                    restore: None,
                    log: true,
                }),
                None,
            )
        }
        Some(a) => {
            // A document that is not read is compared by its name and size only.
            if !doc_read(rel) && size == a.size {
                return (None, None);
            }
            // The stamp is read before the bytes, so a write after it shows at the next look.
            let stamp = look.and_then(|_| {
                std::fs::symlink_metadata(&full)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| stamps::Stamp::of(&m))
            });
            if let (Some(l), Some(s)) = (look, &stamp) {
                if s.size == a.size && l.unchanged(rel, s, &a.hash) {
                    return (None, l.entry(s.clone(), &a.hash));
                }
            }
            // A size that differs is a write with no hash needed to decide it.
            let bytes = read_nofollow(&full).unwrap_or_default();
            let hash = hash_text(&bytes);
            if size == a.size && bytes.len() as u64 == a.size && hash == a.hash {
                let entry = match (look, stamp) {
                    (Some(l), Some(s)) if s.size == a.size => l.entry(s, &a.hash),
                    _ => None,
                };
                return (None, entry);
            }
            (
                Some(Find {
                    path: rel.to_string(),
                    word: "changed",
                    found: "",
                    accepted: a.hash.clone(),
                    hash,
                    size: bytes.len() as u64,
                    kept: Some(bytes),
                    remove: None,
                    restore: Some(rel.to_string()),
                    log: true,
                }),
                None,
            )
        }
    }
}

fn keep_found(p: &Project, space: &str, hash: &str, bytes: &[u8]) {
    let dir = found_dir(p, space);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let cut = &bytes[..bytes.len().min(KEPT_TEXT_MAX)];
    let _ = util::atomic_write(&dir.join(hash), cut);
    // At most 100 MiB for a space, the oldest text removed first.
    let mut all: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    Some((m.modified().ok()?, m.len(), e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut total: u64 = all.iter().map(|x| x.1).sum();
    all.sort();
    for (_, len, path) in all {
        if total <= KEPT_SPACE_MAX {
            break;
        }
        if path.file_name().is_some_and(|n| n == hash) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Puts back the writes found in a space, against the accepted files `acc` read from `log`. Gives the
/// events it appended to the workspace log (none when nothing differs), or `None` when the log had
/// moved on since `log` was read, so the caller must read it again.
fn look_space(
    cx: &mut Cx,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    log: &events::Log,
) -> R<Option<Vec<Value>>> {
    let p = &cx.project().clone();
    // A log that does not verify cannot say which text was accepted, and it takes no line that would tell of a file
    // put back. The files wait as they are until the log is put right, and the next look finds them.
    let is_damaged = !log.chain_ok || log.head_error.is_some();
    if is_damaged && !crate::reader::is_reader(p) {
        return Ok(Some(Vec::new()));
    }
    // The look made with no lock may use the memo of stamps; the look under the lock never does.
    let memo = stamps::Look::open(p, &state_of(p, space));
    let first = scan_in_force(p, space, acc, None, memo.as_ref());
    if let Some(m) = &memo {
        m.finish();
    }
    if first.is_empty() {
        return Ok(Some(Vec::new()));
    }
    // Something differs: do it again under the workspace lock, against the accepted hashes now. The
    // log is read again only when it is not the length it was read at.
    let _held = lock(cx)?;
    let same = std::fs::metadata(events::head::Place::Workspace.log_path(p))
        .map(|m| m.len() as usize == log.file_len)
        .unwrap_or(false);
    let acc = if same {
        acc.clone()
    } else {
        accepted(p, space)?
    };
    let root = space_dir(p, space);
    // The writes put back are told in one append, so the log is read and sealed once for all of them.
    let mut told: Vec<(String, Value)> = Vec::new();
    // With the log as it was read, the same accepted files stand, so only what the first look found is
    // asked about again; if the log moved, every file is.
    let found: BTreeSet<String> = first.iter().map(|f| f.path.clone()).collect();
    for f in scan_in_force(p, space, &acc, same.then_some(&found), None) {
        if let Some(path) = &f.remove {
            let _ = std::fs::remove_file(path);
        }
        if let Some(rel) = &f.restore {
            if let Some(bytes) = accepted_text_of(p, space, rel, &acc) {
                let target = root.join(rel);
                if let Some(dir) = target.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = util::atomic_write(&target, &bytes);
            }
        }
        if !f.log {
            continue;
        }
        if let Some(kept) = &f.kept {
            keep_found(p, space, &f.hash, kept);
        }
        let ev = Event::new(
            "space.edit.put_back",
            json!({"space": space, "path": f.path, "word": f.word, "found": f.found,
                "accepted": f.accepted, "hash": f.hash, "size": f.size}),
        );
        told.push((ev.kind, ev.data));
    }
    let stored = if told.is_empty() {
        Vec::new()
    } else {
        events::append_many_at_known(p, events::head::Place::Workspace, told, same.then_some(log))?
    };
    Ok(same.then_some(stored))
}

/// The look at the files in force, made when a brief is written, when a design role reports, in
/// `bf space show` and in `bf doctor` (H-11, T-15). It puts back every write the engine did not make and
/// gives the lines of the writes put back since each space's latest accepted change.
pub fn look(p: &Project) -> Vec<String> {
    look_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn look_cx(cx: &mut Cx) -> Vec<String> {
    look_inner(cx, true).0
}

/// The look for a caller that wants the files put back and no lines about it: the rows of the writes
/// put back are not built.
pub fn look_quiet(cx: &mut Cx) {
    look_inner(cx, false);
}

/// The look, with the state of the workspace log as it stands after it, so a caller that needs the
/// state does not read and replay the log again.
pub fn look_state(p: &Project) -> (Vec<String>, Option<events::workspace::WorkspaceState>) {
    look_inner(&mut Cx::uncached(p), true)
}

/// Adds the events a look appended, as stored, to the look's log and applies them onto its state, with
/// no read of the log. Gives false when the log is not what the events leave it as (it must be read
/// again).
fn adopt(
    p: &Project,
    log: &mut events::Log,
    st: &mut events::workspace::WorkspaceState,
    stored: Vec<Value>,
) -> bool {
    if stored.is_empty() {
        return true;
    }
    if !log.chain_ok || log.head_error.is_some() || log.file_len != log.valid_len {
        return false;
    }
    let first_ok = stored[0]["seq"].as_u64() == Some(log.events.len() as u64 + 1);
    let added: usize = stored
        .iter()
        .map(|e| serde_json::to_string(e).map_or(0, |l| l.len() + 1))
        .sum();
    let want = log.file_len + added;
    let last = stored
        .last()
        .and_then(|e| e["h"].as_str())
        .map(str::to_string);
    let on_disk = std::fs::metadata(events::head::Place::Workspace.log_path(p))
        .is_ok_and(|m| m.len() as usize == want);
    let Some(last) = last else { return false };
    if !first_ok || !on_disk {
        return false;
    }
    for ev in &stored {
        events::workspace::apply(st, ev);
    }
    st.count += stored.len() as u64;
    log.events.extend(stored);
    log.last_hash = last;
    log.file_len = want;
    log.valid_len = want;
    true
}

fn look_inner(cx: &mut Cx, rows: bool) -> (Vec<String>, Option<events::workspace::WorkspaceState>) {
    let p = &cx.project().clone();
    // One read of the workspace log serves the state and the rows, unless the look wrote to it.
    let Ok(mut log) = cx.workspace_log() else {
        return (Vec::new(), None);
    };
    let mut st = events::workspace::replay_log(&log);
    let mut spaces: BTreeSet<String> = st.spaces.keys().cloned().collect();
    spaces.extend(st.accepted.keys().cloned());
    let mut stale = false;
    let mut walked = false;
    for space in &spaces {
        if std::fs::symlink_metadata(space_dir(p, space)).is_err()
            && !st.accepted.contains_key(space)
        {
            continue;
        }
        if stale {
            // The log moved on, or an earlier look failed half way: take it as it stands.
            if let Ok(fresh) = cx.workspace_log() {
                log = fresh;
                st = events::workspace::replay_log(&log);
            }
        }
        let acc = accepted_in(&st, space);
        if !walked {
            // One look of the workspace is one walk of file facts, whatever the number of spaces.
            walked = true;
            crate::loadstats::bump(crate::loadstats::Kind::FileFactWalks, 1);
        }
        match look_space(cx, space, &acc, &log) {
            Ok(Some(ev)) => stale = !adopt(p, &mut log, &mut st, ev),
            _ => stale = true,
        }
    }
    if stale {
        if let Ok(fresh) = cx.workspace_log() {
            log = fresh;
            st = events::workspace::replay_log(&log);
        }
    }
    let mut lines = Vec::new();
    if rows {
        for space in &spaces {
            for r in put_back_rows_in(p, space, &log) {
                lines.push(row_line(&r));
            }
        }
    }
    (lines, Some(st))
}

/// The writes put back since a space's latest accepted change, from the events that hold them.
pub fn put_back_rows(p: &Project, space: &str) -> Vec<Value> {
    put_back_rows_cx(&mut Cx::uncached(p), space)
}

/// The same for a command that has its context.
pub fn put_back_rows_cx(cx: &mut Cx, space: &str) -> Vec<Value> {
    let p = cx.project();
    let Ok(log) = cx.workspace_log() else {
        return Vec::new();
    };
    put_back_rows_in(p, space, &log)
}

/// The files of a space that the human's word took away and that did not come back.
pub fn removed_by_word(cx: &Cx, space: &str) -> R<BTreeSet<String>> {
    let log = cx.workspace_log()?;
    let mut out = BTreeSet::new();
    let edits = log.events.iter().filter(|e| e["space"] == space);
    for e in edits.filter(|e| e["kind"] == "space.edit.accepted") {
        for path in e["hashes"].as_object().into_iter().flat_map(|h| h.keys()) {
            out.remove(path);
        }
        let gone = e["removed"].as_array().into_iter().flatten();
        out.extend(gone.filter_map(|x| x.as_str()).map(str::to_string));
    }
    Ok(out)
}

/// A text put back: its path, the number of its line in the workspace log, and the text where it is whole.
pub type PutBack = (String, u64, Option<Vec<u8>>);

/// Each text put back since a space's latest accepted change. The text is missing on a machine that did not put it back, and where it was cut or removed.
pub fn put_back_texts(cx: &Cx, space: &str) -> R<Vec<PutBack>> {
    let p = cx.project();
    let log = cx.workspace_log()?;
    let rows = put_back_rows_in(p, space, &log);
    let mut out = Vec::new();
    for row in rows {
        let word = row["word"].as_str().unwrap_or("");
        if !matches!(word, "changed" | "new") {
            continue;
        }
        let seq = row["n"].as_u64().unwrap_or(0);
        let line = log.events.iter().find(|e| e["seq"].as_u64() == Some(seq));
        let hash = line.and_then(|e| e["hash"].as_str()).unwrap_or("");
        let whole = row["cut"] == false && row["removed"] == false;
        let bytes = whole.then(|| std::fs::read(found_dir(p, space).join(hash)).ok());
        let path = row["path"].as_str().unwrap_or("").to_string();
        out.push((path, seq, bytes.flatten()));
    }
    Ok(out)
}

/// The same, from a workspace log already loaded.
fn put_back_rows_in(p: &Project, space: &str, log: &events::Log) -> Vec<Value> {
    let last = log
        .events
        .iter()
        .rposition(|e| e["kind"] == "space.edit.accepted" && e["space"] == space)
        .map(|i| i + 1)
        .unwrap_or(0);
    log.events[last..]
        .iter()
        .filter(|e| e["kind"] == "space.edit.put_back" && e["space"] == space)
        .map(|e| {
            let size = e["size"].as_u64().unwrap_or(0);
            let (cut, removed) = text_state(
                p,
                space,
                e["word"].as_str().unwrap_or(""),
                e["hash"].as_str().unwrap_or(""),
                size,
            );
            json!({"n": e["seq"], "space": space, "path": e["path"], "word": e["word"],
                "found": e["found"], "at": e["at"], "size": size, "cut": cut, "removed": removed})
        })
        .collect()
}

/// Whether the text kept of a write was cut at its limit, or removed as the oldest of the space.
fn text_state(p: &Project, space: &str, word: &str, hash: &str, size: u64) -> (bool, bool) {
    if !matches!(word, "changed" | "new" | "link" | "not_regular") {
        return (false, false);
    }
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return (false, true);
    }
    match std::fs::metadata(found_dir(p, space).join(hash)) {
        Ok(m) => (m.len() < size, false),
        Err(_) => (false, true),
    }
}

fn word_text(word: &str) -> String {
    let w = match word {
        "changed" | "new" | "deleted" | "link" | "not_regular" => word,
        _ => "changed",
    };
    t(&format!("cli.put_back.kind.{w}"), &[])
}

fn found_text(found: &str) -> String {
    if found.is_empty() {
        return String::new();
    }
    t(&format!("cli.put_back.found.{found}"), &[])
}

/// One row of the writes put back, as `bf doctor` and `bf space show` print it.
pub fn row_line(r: &Value) -> String {
    let found = found_text(r["found"].as_str().unwrap_or(""));
    let found = if found.is_empty() {
        String::new()
    } else {
        t("cli.put_back.row.found", &[("found", &found)])
    };
    let mut hint = t(
        "cli.put_back.show_hint",
        &[("n", &r["n"].as_u64().unwrap_or(0).to_string())],
    );
    if r["cut"].as_bool() == Some(true) {
        let size = r["size"].as_u64().unwrap_or(0).to_string();
        hint = format!("{hint} {}", t("cli.put_back.text_cut", &[("size", &size)]));
    } else if r["removed"].as_bool() == Some(true) {
        hint = format!("{hint} {}", t("cli.put_back.text_removed", &[]));
    }
    t(
        "cli.put_back.row",
        &[
            ("path", r["path"].as_str().unwrap_or("")),
            ("word", &word_text(r["word"].as_str().unwrap_or(""))),
            ("found", &found),
            ("at", r["at"].as_str().unwrap_or("")),
            ("hint", &hint),
        ],
    )
}

/// One write put back, printed from its event and its kept text (`bf space show --put-back <n>`).
pub fn put_back(cx: &Cx, n: &str) -> R<Value> {
    let p = cx.project();
    let no_event = || from_key("cli.refusal.put_back.no_event", &[("n", n.trim())]);
    let num: u64 = n.trim().parse().map_err(|_| no_event())?;
    let log = cx.workspace_log()?;
    let ev = log
        .events
        .iter()
        .find(|e| e["seq"].as_u64() == Some(num) && e["kind"] == "space.edit.put_back")
        .ok_or_else(no_event)?;
    let space = ev["space"].as_str().unwrap_or("").to_string();
    let word = ev["word"].as_str().unwrap_or("changed");
    let found = ev["found"].as_str().unwrap_or("");
    let hash = ev["hash"].as_str().unwrap_or("");
    let size = ev["size"].as_u64().unwrap_or(0);
    let found_shown = found_text(found);
    let found_part = if found_shown.is_empty() {
        String::new()
    } else {
        t("cli.put_back.row.found", &[("found", &found_shown)])
    };
    let mut lines = vec![
        t(
            "cli.put_back.show.head",
            &[
                ("path", ev["path"].as_str().unwrap_or("")),
                ("word", &word_text(word)),
                ("found", &found_part),
                ("at", ev["at"].as_str().unwrap_or("")),
                ("accepted", ev["accepted"].as_str().unwrap_or("")),
                ("hash", hash),
                ("size", &size.to_string()),
            ],
        ),
        t("cli.put_back.show.as_data", &[]),
    ];
    let kept = if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        None
    } else {
        std::fs::read(found_dir(p, &space).join(hash)).ok()
    };
    let mut cut = false;
    let mut removed = false;
    match word {
        "deleted" => lines.push(t("cli.put_back.show.deleted", &[])),
        "link" | "not_regular" => match &kept {
            Some(b) => {
                let text = String::from_utf8_lossy(b).into_owned();
                let (_, target) = text.split_once('\n').unwrap_or((&text, ""));
                lines.push(format!(
                    "{}: {}",
                    t("cli.put_back.show.kind", &[]),
                    escape_text(&found_shown)
                ));
                if word == "link" {
                    lines.push(format!(
                        "{}: {}",
                        t("cli.put_back.show.target", &[]),
                        escape_text(target)
                    ));
                }
            }
            None => {
                // The kind comes from the event; the kept target was removed as the oldest.
                removed = true;
                lines.push(format!(
                    "{}: {}",
                    t("cli.put_back.show.kind", &[]),
                    escape_text(&found_shown)
                ));
                lines.push(t("cli.put_back.text_removed", &[]));
            }
        },
        _ => match &kept {
            Some(b) => {
                cut = (b.len() as u64) < size;
                let text = escape_text(&String::from_utf8_lossy(b));
                for l in text.split('\n') {
                    lines.push(format!("  {l}"));
                }
                if cut {
                    lines.push(t("cli.put_back.text_cut", &[("size", &size.to_string())]));
                }
            }
            None => {
                removed = true;
                lines.push(t("cli.put_back.text_removed", &[]));
            }
        },
    }
    lines.push(t("cli.put_back.note", &[]));
    Ok(
        json!({"n": num, "space": space, "path": ev["path"], "word": word, "found": found,
        "at": ev["at"], "accepted": ev["accepted"], "hash": hash, "size": size,
        "cut": cut, "removed": removed, "lines": lines}),
    )
}
