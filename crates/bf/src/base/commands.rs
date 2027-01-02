//! The one table of the engine's commands: for each form of a command, what the parts of the engine need to know
//! before it runs. The handlers are in `cli/table.rs`.
//!
//! A row says how its form differs from an ordinary command. An ordinary command takes the session it runs in, waits
//! on a state folder that is up to date, needs an intent, needs no seal and need not know its caller. Where more than
//! the first two words decide, the row says `Asks` and a small function below the table holds the rule.

use super::args::Args;

/// Where a command takes its session from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Session {
    /// From nothing.
    Nothing,
    /// From a payload, or from what is known; the session's id never blocks it.
    Payload,
    /// From the session it runs in, whose refusal stops it.
    Own,
    /// The same, but it runs with the id unknown when the refusal may be spared.
    Spared,
}

/// Whether something holds for a form of a command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Holds {
    No,
    Yes,
    /// More than the first two words decide.
    Asks,
}

/// Whether the command takes the whole check of the logs, whatever a cache holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WholeCheck {
    No,
    /// It is taken before the command runs.
    First,
    /// The command reads the log whole itself.
    Itself,
    /// The same, with `--verify`.
    ItselfToVerify,
    /// A flag decides whether it is taken before.
    Asks,
}

/// Whether the guard names the caller of a command to it, with a pass, and what the pass is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PassKind {
    /// It gets none.
    No,
    /// It needs to know its caller, and has to be the whole line.
    Needed,
    /// The same, but it gets its pass in a longer line too: the judge hands in its answer with a here-document, and an
    /// acceptance rests on the human's own words.
    NeededInALine,
    /// A command of the lead's tools, which counts without a pass too: the one that looks for the pass then says that
    /// the engine could not tell the caller.
    Tool,
    /// A command of the lead's tools that says no to somebody or keeps a proof. Its pass serves every round of its
    /// line, because a caller that the engine loses sight of in a loop would count as its session.
    ToolOfItsLine,
    /// It prints a list. What it prints counts as shown to the human only when the main session runs it, so its caller
    /// is named like that of the lead's tools.
    List,
}

/// One row: the word, the sub-words it holds (an empty list is every sub-word, `""` is no sub-word at all), and what
/// holds for them. The first row that fits is the one that counts, so a narrow row stands before its word's general
/// row.
#[derive(Clone, Copy)]
pub struct Row {
    pub word: &'static str,
    pub subs: &'static [&'static str],
    /// The word belongs to the old flow, which no longer runs.
    pub is_gone: bool,
    pub session: Session,
    /// The "no" of the command to a log is kept beside the messages of the human.
    is_heard: bool,
    /// The state folder is brought up to date before the command.
    readies_the_state: bool,
    /// The command waits on a state folder that can serve it.
    needs_the_state: bool,
    /// The messages in the spool are written to their logs before the command.
    empties_the_spool: bool,
    whole_check: WholeCheck,
    /// The act needs a seal, so a reader cannot run it.
    pub seal: Holds,
    /// It is work on the intent, which an archived one takes no more.
    work: Holds,
    needs_an_intent: bool,
    /// It has an answer of its own for a session that works on no intent.
    answers_for_no_intent: bool,
    /// It consumes a token.
    takes_a_token: bool,
    /// It shows how a run stands, and says one sentence of a run of the old flow.
    shows_a_run: bool,
    /// It works on the workspace, so it goes on when the intent in hand holds a run of the old flow.
    goes_on_beside_an_old_run: bool,
    pub pass: PassKind,
    /// The caller's pass is for any call of the word, whatever its sub-word.
    pub pass_is_of_the_word: bool,
}

