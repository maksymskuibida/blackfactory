//! A yes to a design that lets the build wait: "Approved, build later." The words that put the build off say nothing against a
//! yes, but they stand beside many a no too: "Do not build yet, I want to read it before I approve." So the message is such a yes
//! only when every other word of it is one of a plain yes. In any doubt the human is asked.
//!
//! A part of a message counts as such only when all its words are of the short lists of the strings, under
//! `flowcmd.word.build_later`. "Later", "not now" and "wait" alone name no build, and "Do not build the export yet" speaks of a
//! part of the page. Both stay what they are, and so does anything else that is not in the lists.

use super::clauses::{phrases, split_at};
use super::decide::first_hit;

struct Lists {
    work: Vec<String>,
    verbs: Vec<String>,
    times: Vec<String>,
    noes: Vec<String>,
    now: Vec<String>,
    word: Vec<String>,
    beside: Vec<String>,
    joints: Vec<String>,
    leads: Vec<String>,
    starts: Vec<String>,
    plain: Vec<String>,
    marks: Vec<String>,
    weak: Vec<String>,
    things: Vec<String>,
    to_come: Vec<String>,
}

/// What a message says beside the words that put the build off.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Split {
    /// The message without them.
    pub rest: String,
    /// Whether the rest is a plain yes and nothing else.
    pub is_yes: bool,
}

/// A picked answer without the mark of the session's own pick: "Approve and build later (Recommended)".
pub(crate) fn without_the_pick(answer: &str) -> &str {
    let end = crate::strings::t("flowcmd.word.build_later.pick", &[]);
    let answer = answer.trim_end();
    let at = answer.len().checked_sub(end.len());
    let is_marked = |at: &usize| {
        let last = answer.get(*at..);
        last.is_some_and(|last| last.eq_ignore_ascii_case(&end))
    };
    at.filter(is_marked)
        .map_or(answer, |at| answer[..at].trim_end())
}

/// The message without the parts that put the build off. None when it has no such part. `names` are
/// those of the gate and the intent, which a plain yes can hold.
pub(crate) fn split(message: &str, names: &[&str]) -> Option<Split> {
    let lists = Lists::new();
    let mut rest = String::new();
    let mut found = false;
    for (at, sentence) in split_at(message, ".!?") {
        let end = at + sentence.len();
        let sign = message[end..].chars().next().map_or(0, char::len_utf8);
        let sign = &message[end..end + sign];
        let kept = match sign {
            "?" => vec![sentence],
            _ => lists.without_put_off(lists.parts_of(sentence)),
        };
        let kept = kept.concat();
        found |= kept.len() < sentence.len();
        if kept.trim().is_empty() {
            continue;
        }
        // What stood behind a part that is gone begins without the sign that parted the two.
        let is_cut = !sentence.starts_with(&kept);
        let kept = match is_cut {
            true => kept.trim_start_matches(|c: char| is_sign(c) || c == ' '),
            false => &kept,
        };
        rest.push_str(kept);
        rest.push_str(sign);
    }
    let is_yes = lists.is_plain_yes(&rest, names);
    found.then_some(Split { rest, is_yes })
}

fn is_sign(c: char) -> bool {
    ",;:()\u{2013}\u{2014}".contains(c)
}

