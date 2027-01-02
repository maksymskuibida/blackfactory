//! What the list for the human shows of the rule files, and what their word does with it. These entries belong to the
//! project, so they show in every intent. The deciding function never sees them: they join its list afterwards, as
//! the lines without a seal do. None of them holds a gate or keeps an intent from being finished.

use super::of_intent as intent_rules;
use super::plain_answer::{by_name, keeps_edit, About};
use super::propose::{self, changes, other_form, state, waiting, Change};
use super::quick::{self, Quick};
use super::rule::{is_archived, text_now, Level, Step};
use super::turn::{outside, watch_of};
use super::watch::{shown, Watch};
use super::{accepted_line, sha_of};
use crate::context::record::append_many_at;
use crate::events::{Place, FIRST_SEAL, RULEFILE_ACCEPTED, RULEFILE_CLOSED, RULEFILE_PROPOSED};
use crate::flow::decide::{Open, Standing};
use crate::flowcmd::events::EntryText;
use crate::flowcmd::gather::Gathered;
use crate::flowcmd::word::says_keep;
use crate::refusal::{from_key, R};
use crate::remote::own::space_of_rules;
use crate::state::own_words;
use crate::state::rulefiles::in_force::{closed_text, CLOSED_TEXTS};
pub use crate::state::rulefiles::is_proposal;
use crate::state::rulefiles::PROPOSAL;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use crate::words::thread::FROM_THREAD;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The start of the id of a proposal, of a change that no turn made, of a first sight, and of an accepted change of
/// the engine's settings. A rule that the lead set for one intent has a start of its own.
const OUTSIDE: &str = "RC-";
const STARTS: [&str; 5] = [PROPOSAL, OUTSIDE, "RF-", "RA-", intent_rules::START];

/// Whether an entry of this id can come from here. A proposal without a seal has the id of its line.
fn has_form(id: &str) -> bool {
    STARTS.iter().any(|s| id.starts_with(s))
}

/// Whether an entry of this id is a change of a rule file that no turn made.
pub fn is_outside(id: &str) -> bool {
    id.starts_with(OUTSIDE)
}

/// Whether the entry joins the list after the deciding function ran.
pub fn joins(id: &str) -> bool {
    id.starts_with(crate::facts::own_lines::PREFIX) || has_form(id)
}

/// The id of a change that no turn made. It names the file and both texts, so a further edit is another entry.
pub(super) fn outside_id(c: &Change) -> String {
    let hash = util::sha256_hex(
        [&c.path, &*c.old_sha(), &*c.new_sha()]
            .join("\n")
            .as_bytes(),
    );
    format!("{OUTSIDE}{}", &hash[..8])
}

/// What "keep" leaves in the file of a change that no turn made.
fn keeps_new(c: &Change, id: &str) -> String {
    let key = match c.new {
        Some(_) => "rulefiles.keeps.new",
        None => "rulefiles.keeps.gone",
    };
    t(key, &[("path", &c.path), ("id", id)])
}

/// What a "no" leaves in the file of a proposal. It writes nothing, so that is what stands there now: the accepted
/// text, unless something else came into the file since or the file is not watched here.
fn keeps_proposal(w: Option<&Watch>, q: &Quick, path: &str) -> String {
    let now = w.map(|w| state(w, q, path));
    let key = match now {
        Some(now) if now == q.accepted(path) => match now {
            Some(_) => "rulefiles.keeps.accepted",
            None => "rulefiles.keeps.no_file",
        },
        _ => "rulefiles.keeps.as_it_stands",
    };
    t(key, &[("path", path)])
}

fn entry(
    what: String,
    why: &str,
    who: &str,
    texts: Option<(Option<&str>, Option<&str>)>,
) -> EntryText {
    let (was, now) = texts.map(|(a, b)| (shown(a), shown(b))).unwrap_or_default();
    EntryText {
        kind: "rules".into(),
        what,
        why: why.to_string(),
        who: who.to_string(),
        was,
        now,
        ..EntryText::default()
    }
}

