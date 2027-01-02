//! The workspace layout (component: store layout): the one place that knows where
//! the files of the workspace, of a space and of an intent lie, and how a branch and a working
//! copy are named. Every other part asks for a path here and never joins one itself; a test reads
//! the engine's code for joins of the factory folder and of `.bf` outside this component.

use super::git_folder::{has_git_elsewhere, lost_main, main_of_gitdir};
use crate::refusal::{from_key, R};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The space every workspace holds.
pub const DEFAULT_SPACE: &str = "default";
/// The name of the flat first intent of an old project (a constant, so every read gives the same
/// name).
pub const FIRST_INTENT: &str = "first";
/// Names a space may not take: the workspace log and the kept texts live at these places.
pub const RESERVED_SPACES: [&str; 2] = ["log", "seen"];
/// Names an intent of the default space may not take, whether or not the workspace is an old
/// project.
pub const RESERVED_DEFAULT_INTENTS: [&str; 1] = [FIRST_INTENT];
/// The longest name of a space or an intent.
pub const NAME_MAX: usize = 40;

const FACTORY: &str = "factory";
const DOT_BF: &str = ".bf";

// ---- names ----

/// Whether a name can be taken for an ID: one or two letters, a dash, a digit.
fn looks_like_id(name: &str) -> bool {
    let b = name.as_bytes();
    for letters in 1..=2usize {
        if b.len() > letters + 1
            && b[..letters].iter().all(|c| c.is_ascii_alphabetic())
            && b[letters] == b'-'
            && b[letters + 1].is_ascii_digit()
        {
            return true;
        }
    }
    false
}

/// The name rule: starts with a lowercase letter, holds lowercase letters, digits and
/// dashes, is at most 40 characters long, and never starts with one or two letters, a dash and a
/// digit.
pub fn name_rule_ok(name: &str) -> bool {
    let Some(first) = name.chars().next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !looks_like_id(name)
}

fn bad_name(name: &str, why_key: &str) -> crate::refusal::Fail {
    from_key(why_key, &[("name", &crate::strings::clean(name))])
}

/// A space name from a flag or from the part of a link before the colon.
pub fn check_space(name: &str) -> R<()> {
    if !name_rule_ok(name) {
        return Err(bad_name(name, "layout.name.space.rule"));
    }
    if RESERVED_SPACES.contains(&name) {
        return Err(bad_name(name, "layout.name.space.reserved"));
    }
    Ok(())
}

/// An intent name from a flag or from a link, given with its space.
pub fn check_intent(space: &str, name: &str) -> R<()> {
    if !name_rule_ok(name) {
        return Err(bad_name(name, "layout.name.intent.rule"));
    }
    if space == DEFAULT_SPACE && RESERVED_DEFAULT_INTENTS.contains(&name) {
        return Err(bad_name(name, "layout.name.intent.reserved"));
    }
    Ok(())
}

// ---- roots and paths ----

/// Where a command acts: the workspace root, and the space and the intent in hand.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The workspace folder (the main checkout).
    pub root: PathBuf,
    pub space: String,
    /// The intent in hand, `None` until a command sets it (a workspace with no flat intent has none
    /// before that, and no path of an intent is built from nothing).
    pub intent: Option<String>,
    /// Whether the workspace holds the flat first intent of an old project.
    pub flat_exists: bool,
}

/// Whether a workspace holds the flat first intent of an old project: records or a log directly
/// under `factory/`, or no `factory/spaces/` folder at all (a project made by today's engine that
/// has not yet written either).
pub fn detect_flat(root: &Path) -> bool {
    let f = root.join(FACTORY);
    if f.join("log/events.jsonl").is_file() || f.join("log").is_dir() {
        return true;
    }
    if has_entries(&f.join("records")) {
        return true;
    }
    !f.join("spaces").is_dir()
}

