//! Working copies that do not lie where the session that conducts their intent writes. A session in a git
//! worktree of the workspace writes nothing in the main checkout, so a unit's or checkpoint's copy there
//! (made before the engine placed copies by session) cannot be built in; a copy recorded in a worktree
//! whose folder is gone is lost. `bf repair copy <id> --move` makes the copy again where the session that
//! runs it writes: it logs the old place, the new place and every file nobody committed (with its hash),
//! then discards the old copy and makes a fresh one from the same branch. Commits stay on the branch.

use crate::events;
use crate::gitx;
use crate::refusal::{from_key, R};
use crate::run::{checkpoint_repos, ensure_checkpoint_worktree, under_repo};
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The command that makes the copy `id` again where the session that runs it writes.
pub fn command(id: &str) -> String {
    format!("bf repair copy {id} --move")
}

/// What a copy is: a unit's, a checkpoint's, or neither.
fn kind_of(pl: &crate::plan::Plan, id: &str) -> Option<&'static str> {
    if pl.unit(id).is_some() {
        Some("unit")
    } else if pl.checkpoints.iter().any(|c| c["id"].as_str() == Some(id)) {
        Some("checkpoint")
    } else {
        None
    }
}

/// The copies a role of the intent writes in now: the units at work and the open checkpoints that have
/// started, with the kind of each.
fn at_work(st: &events::State, pl: &crate::plan::Plan) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for u in &pl.units {
        let id = u["id"].as_str().unwrap_or("");
        let state = st.unit_state(id);
        if st.units.contains_key(id) && !state.is_empty() && state != "landed" {
            out.push((id.to_string(), "unit"));
        }
    }
    for c in &pl.checkpoints {
        let k = c["id"].as_str().unwrap_or("");
        let started = pl.units.iter().any(|u| {
            u["checkpoint"].as_str() == Some(k)
                && st.units.contains_key(u["id"].as_str().unwrap_or(""))
        });
        if !k.is_empty() && started && !st.closed.contains_key(k) {
            out.push((k.to_string(), "checkpoint"));
        }
    }
    out
}

/// One copy that needs `bf repair copy <id> --move`: lost (recorded in a worktree whose folder is gone),
/// or lying in the main checkout while the session that asks runs in a worktree.
pub struct Misplaced {
    pub id: String,
    pub kind: &'static str,
    pub at: PathBuf,
    pub lost: bool,
}

/// The copies of the intent in hand that need moving, for the session that asks.
pub fn misplaced(p: &Project, st: &events::State) -> Vec<Misplaced> {
    let Ok(pl) = crate::plan::load(p) else {
        return Vec::new();
    };
    let recorded = p.recorded_copies();
    let mut out = Vec::new();
    for (id, kind) in at_work(st, &pl) {
        let at = p.copy_dir(&id);
        let here = p.session_place(&p.work_dir().join(&id));
        if recorded.contains_key(&id) && !at.exists() {
            out.push(Misplaced {
                id,
                kind,
                at,
                lost: true,
            });
        } else if at.exists() && at != here && !recorded.contains_key(&id) {
            // A copy in the main checkout, asked about from a worktree session.
            out.push(Misplaced {
                id,
                kind,
                at,
                lost: false,
            });
        }
    }
    out
}

/// The step `bf next` gives the conductor for each copy that needs moving.
pub fn directives(p: &Project, st: &events::State) -> Vec<Value> {
    misplaced(p, st)
        .into_iter()
        .map(|m| {
            let key = if m.lost {
                "copy_place.next.lost"
            } else {
                "copy_place.next.main"
            };
            json!({
                "role": "conductor",
                "action": "move-copy",
                "copy": m.id,
                "kind": m.kind,
                "path": m.at.to_string_lossy(),
                "lost": m.lost,
                "command": command(&m.id),
                "note": t(key, &[("id", &m.id), ("path", &m.at.to_string_lossy()), ("command", &command(&m.id))]),
            })
        })
        .collect()
}

