//! The acts of a word of the human, as sentences.

use crate::flow::decide::Act;
use crate::state::own_words;
use crate::state::rulefiles::is_proposal;
use crate::strings::t;

/// One act of a word as a sentence.
pub(crate) fn act_text(act: &Act) -> String {
    let join = |v: &[String]| v.join(", ");
    let ids = |items: &[(String, Option<String>)]| {
        let ids: Vec<&str> = items.iter().map(|(i, _)| i.as_str()).collect();
        ids.join(", ")
    };
    match act {
        Act::ApproveGate { gate, except } if except.is_empty() => {
            t("flowcmd.word.done.gate", &[("name", gate)])
        }
        Act::ApproveGate { gate, except } => t(
            "flowcmd.word.done.gate_except",
            &[("name", gate), ("ids", &join(except))],
        ),
        Act::TurnDown { gate, .. } => t("flowcmd.word.done.turned_down", &[("name", gate)]),
        Act::BuildWaits { gate } => t("flowcmd.word.done.build_waits", &[("name", gate)]),
        Act::Build { gate } => t("flowcmd.word.done.build", &[("name", gate)]),
        Act::ApproveChanges { items } => t("flowcmd.word.done.changes", &[("ids", &ids(items))]),
        Act::RedoChanges { items } => t("flowcmd.word.done.redo_changes", &[("ids", &ids(items))]),
        Act::Seen => t("flowcmd.word.done.seen", &[]),
        Act::Keep { entries, .. } => {
            // An entry of a proposed change leaves the list only on a no to it, whichever option recorded that.
            let (closed, kept): (Vec<String>, Vec<String>) =
                entries.iter().cloned().partition(|id| is_proposal(id));
            let said = [
                ("flowcmd.word.done.keep", kept),
                ("flowcmd.word.done.declined", closed),
            ];
            let said = said.iter().filter(|(_, ids)| !ids.is_empty());
            let said: Vec<String> = said
                .map(|(key, v)| t(key, &[("ids", &own_words::entries(v))]))
                .collect();
            said.join(" ")
        }
        Act::LeaveOpen { entries } => t(
            "flowcmd.word.done.left_open",
            &[("ids", &own_words::entries(entries))],
        ),
        Act::Redo { entries } => t(
            "flowcmd.word.done.redo",
            &[("ids", &own_words::entries(entries))],
        ),
        Act::LoosenMode => t("flowcmd.word.done.loosen", &[]),
        Act::SetAbsent { on: true } => t("flowcmd.word.done.absent", &[]),
        Act::SetAbsent { on: false } => t("flowcmd.word.done.back", &[]),
    }
}