fn has_entries(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

/// The path of `config.toml`, `workspace.toml` and `policy.toml` of a workspace folder.
pub fn config_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("config.toml")
}
/// The config file of a project whose `bf init` has not ended. The last step of the command gives it its name, and
/// until then the folder is no project. It holds the project's id, by which the next `bf init` finds the key and the log
/// line that a stopped one made. The folder is the engine's own, so no file of somebody else has this name.
pub fn config_begun(root: &Path) -> PathBuf {
    root.join(DOT_BF).join("config.toml.new")
}
pub fn workspace_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("workspace.toml")
}
/// The workspace folder above `start` that Project discovery takes first: the nearest folder with
/// both the workspace file and the config file, so that a code repository with a factory folder of
/// its own does not hide the workspace above it. The copy in a linked worktree whose main checkout nobody knows is passed
/// over: it would write a log of its own beside the one state folder.
pub fn workspace_above(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|d| {
            crate::missing::is_file(workspace_file(d))
                && crate::missing::is_file(config_file(d))
                && lost_main(d).is_none()
        })
        .map(|d| d.to_path_buf())
}
// ---- git worktrees of a workspace ----

/// A path that lies in a linked git worktree: the top of that worktree and the top of the main
/// checkout of its repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub top: PathBuf,
    pub main: PathBuf,
}

/// The linked worktree `path` lies in: the nearest folder above it that holds `.git` decides. A `.git`
/// folder is a main checkout (no worktree); a `.git` file names the worktree's git folder.
pub fn linked_worktree(path: &Path) -> Option<Linked> {
    for d in path.ancestors() {
        let dot = d.join(".git");
        if crate::missing::is_dir(&dot) {
            return None;
        }
        if crate::missing::is_file(&dot) {
            let main = main_of_gitdir(&super::read_gitdir_file(&dot)?)?;
            return Some(Linked {
                top: d.to_path_buf(),
                main,
            });
        }
    }
    None
}

/// Where a start folder lies with respect to the one factory record of its workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checkout {
    /// No worktree's copy of a workspace lies above it: it is read as it is.
    Here,
    /// It lies in the copy `copy` of a workspace that a linked git worktree holds; the workspace is
    /// `root` in the main checkout, and `start` is the same folder there.
    Main {
        start: PathBuf,
        copy: PathBuf,
        root: PathBuf,
    },
}

/// The folder that is, for `start`, the same place as the project folder `root`: the one in the linked worktree
/// that `start` lies in, and else `root` itself. The engine keeps its record in the main checkout, but a session
/// in a worktree runs the `.claude` folder of the worktree.
pub fn own_checkout(start: &Path, root: &Path) -> PathBuf {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let copy = linked_worktree(&real(start)).and_then(|l| {
        let root = real(root);
        // A project that lies in the worktree itself is one of its own.
        if root.starts_with(&l.top) {
            return None;
        }
        // `components` leaves out the separator that a join with an empty path adds.
        let copy = l.top.join(root.strip_prefix(&l.main).ok()?);
        Some(copy.components().collect::<PathBuf>())
    });
    copy.filter(|c| c.is_dir())
        .unwrap_or_else(|| root.to_path_buf())
}

/// The project id a workspace folder's config file names, `None` when it names none.
fn project_id_of(root: &Path) -> Option<String> {
    let text = fs::read_to_string(config_file(root)).ok()?;
    let t: toml::Table = toml::from_str(&text).ok()?;
    t.get("project_id")?.as_str().map(str::to_string)
}

/// Whether a workspace folder a linked worktree holds is a copy of the main checkout's workspace
/// `root`: the main checkout holds a workspace at the same place, and the copy names no project id of
/// its own (the same one, none on an older branch, or a file that does not read), so the two share one
/// state folder and one factory record.
fn is_copy_of(copy: &Path, root: &Path) -> bool {
    if !(workspace_file(root).is_file() && config_file(root).is_file()) {
        return false;
    }
    match project_id_of(copy) {
        None => true,
        id => id == project_id_of(root),
    }
}

/// The checkout a start folder belongs to. A workspace that a linked git worktree holds is a copy of
/// the workspace in the main checkout: one workspace has one factory record, so the engine acts in the
/// main checkout (its `factory/`, its state folder, its code repositories, its human turns) and never
/// reads the copy's `factory/`. When the main checkout holds no workspace at the same place, or the
/// copy names another project id, the worktree's workspace is a workspace of its own and is read as it
/// is.
pub fn checkout_of(start: &Path) -> Checkout {
    let Some(copy) = workspace_above(start) else {
        return Checkout::Here;
    };
    let Some(l) = linked_worktree(&copy) else {
        return Checkout::Here;
    };
    let (Ok(rel), Ok(below)) = (copy.strip_prefix(&l.top), start.strip_prefix(&l.top)) else {
        return Checkout::Here;
    };
    // A join with an empty path would add a separator: the main checkout's top is itself.
    let at = |rel: &Path| {
        if rel.as_os_str().is_empty() {
            l.main.clone()
        } else {
            l.main.join(rel)
        }
    };
    let root = at(rel);
    if is_copy_of(&copy, &root) {
        Checkout::Main {
            start: at(below),
            copy,
            root,
        }
    } else {
        Checkout::Here
    }
}