/// What the list says of a proposal that the command wrote: the rule, its level and its file, and how it comes into force.
fn proposed_words(w: &propose::Waiting, q: &Quick) -> String {
    let level = Level::of_path(&q.prefix, &w.path).shown();
    let from = w.carried.clone().unwrap_or_default();
    let heading = t("rules.heading", &[]);
    // The headings above a rule can turn it around, so they are named.
    let replaces = w.step.replaces.iter();
    let above = replaces.flat_map(|old| {
        let text = q.accepted(&w.path).unwrap_or_default();
        super::stands::above(&text, old)
    });
    let under = above.collect::<Vec<_>>().join(" > ");
    let places = [
        ("path", w.path.as_str()),
        ("heading", &heading),
        ("level", &level),
        ("rule", w.step.rule.as_deref().unwrap_or("")),
        ("was", w.step.replaces.as_deref().unwrap_or("")),
        ("under", &under),
        ("id", &w.id),
        ("who", &w.who),
        ("why", &w.why),
        ("run", &from.run),
        ("old", &from.rule),
    ];
    if w.overtaken {
        return t("rules.entry.overtaken", &places);
    }
    let first = match (&w.step.replaces, &w.step.rule) {
        (None, Some(_)) => "rules.entry.rule",
        (Some(_), Some(_)) => "rules.entry.change",
        (Some(_), None) => "rules.entry.remove",
        (None, None) => "rules.entry.text",
    };
    let from_key = super::rule::from_key_of(w.carried_as.as_deref());
    let more = [
        (!under.is_empty(), "rules.entry.under"),
        (!w.why.is_empty(), "rules.entry.why"),
        (w.carried.is_some(), from_key),
        (!w.sealed, "rules.entry.unsealed"),
        (true, "rules.entry.how"),
    ];
    let mut out = vec![t(first, &places)];
    for (on, key) in more {
        if on {
            out.push(t(key, &places));
        }
        // For whom it was written stands after where it comes from.
        if key == from_key {
            out.extend(w.step.layer.as_deref().map(super::layer::sentence));
        }
    }
    out.join(" ")
}

/// The proposals on the list, each with what it does.
pub fn proposed(p: &Project) -> BTreeMap<String, About> {
    let q = quick::fresh(p).unwrap_or_default();
    let all = on_the_list(p, &q).into_iter();
    all.map(|w| (w.id.clone(), about(&w))).collect()
}

fn about(w: &propose::Waiting) -> About {
    match (&w.step.replaces, &w.step.rule) {
        _ if w.overtaken => About::Overtaken,
        (Some(_), None) => About::TakesOut,
        (None, None) if only_loses(w.old.as_deref(), w.new.as_deref()) => About::TakesOut,
        _ => About::Brings,
    }
}

/// Whether a new text of a whole file is the old one without some of its lines.
fn only_loses(old: Option<&str>, new: Option<&str>) -> bool {
    let lines = |text: Option<&str>| -> Vec<String> {
        let all = text.unwrap_or_default().lines().map(str::trim);
        all.filter(|l| !l.is_empty()).map(str::to_string).collect()
    };
    let (old, new) = (lines(old), lines(new));
    let mut left = old.iter();
    new.len() < old.len() && new.iter().all(|line| left.any(|l| l == line))
}

/// What a proposal is about, in the words of its rule.
fn title_of(step: &Step, path: &str) -> String {
    let bare = |rule: &str| rule.trim_start().trim_start_matches("- ").to_string();
    match (&step.replaces, &step.rule) {
        (_, Some(rule)) => bare(rule),
        (Some(old), None) => t("rules.title.remove", &[("rule", &bare(old))]),
        (None, None) => t("rules.title.text", &[("path", path)]),
    }
}

/// Every numbered proposal of the project with its title, those that were answered too.
pub fn titles(p: &Project) -> Vec<(String, String)> {
    let q = quick::fresh(p).unwrap_or_default();
    let all = q.proposals.iter();
    all.map(|x| (x.id.clone(), title_of(&x.step, &x.path)))
        .collect()
}

/// The two answers to a proposal in full. "Keep" could be read as either one, so the list says how it is taken. Empty for one
/// that can no longer be made, because there only a "no" is left.
fn answers(w: &propose::Waiting) -> String {
    let key = match about(w) {
        About::Overtaken => return String::new(),
        About::TakesOut => "rules.answer.both_gone",
        About::Brings => "rules.answer.both",
    };
    t(key, &[("id", &w.id)])
}

