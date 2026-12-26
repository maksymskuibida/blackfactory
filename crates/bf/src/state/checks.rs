//! The checks of an intent as data: what the main session registered under a name, what it took off, and what a verifier
//! asked for. All of it comes from the lines of the log. Whether the engine runs a check, and whether a receipt of one
//! counts, is asked here, so that every command gives one answer.

use super::flow::{put_before, strings_of};
use super::receipts::Receipt;
use crate::flow::decide::in_ranges;
use crate::log::kinds::lead::FIRST_SEAL;
use crate::log::kinds::{Checks, Duties, Name};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The field of a receipt that names the line of its check, by the seal the line had first.
pub const CHECK_LINE: &str = "check_line";
/// The field of a receipt that keeps its command word by word.
pub const ARGV: &str = "argv";

/// One line that registers a check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub repo: String,
    pub argv: Vec<String>,
    pub why: String,
    pub by: String,
    pub at: String,
    /// The seal its line had first, which a sync does not change.
    pub seal: String,
    /// The number of its line now.
    pub seq: u64,
    /// The hash of each file of the repository that a word of the command names, as it was then.
    pub files: BTreeMap<String, String>,
}

impl Check {
    /// The command as one line that a shell would read in the same way.
    pub fn command(&self) -> String {
        shown(&self.argv)
    }

    /// Whether two lines register the same thing.
    pub fn is_same(&self, other: &Check) -> bool {
        self.argv == other.argv && self.repo == other.repo
    }
}

/// A command as one line that a shell would read in the same way.
pub fn shown(argv: &[String]) -> String {
    let words: Vec<String> = argv.iter().map(|w| crate::util::shell_word(w)).collect();
    words.join(" ")
}

/// What took a check off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Off {
    pub why: String,
    pub by: String,
    pub at: String,
}

/// What became of a check that a verifier asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Nobody answered.
    Open,
    /// The main session registered a check of this name. `same`: with the command and the repository asked for.
    Registered { same: bool, command: String },
    /// `later`: the main session registered it after all.
    Declined { off: Off, later: bool },
}

/// A check that a verifier asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wish {
    /// The verification it was asked for.
    pub n: u64,
    pub check: Check,
    pub answer: Answer,
}

/// What stands under a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under<'a> {
    Nothing,
    One(&'a Check),
    /// Two machines registered different commands under it. Nothing runs or counts until one is taken off.
    Contested,
}

/// Why a receipt is not one of a check that stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    /// It names no line of a check: an older engine wrote it, or it is of another kind.
    NoCheck,
    /// Its check was taken off, or no line of this log registered it.
    Gone,
    Contested,
    /// Its name, its command or its repository is not that of the line it names.
    Other,
}

/// Everything the intent holds on checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    /// Every check that was ever registered, with what took it off.
    pub all: Vec<(Check, Option<Off>)>,
    pub wishes: Vec<Wish>,
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

fn check_of(ev: &Value) -> Check {
    let files = ev["files"].as_object().into_iter().flatten();
    Check {
        name: text(ev, "name"),
        repo: text(ev, "repo"),
        argv: strings_of(ev, "argv"),
        why: text(ev, "why"),
        by: text(ev, "by"),
        at: text(ev, "at"),
        seal: match text(ev, FIRST_SEAL) {
            first if first.is_empty() => text(ev, "h"),
            first => first,
        },
        seq: ev["seq"].as_u64().unwrap_or(0),
        files: files
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
    }
}

/// The checks that the lines of an intent's log hold. A line that takes checks off, or that answers wishes, is about every
/// one of its name before it, but for those that another machine wrote and that it did not know.
pub fn fold(log: &[Value]) -> Book {
    let mut out = Book::default();
    for ev in log {
        let Some(Name::Checks(kind)) = Name::of(ev["kind"].as_str().unwrap_or("")) else {
            continue;
        };
        let (name, hides) = (text(ev, "name"), put_before(ev));
        let is_meant = |c: &Check| c.name == name && !in_ranges(&hides, c.seq);
        let off = || Off {
            why: text(ev, "why"),
            by: text(ev, "by"),
            at: text(ev, "at"),
        };
        match kind {
            Checks::Added => {
                let check = check_of(ev);
                for w in out.wishes.iter_mut().filter(|w| w.check.name == name) {
                    let same = w.check.is_same(&check);
                    match &mut w.answer {
                        Answer::Open => {
                            let command = check.command();
                            w.answer = Answer::Registered { same, command };
                        }
                        Answer::Declined { later, .. } => *later |= same,
                        Answer::Registered { .. } => {}
                    }
                }
                out.all.push((check, None));
            }
            Checks::Dropped => {
                for (_, gone) in out.all.iter_mut().filter(|(c, _)| is_meant(c)) {
                    gone.get_or_insert_with(off);
                }
            }
            Checks::Asked => {
                let check = check_of(ev);
                // Another machine may have registered it before the wish came here.
                let answer = match out.lines_of(&name).any(|c| c.is_same(&check)) {
                    true => Answer::Registered {
                        same: true,
                        command: check.command(),
                    },
                    false => Answer::Open,
                };
                out.wishes.push(Wish {
                    n: ev["n"].as_u64().unwrap_or(0),
                    check,
                    answer,
                });
            }
            Checks::Declined => {
                let open = |w: &&mut Wish| w.answer == Answer::Open && is_meant(&w.check);
                for w in out.wishes.iter_mut().filter(open) {
                    let (off, later) = (off(), false);
                    w.answer = Answer::Declined { off, later };
                }
            }
        }
    }
    out
}