/// A path as the engine reads it: a path inside a worktree's copy of a workspace is the same place in
/// the main checkout; every other path is itself.
pub fn as_in_main(path: &Path) -> PathBuf {
    match checkout_of(path) {
        Checkout::Main { start, .. } => start,
        _ => path.to_path_buf(),
    }
}

/// The copies of the workspace `root` (a main checkout) that the linked worktrees of its repository
/// hold, read from git's own list of worktrees: each worktree's top with the place of the workspace in
/// the main checkout below it. Copies that do not exist, and workspaces of their own (`checkout_of`),
/// are left out; a root that is not in a main checkout has none.
pub fn worktree_copies(root: &Path) -> Vec<PathBuf> {
    let Some(top) = root.ancestors().find(|d| d.join(".git").exists()) else {
        return Vec::new();
    };
    let git = match super::git_dir_of(top) {
        Some(git) if top.join(".git").is_dir() || has_git_elsewhere(top) => git,
        _ => return Vec::new(),
    };
    let Ok(rel) = root.strip_prefix(top) else {
        return Vec::new();
    };
    let list = git.join("worktrees");
    let mut out = Vec::new();
    for name in list_names(&list).unwrap_or_default() {
        let at = list.join(&name);
        let Ok(text) = fs::read_to_string(at.join("gitdir")) else {
            continue;
        };
        let dot = PathBuf::from(text.trim());
        let dot = if dot.is_absolute() { dot } else { at.join(dot) };
        let Some(wt) = dot.parent().and_then(|w| fs::canonicalize(w).ok()) else {
            continue;
        };
        let copy = if rel.as_os_str().is_empty() {
            wt
        } else {
            wt.join(rel)
        };
        if copy.is_dir() && copy != root && is_copy_of(&copy, root) {
            out.push(copy);
        }
    }
    out
}

/// The installed instructions of the harness in a workspace folder: the places under `.claude/` that
/// the installer writes. A worktree's copy is compared with the main checkout's by these.
pub const INSTALLED: [&str; 7] = [
    "settings.json",
    "skills/factory",
    "agents",
    "rules/factory.md",
    "commands",
    "hooks",
    "ux",
];

/// The files of the installed instructions of a workspace folder, each as a path below `.claude/`
/// with forward slashes and the hash of its content, sorted. A place that is missing adds nothing.
pub fn installed_files(root: &Path) -> Vec<(String, String)> {
    let base = root.join(".claude");
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = INSTALLED.iter().map(|p| base.join(p)).collect();
    while let Some(p) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            for n in list_names(&p).unwrap_or_default() {
                stack.push(p.join(n));
            }
        } else if meta.is_file() {
            let rel = p
                .strip_prefix(&base)
                .map(|r| {
                    r.components()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            let hash = fs::read(&p)
                .map(|b| crate::util::sha256_hex(&b))
                .unwrap_or_default();
            out.push((rel, hash));
        }
    }
    out.sort();
    out
}

