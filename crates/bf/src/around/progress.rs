//! The one short line for the status line, read from the standing. It runs on every refresh, so it does no
//! more than read the standing it is given and join a few words.

use crate::flow::decide::{Open, OpenChange, Standing};
use crate::strings::t;

/// For example `design ✓ · 2 open · verify stale · clean 3`. A finished intent says so and what is still open, and
/// nothing more.
pub fn progress(s: &Standing) -> String {
    let open = open(s);
    if s.finished {
        let said = match s.final_of_nothing() {
            Some(_) => "around.progress.finished.nothing",
            None => "around.progress.finished",
        };
        let parts = [Some(t(said, &[])), open];
        return joined(parts.into_iter().flatten().collect());
    }
    let mut parts: Vec<String> = Vec::new();
    parts.push(if s.design_approved {
        t("around.progress.design.done", &[])
    } else {
        t("around.progress.design.open", &[])
    });
    parts.extend(open);
    if s.design_approved && !s.final_approved {
        match &s.verification {
            _ if s.under_way.is_some() => parts.push(t("around.progress.verify.under_way", &[])),
            None if s.build_held => parts.push(t("around.progress.build_waits", &[])),
            None => parts.push(t("around.progress.verify.none", &[])),
            Some(v) if !v.current => parts.push(t("around.progress.verify.stale", &[])),
            Some(v) if !v.passing => parts.push(t("around.progress.verify.failing", &[])),
            Some(_) => {}
        }
    }
    if s.verified_nothing() {
        parts.push(t("around.progress.verify.nothing", &[]));
    } else if s.final_of_nothing().is_some() {
        parts.push(t("around.progress.gate.nothing", &[]));
    }
    if s.final_outdated().is_some() {
        parts.push(t("around.progress.gate.outdated", &[]));
    }
    if !s.cleanup_left.is_empty() {
        parts.push(t(
            "around.progress.clean",
            &[("n", &s.cleanup_left.len().to_string())],
        ));
    }
    if s.absent {
        parts.push(t("around.progress.absent", &[]));
    }
    joined(parts)
}

fn joined(parts: Vec<String>) -> String {
    parts.join(" \u{b7} ")
}

/// How many entries and changes are open, in words. Nothing when there is none.
fn open(s: &Standing) -> Option<String> {
    let listed = |c: &&OpenChange| !s.open_list.contains(&Open::Change(c.id.clone()));
    let n = s.open_list.len() + s.open_changes.iter().filter(listed).count();
    (n > 0).then(|| t("around.progress.open", &[("n", &n.to_string())]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::{decide, Content, Input, JudgeMode, RepoContent, VerifState};

    fn base() -> Standing {
        let content = Content {
            repos: vec![RepoContent {
                repo: "r".into(),
                commit: "c".into(),
                files_hash: "h".into(),
            }],
            clean: true,
        };
        decide(&Input {
            events: &[],
            promises: &[],
            content: &content,
            mode: JudgeMode::Normal,
        })
    }

    #[test]
    fn a_fresh_intent_shows_the_design_open() {
        assert_eq!(progress(&base()), "design open");
    }

    #[test]
    fn the_line_joins_what_is_open() {
        let mut s = base();
        s.design_approved = true;
        s.open_list = vec![Open::Entry("D-1".into()), Open::Entry("D-2".into())];
        s.verification = Some(VerifState {
            n: 1,
            holder: "h".into(),
            asker: "a".into(),
            current: false,
            passing: true,
            of_nothing: false,
        });
        s.cleanup_left = vec!["C-1".into(), "C-2".into(), "C-3".into()];
        assert_eq!(
            progress(&s),
            "design \u{2713} \u{b7} 2 open \u{b7} verify stale \u{b7} clean 3"
        );
    }

    #[test]
    fn a_finished_intent_says_only_that() {
        let mut s = base();
        s.finished = true;
        s.cleanup_left = vec!["C-1".into()];
        assert_eq!(progress(&s), "finished");
    }

    #[test]
    fn a_finished_intent_says_what_is_still_open() {
        let mut s = base();
        s.finished = true;
        s.open_list = vec![Open::Change("P".into()), Open::Entry("D-1".into())];
        assert_eq!(progress(&s), "finished \u{b7} 2 open");
    }

    #[test]
    fn an_open_change_not_on_the_list_is_counted_once() {
        let mut s = base();
        s.open_changes = vec![crate::flow::decide::OpenChange {
            listed: true,
            redo: false,
            id: "P".into(),
            kind: crate::flow::decide::ChangeKind::Added,
            approved: None,
            now: Some("f".into()),
        }];
        assert_eq!(progress(&s), "design open \u{b7} 1 open");
        s.open_list = vec![Open::Change("P".into())];
        assert_eq!(progress(&s), "design open \u{b7} 1 open");
    }
}
