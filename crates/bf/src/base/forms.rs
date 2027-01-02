//! The forms of the commands with the options that each takes. The command line refuses a word that is no command and an
//! option that the form does not take, so that nothing a caller wrote is dropped without a word. What else the
//! engine knows of a command is in `commands.rs`.

use super::args::Args;
use super::commands;

/// One form of a command.
#[derive(Clone, Copy)]
pub struct Form {
    /// Its words, such as `gate` and `open`.
    pub words: &'static [&'static str],
    /// Its options by name. One that takes a value ends with `=`, and one that may take a value ends with `?`.
    pub options: &'static [&'static str],
    /// Options that are no option of the form for a person: another part of the factory gives them, or the
    /// command says itself why it does not take them.
    pub unlisted: &'static [&'static str],
    /// No further word belongs to it.
    is_alone: bool,
}

const fn form(words: &'static [&'static str], options: &'static [&'static str]) -> Form {
    Form {
        words,
        options,
        unlisted: &[],
        is_alone: false,
    }
}

impl Form {
    /// Its words as they are typed behind `bf`.
    pub fn call(&self) -> String {
        self.words.join(" ")
    }
    const fn unlisted(self, unlisted: &'static [&'static str]) -> Form {
        Form { unlisted, ..self }
    }
    const fn alone(self) -> Form {
        Form {
            is_alone: true,
            ..self
        }
    }
}

/// What every command takes.
pub const EVERYWHERE: &[&str] = &["json", "space=", "intent=", "C=", "help"];

/// The options of the human's word. Each command that takes one reads them all, because the message is used up.
const WORD: &[&str] = &[
    "quote=",
    "gate=",
    "except=",
    "change=",
    "seen",
    "keep=",
    "redo=",
    "decline=",
    "absent",
    "back",
    "loosen-judge",
    "build-later",
    "build=",
];
const QUOTE: &[&str] = &["quote="];
const PANEL: &[&str] = &["panel"];

