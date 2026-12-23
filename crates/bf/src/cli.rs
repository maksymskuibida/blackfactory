//! Argument parsing, dispatch and output for every `bf` command.
//!
//! Each command lives in a module of its own under `cli/`; this file keeps the argument type, the entry
//! point, `dispatch` and the helpers several commands share.

/// `println!`, `print!`, `eprintln!` and `eprint!` for the commands. Those of the standard library stop the program
/// with a panic when the reader is gone (`bf log | head -1`). Here what the reader does not take is dropped, and the
/// command goes on to its own end and exit code.
macro_rules! println {
    ($($part:tt)*) => { $crate::cli::write_out(&mut ::std::io::stdout(), format_args!($($part)*), "\n") };
}
macro_rules! print {
    ($($part:tt)*) => { $crate::cli::write_out(&mut ::std::io::stdout(), format_args!($($part)*), "") };
}
macro_rules! eprintln {
    ($($part:tt)*) => { $crate::cli::write_out(&mut ::std::io::stderr(), format_args!($($part)*), "\n") };
}
macro_rules! eprint {
    ($($part:tt)*) => { $crate::cli::write_out(&mut ::std::io::stderr(), format_args!($($part)*), "") };
}

mod absent;
pub(crate) mod cleanup_cmd;
mod cloud;
mod doctor;
mod duty_cmd;
mod flow_cmd;

mod group;
mod guard;
mod handback_cmd;
pub(crate) mod harness_cmd;
mod head;
mod help;
pub(crate) mod hook;
mod hooks_cmd;
pub(crate) mod human_turn;
mod init;
mod job_cmd;
pub(crate) mod ledger_cmd;
mod log;
mod oldrun;
mod page;
mod pulse_cmd;
mod record;
mod repo;
mod rule_cmd;
mod status;
pub(crate) mod sync_cmd;
pub(crate) mod table;
mod verify;

mod audit;
mod intent;
mod space;
pub(crate) mod views_cmd;
mod watch_cmd;

use crate::events;
use crate::hook::MakeCx;
use crate::refusal::{Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::verify::tokens;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const VALUE_FLAGS: &[&str] = &[
    "file",
    "dir",
    "kind",
    "unit",
    "check",
    "note",
    "findings",
    "tail",
    "name",
    "branch",
    "public",
    "why",
    "key",
    "scope",
    "solved",
    "quote",
    "for",
    "token",
    "fix-quote",
    "root",
    "space",
    "intent",
    "C",
    "put-back",
    "repo",
    "to",
    "records",
    "part",
    "tool",
    "match",
    "reminder",
    "notice",
    "engine",
    "command",
    "end",
    "refuse",
    "path",
    "gate",
    "change",
    "keep",
    "redo",
    "except",
    "undo",
    "redo-cost",
    "what",
    "who",
    "rule",
    "proposal",
    "level",
    "remove",
    "text",
    "new",
    "from-run",
    "old-id",
    "minutes",
    "slow-after",
    "wake",
    "every",
    "job",
    "proof",
    "reason",
    "state",
];

#[derive(Clone, Debug)]
pub struct Args {
    pub pos: Vec<String>,
    pub flags: HashMap<String, String>,
    pub bools: HashSet<String>,
    /// Every value of each value flag, in order, for a flag that may be given more than once.
    pub multi: HashMap<String, Vec<String>>,
    pub rest: Vec<String>,
    /// The context of the command: the space and the intent it acts on, set once before it runs.
    pub ctx: Option<crate::session::Ctx>,
}

impl Args {
    pub fn parse(raw: &[String]) -> Args {
        let mut a = Args {
            pos: vec![],
            flags: HashMap::new(),
            bools: HashSet::new(),
            multi: HashMap::new(),
            rest: vec![],
            ctx: None,
        };
        let mut i = 0;
        while i < raw.len() {
            let x = &raw[i];
            if x == "--" {
                a.rest = raw[i + 1..].to_vec();
                break;
            }
            if let Some(f) = x.strip_prefix("--") {
                if let Some((k, v)) = f.split_once('=') {
                    a.flags.insert(k.to_string(), v.to_string());
                    a.multi
                        .entry(k.to_string())
                        .or_default()
                        .push(v.to_string());
                } else if VALUE_FLAGS.contains(&f)
                    && i + 1 < raw.len()
                    // `--judge` is a switch of the judge's findings turn when a flag follows it, `--note` one of
                    // `bf decision add` and `--check` one of `bf sync`.
                    && !(matches!(f, "judge" | "note" | "check") && raw[i + 1].starts_with("--"))
                {
                    a.flags.insert(f.to_string(), raw[i + 1].clone());
                    a.multi
                        .entry(f.to_string())
                        .or_default()
                        .push(raw[i + 1].clone());
                    i += 1;
                } else {
                    a.bools.insert(f.to_string());
                }
            } else if x == "-C" && i + 1 < raw.len() {
                a.flags.insert("C".into(), raw[i + 1].clone());
                i += 1;
            } else {
                a.pos.push(x.clone());
            }
            i += 1;
        }
        a
    }
    pub(crate) fn flag(&self, k: &str) -> Option<&str> {
        self.flags.get(k).map(|x| x.as_str())
    }
    /// The context of this command. `main_with` sets it before any command runs; an `Args` made
    /// by hand has the one the flags give, over no workspace.
    pub fn context(&self) -> R<crate::session::Ctx> {
        match &self.ctx {
            Some(c) => Ok(c.clone()),
            None => resolve_ctx(self),
        }
    }
    pub(crate) fn has(&self, k: &str) -> bool {
        self.bools.contains(k)
    }
    pub(crate) fn need(&self, k: &str, what: &str) -> R<&str> {
        self.flag(k).ok_or_else(|| {
            crate::refusal::from_key("cli.need_flag", &[("flag", k), ("what", what)])
        })
    }
    pub(crate) fn pos_at(&self, i: usize, what: &str) -> R<&str> {
        self.pos
            .get(i)
            .map(|x| x.as_str())
            .ok_or_else(|| crate::refusal::from_key("cli.need_arg", &[("what", what)]))
    }
}

/// What a missing flag or argument is, named by its key `cli.what.<name>`.
pub(crate) fn what(name: &str) -> String {
    crate::strings::t(&format!("cli.what.{name}"), &[])
}

pub(crate) fn read_stdin() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

/// Write a text to the reader of the command. A reader that is gone is no failure; any other error stops the program,
/// as the macros of the standard library do.
pub(crate) fn write_out(to: &mut dyn Write, text: std::fmt::Arguments, end: &str) {
    if let Err(e) = to.write_fmt(format_args!("{text}{end}")) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            panic!("{e}");
        }
    }
}

