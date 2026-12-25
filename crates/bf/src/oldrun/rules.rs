//! What became of the rules the human accepted in an old run. The move alone puts none of them in force: each one is in
//! force because its text stands in a rule file in force, or it waits on the human's list as a proposal, or the
//! human closed that proposal without asking for the rule. Any other one is a gap of the move.

use super::by_hand::ByHand;
use super::facts::Rule;
use crate::refusal::R;
use crate::rulefiles::rule::Level;
use crate::rulefiles::{propose, quick, rule, stands};
use crate::store::Project;
use crate::strings;
use serde::Serialize;
use std::collections::BTreeMap;

/// Where an accepted rule of the old run stands now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Now {
    InForce {
        file: String,
        /// The headings it stands under there. They can turn it around, so they are named.
        under: Vec<String>,
    },
    Proposed {
        proposal: String,
        level: String,
    },
    Declined {
        proposal: String,
    },
    Nowhere,
}

/// A proposal that names the old rule it comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    pub proposal: String,
    /// The old run, and the id the rule had there.
    pub run: String,
    pub old_id: String,
    pub text: String,
    pub level: String,
    /// It waits on the human's list. Otherwise the human closed it, or its text came into force.
    pub waits: bool,
    /// A word of the human closed it.
    pub closed: bool,
}

/// The rule files in force and the proposals that name an old rule.
#[derive(Clone, Debug, Default)]
pub struct Standing {
    pub files: Vec<(String, String)>,
    pub carried: Vec<Carried>,
}

impl Standing {
    /// What the project says now, for an old run that moves into `space`. Where that space is not known, only the rules of
    /// the whole factory count. It writes nothing.
    pub fn of(p: &Project, space: Option<&str>) -> R<Standing> {
        let q = quick::fresh(p)?;
        let waits: Vec<String> = propose::waiting(p, &q).into_iter().map(|w| w.id).collect();
        let sealed = q.proposals.iter().map(|x| {
            (
                x.id.clone(),
                x.path.clone(),
                x.step.rule.clone(),
                x.carried.clone(),
            )
        });
        let own = propose::own_proposals(p)
            .into_iter()
            .map(|x| (x.id, x.path, x.step.rule, x.carried));
        let carried = sealed.chain(own).filter_map(|(id, path, words, from)| {
            let from = from?;
            // One for another space covers nothing here. An older one for the whole factory does.
            let level = Level::of_path(&q.prefix, &path);
            let elsewhere = matches!((&level, space), (Level::Space(of), Some(s)) if of != s);
            if elsewhere {
                return None;
            }
            Some(Carried {
                waits: waits.contains(&id),
                closed: q.closed.contains_key(&id),
                proposal: id,
                run: from.run,
                old_id: from.rule,
                text: words.unwrap_or_default(),
                level: level.word().to_string(),
            })
        });
        Ok(Standing {
            carried: carried.collect(),
            files: stands::in_force(p, &q, space),
        })
    }

    /// The proposals that carry a rule of this run and wait for the human's answer, each with the old id: those made for
    /// the run, and those that `rules`, what the check found of each rule, rests on.
    pub fn waiting(&self, run: &str, rules: &[(String, Now)]) -> BTreeMap<String, String> {
        let of_run = self.carried.iter().filter(|c| c.waits && c.run == run);
        let found = rules.iter().filter_map(|(id, now)| match now {
            Now::Proposed { proposal, .. } => Some((proposal.clone(), id.clone())),
            _ => None,
        });
        let made = of_run.map(|c| (c.proposal.clone(), c.old_id.clone()));
        made.chain(found).collect()
    }

    /// Where a text stands that was written by hand into an old rule file. Its own words count in a file in force only
    /// under the headings that they had.
    pub fn now_by_hand(&self, run: &str, old: &ByHand) -> Now {
        let mut files = self.files.iter().filter(|_| !old.under.is_empty());
        match files.find(|(_, text)| stands::stands_under(&old.under, &old.words, text)) {
            Some((file, _)) => Now::InForce {
                file: file.clone(),
                under: old.under.clone(),
            },
            None => self.now(run, &old.as_rule()),
        }
    }