/// The first form whose words a call begins with is its form, so a longer one stands before a shorter one.
pub static FORMS: &[Form] = &[
    form(&[], &["version"]),
    form(&["help"], &[]),
    form(&["version"], &[]).alone(),
    form(&["init"], &["workspace", "name=", "new-key"]).alone(),
    form(&["doctor"], &["perf"]),
    form(&["status"], &[]).unlisted(PANEL).alone(),
    form(&["progress"], &[]).unlisted(PANEL).alone(),
    form(&["waiting"], &[]).unlisted(PANEL).alone(),
    form(&["next"], &[]).alone(),
    form(&["log"], &["tail=", "whole", "verify", "all", "bring-back"]),
    form(&["word"], WORD),
    form(&["judge", "mode"], WORD),
    form(&["verdict", "ask"], &["rule=", "proposal=", "quote="]),
    form(&["verdict", "give"], &["token=", "file="]),
    form(
        &["decision", "add"],
        &[
            "important",
            "note?",
            "what=",
            "why=",
            "undo=",
            "redo-cost=",
            "who=",
        ],
    ),
    form(&["decision", "list"], &[]),
    form(&["decision", "redone"], &[]),
    form(&["change", "file"], &["undo=", "redo-cost="]),
    form(
        &["rule", "propose"],
        &[
            "level=", "text=", "change=", "remove=", "new=", "why=", "file=",
        ],
    ),
    form(&["gate", "open"], &["kind=", "file=", "dir="]).unlisted(&["records="]),
    form(&["gate", "approve"], WORD),
    form(&["gate", "list"], &[]),
    form(&["gate", "show"], &[]),
    form(&["verify", "start"], &["dir="]),
    form(&["verify", "run"], &["token=", "repo="]).unlisted(&["dir="]),
    form(&["verify", "record"], &["token=", "file=", "dir="]),
    form(&["verify", "abandon"], &["why="]).unlisted(&["session="]),
    form(&["verify", "show"], &[]),
    form(
        &["hooks", "add"],
        &[
            "reminder=",
            "notice=",
            "engine=",
            "command=",
            "refuse=",
            "tool=",
            "match=",
            "path=",
            "scope=",
            "end=",
            "quote=",
        ],
    ),
    form(&["hooks", "remove"], &["why=", "quote="]),
    form(&["hooks", "setter", "add"], &["why="]),
    form(&["hooks", "setter", "drop"], &["why="]),
    form(&["hooks", "list"], &[]),
    form(
        &["duty", "add"],
        &["for=", "proof=", "why=", "firm", "check=", "quote="],
    )
    .unlisted(&["command="]),
    form(&["duty", "drop"], &["why=", "quote="]),
    form(&["duty", "run"], &["repo="]),
    form(&["duty", "prove"], &["file=", "job="]),
    form(&["duty", "list"], &[]),
    form(&["check", "add"], &["repo=", "why="]),
    form(&["check", "drop"], &["why="]),
    form(&["check", "ask"], &["repo=", "token=", "why="]),
    form(&["check", "decline"], &["why="]),
    form(
        &["check", "security", "clean"],
        &["saw=", "did=", "repo=", "dir="],
    ),
    form(
        &["check", "security", "open"],
        &["saw=", "did=", "repo=", "dir="],
    ),
    form(&["check", "security", "aside"], &["why=", "quote="]),
    form(&["check", "security", "fixed"], &["why="]).unlisted(QUOTE),
    form(&["check", "list"], &[]),
    form(&["job", "list"], &[]),
    form(&["job", "show"], &[]),
    form(&["job", "handback"], &["reason=", "state="]),
    form(
        &["watch"],
        &["wake=", "every=", "minutes=", "slow-after=", "remote"],
    ),
    form(&["pulse", "record"], &["minutes=", "repo="]),
    form(&["pulse"], &[]).alone(),
    form(&["cleanup", "add"], &["why=", "key=", "remote", "settle"]),
    form(&["cleanup", "done"], &["why="]),
    form(&["cleanup", "stays"], &["why="]),
    form(&["cleanup", "list"], &["no-size"]).unlisted(PANEL),
    form(&["cleanup"], &["no-size"]).unlisted(PANEL).alone(),
    form(&["ledger"], &[]).unlisted(PANEL).alone(),
    form(&["glossary"], &[]).alone(),
    form(&["repo", "add"], &["branch=", "public="]),
    form(&["repo", "list"], &[]),
    form(&["repo", "sync"], &["quote=", "for="]),
    form(&["policy"], &["all"]).alone(),
    form(&["intent", "new"], &["quote=", "do-not-make-current"]),
    form(&["intent", "list"], &["all", "all-spaces"]),
    form(&["intent", "use"], QUOTE),
    form(&["intent", "archive"], QUOTE),
    form(&["intent", "unarchive"], QUOTE),
    form(&["space", "new"], QUOTE),
    form(&["space", "list"], &["all"]),
    form(&["space", "show"], &["put-back="]).unlisted(&["token="]),
    form(&["space", "use"], QUOTE),
    form(&["space", "archive"], QUOTE),
    form(&["space", "unarchive"], QUOTE),
    form(&["space", "edit", "diff"], &[]).unlisted(&["token="]),
    form(&["space", "edit", "accept"], QUOTE).unlisted(&["token="]),
    form(&["space", "edit", "drop"], &[]).unlisted(&["token="]),
    form(&["space", "edit"], &[]).unlisted(&["token="]).alone(),
    form(&["head", "accept"], QUOTE),
    form(&["absent"], &[]),
    form(&["page", "set"], &["built=", "chat"]),
    form(&["page", "list"], &[]),
    form(&["audit"], &[]).alone(),
    form(&["harness", "check"], &["files"]),
    form(&["scan", "secrets"], &[]),
    form(&["scan", "licences"], &[]),
    form(
        &["sync"],
        &[
            "check?",
            "waiting",
            "solved=",
            "state-branch=",
            "on-remote=",
            "send=",
            "let-go=",
            "quote=",
        ],
    )
    .alone(),
    form(&["record", "list"], &[]),
    form(&["cloud", "setup"], &["from-source"]),
];

/// The hooks of the harness. They take whatever they are called with: the settings of a project may be of another
/// release than the engine, and a hook that says no stops every tool of the session.
const HOOKS: [&str; 3] = ["guard", "hook", "human-turn"];