pub(crate) fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// Entry point used by the binary and by in-process tests. Returns the exit code.
pub fn main_with(raw: Vec<String>) -> i32 {
    let mut args = Args::parse(&raw);
    let json_mode = args.has("json");
    // A word of the old flow gets the one answer of the table before anything else is read or resolved.
    if let Some(sentence) = table::old_answer(&args).filter(|_| !help::asked_of_a_command(&args)) {
        if json_mode {
            println!("{}", pretty(&json!({"ok": false, "refused": sentence})));
        } else {
            eprintln!("{sentence}");
        }
        return 2;
    }
    // The harness ends a hook at its limit (5 s for the prompt hook): every lock the hook takes, from its
    // first step on, waits within one shared part of that limit.
    let cap = match args.pos.first().map(|x| x.as_str()) {
        Some("human-turn") => Some(crate::lock::HOOK_WAIT_MS),
        Some("hook") => crate::hooks::wait_ms(args.pos.get(1).map_or("", |x| x.as_str())),
        _ => None,
    };
    if cap.is_some() {
        crate::turn_spool::note_start();
    }
    let _cap = cap.map(crate::lock::cap_wait);
    // Every command asks the account database once, through the resolver, whatever its path (T-16).
    let _ = crate::session::home::account_home();
    // The ties of the sessions and the current intent, which say what the command acts on, may have to come first.
    state_ready(&args);
    let code = match resolve_ctx(&args) {
        Ok(c) => {
            args.ctx = Some(c);
            run_command(&args, json_mode)
        }
        Err(f) => {
            args.ctx = fallback_ctx(&args);
            fail_code(&args, json_mode, f)
        }
    };
    heard(&args, code);
    #[cfg(feature = "test_seam")]
    seam_stats();
    code
}

/// A test build writes the count of log loads and of real reads to the file `BF_TEST_LOAD_STATS` names.
/// It also writes the count of calls to the account database and the time of the call to the file
/// `BF_TEST_ACCOUNT_STATS` names, for the timing test of T-16.
#[cfg(feature = "test_seam")]
fn seam_stats() {
    use crate::session::home;
    if let Some(path) = std::env::var_os("BF_TEST_LOAD_STATS") {
        let (loads, reads) = crate::events::remembered::counts();
        let mut v = crate::loadstats::totals();
        v["loads"] = json!(loads);
        v["reads"] = json!(reads);
        let _ = fs::write(path, v.to_string());
    }
    let Some(path) = std::env::var_os("BF_TEST_ACCOUNT_STATS") else {
        return;
    };
    let home_given = home::account_home().map(|h| h.to_string_lossy().into_owned());
    let v = json!({
        "lookups": home::lookup_count(),
        "lookup_ns": home::lookup_nanos(),
        "home": home_given,
    });
    let _ = fs::write(path, v.to_string());
}

/// Note which messages of the human were there when a command said "no" to a log. The hooks say nothing of the kind.
fn heard(args: &Args, code: i32) {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if [
        "",
        "help",
        "version",
        "guard",
        "human-turn",
        "hook",
        "progress",
        "cloud",
        "init",
    ]
    .contains(&cmd)
    {
        return;
    }
    if let Ok(p) = project_unchecked(args) {
        events::told::after_a_command(&p, code != 0);
    }
}

/// Bring the state folder to what the log says before anything reads it: made again when it says nothing of the
/// project, and with the lines that came from elsewhere since the last command. Whatever goes wrong here is no
/// failure of the command: a machine whose rebuild failed answers as a reader and says why, and a log that does not
/// verify is refused by what rests on it.
fn state_ready(args: &Args) {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // The hooks have a limit of time, and only the start of a session makes the state folder again.
    let apart = [
        "",
        "help",
        "version",
        "guard",
        "human-turn",
        "hook",
        "progress",
        "cloud",
    ];
    if apart.contains(&cmd) || args.has("help") || args.has("version") {
        return;
    }
    let Some(p) = workspace_root(&start_dir(args))
        .and_then(|root| Project::discover_workspace(&root).ok())
        .filter(|p| !p.config.project_id.is_empty() && p.read_key().is_some())
    else {
        return;
    };
    match events::rebuild::run(&p) {
        Ok(Some(done)) if args.has("json") => eprintln!("{}", done.line()),
        Ok(Some(done)) => println!("{}", done.line()),
        Ok(None) => {
            let _ = events::takein::run(&p);
            // A sync carries what an older engine kept in the state folder alone.
            if cmd == "sync" && !args.has("check") {
                let _ = events::hooklog::settle(&p);
            }
        }
        Err(_) => {}
    }
}

/// The workspace folder above the start directory, found by the file that makes a workspace, with
/// no read of its records.
fn workspace_root(start: &Path) -> Option<PathBuf> {
    let start = fs::canonicalize(start).ok()?;
    crate::store::layout::project_root(&start)
}

/// The context of the command in the order of D-51: the working copy the process runs in names the
/// intent that owns it (D-54); else the flags `--space` and `--intent` name what the call acts on; with
/// none, the session's own file names it; and only a command with no session id falls to the
/// workspace's current intent. A session with an id and no file is tied to nothing. A worker's token
/// names its own intent when the project is opened (`project_unchecked`).
fn resolve_ctx(args: &Args) -> R<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // These take their session from a payload or from nothing, or must never be blocked by the
    // session's id: the hooks, the guard, help and the version.
    if args.has("version")
        || matches!(
            cmd,
            "" | "help" | "version" | "guard" | "human-turn" | "hook" | "init"
        )
    {
        let plain = args.has("version") || matches!(cmd, "" | "help" | "version" | "guard");
        return if plain {
            crate::session::Ctx::resolve_plain(
                root.as_deref(),
                args.flag("space"),
                args.flag("intent"),
            )
        } else {
            crate::session::Ctx::resolve(root.as_deref(), args.flag("space"), args.flag("intent"))
        };
    }
    let mut resolved = crate::session::current().clone();
    if let Some(r) = &resolved.refusal {
        // `bf doctor` and `bf status` run with the id unknown, whatever the refusal but that of the
        // name rule, and read no session's state (D-51, TH-5, TH-10).
        if matches!(cmd, "doctor" | "status" | "progress") && r.spared() {
            resolved.id = None;
            resolved.source = crate::session::SessionSource::None;
        } else {
            return Err(crate::session::refusal_for(r));
        }
    }
    crate::session::Ctx::resolve_for(
        root.as_deref(),
        args.flag("space"),
        args.flag("intent"),
        &resolved,
    )
}

