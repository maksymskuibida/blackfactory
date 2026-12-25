//! `bf rule propose`: a rule worth keeping goes on the list for the human as a proposal, for the factory or for one
//! space. The rule file stays as it is. The proposal comes into force like any other one: the human asks for it, and the
//! judge finds that their words do.
//!
//! A proposal that adds, changes or takes out one rule keeps the rule's own words beside both texts of the file. The
//! accepted text can change while the proposal waits, and the step is then made in the text of that moment, so that no
//! other rule is lost with it.

use super::layer;
use super::propose::{next_number, own_proposals, payload, settle, Change, ACT};
use super::quick::{self, Quick};
use super::sha_of;
use super::stands::{self, Stuck};
use super::watch::{canon, prefix_of, roots_in, stands_for_other, Watch, LIMIT};
use crate::context::record::append_many_at;
use crate::events::{Place, RULEFILE_PROPOSED};
use crate::facts::own_lines as own;
use crate::refusal::{from_key, R};
use crate::remote::own::{is_rule, space_of, space_of_rules, space_rules, RULE_ROOTS};
pub use crate::state::rulefiles::step::{
    carried_of, holds, in_force, is_archived, is_done, is_done_in, made_in, one_line, step_of,
    text_now, with_rule,
};
pub use crate::store::accepted::{Carried, Step};
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Where a proposed rule holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Level {
    /// Every space and intent of the factory.
    Factory,
    /// The intents of this space.
    Space(String),
}

impl Level {
    /// The level of a rule in the file at `path`, whatever a line says: an older one may name a level that is none now.
    pub fn of_path(prefix: &str, path: &str) -> Level {
        match space_of(&format!("{prefix}factory"), path) {
            Some(space) => Level::Space(space.to_string()),
            None => Level::Factory,
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Level::Factory => "factory",
            Level::Space(_) => "space",
        }
    }

    /// The level in words, for a sentence.
    pub fn shown(&self) -> String {
        match self {
            Level::Factory => t("rules.level.factory", &[]),
            Level::Space(space) => t("rules.level.space", &[("space", space)]),
        }
    }
}

/// What a proposal changes in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// One rule more, changed or gone.
    One(Step),
    /// This text in the place of the whole file.
    Whole(String),
}

/// What a look into the old run found of a carried rule, as the line of the proposal holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Its human accepted it there, in these words.
    Accepted,
    /// Its human accepted a rule of that id there, and the old log holds no words of it.
    NoWords,
    /// It was written by hand into a rule file of that run.
    ByHand,
    /// The same, and its human accepted some edit of that file by hand.
    ByHandAccepted,
}

impl Found {
    pub fn word(self) -> &'static str {
        match self {
            Found::Accepted => "accepted",
            Found::NoWords => "no-words",
            Found::ByHand => "by-hand",
            Found::ByHandAccepted => "by-hand-accepted",
        }
    }
}

/// The key of the sentence for the human on where a carried rule comes from. Where nothing was found, as on a machine that
/// does not have the run, the sentence says that nothing was checked.
pub fn from_key_of(found: Option<&str>) -> &'static str {
    match found {
        Some("accepted") => "rules.entry.carried",
        Some("no-words") => "rules.entry.carried_no_words",
        Some("by-hand") => "rules.entry.by_hand",
        Some("by-hand-accepted") => "rules.entry.by_hand_accepted",
        _ => "rules.entry.carried_unchecked",
    }
}

/// Whether a proposal that carries `there` stands for one that carries `mine` too. One old id is never hidden behind a
/// proposal that does not name it.
pub fn stands_for(there: Option<&Carried>, mine: Option<&Carried>) -> bool {
    mine.is_none() || there == mine
}

