//! Two histories that share no commit: the one of the code, and the one of a state branch that a sync made by itself. That one
//! starts on [`first`], a commit with no file in it that is the same on every machine, so that two machines which begin
//! apart still meet there.

use super::own::Own;
use super::{Factory, Upstream};
use crate::gitx;
use crate::project::factory::is_shallow;
use crate::refusal::{from_key, Fail, R};
use crate::remote::{shown_dir, shown_name};
use crate::strings::t;

/// The branch that is made for the state where the first one takes no push or holds the code of a workspace.
pub(super) const OWN_BRANCH: &str = "factory-state";

/// The commit that a history of its own starts on. It is made in this clone, where nothing points at it yet.
pub(super) fn first(f: &Factory) -> R<String> {
    let tree = f.must(&["hash-object", "-w", "-t", "tree", "/dev/null"])?;
    let message = t("sync.commit.message", &[]);
    let made = gitx::commit_of_no_time(&f.top, &tree, &message)?;
    match made.ok {
        true => Ok(made.stdout),
        false => Err(from_key("sync.refuse.blocked", &[("why", &made.stderr)])),
    }
}

/// The newest commit that both hold. None when this clone knows of none.
pub(super) fn meet(f: &Factory, a: &str, b: &str) -> R<Option<String>> {
    let found = f.git(&["merge-base", a, b])?;
    Ok(found.ok.then(|| found.stdout.trim().to_string()))
}

/// Whether two commits share none. A shallow clone may only lack the ones that they share, so there it holds only for a
/// `tip` whose history starts on [`first`].
pub(super) fn are(f: &Factory, head: &str, tip: &str) -> R<bool> {
    if meet(f, head, tip)?.is_some() {
        return Ok(false);
    }
    Ok(!is_shallow(f)? || f.holds(tip, &first(f)?)?)
}

/// Whether the files of a workspace lie in a repository of their own. One that lists its own folder as a code repository has
/// the code there.
pub(super) fn is_workspace(f: &Factory) -> bool {
    f.p.workspace && !f.p.repos.iter().any(|r| r.path == f.top)
}

/// Whether a commit holds code: any file that is not the factory's. What a host puts into a new repository, a text about it
/// and its licence, is none.
pub(super) fn has_code(f: &Factory, own: &Own, commit: &str) -> R<bool> {
    let is_plain = |path: &str| {
        let name = path.to_ascii_uppercase();
        !name.contains('/') && (name.starts_with("README") || name.starts_with("LICENSE"))
    };
    let files = f.list(&["ls-tree", "-r", "-z", "--name-only", "--full-tree", commit])?;
    Ok(files
        .iter()
        .any(|path| own.is_product(path) && !is_plain(path)))
}

/// Whether a way from here to the state branch, the remote's `up`, would leave the code of a project folder: the head holds
/// code, and that branch is not the main one of the code.
pub(super) fn leaves_code(f: &Factory, up: &Upstream) -> R<bool> {
    let name = up.merge.trim_start_matches("refs/heads/");
    let first = format!("refs/remotes/{}/HEAD", up.remote);
    let first = f.git(&["symbolic-ref", "--quiet", &first])?.stdout;
    let is_main = name == f.p.config.main_branch || first == up.tracking;
    let now = f.current_branch()?;
    if is_main || is_workspace(f) || now.as_deref() == Some(name) {
        return Ok(false);
    }
    match f.commit_of("HEAD")? {
        // On no branch the head can stand on the state branch already.
        Some(head) if now.is_none() && f.holds(&up.tracking, &head)? => Ok(false),
        Some(head) => has_code(f, &Own::read(f)?, &head),
        None => Ok(false),
    }
}

/// The command that leads to the records and leaves the code where it is: a folder of its own beside this one, or a sync in it
/// where it is there already.
pub(super) fn beside_the_code(f: &Factory, up: &Upstream) -> String {
    let name = up.merge.trim_start_matches("refs/heads/");
    let mut dir = f.top.clone().into_os_string();
    dir.push("-records");
    let dir = std::path::PathBuf::from(dir);
    let of = [
        ("top", &*shown_dir(&f.top)),
        ("remote", &shown_name(&up.remote)),
        ("branch", &shown_name(name)),
        ("dir", &shown_dir(&dir)),
    ];
    let key = match dir.join(".git").exists() {
        true => "leave.command.in_records",
        false => "leave.command.records",
    };
    t(key, &of)
}

/// The "no" of a sync that would have to leave the code for the state branch.
pub(super) fn keeps_code(f: &Factory, up: &Upstream, now: &str) -> Fail {
    let state = up.merge.trim_start_matches("refs/heads/");
    let command = beside_the_code(f, up);
    let of = [("state", state), ("now", now), ("command", &command)];
    from_key("sync.refuse.keeps_code", &of)
}

/// Whether every path in the commits of `to`, but those that `not` holds, is one that a sync carries, or the ignore file.
pub(super) fn is_clean(f: &Factory, own: &Own, to: &str, not: Option<&str>) -> R<bool> {
    let mut words = vec!["-c", "log.showRoot=true", "log", "-m", "--format="];
    words.extend(["--name-only", "-z", "--no-renames", to]);
    words.extend(not.iter().flat_map(|not| ["--not", *not]));
    words.push("--");
    let paths = f.list(&words)?;
    // The commits stand apart by a line break.
    let mut paths = paths.iter().map(|path| path.trim_start_matches('\n'));
    Ok(paths.all(|path| path.is_empty() || own.is_carried(path)))
}

/// A name for a branch of the state that neither this clone nor the remote has, as of the last fetch.
pub(super) fn free_branch(f: &Factory, remote: &str) -> R<String> {
    let mut name = OWN_BRANCH.to_string();
    let mut n = 1;
    let is_there = |name: &str| -> R<bool> {
        let there = f.commit_of(&format!("refs/remotes/{remote}/{name}"))?;
        Ok(there.is_some() || f.commit_of(&format!("refs/heads/{name}"))?.is_some())
    };
    while is_there(&name)? {
        n += 1;
        name = format!("{OWN_BRANCH}-{n}");
    }
    Ok(name)
}

/// The "no" where the branch here and the remote's share no commit. Where that one holds records, a folder of its own goes on
/// with them. Else the state gets another branch. Nothing was brought in.
pub(super) fn refused(f: &Factory, up: &Upstream) -> R<Fail> {
    let there = match f.commit_of(&up.tracking)? {
        Some(there) => f.blob(&there, &f.config_path())?.is_some(),
        None => false,
    };
    let of = |command: &str| {
        let of = [("there", up.short()), ("command", command)];
        match there {
            true => from_key("sync.refuse.unrelated", &of),
            false => from_key("sync.refuse.unrelated_first", &of),
        }
    };
    Ok(match there {
        true => of(&beside_the_code(f, up)),
        false => of(&shown_name(&free_branch(f, &up.remote)?)),
    })
}
