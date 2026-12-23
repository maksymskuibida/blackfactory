//! Whether the text of a rule stands in the text of a rule file. White space does not count, so a rule that was
//! wrapped into other lines is still the same rule. A part of a longer sentence is not: "use tabs" does not stand in
//! "do not use tabs", and neither does an item below a line such as "Do not do these:" without that line. What a
//! comment holds is no rule.

use super::layer;
use super::quick::Quick;
use super::watch::{advice_path, stands_for_other};
use crate::store::Project;

/// The text with every run of white space as one space.
pub fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A piece of a rule file that has a meaning of its own: a heading, or a paragraph or list item with what belongs to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit {
    /// The headings it stands under, the highest first.
    pub under: Vec<String>,
    /// Its lines as they are. Blank ones are left out, but for those of a fence.
    pub text: String,
    pub heading: bool,
    /// Its first and its last line in the text, counted from nothing.
    pub lines: (usize, usize),
    /// The line of the engine under it that says for whom the rule was written in an earlier run. It is no part of the
    /// text, and it goes with the piece.
    pub layer_line: Option<usize>,
}

/// Where a rule stands in a text: the headings above it, the highest first. `None` when it does not stand there as a
/// whole. An empty rule stands nowhere.
pub fn find_in(rule: &str, text: &str) -> Option<Vec<String>> {
    let rule = collapsed(rule);
    if rule.is_empty() {
        return None;
    }
    // A rule that brings a comment of its own is held against the text as it stands.
    let text = match rule.contains("<!--") {
        true => text.to_string(),
        false => comments_apart(text, true).0,
    };
    let units = units(&text);
    let laid = LaidOut::of(&units);
    let mut places = laid.whole.match_indices(&rule);
    places.find_map(|(at, _)| {
        let unit = laid.first.iter().rposition(|first| *first <= at)?;
        let under = &units[unit].under;
        let stands = laid.begins(at) && laid.finishes(at + rule.len(), &rule);
        (stands && !under.iter().any(|name| leads(name))).then(|| under.clone())
    })
}

/// Whether a piece with just these words stands in the text under just these headings.
pub fn stands_under(under: &[String], words: &str, text: &str) -> bool {
    let words = super::rule::one_line(words);
    let same = |u: &Unit| u.under == under && super::rule::one_line(&u.text) == words;
    units(&comments_apart(text, true).0).iter().any(same)
}

/// Why a rule of a file cannot be changed or taken out by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuck {
    /// No piece of the text is this rule.
    NotThere,
    /// More than one piece is, or the change would give another meaning to what stands around it.
    NotAlone,
}

/// The words of a piece, without the mark of the list it stands in.
pub fn bare(text: &str) -> String {
    let line = collapsed(text);
    line[mark_of(&line)..].to_string()
}

/// The pieces of a text that say something, each with the headings above it and its bare words.
fn said(text: &str) -> Vec<(Vec<String>, String, bool)> {
    let all = units(&comments_apart(text, true).0).into_iter();
    all.map(|u| (u.under, bare(&u.text), u.heading)).collect()
}

/// Whether one piece of the text is this rule.
pub fn has_piece(text: &str, rule: &str) -> bool {
    let rule = bare(rule);
    let mut all = said(text).into_iter();
    all.any(|(_, words, heading)| !heading && words == rule)
}

/// Whether the text holds a rule. A comment is none, and neither is the heading that the engine puts above added rules. Any
/// other heading may be one.
pub fn has_a_rule(text: &str) -> bool {
    let own = crate::strings::t("rules.heading", &[]);
    let mut all = said(text).into_iter();
    all.any(|(_, words, heading)| !heading || words != own)
}

/// Whether every piece of the text stood in `before` too, so that rules only went.
pub fn only_less(text: &str, before: &str) -> bool {
    let before = said(before);
    said(text)
        .iter()
        .all(|(_, words, _)| before.iter().any(|(_, w, _)| w == words))
}

/// The headings above the first piece that is this rule.
pub fn above(text: &str, rule: &str) -> Vec<String> {
    let rule = bare(rule);
    let mut all = said(text).into_iter();
    let found = all.find(|(_, words, heading)| !heading && *words == rule);
    found.map(|(under, ..)| under).unwrap_or_default()
}