/// What waits and is on the list: the proposals into an archived space come back when the space does.
fn on_the_list(p: &Project, q: &Quick) -> Vec<propose::Waiting> {
    let mut all = waiting(p, q);
    all.retain(|w| !is_archived(q, &w.path));
    all
}

/// The sentence that names the space whose rules the file at `path` holds, after `what`.
fn with_space(q: &Quick, path: &str, what: String) -> String {
    match space_of_rules(&format!("{}factory", q.prefix), path) {
        Some(space) => [what, t("rules.entry.of_space", &[("space", space)])].join(" "),
        None => what,
    }
}

/// The entry of a change that no turn made, told by its file.
fn by_hand(c: &Change, e: EntryText) -> EntryText {
    EntryText {
        title: t("rulefiles.title.outside", &[("path", &c.path)]),
        ..e
    }
}

/// The entries that wait for the human, in the order in which the log and the files hold them.
pub fn entries(p: &Project) -> Vec<(String, EntryText)> {
    let q = quick::fresh(p).unwrap_or_default();
    let mut out: Vec<(String, EntryText)> = Vec::new();
    let watch = watch_of(p, &q);
    for w in on_the_list(p, &q) {
        let key = match w.sealed {
            true => "rulefiles.entry.proposal",
            false => "rulefiles.entry.unsealed",
        };
        let what = match &w.level {
            Some(_) => proposed_words(&w, &q),
            None => {
                let places = [("path", w.path.as_str()), ("who", &w.who), ("id", &w.id)];
                with_space(&q, &w.path, t(key, &places))
            }
        };
        let keeps = keeps_proposal(watch.as_ref(), &q, &w.path);
        let lines = [what, answers(&w), keeps];
        let what = lines.iter().filter(|l| !l.is_empty());
        let what = what.cloned().collect::<Vec<_>>().join("\n");
        // Of one step in the rules the rule is all that changes, so the list spares the rest of the file.
        let none = t("rules.entry.not_there", &[]);
        let none = Some(none.as_str());
        let texts = match w.step.is_one() {
            true => (
                w.step.replaces.as_deref().or(none),
                w.step.rule.as_deref().or(none),
            ),
            false => (w.old.as_deref(), w.new.as_deref()),
        };
        // The words of a proposed rule hold its reason already, so that every list shows it.
        let why = if w.level.is_some() { "" } else { &w.why };
        let e = EntryText {
            title: title_of(&w.step, &w.path),
            ..entry(what, why, &w.who, Some(texts))
        };
        out.push((w.id.clone(), e));
    }
    if let Some(w) = &watch {
        let files = FileNames::of(p);
        for c in outside(p, w, &q) {
            let id = outside_id(&c);
            if other_form(w, &c) {
                let what = t("rulefiles.entry.other", &[("path", &c.path)]);
                let what = with_space(&q, &c.path, what);
                let keeps = t("rulefiles.keeps.refused", &[("path", &c.path)]);
                let what = format!("{what}\n{keeps}");
                let texts = Some((c.old.as_deref(), c.new.as_deref()));
                out.push((id, by_hand(&c, entry(what, "", "", texts))));
                continue;
            }
            let say = files.said_of(p, &c.path, &id);
            let of = [("path", c.path.as_str()), ("id", &id), ("say", say)];
            let key = match c.new.is_some() && say == c.path {
                true => "rulefiles.entry.outside_named",
                false => "rulefiles.entry.outside",
            };
            let what = t(key, &of);
            let what = with_space(&q, &c.path, what);
            let what = format!("{what}\n{}", keeps_new(&c, &id));
            let texts = Some((c.old.as_deref(), c.new.as_deref()));
            out.push((id, by_hand(&c, entry(what, "", "", texts))));
        }
    }
    for s in &q.first_sights {
        if !s.paths.is_empty() {
            let stand = s.paths.iter().filter(|path| !s.gone.contains(path));
            let files = stand.cloned().collect::<Vec<_>>().join(", ");
            let key = match s.taken {
                true => "rulefiles.entry.taken",
                false => "rulefiles.entry.first",
            };
            let mut what = match files.is_empty() {
                true => String::new(),
                false => t(key, &[("files", &files)]),
            };
            if !s.changed.is_empty() {
                let files = s.changed.join(", ");
                let more = t("rulefiles.entry.first_changed", &[("files", &files)]);
                what = format!("{what} {more}");
            }
            if !s.unread.is_empty() {
                let files = s.unread.join(", ");
                let more = t("rulefiles.entry.first_unread", &[("files", &files)]);
                what = format!("{what} {more}");
            }
            if !s.gone.is_empty() {
                let files = s.gone.join(", ");
                let more = t("rulefiles.entry.taken_gone", &[("files", &files)]);
                what = format!("{what} {more}").trim().to_string();
            }
            what = format!("{what}\n{}", t("rulefiles.keeps.each", &[]));
            out.push((s.id.clone(), entry(what, "", "", None)));
        }
    }
    for s in &q.settings_changed {
        let files = s.paths.join(", ");
        let what = t("rulefiles.entry.settings", &[("files", &files)]);
        let what = format!("{what}\n{}", t("rulefiles.keeps.each", &[]));
        let texts = s.texts.as_ref();
        let texts = texts.map(|(was, now)| (Some(was.as_str()), Some(now.as_str())));
        out.push((s.id.clone(), entry(what, "", "", texts)));
    }
    for r in intent_rules::all(p) {
        let places = [
            ("id", r.id.as_str()),
            ("entry", &r.entry),
            ("rule", &r.sentence),
            ("file", &r.file),
        ];
        let mut what = t("rules.intent.entry", &places);
        if !r.why.is_empty() {
            what = [what, t("rules.entry.why", &[("why", &r.why)])].join(" ");
        }
        let what = [what, t("rules.intent.keeps", &places)].join("\n");
        let e = EntryText {
            title: r.sentence.clone(),
            ..entry(what, "", "", None)
        };
        out.push((r.entry.clone(), e));
    }
    out.retain(|(id, _)| !q.closed.contains_key(id));
    out
}