/// The installed instructions that differ between a worktree's copy and the main checkout: each file
/// below `.claude/` that one holds and the other does not, or holds with other content. Sorted.
pub fn installed_differences(copy: &Path, root: &Path) -> Vec<String> {
    let a: std::collections::BTreeMap<String, String> = installed_files(copy).into_iter().collect();
    let b: std::collections::BTreeMap<String, String> = installed_files(root).into_iter().collect();
    let mut out: Vec<String> = a
        .keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The one root search of Project discovery, with no read of records and no open: the project root
/// and the top of its repository. A start folder in a worktree's copy of a workspace is read from the
/// same place in the main checkout (`checkout_of`). A workspace above wins; else the ancestors are
/// walked, a folder whose git entry is a file (a worktree) is followed to the main repository's root
/// when that root has the config file, else skipped, and the nearest folder with the config file is
/// taken. A main checkout whose git folder lies elsewhere has such a file too, and is read as any other.
pub fn find_roots(start: &Path) -> Option<(PathBuf, PathBuf)> {
    let start = as_in_main(start);
    let start = start.as_path();
    if let Some(dir) = workspace_above(start) {
        let t = start
            .ancestors()
            .find(|d| crate::missing::exists(d.join(".git")))
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| dir.clone());
        return Some((dir, t));
    }
    let mut top: Option<PathBuf> = None;
    for dir in start.ancestors() {
        let dot = dir.join(".git");
        if top.is_none() && crate::missing::exists(&dot) {
            top = Some(dir.to_path_buf());
        }
        if crate::missing::is_file(&dot) && !has_git_elsewhere(dir) {
            if let Some(gd) = super::read_gitdir_file(&dot) {
                // `core.worktree` names a submodule too, and work in one belongs to the project around it.
                let named = main_of_gitdir(&gd).filter(|main| has_git_elsewhere(main));
                let main = named.or_else(|| super::main_root_from_gitdir(&gd));
                if let Some(main) = main.filter(|main| config_file(main).is_file()) {
                    return Some((main, top.unwrap_or_else(|| dir.to_path_buf())));
                }
            }
            continue;
        }
        if crate::missing::is_file(config_file(dir)) && lost_main(dir).is_none() {
            let t = top.unwrap_or_else(|| dir.to_path_buf());
            return Some((dir.to_path_buf(), t));
        }
    }
    None
}

/// Whether the search above takes `dir`, the top of a repository, for the project once it has a config file, and not a
/// workspace around it or the main checkout of its worktree.
pub fn would_be_root(dir: &Path, workspace: bool) -> bool {
    let is_linked = crate::missing::is_file(dir.join(".git")) && !has_git_elsewhere(dir);
    workspace || (!is_linked && workspace_above(dir).is_none())
}

/// The linked worktree `start` lies in and the common folder of its repository, when nothing says where the main checkout is.
pub fn tree_without_main(start: &Path) -> Option<(PathBuf, PathBuf)> {
    let common = lost_main(start)?;
    let top = start.ancestors().find(|d| d.join(".git").exists())?;
    Some((top.to_path_buf(), common))
}

/// The same for a worktree that holds a copy of a project.
pub fn copy_without_main(start: &Path) -> Option<(PathBuf, PathBuf)> {
    let (top, common) = tree_without_main(start)?;
    let mut inside = start.ancestors().take_while(|d| d.starts_with(&top));
    inside
        .any(|d| config_file(d).is_file())
        .then_some((top, common))
}

