//! An approved text cut into words, with the places where a quote of it may begin and end. A piece of a sentence can say the
//! opposite of the sentence, so a quote covers whole sentences or whole entries of a list. Where it is not plain that a
//! sentence ends, none ends: a longer quote is asked for, and nothing is lost by it.

use std::ops::Range;

/// The text with every run of white space as one space.
pub fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether these words are one or more whole sentences of a message. A piece can say the opposite of what the human said:
/// `by day, please` stands in `Never by day, please.`
pub fn says(message: &str, words: &str) -> bool {
    // The first line of an approved text is its title, and a message has none.
    let message = ["-", message].join("\n");
    let message = Sentences::of(&message);
    words.contains(char::is_alphanumeric) && message.find(words).iter().any(|r| message.is_whole(r))
}

/// The same for a line that somebody wrote anew, where a sentence may also end with a measure: `within 600 ms.` The units
/// of an approved text are numbered by [`Sentences::of`], so that rule must not change there: it would shift the numbers.
pub fn says_anew(line: &str, words: &str) -> bool {
    let line = ["-", line].join("\n");
    let line = Sentences::cut(&line, true);
    words.contains(char::is_alphanumeric) && line.find(words).iter().any(|r| line.is_whole(r))
}

/// Short measures that end a sentence when a number stands before them.
const MEASURES: &[&str] = &["ms", "min", "sec", "max", "s", "m", "h", "g"];

/// Words that end with a dot in the middle of a sentence. A single letter and a word with a dot inside count too.
const SHORT: &[&str] = &[
    "al", "approx", "art", "bzw", "ca", "cf", "co", "corp", "dr", "etc", "excl", "fig", "inc",
    "incl", "jr", "ltd", "max", "min", "mr", "mrs", "ms", "no", "nos", "nr", "para", "pp", "prof",
    "resp", "sec", "sr", "st", "vol", "vs",
];

#[derive(Clone, Copy)]
struct Word<'a> {
    word: &'a str,
    /// A quote may begin with this word.
    begins: bool,
    /// A sentence, an entry or a line ends before this word, so a quote may end there.
    breaks: bool,
    line: usize,
}

pub struct Sentences<'a> {
    words: Vec<Word<'a>>,
    lines: Vec<&'a str>,
}