/// An ordinary command.
const fn row(word: &'static str, subs: &'static [&'static str]) -> Row {
    Row {
        word,
        subs,
        is_gone: false,
        session: Session::Own,
        is_heard: true,
        readies_the_state: true,
        needs_the_state: true,
        empties_the_spool: true,
        whole_check: WholeCheck::No,
        seal: Holds::No,
        work: Holds::No,
        needs_an_intent: true,
        answers_for_no_intent: false,
        takes_a_token: false,
        shows_a_run: false,
        goes_on_beside_an_old_run: false,
        pass: PassKind::No,
        pass_is_of_the_word: subs.is_empty(),
    }
}

/// A word of the old flow.
const fn gone(word: &'static str) -> Row {
    gone_subs(word, &[])
}

/// Sub-words of the old flow, of a word that the engine still serves.
const fn gone_subs(word: &'static str, subs: &'static [&'static str]) -> Row {
    Row {
        is_gone: true,
        ..row(word, subs)
    }
}

/// A command that touches no log and no state folder: the help and the version, the hooks and the guard, which have a
/// limit of time, and the check of a cloud machine.
const fn apart(word: &'static str, session: Session) -> Row {
    Row {
        session,
        is_heard: false,
        readies_the_state: false,
        needs_the_state: false,
        empties_the_spool: false,
        ..row(word, &[])
    }
}

impl Row {
    const fn gone(self) -> Row {
        Row {
            is_gone: true,
            ..self
        }
    }
    const fn session(self, session: Session) -> Row {
        Row { session, ..self }
    }
    const fn sealed(self) -> Row {
        Row {
            seal: Holds::Yes,
            ..self
        }
    }
    const fn work(self) -> Row {
        Row {
            work: Holds::Yes,
            ..self
        }
    }
    const fn takes_a_token(self) -> Row {
        Row {
            takes_a_token: true,
            ..self
        }
    }
    const fn shows_a_run(self) -> Row {
        Row {
            shows_a_run: true,
            ..self
        }
    }
    const fn goes_on_beside_an_old_run(self) -> Row {
        Row {
            goes_on_beside_an_old_run: true,
            ..self
        }
    }
    const fn needs_no_intent(self) -> Row {
        Row {
            needs_an_intent: false,
            ..self
        }
    }
    /// It needs no intent, and says what is open in a session that works on none.
    const fn answers_for_no_intent(self) -> Row {
        Row {
            needs_an_intent: false,
            answers_for_no_intent: true,
            ..self
        }
    }
    const fn whole_check(self, whole_check: WholeCheck) -> Row {
        Row {
            whole_check,
            ..self
        }
    }
    const fn pass(self, pass: PassKind) -> Row {
        Row { pass, ..self }
    }
    const fn pass_is_of_the_word(self) -> Row {
        Row {
            pass_is_of_the_word: true,
            ..self
        }
    }
}

/// What holds for a word that no row names.
static ORDINARY: Row = row("", &[]);

pub static ROWS: &[Row] = &[
    apart("", Session::Nothing),
    apart("help", Session::Nothing),
    apart("version", Session::Nothing),
    apart("guard", Session::Nothing),
    apart("human-turn", Session::Payload),
    apart("hook", Session::Payload),
    apart("cloud", Session::Own),
    // Comes before there is a log; it makes the state folder it needs.
    Row {
        is_heard: false,
        empties_the_spool: false,
        ..row("init", &[]).session(Session::Payload)
    },
    // It runs where the state folder is what is wrong.
    Row {
        needs_the_state: false,
        ..row("doctor", &[])
            .session(Session::Spared)
            .needs_no_intent()
            .whole_check(WholeCheck::First)
    },
    // The status line is read many times a minute.
    Row {
        is_heard: false,
        readies_the_state: false,
        ..row("progress", &[])
            .session(Session::Spared)
            .needs_no_intent()
            .shows_a_run()
    },
    row("status", &[])
        .session(Session::Spared)
        .answers_for_no_intent()
        .shows_a_run()
        .pass(PassKind::List),
    row("next", &[])
        .answers_for_no_intent()
        .shows_a_run()
        .work()
        .pass(PassKind::List),
    row("waiting", &[])
        .answers_for_no_intent()
        .shows_a_run()
        .pass(PassKind::List),
    row("log", &["rotate"])
        .needs_no_intent()
        .sealed()
        .whole_check(WholeCheck::Itself),
    row("log", &[])
        .needs_no_intent()
        .whole_check(WholeCheck::ItselfToVerify),
    // What the human says, and the judge.
    Row {
        whole_check: WholeCheck::Asks,
        ..row("word", &[]).work().sealed()
    },
    Row {
        seal: Holds::Asks,
        ..row("judge", &[]).whole_check(WholeCheck::Asks)
    },
    row("verdict", &["ask"])
        .work()
        .sealed()
        .pass(PassKind::NeededInALine),
    // Only the judge gets a pass for its answer.
    row("verdict", &["give"])
        .work()
        .sealed()
        .takes_a_token()
        .pass(PassKind::NeededInALine),
    row("verdict", &[]).work().sealed(),
    row("decision", &["redone"]).work().sealed(),
    row("decision", &["list"]).work().pass(PassKind::List),
    row("decision", &[]).work(),
    row("change", &[]).work().sealed(),
    // A rule of the intent is an item of its records. Any session may propose one, and only a lead sets one for its
    // intent with the same command.
    Row {
        work: Holds::Asks,
        ..row("rule", &["propose"]).pass(PassKind::ToolOfItsLine)
    },
    Row {
        work: Holds::Asks,
        ..row("rule", &[])
    },
    row("gate", &["approve"])
        .work()
        .sealed()
        .whole_check(WholeCheck::First),
    row("gate", &["open"]).work().sealed(),
    row("gate", &["list", "show"]).shows_a_run(),
    gone_subs("gate", &["status", "reject", "skip"]),
    row("verify", &["start"]).sealed().pass(PassKind::Needed),
    // The verifier of one verification runs its commands and records it, and does nothing else.
    row("verify", &["run"]).takes_a_token(),
    row("verify", &["record"])
        .sealed()
        .takes_a_token()
        .pass(PassKind::Needed),
    row("verify", &["abandon"]).sealed(),
    row("verify", &[]),
    // The lead's tools.
    row("hooks", &["add", "remove", "setter"])
        .sealed()
        .pass(PassKind::ToolOfItsLine),
    row("hooks", &["list"]).pass(PassKind::List),
    row("hooks", &[]),
    row("duty", &["add", "drop"])
        .sealed()
        .pass(PassKind::ToolOfItsLine),
    row("duty", &["run", "prove"]).pass(PassKind::ToolOfItsLine),
    row("duty", &[]),
    // The checks a verification may run. The main session alone registers one, and a verifier asks for one with its token.
    row("check", &["add", "drop", "decline"])
        .work()
        .sealed()
        .pass(PassKind::Tool),
    row("check", &["ask"])
        .work()
        .sealed()
        .takes_a_token()
        .pass(PassKind::Tool),
    // Anyone records a security pass, also without the key.
    row("check", &["security"]).work().pass(PassKind::Tool),
    row("check", &[]),
    row("job", &["handback"]).pass(PassKind::Tool),
    row("job", &[]).pass(PassKind::Tool),
    row("watch", &[]).pass(PassKind::Tool),
    row("pulse", &[""]).shows_a_run().pass(PassKind::Tool),
    row("pulse", &["record"])
        .sealed()
        .pass(PassKind::Tool)
        .pass_is_of_the_word(),
    row("pulse", &[]).pass(PassKind::Tool),
    // Whether an act on an entry needs a seal depends on the entry: the command says it itself.
    row("cleanup", &["add", "done", "stays"]).pass(PassKind::Tool),
    row("cleanup", &["list"])
        .shows_a_run()
        .pass(PassKind::List)
        .pass_is_of_the_word(),
    row("cleanup", &[]).pass(PassKind::List),
    row("ledger", &[""]).shows_a_run().pass(PassKind::List),
    gone_subs("ledger", &["check", "impact"]).pass(PassKind::List),
    row("glossary", &[]).shows_a_run(),
    // The workspace. `bf repo add` comes right after `bf init --workspace`, before any intent; `bf repo sync` is a
    // step of an intent's work and needs one.
    row("repo", &["add"])
        .sealed()
        .needs_no_intent()
        .goes_on_beside_an_old_run(),
    row("repo", &["list"])
        .needs_no_intent()
        .goes_on_beside_an_old_run(),
    row("repo", &["sync"]).sealed().goes_on_beside_an_old_run(),
    row("repo", &[]).goes_on_beside_an_old_run(),
    row("policy", &["accept"])
        .gone()
        .sealed()
        .needs_no_intent()
        .goes_on_beside_an_old_run(),
    gone_subs("policy", &["diff"]),
    row("policy", &[])
        .needs_no_intent()
        .goes_on_beside_an_old_run(),
    row("intent", &["", "list", "show"]),
    // Only the main session ties itself on words that do not name the intent. Any other caller names it.
    row("intent", &["use"]).sealed().pass(PassKind::Tool),
    row("intent", &[]).sealed(),
    row("space", &["", "list", "show"]),
    // Only `bf space edit accept` needs its caller.
    row("space", &["edit"])
        .sealed()
        .pass(PassKind::NeededInALine),
    row("space", &[]).sealed(),
    row("head", &["accept"]).sealed(),
    row("head", &[]),
    row("absent", &["on", "off"]).sealed(),
    row("absent", &["status"]).shows_a_run(),
    row("absent", &[]),
    row("page", &["set"]).sealed(),
    row("page", &["list"]).shows_a_run(),
    row("page", &[]),
    row("audit", &[]).shows_a_run(),
    row("harness", &[]),
    row("scan", &[]),
    row("sync", &[]),
    // The panel reads the list of records; the records of the one flow are text files, so it is empty.
    row("record", &["list"]),
    gone_subs("record", &["get", "put", "apply"]),
    // The rest of the old flow.
    gone("amend"),
    gone("answer"),
    gone("ask"),
    gone("brief"),
    gone("checkpoint"),
    gone("checks"),
    gone("clean"),
    gone("cost"),
    gone("evidence"),
    gone("hand-in"),
    gone("id"),
    gone("knowledge"),
    gone("legal"),
    gone("map"),
    gone("mockup"),
    // It moved runs of the old flow to new intents.
    gone("oldrun"),
    gone("plan"),
    gone("preset"),
    gone("questions"),
    gone("render").shows_a_run(),
    gone("repair"),
    gone("report"),
    gone("review"),
    gone("roles"),
    gone("rules"),
    gone("run"),
    gone("stuck"),
    gone("test-mode"),
    gone("uiux"),
    gone("unit"),
    gone("view").shows_a_run(),
];

/// The first of the rows given that fits the words, by its word and its sub-words.
pub fn first_fit<'a, T>(
    rows: &'a [T],
    of: impl Fn(&T) -> (&'static str, &'static [&'static str]),
    words: &[&str],
) -> Option<&'a T> {
    let at = |i: usize| words.get(i).copied().unwrap_or("");
    rows.iter().find(|r| {
        let (word, subs) = of(r);
        word == at(0) && (subs.is_empty() || subs.contains(&at(1)))
    })
}

/// The row of a command by its words. A word that no row names is an ordinary command, which the command line then
/// says it does not know.
pub fn row_of(words: &[&str]) -> &'static Row {
    first_fit(ROWS, |r| (r.word, r.subs), words).unwrap_or(&ORDINARY)
}

pub fn row_for(args: &Args) -> &'static Row {
    row_of(&words(args))
}