/// The project folder above `start` by the one rule of discovery.
pub fn project_root(start: &Path) -> Option<PathBuf> {
    find_roots(start).map(|(r, _)| r)
}
/// The advisor's text of the one flow, which the engine prints and does not enforce.
pub fn advice_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("policy.md")
}
/// The lead's list of what costs time in a build. The engine reads its open lines and nothing else.
pub fn slowness_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("slowness.md")
}
pub fn policy_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("policy.toml")
}
/// The guard table of a workspace folder.
pub fn guard_file(root: &Path) -> PathBuf {
    root.join(DOT_BF).join("guard.json")
}
/// The workspace log: the log of the workspace's own events.
pub fn workspace_log(root: &Path) -> PathBuf {
    root.join(FACTORY).join("spaces/log/events.jsonl")
}
/// The path of the flat first intent's log, for a folder that may not be a workspace yet.
pub fn flat_log_file(root: &Path) -> PathBuf {
    root.join(FACTORY).join("log/events.jsonl")
}
/// The places below a workspace folder that only the engine writes, as paths from it: its private folder,
/// the flat run's log, receipts and evidence, the workspace's log, and the same three folders of each run
/// that lies on the disk.
pub fn engine_places(root: &Path) -> Vec<String> {
    let three = |at: &str| ["log/", "receipts/", "evidence/"].map(|f| format!("{at}{f}"));
    let mut out = vec![format!("{DOT_BF}/"), format!("{FACTORY}/spaces/log/")];
    out.extend(three(&format!("{FACTORY}/")));
    for (space, intent) in intents_of(root) {
        if (space.as_str(), intent.as_str()) != (DEFAULT_SPACE, FIRST_INTENT) {
            out.extend(three(&format!(
                "{FACTORY}/spaces/{space}/intents/{intent}/"
            )));
        }
    }
    out.sort();
    out
}
/// The workspace's folder of private files.
pub fn workspace_bf(root: &Path) -> PathBuf {
    root.join(DOT_BF)
}
/// The workspace's folder in git.
pub fn workspace_git(root: &Path) -> PathBuf {
    root.join(FACTORY)
}
/// The one folder of every working copy, which the guard and the sandbox know.
pub fn work_root(root: &Path) -> PathBuf {
    root.join(DOT_BF).join("work")
}
/// The one folder that the pages of every gate are built into, as `bf gate open` prints it.
pub fn built_pages(root: &Path) -> PathBuf {
    root.join(DOT_BF).join("pages")
}
/// A file of the workspace's private folder, such as a lock: `<root>/.bf/<name>`.
pub fn workspace_bf_file(root: &Path, name: &str) -> PathBuf {
    root.join(DOT_BF).join(name)
}
/// The lock file of a code repository: `.bf/locks/repo-<repo>.lock`, the name made of letters,
/// digits, dashes and underscores.
pub fn repo_lock(root: &Path, repo: &str) -> PathBuf {
    let stem: String = repo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    root.join(DOT_BF)
        .join("locks")
        .join(format!("repo-{stem}.lock"))
}
/// How a path under `.bf/work` splits: the folder of the working copy it lies in, and the
/// intent and the id of that copy. This is the one place that reads the rule, for the opening of a
/// project and for the fence of a working copy alike.
pub struct WorkSplit {
    /// The folder of the copy, or of the first part when the path names no copy.
    pub folder: PathBuf,
    /// The intent that owns the copy: `None` for a copy of the flat first intent.
    pub owner: Option<(String, String)>,
    /// The id of the copy; `None` when the path is a space's or an intent's own folder.
    pub id: Option<String>,
}

/// Split `path` by the rule: the flat first intent's copies lie in `.bf/work/<id>`, every other
/// intent's in `.bf/work/<space>/<intent>/<id>`. A first part that is a name of a space and a second
/// that is a name of an intent hold no copy themselves (a copy's id never follows the name rule).
/// `None` when the path is not under `.bf/work` or is that folder itself.
pub fn split_work_path(root: &Path, path: &Path) -> Option<WorkSplit> {
    let work = work_root(root);
    let rel = path.strip_prefix(&work).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let first = parts.first()?;
    if parts.len() >= 3 && name_rule_ok(first) && name_rule_ok(&parts[1]) {
        return Some(WorkSplit {
            folder: work.join(first).join(&parts[1]).join(&parts[2]),
            owner: Some((first.clone(), parts[1].clone())),
            id: Some(parts[2].clone()),
        });
    }
    Some(WorkSplit {
        folder: work.join(first),
        owner: None,
        id: (!name_rule_ok(first)).then(|| first.clone()),
    })
}

/// The same place as `path`, a path below the workspace `root` of the main checkout, in a worktree's
/// copy `copy` of that workspace.
pub fn same_place_in(root: &Path, copy: &Path, path: &Path) -> Option<PathBuf> {
    let rel = path.strip_prefix(root).ok()?;
    Some(if rel.as_os_str().is_empty() {
        copy.to_path_buf()
    } else {
        copy.join(rel)
    })
}

/// The real folder of the working copy `start` lies in: below the main checkout's `.bf/work`, or below
/// the `.bf/work` of a worktree's copy of the workspace `root`, where a worktree session's copies lie.
pub fn work_folder_of(root: &Path, start: &Path) -> Option<PathBuf> {
    if let Some(s) = split_work_path(root, start) {
        return Some(s.folder);
    }
    let Checkout::Main {
        start: mapped,
        copy,
        root: main,
    } = checkout_of(start)
    else {
        return None;
    };
    if fs::canonicalize(&main).ok()? != fs::canonicalize(root).ok()? {
        return None;
    }
    let s = split_work_path(root, &mapped)?;
    same_place_in(root, &copy, &s.folder)
}
/// The note of where each repository's main branch stands: one file for the workspace in the state
/// folder, so every intent reads and writes the same note.
pub fn main_note(state_dir: &Path) -> PathBuf {
    state_dir.join("main-note.json")
}
/// The files of the workspace in the state folder.
pub fn workspace_head(state_dir: &Path) -> PathBuf {
    state_dir.join("workspace.head.json")
}

