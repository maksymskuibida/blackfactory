//! The command `bf unit owns [<unit>] <path>` (R-48): whether a path is inside the recommended file
//! list of a unit or of a checkpoint's open fix, and which entry matches. Outside refuses nothing: a
//! change outside the list is shown to the reviewer and needs its reason in the report (D-115).

use crate::events;
use crate::plan;
use crate::refusal::{refuse_owned, Fail, R};
use crate::store::Project;
use crate::strings::t;
use crate::{scope, util};
use serde_json::{json, Value};

fn no(what: String, because: String, step: String) -> Fail {
    refuse_owned(
        what,
        because,
        vec![step],
        t("briefs_roles.owns.worked", &[]),
    )
}

/// The whole recommended list of `subject`: a unit's files and grants, or the open fix's files and
/// test folders of a checkpoint.
fn list_of(p: &Project, subject: &str) -> R<Vec<String>> {
    let what = t("briefs_roles.owns.what", &[("subject", subject)]);
    let st = events::replay(p)?;
    let pl = plan::load(p)?;
    if subject.starts_with("K-") {
        let Some(f) = st.ck_fix.as_ref().filter(|f| f.checkpoint == subject) else {
            return Err(no(
                what,
                t("briefs_roles.owns.no_fix", &[("subject", subject)]),
                t("briefs_roles.owns.step_subject", &[]),
            ));
        };
        let lv = crate::ckfix::live(p, &pl, &st, f);
        let mut v = lv.allowed;
        v.extend(lv.test_dirs);
        return Ok(v);
    }
    let Some(u) = pl.unit(subject) else {
        return Err(no(
            what,
            t("briefs_roles.owns.no_unit", &[("subject", subject)]),
            t("briefs_roles.owns.step_subject", &[]),
        ));
    };
    Ok(scope::unit_files(&st, u))
}

/// Answer for one path. `subject` is the unit or checkpoint named, or the working copy the command
/// runs in.
pub fn owns(p: &Project, subject: Option<&str>, raw: &str) -> R<Value> {
    let subject = match subject {
        Some(x) => x.to_string(),
        None => match crate::cli::real_zone(p) {
            Some((_, id)) => id,
            None => {
                return Err(no(
                    t("briefs_roles.owns.what", &[("subject", "")]),
                    t("briefs_roles.owns.no_subject", &[]),
                    t("briefs_roles.owns.step_subject", &[]),
                ))
            }
        },
    };
    let Some(path) = scope::normalize_path(raw) else {
        return Err(no(
            t("briefs_roles.owns.what", &[("subject", &subject)]),
            t("briefs_roles.owns.bad_path", &[("path", raw)]),
            t("briefs_roles.owns.step_path", &[]),
        ));
    };
    let list = list_of(p, &subject)?;
    let hit = list.iter().find(|f| util::path_matches(f, &path));
    let line = match hit {
        Some(f) => t(
            "briefs_roles.owns.inside",
            &[("subject", &subject), ("path", &path), ("pattern", f)],
        ),
        None => t(
            "briefs_roles.owns.outside",
            &[("subject", &subject), ("path", &path)],
        ),
    };
    Ok(json!({
        "subject": subject, "path": path, "inside": hit.is_some(),
        "pattern": hit, "line": line,
    }))
}