/// Add the entries to the open list.
pub fn join(p: &Project, g: &mut Gathered, st: &mut Standing) {
    for (id, text) in entries(p) {
        g.log.entries.insert(id.clone(), text);
        st.open_list.push(Open::Entry(id));
    }
}

/// The lines of the checklist about the rule files: a change that could not be written down or taken back, and a
/// checkout in which nothing is watched.
pub fn checklist(p: &Project) -> Vec<String> {
    let q = quick::fresh(p).unwrap_or_default();
    let Some(w) = watch_of(p, &q) else {
        let branch = super::watch::branch_shown(p);
        return match q.begun() {
            true => vec![t("rulefiles.check.unwatched", &[("branch", &branch)])],
            false => Vec::new(),
        };
    };
    super::turn::failed(p, &w, &q)
        .iter()
        .map(|(path, why)| t("rulefiles.check.failed", &[("path", path), ("why", why)]))
        .collect()
}

/// The ids a word of the human may name: what is on the list, and a change outside a turn after the list was seen too.
pub fn ids(p: &Project) -> Vec<String> {
    let q = quick::fresh(p).unwrap_or_default();
    let mut out: Vec<String> = entries(p).into_iter().map(|(id, _)| id).collect();
    if let Some(w) = watch_of(p, &q) {
        out.extend(outside(p, &w, &q).iter().map(outside_id));
    }
    out.sort();
    out.dedup();
    out
}

/// The "no" to a redo of an entry about a rule file: only an asked change takes effect, and the judge says that.
pub fn refuse_redo(p: &Project, ids: &[String]) -> R<()> {
    let q = quick::fresh(p).unwrap_or_default();
    let proposals = on_the_list(p, &q);
    let Some(id) = ids
        .iter()
        .find(|id| has_form(id) || proposals.iter().any(|w| &w.id == *id))
    else {
        return Ok(());
    };
    let Some(found) = proposals.iter().find(|w| &w.id == id) else {
        let mut of_intent = intent_rules::all(p).into_iter();
        return Err(match of_intent.find(|r| &r.entry == id) {
            Some(r) => {
                let places = [("id", r.id.as_str()), ("entry", id), ("file", &r.file)];
                from_key("rules.intent.redo", &places)
            }
            None => from_key(
                "rulefiles.redo.other",
                &[("id", id), ("entry", &own_words::entry(id))],
            ),
        });
    };
    let keeps = keeps_proposal(watch_of(p, &q).as_ref(), &q, &found.path);
    let places = [
        ("id", id.as_str()),
        ("entry", &own_words::entry(id)),
        ("answers", &answers(found)),
        ("keeps", &keeps),
    ];
    Err(from_key("rulefiles.redo.proposal", &places))
}