    /// Where the rule `old` of the old run `run` stands. Rules are numbered within a space, so a proposal that another run of
    /// the same space brought is one of the same rule.
    pub fn now(&self, run: &str, old: &Rule) -> Now {
        let words = rule::one_line(&old.text);
        let mut files = self.files.iter();
        let found = files.find_map(|(file, text)| {
            let mut under = stands::find_in(&words, text)?;
            // The heading that the engine puts above added rules turns nothing around.
            let own = strings::t("rules.heading", &[]);
            if under.last() == Some(&own) {
                under.clear();
            }
            Some(Now::InForce {
                file: file.clone(),
                under,
            })
        });
        if let Some(found) = found {
            return found;
        }
        let space = |run: &str| run.split('/').next().unwrap_or("").to_string();
        let text = rule::one_line(&old.text);
        let of_it = |c: &&Carried| {
            c.old_id == old.id
                && space(&c.run) == space(run)
                // An old log may hold no text for the rule. Its id alone says then which one it is.
                && (text.is_empty() || rule::one_line(&c.text) == text)
        };
        let mine: Vec<&Carried> = self.carried.iter().filter(of_it).collect();
        if let Some(c) = mine.iter().find(|c| c.waits) {
            return Now::Proposed {
                proposal: c.proposal.clone(),
                level: c.level.clone(),
            };
        }
        match mine.iter().rev().find(|c| c.closed) {
            Some(c) => Now::Declined {
                proposal: c.proposal.clone(),
            },
            None => Now::Nowhere,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(text: &str) -> Rule {
        Rule {
            id: "P-1".into(),
            how: "accepted".into(),
            text: text.into(),
            ..Rule::default()
        }
    }

    fn proposal(id: &str, waits: bool, closed: bool) -> Carried {
        Carried {
            proposal: id.into(),
            run: "x/one".into(),
            old_id: "P-1".into(),
            text: "Ask first.".into(),
            level: "factory".into(),
            waits,
            closed,
        }
    }

    fn now(files: &[(&str, &str)], carried: &[Carried], rule: &Rule) -> Now {
        let files = files.iter().map(|(f, t)| (f.to_string(), t.to_string()));
        let all = Standing {
            files: files.collect(),
            carried: carried.to_vec(),
        };
        all.now("x/two", rule)
    }

    #[test]
    fn an_accepted_rule_is_in_force_or_proposed_or_declined_or_nowhere() {
        let ask = rule("Ask  first.");
        let waiting = proposal("RP-1", true, false);
        let closed = proposal("RP-1", false, true);
        let proposed = |id: &str| Now::Proposed {
            proposal: id.into(),
            level: "factory".into(),
        };
        assert_eq!(now(&[], &[], &ask), Now::Nowhere);
        let file = [("CLAUDE.md", "# Rules\n\n- Ask\n  first.\n")];
        let in_force = Now::InForce {
            file: "CLAUDE.md".into(),
            under: vec!["Rules".into()],
        };
        assert_eq!(now(&file, std::slice::from_ref(&closed), &ask), in_force);
        assert_eq!(
            now(&[], std::slice::from_ref(&waiting), &ask),
            proposed("RP-1")
        );
        let declined = Now::Declined {
            proposal: "RP-1".into(),
        };
        assert_eq!(now(&[], std::slice::from_ref(&closed), &ask), declined);
        // One that was closed and proposed again waits.
        let again = [closed, proposal("RP-2", true, false)];
        assert_eq!(now(&[], &again, &ask), proposed("RP-2"));
        // A proposal that neither waits nor was closed by the human settles nothing.
        assert_eq!(
            now(&[], &[proposal("RP-1", false, false)], &ask),
            Now::Nowhere
        );
    }

    #[test]
    fn every_open_proposal_of_the_run_waits_and_so_does_one_that_a_rule_rests_on() {
        let mut other = proposal("RP-3", true, false);
        other.run = "x/three".into();
        let all = Standing {
            files: Vec::new(),
            carried: vec![
                proposal("RP-1", true, false),
                proposal("RP-2", false, true),
                other,
            ],
        };
        let ids = |rules: &[(String, Now)]| -> Vec<String> {
            all.waiting("x/one", rules).into_keys().collect()
        };
        assert_eq!(ids(&[]), ["RP-1"]);
        let on = Now::Proposed {
            proposal: "RP-3".into(),
            level: "space".into(),
        };
        let rules = [("P-1".to_string(), on), ("P-2".to_string(), Now::Nowhere)];
        assert_eq!(ids(&rules), ["RP-1", "RP-3"]);
    }

    #[test]
    fn a_proposal_of_another_text_id_or_space_is_not_the_rule() {
        let waiting = proposal("RP-1", true, false);
        assert_eq!(
            now(&[], std::slice::from_ref(&waiting), &rule("Never ask.")),
            Now::Nowhere
        );
        let mut other = rule("Ask first.");
        other.id = "P-2".into();
        assert_eq!(
            now(&[], std::slice::from_ref(&waiting), &other),
            Now::Nowhere
        );
        let mut elsewhere = waiting.clone();
        elsewhere.run = "y/one".into();
        assert_eq!(now(&[], &[elsewhere], &rule("Ask first.")), Now::Nowhere);
        // Where the old log holds no text, the id says which rule it is.
        assert!(matches!(
            now(&[], &[waiting], &rule("")),
            Now::Proposed { .. }
        ));
    }
}