pub fn words(args: &Args) -> Vec<&str> {
    args.pos.iter().map(|w| w.as_str()).collect()
}

/// Where the command takes its session from.
pub fn session_from(args: &Args) -> Session {
    match args.has("version") {
        true => Session::Nothing,
        false => row_for(args).session,
    }
}

/// Whether the "no" of the command to a log is kept beside the messages of the human.
pub fn is_heard(args: &Args) -> bool {
    row_for(args).is_heard
}

fn asks_only(args: &Args) -> bool {
    args.has("help") || args.has("version")
}

/// Whether the state folder is brought up to date before the command.
pub fn readies_the_state(args: &Args) -> bool {
    row_for(args).readies_the_state && !asks_only(args)
}

/// Whether the command waits on a state folder that can serve it.
pub fn needs_the_state(args: &Args) -> bool {
    row_for(args).needs_the_state && !asks_only(args)
}

/// Whether the messages in the spool are written to their logs before the command.
pub fn empties_the_spool(args: &Args) -> bool {
    row_for(args).empties_the_spool
}

/// Whether the whole check of the logs is taken before the command.
pub fn whole_check_first(args: &Args) -> bool {
    match row_for(args).whole_check {
        WholeCheck::First => true,
        // `bf word --gate` is `bf gate approve` in its long form.
        WholeCheck::Asks => args.flag("gate").is_some(),
        WholeCheck::No | WholeCheck::Itself | WholeCheck::ItselfToVerify => false,
    }
}

