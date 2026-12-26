//! Finding the guard's signed table, and the tables that stand in for it. Its rows are read in `context::caller::table`.

use crate::base::opened::read_counted;
use crate::context::caller::table::{state_dir, state_dir_at_call, table_key};
use crate::store::layout;
use crate::{strings, util};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct Loc {
    pub(super) dir: PathBuf,
    pub(super) table_text: Option<String>,
    pub(super) has_factory: bool,
}

/// Whether the project of this folder is one this machine only reads, in the one flow.
pub(super) fn reads_only_here(dir: &Path) -> bool {
    crate::reader::is_reader_at(dir)
}

/// The table, if it is whole and signed. A folder with a `factory/` must have one.
fn load_table(loc: &Loc) -> Result<Value, String> {
    let Some(text) = &loc.table_text else {
        return Err(if loc.has_factory {
            strings::t("sweep_core.guard.load_table.1", &[])
        } else {
            strings::t("sweep_core.guard.load_table.2", &[])
        });
    };
    let mut table: Value = serde_json::from_str(text)
        .map_err(|_| strings::t("sweep_core.guard.load_table.3", &[]).to_string())?;
    let canon = fs::canonicalize(&loc.dir).unwrap_or_else(|_| loc.dir.clone());
    if table["root"].as_str().map(Path::new) != Some(canon.as_path()) {
        return Err(strings::t("sweep_core.guard.load_table.4", &[]));
    }
    let sig = table.as_object_mut().and_then(|o| o.remove("sig"));
    match sig.as_ref().and_then(|s| s.as_str()) {
        Some(sig) => {
            let sd = state_dir_at_call(&table);
            let folder = if sd.is_empty() { "/nonexistent" } else { &sd };
            let key = table_key(&table, folder)
                .ok_or_else(|| strings::t("sweep_core.guard.load_table.5", &[]))?;
            let want = util::hmac_sha256_hex(
                key.trim().as_bytes(),
                serde_json::to_string(&table).unwrap_or_default().as_bytes(),
            );
            if want != sig {
                return Err(strings::t("sweep_core.guard.load_table.6", &[]));
            }
        }
        None => {
            if loc.has_factory {
                return Err(strings::t("sweep_core.guard.load_table.7", &[]));
            }
        }
    }
    // A table older than the newest one the engine wrote is a copy put back.
    let sd = state_dir_at_call(&table);
    let counter = read_counted(
        &Path::new(if sd.is_empty() { "/nonexistent" } else { &sd }).join("guard.gen"),
    )
    .ok()
    .and_then(|t| t.trim().parse::<u64>().ok())
    .unwrap_or(0);
    if table["gen"].as_u64().unwrap_or(0) < counter {
        return Err(strings::t("sweep_core.guard.load_table.8", &[]));
    }
    Ok(table)
}

/// The table for a command that the engine runs itself. One that does not verify is not read: its place takes what the
/// project says of itself.
pub(super) fn of_project(p: &crate::store::Project) -> Value {
    let loc = Loc {
        dir: p.root.clone(),
        table_text: fs::read_to_string(p.guard_path()).ok(),
        has_factory: true,
    };
    load_table(&loc).unwrap_or_else(|_| {
        let repos = p.repos.iter();
        let repos: Vec<Value> = repos
            .map(|r| json!({"name": r.name, "path": r.path.to_string_lossy()}))
            .collect();
        json!({"root": p.root.to_string_lossy(), "state_dir": p.state_dir_resolved(), "repos": repos})
    })
}

/// The table as the rules of the one flow read it: what it closes is the fixed list above for the runs
/// that lie on the disk now, whichever engine wrote the table, and it knows no working copy and no
/// repository of its own to fence.
pub(super) fn table_of(table: &Value) -> Value {
    let mut t = table.clone();
    let root = table["root"].as_str().unwrap_or("");
    let closed = if root.is_empty() {
        Vec::new()
    } else {
        layout::engine_places(Path::new(root))
    };
    t["protected"] = json!(closed);
    // Not fenced, and still a place where the engine runs a command it is given.
    t["runs_in"] = table["repos"].clone();
    t
}

/// The table for a call that touches no project of this machine: the state folder holds the keys of every
/// project, and nobody but the human speaks as the human, wherever the call runs. A machine with no state
/// folder holds no key, and nothing is refused there.
pub(super) fn bare_table() -> Option<Value> {
    let (base, _) = layout::state_base()?;
    if !base.is_dir() {
        return None;
    }
    let base = base.to_string_lossy();
    let base = base.trim_end_matches('/');
    (!base.is_empty()).then(|| json!({"root": "", "state_dir": format!("{base}/none")}))
}

