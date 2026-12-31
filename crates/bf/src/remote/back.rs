//! The way back to the state branch from a text that is not about a sync. One stands behind it all the same, so it leads to no
//! commit that a sync may not send.

use super::leave::on_it::{lines_alone, Sends};
use super::leave::{is_private, upstream_of, way, Way};
use super::own::{Kind, Own};
use super::{apart, Factory};
use crate::log::lines::lacking;
use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;

/// The way to `branch` on a machine with the key, on which a sync stands behind it, at the latest at the end of the turn.
pub fn to(p: &Project, branch: &str) -> R<Way> {
    let Some(f) = &Factory::open(p)? else {
        return Ok(Way::default());
    };
    let Some(up) = upstream_of(f, branch)? else {
        // With several remotes the next sync asks which one it is, before it sends anything.
        return way(f, branch, None);
    };
    let own = Own::read(f)?;
    let carried = |path: &str| own.kind(path).is_some();
    if f.current_branch()?.as_deref() == Some(branch) {
        let sends = Sends {
            branch,
            up: &up,
            carried: &carried,
        };
        return sends.without(f, &[]);
    }
    if apart::leaves_code(f, &up)? {
        return Ok(Way {
            command: apart::beside_the_code(f, &up),
            left: t("leave.records", &[("branch", branch)]),
        });
    }
    let here = f.commit_of(&format!("refs/heads/{branch}"))?;
    if let (Some(here), Some(there)) = (&here, &f.commit_of(&up.tracking)?) {
        if is_private(f, there, here, &carried)? && has_lines(f, &own, here, there)? {
            return lines_alone(f, branch, here, there);
        }
    }
    way(f, branch, Some(&carried))
}

/// Whether a log of the commit `here` has a line that the one of `there` lacks.
fn has_lines(f: &Factory, own: &Own, here: &str, there: &str) -> R<bool> {
    let args = ["diff", "--name-only", "-z", "--no-renames", there, here];
    for path in f.list(&args)? {
        let is_log = own.kind(&path) == Some(Kind::Log);
        if is_log
            && lacking(
                f.blob(there, &path)?.as_deref(),
                f.blob(here, &path)?.as_deref(),
            ) > 0
        {
            return Ok(true);
        }
    }
    Ok(false)
}