/// What a refusal raised while the context resolves still names: the working copy's own intent, else
/// what the flags name, else the workspace's current intent (R-4).
fn fallback_ctx(args: &Args) -> Option<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    crate::session::Ctx::resolve_plain(root.as_deref(), args.flag("space"), args.flag("intent"))
        .ok()
}

/// A state folder that cannot serve the command is refused before the command reads or writes
/// anything (C-3, D-48): no state folder at all (only `bf doctor` is spared), and a key missing for a
/// project whose log or head exists (`bf doctor` and `bf status` are spared). The hooks and the
/// guard, help and the version never wait on it.
fn state_gate(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if args.has("version")
        || args.has("help")
        || matches!(
            cmd,
            "" | "help" | "version" | "guard" | "human-turn" | "hook" | "doctor" | "cloud"
        )
    {
        return Ok(());
    }
    if let Some(f) = crate::session::state::folder_none() {
        // Only a command that acts on a project or makes one needs the folder.
        if cmd == "init" || Project::discover(&start_dir(args)).is_ok() {
            return Err(f);
        }
        return Ok(());
    }
    reader_gate(args, cmd)
}

/// A machine without the key is a reader: what reads or writes its own file runs, with one line at the top
/// that says so, and what needs a seal gets one "no".
fn reader_gate(args: &Args, cmd: &str) -> R<()> {
    let Ok(p) = Project::discover_workspace(&start_dir(args)) else {
        return Ok(());
    };
    if !crate::reader::is_reader(&p) {
        return Ok(());
    }
    // `bf init` says it in its own words, and `bf doctor` in its own line.
    if cmd == "init" || matches!(table::class_of(args), table::Class::Old) {
        return Ok(());
    }
    let words: Vec<&str> = args.pos.iter().map(|w| w.as_str()).collect();
    let takes_the_logs = words.starts_with(&["head", "accept"]) && events::rebuild::may_be_taken();
    if let Some(act) = crate::reader::sealed_act(&words).filter(|_| !takes_the_logs) {
        return Err(crate::reader::sealed_no(&p, &act));
    }
    if args.has("json") {
        eprintln!("{}", crate::reader::banner(&p));
    } else if cmd != "progress" {
        // The status line is one line: it carries the words itself.
        println!("{}", crate::reader::banner(&p));
    }
    Ok(())
}

fn run_command(args: &Args, json_mode: bool) -> i32 {
    match state_gate(args)
        .and_then(|_| spool_ready(args))
        .and_then(|_| whole_check_gate(args))
        .and_then(|_| dispatch(args, Part::Command).and(events::after_command()))
        .and_then(|_| dispatch(args, Part::Waiting))
    {
        Ok(()) => 0,
        Err(f) => fail_code(args, json_mode, f),
    }
}

/// What the dispatch does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The command itself.
    Command,
    /// What waits for the first command that went through: it goes on the list for the human, and never fails it.
    Waiting,
}

fn file_what_waits(args: &Args, make_cx: &MakeCx) {
    let root = workspace_root(&start_dir(args));
    let Some(state) = root.and_then(|r| Project::state_dir_of_root(&r)) else {
        return;
    };
    tell_of_an_unread_table(args, &state, make_cx);
    if !crate::oldrun::state::unfiled(&state).is_empty() {
        if let Ok(p) = project_unchecked(args) {
            oldrun::file_waiting_asides(&mut make_cx(&p));
        }
    }
}

/// An old hook table that could not be carried over goes on the list for the human, with the first command that
/// has an intent in hand.
fn tell_of_an_unread_table(args: &Args, state: &Path, make_cx: &MakeCx) {
    use crate::events::hooklog;
    if !hooklog::is_unread_in(state) {
        return;
    }
    let Ok(p) = project_unchecked(args) else {
        return;
    };
    let mut cx = make_cx(&p);
    let Some((path, why)) = hooklog::unread(&p).filter(|_| oldrun::takes_entries(&mut cx)) else {
        return;
    };
    let words = |part: &str| {
        let key = ["rebuild.hooks.unread", part].join(".");
        crate::strings::t(&key, &[("path", &path), ("why", &why)])
    };
    let entry = crate::flowcmd::decision::NewDecision {
        important: true,
        what: words("what"),
        why: words("why"),
        undo: words("undo"),
        redo_cost: words("cost"),
        who: words("who"),
    };
    if crate::flowcmd::decision::add(&mut cx, entry).is_ok() {
        hooklog::told(&p);
    }
}

/// Whether the command is a signed step that takes the whole check of the logs (D-229) and is gated here:
/// every step of `events::WHOLE_CHECK_STEPS` but the log check and the rotation, which read the log whole
/// themselves.
pub fn whole_check_gate_applies(args: &Args) -> bool {
    let words: Vec<&str> = args.pos.iter().map(|w| w.as_str()).collect();
    // `bf word --gate` is `bf gate approve` in its long form.
    let takes_a_word = matches!(words.first(), Some(&("word" | "judge")));
    let approves = takes_a_word && args.flag("gate").is_some();
    approves || (words.first() != Some(&"log") && events::is_whole_check_step(&words))
}

