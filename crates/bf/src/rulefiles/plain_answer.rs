//! What the human says in plain words of a proposed change of a rule file: that they want it, or that they do not. The proposal
//! waits on their list, so a "no" to it closes the entry, and a "not" beside its id is no refusal of the command. A "yes"
//! closes nothing: the change comes into force through the judge ([`super::ask`]).
//!
//! To close a proposal on words that ask for it is the one mistake that nobody sees. So a "no" counts only when the engine knows the whole
//! message: each part of each sentence is one of the forms in the strings (`rules.answer.no_forms`, `yes_forms` and
//! `harmless`). Whatever it does not know makes it ask again, so no list has to name all that can turn a "no" around.

use super::list;
use crate::refusal::{from_key, Fail, R};
use crate::state::own_words;
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Wants,
    Declines,
    /// Both, neither, or words that the engine does not know.
    Unclear,
}

/// What a proposal does, as far as it decides how words about it are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// It brings a rule or another text.
    Brings,
    /// It takes a rule out. "Keep it" and "drop it" can mean the rule or the proposal, so they say neither.
    TakesOut,
    /// It can no longer be made, so words that ask for it have nothing to ask for, and the entry may be closed on them.
    Overtaken,
}

/// The place of an id, or of a list of ids, in a form.
const ID: &str = "ID";

/// The place of a list of ids with "or" in it. Beside a wish that leaves one of them open, so only the forms of `or_forms` have it.
const ANY: &str = "ANY";

/// The place of a list with only commas in it.
const ROW: &str = "ROW";

/// The words of a list of the strings.
fn words(key: &str) -> Vec<String> {
    let all = t(key, &[]);
    all.split('|').map(|w| w.trim().to_string()).collect()
}

/// The forms and the words of the strings, read once for a message.
struct Lists {
    /// The id that the message is read for, in small letters. The one of a proposal from a machine without the key does not
    /// have the form of the others.
    id: String,
    /// Other ids without that form, in small letters.
    others: Vec<String>,
    no: Vec<String>,
    yes: Vec<String>,
    harmless: Vec<String>,
    /// Forms that say no only as the whole message.
    alone: Vec<String>,
    /// Each name that a form holds in capitals, with its words.
    names: Vec<(&'static str, Vec<String>)>,
    /// Words, and rows of words, that change nothing in a sentence.
    fillers: Vec<String>,
    /// The words between two parts of a sentence, and those that leave one of several ids open.
    ands: Vec<String>,
    buts: Vec<String>,
    ors: Vec<String>,
}

impl Lists {
    fn new(id: &str, about: About) -> Lists {
        let mut no = words("rules.answer.no_forms");
        no.extend(words("rules.answer.or_forms"));
        let (wants, unwanted, drops, fillers, alone) = match about {
            About::TakesOut => (
                "rules.answer.wants_gone",
                "rules.answer.wants_gone",
                "rules.answer.drops_gone",
                "rules.answer.fillers_gone",
                Vec::new(),
            ),
            About::Brings | About::Overtaken => {
                no.extend(words("rules.answer.out_forms"));
                (
                    "rules.answer.wants",
                    "rules.answer.unwanted",
                    "rules.answer.drops",
                    "rules.answer.fillers",
                    words("rules.answer.alone"),
                )
            }
        };
        Lists {
            id: id.to_lowercase(),
            others: Vec::new(),
            no,
            yes: words("rules.answer.yes_forms"),
            harmless: words("rules.answer.harmless"),
            alone,
            names: vec![
                ("WHO", words("rules.answer.who")),
                ("AUX", words("rules.answer.aux")),
                ("NOT", words("rules.answer.nots")),
                ("NO", words("rules.answer.no")),
                ("YES", words("rules.answer.yes")),
                ("FINE", words("rules.answer.fine")),
                ("ALL", words("rules.answer.all_of")),
                ("WISH", words(wants)),
                ("MISS", words(unwanted)),
                ("DROP", words(drops)),
            ],
            fillers: words(fillers),
            ands: words("rules.answer.ands"),
            buts: words("rules.answer.buts"),
            ors: words("rules.answer.ors"),
        }
    }