/// The text with the rule `old` in the words of `new`, or without it. A rule is a whole piece of the text, never a
/// heading. Every other piece has to say afterwards what it said before, under the same headings.
pub fn swapped(text: &str, old: &str, new: Option<&str>) -> Result<String, Stuck> {
    let (old, new) = (bare(old), new.map(collapsed));
    let mut wanted = said(text);
    let is_old = |(_, words, heading): &(Vec<String>, String, bool)| !heading && *words == old;
    let places: Vec<usize> = (0..wanted.len()).filter(|n| is_old(&wanted[*n])).collect();
    let all = units(text).into_iter();
    let raw: Vec<Unit> = all.filter(|u| !u.heading && bare(&u.text) == old).collect();
    let (at, unit) = match (&places[..], &raw[..]) {
        ([], _) => return Err(Stuck::NotThere),
        ([at], [unit]) => (*at, unit),
        _ => return Err(Stuck::NotAlone),
    };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let (first, last) = unit.lines;
    let mut out: String = lines[..first].concat();
    let mut rest = &lines[last + 1..];
    match &new {
        Some(new) => {
            let line = lines[first];
            let words = line.trim_start();
            let mark = line.len() - words.len() + mark_of(words);
            let end = &lines[last][lines[last].trim_end_matches(['\r', '\n']).len()..];
            out.push_str(&line[..mark]);
            out.push_str(new);
            // Other words change nothing of where the rule comes from.
            if let Some(at) = unit.layer_line {
                out.push('\n');
                out.push_str(lines[at].trim_end_matches(['\r', '\n']));
            }
            out.push_str(end);
            wanted[at].1.clone_from(new);
        }
        None => {
            // Of the blank lines on both sides one side is enough.
            let blank = |line: Option<&&str>| line.is_none_or(|l| l.trim().is_empty());
            if blank(lines[..first].last()) && blank(rest.first()) {
                rest = rest.get(1..).unwrap_or(rest);
            }
            wanted.remove(at);
        }
    }
    out.push_str(&rest.concat());
    match said(&out) == wanted {
        true => Ok(out),
        false => Err(Stuck::NotAlone),
    }
}

/// The pieces of a text on one line, and what may be the start and the end of a rule there.
#[derive(Default)]
struct LaidOut {
    whole: String,
    /// Where each piece starts.
    first: Vec<usize>,
    /// The places where a rule may start: before and after the mark of a piece, or of an item set in under one.
    starts: Vec<usize>,
    ends: Vec<usize>,
    /// From each of these places to the next piece, what stands there means nothing without the line before it.
    led: Vec<(usize, usize)>,
}

impl LaidOut {
    fn of(units: &[Unit]) -> LaidOut {
        let mut out = LaidOut::default();
        for unit in units {
            if !out.whole.is_empty() {
                out.whole.push(' ');
            }
            out.first.push(out.whole.len());
            let mut led = None;
            for (n, line) in unit.text.lines().enumerate() {
                let words = collapsed(line);
                if words.is_empty() {
                    continue;
                }
                let mark = mark_of(&words);
                if n > 0 {
                    if mark > 0 {
                        out.ends.push(out.whole.len());
                        // A list below a paragraph belongs to it, with a colon or without one.
                        let plain =
                            mark_of(&collapsed(unit.text.lines().next().unwrap_or(""))) == 0;
                        led = led.or(plain.then_some(out.whole.len()));
                    }
                    out.whole.push(' ');
                }
                if n == 0 || mark > 0 {
                    let at = out.whole.len();
                    out.starts.extend([at, at + mark]);
                }
                out.whole.push_str(&words);
                if led.is_none() && leads(&words) {
                    led = Some(out.whole.len());
                }
            }
            out.ends.push(out.whole.len());
            out.led.extend(led.map(|from| (from, out.whole.len())));
        }
        out
    }

    fn begins(&self, at: usize) -> bool {
        if self.led.iter().any(|(from, to)| (*from..*to).contains(&at)) {
            return false;
        }
        let before = self.whole[..at].trim_end();
        self.starts.contains(&at) || before.ends_with(['.', '!', '?']) || ends_with_an_id(before)
    }

    fn finishes(&self, at: usize, rule: &str) -> bool {
        let rest = &self.whole[at..];
        let closed = rule.ends_with(['.', '!', '?']);
        self.ends.contains(&at) || (closed && rest.starts_with(' ')) || ends_a_sentence(rest)
    }
}