/// The table that holds back what poses as the human, and the state folders where a project waits for its own.
pub(super) fn poses_table(awaited: bool) -> Value {
    let base = layout::state_base().filter(|_| awaited);
    let state = base.map_or_else(String::new, |(base, _)| {
        base.join("none").to_string_lossy().into_owned()
    });
    json!({"root": "", "state_dir": state})
}

/// The table with the state folder by its real path, when a link lies on the way to it.
pub(super) fn table_by_real_state(table: &Value) -> Option<Value> {
    let (base, id) = state_dir(table).rsplit_once('/')?;
    let real = fs::canonicalize(base).ok()?;
    if real == Path::new(base) {
        return None;
    }
    let mut out = table.clone();
    out["state_dir"] = json!(real.join(id).to_string_lossy());
    Some(out)
}

/// The table for a project that has none on the disk: git ignores its folder, so a clean or a copy of the
/// project takes it away. What the one flow closes is a fixed list, so the guard needs no file for it, and
/// the next command that writes to the log writes the signed one again.
fn table_without_a_file(root: &Path) -> Option<Value> {
    // A folder with a log and no settings names no state folder of its own: the base of them all is closed.
    let state = crate::store::Project::state_dir_of_root(root)
        .or_else(|| Some(layout::state_base()?.0.join("none")))?;
    Some(json!({
        "root": root.to_string_lossy(),
        "state_dir": state.to_string_lossy(),
        "harness": crate::guardtable::harness_folders(),
    }))
}

/// The table that judges a call in a project: the signed one, or the fixed list where there is no file. A
/// file that is there and does not verify is an error, because somebody changed it.
pub(super) fn table_for(loc: &Loc) -> Result<Value, String> {
    if loc.table_text.is_none() {
        if let Some(t) = table_without_a_file(&loc.dir) {
            return Ok(t);
        }
    }
    load_table(loc)
}

/// Whether this machine holds the key of any project: where it holds none there is nothing of the engine to
/// close, and no call is denied.
pub(super) fn holds_any_key() -> bool {
    layout::state_base()
        .and_then(|(base, _)| fs::read_dir(base).ok())
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| crate::key::file_holds_a_key(&e.path()))
}

/// Every project a call in the folder `start` may touch: the one the engine works on first, then each folder
/// above that holds a project's settings or log. For a folder in a linked checkout that is the project of the
/// main checkout, whatever the checkout itself holds, unless the checkout is a workspace of its own
/// (`layout::checkout_of`): then its own comes first and the main checkout's second. Every one of them judges
/// the call, so a folder planted above or below a project takes nothing from it. A table with no settings and
/// no log beside it counts only when the engine signed it.
///
/// With `named`, the harness said which folder the project is: a folder further up is not looked at then, as
/// the engine does not look at it either.
pub(super) fn projects(start: &Path, named: bool) -> Vec<Loc> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut main: Option<PathBuf> = None;
    if let Some(linked) = layout::linked_worktree(start) {
        match layout::project_root(start) {
            Some(own) if own.starts_with(&linked.top) => {
                // The same place in the main checkout. A join with nothing would add a separator.
                main = own.strip_prefix(&linked.top).ok().map(|rel| {
                    if rel.as_os_str().is_empty() {
                        linked.main.clone()
                    } else {
                        linked.main.join(rel)
                    }
                });
                dirs.push(own);
            }
            root => dirs.push(root.unwrap_or(linked.main)),
        }
        dirs.extend(main.clone());
        // Any other copy of a project in the checkout is not read by the engine.
        dirs.extend(linked.top.ancestors().skip(1).map(Path::to_path_buf));
    } else {
        dirs.extend(start.ancestors().map(Path::to_path_buf));
    }
    let mut out: Vec<Loc> = Vec::new();
    for d in dirs {
        let of_main = main.as_ref() == Some(&d);
        if named && !out.is_empty() && !of_main {
            continue;
        }
        let d = crate::missing::canonicalize(&d).unwrap_or(d);
        let is_project = crate::missing::is_file(layout::config_file(&d))
            || crate::missing::is_file(layout::flat_log_file(&d));
        let loc = Loc {
            table_text: read_counted(&layout::guard_file(&d)).ok(),
            dir: d,
            has_factory: true,
        };
        // The main checkout may stand on a branch that holds no settings, or they may be gone.
        let counts = is_project || (loc.table_text.is_some() && load_table(&loc).is_ok());
        if counts && out.iter().all(|l| l.dir != loc.dir) {
            out.push(loc);
        }
    }
    out
}