    /// Whether these words are the whole of a form. A word of the form in capitals stands for each word of its list, and one
    /// with a `?` behind it may be left out.
    fn fits(&self, form: &[&str], said: &[String]) -> bool {
        let Some((first, rest)) = form.split_first() else {
            return said.is_empty();
        };
        let own = first.trim_end_matches('?');
        let list = self.names.iter().find(|(name, _)| *name == own);
        let here = said.first().is_some_and(|word| match list {
            Some((_, words)) => words.contains(word),
            None => word == own,
        });
        (here && self.fits(rest, &said[1..])) || (own != *first && self.fits(rest, said))
    }

    fn any(&self, forms: &[String], said: &[String]) -> bool {
        let mut forms = forms.iter();
        forms.any(|f| self.fits(&f.split(' ').collect::<Vec<_>>(), said))
    }

    fn is(&self, name: &str, word: &str) -> bool {
        let mut names = self.names.iter();
        names.any(|(own, words)| *own == name && words.iter().any(|w| w == word))
    }

    /// The words of a part without those that change nothing.
    fn plain(&self, part: &[String]) -> Vec<String> {
        let mut text = format!(" {} ", part.join(" "));
        for filler in &self.fillers {
            let filler = format!(" {filler} ");
            while text.contains(&filler) {
                text = text.replace(&filler, " ");
            }
        }
        text.split_whitespace().map(str::to_string).collect()
    }
}

/// Whether a word has the form of an id, such as `rp-1`.
fn is_id(word: &str) -> bool {
    word.rsplit_once('-').is_some_and(|(letters, n)| {
        !n.is_empty() && !letters.is_empty() && n.chars().all(|c| c.is_ascii_digit())
    })
}

/// A piece of a sentence as it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// A word in small letters, or `:` for a colon or a dash.
    Word(String),
    Ids(BTreeSet<String>, Many),
    Comma,
    And,
    But,
}

impl Piece {
    fn is_joint(&self) -> bool {
        matches!(self, Piece::Comma | Piece::And | Piece::But)
    }
}

/// How the ids of a list hang together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Many {
    One,
    /// Only commas: "Not RP-1, RP-2" can ask for the second, so only words behind the list speak of all.
    Row,
    All,
    Any,
}

/// The sentences of a message in pieces, or nothing when it holds a sign that the engine does not read: a question mark, a
/// quotation mark, the `>` of quoted lines, or any other mark around words.
fn sentences(message: &str, lists: &Lists) -> Option<Vec<Vec<Piece>>> {
    let mut out: Vec<Vec<Piece>> = Vec::new();
    let mut now: Vec<Piece> = Vec::new();
    for line in message.lines() {
        // A line that ends with a comma, "and" or "but" goes on in the next one.
        if !now.last().is_some_and(Piece::is_joint) {
            out.push(std::mem::take(&mut now));
        }
        for word in line.split_whitespace() {
            if ["-", "\u{2013}", "\u{2014}"].contains(&word) {
                now.push(Piece::Word(":".into()));
                continue;
            }
            let word = word.replace('\u{2019}', "'").to_lowercase();
            let own = word.trim_end_matches(['.', '!', ',', ';', ':']);
            let tail = &word[own.len()..];
            let own = own
                .strip_prefix('`')
                .and_then(|w| w.strip_suffix('`'))
                .unwrap_or(own);
            let own = own.strip_prefix("list.").unwrap_or(own);
            let is_plain = |c: char| c.is_alphanumeric() || ['-', '\''].contains(&c);
            if own.is_empty()
                || !own.chars().all(is_plain)
                || own.starts_with('\'')
                || own.ends_with('\'')
            {
                return None;
            }
            now.push(
                if own == lists.id || is_id(own) || lists.others.iter().any(|id| id == own) {
                    Piece::Ids(BTreeSet::from([own.to_string()]), Many::One)
                } else if lists.ands.iter().any(|w| w == own) {
                    Piece::And
                } else if lists.buts.iter().any(|w| w == own) {
                    Piece::But
                } else {
                    Piece::Word(own.to_string())
                },
            );
            match tail {
                "" => {}
                "," | ";" => now.push(Piece::Comma),
                ":" => now.push(Piece::Word(":".into())),
                _ if tail == "." || tail.chars().all(|c| c == '!') => {
                    out.push(std::mem::take(&mut now));
                }
                // "Drop RP-1..." breaks off.
                _ => return None,
            }
        }
    }
    out.push(now);
    // One that begins with "and" or "but" goes on from the one before it, as if behind a comma, so a "not" there still counts.
    let mut whole: Vec<Vec<Piece>> = Vec::new();
    for sentence in out.into_iter().filter(|s| !s.is_empty()) {
        match whole.last_mut().filter(|_| sentence[0].is_joint()) {
            Some(before) => {
                before.push(Piece::Comma);
                before.extend(sentence);
            }
            None => whole.push(sentence),
        }
    }
    // "I saw the list and" breaks off.
    let breaks_off = |s: &Vec<Piece>| matches!(s.last(), Some(Piece::And | Piece::But));
    (!whole.iter().any(breaks_off)).then_some(whole)
}

