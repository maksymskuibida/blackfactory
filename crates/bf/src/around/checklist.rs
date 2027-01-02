//! The checklist: what Claude may have forgotten, as typed lines in a fixed order. Every line comes from the
//! standing of the deciding function plus a few facts that other parts hold. Nothing here adds a rule and no
//! line is an order: the checklist only says what is true and open.

use crate::flow::decide::{ChangeKind, GateInfo, NoWhy, Open, Standing};
use crate::flowcmd::said::{outdated_next, outdated_words};
use crate::standing::glossary::Glossary;
use crate::strings::t;

/// Facts the standing does not hold.
#[derive(Clone, Debug, Default)]
pub struct Extra {
    /// Worktrees that no cleanup entry names, each with the old run it belongs to, in words.
    pub nobodys: Vec<String>,
    /// What each cleanup key stands for, for the line that names what is left.
    pub cleanup_names: std::collections::BTreeMap<String, String>,
    /// What each id stands for. An id that is not in it stands alone.
    pub names: Glossary,
    /// The engine's settings file does not read.
    pub policy_broken: bool,
    /// The sentence that says the ledger does not read.
    pub ledger_fault: Option<String>,
    /// The policy file differs from what the human last saw.
    pub policy_edited: bool,
    /// The open jobs that have a hand-back.
    pub jobs_back: Vec<String>,
    /// How many of the factory's own files the remote lacks something of.
    pub not_sent: usize,
    /// The waiting branches of the remote, for a machine that cannot take them in.
    pub waiting: Vec<String>,
    /// The main sessions that wrote to this intent on two machines.
    pub two_sessions: Vec<String>,
    /// An intent is open and nothing says how it gets built.
    pub way_missing: bool,
    /// A job is open with no hand-back and no lead watches the build.
    pub nobody_watches: bool,
    /// A final gate waits for the human: how many rules were proposed or set in the intent.
    pub rules_kept: Option<usize>,
    /// What the lead set for others, as this caller sees it.
    pub rules: Rules,
    /// For a lead: the rules, limits and duties, that somebody the engine could not tell took off.
    pub rules_off: Vec<String>,
    /// For the main session: what verifiers asked for and the names under which two checks stand, a sentence for each.
    pub checks: Vec<String>,
    /// For a lead: the rules that somebody under another set or took off on the human's word, a sentence for each.
    pub off_on_word: Vec<String>,
    /// The jobs whose work the verified commit does not hold, a sentence for each.
    pub not_in_verified: Vec<String>,
    /// Near the final gate: what to remind of about the security pass, as a sentence.
    pub security: Option<String>,
}

/// The rules a lead set, as the caller of the checklist sees them. Empty for whoever has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The rules that hold for the caller, and those for a role, because a command cannot tell which agent
    /// runs it.
    pub own: Vec<Rule>,
    /// For a session that is not under another: the rules that hold for the sessions and agents under it.
    pub below: Vec<Rule>,
    /// For a lead: how many rules are set, and the commands that list them.
    pub set: Option<RulesSet>,
    /// For a lead: the open jobs whose hand-back the lead looks at once more.
    pub handbacks: Vec<HandbackDoubt>,
}

