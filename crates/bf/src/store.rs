//! The project on disk: where records live, config, policy, and the guard table.

pub mod accepted;
pub mod copies;
pub(crate) mod git_folder;
pub mod head;
pub mod layout;
pub mod machine;
pub mod programs;
pub mod shape;

pub use crate::policy::*;
use crate::refusal::{err, refuse, R};
use crate::strings;
use serde_json::Value;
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
    /// Whether the repository is public, by the `public` key of its entry; `None` when nobody said.
    pub public: Option<bool>,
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
    /// The code repositories: those listed in `factory/workspace.toml`, or the project folder itself.
    pub repos: Vec<Repo>,
    /// Whether `factory/workspace.toml` exists (the factory lives apart from its code).
    pub workspace: bool,
    /// The space and the intent in hand, set once when the command starts.
    pub layout: layout::Layout,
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
pub(crate) fn main_root_from_gitdir(gitdir: &Path) -> Option<PathBuf> {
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

/// The bytes of a file of the human that the engine is to add to, or None when there is none. Any other reason is a "no":
/// what cannot be read must not be written over.
pub fn bytes_of(file: &Path) -> R<Option<Vec<u8>>> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(crate::refusal::from_key(
            "layout.unread_file",
            &[("file", &file.to_string_lossy()), ("error", &e.to_string())],
        )),
    }
}

/// Adds lines at the end of a file and leaves every byte that it holds.
pub fn add_lines(file: &Path, lines: &[String]) -> R<()> {
    let have = bytes_of(file)?.unwrap_or_default();
    let mut new = String::new();
    if have.last().is_some_and(|b| *b != b'\n') {
        new.push('\n');
    }
    for line in lines {
        new.push_str(&format!("{line}\n"));
    }
    let mut to = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    crate::base::crash::write(&mut to, new.as_bytes(), "added")?;
    Ok(())
}

impl Project {
    /// The project found from `start`, acting on the flat first intent of an old project. A workspace
    /// with no flat intent has no intent in hand and is refused: use `discover_in`.
    pub fn discover(start: &Path) -> R<Project> {
        Project::discover_with(start, None)
    }

    /// The project found from `start`, acting on the intent `intent` of the space `space`.
    pub fn discover_in(start: &Path, space: &str, intent: &str) -> R<Project> {
        Project::discover_with(start, Some((space, intent)))
    }

    /// The project found from `start` for a command of the registry of spaces and intents: it acts on
    /// the workspace and needs no intent in hand, so a workspace with no intent, or with every intent
    /// archived, still opens. With the flat first intent of an old project, that intent is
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
        if let Some((tree, common)) = layout::copy_without_main(&start) {
            let (tree, common) = (tree.to_string_lossy(), common.to_string_lossy());
            return Err(crate::refusal::from_key(
                "layout.no_main_checkout",
                &[("tree", &tree), ("common", &common)],
            ));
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
        // The rule of where the copies of each intent lie is `layout::split_work_path`'s alone.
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
        self.reload_policy_held()?;
        if !machine::holds_key(self) {
            self.take_policy_as_it_stands()?;
        }
        Ok(())
    }

    /// The policy of the space that this project was turned to after it was opened, held as at the opening.
    pub fn take_policy_of_space(&mut self) {
        self.policy = crate::policy::space::load_space(self);
        if machine::holds_key(self) {
            self.take_programs_that_are_here();
            return;
        }
        if self.read_key().is_some() {
            self.hold_the_policy();
        }
        self.take_own_programs();
    }

    /// A machine without the key has no accepted copy and can accept none: it reads the policy file as it
    /// stands, and finds git and the programs on its own path, not on the key machine's.
    fn take_policy_as_it_stands(&mut self) -> R<()> {
        let disk = fs::read(layout::policy_file(&self.root)).unwrap_or_default();
        self.policy = toml::from_str(&String::from_utf8_lossy(&disk)).unwrap_or_default();
        // With the key it still takes the human's words while its state folder has to be made again.
        if self.read_key().is_some() {
            self.hold_the_policy();
        }
        self.take_own_programs();
        crate::gitx::configure(
            &self.policy.exec.git,
            &self.policy.exec.path,
            self.policy.exec.sandbox,
            &self.state_dir_resolved(),
            &self.root.to_string_lossy(),
        );
        Ok(())
    }

