//! U-103 (A-73): `bf unit restore <U> <path>... --token <T>`. The builder puts a file it changed by
//! mistake outside its scope back to its content at the landing diff's base, or removes it when the
//! base has no such file. The event changes no state, round or attempt.

use crate::events;
use crate::refusal::{refuse_owned, R};
use crate::store::{s, Project};
use crate::strings;
use crate::{plan, run, scope, util};
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Stdio};

fn no(what: String, because: String, steps: Vec<String>) -> crate::refusal::Fail {
    refuse_owned(
        what,
        because,
        steps,
        &strings::t("sweep_core.scope_restore.no.1", &[]),
    )
}

/// Raw git output (a byte compare cannot use the trimmed text of the shared helper).
fn git(prog: &str, dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let mut c = Command::new(prog);
    c.arg("-C").arg(dir).args(args).stdin(Stdio::null());
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_")) {
            c.env_remove(k);
        }
    }
    c.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    c.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout)
}

/// What the base holds at a path: None when nothing, else (mode, blob id, content).
type Held = Option<(String, String, Vec<u8>)>;

fn held(g: &str, repo: &Path, base: &str, path: &str) -> Result<Held, String> {
    let Some(t) = git(g, repo, &["ls-tree", base, "--", path]) else {
        return Err(strings::t("sweep_core.scope_restore.held.1", &[]).into());
    };
    let t = String::from_utf8_lossy(&t).to_string();
    let Some(line) = t.lines().next() else {
        return Ok(None);
    };
    let (meta, name) = line.split_once('\t').unwrap_or((line, ""));
    let m: Vec<&str> = meta.split(' ').collect();
    if name != path || m.len() < 3 {
        return Err(strings::t("sweep_core.scope_restore.held.2", &[]).into());
    }
    if m[1] != "blob" || m[0] == "120000" {
        return Err(strings::t("sweep_core.scope_restore.held.3", &[]).into());
    }
    let Some(bytes) = git(g, repo, &["cat-file", "blob", m[2]]) else {
        return Err(strings::t("sweep_core.scope_restore.held.4", &[]).into());
    };
    Ok(Some((m[0].to_string(), m[2].to_string(), bytes)))
}

fn write_fail(path: &str, e: std::io::Error) -> crate::refusal::Fail {
    no(
        strings::t(
            "sweep_core.scope_restore.write_fail.1",
            &[("path", &path.to_string())],
        ),
        strings::t(
            "sweep_core.scope_restore.write_fail.2",
            &[("e", &e.to_string())],
        ),
        vec![strings::t("sweep_core.scope_restore.write_fail.3", &[]).into()],
    )
}