/// One rule for a worker, with why it is there. `role` is empty for a rule that names none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A refusing entry of the hook table: what it stops, in the words of `bf hooks list`.
    OffLimits {
        id: String,
        what: String,
        why: String,
        role: String,
    },
    /// An open duty.
    Duty {
        name: String,
        firm: bool,
        why: String,
        role: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesSet {
    pub n: usize,
    /// The commands that list them, as they are typed.
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandbackDoubt {
    /// It gives a reason in place of the proof of these firm duties.
    Reason { job: String, duties: Vec<String> },
    /// It lists no duties although some apply.
    NoDuties { job: String },
    /// The engine could not tell who handed it back.
    Untold { job: String },
    /// It has lines on duties, and no sealed line stands behind them.
    Unsealed { job: String },
    /// Runs that failed on the files of one it was handed back with, and that it does not name.
    FailedRun { job: String, runs: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The human is back: show the open list first.
    Reminder,
    NeedsVerdict(Vec<String>),
    /// An open change: its work stays on a branch that is not merged.
    OpenChange {
        id: String,
        kind: ChangeKind,
        /// The human asked to take it back.
        redo: bool,
    },
    RedoAsked(String),
    NoVerification,
    /// Its number: it was started and is neither recorded nor given up.
    VerificationUnderWay(u64),
    VerificationStale,
    VerificationFailing,
    /// It was over no promise.
    VerificationOfNothing,
    ListNotCovered(usize),
    GateWaits(String),
    /// The human's word for a final gate came, and the gate does not count as approved.
    GateOutdated {
        gate: String,
        why: String,
        next: String,
    },
    GateNoLink(String),
    /// An approved design whose build waits for the human's word.
    BuildWaits(String),
    /// A final gate whose opening counts no more after a sync joined two logs.
    GateMoved(String),
    /// The human asked for a change to its page.
    GateTurnedDown {
        gate: String,
        why: NoWhy,
    },
    CleanupLeft(Vec<String>),
    /// The final gate is approved and something is still left.
    NotCleanedUp(Vec<String>),
    Nobodys(Vec<String>),
    /// Worktrees that the approved intent made and that no cleanup entry names.
    WorktreesLeft(Vec<String>),
    /// An old run whose move to this intent is not finished.
    HalfMoved(String),
    PolicyEdited,
    PolicyBroken,
    LedgerFault(String),
    /// Jobs with a hand-back, and what waits for the human's word before they are closed, in words.
    JobsBack {
        names: Vec<String>,
        first: Vec<String>,
    },
    NotSent(usize),
    /// Branches of other machines wait on the remote.
    Waiting(Vec<String>),
    TwoSessions(Vec<String>),
    /// Nothing says how the open intent gets built.
    WayMissing,
    /// A build runs and no lead watches it.
    NobodyWatches,
    /// The last moment to look for rules worth keeping, and how many were proposed or set in the intent.
    RulesWorthKeeping(usize),
    Rule(Rule),
    /// The rules after it hold for the sessions and agents under the caller.
    RulesBelow,
    RulesSet(RulesSet),
    Handback(HandbackDoubt),
    /// The rules, limits and duties, that somebody the engine could not tell took off.
    TakenOffUntold(Vec<String>),
    /// One rule that somebody under another took off on the human's word, as a sentence.
    TakenOffOnWord(String),
    /// What waits for the main session about the checks, as a sentence.
    Check(String),
    /// A job whose work the verified commit does not hold, as a sentence.
    NotInVerified(String),
    /// No clean security pass stands on the content now, as a sentence.
    Security(String),
}

/// The lines, in this order: the reminder, edited promises without a verdict, open changes, redo asked, the
/// verification, the security pass, the open list, the gates, cleanup, old run, policy, jobs, the remote, the way of building, the watch, the rules.
/// The verification is shown once the design gate is approved and until the final gate is. While the build waits for the human's
/// word, no line names a step of it: not that one, not the way of building and not the watch.
pub fn checklist(s: &Standing, x: &Extra) -> Vec<Line> {
    let mut out = Vec::new();
    if s.reminder.is_some() {
        out.push(Line::Reminder);
    }
    if !s.needs_verdict.is_empty() {
        out.push(Line::NeedsVerdict(
            s.needs_verdict.iter().map(|id| x.names.named(id)).collect(),
        ));
    }
    for c in &s.open_changes {
        out.push(Line::OpenChange {
            id: x.names.named(&c.id),
            kind: c.kind,
            redo: c.redo,
        });
    }
    for e in &s.redo_asked {
        out.push(Line::RedoAsked(x.names.named_entry(e)));
    }
    if s.design_approved && !s.final_approved {
        match &s.verification {
            _ if s.under_way.is_some() => out.extend(s.under_way.map(Line::VerificationUnderWay)),
            None if s.build_held => {}
            None => out.push(Line::NoVerification),
            Some(v) if !v.current => out.push(Line::VerificationStale),
            Some(v) if !v.passing => out.push(Line::VerificationFailing),
            Some(v) if v.of_nothing => out.push(Line::VerificationOfNothing),
            Some(_) => {}
        }
    }
    out.extend(x.security.clone().map(Line::Security));
    let lacks = x.not_in_verified.iter().cloned();
    out.extend(lacks.map(Line::NotInVerified));
    out.extend(x.checks.iter().cloned().map(Line::Check));
    let entries = s
        .open_list
        .iter()
        .filter(|o| matches!(o, Open::Entry(_)))
        .count();
    if entries > 0 {
        out.push(Line::ListNotCovered(entries));
    }
    let builds = s.builds_waiting().into_iter();
    out.extend(builds.map(|gate| Line::BuildWaits(gate.to_string())));
    for g in &s.gates {
        if g.approved || g.answered_later {
            continue;
        }
        if g.outdated.is_some() {
            // Only the final gate opened last decides, so an older one is nobody's to open again.
            if let Some((name, d)) = s.final_outdated().filter(|(name, _)| *name == g.name) {
                out.push(Line::GateOutdated {
                    gate: name.to_string(),
                    why: outdated_words(d),
                    next: outdated_next(d),
                });
            }
        } else if g.moved {
            if s.final_gate.as_ref() == Some(&g.name) {
                out.push(Line::GateMoved(g.name.clone()));
            }
        } else if let Some(why) = g.turned_down {
            let gate = g.name.clone();
            out.push(Line::GateTurnedDown { gate, why });
        } else if !s.half_moved.is_empty() {
            // The engine opens and approves none, and the line on the move says so.
        } else if g.page_linked {
            out.push(Line::GateWaits(g.name.clone()));
        } else {
            out.push(Line::GateNoLink(g.name.clone()));
        }
    }
    // The entries of lines without a seal stand apart: a machine without the key says other words of them.
    let no_seal = |k: &&String| k.starts_with(crate::standing::own::PREFIX);
    let (unsealed, sealed): (Vec<&String>, Vec<&String>) = s.cleanup_left.iter().partition(no_seal);
    for keys in [sealed, unsealed].into_iter().filter(|k| !k.is_empty()) {
        let named = keys.into_iter().map(|k| match x.cleanup_names.get(k) {
            Some(what) => format!("{k} ({what})"),
            None => k.clone(),
        });
        out.push(if s.final_approved {
            Line::NotCleanedUp(named.collect())
        } else {
            Line::CleanupLeft(named.collect())
        });
    }
    if !s.worktrees_left.is_empty() {
        out.push(Line::WorktreesLeft(s.worktrees_left.clone()));
    }
    out.extend(s.half_moved.iter().cloned().map(Line::HalfMoved));
    if !x.nobodys.is_empty() {
        out.push(Line::Nobodys(x.nobodys.clone()));
    }
    if x.policy_edited {
        out.push(Line::PolicyEdited);
    }
    if x.policy_broken {
        out.push(Line::PolicyBroken);
    }
    if let Some(fault) = &x.ledger_fault {
        out.push(Line::LedgerFault(fault.clone()));
    }
    if !x.jobs_back.is_empty() {
        out.push(Line::JobsBack {
            names: x.jobs_back.clone(),
            first: waits_for_the_human(s, &x.names),
        });
    }
    if x.not_sent > 0 {
        out.push(Line::NotSent(x.not_sent));
    }
    if !x.waiting.is_empty() {
        out.push(Line::Waiting(x.waiting.clone()));
    }
    if !x.two_sessions.is_empty() {
        out.push(Line::TwoSessions(x.two_sessions.clone()));
    }
    if x.way_missing && !s.build_held {
        out.push(Line::WayMissing);
    }
    if x.nobody_watches && !s.build_held {
        out.push(Line::NobodyWatches);
    }
    out.extend(x.rules_kept.map(Line::RulesWorthKeeping));
    out.extend(rule_lines(&x.rules));
    out.extend(x.rules.handbacks.iter().cloned().map(Line::Handback));
    if !x.rules_off.is_empty() {
        out.push(Line::TakenOffUntold(x.rules_off.clone()));
    }
    out.extend(x.off_on_word.iter().cloned().map(Line::TakenOffOnWord));
    out
}

/// What waits for the human's word: the gates, those that count first, then the open changes. A gate whose promises the human
/// approved on a later page is none of them. The entries of the open
/// list are left out: nearly always some stand there, and no job waits for them.
fn waits_for_the_human(s: &Standing, names: &Glossary) -> Vec<String> {
    let last = s.final_gate.as_ref();
    // Of the final gates that are over only the one opened last can still be approved.
    let is_open = |g: &&GateInfo| {
        !g.approved
            && !g.answered_later
            && (!(g.moved || g.outdated.is_some()) || last == Some(&g.name))
    };
    let gates = s.gates.iter().filter(is_open);
    let gates = gates.filter(|_| s.half_moved.is_empty());
    let gates = gates.map(|g| t("around.check.jobs.gate", &[("gate", &g.name)]));
    let changes = s.open_changes.iter();
    let changes = changes.map(|c| t("around.check.jobs.change", &[("id", &names.named(&c.id))]));
    gates.chain(changes).collect()
}

/// The lines of the rules alone: the caller's own, those for whoever is under it, and how many are set.
pub fn rule_lines(r: &Rules) -> Vec<Line> {
    let mut out: Vec<Line> = r.own.iter().cloned().map(Line::Rule).collect();
    if !r.below.is_empty() {
        out.push(Line::RulesBelow);
    }
    out.extend(r.below.iter().cloned().map(Line::Rule));
    out.extend(r.set.clone().map(Line::RulesSet));
    out
}

/// One sentence for a line.
pub fn sentence(l: &Line) -> String {
    match l {
        Line::Reminder => t("around.check.reminder", &[]),
        Line::NeedsVerdict(ids) => t("around.check.verdict", &[("ids", &ids.join(", "))]),
        Line::OpenChange { id, redo: true, .. } => t("around.check.change_redo", &[("id", id)]),
        Line::OpenChange { id, .. } => t("around.check.change", &[("id", id)]),
        Line::RedoAsked(e) => t("around.check.redo", &[("entry", e)]),
        Line::NoVerification => t("around.check.verify.none", &[]),
        Line::VerificationUnderWay(n) => {
            t("around.check.verify.under_way", &[("n", &n.to_string())])
        }
        Line::VerificationStale => t("around.check.verify.stale", &[]),
        Line::VerificationFailing => t("around.check.verify.failing", &[]),
        Line::VerificationOfNothing => t("around.check.verify.nothing", &[]),
        Line::ListNotCovered(1) => t("around.check.list.one", &[]),
        Line::ListNotCovered(n) => t("around.check.list", &[("n", &n.to_string())]),
        Line::BuildWaits(g) => t("around.check.build_waits", &[("gate", g)]),
        Line::GateWaits(g) => t("around.check.gate.waits", &[("gate", g)]),
        Line::GateOutdated { gate, why, next } => t(
            "around.check.gate.outdated",
            &[("gate", gate), ("why", why), ("next", next)],
        ),
        Line::GateNoLink(g) => t("around.check.gate.nolink", &[("gate", g)]),
        Line::CleanupLeft(keys) => t("around.check.cleanup", &[("keys", &keys.join(", "))]),
        Line::NotCleanedUp(keys) => t("around.check.not_cleaned", &[("keys", &keys.join(", "))]),
        Line::Nobodys(paths) => t("around.check.nobodys", &[("paths", &paths.join(", "))]),
        Line::WorktreesLeft(paths) => {
            let shown = paths.iter().map(|x| crate::util::shell_word(x));
            let shown = shown.collect::<Vec<_>>().join(" ");
            let n = paths.len().to_string();
            let key = match paths.len() {
                1 => "around.check.worktrees_left.one",
                _ => "around.check.worktrees_left",
            };
            t(key, &[("n", &n), ("paths", &shown)])
        }
        Line::HalfMoved(run) => t("around.check.half_moved", &[("run", run)]),
        Line::PolicyEdited => t("around.check.policy", &[]),
        Line::PolicyBroken => t("around.check.policy_broken", &[]),
        Line::LedgerFault(fault) => fault.clone(),
        Line::JobsBack { names, first } if first.is_empty() => {
            t("around.check.jobs", &[("names", &names.join(", "))])
        }
        Line::JobsBack { names, first } => t(
            "around.check.jobs.first",
            &[("names", &names.join(", ")), ("first", &first.join(", "))],
        ),
        Line::Waiting(names) => t("join.check.waiting", &[("branches", &names.join(", "))]),
        Line::TwoSessions(names) => t("join.check.sessions", &[("sessions", &names.join(", "))]),
        Line::GateTurnedDown { gate, why } => t(
            &format!("around.check.gate.turned_down.{}", why.word()),
            &[("gate", gate)],
        ),
        Line::GateMoved(g) => t("join.check.gate", &[("gate", g)]),
        Line::NotSent(n) => t("around.check.not_sent", &[("n", &n.to_string())]),
        Line::WayMissing => t("around.check.way", &[]),
        Line::NobodyWatches => t("around.check.unwatched", &[]),
        Line::RulesWorthKeeping(n) => t("rules.check.worth_keeping", &[("n", &n.to_string())]),
        Line::Rule(r) => rule_sentence(r),
        Line::RulesBelow => t("around.check.rules_below", &[]),
        Line::RulesSet(s) => t(
            match s.n {
                1 => "around.check.rules_set.one",
                _ => "around.check.rules_set",
            },
            &[
                ("n", &s.n.to_string()),
                ("commands", &s.commands.join(", ")),
            ],
        ),
        Line::Handback(HandbackDoubt::Reason { job, duties }) => t(
            "around.check.handback.reason",
            &[("job", job), ("duties", &duties.join(", "))],
        ),
        Line::Handback(HandbackDoubt::Untold { job }) => {
            t("around.check.handback.untold", &[("job", job)])
        }
        Line::Handback(HandbackDoubt::Unsealed { job }) => {
            t("around.check.handback.unsealed", &[("job", job)])
        }
        Line::Handback(HandbackDoubt::NoDuties { job }) => {
            t("around.check.handback.no_duties", &[("job", job)])
        }
        Line::Handback(HandbackDoubt::FailedRun { job, runs }) => t(
            "around.check.handback.failed_run",
            &[("job", job), ("runs", &runs.join(", "))],
        ),
        Line::TakenOffOnWord(said)
        | Line::Check(said)
        | Line::NotInVerified(said)
        | Line::Security(said) => said.clone(),
        Line::TakenOffUntold(rules) => t(
            "around.check.taken_off_untold",
            &[("rules", &rules.join(", "))],
        ),
    }
}

fn rule_sentence(r: &Rule) -> String {
    let whom = |role: &str| match role {
        "" => String::new(),
        role => t("around.check.rule.role", &[("role", role)]),
    };
    match r {
        Rule::OffLimits {
            id,
            what,
            why,
            role,
        } => t(
            "around.check.rule.off_limits",
            &[
                ("id", id),
                ("what", what),
                ("why", why),
                ("whom", &whom(role)),
            ],
        ),
        Rule::Duty {
            name,
            firm: true,
            why,
            role,
        } => t(
            "around.check.rule.duty_firm",
            &[("name", name), ("why", why), ("whom", &whom(role))],
        ),
        Rule::Duty {
            name, why, role, ..
        } => t(
            "around.check.rule.duty",
            &[("name", name), ("why", why), ("whom", &whom(role))],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::{
        decide, Act, Content, Ev, GateKind, Input, JudgeMode, RepoContent, VerifState,
    };

    fn content() -> Content {
        Content {
            repos: vec![RepoContent {
                repo: "r".into(),
                commit: "c".into(),
                files_hash: "h".into(),
            }],
            clean: true,
        }
    }

    fn stand(events: &[Ev]) -> Standing {
        decide(&Input {
            events,
            promises: &[],
            content: &content(),
            mode: JudgeMode::Normal,
        })
    }

    fn base() -> Standing {
        stand(&[])
    }

    #[test]
    fn an_empty_standing_has_an_empty_checklist() {
        assert!(checklist(&base(), &Extra::default()).is_empty());
    }

    #[test]
    fn a_gate_with_a_link_waits_and_one_without_is_missing_its_link() {
        let events = [
            Ev::GateOpened {
                gate: "design".into(),
                kind: GateKind::Design,
                snapshot: vec![],
                shown: vec![],
            },
            Ev::GateOpened {
                gate: "look".into(),
                kind: GateKind::Look,
                snapshot: vec![],
                shown: vec![],
            },
            Ev::PageLinked {
                gate: "design".into(),
            },
        ];
        let l = checklist(&stand(&events), &Extra::default());
        assert_eq!(
            l,
            vec![
                Line::GateWaits("design".into()),
                Line::GateNoLink("look".into())
            ]
        );
    }

    #[test]
    fn an_asked_redo_is_a_line_until_it_is_recorded_redone() {
        let mut events = vec![
            Ev::Decision {
                id: "D-1".into(),
                important: true,
            },
            Ev::Word {
                turn: 1,
                human: true,
                acts: vec![Act::Redo {
                    entries: vec!["D-1".into()],
                }],
            },
        ];
        let l = checklist(&stand(&events), &Extra::default());
        assert!(
            l.contains(&Line::RedoAsked("the decision D-1".into())),
            "{l:?}"
        );
        events.push(Ev::Redone {
            entry: "D-1".into(),
        });
        let l = checklist(&stand(&events), &Extra::default());
        assert!(
            !l.contains(&Line::RedoAsked("the decision D-1".into())),
            "{l:?}"
        );
        assert!(l.contains(&Line::ListNotCovered(1)), "{l:?}");
    }

    #[test]
    fn the_line_of_an_open_change_keeps_its_work_off_the_merged_branch() {
        let text = sentence(&Line::OpenChange {
            id: "P-1".into(),
            kind: ChangeKind::Edited,
            redo: false,
        });
        assert!(text.contains("P-1"));
        assert!(text.contains("branch that is not merged"), "{text}");
    }

    #[test]
    fn the_verification_is_asked_for_only_between_the_design_gate_and_the_final_one() {
        let mut s = base();
        assert!(checklist(&s, &Extra::default()).is_empty());
        s.design_approved = true;
        assert_eq!(checklist(&s, &Extra::default()), vec![Line::NoVerification]);
        let v = |current, passing| VerifState {
            n: 1,
            holder: "h".into(),
            asker: "a".into(),
            current,
            passing,
            of_nothing: false,
        };
        s.verification = Some(v(false, true));
        assert_eq!(
            checklist(&s, &Extra::default()),
            vec![Line::VerificationStale]
        );
        s.verification = Some(v(true, false));
        assert_eq!(
            checklist(&s, &Extra::default()),
            vec![Line::VerificationFailing]
        );
        s.verification = Some(v(true, true));
        assert!(checklist(&s, &Extra::default()).is_empty());
        s.verification = Some(VerifState {
            of_nothing: true,
            ..v(true, true)
        });
        assert_eq!(
            checklist(&s, &Extra::default()),
            vec![Line::VerificationOfNothing]
        );
        s.verification = None;
        s.final_approved = true;
        assert!(checklist(&s, &Extra::default()).is_empty());
    }

    #[test]
    fn what_other_parts_hold_comes_last_in_a_fixed_order() {
        let mut s = base();
        s.cleanup_left = vec!["C-1".into()];
        let l = checklist(
            &s,
            &Extra {
                nobodys: vec!["/w/a".into(), "/w/b".into()],
                cleanup_names: Default::default(),
                policy_edited: true,
                policy_broken: true,
                ledger_fault: Some("L".into()),
                jobs_back: vec!["j-1".into()],
                not_sent: 2,
                ..Extra::default()
            },
        );
        assert_eq!(
            l,
            vec![
                Line::CleanupLeft(vec!["C-1".into()]),
                Line::Nobodys(vec!["/w/a".into(), "/w/b".into()]),
                Line::PolicyEdited,
                Line::PolicyBroken,
                Line::LedgerFault("L".into()),
                Line::JobsBack {
                    names: vec!["j-1".into()],
                    first: vec![]
                },
                Line::NotSent(2)
            ]
        );
    }

    #[test]
    fn every_line_has_a_sentence_from_the_strings() {
        let lines = [
            Line::Reminder,
            Line::NeedsVerdict(vec!["A".into(), "B".into()]),
            Line::OpenChange {
                id: "P".into(),
                kind: ChangeKind::Added,
                redo: false,
            },
            Line::OpenChange {
                id: "P".into(),
                kind: ChangeKind::Added,
                redo: true,
            },
            Line::RedoAsked("E".into()),
            Line::NoVerification,
            Line::VerificationStale,
            Line::VerificationFailing,
            Line::ListNotCovered(3),
            Line::GateWaits("g".into()),
            Line::GateNoLink("g".into()),
            Line::CleanupLeft(vec!["C-1".into(), "C-2".into()]),
            Line::Nobodys(vec!["/w/a".into()]),
            Line::HalfMoved("s/a".into()),
            Line::PolicyEdited,
            Line::PolicyBroken,
            Line::LedgerFault("L".into()),
            Line::JobsBack {
                names: vec!["j-1".into()],
                first: vec![],
            },
            Line::JobsBack {
                names: vec!["j-1".into()],
                first: vec!["g".into()],
            },
            Line::NotSent(2),
        ];
        for l in lines {
            let s = sentence(&l);
            assert!(!s.is_empty() && !s.contains('{'), "{l:?}: {s}");
            assert!(!s.contains('\u{2014}'), "{s}");
        }
        assert!(sentence(&Line::NeedsVerdict(vec!["A".into(), "B".into()])).contains("A, B"));
    }

    #[test]
    fn the_leads_tools_come_last_and_each_has_its_words() {
        let duty = |firm, role: &str| Rule::Duty {
            name: "review".into(),
            firm,
            why: "Two people read each change.".into(),
            role: role.into(),
        };
        let limit = Rule::OffLimits {
            id: "H-3".into(),
            what: "writes to crates/bf".into(),
            why: "It is being moved.".into(),
            role: String::new(),
        };
        let x = Extra {
            not_sent: 1,
            way_missing: true,
            nobody_watches: true,
            rules: Rules {
                own: vec![limit, duty(true, "")],
                below: vec![duty(false, "tester")],
                set: Some(RulesSet {
                    n: 3,
                    commands: vec!["`bf hooks list`".into()],
                }),
                handbacks: vec![
                    HandbackDoubt::Reason {
                        job: "j-1".into(),
                        duties: vec!["review".into()],
                    },
                    HandbackDoubt::NoDuties { job: "j-2".into() },
                ],
            },
            rules_off: vec!["H-4".into(), "the duty review".into()],
            ..Extra::default()
        };
        let said: Vec<String> = checklist(&base(), &x).iter().map(sentence).collect();
        assert_eq!(
            said[1..],
            [
                "how this gets built: not decided",
                "a build runs with no watch",
                "Off limits by H-3: writes to crates/bf. Why: It is being moved.",
                "Show the duty review before you hand back. It is firm. Why: Two people read each change.",
                "For the sessions and agents under you:",
                "Show the duty review before you hand back, for the role tester. It is a reminder. Why: Two people read each change.",
                "3 rules are set for others. They are listed by `bf hooks list`. Take off each one that did its work.",
                "The hand-back of j-1 gives a reason in place of a proof for: review.",
                "The hand-back of j-2 lists no duties, and some apply to it.",
                "Taken off by someone the engine could not tell: H-4, the duty review.",
            ]
        );
    }

    #[test]
    fn what_is_left_after_the_final_approval_is_not_cleaned_up() {
        let mut s = base();
        s.cleanup_left = vec!["C-1".into()];
        s.final_approved = true;
        let got = checklist(&s, &Extra::default());
        assert_eq!(got, vec![Line::NotCleanedUp(vec!["C-1".into()])]);
        assert!(
            sentence(&got[0]).starts_with("Not cleaned up"),
            "{}",
            sentence(&got[0])
        );
    }
}
