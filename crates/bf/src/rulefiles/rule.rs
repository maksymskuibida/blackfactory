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
use crate::events::{append_many_at, Place, RULEFILE_PROPOSED};
use crate::reader::own;
use crate::refusal::{from_key, R};
use crate::remote::own::{is_rule, space_of, space_of_rules, space_rules, RULE_ROOTS};
use crate::store::Project;
use crate::strings::t;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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

/// The one step that a proposal makes in the rules of its file. Without one the proposal brings a whole text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The rule that it brings, in these words.
    pub rule: Option<String>,
    /// The rule that stands there, which it changes, or takes out when it brings none.
    pub replaces: Option<String>,
    /// For a rule of an earlier run the layer it stood in there, which the engine writes under it.
    #[serde(default)]
    pub layer: Option<String>,
}

impl Step {
    pub fn of(line: &Value) -> Step {
        let of = |k: &str| line[k].as_str().map(str::to_string);
        Step {
            rule: of("rule"),
            replaces: of("replaces"),
            // A line without a seal can hold any words there. An older engine wrote none of a carried rule.
            layer: match of("layer") {
                Some(layer) => Some(layer::name_of(&layer)),
                None => (line["carried"].is_object() && line["rule"].is_string())
                    .then(|| layer::UNKNOWN.to_string()),
            },
        }
    }

    pub fn is_one(&self) -> bool {
        self.rule.is_some() || self.replaces.is_some()
    }

    /// The text with the step made in it.
    pub fn made_in(&self, text: Option<&str>) -> Result<String, Stuck> {
        match (&self.replaces, &self.rule) {
            (Some(old), new) => stands::swapped(text.unwrap_or(""), old, new.as_deref()),
            (None, Some(rule)) => Ok(with_carried(text, rule, self.layer.as_deref())),
            (None, None) => Ok(text.unwrap_or("").to_string()),
        }
    }

    /// Whether the rule that the step changes or takes out went another way when `text` replaced `before`.
    pub fn is_overtaken(&self, before: &str, text: &str) -> bool {
        let Some(old) = &self.replaces else {
            return false;
        };
        let made = match &self.rule {
            Some(new) => stands::has_piece(text, new),
            None => stands::only_less(text, before),
        };
        stands::has_piece(before, old) && !stands::has_piece(text, old) && !made
    }

    /// Whether a step that was overtaken still is in this text: its old rule is not back, and its new one is not there.
    pub fn stays_overtaken(&self, text: &str) -> bool {
        let there = |rule: &Option<String>| {
            let rule = rule.as_deref();
            rule.is_some_and(|r| stands::has_piece(text, r))
        };
        !there(&self.replaces) && !there(&self.rule)
    }

    /// Whether this text leaves the step nothing to do: it holds the new rule, or no longer the one to change.
    pub fn is_done_in(&self, text: &str) -> bool {
        match (&self.replaces, &self.rule) {
            (Some(old), _) => !stands::has_piece(text, old),
            (None, Some(rule)) => holds(text, rule),
            (None, None) => false,
        }
    }
}

/// Whether the step has nothing left to do for the file at `path`.
pub fn is_done(q: &Quick, path: &str, step: &Step) -> bool {
    match (&step.replaces, &step.rule) {
        (Some(_), _) => q
            .files
            .get(path)
            .is_some_and(|h| step.is_done_in(h.text.as_deref().unwrap_or(""))),
        (None, Some(rule)) => in_force(q, path, rule).is_some(),
        (None, None) => false,
    }
}

/// Whether the file at `path` holds the rules of a space that is archived. They reach nobody, and nothing is proposed
/// there until the space is back.
pub fn is_archived(q: &Quick, path: &str) -> bool {
    space_of_rules(&format!("{}factory", q.prefix), path).is_some_and(|s| q.archived.contains(s))
}

/// What a proposal changes in its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// One rule more, changed or gone.
    One(Step),
    /// This text in the place of the whole file.
    Whole(String),
}

/// The rule of an earlier engine's run that a proposal carries over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    /// The run, as `<space>/<intent>`.
    pub run: String,
    /// The id that the rule had there.
    pub rule: String,
}

