//! The branch that carries the state: which it is, and where that is written down.

use super::beside::Beside;
use crate::events::Place;
use crate::refusal::{from_key, R};
use crate::remote::Factory;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{events, util};
use std::fs;

/// The state branch, whether this sync is the one that names it, and what is checked out when that is another one. A
/// machine with the key carries the lines of the logs from there, to the branch that a sealed line names or that none
/// contradicts.
pub(super) fn branch_to_carry(f: &Factory, key: bool) -> R<(String, bool, Option<Beside>)> {
    let named = f.state_branch();
    if let Some(name) = named
        .as_deref()
        .filter(|n| !crate::remote::is_branch_name(f, n))
    {
        return Err(from_key("sync.refuse.branch_name", &[("name", name)]));
    }
    match (f.current_branch()?, named) {
        (Some(now), Some(state)) if now == state => Ok((state, false, None)),
        (Some(now), None) => Ok((now, true, None)),
        (now, Some(state)) => {
            let at = now.unwrap_or_else(|| t("sync.detached", &[]));
            let sealed = crate::remote::witness::recorded_branch(f.p)?;
            if key && sealed.is_none_or(|sealed| sealed == state) {
                let beside = Beside {
                    state: state.clone(),
                    now: at,
                };
                return Ok((state, false, Some(beside)));
            }
            let way = crate::remote::leave::way(f, &state, false)?;
            let left = match way.left.is_empty() {
                true => String::new(),
                false => format!(" {}", way.left),
            };
            Err(from_key(
                "sync.refuse.other_branch",
                &[
                    ("state", &state),
                    ("now", &at),
                    ("command", &way.command),
                    ("left", &left),
                ],
            ))
        }
        (None, None) => {
            let way = crate::remote::leave::on_no_branch(f.p)?;
            let left = match way.left.is_empty() {
                true => String::new(),
                false => format!(" {}", way.left),
            };
            Err(from_key("sync.refuse.detached", &[("left", &left)]))
        }
    }
}

/// How many commits a "no" names before it counts the rest.
const NAMED_COMMITS: usize = 20;

/// The commits that a first push of the branch would publish, in words: those that no branch of a remote holds, the newest
/// first.
pub(super) fn not_on_a_remote(f: &Factory, branch: &str) -> R<String> {
    let local = format!("refs/heads/{branch}");
    if f.commit_of(&local)?.is_none() {
        return Ok(t("sync.commits.none", &[]));
    }
    let all = f.must(&["log", "--format=%h %s", &local, "--not", "--remotes", "--"])?;
    let all: Vec<&str> = all.lines().collect();
    let named = all[..all.len().min(NAMED_COMMITS)].join("; ");
    Ok(match all.len() {
        0 => t("sync.commits.none", &[]),
        n if n > NAMED_COMMITS => {
            let more = (n - NAMED_COMMITS).to_string();
            t("sync.commits.more", &[("commits", &named), ("n", &more)])
        }
        _ => named,
    })
}

/// Write the state branch into the factory's configuration file, leaving the rest of it as it is.
pub(super) fn name_state_branch(p: &Project, branch: &str) -> R<()> {
    let file = layout::config_file(&p.root);
    let text = fs::read_to_string(&file)?;
    let line = format!(
        "state_branch = {}\n",
        toml::Value::String(branch.to_string())
    );
    let mut before = String::new();
    let mut after = String::new();
    let mut in_table = false;
    for l in text.lines() {
        in_table |= l.trim_start().starts_with('[');
        if !in_table && l.trim_start().starts_with("state_branch") {
            continue;
        }
        let out = if in_table { &mut after } else { &mut before };
        out.push_str(l);
        out.push('\n');
    }
    let whole = format!("{before}{line}{after}");
    util::atomic_write(&file, whole.as_bytes())?;
    Ok(())
}

/// Write down which branch carries the state, when the log does not say it yet or names another one. A new machine holds
/// the configuration to that line. A log that does not verify gets none: the sync says "no" to it.
pub(super) fn record_branch(p: &Project, branch: &str) -> R<()> {
    if crate::reader::is_reader(p) {
        return Ok(());
    }
    let known = crate::remote::witness::recorded_branch(p)?;
    if known.as_deref() == Some(branch) || crate::upkeep::take::workspace_problem(p)?.is_some() {
        return Ok(());
    }
    let line = (
        events::STATE_BRANCH.to_string(),
        serde_json::json!({"branch": branch}),
    );
    crate::context::record::append_many_at(p, Place::Workspace, vec![line]).map(|_| ())
}
