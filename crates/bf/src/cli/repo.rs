//! `bf repo add|list|sync`: the code repositories of a workspace.

use super::{checked, out, Args};
use crate::cli::context_of;
use crate::hook::MakeCx;
use crate::refusal::R;
use crate::reposync::sync_command;
use crate::store::Project;
use crate::{events, gitx, util};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

/// `bf repo add <name> <path> [--branch B] [--public true|false]`, `bf repo list` and `bf repo sync [<name>] [--for <point>]
/// [--quote <words>]`: the code repositories of a workspace.
pub(crate) fn cmd_repo(args: &Args, make_cx: &MakeCx) -> R<()> {
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    match args.pos_at(1, &super::what("repo_sub"))? {
        "add" => {
            if !p.workspace {
                return Err(crate::refusal::from_key("cli.repo.not_workspace", &[]));
            }
            let name = args.pos_at(2, &super::what("repo_name"))?;
            let path = args.pos_at(3, &super::what("repo_path"))?;
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(crate::refusal::from_key("cli.repo.bad_name", &[]));
            }
            if p.repos.iter().any(|r| r.name == name) {
                return Err(crate::refusal::from_key(
                    "cli.repo.listed",
                    &[("name", name)],
                ));
            }
            let given = Path::new(path);
            let joined = if given.is_absolute() {
                given.to_path_buf()
            } else {
                std::env::current_dir()?.join(given)
            };
            let abs = fs::canonicalize(&joined).map_err(|e| {
                crate::refusal::from_key(
                    "cli.repo.cannot_open",
                    &[
                        ("path", &joined.display().to_string()),
                        ("error", &e.to_string()),
                    ],
                )
            })?;
            check_repo_path(&p, &abs)?;
            let same =
                |r: &&crate::store::Repo| fs::canonicalize(&r.path).is_ok_and(|at| at == abs);
            if let Some(r) = p.repos.iter().find(same) {
                return Err(crate::refusal::from_key(
                    "cli.repo.listed_folder",
                    &[("name", &r.name), ("path", &abs.display().to_string())],
                ));
            }
            let branch = match args.flag("branch") {
                Some(b) => b.to_string(),
                None => gitx::current_branch(&abs).unwrap_or_else(|| "main".into()),
            };
            if !gitx::branch_exists(&abs, &branch) {
                return Err(crate::refusal::from_key(
                    "cli.repo.no_branch",
                    &[("branch", &branch), ("path", &abs.display().to_string())],
                ));
            }
            let public = match args.flag("public") {
                None => None,
                Some("true") => Some(true),
                Some("false") => Some(false),
                Some(other) => {
                    return Err(crate::refusal::from_key(
                        "cli.repo.bad_public",
                        &[("given", other)],
                    ))
                }
            };
            // Relative to the workspace when it lies beside it, otherwise absolute: the file is tracked.
            let shown = shown_path(&p, &abs);
            let file = p.workspace_file();
            let before = fs::read(&file).ok();
            let mut text = fs::read_to_string(&file).unwrap_or_default();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&format!(
                "\n[[repo]]\nname = {}\npath = {}\nmain_branch = {}\n",
                toml::Value::String(name.to_string()),
                toml::Value::String(shown),
                toml::Value::String(branch.clone()),
            ));
            if let Some(public) = public {
                let line = ["public", &public.to_string()].join(" = ");
                text.push_str(&line);
                text.push('\n');
            }
            util::atomic_write(&file, text.as_bytes())?;
            let added = match take_in(&p, name, &branch, &abs) {
                Ok(added) => added,
                Err(e) => {
                    // A "no" writes nothing: the next try starts from the list as it was.
                    match before {
                        Some(old) => util::atomic_write(&file, &old)?,
                        None => fs::remove_file(&file)?,
                    }
                    return Err(e);
                }
            };
            let v = json!({"name": name, "path": abs.to_string_lossy(), "branch": branch, "excluded": added});
            out(args, &v, || {
                let mut t = crate::strings::t(
                    "cli.repo.added",
                    &[("name", name), ("path", &abs.display().to_string())],
                );
                if !added.is_empty() {
                    t.push('\n');
                    t.push_str(&crate::strings::t(
                        "cli.repo.excluded",
                        &[("files", &added.join(", "))],
                    ));
                }
                t
            });
        }
        "list" => {
            let tips: Vec<String> = p
                .repos
                .iter()
                .map(|r| {
                    crate::gitx::heads(&r.path)
                        .tip(&r.branch)
                        .unwrap_or_default()
                })
                .collect();
            let v = json!(p
                .repos
                .iter()
                .zip(tips.iter())
                .map(|(r, tip)| json!({"name": r.name, "path": r.path.to_string_lossy(), "branch": r.branch, "tip": tip}))
                .collect::<Vec<_>>());
            out(args, &v, || {
                p.repos
                    .iter()
                    .zip(tips.iter())
                    .map(|(r, tip)| {
                        crate::strings::t(
                            "cli.repo.row",
                            &[
                                ("name", &r.name),
                                ("path", &r.path.display().to_string()),
                                ("branch", &r.branch),
                                ("tip", &tip.chars().take(10).collect::<String>()),
                            ],
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        "sync" => {
            let name = args.pos.get(2).map(String::as_str);
            let point = args
                .flag("for")
                .unwrap_or(crate::reposync::POINT_MANUAL)
                .to_string();
            let quote = args.flag("quote").unwrap_or("");
            let v = sync_command(&mut cx, &context_of(args)?, name, &point, quote)?;
            out(args, &v, || {
                v["repos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        _ => return Err(crate::refusal::from_key("cli.repo.usage", &[])),
    }
    Ok(())
}

/// The project opened again after its list of repositories changed, with the same intent in hand, if any.
fn reopen(p: &Project) -> R<Project> {
    if p.layout.has_intent() {
        return Project::discover_in(&p.root, p.space(), p.intent());
    }
    let mut again = Project::discover_workspace(&p.root)?;
    again.layout.space = p.layout.space.clone();
    again.layout.intent = None;
    Ok(again)
}

/// What follows the new entry in the workspace's list: the note of the main branch, the guard table, and the
/// folder hidden from the workspace's git. Returns the files that name the hidden folder.
fn take_in(p: &Project, name: &str, branch: &str, abs: &Path) -> R<Vec<String>> {
    let mut now = reopen(p)?;
    let tip = gitx::must(abs, &["rev-parse", branch]).ok();
    note_main_branch(&now, name, branch, tip)?;
    now.reload_policy()?;
    now.write_guard()?;
    now.ensure_excludes()
}

/// Note where the main branch of a new repository stands: in the head of the intent in hand and in the
/// workspace's note, or in the note alone when there is no intent or the one in hand is a run of the old flow,
/// to which nothing is written.
fn note_main_branch(p: &Project, name: &str, branch: &str, tip: Option<String>) -> R<()> {
    if p.layout.has_intent() && !crate::hook::shape::is_old_run(p) {
        return events::update_head(p, |h| {
            let e = h.repos.entry(name.to_string()).or_default();
            e.branch = Some(branch.to_string());
            e.commit = tip;
            true
        });
    }
    let now = events::RepoHead {
        branch: Some(branch.to_string()),
        commit: tip,
        ..Default::default()
    };
    let after = [(name.to_string(), now)].into_iter().collect();
    events::write_note(p, &Default::default(), &after, None)
}

/// How a repository path is written in `factory/workspace.toml`: relative to the workspace (inside it, or
/// a sibling), otherwise absolute.
fn shown_path(p: &Project, abs: &Path) -> String {
    if let Ok(rel) = abs.strip_prefix(&p.root) {
        return rel.to_string_lossy().to_string();
    }
    pathdiff(abs, &p.root).unwrap_or_else(|| abs.to_string_lossy().to_string())
}

/// A code repository may be apart from the workspace or a folder inside it; it must be the top of its own
/// git repository, and not the workspace itself or a place the factory keeps its own files.
fn check_repo_path(p: &Project, abs: &Path) -> R<()> {
    if abs == p.root || p.root.starts_with(abs) {
        return Err(crate::refusal::from_key("cli.repo.workspace_itself", &[]));
    }
    if let Ok(rel) = abs.strip_prefix(&p.root) {
        let first = rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();
        if matches!(first.as_str(), "factory" | ".bf" | ".claude" | ".git") {
            return Err(crate::refusal::from_key(
                "cli.repo.inside_factory",
                &[("path", &abs.display().to_string()), ("first", &first)],
            ));
        }
    }
    if !gitx::is_repo(abs) || !abs.join(".git").exists() {
        return Err(crate::refusal::from_key(
            "cli.repo.not_top",
            &[("path", &abs.display().to_string())],
        ));
    }
    Ok(())
}

/// `path` relative to `base` when both are absolute and `path` is not below `base` (a sibling folder).
fn pathdiff(path: &Path, base: &Path) -> Option<String> {
    let pc: Vec<_> = path.components().collect();
    let bc: Vec<_> = base.components().collect();
    let common = pc.iter().zip(bc.iter()).take_while(|(a, b)| a == b).count();
    if common == 0 || common < 2 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..bc.len() {
        out.push("..");
    }
    for c in &pc[common..] {
        out.push(c.as_os_str());
    }
    Some(out.to_string_lossy().to_string())
}