/// Whether the line leads in what comes after it.
fn leads(words: &str) -> bool {
    words.trim_end_matches(['*', '_']).ends_with(':')
}

/// Whether the text ends with an id and a colon, as `P-1:` before a rule. Any other word there, such as `Never:`, may
/// turn the rule around.
fn ends_with_an_id(text: &str) -> bool {
    let word = text.rsplit(' ').next().unwrap_or("");
    word.ends_with(':') && word.chars().any(|c| c.is_ascii_digit())
}

/// Whether the text goes on with the sign that ends a sentence, and not with a name such as `.env`.
fn ends_a_sentence(rest: &str) -> bool {
    let mut signs = rest.chars();
    matches!(signs.next(), Some('.' | '!' | '?')) && signs.next().is_none_or(char::is_whitespace)
}

/// The length of the mark of a list item, a heading or a quote at the start of a line, with the space after it.
pub fn mark_of(line: &str) -> usize {
    let Some((mark, _)) = line.split_once(' ') else {
        return 0;
    };
    let number = mark.strip_suffix(['.', ')']);
    let is_mark = matches!(mark, "-" | "*" | "+" | ">")
        || mark.chars().all(|c| c == '#')
        || number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if is_mark {
        mark.len() + 1
    } else {
        0
    }
}

fn is_fence(words: &str) -> bool {
    words.starts_with("```") || words.starts_with("~~~")
}

/// The level and the words of a heading. A paragraph that is one bold line stands for one of the lowest level.
fn heading_of(words: &str, alone: bool) -> Option<(usize, String)> {
    if words.starts_with('#') && mark_of(words) > 0 {
        let level = mark_of(words) - 1;
        let name = words[level..].trim().trim_end_matches('#').trim_end();
        return Some((level, name.to_string()));
    }
    let bold = words.strip_prefix("**").and_then(|w| w.strip_suffix("**"));
    let bold = bold.filter(|w| alone && !w.is_empty() && !w.contains("**"));
    bold.map(|name| (7, name.to_string()))
}

/// The pieces of a text, in their order. A line that ends with a colon keeps what comes after it, because that means
/// nothing, or the opposite, without the line. So does a line that a list follows at once and that ends no sentence.
pub fn units(text: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut chain: Vec<(usize, String)> = Vec::new();
    // The state of the piece that is being read. `open`: no blank line since. `led`: a list that a line led in goes on.
    let (mut open, mut led, mut fenced) = (false, false, false);
    // The line before was plain words that end no sentence. The words before end with a colon.
    let (mut unfinished, mut after_colon) = (false, false);
    let mut lines = text.lines().enumerate().peekable();
    while let Some((at, line)) = lines.next() {
        let words = line.trim();
        if words.is_empty() && !fenced {
            (open, unfinished) = (false, false);
            continue;
        }
        let set_in = line.starts_with([' ', '\t']);
        if open && set_in && !fenced && layer::is_sentence(words) {
            let above = out
                .last_mut()
                .filter(|u| !u.heading && u.layer_line.is_none());
            if let Some(unit) = above {
                (unit.lines.1, unit.layer_line) = (at, Some(at));
                continue;
            }
        }
        let next = lines.peek().map_or("", |(_, l)| l.trim());
        let alone = !open && (next.is_empty() || mark_of(next) > 0);
        if let Some((level, name)) = heading_of(words, alone).filter(|_| !fenced) {
            chain.retain(|(l, _)| *l < level);
            out.push(Unit {
                under: chain.iter().map(|(_, name)| name.clone()).collect(),
                text: line.to_string(),
                heading: true,
                lines: (at, at),
                layer_line: None,
            });
            chain.push((level, name));
            (open, led, unfinished, after_colon) = (false, false, false, false);
            continue;
        }
        let item = mark_of(words) > 0;
        let brought = item && !set_in && (after_colon || unfinished);
        let goes_on =
            fenced || set_in || after_colon || brought || (open && !item) || (led && item);
        led = brought || (led && (item || set_in || open || fenced));
        match out.last_mut().filter(|u| goes_on && !u.heading) {
            Some(unit) => {
                unit.text.push('\n');
                unit.text.push_str(line);
                unit.lines.1 = at;
            }
            None => out.push(Unit {
                under: chain.iter().map(|(_, name)| name.clone()).collect(),
                text: line.to_string(),
                heading: false,
                lines: (at, at),
                layer_line: None,
            }),
        }
        let is_code = fenced || is_fence(words);
        after_colon = !is_code && leads(words);
        unfinished = !is_code && !item && !set_in && !words.ends_with(['.', '!', '?']);
        fenced ^= is_fence(words);
        open = true;
    }
    out
}

