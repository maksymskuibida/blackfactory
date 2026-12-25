//! The look at the files in force: it puts back every write that the engine did not make, and keeps the text it found
//! outside the project.

use super::*;

/// What was found where a folder stands in the place of a file.
const FOLDER: &str = "folder";

/// One write found at a look.
struct Find {
    path: String,
    word: &'static str,
    found: &'static str,
    accepted: String,
    hash: String,
    size: u64,
    kept: Option<Vec<u8>>,
    /// Why the file could not be read. Its text is not known then, so nothing may take it away.
    unread: Option<String>,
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

/// The way from the workspace down to the space's folder: a link there is a write.
fn link_on_the_way(p: &Project, root: &Path) -> Option<Find> {
    let mut cur = p.root.clone();
    for comp in root.strip_prefix(&p.root).ok()?.components() {
        cur.push(comp);
        let m = std::fs::symlink_metadata(&cur).ok()?;
        if !m.is_dir() {
            let code = odd_code(&cur, &m);
            return Some(odd_find(&cur, &rel_of(&p.root, &cur), code, true));
        }
    }
    None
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
    let link = link_on_the_way(p, &root);
    let blocked = link.is_some();
    finds.extend(link);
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
        finds.extend(find_not_walked(p, &root, path, a, !silent));
    }
    finds
}

/// Whether every folder on the way from the workspace to this path is a real folder, so that what is done at the path is done
/// inside the workspace. One that is not there passes.
fn way_is_real(p: &Project, full: &Path) -> bool {
    let Ok(rel) = full.strip_prefix(&p.root) else {
        return false;
    };
    let mut cur = p.root.clone();
    for part in rel.parent().into_iter().flat_map(Path::components) {
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return false,
            Err(_) => return true,
        }
    }
    true
}

/// The find of an accepted file that the walk did not meet: it is gone, a folder stands in its place, or it lies in a folder
/// that cannot be listed or is too deep. What lies behind a link is no file of the space, so there the file is gone.
fn find_not_walked(p: &Project, root: &Path, path: &str, a: &Accepted, log: bool) -> Option<Find> {
    let full = root.join(path);
    let there = way_is_real(p, &full).then(|| std::fs::symlink_metadata(&full));
    match there {
        Some(Ok(m)) if m.is_file() => {
            let one = BTreeMap::from([(path.to_string(), a.clone())]);
            return file_find(root, path, m.len(), &one, None).0;
        }
        Some(Ok(m)) => {
            // The files in a folder are finds of their own, before this one.
            let code = match m.is_dir() {
                true => FOLDER,
                false => odd_code(&full, &m),
            };
            let mut fd = odd_find(&full, path, code, false);
            fd.accepted = a.hash.clone();
            fd.restore = Some(path.to_string());
            return Some(fd);
        }
        _ => {}
    }
    Some(Find {
        path: path.to_string(),
        word: "deleted",
        found: "",
        accepted: a.hash.clone(),
        hash: String::new(),
        size: 0,
        kept: None,
        unread: None,
        remove: None,
        restore: Some(path.to_string()),
        log,
    })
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
        unread: None,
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

/// The bytes of a file found, or why they cannot be read.
fn read_found(full: &Path) -> (Vec<u8>, Option<String>) {
    match read_nofollow(full) {
        Ok(bytes) => (bytes, None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    }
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
            let (bytes, unread) = read_found(&full);
            (
                Some(Find {
                    path: rel.to_string(),
                    word: "new",
                    found: "",
                    accepted: String::new(),
                    hash: hash_text(&bytes),
                    size: size.max(bytes.len() as u64),
                    kept: Some(bytes),
                    unread,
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
            let (bytes, unread) = read_found(&full);
            let hash = hash_text(&bytes);
            let is_same = size == a.size && bytes.len() as u64 == a.size && hash == a.hash;
            if unread.is_none() && is_same {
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
                    size: size.max(bytes.len() as u64),
                    kept: Some(bytes),
                    unread,
                    remove: None,
                    restore: Some(rel.to_string()),
                    log: true,
                }),
                None,
            )
        }
    }
}

/// Why a text found cannot be kept whole, as the last part of the key of the "no".
enum NotKept {
    TooBig,
    /// It does not fit beside the texts that are kept already. None of those is given up for it.
    Full,
    /// The place of the kept texts is a link or a file.
    NoFolder,
    Disk(std::io::Error),
}

/// Keeps a text found whole, or says why not.
fn keep_found(p: &Project, space: &str, hash: &str, bytes: &[u8]) -> Result<(), NotKept> {
    let dir = found_dir(p, space);
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| !m.is_dir()) {
        return Err(NotKept::NoFolder);
    }
    let others = |e: &std::fs::DirEntry| e.file_name() != hash;
    let held: u64 = std::fs::read_dir(&dir)
        .map(|all| {
            let all = all.flatten().filter(others);
            all.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
        })
        .unwrap_or(0);
    if held + bytes.len() as u64 > KEPT_SPACE_MAX {
        return Err(NotKept::Full);
    }
    util::atomic_write(&dir.join(hash), bytes).map_err(NotKept::Disk)
}