/// The steps that must take the whole check, whatever a cache holds, before they run or themselves.
pub fn whole_check_steps() -> Vec<String> {
    let step = |row: &Row, sub: &str| ["bf", row.word, sub].join(" ").trim_end().to_string();
    let steps = ROWS.iter().flat_map(|row| match row.whole_check {
        WholeCheck::No | WholeCheck::Asks => Vec::new(),
        WholeCheck::ItselfToVerify => vec![step(row, "--verify")],
        _ if row.subs.is_empty() => vec![step(row, "")],
        _ => row.subs.iter().map(|sub| step(row, sub)).collect(),
    });
    steps.collect()
}

/// Whether the words of a command (its positional words, with `--verify` for the log check) begin with the words of
/// one of `whole_check_steps`: a word the command ignores after them (`bf doctor x`) leaves it the step.
pub fn is_whole_check_step(words: &[&str]) -> bool {
    match row_of(words).whole_check {
        WholeCheck::First | WholeCheck::Itself => true,
        WholeCheck::ItselfToVerify => words.get(1) == Some(&"--verify"),
        WholeCheck::No | WholeCheck::Asks => false,
    }
}

/// Whether the command answers with no intent in hand: it reads, and names that no intent is chosen, or
/// it works on the workspace alone.
pub fn needs_no_intent(args: &Args) -> bool {
    !row_for(args).needs_an_intent
}