/// The pieces with each list of ids as one: "RP-1, RP-2 and RP-3". A "but" ends a list.
fn with_lists(sentence: Vec<Piece>, lists: &Lists) -> Vec<Piece> {
    let is_or = |p: &Piece| matches!(p, Piece::Word(w) if lists.ors.contains(w));
    let is_long = |p: &Piece| matches!(p, Piece::Ids(all, _) if all.len() > 1);
    let mut out: Vec<Piece> = Vec::new();
    for piece in sentence {
        if let Piece::Ids(ids, _) = &piece {
            let joins = |p: &&Piece| matches!(p, Piece::Comma | Piece::And) || is_or(p);
            let between = out.iter().rev().take_while(joins).count();
            let at = out.len() - between;
            let kind = match &out[at..] {
                all if all.iter().any(is_or) => Many::Any,
                // "Not RP-1, and RP-2." can ask for the second one.
                [Piece::Comma, Piece::And] if !out[..at].last().is_some_and(is_long) => Many::Row,
                all if all.contains(&Piece::And) => Many::All,
                _ => Many::Row,
            };
            if let (true, Some(Piece::Ids(all, own))) = (between > 0, out[..at].last_mut()) {
                all.extend(ids.iter().cloned());
                *own = kind.max(*own);
                out.truncate(at);
                continue;
            }
        }
        out.push(piece);
    }
    out
}

/// What one part of a sentence says, and of which ids.
struct Part {
    ids: BTreeSet<String>,
    words: Vec<String>,
    /// It goes on from a part that holds a "not", with no "but" between them, and does not say who. "I will not keep RP-2 and drop RP-1."
    /// refuses to drop.
    under_not: bool,
}

/// The parts of the sentences, between two signs or joining words.
fn parts(message: &str, lists: &Lists) -> Option<Vec<Part>> {
    let mut out = Vec::new();
    for sentence in sentences(message, lists)? {
        let sentence = with_lists(sentence, lists);
        let mut not_before = false;
        for pieces in sentence.split_inclusive(Piece::is_joint) {
            let mut ids = BTreeSet::new();
            let mut words = Vec::new();
            for piece in pieces {
                words.push(match piece {
                    Piece::Ids(all, any) => {
                        ids.extend(all.iter().cloned());
                        match any {
                            Many::One | Many::All => ID,
                            Many::Row => ROW,
                            Many::Any => ANY,
                        }
                        .to_string()
                    }
                    Piece::Word(w) => w.clone(),
                    _ => continue,
                });
            }
            let words = lists.plain(&words);
            if !words.is_empty() {
                let under_not = not_before && !lists.is("WHO", &words[0]);
                not_before = under_not || words.iter().any(|w| lists.is("NOT", w));
                out.push(Part {
                    ids,
                    words,
                    under_not,
                });
            }
            not_before &= pieces.last() != Some(&Piece::But);
        }
    }
    Some(out)
}

/// The message without one pair of quotation marks around all of it: the list prints its sentences with them, and whoever
/// copies one takes them along.
fn unquoted(message: &str) -> &str {
    let whole = message.trim();
    let inner = [
        ('"', '"'),
        ('`', '`'),
        ('\'', '\''),
        ('\u{201c}', '\u{201d}'),
        ('\u{201e}', '\u{201c}'),
        ('\u{ab}', '\u{bb}'),
    ]
    .iter()
    .find_map(|(open, close)| {
        let inner = whole.strip_prefix(*open)?;
        let inner = inner.trim_end_matches(['.', '!']).strip_suffix(*close)?;
        // An apostrophe inside is no mark.
        let is_mark = |c: char| *open != '\'' && (c == *open || c == *close);
        (!inner.contains(is_mark)).then_some(inner)
    });
    inner.unwrap_or(message)
}

