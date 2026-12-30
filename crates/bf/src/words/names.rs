//! How a name is held: the one rule every decision applies to a name in the human's words.
//!
//! A message holds a name when the name stands in it as a whole word: the same letters, digits and
//! dashes with upper and lower case not told apart, with no letter or digit of any script, no combining
//! mark, no dash, no underscore, no slash and no backslash right before or after it and no dot right
//! before it. A dot right after it counts against it only when a letter, a digit, a dash, an underscore,
//! a slash or a backslash follows that dot. A space's name counts only with the word `space` right
//! beside it, quotes or backticks around the name allowed.

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// A combining mark of the ranges that matter in practice (accents, Indic and Hebrew points, joiners
/// of emoji, variation selectors).
fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
        | 0x05C4..=0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
        | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957 | 0x0962..=0x0963
        | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x200D | 0x20D0..=0x20FF | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F)
}

/// A dash that joins letters into one word. The two long ones of a sentence part words, so they end a name.
fn is_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'..='\u{2012}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// A character that, right beside a name, makes the name a part of something longer.
fn glues(c: char) -> bool {
    c.is_alphanumeric() || is_mark(c) || is_dash(c) || matches!(c, '_' | '/' | '\\')
}

fn quote_like(c: char) -> bool {
    matches!(
        c,
        '"' | '\''
            | '`'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201C}'
            | '\u{201D}'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '<'
            | '>'
    )
}

/// Where in `text` (as chars) the name stands as a whole word: where each place begins and ends.
pub fn name_places(text: &[char], name: &str) -> Vec<(usize, usize)> {
    occurrences(text, &chars_lower(name.trim()))
}

/// Where in `text` (as chars) the whole-word occurrences of `name` begin and end.
fn occurrences(text: &[char], name: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if name.is_empty() || text.len() < name.len() {
        return out;
    }
    for i in 0..=(text.len() - name.len()) {
        if !(0..name.len()).all(|j| lower(text[i + j]) == name[j]) {
            continue;
        }
        let end = i + name.len();
        if i > 0 {
            let b = text[i - 1];
            if glues(b) || b == '.' {
                continue;
            }
        }
        if end < text.len() {
            let a = text[end];
            if glues(a) {
                continue;
            }
            if a == '.' {
                if let Some(&n) = text.get(end + 1) {
                    if glues(n) {
                        continue;
                    }
                }
            }
        }
        out.push((i, end));
    }
    out
}

fn chars_lower(s: &str) -> Vec<char> {
    s.chars().map(lower).collect()
}

/// Does the message hold `name` as a whole word of its own?
pub fn holds_name(text: &str, name: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    !occurrences(&t, &chars_lower(name.trim())).is_empty()
}

/// The names that exist, for reading which of them a text holds where one word joins several.
pub struct Known(std::collections::BTreeSet<String>);

impl Known {
    pub fn new(names: impl IntoIterator<Item = String>) -> Known {
        Known(names.into_iter().map(|n| n.to_lowercase()).collect())
    }

    /// The ids one word joins with slashes or dashes: "N-1/N-2", "N-1/2" and "N-1-N-3" name both ends. A word that
    /// is an id itself stays whole, and so does a path.
    fn joined(&self, word: &str) -> Option<Vec<String>> {
        if self.0.contains(&word.to_lowercase()) {
            return Some(vec![word.to_string()]);
        }
        for (i, c) in word.char_indices() {
            let (left, right) = (&word[..i], &word[i + c.len_utf8()..]);
            if !matches!(c, '/' | '-') || !self.0.contains(&left.to_lowercase()) {
                continue;
            }
            let letters = left.rfind('-').map_or("", |d| &left[..=d]);
            let short = right.starts_with(|x: char| x.is_ascii_digit());
            let rest = self.joined(right).or_else(|| {
                let long = [letters, right].concat();
                short.then(|| self.joined(&long)).flatten()
            });
            // After a slash the first is named, whatever follows. A dash may belong to a longer word.
            let rest = rest.or_else(|| (c == '/').then(|| vec![right.to_string()]));
            if let Some(rest) = rest {
                return Some([vec![left.to_string()], rest].concat());
            }
        }
        // The first may be no name that exists: each piece then has to look like an id.
        let pieces: Vec<&str> = word.split('/').collect();
        let ids = pieces
            .iter()
            .all(|p| p.contains(|c: char| c.is_ascii_digit()));
        (pieces.len() > 1 && ids).then(|| pieces.into_iter().map(str::to_string).collect())
    }

