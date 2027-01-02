//! Everything that the guard can refuse, in one list, with the texts of each refusal. A check gives a [`No`]; only the edge of
//! the guard makes words of it. An example of each stands in the tests below, and they hold that it is refused for that reason.

use crate::refusal::Refusal;
use crate::strings::t;

/// How a command reached a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// Making a folder: refused like a write, except where it leads to a file the unit may write.
    Make,
    Write,
    /// A recursive change of permissions or owner: judged like a write, and like a delete of the whole
    /// working copy when it names the copy's root.
    Perm,
    Delete,
}

/// Why a call of the engine cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Unread {
    /// It is run through this program.
    Through(String),
    /// Its words hold a pattern that the shell may expand.
    Group,
    /// Its subcommand is made at run time.
    Subcommand,
}

/// A refusal. `part` names the piece of the command that did it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum No {
    /// It would write in the harness's session or transcript folder.
    HarnessFolder,
    /// It reaches the state folder.
    StateFolder,
    /// It takes a folder above the state folder whole, and its exclude does not count. `form` is one that does.
    UnreadExclude { exclude: String, form: String },
    /// The same, where this option can change what an exclude means.
    ChangedExclude { option: String },
    /// A filter with a part that only the shell knows can let a closed file through.
    UnreadFilter { filter: String },
    /// A file tool would write a file of the engine.
    EngineFile { rel: String },
    /// The same file in the copy that a git worktree holds.
    WorktreeCopy {
        raw: String,
        copy: String,
        root: String,
        rel: String,
    },
    /// A command would write or delete a closed path.
    ClosedPath {
        abs: String,
        part: String,
        reach: Reach,
    },
    /// A command would take a folder whole that holds a closed place.
    TakesFolder {
        abs: String,
        hit: String,
        part: String,
        target: String,
    },
    /// A pattern that could land in a closed place.
    Pattern {
        target: String,
        part: String,
        hit: String,
    },
    /// It records a word in the human's name.
    PosesAsHuman,
    /// It runs the guard by hand.
    RunsGuard,
    /// It chooses the session of a call of the engine.
    SessionVariable,
    /// A call of the engine that cannot be read.
    UnreadCall(Unread),
    /// A tool would type the human's own command.
    TypesHumanCommand { tool: String },
    /// It hands words to a session that already exists.
    ResumesSession,
    /// It starts the harness with a server of its own.
    BringsServer,
    /// Code that runs `bf hook`.
    RunsHook,
    /// The line costs too much to judge.
    Budget,
    /// The machine did not answer in time.
    Late,
    /// The guard failed inside.
    Fault,
    /// The process that judges gave no usable answer.
    Unanswered,
    /// The payload of the hook is no JSON.
    Payload,
    /// The table of the project cannot be used, and why.
    Table(String),
}

/// The keys of the four parts of a refusal: what, why, the steps, and how to check. A part with no key is no text of the
/// strings: `refusal` makes it.
type Keys = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);