/// Take every git worktree in `top` (one, or one per repository folder) out of its repository, then the
/// folder itself.
fn remove_old(p: &Project, repos: &[crate::store::Repo], top: &Path) -> R<()> {
    for r in repos {
        for wc in [top.to_path_buf(), top.join(&r.name)] {
            under_repo(p, &r.name, || {
                if wc.join(".git").exists() {
                    let _ = gitx::run(
                        &r.path,
                        &["worktree", "remove", "--force", &wc.to_string_lossy()],
                        &[],
                    );
                }
                let _ = gitx::run(&r.path, &["worktree", "prune"], &[]);
                Ok(())
            })?;
        }
    }
    if top.exists() {
        fs::remove_dir_all(top)?;
    }
    for r in repos {
        let _ = gitx::run(&r.path, &["worktree", "prune"], &[]);
    }
    Ok(())
}

/// `bf repair copy <id> --move`, under the engine's lock: the copy of a unit at work or of an open
/// checkpoint is made again where the session that runs the command writes.
pub fn move_here(p: &Project, id: &str) -> R<Value> {
    let pl0 = crate::plan::load(p)?;
    let kind = kind_of(&pl0, id).ok_or_else(|| from_key("copy_place.unknown", &[("id", id)]))?;
    let k = if kind == "unit" {
        pl0.unit(id)
            .and_then(|u| u["checkpoint"].as_str())
            .unwrap_or("")
            .to_string()
    } else {
        id.to_string()
    };
    // A landing turn of the checkpoint merges in these copies with only its turn lock held.
    let Some(_turn) = crate::lock::turn(p, &k)? else {
        return Err(from_key("copy_place.landing", &[("id", id), ("k", &k)]));
    };
    if crate::lock::turn_mark(p, &k).exists() {
        return Err(from_key("copy_place.landing", &[("id", id), ("k", &k)]));
    }
    let _lock = crate::lock::engine(p, &t("copy_place.lock", &[("id", id)]))?;
    let st = events::require_chain(p)?;
    crate::run::need_run(&st)?;
    let pl = crate::plan::load(p)?;
    if !at_work(&st, &pl).iter().any(|(x, _)| x == id) {
        return Err(from_key("copy_place.not_at_work", &[("id", id)]));
    }
    if kind == "checkpoint" && crate::repaircopy::builds_there(&st, id) {
        return Err(from_key("copy_place.building", &[("id", id)]));
    }
    let old = p.copy_dir(id);
    let here = p.session_place(&p.work_dir().join(id));
    if old == here && old.exists() {
        return Err(from_key(
            "copy_place.here",
            &[("id", id), ("path", &old.to_string_lossy())],
        ));
    }
    let repos: Vec<crate::store::Repo> = if kind == "unit" {
        let u = pl.unit(id).cloned().unwrap_or_default();
        vec![p.repo_of_unit(&u)?.clone()]
    } else {
        checkpoint_repos(p, &pl, id)?.into_iter().cloned().collect()
    };
    // The files nobody committed in the old copy, each with its content hash, are named before they go.
    let files: Vec<Value> = if old.exists() {
        crate::repaircopy::stray_or_none(&old)
            .into_iter()
            .map(|s| {
                let wc = if s.repo.is_empty() {
                    old.clone()
                } else {
                    old.join(&s.repo)
                };
                let hash = crate::repaircopy::file_hash(&wc, &s.path);
                json!({"path": s.shown(), "change": s.change, "hash": hash})
            })
            .collect()
    } else {
        Vec::new()
    };
    let ev = events::append(
        p,
        "copy.moved",
        json!({
            "copy": id,
            "kind": kind,
            "from": old.to_string_lossy(),
            "to": here.to_string_lossy(),
            "lost": !old.exists(),
            "files": files,
        }),
    )?;
    remove_old(p, &repos, &old)?;
    p.forget_copy(id);
    if kind == "unit" {
        crate::run::cleanup::ensure_unit_copy(p, id)?;
    } else {
        for r in &repos {
            ensure_checkpoint_worktree(p, id, r)?;
        }
    }
    let made = p.copy_dir(id);
    p.write_guard()?;
    Ok(json!({
        "copy": id,
        "kind": kind,
        "from": old.to_string_lossy(),
        "to": made.to_string_lossy(),
        "discarded": files,
        "event": ev["seq"],
    }))
}

/// The plain answer of `move_here`.
pub fn text(v: &Value) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let n = v["discarded"].as_array().map(|a| a.len()).unwrap_or(0);
    format!(
        "{}\n",
        t(
            "copy_place.out.done",
            &[
                ("id", &s("copy")),
                ("from", &s("from")),
                ("to", &s("to")),
                ("n", &n.to_string()),
            ],
        )
    )
}