/// Removes a folder that holds nothing but folders. It takes no file away: one that is still there stops it.
fn remove_empty_folders(dir: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        if e.file_type()?.is_dir() {
            remove_empty_folders(&e.path())?;
        }
    }
    std::fs::remove_dir(dir)
}

/// Undoes one write found, or says why it cannot. What was found is kept before anything takes it away. Where the accepted
/// text is gone, the text found cannot be kept or a link stands on the way, nothing is touched.
fn undo(
    p: &Project,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    f: &Find,
) -> Result<(), Refusal> {
    let root = space_dir(p, space);
    let place = |full: &Path| p.layout.root_relative(full);
    let full = f.remove.clone().unwrap_or_else(|| root.join(&f.path));
    let shown = place(&full);
    let no = |why: &str, kept: &Path, error: &str| {
        let stem = format!("spacefiles.not_put_back.{why}");
        let places = [
            ("path", &*shown),
            ("kept", &place(kept)),
            ("error", error),
            ("size", &f.size.to_string()),
        ];
        Refusal::of_key(&stem, &places)
    };
    let failed = |e: std::io::Error| no("failed", &full, &e.to_string());
    let back = match &f.restore {
        None => None,
        Some(rel) => {
            let kept = accepted_text_of(p, space, rel, acc).ok_or_else(|| {
                let hash = acc.get(rel).map_or("", |a| a.hash.as_str());
                no("no_text", &super::super::seen_dir(p, space).join(hash), "")
            })?;
            Some((root.join(rel), kept))
        }
    };
    if NOT_WALKED.contains(&f.found) {
        let why = t(&format!("cli.put_back.found.{}", f.found), &[]);
        return Err(no("not_walked", &full, &why));
    }
    if !way_is_real(p, &full) {
        return Err(no("way", &full, ""));
    }
    if let Some(error) = &f.unread {
        return Err(no("unread", &full, error));
    }
    // The target of a link is kept as text, and one that is no UTF-8 would not be whole.
    if std::fs::read_link(&full).is_ok_and(|to| to.to_str().is_none()) {
        return Err(no("odd_link", &full, ""));
    }
    let found = found_dir(p, space);
    let kept = f.kept.as_ref().map(|bytes| (found.join(&f.hash), bytes));
    let was_kept = kept.as_ref().is_some_and(|(file, _)| file.exists());
    if let Some((_, bytes)) = &kept {
        let kept = match f.size > KEPT_TEXT_MAX as u64 {
            true => Err(NotKept::TooBig),
            false => keep_found(p, space, &f.hash, bytes),
        };
        kept.map_err(|why| match why {
            NotKept::TooBig => no("too_big", &found, ""),
            NotKept::Full => no("full", &found, ""),
            NotKept::NoFolder => {
                let why = t("spacefiles.not_put_back.no_real_folder", &[]);
                no("not_kept", &found, &why)
            }
            NotKept::Disk(e) => no("not_kept", &found, &e.to_string()),
        })?;
    }
    let done = take_away(f)
        .map_err(|e| match f.found {
            FOLDER => no("folder", &full, &e.to_string()),
            _ => failed(e),
        })
        .and_then(|()| match &back {
            Some((target, bytes)) => util::atomic_write(target, bytes).map_err(failed),
            None => Ok(()),
        });
    // No event tells of a write that still stands, so its text is not left behind either.
    if let (Err(_), Some((file, _)), false) = (&done, &kept, was_kept) {
        let _ = std::fs::remove_file(file);
    }
    done
}

fn take_away(f: &Find) -> std::io::Result<()> {
    match &f.remove {
        Some(path) if f.found == FOLDER => remove_empty_folders(path),
        // The accepted text takes the place of a link or another file in one step, so one that cannot be written loses nothing.
        Some(path) if f.restore.is_none() => std::fs::remove_file(path),
        _ => Ok(()),
    }
}

/// Where a folder stands in the place of a file that has no accepted text to come back with. It stays as it is, with the
/// files in it.
fn folders_that_stay(
    p: &Project,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    finds: &[Find],
) -> Vec<String> {
    let folders = finds.iter().filter(|f| f.found == FOLDER);
    folders
        .filter(|f| accepted_text_of(p, space, &f.path, acc).is_none())
        .map(|f| format!("{}/", f.path))
        .collect()
}

