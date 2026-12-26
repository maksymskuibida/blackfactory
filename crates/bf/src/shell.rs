//! A small reader of shell command lines, for the guard: where would a shell really run `bf`?
//!
//! A word counts as a call of the engine only in command position: the first word of a simple command
//! (after `&&`, `||`, `;`, `|`, `&`, a newline, `(`, inside `$( )` or backticks, after leading
//! `VAR=value` assignments and the wrappers `env`, `command`, `exec`, `time`, `nohup`, `xargs`, `sudo`,
//! ...), and in the string argument of `sh -c`, `bash -c`, `zsh -c` and `eval`, read the same way. An
//! argument of another program (`-p bf`, `crates/bf`), text in quotes that is data for another program,
//! and the body of a heredoc that feeds a program that is not a shell are never a call. Where the reading
//! is unsure about a word that is not in command position, the word passes.

mod calls;
mod commands;
mod feeds;
mod find;
mod limits;
pub mod path_patterns;
pub(crate) mod patterns;
mod quotes;
mod scan;
mod texts;
pub(crate) mod words;
mod wrappers;

pub use calls::{
    checked_command, interpreter_arg_with_phrase, runtime_program_with_word, sets_run_time_name,
};
pub use find::{exec_commands, find_filters, find_starts, FindFilter};
pub(crate) use limits::{keep_readings, limit_substitutions, over_the_limit};
pub use texts::runs_a_text;
pub use words::program_index;
pub use wrappers::{cargo_alias_args, cargo_run_args};

use limits::kept;

/// A call of `bf` found in a command line.
#[derive(Debug, Clone)]
pub struct Call {
    /// The words of the call, `bf` first, quotes removed.
    pub words: Vec<String>,
    /// How it is reached when not directly: `eval`, `env`, `sh -c`, `$(`, a backtick ...
    pub via: Option<String>,
    /// The call holds an unquoted `(` after its first word (`x(N)`, `(check|zz)`) or a zsh number range
    /// (`x<->`): a pattern the shell may expand, drop or join, so its words cannot be read here.
    pub group: bool,
    /// The engine reached as `cargo run [...] -- <words>`: `words` are `bf` and what cargo hands on.
    pub cargo: bool,
}

/// One simple command, as the guard's path rules read it.
#[derive(Debug, Clone)]
pub struct Parsed {
    /// The words, quotes removed. Redirect operators and their targets are not among them.
    pub words: Vec<String>,
    /// The targets of the output redirects (`>`, `>>`, `>|`, `&>`).
    pub redirects: Vec<String>,
    /// The files the command reads through an input redirect (`<`), and the names that the guard finds in a text
    /// of the line. They are never written.
    pub reads: Vec<String>,
    /// The body of a heredoc fed to the command.
    pub heredoc: Option<String>,
    /// The text the command reads on standard input when the line says what it is: a heredoc, a here
    /// string, or what `echo` and `printf` pipe into it. `None` when the input is unknown.
    pub input: Option<String>,
    /// The shell the command runs in: 0 for the command line itself, a new number for each `sh -c`
    /// string and each script fed to a shell. A `cd` holds only inside its own shell.
    pub scope: usize,
    /// The shell that started this one (its working directory is the starting point).
    pub parent: usize,
    /// For the commands of a `sh -c` string: the words after the string (`$0`, `$1`, ...).
    pub bound: Option<Vec<String>>,
    /// The command reads a pipe (`a | this`), whether or not `input` knows its text.
    pub piped: bool,
    /// A shell, `source` or `.` that reads a script from a pipe or a process substitution whose text
    /// the parse cannot see (`... | rev | sh`, `sh <(curl ..)`).
    pub script_unknown: bool,
    /// The subshells of `scope` the command stands in, outermost first: one for each `( )` around it
    /// and each `$( )` or backticks it is part of. A `cd` holds only inside its own subshell.
    pub frame: Vec<usize>,
}

impl Parsed {
    /// Every word that may name a file the command reaches: its words, then the targets of its redirects.
    pub fn named(&self) -> impl Iterator<Item = &String> {
        let redirects = self.redirects.iter().chain(&self.reads);
        self.words.iter().chain(redirects)
    }
}

pub fn basename(w: &str) -> &str {
    w.rsplit('/').next().unwrap_or(w)
}

/// Does the program word name the engine? Case is ignored, since the default macOS volume opens
/// `/usr/local/bin/BF` as `bf`, and zsh's `=bf` (with `equals` set) is its path.
pub fn is_engine(w: &str) -> bool {
    basename(w.strip_prefix('=').unwrap_or(w)).eq_ignore_ascii_case("bf")
}

/// Whether a program is a shell, which runs the line it is given.
pub fn is_shell(program: &str) -> bool {
    SHELLS.contains(&basename(program))
}

const SHELLS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "csh", "tcsh", "fish", "mksh", "yash", "posh",
];

/// Every call of `bf` a shell would make when it runs `cmd`.
pub fn bf_calls(cmd: &str) -> Vec<Call> {
    engine_calls(cmd).into_iter().filter(|c| !c.cargo).collect()
}

/// Every call of `bf` a shell would make when it runs `cmd`, and every `cargo run` whose words are read
/// as the engine's (`cargo run -- unit unblock U-1` runs the engine built from this project).
pub fn engine_calls(cmd: &str) -> Vec<Call> {
    kept(|r| &mut r.calls, cmd, || calls::read_calls(cmd))
}

/// Every simple command a shell would run for `cmd`, in order, with the commands inside `$( )`,
/// backticks, `sh -c '...'`, `eval` and a script fed to a shell read the same way.
pub fn commands(cmd: &str) -> Vec<Parsed> {
    kept(|r| &mut r.commands, cmd, || commands::read_commands(cmd))
}