/// The checks, and the duties of an older engine with a command of their own, that must not go on when a log that does
/// not verify is sealed anew: a project that was cloned from elsewhere brings no command that runs. `held` has the
/// numbers of the lines that this machine's key had sealed. Gives each in words, and the lines that end them. An end goes
/// by name, so whatever else stands under the name ends too and is said.
pub(crate) fn unproven(
    events: &[Value],
    held: &[u64],
    why: &str,
) -> (Vec<String>, Vec<(String, Value)>) {
    let (mut said, mut lines) = (Vec::new(), Vec::new());
    let book = fold(events);
    let mut names: Vec<&str> = Vec::new();
    for c in book.standing().filter(|c| !held.contains(&c.seq)) {
        if names.contains(&c.name.as_str()) {
            continue;
        }
        names.push(&c.name);
        let under = book.lines_of(&c.name);
        said.extend(under.map(|c| format!("{}: `{}`", c.name, c.command())));
        let line = json!({"name": c.name, "why": why, "by": ""});
        lines.push((Name::Checks(Checks::Dropped).text().to_string(), line));
    }
    for d in super::duties::fold(events).duties {
        if d.command.is_empty() || held.contains(&d.set) {
            continue;
        }
        said.push(format!("{}: `{}`", d.name, d.command));
        let line =
            json!({"name": d.name, "why": why, "what": d.line["what"], "duty": d.line, "by": ""});
        lines.push((Name::Duties(Duties::Dropped).text().to_string(), line));
    }
    (said, lines)
}

impl Book {
    /// The checks that stand, in the order they were registered.
    pub fn standing(&self) -> impl Iterator<Item = &Check> {
        self.all
            .iter()
            .filter(|(_, off)| off.is_none())
            .map(|(c, _)| c)
    }

    /// The lines that stand under a name.
    pub fn lines_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Check> {
        self.standing().filter(move |c| c.name == name)
    }

    /// What stands under a name. Two lines with the same command in the same repository are one check.
    pub fn under<'a>(&'a self, name: &'a str) -> Under<'a> {
        let mut lines = self.lines_of(name);
        let Some(first) = lines.next() else {
            return Under::Nothing;
        };
        match lines.all(|c| c.is_same(first)) {
            true => Under::One(first),
            false => Under::Contested,
        }
    }

    /// The names under which two different commands stand.
    pub fn contested(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for c in self.standing() {
            if self.under(&c.name) == Under::Contested && !out.contains(&c.name.as_str()) {
                out.push(&c.name);
            }
        }
        out
    }

    /// The line that a receipt names, whether or not it stands.
    pub fn line(&self, seal: &str) -> Option<&(Check, Option<Off>)> {
        let found = |(c, _): &&(Check, Option<Off>)| !seal.is_empty() && c.seal == seal;
        self.all.iter().find(found)
    }

    /// The check that a receipt is of, or why it is of none that stands. Whether the seal of the receipt holds is for the
    /// caller to ask.
    pub fn of_receipt(&self, r: &Receipt) -> Result<&Check, Lack> {
        let said = |key: &str| r.v[key].as_str().unwrap_or("");
        if said(CHECK_LINE).is_empty() {
            return Err(Lack::NoCheck);
        }
        let Some((check, off)) = self.line(said(CHECK_LINE)) else {
            return Err(Lack::Gone);
        };
        if off.is_some() {
            return Err(Lack::Gone);
        }
        if self.under(&check.name) == Under::Contested {
            return Err(Lack::Contested);
        }
        let is_its = strings_of(&r.v, ARGV) == check.argv && said("repo") == check.repo;
        match is_its {
            true => Ok(check),
            false => Err(Lack::Other),
        }
    }