/// What the message says of this id, or nothing when it does not name it. A wish closes nothing, and a judge reads the rest of
/// the message, so the rest of it counts only for a no.
pub fn reading(message: &str, id: &str, about: About) -> Option<Reading> {
    read(message, id, about).map(|(says, known)| match says {
        Reading::Declines if !known => Reading::Unclear,
        says => says,
    })
}

/// Whether the message asks for this and the engine knows every part of it, for words that no judge gets to read.
pub fn plain_yes(message: &str, id: &str, about: About) -> bool {
    read(message, id, about) == Some((Reading::Wants, true))
}

/// Whether the text holds the id in any form that a person writes: with an ending ("RP-1's rule", "RP-1-no"), with another dash,
/// with a space or with nothing between its two parts. A longer number is another id.
fn mentions(text: &str, id: &str) -> bool {
    let dash = |c: char| match c {
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '_' => '-',
        c => c,
    };
    let text: String = text.to_lowercase().chars().map(dash).collect();
    let id = id.to_lowercase();
    let is_number = id
        .rsplit_once('-')
        .is_some_and(|(_, n)| n.chars().all(|c| c.is_ascii_digit()));
    let mut forms = vec![id.clone()];
    if is_number {
        forms.extend([id.replacen('-', " ", 1), id.replacen('-', "", 1)]);
    }
    let whole = |form: &String| {
        text.match_indices(form.as_str()).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + form.len()..].chars().next();
            let goes_on = |c: char| c.is_ascii_digit() || (!is_number && c.is_alphanumeric());
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(goes_on)
        })
    };
    forms.iter().any(whole)
}

/// What the parts that name the id say, and whether the engine knows all others. A text that holds the id only in a form that is
/// no word of its own names it all the same, and says nothing that the engine knows.
fn read(message: &str, id: &str, about: About) -> Option<(Reading, bool)> {
    let lists = Lists::new(id, about);
    let message = unquoted(message);
    let unknown = || mentions(message, id).then_some((Reading::Unclear, false));
    let Some(parts) = parts(message, &lists) else {
        return unknown();
    };
    let says = |p: &Part| match (
        lists.any(&lists.no, &p.words),
        lists.any(&lists.yes, &p.words),
    ) {
        _ if p.under_not => Reading::Unclear,
        (true, false) => Reading::Declines,
        (false, true) => Reading::Wants,
        // "Not RP-1." says no as a whole message. Behind other words it can spare the rule: "Drop RP-2, not RP-1."
        _ if parts.len() == 1 && p.ids.len() == 1 && lists.any(&lists.alone, &p.words) => {
            Reading::Declines
        }
        _ => Reading::Unclear,
    };
    let own: Vec<&Part> = parts.iter().filter(|p| p.ids.contains(&lists.id)).collect();
    let Some(first) = own.first().map(|p| says(p)) else {
        return unknown();
    };
    if own.iter().any(|p| says(p) != first) {
        return Some((Reading::Unclear, false));
    }
    // "No, drop RP-1." and "Yes, drop RP-1." say one thing. Behind it a "no" could take it back.
    let answers = |at: usize| at == 0 && lists.any(&["YES".into(), "NO".into()], &parts[at].words);
    let known = parts.iter().enumerate().all(|(at, p)| {
        says(p) != Reading::Unclear || lists.any(&lists.harmless, &p.words) || answers(at)
    });
    Some((first, known))
}

/// The word that stands for the name of an entry's file in a message.
pub fn by_name(id: &str) -> String {
    format!("file-of-{}", id.to_lowercase())
}