pub fn restore(p: &Project, unit: &str, paths: &[String], token: Option<&str>) -> R<Value> {
    let what = strings::t(
        "sweep_core.scope_restore.restore.1",
        &[("unit", &unit.to_string())],
    );
    let st = events::require_chain(p)?;
    run::need_run(&st)?;
    let pl = plan::load(p)?;
    let Some(u) = pl.unit(unit) else {
        return Err(no(
            what,
            strings::t("sweep_core.scope_restore.restore.2", &[]).into(),
            vec![strings::t("sweep_core.scope_restore.restore.3", &[]).into()],
        ));
    };
    let cur = st.unit_state(unit).to_string();
    let again = cur == "blocked" && scope::reconsider::request_from(&st, unit);
    if !(matches!(cur.as_str(), "running" | "fixing") || again) || paths.is_empty() {
        let why = strings::t(
            "sweep_core.scope_restore.restore.4",
            &[("unit", &unit.to_string()), ("cur", &cur.to_string())],
        );
        return Err(no(
            what,
            why,
            vec![strings::t("sweep_core.scope_restore.restore.5", &[]).into()],
        ));
    }
    if p.policy.roles.tokens {
        // Checked, not spent: the builder goes on in the same turn.
        run::check_token(p, unit, "builder", token)?;
    }
    let repo = p.repo_of_unit(u)?.clone();
    let wc = p.work_dir().join(unit);
    let g = if p.policy.exec.git.is_empty() {
        "git".to_string()
    } else {
        p.policy.exec.git.clone()
    };
    let branches = [p.checkpoint_branch(s(u, "checkpoint")), p.unit_branch(unit)];
    let base = git(&g, &repo.path, &["merge-base", &branches[0], &branches[1]])
        .map(|o| String::from_utf8_lossy(&o).trim().to_string())
        .filter(|b| !b.is_empty())
        .ok_or_else(|| {
            no(
                what.clone(),
                strings::t("sweep_core.scope_restore.restore.6", &[]).into(),
                vec![strings::t("sweep_core.scope_restore.restore.7", &[]).into()],
            )
        })?;
    let files = scope::unit_files(&st, u);
    let (mut todo, mut bad): (Vec<(String, Held)>, Vec<String>) = (vec![], vec![]);
    for raw in paths {
        let Some(path) = scope::normalize_path(raw) else {
            bad.push(strings::t(
                "sweep_core.scope_restore.restore.8",
                &[("raw", &raw.to_string())],
            ));
            continue;
        };
        let lower = path.to_lowercase();
        let side = scope::holder_beside(p, &pl, &st, unit, &path);
        // A restore only narrows the change: the rule about a unit beside is not asked.
        let hard = scope::hard_rule(p, &pl, &st, unit, raw).filter(|r| {
            !side.as_ref().is_some_and(|v| {
                r.starts_with(&strings::t(
                    "sweep_core.scope_restore.restore.9",
                    &[("v", &v.to_string())],
                ))
            })
        });
        let r: Result<Held, String> = if files
            .iter()
            .any(|f| util::path_matches(&f.to_lowercase(), &lower))
        {
            Err(strings::t("sweep_core.scope_restore.restore.10", &[]).into())
        } else if let Some(h) = hard {
            Err(h)
        } else if wc.join(&path).is_dir() {
            Err(strings::t("sweep_core.scope_restore.restore.11", &[]).into())
        } else {
            held(&g, &repo.path, &base, &path)
        };
        match r {
            Ok(h) => todo.push((path, h)),
            Err(e) => bad.push(format!("{path}: {e}")),
        }
    }
    if !bad.is_empty() {
        return Err(no(
            what,
            strings::t(
                "sweep_core.scope_restore.restore.12",
                &[("v1", &bad.join("; ").to_string())],
            ),
            vec![
                strings::t("sweep_core.scope_restore.restore.13", &[]).into(),
                strings::t("sweep_core.scope_restore.restore.14", &[]).into(),
            ],
        ));
    }
    let (mut done, mut put, mut gone): (Vec<Value>, Vec<&str>, Vec<&str>) =
        (vec![], vec![], vec![]);
    for (path, h) in &todo {
        let at = wc.join(path);
        if let Some((mode, blob, bytes)) = h {
            util::atomic_write(&at, bytes)
                .and_then(|_| {
                    use std::os::unix::fs::PermissionsExt;
                    let m = if mode == "100755" { 0o755 } else { 0o644 };
                    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(m))
                })
                .map_err(|e| write_fail(path, e))?;
            done.push(json!({"path": path, "base": base, "blob": blob}));
            put.push(path);
        } else {
            if at.symlink_metadata().is_ok() {
                std::fs::remove_file(&at).map_err(|e| write_fail(path, e))?;
            }
            done.push(json!({"path": path, "base": base, "absent": true}));
            gone.push(path);
        }
    }
    let mut data = json!({"unit": unit, "files": done});
    if again {
        // The unit goes back to the state it was blocked from.
        data["to"] = json!(scope::reconsider::back_state(&st, unit));
    }
    events::append(p, "unit.scope.restore", data)?;
    if again {
        // The blocked report counted as an attempt; the limit still parks a unit that keeps blocking.
        run::park_if_looping(p, unit)?;
    }
    let mut parts: Vec<String> = vec![];
    if !put.is_empty() {
        parts.push(strings::t(
            "sweep_core.scope_restore.restore.15",
            &[("v1", &put.join(", ").to_string())],
        ));
    }
    if !gone.is_empty() {
        parts.push(strings::t(
            "sweep_core.scope_restore.restore.16",
            &[("v1", &gone.join(", ").to_string())],
        ));
    }
    Ok(
        json!({"unit": unit, "base": base, "restored": put, "removed": gone, "files": done,
        "line": format!("{unit}: {}", parts.join("; "))}),
    )
}