impl No {
    fn keys(&self) -> Keys {
        match self {
            No::HarnessFolder => (
                "guard_harness.folder.refused",
                "guard_harness.folder.because",
                &["guard_harness.folder.step"],
                "guard_harness.folder.worked",
            ),
            No::StateFolder => (
                "sweep_core.guard.state_denial.1",
                "sweep_core.guard.state_denial.2",
                &["sweep_core.guard.state_denial.3"],
                "sweep_core.guard.state_denial.4",
            ),
            No::EngineFile { .. } => (
                "sweep_core.guard.check_write.7",
                "sweep_core.guard.check_write.11",
                &[
                    "sweep_core.guard.check_write.12",
                    "sweep_core.guard.check_write.13",
                ],
                "sweep_core.guard.check_write.14",
            ),
            No::WorktreeCopy { .. } => (
                "guard_worktree.copy.refused",
                "guard_worktree.copy.because",
                &["guard_worktree.copy.step"],
                "guard_worktree.copy.worked",
            ),
            No::ClosedPath {
                reach: Reach::Delete,
                ..
            } => (
                "",
                "sweep_core.guard.path_denial.10",
                &[
                    "sweep_core.guard.path_denial.4",
                    "sweep_core.guard.path_denial.5",
                ],
                "sweep_core.guard.path_denial.11",
            ),
            No::ClosedPath { .. } => (
                "",
                "sweep_core.guard.path_denial.10",
                &[
                    "sweep_core.guard.path_denial.1",
                    "sweep_core.guard.path_denial.2",
                    "sweep_core.guard.path_denial.3",
                ],
                "sweep_core.guard.path_denial.11",
            ),
            No::TakesFolder { part, .. } if matches!(part.as_str(), "chmod" | "chown") => (
                "sweep_core.guard.cover_denial.1",
                "sweep_core.guard.cover_denial.2",
                &["guard.rights.step.folders", "guard.rights.step.find"],
                "sweep_core.guard.cover_denial.6",
            ),
            No::TakesFolder { part, .. } if part == "git" => (
                "sweep_core.guard.cover_denial.1",
                "sweep_core.guard.cover_denial.2",
                &["guard.git.step.files", "guard.git.step.exclude"],
                "guard.git.worked",
            ),
            No::TakesFolder { .. } => (
                "sweep_core.guard.cover_denial.1",
                "sweep_core.guard.cover_denial.2",
                &[
                    "sweep_core.guard.cover_denial.3",
                    "sweep_core.guard.cover_denial.4",
                    "sweep_core.guard.cover_denial.5",
                ],
                "sweep_core.guard.cover_denial.6",
            ),
            No::Pattern { .. } => (
                "sweep_core.guard.pattern_denial.1",
                "sweep_core.guard.pattern_denial.2",
                &[
                    "sweep_core.guard.pattern_denial.3",
                    "sweep_core.guard.pattern_denial.4",
                ],
                "sweep_core.guard.pattern_denial.5",
            ),
            No::PosesAsHuman => (
                "sweep_core.guard.human_turn_denial.1",
                "sweep_core.guard.human_turn_denial.2",
                &[
                    "sweep_core.guard.human_turn_denial.3",
                    "sweep_core.guard.human_turn_denial.4",
                ],
                "sweep_core.guard.human_turn_denial.5",
            ),
            No::RunsGuard => (
                "sweep_core.guard.guard_call_denial.1",
                "sweep_core.guard.guard_call_denial.2",
                &["sweep_core.guard.guard_call_denial.3"],
                "sweep_core.guard.guard_call_denial.4",
            ),
            No::SessionVariable => (
                "guard_harness.variable.refused",
                "guard_harness.variable.because",
                &["guard_harness.variable.step"],
                "guard_harness.variable.worked",
            ),
            No::UnreadCall(_) => (
                "sweep_core.guard.judge_call.1",
                "sweep_core.guard.judge_call.2",
                &["sweep_core.guard.judge_call.3"],
                "sweep_core.guard.judge_call.4",
            ),
            No::TypesHumanCommand { .. } => (
                "guard_absent.typed.refused",
                "guard_absent.typed.because",
                &["guard_absent.typed.steps"],
                "guard_absent.typed.worked",
            ),
            No::ResumesSession => (
                "guard_absent.resume.refused",
                "guard_absent.resume.because",
                &["guard_absent.resume.steps"],
                "guard_absent.resume.worked",
            ),
            No::BringsServer => (
                "guard_absent.server.refused",
                "guard_absent.server.because",
                &["guard_absent.server.steps"],
                "guard_absent.server.worked",
            ),
            No::RunsHook => (
                "guard_absent.hook.refused",
                "guard_absent.hook.because",
                &["guard_absent.hook.steps"],
                "guard_absent.hook.worked",
            ),
            _ => self.keys_of_a_walk(),
        }
    }

    /// The same for a walk whose exclude or filter does not count.
    fn keys_of_a_walk(&self) -> Keys {
        match self {
            No::UnreadExclude { .. } => (
                "sweep_core.guard.state_denial.1",
                "guard.exclude.because",
                &["guard.exclude.step.form", "guard.exclude.step.narrow"],
                "guard.exclude.worked",
            ),
            No::ChangedExclude { .. } => (
                "sweep_core.guard.state_denial.1",
                "guard.exclude.option.because",
                &["guard.exclude.option.step", "guard.exclude.step.narrow"],
                "guard.exclude.option.worked",
            ),
            No::UnreadFilter { .. } => (
                "guard.filter.refused",
                "guard.filter.because",
                &["guard.filter.step"],
                "guard.filter.worked",
            ),
            _ => self.keys_of_the_guard(),
        }
    }

