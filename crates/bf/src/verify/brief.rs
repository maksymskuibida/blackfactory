//! The brief of a verification: what the verifier is asked to check, on which content, and how to bring the
//! result back. Every word comes from the strings; this module only lays the facts out.

use crate::flow::decide::Content;
use crate::strings::t;
use std::path::Path;

/// How a promise stands against what the human approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The text is what the human approved.
    Approved,
    /// A correction the judge called a fix: the meaning is the approved one. Carries the approved text.
    Fix { was: String },
    /// An edit that changes what was approved and is not covered yet. Carries the approved text.
    Change { was: String },
    /// A promise added since the approval and not covered yet.
    Added,
    /// No word of the human has covered any promise of the intent yet.
    NotYet,
}

/// One promise as it stands now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    /// The promise as it is written now.
    pub text: String,
    pub state: State,
}

/// What the brief says.
pub struct Brief<'a> {
    pub n: u64,
    pub intent: &'a str,
    /// The project's folder, where the verifier's commands run.
    pub project: &'a Path,
    pub content: &'a Content,
    pub lines: &'a [Line],
    /// The promises approved before that are gone now, each with its approved text.
    pub removed: &'a [(String, String)],
    pub token: &'a str,
    /// What the checkout that the engine makes will lack, in words.
    pub gaps: &'a [String],
    /// The checks that the main session registered, each in one line.
    pub checks: &'a [String],
}

/// Indent every line of a text under a bullet.
fn indented(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|l| format!("    {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The brief as text.
pub fn text(b: &Brief) -> String {
    let n = b.n.to_string();
    let mut out = vec![t("verify.brief.head", &[("n", &n), ("intent", b.intent)])];
    out.push(t("verify.brief.trust", &[]));
    out.push(t("verify.brief.content_head", &[]));
    for r in &b.content.repos {
        out.push(t(
            "verify.brief.content_line",
            &[("repo", &r.repo), ("commit", &r.commit)],
        ));
    }
    if !b.gaps.is_empty() {
        out.push(t("verify.brief.gaps", &[("gaps", &b.gaps.join("; "))]));
    }
    out.push(match b.lines {
        [] => t("verify.brief.no_promises", &[]),
        _ => t("verify.brief.promises_head", &[]),
    });
    for l in b.lines {
        let (key, was) = match &l.state {
            State::Approved => ("verify.brief.state_approved", ""),
            State::Fix { was } => ("verify.brief.state_fix", was.as_str()),
            State::Change { was } => ("verify.brief.state_change", was.as_str()),
            State::Added => ("verify.brief.state_added", ""),
            State::NotYet => ("verify.brief.state_not_yet", ""),
        };
        out.push(t(key, &[("id", &l.id)]));
        out.push(indented(&l.text));
        if !was.trim().is_empty() {
            out.push(t("verify.brief.was", &[]));
            out.push(indented(was));
        }
    }
    for (id, was) in b.removed {
        out.push(t("verify.brief.removed", &[("id", id)]));
        if !was.trim().is_empty() {
            out.push(t("verify.brief.was", &[]));
            out.push(indented(was));
        }
    }
    // With several repositories every folder is named with its repository.
    let several = b.content.repos.len() > 1;
    let folder = |repo: &str| {
        t(
            if several {
                "verify.brief.folder_named"
            } else {
                "verify.brief.folder"
            },
            &[("repo", repo)],
        )
    };
    let folders: Vec<String> = b.content.repos.iter().map(|r| folder(&r.repo)).collect();
    let repo = match several {
        true => t("verify.brief.repo", &[]),
        false => String::new(),
    };
    out.push(match b.checks {
        [] => t("verify.brief.no_checks", &[]),
        checks => {
            let lines: Vec<String> = checks.iter().map(|c| format!("- {c}")).collect();
            [t("verify.brief.checks_head", &[]), lines.join("\n")].join("\n\n")
        }
    });
    out.push(t(
        "verify.brief.how",
        &[
            ("n", &n),
            ("token", b.token),
            ("project", &b.project.display().to_string()),
            ("repo", &repo),
            ("folders", &folders.join(" ")),
        ],
    ));
    out.join("\n\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::RepoContent;

    fn content() -> Content {
        Content {
            repos: vec![RepoContent {
                repo: "app".into(),
                commit: "abc123".into(),
                files_hash: "h".into(),
            }],
            clean: true,
        }
    }

    fn line(id: &str, state: State) -> Line {
        Line {
            id: id.into(),
            text: format!("- {id} | promise | Says {id}."),
            state,
        }
    }

    #[test]
    fn the_brief_says_to_trust_nothing_names_the_commit_and_marks_each_promise() {
        let c = content();
        let lines = vec![
            line("P-1", State::Approved),
            line(
                "P-2",
                State::Fix {
                    was: "- P-2 | promise | Old wording.".into(),
                },
            ),
            line(
                "P-3",
                State::Change {
                    was: "- P-3 | promise | Old.".into(),
                },
            ),
            line("P-4", State::Added),
            line("P-5", State::NotYet),
        ];
        let removed = vec![("P-9".to_string(), "- P-9 | promise | Gone.".to_string())];
        let text = text(&Brief {
            n: 3,
            intent: "one",
            project: Path::new("/work/project"),
            content: &c,
            lines: &lines,
            removed: &removed,
            token: "tok123",
            gaps: &[],
            checks: &["t: `true`".to_string()],
        });
        assert!(text.contains("V-3") || text.contains(" 3"), "{text}");
        assert!(text.to_lowercase().contains("trust nothing"), "{text}");
        assert!(text.contains("abc123") && text.contains("app"), "{text}");
        for id in ["P-1", "P-2", "P-3", "P-4", "P-5", "P-9"] {
            assert!(text.contains(id), "{id} is in the brief: {text}");
        }
        assert!(
            text.contains("Old wording.") && text.contains("Old."),
            "{text}"
        );
        assert!(
            text.contains("tok123"),
            "the token is in the instructions: {text}"
        );
        assert!(
            text.contains("Says P-5.") && text.contains("Gone."),
            "{text}"
        );
        assert!(text.contains("/work/project"), "{text}");
        assert!(text.contains("--dir FOLDER"), "{text}");
        assert!(!text.contains('\u{2014}'), "no em dash");
    }

    #[test]
    fn a_promise_with_no_old_text_prints_no_was() {
        let c = content();
        let lines = vec![line("P-1", State::Approved)];
        let said = text(&Brief {
            n: 1,
            intent: "one",
            project: Path::new("/work/project"),
            content: &c,
            lines: &lines,
            removed: &[],
            token: "t",
            gaps: &[],
            checks: &["t: `true`".to_string()],
        });
        assert_eq!(
            said.matches(&t("verify.brief.was", &[])).count(),
            0,
            "{said}"
        );
    }
}
