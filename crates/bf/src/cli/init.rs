//! `bf init [--workspace]`.

use super::{out, start_dir, Args};
use crate::refusal::R;
use crate::store::{default_policy_text, Project};
use crate::{events, gitx, util};
use serde_json::json;
use std::fs;
use std::path::Path;

pub(crate) fn cmd_init(args: &Args) -> R<()> {
    // From a git worktree's copy of a workspace, the workspace is the main checkout's.
    let dir = crate::store::layout::as_in_main(&fs::canonicalize(start_dir(args))?);
    // Such a project would be refused by every other command, so nothing of it is written.
    if let Some((tree, common)) = crate::store::layout::tree_without_main(&dir) {
        let (tree, common) = (tree.to_string_lossy(), common.to_string_lossy());
        return Err(crate::refusal::from_key(
            "layout.init_no_main_checkout",
            &[("tree", &tree), ("common", &common)],
        ));
    }
    let workspace = args.has("workspace");
    // A workspace is a folder of its own that holds the factory and points at code repositories; it is
    // normally a private git repository, and gets one here if it is not one yet.
    if workspace && !dir.join(".git").exists() {
        let o = gitx::run(&dir, &["init", "-q", "-b", "main"], &[])?;
        if !o.ok {
            return Err(crate::refusal::from_key(
                "cli.init.git_failed",
                &[("error", &o.stderr)],
            ));
        }
    }
    if !workspace && !dir.join(".git").exists() {
        return Err(crate::refusal::from_key("cli.init.not_a_repository", &[]));
    }
    let existed = crate::store::layout::config_file(&dir).is_file();
    // A project that is already here and whose key this machine does not hold never gets a second key
    // silently: a new one is made only when asked for by name.
    let new_key = args.has("new-key");
    if existed && !new_key {
        let found = Project::discover_workspace(&dir);
        if let Some(p) = found
            .ok()
            .filter(|p| !p.config.project_id.is_empty() && crate::reader::is_reader(p))
        {
            out(args, &json!({"initialised": false, "reader": true}), || {
                crate::reader::init_text(&p)
            });
            return Ok(());
        }
    }
    if existed && crate::key::variable_is_set() {
        refuse_second_key(&dir, new_key)?;
    }
    // The one flow makes no intent that nobody asked for: `bf intent new` makes the first one.
    let empty = !existed;
    // A run of the old flow is history, and a damaged log is mended first: nothing is made in it and its head is not written.
    let old_run = crate::project::runs::is_closed(
        &dir,
        crate::store::layout::DEFAULT_SPACE,
        crate::store::layout::FIRST_INTENT,
    );
    let folders = if empty || old_run || !crate::store::layout::detect_flat(&dir) {
        crate::store::layout::empty_folders(&dir)
    } else {
        crate::store::layout::init_folders(&dir)
    };
    // Read before anything is made, so that a "no" to it leaves nothing behind.
    let gi = dir.join(".gitignore");
    let ignored = crate::store::bytes_of(&gi)?.unwrap_or_default();
    let ignored = String::from_utf8_lossy(&ignored).into_owned();
    let main = match existed {
        true => MainBranch::default(),
        false => main_branch(&dir, workspace)?,
    };
    for d in folders {
        fs::create_dir_all(d)?;
    }
    let project_id = util::random_hex(8)?;
    // A policy that is there before this machine has a key names the programs of another one.
    let from_elsewhere = crate::store::layout::policy_file(&dir).exists();
    let mut wrote = serde_json::Map::new();
    if !existed {
        let name = args.flag("name").map(|x| x.to_string()).unwrap_or_else(|| {
            dir.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "project".into())
        });
        let cfg = crate::strings::t(
            "cli.init.config_file",
            &[
                ("project", &toml::Value::String(name).to_string()),
                ("project_id", &project_id),
                ("main", &toml::Value::String(main.name.clone()).to_string()),
            ],
        );
        fs::write(crate::store::layout::config_file(&dir), cfg)?;
        if workspace && !crate::store::layout::workspace_file(&dir).exists() {
            fs::write(
                crate::store::layout::workspace_file(&dir),
                crate::strings::t("cli.init.workspace_file", &[]),
            )?;
        }
        wrote = write_policy(&dir)?;
    } else {
        // A project from before the state folder gets its id.
        let cfg_path = crate::store::layout::config_file(&dir);
        let cfg = fs::read_to_string(&cfg_path)?;
        if !cfg
            .lines()
            .any(|l| l.trim_start().starts_with("project_id"))
        {
            fs::write(&cfg_path, format!("{cfg}project_id = \"{project_id}\"\n"))?;
        }
    }
    if !ignored.lines().any(|l| [".bf/", ".bf"].contains(&l.trim())) {
        crate::store::add_lines(&gi, &[".bf/".to_string()])?;
    }
    if empty {
        return finish_empty(args, &dir, from_elsewhere, &main, wrote);
    }
    let mut p = Project::discover_workspace(&dir)?;
    // A project with no flat first intent, or with one of the old flow, has no log of its own to put right.
    if old_run || !p.layout.has_intent() {
        note_programs(&p, from_elsewhere)?;
        let key_made = p.ensure_state()?;
        if new_key && key_made {
            crate::upkeep::rebuild::not_after_a_new_key(&p)?;
        }
        // What the policy may set is known only now, and the guard's table is made from it.
        p.reload_policy()?;
        p.write_guard()?;
        let _ = p.ensure_excludes()?;
        said(args, &p, new_key && key_made);
        return Ok(());
    }
    // The state folder, outside the project tree, owner only: the key and the log head.
    note_programs(&p, from_elsewhere)?;
    let key_made = p.ensure_state()?;
    if new_key && key_made {
        crate::upkeep::rebuild::not_after_a_new_key(&p)?;
    }
    // What the policy may set is known only now, and the guard's table is made from it.
    p.reload_policy()?;
    ensure_head(&p)?;
    // The first policy of a project on this machine is accepted by `bf init`; a later change on disk is
    // accepted on the human's words, as for every rule file.
    // The main branch as it stands now is where the engine starts counting.
    events::update_head(&p, |h| record_repo_heads(&p, h))?;
    p.write_guard()?;
    // A workspace whose code repositories live inside it keeps them out of its own git repository.
    let _ = p.ensure_excludes()?;
    said(args, &p, new_key && key_made);
    Ok(())
}

