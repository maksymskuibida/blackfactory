//! Where a command check record runs in a checkpoint (its `repos` field).
//!
//! A checkpoint whose units change several repositories holds one copy per repository under its folder.
//! A check runs in the copy of each repository the checkpoint changes (the default, `changed`), in the
//! copies of the repositories it names, or once in the checkpoint's folder (`checkpoint`). In a checkpoint
//! of one repository the folder is the repository's copy, so all three run in the same place.

use crate::plan::Plan;
use crate::refusal::{refuse, R};
use crate::run::{checkpoint_repos, checkpoint_wt};
use crate::store::{s, Project};
use crate::strings::t;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The value of a check record's `repos` field.
#[derive(Clone, Debug, PartialEq)]
pub enum Repos {
    /// Not set, or `"changed"`: each repository the checkpoint's units change.
    Changed,
    /// `"checkpoint"`: once, in the checkpoint's folder.
    Checkpoint,
    /// The repositories named.
    Named(Vec<String>),
}

/// The field as written, or `None` when it has a form the engine does not know.
pub fn parse(check: &Value) -> Option<Repos> {
    match check.get("repos") {
        None | Some(Value::Null) => Some(Repos::Changed),
        Some(Value::String(x)) if x == "changed" => Some(Repos::Changed),
        Some(Value::String(x)) if x == "checkpoint" => Some(Repos::Checkpoint),
        Some(Value::Array(a)) if !a.is_empty() => {
            let names: Vec<String> = a
                .iter()
                .filter_map(|x| x.as_str().map(|n| n.trim().to_string()))
                .collect();
            (names.len() == a.len() && names.iter().all(|n| !n.is_empty()))
                .then_some(Repos::Named(names))
        }
        _ => None,
    }
}

/// The record field's problem, for the record check: a form the engine does not know.
pub fn field_problem(obj: &serde_json::Map<String, Value>) -> Option<String> {
    let v = Value::Object(obj.clone());
    (obj.contains_key("repos") && parse(&v).is_none()).then(|| t("check_repos.bad_field", &[]))
}

/// The names in `repos` that are not among the checkpoint's repositories.
fn unknown_names(p: &Project, pl: &Plan, k: &str, check: &Value) -> Vec<String> {
    let Some(Repos::Named(names)) = parse(check) else {
        return vec![];
    };
    let known: Vec<String> = checkpoint_repos(p, pl, k)
        .map(|v| v.iter().map(|r| r.name.clone()).collect())
        .unwrap_or_default();
    names.into_iter().filter(|n| !known.contains(n)).collect()
}

/// The repositories of a checkpoint, by name, joined for a message.
fn known_line(p: &Project, pl: &Plan, k: &str) -> String {
    checkpoint_repos(p, pl, k)
        .map(|v| {
            v.iter()
                .map(|r| format!("`{}`", r.name))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// Plan problems: a command check listed by a checkpoint names a repository that is not among the
/// checkpoint's repositories. A check listed by several checkpoints is judged for each.
pub fn plan_problems(p: &Project, pl: &Plan) -> Vec<String> {
    let mut out = vec![];
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        for cid in crate::store::str_list(k, "checks") {
            let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) else {
                continue;
            };
            if s(c, "how") != "command" {
                continue;
            }
            for name in unknown_names(p, pl, kid, c) {
                out.push(t(
                    "check_repos.plan.unknown",
                    &[
                        ("check", &cid),
                        ("repo", &name),
                        ("checkpoint", kid),
                        ("known", &known_line(p, pl, kid)),
                    ],
                ));
            }
        }
    }
    out
}

/// The folders a check runs in for checkpoint `k`, in the order of the workspace's repositories. One
/// folder, the checkpoint's own, when the checkpoint changes one repository.
pub fn folders(p: &Project, pl: &Plan, k: &str, check: &Value) -> R<Vec<PathBuf>> {
    let root = p.copy_dir(k);
    let repos = checkpoint_repos(p, pl, k)?;
    if repos.len() <= 1 {
        return Ok(vec![root]);
    }
    let cid = s(check, "id");
    match parse(check) {
        Some(Repos::Checkpoint) => Ok(vec![root]),
        Some(Repos::Changed) => repos.iter().map(|r| checkpoint_wt(p, pl, k, r)).collect(),
        Some(Repos::Named(names)) => {
            if let Some(bad) = unknown_names(p, pl, k, check).first() {
                return Err(refuse(
                    t(
                        "check_repos.run.unknown.what",
                        &[("check", cid), ("repo", bad), ("checkpoint", k)],
                    ),
                    t(
                        "check_repos.run.unknown.why",
                        &[("checkpoint", k), ("known", &known_line(p, pl, k))],
                    ),
                    &[&t("check_repos.run.unknown.step", &[("check", cid)])],
                    t("check_repos.run.unknown.check", &[]),
                ));
            }
            Ok(repos
                .iter()
                .filter(|r| names.contains(&r.name))
                .map(|r| checkpoint_wt(p, pl, k, r))
                .collect::<R<Vec<_>>>()?)
        }
        None => Err(refuse(
            t("check_repos.run.bad.what", &[("check", cid)]),
            t("check_repos.bad_field", &[]),
            &[&t("check_repos.run.unknown.step", &[("check", cid)])],
            t("check_repos.run.unknown.check", &[]),
        )),
    }
}

/// The names of the repositories whose copies a check runs in for checkpoint `k`. Empty when it runs in
/// the checkpoint's folder above the copies of several repositories, which is no repository's folder.
pub fn repo_names(p: &Project, pl: &Plan, k: &str, check: &Value) -> Vec<String> {
    let Ok(repos) = checkpoint_repos(p, pl, k) else {
        return vec![];
    };
    if repos.len() <= 1 {
        return repos.iter().map(|r| r.name.clone()).collect();
    }
    match parse(check) {
        Some(Repos::Changed) => repos.iter().map(|r| r.name.clone()).collect(),
        Some(Repos::Named(names)) => repos
            .iter()
            .filter(|r| names.contains(&r.name))
            .map(|r| r.name.clone())
            .collect(),
        _ => vec![],
    }
}

/// The checkpoint whose folder `top` is, if any.
pub fn checkpoint_of_folder(p: &Project, pl: &Plan, top: &Path) -> Option<String> {
    let canon = |x: &Path| x.canonicalize().unwrap_or_else(|_| x.to_path_buf());
    let top = canon(top);
    pl.checkpoints
        .iter()
        .map(|k| s(k, "id").to_string())
        .find(|k| canon(&p.copy_dir(k)) == top)
}