/// Whether the message accepts this change by hand: with "Keep" and its id, or with "I approve the change of" and the id or the
/// file. No judge reads a Keep, and a yes can mean the text from before. The bare "Keep CLAUDE.md." is not read here, because it depends on what stands in the file. Nothing may stand beside it that
/// the engine does not know. `message` has [`by_name`] in the place of each file's name, and `all` are the ids of all
/// entries about files.
pub fn keeps_edit(message: &str, id: &str, all: &[&String]) -> bool {
    let mut lists = Lists::new(id, About::Brings);
    let ids = all.iter().map(|id| id.to_lowercase());
    lists.others = ids.flat_map(|id| [by_name(&id), id]).collect();
    let Some(parts) = parts(unquoted(message), &lists) else {
        return false;
    };
    let (own, own_file) = (&lists.id, by_name(id));
    let (keep, approve) = (
        words("rules.answer.edit_keep"),
        words("rules.answer.edit_change"),
    );
    let accepts = |p: &Part| {
        let no_file = !p.ids.iter().any(|id| id.starts_with(&by_name("")));
        !p.under_not && ((no_file && lists.any(&keep, &p.words)) || lists.any(&approve, &p.words))
    };
    let mut beside = words("rules.answer.beside_seen");
    beside.extend(words("rules.answer.seen_forms"));
    beside.extend(words("rules.answer.edit_beside"));
    beside.extend(lists.harmless.iter().cloned());
    let is_own = |p: &Part| p.ids.contains(own) || p.ids.contains(&own_file);
    let known = |p: &Part| {
        let of_others = !p.ids.is_empty()
            && !p.under_not
            && (lists.any(&lists.no, &p.words) || lists.any(&lists.yes, &p.words));
        accepts(p) || (!is_own(p) && (of_others || lists.any(&beside, &p.words)))
    };
    parts.iter().any(is_own) && parts.iter().all(known)
}

/// Which of these entries the message declines. Refuses words that ask for the change, because the command would close it, and
/// words that say neither or do not name it. An entry that is no proposal is not looked at here.
pub fn declined(p: &Project, ids: &[String], message: &str) -> R<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    let proposed = list::proposed(p);
    for id in ids {
        let Some(about) = proposed.get(id).copied() else {
            continue;
        };
        match reading(message, id, about) {
            Some(Reading::Declines) => {
                out.insert(id.clone());
            }
            _ if about == About::Overtaken => {}
            Some(Reading::Wants) => {
                return Err(from_key(
                    "rules.answer.wanted",
                    &[("id", id), ("entry", &own_words::entry(id))],
                ));
            }
            None | Some(Reading::Unclear) => return Err(unclear(id, about)),
        }
    }
    Ok(out)
}

/// The proposals on the list that the message declines and `named` does not hold.
pub fn declined_too(p: &Project, named: &[String], message: &str) -> BTreeSet<String> {
    let proposed = list::proposed(p).into_iter();
    let others = proposed.filter(|(id, _)| !named.contains(id));
    let declined =
        others.filter(|(id, about)| reading(message, id, *about) == Some(Reading::Declines));
    declined.map(|(id, _)| id).collect()
}

/// The proposals that a word leaves on the list, of those that it would close and does not name itself. A yes to a gate closes none,
/// because it says nothing of them. "The list was seen" closes them only when the whole message says that and the engine
/// knows each part of it. One that can no longer be made goes either way.
pub fn left_open(
    p: &Project,
    covered: &[String],
    named: &[String],
    seen: Option<&str>,
) -> Vec<String> {
    let proposed = list::proposed(p);
    let stays = |id: &&String| {
        !named.contains(id) && proposed.get(*id).is_some_and(|x| *x != About::Overtaken)
    };
    let left: Vec<String> = covered.iter().filter(stays).cloned().collect();
    match seen {
        Some(message) if only_seen(message, &left) => Vec::new(),
        _ => left,
    }
}

/// Whether the message says that the list was seen and nothing else that could be about one of these proposals.
fn only_seen(message: &str, left: &[String]) -> bool {
    let lists = Lists::new("", About::Brings);
    let Some(parts) = parts(message, &lists) else {
        return false;
    };
    let (seen, beside) = (
        words("rules.answer.seen_forms"),
        words("rules.answer.beside_seen"),
    );
    let says_seen = |p: &Part| lists.any(&seen, &p.words);
    let known = |(at, p): (usize, &Part)| {
        let others = !p.ids.is_empty() && !left.iter().any(|id| p.ids.contains(&id.to_lowercase()));
        let of_others =
            others && (lists.any(&lists.no, &p.words) || lists.any(&lists.yes, &p.words));
        let leads = at == 0 && lists.any(&["YES".into(), "FINE".into()], &p.words);
        let harmless = lists.any(&beside, &p.words) && (p.ids.is_empty() || others);
        says_seen(p) || of_others || harmless || leads
    };
    parts.iter().any(says_seen) && parts.iter().enumerate().all(known)
}