/// The text without its comments, and the words of each comment. One that has its line to itself parts what stands
/// around it. In code nothing is a comment. One that never ends hides the rest of a file from who reads it: with
/// `hide_open` that rest is left out, else it stays as the text that it is.
pub fn comments_apart(text: &str, hide_open: bool) -> (String, Vec<String>) {
    const OPEN: &str = "<!--";
    let mut out = String::new();
    let mut comments = Vec::new();
    let mut rest = text;
    // Whether the text that was read so far leaves a fence open, and how much of it was looked at.
    let (mut fenced, mut looked) = (false, 0);
    while let Some(at) = rest.find(OPEN) {
        out.push_str(&rest[..at]);
        let line = out.rfind('\n').map_or(0, |n| n + 1);
        if line > looked {
            let fences = out[looked..line].lines().filter(|l| is_fence(l.trim()));
            fenced ^= fences.count() % 2 == 1;
            looked = line;
        }
        let after = rest[at..].lines().next().unwrap_or("");
        let in_span = out[line..].matches('`').count() % 2 == 1 && after.contains('`');
        let end = rest[at..].find("-->");
        if fenced || in_span || (end.is_none() && !hide_open) {
            out.push_str(OPEN);
            rest = &rest[at + OPEN.len()..];
            continue;
        }
        let Some(end) = end else {
            return (out, comments);
        };
        let alone = out[line..].trim().is_empty();
        comments.push(
            rest[at..at + end]
                .get(OPEN.len()..)
                .unwrap_or("")
                .trim()
                .to_string(),
        );
        out.push_str(if alone { "\n\n" } else { " " });
        rest = &rest[at + end + 3..];
    }
    out.push_str(rest);
    (out, comments)
}