/// The main branch that a new project's settings name, and the line about it when it is not the branch that is checked out.
#[derive(Default)]
struct MainBranch {
    name: String,
    /// When no branch is checked out.
    detached: Option<String>,
    /// When another one is.
    other: Option<String>,
}

/// The branch that the remote names as its default, as this clone knows it: nothing here opens a connection.
fn default_there(dir: &Path) -> Option<String> {
    let below = ["refs/remotes", &gitx::remote_of(dir)?, ""].join("/");
    let head = gitx::must(
        dir,
        &["symbolic-ref", "--quiet", &[&below, "HEAD"].concat()],
    )
    .ok()?;
    head.trim().strip_prefix(&below).map(str::to_string)
}

/// The default branch of the remote when another one is checked out, which may be there for one piece of work. Else the
/// checked-out branch, and `main` for a workspace, whose own branch is not built on. On a detached head it is `main`
/// where that points at this commit, here or on the remote, then another local branch there, then one of the remote,
/// else `main`. The line says which.
fn main_branch(dir: &Path, workspace: bool) -> R<MainBranch> {
    const USUAL: &str = "main";
    if let Some(now) = gitx::current_branch(dir) {
        if workspace {
            return Ok(MainBranch {
                name: USUAL.into(),
                ..MainBranch::default()
            });
        }
        let first = default_there(dir).filter(|first| *first != now);
        let other = first.as_ref().map(|main| {
            let of = [("main", main.as_str()), ("now", &now)];
            crate::strings::t("cli.init.other.line", &of)
        });
        return Ok(MainBranch {
            name: first.unwrap_or(now),
            other,
            ..MainBranch::default()
        });
    }
    let (name, why) = match workspace {
        true => (
            USUAL.into(),
            usual_name(dir, USUAL, "cli.init.detached.workspace", &[]),
        ),
        false => branch_of_this_commit(dir, USUAL)?,
    };
    let line = crate::strings::t("cli.init.detached.line", &[("main", &name), ("why", &why)]);
    Ok(MainBranch {
        name,
        detached: Some(line),
        ..MainBranch::default()
    })
}