/// The intents of a workspace as the layout places them: a `factory/records/` folder or a
/// `factory/log/events.jsonl` file is the intent `default/first`, and each folder under `factory/spaces/<space>/intents/` is one; nothing else
/// under `factory/spaces/` counts. Sorted. A folder never seen reads as empty.
pub fn intents_of(root: &Path) -> Vec<(String, String)> {
    let factory = root.join(FACTORY);
    let mut out = Vec::new();
    // Its log is enough: git takes the folder of the records away with the last file in it.
    if factory.join("records").is_dir() || factory.join("log/events.jsonl").is_file() {
        out.push((DEFAULT_SPACE.to_string(), FIRST_INTENT.to_string()));
    }
    let spaces_dir = factory.join("spaces");
    for space in list_names(&spaces_dir).unwrap_or_default() {
        if !spaces_dir.join(&space).is_dir() {
            continue;
        }
        let ints_dir = spaces_dir.join(&space).join("intents");
        for i in list_names(&ints_dir).unwrap_or_default() {
            if name_rule_ok(&i) && ints_dir.join(&i).is_dir() {
                out.push((space.clone(), i));
            }
        }
    }
    out
}

/// The folders of a new project of the one flow, which holds no intent yet.
pub fn empty_folders(root: &Path) -> Vec<PathBuf> {
    vec![root.join(FACTORY).join("spaces"), root.join(DOT_BF)]
}

/// The folders a project of the old flow starts with.
pub fn init_folders(root: &Path) -> Vec<PathBuf> {
    ["records", "receipts", "evidence", "log"]
        .iter()
        .map(|d| root.join(FACTORY).join(d))
        .chain(
            ["work", "briefs", "drafts"]
                .iter()
                .map(|d| root.join(DOT_BF).join(d)),
        )
        .collect()
}

impl Layout {
    pub fn new(root: PathBuf) -> Layout {
        let flat_exists = detect_flat(&root);
        Layout {
            space: DEFAULT_SPACE.into(),
            intent: flat_exists.then(|| FIRST_INTENT.to_string()),
            root,
            flat_exists,
        }
    }

    /// The intent in hand after a check of both names, set once when a command starts.
    pub fn with_intent(&self, space: &str, intent: &str) -> R<Layout> {
        check_space(space)?;
        // The flat first intent is the one reserved name that is allowed here, and only where it lies.
        if !(self.flat_exists && space == DEFAULT_SPACE && intent == FIRST_INTENT) {
            check_intent(space, intent)?;
        }
        Ok(Layout {
            root: self.root.clone(),
            space: space.into(),
            intent: Some(intent.into()),
            flat_exists: self.flat_exists,
        })
    }

    /// Whether the intent in hand is the flat first intent of an old project.
    pub fn is_flat(&self) -> bool {
        self.flat_exists
            && self.space == DEFAULT_SPACE
            && self.intent.as_deref() == Some(FIRST_INTENT)
    }

    /// Whether an intent is in hand; with none, no path of an intent exists.
    pub fn has_intent(&self) -> bool {
        self.intent.is_some()
    }

    /// The name of the intent in hand. A command sets it before any path of an intent is asked for
    /// (`Project::discover` refuses a workspace with no flat intent and none chosen).
    fn intent_name(&self) -> &str {
        self.intent
            .as_deref()
            .expect("an intent is in hand before a path of an intent is built")
    }