/// Whether the human's words that name this entry keep it, though no list showed it. A change outside a turn is put in
/// force by its Keep, so both its texts have to be shown first. A proposal is numbered, so it counts only when it was
/// written down before the message `said`, and by a machine whose lines the message knew: a sync can give the number
/// to another one. Every other id is made from what it stands for.
pub fn kept_by_name(id: &str, said: &Value, workspace: &[Value]) -> bool {
    if id.starts_with(OUTSIDE) {
        return false;
    }
    if !id.starts_with(PROPOSAL) {
        return true;
    }
    let at = quick::said_at(said);
    let mut lines = workspace.iter();
    // A press from the thread of a page names its younger lines too, and they came from no other machine.
    let is_of_here = said[FROM_THREAD].is_object() && said[FIRST_SEAL].is_null();
    (is_of_here || crate::flowcmd::events::put_before(said).is_empty())
        && lines.any(|l| {
            l["kind"] == RULEFILE_PROPOSED
                && l["id"] == id
                && l["at"].as_str().is_some_and(|x| x <= at.as_str())
        })
}

/// The words of a text as the names of files are read in it: without the signs around them and in small letters.
fn words_in(text: &str) -> impl Iterator<Item = String> + '_ {
    let signs = "\"'`,;()[]<>*\u{201c}\u{201d}\u{201e}\u{2018}\u{2019}\u{ab}\u{bb}";
    text.split(move |c: char| c.is_whitespace() || signs.contains(c))
        .map(|word| word.trim_end_matches(['.', ':', '!', '?']))
        .map(|word| word.trim_start_matches("./").to_lowercase())
}

/// The names of the files that the entries about rule files are about, by the id of the entry. A text names such an
/// entry by its id, by the path of a file or by the last part of the path. The last part is a name only where no other
/// rule file has it, on the disk, in the log or in an entry.
#[derive(Default)]
pub struct FileNames(BTreeMap<String, BTreeSet<String>>);

impl FileNames {
    pub fn of(p: &Project) -> FileNames {
        FileNames::with(p, None)
    }

    /// The same, with a change made by hand that may have left the file, and so the list, since the human spoke of it.
    pub(super) fn with(p: &Project, change: Option<&Change>) -> FileNames {
        let q = quick::fresh(p).unwrap_or_default();
        let watch = watch_of(p, &q);
        let mut about: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for w in on_the_list(p, &q) {
            about.entry(w.id).or_default().push(w.path);
        }
        let by_hand = watch.iter().flat_map(|w| outside(p, w, &q));
        for c in by_hand.chain(change.cloned()) {
            about.entry(outside_id(&c)).or_default().push(c.path);
        }
        for s in q.first_sights.iter().chain(&q.settings_changed) {
            about.insert(s.id.clone(), s.paths.clone());
        }
        // The human knows a rule of the intent by the id that it has in the records.
        for r in intent_rules::all(p) {
            about.insert(r.entry, vec![r.id]);
        }
        about.retain(|id, _| !q.closed.contains_key(id) || id.starts_with(OUTSIDE));
        if about.is_empty() {
            return FileNames::default();
        }
        let mut all: BTreeSet<String> = watch.map(|w| w.on_disk()).unwrap_or_default();
        all.extend(q.files.keys().cloned());
        all.extend(about.values().flatten().cloned());
        // The words are read without regard to capitals, so the files are counted that way too.
        let all: Vec<String> = all.iter().map(|f| f.to_lowercase()).collect();
        let last_of = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
        let names_of = |path: &String| {
            let path = path.to_lowercase();
            let last = last_of(&path);
            let one_path = all.iter().filter(|f| **f == path).count() == 1;
            let one_last = all.iter().filter(|f| last_of(f) == last).count() == 1;
            let names = [one_path.then_some(path), one_last.then_some(last)];
            names.into_iter().flatten()
        };
        let named = about
            .into_iter()
            .map(|(id, paths)| (id, paths.iter().flat_map(names_of).collect()));
        FileNames(named.collect())
    }

