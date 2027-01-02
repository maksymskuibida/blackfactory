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
mod answers;
pub(crate) mod check_cmd;
mod cleanup_cmd;
mod cloud;
mod doctor;
mod duty_cmd;
mod flow_cmd;

mod glossary_cmd;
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
mod page;
mod pulse_cmd;
mod repo;
mod rule_cmd;
mod security_cmd;
mod status;
pub(crate) mod sync_answer;
mod sync_cmd;
pub(crate) mod table;
mod tie;
mod verify;

mod audit;
mod intent;
mod space;
pub(crate) mod views_cmd;
mod watch_cmd;

pub use crate::base::args::Args;
pub(crate) use crate::base::args::{pretty, read_stdin, start_dir, what};
use crate::base::commands::{self, Session};
use crate::events;
use crate::hook::MakeCx;
use crate::refusal::{Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::verify::tokens;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The context of a command. `main_with` sets it before any command runs; an `Args` made by hand has the one the
/// flags give, over no workspace.
pub fn context_of(args: &Args) -> R<crate::session::Ctx> {
    match &args.ctx {
        Some(c) => Ok(c.clone()),
        None => resolve_ctx(args),
    }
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
    // Nothing that the caller wrote is dropped without a word.
    if let Some(no) = crate::base::forms::wrong(&args) {
        leave_no_pass(&args);
        args.ctx = resolve_ctx(&args).ok().or_else(|| fallback_ctx(&args));
        return fail_code(&args, json_mode, help::no_such(&no));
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
    // Every command asks the account database once, through the resolver, whatever its path.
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
    for line in crate::project::kept::to_say() {
        crate::upkeep::told::prints(&line);
        eprintln!("{line}");
    }
    // The panel reads on its own, and nobody in the session sees what such a read says on the side.
    if crate::around::reading::is_panels(&args) {
        return code;
    }
    tell_of_changed_jobs(&args);
    if code == 0 && commands::is_heard(&args) && !help::asked(&args) {
        crate::around::reading::after(&args, || project_unchecked(&args).ok());
    }
    heard(&args, code);
    #[cfg(feature = "test_seam")]
    seam_stats();
    code
}

/// A call that is refused before it runs takes the pass that the guard filed for it, which would name its caller to the
/// next command.
fn leave_no_pass(args: &Args) {
    if let Ok(p) = Project::discover_workspace(&start_dir(args)) {
        let _ = crate::context::caller::take(&p, args);
    }
}

/// A test build writes the count of log loads and of real reads to the file `BF_TEST_LOAD_STATS` names.
/// It also writes the count of calls to the account database and the time of the call to the file
/// `BF_TEST_ACCOUNT_STATS` names, for the timing test of the lookup.
#[cfg(feature = "test_seam")]
fn seam_stats() {
    use crate::session::home;
    if let Some(path) = std::env::var_os("BF_TEST_LOAD_STATS") {
        let (loads, reads) = crate::log::remembered::counts();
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

/// Say which jobs changed since this session read them. The commands that are not heard stay silent here too: the
/// hooks, the guard and the status line, whose output has readers of its own.
fn tell_of_changed_jobs(args: &Args) {
    if !commands::is_heard(args) || help::asked(args) {
        return;
    }
    for line in job_cmd::changed_since_read(args) {
        eprintln!("{line}");
    }
}

/// Note which messages of the human were there when a command said "no" to a log.
fn heard(args: &Args, code: i32) {
    if !commands::is_heard(args) {
        return;
    }
    if let Ok(p) = project_unchecked(args) {
        crate::upkeep::told::after_a_command(&p, code != 0);
    }
    if help::asked(args) {
        return;
    }
    if let Ok(p) = Project::discover_workspace(&start_dir(args)) {
        let may_have_committed = args.pos.first().is_some_and(|word| word == "sync");
        if let Some(line) = crate::evidence::bring_back::after_a_command(&p, may_have_committed) {
            eprintln!("{line}");
        }
    }
}

/// Bring the state folder to what the log says before anything reads it: made again when it says nothing of the
/// project, and with the lines that came from elsewhere since the last command. Whatever goes wrong here is no
/// failure of the command: a machine whose rebuild failed answers as a reader and says why, and a log that does not
/// verify is refused by what rests on it.
fn state_ready(args: &Args) {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if !commands::readies_the_state(args) {
        return;
    }
    let Some(p) = workspace_root(&start_dir(args))
        .and_then(|root| Project::discover_workspace(&root).ok())
        .filter(|p| !p.config.project_id.is_empty() && p.read_key().is_some())
    else {
        return;
    };
    match crate::upkeep::rebuild::run(&p) {
        Ok(Some(done)) if args.has("json") => eprintln!("{}", done.line()),
        Ok(Some(done)) => println!("{}", done.line()),
        Ok(None) => {
            let _ = events::takein::run(&p);
            // A sync carries what an older engine kept in the state folder alone.
            if cmd == "sync" && !args.has("check") {
                let _ = crate::context::hook_table::settle(&p);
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

/// The context of the command in its order: the working copy the process runs in names the
/// intent that owns it; else the flags `--space` and `--intent` name what the call acts on; with
/// none, the session's own file names it; and only a command with no session id falls to the
/// workspace's current intent. A session with an id and no file is tied to nothing. A worker's token
/// names its own intent when the project is opened (`project_unchecked`).
fn resolve_ctx(args: &Args) -> R<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    let from = commands::session_from(args);
    // These take their session from a payload or from nothing, or must never be blocked by the
    // session's id: the hooks, the guard, help and the version.
    if from == Session::Nothing {
        return crate::session::resolve_plain(
            root.as_deref(),
            args.flag("space"),
            args.flag("intent"),
        );
    }
    if from == Session::Payload {
        return crate::session::resolve(root.as_deref(), args.flag("space"), args.flag("intent"));
    }
    let mut resolved = crate::session::current().clone();
    if let Some(r) = &resolved.refusal {
        // `bf doctor` and `bf status` run with the id unknown, whatever the refusal but that of the
        // name rule, and read no session's state.
        if from == Session::Spared && r.spared() {
            resolved.id = None;
            resolved.source = crate::session::SessionSource::None;
        } else {
            return Err(crate::session::refusal_for(r));
        }
    }
    // A read of the panel finds its session where no other command looks.
    if resolved.id.is_none()
        && resolved.refusal.is_none()
        && crate::around::reading::is_panels(args)
    {
        resolved.id = crate::session::id::for_the_panel(&crate::session::id::Vars::from_env());
    }
    let c = crate::session::resolve_for(
        root.as_deref(),
        args.flag("space"),
        args.flag("intent"),
        &resolved,
    )?;
    Ok(crate::around::reading::context(args, root.as_deref(), c))
}

/// What a refusal raised while the context resolves still names: the working copy's own intent, else
/// what the flags name, else the workspace's current intent.
fn fallback_ctx(args: &Args) -> Option<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    crate::session::resolve_plain(root.as_deref(), args.flag("space"), args.flag("intent")).ok()
}

/// A state folder that cannot serve the command is refused before the command reads or writes
/// anything: no state folder at all (only `bf doctor` is spared), and a key missing for a
/// project whose log or head exists (`bf doctor` and `bf status` are spared).
fn state_gate(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if !commands::needs_the_state(args) {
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
    if cmd == "init" || commands::row_for(args).is_gone {
        return Ok(());
    }
    let words: Vec<&str> = args.pos.iter().map(|w| w.as_str()).collect();
    let takes_the_logs =
        words.starts_with(&["head", "accept"]) && crate::upkeep::rebuild::may_be_taken();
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
        .and_then(|_| dispatch(args, Part::Command).and(crate::context::record::after_command()))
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
}

/// Whether an entry for the human's list can go into the intent `cx` is open on. The list of an archived one is
/// shown to nobody.
fn takes_entries(cx: &mut Cx) -> bool {
    let p = cx.project().clone();
    let can =
        p.layout.has_intent() && crate::hook::shape::writable(&p) && !crate::reader::is_reader(&p);
    can && cx.registry().is_ok_and(|reg| {
        let shut = reg.spaces.get(p.space()).is_some_and(|s| s.archived);
        !shut
            && !reg
                .intent(p.space(), p.intent())
                .is_some_and(|i| i.archived)
    })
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
    let Some((path, why)) = hooklog::unread(&p).filter(|_| takes_entries(&mut cx)) else {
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

/// Whether the whole check of the logs is taken here, before the command: of every step that takes it but the log
/// check and the rotation, which read the log whole themselves.
pub fn whole_check_gate_applies(args: &Args) -> bool {
    commands::whole_check_first(args)
}

/// Until the signed steps take the context's cold form, each takes the whole check of the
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
    if !commands::empties_the_spool(args) {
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
        let drained = crate::context::drain::drain_all(&p);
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
                // The first part names the space and the intent the command acted on.
                let ctx = context_text(args);
                if !ctx.is_empty() {
                    r.refused = crate::strings::t(
                        "cli.refusal.with_context",
                        &[("refused", &r.refused), ("context", &ctx)],
                    );
                }
                let text = r.text();
                crate::upkeep::told::prints(&text);
                eprint!("{text}");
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
            crate::upkeep::told::prints(&t);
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
        crate::upkeep::told::prints(&t);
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

/// The context line for the command's output: the space and the intent it acted on, or the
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

/// The first line of a human output that prints data by its own print, not through `out`.
pub(crate) fn print_context_line(args: &Args) {
    let ctx = context_text(args);
    if !ctx.is_empty() {
        println!("{ctx}");
    }
}

/// The data form of an output printed by its own print: the object with its two context fields. An
/// array is wrapped as an object with the list under `items`.
pub(crate) fn data_pretty(args: &Args, v: &Value) -> String {
    pretty(&with_context(args, v))
}

/// The data form of an output with the two fields `space` and `intent` of the context.
fn with_context(args: &Args, v: &Value) -> Value {
    // A list is an object with the two fields and the list under the key `items`.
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

/// Whether the context is a session's space with no intent.
pub(crate) fn session_without_intent(args: &Args) -> bool {
    use crate::session::Named;
    args.ctx
        .as_ref()
        .is_some_and(|c| c.named == Named::Session && c.intent.is_none() && !c.no_space)
}

pub(crate) fn project_unchecked(args: &Args) -> R<Project> {
    // The context says where the call acts: the intent a worker's token names comes first;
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
        // the space's own policy, never the first intent of the default space.
        // The default space is treated the same: its session with no intent reads the workspace, not
        // default/first. A command that consumes a token opens the token's intent in the first arm.
        Some(c) if session_without_intent(args) && token_place(args).is_none() => {
            let mut p = Project::discover_workspace(&start_dir(args))?;
            // The policy of the default space was read when the workspace opened, against the head of the
            // flat first intent of an old project, or by its file alone when there is none: it stays.
            p.layout.space = c.space.clone();
            p.layout.intent = None;
            if c.space != crate::store::layout::DEFAULT_SPACE {
                p.take_policy_of_space();
            }
            return Ok(p);
        }
        // A project of the one flow may hold no intent yet: what works on the project alone goes on.
        _ => Project::discover_workspace(&start_dir(args))?,
    };
    Ok(p)
}

fn is_verdict_give(args: &Args) -> bool {
    let word = |i: usize| args.pos.get(i).map(|x| x.as_str());
    (word(0), word(1)) == (Some("verdict"), Some("give"))
}

/// The space and the intent the token of the command was issued for, with the token's key, when the
/// command is one that consumes it: the one place such a command opens, prints and logs in, whatever the
/// session is tied to.
fn token_owner_place(args: &Args) -> Option<(String, String, String)> {
    let token = args
        .flag("token")
        .map(str::trim)
        .filter(|t| !t.is_empty() && commands::takes_a_token(args))?;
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

/// Whether the call names an intent, by its flags, its session, the workspace's current one, or its token or working copy.
/// Flags that name a space alone name none.
pub(crate) fn names_an_intent(args: &Args) -> bool {
    args.ctx.as_ref().is_none_or(|c| c.intent.is_some()) || token_place(args).is_some()
}

/// The context of a call that works on no intent: a session with an id and no intent in its file acts
/// in none, whatever the workspace's current intent and however many intents are open; a command with no
/// session id acts in none when no intent is current.
fn no_intent_ctx(args: &Args) -> Option<&crate::session::Ctx> {
    let c = args.ctx.as_ref()?;
    // A command with no session id and no current intent acts in none either.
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
/// refused with the steps before the project opens on any intent. A worker's command
/// (`token_place`) acts on its working copy's or its token's intent, and the reads that answer for no
/// intent are spared.
pub(crate) fn refuse_no_intent(args: &Args, make_cx: &MakeCx) -> R<()> {
    if no_intent_ctx(args).is_none() {
        return Ok(());
    }
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if commands::needs_no_intent(args) && !commands::reads_an_intents_log(args) {
        return Ok(());
    }
    if token_place(args).is_some() {
        return Ok(());
    }
    // A command with no session id and no current intent, as in the human's own terminal: the steps
    // name `--intent` and never `bf intent use`.
    if no_intent_ctx(args).is_some_and(|c| c.session_id.is_none()) {
        // Where no workspace lies the command's own refusal says so.
        if Project::discover_workspace(&start_dir(args)).is_err() {
            return Ok(());
        }
        return Err(no_id_refusal(args, cmd, make_cx));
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
            let st = crate::standing::left_behind::told(cx, &s, &i)
                .map(|d| intent::state_text(d.state))
                .unwrap_or_default();
            (s, i, st)
        })
        .collect()
}

/// The refusal of a command that needs an intent when it carries no session id and no intent is
/// current: the reason says so, and the steps list the open intents and name `--intent`.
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
/// intent's log and issues no token.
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
    if cmd_status {
        // The panel reads nothing but this in a session that works on no intent.
        let open = views_cmd::open_waits(&mut cx)?;
        v["progress"] = json!(crate::around::progress::of_open(&open).unwrap_or_default());
        v["progress_plain"] = v["progress"].clone();
        let waiting = open.iter().filter_map(crate::around::progress::waits_in);
        v["waiting"] = waiting.collect();
    }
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
    let bad_log = cmd_status
        .then(|| crate::upkeep::take::workspace_line(&p))
        .flatten();
    if cmd_status {
        v["workspace_log"] = json!(bad_log);
    }
    let worker = crate::context::caller::who::under_another(&mut cx, &who);
    v["checklist"] = json!(told);
    let no_guard = views_cmd::without_guard(args, &p);
    v["guard"] = json!(no_guard);
    if !args.has("json") {
        crate::around::limits::seen(&p, &who, &off);
    }
    let with_told = |text: String| {
        let all = std::iter::once(text).chain(bad_log.clone());
        let all = all.chain(no_guard.clone());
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
                    Some(&open[..]).filter(|o| !(worker && o.is_empty())),
                    space.as_deref(),
                );
                // A worker does not tie its session or start an intent: it names the intent of its task.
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
            // as current or as a default.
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
    if !p.layout.has_intent() && !commands::needs_no_intent(args) {
        return Err(without_intent(args, cmd));
    }
    // A session in a space with no intent opens no intent: it has no log to check.
    if p.layout.has_intent() {
        refuse_archived(args, &mut cx)?;
        refuse_unknown(&mut cx, cmd)?;
        // The log of a run of the old flow is never read: what works on the workspace goes on, and what
        // would act on the run is told the way on.
        let old_run = crate::hook::shape::is_old_run(&p);
        if old_run && !commands::goes_on_beside_an_old_run(args) {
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
/// unarchive it. The commands that only read still answer.
fn refuse_archived(args: &Args, cx: &mut Cx) -> R<()> {
    let p = &cx.project().clone();
    if !commands::is_work(args) {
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

/// Whether this build is the test build (the cargo feature `test_seam`).
pub const TEST_SEAM: bool = cfg!(feature = "test_seam");

/// `bf --version` and `bf version`: the version and the commit the build was made from, and in `--json` also the
/// fixed field `test_seam`. A build made without git has no commit: `commit` and `changed_files` are null. A test
/// build says so to the human too.
fn print_version(args: &Args) {
    let build = crate::cloud::this_build();
    let changed = !env!("BF_BUILD_CHANGED").is_empty();
    if args.has("json") {
        let known = !build.commit.is_empty();
        println!(
            "{}",
            pretty(&json!({
                "version": build.version,
                "commit": known.then_some(build.commit),
                "changed_files": known.then_some(changed),
                "test_seam": TEST_SEAM,
            }))
        );
        return;
    }
    println!(
        "{}",
        crate::cloud::version_line(build.version, build.commit, changed)
    );
    // The line and its key exist only in a build with the feature.
    #[cfg(feature = "test_seam")]
    println!("{}", crate::strings::t("cli.version.test_seam_build", &[]));
}

/// The test build acts on no project that has a folder in the real state folder, and only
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
/// and, for the human, the line `cli.doctor.test_seam_build`. The doctor's own output is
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
    // A session that works on no intent opens none for its reads.
    if commands::answers_for_no_intent(args)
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
    let Some(handler) = table::handler(args) else {
        return Err(no_such_word(cmd));
    };
    match handler {
        table::Handler::Args(f) => f(args),
        table::Handler::Opens(f) => f(args, &cold),
        table::Handler::OpensWarm(f) => f(args, &warm),
        table::Handler::Hook(f) => f(args, &cold, &warm),
        table::Handler::Context(f) => f(args, &mut checked(args, &cold)?),
        table::Handler::Workspace(f) => {
            let p = Project::discover_workspace(&start_dir(args))?;
            f(args, &mut cold(&p))
        }
        table::Handler::Line(f) => {
            let args = &status::line_args(args);
            match checked(args, &cold) {
                Ok(mut cx) => f(args, &mut cx),
                Err(_) => Ok(()),
            }
        }
    }
}

/// The answer of a command to a word that it lacks or does not know.
pub(crate) fn no_such_word(given: &str) -> Fail {
    let word = given.split(' ').next().unwrap_or("");
    help::no_such(&crate::base::forms::Wrong::Word {
        given: given.to_string(),
        nearest: None,
        of_the_word: crate::base::forms::of_the_word(word),
    })
}
