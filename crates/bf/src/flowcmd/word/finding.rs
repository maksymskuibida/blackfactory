//! A security finding that came after the page of a final gate was opened. The human could not see it, so their yes does not
//! take the work as finished while it is open.

use super::WordIn;
use crate::facts::security::came_after;
use crate::flow::decide::{GateKind, Standing};
use crate::flowcmd::events::GATE_OPENED;
use crate::lock::guards::Locked;
use crate::refusal::{from_key, R};
use crate::strings::t;
use serde_json::Value;

/// The final gate that the word approves. A yes that does not count for another reason is recorded as ever.
pub(super) fn approved_final<'a>(w: &'a WordIn, then: &Standing) -> Option<&'a str> {
    let (name, _) = w.gate.as_ref()?;
    let mut gates = then.gates.iter();
    let approves = gates.any(|g| &g.name == name && g.kind == GateKind::Final && g.approved);
    approves.then_some(name)
}

/// Refuse the yes to this final gate. It asks the log that the word is about to be written to, under its lock.
pub(super) fn refuse_late(log: &mut Locked, name: &str) -> R<()> {
    let lines = log.log_lines()?;
    let is_opening = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == name;
    let Some(opening) = lines.iter().rev().find(is_opening) else {
        return Ok(());
    };
    let late = came_after(log.project(), &lines, opening);
    let Some(first) = late.first() else {
        return Ok(());
    };
    let one = |(id, saw): (&String, &String)| {
        t("flowcmd.word.late_finding.one", &[("id", id), ("saw", saw)])
    };
    let all: Vec<String> = late.iter().map(|pass| one((&pass.id, &pass.saw))).collect();
    let of = [("name", name), ("id", &first.id), ("all", &all.join("; "))];
    Err(from_key("flowcmd.word.late_finding", &of))
}