impl Carried {
    pub fn of(line: &Value) -> Option<Carried> {
        serde_json::from_value(line["carried"].clone()).ok()
    }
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

/// The words of a rule on one line, with no list mark before them.
pub fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    let bare = line.strip_prefix("- ").or(line.strip_prefix("* "));
    bare.unwrap_or(&line).to_string()
}

/// Whether the text holds the rule as a rule of its own, however its lines are broken: see [`super::stands`].
pub fn holds(text: &str, rule: &str) -> bool {
    super::stands::find_in(&one_line(rule), text).is_some()
}

/// The rule file in force that holds the rule in the same words, when one does, for a rule that is meant for the file at
/// `path`. What a space holds says nothing of another space and nothing of the whole factory, so it counts only for that
/// space.
pub fn in_force(q: &Quick, path: &str, rule: &str) -> Option<String> {
    let factory = format!("{}factory", q.prefix);
    let mine = space_of(&factory, path);
    let mut files = q
        .files
        .iter()
        .filter(|(there, _)| space_of(&factory, there).is_none_or(|s| Some(s) == mine));
    files
        .find(|(_, h)| {
            let text = h.text.as_deref().filter(|t| !stands_for_other(Some(t)));
            text.is_some_and(|t| holds(t, rule))
        })
        .map(|(path, _)| path.clone())
}

/// The heading of a line, as the number of its signs and its words.
fn heading_of(line: &str) -> Option<(usize, &str)> {
    let words = line.trim_start_matches('#');
    let n = line.len() - words.len();
    (n > 0 && words.starts_with(' ')).then(|| (n, words.trim()))
}

/// The text of a file with the rule as one item more, under a heading of its own at the end. What the file says last may
/// turn a list around, such as "Never do these:", so the rule never goes on with it. The heading is of the highest rank
/// in the file, so it stands below no other one. Later rules go under the same heading.
pub fn with_rule(text: Option<&str>, rule: &str) -> String {
    let text = text.unwrap_or("");
    if holds(text, rule) {
        return text.to_string();
    }
    let own = t("rules.heading", &[]);
    let before = text.trim_end();
    let last = before
        .lines()
        .enumerate()
        .filter(|(_, l)| heading_of(l).is_some())
        .last();
    let goes_on = last.is_some_and(|(at, _)| {
        let mut below = before.lines().skip(at);
        let ours = below
            .next()
            .and_then(heading_of)
            .is_some_and(|(_, w)| w == own);
        let is_item = |l: &str| l.trim().is_empty() || l.starts_with("- ") || l.starts_with("  ");
        ours && below.all(is_item)
    });
    if goes_on {
        let bare = last.is_some_and(|(at, _)| at + 1 == before.lines().count());
        let gap = if bare { "\n\n" } else { "\n" };
        return format!("{before}{gap}- {rule}\n");
    }
    let rank = before.lines().filter_map(heading_of).map(|(n, _)| n).min();
    let signs = "#".repeat(rank.unwrap_or(1));
    let gap = if before.is_empty() { "" } else { "\n\n" };
    format!("{before}{gap}{signs} {own}\n\n- {rule}\n")
}

/// The same for a rule of an earlier run, with the engine's own line on its layer under it.
fn with_carried(text: Option<&str>, rule: &str, layer: Option<&str>) -> String {
    let out = with_rule(text, rule);
    match layer {
        // A rule that stands there already stays as it is. A new one is the last line.
        Some(layer) if Some(&*out) != text => format!("{out}  {}\n", layer::sentence(layer)),
        _ => out,
    }
}

/// The text that a proposal is to bring: for one step the accepted text of now with the step made, and else the text
/// that was written down. A step that can no longer be made leaves the accepted text.
pub fn text_now(q: &Quick, path: &str, step: &Step, written: Option<String>) -> Option<String> {
    if !step.is_one() {
        return written;
    }
    let now = q.accepted(path);
    match step.made_in(now.as_deref()) {
        Ok(text) => Some(text),
        Err(_) => now,
    }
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
    let text = step.made_in(old).map_err(|why| {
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

/// The proposal that says the same already.
fn known(p: &Project, q: &Quick, c: &Change, line: &Value) -> Option<Written> {
    let (step, from) = (Step::of(line), Carried::of(line));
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