    /// The same where the call itself says nothing wrong: the guard could not judge it.
    fn keys_of_the_guard(&self) -> Keys {
        match self {
            No::Budget => (
                "guard_intents.budget.refused",
                "guard_intents.budget.because",
                &["guard_intents.budget.step"],
                "guard_intents.budget.worked",
            ),
            No::Late => (
                "guard_intents.late.refused",
                "guard_intents.late.because",
                &["guard_intents.late.step"],
                "guard_intents.late.worked",
            ),
            No::Fault => (
                "guard_intents.fault.refused",
                "guard_intents.fault.because",
                &["guard_intents.fault.step"],
                "guard_intents.fault.worked",
            ),
            No::Unanswered => (
                "guard_intents.judge.refused",
                "guard_intents.judge.because",
                &["guard_intents.judge.step"],
                "guard_intents.judge.worked",
            ),
            No::Payload => (
                "guard_intents.payload.refused",
                "guard_intents.payload.because",
                &["guard_intents.payload.step"],
                "guard_intents.payload.worked",
            ),
            No::Table(_) => (
                "guard_intents.table_fault.refused",
                "",
                &[
                    "guard_intents.table_fault.step1",
                    "guard_intents.table_fault.step2",
                ],
                "guard_intents.table_fault.worked",
            ),
            // Every other one has its keys above; the example of a new one finds a missing text.
            _ => ("", "", &[], ""),
        }
    }

    /// What the texts name, by the names that stand in them.
    fn values(&self) -> Vec<(&'static str, String)> {
        match self {
            No::EngineFile { rel } => vec![("rel", rel.clone())],
            No::UnreadExclude { exclude, form } => {
                vec![("exclude", exclude.clone()), ("form", form.clone())]
            }
            No::ChangedExclude { option } => vec![("option", option.clone())],
            No::UnreadFilter { filter } => vec![("filter", filter.clone())],
            No::WorktreeCopy {
                raw,
                copy,
                root,
                rel,
            } => vec![
                ("raw", raw.clone()),
                ("copy", copy.clone()),
                ("root", root.clone()),
                ("main", [root.as_str(), rel].join("/")),
            ],
            No::ClosedPath { abs, part, reach } => {
                let verb = match reach {
                    Reach::Delete => "delete",
                    _ => "write",
                };
                vec![
                    ("verb", verb.to_string()),
                    ("abs", abs.clone()),
                    ("part", part.clone()),
                ]
            }
            No::TakesFolder {
                abs,
                hit,
                part,
                target,
            } => vec![
                ("prog", part.clone()),
                ("t", target.clone()),
                ("abs", abs.clone()),
                ("hit", hit.clone()),
                // What `find` calls the file it found.
                ("found", "{}".to_string()),
            ],
            No::Pattern { target, part, hit } => vec![
                ("t", target.clone()),
                ("part", part.clone()),
                ("hit", hit.clone()),
            ],
            No::UnreadCall(why) => vec![("why", why.text())],
            No::TypesHumanCommand { tool } => vec![("tool", tool.clone())],
            _ => Vec::new(),
        }
    }

    /// The four parts, in words.
    pub(super) fn refusal(&self) -> Refusal {
        let (refused, because, steps, worked) = self.keys();
        let values = self.values();
        let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
        // A text can hold several steps, one on a line.
        let steps = steps.iter().map(|key| t(key, &values));
        let steps = steps.flat_map(|s| s.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>());
        Refusal {
            refused: match self {
                No::ClosedPath { abs, .. } => [values[0].1, abs].join(" "),
                _ => t(refused, &values),
            },
            because: match self {
                No::Table(why) => why.clone(),
                _ => t(because, &values),
            },
            do_this: steps.filter(|l| !l.is_empty()).collect(),
            worked_when: t(worked, &values),
        }
    }
}