/// Until the signed steps take the context's cold form (U-240), each takes the whole check of the
/// workspace log here, so a workspace event changed in place is found as it was before the memo.
fn whole_check_gate(args: &Args) -> R<()> {
    if !whole_check_gate_applies(args) || args.has("help") {
        return Ok(());
    }
    // A reader cannot check a log; what it prints says so.
    if Project::discover_workspace(&start_dir(args)).is_ok_and(|p| crate::reader::is_reader(&p)) {
        return Ok(());
    }
    match project_unchecked(args) {
        Ok(p) => events::require_whole_workspace(&p),
        // No intent chosen: the command opens the workspace it discovers (as `cmd_doctor` does), so the
        // whole check is taken on that one. A place that opens nowhere is refused by the command itself.
        Err(_) => match crate::store::Project::discover_workspace(&start_dir(args)) {
            Ok(p) => events::require_whole_workspace(&p),
            Err(_) => Ok(()),
        },
    }
}

/// The human's messages the prompt hook left in the spool are written to their logs before a command
/// reads them (`turn_spool`): best effort for any command, and required for a command that takes the
/// human's words (`--quote`, `--fix-quote`, `--human --findings`),
/// which is also refused while the human's last message in its session has no record at all (its hook
/// was stopped before it wrote it). Words are never taken from an older message then.
fn spool_ready(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if matches!(
        cmd,
        "" | "help" | "version" | "guard" | "human-turn" | "hook" | "init" | "cloud"
    ) {
        return Ok(());
    }
    if Project::discover_workspace(&start_dir(args)).is_ok_and(|p| crate::reader::is_reader(&p)) {
        return Ok(());
    }
    // Every way a command takes the human's words: `--quote`, and the human's findings of a checkpoint
    // with their quotes on standard input or a fix quote.
    let quote = args.flag("quote").is_some()
        || args.flag("fix-quote").is_some()
        || (args.has("human") && args.flag("findings").is_some());
    // The spool is found from the workspace folder alone: a command with nothing waiting opens no
    // project here and reads no session, so the check costs one folder read.
    let Some(d) = workspace_root(&start_dir(args)).and_then(|r| crate::turn_spool::dir_of_root(&r))
    else {
        return Ok(());
    };
    if quote {
        crate::turn_spool::refuse_if_lost_in(&d, crate::session::current().id.as_deref())?;
    }
    if crate::turn_spool::waiting_in(&d) {
        let Ok(p) = project_unchecked(args) else {
            return Ok(());
        };
        let drained = crate::turn_spool::drain_all(&p);
        if quote {
            drained?;
        }
    }
    Ok(())
}

fn fail_code(args: &Args, json_mode: bool, f: Fail) -> i32 {
    match f {
        Fail::Refused(mut r) => {
            // The hook commands must never block the human's prompt with exit 2.
            let hook = args.pos.first().map(|x| x == "human-turn").unwrap_or(false);
            if json_mode {
                println!("{}", pretty(&with_context(args, &r.to_json())));
            } else {
                // The first part names the space and the intent the command acted on (S-20, D-38).
                let ctx = context_text(args);
                if !ctx.is_empty() {
                    r.refused = crate::strings::t(
                        "cli.refusal.with_context",
                        &[("refused", &r.refused), ("context", &ctx)],
                    );
                }
                eprint!("{}", r.text());
            }
            if hook {
                1
            } else {
                2
            }
        }
        Fail::Error(e) => {
            if json_mode {
                println!(
                    "{}",
                    pretty(&with_context(args, &json!({"ok": false, "error": e})))
                );
            } else {
                eprintln!("{} {e}", crate::strings::t("cli.error.prefix", &[]));
            }
            1
        }
    }
}