/// Puts back the writes found in a space, against the accepted files `acc` read from `log`. Gives the
/// events it appended to the workspace log (none when nothing differs), or `None` when the log had
/// moved on since `log` was read, so the caller must read it again. A write it could not undo is told in `stuck` and
/// in no event.
fn look_space(
    cx: &mut Cx,
    space: &str,
    acc: &BTreeMap<String, Accepted>,
    log: &events::Log,
    stuck: &mut Vec<Refusal>,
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
    // The writes put back are told in one append, so the log is read and sealed once for all of them.
    let mut told: Vec<(String, Value)> = Vec::new();
    // With the log as it was read, the same accepted files stand, so only what the first look found is
    // asked about again; if the log moved, every file is.
    let found: BTreeSet<String> = first.iter().map(|f| f.path.clone()).collect();
    let finds = scan_in_force(p, space, &acc, same.then_some(&found), None);
    let staying = folders_that_stay(p, space, &acc, &finds);
    for f in finds {
        if staying.iter().any(|folder| f.path.starts_with(folder)) {
            continue;
        }
        if let Err(no) = undo(p, space, &acc, &f) {
            stuck.push(no);
            continue;
        }
        if !f.log {
            continue;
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
        crate::context::record::append_many_at_known(
            p,
            events::head::Place::Workspace,
            told,
            same.then_some(log),
        )?
    };
    Ok(same.then_some(stored))
}

/// The look at the files in force, made when a brief is written, when a design role reports, in
/// `bf space show` and in `bf doctor` (H-11, T-15). It puts back every write the engine did not make and
/// gives the lines of the writes put back since each space's latest accepted change.
pub fn look(p: &Project) -> Vec<String> {
    look_cx(&mut Cx::uncached(p)).rows
}

/// What a look tells: the lines of the writes put back, and each write it could not undo.
pub struct Looked {
    pub rows: Vec<String>,
    pub stuck: Vec<Refusal>,
}

impl Looked {
    /// Each line with whether it is good news, the writes that could not be undone first.
    pub fn checks(self) -> impl Iterator<Item = (bool, String)> {
        let stuck = self.stuck.into_iter().map(|no| (false, no.text()));
        stuck.chain(self.rows.into_iter().map(|line| (true, line)))
    }
}

/// The same for a command that has its context.
pub fn look_cx(cx: &mut Cx) -> Looked {
    look_inner(cx, true).0
}

/// The look for a caller that wants the files put back and no lines about it: the rows of the writes
/// put back are not built. Gives each write it could not undo.
pub fn look_quiet(cx: &mut Cx) -> Vec<Refusal> {
    look_inner(cx, false).0.stuck
}

/// The look, with the state of the workspace log as it stands after it, so a caller that needs the
/// state does not read and replay the log again.
pub fn look_state(p: &Project) -> (Vec<String>, Option<crate::state::workspace::WorkspaceState>) {
    let (looked, st) = look_inner(&mut Cx::uncached(p), true);
    (looked.rows, st)
}

/// Adds the events a look appended, as stored, to the look's log and applies them onto its state, with
/// no read of the log. Gives false when the log is not what the events leave it as (it must be read
/// again).
fn adopt(
    p: &Project,
    log: &mut events::Log,
    st: &mut crate::state::workspace::WorkspaceState,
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
        crate::state::workspace::apply(st, ev);
    }
    st.count += stored.len() as u64;
    log.events.extend(stored);
    log.last_hash = last;
    log.file_len = want;
    log.valid_len = want;
    true
}

fn look_inner(
    cx: &mut Cx,
    rows: bool,
) -> (Looked, Option<crate::state::workspace::WorkspaceState>) {
    let mut out = Looked {
        rows: Vec::new(),
        stuck: Vec::new(),
    };
    let p = &cx.project().clone();
    // One read of the workspace log serves the state and the rows, unless the look wrote to it.
    let Ok(mut log) = cx.workspace_log() else {
        return (out, None);
    };
    let mut st = crate::state::workspace::replay_log(&log);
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
                st = crate::state::workspace::replay_log(&log);
            }
        }
        let acc = accepted_in(&st, space);
        if !walked {
            // One look of the workspace is one walk of file facts, whatever the number of spaces.
            walked = true;
            crate::loadstats::bump(crate::loadstats::Kind::FileFactWalks, 1);
        }
        match look_space(cx, space, &acc, &log, &mut out.stuck) {
            Ok(Some(ev)) => stale = !adopt(p, &mut log, &mut st, ev),
            _ => stale = true,
        }
    }
    if stale {
        if let Ok(fresh) = cx.workspace_log() {
            log = fresh;
            st = crate::state::workspace::replay_log(&log);
        }
    }
    if rows {
        for space in &spaces {
            for r in put_back_rows_in(p, space, &log) {
                out.rows.push(row_line(&r));
            }
        }
    }
    (out, Some(st))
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
                lines.push(match cut {
                    true => t("cli.put_back.text_cut", &[("size", &size.to_string())]),
                    false => {
                        let file = found_dir(p, &space).join(hash);
                        t(
                            "cli.put_back.show.whole",
                            &[("file", &file.to_string_lossy())],
                        )
                    }
                });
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