impl<'a> Sentences<'a> {
    pub fn of(text: &'a str) -> Sentences<'a> {
        Sentences::cut(text, false)
    }

    /// `measures` says whether a measure behind a number may end a sentence.
    fn cut(text: &'a str, measures: bool) -> Sentences<'a> {
        let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let lines: Vec<&str> = lines.collect();
        let mut words: Vec<Word> = Vec::new();
        let mut before = "";
        for (n, line) in lines.iter().enumerate() {
            // The first line is the title. A line that only goes on with the sentence above begins nothing.
            let label = label_of(line);
            let new = n <= 1 || label > 0 || ends_sentence(before) || before.ends_with(':');
            let (mut last, mut number) = ("", false);
            for (i, word) in line.split_whitespace().enumerate() {
                let breaks = match i {
                    0 => new,
                    _ => {
                        let ends = ends_sentence(last) || (measures && number && is_measure(last));
                        i > label && ends && !goes_on(word)
                    }
                };
                words.push(Word {
                    word,
                    begins: breaks || (label > 0 && i <= label),
                    breaks,
                    line: n,
                });
                number = last.ends_with(|c: char| c.is_ascii_digit());
                last = word;
            }
            before = last;
        }
        Sentences { words, lines }
    }

    /// The text below its title, cut where a sentence, an entry or a line ends. A piece that holds nothing but marks and
    /// names, such as the name of a list, begins the piece after it. Every word is in one piece.
    pub fn pieces(&self) -> Vec<String> {
        let mut out: Vec<Vec<&str>> = Vec::new();
        let mut open = false;
        for w in self.words.iter().filter(|w| w.line > 0) {
            if (w.breaks && !open) || out.is_empty() {
                out.push(Vec::new());
                open = true;
            }
            open &= is_label(w.word);
            out.last_mut().expect("a piece").push(w.word);
        }
        out.into_iter().map(|words| words.join(" ")).collect()
    }

    /// Every place where these words stand in the text, one after the other and each as a whole.
    pub fn find(&self, words: &str) -> Vec<Range<usize>> {
        let quote: Vec<&str> = words.split_whitespace().collect();
        if quote.is_empty() {
            return Vec::new();
        }
        let windows = self.words.windows(quote.len()).enumerate();
        windows
            .filter(|(_, w)| w.iter().map(|x| x.word).eq(quote.iter().copied()))
            .map(|(at, _)| at..at + quote.len())
            .collect()
    }

    /// Whether this place begins and ends where a sentence, an entry or a line does, and takes no line away from the
    /// lines that it leads in: `It must never:` without its list would turn the list around.
    pub fn is_whole(&self, at: &Range<usize>) -> bool {
        let begins = self.words.get(at.start).is_some_and(|w| w.begins);
        begins && self.words.get(at.end).is_none_or(|w| w.breaks) && !self.leaves_led_lines(at)
    }

    fn leaves_led_lines(&self, at: &Range<usize>) -> bool {
        let next = self.words.get(at.end).map_or(self.lines.len(), |w| w.line);
        let quoted = at.clone().filter(|i| {
            let w = &self.words[*i];
            // The title, the name of a field at the start of its line, or a line that ends with a colon.
            let first = *i == 0 || self.words[i - 1].line != w.line;
            let last = self.words.get(i + 1).is_none_or(|x| x.line != w.line);
            w.line == 0 || (first && is_name(w.word)) || (last && w.word.ends_with(':'))
        });
        let mut led = quoted.map(|i| self.led_by(self.words[i].line));
        // The last quoted line may go on behind the quote.
        let cut = |end: usize| next < end;
        led.any(cut)
    }

    /// The first line that is no longer led in by this one. The title leads in all of the text, the name of a field its field
    /// with the fields inside it (`parent.child:`), and an entry of a list its own lines.
    fn led_by(&self, line: usize) -> usize {
        let end = self.lines.len();
        if line == 0 {
            return end;
        }
        let own = name_of(self.lines[line]);
        let inside = |l: &str| {
            let child = own.strip_suffix(':').and_then(|own| l.strip_prefix(own));
            is_name(own) && child.is_some_and(|rest| rest.starts_with('.'))
        };
        let next = self.lines.get(line + 1).copied().unwrap_or("");
        if own == self.lines[line] && is_name(own) && starts_field(next) && !inside(next) {
            // A name alone above another name: nothing says whether the second one belongs to the first.
            return end;
        }
        let number = number_of(self.lines[line]);
        let ends = |l: &str| {
            (starts_field(l) && !inside(l))
                || (number.is_some() && number_of(l) == number.map(|n| n + 1))
        };
        let below = self.lines.iter().enumerate().skip(line + 1);
        below
            .map(|(n, l)| (n, *l))
            .find(|(_, l)| ends(l))
            .map_or(end, |(n, _)| n)
    }

    /// The quoted place as it stands in the text: the name of its field and the line that leads in to it, when they are not
    /// quoted, and then the whole lines it stands on. Nothing when that says no more than the quote.
    pub fn around(&self, at: &Range<usize>) -> Option<String> {
        let first = self.words.get(at.start)?.line;
        let last = self.words.get(at.end.checked_sub(1)?)?.line;
        let mut above: Vec<&str> = Vec::new();
        if !starts_field(self.lines[first]) {
            let mut lines = self.lines[1.min(first)..first].iter().rev();
            // The nearest line that leads in, and the field that both stand in.
            if let Some(lead) = lines.find(|l| l.ends_with(':') || starts_field(l)) {
                above.push(match lead.ends_with(':') {
                    true => lead,
                    false => name_of(lead),
                });
                if !starts_field(lead) {
                    let field = lines.find(|l| starts_field(l));
                    above.extend(field.map(|l| name_of(l)));
                }
            }
        }
        above.reverse();
        above.extend(&self.lines[first..=last]);
        let whole = collapsed(&above.join(" "));
        let words = self.words[at.clone()].iter().map(|w| w.word);
        (whole != words.collect::<Vec<_>>().join(" ")).then_some(whole)
    }

    /// The places of the words that hold more than a mark, without those of the title.
    pub fn below_the_title(&self) -> impl Iterator<Item = usize> + '_ {
        let words = self.words.iter().enumerate();
        words
            .filter(|(_, w)| w.line > 0 && !is_label(w.word))
            .map(|(i, _)| i)
    }
}

/// Whether a line begins with the name of a field.
fn starts_field(line: &str) -> bool {
    line.split_whitespace().next().is_some_and(is_name)
}

fn name_of(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// The number of an entry of a numbered list.
fn number_of(line: &str) -> Option<u64> {
    let first = name_of(line);
    first.strip_suffix(['.', ')'])?.parse().ok()
}

/// How many words at the start of a line are its marks: `-`, `*`, `3.`, `3)` or the name of a field with its colon.
fn label_of(line: &str) -> usize {
    line.split_whitespace().take_while(|w| is_label(w)).count()
}

pub fn is_label(word: &str) -> bool {
    is_mark(word) || is_name(word)
}

/// The name of a field with its colon, as the engine writes it.
fn is_name(word: &str) -> bool {
    let name = word.strip_suffix(':').unwrap_or("");
    let of_name =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.');
    !name.is_empty() && name.chars().all(of_name)
}

fn is_mark(word: &str) -> bool {
    let number = word.strip_suffix(['.', ')']).unwrap_or("");
    let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    is_number || matches!(word, "-" | "*" | "+" | "•")
}

/// Whether a sentence ends with this word.
fn ends_sentence(word: &str) -> bool {
    let word = word.trim_end_matches(['"', '\'', ')', ']', '”', '’', '»']);
    if word.ends_with(['!', '?', '。', '！', '？']) {
        return true;
    }
    let Some(stem) = word.strip_suffix('.') else {
        return false;
    };
    let stem = stem.trim_start_matches(['"', '\'', '(', '[', '“', '‘', '«']);
    let short = SHORT.contains(&stem.to_lowercase().as_str());
    let letters = stem.chars().filter(|c| c.is_alphabetic()).count();
    // `e.g.` and `U.S.` hold a dot inside, `3.5` and `v1.2` do too but end a sentence as any word does.
    let initials = stem.contains('.')
        && stem
            .split('.')
            .all(|p| p.chars().count() == 1 && p.chars().all(char::is_alphabetic));
    let single = letters == 1 && stem.chars().count() == 1;
    !(short || initials || single || stem.is_empty() || stem.ends_with('.'))
}

fn is_measure(word: &str) -> bool {
    let word = word.trim_end_matches(['"', '\'', ')', ']', '”', '’', '»']);
    word.strip_suffix('.')
        .is_some_and(|stem| MEASURES.contains(&stem))
}

/// Whether a word after a dot looks as if the sentence goes on.
fn goes_on(word: &str) -> bool {
    let first = word.trim_start_matches(['"', '\'', '(', '[', '“', '‘', '«']);
    let first = first.chars().next();
    first.is_none_or(|c| c.is_lowercase() || !c.is_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_written_anew_may_end_a_sentence_with_a_measure_and_no_unit_shifts() {
        let line =
            "It answers within 600 ms. Then it stops. Ms. Lee is told after 5 min. Nobody else is.";
        for whole in [
            "It answers within 600 ms.",
            "Then it stops.",
            "Ms. Lee is told after 5 min.",
        ] {
            assert!(says_anew(line, whole), "{whole}");
        }
        for piece in ["Lee is told after 5 min.", "within 600 ms.", "Ms."] {
            assert!(!says_anew(line, piece), "{piece}");
        }
        assert!(!says_anew("It takes 5 min. at most.", "It takes 5 min."));
        // The units of approved texts are cut as they were.
        let text = ["Title", line].join("\n");
        assert_eq!(Sentences::of(&text).pieces().len(), 2);
        assert!(!says(line, "It answers within 600 ms."));
    }

    fn whole(text: &str, words: &str) -> bool {
        let text = Sentences::of(text);
        text.find(words).iter().any(|r| text.is_whole(r))
    }

    #[test]
    fn a_quote_covers_whole_sentences_and_no_piece_that_turns_one_around() {
        let text = "The title\nWe can't pay back. It takes 1.5 days. Only non-refundable rooms, e.g. The Blue one, are kept. Ask Dr. Smith. Never.";
        for good in [
            "We can't pay back.",
            "It takes 1.5 days. Only non-refundable rooms, e.g. The Blue one, are kept.",
            "Ask Dr. Smith.",
            "Never.",
        ] {
            assert!(whole(text, good), "{good}");
        }
        for bad in [
            "The title",
            "We can",
            "pay back.",
            "5 days.",
            "It takes 1.5 days",
            "refundable rooms",
            "The Blue one, are kept.",
            "Smith.",
            "title We can't pay back.",
        ] {
            assert!(!whole(text, bad), "{bad}");
        }
    }

    const LIST: &str = "T\ntext: One thing\nsize: empty\nacceptance:\n1. It is sent at 9\n2. It is never sent\nat night\n- a third\nnot_covered:\n1. Refunds by card\n2. It must never:\nring\nwrite\n3. Gifts\nlast: Two. Three.\nFour.";

    #[test]
    fn an_entry_of_a_list_and_the_text_of_a_field_can_be_quoted_with_and_without_its_mark() {
        for good in [
            "One thing",
            "text: One thing",
            "It is sent at 9",
            "1. It is sent at 9 2. It is never sent at night",
            "It is never sent at night",
            "a third",
            "2. It must never: ring write",
            "Two.",
            "Four.",
            "last: Two. Three. Four.",
        ] {
            assert!(whole(LIST, good), "{good}");
        }
        for bad in [
            "It is never sent",
            "at night",
            "sent at 9",
            "It is sent at 9 2.",
        ] {
            assert!(!whole(LIST, bad), "{bad}");
        }
    }

    #[test]
    fn a_name_or_a_lead_in_line_goes_only_with_all_that_it_leads_in() {
        for bad in [
            "not_covered:",
            "not_covered: 1. Refunds by card",
            "2. It must never:",
            "It must never: ring",
            "last: Two.",
            "last: Two. Three.",
        ] {
            assert!(!whole(LIST, bad), "{bad}");
        }
        assert!(!whole(
            "T\nIt must never:\nring\nwrite",
            "It must never: ring"
        ));
    }

    #[test]
    fn a_quote_is_shown_with_its_field_its_lead_in_line_and_its_whole_line() {
        let text = Sentences::of(LIST);
        let around = |words: &str| text.around(&text.find(words)[0]);
        assert_eq!(
            around("Refunds by card").unwrap(),
            "not_covered: 1. Refunds by card"
        );
        assert_eq!(
            around("ring").unwrap(),
            "not_covered: 2. It must never: ring"
        );
        assert_eq!(around("Two.").unwrap(), "last: Two. Three.");
        assert_eq!(around("Four.").unwrap(), "last: Four.");
        assert_eq!(around("size: empty"), None);
        assert_eq!(around("T"), None);
    }

    #[test]
    fn a_message_says_whole_sentences_and_no_piece_of_one() {
        let message = "Never by day, please. Keep the night.\nNo\nmail on Sunday";
        assert!(says(message, "Never by day, please.") && says(message, "Keep the night."));
        assert!(says("By day", "By day") && says(message, message));
        for piece in [
            "by day, please.",
            "Keep the night",
            "a",
            "mail on Sunday",
            "-",
            "",
        ] {
            assert!(!says(message, piece), "{piece}");
        }
    }

    #[test]
    fn places_that_overlap_are_each_found() {
        assert_eq!(Sentences::of("a b a b a").find("a b a").len(), 2);
        assert_eq!(Sentences::of("a b").find(" "), Vec::<Range<usize>>::new());
    }
}
