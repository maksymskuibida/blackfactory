//! The branch that carries the state: which it is, and where that is written down.

use super::beside::Beside;
use super::choose::{self, Choice};
use crate::events::Place;
use crate::refusal::{from_key, R};
use crate::remote::own::{Kind, Own};
use crate::remote::{apart, Factory};
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{events, util};
use std::fs;

/// The state branch that the configuration names, and what is checked out when that is another one. A machine with the key
/// carries the lines of the logs from there, to the branch that a sealed line names or that none contradicts. Where no
/// branch is checked out, each machine uses the state branch or says why not. `choice` is what a sync found by itself.
pub(super) fn branch_to_carry(
    f: &Factory,
    key: bool,
    choice: Option<&Choice>,
) -> R<(String, Option<Beside>)> {
    let state = f.state_branch().unwrap_or_default();
    if !crate::remote::is_branch_name(f, &state) {
        return Err(from_key("sync.refuse.branch_name", &[("name", &state)]));
    }
    let now = f.current_branch()?;
    if now.as_ref() == Some(&state) {
        return Ok((state, None));
    }
    // Without a branch the state branch may only have to be checked out here, also without the key.
    let remote = choice.map(|c| c.remote.as_str());
    let on_none = now.is_none() && choose::upstream(f, &state, remote)?.is_some();
    let at = now.unwrap_or_else(|| t("sync.detached", &[]));
    let sealed = crate::remote::witness::recorded_branch(f.p)?;
    let is_asked_for = choice.is_some_and(|c| c.is_asked_for);
    if (key || on_none) && (is_asked_for || sealed.is_none_or(|sealed| sealed == state)) {
        let beside = Beside {
            state: state.clone(),
            now: at,
            on_none,
        };
        return Ok((state, Some(beside)));
    }
    if let Some(up) = choose::upstream(f, &state, remote)? {
        if f.commit_of(&up.tracking)?.is_some() && apart::leaves_code(f, &up)? {
            return Err(apart::keeps_code(f, &up, &at));
        }
    }
    let own = Own::read(f)?;
    let carried = |path: &str| own.kind(path).is_some_and(|k| key || k != Kind::Log);
    let way = crate::remote::leave::way(f, &state, Some(&carried))?;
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

/// Write the state branch into the factory's configuration file, leaving the rest of it as it is. `picked`: somebody named it.
pub(super) fn name_state_branch(p: &Project, branch: &str, picked: bool) -> R<()> {
    let file = layout::config_file(&p.root);
    let whole = with_name(&fs::read_to_string(&file)?, branch, picked);
    util::atomic_write(&file, whole.as_bytes())?;
    Ok(())
}

/// Whether the text of a configuration names this branch as one that somebody picked.
pub(super) fn is_picked_in(text: &str, branch: &str) -> bool {
    let config: crate::policy::Config = toml::from_str(text).unwrap_or_default();
    config.state_picked && config.state_branch.trim() == branch
}

/// The text of a configuration with this name in it. That a branch was picked stays with it.
pub(super) fn with_name(text: &str, branch: &str, picked: bool) -> String {
    let picked = picked || is_picked_in(text, branch);
    let name = toml::Value::String(branch.to_string());
    let mut lines = format!("state_branch = {name}\n");
    if picked {
        lines += "state_picked = true\n";
    }
    let mut before = String::new();
    let mut after = String::new();
    let mut in_table = false;
    for l in text.lines() {
        in_table |= l.trim_start().starts_with('[');
        let key = l.split('=').next().unwrap_or_default().trim();
        if !in_table && ["state_branch", "state_picked"].contains(&key) {
            continue;
        }
        let out = if in_table { &mut after } else { &mut before };
        out.push_str(l);
        out.push('\n');
    }
    format!("{before}{lines}{after}")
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