    /// The names of the files of this entry that the text holds.
    pub fn held(&self, text: &str, id: &str) -> BTreeSet<String> {
        let Some(names) = self.0.get(id) else {
            return BTreeSet::new();
        };
        words_in(text).filter(|w| names.contains(w)).collect()
    }

    /// Whether the text names the entry, by its id or by a file.
    pub fn names(&self, text: &str, id: &str) -> bool {
        let whole = id.to_lowercase();
        !self.held(text, id).is_empty() || words_in(text).any(|w| w == whole)
    }

    /// The text with a word of its own in the place of each name of a file ([`by_name`]). A name of several entries stands for
    /// `first`. What is glued to a name stays, so that it is read too.
    fn with_names(&self, text: &str, first: &str) -> String {
        let is_open = |c: char| "\"'`(\u{201c}\u{201e}\u{ab}".contains(c);
        let id_of = |name: &str| {
            let name = name.trim_start_matches("./").to_lowercase();
            let is = |id: &str| self.0.get(id).is_some_and(|names| names.contains(&name));
            match is(first) {
                true => Some(first),
                false => self.0.keys().map(String::as_str).find(|id| is(id)),
            }
        };
        let word = |word: &str| {
            let start = word.trim_start_matches(is_open);
            let marks = &word[..word.len() - start.len()];
            // The longest beginning that is a name, with nothing but signs behind it: a name can end in a sign itself.
            let core = start.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
            let ends = (core..=start.len())
                .rev()
                .filter(|at| start.is_char_boundary(*at));
            let found = ends
                .filter(|at| *at > 0)
                .find_map(|at| Some((at, id_of(&start[..at])?)));
            let Some((at, id)) = found else {
                return word.to_string();
            };
            let (name, tail) = (by_name(id), &start[at..]);
            // Quotation marks around the name alone are no words of somebody else.
            let pairs = [
                ("\"", '"'),
                ("'", '\''),
                ("\u{201c}", '\u{201d}'),
                ("\u{201e}", '\u{201c}'),
            ];
            let pair = pairs.iter().find(|(open, _)| *open == marks);
            match pair.and_then(|(_, close)| tail.strip_prefix(*close)) {
                Some(tail) => format!("{name}{tail}"),
                None => format!("{marks}{name}{tail}"),
            }
        };
        let line = |line: &str| {
            line.split_whitespace()
                .map(word)
                .collect::<Vec<_>>()
                .join(" ")
        };
        text.lines().map(line).collect::<Vec<_>>().join("\n")
    }

    /// What names the change of a file in the human's words: its path, or only the id for a file with a word of refusal in its name
    /// and for one whose name is not read as one word. What a text of the engine shows has to be taken.
    fn said_of<'a>(&self, p: &Project, path: &'a str, id: &'a str) -> &'a str {
        let in_name = crate::decisions::first_hit(path, &p.policy.human.refusal_words).is_some();
        let by_id = in_name || self.with_names(path, id) != by_name(id) || !self.names(path, id);
        if by_id {
            id
        } else {
            path
        }
    }

    /// Whether the message keeps this change by hand in a sentence that the engine takes for it.
    pub(super) fn keep_edit(&self, message: &str, id: &str) -> bool {
        let all: Vec<&String> = self.0.keys().collect();
        keeps_edit(&self.with_names(message, id), id, &all)
    }

    /// Whether the message is the bare sentence "Keep CLAUDE.md." with the file of this change by hand, and nothing else.
    pub(super) fn keep_file(&self, message: &str, id: &str) -> bool {
        let said = self.with_names(message.trim(), id);
        let said = said.strip_suffix('.').unwrap_or(&said).to_lowercase();
        said.split_whitespace().eq(["keep", by_name(id).as_str()])
    }

    /// Whether a word is the name of such a file.
    pub fn is_file(&self, word: &str) -> bool {
        self.0.keys().any(|id| !self.held(word, id).is_empty())
    }
}