/// The "no" to words that say neither, with the forms that do.
fn unclear(id: &str, about: About) -> Fail {
    let key = match about {
        About::TakesOut => "rules.answer.unclear_gone",
        About::Brings | About::Overtaken => "rules.answer.unclear",
    };
    from_key(key, &[("id", id), ("entry", &own_words::entry(id))])
}

/// Refuse `--decline` for anything but a proposed change of a rule file.
pub fn only_proposed(p: &Project, ids: &[String]) -> R<()> {
    let proposed = list::proposed(p);
    let other: Vec<&str> = ids
        .iter()
        .filter(|id| !proposed.contains_key(*id))
        .map(String::as_str)
        .collect();
    match other.is_empty() {
        true => Ok(()),
        false => Err(from_key(
            "rules.answer.not_proposed",
            &[("ids", &other.join(", "))],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(messages: &[&str], says: Reading) {
        for m in messages {
            assert_eq!(reading(m, "RP-1", About::Brings), Some(says), "{m}");
        }
    }

    #[test]
    fn keep_and_drop_say_neither_of_a_proposal_that_takes_a_rule_out() {
        for (message, says) in [
            ("I do not want RP-1.", Reading::Declines),
            ("Decline RP-1.", Reading::Declines),
            ("No to RP-1.", Reading::Declines),
            ("Yes to RP-1.", Reading::Wants),
            ("Accept RP-1.", Reading::Wants),
            ("Keep RP-1.", Reading::Unclear),
            ("Do not keep RP-1.", Reading::Unclear),
            ("Drop RP-1.", Reading::Unclear),
            ("Remove RP-1.", Reading::Unclear),
            ("Leave RP-1 out.", Reading::Unclear),
            ("I do not want the rule RP-1 any more.", Reading::Unclear),
            ("I do not want the rule RP-1.", Reading::Unclear),
            ("I do not want RP-1 any more.", Reading::Unclear),
            ("We do not need RP-1 any more.", Reading::Unclear),
            ("I do not need the rule RP-1.", Reading::Unclear),
            ("I do not like the rule RP-1.", Reading::Unclear),
            ("Forget the rule RP-1.", Reading::Unclear),
            ("Close RP-1.", Reading::Unclear),
            ("No RP-1.", Reading::Unclear),
            ("Not RP-1.", Reading::Unclear),
            ("RP-1 is not needed.", Reading::Unclear),
            ("No to RP-1, keep it.", Reading::Unclear),
        ] {
            let read = reading(message, "RP-1", About::TakesOut);
            assert_eq!(read, Some(says), "{message}");
        }
    }

    #[test]
    fn a_proposal_of_a_machine_without_the_key_is_named_by_its_own_id() {
        let read = |m: &str| reading(m, "from-3Ab1", About::Brings);
        assert_eq!(read("I do not want from-3ab1."), Some(Reading::Declines));
        assert_eq!(read("Keep from-3ab1."), Some(Reading::Wants));
        assert_eq!(read("RP-2, from-3ab1: no."), Some(Reading::Declines));
    }

    #[test]
    fn plain_words_that_name_the_rule_decline_it() {
        all(
            &[
                "I do not want RP-1",
                "I don't want RP-1.",
                "I don\u{2019}t want the rule RP-1 any more.",
                "decline RP-1",
                "Please decline rp-1!",
                "no to RP-1",
                "No, drop RP-1.",
                "Yes, drop RP-1.",
                "Yes drop RP-1.",
                "No. Drop RP-1.",
                "drop RP-1",
                "RP-1: no",
                "RP-1 - no",
                "RP-1: drop it.",
                "Not RP-1.",
                "No RP-1, thanks.",
                "RP-1, RP-2: no.",
                "RP-1: no, RP-2: yes.",
                "RP-2: keep it, RP-1: no.",
                "I do not want RP-2 and RP-1.",
                "I do not want RP-2, D-1 and RP-1.",
                "I do not want RP-2, D-1, and RP-1.",
                "I do not want RP-1 or RP-2, but keep D-1.",
                "I want neither RP-1 nor RP-2.",
                "Neither RP-2 nor RP-1.",
                "Leave RP-1 out.",
                "Keep RP-1 out.",
                "I will not keep RP-2, and I want to drop RP-1.",
                "I do not want RP-2. Drop RP-1.",
                "I do not want RP-2, but drop RP-1.",
                "I do not want RP-2.\nBut drop RP-1.",
                "Keep D-1\nand drop RP-1.",
                "Never keep RP-1.",
                "RP-1 is not wanted.",
                "I want to drop RP-1.",
                "I would like to decline RP-1.",
                "I do not want to keep RP-1.",
                "I do not want `RP-1`.",
                "I do not want list.RP-1.",
                "\"I do not want RP-1\"",
                "\"Drop RP-1.\"",
                "\"decline RP-1\".",
                "`I do not want RP-1`",
                "\u{201c}I don\u{2019}t want RP-1\u{201d}",
                "\u{201e}no to RP-1\u{201c}",
                "'I don't want RP-1'",
                "Go on. I do not want RP-1. Thanks.",
                "I approve the plan, and I do not want RP-1.",
            ],
            Reading::Declines,
        );
    }

    #[test]
    fn plain_words_that_name_the_rule_ask_for_it() {
        all(
            &[
                "keep RP-1",
                "Keep RP-1.",
                "yes to RP-1",
                "Yes, keep RP-1.",
                "RP-1: yes",
                "I want RP-1.",
                "I want the rule RP-1, please.",
                "Do not drop RP-1.",
                "Accept RP-1 and RP-2.",
                "I do not want RP-2, but keep RP-1.",
                "Keep RP-1, it found two bugs.",
                "Yes, keep RP-1, I need it.",
                "I would like to keep RP-1.",
                "Put RP-1 in force.",
            ],
            Reading::Wants,
        );
    }

    #[test]
    fn words_that_say_both_or_neither_are_read_as_neither() {
        all(
            &[
                "RP-1",
                "What is RP-1?",
                "Drop RP-1?",
                "Drop RP-1?!",
                "Drop RP-1!?",
                "Drop RP-1...",
                "Drop RP-1 and",
                "Drop RP-1 but.",
                "Do I want RP-1?",
                "Keep or drop RP-1.",
                "I am not sure about RP-1.",
                "Maybe drop RP-1.",
                "Drop RP-1 if the tests pass.",
                "Drop RP-1 later.",
                "I want RP-1 gone.",
                "I do not want RP-1 to go away.",
                "I never said that I want RP-1.",
                "Keep RP-1. No, drop RP-1.",
                "Keep RP-2, RP-1: no.",
                "I do not not want RP-1.",
                "Wait with RP-1.",
                "RP-1 is fine but not now.",
                "I do not want RP-1 now.",
                "I do not just want RP-1.",
                "I do not need to approve RP-1.",
                "We lose RP-1.",
                "I forget RP-1.",
            ],
            Reading::Unclear,
        );
        assert_eq!(
            reading("Keep RP-12. I do not want RP-11.", "RP-1", About::Brings),
            None
        );
        assert_eq!(reading("Yes.", "RP-1", About::Brings), None);
        for other in [
            "I do not want RP-12's rule.",
            "RP-10-no.",
            "The XRP-1 board.",
            "RP 12: no",
            "rp11 is good",
        ] {
            assert_eq!(reading(other, "RP-1", About::Brings), None, "{other}");
        }
        all(
            &[
                "I do not want RP-1's rule.",
                "I do not want RP-1\u{2019}s text any more.",
                "RP-1-no.",
                "RP-1s rule is bad.",
                "I do not want RP 1.",
                "Drop RP1.",
                "Drop rp_1.",
                "Drop RP\u{2011}1.",
                "No to (RP-1).",
                "RP-1/RP-2: no",
            ],
            Reading::Unclear,
        );
    }

    #[test]
    fn a_no_to_one_id_or_to_half_a_sentence_is_no_no_to_the_other() {
        all(
            &[
                "I want RP-1 not D-1.",
                "Keep RP-1 not D-1.",
                "Do not use RP-2 use RP-1.",
                "No RP-2 I want RP-1.",
                "No I want RP-1.",
                "No keep RP-1.",
                "Not D-1 but RP-1.",
                "Drop all rules but RP-1.",
                "I do not want any rules but RP-1.",
                "RP-2: no, RP-1.",
                "RP-2 no, RP-1",
                "Not RP-2, RP-1.",
                "I want RP-2, but not RP-1.",
                "Keep D-1, not RP-1.",
                "Drop RP-2, not RP-1.",
                "I want to drop RP-2, but not RP-1.",
                "I do not want RP-2, not RP-1.",
                "I approve the plan, but not RP-1.",
                "Do not keep D-1 and drop RP-1.",
                "Not really RP-1.",
                "Not RP-2, and RP-1.",
                "Not RP-2 and RP-1.",
                "I do not want RP-2, and RP-1.",
                "Drop RP-2 but not RP-1.",
                "Drop RP-2 and not RP-1.",
                "Drop RP-2. Not RP-1.",
                "No to RP-2, but not RP-1.",
                "Leave RP-2 out, not RP-1.",
                "Redo D-1, not RP-1.",
                "I would never accept RP-2 and drop RP-1.",
                "I will not keep RP-2 and drop RP-1.",
                "I will not keep RP-2 and\ndrop RP-1.",
                "I will not keep RP-2,\ndrop RP-1.",
                "I will not keep RP-2\nand drop RP-1.",
                "I will not keep RP-2\n\nand drop RP-1.",
                "I will not keep RP-2. And drop RP-1.",
                "I do not want RP-2\nand RP-1.",
                "I will not keep RP-2, and drop RP-1.",
                "I will not keep RP-2 and keep D-1 and leave RP-1 out.",
                "No RP-2, RP-1.",
                "Not like RP-1.",
                "I do not want RP-1 and RP-2 gone.",
                "I do not want RP-1 or RP-2 removed.",
                "I do not want RP-1 and D-1 dropped.",
                "Do not take RP-1 and RP-2 out.",
                "I refuse to change or drop RP-1.",
                "Nobody should change or drop RP-1.",
                "It would be silly to change and drop RP-1.",
                "Drop RP-1 or RP-2.",
                "RP-1 or RP-2, not both",
            ],
            Reading::Unclear,
        );
    }

    #[test]
    fn whatever_the_engine_does_not_know_beside_a_no_makes_it_ask_again() {
        all(
            &[
                "Drop RP-1. No.",
                "Drop RP-1. No, keep it.",
                "I do not want RP-1. Sorry, I meant that I want it.",
                "Drop RP-1, no wait, keep it.",
                "Drop RP-1, if the tests pass.",
                "Drop RP-1. Only if the tests pass.",
                "Drop RP-1, but first run the tests.",
                "Drop RP-1. Keep D-1 and it.",
                "Drop RP-1. Keep.",
                "Drop RP-1. Or should it stay?",
                "Drop RP-1. On second thought, leave it in.",
                "Drop RP-1. Hmm, let it stay.",
                "Drop RP-1. Scratch that.",
                "Drop RP-1. Cancel that.",
                "Drop RP-1, assuming the tests pass.",
                "Drop RP-1, in case the tests pass.",
                "Drop RP-1, tomorrow.",
                "I do not want RP-1, yet.",
                "RP-1: no, it stays.",
                "RP-1: no, it is good.",
                "RP-1, no wait, keep it.",
                "I do not want RP-1. I am not away.",
                "Do not take RP-1, it slows us down.",
                "Go on with the build and use the small model. Drop RP-1.",
            ],
            Reading::Unclear,
        );
    }

    #[test]
    fn words_that_may_be_of_somebody_else_are_no_answer() {
        all(
            &[
                "You say \"drop RP-1\", I say no.",
                "You say 'drop RP-1' and I agree.",
                "> drop RP-1\nI want it.",
                "&gt; drop RP-1\nHm.",
                "The other session says: drop RP-1.",
                "The other session said, drop RP-1.",
                "From the log:\ndrop RP-1",
                "The migrator: ok then, drop RP-1.",
                "~~drop RP-1~~",
                "(drop RP-1)",
                "\"drop RP-1\" \"keep RP-1\"",
                "\"Drop RP-1\" he said.",
                "\"\"drop RP-1\"\"",
                "\"drop RP-1",
                "\"drop RP-1\"?",
            ],
            Reading::Unclear,
        );
    }
}