/// The branch that a detached head takes, and why.
fn branch_of_this_commit(dir: &Path, usual: &str) -> R<(String, String)> {
    let local = branches_here(dir, "refs/heads/")?;
    let remote = gitx::remote_of(dir).unwrap_or_default();
    let there = match remote.is_empty() {
        true => Vec::new(),
        false => branches_here(dir, &["refs/remotes", &remote, ""].join("/"))?,
    };
    let is_usual = |b: &&String| *b == usual;
    let (name, of_remote) = if let Some(b) = local.iter().find(is_usual) {
        (b, false)
    } else if let Some(b) = there.iter().find(is_usual) {
        (b, true)
    } else if let Some(b) = local.first() {
        (b, false)
    } else if let Some(b) = there.first() {
        (b, true)
    } else {
        // Two remotes and no `origin`: their branches may stand here, and none of them can be taken.
        let any = branches_here(dir, "refs/remotes/")?;
        let key = if any.is_empty() {
            "cli.init.detached.none"
        } else {
            "cli.init.detached.unclear"
        };
        return Ok((usual.into(), usual_name(dir, usual, key, &any)));
    };
    let mut others: Vec<String> = local.iter().filter(|b| *b != name).cloned().collect();
    if of_remote {
        let more = there.iter().filter(|b| *b != name);
        others.extend(more.map(|b| [remote.as_str(), b].join("/")));
    }
    let others = match others.is_empty() {
        true => String::new(),
        false => crate::strings::t(
            "cli.init.detached.others",
            &[("branches", &quoted(&others))],
        ),
    };
    let key = match of_remote {
        false => "cli.init.detached.local",
        // The remote's branch may have a local one of its name that stands elsewhere.
        true if gitx::branch_exists(dir, name) => "cli.init.detached.remote_moved",
        true => "cli.init.detached.remote",
    };
    let vars = [("main", name), ("remote", &remote), ("others", &others)];
    let why = crate::strings::t(key, &vars.map(|(k, v)| (k, v.as_str())));
    Ok((name.clone(), why))
}

/// Why the usual name is written, and whether there is a local branch of that name.
fn usual_name(dir: &Path, usual: &str, why: &str, branches: &[String]) -> String {
    let there = match gitx::branch_exists(dir, usual) {
        true => "cli.init.detached.exists",
        false => "cli.init.detached.missing",
    };
    let why = crate::strings::t(why, &[("branches", &quoted(branches))]);
    let there = crate::strings::t(there, &[("main", usual)]);
    [why, there].join(", ")
}

fn quoted(names: &[String]) -> String {
    let each: Vec<String> = names.iter().map(|b| ["`", b, "`"].concat()).collect();
    each.join(", ")
}

/// The branches under `prefix` that point at the checked-out commit, by name. A remote's `HEAD` is no branch.
fn branches_here(dir: &Path, prefix: &str) -> R<Vec<String>> {
    let refs = gitx::must(
        dir,
        &[
            "for-each-ref",
            "--points-at=HEAD",
            "--format=%(refname)",
            prefix,
        ],
    )?;
    let of_remote = prefix.starts_with("refs/remotes/");
    let names = refs.lines().filter_map(|l| l.trim().strip_prefix(prefix));
    Ok(names
        .filter(|n| !(of_remote && (*n == "HEAD" || n.ends_with("/HEAD"))))
        .map(|n| n.to_string())
        .collect())
}

/// Write the settings and the policy of a new project. A file that is there already stays as it is. It gives the names of
/// the written files, each with the hash of its text.
fn write_policy(dir: &Path) -> R<serde_json::Map<String, serde_json::Value>> {
    let mut wrote = serde_json::Map::new();
    let mut write = |file: &Path, text: &str| -> R<()> {
        fs::write(file, text)?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        wrote.insert(name.into(), json!(util::sha256_hex(text.as_bytes())));
        Ok(())
    };
    // The PATH and the git program that checks and git calls will use are captured from this shell.
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    let git = find_in_path("git", &path).unwrap_or_else(|| "/usr/bin/git".into());
    // A policy that is already there (a cloned project) is kept; the human accepts it below.
    if !crate::store::layout::policy_file(dir).exists() {
        write(
            &crate::store::layout::policy_file(dir),
            &default_policy_text(&path, &git),
        )?;
    }
    // With its title there, a lead that adds the section on the way of building changes no rule.
    let advice = crate::store::layout::advice_file(dir);
    if fs::symlink_metadata(&advice).is_err() {
        write(&advice, &crate::strings::t("cli.init.advice_file", &[]))?;
    }
    Ok(wrote)
}

/// Note this machine's programs before it gets a key for a project whose policy is there already, and anew where they
/// were noted before.
fn note_programs(p: &Project, from_elsewhere: bool) -> R<()> {
    if (from_elsewhere && p.read_key().is_none()) || crate::store::programs::is_noted(p) {
        crate::store::programs::note(p)?;
    }
    Ok(())
}

