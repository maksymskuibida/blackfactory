//! The rules of the space of the intent in hand, as a session reads them: the accepted text of the space's rule file,
//! and never the file as it stands. A session that works on no intent has none, and an archived space gives none.

use crate::remote::own::SPACE_RULES;
use crate::rulefiles::{quick, stands, watch};
use crate::statecache::Cx;
use crate::strings::t;

/// The space whose rules hold for the intent in hand. A log that cannot be read says of no space that it is archived.
pub fn space_of(cx: &mut Cx) -> Option<String> {
    let p = cx.project();
    let space = p.layout.has_intent().then(|| p.space().to_string())?;
    let is_archived = cx
        .registry()
        .is_ok_and(|r| r.spaces.get(&space).is_some_and(|s| s.archived));
    (!is_archived).then_some(space)
}

/// The accepted rules of that space, below a heading and the line that says how they stand to the other rules.
pub fn text(cx: &mut Cx) -> Option<String> {
    let p = cx.project().clone();
    let p = &p;
    let q = quick::fresh(p)
        .ok()
        .or_else(|| quick::read(&quick::dir(p)))?;
    let path = format!("{}factory/spaces/{}/{SPACE_RULES}", q.prefix, p.space());
    let rules = q.accepted(&path)?;
    if watch::stands_for_other(Some(&rules)) || !stands::has_a_rule(&rules) {
        return None;
    }
    let space = space_of(cx)?;
    let head = t("rulefiles.space.heading", &[("space", &space)]);
    // A machine without the key cannot tell whether the human accepted what the log says they did.
    let whose = match crate::reader::is_reader(p) {
        true => t("rulefiles.space.unchecked", &[]),
        false => t("rulefiles.space.accepted", &[]),
    };
    let order = t("rulefiles.space.order", &[]);
    Some(format!("{head}\n\n{whose} {order}\n\n{}", rules.trim()))
}