    /// Whether the text holds one of these ways to write a name.
    pub fn holds(&self, text: &str, ways: &[String]) -> bool {
        let apart: String = text
            .split_inclusive(char::is_whitespace)
            .map(|w| {
                let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
                match self.joined(bare).filter(|ids| ids.len() > 1) {
                    Some(ids) => ids.join(" ") + " ",
                    None => w.to_string(),
                }
            })
            .collect();
        ways.iter().any(|x| holds_name(&apart, x))
    }
}

fn space_before(t: &[char], start: usize) -> bool {
    let mut i = start;
    while i > 0 && quote_like(t[i - 1]) {
        i -= 1;
    }
    let ws = i;
    while i > 0 && t[i - 1].is_whitespace() {
        i -= 1;
    }
    if i == ws || i < 5 {
        return false;
    }
    let w: String = t[i - 5..i].iter().map(|c| lower(*c)).collect();
    w == "space" && (i == 5 || !(t[i - 6].is_alphanumeric() || is_mark(t[i - 6])))
}

fn space_after(t: &[char], end: usize) -> bool {
    let mut i = end;
    while i < t.len() && quote_like(t[i]) {
        i += 1;
    }
    let ws = i;
    while i < t.len() && t[i].is_whitespace() {
        i += 1;
    }
    if i == ws || i + 5 > t.len() {
        return false;
    }
    let w: String = t[i..i + 5].iter().map(|c| lower(*c)).collect();
    w == "space" && (i + 5 == t.len() || !(t[i + 5].is_alphanumeric() || is_mark(t[i + 5])))
}

/// Does the message hold the space `name`: the name as a whole word with the word `space` right
/// before or right after it?
pub fn holds_space(text: &str, name: &str) -> bool {
    let t: Vec<char> = text.chars().collect();
    occurrences(&t, &chars_lower(name.trim()))
        .into_iter()
        .any(|(s, e)| space_before(&t, s) || space_after(&t, e))
}

/// The looser check that a message names a space other than the one decided: a name other than
/// `default` counts with or without the word `space`; `default`, a word of ordinary speech, counts
/// only with it.
pub fn names_space_loosely(text: &str, name: &str) -> bool {
    if name.trim().eq_ignore_ascii_case("default") {
        holds_space(text, name)
    } else {
        holds_name(text, name)
    }
}

/// What an instruction to use an intent may say: the verbs of a tie, or those and the verbs of an
/// unarchiving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Use,
    BringBack,
}