/// The texts in force, each with its path: the accepted text of every rule file, and for the advisor's text also the
/// section on the way of building, which holds as it stands. Before the first sight the files count as they are. Of the
/// rules of a space only those of `space` count, because the rules of another one say nothing of it.
pub fn in_force(p: &Project, q: &Quick, space: Option<&str>) -> Vec<(String, String)> {
    let advice = advice_path(&q.prefix);
    let mut texts: Vec<(String, String)> = match q.begun() {
        true => {
            let held = q.files.iter();
            held.filter_map(|(path, h)| Some((path.clone(), h.text.clone()?)))
                .collect()
        }
        false => super::turn::watch_of(p, q)
            .map(|w| super::propose::states(&w, q))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(path, text)| Some((path, text?)))
            .collect(),
    };
    let factory = format!("{}factory", q.prefix);
    let counts = |path: &str| {
        let of = crate::remote::own::space_of_rules(&factory, path);
        of.is_none() || of == space
    };
    texts.retain(|(path, text)| *path != advice && !stands_for_other(Some(text)) && counts(path));
    texts.extend(super::advice_text(p).map(|text| (advice, text)));
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stands_in(rule: &str, text: &str) -> bool {
        find_in(rule, text).is_some()
    }

    /// The engine's line on the layer of a carried rule is no part of the rule and goes with it. Anywhere else, and in any
    /// other words, a line is the text that it is.
    #[test]
    fn the_line_on_the_layer_is_passed_over_and_goes_with_its_rule() {
        let line = layer::sentence("build");
        let text = format!("# Rules\n\n- Use tabs\n  {line}\n- Be kind.\n");
        for rule in ["Use tabs", "Be kind."] {
            assert!(find_in(rule, &text).is_some(), "{rule}");
            assert!(has_piece(&text, rule), "{rule}");
        }
        assert_eq!(find_in(&line, &text), None);
        let changed = swapped(&text, "Use tabs", Some("Use blanks")).unwrap();
        assert_eq!(changed, text.replace("tabs", "blanks"));
        assert_eq!(
            swapped(&text, "Use tabs", None).unwrap(),
            "# Rules\n\n- Be kind.\n"
        );
        let last = format!("- Use tabs\n  {line}");
        let changed = swapped(&last, "Use tabs", Some("Use blanks")).unwrap();
        assert_eq!(changed, last.replace("tabs", "blanks"));
        for other in [
            format!("- Use tabs\n  {line} Never do it.\n"),
            format!("- Use tabs\n\n  {line}\n"),
            format!("- Use tabs\n{line}\n"),
            format!("- Use tabs\n  {line}\n  {line}\n"),
        ] {
            assert!(!has_piece(&other, "Use tabs"), "{other}");
        }
        // What a person writes below the line still belongs to the rule.
        let more = format!("- Use tabs\n  {line}\n  but not in tables.\n");
        assert!(!has_piece(&more, "Use tabs"));
        assert_eq!(find_in("Use tabs", &more), None);
    }

    #[test]
    fn a_rule_stands_in_a_text_whatever_its_white_space() {
        let rule = "Ask before a release.\nNever on a Friday.";
        for text in [
            "Ask before a release. Never on a Friday.",
            "# Rules\n\n- Ask  before a\n  release. Never on\n  a Friday.\n- Other.\n",
            "Be kind. Ask before a release.\tNever on a Friday. Be short.",
            "Be kind.\n<!-- a mark -->\nAsk before a release.\n\nNever on a Friday.\n<!-- end -->\nMore",
        ] {
            assert!(stands_in(rule, text), "{text}");
        }
        assert!(stands_in("Use tabs", "- Use tabs\n- Use words\n"));
        assert!(stands_in("Use tabs", "1. Use tabs.\n"));
        assert!(stands_in("Use tabs", "P-1: Use tabs"));
        assert!(stands_in("- One.\n- Two.", "# R\n- One.\n- Two.\n"));
        assert!(stands_in("Use tabs", "# Use tabs\nAlways.\n"));
    }

    #[test]
    fn a_part_of_a_longer_sentence_and_a_comment_are_not_the_rule() {
        for text in [
            "",
            "Do not Use tabs",
            "Do not\nUse tabs",
            "Never: Use tabs",
            "Use tabs never",
            "Use tabs; never in a makefile",
            "Use tabs\nonly in makefiles.",
            "Use tabs.env",
            "Use tabstops",
            "<!-- Use tabs -->",
            "<!-- Use tabs",
            "use tabs",
        ] {
            assert!(!stands_in("Use tabs", text), "{text}");
        }
        assert!(!stands_in(" \n", "Any text"));
    }

    #[test]
    fn an_item_below_a_line_that_leads_it_in_stands_only_with_that_line() {
        for text in [
            "Do not do these:\n- Deploy at night.\n- Skip a test.\n",
            "Do not do these:\n\n- Skip a test.\n- Deploy at night.\n",
            "**Do not do these:**\n\n1. Skip a test.\n2. Deploy at night.\n",
            "- Do not do these:\n  - Deploy at night.\n",
            "- Do not do these:\n- Deploy at night.\n",
            "Do not do these:\n\nDeploy at night.\n",
            "Do not do these:\n- Skip a test. Deploy at night.\n",
            "Do not do these\n- Deploy at night.\n",
            "## Do not do these:\n\n- Deploy at night.\n",
        ] {
            assert!(!stands_in("Deploy at night.", text), "{text}");
        }
        let list = "Do not do these:\n\n- Deploy at night.\n- Skip a test.\n\nBe kind.\n";
        assert!(stands_in("Do not do these: - Deploy at night.", list));
        assert!(stands_in("Be kind.", list));
        // The list of an item ends with it.
        assert!(stands_in("Be kind.", "- Never:\n  - Push.\n- Be kind.\n"));
        assert!(stands_in(
            "Be kind.",
            "Always:\n\n```\nmake:\n```\n\nBe kind.\n"
        ));
    }

    #[test]
    fn the_headings_above_a_rule_are_named() {
        let text = "# Rules\n\n## No longer in force\n\n- Use tabs.\n\n## Now\n\nBe kind.\n\n**Old**\n\nBe loud.\n";
        let of = |rule: &str| find_in(rule, text).map(|under| under.join(" > "));
        assert_eq!(
            of("Use tabs.").as_deref(),
            Some("Rules > No longer in force")
        );
        assert_eq!(of("Be kind.").as_deref(), Some("Rules > Now"));
        assert_eq!(of("Be loud.").as_deref(), Some("Rules > Now > Old"));
        let under = ["Rules".to_string(), "Now".to_string()];
        assert!(stands_under(&under, "- Be  kind.", text));
        assert!(!stands_under(&under, "Use tabs.", text));
    }

    #[test]
    fn one_rule_is_changed_or_taken_out_and_every_other_one_stays() {
        let text = "# Rules\n\n- Use tabs in\n  each file.\n- Be kind.\n\nAsk first. Then act.\n\n1. Be short.\n";
        let out = |old: &str, new: Option<&str>| swapped(text, old, new).unwrap();
        assert_eq!(
            out("- Use tabs in each file.", Some("Use spaces.")),
            text.replace("Use tabs in\n  each file.", "Use spaces.")
        );
        assert_eq!(out("Be kind.", None), text.replace("- Be kind.\n", ""));
        assert_eq!(
            out("Ask first. Then act.", None),
            text.replace("Ask first. Then act.\n\n", "")
        );
        assert_eq!(
            out("Be short.", Some("Be brief.")),
            text.replace("Be short", "Be brief")
        );
        // A part of a piece, a heading and words that are not there are no rule of it.
        for none in ["Ask first.", "Rules", "# Rules", "Be loud.", ""] {
            assert_eq!(swapped(text, none, None), Err(Stuck::NotThere), "{none}");
        }
        let windows = "- One.\r\n- Two.\r\n";
        assert_eq!(
            swapped(windows, "One.", Some("Three.")).unwrap(),
            "- Three.\r\n- Two.\r\n"
        );
        assert_eq!(swapped("- One.", "One.", Some("Two.")).unwrap(), "- Two.");
        assert_eq!(swapped("- One.\n", "One.", None).unwrap(), "");
    }

    #[test]
    fn a_change_that_would_turn_another_rule_around_is_none() {
        // The same words twice, words of a comment, and what would join or lead the next piece.
        for (text, old, new, why) in [
            ("- One.\n\n## B\n\n- One.\n", "One.", None, Stuck::NotAlone),
            ("- Two.\n<!--\n- One.\n-->\n", "One.", None, Stuck::NotThere),
            ("- One.\n<!--\n- One.\n-->\n", "One.", None, Stuck::NotAlone),
            ("- One.\n- Two.\n", "One.", Some("Never:"), Stuck::NotAlone),
            (
                "- One.\n- Two.\n",
                "One.",
                Some("<!-- One."),
                Stuck::NotAlone,
            ),
            ("One.\n\nTwo.\n", "One.", Some("# Never"), Stuck::NotAlone),
            ("Never:\n\n- One.\n- Two.\n", "One.", None, Stuck::NotThere),
        ] {
            assert_eq!(swapped(text, old, new), Err(why), "{text}");
        }
        let led = "Never:\n\n- One.\n- Two.\n\nBe kind.\n";
        assert_eq!(
            swapped(led, "Never: - One. - Two.", None).unwrap(),
            "Be kind.\n"
        );
    }

    #[test]
    fn a_rule_with_a_comment_of_its_own_stands_as_it_is_written() {
        let rule = "Use tabs. <!-- todo --> Always.";
        assert!(stands_in(
            rule,
            "# R\n\n- Use tabs. <!-- todo --> Always.\n"
        ));
        assert!(!stands_in(rule, "- Use tabs. Always.\n"));
    }

    #[test]
    fn a_comment_is_none_in_code_or_without_an_end() {
        let of = |text: &str, hide: bool| comments_apart(text, hide);
        let span = "Write `<!--` first.\n";
        assert_eq!(of(span, true), (span.to_string(), Vec::new()));
        let fence = "```\n<!-- a -->\n```\n";
        assert_eq!(of(fence, false), (fence.to_string(), Vec::new()));
        let open = "One.\n<!-- Two.\n";
        assert_eq!(of(open, false).0, open);
        assert_eq!(of(open, true).0, "One.\n");
        let (text, found) = of("One <!-- a\nb --> two.\n<!-- c -->\nThree.\n", false);
        assert_eq!(found, ["a\nb", "c"]);
        assert_eq!(text, "One   two.\n\n\n\nThree.\n");
    }
}