/// `bf log` of no intent is the workspace's log, and `--verify` checks that one there. One event in full is read from an
/// intent's own log, so that form needs one.
pub fn reads_an_intents_log(args: &Args) -> bool {
    row_for(args).word == "log" && args.has("whole")
}

/// Whether the command has an answer of its own for a session that works on no intent.
pub fn answers_for_no_intent(args: &Args) -> bool {
    row_for(args).answers_for_no_intent
}

/// Whether the command is one of the forms that consume a token.
pub fn takes_a_token(args: &Args) -> bool {
    row_for(args).takes_a_token
}

/// Whether the command is work on the intent, which an archived one takes no more.
pub fn is_work(args: &Args) -> bool {
    match row_for(args).work {
        Holds::Asks => args.flag("level").map(str::trim) == Some("intent"),
        holds => holds == Holds::Yes,
    }
}

/// Whether the command shows how a run stands. On a run of the old flow it answers with one sentence that names the
/// run, and reads none of its log.
pub fn shows_a_run(args: &Args) -> bool {
    row_for(args).shows_a_run
}

/// Whether the command goes on when the intent in hand holds a run of the old flow.
pub fn goes_on_beside_an_old_run(args: &Args) -> bool {
    row_for(args).goes_on_beside_an_old_run
}

/// Whether the act needs a seal.
pub fn is_sealed(words: &[&str]) -> bool {
    match row_of(words).seal {
        // `bf judge mode` reads, and `bf judge mode strict` sets.
        Holds::Asks => words.len() > 2,
        holds => holds == Holds::Yes,
    }
}