/// What is wrong with a call before anything is read.
#[derive(Debug, PartialEq, Eq)]
pub enum Wrong {
    /// The words are no command. With them the one that looks most like them, and those that begin with the same word.
    Word {
        given: String,
        nearest: Option<String>,
        of_the_word: Vec<String>,
    },
    /// The form does not take the option, which is given as it was written. With them the options it takes.
    Option {
        call: String,
        given: String,
        takes: Vec<String>,
    },
}

/// Whether the words of a call begin with the words of a form.
fn fits(form: &Form, words: &[&str]) -> bool {
    match form.is_alone || form.words.is_empty() {
        true => words == form.words,
        false => words.starts_with(form.words),
    }
}

pub fn form_of(words: &[&str]) -> Option<&'static Form> {
    FORMS.iter().find(|f| fits(f, words))
}

/// The forms that begin with the word.
fn beginning_with(word: &str) -> impl Iterator<Item = &'static Form> + use<'_> {
    FORMS.iter().filter(move |f| f.words.first() == Some(&word))
}

/// The same as they are typed behind `bf`.
pub fn of_the_word(word: &str) -> Vec<String> {
    beginning_with(word).map(Form::call).collect()
}

/// How many letters have to be changed, put in, left out or swapped with the next to make one word of the other.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let swap = usize::from(a[i - 1] != b[j - 1]);
            let mut least = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + swap);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// The form that looks most like the words, or none when nothing is near. A word that is one is kept, so that only the
/// words behind it are compared.
fn nearest(words: &[&str]) -> Option<String> {
    let word = words.first().copied().unwrap_or("");
    let known: Vec<&Form> = beginning_with(word).collect();
    let all = match known.is_empty() {
        true => FORMS.iter().filter(|f| !f.words.is_empty()).collect(),
        false => known,
    };
    let far = |form: &Form| {
        let each = || form.words.iter().zip(words);
        let is_near = each().all(|(of, given)| {
            let longest = of.chars().count().max(given.chars().count());
            distance(of, given) * 2 <= longest
        });
        let sum: usize = each().map(|(of, given)| distance(of, given)).sum();
        // Of two that are as near, the one that leaves fewer words of the call out.
        is_near.then(|| (sum, words.len().saturating_sub(form.words.len())))
    };
    let near = all.into_iter().filter_map(|f| Some((far(f)?, f)));
    near.min_by_key(|(far, _)| *far).map(|(_, f)| f.call())
}

/// The option as a person types it.
fn shown(option: &str) -> String {
    let name = option.trim_end_matches(['=', '?']);
    let dashes = if name == "C" { "-" } else { "--" };
    [dashes, name].concat()
}

/// Whether the word is a single dash with a letter. The engine has no such option but `-C` with its folder and `-h`.
fn is_short(word: &str) -> bool {
    let mut letters = word.chars();
    letters.next() == Some('-') && letters.next().is_some_and(char::is_alphabetic)
}

/// The option of a call that its form does not take, as it was written.
fn unknown_option(args: &Args, form: &Form) -> Option<String> {
    let taken = || form.options.iter().chain(form.unlisted).chain(EVERYWHERE);
    let takes = |name: &str, ends: &[&str]| {
        taken().any(|o| o.strip_prefix(name).is_some_and(|end| ends.contains(&end)))
    };
    // One without its value is the command's to refuse.
    let bare = args.bools.iter().filter(|b| !takes(b, &["", "=", "?"]));
    let mut all: Vec<String> = bare.map(|b| ["--", b].concat()).collect();
    // A switch that is given a value would count as not given.
    let valued = args.flags.iter().filter(|(k, _)| !takes(k, &["=", "?"]));
    all.extend(valued.map(|(k, v)| match takes(k, &[""]) {
        true => ["--", k, "=", v].concat(),
        false => ["--", k].concat(),
    }));
    all.extend(args.pos.iter().filter(|w| is_short(w)).cloned());
    all.sort();
    all.into_iter().next()
}

