//! The repository that holds the factory: the git calls of the sync, what a branch tracks, and how a path or a name is
//! shown in a command.

use crate::gitx::{self, How, Out};
use crate::refusal::{err, R};
use crate::store::Project;
use std::fs;
use std::path::{Path, PathBuf};

/// The first part of the name of a branch that waits, for a machine that may not push to the state branch.
pub const WAITING_FOLDER: &str = "bf-waiting";

/// The factory's repository: the workspace repository, or the project's repository where the factory lives
/// inside it. Every git command of the sync runs at its top, in the main checkout.
pub struct Factory<'a> {
    pub p: &'a Project,
    pub top: PathBuf,
    /// The factory's folder below the top, with a closing `/`, or empty when they are the same.
    pub prefix: String,
}

/// What a branch tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub remote: String,
    /// The branch on the remote, as `refs/heads/<name>`.
    pub merge: String,
    /// Where a fetch keeps it, as `refs/remotes/<remote>/<name>`.
    pub tracking: String,
}

impl Upstream {
    /// `<remote>/<name>`, as git says it.
    pub fn short(&self) -> &str {
        self.tracking.trim_start_matches("refs/remotes/")
    }
}

impl<'a> Factory<'a> {
    /// The repository that holds the factory, or `None` when the folder is in none.
    pub fn open(p: &'a Project) -> R<Option<Factory<'a>>> {
        let out = gitx::run_how(&p.root, &["rev-parse", "--show-toplevel"], How::default())?;
        if !out.ok || out.stdout.is_empty() {
            return Ok(None);
        }
        let top = fs::canonicalize(&out.stdout)?;
        let root = fs::canonicalize(&p.root)?;
        let prefix = match root.strip_prefix(&top) {
            Ok(rel) if rel.as_os_str().is_empty() => String::new(),
            Ok(rel) => format!("{}/", rel.to_string_lossy()),
            Err(_) => return Ok(None),
        };
        Ok(Some(Factory { p, top, prefix }))
    }

    /// A git call that only reads, or writes git's own files.
    pub fn git(&self, args: &[&str]) -> R<Out> {
        gitx::run_how(&self.top, args, How::default())
    }

    /// A git call that may write the files of the working tree, `factory/` included.
    pub fn git_tree(&self, args: &[&str]) -> R<Out> {
        let how = How {
            writes_factory: true,
            ..How::default()
        };
        gitx::run_how(&self.top, args, how)
    }

    /// A git call that reaches the remote.
    pub fn git_remote(&self, args: &[&str]) -> R<Out> {
        let how = How {
            remote: true,
            ..How::default()
        };
        gitx::run_how(&self.top, args, how)
    }

    /// The setting that names the person's own ignore file, as words to put before a git command. The other git calls
    /// read no settings of the person, and what git ignores for them is never carried.
    pub fn ignore_setting(&self) -> R<Vec<String>> {
        // Only a call with the person's settings can tell. It reaches no remote.
        let args = gitx::IGNORE_FILE;
        let o = self.git_remote(&args)?;
        if o.ok {
            return Ok(vec!["-c".into(), format!("core.excludesFile={}", o.stdout)]);
        }
        // No such setting is an answer without a word. Settings that cannot be read are none.
        if o.stderr.is_empty() {
            return Ok(Vec::new());
        }
        Err(err(crate::strings::t(
            "sync.git_failed",
            &[("args", &args.join(" ")), ("why", &o.stderr)],
        )))
    }

    /// The output of a git call that must succeed.
    pub fn must(&self, args: &[&str]) -> R<String> {
        let o = self.git(args)?;
        if o.ok {
            Ok(o.stdout)
        } else {
            Err(err(crate::strings::t(
                "sync.git_failed",
                &[("args", &args.join(" ")), ("why", &o.stderr)],
            )))
        }
    }

    /// The entries of a command that ends each with a NUL (`-z`).
    pub fn list(&self, args: &[&str]) -> R<Vec<String>> {
        Ok(self
            .must(args)?
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect())
    }

    /// The commit a name stands for, when there is one.
    pub fn commit_of(&self, name: &str) -> R<Option<String>> {
        let spec = format!("{name}^{{commit}}");
        let o = self.git(&["rev-parse", "--verify", "--quiet", &spec])?;
        Ok((o.ok && !o.stdout.is_empty()).then_some(o.stdout))
    }

    /// Whether the commit `old` is `new` or an ancestor of it.
    pub fn holds(&self, new: &str, old: &str) -> R<bool> {
        Ok(self.git(&["merge-base", "--is-ancestor", old, new])?.ok)
    }

    /// The branch checked out, or `None` on a detached head.
    pub fn current_branch(&self) -> R<Option<String>> {
        let o = self.git(&["symbolic-ref", "--short", "--quiet", "HEAD"])?;
        Ok((o.ok && !o.stdout.is_empty()).then_some(o.stdout))
    }

    /// The state branch the factory's configuration names, or `None` before the first sync.
    pub fn state_branch(&self) -> Option<String> {
        let name = self.p.config.state_branch.trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// The path of the configuration in the repository.
    pub fn config_path(&self) -> String {
        let file = crate::store::layout::config_file(&self.p.root);
        let below = file.strip_prefix(&self.p.root).unwrap_or(&file);
        format!("{}{}", self.prefix, below.to_string_lossy())
    }

    /// The state branch that the configuration of a commit names.
    pub fn state_branch_in(&self, commit: &str) -> R<Option<String>> {
        let text = self.blob(commit, &self.config_path())?.unwrap_or_default();
        let config: Option<toml::Value> = toml::from_str(&text).ok();
        let name = config.and_then(|c| Some(c.get("state_branch")?.as_str()?.trim().to_string()));
        Ok(name.filter(|name| !name.is_empty()))
    }

    /// The remote a branch tracks. A branch that tracks another local branch tracks no remote.
    pub fn upstream(&self, branch: &str) -> R<Option<Upstream>> {
        let get = |key: &str| -> R<String> {
            let name = format!("branch.{branch}.{key}");
            Ok(self.git(&["config", "--get", &name])?.stdout)
        };
        let (remote, merge) = (get("remote")?, get("merge")?);
        if remote.is_empty() || remote == "." || merge.is_empty() {
            return Ok(None);
        }
        let name = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
        let tracking = format!("refs/remotes/{remote}/{name}");
        Ok(Some(Upstream {
            remote,
            merge,
            tracking,
        }))
    }

    /// The same as [`Factory::blob`] with the blank space at its end. `object` is a commit with a path, or a blob.
    pub fn blob_whole(&self, object: &str) -> R<Option<String>> {
        let how = crate::gitx::How {
            whole: true,
            ..Default::default()
        };
        let o = crate::gitx::run_how(&self.top, &["cat-file", "blob", object], how)?;
        Ok(o.ok.then_some(o.stdout))
    }

    /// The bytes of a blob as they are.
    pub fn bytes_of(&self, id: &str) -> R<Vec<u8>> {
        let size = self.must(&["cat-file", "-s", id])?;
        let mut bytes = Vec::new();
        let args = ["cat-file", "blob", id];
        gitx::stream(&self.top, &args, String::new(), |out| {
            std::io::Read::read_to_end(out, &mut bytes).map(|_| ())
        })?;
        // How the call ended is not known, but how long the text is.
        match bytes.len().to_string() == size {
            true => Ok(bytes),
            false => Err(err(crate::strings::t(
                "sync.git_failed",
                &[("args", &args.join(" ")), ("why", "")],
            ))),
        }
    }

    /// The text of a file in a commit, or `None` when the commit holds no such file.
    pub fn blob(&self, commit: &str, path: &str) -> R<Option<String>> {
        let spec = format!("{commit}:{path}");
        let o = self.git(&["cat-file", "blob", &spec])?;
        Ok(o.ok.then_some(o.stdout))
    }
}

/// Whether the clone lacks older commits.
pub fn is_shallow(f: &Factory) -> R<bool> {
    Ok(f.must(&["rev-parse", "--is-shallow-repository"])? == "true")
}

/// The remotes of a repository by their names.
pub fn remotes(f: &Factory) -> R<Vec<String>> {
    let list = f.must(&["remote"])?;
    let names = list.lines().map(str::trim).filter(|l| !l.is_empty());
    Ok(names.map(str::to_string).collect())
}

/// The remote that what is printed may push a branch to: the one it tracks, or the only one there is. With several a fork may
/// be among them, and the name is left open.
pub fn pushed_to(f: &Factory, branch: &str) -> R<Option<String>> {
    if let Some(up) = f.upstream(branch)? {
        return Ok(Some(up.remote));
    }
    let mut names = remotes(f)?;
    Ok(names.pop().filter(|_| names.is_empty()))
}

/// The remote that is looked at when a branch tracks none yet. What sends to a remote asks when there are several.
pub fn any_remote(f: &Factory) -> R<Option<String>> {
    let mut names = remotes(f)?;
    Ok(match names.iter().any(|n| n == "origin") {
        true => Some("origin".to_string()),
        false if names.len() == 1 => names.pop(),
        false => None,
    })
}

/// The name of a branch, a remote or a ref in a command that is printed, quoted when it needs it. A name can come from a
/// file that nobody sealed, and git takes signs in it that a shell reads as words of its own.
pub fn shown_name(name: &str) -> String {
    shown_dir(name.as_ref())
}

/// Whether git takes this as the name of a branch. One that begins with a dash would be read as a setting.
pub fn is_branch_name(f: &Factory, name: &str) -> bool {
    let full = format!("refs/heads/{name}");
    !name.starts_with('-') && f.git(&["check-ref-format", &full]).is_ok_and(|o| o.ok)
}

/// How the name of a copy begins that a printed command makes in git's own folder.
pub const KEPT: &str = "bf-kept-";

/// What a printed command does before it writes over the file at `path`: a copy of it goes into git's own folder, under a
/// name that its text makes. A copy that is there already stays, and what stands
/// behind this runs only while the file is still what the copy holds. So a second run, new lines and a copy that was cut
/// short stop it, and nothing is written over. Gives the command and the place of the copy, both as they are shown.
pub fn copy_first(f: &Factory, path: &str) -> R<(String, String)> {
    let file = f.top.join(path);
    let hash = crate::util::sha256_hex(&fs::read(&file)?);
    let last = path.rsplit('/').next().unwrap_or(path);
    let git = PathBuf::from(f.must(&["rev-parse", "--absolute-git-dir"])?);
    let copy = shown_dir(&git.join(format!("{KEPT}{}-{last}", &hash[..8])));
    let file = shown_dir(&file);
    let keep = format!("{{ test -e {copy} || cp -- {file} {copy}; }} && cmp {file} {copy}");
    Ok((keep, copy))
}

/// The printed command `then`, which writes over the file at `path` or takes it away, behind a copy of the file when the
/// file holds anything that `held` lacks, or in another order. `held` is the text that a commit keeps.
pub fn behind_a_copy(f: &Factory, path: &str, held: Option<&str>, then: &str) -> String {
    let here = fs::read(f.top.join(path)).unwrap_or_default();
    // git gives the text of a commit without its last line break.
    let held = format!("{}\n", held.unwrap_or(""));
    if held.as_bytes().starts_with(&here) {
        return then.to_string();
    }
    match copy_first(f, path) {
        Ok((keep, _)) => [&keep, then].join(" && "),
        Err(_) => then.to_string(),
    }
}

/// A command for the person to type, with the folder quoted when it needs it.
pub fn shown_dir(dir: &std::path::Path) -> String {
    let s = dir.to_string_lossy();
    // A shell reads a `~` at the start as a home folder, and a name with nothing in it as no word.
    let plain = !s.is_empty()
        && !s.starts_with('~')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-~+".contains(c));
    if plain {
        s.into_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// The top of the repository that holds the project, git's folder of it, and the project's folder below it.
pub(crate) fn repository(root: &Path) -> Option<(PathBuf, PathBuf, String)> {
    let root = fs::canonicalize(root).ok()?;
    let top = root.ancestors().find(|d| d.join(".git").exists())?;
    let dot = top.join(".git");
    let git = match dot.is_dir() {
        true => dot,
        false => {
            let text = fs::read_to_string(&dot).ok()?;
            top.join(text.trim().strip_prefix("gitdir:")?.trim())
        }
    };
    let below = root.strip_prefix(top).ok()?.to_string_lossy().to_string();
    let prefix = match below.is_empty() {
        true => below,
        false => format!("{below}/"),
    };
    Some((top.to_path_buf(), git, prefix))
}

/// The project's folder below the top of its repository, with a closing `/`, or empty.
pub fn prefix_of(p: &Project) -> String {
    repository(&p.root).map(|r| r.2).unwrap_or_default()
}