/// The phrases of one key of the strings, written apart by `|`, each as its words in lower case.
fn phrases(key: &str) -> Vec<Vec<String>> {
    crate::strings::t(key, &[])
        .split('|')
        .map(|p| {
            p.split_whitespace()
                .map(|w| w.to_lowercase())
                .collect::<Vec<_>>()
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// The words of a clause in lower case, with quotes and brackets around each word stripped.
fn clause_words(clause: &str) -> Vec<String> {
    clause
        .split_whitespace()
        .map(|w| {
            w.trim_matches(quote_like)
                .chars()
                .map(|c| if c == '\u{2019}' { '\'' } else { lower(c) })
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Strip one phrase of `list` from the front of `w`, if one stands there.
fn strip_front(w: &mut Vec<String>, list: &[Vec<String>]) -> bool {
    for p in list {
        if w.len() >= p.len() && w[..p.len()] == p[..] {
            w.drain(..p.len());
            return true;
        }
    }
    false
}

fn strip_back(w: &mut Vec<String>, list: &[Vec<String>]) -> bool {
    for p in list {
        if w.len() >= p.len() && w[w.len() - p.len()..] == p[..] {
            w.truncate(w.len() - p.len());
            return true;
        }
    }
    false
}

/// Does the message hold an instruction to use the intent `name`? A clause of a sentence
/// that is not a question must be the instruction and nothing more: a verb of the instruction at its
/// start, then the name, with `the` and the word `intent` allowed around the name and a few words of
/// politeness before and after, as in use intent first, work on first or switch to the first intent.
/// Words that only mention the name while they describe work hold no instruction.
pub fn says_to_use(text: &str, name: &str, how: Instruction) -> bool {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return false;
    }
    let mut verbs = phrases("decisions.tie_words.use");
    if how == Instruction::BringBack {
        verbs.extend(phrases("decisions.tie_words.bring_back"));
    }
    // The longest verb first, so switch to is taken whole before a shorter one.
    verbs.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let lead = phrases("decisions.tie_words.before");
    let tail = phrases("decisions.tie_words.after");
    let article = phrases("decisions.tie_words.article");
    let intent = phrases("decisions.tie_words.intent");
    let mut sentence = String::new();
    let mut sentences = Vec::new();
    for c in text.chars() {
        sentence.push(c);
        if matches!(c, '.' | '!' | '?' | '\n') {
            sentences.push(std::mem::take(&mut sentence));
        }
    }
    sentences.push(sentence);
    sentences
        .iter()
        .filter(|s| !s.trim_end().ends_with('?'))
        .flat_map(|s| s.split([',', ';', ':', '.', '!', '\n']))
        .any(|clause| {
            let mut w = clause_words(clause);
            while strip_front(&mut w, &lead) {}
            while strip_back(&mut w, &tail) {}
            if !strip_front(&mut w, &verbs) {
                return false;
            }
            strip_front(&mut w, &article);
            strip_front(&mut w, &intent);
            strip_back(&mut w, &intent);
            w.len() == 1 && w[0] == name
        })
}

/// Does a question of a question box ask to use the intent or the space `name`, as in shall I work on first? What
/// stands after the opening of the question is read like an instruction the human types.
pub fn asks_to_use(question: &str, name: &str, space: bool, how: Instruction) -> bool {
    let openings = phrases("decisions.tie_words.ask");
    let space_word = phrases("decisions.tie_words.space");
    let session = phrases("decisions.tie_words.session");
    question.split_inclusive(['?', '.', '!', '\n']).any(|s| {
        let Some(s) = s.strip_suffix('?') else {
            return false;
        };
        let mut w = clause_words(s);
        strip_front(&mut w, &openings);
        // Which session is said is no part of the instruction: shall I switch this session to shop?
        for p in &session {
            if let Some(k) = w.windows(p.len()).position(|x| x == p.as_slice()) {
                w.drain(k..k + p.len());
            }
        }
        if space {
            w.retain(|x| !space_word.contains(&vec![x.clone()]));
        }
        says_to_use(&w.join(" "), name, how)
    })
}

/// How a text names an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Naming {
    No,
    /// The word stands there, and it can be an everyday one: "the shop page looks good".
    Maybe,
    /// It names the intent: "the intent shop", "approved for shop.", "shop's gate".
    Clearly,
}

/// How a text names the intent `name`. A name can be an everyday word, so only a known form around it names it clearly, or a
/// name that no everyday word has the form of. `here` are the words that mean something else where the text was written, such
/// as a gate with the name of another intent: of those only the word `intent` beside it makes the name of an intent.
pub fn names_intent(text: &str, name: &str, here: &[&str]) -> Naming {
    let chars: Vec<char> = text.chars().collect();
    let is_here = here.iter().any(|w| w.eq_ignore_ascii_case(name.trim()));
    let is_odd = name.contains(|c: char| !c.is_alphabetic());
    let of_place = |(start, end): (usize, usize)| {
        let before: String = chars[..start].iter().collect();
        let after: String = chars[end..].iter().collect();
        if is_called_intent(&before, &after) {
            return Naming::Clearly;
        }
        match is_here {
            true => Naming::No,
            false if is_odd || is_in_a_known_form(&before, &after) => Naming::Clearly,
            false => Naming::Maybe,
        }
    };
    let places = name_places(&chars, name).into_iter();
    places.map(of_place).max().unwrap_or(Naming::No)
}

/// The last word of a text without the quotes around it, and the first.
fn last_word(text: &str) -> String {
    let word = text.split_whitespace().next_back().unwrap_or("");
    word.trim_start_matches(quote_like).to_lowercase()
}

fn first_word(text: &str) -> String {
    let word = text.trim_start_matches(quote_like);
    let word = word.split_whitespace().next().unwrap_or("");
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// "the intent shop", "intent `shop`", "the shop intent".
fn is_called_intent(before: &str, after: &str) -> bool {
    let intent = |w: String| phrases("decisions.tie_words.intent").contains(&vec![w]);
    let is_beside = |c: char| c.is_whitespace() || quote_like(c);
    intent(last_word(before.trim_end_matches(quote_like)))
        || (after.starts_with(is_beside) && intent(first_word(after)))
}

/// "`shop`", "shop's gate", "the shop gate", "approved for shop.", "shop: approved".
fn is_in_a_known_form(before: &str, after: &str) -> bool {
    let marks = ['`', '"', '\u{201C}', '\u{201D}'];
    let is_quoted = before.ends_with(marks) && after.starts_with(marks);
    let owns = ["'s ", "\u{2019}s "].iter().any(|s| after.starts_with(s));
    let has = |key: &str, w: String| phrases(key).contains(&vec![w]);
    let has_a_gate =
        after.starts_with(' ') && has("decisions.names_intent.behind", first_word(after));
    let ends = after
        .chars()
        .next()
        .is_none_or(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\n' | ')'));
    let is_led = ends && has("decisions.names_intent.before", last_word(before));
    let lead = before.trim_end();
    let starts = lead.is_empty() || lead.ends_with(['.', '!', '?']) || before.ends_with('\n');
    is_quoted || owns || has_a_gate || is_led || (starts && after.starts_with(':'))
}

#[cfg(test)]
mod tests {
    use super::{asks_to_use, names_intent, says_to_use, Instruction, Naming};

    #[test]
    fn an_intent_is_named_clearly_only_in_a_known_form() {
        for text in [
            "Yes, the intent shop is approved.",
            "Yes to the shop intent",
            "Approved for shop.",
            "Yes, approve shop",
            "Shop's gate is fine, approved.",
            "The shop gate is approved.",
            "Yes, `shop` is good.",
            "Shop: approved.",
            "Fine.\nshop: approved",
        ] {
            assert_eq!(names_intent(text, "shop", &[]), Naming::Clearly, "{text}");
        }
        for text in [
            "Yes, the shop page looks good, approved.",
            "The text for shop owners is fine, approved.",
            "Shop owners will like it, yes.",
        ] {
            assert_eq!(names_intent(text, "shop", &[]), Naming::Maybe, "{text}");
        }
        for text in [
            "Yes, the shops are fine.",
            "Yes, see shop/list.md.",
            "Yes, a workshop.",
        ] {
            assert_eq!(names_intent(text, "shop", &[]), Naming::No, "{text}");
        }
        // No everyday word has this form.
        let text = "Yes, shop-v2 looks good.";
        assert_eq!(names_intent(text, "shop-v2", &[]), Naming::Clearly);
        // The gate of this intent has the name of another intent.
        let here = ["plan"];
        let of = |text: &str| names_intent(text, "plan", &here);
        assert_eq!(of("Yes, I approve the plan."), Naming::No);
        assert_eq!(of("I approve the gate plan."), Naming::No);
        assert_eq!(of("I approve the intent plan."), Naming::Clearly);
    }

    #[test]
    fn a_question_asks_to_use_an_intent_only_when_it_says_so() {
        let asks = |q: &str| asks_to_use(q, "shop", false, Instruction::Use);
        assert!(asks("Shall I work on shop?"));
        assert!(asks(
            "The tests pass. Do you want me to switch to the intent shop now?"
        ));
        assert!(!asks("Shall I show the status of shop?"));
        assert!(!asks("Is shop done?"));
        assert!(asks("Continue with shop?"));
        assert!(asks("Shall I switch this session to shop?"));
        assert!(!asks("Work on shop stopped. Shall I go on?"));
        assert!(asks_to_use(
            "Shall I bring back shop?",
            "shop",
            false,
            Instruction::BringBack
        ));
        assert!(asks_to_use(
            "Shall I move to the space shop?",
            "shop",
            true,
            Instruction::Use
        ));
    }

    #[test]
    fn an_instruction_to_use_an_intent_is_read_as_one() {
        for text in [
            "use intent first",
            "use intent first intent",
            "Use `first`.",
            "work on first",
            "switch to intent first",
            "OK, switch to the first intent please.",
            "Let's go on with first. The login page is broken.",
        ] {
            assert!(says_to_use(text, "first", Instruction::Use), "{text}");
        }
    }

    #[test]
    fn words_that_only_mention_the_name_are_no_instruction() {
        for text in [
            "the first page is slow",
            "the page should use first data",
            "we need to work on first exports",
            "use first?",
            "fix the bug and use first",
            "use firstly",
            "bring back first",
        ] {
            assert!(!says_to_use(text, "first", Instruction::Use), "{text}");
        }
        assert!(says_to_use(
            "bring back first.",
            "first",
            Instruction::BringBack
        ));
        assert!(!says_to_use(
            "first should come back",
            "first",
            Instruction::BringBack
        ));
    }
}