    fn reload_policy_held(&mut self) -> R<()> {
        // With no intent in hand there is no intent head to read: the repositories keep the branch
        // their file names and the policy's hash is not known here (a command of the workspace).
        let head = if self.layout.has_intent() {
            head::read_head(self)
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
        // The policy files of every space are read as they are.
        self.policy = crate::policy::space::load_space(self);
        self.take_programs_that_are_here();
        // The sandbox is asked about at the first git call that runs, not here.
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

    /// The harness's transcript root from the accepted policy, as an absolute path.
    pub fn transcript_root(&self) -> String {
        Self::transcript_root_of(&self.policy)
    }

    /// The transcript root that a policy names, as an absolute path.
    pub(crate) fn transcript_root_of(policy: &Policy) -> String {
        let r = &policy.human.transcript_root;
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

    pub fn accepted_policy_path(&self) -> PathBuf {
        self.state_dir().join("policy.accepted.toml")
    }

    fn open_inner(
        root: PathBuf,
        top: PathBuf,
        chosen: Option<(&str, &str)>,
        need_intent: bool,
    ) -> R<Project> {
        let config = toml::from_str(&fs::read_to_string(layout::config_file(&root))?)?;
        Project::open_with(config, root, top, chosen, need_intent)
    }

    /// The project that `bf init` is making at `root`, the top of a repository. Its config file is not there yet.
    pub(crate) fn begun(root: &Path, config: &str) -> R<Project> {
        let (root, top) = (root.to_path_buf(), root.to_path_buf());
        Project::open_with(toml::from_str(config)?, root, top, None, false)
    }

    fn open_with(
        config: Config,
        root: PathBuf,
        top: PathBuf,
        chosen: Option<(&str, &str)>,
        need_intent: bool,
    ) -> R<Project> {
        let policy: Policy = match fs::read_to_string(layout::policy_file(&root)) {
            // An edit of the settings stops no command: the checklist names a file that does not read.
            Ok(s) => toml::from_str(&s).unwrap_or_default(),
            Err(_) => Policy::default(),
        };
        let root_copy = root.clone();
        let mut p = Project {
            root,
            top,
            config,
            policy,
            state_base: None,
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
                let public = r.get("public").and_then(|x| x.as_bool());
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
                    public,
                });
            }
            out
        } else {
            vec![Repo {
                name: CLASSIC_REPO.into(),
                path: self.root.clone(),
                configured: self.config.main_branch.clone(),
                branch: self.config.main_branch.clone(),
                public: self.config.public,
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
        let have = fs::read(&file).unwrap_or_default();
        let have = String::from_utf8_lossy(&have);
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
        add_lines(&file, &missing)?;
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
    pub fn log_path(&self) -> PathBuf {
        self.layout.log_file()
    }
    pub fn workspace_log_path(&self) -> PathBuf {
        layout::workspace_log(&self.root)
    }
    pub fn idea_path(&self) -> PathBuf {
        self.layout.idea_file()
    }
    pub fn workspace_file(&self) -> PathBuf {
        layout::workspace_file(&self.root)
    }
    pub fn drafts_dir(&self) -> PathBuf {
        self.layout.drafts_dir()
    }
    /// The workspace's private folder.
    pub fn dot_bf(&self) -> PathBuf {
        layout::workspace_bf(&self.root)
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
    /// The note of where each repository's main branch stands, one for the workspace.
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
    /// several intents and none chosen still finds the session files.
    pub fn state_dir_of_root(root: &Path) -> Option<PathBuf> {
        let config: Config =
            toml::from_str(&fs::read_to_string(layout::config_file(root)).ok()?).ok()?;
        if config.project_id.is_empty() {
            return None;
        }
        Some(layout::state_base()?.0.join(&config.project_id))
    }
    pub fn key_path(&self) -> PathBuf {
        crate::key::file(&self.state_dir())
    }
    pub fn head_path(&self) -> PathBuf {
        self.layout.head_file(&self.state_dir())
    }
    pub fn tokens_path(&self) -> PathBuf {
        self.layout.tokens_file(&self.state_dir())
    }
    /// A file of the intent in hand in the state folder: the flat first intent keeps it in the folder
    /// itself, every other intent in its own folder below it, so two intents never share one.
    pub fn intent_state_file(&self, name: &str) -> PathBuf {
        self.layout.intent_state(&self.state_dir()).join(name)
    }
    pub fn programs_path(&self) -> PathBuf {
        self.layout.programs_file(&self.state_dir())
    }
    pub fn read_key(&self) -> Option<String> {
        crate::key::read(&self.state_dir(), &self.root)
    }
    /// Create the state folder (owner only) and, where the machine has no key, the key file. Returns true if a
    /// key was made.
    pub fn ensure_state(&self) -> R<bool> {
        let dir = self.state_dir();
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        crate::key::make(&dir, &self.root)
    }
    /// The folder of the working copies of the intent in hand.
    pub fn work_dir(&self) -> PathBuf {
        self.layout.work_dir()
    }
    /// The one folder of every working copy, which the guard and the sandbox know.
    pub fn work_root(&self) -> PathBuf {
        layout::work_root(&self.root)
    }
    pub fn pages_dir(&self) -> PathBuf {
        self.layout.pages_dir()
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

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}
