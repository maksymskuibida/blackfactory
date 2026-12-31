//! What this machine has and the remote lacks, and the other way round as of the last fetch. It only
//! reads: no network call, no commit, nothing moved. `bf sync --check`, the line of the checklist and the
//! notice before a session on another machine all come from here.

use super::any_remote;
use super::own::{Kind, Own};
use super::{waiting, Factory, Upstream};
use crate::refusal::R;
use crate::store::{layout, Project};
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::UNIX_EPOCH;

/// A git call over the factory's own paths: the words, then `--` and the paths, each taken as written.
pub(super) fn over<'a>(words: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    let mut args = vec!["--literal-pathspecs"];
    args.extend_from_slice(words);
    args.push("--");
    args.extend(paths.iter().map(String::as_str));
    args
}

/// Whether git ignores the factory's configuration, and so the factory as a whole. A file git already holds
/// is not ignored, whatever the rules say.
pub(super) fn config_ignored(f: &Factory) -> R<bool> {
    let file = layout::config_file(&f.p.root);
    let file = file.to_string_lossy();
    let setting = f.ignore_setting()?;
    let mut args: Vec<&str> = setting.iter().map(String::as_str).collect();
    args.extend(["check-ignore", "--quiet", &file]);
    Ok(f.git(&args)?.ok)
}

/// The own files git does not hold yet. One that git is told to ignore is never carried: a project may keep
/// its factory private that way.
fn untracked(f: &Factory, own: &Own, words: &[&str]) -> R<Vec<String>> {
    let mut args = vec!["ls-files", "-z", "--others", "--exclude-standard"];
    args.extend_from_slice(words);
    let (setting, roots) = (f.ignore_setting()?, own.roots());
    let mut all: Vec<&str> = setting.iter().map(String::as_str).collect();
    all.extend(over(&args, &roots));
    Ok(f.list(&all)?
        .into_iter()
        .filter(|p| own.kind(p).is_some())
        .collect())
}

/// The own files that git ignores, so that they are not carried.
pub(super) fn ignored(f: &Factory, own: &Own) -> R<Vec<String>> {
    untracked(f, own, &["--ignored"])
}

/// The factory's own files that git holds.
pub(super) fn held(f: &Factory, own: &Own) -> R<Vec<String>> {
    f.list(&over(&["ls-files", "-z", "--cached"], &own.roots()))
}

/// The factory's own files that differ from the last commit: changed, added or deleted.
pub(super) fn uncommitted(f: &Factory, own: &Own) -> R<BTreeMap<String, Kind>> {
    let changed = if f.commit_of("HEAD")?.is_some() {
        f.list(&over(
            &["diff", "--name-only", "-z", "--no-renames", "HEAD"],
            &own.roots(),
        ))?
    } else {
        held(f, own)?
    };
    Ok(changed
        .into_iter()
        .chain(untracked(f, own, &[])?)
        .filter_map(|p| own.kind(&p).map(|k| (p, k)))
        .collect())
}

/// The changes without the rule files that a sync leaves out, because no line accepts their text. One that it carries
/// a part of stays.
fn carried(p: &Project, mut changes: BTreeMap<String, Kind>) -> R<BTreeMap<String, Kind>> {
    let held = crate::rulefiles::carry::held(p, changes.keys())?;
    let part = crate::rulefiles::carry::part(p)?.map(|(path, _)| path);
    changes.retain(|path, _| !held.contains(path) || part.as_ref() == Some(path));
    Ok(changes)
}

/// The comparison, as of the last fetch.
#[derive(Clone, Debug, Default)]
pub struct Behind {
    /// The state branch, or the branch checked out before one is named.
    pub branch: String,
    pub remote: String,
    pub upstream: Option<Upstream>,
    /// The factory's own files that are not committed.
    pub uncommitted: BTreeMap<String, Kind>,
    /// The commits not pushed, each as its short hash and subject.
    pub unpushed: Vec<String>,
    /// The files those commits change. With no upstream, the factory's own files.
    pub unpushed_files: BTreeSet<String>,
    /// Those of them that are the factory's own: the ones a sync is there to carry.
    pub unpushed_own: BTreeSet<String>,
    /// Git ignores the factory, so that a sync carries nothing.
    pub private: bool,
    /// The commits only the remote has.
    pub remote_only: Vec<String>,
    /// The files those change.
    pub remote_only_files: BTreeSet<String>,
    /// When the last fetch was, in seconds since 1970.
    pub fetched: Option<u64>,
    /// The waiting branches of the remote that a sync has not taken in yet, as of that fetch.
    pub waiting: Vec<String>,
}

impl Behind {
    /// The factory's own files this machine has something of that the remote lacks and a sync would carry.
    pub fn files(&self) -> BTreeSet<&str> {
        if self.private {
            return BTreeSet::new();
        }
        self.uncommitted
            .keys()
            .chain(self.unpushed_own.iter())
            .map(String::as_str)
            .collect()
    }

    /// Whether the remote lacks anything of this machine.
    pub fn lacks(&self) -> bool {
        !self.uncommitted.is_empty() || !self.unpushed.is_empty() || !self.unpushed_files.is_empty()
    }
}

fn last_fetch(f: &Factory) -> R<Option<u64>> {
    let path = f.must(&["rev-parse", "--git-path", "FETCH_HEAD"])?;
    Ok(fs::metadata(f.top.join(path))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs()))
}