/// The end of `bf init` for a new project of the one flow: the state folder with the key, the first line of
/// the workspace's log and the guard table. No intent is made. `main` has the line about
/// the main branch, and `wrote` the policy files that this command wrote.
fn finish_empty(
    args: &Args,
    dir: &Path,
    from_elsewhere: bool,
    main: &MainBranch,
    wrote: serde_json::Map<String, serde_json::Value>,
) -> R<()> {
    let mut p = Project::discover_workspace(dir)?;
    note_programs(&p, from_elsewhere)?;
    p.ensure_state()?;
    p.reload_policy()?;
    crate::context::record::append_many_at(
        &p,
        events::Place::Workspace,
        vec![(
            "project.init".to_string(),
            json!({"project": p.config.project, (events::hooklog::NOTHING_TO_CARRY): true,
                (crate::store::accepted::INIT_WROTE): wrote}),
        )],
    )?;
    p.write_guard()?;
    // A workspace whose code repositories live inside it keeps them out of its own git repository.
    let _ = p.ensure_excludes()?;
    let mut answer = initialised(&p, true);
    if let Some(line) = &main.detached {
        answer["detached"] = json!({"main_branch": p.config.main_branch, "says": line});
    }
    if let Some(line) = &main.other {
        answer["other_branch"] = json!({"main_branch": p.config.main_branch, "says": line});
    }
    out(args, &answer, || {
        let done = crate::strings::t("cli.init.initialised", &[("project", &p.config.project)]);
        match main.detached.as_ref().or(main.other.as_ref()) {
            Some(line) => format!("{done}\n{line}"),
            None => done,
        }
    });
    Ok(())
}

fn initialised(p: &Project, new: bool) -> serde_json::Value {
    json!({"initialised": new, "root": p.root.to_string_lossy(), "project": p.config.project})
}

/// The answer for a project that was there already.
fn said(args: &Args, p: &Project, new_key: bool) {
    out(args, &initialised(p, false), || {
        let key = match new_key {
            true => "reader.init.new_key",
            false => "cli.init.refreshed",
        };
        crate::strings::t(key, &[])
    });
}

/// While the variable holds a key, no key file is written for a project that exists: the file would win over the
/// variable on this machine alone. A project with a key file, or whose id is there and that asks for no new key,
/// writes none anyway.
fn refuse_second_key(dir: &Path, new_key: bool) -> R<()> {
    let text = fs::read_to_string(crate::store::layout::config_file(dir))?;
    let id = crate::reader::project_id(&text);
    let state = id.as_ref().and_then(|_| Project::state_dir_of_root(dir));
    if state.is_some_and(|s| crate::key::file_is_there(&s)) || (id.is_some() && !new_key) {
        return Ok(());
    }
    Err(crate::refusal::from_key("key.init.variable", &[]))
}

/// Note, for every repository that has none yet, the branch to watch and where it stands now.
fn record_repo_heads(p: &Project, h: &mut events::Head) -> bool {
    let mut changed = false;
    for r in &p.repos {
        let e = h.repos.entry(r.name.clone()).or_default();
        if e.branch.is_none() {
            e.branch = Some(r.configured.clone());
            changed = true;
        }
        let main = e.branch.clone().unwrap_or_default();
        if e.commit.is_none() && gitx::branch_exists(&r.path, &main) {
            e.commit = gitx::must(&r.path, &["rev-parse", &main]).ok();
            changed = true;
        }
    }
    changed
}

/// The first executable `name` in a PATH string, as an absolute path.
fn find_in_path(name: &str, path: &str) -> Option<String> {
    path.split(':')
        .map(|d| Path::new(d).join(name))
        .find(|c| c.is_file())
        .map(|c| c.to_string_lossy().to_string())
}

/// Upgrade path for `bf init` on an existing project: write the head if the state folder has none yet
/// and the log verifies under the current key.
fn ensure_head(p: &Project) -> R<()> {
    if crate::events::read_head(p).is_some() {
        return Ok(());
    }
    let log = crate::statecache::loaded::log_whole(p)?;
    if log.chain_ok {
        crate::events::write_head(
            p,
            &crate::events::Head {
                count: log.events.len() as u64,
                last_hash: log.last_hash,
                ..Default::default()
            },
        )?;
    }
    Ok(())
}