/// The "no" to a Keep of a change outside a turn that must not put it in force: the change came in a form that is
/// never accepted, or neither the quoted words nor the question that a picked answer answers names the entry or its
/// file. No judge looks at a Keep, so words such as "go on" are none.
///
/// The whole message is read. It holds "keep" or one of the policy's words of approval, and no word of refusal or of
/// putting off, whatever that word is about, and each part of it is a sentence that the engine knows: the id of the change
/// or "the change of" the file names it. A typed "Keep CLAUDE.md." and nothing else does too, because the new text is what
/// stands in the file. It does not for a file that is gone, where it can only mean the file. A name counts only as a whole: `docs/CLAUDE.md` is another file than `CLAUDE.md`.
pub fn refuse_keep(
    p: &Project,
    ids: &[String],
    quote: &str,
    question: &str,
    message: &str,
) -> R<()> {
    let q = quick::fresh(p).unwrap_or_default();
    let Some(w) = watch_of(p, &q) else {
        return Ok(());
    };
    let files = FileNames::of(p);
    let human = &p.policy.human;
    let lists = human.words();
    let refusal = lists.refusal_in(message);
    let approves = crate::decisions::first_hit(message, &human.approval_words).is_some();
    let says_yes = approves || says_keep(message);
    for c in outside(p, &w, &q) {
        let id = outside_id(&c);
        if !ids.contains(&id) {
            continue;
        }
        if other_form(&w, &c) {
            let keeps = t("rulefiles.keeps.refused", &[("path", &c.path)]);
            let places = [("path", c.path.as_str()), ("keeps", &keeps)];
            return Err(from_key("rulefiles.keep_other", &places));
        }
        let names_it = |text: &str| files.names(text, &id);
        let say = files.said_of(p, &c.path, &id);
        let keeps = keeps_new(&c, &id);
        if let Some(word) = &refusal {
            let places = [
                ("path", c.path.as_str()),
                ("word", word),
                ("id", id.as_str()),
                ("say", say),
                ("keeps", &keeps),
            ];
            return Err(from_key("rulefiles.keep_refusal", &places));
        }
        if !(names_it(quote) || names_it(question)) {
            let places = [
                ("id", id.as_str()),
                ("path", c.path.as_str()),
                ("say", say),
                ("keeps", &keeps),
            ];
            return Err(from_key("rulefiles.keep_unnamed", &places));
        }
        if !says_yes {
            let places = [
                ("path", c.path.as_str()),
                ("id", id.as_str()),
                ("say", say),
                ("keeps", &keeps),
            ];
            return Err(from_key("rulefiles.keep_no_yes", &places));
        }
        let keeps_file = c.new.is_some() && question.is_empty() && files.keep_file(message, &id);
        if !keeps_file && !files.keep_edit(message, &id) {
            let places = [
                ("id", id.as_str()),
                ("path", c.path.as_str()),
                ("say", say),
                ("keeps", &keeps),
            ];
            return Err(from_key("rulefiles.keep_unclear", &places));
        }
    }
    Ok(())
}

/// The ids of the changes by hand that stand in their files with a text now. A file that is gone is none of them.
pub(super) fn standing(p: &Project) -> BTreeSet<String> {
    let q = quick::fresh(p).unwrap_or_default();
    let w = watch_of(p, &q);
    let all = w.iter().flat_map(|w| outside(p, w, &q));
    all.filter(|c| c.new.is_some())
        .map(|c| outside_id(&c))
        .collect()
}

/// What a word of the human does with the entries it covers. `covered` are the ones a list or a page had shown before
/// the message, `kept` the ones the word names. A change outside a turn is accepted only when it is named; any
/// other entry is closed, and the accepted text stays.
pub struct Word<'a> {
    pub covered: &'a [String],
    pub kept: &'a [String],
    /// The message, and the line that records the word, in the log of the intent.
    pub turn: u64,
    pub at: String,
    pub session: String,
    pub word: u64,
}

/// The text that one step would bring now, with its hash. None for a step that changes nothing now, because the accepted
/// text is not closed with it.
fn step_text(q: &Quick, path: &str, step: &Step) -> Option<(String, Option<String>)> {
    let new = step.is_one().then(|| text_now(q, path, step, None))?;
    (new != q.accepted(path)).then(|| (sha_of(new.as_deref()), new))
}