/// What is wrong with the words and the options of a call, or none. A call that asks for help is not looked at, nor is a
/// word of the old flow, which has an answer of its own.
pub fn wrong(args: &Args) -> Option<Wrong> {
    let words: Vec<&str> = args.pos.iter().map(String::as_str).collect();
    let word = words.first().copied().unwrap_or("");
    let asks_for_help = args.has("help") || words.contains(&"-h") || word == "help";
    if asks_for_help || HOOKS.contains(&word) || commands::row_of(&words).is_gone {
        return None;
    }
    let plain: Vec<&str> = words.iter().copied().filter(|w| !is_short(w)).collect();
    let Some(form) = form_of(&plain) else {
        // A command says itself which word it lacks.
        if !plain.is_empty() && FORMS.iter().any(|f| f.words.starts_with(&plain)) {
            return None;
        }
        let n = words.len().min(3);
        return Some(Wrong::Word {
            given: words[..n].join(" "),
            nearest: nearest(&words),
            of_the_word: of_the_word(word),
        });
    };
    unknown_option(args, form).map(|given| Wrong::Option {
        call: form.call(),
        given,
        takes: form.options.iter().map(|o| shown(o)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong_of(line: &str) -> Option<Wrong> {
        let words: Vec<String> = line.split(' ').map(str::to_string).collect();
        wrong(&Args::parse(&words))
    }

    fn near(line: &str) -> Option<String> {
        match wrong_of(line) {
            Some(Wrong::Word { nearest, .. }) => nearest,
            other => panic!("{line}: {other:?}"),
        }
    }

    fn option(line: &str) -> String {
        match wrong_of(line) {
            Some(Wrong::Option { given, .. }) => given,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn a_word_that_is_no_command_names_the_nearest() {
        for (given, want) in [
            ("statsu", Some("status")),
            ("gate opne final", Some("gate open")),
            ("intent lst", Some("intent list")),
            ("itent list", Some("intent list")),
            ("check security claen", Some("check security clean")),
            ("doctr", Some("doctor")),
            ("ledgr", Some("ledger")),
            ("frobnicate", None),
            ("gate zzzzzz", None),
        ] {
            assert_eq!(near(given).as_deref(), want, "{given}");
        }
        assert_eq!(wrong_of("check security"), None);
        assert_eq!(wrong_of("gate open final"), None);
        assert_eq!(wrong_of("gate open final --kind final"), None);
    }

    #[test]
    fn an_option_that_the_form_does_not_take_is_found() {
        for (line, given) in [
            ("status --verbose", "--verbose"),
            ("intent list --kind design", "--kind"),
            ("log --tial 5", "--tial"),
            ("status --json=true", "--json=true"),
            ("status -v", "-v"),
            ("-V", "-V"),
            ("--verison", "--verison"),
            ("audit --quote x", "--quote"),
        ] {
            assert_eq!(option(line), given, "{line}");
        }
        for line in [
            "status --json --space a --intent b -C /tmp",
            "sync --check",
            "sync --check --json",
            "decision add --note --what a --why b",
            "log --whole 5",
            "verdict give --token t --file -",
            "status --panel --json",
            "--version --json",
            "status --verbose --help",
            "check add a --why b -- prog --verbose",
        ] {
            assert_eq!(wrong_of(line), None, "{line}");
        }
    }

    /// The settings of a project may be of another release, and a hook that is refused stops every tool.
    #[test]
    fn a_hook_is_never_refused_for_what_it_is_called_with() {
        for line in [
            "guard --root x --new y",
            "hook start --new",
            "hook nosuch",
            "human-turn --x",
        ] {
            assert_eq!(wrong_of(line), None, "{line}");
        }
    }

    #[test]
    fn every_form_is_reached_and_is_a_served_command() {
        for (i, form) in FORMS.iter().enumerate() {
            let found = form_of(form.words).unwrap();
            assert!(std::ptr::eq(found, &FORMS[i]), "{}", form.call());
            assert!(!commands::row_of(form.words).is_gone, "{}", form.call());
        }
        for row in commands::ROWS.iter().filter(|r| !r.is_gone) {
            let known = of_the_word(row.word);
            assert!(
                !known.is_empty() || row.word.is_empty() || HOOKS.contains(&row.word),
                "{}",
                row.word
            );
        }
    }
}