    /// The wishes that nobody answered.
    pub fn open_wishes(&self) -> impl Iterator<Item = &Wish> {
        self.wishes.iter().filter(|w| w.answer == Answer::Open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn added(name: &str, argv: &[&str], h: &str) -> Value {
        json!({"kind": "check.added", "name": name, "repo": "app", "argv": argv, "h": h})
    }

    fn receipt(line: &str, argv: &[&str], repo: &str) -> Receipt {
        Receipt {
            v: json!({"check_line": line, "argv": argv, "repo": repo}),
            seal_ok: true,
            stale: false,
        }
    }

    #[test]
    fn a_check_that_was_dropped_and_added_again_starts_from_nothing() {
        let r = receipt("one", &["true"], "app");
        let mut log = vec![added("t", &["true"], "one")];
        assert!(fold(&log).of_receipt(&r).is_ok());
        log.push(json!({"kind": "check.dropped", "name": "t"}));
        assert_eq!(fold(&log).of_receipt(&r), Err(Lack::Gone));
        log.push(added("t", &["true"], "two"));
        assert_eq!(fold(&log).of_receipt(&r), Err(Lack::Gone));
        let again = receipt("two", &["true"], "app");
        assert!(fold(&log).of_receipt(&again).is_ok());
    }

    #[test]
    fn two_lines_with_one_command_are_one_check_and_two_commands_are_none() {
        let mut log = vec![added("t", &["true"], "one"), added("t", &["true"], "two")];
        let book = fold(&log);
        for line in ["one", "two"] {
            assert!(book.of_receipt(&receipt(line, &["true"], "app")).is_ok());
        }
        log.push(added("t", &["false"], "three"));
        let book = fold(&log);
        assert_eq!(book.under("t"), Under::Contested);
        assert_eq!(book.contested(), ["t"]);
        let one = receipt("one", &["true"], "app");
        assert_eq!(book.of_receipt(&one), Err(Lack::Contested));
        // A drop takes off the lines it knew: the first came from another machine and was put before it.
        for (i, line) in log.iter_mut().enumerate() {
            line["seq"] = json!(i + 1);
        }
        log.push(json!({"kind": "check.dropped", "name": "t", "seq": 4, "put_before": [{"from": 1, "to": 2}]}));
        assert!(fold(&log).of_receipt(&one).is_ok());
        log.push(json!({"kind": "check.dropped", "name": "t", "seq": 5}));
        assert_eq!(fold(&log).under("t"), Under::Nothing);
    }

    #[test]
    fn commands_are_compared_word_by_word() {
        let book = fold(&[added("t", &["test", "a b"], "one")]);
        for argv in [&["test", "a", "b"][..], &["test a b"], &["test"], &[]] {
            assert_eq!(
                book.of_receipt(&receipt("one", argv, "app")),
                Err(Lack::Other)
            );
        }
        assert_eq!(
            book.of_receipt(&receipt("one", &["test", "a b"], "api")),
            Err(Lack::Other)
        );
        assert_eq!(
            book.of_receipt(&receipt("", &["test", "a b"], "app")),
            Err(Lack::NoCheck)
        );
    }

    #[test]
    fn a_wish_is_open_until_a_check_of_its_name_or_a_no_answers_it() {
        let asked = |name: &str| json!({"kind": "check.asked", "n": 1, "name": name, "repo": "app", "argv": ["true"]});
        let mut log = vec![
            added("a", &["false"], "0"),
            added("d", &["true"], "1"),
            asked("a"),
            asked("b"),
            asked("c"),
            asked("d"),
        ];
        assert_eq!(
            fold(&log).open_wishes().count(),
            3,
            "what stands already answers the wish for it"
        );
        log.push(added("a", &["true"], "2"));
        log.push(added("b", &["false"], "3"));
        log.push(json!({"kind": "check.declined", "name": "c", "why": "No."}));
        let answer = |log: &[Value], i: usize| fold(log).wishes[i].answer.clone();
        assert_eq!(fold(&log).open_wishes().count(), 0);
        assert!(matches!(
            answer(&log, 0),
            Answer::Registered { same: true, .. }
        ));
        assert!(matches!(
            answer(&log, 1),
            Answer::Registered { same: false, .. }
        ));
        assert!(
            matches!(answer(&log, 2), Answer::Declined { off, later: false } if off.why == "No.")
        );
        log.push(added("c", &["true"], "4"));
        assert!(matches!(
            answer(&log, 2),
            Answer::Declined { later: true, .. }
        ));
    }

    #[test]
    fn what_no_key_sealed_is_ended_when_the_log_is_taken() {
        let duty = |name: &str, command: &str| {
            json!({"kind": "duty.added", "name": name, "command": command,
            "scope": {"kind": "everyone"}, "proof": "check", "why": "x"})
        };
        let mut log = vec![
            added("good", &["true"], "good"),
            added("made", &["touch", "x"], "bad"),
            added("off", &["true"], "bad"),
            json!({"kind": "check.dropped", "name": "off"}),
            duty("old", "touch y"),
            duty("plain", ""),
        ];
        for (i, line) in log.iter_mut().enumerate() {
            line["seq"] = json!(i + 1);
        }
        let (said, lines) = unproven(&log, &[1], "why");
        assert_eq!(said, ["made: `touch x`", "old: `touch y`"]);
        for (i, (kind, line)) in lines.into_iter().enumerate() {
            let mut line = line;
            line["kind"] = json!(kind);
            line["seq"] = json!(log.len() + i + 1);
            log.push(line);
        }
        let standing: Vec<String> = fold(&log).standing().map(|c| c.name.clone()).collect();
        assert_eq!(standing, ["good"]);
        let duties: Vec<String> = super::super::duties::fold(&log)
            .duties
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(duties, ["plain"]);
    }
}