pub fn settle_word(p: &Project, word: &Word) -> R<()> {
    let q = quick::fresh(p)?;
    let known = ids(p);
    let mine: Vec<&String> = word
        .covered
        .iter()
        .filter(|id| known.contains(id))
        .collect();
    if mine.is_empty() {
        return Ok(());
    }
    let w = watch_of(p, &q);
    let mut accept: Vec<Change> = Vec::new();
    if let Some(w) = &w {
        for c in outside(p, w, &q) {
            if word.kept.contains(&outside_id(&c)) && mine.contains(&&outside_id(&c)) {
                accept.push(c);
            }
        }
    }
    let log = Place::Intent.show(p);
    // What stays out of force by this word, for a verdict on older words that another machine wrote meanwhile.
    let sealed = q.proposals.iter().filter(|x| mine.contains(&&x.id));
    let mut texts: Vec<Value> = sealed
        .flat_map(|x| {
            // A rule comes into force with the accepted text of now, and not with the one it was proposed on.
            let now = step_text(&q, &x.path, &x.step);
            let all = std::iter::once((x.new_sha.clone(), x.new.clone())).chain(now);
            all.map(|(sha, text)| closed_text(&x.path, &sha, text.as_deref()))
        })
        .collect();
    let own = propose::own_proposals(p).into_iter().flat_map(|x| {
        let now = step_text(&q, &x.path, &x.step);
        let all = std::iter::once((sha_of(x.new.as_deref()), x.new)).chain(now);
        let all: Vec<_> = all.collect();
        let of = move |(sha, text): (String, Option<String>)| {
            (x.id.clone(), closed_text(&x.path, &sha, text.as_deref()))
        };
        all.into_iter().map(of)
    });
    let by_hand = w.iter().flat_map(|w| outside(p, w, &q));
    let by_hand = by_hand.filter(|c| !accept.contains(c));
    let by_hand = by_hand.map(|c| {
        let text = closed_text(&c.path, &c.new_sha(), c.new.as_deref());
        (outside_id(&c), text)
    });
    for (id, text) in own.chain(by_hand) {
        if mine.contains(&&id) {
            texts.push(text);
        }
    }
    let mut items = vec![(
        RULEFILE_CLOSED.to_string(),
        json!({"ids": mine, "word": word.word, "word_log": log, "message": word.turn,
            "message_log": log, "message_at": word.at, CLOSED_TEXTS: texts}),
    )];
    for c in &accept {
        let mut line = accepted_line(&c.path, c.new.as_deref(), "human");
        line["session"] = json!(word.session);
        line["message"] = json!(word.turn);
        line["message_log"] = json!(log);
        line["message_at"] = json!(word.at);
        items.push((RULEFILE_ACCEPTED.to_string(), line));
    }
    if let Some(w) = &w {
        items.extend(newly_named(p, w, &q, &accept));
    }
    append_many_at(p, Place::Workspace, items)?;
    quick::fresh(p)?;
    settings_changed(p, accept.iter().map(|c| c.path.as_str()))
}

/// The first sight of the paths that an accepted policy newly names, for the same append that accepts it.
pub fn newly_named(p: &Project, w: &Watch, q: &Quick, accepted: &[Change]) -> Vec<(String, Value)> {
    let advice = super::watch::advice_path(&w.prefix);
    let Some(c) = accepted.iter().find(|c| c.path == advice) else {
        return Vec::new();
    };
    match Watch::open(p, c.new.as_deref()) {
        Some(w) => propose::first_items(&w, q),
        None => Vec::new(),
    }
}

/// The guard's table is made from the settings, so it is made again when their accepted text changed.
pub fn settings_changed<'a>(p: &Project, mut paths: impl Iterator<Item = &'a str>) -> R<()> {
    if !paths.any(|x| x.ends_with("policy.toml")) {
        return Ok(());
    }
    let mut p = p.clone();
    p.reload_policy()?;
    p.write_guard()
}

/// How many rule files hold a text that is not accepted, for the doctor and the tests.
pub fn unaccepted(p: &Project) -> Vec<String> {
    let q = quick::fresh(p).unwrap_or_default();
    let Some(w) = watch_of(p, &q) else {
        return Vec::new();
    };
    changes(&w, &q)
        .into_iter()
        .filter(|c| sha_of(c.new.as_deref()) != c.old_sha())
        .map(|c| c.path)
        .collect()
}
