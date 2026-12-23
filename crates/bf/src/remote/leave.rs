//! The one way off a branch. Every text that sends somebody to the state branch prints this: which lines of the logs
//! stay behind on the branch that is left, and commands that work in this clone as it is now.

use super::compare::any_remote;
use super::{shown_dir, shown_name, witness, Factory};
use crate::events::rebuild::ranges;
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeSet;

/// How to get from here to a branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// The commands, joined with `&&`.
    pub command: String,
    /// What stays behind, or what this clone cannot tell yet, in whole sentences. Empty when nothing does.
    pub left: String,
}

impl Way {
    /// The sentences behind a reason that ends without a full stop, and then without one of their own.
    pub fn at_the_end(&self) -> String {
        match self.left.trim_end_matches('.') {
            "" => String::new(),
            text => format!(". {text}"),
        }
    }
}

/// The remote of a branch, and the ref that holds the remote's copy of it here.
fn remote_of(f: &Factory, branch: &str) -> R<Option<(String, String)>> {
    if let Some(up) = f.upstream(branch)? {
        return Ok(Some((up.remote, up.tracking)));
    }
    let remote = any_remote(f)?;
    Ok(remote.map(|r| {
        let tracking = format!("refs/remotes/{r}/{branch}");
        (r, tracking)
    }))
}

/// Whether a fetch from this remote brings the branch, so that git makes a local one of it by itself.
fn is_fetched(f: &Factory, remote: &str, branch: &str) -> R<bool> {
    let specs = f.git(&["config", "--get-all", &format!("remote.{remote}.fetch")])?;
    let from = |spec: &str| {
        let spec = spec.trim_start_matches('+');
        spec.split(':').next().unwrap_or("").to_string()
    };
    let named = format!("refs/heads/{branch}");
    Ok(specs.stdout.lines().any(|spec| {
        let from = from(spec);
        from == named || from == "refs/heads/*" || from == "refs/*"
    }))
}

/// The lines in words, each log with its numbers.
fn in_words(lines: Vec<(String, Vec<usize>)>) -> String {
    let one = |(log, numbers): (String, Vec<usize>)| {
        let lines = ranges(&numbers);
        t("leave.lines", &[("lines", &lines), ("log", &log)])
    };
    lines.into_iter().map(one).collect::<Vec<_>>().join("; ")
}

/// The way to `branch`. With `up_to_date` the branch here is brought up to the remote's too.
pub fn to(p: &Project, branch: &str, up_to_date: bool) -> R<Way> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Way::default());
    };
    way(&f, branch, up_to_date)
}

pub(super) fn way(f: &Factory, branch: &str, up_to_date: bool) -> R<Way> {
    let top = shown_dir(&f.top);
    let now = f.current_branch()?;
    let local = format!("refs/heads/{branch}");
    let has_local = f.commit_of(&local)?.is_some();
    let remote = remote_of(f, branch)?;
    let mut steps: Vec<String> = Vec::new();
    let step = |key: &str, more: &[(&str, &str)]| {
        let of = [("branch", branch)];
        let of: Vec<(&str, &str)> = of.into_iter().chain(more.iter().copied()).collect();
        t(key, &of)
    };
    // The names in a command are quoted, and those in a sentence are not.
    let run = |key: &str, more: &[(&str, &str)]| {
        let name = shown_name(branch);
        let of = [("top", top.as_str()), ("branch", &name)];
        let of: Vec<(&str, &str)> = of.into_iter().chain(more.iter().copied()).collect();
        t(key, &of)
    };
    let mut refs: Vec<String> = Vec::new();
    if has_local {
        refs.push(local.clone());
    }
    if let Some((remote, tracking)) = &remote {
        let has_tracking = f.commit_of(tracking)?.is_some();
        if has_tracking {
            refs.push(tracking.clone());
        }
        let remote_shown = shown_name(remote);
        let of = [("remote", remote_shown.as_str())];
        if !has_local && !is_fetched(f, remote, branch)? {
            steps.push(run("leave.command.name_it", &of));
        }
        if !has_local && !has_tracking {
            // Nothing here holds the branch, so nothing can say yet what stays behind. That is asked again after it.
            steps.push(run("leave.command.fetch", &of));
            return Ok(Way {
                command: steps.join(" && "),
                left: step("leave.unknown", &[]),
            });
        }
    }
    if now.as_deref() != Some(branch) {
        let lines = match refs.is_empty() {
            true => Vec::new(),
            false => witness::not_on(f, &refs)?,
        };
        let target = if has_local {
            Some(&local)
        } else {
            refs.first()
        };
        let blocked = match target {
            Some(target) => in_the_way(f, target)?,
            None => Vec::new(),
        };
        // Without a branch a commit is found by nobody once another one is checked out.
        let mut name = now.clone();
        if now.is_none() && (!lines.is_empty() || !blocked.is_empty()) {
            let commit = f.must(&["rev-parse", "--short", "HEAD"])?;
            let kept = t("leave.kept_name", &[("commit", &commit)]);
            steps.push(run("leave.command.keep", &[("name", &kept)]));
            name = Some(kept);
        }
        if !blocked.is_empty() {
            let files: Vec<String> = blocked.iter().map(|b| shown_dir(b.as_ref())).collect();
            steps.push(run("leave.command.commit", &[("files", &files.join(" "))]));
        }
        steps.push(run("leave.command.switch", &[]));
        let mut left = Vec::new();
        let name = name.unwrap_or_default();
        if !lines.is_empty() {
            let lines = in_words(lines);
            let of = [("lines", lines.as_str()), ("now", &name)];
            left.push(step("leave.left", &of));
        }
        if !blocked.is_empty() {
            let of = [("files", blocked.join(", ")), ("now", name)];
            let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
            left.push(step("leave.blocked", &of));
        }
        if let (true, Some((remote, _))) = (up_to_date, &remote) {
            steps.push(run(
                "leave.command.forward",
                &[("remote", &shown_name(remote))],
            ));
        }
        return Ok(Way {
            command: steps.join(" && "),
            left: left.join(" "),
        });
    }
    // It is checked out already. The command changes nothing then.
    let command = run("leave.command.switch", &[]);
    Ok(Way {
        command,
        left: String::new(),
    })
}

/// The files that a switch would write over: changed here, and another text on the other branch.
fn in_the_way(f: &Factory, target: &str) -> R<Vec<String>> {
    let names = |args: &[&str]| -> R<BTreeSet<String>> { Ok(f.list(args)?.into_iter().collect()) };
    let here = names(&["diff", "--name-only", "-z", "--no-renames", "HEAD"])?;
    let there = names(&["diff", "--name-only", "-z", "--no-renames", "HEAD", target])?;
    Ok(here.intersection(&there).cloned().collect())
}

/// No branch is checked out and none is named as the one of the state: the lines of the logs here that no branch holds. No
/// command is printed for them, because the next sync would take the branch it leads to for the state branch.
pub fn on_no_branch(p: &Project) -> R<Way> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Way::default());
    };
    let refs = f.must(&[
        "for-each-ref",
        "--format=%(refname)",
        "refs/heads/",
        "refs/remotes/",
    ])?;
    let refs: Vec<String> = refs.lines().map(str::to_string).collect();
    let lines = witness::not_on(&f, &refs)?;
    if lines.is_empty() {
        return Ok(Way::default());
    }
    Ok(Way {
        command: String::new(),
        left: t("leave.nowhere", &[("lines", &in_words(lines))]),
    })
}
