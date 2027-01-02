//! `bf init [--workspace]`.

use super::{out, start_dir, Args};
use crate::base::crash;
use crate::refusal::R;
use crate::store::{default_policy_text, Project};
use crate::{events, gitx, util};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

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
    let existed = crate::store::layout::config_file(&dir).is_file();
    if !existed {
        refuse_lost_config(&dir)?;
    }
    // A workspace whose `bf init` was stopped stays one.
    let workspace =
        args.has("workspace") || (!existed && crate::store::layout::workspace_file(&dir).is_file());
    // A workspace is a folder of its own that holds the factory and points at code repositories; it is
    // normally a private git repository, and gets one here if it is not one yet.
    if workspace && !has_whole_git(&dir) {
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
    // Where the commands look for another project and there is none, this one would never be found.
    if empty && !crate::store::layout::would_be_root(&dir, workspace) {
        takes_a_line(&project_around(&dir)?)?;
    }
    for d in folders {
        fs::create_dir_all(d)?;
    }
    // A file with the workspace's name makes a workspace of the folder, whichever `bf init` wrote it.
    let repos = crate::store::layout::workspace_file(&dir);
    if workspace && !existed && !repos.exists() {
        let text = crate::strings::t("cli.init.workspace_file", &[]);
        write_whole("workspace", &dir, &repos, &text)?;
    }
    if existed {
        // A project from before the state folder gets its id.
        let cfg_path = crate::store::layout::config_file(&dir);
        let cfg = fs::read_to_string(&cfg_path)?;
        if !cfg
            .lines()
            .any(|l| l.trim_start().starts_with("project_id"))
        {
            let project_id = util::random_hex(8)?;
            let cfg = format!("{cfg}project_id = \"{project_id}\"\n");
            util::atomic_write_of("config", &cfg_path, cfg.as_bytes())?;
        }
    }
    if !ignored.lines().any(|l| [".bf/", ".bf"].contains(&l.trim())) {
        crate::store::add_lines(&gi, &[".bf/".to_string()])?;
    }
    if empty {
        return begin(args, &dir, &main, workspace);
    }
    // A policy that is there before this machine has a key names the programs of another one.
    let from_elsewhere = crate::store::layout::policy_file(&dir).exists();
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
    ensure_head(&p, events::Place::Intent)?;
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

/// Whether git's own folder is there and whole. One that a stopped `git init` left is made whole by the next.
fn has_whole_git(dir: &Path) -> bool {
    let git = dir.join(".git");
    match git.is_dir() {
        true => git.join("HEAD").exists() && git.join("config").exists(),
        false => git.exists(),
    }
}

/// A folder with the log of a project and no config file is a project that lost the file, and no new one. Only the log
/// that a stopped `bf init` began here, with the key that it made, is gone on with. Nothing is made before this.
fn refuse_lost_config(dir: &Path) -> R<()> {
    let (of_intents, of_workspace) = crate::store::machine::logs_that_hold_lines(dir);
    let began_here = || {
        let (id, _) = begun_before(dir);
        let state = id.and_then(|id| Some(crate::store::layout::state_base()?.0.join(id)));
        state.is_some_and(|state| crate::key::file_began_the_log(&state, dir))
    };
    if of_intents || (of_workspace && !began_here()) {
        return Err(crate::refusal::from_key("cli.init.lost_config", &[]));
    }
    Ok(())
}

/// The project that the commands find in a folder whose own files they pass over.
fn project_around(dir: &Path) -> R<Project> {
    use crate::store::layout;
    if layout::find_roots(dir).is_none() {
        if let Some(tree) = layout::linked_worktree(dir) {
            let main = tree.main.to_string_lossy();
            return Err(crate::refusal::from_key(
                "cli.init.main_has_none",
                &[("main", &main)],
            ));
        }
    }
    Project::discover_workspace(dir)
}

/// Whether the project around a new one can take the line about it. Asked before anything is made: with no key here, a new
/// one would be made for a project that another machine holds the key of.
fn takes_a_line(around: &Project) -> R<()> {
    if crate::reader::is_reader(around) {
        // A state folder that could not be made again, and a key that is there and cannot be used, have their own reasons.
        let found = crate::key::find(&around.state_dir(), &around.root);
        if !matches!(found, crate::key::Found::Missing) {
            return Err(crate::reader::sealed_no(around, "init"));
        }
        let root = around.root.to_string_lossy();
        return Err(crate::refusal::from_key(
            "cli.init.around_is_read",
            &[("root", &root)],
        ));
    }
    events::require_writable(around, events::Place::Workspace)
}

/// Write a file of a new project whole or not at all. What a stopped write leaves has one name in the engine's own
/// folder, and the next write goes over it. `what` is its name for a test of a crash.
fn write_whole(what: &str, dir: &Path, file: &Path, text: &str) -> R<()> {
    let part = crate::store::layout::workspace_bf_file(dir, "init.new");
    crash::write(&mut fs::File::create(&part)?, text.as_bytes(), what)?;
    put(what, &part, file)
}

/// Give a file that was written whole its name. A link that leads to no file yet stays, and the file it names is made.
fn put(what: &str, part: &Path, file: &Path) -> R<()> {
    crash::at(what, "ready");
    const LINKS: usize = 40;
    let mut to = file.to_path_buf();
    for _ in 0..LINKS {
        let Ok(next) = fs::read_link(&to) else {
            break;
        };
        to = to.parent().unwrap_or(Path::new("")).join(next);
    }
    match fs::rename(part, &to) {
        // `.bf` or `factory` leads to another disk: the file is written whole beside its place there.
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            util::atomic_write(&to, &fs::read(part)?)?;
            fs::remove_file(part)?;
        }
        done => done?,
    }
    crash::at(what, "moved");
    Ok(())
}

