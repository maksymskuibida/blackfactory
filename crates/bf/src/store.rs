//! The project on disk: where records live, config, policy, and the guard table.

pub mod copies;
pub mod layout;

pub use crate::policy::*;
use crate::refusal::{err, refuse, R};
use crate::schema::{self, Kind};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The name of the one repository of a project that was not set up as a workspace: the folder itself.
pub const CLASSIC_REPO: &str = "code";

/// A code repository the factory works on.
#[derive(Clone, Debug)]
pub struct Repo {
    pub name: String,
    /// Absolute path of its main checkout. In a project without a workspace file, the project folder.
    pub path: PathBuf,
    /// The main branch the file names.
    pub configured: String,
    /// The main branch in force: the one recorded in the log head when the project started.
    pub branch: String,
}

#[derive(Clone, Debug)]
pub struct Project {
    /// The main checkout, where `factory/` and `.bf/` live.
    pub root: PathBuf,
    /// The nearest working copy above the current directory (a linked worktree or the root).
    pub top: PathBuf,
    pub config: Config,
    pub policy: Policy,
    /// Base folder of the per-project state folders. Tests set it; otherwise the environment decides.
    pub state_base: Option<PathBuf>,
    /// Whether the policy file on disk is the one the human accepted.
    pub policy_state: PolicyState,
    /// The code repositories: those listed in `factory/workspace.toml`, or the project folder itself.
    pub repos: Vec<Repo>,
    /// Whether `factory/workspace.toml` exists (the factory lives apart from its code).
    pub workspace: bool,
    /// The space and the intent in hand, set once when the command starts (C-1, C-3).
    pub layout: layout::Layout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyState {
    /// The file on disk is the accepted policy.
    Accepted,
    /// No policy was ever accepted for this project on this machine.
    NeverAccepted,
    /// The file on disk differs from the accepted policy.
    Changed,
    /// The accepted copy in the state folder does not match the hash in the head.
    CopyDamaged,
}

fn read_gitdir_file(p: &Path) -> Option<PathBuf> {
    let s = fs::read_to_string(p).ok()?;
    let rest = s.trim().strip_prefix("gitdir:")?.trim();
    let g = PathBuf::from(rest);
    Some(if g.is_absolute() {
        g
    } else {
        p.parent()?.join(g)
    })
}

/// For a linked worktree's git dir, find the main checkout's root.
fn main_root_from_gitdir(gitdir: &Path) -> Option<PathBuf> {
    let common = fs::read_to_string(gitdir.join("commondir")).ok()?;
    let common = gitdir.join(common.trim());
    let common = fs::canonicalize(common).ok()?;
    common.parent().map(|p| p.to_path_buf())
}

/// The git directory of a working-copy top (handles linked worktrees).
pub fn git_dir_of(top: &Path) -> Option<PathBuf> {
    let dot = top.join(".git");
    if dot.is_dir() {
        Some(dot)
    } else if dot.is_file() {
        read_gitdir_file(&dot)
    } else {
        None
    }
}

/// The readable records, and the files that could not be read (file name, reason).
pub type Scanned = (Vec<Value>, Vec<(String, String)>);

/// Whether a choice question takes an \"Other\" answer: every single and multi question does, whatever
/// the record holds (a record with `other = false` reads as taking Other). A text question has no
/// choices, so no Other.
pub fn question_takes_other(q: &Value) -> bool {
    s(q, "answer_kind") != "text"
}

/// An answer in the human's words: the text of an \"Other\" answer instead of the bare key, the choices
/// as given, and the note. Records from earlier builds (no `other`) read as they always did.
pub fn answer_text(q: &Value) -> String {
    let Some(a) = q.get("answer") else {
        return String::new();
    };
    let Value::Object(o) = a else {
        return match a {
            Value::String(x) => x.clone(),
            other => other.to_string(),
        };
    };
    let other_text = o
        .get("other")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let show = |k: &str| {
        if k == "other" && !other_text.is_empty() {
            other_text.clone()
        } else {
            k.to_string()
        }
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(c) = o.get("choice").and_then(|v| v.as_str()) {
        parts.push(show(c));
    }
    if let Some(cs) = o.get("choices").and_then(|v| v.as_array()) {
        parts.push(
            cs.iter()
                .filter_map(|c| c.as_str())
                .map(show)
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if let Some(n) = o
        .get("note")
        .and_then(|v| v.as_str())
        .filter(|n| !n.trim().is_empty())
    {
        parts.push(format!("({})", n.trim()));
    }
    if parts.is_empty() {
        a.to_string()
    } else {
        parts.join(" ")
    }
}

/// The same policy once read: a comment, spacing or order changed on disk is not a change.
fn same_policy(a: &[u8], b: &[u8]) -> bool {
    match (
        toml::from_str::<toml::Value>(&String::from_utf8_lossy(a)),
        toml::from_str::<toml::Value>(&String::from_utf8_lossy(b)),
    ) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

impl Project {
    /// The project found from `start`, acting on the flat first intent of an old project. A workspace
    /// with no flat intent has no intent in hand and is refused: use `discover_in` (C-3).
    pub fn discover(start: &Path) -> R<Project> {
        Project::discover_with(start, None)
    }

    /// The project found from `start`, acting on the intent `intent` of the space `space`.
    pub fn discover_in(start: &Path, space: &str, intent: &str) -> R<Project> {
        Project::discover_with(start, Some((space, intent)))
    }

    /// The project found from `start` for a command of the registry of spaces and intents: it acts on
    /// the workspace and needs no intent in hand, so a workspace with no intent, or with every intent
    /// archived, still opens (C-2, R-15). With the flat first intent of an old project, that intent is
    /// in hand, as everywhere else.
    pub fn discover_workspace(start: &Path) -> R<Project> {
        Project::discover_with_need(start, None, false)
    }

    fn discover_with(start: &Path, chosen: Option<(&str, &str)>) -> R<Project> {
        Project::discover_with_need(start, chosen, true)
    }

    fn discover_with_need(
        start: &Path,
        chosen: Option<(&str, &str)>,
        need_intent: bool,
    ) -> R<Project> {
        let start = fs::canonicalize(start).map_err(|e| {
            err(strings::t(
                "sweep_core.store.discover_with_need.5",
                &[
                    ("display", &start.display().to_string()),
                    ("e", &e.to_string()),
                ],
            ))
        })?;
        if let Some((root, top)) = layout::find_roots(&start) {
            return Project::open(root, top, &start, chosen, need_intent);
        }
        Err(refuse(
            strings::t("sweep_core.store.discover_with_need.1", &[]),
            strings::t(
                "sweep_core.store.discover_with_need.2",
                &[("display", &start.display().to_string())],
            ),
            &[&strings::t("sweep_core.store.discover_with_need.3", &[])],
            strings::t("sweep_core.store.discover_with_need.4", &[]),
        ))
    }

    fn open(
        root: PathBuf,
        top: PathBuf,
        start: &Path,
        chosen: Option<(&str, &str)>,
        need_intent: bool,
    ) -> R<Project> {
        // Inside `.bf/work/<name>` the working copy is that folder, whatever git repository it belongs
        // to (a checkpoint over several repositories is a plain folder of working copies).
        // The rule of where the copies of each intent lie is `layout::split_work_path`'s alone (D-54).
        // A copy below a worktree's `.bf/work` is read where it lies, by its place in the main checkout.
        let top = layout::work_folder_of(&root, start).unwrap_or(top);
        let p = Project::open_inner(root, top, chosen, need_intent)?;
        if p.config.project_id.is_empty() {
            return Err(refuse(
                strings::t("sweep_core.store.open.1", &[]),
                strings::t("sweep_core.store.open.2", &[]),
                &[&strings::t("sweep_core.store.open.3", &[])],
                strings::t("sweep_core.store.open.4", &[]),
            ));
        }
        Ok(p)
    }

    /// Load the policy from the accepted copy in the state folder, never from the file on disk, and
    /// note whether the file on disk still equals it. (`state_base` may be set after `open`.)
    pub fn reload_policy(&mut self) -> R<()> {
        // With no intent in hand there is no intent head to read: the repositories keep the branch
        // their file names and the policy's hash is not known here (a command of the workspace).
        let head = if self.layout.has_intent() {
            crate::events::read_head(self)
        } else {
            None
        };
        for r in self.repos.iter_mut() {
            r.branch = head
                .as_ref()
                .and_then(|h| h.repos.get(&r.name))
                .and_then(|x| x.branch.clone())
                .unwrap_or_else(|| r.configured.clone());
        }
        let disk = fs::read(layout::policy_file(&self.root)).unwrap_or_default();
        // Another space has its own accepted copy of the space sections; the workspace sections are
        // the default space's (D-56).
        if self.layout.has_intent() && self.layout.space != layout::DEFAULT_SPACE {
            let (pol, state) = crate::policy::space::load_space(self)?;
            self.policy = pol;
            self.policy_state = state;
            crate::gitx::configure(
                &self.policy.exec.git,
                &self.policy.exec.path,
                self.policy.exec.sandbox,
                &self.state_dir_resolved(),
                &self.root.to_string_lossy(),
            );
            return Ok(());
        }
        match fs::read(self.accepted_policy_path()) {
            Ok(acc) => {
                let acc_hash = util::sha256_hex(&acc);
                let head_hash = head.as_ref().and_then(|h| h.policy_hash.clone());
                // With no intent in hand there is no head to ask (a command of the workspace, or a
                // session of the default space with no intent): the copy is judged by its file alone.
                let head_known = self.layout.has_intent();
                self.policy_state = if head_known && head_hash.as_deref() != Some(acc_hash.as_str())
                {
                    PolicyState::CopyDamaged
                } else if util::sha256_hex(&disk) != acc_hash && !same_policy(&disk, &acc) {
                    PolicyState::Changed
                } else {
                    PolicyState::Accepted
                };
                self.policy = toml::from_str(&String::from_utf8_lossy(&acc))?;
            }
            Err(_) => {
                self.policy_state = PolicyState::NeverAccepted;
                self.policy = toml::from_str(&String::from_utf8_lossy(&disk)).unwrap_or_default();
            }
        }
        // The sandbox is asked about at the first git call that runs, not here (E-1).
        crate::gitx::configure(
            &self.policy.exec.git,
            &self.policy.exec.path,
            self.policy.exec.sandbox,
            &self.state_dir_resolved(),
            &self.root.to_string_lossy(),
        );
        Ok(())
    }

    /// The state folder with symlinks resolved (a sandbox profile needs the real path).
    pub fn state_dir_resolved(&self) -> String {
        let d = self.state_dir();
        fs::canonicalize(&d)
            .unwrap_or(d)
            .to_string_lossy()
            .to_string()
    }

    /// Make the policy file on disk the accepted policy: copy it into the state folder and record its
    /// hash and the time in the head. Called by `bf init` the first time and by `bf policy accept`.
    pub fn store_accepted_policy(&self) -> R<()> {
        let disk = fs::read(layout::policy_file(&self.root))?;
        self.store_accepted_policy_bytes(&disk)
    }

    /// Store the given bytes, which were checked, as the accepted policy.
    pub fn store_accepted_policy_bytes(&self, disk: &[u8]) -> R<()> {
        crate::policy::space::store_accepted(self, layout::DEFAULT_SPACE, disk)?;
        crate::events::ensure_head(self)?;
        let mark = |h: &mut crate::events::Head| {
            h.policy_hash = Some(util::sha256_hex(disk));
            h.policy_at = Some(util::now_secs());
            true
        };
        crate::events::update_head(self, mark)?;
        // The accepted copy is the workspace's: the flat first intent's head holds its hash for every
        // space, whichever intent the human accepted it from.
        if self.layout.flat_exists && !self.layout.is_flat() {
            if let Ok(flat) = self
                .clone()
                .with_intent(layout::DEFAULT_SPACE, layout::FIRST_INTENT)
            {
                crate::events::update_head(&flat, mark)?;
            }
        }
        Ok(())
    }

    /// The harness's transcript root from the accepted policy, as an absolute path.
    pub fn transcript_root(&self) -> String {
        let r = &self.policy.human.transcript_root;
        // A path that begins with `~` and has no home resolves to nothing: no root, never the raw text.
        let Some(abs) =
            crate::session::home::resolve_tilde(r).map(|p| p.to_string_lossy().to_string())
        else {
            return String::new();
        };
        fs::canonicalize(&abs)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(abs)
    }

    /// A file the engine is about to read for the caller: resolved again now, symlinks and all, and
    /// refused if it ended up in the state folder.
    pub fn safe_input(&self, path: &Path) -> R<PathBuf> {
        let canon = fs::canonicalize(path).map_err(|e| {
            refuse(
                strings::t(
                    "sweep_core.store.safe_input.1",
                    &[("display", &path.display().to_string())],
                ),
                strings::t("sweep_core.store.safe_input.2", &[("e", &e.to_string())]),
                &[&strings::t("sweep_core.store.safe_input.3", &[])],
                strings::t("sweep_core.store.safe_input.4", &[]),
            )
        })?;
        if canon.starts_with(self.state_dir_resolved()) {
            return Err(refuse(
                strings::t(
                    "sweep_core.store.safe_input.1",
                    &[("display", &path.display().to_string())],
                ),
                strings::t("sweep_core.store.safe_input.5", &[]),
                &[&strings::t("sweep_core.store.safe_input.6", &[])],
                strings::t("sweep_core.store.safe_input.7", &[]),
            ));
        }
        Ok(canon)
    }

    /// A file the engine is about to write for the caller: the folder (and the file, if it is a link)
    /// resolved again now, and refused if it leads into the state folder, `factory/`, `.git/`, the
    /// private part of `.bf/` or the transcripts.
    pub fn safe_output(&self, path: &Path) -> R<PathBuf> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let name = abs
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        let parent = abs.parent().unwrap_or(Path::new("/"));
        fs::create_dir_all(parent)?;
        let mut target = fs::canonicalize(parent)?.join(&name);
        if target.is_symlink() {
            target = fs::canonicalize(&target).unwrap_or(target);
        }
        let root = &self.root;
        let bad = |why: &str| {
            refuse(
                strings::t(
                    "sweep_core.store.safe_output.1",
                    &[("display", &path.display().to_string())],
                ),
                strings::t("sweep_core.store.safe_output.2", &[("why", why)]),
                &[&strings::t("sweep_core.store.safe_output.3", &[])],
                strings::t("sweep_core.store.safe_output.4", &[]),
            )
        };
        if target.starts_with(self.state_dir_resolved()) {
            return Err(bad(&strings::t("sweep_core.store.safe_output.5", &[])));
        }
        if target.starts_with(layout::workspace_git(root)) {
            return Err(bad("factory/"));
        }
        // A git worktree's copy of the workspace's own folders: the engine never reads it (C-1).
        let in_main = layout::as_in_main(&target);
        if in_main != target
            && (in_main.starts_with(layout::workspace_git(root))
                || (in_main.starts_with(layout::workspace_bf(root))
                    && !in_main
                        .strip_prefix(layout::workspace_bf(root))
                        .is_ok_and(layout::is_hand_in_rel)))
        {
            return Err(bad(&strings::t("worktree.safe_output.why", &[])));
        }
        if target.starts_with(root.join(".git")) {
            return Err(bad(".git/"));
        }
        let tr = self.transcript_root();
        if !tr.is_empty() && target.starts_with(&tr) {
            return Err(bad(&strings::t("sweep_core.store.safe_output.6", &[])));
        }
        if let Ok(rel) = target.strip_prefix(layout::workspace_bf(root)) {
            let r = rel.to_string_lossy();
            if !(r.starts_with("pages/") || r.starts_with("drafts/") || r.starts_with("work/")) {
                return Err(bad(&strings::t("sweep_core.store.safe_output.7", &[])));
            }
        }
        Ok(target)
    }

    pub fn accepted_policy_path(&self) -> PathBuf {
        self.state_dir().join("policy.accepted.toml")
    }

    fn open_inner(
        root: PathBuf,
        top: PathBuf,
        chosen: Option<(&str, &str)>,
        need_intent: bool,
    ) -> R<Project> {
        let config: Config = toml::from_str(&fs::read_to_string(layout::config_file(&root))?)?;
        let policy: Policy = match fs::read_to_string(layout::policy_file(&root)) {
            Ok(s) => toml::from_str(&s)?,
            Err(_) => Policy::default(),
        };
        let root_copy = root.clone();
        let mut p = Project {
            root,
            top,
            config,
            policy,
            state_base: None,
            policy_state: PolicyState::NeverAccepted,
            repos: vec![],
            workspace: false,
            layout: layout::Layout::new(root_copy),
        };
        if let Some((space, intent)) = chosen {
            p.layout = p.layout.with_intent(space, intent)?;
        }
        if need_intent && !p.layout.has_intent() {
            return Err(crate::refusal::from_key("layout.intent.unset", &[]));
        }
        p.load_repos()?;
        p.reload_policy()?;
        Ok(p)
    }

    /// Read the repository list: `factory/workspace.toml`, or the project folder as the one repository.
    fn load_repos(&mut self) -> R<()> {
        let file = layout::workspace_file(&self.root);
        self.workspace = file.is_file();
        self.repos = if self.workspace {
            let v: toml::Value = toml::from_str(&fs::read_to_string(&file)?)?;
            let mut out = Vec::new();
            for r in v
                .get("repo")
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default()
            {
                let name = r
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let path = r.get("path").and_then(|x| x.as_str()).unwrap_or(".");
                let main = r
                    .get("main_branch")
                    .and_then(|x| x.as_str())
                    .unwrap_or("main")
                    .to_string();
                let joined = if Path::new(path).is_absolute() {
                    PathBuf::from(path)
                } else {
                    self.root.join(path)
                };
                out.push(Repo {
                    name,
                    path: fs::canonicalize(&joined).unwrap_or(joined),
                    configured: main.clone(),
                    branch: main,
                });
            }
            out
        } else {
            vec![Repo {
                name: CLASSIC_REPO.into(),
                path: self.root.clone(),
                configured: self.config.main_branch.clone(),
                branch: self.config.main_branch.clone(),
            }]
        };
        Ok(())
    }

    /// The ignore lines (`/<folder>/`) the workspace's repository needs for the code repositories that
    /// live inside the workspace folder.
    pub fn nested_repo_lines(&self) -> Vec<String> {
        self.repos
            .iter()
            .filter_map(|r| r.path.strip_prefix(&self.root).ok())
            .filter(|rel| !rel.as_os_str().is_empty())
            .map(|rel| format!("/{}/", rel.to_string_lossy()))
            .collect()
    }

    /// The workspace repository's local ignore file (`.git/info/exclude`), if the workspace is a git
    /// repository.
    pub fn exclude_file(&self) -> Option<PathBuf> {
        if !self.workspace || !self.root.join(".git").exists() {
            return None;
        }
        let rel =
            crate::gitx::must(&self.root, &["rev-parse", "--git-path", "info/exclude"]).ok()?;
        let p = PathBuf::from(rel.trim());
        Some(if p.is_absolute() {
            p
        } else {
            self.root.join(p)
        })
    }

    /// The nested-repository lines the local ignore file lacks.
    pub fn missing_excludes(&self) -> Vec<String> {
        let lines = self.nested_repo_lines();
        if lines.is_empty() {
            return vec![];
        }
        let Some(file) = self.exclude_file() else {
            return vec![];
        };
        let have = fs::read_to_string(&file).unwrap_or_default();
        lines
            .into_iter()
            .filter(|l| !have.lines().any(|h| h.trim() == l))
            .collect()
    }

    /// Put the missing lines into `.git/info/exclude`, once each, and return the ones added. Nothing of a
    /// nested code repository is ever staged or committed into the workspace's repository.
    pub fn ensure_excludes(&self) -> R<Vec<String>> {
        let missing = self.missing_excludes();
        if missing.is_empty() {
            return Ok(missing);
        }
        let Some(file) = self.exclude_file() else {
            return Ok(vec![]);
        };
        if let Some(d) = file.parent() {
            fs::create_dir_all(d)?;
        }
        let mut text = fs::read_to_string(&file).unwrap_or_default();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        for l in &missing {
            text.push_str(&format!("{l}\n"));
        }
        fs::write(&file, text)?;
        Ok(missing)
    }

    pub fn repo(&self, name: &str) -> R<&Repo> {
        self.repos.iter().find(|r| r.name == name).ok_or_else(|| {
            refuse(
                strings::t("sweep_core.store.repo.1", &[("name", name)]),
                strings::t("sweep_core.store.repo.2", &[]),
                &[&strings::t("sweep_core.store.repo.3", &[])],
                strings::t("sweep_core.store.repo.4", &[]),
            )
        })
    }

    /// The repository a unit changes: the one it names, or the only one there is.
    pub fn repo_of_unit(&self, unit: &Value) -> R<&Repo> {
        let n = s(unit, "repo");
        if n.is_empty() {
            match self.repos.as_slice() {
                [only] => Ok(only),
                [] => Err(refuse(
                    strings::t("sweep_core.store.repo_of_unit.1", &[]),
                    strings::t("sweep_core.store.repo_of_unit.2", &[]),
                    &[&strings::t("sweep_core.store.repo_of_unit.3", &[])],
                    strings::t("sweep_core.store.repo_of_unit.4", &[]),
                )),
                _ => Err(refuse(
                    strings::t(
                        "sweep_core.store.repo_of_unit.5",
                        &[("v1", (s(unit, "id")))],
                    ),
                    strings::t("sweep_core.store.repo_of_unit.7", &[]),
                    &[&strings::t("sweep_core.store.repo_of_unit.8", &[])],
                    strings::t("sweep_core.store.repo_of_unit.9", &[]),
                )),
            }
        } else {
            self.repo(n)
        }
    }

    /// Content hash of a working copy. In a project whose one repository is the folder itself, `factory/`
    /// and `.bf/` are left out (they hold the factory's own files); a code repository is hashed whole.
    pub fn content_hash(&self, dir: &Path) -> R<String> {
        crate::gitx::workdir_hash(dir, !self.workspace)
    }

    /// The workspace's folder in git.
    pub fn factory(&self) -> PathBuf {
        layout::workspace_git(&self.root)
    }
    /// The space and the intent in hand, as set at the command's start.
    pub fn space(&self) -> &str {
        &self.layout.space
    }
    pub fn intent(&self) -> &str {
        self.layout.intent.as_deref().unwrap_or("")
    }
    /// Act on another space and intent (names checked here), keeping everything else.
    pub fn with_intent(mut self, space: &str, intent: &str) -> R<Project> {
        self.layout = self.layout.with_intent(space, intent)?;
        Ok(self)
    }
    pub fn records_dir(&self) -> PathBuf {
        self.layout.records_dir()
    }
    pub fn receipts_dir(&self) -> PathBuf {
        self.layout.receipts_dir()
    }
    pub fn evidence_dir(&self) -> PathBuf {
        self.layout.evidence_dir()
    }
    pub fn log_path(&self) -> PathBuf {
        self.layout.log_file()
    }
    pub fn workspace_log_path(&self) -> PathBuf {
        layout::workspace_log(&self.root)
    }
    pub fn idea_path(&self) -> PathBuf {
        self.layout.idea_file()
    }
    pub fn checks_mirror_path(&self) -> PathBuf {
        self.layout.checks_mirror()
    }
    pub fn policy_path(&self) -> PathBuf {
        layout::policy_file(&self.root)
    }
    pub fn workspace_file(&self) -> PathBuf {
        layout::workspace_file(&self.root)
    }
    pub fn drafts_dir(&self) -> PathBuf {
        self.layout.drafts_dir()
    }
    /// Where this session hands in a file the engine would keep at `path` in the main checkout: the
    /// same place in the worktree's copy of the workspace the command runs in, else `path` itself. The
    /// command that takes the hand-in reads it there and writes the record in the main checkout (J17).
    pub fn hand_in(&self, path: &Path) -> PathBuf {
        match (
            layout::session_copy(&self.root),
            path.strip_prefix(&self.root),
        ) {
            (Some(copy), Ok(rel)) => copy.join(rel),
            _ => path.to_path_buf(),
        }
    }
    /// `hand_in` of a folder, made before the engine names it.
    pub fn hand_in_folder(&self, dir: &Path) -> R<PathBuf> {
        let d = self.hand_in(dir);
        fs::create_dir_all(&d)?;
        Ok(d)
    }
    /// The idea as a worktree session hands it in: a file of its drafts folder, since the idea file
    /// itself lies in git. A session in the main checkout writes the idea file itself (J17).
    pub fn idea_hand_in(&self) -> PathBuf {
        if layout::session_copy(&self.root).is_some() {
            self.hand_in(&self.drafts_dir().join("idea.md"))
        } else {
            self.idea_path()
        }
    }
    /// The workspace's private folder.
    pub fn dot_bf(&self) -> PathBuf {
        layout::workspace_bf(&self.root)
    }
    /// A lock of the intent in hand.
    pub fn intent_lock_path(&self, name: &str) -> PathBuf {
        self.layout.lock_file(name)
    }
    /// A lock file of the intent in hand, or of the workspace's private folder when no intent is in
    /// hand. The flat first intent of an old project keeps its two locks at `.bf/engine.lock` and
    /// `.bf/log.lock`, so an engine of the old kind and of the new kind never write its log at once.
    pub fn engine_lock_file(&self, name: &str) -> PathBuf {
        if self.layout.has_intent() {
            self.layout.lock_file(name)
        } else {
            layout::workspace_bf_file(&self.root, name)
        }
    }
    /// A lock of the workspace.
    pub fn workspace_lock_path(&self, name: &str) -> PathBuf {
        layout::workspace_bf_file(&self.root, name)
    }
    /// The lock of a code repository.
    pub fn repo_lock_path(&self, repo: &str) -> PathBuf {
        layout::repo_lock(&self.root, repo)
    }
    /// The note of where each repository's main branch stands, one for the workspace (D-55).
    pub fn main_note_path(&self) -> PathBuf {
        layout::main_note(&self.state_dir())
    }
    pub fn workspace_head_path(&self) -> PathBuf {
        layout::workspace_head(&self.state_dir())
    }
    pub fn guard_path(&self) -> PathBuf {
        layout::guard_file(&self.root)
    }
    /// The per-project state folder, outside the project tree: `<state base>/<project id>/`.
    /// The base is `state_base` (tests), `$BF_STATE_HOME`, `$XDG_STATE_HOME/blackfactory` or
    /// `~/.local/state/blackfactory`. It holds the sealing key, the log head and the role tokens.
    pub fn state_dir(&self) -> PathBuf {
        let base = self
            .state_base
            .clone()
            .or_else(|| layout::state_base().map(|(b, _)| b))
            .unwrap_or_else(|| PathBuf::from("/nonexistent-state"));
        base.join(&self.config.project_id)
    }
    /// The state folder of the project at `root`, read from its config alone, so a workspace with
    /// several intents and none chosen still finds the session files (R-4).
    pub fn state_dir_of_root(root: &Path) -> Option<PathBuf> {
        let config: Config =
            toml::from_str(&fs::read_to_string(layout::config_file(root)).ok()?).ok()?;
        if config.project_id.is_empty() {
            return None;
        }
        Some(layout::state_base()?.0.join(&config.project_id))
    }
    pub fn key_path(&self) -> PathBuf {
        self.state_dir().join("key")
    }
    pub fn head_path(&self) -> PathBuf {
        self.layout.head_file(&self.state_dir())
    }
    pub fn tokens_path(&self) -> PathBuf {
        self.layout.tokens_file(&self.state_dir())
    }
    /// A file of the intent in hand in the state folder: the flat first intent keeps it in the folder
    /// itself, every other intent in its own folder below it (D-48), so two intents never share one.
    pub fn intent_state_file(&self, name: &str) -> PathBuf {
        self.layout.intent_state(&self.state_dir()).join(name)
    }
    pub fn programs_path(&self) -> PathBuf {
        self.layout.programs_file(&self.state_dir())
    }
    pub fn read_key(&self) -> Option<String> {
        fs::read_to_string(self.key_path())
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
    /// Create the state folder (owner only) and, if absent, the key. Returns true if a key was made.
    pub fn ensure_state(&self) -> R<bool> {
        let dir = self.state_dir();
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let key = self.key_path();
        if key.is_file() {
            return Ok(false);
        }
        // An older project kept the key in the project tree: move it out.
        let old = layout::workspace_bf_file(&self.root, "key");
        let text = match fs::read_to_string(&old) {
            Ok(t) if !t.trim().is_empty() => {
                let _ = fs::remove_file(&old);
                t
            }
            _ => util::random_hex(32)?,
        };
        fs::write(&key, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&key, fs::Permissions::from_mode(0o600))?;
        }
        Ok(true)
    }
    /// The folder of the working copies of the intent in hand.
    pub fn work_dir(&self) -> PathBuf {
        self.layout.work_dir()
    }
    /// The one folder of every working copy, which the guard and the sandbox know.
    pub fn work_root(&self) -> PathBuf {
        layout::work_root(&self.root)
    }
    pub fn briefs_dir(&self) -> PathBuf {
        self.layout.briefs_dir()
    }
    pub fn pages_dir(&self) -> PathBuf {
        self.layout.pages_dir()
    }

    pub fn unit_branch(&self, unit: &str) -> String {
        self.layout.branch(&self.config.branch_prefix, unit)
    }
    pub fn checkpoint_branch(&self, k: &str) -> String {
        self.layout.branch(&self.config.branch_prefix, k)
    }

    // ---- records ----

    pub fn record_path(&self, id: &str) -> R<PathBuf> {
        if schema::parse_id(id).is_none() || schema::kind_of_id(id).is_none() {
            return Err(refuse(
                strings::t("sweep_core.store.record_path.1", &[("id", id)]),
                strings::t("sweep_core.store.record_path.2", &[]),
                &[&strings::t("sweep_core.store.record_path.3", &[])],
                strings::t("sweep_core.store.record_path.4", &[]),
            ));
        }
        Ok(self.records_dir().join(format!("{id}.toml")))
    }

    pub fn get_record(&self, id: &str) -> R<Option<Value>> {
        let p = self.record_path(id)?;
        match fs::read_to_string(&p) {
            Ok(s) => toml::from_str::<Value>(&s).map(Some).map_err(|e| {
                refuse(
                    strings::t("sweep_core.store.get_record.1", &[("id", id)]),
                    strings::t(
                        "sweep_core.store.get_record.2",
                        &[
                            ("id", id),
                            ("v2", &e.to_string().replace('\n', " ").to_string()),
                        ],
                    ),
                    &[
                        &strings::t("sweep_core.store.get_record.3", &[]),
                        &strings::t("sweep_core.store.get_record.4", &[]),
                    ],
                    strings::t("sweep_core.store.get_record.5", &[("id", id)]),
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn require_record(&self, id: &str) -> R<Value> {
        self.get_record(id)?.ok_or_else(|| {
            refuse(
                strings::t("sweep_core.store.require_record.1", &[("id", id)]),
                strings::t("sweep_core.store.require_record.2", &[]),
                &[&strings::t("sweep_core.store.require_record.3", &[])],
                strings::t("sweep_core.store.require_record.4", &[("id", id)]),
            )
        })
    }

    pub fn write_record(&self, rec: &Value) -> R<()> {
        let id = rec
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err(strings::t("sweep_core.store.write_record.1", &[])))?;
        let path = self.record_path(id)?;
        let clean = strip_nulls(rec.clone());
        let text = toml::to_string_pretty(&clean)?;
        util::atomic_write(&path, text.as_bytes())?;
        crate::inputsgen::move_or_leave_due(&crate::inputsgen::inputs_path(self));
        Ok(())
    }

    /// Remove a record file and move the record generation after it (D-232). A file that is already
    /// gone is not an error, and then nothing moves.
    pub fn remove_record(&self, id: &str) -> R<bool> {
        let path = self.record_path(id)?;
        match fs::remove_file(&path) {
            Ok(()) => {
                crate::inputsgen::move_or_leave_due(&crate::inputsgen::inputs_path(self));
                Ok(true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Write a record only if no file of that ID exists yet. Returns false when one does, and then
    /// nothing is changed. The file appears whole or not at all.
    pub fn write_record_new(&self, rec: &Value) -> R<bool> {
        let id = rec
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| err(strings::t("sweep_core.store.write_record_new.1", &[])))?;
        let path = self.record_path(id)?;
        let text = toml::to_string_pretty(&strip_nulls(rec.clone()))?;
        let tmp = path.with_extension(format!("new{}", std::process::id()));
        util::atomic_write(&tmp, text.as_bytes())?;
        let linked = fs::hard_link(&tmp, &path);
        let _ = fs::remove_file(&tmp);
        match linked {
            Ok(()) => {
                crate::inputsgen::move_or_leave_due(&crate::inputsgen::inputs_path(self));
                Ok(true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Load every record (optionally of one kind), sorted by kind then number.
    pub fn list_records(&self, kind: Option<&Kind>) -> R<Vec<Value>> {
        Ok(self.scan_records(kind)?.0)
    }

    /// Every record that can be read, and the files that cannot (name and error). One bad file
    /// never hides the others: status and doctor name it, and the plan check counts it as a problem.
    pub fn scan_records(&self, kind: Option<&Kind>) -> R<Scanned> {
        crate::loadstats::bump(crate::loadstats::Kind::RecordScans, 1);
        let mut out: Vec<(String, u32, Value)> = Vec::new();
        let mut bad: Vec<(String, String)> = Vec::new();
        let dir = self.records_dir();
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => return Ok((vec![], vec![])),
        };
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let Some(stem) = name.strip_suffix(".toml") else {
                continue;
            };
            let Some((p, n)) = schema::parse_id(stem) else {
                continue;
            };
            if let Some(k) = kind {
                if k.prefix != p {
                    continue;
                }
            }
            crate::loadstats::bump(crate::loadstats::Kind::RecordFilesRead, 1);
            let parsed = fs::read_to_string(ent.path())
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    toml::from_str::<Value>(&s).map_err(|e| e.to_string().replace('\n', " "))
                });
            match parsed {
                Ok(v) => out.push((p.to_string(), n, v)),
                Err(e) => bad.push((name, e)),
            }
        }
        out.sort_by(|a, b| (a.0.as_str(), a.1).cmp(&(b.0.as_str(), b.1)));
        bad.sort();
        Ok((out.into_iter().map(|x| x.2).collect(), bad))
    }

    pub fn next_id(&self, kind: &Kind) -> R<String> {
        let mut max = 0;
        if let Ok(rd) = fs::read_dir(self.records_dir()) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if let Some((p, n)) = name.strip_suffix(".toml").and_then(schema::parse_id) {
                    if p == kind.prefix && n > max {
                        max = n;
                    }
                }
            }
        }
        max = max.max(self.reserved_max(kind));
        Ok(format!("{}-{}", kind.prefix, max + 1))
    }

    /// Number a new record and write it, taking the next number again when another command took
    /// the one chosen. The record's `id` is set to the number that was kept, and returned.
    pub fn write_numbered(&self, kind: &Kind, rec: &mut Value) -> R<String> {
        for _ in 0..1000 {
            let id = self.next_id(kind)?;
            rec["id"] = json!(id);
            if self.write_record_new(rec)? {
                return Ok(id);
            }
        }
        Err(err(strings::t("sweep_core.store.write_numbered.1", &[])))
    }

    /// The highest number handed out by `bf id new` for this kind (derived, in `.bf/reserved.json`).
    fn reserved_max(&self, kind: &Kind) -> u32 {
        fs::read_to_string(self.dot_bf().join("reserved.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get(kind.prefix).and_then(|n| n.as_u64()))
            .unwrap_or(0) as u32
    }

    /// `bf id new`: the next free ID, remembered so that no later `id new` or `put` without an id
    /// hands out the same number. Numbers may have gaps.
    pub fn reserve_id(&self, kind: &Kind) -> R<String> {
        let id = self.next_id(kind)?;
        let n = schema::parse_id(&id).map(|x| x.1).unwrap_or(0);
        let path = self.dot_bf().join("reserved.json");
        let mut v: Value = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({}));
        v[kind.prefix] = json!(n);
        util::atomic_write(&path, serde_json::to_string(&v)?.as_bytes())?;
        Ok(id)
    }

    /// `bf id new --count <n>`: the next `count` free IDs of the kind, in order, remembered in one write
    /// of the highest number. The caller holds the records lock, so a read and a write here are one step.
    pub fn reserve_ids(&self, kind: &Kind, count: usize) -> R<Vec<String>> {
        let first = schema::parse_id(&self.next_id(kind)?)
            .map(|x| x.1)
            .unwrap_or(1);
        let ids: Vec<String> = (0..count as u32)
            .map(|i| format!("{}-{}", kind.prefix, first + i))
            .collect();
        let last = first + (count as u32).saturating_sub(1);
        let path = self.dot_bf().join("reserved.json");
        let mut v: Value = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({}));
        v[kind.prefix] = json!(last);
        util::atomic_write(&path, serde_json::to_string(&v)?.as_bytes())?;
        Ok(ids)
    }
}

pub fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, strip_nulls(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(
            a.into_iter()
                .filter(|v| !v.is_null())
                .map(strip_nulls)
                .collect(),
        ),
        o => o,
    }
}

pub fn str_list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}
