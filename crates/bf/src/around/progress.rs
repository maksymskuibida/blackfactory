//! The one short line for the status line, read from the standing. It runs on every refresh, so it does no
//! more than read the standing it is given and join a few words.

use crate::flow::decide::{Open, OpenChange, Standing};
use crate::strings::t;

/// For example `design ✓ · 2 open · verify stale · clean 3`. A finished intent says so and what is still open, and
/// nothing more.
pub fn progress(s: &Standing) -> String {
    let words = words(s).into_iter();
    let short = words.map(|(key, n)| {
        t(
            &["around.progress", key].join("."),
            &[("n", &n.to_string())],
        )
    });
    short.collect::<Vec<_>>().join(" \u{b7} ")
}

/// The same in plain words, for a reader with more room than a status line has, for example `design approved, 2 things
/// left, 3 to clean up`.
pub fn plain(s: &Standing) -> String {
    let words = words(s).into_iter();
    let plain = words.map(|(key, n)| {
        let one = if (key, n) == ("open", 1) {
            "open.one"
        } else {
            key
        };
        t(&["around.plain", one].join("."), &[("n", &n.to_string())])
    });
    plain.collect::<Vec<_>>().join(", ")
}

/// What the line says, each as the end of its key in the strings with the number that goes with it.
fn words(s: &Standing) -> Vec<(&'static str, usize)> {
    let open = Some(("open", open(s))).filter(|(_, n)| *n > 0);
    if s.finished && !s.is_said_finished() {
        let left = match s.worktrees_left.len() {
            1 => ("worktrees.one", 1),
            n => ("worktrees", n),
        };
        return [Some(left), open].into_iter().flatten().collect();
    }
    if s.finished {
        let said = match s.final_of_nothing() {
            Some(_) => "finished.nothing",
            None => "finished",
        };
        return [Some((said, 0)), open].into_iter().flatten().collect();
    }
    let mut parts = vec![(
        match s.design_approved {
            true => "design.done",
            false => "design.open",
        },
        0,
    )];
    parts.extend(open);
    let mut say = |key| parts.push((key, 0));
    if s.design_approved && !s.final_approved {
        match &s.verification {
            _ if s.under_way.is_some() => say("verify.under_way"),
            None if s.build_held => say("build_waits"),
            None => say("verify.none"),
            Some(v) if !v.current => say("verify.stale"),
            Some(v) if !v.passing => say("verify.failing"),
            Some(_) => {}
        }
    }
    if s.verified_nothing() {
        say("verify.nothing");
    } else if s.final_of_nothing().is_some() {
        say("gate.nothing");
    }
    if s.final_outdated().is_some() {
        say("gate.outdated");
    }
    if !s.cleanup_left.is_empty() {
        parts.push(("clean", s.cleanup_left.len()));
    }
    if s.absent {
        parts.push(("absent", 0));
    }
    parts
}

/// An open intent for the line of a session that works on none.
#[derive(Clone, Debug)]
pub struct OpenIntent {
    pub space: String,
    pub name: String,
    /// What waits for the human in it, in words.
    pub waits: Vec<String>,
}

/// How many intents the line of a session that works on none names.
const NAMED: usize = 3;

/// What waits for the human in the intent, as one sentence, or nothing.
pub fn waits_in(r: &OpenIntent) -> Option<String> {
    let of = [("intent", named(r)), ("what", r.waits.join(", "))];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    (!r.waits.is_empty()).then(|| t("around.progress.in_intent", &of))
}

/// An intent by its name, with its space when that is not the usual one.
fn named(r: &OpenIntent) -> String {
    match r.space == crate::store::layout::DEFAULT_SPACE {
        true => r.name.clone(),
        false => [&*r.space, &*r.name].join("/"),
    }
}

/// The line of a session that works on no intent: the open intents, first those in which something waits for the human.
/// Nothing when none is open.
pub fn of_open(rows: &[OpenIntent]) -> Option<String> {
    let waiting = rows.iter().filter_map(waits_in);
    let quiet = rows.iter().filter(|r| r.waits.is_empty());
    let quiet = quiet.map(|r| {
        t(
            "around.progress.in_intent.nothing",
            &[("intent", &named(r))],
        )
    });
    let mut parts: Vec<String> = waiting.chain(quiet).collect();
    if parts.is_empty() {
        return None;
    }
    let more = parts.len().saturating_sub(NAMED);
    parts.truncate(NAMED);
    if more > 0 {
        parts.push(t("around.progress.more", &[("n", &more.to_string())]));
    }
    parts.insert(0, t("around.progress.no_intent", &[]));
    Some(parts.join(" \u{b7} "))
}

/// How many entries and changes are open.
fn open(s: &Standing) -> usize {
    let listed = |c: &&OpenChange| !s.open_list.contains(&Open::Change(c.id.clone()));
    s.open_list.len() + s.open_changes.iter().filter(listed).count()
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
    fn a_session_with_no_intent_sees_the_open_ones_and_first_those_that_wait() {
        let row = |space: &str, name: &str, waits: &[&str]| OpenIntent {
            space: space.into(),
            name: name.into(),
            waits: waits.iter().map(|w| w.to_string()).collect(),
        };
        assert_eq!(of_open(&[]), None);
        let mut rows = vec![
            row("default", "a", &[]),
            row("work", "b", &["a yes", "a look"]),
        ];
        assert_eq!(
            of_open(&rows).unwrap(),
            "no intent chosen \u{b7} work/b waits for a yes, a look \u{b7} a: nothing waits for the human"
        );
        rows.extend([
            row("default", "c", &[]),
            row("default", "d", &[]),
            row("default", "e", &["a word"]),
        ]);
        let line = of_open(&rows).unwrap();
        assert!(
            line.ends_with(
                "e waits for a word \u{b7} a: nothing waits for the human \u{b7} 2 more"
            ),
            "{line}"
        );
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
        assert_eq!(
            plain(&s),
            "design approved, 2 things left, to verify again, 3 to clean up"
        );
        s.open_list.pop();
        assert!(plain(&s).contains("1 thing left"));
    }

    #[test]
    fn a_finished_intent_says_only_that() {
        let mut s = base();
        s.finished = true;
        s.cleanup_left = vec!["C-1".into()];
        assert_eq!(progress(&s), "finished");
    }

    #[test]
    fn an_approved_intent_with_a_worktree_left_does_not_say_finished() {
        let mut s = base();
        s.finished = true;
        s.worktrees_left = vec!["/w/a".into()];
        for said in [progress(&s), plain(&s)] {
            assert_eq!(said, "approved, 1 worktree still on the disk");
        }
        s.worktrees_left.push("/w/b".into());
        for said in [progress(&s), plain(&s)] {
            assert_eq!(said, "approved, 2 worktrees still on the disk");
        }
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