/// The settings and the policy of a new project that are not there yet, each with its text. A file that is there stays.
fn missing_policy(dir: &Path) -> Vec<(PathBuf, String)> {
    // The PATH and the git program that checks and git calls will use are captured from this shell.
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    let git = find_in_path("git", &path).unwrap_or_else(|| "/usr/bin/git".into());
    let mut out = Vec::new();
    // A policy that is already there (a cloned project) is kept; the human accepts it below.
    let policy = crate::store::layout::policy_file(dir);
    if !policy.exists() {
        out.push((policy, default_policy_text(&path, &git)));
    }
    // With its title there, a lead that adds the section on the way of building changes no rule.
    let advice = crate::store::layout::advice_file(dir);
    if fs::symlink_metadata(&advice).is_err() {
        out.push((advice, crate::strings::t("cli.init.advice_file", &[])));
    }
    out
}

/// A file's name and the hash of its text, as the line `project.init` names what the command wrote.
fn named(file: &Path, text: &[u8]) -> (String, String) {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    (name.into(), util::sha256_hex(text))
}

/// Note this machine's programs before it gets a key for a project whose policy is there already, and anew where they
/// were noted before.
fn note_programs(p: &Project, from_elsewhere: bool) -> R<()> {
    if (from_elsewhere && p.read_key().is_none()) || crate::store::programs::is_noted(p) {
        crate::store::programs::note(p)?;
    }
    Ok(())
}

/// The id and the name that a stopped `bf init` gave the project.
fn begun_before(dir: &Path) -> (Option<String>, Option<String>) {
    let text = fs::read_to_string(crate::store::layout::config_begun(dir)).unwrap_or_default();
    let table: toml::Table = toml::from_str(&text).unwrap_or_default();
    let of = |k: &str| table.get(k).and_then(|v| v.as_str()).map(str::to_string);
    // The id names a folder of this machine, so only one that this command makes counts.
    let is_id = |id: &String| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
    (of("project_id").filter(is_id), of("project"))
}

/// Write the config of a new project under the name that makes no project yet, and give its text. What a `bf init` that
/// was stopped wrote there gives the id, and the name when none is asked for.
fn write_begun(args: &Args, dir: &Path, main: &MainBranch) -> R<String> {
    let file = crate::store::layout::config_begun(dir);
    let (id, name) = begun_before(dir);
    let id = id.map_or_else(|| util::random_hex(8), Ok)?;
    let name = args.flag("name").map(str::to_string).or(name);
    let name = name.unwrap_or_else(|| {
        dir.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "project".into())
    });
    let text = crate::strings::t(
        "cli.init.config_file",
        &[
            ("project", &toml::Value::String(name).to_string()),
            ("project_id", &id),
            ("main", &toml::Value::String(main.name.clone()).to_string()),
        ],
    );
    if fs::read_to_string(&file).unwrap_or_default() != text {
        write_whole("config", dir, &file, &text)?;
    }
    Ok(text)
}