pub(crate) fn out(args: &Args, v: &Value, human: impl FnOnce() -> String) {
    #[cfg(feature = "test_seam")]
    if let Some((v, line)) = seam_doctor(args, v) {
        if args.has("json") {
            println!("{}", pretty(&with_context(args, &v)));
        } else {
            let t = human();
            let ctx = context_text(args);
            let text = [ctx.as_str(), t.trim_end_matches('\n'), line.as_str()]
                .iter()
                .filter(|x| !x.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            println!("{text}");
        }
        return;
    }
    if args.has("json") {
        println!("{}", pretty(&with_context(args, v)));
    } else {
        let t = human();
        let ctx = context_text(args);
        if !ctx.is_empty() {
            println!("{ctx}");
        }
        if t.ends_with('\n') {
            print!("{t}");
        } else {
            println!("{t}");
        }
    }
}

/// The context line of D-38 for the command's output: the space and the intent it acted on, or the
/// word for a session tied to no space. It is the first line of every output that prints data.
fn context_text(args: &Args) -> String {
    let Some(c) = &args.ctx else {
        return String::new();
    };
    if let Some((space, intent)) = token_place(args) {
        return crate::strings::context_line(Some(&space), Some(&intent));
    }
    if c.no_space {
        return crate::strings::t("cli.context.no_space", &[]);
    }
    crate::strings::context_line(Some(&c.space), c.intent.as_deref())
}

/// The first line of a human output that prints data by its own print, not through `out` (D-38).
pub(crate) fn print_context_line(args: &Args) {
    let ctx = context_text(args);
    if !ctx.is_empty() {
        println!("{ctx}");
    }
}

/// The data form of an output printed by its own print: the object with its two context fields. An
/// array is wrapped as an object with the list under `items` (D-38, R-4).
pub(crate) fn data_pretty(args: &Args, v: &Value) -> String {
    pretty(&with_context(args, v))
}

/// The data form of an output with the two fields `space` and `intent` of the context (D-38, R-4).
fn with_context(args: &Args, v: &Value) -> Value {
    // A list is an object with the two fields and the list under the key `items` (D-38, R-4).
    if let (Some(_), Value::Array(_)) = (&args.ctx, v) {
        return with_context(args, &json!({ "items": v }));
    }
    let (Some(c), Value::Object(m)) = (&args.ctx, v) else {
        return v.clone();
    };
    let mut m = m.clone();
    let place = token_place(args);
    if !m.contains_key("space") {
        m.insert(
            "space".into(),
            if let Some((s, _)) = &place {
                json!(s)
            } else if c.no_space {
                Value::Null
            } else {
                json!(c.space)
            },
        );
    }
    if !m.contains_key("intent") {
        m.insert(
            "intent".into(),
            match &place {
                Some((_, i)) => json!(i),
                None => json!(c.intent),
            },
        );
    }
    Value::Object(m)
}

pub(crate) fn start_dir(args: &Args) -> PathBuf {
    args.flag("C")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Whether the context is a session's space with no intent.
pub(crate) fn session_without_intent(args: &Args) -> bool {
    use crate::session::Named;
    args.ctx
        .as_ref()
        .is_some_and(|c| c.named == Named::Session && c.intent.is_none() && !c.no_space)
}

pub(crate) fn project_unchecked(args: &Args) -> R<Project> {
    // The context says where the call acts (D-51): the intent a worker's token names comes first (D-54);
    // then an intent the context names, by a flag or by the session's file or, for a command with no
    // session id, the workspace's current intent, is opened; a session with no intent opens the
    // workspace; the arm at the end opens the project as found from the start directory, which for an
    // old project is its flat first intent, and which no session or command reaches by itself.
    let token_at = token_owner_place(args);
    if let Some((space, intent, key)) = &token_at {
        let other = args.flag("space").is_some_and(|s| s != space)
            || args.flag("intent").is_some_and(|i| i != intent);
        if other {
            let named = match (args.flag("space"), args.flag("intent")) {
                (Some(s), Some(i)) => format!("{s}/{i}"),
                (Some(s), None) => s.to_string(),
                (None, i) => i.unwrap_or_default().to_string(),
            };
            return Err(crate::refusal::from_key(
                "layout.token.other_intent",
                &[
                    ("named", &named),
                    ("key", key),
                    ("space", space),
                    ("intent", intent),
                ],
            ));
        }
    }
    let p = match args.ctx.as_ref() {
        _ if token_at.is_some() => {
            let (space, intent, _) = token_at.unwrap_or_default();
            Project::discover_in(&start_dir(args), &space, &intent)?
        }
        Some(c) if c.intent.is_some() => Project::discover_in(
            &start_dir(args),
            &c.space,
            c.intent.as_deref().unwrap_or_default(),
        )?,
        Some(c) if c.from_flags() => {
            let p = Project::discover(&start_dir(args))?;
            if c.space != p.space() {
                return Err(crate::refusal::from_key(
                    "layout.space.needs_intent",
                    &[("space", &c.space), ("opened", p.space())],
                ));
            }
            p
        }
        // A session in a space with no intent opens the workspace of that space with no intent and
        // the space's own policy, never the first intent of the default space (D-51, R-15).
        // The default space is treated the same: its session with no intent reads the workspace, not
        // default/first. A command that consumes a token opens the token's intent in the first arm.
        Some(c) if session_without_intent(args) && token_place(args).is_none() => {
            let mut p = Project::discover_workspace(&start_dir(args))?;
            // The policy of the default space was read when the workspace opened, against the head of the
            // flat first intent of an old project, or by its file alone when there is none: it stays.
            p.layout.space = c.space.clone();
            p.layout.intent = None;
            if c.space != crate::store::layout::DEFAULT_SPACE {
                p.policy = crate::policy::space::load_space(&p);
            }
            return Ok(p);
        }
        // A project of the one flow may hold no intent yet: what works on the project alone goes on.
        _ => Project::discover_workspace(&start_dir(args))?,
    };
    Ok(p)
}

/// The commands that answer for a session tied to nothing with no intent in hand: they read, and name
/// that no intent is chosen (S-11, D-51). `status`, `next` and `log` answer from the workspace alone
/// (`no_intent_answer`); `progress` and `doctor` only read.
const READS_WITH_NO_INTENT: &[&str] = &[
    "status", "progress", "next", "doctor", "log", "policy", "waiting",
];

/// Whether the command works on the workspace alone and so needs no intent. `bf repo add` comes right after
/// `bf init --workspace`, before any intent; `bf repo sync` is a step of an intent's work and needs one.
fn needs_no_intent(args: &Args) -> bool {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    READS_WITH_NO_INTENT.contains(&cmd) || (cmd == "repo" && matches!(sub, "add" | "list"))
}

/// Whether the command is one of the forms that consume a token (D-51, R-4): the verifier of one verification runs its
/// commands and records it, the judge of one ask answers it, and neither does anything else.
fn takes_a_token(args: &Args) -> bool {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    matches!((cmd, sub), ("verify", "run" | "record")) || is_verdict_give(args)
}

fn is_verdict_give(args: &Args) -> bool {
    let word = |i: usize| args.pos.get(i).map(|x| x.as_str());
    (word(0), word(1)) == (Some("verdict"), Some("give"))
}

/// The space and the intent the token of the command was issued for, with the token's key, when the
/// command is one that consumes it: the one place such a command opens, prints and logs in, whatever the
/// session is tied to (D-54, R-4).
fn token_owner_place(args: &Args) -> Option<(String, String, String)> {
    let token = args
        .flag("token")
        .map(str::trim)
        .filter(|t| !t.is_empty() && takes_a_token(args))?;
    let p = Project::discover_workspace(&start_dir(args)).ok()?;
    crate::store::layout::intents_of(&p.root)
        .into_iter()
        .find_map(|(space, intent)| {
            let q = p.clone().with_intent(&space, &intent).ok()?;
            let key = if is_verdict_give(args) {
                crate::flowcmd::verdict::named_in(&q, token)?
            } else {
                tokens::key(tokens::named_in(&q, token)?)
            };
            Some((q.space().to_string(), q.intent().to_string(), key))
        })
}

/// The space and the intent of the token's verification or ask, when the command consumes the token.
fn token_place(args: &Args) -> Option<(String, String)> {
    token_owner_place(args).map(|(space, intent, _)| (space, intent))
}

/// The context of a call that works on no intent: a session with an id and no intent in its file acts
/// in none, whatever the workspace's current intent and however many intents are open; a command with no
/// session id acts in none when no intent is current (D-51).
fn no_intent_ctx(args: &Args) -> Option<&crate::session::Ctx> {
    let c = args.ctx.as_ref()?;
    // A command with no session id and no current intent acts in none either (D-51).
    if c.from_flags() || c.intent.is_some() {
        return None;
    }
    Some(c)
}

/// Whether the call works on no intent and is no worker's, whose working copy or token names one.
/// The one intent a session reads by default on a machine without the key is not named by the call either.
pub(crate) fn has_no_intent(args: &Args) -> bool {
    let by_default = args.ctx.as_ref().is_some_and(|c| {
        c.session_id.is_some() && c.intent.is_some() && c.named == crate::session::Named::Workspace
    });
    (by_default || no_intent_ctx(args).is_some()) && token_place(args).is_none()
}

/// A call that works on no intent (`no_intent_ctx`) acts in none: a command that needs an intent is
/// refused with the steps before the project opens on any intent (D-51). A worker's command
/// (`token_place`) acts on its working copy's or its token's intent, and the reads that answer for no
/// intent are spared.
pub(crate) fn refuse_no_intent(args: &Args, make_cx: &MakeCx) -> R<()> {
    if no_intent_ctx(args).is_none() {
        return Ok(());
    }
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // `bf log` of no intent is the workspace's log; the forms that read an intent's own log need one.
    let reads_intent_log =
        cmd == "log" && (args.has("whole") || (args.has("verify") && !args.has("all")));
    let policy_accept = cmd == "policy" && args.pos.get(1).map(|x| x.as_str()) == Some("accept");
    if needs_no_intent(args) && !reads_intent_log && !policy_accept {
        return Ok(());
    }
    if token_place(args).is_some() {
        return Ok(());
    }
    // A command with no session id and no current intent, as in the human's own terminal: the steps
    // name `--intent` and never `bf intent use` (D-51, S-20).
    if no_intent_ctx(args).is_some_and(|c| c.session_id.is_none()) {
        // Where no workspace lies the command's own refusal says so.
        if Project::discover_workspace(&start_dir(args)).is_err() {
            return Ok(());
        }
        return Err(no_id_refusal(args, cmd, make_cx));
    }
    // A policy is accepted for a space the session works in (D-52): a session in a space with no intent
    // takes the policy of that space, and the policy of the default space is held by an intent's log.
    if cmd == "policy" {
        if session_without_intent(args) {
            let space = args
                .ctx
                .as_ref()
                .map(|c| c.space.as_str())
                .unwrap_or_default();
            if space != crate::store::layout::DEFAULT_SPACE {
                return Ok(());
            }
            return Err(crate::refusal::from_key(
                "layout.space.session_needs_intent",
                &[("space", space)],
            ));
        }
        return Err(crate::refusal::from_key(
            "decisions.turn.tied_to_nothing",
            &[("space", crate::store::layout::DEFAULT_SPACE)],
        ));
    }
    Err(without_intent(args, cmd))
}

/// The refusal of a command in a session that works on no intent. A machine without the key can tie no session, so
/// its steps name `--intent`.
fn without_intent(args: &Args, cmd: &str) -> crate::refusal::Fail {
    let here = Project::discover_workspace(&start_dir(args));
    if here.is_ok_and(|p| crate::reader::is_reader(&p)) {
        return crate::refusal::from_key("reader.no_intent", &[("command", cmd)]);
    }
    crate::refusal::from_key("cli.refusal.session_no_intent", &[("command", cmd)])
}

/// The open intents of the workspace of the command, by space and name, with their states, or none
/// when the workspace cannot be read.
fn open_with_states(args: &Args, make_cx: &MakeCx) -> Vec<(String, String, String)> {
    let Ok(p) = Project::discover_workspace(&start_dir(args)) else {
        return Vec::new();
    };
    let mut cx = make_cx(&p);
    let open = crate::session::notice::open_intents_cx(&mut cx).unwrap_or_default();
    states_of(&mut cx, open)
}

/// The open intents with the state of each, from the list already read.
fn states_of(cx: &mut Cx, open: Vec<(String, String)>) -> Vec<(String, String, String)> {
    open.into_iter()
        .map(|(s, i)| {
            let st = crate::intents::derive(cx, &s, &i)
                .map(|d| intent::state_text(d.state))
                .unwrap_or_default();
            (s, i, st)
        })
        .collect()
}

/// The refusal of a command that needs an intent when it carries no session id and no intent is
/// current: the reason says so, and the steps list the open intents and name `--intent` (S-20).
fn no_id_refusal(args: &Args, cmd: &str, make_cx: &MakeCx) -> crate::refusal::Fail {
    use crate::strings::t;
    let open = open_with_states(args, make_cx);
    let list = open
        .iter()
        .map(|(s, i, _)| {
            t(
                "cli.refusal.no_intent_chosen.item",
                &[("name", i), ("space", s)],
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let stem = if open.is_empty() {
        "cli.refusal.no_intent_chosen.no_id_none_open"
    } else {
        "cli.refusal.no_intent_chosen.no_id"
    };
    crate::refusal::from_key(stem, &[("command", cmd), ("intents", &list)])
}

/// The answer of `bf status` and `bf next` for a session that works on no intent: the open intents of
/// the workspace, by name and space, and nothing of any intent's run. It opens no intent, writes to no
/// intent's log and issues no token (D-51, S-11).
fn no_intent_answer(args: &Args, make_cx: &MakeCx) -> R<()> {
    let p = Project::discover_workspace(&start_dir(args))?;
    let mut cx = make_cx(&p);
    let open = crate::session::notice::open_intents_cx(&mut cx)?;
    if let Some(c) = &args.ctx {
        let _ = crate::session::settle(&p, c);
    }
    let space = args
        .ctx
        .as_ref()
        .filter(|c| !c.no_space)
        .map(|c| c.space.clone());
    let no_id = args.ctx.as_ref().is_some_and(|c| c.session_id.is_none());
    let rows = states_of(&mut cx, open.clone());
    let reader = crate::reader::is_reader(&p);
    let mut v = json!({
        "checked": !reader,
        "open_intents": open.iter().map(|(s, i)| json!({"space": s, "intent": i})).collect::<Vec<_>>(),
        "intents": rows.iter().map(|(s, i, st)| json!({"space": s, "intent": i, "state": st, "current": false})).collect::<Vec<_>>(),
        "state": if open.is_empty() { "empty" } else if no_id { "none-chosen-no-id" } else { "none-chosen" },
    });
    let cmd_status = args.pos.first().map(|x| x.as_str()) == Some("status");
    // What others took off is told to a lead that works on no intent too.
    let who = views_cmd::who_runs(args);
    let off = crate::around::limits::taken_off(&mut cx, &who);
    // The refusing entries that hold here stand with it: they stop a worker tied to no intent too.
    let rules = crate::around::duties::rules(&mut cx, &who, false);
    let rules = crate::around::checklist::rule_lines(&rules);
    let mut told: Vec<String> = rules
        .iter()
        .map(crate::around::checklist::sentence)
        .collect();
    told.extend(off.sentences());
    for line in &mut told {
        *line = crate::reader::mark(&p, line);
    }
    let bad_log = cmd_status.then(|| events::workspace_line(&p)).flatten();
    if cmd_status {
        v["workspace_log"] = json!(bad_log);
    }
    let worker = crate::around::who::under_another(&mut cx, &who);
    v["checklist"] = json!(told);
    if !args.has("json") {
        crate::around::limits::seen(&p, &who, &off);
    }
    let with_told = |text: String| {
        let all = std::iter::once(text).chain(bad_log.clone());
        let all = all.chain(told.iter().cloned());
        all.collect::<Vec<_>>().join("\n")
    };
    out(args, &v, || {
        with_told((|| {
            let tt = crate::strings::t;
            let chosen = cmd_status && !open.is_empty() && (no_id || space.is_none());
            if !chosen {
                let mut lines = crate::session::notice::lines(
                    &crate::strings::t,
                    Some(&open),
                    space.as_deref(),
                );
                // A worker does not tie its session: it names the intent of its task.
                // Neither does a session on a machine without the key, where nothing can be tied.
                if let (true, Some(first)) = (worker || reader, lines.first_mut()) {
                    *first = match reader {
                        true => tt("cli.hook.no_intent_notice.reader", &[]),
                        false => tt("cli.hook.no_intent_notice.worker", &[]),
                    };
                }
                return lines.join("\n");
            }
            // none-chosen and none-chosen-no-id: the open intents by name, space and state, none marked
            // as current or as a default (S-11).
            let mut lines: Vec<String> = Vec::new();
            if no_id {
                lines.push(tt("cli.status.no_intent_chosen.no_id", &[]));
            } else if reader {
                lines.push(tt("cli.hook.no_intent_notice.reader", &[]));
            } else {
                lines.push(tt("cli.status.no_space", &[]));
                lines.push(tt("cli.status.no_intent_chosen", &[]));
            }
            for (s, i, st) in &rows {
                let parts = [("name", i.as_str()), ("space", s), ("state", st)];
                let line = tt("cli.status.no_intent_chosen.item", &parts);
                lines.push(crate::reader::mark(&p, &line));
            }
            if no_id {
                lines.push(tt("cli.status.no_intent_chosen.no_id.way", &[]));
            }
            lines.retain(|l| !l.trim().is_empty());
            lines.join("\n")
        })())
    });
    Ok(())
}

/// Refuses an intent that nothing here knows, so that a mistyped name is no empty intent. A reader may hold a copy
/// of the records with no folder for the intent yet. The workspace log names it there, and only the two views that
/// show what the folder holds are refused.
pub(crate) fn refuse_unknown(cx: &mut Cx, cmd: &str) -> R<()> {
    let p = &cx.project().clone();
    let folder = crate::store::layout::intents_of(&p.root)
        .iter()
        .any(|(s, i)| s == p.space() && i == p.intent());
    if folder {
        return Ok(());
    }
    let mut in_the_log = || {
        let known = cx.registry();
        known.is_ok_and(|r| r.intent(p.space(), p.intent()).is_some())
    };
    let shows_the_folder = matches!(cmd, "waiting" | "status");
    if crate::reader::is_reader(p) && !shows_the_folder && in_the_log() {
        return Ok(());
    }
    Err(crate::refusal::from_key(
        "cli.intents.unknown",
        &[("space", p.space()), ("name", p.intent())],
    ))
}

/// The project, after checking that the log is intact and matches the state head: every command
/// that reads or changes state goes through this, so a rolled-back or damaged log is refused.
pub(crate) fn project(args: &Args, make_cx: &MakeCx) -> R<Project> {
    Ok(checked(args, make_cx)?.project().clone())
}

/// `project`, with the context the command goes on with: its asks answer from the read that checked the log.
pub(crate) fn checked(args: &Args, make_cx: &MakeCx) -> R<Cx> {
    refuse_no_intent(args, make_cx)?;
    let p = project_unchecked(args)?;
    let mut cx = make_cx(&p);
    // A project with no intent in hand can build no path of an intent: a command that is no read of
    // the workspace is refused with the steps, never run on it.
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if !p.layout.has_intent() && !needs_no_intent(args) {
        return Err(without_intent(args, cmd));
    }
    // A session in a space with no intent opens no intent: it has no log to check.
    if p.layout.has_intent() {
        refuse_archived(args, &mut cx)?;
        refuse_unknown(&mut cx, cmd)?;
        // The log of a run of the old flow is never read: what works on the workspace goes on, and what
        // would act on the run is told the way on.
        let old_run = crate::hook::shape::is_old_run(&p);
        if old_run && !matches!(cmd, "repo" | "policy") {
            return Err(crate::refusal::from_key("events.old_run", &[]));
        }
        // A reader has no key to check the seals with; its banner says so, and it cannot do a sealed act.
        if !(old_run || crate::reader::is_reader(&p)) {
            cx.require_whole()?;
        }
    }
    if let Some(c) = &args.ctx {
        let _ = crate::session::settle(&p, c);
    }
    Ok(cx)
}

/// An archived intent takes no engine work: the work commands are refused and name the way to
/// unarchive it. The commands that only read still answer (R-7).
fn refuse_archived(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let work = match cmd {
        "next" | "word" | "verdict" | "decision" | "change" => true,
        "gate" => matches!(sub, "open" | "approve"),
        // A rule of the intent is an item of its records.
        "rule" => args.flag("level").map(str::trim) == Some("intent"),
        _ => false,
    };
    if !work {
        return Ok(());
    }
    let reg = cx.registry()?;
    if reg
        .intent(p.space(), p.intent())
        .is_some_and(|i| i.archived)
    {
        return Err(crate::refusal::from_key(
            "cli.intents.work_archived",
            &[("space", p.space()), ("name", p.intent())],
        ));
    }
    Ok(())
}

/// Whether this build is the test build of C-3 (the cargo feature `test_seam`).
pub const TEST_SEAM: bool = cfg!(feature = "test_seam");

/// `bf --version` and `bf version`: the version, and in `--json` the fixed field `test_seam`. A test
/// build says so to the human too (TH-5).
fn print_version(args: &Args) {
    if args.has("json") {
        println!(
            "{}",
            pretty(&json!({"version": env!("CARGO_PKG_VERSION"), "test_seam": TEST_SEAM}))
        );
        return;
    }
    println!(
        "{}",
        crate::strings::t(
            "cli.version.line",
            &[("version", env!("CARGO_PKG_VERSION"))]
        )
    );
    // The line and its key exist only in a build with the feature (C-3, TH-5).
    #[cfg(feature = "test_seam")]
    println!("{}", crate::strings::t("cli.version.test_seam_build", &[]));
}

/// The test build acts on no project that has a folder in the real state folder (C-3), and only
/// while `BF_TEST_ACCOUNT_HOME` is set. The real state folder is the one the resolver's single
/// lookup gave; nothing here asks the account database again.
#[cfg(feature = "test_seam")]
fn seam_refuse_real_project(args: &Args) -> R<()> {
    use crate::session::home;
    if !home::seam_set() {
        return Ok(());
    }
    let Some(state) = home::real_state_folder() else {
        return Ok(());
    };
    let Ok(p) = Project::discover(&start_dir(args)) else {
        return Ok(());
    };
    if home::state_folder_holds_project(&state, &p.config.project_id) {
        return Err(crate::refusal::from_key(
            "cli.refuse.test_seam_real_project",
            &[],
        ));
    }
    Ok(())
}

/// What `bf doctor` of a test build adds to its answer: the field `test_seam_checked_state_folder`
/// and, for the human, the line `cli.doctor.test_seam_build` (C-3, TH-5). The doctor's own output is
/// the engine's, not copied.
#[cfg(feature = "test_seam")]
fn seam_doctor(args: &Args, v: &Value) -> Option<(Value, String)> {
    if args.pos.first().map(|x| x.as_str()) != Some("doctor") || args.has("perf") {
        return None;
    }
    let mut v = v.clone();
    let checked = crate::session::home::real_state_folder()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    v["test_seam_checked_state_folder"] = json!(checked);
    Some((v, crate::strings::t("cli.doctor.test_seam_build", &[])))
}

/// The one place that makes the contexts of a command. What opens its project itself is handed the way to make one:
/// `cold` reads the logs, `warm` starts from what the last command left in the state folder and leaves its own there.
fn dispatch(args: &Args, part: Part) -> R<()> {
    let cold = |p: &Project| Cx::uncached(p);
    let warm = |p: &Project| Cx::new(p);
    if part == Part::Waiting {
        file_what_waits(args, &cold);
        return Ok(());
    }
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // `bf --version` is the one command a test build answers anywhere.
    if args.has("version") && args.pos.is_empty() {
        print_version(args);
        return Ok(());
    }
    #[cfg(feature = "test_seam")]
    {
        seam_refuse_real_project(args)?;
    }
    // `--help` and `-h` anywhere print the help, of the command when one is named.
    if help::asked(args) {
        println!("{}", help::help_for(args));
        return Ok(());
    }
    // A session that works on no intent opens none for its reads (D-51).
    if matches!(cmd, "status" | "next" | "waiting")
        && no_intent_ctx(args).is_some()
        && token_place(args).is_none()
    {
        // `bf next` with no session id and no current intent is refused with the `--intent` step.
        if cmd == "next" && args.ctx.as_ref().is_some_and(|c| c.session_id.is_none()) {
            let here = Project::discover_workspace(&start_dir(args));
            return Err(match here.is_ok_and(|p| crate::reader::is_reader(&p)) {
                true => without_intent(args, cmd),
                false => no_id_refusal(args, cmd, &cold),
            });
        }
        return no_intent_answer(args, &cold);
    }
    if views_cmd::answered_for_old_run(args) {
        return Ok(());
    }
    // A word of the new flow, or one that changed its meaning, goes to its handler in the table.
    if let Some(h) = table::handler(args) {
        return match h {
            table::Handler::Args(f) => f(args),
            table::Handler::Opens(f) => f(args, &cold),
            table::Handler::OpensWarm(f) => f(args, &warm),
            table::Handler::Context(f) => f(args, &mut checked(args, &cold)?),
            table::Handler::Line(f) => match status::line_context(args, &cold) {
                Ok(mut cx) => f(args, &mut cx),
                Err(_) => Ok(()),
            },
        };
    }
    match cmd {
        "" | "help" | "--help" | "-h" => {
            println!("{}", help::help_for(args));
            Ok(())
        }
        "version" => {
            print_version(args);
            Ok(())
        }
        "guard" => guard::cmd_guard(args, &cold),
        "init" => init::cmd_init(args),
        "sync" => {
            let p = Project::discover_workspace(&start_dir(args))?;
            sync_cmd::cmd_sync(args, &mut cold(&p))
        }
        "human-turn" => human_turn::cmd_human_turn(args, &cold),
        "hook" => hook::cmd_hook(args, &cold, &warm),
        "scan" => group::cmd_scan(args, &cold),
        "log" => log::cmd_log(args, &cold),
        "repo" => repo::cmd_repo(args, &cold),
        "page" => page::cmd_page(args, &cold),
        "head" => head::cmd_head(args, &cold),
        "absent" => absent::cmd_absent(args, &cold),
        "doctor" => doctor::cmd_doctor(args, &cold),
        "intent" => intent::cmd_intent(args, &cold),
        "space" => space::cmd_space(args, &cold),
        "audit" => audit::cmd_audit(args, &cold),
        other => Err(crate::refusal::from_key(
            "cli.unknown_command",
            &[("command", other)],
        )),
    }
}

/// The answer of a command group this version names and does not build: one refusal, one key.
pub(crate) fn not_built(command: &str) -> Fail {
    crate::refusal::from_key("cli.not_built", &[("command", command)])
}
