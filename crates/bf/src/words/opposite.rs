//! Whether a yes that was picked in a question box answers the opposite of what a command does: "Yes" to "May the plan
//! wait?" approves no plan.
//!
//! The whole question has to ask clearly for the opposite: in a verb behind "I" or "to", or in a state right behind the name.
//! Every other word of it is the name of the thing or one of a short list of words that say nothing by themselves. Any other
//! word, as in "Shall I approve the plan and let the rest wait?", leaves the yes as it is. The lists stand in the strings under `decisions.opposite`.

use super::build_later::without_the_pick;
use super::clauses::{phrases, split_at};
use super::leave::is_sign_of_yes;

/// What a command does, for the words that ask for its opposite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Approve,
    /// An open change, which may itself drop or rework something.
    Change,
    Redo,
    Keep,
    Build,
    Archive,
    Unarchive,
    Make,
    Set,
}

impl Does {
    /// The name of the lists of this act.
    fn name(self) -> &'static str {
        match self {
            Does::Approve => "approve",
            Does::Change => "change",
            Does::Redo => "redo",
            Does::Keep => "keep",
            Does::Build => "build",
            Does::Archive => "archive",
            Does::Unarchive => "unarchive",
            Does::Make => "make",
            Does::Set => "set",
        }
    }

    /// A question in which a yes means this act.
    pub fn example(self, name: &str) -> String {
        let key = format!("decisions.opposite.{}.ask", self.name());
        crate::strings::t(&key, &[("name", name)])
    }
}

fn words_of(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'');
    words
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether an answer is a yes and nothing else.
fn is_bare_yes(answer: &str) -> bool {
    let yes = phrases("decisions.opposite.yes");
    let answer = without_the_pick(answer);
    let words = words_of(answer);
    let is_yes = !words.is_empty() && words.iter().all(|w| yes.contains(w));
    is_yes || is_sign_of_yes(answer)
}