/// The end of `bf init` for a new project of the one flow: the state folder with the key, the first line of
/// the workspace's log, the policy and the guard table. No intent is made. `main` has the line about the main branch.
///
/// The config file says that the folder is a project, so it gets its name last. A command that is stopped before that
/// leaves no project, and the next `bf init` goes over what it left. In a linked worktree, a submodule or a repository inside
/// a workspace only the key of the project comes before it. The line in the log comes before the files whose
/// hashes it gives: by it the next one knows a policy of its own from one that came from elsewhere.
fn begin(args: &Args, dir: &Path, main: &MainBranch, workspace: bool) -> R<()> {
    use crate::store::layout;
    let config = write_begun(args, dir, main)?;
    let make_a_project = || {
        put(
            "project",
            &layout::config_begun(dir),
            &layout::config_file(dir),
        )
    };
    // In a linked worktree, or inside a workspace, the project that the commands find is another one.
    let is_found = layout::would_be_root(dir, workspace);
    let mut p = match is_found {
        true => Project::begun(dir, &config)?,
        false => {
            // The config names a project of its own, which has its key before the file is there.
            Project::begun(dir, &config)?.ensure_state()?;
            make_a_project()?;
            Project::discover_workspace(dir)?
        }
    };
    let missing = missing_policy(dir);
    // Without a key here the policy is none of a stopped `bf init`, which makes the key first.
    note_programs(&p, layout::policy_file(dir).exists())?;
    p.ensure_state()?;
    p.reload_policy()?;
    let mut said = Vec::new();
    if is_found {
        // Lines that do not verify say nothing, and the line below is then refused.
        let log = ensure_head(&p, events::Place::Workspace)?;
        if log.chain_ok {
            said = log.events;
        }
    }
    let wrote: Vec<_> = missing
        .iter()
        .map(|(file, text)| named(file, text.as_bytes()))
        .collect();
    // A stopped command may have written its line already.
    let is_named = |(name, sha): &(String, String)| {
        said.iter()
            .any(|e| e[crate::store::accepted::INIT_WROTE][name] == sha.as_str())
    };
    let is_said = said
        .iter()
        .any(|e| e["project"] == p.config.project.as_str());
    if !(is_said && wrote.iter().all(is_named)) {
        let wrote: serde_json::Map<_, _> = wrote.into_iter().map(|(k, v)| (k, json!(v))).collect();
        crate::context::record::append_many_at(
            &p,
            events::Place::Workspace,
            vec![(
                "project.init".to_string(),
                json!({"project": p.config.project, (events::hooklog::NOTHING_TO_CARRY): true,
                    (crate::store::accepted::INIT_WROTE): wrote}),
            )],
        )?;
    }
    for (file, text) in &missing {
        write_whole("policy", dir, file, text)?;
    }
    p.reload_policy()?;
    p.write_guard()?;
    // A workspace whose code repositories live inside it keeps them out of its own git repository.
    let _ = p.ensure_excludes()?;
    if layout::config_begun(dir).exists() {
        make_a_project()?;
    }
    said_new(args, &p, main);
    Ok(())
}

/// The answer for a new project.
fn said_new(args: &Args, p: &Project, main: &MainBranch) {
    let mut answer = initialised(p, true);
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

/// Write the head of a log if the state folder has none yet and the log verifies under the current key: for a project
/// from before the heads, and for the line of a `bf init` that was stopped. It gives the log.
fn ensure_head(p: &Project, place: events::Place) -> R<events::Log> {
    let log = crate::statecache::loaded::log_whole(p, place)?;
    let is_begun = place == events::Place::Intent || log.file_len > 0;
    if is_begun && log.chain_ok && events::read_head_at(p, place).is_none() {
        events::write_head_at(
            p,
            place,
            &events::Head {
                count: log.events.len() as u64,
                last_hash: log.last_hash.clone(),
                ..Default::default()
            },
        )?;
    }
    Ok(log)
}