impl Unread {
    fn text(&self) -> String {
        match self {
            Unread::Through(v) => t("sweep_core.guard.judge_call.5", &[("v", v)]),
            Unread::Group => t("guard.group.because", &[]),
            Unread::Subcommand => t("sweep_core.guard.judge_call.6", &[]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// Where a refusal stands in the list below. A new one does not compile until it has a place, and then an example.
    fn place(no: &No) -> usize {
        match no {
            No::HarnessFolder => 0,
            No::StateFolder => 1,
            No::EngineFile { .. } => 2,
            No::ClosedPath { .. } => 3,
            No::TakesFolder { .. } => 4,
            No::Pattern { .. } => 5,
            No::PosesAsHuman => 6,
            No::RunsGuard => 7,
            No::SessionVariable => 8,
            No::UnreadCall(Unread::Through(_)) => 9,
            No::UnreadCall(Unread::Group) => 10,
            No::UnreadCall(Unread::Subcommand) => 11,
            No::TypesHumanCommand { .. } => 12,
            No::ResumesSession => 13,
            No::RunsHook => 14,
            No::Budget => 15,
            No::BringsServer => 16,
            No::UnreadExclude { .. } => 17,
            No::ChangedExclude { .. } => 18,
            No::WorktreeCopy { .. } => 19,
            No::UnreadFilter { .. } => 20,
            No::Late => 21,
            No::Fault => 22,
            No::Unanswered => 23,
            No::Payload => 24,
            No::Table(_) => 25,
        }
    }

    /// The first places are of refusals that the text of a call brings about. The others need a worktree, a file of the engine, a slow or broken
    /// guard, or a damaged table. Tests elsewhere hold those: `worktree_workspace` the copy of a worktree, `guard_ordinary` a filter with a variable, `guard_writers` a
    /// judge that ends badly or never answers, `guard_core` the table, and `guard/mod.rs` a late answer, a fault and a
    /// payload that is no JSON.
    const BY_A_CALL: usize = 19;

    fn examples() -> Vec<Value> {
        let bash =
            |c: &str| json!({"tool_name": "Bash", "tool_input": {"command": c}, "cwd": "/p"});
        let typed = crate::adapter::DATA.input_tools.first().unwrap();
        let word = crate::adapter::DATA.absent_commands.first().unwrap();
        let field = if typed.field.is_empty() {
            "text"
        } else {
            typed.field
        };
        let tangled = "echo $(date); ".repeat(2_100);
        vec![
            json!({"tool_name": "Write", "tool_input": {"file_path": "~/.claude/sessions/1.json"}, "cwd": "/p"}),
            bash("cat /state/abc123def4567890/key"),
            json!({"tool_name": "Write", "tool_input": {"file_path": "factory/log/events.jsonl"}, "cwd": "/p"}),
            bash("echo x > factory/log/events.jsonl"),
            bash("rm -rf factory"),
            bash("echo x > factory/l*/events.jsonl"),
            bash("bf human-turn"),
            bash("bf guard < call.json"),
            bash("BF_SESSION=x bf status"),
            bash("sh -c 'bf \"$1\"' _ x"),
            bash("bf (status|next)"),
            bash("bf $SUB"),
            json!({"tool_name": typed.tool, "tool_input": {field: word}, "cwd": "/p"}),
            bash("claude --resume abc 'approve it'"),
            bash("python3 -c 'import os; os.system(\"bf hook prompt\")'"),
            bash(&tangled),
            bash("claude -p x --mcp-config server.json"),
            bash("grep -rn --exclude-dir=STATE x /"),
            bash("tar czf /tmp/a.tgz --no-wildcards --exclude=state /"),
        ]
    }

    #[test]
    fn each_refusal_of_a_call_has_an_example_that_brings_it_about() {
        let table = json!({"v": 1, "root": "/p", "protected": ["factory/"], "state_dir": "/state/abc123def4567890",
            "state_id": "abc123def4567890"});
        let all = examples();
        assert_eq!(all.len(), BY_A_CALL);
        for (at, call) in all.iter().enumerate() {
            let no = super::super::judge(call, &table).expect_err(&at.to_string());
            assert_eq!(place(&no), at, "{no:?}");
            let said = no.refusal();
            assert!(
                !said.refused.is_empty()
                    && !said.because.is_empty()
                    && !said.worked_when.is_empty(),
                "{no:?}"
            );
            assert!(!said.do_this.is_empty(), "{no:?}");
        }
    }
}
