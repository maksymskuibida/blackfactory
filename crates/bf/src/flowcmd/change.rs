//! `bf change file` of the one flow: whoever files an open change says how to take it back and what
//! redoing it costs, because the judge cannot know that. The deciding function says which changes are
//! open ([`Standing::open_changes`]); this command only writes the words for one of them, bound to the
//! pair of fingerprints it is open for, and the open list shows them beside the change.
//!
//! [`Standing::open_changes`]: crate::flow::decide::Standing::open_changes

use super::events::{change_filed, CHANGE_FILED};
use super::gather::{append, gather, Want};
use crate::flow::decide::decide;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::strings::t;

/// What `bf change file` wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub id: String,
}

/// `bf change file ID --undo .. --redo-cost ..`: how to take back the open change of `id` and the cost
/// of redoing it.
pub fn file(cx: &mut Cx, id: &str, undo: &str, cost: &str) -> R<Filed> {
    let (id, undo, cost) = (id.trim(), undo.trim(), cost.trim());
    if undo.is_empty() || cost.is_empty() {
        return Err(from_key("flowcmd.verdict.change.words", &[("id", id)]));
    }
    let g = gather(cx, None, Want::default())?;
    let st = decide(&g.input());
    let Some(c) = super::word::open_change(&st, id) else {
        return Err(from_key("flowcmd.verdict.change.not_open", &[("id", id)]));
    };
    let id = c.id.as_str();
    let payload = change_filed(
        id,
        c.approved.as_deref().unwrap_or(""),
        c.now.as_deref().unwrap_or(""),
        undo,
        cost,
    );
    append(cx, vec![(CHANGE_FILED.to_string(), payload)])?;
    Ok(Filed { id: id.to_string() })
}

/// The words `bf change file` prints.
pub fn filed_text(f: &Filed) -> String {
    t("flowcmd.verdict.change.line", &[("id", &f.id)])
}