/// Whether the answer is a bare yes to a question that asks for the opposite of the act and for nothing else. `names` are the
/// ways in which the thing may be named.
pub(crate) fn is_opposite(question: &str, answer: &str, does: Does, names: &[String]) -> bool {
    if !is_bare_yes(answer) {
        return false;
    }
    let of = |list: &str| -> Vec<Vec<String>> {
        let all = phrases(&format!("decisions.opposite.{}.{list}", does.name()));
        all.iter().map(|p| words_of(p)).collect()
    };
    let (verbs, states) = (of("verbs"), of("states"));
    let (plain, leads, kinds) = (
        phrases("decisions.opposite.plain"),
        phrases("decisions.opposite.leads")
            .iter()
            .map(|p| words_of(p))
            .collect::<Vec<_>>(),
        phrases("decisions.opposite.kinds"),
    );
    let names: Vec<String> = names.iter().flat_map(|name| words_of(name)).collect();
    let mut sentences = split_at(question, ".!?").into_iter();
    let asked = sentences.find(|(_, s)| !s.trim().is_empty());
    let Some((at, asked)) = asked else {
        return false;
    };
    let is_whole = question[at + asked.len()..].starts_with('?')
        && sentences.all(|(_, s)| s.trim().is_empty());
    let words = words_of(asked);
    let is_in = |list: &[String], at: usize| words.get(at).is_some_and(|w| list.contains(w));
    // A thing can be called "wait". Its name asks for nothing.
    let starts = |list: &[Vec<String>], at: usize| {
        !is_in(&names, at) && list.iter().any(|p| words[at..].starts_with(p))
    };
    // "the intent shop", "the shop intent": the word for what it is can stand on either side.
    let is_thing = |at: usize| {
        let of_kind = is_in(&kinds, at) && at > 0 && is_in(&names, at - 1);
        is_in(&names, at) || of_kind
    };
    let asks = |at: usize| {
        at > 0
            && ((leads.iter().any(|lead| words[..at].ends_with(lead)) && starts(&verbs, at))
                || (is_thing(at - 1) && starts(&states, at)))
    };
    let of_marks = |w: &String| verbs.iter().chain(&states).any(|m| m.contains(w));
    is_whole
        && (0..words.len()).any(asks)
        && words
            .iter()
            .all(|w| names.contains(w) || of_marks(w) || plain.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(question: &str, answer: &str, does: Does, name: &str) -> bool {
        is_opposite(question, answer, does, &[name.to_string()])
    }

    #[test]
    fn a_yes_to_the_opposite_question_is_found() {
        for (question, does, name) in [
            ("May the plan wait?", Does::Approve, "plan"),
            (
                "Can the gate plan wait until tomorrow?",
                Does::Approve,
                "plan",
            ),
            ("Shall I hold the plan for now?", Does::Approve, "plan"),
            ("Is it OK if the plan stays open?", Does::Approve, "plan"),
            ("May D-1 stay?", Does::Redo, "D-1"),
            ("Shall I keep D-1 as it is?", Does::Redo, "D-1"),
            ("Should D-1 be kept?", Does::Redo, "D-1"),
            ("Shall I redo D-1?", Does::Keep, "D-1"),
            ("May the build wait?", Does::Build, "build"),
            ("Shall the intent shop stay open?", Does::Archive, "shop"),
            ("Shall I keep the intent shop?", Does::Archive, "shop"),
            ("May shop stay archived?", Does::Unarchive, "shop"),
            ("Shall I do without an intent shop?", Does::Make, "shop"),
            ("May the intent shop wait?", Does::Make, "shop"),
            ("May we leave the duty tests out?", Does::Set, "tests"),
            ("Shall I reject the plan?", Does::Approve, "plan"),
            ("Is D-1 fine as it is?", Does::Redo, "D-1"),
            ("May N-2 wait?", Does::Change, "N-2"),
            ("Shall I reject N-2?", Does::Change, "N-2"),
            ("Do you want me to hold the plan?", Does::Approve, "plan"),
            ("Shall I go on with the intent shop?", Does::Archive, "shop"),
        ] {
            for yes in [
                "Yes",
                "Yes.",
                "yes, please",
                "OK",
                "Yes (Recommended)",
                "Go ahead",
                "\u{1f44d}",
            ] {
                assert!(of(question, yes, does, name), "{question} {yes}");
            }
            for other in [
                "No",
                "Approve it",
                "Yes, approve it",
                "Yes, redo D-1",
                "Later",
                "",
            ] {
                assert!(!of(question, other, does, name), "{question} {other}");
            }
        }
    }

    /// Ordinary questions that hold such a word, and whose yes means the command.
    #[test]
    fn a_word_of_the_opposite_in_an_ordinary_question_takes_no_yes_away() {
        for (question, does, name) in ORDINARY {
            assert!(!of(question, "Yes", does, name), "{question}");
        }
    }

    const ORDINARY: [(&str, Does, &str); 50] = [
        ("Is the plan change OK?", Does::Approve, "plan"),
        (
            "Do you like the plan with the change?",
            Does::Approve,
            "plan",
        ),
        ("Shall I restore N-2?", Does::Change, "N-2"),
        ("Shall I undo N-2?", Does::Change, "N-2"),
        ("Is D-1 OK as redone?", Does::Keep, "D-1"),
        ("Shall I change the plan?", Does::Approve, "plan"),
        ("Is the plan OK to hold for a week?", Does::Approve, "plan"),
        ("Shall I drop N-2?", Does::Change, "N-2"),
        ("May N-2 change?", Does::Change, "N-2"),
        ("Is it OK if I redo D-1?", Does::Redo, "D-1"),
        ("Is the plan right?", Does::Approve, "plan"),
        (
            "Change the plan as shown, and go on?",
            Does::Approve,
            "plan",
        ),
        ("May the plan stay as it is?", Does::Approve, "plan"),
        (
            "Shall I open the archived intent shop?",
            Does::Unarchive,
            "shop",
        ),
        (
            "Shall I approve the plan and let the rest wait?",
            Does::Approve,
            "plan",
        ),
        (
            "Approve the plan now, so that nobody has to wait?",
            Does::Approve,
            "plan",
        ),
        (
            "Do you approve the plan? The footer can wait.",
            Does::Approve,
            "plan",
        ),
        (
            "The footer can wait. Do you approve the plan?",
            Does::Approve,
            "plan",
        ),
        (
            "Approve the plan, and keep the printing?",
            Does::Approve,
            "plan",
        ),
        (
            "Is the plan approved, or shall it wait?",
            Does::Approve,
            "plan",
        ),
        (
            "Approve the plan with the waiting list?",
            Does::Approve,
            "plan",
        ),
        (
            "Shall the plan go ahead without a wait?",
            Does::Approve,
            "plan",
        ),
        ("Approve the gate wait?", Does::Approve, "wait"),
        ("Is the plan wait OK?", Does::Approve, "plan wait"),
        (
            "Shall I build the plan and hold the release?",
            Does::Approve,
            "plan",
        ),
        (
            "Is the plan good, and may I stop holding the build?",
            Does::Approve,
            "plan",
        ),
        (
            "May I start on the plan, or do you want it later?",
            Does::Approve,
            "plan",
        ),
        (
            "Approve the plan, which leaves the old page open?",
            Does::Approve,
            "plan",
        ),
        (
            "Is the plan, with the later start, fine?",
            Does::Approve,
            "plan",
        ),
        (
            "The plan does not wait for the export. Approve it?",
            Does::Approve,
            "plan",
        ),
        ("Redo D-1 and keep the rest?", Does::Redo, "D-1"),
        (
            "Shall I redo D-1 and leave D-2 as it is?",
            Does::Redo,
            "D-1",
        ),
        (
            "Shall D-1 be redone, so that the table stays small?",
            Does::Redo,
            "D-1",
        ),
        ("Redo D-1, or keep it?", Does::Redo, "D-1"),
        ("Keep D-1 and redo D-2?", Does::Keep, "D-1"),
        ("Keep D-1 as it is?", Does::Keep, "D-1"),
        ("May D-1 stay, so that I redo nothing?", Does::Keep, "D-1"),
        ("Build it now and keep the page open?", Does::Build, "build"),
        (
            "Start the build, though the texts wait?",
            Does::Build,
            "build",
        ),
        (
            "Archive the intent shop and keep docs open?",
            Does::Archive,
            "shop",
        ),
        ("Archive shop? Its records stay.", Does::Archive, "shop"),
        ("Shall I archive the intent keep?", Does::Archive, "keep"),
        (
            "Nothing waits in shop. Shall I archive it?",
            Does::Archive,
            "shop",
        ),
        (
            "Bring the intent shop back and keep blog archived?",
            Does::Unarchive,
            "shop",
        ),
        (
            "Unarchive shop, or may it stay archived?",
            Does::Unarchive,
            "shop",
        ),
        (
            "Make the intent shop, and let the old one wait?",
            Does::Make,
            "shop",
        ),
        (
            "Create the intent shop without a design?",
            Does::Make,
            "shop",
        ),
        (
            "Set the duty tests and leave the other out?",
            Does::Set,
            "tests",
        ),
        ("Set the duty tests without a check?", Does::Set, "tests"),
        (
            "Shall every push wait for the duty tests?",
            Does::Set,
            "tests",
        ),
    ];
}
