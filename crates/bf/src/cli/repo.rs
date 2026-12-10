//! `bf repo add|list|sync`: the code repositories of a workspace.

use super::{out, project, Args};
use crate::refusal::R;
use crate::store::Project;
use crate::{events, gitx, run, util};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

/// `bf repo add <name> <path> [--branch B]`, `bf repo list` and `bf repo sync [<name>] [--for <point>]
/// [--quote <words>]`: the code repositories of a workspace.
pub(crate) fn cmd_repo(args: &Args) -> R<()> {
    let p = project(args)?;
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
            // Relative to the workspace when it lies beside it, otherwise absolute: the file is tracked.
            let shown = shown_path(&p, &abs);
            let file = p.workspace_file();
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
            util::atomic_write(&file, text.as_bytes())?;
            let mut p2 = Project::discover(&p.root)?;
            let tip = gitx::must(&abs, &["rev-parse", &branch]).ok();
            events::update_head(&p2, |h| {
                let e = h.repos.entry(name.to_string()).or_default();
                e.branch = Some(branch.clone());
                e.commit = tip;
                true
            })?;
            p2.reload_policy()?;
            p2.write_guard()?;
            let added = p2.ensure_excludes()?;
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
            let st = events::replay(&p)?;
            let pos = run::main_positions(&p, &st)?;
            let v = json!(p
                .repos
                .iter()
                .zip(pos.iter())
                .map(|(r, m)| json!({"name": r.name, "path": r.path.to_string_lossy(), "branch": r.branch, "tip": m.tip, "ok": !m.moved}))
                .collect::<Vec<_>>());
            out(args, &v, || {
                p.repos
                    .iter()
                    .zip(pos.iter())
                    .map(|(r, m)| {
                        crate::strings::t(
                            "cli.repo.row",
                            &[
                                ("name", &r.name),
                                ("path", &r.path.display().to_string()),
                                ("branch", &r.branch),
                                ("tip", &m.tip.chars().take(10).collect::<String>()),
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
            let v = crate::reposync::sync_command(&p, &args.context()?, name, &point, quote)?;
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
