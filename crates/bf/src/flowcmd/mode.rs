//! `bf judge mode` of the one flow: show the judge mode, or set it.
//!
//! Setting the mode asks the deciding function. Making it stricter always works; making it looser is
//! refused unless a human word allowed it. This module adds no rule of its own.

use super::events::{mode_name, mode_set, MODE_SET};
use super::gather::{append, gather_log};
use super::reasons::refusal;
use crate::flow::decide::{answer, decide, Answer, JudgeMode, Try};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::strings::t;

/// The mode in force, as the deciding function reads it from the log.
pub fn current(cx: &mut Cx) -> R<JudgeMode> {
    let g = gather_log(cx)?;
    Ok(decide(&g.input()).mode)
}

/// Set the mode when the deciding function allows it.
pub fn set(cx: &mut Cx, to: JudgeMode) -> R<()> {
    let g = gather_log(cx)?;
    let input = g.input();
    if let Answer::No(reasons) = answer(&input, &Try::SetMode { to }) {
        return Err(refusal(
            t("flowcmd.mode.set.refused", &[("mode", mode_name(to))]),
            t("flowcmd.mode.set.worked_when", &[]),
            &reasons,
        ));
    }
    append(cx, vec![(MODE_SET.to_string(), mode_set(to))])?;
    Ok(())
}

/// The words `bf judge mode` prints with no argument.
pub fn current_text(mode: JudgeMode) -> String {
    t(&format!("flowcmd.mode.current.{}", mode_name(mode)), &[])
}

/// The words `bf judge mode MODE` prints once the mode is set.
pub fn set_text(to: JudgeMode) -> String {
    t("flowcmd.mode.set.done", &[("mode", mode_name(to))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mode_has_its_sentences() {
        for m in [JudgeMode::Normal, JudgeMode::Strict] {
            assert!(current_text(m).contains(mode_name(m)));
            assert!(set_text(m).contains(mode_name(m)));
        }
    }
}