/// What the command was given.
#[derive(Clone, Debug)]
pub struct New {
    pub level: Level,
    /// The rule file at the level of the factory, or none for the instruction file of the repository.
    pub file: Option<String>,
    /// The spaces that exist. The rules of another one would reach nobody.
    pub spaces: Vec<String>,
    pub what: What,
    pub why: String,
    /// The run of an earlier engine that the rule comes from.
    pub carried: Option<Carried>,
    /// What the old run says of it. None where this machine does not have the run.
    pub found: Option<Found>,
    /// The layer it stood in there, where the run says it.
    pub layer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposed {
    pub id: String,
    pub path: String,
    pub level: Level,
    /// The same proposal was there before.
    pub known: bool,
    /// The human closed it, so it is on no list.
    pub closed: bool,
}

/// The rule file of a space, as the lines name it.
pub fn file_of_space(prefix: &str, space: &str) -> String {
    space_rules(&format!("{prefix}factory"), space)
}

/// The path of the target from the top of the repository, as the lines name it. The checkout may stand on another
/// branch, so nothing is asked of the files.
fn target(p: &Project, q: &Quick, file: Option<&str>) -> R<String> {
    let given = file.unwrap_or(RULE_ROOTS[0]).trim();
    let prefix = prefix_of(p);
    let policy = match q.begun() {
        true => q.policy(),
        false => super::watch::advice_now(p),
    };
    let below = given.trim_start_matches("./");
    // A whole path is one below the top, which stands as many folders above the project as the prefix has.
    let above = p.root.ancestors().nth(prefix.matches('/').count());
    let roots = roots_in(above.unwrap_or(&p.root), policy.as_deref());
    let whole = above.and_then(|top| std::path::Path::new(given).strip_prefix(top).ok());
    let whole = whole.map(|x| x.to_string_lossy().to_string());
    let factory = format!("{prefix}factory");
    [
        Some(below.to_string()),
        Some(format!("{prefix}{below}")),
        whole,
    ]
    .into_iter()
    .flatten()
    // A rules folder is no file to write a rule into.
    .find(|x| {
        is_rule(&factory, &roots, x)
            && x != RULE_ROOTS[2]
            && !above.is_some_and(|top| top.join(x).is_dir())
    })
    .ok_or_else(|| from_key("rules.propose.no_rule_file", &[("path", given)]))
}

/// Write one proposal down and leave the file alone.
pub fn propose(p: &Project, session: &str, new: &New) -> R<Proposed> {
    let q = settle(p)?;
    let reader = crate::reader::is_reader(p);
    if !q.begun() && !reader {
        return Err(from_key("rules.propose.no_watch", &[]));
    }
    let prefix = prefix_of(p);
    let path = match &new.level {
        Level::Factory => target(p, &q, new.file.as_deref())?,
        Level::Space(space) if new.spaces.contains(space) => file_of_space(&prefix, space),
        Level::Space(space) => {
            return Err(from_key("rules.propose.no_space", &[("space", space)]));
        }
    };
    if let Some(space) = space_of_rules(&format!("{prefix}factory"), &path) {
        let places = [("space", space), ("path", path.as_str())];
        if new.level == Level::Factory {
            return Err(from_key("rules.propose.of_space", &places));
        }
        if is_archived(&q, &path) {
            return Err(from_key("rules.propose.archived", &places));
        }
    }
    // What a machine without the key reads is the file, while its log accepts no text.
    let old = match q.begun() {
        true => q.accepted(&path),
        false => Watch::open(p, None).and_then(|w| w.now(&path)),
    };
    if stands_for_other(old.as_deref()) {
        return Err(from_key("rules.propose.no_text", &[("path", &path)]));
    }
    // The judge's yes would not bring the text into a file that the engine does not write.
    let link = q.files.get(&path).and_then(|h| h.link.as_deref());
    if super::turn::watch_of(p, &q).is_some_and(|w| !w.can_be_written(&path, link)) {
        return Err(from_key("rules.propose.link", &[("path", &path)]));
    }
    let step = match &new.what {
        What::One(step) => Step {
            rule: step.rule.as_deref().map(one_line),
            replaces: step.replaces.as_deref().map(stands::bare),
            layer: new.carried.as_ref().map(|_| {
                let layer = new.layer.as_deref().unwrap_or("");
                layer::name_of(layer)
            }),
        },
        What::Whole(_) => Step::default(),
    };
    let text = match &new.what {
        What::Whole(text) => canon(&q.prefix, &path, Some(text.clone())),
        What::One(_) => Some(stepped(&q, &path, old.as_deref(), &step)?),
    };
    if text == old {
        return Err(from_key("rules.propose.same", &[("path", &path)]));
    }
    let unreadable = |t: &String| t.len() as u64 > LIMIT || t.contains('\0');
    if text.as_ref().is_some_and(unreadable) {
        return Err(from_key("rules.propose.too_large", &[("path", &path)]));
    }
    let level = Level::of_path(&prefix, &path);
    let change = Change {
        path: path.clone(),
        back: old.clone(),
        old,
        new: text,
    };
    let mut line = payload(p, &change, session);
    line["level"] = json!(level.word());
    line["why"] = json!(new.why);
    for (name, words) in [
        ("rule", &step.rule),
        ("replaces", &step.replaces),
        ("layer", &step.layer),
    ] {
        if let Some(words) = words {
            line[name] = json!(words);
        }
    }
    if let Some(from) = &new.carried {
        line["carried"] = json!(from);
        if let Some(found) = new.found {
            line["carried_as"] = json!(found.word());
        }
    }
    let (id, known, closed) = match reader {
        true => write_own(p, &q, session, &change, line)?,
        false => write_sealed(p, &change, line)?,
    };
    Ok(Proposed {
        id,
        path,
        level,
        known,
        closed,
    })
}

/// The text of a file with one step made in it, or why it cannot be made there.
fn stepped(q: &Quick, path: &str, old: Option<&str>, step: &Step) -> R<String> {
    if path.ends_with(".toml") {
        return Err(from_key("rules.propose.settings", &[("path", path)]));
    }
    let text = made_in(step, old).map_err(|why| {
        let of = step.replaces.as_deref().unwrap_or("");
        let key = match why {
            Stuck::NotThere => "rules.propose.not_a_rule",
            Stuck::NotAlone => "rules.propose.not_alone",
        };
        from_key(key, &[("path", path), ("rule", of)])
    })?;
    let Some(rule) = &step.rule else {
        return Ok(text);
    };
    // The new words may be a part of the old ones, so a changed rule is looked for beside the one it replaces.
    let there = match &step.replaces {
        None => in_force(q, path, rule),
        Some(old_rule) if stands::bare(rule) == *old_rule => {
            return Err(from_key("rules.propose.same", &[("path", path)]));
        }
        Some(old_rule) => {
            let mut beside = q.clone();
            if let Some(held) = beside.files.get_mut(path) {
                held.text = stands::swapped(old.unwrap_or(""), old_rule, None).ok();
            }
            in_force(&beside, path, rule)
        }
    };
    match there {
        Some(there) => Err(from_key("rules.propose.in_force", &[("path", &there)])),
        None => Ok(text),
    }
}

/// Whether two proposals for one file say the same: the same step, or the same two texts.
pub(super) fn same(a: (&Step, &str, &str), b: (&Step, &str, &str)) -> bool {
    let texts = a.1 == b.1 && a.2 == b.2;
    // Only a machine that has the old run knows the layer of its rules, so that makes no other step.
    let step = a.0.rule == b.0.rule && a.0.replaces == b.0.replaces;
    texts || (a.0.is_one() && step)
}

type Written = (String, bool, bool);

/// The proposal of this rule that an intent of the space is under already, whether it waits or the human closed it: in the
/// rules of the space first, and then in any rule file of the factory. It is the look that [`propose`] takes before it
/// writes, so that a rule set for one intent goes around no answer of the human.
pub fn proposed_above(p: &Project, space: &str, words: &str) -> R<Option<Proposed>> {
    let q = settle(p)?;
    let prefix = prefix_of(p);
    let own = own_proposals(p);
    let all = q.proposals.iter().map(|x| &x.path);
    let all = all.chain(own.iter().map(|w| &w.path));
    let of_factory = all.filter(|path| Level::of_path(&prefix, path) == Level::Factory);
    let of_factory: BTreeSet<String> = of_factory.cloned().collect();
    let step = Step {
        rule: Some(one_line(words)),
        ..Step::default()
    };
    for path in std::iter::once(file_of_space(&prefix, space)).chain(of_factory) {
        let old = q.accepted(&path);
        // Where the rule cannot be added, as in the policy file, only its words are compared: no proposal leaves a text as it is.
        let new = stepped(&q, &path, old.as_deref(), &step).ok();
        let new = new.or_else(|| old.clone());
        let change = Change {
            path: path.clone(),
            back: None,
            old,
            new,
        };
        let line = json!({"rule": step.rule});
        if let Some((id, known, closed)) = known(p, &q, &change, &line) {
            return Ok(Some(Proposed {
                id,
                level: Level::of_path(&prefix, &path),
                path,
                known,
                closed,
            }));
        }
    }
    Ok(None)
}

/// The proposal that says the same already.
fn known(p: &Project, q: &Quick, c: &Change, line: &Value) -> Option<Written> {
    let (step, from) = (step_of(line), carried_of(line));
    let named = |there: &Option<Carried>| stands_for(there.as_ref(), from.as_ref());
    let (old, new) = (c.old_sha(), c.new_sha());
    let mine = (&step, old.as_str(), new.as_str());
    let sealed = q.proposals.iter();
    let sealed = sealed.filter(|x| x.path == c.path && named(&x.carried));
    let sealed = sealed
        .filter(|x| same(mine, (&x.step, &x.old_sha, &x.new_sha)))
        // A rule that was in force once and was taken out since can be proposed again.
        .filter(|x| x.open || q.closed.contains_key(&x.id))
        .map(|x| (x.id.clone(), true, !x.open));
    let own = own_proposals(p)
        .into_iter()
        .filter(|w| w.path == c.path && named(&w.carried));
    let own = own.filter_map(|w| {
        let (old, new) = (sha_of(w.old.as_deref()), sha_of(w.new.as_deref()));
        let is_same = same(mine, (&w.step, &old, &new));
        let closed = q.closed.contains_key(&w.id);
        is_same.then_some((w.id, true, closed))
    });
    // A proposal that waits counts before one that was closed.
    sealed.chain(own).min_by_key(|(_, _, closed)| *closed)
}

fn write_sealed(p: &Project, c: &Change, mut line: Value) -> R<Written> {
    let _lock = Place::Workspace.lock(p)?;
    let q = quick::fresh(p)?;
    if let Some(there) = known(p, &q, c, &line) {
        return Ok(there);
    }
    let id = format!("RP-{}", next_number(&q));
    line["id"] = json!(id);
    append_many_at(
        p,
        Place::Workspace,
        vec![(RULEFILE_PROPOSED.to_string(), line)],
    )?;
    quick::fresh(p)?;
    Ok((id, false, false))
}

/// The same on a machine without the key: a line without a seal in the session's own file.
fn write_own(p: &Project, q: &Quick, session: &str, c: &Change, line: Value) -> R<Written> {
    if let Some(there) = known(p, q, c, &line) {
        return Ok(there);
    }
    let who = own::identity((!session.is_empty()).then_some(session));
    Ok((own::write(p, &who, ACT, line)?, false, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_found_however_its_lines_are_broken_and_only_as_a_whole() {
        let text = "# Rules\n\n- Use tabs in\n  shell   scripts.\n";
        assert!(holds(text, "Use tabs in shell scripts."));
        assert!(holds(text, "- Use tabs in shell scripts."));
        for other in ["Use tabs", "Use tab", "se tabs in", "Use spaces", "", "  "] {
            assert!(!holds(text, other), "{other}");
        }
    }

    #[test]
    fn a_rule_goes_to_the_end_under_a_heading_of_its_own() {
        let with = |text: &str, rule: &str| with_rule(Some(text), rule);
        assert_eq!(with_rule(None, "A."), "# Added rules\n\n- A.\n");
        assert_eq!(
            with("# Added rules\n\n- A.\n", "B."),
            "# Added rules\n\n- A.\n- B.\n"
        );
        assert_eq!(
            with("# Added rules\n\n- A.\n", "A."),
            "# Added rules\n\n- A.\n"
        );
        // The rule goes on with no list that a line or a heading before it may turn around.
        for (text, heading) in [
            ("Never do these:\n\n- X.\n", "# Added rules"),
            ("# R\n\n## Never do any of these\n\n- X.\n", "# Added rules"),
            ("## Never do any of these\n\n- X.\n", "## Added rules"),
            (
                "# Added rules\n\n- A.\n\nNever do these:\n\n- X.\n",
                "# Added rules",
            ),
        ] {
            assert_eq!(with(text, "B."), format!("{text}\n{heading}\n\n- B.\n"));
        }
        assert_eq!(one_line(" - Two\n  words. "), "Two words.");
    }
}
