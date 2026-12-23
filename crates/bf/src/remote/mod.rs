//! The factory's state on the remote: which files are the factory's own, what of them this machine has and
//! the remote lacks, and the sync that carries them. The engine opens no connection of its own; it calls
//! git, and only `bf sync` reaches the remote.
//!
//! - [`own`] is the one list of the factory's own files. The engine commits nothing else.
//! - [`sync`] commits them, fetches, puts the local commits on top of the remote's and pushes.
//! - [`join`] puts the lines of a log that both sides wrote in one order, with the help of [`numbers`], the table of
//!   what in a line names another one.
//! - `sync::beside` carries the lines of the logs while another branch is checked out.
//! - [`waiting`] is the way of a machine that may not push to the state branch.
//! - [`compare`] reads the difference without the network, for `bf sync --check`, the checklist and the
//!   notice.
//! - `taken` tells whether the human took a log that no longer begins with what it held.
//! - [`witness`] tells from the history of the remote's state branch whether a log was cut.
//! - [`leave`] is the way off a branch: what stays behind on it, and the commands that work in this clone.
//! - [`notice`] is what is said before a tool call that starts a session on another machine, and before the
//!   first push of the factory's state to a remote.

pub mod compare;
pub mod join;
pub mod leave;
pub mod notice;
pub mod numbers;
pub mod own;
pub mod sessions;
pub mod sync;
mod taken;
pub mod waiting;
pub mod witness;

use crate::gitx::{self, How, Out};
use crate::refusal::{err, R};
use crate::store::Project;
use std::fs;
use std::path::PathBuf;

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
        let args = ["config", "--path", "--get", "core.excludesFile"];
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

    /// The text of a file in a commit, or `None` when the commit holds no such file.
    pub fn blob(&self, commit: &str, path: &str) -> R<Option<String>> {
        let spec = format!("{commit}:{path}");
        let o = self.git(&["cat-file", "blob", &spec])?;
        Ok(o.ok.then_some(o.stdout))
    }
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

/// What a printed command does before it writes over the file at `path`: a copy of it goes into git's own folder, under a
/// name that its text makes. Gives the command and the place of the copy, both as they are shown.
pub fn copy_first(f: &Factory, path: &str) -> R<(String, String)> {
    let file = f.top.join(path);
    let hash = crate::util::sha256_hex(&fs::read(&file)?);
    let last = path.rsplit('/').next().unwrap_or(path);
    let git = PathBuf::from(f.must(&["rev-parse", "--absolute-git-dir"])?);
    let copy = shown_dir(&git.join(format!("bf-kept-{}-{last}", &hash[..8])));
    Ok((format!("cp -- {} {copy}", shown_dir(&file)), copy))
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