/// The words of a part in small letters.
fn words_of(part: &str) -> Vec<String> {
    let part = part.to_lowercase().replace('\u{2019}', "'");
    let words = part.split(|c: char| !c.is_alphanumeric() && c != '\'');
    let words = words.map(|w| w.trim_matches('\''));
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

impl Lists {
    fn new() -> Lists {
        let of = |name: &str| phrases(&format!("flowcmd.word.build_later.{name}"));
        Lists {
            work: of("work"),
            verbs: of("verbs"),
            times: of("times"),
            noes: of("noes"),
            now: of("now"),
            word: of("word"),
            beside: of("beside"),
            joints: of("joints"),
            leads: of("leads"),
            starts: of("starts"),
            plain: of("plain"),
            marks: of("marks"),
            weak: of("weak"),
            things: of("things"),
            to_come: of("to_come"),
        }
    }

    /// Whether a text is a plain yes: all its words are of the list or a name, no sentence of it asks, and one is a word of approval.
    /// "Fine" and its like are one only beside what they are about: "OK, do not build it" can be a no to all of it.
    fn is_plain_yes(&self, text: &str, names: &[&str]) -> bool {
        let words = words_of(text);
        let is_name = |w: &String| names.iter().any(|name| words_of(name).contains(w));
        let has = |list: &Vec<String>| words.iter().any(|w| list.contains(w));
        let asks = |(_, sentence): &(usize, &str)| {
            let first = words_of(sentence).into_iter().next();
            first.is_some_and(|w| w == "is" || w == "are")
        };
        words.iter().all(|w| self.plain.contains(w) || is_name(w))
            && (has(&self.marks) || (has(&self.weak) && has(&self.things)))
            && !text.contains('?')
            && first_hit(&words.join(" "), &self.to_come).is_none()
            && !split_at(text, ".!,;").iter().any(asks)
    }

    /// The parts of a sentence, each with the sign or the joint before it: "Approved", ", but do not build yet".
    fn parts_of<'t>(&self, sentence: &'t str) -> Vec<&'t str> {
        let mut starts = vec![0];
        for (at, c) in sentence.char_indices() {
            let behind = &sentence[at + c.len_utf8()..];
            let next = behind.split(' ').next().unwrap_or_default().to_lowercase();
            // A sign inside a number or a path parts nothing.
            let is_end = behind.is_empty() || behind.starts_with(char::is_whitespace);
            let parts = match c {
                ' ' => next == "-" || self.joints.contains(&next),
                ',' | ';' | ':' => is_end,
                _ => is_sign(c),
            };
            // "Yes, but not yet" has one border, and not one at the sign and one at the joint.
            let last = starts.last().copied().unwrap_or(0);
            let is_first = at == 0 || !words_of(&sentence[last..at]).is_empty();
            if parts && is_first {
                starts.push(at);
            }
        }
        let ends = starts[1..].iter().copied().chain([sentence.len()]);
        let all = starts
            .iter()
            .zip(ends)
            .map(|(from, to)| &sentence[*from..to]);
        all.filter(|part| !part.is_empty()).collect()
    }

    /// The parts without those that put the build off, and without a "later" or a "not now" that goes on from one.
    fn without_put_off<'t>(&self, parts: Vec<&'t str>) -> Vec<&'t str> {
        let mut kept = Vec::new();
        let mut goes_on = false;
        for part in parts {
            let words = words_of(part);
            if words.is_empty() {
                kept.push(part);
                continue;
            }
            let only_when = |w: &String| {
                [&self.times, &self.noes, &self.now, &self.joints]
                    .iter()
                    .any(|l| l.contains(w))
            };
            if self.puts_off(&words) || (goes_on && words.iter().all(only_when)) {
                goes_on = true;
                continue;
            }
            goes_on = false;
            match self.behind_a_yes(part) {
                Some(yes) => {
                    goes_on = true;
                    kept.push(yes);
                }
                None => kept.push(part),
            }
        }
        kept
    }

    /// The yes before words that put the build off with no sign between the two: "Yes" of "Yes build later".
    fn behind_a_yes<'t>(&self, part: &'t str) -> Option<&'t str> {
        let spaces = part.match_indices(' ').map(|(at, _)| at);
        spaces.into_iter().find_map(|at| {
            let (yes, behind) = (words_of(&part[..at]), words_of(&part[at..]));
            let is_yes = yes.iter().all(|w| self.leads.contains(w));
            // "I approve the build later" gives the yes later.
            let is_whole = yes.last().is_some_and(|w| w != "the" && w != "this");
            let starts = behind.first().is_some_and(|w| self.starts.contains(w));
            (is_yes && is_whole && starts && self.puts_off(&behind)).then_some(&part[..at])
        })
    }

    /// Whether words put the build off and say nothing else. "Do not wait with the build" says the opposite, so a "not" stands
    /// for itself and never beside a word such as "wait".
    fn puts_off(&self, words: &[String]) -> bool {
        let all = [
            &self.work,
            &self.verbs,
            &self.times,
            &self.noes,
            &self.now,
            &self.beside,
            &self.joints,
        ];
        let count = |list: &Vec<String>| words.iter().filter(|w| list.contains(w)).count();
        let has = |list: &Vec<String>| count(list) > 0;
        let for_a_word = first_hit(&words.join(" "), &self.word).is_some();
        let puts_off = match count(&self.noes) {
            0 => has(&self.verbs) || has(&self.times) || for_a_word,
            1 => !has(&self.verbs) && (!has(&self.times) || has(&self.now) || for_a_word),
            _ => false,
        };
        puts_off
            && has(&self.work)
            && words
                .iter()
                .all(|w| all.iter().any(|list| list.contains(w)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(message: &str) -> Option<Split> {
        split(message, &["search", "shop"])
    }

    #[test]
    fn the_words_on_the_build_go_and_the_yes_stays() {
        for (message, rest) in [
            ("Approved, build later", "Approved"),
            ("Approve, build later.", "Approve."),
            ("Yes, but don't build yet.", "Yes."),
            ("Yes, but don\u{2019}t build it yet!", "Yes!"),
            ("yes but do not start yet", "yes"),
            (
                "The design is fine, wait with the build",
                "The design is fine",
            ),
            (
                "The design is good. Do not build it now, later.",
                "The design is good.",
            ),
            (
                "Hold the build for now, the plan is approved.",
                "the plan is approved.",
            ),
            ("Approved and build it later", "Approved"),
            (
                "Approved \u{2014} no build yet, please",
                "Approved , please",
            ),
            ("Approved - build later", "Approved"),
            ("Approved (build later)", "Approved )"),
            ("Yes build later", "Yes"),
            (
                "I approve the plan, but build it only when I say so.",
                "I approve the plan.",
            ),
            ("Approved. The build can wait.", "Approved."),
            ("Yes, start building when I tell you", "Yes"),
            ("Approved, don't build until I say so", "Approved"),
            (
                "Approved, nothing is built yet, thanks for the page",
                "Approved, thanks for the page",
            ),
        ] {
            let found = of(message).unwrap_or_else(|| panic!("{message}"));
            assert_eq!(found.rest.trim(), rest, "{message}");
            assert!(found.is_yes, "{message}");
        }
    }

    #[test]
    fn what_names_no_build_or_more_than_the_build_stays_whole() {
        for message in [
            "Later",
            "Not now.",
            "Wait",
            "Yes, later",
            "Approved, but not now",
            "Approved, but wait",
            "Approved, but do not build the export yet",
            "Approved, don't wait with the build",
            "Approved, do not hold the build",
            "Approved, build it",
            "Approved, build it now",
            "Approved, start tomorrow",
            "Approved, build it until Monday",
            "I approve the build later",
            "Can you build later?",
            "Yes, wait with the build until the button is blue",
        ] {
            assert_eq!(of(message), None, "{message}");
        }
    }

    #[test]
    fn anything_beside_a_plain_yes_makes_it_none() {
        for message in [
            "Wait with the build.",
            "I will approve and build later",
            "I would approve it, but do not build yet",
            "The button is too small, build later",
            "Don't build yet, I want to read it before I approve.",
            "Don't start yet, I still need to approve the plan.",
            "Do not build yet, I have to approve it first.",
            "Before I approve it, do not build.",
            "Wait with the build, I approve it tomorrow.",
            "I can approve it when I am home, don't build yet.",
            "Yes, I am reading it, don't build yet.",
            "Approved? Do not build yet.",
            "Is the plan approved, build later",
            "The plan is for me to approve, don't build yet.",
            "I like it, everything is for me to approve. Do not build yet.",
            "OK, don't build it.",
            "Fine, don't build it.",
            "Good, do not build it.",
            "Sure, don't build it.",
            "It is fine, don't build it",
            "Approved, but rename the button, and build later.",
        ] {
            assert!(of(message).is_some_and(|x| !x.is_yes), "{message}");
        }
    }

    #[test]
    fn a_plain_yes_can_name_the_gate_and_the_intent() {
        for message in [
            "I approve the gate search of shop, build later.",
            "The page looks good, thank you. Build later.",
            "Yes, I like it, but do not build yet",
            "Yes to everything, build later",
            "Good work, approved. Do not build yet.",
            "The plan looks good to me, build later",
        ] {
            assert!(of(message).is_some_and(|x| x.is_yes), "{message}");
        }
    }
}