/// When this machine last heard of the others, as a sentence. Empty for a factory with no remote, which no other machine shares.
pub fn as_of(p: &Project) -> String {
    let found = || -> R<Option<Option<u64>>> {
        let Some(f) = Factory::open(p)? else {
            return Ok(None);
        };
        Ok(match any_remote(&f)? {
            Some(_) => Some(last_fetch(&f)?),
            None => None,
        })
    };
    match found().ok().flatten() {
        None => String::new(),
        Some(None) => t("sync.as_of.never", &[]),
        Some(Some(at)) => t("sync.as_of", &[("at", &crate::util::rfc3339(at))]),
    }
}

/// Compare, or `None` when there is nothing to compare with: no repository, no remote, or no branch to
/// take.
pub fn compare(p: &Project) -> R<Option<Behind>> {
    compare_at(p, None)
}

/// The same with the remote that a sync would take, where the clone does not say which one it is.
pub fn compare_at(p: &Project, remote: Option<&str>) -> R<Option<Behind>> {
    let _settled = crate::gitx::settled_for_one_look();
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let branch = match f.state_branch() {
        Some(b) => b,
        None => match f.current_branch()? {
            Some(b) => b,
            None => return Ok(None),
        },
    };
    // From another branch only the lines of the logs are carried, on a machine with the key.
    let now = f.current_branch()?;
    let key = f.state_branch().is_some() && crate::reader::holds_key(p);
    let mut beside = key && now.as_ref().is_some_and(|now| *now != branch);
    let upstream = match beside || now.is_none() || remote.is_some() {
        true => super::sync::upstream(&f, &branch, remote)?,
        false => f.upstream(&branch)?,
    };
    let remote = match &upstream {
        Some(u) => u.remote.clone(),
        None => match any_remote(&f)? {
            Some(r) => r,
            None => return Ok(None),
        },
    };
    let own = Own::read(&f)?;
    let mut out = Behind {
        uncommitted: carried(p, uncommitted(&f, &own)?)?,
        fetched: last_fetch(&f)?,
        private: config_ignored(&f)?,
        upstream: upstream.clone(),
        remote,
        ..Behind::default()
    };
    let mut local = format!("refs/heads/{branch}");
    out.branch = branch;
    let tracked = match &upstream {
        Some(u) => f.commit_of(&u.tracking)?.map(|_| u.tracking.clone()),
        None => None,
    };
    let Some(there) = tracked else {
        out.unpushed_files = held(&f, &own)?
            .into_iter()
            .filter(|p| own.kind(p).is_some())
            .collect();
        out.unpushed_own = out.unpushed_files.clone();
        return Ok(Some(out));
    };
    if key && now.is_none() {
        use super::sync::attach::{is_apart, not_carried};
        beside = is_apart(&f, &there)? || !not_carried(&f, &own, &there)?.is_empty();
    }
    if let Some(up) = &upstream {
        out.waiting = waiting::still(&f, up, &there)?
            .into_iter()
            .map(|b| b.name)
            .collect();
    }
    if beside {
        // One that git ignores stays here, and the sync says so.
        let stay = ignored(&f, &own)?;
        let mut logs = super::sync::beside::unsent(&f, &there)?;
        logs.retain(|path| !stay.contains(path));
        out.uncommitted = logs.into_iter().map(|path| (path, Kind::Log)).collect();
    }
    // Without a branch the head counts, unless the state branch of this clone has commits that it lacks.
    if now.is_none() {
        let is_in = match f.commit_of(&local)? {
            Some(here) => f.holds("HEAD", &here)?,
            None => true,
        };
        if is_in {
            local = "HEAD".to_string();
        }
    }
    if f.commit_of(&local)?.is_none() {
        return Ok(Some(out));
    }
    let log = |range: &str| -> R<Vec<String>> {
        Ok(f.must(&["log", "--format=%h %s", range])?
            .lines()
            .map(str::to_string)
            .collect())
    };
    let changed = |range: &str| -> R<BTreeSet<String>> {
        Ok(
            f.list(&["diff", "--name-only", "-z", "--no-renames", range])?
                .into_iter()
                .collect(),
        )
    };
    out.unpushed = log(&format!("{there}..{local}"))?;
    out.remote_only = log(&format!("{local}..{there}"))?;
    // From where the two lines meet, when they do: each side's own changes.
    let dots = if f.git(&["merge-base", &local, &there])?.ok {
        "..."
    } else {
        ".."
    };
    out.unpushed_files = changed(&format!("{there}{dots}{local}"))?;
    out.unpushed_own = out
        .unpushed_files
        .iter()
        .filter(|p| own.kind(p).is_some())
        .cloned()
        .collect();
    out.remote_only_files = changed(&format!("{local}{dots}{there}"))?;
    Ok(Some(out))
}

/// Whether a sync has anything to send: the remote lacks something of this machine, and its waiting branch does not
/// hold it either.
pub fn to_send(p: &Project) -> R<bool> {
    let _settled = crate::gitx::settled();
    let Some(b) = compare(p)? else {
        // Nothing to compare with: the sync says what is missing.
        return Ok(true);
    };
    if b.private {
        return Ok(false);
    }
    let Some(up) = b
        .upstream
        .as_ref()
        .filter(|_| b.uncommitted.is_empty() && b.lacks())
    else {
        return Ok(b.lacks());
    };
    let Some(f) = Factory::open(p)? else {
        return Ok(true);
    };
    let head = f.commit_of(&format!("refs/heads/{}", b.branch))?;
    Ok(match head {
        Some(head) => !waiting::holds(&f, up, &head)?,
        None => true,
    })
}

/// How many of the factory's own files this machine has something of that the remote lacks, for the
/// checklist. A project that never ran a sync names no state branch and gets no line. What cannot be found
/// out is none.
pub fn not_sent(p: &Project) -> usize {
    if p.config.state_branch.trim().is_empty() {
        return 0;
    }
    compare(p).ok().flatten().map_or(0, |b| b.files().len())
}