    /// A path inside the workspace as text relative to its root, with forward slashes, for a path
    /// that is stored in a record, a receipt or an event and read back against the root.
    pub fn root_relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/")
    }

    // The three roots of the workspace: in git, under `.bf/`, in the state folder.
    pub fn workspace_git(&self) -> PathBuf {
        workspace_git(&self.root)
    }
    pub fn workspace_bf(&self) -> PathBuf {
        workspace_bf(&self.root)
    }

    // The three roots of a space.
    pub fn space_git(&self) -> PathBuf {
        self.workspace_git().join("spaces").join(&self.space)
    }
    pub fn space_bf(&self) -> PathBuf {
        self.workspace_bf().join("spaces").join(&self.space)
    }
    pub fn space_state(&self, state_dir: &Path) -> PathBuf {
        state_dir.join("spaces").join(&self.space)
    }

    // The three roots of an intent.
    pub fn intent_git(&self) -> PathBuf {
        if self.is_flat() {
            self.workspace_git()
        } else {
            self.space_git().join("intents").join(self.intent_name())
        }
    }
    pub fn intent_bf(&self) -> PathBuf {
        if self.is_flat() {
            self.workspace_bf()
        } else {
            self.workspace_bf()
                .join("intents")
                .join(&self.space)
                .join(self.intent_name())
        }
    }
    pub fn intent_state(&self, state_dir: &Path) -> PathBuf {
        if self.is_flat() {
            state_dir.to_path_buf()
        } else {
            state_dir
                .join("intents")
                .join(&self.space)
                .join(self.intent_name())
        }
    }

    // The files of the intent in git.
    pub fn records_dir(&self) -> PathBuf {
        self.intent_git().join("records")
    }
    pub fn receipts_dir(&self) -> PathBuf {
        self.intent_git().join("receipts")
    }
    pub fn log_file(&self) -> PathBuf {
        self.intent_git().join("log/events.jsonl")
    }
    /// The jobs Claude writes for other sessions, and what they hand back.
    pub fn jobs_dir(&self) -> PathBuf {
        self.intent_git().join("jobs")
    }
    pub fn handbacks_dir(&self) -> PathBuf {
        self.intent_git().join("handbacks")
    }
    /// What the session of each job does now, in its own words, in a file named after the job.
    pub fn states_dir(&self) -> PathBuf {
        self.intent_git().join("states")
    }
    pub fn idea_file(&self) -> PathBuf {
        self.intent_git().join("idea.md")
    }

    // The private files of the intent under `.bf/`.
    pub fn drafts_dir(&self) -> PathBuf {
        self.intent_bf().join("drafts")
    }
    pub fn pages_dir(&self) -> PathBuf {
        self.intent_bf().join("pages")
    }
    /// A lock file of the intent: `<intent folder under .bf>/<name>`.
    pub fn lock_file(&self, name: &str) -> PathBuf {
        self.intent_bf().join(name)
    }
    /// The folder of the intent's working copies.
    pub fn work_dir(&self) -> PathBuf {
        if self.is_flat() {
            work_root(&self.root)
        } else {
            work_root(&self.root)
                .join(&self.space)
                .join(self.intent_name())
        }
    }

    // The files of the intent in the state folder.
    pub fn head_file(&self, state_dir: &Path) -> PathBuf {
        self.intent_state(state_dir).join("head.json")
    }
    pub fn tokens_file(&self, state_dir: &Path) -> PathBuf {
        self.intent_state(state_dir).join("tokens.json")
    }
    pub fn programs_file(&self, state_dir: &Path) -> PathBuf {
        self.intent_state(state_dir).join("check-programs.json")
    }
}

// ---- the state folder ----

fn absolute_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// The base of the per-project state folders and the source that chose it: `BF_STATE_HOME`, else
/// `XDG_STATE_HOME` with `blackfactory` under it, else `.local/state/blackfactory` under the
/// account's home, and never `HOME`.
pub fn state_base() -> Option<(PathBuf, &'static str)> {
    if let Some(p) = absolute_env("BF_STATE_HOME") {
        return Some((p, "BF_STATE_HOME"));
    }
    if let Some(p) = absolute_env("XDG_STATE_HOME") {
        return Some((p.join("blackfactory"), "XDG_STATE_HOME"));
    }
    crate::session::home::account_home()
        .map(|h| (h.join(".local/state/blackfactory"), "account_home"))
}

/// The bases that this machine uses when no variable of the engine names one.
pub fn usual_state_bases() -> Vec<PathBuf> {
    let xdg = absolute_env("XDG_STATE_HOME").map(|p| p.join("blackfactory"));
    let home = crate::session::home::account_home().map(|h| h.join(".local/state/blackfactory"));
    xdg.into_iter().chain(home).collect()
}

// ---- missing is empty ----

/// The names in a folder; a folder that does not exist reads as empty and nothing is created.
pub fn list_names(dir: &Path) -> R<Vec<String>> {
    match fs::read_dir(dir) {
        Ok(rd) => {
            let mut v: Vec<String> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            v.sort();
            Ok(v)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

// ---- canvas snapshots ----
